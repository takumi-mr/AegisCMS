//! `aegis-server plugin dev <dir>`: Wasm プラグインの開発・テスト用サーバー。
//!
//! データベース・管理者ログイン・外部ネットワークを必要とせず、
//! プラグイン単体（`plugin.manifest.json` と `plugin.wasm`）を即座に検証・デバッグできます。
//!
//! 主な機能:
//! - Wasmtime サンドボックス上でのフック関数の直接実行 (`POST /__dev/api/invoke`)
//! - Fuel（CPU命令数）・実行時間（ms）・Wasm ログ（`host.log`）の収集と可視化
//! - KVS / HTTP / 設定値（`config_get`）のモックと、KV変更・送信HTTPリクエストの追跡
//! - フロントエンド系フック（`on-render-page`, `render-blocks`, `transform-content-ast`）の HTML ライブプレビュー (`POST /__dev/api/preview`)
//! - プラグインソースコードの自動ビルド（Rust / AssemblyScript / TinyGo）とホットリロード (`GET /__dev/version`)
//! - Plugin Builder UI（React 19 + Vite）との連携用 REST API

use std::collections::{BTreeMap, HashMap};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, SystemTime};

use aegis_core::{PluginManifest, Result as AegisResult};
use aegis_runtime::{
    HostServices, HttpRequest, HttpResponse, PluginLogEntry, PluginServices, WasmEngine,
    WasmPluginInstance,
};
use anyhow::{bail, Context};
use async_trait::async_trait;
use axum::extract::{Path as UrlPath, Query, Request, State};
use axum::http::{header, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::watch;

/// `aegis-server plugin dev` のコマンドライン引数
#[derive(clap::Args, Debug, Clone)]
pub struct DevArgs {
    /// プラグインのディレクトリ（plugin.manifest.json と plugin.wasm を含む）
    pub dir: PathBuf,
    /// バインド先ホストアドレス
    #[arg(short = 'H', long, default_value = "127.0.0.1")]
    pub host: String,
    /// 待ち受けポート番号
    #[arg(short, long, default_value_t = 8091)]
    pub port: u16,
    /// 自動ビルドコマンド（省略時は Cargo.toml や package.json から自動検出）
    #[arg(long)]
    pub build_command: Option<String>,
}

/// 書き込み・更新 API で要求するセキュリティヘッダー
const WRITE_HEADER: &str = "x-aegis-dev";
/// 読み書きを許可するファイルの最大サイズ（4 MiB）
const MAX_FILE_BYTES: usize = 4 << 20;
/// ホットリロード用のロングポーリング最大待機時間
const LONG_POLL_TIMEOUT: Duration = Duration::from_secs(25);
/// ファイル変更監視間隔
const WATCH_INTERVAL: Duration = Duration::from_millis(300);

/// モック HTTP 通信ルール
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MockHttpRule {
    /// URL パターン（例: `https://api.slack.com/*` または `*`）
    pub url_pattern: String,
    /// 返却する HTTP ステータスコード
    pub status: u16,
    /// 返却するレスポンスボディ
    pub body: String,
    /// 返却する HTTP ヘッダー
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
}

/// 開発サーバー専用のモックホストサービス
#[derive(Clone, Default)]
pub struct DevHostServices {
    /// KVS の現時点でのストアデータ
    pub kv: Arc<Mutex<HashMap<String, String>>>,
    /// フック実行中に変更（書き込み）された KVS のキーバリュー差分
    pub kv_mutations: Arc<Mutex<HashMap<String, String>>>,
    /// モック HTTP レスポンス設定
    pub mock_http_rules: Arc<Mutex<Vec<MockHttpRule>>>,
    /// フック実行中にプラグインが送信した HTTP リクエスト一覧
    pub captured_http_requests: Arc<Mutex<Vec<HttpRequest>>>,
    /// プラグイン設定値（config_get で参照されるキーバリュー）
    pub settings: Arc<RwLock<HashMap<String, String>>>,
}

impl DevHostServices {
    pub fn new() -> Self {
        Self {
            kv: Arc::new(Mutex::new(HashMap::new())),
            kv_mutations: Arc::new(Mutex::new(HashMap::new())),
            mock_http_rules: Arc::new(Mutex::new(Vec::new())),
            captured_http_requests: Arc::new(Mutex::new(Vec::new())),
            settings: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    /// 各フック呼び出し前のリセット
    pub fn reset_session(&self) {
        if let Ok(mut mutations) = self.kv_mutations.lock() {
            mutations.clear();
        }
        if let Ok(mut requests) = self.captured_http_requests.lock() {
            requests.clear();
        }
    }
}

#[async_trait]
impl HostServices for DevHostServices {
    async fn kv_get(&self, key: &str) -> AegisResult<Option<String>> {
        let kv = self
            .kv
            .lock()
            .map_err(|_| aegis_core::AegisError::Internal("KV store mutex poisoned".to_string()))?;
        Ok(kv.get(key).cloned())
    }

    async fn kv_set(&self, key: &str, value: &str) -> AegisResult<()> {
        if let Ok(mut kv) = self.kv.lock() {
            kv.insert(key.to_string(), value.to_string());
        }
        if let Ok(mut mutations) = self.kv_mutations.lock() {
            mutations.insert(key.to_string(), value.to_string());
        }
        Ok(())
    }

    async fn http_fetch(&self, _plugin: &str, request: HttpRequest) -> AegisResult<HttpResponse> {
        if let Ok(mut reqs) = self.captured_http_requests.lock() {
            reqs.push(request.clone());
        }

        // モックルールと URL を突き合わせ
        if let Ok(rules) = self.mock_http_rules.lock() {
            for rule in rules.iter() {
                if pattern_matches(&rule.url_pattern, &request.url) {
                    return Ok(HttpResponse {
                        status: rule.status,
                        headers: rule.headers.clone(),
                        body: rule.body.clone(),
                    });
                }
            }
        }

        // マッチするモックルールが無い場合は既定で 200 OK の空 JSON
        Ok(HttpResponse {
            status: 200,
            headers: BTreeMap::new(),
            body: "{}".to_string(),
        })
    }

    fn plugin_setting(&self, _plugin: &str, key: &str) -> Option<String> {
        self.settings.read().ok().and_then(|s| s.get(key).cloned())
    }
}

/// 単純なワイルドカードパターンマッチング (`*` を許容)
fn pattern_matches(pattern: &str, url: &str) -> bool {
    if pattern == "*" {
        return true;
    }
    if let Some(prefix) = pattern.strip_suffix('*') {
        url.starts_with(prefix)
    } else {
        pattern == url
    }
}

/// 自動ビルド状態
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct BuildStatus {
    pub is_building: bool,
    pub last_error: Option<String>,
    pub last_built_at: Option<u64>,
    pub command: Option<String>,
    /// 自動検出した Rust のビルドコマンドのとき、成功したら成果物を `entrypoint` にコピーする
    /// （`--build-command` やマニフェストの `dev.build_command` は、コマンド自身が `entrypoint` を作る）
    #[serde(skip)]
    pub copy_rust_artifact: bool,
}

/// 開発サーバーの共有状態
#[derive(Clone)]
struct DevState {
    dir: PathBuf,
    engine: WasmEngine,
    version: watch::Receiver<u64>,
    loopback: bool,
    host_services: DevHostServices,
    build_status: Arc<RwLock<BuildStatus>>,
}

/// Rust プラグインの自動ビルドコマンド。成果物は `copy_rust_artifact` が `entrypoint` にコピーする
const RUST_BUILD_COMMAND: &str = "cargo build --target wasm32-unknown-unknown --release";

/// マニフェストの `entrypoint`（既定 `plugin.wasm`）の置き場所。ディレクトリの外を指すものは認めない
fn entrypoint_path(dir: &Path, manifest: &Value) -> Option<PathBuf> {
    let entrypoint = manifest
        .get("entrypoint")
        .and_then(Value::as_str)
        .unwrap_or("plugin.wasm");
    let relative = Path::new(entrypoint);
    let inside = relative
        .components()
        .all(|c| matches!(c, std::path::Component::Normal(_)));
    (inside && relative.components().next().is_some()).then(|| dir.join(relative))
}

/// `cargo metadata` の結果から、`manifest_path` のパッケージの cdylib の成果物（リリース）の場所を求める
fn rust_artifact_path(metadata: &Value, manifest_path: &Path) -> Option<PathBuf> {
    let target_dir = metadata.get("target_directory")?.as_str()?;
    let package = metadata.get("packages")?.as_array()?.iter().find(|p| {
        p.get("manifest_path")
            .and_then(Value::as_str)
            .map(Path::new)
            == Some(manifest_path)
    })?;
    let lib = package.get("targets")?.as_array()?.iter().find(|t| {
        t.get("crate_types")
            .and_then(Value::as_array)
            .is_some_and(|types| types.iter().any(|ty| ty == "cdylib"))
    })?;
    let name = lib.get("name")?.as_str()?.replace('-', "_");
    Some(
        Path::new(target_dir)
            .join("wasm32-unknown-unknown")
            .join("release")
            .join(format!("{}.wasm", name)),
    )
}

/// ビルドした Rust の成果物（`target/` の下）を `entrypoint` にコピーする。
/// 開発サーバーが読むのは `entrypoint` だけなので、これが無いと再ビルドしても表示が変わらない
async fn copy_rust_artifact(dir: &Path) -> Result<(), String> {
    let manifest: Value = std::fs::read(dir.join("plugin.manifest.json"))
        .map_err(|e| format!("Cannot read plugin.manifest.json: {}", e))
        .and_then(|b| serde_json::from_slice(&b).map_err(|e| e.to_string()))?;
    let entrypoint = entrypoint_path(dir, &manifest).ok_or_else(|| {
        "The manifest 'entrypoint' must be a path inside the plugin directory".to_string()
    })?;
    let output = tokio::process::Command::new("cargo")
        .args(["metadata", "--format-version", "1", "--no-deps"])
        .current_dir(dir)
        .output()
        .await
        .map_err(|e| format!("Failed to run 'cargo metadata': {}", e))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    let metadata: Value = serde_json::from_slice(&output.stdout).map_err(|e| e.to_string())?;
    let artifact = rust_artifact_path(&metadata, &dir.join("Cargo.toml")).ok_or_else(|| {
        "Cargo.toml has no cdylib target (set crate-type = [\"cdylib\"] under [lib])".to_string()
    })?;
    std::fs::copy(&artifact, &entrypoint)
        .map(|_| ())
        .map_err(|e| {
            format!(
                "Cannot copy {} to {}: {}",
                artifact.display(),
                entrypoint.display(),
                e
            )
        })
}

/// プラグインディレクトリからビルドコマンドを自動検出
fn detect_build_command(dir: &Path) -> Option<String> {
    // 1. plugin.manifest.json の "dev": { "build_command": "..." }
    if let Ok(manifest_bytes) = std::fs::read(dir.join("plugin.manifest.json")) {
        if let Ok(val) = serde_json::from_slice::<Value>(&manifest_bytes) {
            if let Some(cmd) = val
                .get("dev")
                .and_then(|d| d.get("build_command"))
                .and_then(|c| c.as_str())
            {
                return Some(cmd.to_string());
            }
        }
    }
    // 2. Cargo.toml (Rust プラグイン)。リリースビルドにするのは、Fuel（命令数）を本番と同じ条件で測るため
    if dir.join("Cargo.toml").is_file() {
        return Some(RUST_BUILD_COMMAND.to_string());
    }
    // 3. package.json (AssemblyScript プラグイン)
    if dir.join("package.json").is_file() {
        if let Ok(pkg_bytes) = std::fs::read(dir.join("package.json")) {
            if let Ok(val) = serde_json::from_slice::<Value>(&pkg_bytes) {
                if val.get("scripts").and_then(|s| s.get("asbuild")).is_some() {
                    return Some("npm run asbuild".to_string());
                }
                if val.get("scripts").and_then(|s| s.get("build")).is_some() {
                    return Some("npm run build".to_string());
                }
            }
        }
    }
    None
}

/// ビルドコマンドの非同期実行
async fn trigger_build(
    dir: PathBuf,
    cmd_str: String,
    status: Arc<RwLock<BuildStatus>>,
) -> Result<(), String> {
    {
        let mut st = status.write().map_err(|e| e.to_string())?;
        st.is_building = true;
        st.command = Some(cmd_str.clone());
    }

    #[cfg(target_os = "windows")]
    let output_res = tokio::process::Command::new("cmd")
        .args(["/C", &cmd_str])
        .current_dir(&dir)
        .output()
        .await;

    #[cfg(not(target_os = "windows"))]
    let output_res = tokio::process::Command::new("sh")
        .args(["-c", &cmd_str])
        .current_dir(&dir)
        .output()
        .await;

    let mut outcome: Result<(), String> = match output_res {
        Ok(output) if output.status.success() => Ok(()),
        Ok(output) => {
            let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
            let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
            Err(if !stderr.is_empty() { stderr } else { stdout })
        }
        Err(e) => Err(format!("Failed to execute '{}': {}", cmd_str, e)),
    };
    // ビルドが通ったら成果物を entrypoint に置く（ロックを握ったまま待たない）
    let copy = status.read().map(|s| s.copy_rust_artifact).unwrap_or(false);
    if outcome.is_ok() && copy {
        outcome = copy_rust_artifact(&dir).await;
    }

    let mut st = status.write().map_err(|e| e.to_string())?;
    st.is_building = false;
    st.last_built_at = Some(current_timestamp_millis());
    st.last_error = outcome.as_ref().err().cloned();
    outcome
}

/// `plugin dev` サーバーの起動
pub async fn run(args: DevArgs) -> anyhow::Result<()> {
    let dir = args
        .dir
        .canonicalize()
        .with_context(|| format!("Plugin directory not found: {}", args.dir.display()))?;

    let manifest_path = dir.join("plugin.manifest.json");
    if !manifest_path.is_file() {
        bail!(
            "{} has no plugin.manifest.json (is it an AegisCMS plugin directory?)",
            dir.display()
        );
    }

    let loopback = is_loopback_host(&args.host);
    let engine = WasmEngine::new()?;
    let host_services = DevHostServices::new();

    let detected_cmd = args
        .build_command
        .clone()
        .or_else(|| detect_build_command(&dir));
    // 自動検出した Rust のコマンドのときだけ、成果物を entrypoint にコピーする
    let copy_rust_artifact =
        detected_cmd.as_deref() == Some(RUST_BUILD_COMMAND) && args.build_command.is_none();
    let build_status = Arc::new(RwLock::new(BuildStatus {
        is_building: false,
        last_error: None,
        last_built_at: None,
        command: detected_cmd.clone(),
        copy_rust_artifact,
    }));

    let (version_tx, version_rx) = watch::channel(current_timestamp_millis());

    // ファイル変更監視タスク（Wasm やマニフェスト、ソースコード等の更新を検知して通知・ビルド）
    let watch_dir = dir.clone();
    let watch_status = build_status.clone();
    let watch_tx = version_tx.clone();
    tokio::spawn(async move {
        let (mut last_any, mut last_source) = scan_mtimes(&watch_dir);
        loop {
            tokio::time::sleep(WATCH_INTERVAL).await;
            let (any, source) = scan_mtimes(&watch_dir);
            // ソースファイルが新しくなったときだけビルドする。ビルドが `plugin.wasm` を書き換えても
            // （ソースより新しくなる）、もう一度ビルドしない
            if source > last_source {
                last_source = source;
                let cmd_to_run = watch_status.read().ok().and_then(|s| s.command.clone());
                if let Some(cmd) = cmd_to_run {
                    let _ = trigger_build(watch_dir.clone(), cmd, watch_status.clone()).await;
                }
            }
            if any > last_any {
                last_any = any;
                let _ = watch_tx.send(current_timestamp_millis());
            }
        }
    });

    let state = DevState {
        dir: dir.clone(),
        engine,
        version: version_rx,
        loopback,
        host_services,
        build_status,
    };

    let app = Router::new()
        .route("/", get(welcome_page))
        .route("/__dev/version", get(version_handler))
        .route("/__dev/api/plugin", get(api_plugin_info))
        .route("/__dev/api/fixtures", get(api_fixtures))
        .route("/__dev/api/invoke", post(api_invoke_hook))
        .route("/__dev/api/preview", post(api_generate_preview))
        .route("/__dev/api/build", post(api_trigger_build))
        .route("/__dev/api/files", get(api_files_list))
        .route(
            "/__dev/api/files/{*path}",
            get(api_read_file)
                .put(api_write_file)
                .delete(api_delete_file),
        )
        .layer(middleware::from_fn_with_state(
            state.clone(),
            guard_middleware,
        ))
        .with_state(state);

    let addr: SocketAddr = format!("{}:{}", args.host, args.port).parse()?;
    println!("--------------------------------------------------");
    println!("  AegisCMS Plugin Development Server");
    println!("  Plugin:  {}", dir.display());
    if let Some(ref cmd) = detected_cmd {
        println!("  Build:   {}", cmd);
    }
    println!("  Listen:  http://{}", addr);
    println!("  API:     http://{}/__dev/api/plugin", addr);
    println!("--------------------------------------------------");

    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}

fn current_timestamp_millis() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

/// 監視するフォルダーの変更時刻（ミリ秒）。`(どのファイルでも最新, ソースファイルの最新)`。
/// `target/` と `node_modules/` は見ない
fn scan_mtimes(dir: &Path) -> (u64, u64) {
    let mut any = 0;
    let mut source = 0;

    for entry in walkdir::WalkDir::new(dir)
        .max_depth(5)
        .into_iter()
        .filter_entry(|e| {
            e.depth() == 0 || !matches!(e.file_name().to_str(), Some("target" | "node_modules"))
        })
        .filter_map(std::result::Result::ok)
    {
        let path = entry.path();
        let Some(modified) = path.metadata().ok().and_then(|m| m.modified().ok()) else {
            continue;
        };
        let millis = modified
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        any = any.max(millis);
        if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|ext| matches!(ext, "rs" | "ts" | "js" | "go" | "wat"))
        {
            source = source.max(millis);
        }
    }
    (any, source)
}

fn is_loopback_host(host: &str) -> bool {
    let name = if let Some(rest) = host.strip_prefix('[') {
        rest.split(']').next().unwrap_or("")
    } else {
        host.split(':').next().unwrap_or("")
    };
    matches!(name, "localhost" | "127.0.0.1" | "::1")
}

// ---------------------------------------------------------------------------
// セキュリティガード・ミドルウェア
// ---------------------------------------------------------------------------

async fn guard_middleware(State(state): State<DevState>, req: Request, next: Next) -> Response {
    // ほかのサイトのページからの要求は受けない（CORS を許可しない）。ビルダーの画面は同じオリジン
    //（または `Host` を保つ Vite のプロキシ）から呼ぶので、プリフライトは要らない
    if req.method() == Method::OPTIONS {
        return (
            StatusCode::FORBIDDEN,
            "Cross-origin requests are not allowed",
        )
            .into_response();
    }

    // DNS リバインディング防止
    if state.loopback {
        let host = req
            .headers()
            .get(header::HOST)
            .and_then(|h| h.to_str().ok())
            .unwrap_or("");
        if !is_loopback_host(host) {
            return (StatusCode::FORBIDDEN, "Unexpected Host header").into_response();
        }
    }

    let mutating = !matches!(*req.method(), Method::GET | Method::HEAD);
    if mutating {
        // ほかのサイトのページから送られた書き込みを断る（`Origin` が開発サーバー自身でなければ 403）。
        // ファイルの書き込みとビルドを組み合わせると、開発者の PC でコードを実行できてしまう
        let header_str = |name: header::HeaderName| {
            req.headers()
                .get(name)
                .and_then(|v| v.to_str().ok())
                .map(str::to_string)
        };
        if !aegis_core::dev_guard::is_same_origin_write(
            header_str(header::ORIGIN).as_deref(),
            header_str(header::HOST).as_deref(),
        ) {
            return (
                StatusCode::FORBIDDEN,
                "Cross-origin requests are not allowed",
            )
                .into_response();
        }
        // ミューテーションリクエストのヘッダー検証
        if !req.headers().contains_key(WRITE_HEADER) {
            return (
                StatusCode::FORBIDDEN,
                format!("Missing {WRITE_HEADER} header"),
            )
                .into_response();
        }
        // ループバック以外で待ち受けているときは、ファイルの書き込み・削除とビルド（コードの実行）を
        // 受けない（ネットワークの誰からでも開発者の PC でコードを実行できてしまう）
        let path = req.uri().path();
        if !state.loopback && (path == "/__dev/api/build" || path.starts_with("/__dev/api/files/"))
        {
            return (
                StatusCode::FORBIDDEN,
                "Editing and building are only available when listening on a loopback address",
            )
                .into_response();
        }
    }

    next.run(req).await
}

// ---------------------------------------------------------------------------
// API ハンドラ
// ---------------------------------------------------------------------------

async fn welcome_page(State(state): State<DevState>) -> Html<String> {
    let manifest_res = std::fs::read_to_string(state.dir.join("plugin.manifest.json"));
    let manifest: Value = manifest_res
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| json!({}));

    let name = manifest
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown-plugin");
    let version = manifest
        .get("version")
        .and_then(|v| v.as_str())
        .unwrap_or("0.0.0");

    Html(format!(
        r#"<!DOCTYPE html>
<html>
<head>
    <meta charset="utf-8">
    <title>AegisCMS Plugin Dev - {name}</title>
    <style>
        body {{ font-family: system-ui, -apple-system, sans-serif; line-height: 1.6; max-width: 800px; margin: 40px auto; padding: 0 20px; color: #24292f; }}
        h1 {{ border-bottom: 2px solid #eaeef2; padding-bottom: 12px; }}
        pre {{ background: #f6f8fa; padding: 16px; border-radius: 6px; overflow-x: auto; }}
        code {{ font-family: ui-monospace, SFMono-Regular, monospace; }}
        .badge {{ display: inline-block; padding: 4px 8px; border-radius: 4px; font-weight: 600; background: #ddf4ff; color: #0969da; }}
        ul {{ padding-left: 20px; }}
        li {{ margin-bottom: 8px; }}
    </style>
</head>
<body>
    <h1>AegisCMS Plugin Development Server</h1>
    <p>Target: <span class="badge">{name} v{version}</span></p>
    <h3>Available Endpoints</h3>
    <ul>
        <li><code>GET /__dev/api/plugin</code> - プラグインメタデータ、ケイパビリティ、エクスポート一覧、ビルド状態</li>
        <li><code>GET /__dev/api/fixtures</code> - 各フック検証用の標準モックデータプリセット</li>
        <li><code>POST /__dev/api/invoke</code> - フックの直接実行（ログ、Fuel、実行時間、KV/HTTPキャプチャ）</li>
        <li><code>POST /__dev/api/preview</code> - フロントエンド系フックの HTML プレビュー合成</li>
        <li><code>POST /__dev/api/build</code> - 手動ビルド実行トリガー</li>
        <li><code>GET /__dev/version</code> - ホットリロード用ロングポーリング</li>
        <li><code>GET /__dev/api/files</code> - プラグインファイル一覧</li>
    </ul>
</body>
</html>"#
    ))
}

#[derive(Deserialize)]
struct VersionQuery {
    since: Option<u64>,
}

async fn version_handler(
    State(mut state): State<DevState>,
    Query(query): Query<VersionQuery>,
) -> Json<Value> {
    let current = *state.version.borrow();
    if let Some(since) = query.since {
        if current > since {
            return Json(json!({ "version": current }));
        }
        // ロングポーリング待機
        let _ = tokio::time::timeout(LONG_POLL_TIMEOUT, async {
            while state.version.changed().await.is_ok() {
                let v = *state.version.borrow();
                if v > since {
                    return;
                }
            }
        })
        .await;
    }
    Json(json!({ "version": *state.version.borrow() }))
}

/// `GET /__dev/api/plugin`
async fn api_plugin_info(
    State(state): State<DevState>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let manifest_bytes = std::fs::read(state.dir.join("plugin.manifest.json"))
        .map_err(|e| (StatusCode::NOT_FOUND, format!("Manifest not found: {e}")))?;
    let manifest: PluginManifest = serde_json::from_slice(&manifest_bytes).map_err(|e| {
        (
            StatusCode::BAD_REQUEST,
            format!("Invalid manifest JSON: {e}"),
        )
    })?;

    let wasm_file = state.dir.join(&manifest.entrypoint);
    let (wasm_exists, wasm_size, exports) = if wasm_file.is_file() {
        let bytes = std::fs::read(&wasm_file).map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Failed to read Wasm: {e}"),
            )
        })?;
        let size = bytes.len();
        let plugin_services: PluginServices = PluginServices(Arc::new(state.host_services.clone()));
        match WasmPluginInstance::from_bytes(
            state.engine,
            manifest.clone(),
            &bytes,
            plugin_services,
        ) {
            Ok(inst) => (true, size, inst.exports()),
            Err(_) => (true, size, Vec::new()),
        }
    } else {
        (false, 0, Vec::new())
    };

    let build_status = state
        .build_status
        .read()
        .map(|s| s.clone())
        .unwrap_or_default();

    Ok(Json(json!({
        "manifest": manifest,
        "entrypoint": manifest.entrypoint,
        "wasm_exists": wasm_exists,
        "wasm_size_bytes": wasm_size,
        "exports": exports,
        "build_status": build_status,
        "updated_at": current_timestamp_millis(),
    })))
}

/// `GET /__dev/api/fixtures`
///
/// フックごとの標準の入力。ホストがフックに渡す JSON そのもの（`aegis-core` / `aegis-ast` の型。
/// `test_fixtures_match_the_hook_input_types` が型への読み込みを検査する）
async fn api_fixtures() -> Json<Value> {
    Json(fixtures())
}

fn fixtures() -> Value {
    json!({
        "on-before-save": {
            "id": "post-sample-1",
            "title": "Welcome to AegisCMS",
            "slug": "welcome-to-aegiscms",
            "author_id": "user-admin",
            "blocks_json": "[{\"name\":\"core/paragraph\",\"attributes\":{},\"text\":\"Hello!\"}]"
        },
        "transform-content-ast": [
            {
                "name": "core/heading",
                "attributes": { "level": 2 },
                "text": "Getting started"
            },
            {
                "name": "core/paragraph",
                "attributes": {},
                "text": "This is a paragraph with a **bold** word and a [link](https://example.org/)."
            },
            {
                "name": "core/code",
                "attributes": { "language": "rust" },
                "text": "fn main() {\n    println!(\"Hello Aegis!\");\n}"
            }
        ],
        "render-blocks": {
            "blocks": [
                {
                    "name": "official-blocks/button",
                    "attributes": { "label": "Get Started", "url": "https://example.com" }
                },
                {
                    "name": "official-blocks/link-card",
                    "attributes": { "url": "https://example.com/docs", "title": "Read the docs" }
                }
            ]
        },
        "on-render-page": {
            "site_title": "My Aegis Site",
            "site_description": "A site built on AegisCMS",
            "template": "article.html",
            "content_type": "article",
            "title": "Getting Started with AegisCMS",
            "slug": "getting-started",
            "content_html": "<p>Welcome to our new site built on AegisCMS.</p>\n<h2 id=\"install\">Install</h2>\n<p>Download the binary and start the server.</p>\n<pre><code class=\"language-bash\">aegis-server serve\ncurl http://127.0.0.1:8080/\n</code></pre>\n<h2 id=\"write\">Write</h2>\n<p>Open <a href=\"https://example.org/docs\">the docs</a> and write your first article.</p>\n<h2 id=\"publish\">Publish</h2>\n<p>Press the publish button.</p>",
            "content_length": 401,
            "author": "Takumi",
            "published_at": "2026-11-01T09:00:00Z",
            "updated_at": "2026-11-01T09:00:00Z",
            "fields": {},
            "relations": {},
            "items": [],
            "related_articles": [],
            "extra_css": "",
            "extra_head": "",
            "theme_vars": {}
        },
        "calculate-order": {
            "currency": "JPY",
            "lines": [
                {
                    "product_id": "prod-1",
                    "slug": "aegis-t-shirt",
                    "title": "Aegis T-Shirt",
                    "unit_price": 3000,
                    "quantity": 2,
                    "line_total": 6000
                }
            ],
            "adjustments": [],
            "subtotal": 6000,
            "total": 6000,
            "customer_email": "customer@example.com",
            "customer_name": "Taro Yamada",
            "shipping_address": {
                "name": "Taro Yamada",
                "postal_code": "100-0001",
                "region": "Tokyo",
                "city": "Chiyoda",
                "line1": "1-1 Chiyoda",
                "country": "JP"
            },
            "coupon_code": "WELCOME10"
        },
        "on-order-status-changed": {
            "order": {
                "order_id": "ord-2026-001",
                "order_number": "A-1001",
                "currency": "JPY",
                "lines": [
                    {
                        "product_id": "prod-1",
                        "slug": "aegis-t-shirt",
                        "title": "Aegis T-Shirt",
                        "unit_price": 3000,
                        "quantity": 2,
                        "line_total": 6000
                    }
                ],
                "adjustments": [],
                "subtotal": 6000,
                "total": 6000,
                "customer_email": "customer@example.com",
                "customer_name": "Taro Yamada",
                "status": "paid"
            },
            "from_status": "pending_payment",
            "to_status": "paid",
            "occurred_at": "2026-11-01T09:00:00Z"
        },
        "on-content-published": {
            "id": "post-sample-1",
            "content_type": "article",
            "title": "New Features Released",
            "slug": "new-features-released",
            "published_at": "2026-11-01T09:00:00Z",
            "author_id": "user-admin",
            "fields": {}
        },
        "check-comment": {
            "content_type": "article",
            "content_id": "post-sample-1",
            "content_title": "New Features Released",
            "content_slug": "new-features-released",
            "parent_id": null,
            "author_name": "Friendly Reader",
            "author_email": "reader@example.com",
            "body": "Thanks for this amazing article!",
            "ip": "192.168.1.1",
            "user_agent": "Mozilla/5.0",
            "status": "pending"
        },
        "send-notification": {
            "kind": "order.paid",
            "recipient": { "type": "person", "email": "customer@example.com", "name": "Taro Yamada" },
            "subject": "We received your payment",
            "body": "Thank you for your order A-1001.",
            "data": { "order_number": "A-1001" }
        },
        "translate": {
            "source_locale": "en",
            "target_locale": "ja",
            "segments": [
                { "id": "title", "text": "Hello, world", "format": "plain" },
                { "id": "b0", "text": "A <strong>bold</strong> claim.", "format": "html" }
            ]
        },
        "on-user-authenticated": {
            "provider": "oidc",
            "user_id": "user-123",
            "email": "takumi@example.com",
            "display_name": "Takumi",
            "role": "viewer",
            "metadata": { "groups": ["staff"] }
        }
    })
}

/// フック実行リクエスト
#[derive(Deserialize)]
struct InvokeRequest {
    /// 呼び出すフック名（例: "on-before-save"）
    hook: String,
    /// エクスポート関数名（省略時はフック名のハイフンをアンダースコアに変換）
    export: Option<String>,
    /// フックへの入力データ（任意の JSON または文字列）
    input: Value,
    /// 実行時の動的設定値
    #[serde(default)]
    config: HashMap<String, String>,
    /// 実行前の KV 初期データ
    #[serde(default)]
    kv: HashMap<String, String>,
    /// モック HTTP ルール
    #[serde(default)]
    mock_http: Vec<MockHttpRule>,
}

/// フック実行レスポンス
#[derive(Serialize)]
struct InvokeResponse {
    success: bool,
    output: Option<Value>,
    raw_output: Option<String>,
    error: Option<String>,
    fuel_consumed: u64,
    duration_ms: f64,
    logs: Vec<PluginLogEntry>,
    kv_mutations: HashMap<String, String>,
    http_requests: Vec<HttpRequest>,
}

/// `POST /__dev/api/invoke`
async fn api_invoke_hook(
    State(state): State<DevState>,
    Json(payload): Json<InvokeRequest>,
) -> Result<Json<InvokeResponse>, (StatusCode, String)> {
    let manifest_bytes = std::fs::read(state.dir.join("plugin.manifest.json"))
        .map_err(|e| (StatusCode::NOT_FOUND, format!("Manifest not found: {e}")))?;
    let manifest: PluginManifest = serde_json::from_slice(&manifest_bytes).map_err(|e| {
        (
            StatusCode::BAD_REQUEST,
            format!("Invalid manifest JSON: {e}"),
        )
    })?;

    let wasm_file = state.dir.join(&manifest.entrypoint);
    if !wasm_file.is_file() {
        return Err((
            StatusCode::NOT_FOUND,
            format!("Wasm binary not found: {}", wasm_file.display()),
        ));
    }

    let wasm_bytes = std::fs::read(&wasm_file).map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Failed to read Wasm: {e}"),
        )
    })?;

    // セッション状態（KV・HTTPモック・設定）の初期化
    state.host_services.reset_session();
    if let Ok(mut kv_store) = state.host_services.kv.lock() {
        kv_store.clear();
        for (k, v) in payload.kv {
            let full_key = if manifest.capabilities.storage.is_some() {
                // 本番と同じく、キーの接頭辞はプラグインの名前（`kv_namespace` は自己申告なので使わない）
                format!("{}:{}", manifest.name, k)
            } else {
                k
            };
            kv_store.insert(full_key, v);
        }
    }
    if let Ok(mut settings) = state.host_services.settings.write() {
        *settings = payload.config;
    }
    if let Ok(mut rules) = state.host_services.mock_http_rules.lock() {
        *rules = payload.mock_http;
    }

    let plugin_services: PluginServices = PluginServices(Arc::new(state.host_services.clone()));
    let instance = match WasmPluginInstance::from_bytes(
        state.engine,
        manifest.clone(),
        &wasm_bytes,
        plugin_services,
    ) {
        Ok(inst) => inst,
        Err(e) => {
            return Ok(Json(InvokeResponse {
                success: false,
                output: None,
                raw_output: None,
                error: Some(format!("Module initialization failed: {e}")),
                fuel_consumed: 0,
                duration_ms: 0.0,
                logs: Vec::new(),
                kv_mutations: HashMap::new(),
                http_requests: Vec::new(),
            }));
        }
    };

    let export_name = payload
        .export
        .unwrap_or_else(|| payload.hook.replace('-', "_"));

    // 入力データのバイナリ化
    let input_bytes = match payload.input {
        Value::String(s) => s.into_bytes(),
        other => serde_json::to_vec(&other).unwrap_or_default(),
    };

    let raw_res = instance
        .call_hook_raw(&payload.hook, &export_name, &input_bytes)
        .await;

    let (mutations, requests) = {
        let m = state
            .host_services
            .kv_mutations
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default();
        let r = state
            .host_services
            .captured_http_requests
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default();
        (m, r)
    };

    match raw_res {
        Ok(details) => {
            let raw_str = details
                .output
                .as_ref()
                .map(|b| String::from_utf8_lossy(b).into_owned());
            let json_val: Option<Value> = details
                .output
                .as_ref()
                .and_then(|b| serde_json::from_slice(b).ok());

            Ok(Json(InvokeResponse {
                success: true,
                output: json_val,
                raw_output: raw_str,
                error: None,
                fuel_consumed: details.fuel_consumed,
                duration_ms: details.duration_ms,
                logs: details.logs,
                kv_mutations: mutations,
                http_requests: requests,
            }))
        }
        Err(e) => Ok(Json(InvokeResponse {
            success: false,
            output: None,
            raw_output: None,
            error: Some(e.to_string()),
            fuel_consumed: 0,
            duration_ms: 0.0,
            logs: Vec::new(),
            kv_mutations: mutations,
            http_requests: requests,
        })),
    }
}

// ---------------------------------------------------------------------------
// プレビュー生成 & ビルドトリガー API
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct PreviewRequest {
    hook: String,
    output: Value,
}

#[derive(Serialize)]
struct PreviewResponse {
    html: String,
}

/// `POST /__dev/api/preview`
async fn api_generate_preview(
    State(state): State<DevState>,
    Json(payload): Json<PreviewRequest>,
) -> Json<PreviewResponse> {
    // スクリプトの検査は、本物のホストと同じ（マニフェストの宣言と照合する）
    let manifest = std::fs::read(state.dir.join("plugin.manifest.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<PluginManifest>(&bytes).ok());
    let html = render_preview_document(&payload.hook, &payload.output, manifest.as_ref());
    Json(PreviewResponse { html })
}

/// フック実行結果から完全なプレビュー HTML を生成。`on-render-page` のスクリプトは、本物のホストと同じに
/// 検査する（`manifest` が無ければ、宣言のない扱い）: HTML の断片の `<script>` と `on*` 属性は取り除き、
/// `scripts`（構造化した注入）は `capabilities.csp.script_domains` / `inline_scripts` と照合してタグにする。
/// 捨てたものは、プレビューの先頭に理由を出す
fn render_preview_document(
    hook: &str,
    output: &Value,
    manifest: Option<&PluginManifest>,
) -> String {
    let mut title = "Plugin Live Preview".to_string();
    let mut extra_head = String::new();
    let mut extra_css = String::new();
    let mut extra_js = String::new();
    let mut body_content = String::new();

    match hook {
        "on-render-page" => {
            if let Some(obj) = output.as_object() {
                if let Some(t) = obj.get("site_title").and_then(|v| v.as_str()) {
                    title = t.to_string();
                }
                if let Some(h) = obj.get("extra_head").and_then(|v| v.as_str()) {
                    extra_head.push_str(&aegis_runtime::scripts::strip_scripts(h));
                }
                let scripts: Vec<aegis_core::InjectedScript> = obj
                    .get("scripts")
                    .and_then(|v| serde_json::from_value(v.clone()).ok())
                    .unwrap_or_default();
                if !scripts.is_empty() {
                    let default_manifest = PluginManifest::default();
                    let injected = aegis_runtime::scripts::render_script_tags(
                        manifest.unwrap_or(&default_manifest),
                        &scripts,
                    );
                    if !extra_head.is_empty() && !extra_head.ends_with('\n') {
                        extra_head.push('\n');
                    }
                    extra_head.push_str(&injected.html);
                    for reason in &injected.rejected {
                        body_content.push_str(&format!(
                            "<p class=\"empty-notice\">A script was dropped: {}</p>",
                            reason
                                .replace('&', "&amp;")
                                .replace('<', "&lt;")
                                .replace('>', "&gt;")
                        ));
                    }
                }
                if let Some(c) = obj.get("extra_css").and_then(|v| v.as_str()) {
                    extra_css.push_str(c);
                }
                if let Some(j) = obj.get("extra_js").and_then(|v| v.as_str()) {
                    extra_js.push_str(j);
                }
                // The hook returns the page context: its body is `content_html`, with what the
                // plugin put in the `prepend_content`/`append_content` slots around it
                let text = |key: &str| obj.get(key).and_then(|v| v.as_str()).unwrap_or_default();
                body_content.push_str(&aegis_runtime::scripts::strip_scripts(text(
                    "prepend_content",
                )));
                body_content.push_str(text("content_html"));
                body_content.push_str(&aegis_runtime::scripts::strip_scripts(text(
                    "append_content",
                )));
                if let Some(items) = obj.get("items").and_then(|v| v.as_array()) {
                    for item in items {
                        if let Some(html) = item.get("html").and_then(|v| v.as_str()) {
                            body_content.push_str(html);
                        } else if let Some(item_title) = item.get("title").and_then(|v| v.as_str())
                        {
                            body_content.push_str(&format!("<h2>{}</h2>", item_title));
                        }
                    }
                }
            }
        }
        "render-blocks" => {
            // The hook answers `{"html": ["<div>…</div>", null, …]}` (null: not rendered by this plugin)
            let list = output.get("html").unwrap_or(output);
            if let Some(html_list) = list.as_array() {
                body_content.push_str("<div class=\"rendered-blocks\">");
                for item in html_list {
                    if let Some(html) = item.as_str() {
                        body_content.push_str("<div class=\"block-item\">");
                        body_content.push_str(html);
                        body_content.push_str("</div>");
                    }
                }
                body_content.push_str("</div>");
            }
        }
        "transform-content-ast" => {
            if let Ok(blocks) = serde_json::from_value::<Vec<aegis_ast::BlockNode>>(output.clone())
            {
                body_content.push_str(&aegis_ast::HtmlRenderer::render_nodes(&blocks));
            } else {
                body_content.push_str(&format!(
                    "<pre><code>{}</code></pre>",
                    serde_json::to_string_pretty(output).unwrap_or_default()
                ));
            }
        }
        _ => {
            body_content.push_str(&format!(
                "<div class=\"preview-card\"><h3>Hook Output: {}</h3><pre><code>{}</code></pre></div>",
                hook,
                serde_json::to_string_pretty(output).unwrap_or_default()
            ));
        }
    }

    if body_content.is_empty() {
        body_content = "<p class=\"empty-notice\">No content generated by plugin.</p>".to_string();
    }

    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
    <meta charset="utf-8">
    <meta name="viewport" content="width=device-width, initial-scale=1.0">
    <title>{title}</title>
    <style>
        :root {{
            --font-sans: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, Helvetica, Arial, sans-serif;
            --color-bg: #ffffff;
            --color-text: #24292f;
            --color-primary: #0969da;
            --color-border: #d0d7de;
        }}
        body {{
            font-family: var(--font-sans);
            color: var(--color-text);
            background-color: var(--color-bg);
            line-height: 1.6;
            margin: 0;
            padding: 32px 24px;
            max-width: 800px;
            margin-left: auto;
            margin-right: auto;
        }}
        h1, h2, h3, h4 {{ color: #1f2328; margin-top: 1.5em; margin-bottom: 0.5em; }}
        pre {{ background: #f6f8fa; padding: 14px; border-radius: 6px; overflow-x: auto; border: 1px solid var(--color-border); }}
        code {{ font-family: ui-monospace, SFMono-Regular, monospace; font-size: 13px; }}
        img {{ max-width: 100%; height: auto; }}
        .rendered-blocks {{ display: flex; flex-direction: column; gap: 16px; margin: 20px 0; }}
        .preview-card {{ border: 1px solid var(--color-border); border-radius: 8px; padding: 20px; background: #f6f8fa; }}
        .empty-notice {{ color: #6e7781; font-style: italic; text-align: center; margin: 40px 0; }}
    </style>
    <style>{extra_css}</style>
    {extra_head}
</head>
<body>
    <article>
        {body_content}
    </article>
    <script>{extra_js}</script>
</body>
</html>"#
    )
}

/// `POST /__dev/api/build`
async fn api_trigger_build(
    State(state): State<DevState>,
) -> Result<Json<BuildStatus>, (StatusCode, String)> {
    let cmd = {
        let st = state
            .build_status
            .read()
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        st.command.clone()
    };

    if let Some(cmd_str) = cmd {
        let _ = trigger_build(state.dir.clone(), cmd_str, state.build_status.clone()).await;
    }

    let st = state
        .build_status
        .read()
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .clone();
    Ok(Json(st))
}

// ---------------------------------------------------------------------------
// ファイル操作 API
// ---------------------------------------------------------------------------

#[derive(Serialize)]
struct FileItem {
    path: String,
    size: u64,
    is_dir: bool,
}

fn resolve_safe_path(dir: &Path, rel: &str) -> Result<PathBuf, (StatusCode, String)> {
    let rel_clean = rel.trim_start_matches(['/', '\\']);
    if rel_clean.contains("..") {
        return Err((
            StatusCode::BAD_REQUEST,
            "Path traversal forbidden".to_string(),
        ));
    }
    let target = dir.join(rel_clean);
    let mut existing = target.as_path();
    while !existing.exists() {
        existing = existing
            .parent()
            .ok_or_else(|| (StatusCode::BAD_REQUEST, "Invalid path".to_string()))?;
    }
    let real = existing
        .canonicalize()
        .map_err(|e| (StatusCode::BAD_REQUEST, format!("Invalid path: {e}")))?;
    if !real.starts_with(dir) {
        return Err((
            StatusCode::BAD_REQUEST,
            "Path leaves plugin directory".to_string(),
        ));
    }
    Ok(target)
}

/// `GET /__dev/api/files`
async fn api_files_list(
    State(state): State<DevState>,
) -> Result<Json<Vec<FileItem>>, (StatusCode, String)> {
    let mut items = Vec::new();
    for entry in walkdir::WalkDir::new(&state.dir)
        .max_depth(5)
        .into_iter()
        .filter_map(std::result::Result::ok)
    {
        let path = entry.path();
        if path == state.dir {
            continue;
        }
        if let Ok(rel) = path.strip_prefix(&state.dir) {
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            let is_dir = entry.file_type().is_dir();
            let size = if is_dir {
                0
            } else {
                entry.metadata().map(|m| m.len()).unwrap_or(0)
            };
            items.push(FileItem {
                path: rel_str,
                size,
                is_dir,
            });
        }
    }
    items.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(Json(items))
}

/// `GET /__dev/api/files/{*path}`
async fn api_read_file(
    State(state): State<DevState>,
    UrlPath(rel): UrlPath<String>,
) -> Result<Json<Value>, (StatusCode, String)> {
    let path = resolve_safe_path(&state.dir, &rel)?;
    let bytes = std::fs::read(&path).map_err(|e| (StatusCode::NOT_FOUND, format!("{rel}: {e}")))?;
    if bytes.len() > MAX_FILE_BYTES {
        return Err((
            StatusCode::PAYLOAD_TOO_LARGE,
            "File is too large".to_string(),
        ));
    }
    let content = String::from_utf8(bytes).map_err(|_| {
        (
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "File is not UTF-8 text".to_string(),
        )
    })?;
    Ok(Json(json!({ "path": rel, "content": content })))
}

#[derive(Deserialize)]
struct WriteFilePayload {
    content: String,
}

/// `PUT /__dev/api/files/{*path}`
async fn api_write_file(
    State(state): State<DevState>,
    UrlPath(rel): UrlPath<String>,
    Json(payload): Json<WriteFilePayload>,
) -> Result<StatusCode, (StatusCode, String)> {
    let path = resolve_safe_path(&state.dir, &rel)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Failed to create parent dirs: {e}"),
            )
        })?;
    }
    std::fs::write(&path, payload.content.as_bytes()).map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Failed to write file: {e}"),
        )
    })?;
    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /__dev/api/files/{*path}`
async fn api_delete_file(
    State(state): State<DevState>,
    UrlPath(rel): UrlPath<String>,
) -> Result<StatusCode, (StatusCode, String)> {
    let path = resolve_safe_path(&state.dir, &rel)?;
    if path.is_file() {
        std::fs::remove_file(&path).map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Failed to delete file: {e}"),
            )
        })?;
    }
    Ok(StatusCode::NO_CONTENT)
}

// ---------------------------------------------------------------------------
// テスト
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    #[test]
    fn test_scan_mtimes_separates_sources_and_ignores_build_output() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::create_dir_all(dir.join("target/release")).unwrap();
        std::fs::write(dir.join("src/lib.rs"), "// source").unwrap();
        std::fs::write(dir.join("plugin.wasm"), "wasm").unwrap();
        let (any, source) = scan_mtimes(dir);
        assert!(source > 0 && any >= source);

        // A newer plugin.wasm (what a build writes) moves `any` but not `source`
        std::thread::sleep(std::time::Duration::from_millis(30));
        std::fs::write(dir.join("plugin.wasm"), "wasm v2").unwrap();
        let (any2, source2) = scan_mtimes(dir);
        assert!(any2 > any);
        assert_eq!(source2, source);

        // Files under target/ are never looked at
        std::thread::sleep(std::time::Duration::from_millis(30));
        std::fs::write(dir.join("target/release/out.rs"), "// artifact").unwrap();
        assert_eq!(scan_mtimes(dir), (any2, source2));

        // A new edit of the source moves both
        std::thread::sleep(std::time::Duration::from_millis(30));
        std::fs::write(dir.join("src/lib.rs"), "// edited").unwrap();
        let (any3, source3) = scan_mtimes(dir);
        assert!(source3 > source2 && any3 == source3);
    }

    #[test]
    fn test_entrypoint_must_stay_inside_the_plugin_directory() {
        let dir = Path::new("/plugins/demo");
        let path = |entry: serde_json::Value| {
            entrypoint_path(dir, &serde_json::json!({ "entrypoint": entry }))
        };
        assert_eq!(
            path(serde_json::json!("plugin.wasm")),
            Some(dir.join("plugin.wasm"))
        );
        assert_eq!(
            path(serde_json::json!("build/out.wasm")),
            Some(dir.join("build/out.wasm"))
        );
        assert_eq!(path(serde_json::json!("../evil.wasm")), None);
        assert_eq!(path(serde_json::json!("/etc/evil.wasm")), None);
        assert_eq!(path(serde_json::json!("")), None);
        // Without an entrypoint the default applies
        assert_eq!(
            entrypoint_path(dir, &serde_json::json!({})),
            Some(dir.join("plugin.wasm"))
        );
    }

    #[test]
    fn test_rust_artifact_is_found_from_cargo_metadata() {
        let metadata = serde_json::json!({
            "target_directory": "/work/target",
            "packages": [
                { "manifest_path": "/work/plugins/other/Cargo.toml",
                  "targets": [{ "name": "other", "crate_types": ["cdylib"] }] },
                { "manifest_path": "/work/plugins/my-plugin/Cargo.toml",
                  "targets": [{ "name": "my-plugin", "crate_types": ["cdylib", "rlib"] }] }
            ]
        });
        assert_eq!(
            rust_artifact_path(&metadata, Path::new("/work/plugins/my-plugin/Cargo.toml")),
            Some(PathBuf::from(
                "/work/target/wasm32-unknown-unknown/release/my_plugin.wasm"
            ))
        );
        // No such package, or no cdylib target
        assert_eq!(
            rust_artifact_path(&metadata, Path::new("/work/plugins/none/Cargo.toml")),
            None
        );
        let rlib_only = serde_json::json!({
            "target_directory": "/t",
            "packages": [{ "manifest_path": "/p/Cargo.toml",
                           "targets": [{ "name": "p", "crate_types": ["rlib"] }] }]
        });
        assert_eq!(
            rust_artifact_path(&rlib_only, Path::new("/p/Cargo.toml")),
            None
        );
    }

    use super::*;
    use axum::body::{to_bytes, Body};
    use axum::http::Request;
    use tower::ServiceExt;

    fn setup_test_plugin_dir() -> tempfile::TempDir {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("my-test-plugin");
        std::fs::create_dir_all(&dir).unwrap();

        let manifest = r#"{
            "name": "my-test-plugin",
            "version": "1.0.0",
            "entrypoint": "plugin.wasm",
            "capabilities": {
                "hooks": ["on-before-save"]
            },
            "resource_limits": {
                "max_memory_mb": 16,
                "max_fuel_units": 100000,
                "execution_timeout_ms": 250
            }
        }"#;
        std::fs::write(dir.join("plugin.manifest.json"), manifest).unwrap();

        let wat = r#"
        (module
            (import "host" "log" (func $log (param i32 i32 i32)))
            (memory (export "memory") 1)
            (data (i32.const 256) "{\"title\":\"Dev server transformed\"}")
            (data (i32.const 512) "Plugin log emitted")
            (func (export "allocate") (param $len i32) (result i32)
                i32.const 16
            )
            (func (export "on_before_save") (param $ptr i32) (param $len i32) (result i64)
                (call $log (i32.const 1) (i32.const 512) (i32.const 18))
                (i64.or
                    (i64.shl (i64.const 256) (i64.const 32))
                    (i64.const 34)
                )
            )
        )
        "#;
        let wasm = wat::parse_str(wat).unwrap();
        std::fs::write(dir.join("plugin.wasm"), wasm).unwrap();

        tmp
    }

    fn create_test_router(dir: PathBuf) -> Router {
        create_test_router_on(dir, true)
    }

    fn create_test_router_on(dir: PathBuf, loopback: bool) -> Router {
        let engine = WasmEngine::new().unwrap();
        let host_services = DevHostServices::new();
        let (_tx, rx) = watch::channel(0);
        let build_status = Arc::new(RwLock::new(BuildStatus::default()));
        let state = DevState {
            dir,
            engine,
            version: rx,
            loopback,
            host_services,
            build_status,
        };

        test_router(state)
    }

    /// 開発サーバーと同じ経路を持つ、テスト用のルーター
    fn test_router(state: DevState) -> Router {
        Router::new()
            .route("/", get(welcome_page))
            .route("/__dev/version", get(version_handler))
            .route("/__dev/api/plugin", get(api_plugin_info))
            .route("/__dev/api/fixtures", get(api_fixtures))
            .route("/__dev/api/invoke", post(api_invoke_hook))
            .route("/__dev/api/preview", post(api_generate_preview))
            .route("/__dev/api/build", post(api_trigger_build))
            .route("/__dev/api/files", get(api_files_list))
            .route(
                "/__dev/api/files/{*path}",
                get(api_read_file)
                    .put(api_write_file)
                    .delete(api_delete_file),
            )
            .layer(middleware::from_fn_with_state(
                state.clone(),
                guard_middleware,
            ))
            .with_state(state)
    }

    #[tokio::test]
    async fn test_api_plugin_info() {
        let tmp = setup_test_plugin_dir();
        let dir = tmp.path().join("my-test-plugin");
        let app = create_test_router(dir);

        let req = Request::builder()
            .uri("/__dev/api/plugin")
            .header("Host", "localhost:8091")
            .body(Body::empty())
            .unwrap();

        let res = app.oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);

        let body = to_bytes(res.into_body(), 1024 * 1024).await.unwrap();
        let json: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["manifest"]["name"], "my-test-plugin");
        assert_eq!(json["wasm_exists"], true);
        assert!(json["exports"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "on_before_save"));
    }

    /// 書き込みのリクエストを送る。`headers` は `Host` 以外の追加ヘッダー
    async fn write_request(
        app: &Router,
        method: &str,
        uri: &str,
        host: &str,
        headers: &[(&str, &str)],
    ) -> Response {
        let mut req = Request::builder()
            .method(method)
            .uri(uri)
            .header("Host", host)
            .header("content-type", "application/json");
        for (name, value) in headers {
            req = req.header(*name, *value);
        }
        app.clone()
            .oneshot(req.body(Body::from(r#"{"content":"x"}"#)).unwrap())
            .await
            .unwrap()
    }

    /// ほかのサイトのページから、ファイルの書き込み・ビルド（= 開発者の PC でのコードの実行）を送れない
    #[tokio::test]
    async fn test_cross_origin_writes_and_builds_are_refused() {
        let tmp = setup_test_plugin_dir();
        let dir = tmp.path().join("my-test-plugin");
        let app = create_test_router(dir.clone());
        let host = "127.0.0.1:8091";
        let evil = [("origin", "https://evil.example"), ("x-aegis-dev", "1")];

        // プリフライトは通らない（許可のヘッダーを返さない）
        let preflight =
            write_request(&app, "OPTIONS", "/__dev/api/files/build.rs", host, &evil).await;
        assert_eq!(preflight.status(), StatusCode::FORBIDDEN);
        assert!(preflight
            .headers()
            .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
            .is_none());

        // 書き込みも、ビルドも、削除も 403。ファイルは作られない
        for (method, uri) in [
            ("PUT", "/__dev/api/files/build.rs"),
            ("DELETE", "/__dev/api/files/plugin.manifest.json"),
            ("POST", "/__dev/api/build"),
        ] {
            let res = write_request(&app, method, uri, host, &evil).await;
            assert_eq!(res.status(), StatusCode::FORBIDDEN, "{method} {uri}");
        }
        assert!(!dir.join("build.rs").exists());
        assert!(dir.join("plugin.manifest.json").exists());

        // 別のポートのページ（別のローカルのアプリ）や `null` も同じ
        for origin in ["http://localhost:3000", "null"] {
            let res = write_request(
                &app,
                "PUT",
                "/__dev/api/files/build.rs",
                host,
                &[("origin", origin), ("x-aegis-dev", "1")],
            )
            .await;
            assert_eq!(res.status(), StatusCode::FORBIDDEN, "{origin}");
        }

        // 読み出しの応答に、ほかのサイトが読める許可（CORS）は付かない
        let read = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/__dev/api/files/plugin.manifest.json")
                    .header("Host", host)
                    .header("origin", "https://evil.example")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert!(read
            .headers()
            .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
            .is_none());
    }

    /// ビルダーの画面（開発サーバーと同じオリジン）と `curl`（`Origin` なし）からの書き込みは、今までどおり通る
    #[tokio::test]
    async fn test_same_origin_and_non_browser_writes_still_work() {
        let tmp = setup_test_plugin_dir();
        // 実際の起動と同じく、正規化したパス（保存先の検査が実体のパスと比べる）
        let dir = tmp.path().join("my-test-plugin").canonicalize().unwrap();
        let app = create_test_router(dir.clone());
        let res = write_request(
            &app,
            "PUT",
            "/__dev/api/files/notes.txt",
            "localhost:5175",
            &[("origin", "http://localhost:5175"), ("x-aegis-dev", "1")],
        )
        .await;
        assert_eq!(res.status(), StatusCode::NO_CONTENT);
        let res = write_request(
            &app,
            "PUT",
            "/__dev/api/files/curl.txt",
            "127.0.0.1:8091",
            &[("x-aegis-dev", "1")],
        )
        .await;
        assert_eq!(res.status(), StatusCode::NO_CONTENT);
        assert!(dir.join("notes.txt").exists() && dir.join("curl.txt").exists());
    }

    /// ループバック以外（`--host 0.0.0.0` など）で待ち受けているときは、ネットワークの誰からでも
    /// コードを実行できてしまうので、ファイルの書き込み・削除とビルドは受けない
    #[tokio::test]
    async fn test_editing_and_building_are_refused_when_not_on_loopback() {
        let tmp = setup_test_plugin_dir();
        let dir = tmp.path().join("my-test-plugin");
        let app = create_test_router_on(dir.clone(), false);
        for (method, uri) in [
            ("PUT", "/__dev/api/files/build.rs"),
            ("DELETE", "/__dev/api/files/plugin.manifest.json"),
            ("POST", "/__dev/api/build"),
        ] {
            let res = write_request(
                &app,
                method,
                uri,
                "192.168.1.5:8091",
                &[("x-aegis-dev", "1")],
            )
            .await;
            assert_eq!(res.status(), StatusCode::FORBIDDEN, "{method} {uri}");
        }
        assert!(!dir.join("build.rs").exists());
        assert!(dir.join("plugin.manifest.json").exists());
        // 読み出しは使える
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/__dev/api/plugin")
                    .header("Host", "192.168.1.5:8091")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_api_fixtures() {
        let tmp = setup_test_plugin_dir();
        let dir = tmp.path().join("my-test-plugin");
        let app = create_test_router(dir);

        let req = Request::builder()
            .uri("/__dev/api/fixtures")
            .header("Host", "127.0.0.1:8091")
            .body(Body::empty())
            .unwrap();

        let res = app.oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);

        let body = to_bytes(res.into_body(), 1024 * 1024).await.unwrap();
        let json: Value = serde_json::from_slice(&body).unwrap();
        assert!(json.get("on-before-save").is_some());
        assert!(json.get("transform-content-ast").is_some());
        assert!(json.get("calculate-order").is_some());
    }

    /// The previews understand what the hooks really return
    #[test]
    fn test_preview_shows_the_real_hook_outputs() {
        let blocks = render_preview_document(
            "render-blocks",
            &json!({ "html": ["<a class=\"cta\">Go</a>", null] }),
            None,
        );
        assert!(blocks.contains("<a class=\"cta\">Go</a>"));
        assert!(!blocks.contains("No content generated"));
        let page = render_preview_document(
            "on-render-page",
            &json!({ "content_html": "<p>Body</p>", "extra_css": "p{color:red}", "site_title": "Site" }),
            None,
        );
        assert!(page.contains("<p>Body</p>") && page.contains("p{color:red}"));
        let ast = render_preview_document(
            "transform-content-ast",
            &json!([{ "name": "core/paragraph", "attributes": {}, "text": "Hi" }]),
            None,
        );
        assert!(ast.contains("<p>Hi</p>"));
    }

    /// The scripts of `on-render-page` are checked like the host does: a raw `<script>` is dropped, and a
    /// structured one needs the manifest's declaration (the reason is shown)
    #[test]
    fn test_preview_checks_the_scripts_like_the_host() {
        let output = json!({
            "extra_head": "<meta name=\"m\"><script>raw()</script>",
            "scripts": [
                { "kind": "inline", "code": "inline_ok();" },
                { "kind": "external", "url": "https://evil.example/x.js" }
            ]
        });
        let undeclared = render_preview_document("on-render-page", &output, None);
        assert!(
            !undeclared.contains("raw()") && !undeclared.contains("inline_ok()"),
            "{undeclared}"
        );
        assert!(undeclared.contains("A script was dropped"), "{undeclared}");
        assert!(undeclared.contains(r#"<meta name="m">"#));

        let mut manifest = PluginManifest::default();
        manifest.capabilities.inline_scripts = true;
        let declared = render_preview_document("on-render-page", &output, Some(&manifest));
        assert!(
            declared.contains("<script>inline_ok();</script>"),
            "{declared}"
        );
        assert!(
            !declared.contains("evil.example/x.js\"></script>"),
            "{declared}"
        );
        assert!(!declared.contains("raw()"));
    }

    /// The fixtures are what the host really passes: each one has to load into the hook's input type
    #[test]
    fn test_fixtures_match_the_hook_input_types() {
        use aegis_core::{
            CommentSubmission, NotificationMessage, OrderContext, OrderStatusChange,
            PageRenderContext, PostContext, PublishedContent, UserAuthContext,
        };

        fn load<T: serde::de::DeserializeOwned>(hook: &str) {
            let value = fixtures()[hook].clone();
            if let Err(e) = serde_json::from_value::<T>(value) {
                panic!("the {hook} fixture does not match its input type: {e}");
            }
        }
        load::<PostContext>("on-before-save");
        load::<Vec<aegis_ast::BlockNode>>("transform-content-ast");
        // render-blocks gets `{"blocks": [...]}` and answers `{"html": [...]}`
        // 入力の型が読めるかを確かめるだけで、値は使わない
        #[derive(serde::Deserialize)]
        #[allow(dead_code)]
        struct RenderBlocksInput {
            blocks: Vec<aegis_ast::BlockNode>,
        }
        load::<RenderBlocksInput>("render-blocks");
        load::<PageRenderContext>("on-render-page");
        load::<OrderContext>("calculate-order");
        load::<OrderStatusChange>("on-order-status-changed");
        load::<PublishedContent>("on-content-published");
        load::<CommentSubmission>("check-comment");
        load::<NotificationMessage>("send-notification");
        load::<aegis_core::TranslateRequest>("translate");
        load::<UserAuthContext>("on-user-authenticated");
        // every hook has a fixture
        assert_eq!(fixtures().as_object().unwrap().len(), 11);
    }

    #[tokio::test]
    async fn test_api_invoke_hook_with_guard_and_logs() {
        let tmp = setup_test_plugin_dir();
        let dir = tmp.path().join("my-test-plugin");
        let app = create_test_router(dir);

        // 1. Without WRITE_HEADER -> 403 Forbidden
        let req_denied = Request::builder()
            .method(Method::POST)
            .uri("/__dev/api/invoke")
            .header("Host", "localhost:8091")
            .header("Content-Type", "application/json")
            .body(Body::from(r#"{"hook":"on-before-save","input":{}}"#))
            .unwrap();
        let res = app.clone().oneshot(req_denied).await.unwrap();
        assert_eq!(res.status(), StatusCode::FORBIDDEN);

        // 2. With WRITE_HEADER -> 200 OK and execution details
        let req_ok = Request::builder()
            .method(Method::POST)
            .uri("/__dev/api/invoke")
            .header("Host", "localhost:8091")
            .header(WRITE_HEADER, "1")
            .header("Content-Type", "application/json")
            .body(Body::from(
                r#"{"hook":"on-before-save","input":{"title":"Original"}}"#,
            ))
            .unwrap();
        let res = app.oneshot(req_ok).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);

        let body = to_bytes(res.into_body(), 1024 * 1024).await.unwrap();
        let json: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["success"], true);
        assert_eq!(json["output"]["title"], "Dev server transformed");
        assert!(json["fuel_consumed"].as_u64().unwrap() > 0);
        let logs = json["logs"].as_array().unwrap();
        assert_eq!(logs.len(), 1);
        assert_eq!(logs[0]["message"], "Plugin log emitted");
    }

    #[tokio::test]
    async fn test_api_generate_preview() {
        let tmp = setup_test_plugin_dir();
        let dir = tmp.path().join("my-test-plugin");
        let app = create_test_router(dir);

        let preview_payload = json!({
            "hook": "on-render-page",
            "output": {
                "site_title": "Custom Preview Title",
                "extra_css": ".highlight { color: red; }",
                "items": [
                    {
                        "title": "My Article",
                        "html": "<p>Article text here</p>"
                    }
                ]
            }
        });

        let req = Request::builder()
            .method(Method::POST)
            .uri("/__dev/api/preview")
            .header("Host", "localhost:8091")
            .header(WRITE_HEADER, "1")
            .header("Content-Type", "application/json")
            .body(Body::from(serde_json::to_vec(&preview_payload).unwrap()))
            .unwrap();

        let res = app.oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);

        let body = to_bytes(res.into_body(), 1024 * 1024).await.unwrap();
        let json: Value = serde_json::from_slice(&body).unwrap();
        let html = json["html"].as_str().unwrap();
        assert!(html.contains("Custom Preview Title"));
        assert!(html.contains(".highlight { color: red; }"));
        assert!(html.contains("<p>Article text here</p>"));
    }

    #[tokio::test]
    async fn test_api_invoke_captures_kv_and_http() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("host-test-plugin");
        std::fs::create_dir_all(&dir).unwrap();

        let manifest = r#"{
            "name": "host-test-plugin",
            "version": "1.0.0",
            "entrypoint": "plugin.wasm",
            "capabilities": {
                "hooks": ["on-before-save"],
                "network": { "allowed_domains": ["api.slack.com"] },
                "storage": { "kv_namespace": "test_ns" }
            },
            "resource_limits": {
                "max_memory_mb": 16,
                "max_fuel_units": 100000,
                "execution_timeout_ms": 250
            }
        }"#;
        std::fs::write(dir.join("plugin.manifest.json"), manifest).unwrap();

        let req_json =
            "{\"method\":\"POST\",\"url\":\"https://api.slack.com/webhook\",\"body\":\"alert\"}";
        let wat = format!(
            r#"
            (module
                (import "host" "kv_set" (func $kv_set (param i32 i32 i32 i32) (result i32)))
                (import "host" "http_fetch" (func $http_fetch (param i32 i32) (result i64)))
                (memory (export "memory") 1)
                (data (i32.const 256) "counter")
                (data (i32.const 272) "42")
                (data (i32.const 300) "{req_data}")
                (func (export "allocate") (param $len i32) (result i32)
                    i32.const 16
                )
                (func (export "on_before_save") (param $ptr i32) (param $len i32) (result i64)
                    (drop (call $kv_set (i32.const 256) (i32.const 7) (i32.const 272) (i32.const 2)))
                    (drop (call $http_fetch (i32.const 300) (i32.const {req_len})))
                    (i64.const 0)
                )
            )
            "#,
            req_data = req_json.replace('"', "\\\""),
            req_len = req_json.len()
        );
        let wasm = wat::parse_str(wat).unwrap();
        std::fs::write(dir.join("plugin.wasm"), wasm).unwrap();

        let app = create_test_router(dir);

        let invoke_payload = serde_json::json!({
            "hook": "on-before-save",
            "input": {},
            "mock_http": [
                {
                    "url_pattern": "https://api.slack.com/*",
                    "status": 200,
                    "body": "{\"ok\":true}"
                }
            ]
        });

        let req = Request::builder()
            .method(Method::POST)
            .uri("/__dev/api/invoke")
            .header("Host", "localhost:8091")
            .header(WRITE_HEADER, "1")
            .header("Content-Type", "application/json")
            .body(Body::from(serde_json::to_vec(&invoke_payload).unwrap()))
            .unwrap();

        let res = app.oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);

        let body = to_bytes(res.into_body(), 1024 * 1024).await.unwrap();
        let json: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(json["success"], true);

        // KV mutation is captured under the plugin name (not the self-declared kv_namespace)
        assert_eq!(json["kv_mutations"]["host-test-plugin:counter"], "42");

        // HTTP request is captured
        let http_reqs = json["http_requests"].as_array().unwrap();
        assert_eq!(http_reqs.len(), 1);
        assert_eq!(http_reqs[0]["method"], "POST");
        assert_eq!(http_reqs[0]["url"], "https://api.slack.com/webhook");
    }

    #[tokio::test]
    async fn test_files_api_prevents_traversal() {
        let tmp = setup_test_plugin_dir();
        let dir = tmp.path().join("my-test-plugin");
        let app = create_test_router(dir);

        let req = Request::builder()
            .uri("/__dev/api/files/../../secret.txt")
            .header("Host", "localhost:8091")
            .body(Body::empty())
            .unwrap();

        let res = app.oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    }

    // --- ファイル操作・ビルド・ビルド検出・ロングポーリング ---

    /// 呼び出しの結果（状態コードと本文）。書き込み系に必要なヘッダーを付ける
    async fn send(
        app: &Router,
        method: &str,
        uri: &str,
        body: Option<&str>,
    ) -> (StatusCode, String) {
        let mut req = Request::builder()
            .method(method)
            .uri(uri)
            .header("Host", "localhost:8091")
            .header("x-aegis-dev", "1");
        let payload = match body {
            Some(b) => {
                req = req.header("content-type", "application/json");
                Body::from(b.to_string())
            }
            None => Body::empty(),
        };
        let res = app
            .clone()
            .oneshot(req.body(payload).unwrap())
            .await
            .unwrap();
        let status = res.status();
        let bytes = to_bytes(res.into_body(), usize::MAX).await.unwrap();
        (status, String::from_utf8_lossy(&bytes).into_owned())
    }

    fn router_with(dir: PathBuf, build: BuildStatus) -> (Router, watch::Sender<u64>, DevState) {
        let (tx, rx) = watch::channel(0);
        let state = DevState {
            dir,
            engine: WasmEngine::new().unwrap(),
            version: rx,
            loopback: true,
            host_services: DevHostServices::new(),
            build_status: Arc::new(RwLock::new(build)),
        };
        (test_router(state.clone()), tx, state)
    }

    #[tokio::test]
    async fn test_files_api_lists_reads_writes_and_deletes() {
        let tmp = setup_test_plugin_dir();
        let dir = tmp.path().join("my-test-plugin").canonicalize().unwrap();
        let app = create_test_router(dir.clone());

        // 一覧: パスの順。ディレクトリは大きさ 0
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/lib.rs"), "fn main() {}").unwrap();
        let (status, body) = send(&app, "GET", "/__dev/api/files", None).await;
        assert_eq!(status, StatusCode::OK);
        let list: Vec<Value> = serde_json::from_str(&body).unwrap();
        let paths: Vec<&str> = list.iter().map(|f| f["path"].as_str().unwrap()).collect();
        assert_eq!(
            paths,
            ["plugin.manifest.json", "plugin.wasm", "src", "src/lib.rs"]
        );
        let src = list.iter().find(|f| f["path"] == "src").unwrap();
        assert_eq!(src["is_dir"], true);
        assert_eq!(src["size"], 0);
        let lib = list.iter().find(|f| f["path"] == "src/lib.rs").unwrap();
        assert_eq!(lib["size"], 12);

        // 読む
        let (status, body) = send(&app, "GET", "/__dev/api/files/src/lib.rs", None).await;
        assert_eq!(status, StatusCode::OK);
        let read: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(read["path"], "src/lib.rs");
        assert_eq!(read["content"], "fn main() {}");

        // 書く: 途中のフォルダーも作る。上書きもできる
        let (status, _) = send(
            &app,
            "PUT",
            "/__dev/api/files/notes/deep/a.txt",
            Some(r#"{"content":"first"}"#),
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        assert_eq!(
            std::fs::read_to_string(dir.join("notes/deep/a.txt")).unwrap(),
            "first"
        );
        send(
            &app,
            "PUT",
            "/__dev/api/files/notes/deep/a.txt",
            Some(r#"{"content":"second"}"#),
        )
        .await;
        assert_eq!(
            std::fs::read_to_string(dir.join("notes/deep/a.txt")).unwrap(),
            "second"
        );

        // 消す: ファイルは消え、無いものを消しても 204
        let (status, _) = send(&app, "DELETE", "/__dev/api/files/notes/deep/a.txt", None).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        assert!(!dir.join("notes/deep/a.txt").exists());
        let (status, _) = send(&app, "DELETE", "/__dev/api/files/notes/deep/a.txt", None).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
    }

    #[tokio::test]
    async fn test_files_api_refuses_missing_binary_and_escaping_paths() {
        let tmp = setup_test_plugin_dir();
        let dir = tmp.path().join("my-test-plugin").canonicalize().unwrap();
        let app = create_test_router(dir.clone());

        // ない・テキストでない
        let (status, _) = send(&app, "GET", "/__dev/api/files/nope.txt", None).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let (status, _) = send(&app, "GET", "/__dev/api/files/plugin.wasm", None).await;
        assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE);

        // 大きすぎるファイルは読まない
        std::fs::write(dir.join("big.txt"), vec![b'a'; MAX_FILE_BYTES + 1]).unwrap();
        let (status, _) = send(&app, "GET", "/__dev/api/files/big.txt", None).await;
        assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);

        // 書き込みと削除も、フォルダーの外へは出られない
        for method in ["PUT", "DELETE"] {
            let (status, body) = send(
                &app,
                method,
                "/__dev/api/files/%2e%2e/outside.txt",
                Some(r#"{"content":"x"}"#),
            )
            .await;
            assert!(status.is_client_error(), "{method} {status} {body}");
        }
        assert!(!tmp.path().join("outside.txt").exists());
    }

    #[test]
    fn test_resolve_safe_path_stays_inside_the_directory() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("plugin");
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();

        // 先頭の区切りは外し、まだ無いパスも許す（これから作る）
        assert_eq!(
            resolve_safe_path(&dir, "/a/b.txt").unwrap(),
            dir.join("a/b.txt")
        );
        assert_eq!(
            resolve_safe_path(&dir, "\\a.txt").unwrap(),
            dir.join("a.txt")
        );
        // `..` は断る
        let (status, _) = resolve_safe_path(&dir, "a/../../x").unwrap_err();
        assert_eq!(status, StatusCode::BAD_REQUEST);

        // フォルダーの外を指すシンボリックリンクをたどって出ることはできない
        let outside = tmp.path().join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&outside, dir.join("link")).unwrap();
            let (status, message) = resolve_safe_path(&dir, "link/secret.txt").unwrap_err();
            assert_eq!(status, StatusCode::BAD_REQUEST);
            assert!(message.contains("leaves"), "{message}");
        }
    }

    #[test]
    fn test_build_command_is_detected_in_order() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        assert_eq!(detect_build_command(dir), None);

        // package.json: asbuild が build より先
        std::fs::write(
            dir.join("package.json"),
            r#"{"scripts":{"build":"tsc","asbuild":"asc"}}"#,
        )
        .unwrap();
        assert_eq!(
            detect_build_command(dir).as_deref(),
            Some("npm run asbuild")
        );
        std::fs::write(dir.join("package.json"), r#"{"scripts":{"build":"tsc"}}"#).unwrap();
        assert_eq!(detect_build_command(dir).as_deref(), Some("npm run build"));
        std::fs::write(dir.join("package.json"), r#"{"scripts":{"test":"x"}}"#).unwrap();
        assert_eq!(detect_build_command(dir), None);

        // Cargo.toml は package.json より先
        std::fs::write(dir.join("Cargo.toml"), "[package]").unwrap();
        assert_eq!(
            detect_build_command(dir).as_deref(),
            Some(RUST_BUILD_COMMAND)
        );

        // マニフェストの `dev.build_command` が一番先
        std::fs::write(
            dir.join("plugin.manifest.json"),
            r#"{"dev":{"build_command":"make wasm"}}"#,
        )
        .unwrap();
        assert_eq!(detect_build_command(dir).as_deref(), Some("make wasm"));
    }

    #[tokio::test]
    async fn test_build_api_runs_the_command_and_records_the_result() {
        let tmp = setup_test_plugin_dir();
        let dir = tmp.path().join("my-test-plugin").canonicalize().unwrap();

        // コマンドが無ければ、何も動かさず今の状態を返す
        let (app, _tx, _state) = router_with(dir.clone(), BuildStatus::default());
        let (status, body) = send(&app, "POST", "/__dev/api/build", Some("{}")).await;
        assert_eq!(status, StatusCode::OK);
        let idle: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(idle["is_building"], false);
        assert_eq!(idle["last_built_at"], Value::Null);

        // 成功するコマンド（`echo` は cmd でも sh でも使える）。コマンドは `dir` で動く
        let (app, _tx, state) = router_with(
            dir.clone(),
            BuildStatus {
                command: Some("echo built > built.txt".to_string()),
                ..BuildStatus::default()
            },
        );
        let (status, body) = send(&app, "POST", "/__dev/api/build", Some("{}")).await;
        assert_eq!(status, StatusCode::OK);
        let ok: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(ok["last_error"], Value::Null, "{ok}");
        assert!(ok["last_built_at"].as_u64().unwrap() > 0);
        assert!(dir.join("built.txt").exists());
        assert!(!state.build_status.read().unwrap().is_building);

        // 失敗するコマンドは、失敗の理由を残す
        let (app, _tx, _state) = router_with(
            dir.clone(),
            BuildStatus {
                command: Some("exit 3".to_string()),
                ..BuildStatus::default()
            },
        );
        let (status, body) = send(&app, "POST", "/__dev/api/build", Some("{}")).await;
        assert_eq!(status, StatusCode::OK);
        let failed: Value = serde_json::from_str(&body).unwrap();
        assert!(failed["last_error"].is_string(), "{failed}");
        assert_eq!(failed["is_building"], false);
        assert!(failed["last_built_at"].as_u64().is_some());
    }

    #[tokio::test]
    async fn test_welcome_page_names_the_plugin_and_survives_a_missing_manifest() {
        let tmp = setup_test_plugin_dir();
        let dir = tmp.path().join("my-test-plugin").canonicalize().unwrap();
        let app = create_test_router(dir.clone());
        let (status, html) = send(&app, "GET", "/", None).await;
        assert_eq!(status, StatusCode::OK);
        assert!(html.contains("my-test-plugin v1.0.0"), "{html}");

        std::fs::remove_file(dir.join("plugin.manifest.json")).unwrap();
        let (status, html) = send(&app, "GET", "/", None).await;
        assert_eq!(status, StatusCode::OK);
        assert!(html.contains("unknown-plugin v0.0.0"), "{html}");

        // マニフェストが無いと、プラグインの情報は 404
        let (status, _) = send(&app, "GET", "/__dev/api/plugin", None).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        std::fs::write(dir.join("plugin.manifest.json"), "not json").unwrap();
        let (status, _) = send(&app, "GET", "/__dev/api/plugin", None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn test_version_long_poll_returns_at_once_or_when_the_version_moves() {
        let tmp = setup_test_plugin_dir();
        let dir = tmp.path().join("my-test-plugin").canonicalize().unwrap();
        let (app, tx, _state) = router_with(dir, BuildStatus::default());

        // `since` なしと、すでに新しい版: すぐ返す
        let (_, body) = send(&app, "GET", "/__dev/version", None).await;
        assert_eq!(serde_json::from_str::<Value>(&body).unwrap()["version"], 0);
        tx.send(5).unwrap();
        let (_, body) = send(&app, "GET", "/__dev/version?since=2", None).await;
        assert_eq!(serde_json::from_str::<Value>(&body).unwrap()["version"], 5);

        // まだ同じ版: 待って、版が進んだら返す
        let waiting = {
            let app = app.clone();
            tokio::spawn(async move { send(&app, "GET", "/__dev/version?since=5", None).await })
        };
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(!waiting.is_finished(), "it should still be waiting");
        tx.send(6).unwrap();
        let (_, body) = waiting.await.unwrap();
        assert_eq!(serde_json::from_str::<Value>(&body).unwrap()["version"], 6);
    }
}
