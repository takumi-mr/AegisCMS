use async_trait::async_trait;
use sha2::Digest;
use wasmtime::{Instance, InstancePre, Module, Store, TypedFunc};

use aegis_ast::BlockNode;
use aegis_core::{
    AegisError, CommentSubmission, CommentVerdict, Delivered, NotificationMessage, OrderContext,
    OrderStatusChange, PageRenderContext, PluginManifest, PostContext, PublishedContent, Result,
    SendError, TranslateError, TranslateRequest, TranslateResponse, UserAuthContext,
};

use super::engine::WasmEngine;

/// プラグインがフックの結果として返せるバイト数の上限（線形メモリの上限より大きくはならない）
const MAX_GUEST_OUTPUT: usize = 64 << 20;

pub use super::host_state::{HostUsage, PluginHostState, PluginLogEntry};
use super::result_cache::{CachedResult, ResultCache};
use std::sync::{Arc, Mutex};

/// Hook execution metrics and output
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct HookInvocationResult {
    /// Raw output binary returned by the plugin (UTF-8 / JSON), or None if unchanged
    pub output: Option<Vec<u8>>,
    /// Number of fuel instructions consumed during this invocation
    pub fuel_consumed: u64,
    /// Execution duration in milliseconds
    pub duration_ms: f64,
    /// Log messages captured via host.log
    pub logs: Vec<PluginLogEntry>,
}
use crate::plugin::AegisPlugin;
use crate::services::PluginServices;

pub struct WasmPluginInstance {
    pub manifest: PluginManifest,
    pub engine: WasmEngine,
    pub module: Module,
    /// インポートをホスト API に解決済みのモジュール（呼び出しごとのインスタンス化に使う）
    instance_pre: InstancePre<PluginHostState>,
    services: PluginServices,
    /// Wasm バイナリの SHA-256（結果のキャッシュのキーに入れる。差し替えたら別のプラグインとして扱う）
    wasm_digest: [u8; 32],
}

impl WasmPluginInstance {
    pub fn from_bytes(
        engine: WasmEngine,
        manifest: PluginManifest,
        wasm_bytes: &[u8],
        services: impl Into<PluginServices>,
    ) -> Result<Self> {
        let module = Module::new(engine.engine(), wasm_bytes).map_err(|e| {
            AegisError::PluginRuntime(format!("Failed to compile Wasm module: {}", e))
        })?;
        // ホストに無い関数のインポート（AssemblyScript の `env.abort`、TinyGo の WASI など）は、
        // 呼び出し時ではなく読み込み時にエラーにする
        let instance_pre = engine.linker().instantiate_pre(&module).map_err(|e| {
            AegisError::PluginRuntime(format!(
                "The module imports a function the host does not provide ({}). Plugins may only \
                 import the `host` module (docs/plugin_abi_specification.md)",
                e
            ))
        })?;
        engine.check_fits_pool(&manifest, &module)?;

        Ok(Self {
            manifest,
            engine,
            module,
            instance_pre,
            services: services.into(),
            wasm_digest: sha2::Sha256::digest(wasm_bytes).into(),
        })
    }

    /// Initializes an isolated Store / Instance per invocation (Zero-Trust & memory safety)
    async fn instantiate_with_state(
        &self,
        host_state: PluginHostState,
    ) -> Result<(Store<PluginHostState>, Instance)> {
        let mut store = Store::new(self.engine.engine(), host_state);
        store.limiter(|state| &mut state.limits);

        store
            .set_fuel(self.manifest.resource_limits.max_fuel_units)
            .map_err(|e| AegisError::ResourceLimitExceeded(e.to_string()))?;

        let instance = self
            .instance_pre
            .instantiate_async(&mut store)
            .await
            .map_err(|e| AegisError::PluginRuntime(format!("Instantiation failed: {}", e)))?;

        if let Ok(initialize) = instance.get_typed_func::<(), ()>(&mut store, "_initialize") {
            self.with_timeout("_initialize", initialize.call_async(&mut store, ()))
                .await?;
        }

        Ok((store, instance))
    }

    /// `execution_timeout_ms`（最低 50ms）以内に終わらなければ `ResourceLimitExceeded`
    async fn with_timeout<T>(
        &self,
        export: &str,
        call: impl std::future::Future<Output = wasmtime::Result<T>>,
    ) -> Result<T> {
        let timeout_ms = self.manifest.resource_limits.execution_timeout_ms.max(50);
        let duration = std::time::Duration::from_millis(timeout_ms);
        match tokio::time::timeout(duration, call).await {
            Ok(res) => res
                .map_err(|e| AegisError::PluginRuntime(format!("Hook '{}' error: {}", export, e))),
            Err(_) => Err(AegisError::ResourceLimitExceeded(format!(
                "Plugin '{}' exceeded timeout limit of {}ms",
                self.manifest.name, timeout_ms
            ))),
        }
    }

    /// ゲストメモリに文字列・データを安全に書き込む
    async fn write_to_guest(
        store: &mut Store<PluginHostState>,
        instance: &Instance,
        data: &[u8],
    ) -> Result<(i32, i32)> {
        let memory = instance.get_memory(&mut *store, "memory").ok_or_else(|| {
            AegisError::PluginRuntime("Plugin missing 'memory' export".to_string())
        })?;

        // ゲスト側のメモリアロケータを呼び出す（allocate(len) -> ptr）
        let alloc_func: TypedFunc<i32, i32> = instance
            .get_typed_func(&mut *store, "allocate")
            .map_err(|_| {
                AegisError::PluginRuntime("Plugin missing 'allocate' export".to_string())
            })?;

        let ptr = alloc_func
            .call_async(&mut *store, data.len() as i32)
            .await
            .map_err(|e| AegisError::PluginRuntime(format!("Guest allocate() failed: {}", e)))?;

        memory
            .write(&mut *store, ptr as usize, data)
            .map_err(|e| AegisError::PluginRuntime(format!("Memory write failed: {}", e)))?;

        Ok((ptr, data.len() as i32))
    }

    /// ゲストメモリからデータを読み取る
    fn read_from_guest(
        store: &mut Store<PluginHostState>,
        instance: &Instance,
        ptr: i32,
        len: i32,
    ) -> Result<Vec<u8>> {
        let memory = instance.get_memory(&mut *store, "memory").ok_or_else(|| {
            AegisError::PluginRuntime("Plugin missing 'memory' export".to_string())
        })?;

        // ゲストが返す `ptr` / `len` は信用しない。確保の前に、負の値・上限・ゲストの線形メモリの範囲を確かめる
        // （`len` は最大 2 GiB になり得て、先に確保するとホストが確保の失敗で落ちる）
        let in_range = ptr >= 0
            && len >= 0
            && len as usize <= MAX_GUEST_OUTPUT
            && (ptr as usize)
                .checked_add(len as usize)
                .is_some_and(|end| end <= memory.data_size(&*store));
        if !in_range {
            return Err(AegisError::PluginRuntime(format!(
                "Memory read failed: the plugin returned an invalid range (ptr={ptr}, len={len})"
            )));
        }
        let mut buffer = vec![0u8; len as usize];
        memory
            .read(&mut *store, ptr as usize, &mut buffer)
            .map_err(|e| AegisError::PluginRuntime(format!("Memory read failed: {}", e)))?;

        Ok(buffer)
    }

    /// Wasm module export names
    pub fn exports(&self) -> Vec<String> {
        self.module
            .exports()
            .map(|e| e.name().to_string())
            .collect()
    }

    /// Invokes a hook at a low level, capturing fuel consumption, timing, and logs.
    pub async fn call_hook_raw(
        &self,
        hook: &str,
        export: &str,
        input: &[u8],
    ) -> Result<HookInvocationResult> {
        Ok(self.call_hook_traced(hook, export, input).await?.0)
    }

    /// `call_hook_raw` と、その呼び出しでプラグインが触れたホストの外の状態
    async fn call_hook_traced(
        &self,
        hook: &str,
        export: &str,
        input: &[u8],
    ) -> Result<(HookInvocationResult, HostUsage)> {
        let logs_arc = Arc::new(Mutex::new(Vec::new()));
        let host_state = PluginHostState::new(self.manifest.clone(), self.services.clone())
            .with_log_collector(logs_arc.clone());
        let usage_arc = host_state.usage.clone();
        host_state.guard().check_hook(hook)?;

        let _slot = self.engine.acquire_slot().await;
        let (mut store, instance) = self.instantiate_with_state(host_state).await?;
        let base_fuel = self.manifest.resource_limits.max_fuel_units;
        let additional_fuel =
            (input.len() as u64).saturating_mul(self.engine.fuel_per_input_byte());
        let initial_fuel = base_fuel.saturating_add(additional_fuel);
        store
            .set_fuel(initial_fuel)
            .map_err(|e| AegisError::ResourceLimitExceeded(e.to_string()))?;

        let Ok(func) = instance.get_typed_func::<(i32, i32), i64>(&mut store, export) else {
            let logs = logs_arc.lock().map(|l| l.clone()).unwrap_or_default();
            let result = HookInvocationResult {
                output: None,
                fuel_consumed: 0,
                duration_ms: 0.0,
                logs,
            };
            return Ok((result, HostUsage::default()));
        };

        let (ptr, len) = Self::write_to_guest(&mut store, &instance, input).await?;

        let start = std::time::Instant::now();
        let packed_res = self
            .with_timeout(export, func.call_async(&mut store, (ptr, len)))
            .await?;
        let duration = start.elapsed();

        let remaining_fuel = store.get_fuel().unwrap_or(0);
        let fuel_consumed = initial_fuel.saturating_sub(remaining_fuel);

        let res_ptr = (packed_res >> 32) as i32;
        let res_len = (packed_res & 0xFFFF_FFFF) as i32;
        let output = if res_len <= 0 {
            None
        } else {
            Some(Self::read_from_guest(
                &mut store, &instance, res_ptr, res_len,
            )?)
        };

        let logs = logs_arc.lock().map(|l| l.clone()).unwrap_or_default();
        let usage = usage_arc.lock().map(|u| u.clone()).unwrap_or_default();

        let result = HookInvocationResult {
            output,
            fuel_consumed,
            duration_ms: duration.as_secs_f64() * 1000.0,
            logs,
        };
        Ok((result, usage))
    }

    /// Calls `export` with `input` as JSON in a fresh instance, under the manifest's timeout.
    /// Returns the JSON the guest wrote back, or `None` when the module does not export the
    /// function or returned nothing (length 0), meaning "unchanged".
    async fn call_hook(&self, hook: &str, export: &str, input: &[u8]) -> Result<Option<Vec<u8>>> {
        let res = self.call_hook_raw(hook, export, input).await?;
        Ok(res.output)
    }
}

/// Reads the JSON object a hook returned (`on_before_save`, `on_render_page`,
/// `on_user_authenticated`). Its top-level keys are applied over `input`, so a plugin may return
/// only the fields it changed and fields it does not know about stay as they were. A hook that may
/// refuse (`refusable`) returns `{"error": "<message>"}` to refuse (`abi::write_error_to_host` in
/// the SDK).
fn parse_object_output<T: serde::Serialize + serde::de::DeserializeOwned>(
    plugin: &str,
    type_name: &str,
    input: &T,
    out_bytes: &[u8],
    refusable: bool,
) -> Result<T> {
    let changes = parse_changes(plugin, type_name, out_bytes, refusable)?;
    apply_changes(type_name, to_value(type_name, input)?, changes)
}

fn to_value<T: serde::Serialize>(type_name: &str, value: &T) -> Result<serde_json::Value> {
    serde_json::to_value(value)
        .map_err(|e| AegisError::Serialization(format!("Invalid {} returned: {}", type_name, e)))
}

/// The top-level keys a hook returned (see `parse_object_output`)
fn parse_changes(
    plugin: &str,
    type_name: &str,
    out_bytes: &[u8],
    refusable: bool,
) -> Result<serde_json::Map<String, serde_json::Value>> {
    let invalid = |e: serde_json::Error| {
        AegisError::Serialization(format!("Invalid {} returned: {}", type_name, e))
    };
    let value: serde_json::Value = serde_json::from_slice(out_bytes).map_err(invalid)?;
    if refusable {
        if let Some(error) = value.get("error") {
            let message = error
                .as_str()
                .map(str::to_string)
                .unwrap_or_else(|| error.to_string());
            return Err(AegisError::PluginRejected(format!(
                "{}: {}",
                plugin, message
            )));
        }
    }
    let serde_json::Value::Object(changes) = value else {
        return Err(AegisError::Serialization(format!(
            "Invalid {} returned: expected a JSON object",
            type_name
        )));
    };
    Ok(changes)
}

/// Applies `changes` over `base` (the input as JSON) key by key
fn apply_changes<T: serde::de::DeserializeOwned>(
    type_name: &str,
    mut base: serde_json::Value,
    changes: serde_json::Map<String, serde_json::Value>,
) -> Result<T> {
    if let Some(fields) = base.as_object_mut() {
        fields.extend(changes);
    }
    serde_json::from_value(base)
        .map_err(|e| AegisError::Serialization(format!("Invalid {} returned: {}", type_name, e)))
}

/// `render-blocks` の結果 `{"html": [string | null, ...]}`（`{"error": ...}` は失敗）
fn parse_rendered_blocks(out: &[u8]) -> Result<Vec<Option<String>>> {
    #[derive(serde::Deserialize)]
    struct Rendered {
        #[serde(default)]
        html: Vec<Option<String>>,
        #[serde(default)]
        error: Option<serde_json::Value>,
    }
    let rendered: Rendered = serde_json::from_slice(out).map_err(|e| {
        AegisError::Serialization(format!("Invalid render-blocks result returned: {}", e))
    })?;
    if let Some(error) = rendered.error {
        let message = error
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| error.to_string());
        return Err(AegisError::PluginRuntime(message));
    }
    Ok(rendered.html)
}

/// `on-render-page` のコンテキストのうち、プラグインが `render_page.input` で宣言しなかった
/// 重いフィールド。呼び出しの間だけホストが預かる（コピーせず `mem::take` で移す）。
/// プラグインにはそれぞれ空の値が渡り、プラグインが返した値は `restore` で捨てて元に戻す
#[derive(Default)]
struct HeldRenderFields {
    content_html: Option<String>,
    fields: Option<std::collections::HashMap<String, serde_json::Value>>,
    relations: Option<std::collections::HashMap<String, serde_json::Value>>,
    items: Option<Vec<aegis_core::ContentSummary>>,
    related_articles: Option<Vec<aegis_core::ContentSummary>>,
    prev_article: Option<Option<aegis_core::ContentSummary>>,
    next_article: Option<Option<aegis_core::ContentSummary>>,
    comments: Option<Option<aegis_core::CommentSection>>,
}

impl HeldRenderFields {
    /// `keep(フィールド名)` が偽の重いフィールドを `ctx` から預かる。
    /// 預かったものがある `ctx` にもう一度 `take` したときは、あとに預かったものを先に `restore` する
    fn take(ctx: &mut PageRenderContext, keep: impl Fn(&str) -> bool) -> Self {
        let mut held = Self::default();
        if !keep("content_html") {
            held.content_html = Some(std::mem::take(&mut ctx.content_html));
        }
        if !keep("fields") {
            held.fields = Some(std::mem::take(&mut ctx.fields));
        }
        if !keep("relations") {
            held.relations = Some(std::mem::take(&mut ctx.relations));
        }
        if !keep("items") {
            held.items = Some(std::mem::take(&mut ctx.items));
        }
        if !keep("related_articles") {
            held.related_articles = Some(std::mem::take(&mut ctx.related_articles));
        }
        if !keep("prev_article") {
            held.prev_article = Some(ctx.prev_article.take());
        }
        if !keep("next_article") {
            held.next_article = Some(ctx.next_article.take());
        }
        if !keep("comments") {
            held.comments = Some(ctx.comments.take());
        }
        held
    }

    fn restore(self, ctx: &mut PageRenderContext) {
        if let Some(v) = self.content_html {
            ctx.content_html = v;
        }
        if let Some(v) = self.fields {
            ctx.fields = v;
        }
        if let Some(v) = self.relations {
            ctx.relations = v;
        }
        if let Some(v) = self.items {
            ctx.items = v;
        }
        if let Some(v) = self.related_articles {
            ctx.related_articles = v;
        }
        if let Some(v) = self.prev_article {
            ctx.prev_article = v;
        }
        if let Some(v) = self.next_article {
            ctx.next_article = v;
        }
        if let Some(v) = self.comments {
            ctx.comments = v;
        }
    }
}

fn to_json<T: serde::Serialize>(value: &T) -> Result<Vec<u8>> {
    serde_json::to_vec(value).map_err(|e| AegisError::Serialization(e.to_string()))
}

#[async_trait]
impl AegisPlugin for WasmPluginInstance {
    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }

    async fn on_before_save(&self, post: PostContext) -> Result<PostContext> {
        match self
            .call_hook("on-before-save", "on_before_save", &to_json(&post)?)
            .await?
        {
            Some(out) => parse_object_output(&self.manifest.name, "PostContext", &post, &out, true),
            None => Ok(post),
        }
    }

    async fn transform_content_ast(&self, blocks: Vec<BlockNode>) -> Result<Vec<BlockNode>> {
        match self
            .call_hook(
                "transform-content-ast",
                "transform_content_ast",
                &to_json(&blocks)?,
            )
            .await?
        {
            Some(out) => serde_json::from_slice(&out).map_err(|e| {
                AegisError::Serialization(format!("Invalid BlockNode array returned: {}", e))
            }),
            None => Ok(blocks),
        }
    }

    async fn render_blocks(&self, blocks: Vec<BlockNode>) -> Result<Vec<Option<String>>> {
        let input = to_json(&serde_json::json!({ "blocks": blocks }))?;
        match self
            .call_hook("render-blocks", "render_blocks", &input)
            .await?
        {
            Some(out) => parse_rendered_blocks(&out),
            None => Ok(Vec::new()),
        }
    }

    async fn on_render_page(&self, mut ctx: PageRenderContext) -> Result<PageRenderContext> {
        const TYPE: &str = "PageRenderContext";
        // 宣言していない重いフィールドは、渡さず（空にして）あとで元に戻す
        let held = HeldRenderFields::take(&mut ctx, |f| self.manifest.wants_render_input(f));
        let input = to_json(&ctx)?;

        // 出力が入力の JSON だけで決まる呼び出しは、結果を覚えて次から Wasm を呼ばない
        // （result_cache.rs）。覚えた結果は入力から変わったキーだけ
        let cache = self.engine.render_cache();
        let key = cache.enabled().then(|| {
            ResultCache::key(
                &self.manifest.name,
                &self.manifest.version,
                &self.wasm_digest,
                &input,
            )
        });
        let setting = |k: &str| self.services.0.plugin_setting(&self.manifest.name, k);
        if let Some(hit) = key.as_ref().and_then(|key| cache.get(key, setting)) {
            // 変わるキーの重いフィールドだけを残して JSON との往復を小さくする
            let kept = HeldRenderFields::take(&mut ctx, |f| hit.changes.contains_key(f));
            let base = to_value(TYPE, &ctx)?;
            let mut ctx = apply_changes::<PageRenderContext>(TYPE, base, hit.changes.clone())?;
            kept.restore(&mut ctx);
            held.restore(&mut ctx);
            return Ok(ctx);
        }

        let (res, usage) = self
            .call_hook_traced("on-render-page", "on_render_page", &input)
            .await?;
        let changes = match res.output {
            Some(out) => parse_changes(&self.manifest.name, TYPE, &out, false)?,
            None => serde_json::Map::new(),
        };
        let base = to_value(TYPE, &ctx)?;
        if let Some(key) = key.filter(|_| !usage.impure) {
            let delta = changes
                .iter()
                .filter(|(k, v)| base.get(k.as_str()) != Some(*v))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            cache.insert(key, CachedResult::new(delta, usage.config_reads));
        }
        let mut ctx = apply_changes::<PageRenderContext>(TYPE, base, changes)?;
        held.restore(&mut ctx);
        Ok(ctx)
    }

    async fn calculate_order(&self, ctx: OrderContext) -> Result<OrderContext> {
        match self
            .call_hook("calculate-order", "calculate_order", &to_json(&ctx)?)
            .await?
        {
            Some(out) => parse_object_output(&self.manifest.name, "OrderContext", &ctx, &out, true),
            None => Ok(ctx),
        }
    }

    async fn on_order_status_changed(&self, change: OrderStatusChange) -> Result<()> {
        let out = self
            .call_hook(
                "on-order-status-changed",
                "on_order_status_changed",
                &to_json(&change)?,
            )
            .await?;
        // 通知の結果は使わない。`{"error": ...}` だけを失敗として扱う
        if let Some(out) = out {
            if let Ok(serde_json::Value::Object(body)) = serde_json::from_slice(&out) {
                if let Some(error) = body.get("error") {
                    return Err(AegisError::PluginRuntime(format!(
                        "{}: {}",
                        self.manifest.name,
                        error
                            .as_str()
                            .map(str::to_string)
                            .unwrap_or_else(|| error.to_string())
                    )));
                }
            }
        }
        Ok(())
    }

    async fn on_content_published(&self, content: PublishedContent) -> Result<()> {
        let out = self
            .call_hook(
                "on-content-published",
                "on_content_published",
                &to_json(&content)?,
            )
            .await?;
        // 通知の結果は使わない。`{"error": ...}` だけを失敗として扱う
        if let Some(out) = out {
            if let Ok(serde_json::Value::Object(body)) = serde_json::from_slice(&out) {
                if let Some(error) = body.get("error") {
                    return Err(AegisError::PluginRuntime(format!(
                        "{}: {}",
                        self.manifest.name,
                        error
                            .as_str()
                            .map(str::to_string)
                            .unwrap_or_else(|| error.to_string())
                    )));
                }
            }
        }
        Ok(())
    }

    async fn check_comment(&self, comment: CommentSubmission) -> Result<CommentVerdict> {
        match self
            .call_hook("check-comment", "check_comment", &to_json(&comment)?)
            .await?
        {
            Some(out) => parse_verdict_output(&self.manifest.name, &out),
            None => Ok(CommentVerdict::Allow),
        }
    }

    async fn send_notification(
        &self,
        message: NotificationMessage,
    ) -> std::result::Result<Delivered, SendError> {
        let input = to_json(&message).map_err(|e| SendError::permanent(e.to_string()))?;
        let out = self
            .call_hook("send-notification", "send_notification", &input)
            .await
            .map_err(|e| match e {
                // フックを宣言していない: 何度呼んでも同じ
                AegisError::PermissionDenied(_) => SendError::permanent(e.to_string()),
                // タイムアウト・トラップなど: 送り先の一時的な不調かもしれないので再試行する
                other => SendError::temporary(other.to_string()),
            })?;
        parse_delivery_output(&self.manifest.name, out.as_deref())
    }

    async fn translate(
        &self,
        request: TranslateRequest,
    ) -> std::result::Result<TranslateResponse, TranslateError> {
        let input = to_json(&request).map_err(|e| TranslateError::permanent(e.to_string()))?;
        let out = self
            .call_hook("translate", "translate", &input)
            .await
            .map_err(|e| match e {
                AegisError::PermissionDenied(_) => TranslateError::permanent(e.to_string()),
                other => TranslateError::temporary(other.to_string()),
            })?;
        parse_translate_output(&self.manifest.name, out.as_deref())
    }

    async fn on_user_authenticated(&self, ctx: UserAuthContext) -> Result<UserAuthContext> {
        match self
            .call_hook(
                "on-user-authenticated",
                "on_user_authenticated",
                &to_json(&ctx)?,
            )
            .await?
        {
            Some(out) => {
                parse_object_output(&self.manifest.name, "UserAuthContext", &ctx, &out, true)
            }
            None => Ok(ctx),
        }
    }
}

/// `check_comment` の返り値: `{"verdict": "allow" | "hold" | "spam", "reason": ...}`。
/// 何も無い・`verdict` の無いオブジェクトは `allow`、`{"error": "..."}` は投稿を断る
fn parse_verdict_output(plugin: &str, out: &[u8]) -> Result<CommentVerdict> {
    let invalid = |e: String| {
        AegisError::Serialization(format!(
            "Invalid CommentVerdict returned by {}: {}",
            plugin, e
        ))
    };
    let value: serde_json::Value =
        serde_json::from_slice(out).map_err(|e| invalid(e.to_string()))?;
    let serde_json::Value::Object(body) = &value else {
        return Err(invalid("expected a JSON object".to_string()));
    };
    if let Some(error) = body.get("error") {
        return Err(AegisError::PluginRejected(
            error
                .as_str()
                .map(str::to_string)
                .unwrap_or_else(|| error.to_string()),
        ));
    }
    if !body.contains_key("verdict") {
        return Ok(CommentVerdict::Allow);
    }
    serde_json::from_value(value).map_err(|e| invalid(e.to_string()))
}

/// `translate` の返り値: `{"segments": [{"id", "text"}]}`、失敗は
/// `{"error": "...", "permanent": true|false}`。何も返さない（フック未実装）のは失敗
fn parse_translate_output(
    plugin: &str,
    out: Option<&[u8]>,
) -> std::result::Result<TranslateResponse, TranslateError> {
    let Some(out) = out else {
        return Err(TranslateError::permanent(format!(
            "{plugin}: the plugin returned nothing from translate"
        )));
    };
    let value: serde_json::Value = serde_json::from_slice(out).map_err(|e| {
        TranslateError::permanent(format!("{plugin}: invalid translate output: {e}"))
    })?;
    if let Some(error) = value.get("error") {
        let message = format!(
            "{}: {}",
            plugin,
            error
                .as_str()
                .map(str::to_string)
                .unwrap_or_else(|| error.to_string())
        );
        let permanent = value
            .get("permanent")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        return Err(TranslateError { message, permanent });
    }
    serde_json::from_value(value)
        .map_err(|e| TranslateError::permanent(format!("{plugin}: invalid translate output: {e}")))
}

/// `send_notification` の返り値: 何も無い（0）なら送信済み、`{"skipped": true}` なら扱わない通知、
/// `{"error": "...", "permanent": true|false}` なら失敗
fn parse_delivery_output(
    plugin: &str,
    out: Option<&[u8]>,
) -> std::result::Result<Delivered, SendError> {
    let Some(out) = out else {
        return Ok(Delivered::Sent);
    };
    let Ok(serde_json::Value::Object(body)) = serde_json::from_slice(out) else {
        return Ok(Delivered::Sent);
    };
    if let Some(error) = body.get("error") {
        let message = format!(
            "{}: {}",
            plugin,
            error
                .as_str()
                .map(str::to_string)
                .unwrap_or_else(|| error.to_string())
        );
        let permanent = body
            .get("permanent")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        return Err(SendError { message, permanent });
    }
    if body.get("skipped").and_then(|v| v.as_bool()) == Some(true) {
        return Ok(Delivered::Skipped);
    }
    Ok(Delivered::Sent)
}

#[cfg(test)]
mod delivery_output_tests {
    use super::*;

    #[test]
    fn parses_the_render_blocks_result() {
        assert_eq!(
            parse_rendered_blocks(br#"{"html": ["<p>a</p>", null]}"#).unwrap(),
            vec![Some("<p>a</p>".to_string()), None]
        );
        assert!(parse_rendered_blocks(b"{}").unwrap().is_empty());
        assert!(parse_rendered_blocks(br#"{"error": "boom"}"#).is_err());
        assert!(parse_rendered_blocks(b"[1]").is_err());
    }

    #[test]
    fn parses_the_check_comment_result() {
        assert_eq!(
            parse_verdict_output("p", b"{}").unwrap(),
            CommentVerdict::Allow
        );
        assert_eq!(
            parse_verdict_output("p", br#"{"verdict":"spam","reason":"listed"}"#).unwrap(),
            CommentVerdict::Spam {
                reason: Some("listed".to_string())
            }
        );
        assert!(matches!(
            parse_verdict_output("p", br#"{"error":"No links, please"}"#),
            Err(AegisError::PluginRejected(m)) if m == "No links, please"
        ));
        assert!(parse_verdict_output("p", br#"{"verdict":"maybe"}"#).is_err());
        assert!(parse_verdict_output("p", b"[]").is_err());
    }

    #[test]
    fn parses_the_translate_result() {
        let ok =
            parse_translate_output("p", Some(br#"{"segments":[{"id":"a","text":"b"}]}"#)).unwrap();
        assert_eq!(ok.segments.len(), 1);
        assert_eq!(ok.segments[0].text, "b");
        assert_eq!(
            parse_translate_output("p", Some(br#"{"error":"429","permanent":false}"#)),
            Err(TranslateError::temporary("p: 429"))
        );
        assert_eq!(
            parse_translate_output("p", Some(br#"{"error":"bad key","permanent":true}"#)),
            Err(TranslateError::permanent("p: bad key"))
        );
        assert!(parse_translate_output("p", None).unwrap_err().permanent);
        assert!(
            parse_translate_output("p", Some(b"[1]"))
                .unwrap_err()
                .permanent
        );
    }

    #[test]
    fn parses_the_send_notification_result() {
        assert_eq!(parse_delivery_output("p", None), Ok(Delivered::Sent));
        assert_eq!(
            parse_delivery_output("p", Some(br#"{"skipped":true}"#)),
            Ok(Delivered::Skipped)
        );
        assert_eq!(
            parse_delivery_output("p", Some(br#"{"error":"429 slow down"}"#)),
            Err(SendError::temporary("p: 429 slow down"))
        );
        assert_eq!(
            parse_delivery_output("p", Some(br#"{"error":"bad token","permanent":true}"#)),
            Err(SendError::permanent("p: bad token"))
        );
    }
}
