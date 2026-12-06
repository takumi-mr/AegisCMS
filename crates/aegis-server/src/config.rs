//! 設定ファイル全体（`AegisConfig`）と、サーバー自身の `[server]` / `[paths]`。
//! 各セクションの型はそれを使うクレートにある

use aegis_ast::SecurityConfig;
use aegis_audit::AuditConfig;
use aegis_auth::AuthConfig;
use aegis_cache::{CacheConfig, CdnConfig};
use aegis_comments::CommentsConfig;
use aegis_commerce::CommerceConfig;
use aegis_core::{AegisError, Result};
use aegis_db::DatabaseConfig;
use aegis_forum::ForumConfig;
use aegis_notify::NotificationsConfig;
use aegis_runtime::{PluginsConfig, RuntimeConfig};
use aegis_storage::StorageConfig;
use aegis_tags::TagsConfig;
use aegis_theme::ThemeConfig;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// `[captcha]` から作った、送信先ごとの検証用の CAPTCHA。かけていない送信先は `None`
#[derive(Clone, Default)]
pub struct Captchas {
    pub contact: Option<Arc<aegis_captcha::Captcha>>,
    pub newsletter: Option<Arc<aegis_captcha::Captcha>>,
    pub comments: Option<Arc<aegis_captcha::Captcha>>,
    pub forum: Option<Arc<aegis_captcha::Captcha>>,
}

/// `[mcp]` — MCP サーバー（`POST /mcp`）と、MCP クライアント向けの OAuth（`/oauth/*`・`/.well-known/oauth-*`）
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct McpConfig {
    /// `false` なら、MCP も OAuth のエンドポイントも出さない（404）。API トークンでの REST API には影響しない
    pub enabled: bool,
}

impl Default for McpConfig {
    fn default() -> Self {
        Self { enabled: true }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AegisConfig {
    #[serde(default)]
    pub server: ServerConfig,
    #[serde(default)]
    pub database: DatabaseConfig,
    #[serde(default)]
    pub storage: StorageConfig,
    #[serde(default)]
    pub cache: CacheConfig,
    #[serde(default)]
    pub cdn: CdnConfig,
    #[serde(default)]
    pub paths: PathsConfig,
    #[serde(default)]
    pub runtime: RuntimeConfig,
    #[serde(default)]
    pub plugins: PluginsConfig,
    #[serde(default)]
    pub security: SecurityConfig,
    #[serde(default)]
    pub audit: AuditConfig,
    #[serde(default)]
    pub auth: AuthConfig,
    #[serde(default)]
    pub theme: ThemeConfig,
    /// コンテンツの多言語対応（`[i18n]`。docs/i18n.md）
    #[serde(default)]
    pub i18n: crate::i18n::I18nConfig,
    #[serde(default)]
    pub commerce: CommerceConfig,
    /// 会員アカウント（`[members]`。ショップ・掲示板が共通で使う）
    #[serde(default)]
    pub members: aegis_members::MembersConfig,
    #[serde(default)]
    pub notifications: NotificationsConfig,
    #[serde(default)]
    pub comments: CommentsConfig,
    #[serde(default)]
    pub tags: TagsConfig,
    /// MCP サーバーと、そのための OAuth（`[mcp]`。docs/mcp.md）
    #[serde(default)]
    pub mcp: McpConfig,
    /// 宣言的クエリ（`[queries]`。定義は `queries/*.yaml`。docs/queries.md）
    #[serde(default)]
    pub queries: crate::queries::QueriesConfig,
    #[serde(default)]
    pub forum: ForumConfig,
    #[serde(default)]
    pub contact: aegis_contact::ContactConfig,
    #[serde(default)]
    pub newsletter: aegis_newsletter::NewsletterConfig,
    /// 共通の CAPTCHA（`[captcha]`）。`targets` に挙げた送信先にかける。書かなければ使わない
    #[serde(default)]
    pub captcha: Option<aegis_captcha::SharedCaptchaConfig>,
    #[serde(default)]
    pub consent: crate::consent::ConsentConfig,
    /// 前後の記事の選び方（`[adjacent_articles]`）。Admin Studio の値が優先
    #[serde(default)]
    pub adjacent_articles: crate::adjacent::AdjacentArticlesConfig,
    /// プラグインのブロックの埋め込み（`<iframe>`）: 管理者が許可するホストと、同意を待つ区分
    #[serde(default)]
    pub embed: crate::embeds::EmbedConfig,
    /// パッケージストア（`[store]`。docs/store.md）
    #[serde(default)]
    pub store: crate::store::StoreConfig,
    #[cfg(feature = "search")]
    #[serde(default)]
    pub search: crate::search::SearchConfig,
    #[cfg(feature = "analytics")]
    #[serde(default)]
    pub analytics: aegis_analytics::AnalyticsConfig,
    #[cfg(feature = "headless")]
    #[serde(default)]
    pub headless: crate::headless::HeadlessConfig,
}

impl AegisConfig {
    pub fn load_from_file<P: AsRef<Path>>(path: P) -> Result<Self> {
        let content = std::fs::read_to_string(path.as_ref())
            .map_err(|e| AegisError::Config(format!("Failed to read config file: {}", e)))?;
        // `[commerce.customers]` は `[members]` に移した（互換は残さない）。黙って無視すると、
        // 会員アカウントが突然使えなくなるので、起動時に断る
        let raw: toml::Value = toml::from_str(&content)
            .map_err(|e| AegisError::Config(format!("Failed to parse config file: {}", e)))?;
        if raw
            .get("commerce")
            .and_then(|commerce| commerce.get("customers"))
            .is_some()
        {
            return Err(AegisError::Config(
                "[commerce.customers] was renamed to [members] (and it moved out of [commerce]): \
                 move the settings there, set enabled = true, and add public_url if you send \
                 password reset or confirmation emails (see docs/members.md)"
                    .to_string(),
            ));
        }
        // `[forum].allow_anonymous` は `posting` に置き換えた。黙って無視すると、会員だけにしていた
        // 掲示板が突然だれでも書ける状態になるので、起動時に断る
        if raw
            .get("forum")
            .and_then(|forum| forum.get("allow_anonymous"))
            .is_some()
        {
            return Err(AegisError::Config(
                "[forum].allow_anonymous was replaced by [forum].posting: use posting = \"anyone\"                  (was allow_anonymous = true) or posting = \"members\" (was false; members need                  [members].enabled = true). See docs/forum.md"
                    .to_string(),
            ));
        }
        Self::from_toml_value(content, raw, &|name| std::env::var(name).ok())
    }

    /// `"env:NAME"` の値を環境変数に展開してから `AegisConfig` にする（`lookup` は環境変数の読み出し）。
    /// 未設定の変数は警告ログを出して、その項目を既定値にする。`env:` が無ければ、位置つきのエラーを
    /// 出せるよう、元の文字列から直接パースする
    fn from_toml_value(
        content: String,
        mut raw: toml::Value,
        lookup: &dyn Fn(&str) -> Option<String>,
    ) -> Result<Self> {
        let parse_err =
            |e: String| AegisError::Config(format!("Failed to parse config file: {}", e));
        // 型の手がかり。作れなくても（None の項目など）、文字列のまま展開するだけ
        let defaults = toml::Value::try_from(AegisConfig::default()).ok();
        let report = crate::config_env::expand_env(&mut raw, defaults.as_ref(), lookup);
        if report.touched() == 0 {
            return toml::from_str(&content).map_err(|e| parse_err(e.to_string()));
        }
        raw.try_into().map_err(|e| parse_err(e.to_string()))
    }

    /// 共通の CAPTCHA（`[captcha]`）を検査し、`targets` に挙がった送信先ごとの検証用の [`Captchas`] を作る。
    /// コメント・掲示板は、その機能が有効なときだけ作る
    pub fn resolve_captcha(&self) -> Result<Captchas> {
        use aegis_captcha::{Captcha, CaptchaTarget};
        let Some(shared) = &self.captcha else {
            return Ok(Captchas::default());
        };
        shared.validate()?;
        let make = |target: CaptchaTarget, enabled: bool| -> Result<Option<Arc<Captcha>>> {
            (enabled && shared.applies_to(target))
                .then(|| Captcha::new(shared.config.clone(), "[captcha]").map(Arc::new))
                .transpose()
        };
        Ok(Captchas {
            contact: make(CaptchaTarget::Contact, self.contact.enabled)?,
            newsletter: make(CaptchaTarget::Newsletter, self.newsletter.enabled)?,
            comments: make(CaptchaTarget::Comments, self.comments.enabled)?,
            forum: make(CaptchaTarget::Forum, self.forum.enabled)?,
        })
    }

    /// 設定ファイルが存在しない場合のみ既定値を返す。
    /// 読み込み・パースに失敗した場合は黙ってフォールバックせずエラーを返す。
    pub fn load_or_default<P: AsRef<Path>>(path: P) -> Result<Self> {
        let path = path.as_ref();
        if !path.exists() {
            tracing::warn!(
                "Config file {:?} not found - starting with built-in defaults",
                path
            );
            return Ok(Self::default());
        }
        Self::load_from_file(path)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ServerConfig {
    pub host: String,
    pub port: u16,
    /// Optional secret enabling browser-based first administrator setup.
    #[serde(skip_serializing)]
    pub setup_token: Option<String>,
    /// リバースプロキシのサブパス配下で公開する場合のパス（例: `/cms`）。空ならルートで公開。
    /// 読み出しは `normalized_base_path` を使う
    pub base_path: String,
    /// Admin Studio を配信するパス（既定: `/admin`）。推測されにくい名前にすると、CMS の種類の特定や
    /// ログイン画面への総当たりを受けにくくなる。読み出しは `normalized_admin_path` を使う
    pub admin_path: String,
    /// 公開ページに出る識別子（CSS のクラス名・`id`・`data-*` 属性・Cookie と localStorage のキー・JS のグローバル名・
    /// `/_<namespace>/` の配信パス）の接頭辞（既定: `cms`）。読み出しは `namespace` を使う
    pub namespace: String,
    /// 別のオリジンから認証つきの API を呼ぶことを許すオリジン（例: `["https://admin.example.com"]`）。
    /// 既定（空）は、公開の読み取り（`/api/` の外・`/api/v1/public/`・`/api/v1/search`）だけ全オリジン、
    /// それ以外は同一オリジンだけ。`"*"` で全オリジンに全メソッド（前の動き）。docs/configuration.md の 4.3
    pub cors_origins: Vec<String>,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".to_string(),
            port: 8080,
            setup_token: None,
            base_path: String::new(),
            admin_path: DEFAULT_ADMIN_PATH.to_string(),
            namespace: DEFAULT_NAMESPACE.to_string(),
            cors_origins: Vec::new(),
        }
    }
}

/// `[server].namespace` の既定値
pub const DEFAULT_NAMESPACE: &str = "cms";

/// `[server].admin_path` の既定値
pub const DEFAULT_ADMIN_PATH: &str = "/admin";

/// 公開サイト・API のルートと重なるため `admin_path` に使えない名前
const RESERVED_ADMIN_PATHS: &[&str] = &[
    "api",
    "uploads",
    "theme",
    "themes",
    "articles",
    "category",
    "search",
    "products",
    "cart",
    "orders",
    "shop",
    "forum",
    "contact",
    "newsletter",
    "_aegis",
    "comments",
    "tags",
    "health",
    "metrics",
    "feed.xml",
    "sitemap.xml",
    "robots.txt",
    "favicon.ico",
];

impl ServerConfig {
    /// `base_path` を `""`（ルート）または末尾 `/` なしの `/segment[/segment...]` に正規化する。
    /// URL や HTML 属性にそのまま書き込むため、使える文字は `A-Z a-z 0-9 - . _ ~` のみ
    pub fn normalized_base_path(&self) -> Result<String> {
        let trimmed = self.base_path.trim().trim_matches('/');
        if trimmed.is_empty() {
            return Ok(String::new());
        }
        for segment in trimmed.split('/') {
            let valid = !segment.is_empty()
                && segment != "."
                && segment != ".."
                && segment
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~'));
            if !valid {
                return Err(AegisError::Config(format!(
                    "[server].base_path {:?} is invalid: use a path like \"/cms\" (letters, digits, '-', '.', '_', '~')",
                    self.base_path
                )));
            }
        }
        Ok(format!("/{}", trimmed))
    }

    /// `admin_path` を末尾 `/` なしの `/segment` に正規化する（ベースパスは含まない）。
    /// Admin Studio は配信元の 2 階層上（`{admin_path}/assets/*.js` → `/`）を API のルートとみなすため
    /// 1 階層だけ。使える文字は `base_path` と同じで、公開サイト・API のパスとは重ねられない
    pub fn normalized_admin_path(&self) -> Result<String> {
        let trimmed = self.admin_path.trim().trim_matches('/');
        let valid = !trimmed.is_empty()
            && trimmed != "."
            && trimmed != ".."
            && trimmed
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~'));
        if !valid {
            return Err(AegisError::Config(format!(
                "[server].admin_path {:?} is invalid: use a single segment like \"/admin\" (letters, digits, '-', '.', '_', '~')",
                self.admin_path
            )));
        }
        if RESERVED_ADMIN_PATHS.contains(&trimmed.to_ascii_lowercase().as_str()) {
            return Err(AegisError::Config(format!(
                "[server].admin_path {:?} is used by the site or the API: choose another name",
                self.admin_path
            )));
        }
        Ok(format!("/{}", trimmed))
    }

    /// `namespace` を検証して返す。英小文字で始まり、英小文字・数字だけの 16 文字以内
    /// （CSS のクラス名・HTML の `id`・Cookie・URL のパスにそのまま書き込むため）
    pub fn normalized_namespace(&self) -> Result<String> {
        let ns = self.namespace.trim();
        let valid = !ns.is_empty()
            && ns.len() <= 16
            && ns.as_bytes()[0].is_ascii_lowercase()
            && ns
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
        if !valid {
            return Err(AegisError::Config(format!(
                "[server].namespace {:?} is invalid: use lowercase letters and digits, starting with a letter (up to 16 characters)",
                self.namespace
            )));
        }
        Ok(ns.to_string())
    }

    /// 検証済みの `namespace`（起動時に `normalized_namespace` で検証する。不正な値なら既定値）
    pub fn namespace(&self) -> String {
        self.normalized_namespace()
            .unwrap_or_else(|_| DEFAULT_NAMESPACE.to_string())
    }

    /// 検証済みの `admin_path`（起動時に `normalized_admin_path` で検証する。不正な値なら既定の `/admin`）
    pub fn admin_path(&self) -> String {
        self.normalized_admin_path()
            .unwrap_or_else(|_| DEFAULT_ADMIN_PATH.to_string())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PathsConfig {
    pub schemas_dir: PathBuf,
    /// プラグインのインストール先（アップロード・ストアで入れる場所）。同梱のものは `bundled_plugins_dir`
    pub plugins_dir: PathBuf,
    /// 同梱のプラグイン（読み取り専用。書かなければ使わない）。同じ名前は `plugins_dir` を優先する
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bundled_plugins_dir: Option<PathBuf>,
    pub admin_dist_dir: PathBuf,
    /// テーマのインストール先（アップロード・ストアで入れる場所）。同梱のものは `bundled_themes_dir`
    #[serde(default = "default_themes_dir")]
    pub themes_dir: PathBuf,
    /// 同梱のテーマ（読み取り専用。書かなければ使わない）。同じ ID は `themes_dir` を優先する
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bundled_themes_dir: Option<PathBuf>,
    /// 宣言的クエリの定義（`queries/*.yaml`）を置くディレクトリ
    #[serde(default = "default_queries_dir")]
    pub queries_dir: PathBuf,
    /// `core/widget` ブロックで `<iframe>` 埋め込みする静的ウィジェット（`widgets/<name>/index.html`）を置くディレクトリ
    #[serde(default = "default_widgets_dir")]
    pub widgets_dir: PathBuf,
}

impl PathsConfig {
    /// プラグインを探すディレクトリ（インストール先 → 同梱の順）
    pub fn plugin_dirs(&self) -> Vec<PathBuf> {
        std::iter::once(self.plugins_dir.clone())
            .chain(self.bundled_plugins_dir.clone())
            .collect()
    }
}

fn default_queries_dir() -> PathBuf {
    PathBuf::from("queries")
}

fn default_widgets_dir() -> PathBuf {
    PathBuf::from("widgets")
}

fn default_themes_dir() -> PathBuf {
    PathBuf::from("themes")
}

impl Default for PathsConfig {
    fn default() -> Self {
        Self {
            schemas_dir: PathBuf::from("schemas"),
            plugins_dir: PathBuf::from("plugins"),
            bundled_plugins_dir: None,
            admin_dist_dir: PathBuf::from("admin/dist"),
            themes_dir: default_themes_dir(),
            bundled_themes_dir: None,
            queries_dir: default_queries_dir(),
            widgets_dir: default_widgets_dir(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aegis_audit::AuditSinkKind;
    use aegis_cache::CdnProviderKind;

    /// `[commerce.customers]` は `[members]` に移った。黙って無視せず、移行を案内して断る
    #[test]
    fn test_legacy_customers_section_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("aegis.toml");

        std::fs::write(
            &path,
            "[commerce]
enabled = true
[commerce.customers]
enabled = true
",
        )
        .unwrap();
        let err = AegisConfig::load_from_file(&path).unwrap_err().to_string();
        assert!(
            err.contains("[commerce.customers]") && err.contains("[members]"),
            "{err}"
        );

        std::fs::write(
            &path,
            "[commerce]
enabled = true
[members]
enabled = true
",
        )
        .unwrap();
        let config = AegisConfig::load_from_file(&path).unwrap();
        assert!(config.members.enabled);
        // 書かなければ使わない
        assert!(!AegisConfig::default().members.enabled);
    }

    /// `"env:NAME"` は全項目で展開する。未設定なら警告して既定値、型は既定値に合わせる
    #[test]
    fn test_env_values_are_expanded_with_default_fallback() {
        let src = "[server]\nport = \"env:T_PORT\"\nhost = \"env:T_HOST_UNSET\"\n\
                   [database]\nurl = \"env:T_DB\"\n";
        let raw: toml::Value = toml::from_str(src).unwrap();
        let config = AegisConfig::from_toml_value(src.to_string(), raw, &|name| match name {
            "T_PORT" => Some("9100".to_string()),
            "T_DB" => Some("sqlite://x.db".to_string()),
            _ => None,
        })
        .unwrap();
        assert_eq!(config.server.port, 9100);
        assert_eq!(config.server.host, ServerConfig::default().host);
        assert_eq!(config.database.url, "sqlite://x.db");
    }

    /// `[forum].allow_anonymous` は `posting` に置き換えた。黙って無視せず、断る
    #[test]
    fn test_legacy_forum_allow_anonymous_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("aegis.toml");

        std::fs::write(
            &path,
            "[forum]
enabled = true
allow_anonymous = false
",
        )
        .unwrap();
        let err = AegisConfig::load_from_file(&path).unwrap_err().to_string();
        assert!(
            err.contains("allow_anonymous") && err.contains("posting"),
            "{err}"
        );

        std::fs::write(
            &path,
            "[forum]
enabled = true
posting = \"members\"
",
        )
        .unwrap();
        let config = AegisConfig::load_from_file(&path).unwrap();
        assert_eq!(config.forum.posting, aegis_forum::ForumPosting::Members);
        assert_eq!(
            AegisConfig::default().forum.posting,
            aegis_forum::ForumPosting::Anyone
        );
    }

    #[test]
    fn test_plugin_settings() {
        let config: AegisConfig = toml::from_str(
            r#"
            [plugins]
            enabled = ["shop-rules"]

            [plugins.settings.shop-rules]
            shipping_fee = 500
            coupons = "SAVE10:10%"
            secret = "env:AEGIS_TEST_PLUGIN_SECRET"
            regions = ["Tokyo", "Osaka"]
            "#,
        )
        .unwrap();
        let plugins = &config.plugins;
        assert_eq!(
            plugins.setting("shop-rules", "shipping_fee").as_deref(),
            Some("500")
        );
        assert_eq!(
            plugins.setting("shop-rules", "coupons").as_deref(),
            Some("SAVE10:10%")
        );
        assert_eq!(
            plugins.setting("shop-rules", "regions").as_deref(),
            Some(r#"["Tokyo","Osaka"]"#)
        );
        assert_eq!(plugins.setting("shop-rules", "secret"), None);
        assert_eq!(plugins.setting("other", "coupons"), None);
    }

    #[test]
    fn test_cdn_config_parsing() {
        let default = AegisConfig::default();
        assert!(!default.cdn.enabled);
        assert_eq!(default.cdn.provider, CdnProviderKind::None);
        assert!(default.cdn.emit_headers);

        let config: AegisConfig = toml::from_str(
            r#"
            [cdn]
            enabled = true
            provider = "cloudflare"
            emit_headers = true

            [cdn.cloudflare]
            zone_id = "zone_123"
            api_token = "tok_abc"
            "#,
        )
        .unwrap();
        assert!(config.cdn.enabled);
        assert_eq!(config.cdn.provider, CdnProviderKind::Cloudflare);
        assert_eq!(config.cdn.cloudflare.zone_id, "zone_123");
        assert!(config.cdn.validate().is_ok());
    }

    #[test]
    fn test_bundled_config_files_parse() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../config");
        for name in ["default.toml", "docker.toml"] {
            let path = root.join(name);
            if let Err(e) = AegisConfig::load_from_file(&path) {
                panic!("{:?} failed to parse: {}", path, e);
            }
        }

        // No plugin is enabled by default: the official ones come from the store, and a listed plugin
        // that is not installed stops the server from starting
        let default = AegisConfig::load_from_file(root.join("default.toml")).unwrap();
        assert!(default.plugins.enabled.is_empty());

        let docker = AegisConfig::load_from_file(root.join("docker.toml")).unwrap();
        assert!(docker.plugins.enabled.is_empty());
        assert_eq!(docker.server.host, "0.0.0.0");
        assert_eq!(
            docker.storage.local.upload_dir,
            PathBuf::from("/app/data/uploads")
        );
    }

    #[test]
    fn test_mcp_is_on_unless_it_is_turned_off() {
        assert!(AegisConfig::default().mcp.enabled);
        let config: AegisConfig = toml::from_str(
            "[mcp]
enabled = false",
        )
        .unwrap();
        assert!(!config.mcp.enabled);
        // 書かなければ、これまでどおり出す
        let config: AegisConfig = toml::from_str(
            "[server]
port = 9000",
        )
        .unwrap();
        assert!(config.mcp.enabled);
    }

    #[test]
    fn test_partial_sections_fall_back_to_field_defaults() {
        let config: AegisConfig = toml::from_str(
            r#"
            [server]
            port = 9000

            [storage.s3]
            bucket = "my-bucket"
            "#,
        )
        .unwrap();

        assert_eq!(config.server.port, 9000);
        assert_eq!(config.server.host, "127.0.0.1");
        assert_eq!(config.storage.s3.bucket, "my-bucket");
        assert_eq!(config.storage.s3.region, "auto");
        assert!(config.storage.s3.access_key_id.is_empty());
        assert!(!config.storage.s3.force_path_style);
    }

    #[test]
    fn test_audit_config_parsing() {
        let default = AegisConfig::default();
        assert!(default.audit.enabled);
        assert_eq!(default.audit.sinks, vec![AuditSinkKind::Database]);

        let config: AegisConfig = toml::from_str(
            r#"
            [audit]
            sinks = ["database", "log", "prometheus"]
            retention_days = 90
            "#,
        )
        .unwrap();
        assert_eq!(config.audit.retention_days, 90);
        assert_eq!(config.audit.purge_interval_secs, 3600);
        assert_eq!(default.audit.retention_days, 0);
        assert!(config.audit.enabled);
        assert_eq!(
            config.audit.sinks,
            vec![
                AuditSinkKind::Database,
                AuditSinkKind::Log,
                AuditSinkKind::Prometheus
            ]
        );

        let invalid: std::result::Result<AegisConfig, _> =
            toml::from_str("[audit]\nsinks = [\"cloudwatch\"]\n");
        assert!(invalid.is_err());
    }

    #[test]
    fn test_login_rate_limit_config_parsing() {
        let default = AegisConfig::default();
        assert!(default.auth.login_rate_limit.enabled);
        assert_eq!(default.auth.login_rate_limit.max_failures_per_user, 5);

        let config: AegisConfig =
            toml::from_str("[auth.login_rate_limit]\nmax_failures_per_ip = 0\n").unwrap();
        assert_eq!(config.auth.login_rate_limit.max_failures_per_ip, 0);
        assert_eq!(config.auth.login_rate_limit.window_secs, 900);
    }

    #[test]
    fn test_storage_upload_limit() {
        let default = AegisConfig::default();
        assert_eq!(default.storage.max_upload_mb, 10);
        assert_eq!(default.storage.max_upload_bytes(), 10 * 1024 * 1024);

        let config: AegisConfig = toml::from_str("[storage]\nmax_upload_mb = 25\n").unwrap();
        assert_eq!(config.storage.max_upload_bytes(), 25 * 1024 * 1024);
    }

    #[test]
    fn test_load_or_default_missing_file_uses_defaults() {
        let config = AegisConfig::load_or_default("does/not/exist.toml").unwrap();
        assert_eq!(config.server.port, 8080);
        assert_eq!(config.server.base_path, "");
    }

    #[test]
    fn test_load_or_default_rejects_invalid_file() {
        let path =
            std::env::temp_dir().join(format!("aegis-invalid-config-{}.toml", std::process::id()));
        std::fs::write(&path, "[server]\nport = \"not-a-number\"\n").unwrap();
        let result = AegisConfig::load_or_default(&path);
        let _ = std::fs::remove_file(&path);
        assert!(result.is_err());
    }

    #[test]
    fn test_normalized_admin_path() {
        let admin = |value: &str| {
            ServerConfig {
                admin_path: value.to_string(),
                ..Default::default()
            }
            .normalized_admin_path()
        };
        assert_eq!(
            ServerConfig::default().normalized_admin_path().unwrap(),
            "/admin"
        );
        assert_eq!(admin("studio-7f3k").unwrap(), "/studio-7f3k");
        assert_eq!(admin(" /back_office/ ").unwrap(), "/back_office");
        for invalid in [
            "",
            "/",
            "/a/b",
            "/..",
            "/x?y",
            "/a b",
            "/api",
            "/Uploads",
            "/feed.xml",
        ] {
            assert!(admin(invalid).is_err(), "{} should be rejected", invalid);
        }
        let invalid = ServerConfig {
            admin_path: "/api".to_string(),
            ..Default::default()
        };
        assert_eq!(invalid.admin_path(), "/admin");
    }

    #[test]
    fn test_normalized_base_path() {
        let base = |value: &str| {
            ServerConfig {
                base_path: value.to_string(),
                ..Default::default()
            }
            .normalized_base_path()
        };
        assert_eq!(base("").unwrap(), "");
        assert_eq!(base("/").unwrap(), "");
        assert_eq!(base("cms").unwrap(), "/cms");
        assert_eq!(base("/cms/").unwrap(), "/cms");
        assert_eq!(base(" /sites/cms_2.v1 ").unwrap(), "/sites/cms_2.v1");
        for invalid in ["/a//b", "/../cms", "/cms?x=1", "/c ms", "/cms#top", "/\"x"] {
            assert!(base(invalid).is_err(), "{} should be rejected", invalid);
        }
    }

    #[test]
    fn test_plugins_and_theme_signature_config() {
        let config: AegisConfig = toml::from_str("").unwrap();
        assert!(config.plugins.enabled.is_empty());
        assert!(config.plugins.validate().is_ok());
        assert!(config.theme.validate().is_ok());

        let config: AegisConfig =
            toml::from_str("[plugins]\nenabled = [\"slack-notifier\", \"seo_tools\"]\n").unwrap();
        assert_eq!(config.plugins.enabled, vec!["slack-notifier", "seo_tools"]);
        assert!(config.plugins.validate().is_ok());

        for invalid in [r#"["../etc"]"#, r#"["Slack"]"#, r#"["a", "a"]"#] {
            let config: AegisConfig =
                toml::from_str(&format!("[plugins]\nenabled = {}\n", invalid)).unwrap();
            assert!(config.plugins.validate().is_err(), "{}", invalid);
        }

        // require_signatures = true without trusted_public_keys is rejected
        let config: AegisConfig = toml::from_str("[plugins]\nrequire_signatures = true\n").unwrap();
        assert!(config.plugins.validate().is_err());

        let config: AegisConfig = toml::from_str(
            r#"
            [theme]
            active = "default"
            site_title = "Site"
            site_description = "Desc"
            require_signatures = true
            "#,
        )
        .unwrap();
        assert!(config.theme.validate().is_err());

        // require_signatures = true with valid 32-byte hex key succeeds
        let valid_key = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let config: AegisConfig = toml::from_str(&format!(
            "[plugins]\nrequire_signatures = true\ntrusted_public_keys = [\"{}\"]\n",
            valid_key
        ))
        .unwrap();
        assert!(config.plugins.validate().is_ok());
    }
}
