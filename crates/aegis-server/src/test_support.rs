//! Helpers shared by unit tests that need a full `AppState`

use std::collections::HashMap;
use std::sync::Arc;

use crate::config::AegisConfig;
use aegis_runtime::PluginSupervisor;
use aegis_schema::SchemaDefinition;

use crate::state::AppState;
use aegis_audit::AuditService;
use aegis_auth::{LocalAuthProvider, LoginRateLimiter, SessionService};
use aegis_cache::MemoryCacheBackend;
use aegis_db::{DatabaseAdapter, SqliteAdapter};
use aegis_storage::LocalStorageBackend;

/// App state backed by an in-memory SQLite database and a memory cache, with a minimal
/// `article` schema (title only) migrated
pub async fn test_state(supervisor: PluginSupervisor) -> Arc<AppState> {
    test_state_with_config(AegisConfig::default(), supervisor).await
}

/// `test_state` with a custom configuration (e.g. `[auth.login_rate_limit]`)
pub async fn test_state_with_config(
    config: AegisConfig,
    supervisor: PluginSupervisor,
) -> Arc<AppState> {
    Arc::new(test_app_state(config, supervisor, Vec::new()).await)
}

/// App state with supervisor and extra schemas
pub async fn test_state_with_plugins(
    supervisor: PluginSupervisor,
    extra_schemas: Vec<SchemaDefinition>,
) -> Arc<AppState> {
    Arc::new(test_app_state(AegisConfig::default(), supervisor, extra_schemas).await)
}

#[derive(Default)]
pub struct RecordingNotifier {
    pub events: std::sync::Mutex<Vec<aegis_core::NotificationEvent>>,
}

impl aegis_core::Notifier for RecordingNotifier {
    fn notify(&self, event: aegis_core::NotificationEvent) {
        self.events.lock().unwrap().push(event);
    }
}

impl RecordingNotifier {
    pub fn take(&self) -> Vec<aegis_core::NotificationEvent> {
        let mut guard = self.events.lock().unwrap();
        std::mem::take(&mut *guard)
    }

    #[allow(dead_code)]
    pub fn events(&self) -> Vec<aegis_core::NotificationEvent> {
        self.events.lock().unwrap().clone()
    }
}

pub async fn test_app_state(
    config: AegisConfig,
    supervisor: PluginSupervisor,
    extra_schemas: Vec<SchemaDefinition>,
) -> AppState {
    let adapter = SqliteAdapter::connect("sqlite::memory:", 1).await.unwrap();
    adapter.init().await.unwrap();
    test_app_state_with_db(Arc::new(adapter), config, supervisor, extra_schemas).await
}

/// The `test_app_state` backed by any `DatabaseAdapter` implementation (e.g. Postgres, MySQL)
pub async fn test_app_state_with_db(
    db: Arc<dyn DatabaseAdapter>,
    config: AegisConfig,
    supervisor: PluginSupervisor,
    extra_schemas: Vec<SchemaDefinition>,
) -> AppState {
    let article: SchemaDefinition = serde_json::from_value(serde_json::json!({
        "content_type": "article",
        "label": "Articles",
        "fields": [{ "name": "title", "type": "string", "required": true }]
    }))
    .unwrap();
    let page: SchemaDefinition = serde_json::from_value(serde_json::json!({
        "content_type": "page",
        "label": "Pages",
        "fields": [
            { "name": "layout", "type": "string", "required": false, "nullable": true },
            { "name": "custom_meta", "type": "jsonb", "required": false, "nullable": true }
        ]
    }))
    .unwrap();
    let mut schemas = HashMap::from([("article".to_string(), article), ("page".to_string(), page)]);
    for schema in extra_schemas {
        schemas.insert(schema.content_type.clone(), schema);
    }
    db.run_migrations(&schemas).await.unwrap();
    let cache = Arc::new(MemoryCacheBackend::new());
    let audit = Arc::new(AuditService::from_config(&config.audit, db.clone()));
    let login_limiter = Arc::new(LoginRateLimiter::new(
        cache.clone(),
        config.auth.login_rate_limit.clone(),
    ));
    let base_path = config.server.normalized_base_path().unwrap();
    let locale = config.theme.locale.clone();
    let articles_path = schemas
        .get("article")
        .and_then(|s| s.public_path.clone())
        .unwrap_or_else(|| "/articles".to_string());
    AppState::new(
        config,
        db.clone(),
        Arc::new(LocalStorageBackend::new("target/test_uploads", "/uploads")),
        cache.clone(),
        Arc::new(SessionService::new(cache, 3600).with_api_tokens(db.clone())),
        Arc::new(LocalAuthProvider::new(db)),
        login_limiter,
        schemas,
        supervisor,
        audit,
        Arc::new(
            aegis_theme::ThemeEngine::new(std::path::Path::new("themes"), "default")
                .with_base_path(&base_path)
                .with_articles_path(&articles_path)
                .with_locale(&locale),
        ),
    )
}

/// 実機の PostgreSQL（共有の `aegis_test`）を使うテストの排他ロック。
/// どのテストも同じテーブルを `DROP` して作り直すので、並列に動くと互いのテーブルを壊し、
/// `CREATE INDEX` が `pg_class_relname_nsp_index` の重複で落ちる。使う間は握っておく
pub static POSTGRES_TEST_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// 実機の MySQL を使うテストの排他ロック（理由は [`POSTGRES_TEST_LOCK`] と同じ）
pub static MYSQL_TEST_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// テスト用の共通の CAPTCHA 設定（Turnstile。`verify_url` は手元の siteverify）
pub fn shared_captcha(
    verify_url: String,
    targets: Vec<aegis_captcha::CaptchaTarget>,
) -> aegis_captcha::SharedCaptchaConfig {
    aegis_captcha::SharedCaptchaConfig {
        config: aegis_captcha::CaptchaConfig {
            provider: aegis_captcha::Provider::Turnstile,
            site_key: "site-key".to_string(),
            secret: "secret-key".to_string(),
            fail_open: false,
            timeout_secs: 5,
            verify_url,
            script_url: String::new(),
            widget_class: String::new(),
            response_field: String::new(),
        },
        targets,
    }
}

/// A bus that behaves like Redis (several servers), delivering only inside the test
pub struct SharedBus(pub aegis_cache::MemoryEventBus);

#[async_trait::async_trait]
impl aegis_cache::EventBus for SharedBus {
    async fn publish(&self, topic: &str, payload: &str) -> aegis_core::Result<()> {
        self.0.publish(topic, payload).await
    }

    fn subscribe(&self) -> aegis_cache::BusSubscription {
        self.0.subscribe()
    }

    fn reaches_other_servers(&self) -> bool {
        true
    }
}
