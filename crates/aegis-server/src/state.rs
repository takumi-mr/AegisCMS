use crate::config::AegisConfig;
use crate::headers::HeaderOverrides;
use crate::plugin_registry::PluginRegistry;
use crate::seo::SeoOverrides;
use crate::site::{SiteInfo, SiteOverrides};
use crate::system::{SystemOverrides, SystemSettings};
use aegis_audit::AuditService;
use aegis_auth::invitation::InvitationService;
use aegis_auth::password_reset::PasswordResetService;
use aegis_auth::registration::RegistrationService;
use aegis_auth::{LoginRateLimiter, SessionService};
use aegis_cache::{create_cdn_purger, CdnPurger, EventBus, MemoryEventBus, NoopCdnPurger};
use aegis_core::{AuthProvider, CacheBackend, Notifier, StorageBackend};
use aegis_db::DatabaseAdapter;
use aegis_runtime::PluginSupervisor;
use aegis_schema::SchemaDefinition;
use aegis_theme::ThemeEngine;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::RwLock;

#[derive(Clone)]
pub struct AppState {
    pub config: AegisConfig,
    pub db: Arc<dyn DatabaseAdapter>,
    pub storage: Arc<dyn StorageBackend>,
    #[allow(dead_code)]
    pub cache: Arc<dyn CacheBackend>,
    /// CDN の Cache-Tag パージャー（`[cdn]`。無効時は `NoopCdnPurger`）
    pub cdn: Arc<dyn CdnPurger>,
    /// サーバー間の変更の知らせ（`[cache]` と同じバックエンド。メモリならこのプロセスの中だけ）
    pub bus: Arc<dyn EventBus>,
    pub sessions: Arc<SessionService>,
    /// ログイン（`POST /api/v1/auth/session`）で資格情報を検証するプロバイダ
    pub auth_provider: Arc<dyn AuthProvider>,
    /// ログイン失敗回数の制限（`[auth.login_rate_limit]`）
    pub login_limiter: Arc<LoginRateLimiter>,
    pub schemas: Arc<RwLock<HashMap<String, SchemaDefinition>>>,
    /// スキーマの `public_path`（コンテンツ型 → `/news` など）。起動時に決まり、URL を作る側が同期で引く
    pub public_paths: Arc<HashMap<String, String>>,
    /// 宣言的クエリ（`queries/*.yaml`。結果はテーマのグローバル変数 `queries`）
    pub queries: Arc<crate::queries::QueryService>,
    pub supervisor: Arc<RwLock<PluginSupervisor>>,
    /// 有効なプラグインの一覧と、Admin Studio からの切り替え（`supervisor` を差し替える）
    pub plugin_registry: Arc<PluginRegistry>,
    pub audit: Arc<AuditService>,
    pub theme: Arc<ThemeEngine>,
    /// リンク切れ検査サービス
    pub broken_links: Arc<crate::broken_links::BrokenLinksService>,
    /// 関連記事の推薦・抽出ストラテジー
    pub related_strategy: Arc<dyn crate::related::RelatedArticlesStrategy>,
    /// 動的プラグイン設定（管理画面から変更された設定値のキャッシュ）
    pub plugin_settings: Arc<std::sync::RwLock<HashMap<String, HashMap<String, String>>>>,
    /// Admin Studio から変更したサイト名・favicon（`[theme]` より優先。DB の `_aegis_settings`）
    pub site: Arc<std::sync::RwLock<SiteOverrides>>,
    /// スキーマファイルの `public_path`（Admin Studio の上書きを当てる前の値。型名 → 値）。
    /// 起動時に記録する。無い型は、いま動いている値と同じ
    pub public_path_files: Arc<HashMap<String, Option<String>>>,
    /// Admin Studio から変更した前後の記事の選び方（`[adjacent_articles]` より優先。DB の `_aegis_settings`）
    pub adjacent: Arc<std::sync::RwLock<crate::adjacent::AdjacentOverrides>>,
    /// Admin Studio から変更した SEO & Bot 設定（DB の `_aegis_settings`）
    pub seo: Arc<std::sync::RwLock<SeoOverrides>>,
    /// Admin Studio から変更した共通ヘッダーおよび防御ヘッダー設定（DB の `_aegis_settings`）
    pub headers: Arc<std::sync::RwLock<HeaderOverrides>>,
    /// リダイレクトの規則（DB の `_aegis_settings`。ページが 404 のときだけ見る）
    pub redirects: Arc<tokio::sync::RwLock<crate::redirects::RedirectTable>>,
    /// お知らせバナー（DB の `_aegis_settings`。期間内で有効なものを公開ページに差し込む）
    pub notices: Arc<tokio::sync::RwLock<crate::notices::NoticeList>>,
    pub system: Arc<std::sync::RwLock<SystemOverrides>>,
    pub(crate) system_update_lock: Arc<tokio::sync::Mutex<()>>,
    /// テーマの切り替え（保存とメモリの入れ替え）を 1 つずつにする
    pub(crate) theme_switch_lock: Arc<tokio::sync::Mutex<()>>,
    /// パッケージの導入と、ほかのサーバーからの取り込みを 1 つずつにする
    pub(crate) package_lock: Arc<tokio::sync::Mutex<()>>,
    /// 外部 IdP ログイン（`[auth.oidc]`）。無効なら `None`
    pub oidc: Option<SsoLogin>,
    /// 外部 IdP ログイン（`[auth.saml]`）。無効なら `None`
    pub saml: Option<SamlLogin>,
    /// EC（`[commerce]`）。無効なら `None`
    pub commerce: Option<Arc<aegis_commerce::CommerceService>>,
    /// 会員アカウント（EC 顧客・`_aegis_users` とは別管理）。無効なら `None`
    pub members: Option<Arc<aegis_members::MemberService>>,
    /// 商品レビュー。無効なら `None`
    pub reviews: Option<Arc<aegis_commerce::ReviewService>>,
    /// 読者のコメント（`[comments]`）。無効なら `None`
    pub comments: Option<Arc<aegis_comments::CommentService>>,
    /// タグ（`[tags]`）。無効なら `None`
    pub tags: Option<Arc<aegis_tags::TagService>>,
    /// 掲示板（`[forum]`）。無効なら `None`
    pub forum: Option<Arc<aegis_forum::ForumService>>,
    /// 問い合わせフォーム（`[contact]`）。無効なら `None`
    pub contact: Option<Arc<aegis_contact::ContactService>>,
    /// ニュースレター（`[newsletter]`）。無効なら `None`
    pub newsletter: Option<Arc<aegis_newsletter::NewsletterService>>,
    /// 送信先ごとの CAPTCHA（`[captcha]`）。掲示板はログインしていない投稿者だけにかける
    pub captcha: crate::config::Captchas,
    /// 自動翻訳（`[i18n.translation].provider`）のプラグイン。使わないなら `None`
    pub translator: Option<Arc<crate::translator::PluginTranslator>>,
    /// 通知（`[notifications]`）。無効なら `None`
    pub notifier: Option<Arc<dyn Notifier>>,
    /// 通知の管理（Admin Studio のテンプレート編集・テスト送信・送信待ち）。`notifier` と同じもの
    pub notifications: Option<aegis_notify::NotificationService>,
    /// Admin Studio からのアカウント登録（`[auth.registration]`）。無効なら `None`
    pub registration: Option<Arc<Registration>>,
    /// パスワード再設定（`[auth.password_reset]`）。無効なら `None`
    pub password_reset: Option<Arc<PasswordReset>>,
    /// 招待リンク（`[auth.invitation]`）。無効なら `None`
    pub invitation: Option<Arc<Invitation>>,
    /// Admin Studio の URL
    pub admin_url: Option<String>,
    /// サイト内検索（`[search]`）。無効なら `None`
    #[cfg(feature = "search")]
    pub search: Option<Arc<crate::search::SiteSearch>>,
    /// アクセス解析（`[analytics]`）。無効なら `None`
    #[cfg(feature = "analytics")]
    pub analytics: Option<Arc<aegis_analytics::AnalyticsService>>,
}

/// シングルサインオン（OpenID Connect / SAML）の設定済みプロバイダと、ログイン画面・リダイレクトに使う値
#[derive(Clone)]
pub struct SsoLogin {
    /// `initiate_login` で IdP への URL を作り、`authenticate` で IdP からの戻りを検証する
    pub provider: Arc<dyn AuthProvider>,
    /// ログイン画面のボタンに表示する名前
    pub display_name: String,
    /// ログイン後（成功・失敗とも）に戻る Admin Studio の URL
    pub post_login_redirect: String,
}

/// SAML ログイン
#[derive(Clone)]
pub struct SamlLogin {
    pub sso: SsoLogin,
    /// IdP に登録する SP メタデータ（`GET /api/v1/auth/saml/metadata`）
    pub metadata: String,
}

/// アカウント登録に使う部品
pub struct Registration {
    pub service: RegistrationService,
    /// 確認メールを送る通知
    pub notifier: Arc<dyn Notifier>,
    /// 確認リンクの開き先の Admin Studio の URL（`#verify-email=<トークン>` を付ける）
    pub admin_url: String,
}

/// パスワード再設定に使う部品
pub struct PasswordReset {
    pub service: PasswordResetService,
    pub notifier: Arc<dyn Notifier>,
    pub admin_url: String,
}

/// 招待リンクに使う部品
pub struct Invitation {
    pub service: InvitationService,
    pub notifier: Arc<dyn Notifier>,
    pub admin_url: String,
}

impl AppState {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        config: AegisConfig,
        db: Arc<dyn DatabaseAdapter>,
        storage: Arc<dyn StorageBackend>,
        cache: Arc<dyn CacheBackend>,
        sessions: Arc<SessionService>,
        auth_provider: Arc<dyn AuthProvider>,
        login_limiter: Arc<LoginRateLimiter>,
        schemas: HashMap<String, SchemaDefinition>,
        supervisor: PluginSupervisor,
        audit: Arc<AuditService>,
        theme: Arc<ThemeEngine>,
    ) -> Self {
        let plugin_registry = Arc::new(PluginRegistry::new(None, config.plugins.enabled.clone()));
        let cdn = create_cdn_purger(&config.cdn).unwrap_or_else(|_| Arc::new(NoopCdnPurger));
        let public_paths = schemas
            .values()
            .filter_map(|s| Some((s.content_type.clone(), s.public_path.clone()?)))
            .collect();
        Self {
            config,
            db,
            storage,
            cache,
            cdn,
            bus: Arc::new(MemoryEventBus::new()),
            sessions,
            auth_provider,
            login_limiter,
            public_paths: Arc::new(public_paths),
            schemas: Arc::new(RwLock::new(schemas)),
            queries: Arc::new(crate::queries::QueryService::empty(Default::default())),
            supervisor: Arc::new(RwLock::new(supervisor)),
            plugin_registry,
            audit,
            theme,
            broken_links: Arc::new(crate::broken_links::BrokenLinksService::new()),
            related_strategy: Arc::new(crate::related::TagCategoryRelatedStrategy::new()),
            plugin_settings: Arc::new(std::sync::RwLock::new(HashMap::new())),
            site: Arc::new(std::sync::RwLock::new(SiteOverrides::default())),
            public_path_files: Arc::new(HashMap::new()),
            adjacent: Arc::new(std::sync::RwLock::new(Default::default())),
            seo: Arc::new(std::sync::RwLock::new(SeoOverrides::default())),
            headers: Arc::new(std::sync::RwLock::new(HeaderOverrides::default())),
            redirects: Arc::new(tokio::sync::RwLock::new(
                crate::redirects::RedirectTable::default(),
            )),
            notices: Arc::new(tokio::sync::RwLock::new(
                crate::notices::NoticeList::default(),
            )),
            system: Arc::new(std::sync::RwLock::new(SystemOverrides::default())),
            system_update_lock: Arc::new(tokio::sync::Mutex::new(())),
            theme_switch_lock: Arc::new(tokio::sync::Mutex::new(())),
            package_lock: Arc::new(tokio::sync::Mutex::new(())),
            oidc: None,
            saml: None,
            commerce: None,
            members: None,
            reviews: None,
            comments: None,
            tags: None,
            forum: None,
            contact: None,
            newsletter: None,
            captcha: Default::default(),
            translator: None,
            notifier: None,
            notifications: None,
            registration: None,
            password_reset: None,
            invitation: None,
            admin_url: None,
            #[cfg(feature = "search")]
            search: None,
            #[cfg(feature = "analytics")]
            analytics: None,
        }
    }

    /// 記事の公開 URL の先頭（`/articles`、記事のスキーマの `public_path` があればそれ。`base_path` を除く）
    pub fn article_prefix(&self) -> &str {
        self.public_paths
            .get("article")
            .map_or("/articles", String::as_str)
    }

    /// 関連記事の推薦ストラテジーを差し替える
    #[allow(dead_code)]
    pub fn with_related_strategy(
        mut self,
        strategy: Arc<dyn crate::related::RelatedArticlesStrategy>,
    ) -> Self {
        self.related_strategy = strategy;
        self
    }

    /// CDN パージャーを差し替える（起動時の初期化やテスト用）
    #[allow(dead_code)]
    pub fn with_cdn(mut self, cdn: Arc<dyn CdnPurger>) -> Self {
        self.cdn = cdn;
        self
    }

    /// 掲示板（`[forum]`）を有効にする
    pub fn with_forum(mut self, forum: aegis_forum::ForumService) -> Self {
        self.forum = Some(Arc::new(forum));
        self
    }

    /// 掲示板が使うサーバーの部品（`ForumService::new` に渡す）
    pub fn forum_deps(&self, db: Arc<dyn DatabaseAdapter>) -> aegis_forum::ForumDeps {
        aegis_forum::ForumDeps {
            db,
            cache: self.cache.clone(),
            audit: self.audit.clone(),
            notifier: self.notifier.clone(),
            site_url: self
                .config
                .commerce
                .public_url
                .trim()
                .trim_end_matches('/')
                .to_string(),
            admin_url: self.admin_url.clone().unwrap_or_default(),
        }
    }

    /// 公開サイトの名前と favicon（Admin Studio で変更した値 → `[theme]` の順）
    pub fn site(&self) -> SiteInfo {
        let overrides = self
            .site
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        SiteInfo::resolve(&self.config.theme, &overrides, &crate::i18n::current())
    }

    /// 前後の記事の選び方（Admin Studio の値 → `[adjacent_articles]` → 以前のプラグインの設定 → 既定値）
    pub fn adjacent(&self) -> crate::adjacent::AdjacentSettings {
        let overrides = *self
            .adjacent
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        crate::adjacent::resolve(self.adjacent_defaults(), &overrides)
    }

    /// 前後の記事の選び方の、設定ファイルの値（Admin Studio で戻したときの値）
    pub fn adjacent_defaults(&self) -> crate::adjacent::AdjacentSettings {
        crate::adjacent::defaults(&self.config.adjacent_articles, &self.config.plugins)
    }

    /// 公開サイトの SEO & Bot 設定
    pub fn seo(&self) -> SeoOverrides {
        self.seo
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// 共通ページヘッダーおよび防御ヘッダー設定
    /// システム運用設定
    pub fn system(&self) -> SystemSettings {
        let overrides = self
            .system
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        let mut resolved = SystemSettings::resolve(&self.config, &overrides);
        if overrides.registration_enabled.is_none() && self.registration.is_some() {
            resolved.registration_enabled = true;
        }
        if overrides.comments_enabled.is_none() && self.comments.is_some() {
            resolved.comments_enabled = true;
        }
        if overrides.forum_enabled.is_none() && self.forum.is_some() {
            resolved.forum_enabled = true;
        }
        resolved
    }

    pub fn headers(&self) -> HeaderOverrides {
        self.headers
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// EC（`[commerce]`）を有効にする
    pub fn with_commerce(mut self, commerce: aegis_commerce::CommerceService) -> Self {
        self.commerce = Some(Arc::new(commerce));
        self
    }

    /// 会員アカウントサービスを有効にする
    pub fn with_members(mut self, members: aegis_members::MemberService) -> Self {
        self.members = Some(Arc::new(members));
        self
    }

    /// レビューサービスを有効にする
    pub fn with_reviews(mut self, reviews: aegis_commerce::ReviewService) -> Self {
        self.reviews = Some(Arc::new(reviews));
        self
    }

    /// EC が使うサーバーの部品（`CommerceService::new` に渡す）
    pub fn commerce_deps(&self) -> aegis_commerce::CommerceDeps {
        aegis_commerce::CommerceDeps {
            db: self.db.clone(),
            cache: self.cache.clone(),
            schemas: self.schemas.clone(),
            supervisor: self.supervisor.clone(),
            audit: self.audit.clone(),
            notifier: self.notifier.clone(),
        }
    }

    /// タグ（`[tags]`）を有効にする
    pub fn with_tags(mut self, tags: aegis_tags::TagService) -> Self {
        self.tags = Some(Arc::new(tags));
        self
    }

    /// コメント（`[comments]`）を有効にする
    pub fn with_comments(mut self, comments: aegis_comments::CommentService) -> Self {
        self.comments = Some(Arc::new(comments));
        self
    }

    /// 問い合わせフォーム（`[contact]`）を有効にする
    pub fn with_contact(mut self, contact: aegis_contact::ContactService) -> Self {
        self.contact = Some(Arc::new(contact));
        self
    }

    /// ニュースレター（`[newsletter]`）を有効にする
    pub fn with_newsletter(mut self, newsletter: aegis_newsletter::NewsletterService) -> Self {
        self.newsletter = Some(Arc::new(newsletter));
        self
    }

    /// 自動翻訳のプラグインを設定する
    pub fn with_translator(mut self, translator: crate::translator::PluginTranslator) -> Self {
        self.translator = Some(Arc::new(translator));
        self
    }

    /// 送信先ごとの CAPTCHA（`[captcha]`）を設定する。問い合わせ・ニュースレターの部品を作る前に呼ぶ
    pub fn with_captcha(mut self, captcha: crate::config::Captchas) -> Self {
        self.captcha = captcha;
        self
    }

    /// ニュースレターが使うサーバーの部品（`NewsletterService::new` に渡す）。通知を設定した後に呼ぶ
    pub fn newsletter_deps(&self) -> aegis_newsletter::NewsletterDeps {
        aegis_newsletter::NewsletterDeps {
            db: self.db.clone(),
            cache: self.cache.clone(),
            audit: self.audit.clone(),
            notifier: self.notifier.clone(),
            captcha: self.captcha.newsletter.clone(),
            site_url: self
                .config
                .commerce
                .public_url
                .trim()
                .trim_end_matches('/')
                .to_string(),
        }
    }

    /// 問い合わせフォームが使うサーバーの部品（`ContactService::new` に渡す）。通知と Admin Studio の URL を
    /// 設定した後に呼ぶ
    pub fn contact_deps(&self) -> aegis_contact::ContactDeps {
        aegis_contact::ContactDeps {
            db: self.db.clone(),
            cache: self.cache.clone(),
            audit: self.audit.clone(),
            storage: self.storage.clone(),
            notifier: self.notifier.clone(),
            admin_url: self.admin_url.clone().unwrap_or_default(),
            captcha: self.captcha.contact.clone(),
        }
    }

    /// コメントが使うサーバーの部品（`CommentService::new` に渡す）。通知と Admin Studio の URL を
    /// 設定した後に呼ぶ
    pub fn comment_deps(&self) -> aegis_comments::CommentDeps {
        let config = self.config.clone();
        aegis_comments::CommentDeps {
            db: self.db.clone(),
            cache: self.cache.clone(),
            schemas: self.schemas.clone(),
            supervisor: self.supervisor.clone(),
            audit: self.audit.clone(),
            notifier: self.notifier.clone(),
            links: aegis_comments::Links {
                content_url: Arc::new(move |content_type, slug| {
                    crate::site::content_url(&config, content_type, slug)
                }),
                site_url: self
                    .config
                    .commerce
                    .public_url
                    .trim()
                    .trim_end_matches('/')
                    .to_string(),
                admin_url: self.admin_url.clone().unwrap_or_default(),
            },
        }
    }

    /// 通知（`[notifications]`）を有効にする。EC より先に設定する（`commerce_deps` が使う）
    pub fn with_notifier(mut self, notifier: Arc<dyn Notifier>) -> Self {
        self.notifier = Some(notifier);
        self
    }

    /// 通知を有効にし、Admin Studio から管理できるようにする（`with_notifier` を兼ねる）
    pub fn with_notifications(self, service: aegis_notify::NotificationService) -> Self {
        let mut state = self.with_notifier(Arc::new(service.clone()));
        state.notifications = Some(service);
        state
    }

    /// アカウント登録（`[auth.registration]`）を有効にする
    pub fn with_registration(mut self, registration: Registration) -> Self {
        self.registration = Some(Arc::new(registration));
        self
    }

    /// パスワード再設定（`[auth.password_reset]`）を有効にする
    pub fn with_password_reset(mut self, reset: PasswordReset) -> Self {
        self.password_reset = Some(Arc::new(reset));
        self
    }

    /// 招待リンク（`[auth.invitation]`）を有効にする
    pub fn with_invitation(mut self, invitation: Invitation) -> Self {
        self.invitation = Some(Arc::new(invitation));
        self
    }

    /// Admin Studio の URL を設定する
    pub fn with_admin_url(mut self, url: impl Into<String>) -> Self {
        self.admin_url = Some(url.into());
        self
    }

    /// OpenID Connect ログインを有効にする
    pub fn with_oidc(mut self, oidc: SsoLogin) -> Self {
        self.oidc = Some(oidc);
        self
    }

    /// SAML ログインを有効にする
    pub fn with_saml(mut self, saml: SamlLogin) -> Self {
        self.saml = Some(saml);
        self
    }
}
