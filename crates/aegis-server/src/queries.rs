//! 宣言的クエリ（`queries/*.yaml`。設計は docs/queries.md）。
//!
//! クエリの結果は閲覧者にもページにも依存しないので、サーバーが「クエリ名 → 結果」の一式を持ち、
//! テーマのグローバル変数 `queries` として読ませる。コンテンツの変更（公開・取り下げ・削除など）で、
//! その型を読むクエリ（`from`、または結果に出る参照先）だけを計算し直して差し替える。

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use aegis_core::{AegisError, Result};
use aegis_db::published_exec::QueryRows;
use aegis_db::DatabaseAdapter;
use aegis_schema::{FieldType, QueryDefinition, QueryLimits, RelationTarget, SchemaDefinition};
use aegis_theme::QueriesHandle;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use tokio::sync::Semaphore;

use crate::state::AppState;

/// コンテンツが変わった（payload はコンテンツの種類）。受け取ったサーバーが、その型を読むクエリを計算し直す
pub const TOPIC_QUERIES: &str = "queries";

/// 宣言的クエリの設定（`[queries]`）
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct QueriesConfig {
    /// `limit` の最大値（行数）
    pub max_limit: usize,
    /// 1 回の実行のタイムアウト（ミリ秒）
    pub timeout_ms: u64,
    /// 同時に実行できるクエリの数
    pub max_concurrency: usize,
    /// `in` のリストの最大の長さ
    pub max_in_items: usize,
    /// 日付の `bucket` と日時の条件で使うタイムゾーン（IANA 名。例: `Asia/Tokyo`）。変えると副表を作り直す
    pub timezone: String,
}

impl Default for QueriesConfig {
    fn default() -> Self {
        Self {
            max_limit: 100,
            timeout_ms: 2000,
            max_concurrency: 8,
            max_in_items: 100,
            timezone: "UTC".to_string(),
        }
    }
}

impl QueriesConfig {
    pub fn validate(&self) -> Result<()> {
        let bad = |key: &str, range: &str| {
            Err(AegisError::Config(format!(
                "[queries].{key} must be {range}"
            )))
        };
        if !(1..=1000).contains(&self.max_limit) {
            return bad("max_limit", "between 1 and 1000");
        }
        if !(100..=60_000).contains(&self.timeout_ms) {
            return bad("timeout_ms", "between 100 and 60000");
        }
        if !(1..=64).contains(&self.max_concurrency) {
            return bad("max_concurrency", "between 1 and 64");
        }
        if !(1..=1000).contains(&self.max_in_items) {
            return bad("max_in_items", "between 1 and 1000");
        }
        if jiff::tz::TimeZone::get(&self.timezone).is_err() {
            return Err(AegisError::Config(format!(
                "[queries].timezone {:?} is not an IANA time zone name (e.g. \"UTC\", \"Asia/Tokyo\")",
                self.timezone
            )));
        }
        Ok(())
    }

    /// 設定のタイムゾーン（検証済みでなければ UTC）
    pub fn tz(&self) -> jiff::tz::TimeZone {
        jiff::tz::TimeZone::get(&self.timezone).unwrap_or(jiff::tz::TimeZone::UTC)
    }

    pub fn limits(&self) -> QueryLimits {
        QueryLimits {
            max_limit: self.max_limit,
            max_in_items: self.max_in_items,
        }
    }
}

pub struct QueryService {
    definitions: Vec<QueryDefinition>,
    config: QueriesConfig,
    handle: QueriesHandle,
    permits: Semaphore,
    /// 計算を始めた順の番号。遅れて終わった古い計算が、新しい結果を上書きしないようにする
    started: AtomicU64,
    applied: Mutex<HashMap<String, u64>>,
}

impl QueryService {
    /// クエリを持たないサービス（`queries/` が無い、テストなど）
    pub fn empty(config: QueriesConfig) -> Self {
        Self::new(Vec::new(), config)
    }

    fn new(definitions: Vec<QueryDefinition>, config: QueriesConfig) -> Self {
        Self {
            permits: Semaphore::new(config.max_concurrency),
            definitions,
            config,
            handle: aegis_theme::new_queries_handle(),
            started: AtomicU64::new(0),
            applied: Mutex::new(HashMap::new()),
        }
    }

    /// `queries/` の定義を読み、スキーマと突き合わせる。1 つでも誤りがあればエラー（起動を止める）
    pub fn load(
        config: &QueriesConfig,
        dir: &Path,
        schemas: &HashMap<String, SchemaDefinition>,
    ) -> Result<Self> {
        config.validate()?;
        let schema_list: Vec<SchemaDefinition> = schemas.values().cloned().collect();
        let definitions = aegis_schema::load_queries(dir, &schema_list, &config.limits())?;
        if !definitions.is_empty() {
            tracing::info!("Loaded {} queries from {:?}", definitions.len(), dir);
        }
        Ok(Self::new(definitions, config.clone()))
    }

    /// テーマのグローバル変数 `queries` に渡す入れ物
    pub fn handle(&self) -> QueriesHandle {
        self.handle.clone()
    }

    pub fn definitions(&self) -> &[QueryDefinition] {
        &self.definitions
    }

    pub fn timezone(&self) -> &str {
        &self.config.timezone
    }

    pub fn snapshot(&self) -> Arc<Map<String, Value>> {
        self.handle
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// 使う列の計画（クエリごとの和集合を、コンテンツの種類ごとにまとめたもの）
    fn plan(
        &self,
        schemas: &HashMap<String, SchemaDefinition>,
    ) -> aegis_db::published_columns::PublishedColumnsPlan {
        let schema_list: Vec<SchemaDefinition> = schemas.values().cloned().collect();
        aegis_db::published_columns::PublishedColumnsPlan::build(
            &self.definitions,
            &schema_list,
            self.config.tz(),
        )
    }

    /// 起動時: 公開側の列を用意し（定義が変わった副表は作り直す）、全クエリを計算する
    pub async fn prepare(&self, state: &AppState) -> Result<()> {
        // クエリが 0 件でも呼ぶ: 使わなくなった副表の控えを消す
        let schemas = state.schemas.read().await.clone();
        state
            .db
            .configure_published_columns(self.plan(&schemas))
            .await?;
        self.refresh(state, None).await;
        Ok(())
    }

    /// `content_type` を読むクエリ（`None` なら全部）を計算し直して、結果を差し替える。
    /// 失敗したクエリは、前の結果を残して警告を出す
    pub async fn refresh(&self, state: &AppState, content_type: Option<&str>) {
        if self.definitions.is_empty() {
            return;
        }
        let schemas = state.schemas.read().await.clone();
        let targets = self
            .definitions
            .iter()
            .filter(|d| content_type.is_none_or(|t| reads_type(d, &schemas, t)));
        let locales = result_locales(state);
        for def in targets {
            for locale in &locales {
                let ticket = self.started.fetch_add(1, Ordering::SeqCst) + 1;
                let key = aegis_core::query_result_key(&def.name, locale);
                match self.run_one(state, &schemas, def, locale).await {
                    Ok(result) => self.apply(&key, ticket, result),
                    Err(e) => {
                        tracing::warn!("Query '{}' failed (keeping the last result): {}", key, e)
                    }
                }
            }
        }
    }

    fn apply(&self, name: &str, ticket: u64, result: Value) {
        let mut applied = self.applied.lock().unwrap_or_else(|e| e.into_inner());
        if applied.get(name).is_some_and(|&done| done > ticket) {
            return;
        }
        applied.insert(name.to_string(), ticket);
        let mut guard = self.handle.write().unwrap_or_else(|e| e.into_inner());
        let mut next: Map<String, Value> = (**guard).clone();
        next.insert(name.to_string(), result);
        *guard = Arc::new(next);
    }

    /// `locale`（空は原文の言語）の結果を計算する。翻訳先の言語は、同じ検索を原文の値でして、
    /// 文章（タイトル・slug・翻訳する値・参照先の名前）をその言語のものに差し替える
    async fn run_one(
        &self,
        state: &AppState,
        schemas: &HashMap<String, SchemaDefinition>,
        def: &QueryDefinition,
        locale: &str,
    ) -> Result<Value> {
        let schema = schemas.get(&def.from).ok_or_else(|| {
            AegisError::Schema(format!(
                "query '{}': unknown content type '{}'",
                def.name, def.from
            ))
        })?;
        let _permit = self
            .permits
            .acquire()
            .await
            .map_err(|e| AegisError::Database(e.to_string()))?;
        // `fallback = "hide"` では、その言語の翻訳版がある原文だけ。`default` では、翻訳の無いものは原文のまま出す
        let translated_in = if state.config.i18n.fallback == crate::i18n::Fallback::Hide {
            locale
        } else {
            ""
        };
        let work = async {
            let rows = state
                .db
                .run_query(def, schema, self.config.max_limit, translated_in)
                .await?;
            match rows {
                QueryRows::Rows(rows) => aggregate_to_json(state, schemas, schema, def, rows).await,
                QueryRows::Records(records) => Ok(Value::Array(
                    list_to_json(state, schemas, schema, records).await,
                )),
            }
        };
        // 参照先の名前などを、その言語で読む（`i18n::current()` を使う処理のため）
        let work = crate::i18n::scope(locale.to_string(), work);
        tokio::time::timeout(Duration::from_millis(self.config.timeout_ms), work)
            .await
            .map_err(|_| {
                AegisError::Database(format!(
                    "query '{}' timed out after {} ms",
                    def.name, self.config.timeout_ms
                ))
            })?
    }
}

/// 結果を持つ言語（空は原文の言語）。多言語が無効なら原文の言語だけ
fn result_locales(state: &AppState) -> Vec<String> {
    let config = &state.config.i18n;
    let mut locales = vec![String::new()];
    if config.enabled() {
        locales.extend(
            config
                .locales
                .iter()
                .filter(|l| **l != config.default_locale)
                .cloned(),
        );
    }
    locales
}

/// クエリの結果が `content_type` のコンテンツで変わりうるか。`from` のほか、結果に参照先の
/// `title` / `slug` を入れるリレーション列（集計は `group_by` の列、一覧はすべての列）の参照先も読む
fn reads_type(
    def: &QueryDefinition,
    schemas: &HashMap<String, SchemaDefinition>,
    content_type: &str,
) -> bool {
    if def.from == content_type {
        return true;
    }
    let Some(schema) = schemas.get(&def.from) else {
        return false;
    };
    let list = def.select.is_empty();
    schema.relation_fields().iter().any(|(field, target)| {
        target.content_type == content_type
            && (list || def.group_by.iter().any(|g| g.field == field.name))
    })
}

/// コマンド（`task migrate`・`task restore`）から、公開側の列だけを用意する（結果の計算はしない）。
/// `rebuild` なら定義が同じでもすべて作り直す。クエリの定義の誤りはエラーにする（何も変えない）。
/// 戻り値は用意した副表の数
pub async fn prepare_columns(
    db: &dyn DatabaseAdapter,
    config: &QueriesConfig,
    dir: &Path,
    schemas: &HashMap<String, SchemaDefinition>,
    rebuild: bool,
) -> Result<usize> {
    let service = QueryService::load(config, dir, schemas)?;
    prepare_columns_of(&service, db, schemas, rebuild).await
}

/// `prepare_columns` の、読み込み済みのサービスを使う版（復元の前に検証して、後で使う）
pub async fn prepare_columns_of(
    service: &QueryService,
    db: &dyn DatabaseAdapter,
    schemas: &HashMap<String, SchemaDefinition>,
    rebuild: bool,
) -> Result<usize> {
    // クエリが 0 件でも呼ぶ: 使わなくなった副表の控えを消す
    let plan = service.plan(schemas);
    let tables = plan.tables.len();
    if rebuild {
        db.rebuild_published_columns(plan).await?;
    } else {
        db.configure_published_columns(plan).await?;
    }
    Ok(tables)
}

/// リレーション列の `group_by` の値を、参照先の `{id, title, slug}` にする（`IN (...)` で 1 回にまとめて解決）
async fn aggregate_to_json(
    state: &AppState,
    schemas: &HashMap<String, SchemaDefinition>,
    schema: &SchemaDefinition,
    def: &QueryDefinition,
    mut rows: Vec<Map<String, Value>>,
) -> Result<Value> {
    for g in &def.group_by {
        let Some(field) = schema.fields.iter().find(|f| f.name == g.field) else {
            continue;
        };
        if field.field_type != FieldType::Relation {
            continue;
        }
        let Some(target) = field.target.as_deref().and_then(RelationTarget::parse) else {
            continue;
        };
        let Some(target_schema) = schemas.get(&target.content_type) else {
            continue;
        };
        let key = g.output_name();
        let mut ids: Vec<String> = rows
            .iter()
            .filter_map(|r| r.get(key).and_then(Value::as_str).map(str::to_string))
            .collect();
        ids.sort();
        ids.dedup();
        if ids.is_empty() {
            continue;
        }
        let mut found = state
            .db
            .resolve_published_relations(target_schema, &target.field, &ids)
            .await?;
        // 参照先の名前と slug は、今の言語の翻訳版のもの（原文の言語なら何もしない）
        crate::i18n::localize_relations(state, std::slice::from_mut(&mut found)).await;
        for row in &mut rows {
            if let Some(id) = row.get(key).and_then(Value::as_str).map(str::to_string) {
                let resolved = match found.get(&id) {
                    Some(r) => json!({"id": r.id, "title": r.title, "slug": r.slug}),
                    // 参照先が公開中でない
                    None => json!({"id": id, "title": null, "slug": null}),
                };
                row.insert(key.to_string(), resolved);
            }
        }
    }
    Ok(Value::Array(rows.into_iter().map(Value::Object).collect()))
}

/// `select` を省略したクエリの結果。テーマの一覧（`items`）の要素と同じ形（本文は含めない）
async fn list_to_json(
    state: &AppState,
    schemas: &HashMap<String, SchemaDefinition>,
    schema: &SchemaDefinition,
    records: Vec<aegis_db::ContentRecord>,
) -> Vec<Value> {
    let mut base = state
        .config
        .server
        .normalized_base_path()
        .unwrap_or_default();
    // 翻訳先の言語は、その言語の公開中の翻訳版に差し替える（無ければ原文のまま。`fallback = "hide"` の
    // ときは、SQL がすでに翻訳版のある原文だけにしている）。リンクは言語の接頭辞つき
    let locale = crate::i18n::current();
    let mut records = records;
    if !locale.is_empty() {
        for record in &mut records {
            if let Some(translation) =
                crate::i18n::translation_of(state, schema, &record.id, &locale).await
            {
                *record = translation;
            }
        }
        base = format!("{base}/{locale}");
    }
    // 公開中の参照先を、リレーション列ごとに 1 回で解決する
    let mut relations: Vec<Map<String, Value>> = vec![Map::new(); records.len()];
    for (field, target) in schema.relation_fields() {
        let Some(target_schema) = schemas.get(&target.content_type) else {
            continue;
        };
        let refs: Vec<Option<String>> = records
            .iter()
            .map(|r| {
                r.custom_fields
                    .get(&field.name)
                    .and_then(aegis_db::relation_ref)
                    .map(str::to_string)
            })
            .collect();
        let mut ids: Vec<String> = refs.iter().flatten().cloned().collect();
        ids.sort();
        ids.dedup();
        if ids.is_empty() {
            continue;
        }
        let Ok(mut found) = state
            .db
            .resolve_published_relations(target_schema, &target.field, &ids)
            .await
        else {
            continue;
        };
        crate::i18n::localize_relations(state, std::slice::from_mut(&mut found)).await;
        for (i, r) in refs.iter().enumerate() {
            if let Some(hit) = r.as_ref().and_then(|id| found.get(id)) {
                relations[i].insert(
                    field.name.clone(),
                    json!({"id": hit.id, "content_type": hit.content_type, "title": hit.title, "slug": hit.slug}),
                );
            }
        }
    }
    records
        .into_iter()
        .zip(relations)
        .map(|(record, relations)| {
            let blocks: Vec<aegis_ast::BlockNode> =
                serde_json::from_str(&record.blocks_json).unwrap_or_default();
            let url = format!(
                "{}{}",
                base,
                crate::handlers::public::public_content_path(
                    state,
                    &record.content_type,
                    &record.slug
                )
            );
            let mut fields = record.custom_fields;
            fields.remove(aegis_schema::ACCESS_PASSWORD_FIELD);
            fields.insert("url".to_string(), json!(url));
            json!({
                "id": record.id,
                "content_type": record.content_type,
                "title": record.title,
                "slug": record.slug,
                "excerpt": crate::handlers::access::summary_excerpt(&fields, &blocks, 140),
                "published_at": record.published_at,
                "created_at": record.created_at,
                "fields": fields,
                "relations": relations,
            })
        })
        .collect()
}

/// コンテンツが変わったことを、このサーバーと、ほかのサーバーに知らせる（受け取った側が計算し直す）。
/// 知らせは自分にも届くので、1 台でも複数台でも同じ処理になる
pub async fn content_changed(state: &AppState, content_type: &str) {
    let affected = {
        let schemas = state.schemas.read().await;
        state
            .queries
            .definitions()
            .iter()
            .any(|d| reads_type(d, &schemas, content_type))
    };
    if affected {
        crate::cluster::announce(state, TOPIC_QUERIES, content_type).await;
    }
}

/// 知らせを受け取ったとき（`cluster::handle`）
pub async fn handle_event(state: &AppState, content_type: &str) {
    state.queries.refresh(state, Some(content_type)).await;
}

#[derive(Debug, Default, Deserialize)]
pub struct ListQueriesParams {
    /// 結果の言語（`[i18n].locales`。省略は原文の言語）。結果を持たない言語は原文の言語のもの
    pub locale: Option<String>,
}

/// `GET /api/v1/queries`: 定義されたクエリの一覧と、サーバーが保持している現在の結果を返す（`viewer` 以上）
pub async fn list_queries(
    axum::extract::State(state): axum::extract::State<Arc<AppState>>,
    _session: crate::auth::ViewerSession,
    axum::extract::Query(params): axum::extract::Query<ListQueriesParams>,
) -> impl axum::response::IntoResponse {
    let snapshot = state.queries.snapshot();
    let locale = params.locale.unwrap_or_default();
    let queries: Vec<Value> = state
        .queries
        .definitions()
        .iter()
        .map(|def| {
            let rows = aegis_core::query_result(&snapshot, &def.name, &locale)
                .cloned()
                .unwrap_or_else(|| Value::Array(Vec::new()));
            json!({
                "name": def.name,
                "from": def.from,
                "mode": def.mode(),
                "where": def.conditions,
                "group_by": def.group_by,
                "select": def.select,
                "order_by": def.order_by,
                "limit": def.limit,
                "rows": rows,
            })
        })
        .collect();
    let total = queries.len();
    axum::Json(json!({
        "timezone": state.queries.timezone(),
        "queries": queries,
        "total": total,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_defaults_are_valid_and_bad_values_are_refused() {
        assert!(QueriesConfig::default().validate().is_ok());
        let cases = [
            QueriesConfig {
                max_limit: 0,
                ..Default::default()
            },
            QueriesConfig {
                max_limit: 1001,
                ..Default::default()
            },
            QueriesConfig {
                timeout_ms: 50,
                ..Default::default()
            },
            QueriesConfig {
                max_concurrency: 0,
                ..Default::default()
            },
            QueriesConfig {
                max_in_items: 0,
                ..Default::default()
            },
            QueriesConfig {
                timezone: "Mars/Base".into(),
                ..Default::default()
            },
        ];
        for c in cases {
            assert!(c.validate().is_err(), "{c:?}");
        }
        let tokyo = QueriesConfig {
            timezone: "Asia/Tokyo".into(),
            ..Default::default()
        };
        assert!(tokyo.validate().is_ok());
        assert_eq!(tokyo.tz().iana_name(), Some("Asia/Tokyo"));
        let limits = QueriesConfig {
            max_limit: 50,
            max_in_items: 7,
            ..Default::default()
        }
        .limits();
        assert_eq!((limits.max_limit, limits.max_in_items), (50, 7));
    }
}
