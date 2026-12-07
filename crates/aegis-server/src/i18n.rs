//! `[i18n]` — コンテンツの多言語対応（docs/i18n.md）。今は設定の検査と、言語の接頭辞と
//! 重なる公開 URL を断るところまで

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::state::AppState;
use aegis_db::{ContentListQuery, ContentPage, ContentRecord, LocaleFilter};
use axum::extract::Request;
use axum::http::{header, uri::PathAndQuery, HeaderValue, Method, StatusCode, Uri};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::Router;
use tower::ServiceBuilder;

use aegis_core::{AegisError, Result};
use aegis_schema::{is_reserved_public_name, SchemaDefinition};
use serde::{Deserialize, Serialize};

/// 固定ページの型
const PAGE_TYPE: &str = "page";

/// 起動のたびに記録する `default_locale`（`_aegis_settings`）。変えたことを見つけるため
pub const DEFAULT_LOCALE_SETTING: &str = "i18n.default_locale";

/// 言語コードの最大の長さ（DB の列の長さ）
const MAX_LOCALE_LEN: usize = 16;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct I18nConfig {
    /// 原文の言語。URL に接頭辞を付けない
    pub default_locale: String,
    /// サイトが持つ言語（`default_locale` を含む）。空なら多言語対応は無効
    pub locales: Vec<String>,
    /// 翻訳が無い・公開されていないときの公開サイトの扱い
    pub fallback: Fallback,
    /// 自動翻訳（`[i18n.translation]`）。`provider` を省略すると手動の翻訳だけ
    pub translation: TranslationConfig,
}

/// `[i18n.translation]` — 自動翻訳（docs/i18n.md の 6）
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TranslationConfig {
    /// 翻訳する `translate` フックのプラグイン（`"plugin:<名前>"`）。省略すると手動の翻訳だけ
    pub provider: Option<String>,
    /// 翻訳を始める時
    pub trigger: TranslationTrigger,
    /// 翻訳の公開の扱い
    pub publish: TranslationPublish,
}

impl TranslationConfig {
    /// `provider` のプラグインの名前
    pub fn plugin(&self) -> Option<&str> {
        self.provider.as_deref()?.strip_prefix("plugin:")
    }

    fn validate(&self) -> Result<()> {
        let Some(provider) = &self.provider else {
            return Ok(());
        };
        match provider.strip_prefix("plugin:") {
            Some(name) if aegis_core::is_valid_plugin_name(name) => Ok(()),
            _ => Err(AegisError::Config(format!(
                "[i18n.translation].provider: '{provider}' must be \"plugin:<name>\""
            ))),
        }
    }
}

/// 翻訳を始める時
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TranslationTrigger {
    /// 管理画面のボタン・API で頼んだ時だけ
    #[default]
    Manual,
    /// 原文を公開した時と、公開中の原文を更新した時
    OnPublish,
}

/// 自動翻訳の公開の扱い
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TranslationPublish {
    /// いつも下書きで止める
    #[default]
    Draft,
    /// 原文が公開済みで、手で直した所が無く、検査を通ったときだけ公開する。それ以外は下書き
    Auto,
}

/// 翻訳が無いときの公開サイトの扱い（docs/i18n.md 4.2）
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Fallback {
    /// 詳細ページは 404、一覧・検索・フィードには出さない
    #[default]
    Hide,
    /// 既定の言語の内容を出す（`canonical` は既定の言語の URL）
    Default,
}

impl Default for I18nConfig {
    fn default() -> Self {
        Self {
            default_locale: "en".to_string(),
            locales: Vec::new(),
            fallback: Fallback::Hide,
            translation: TranslationConfig::default(),
        }
    }
}

/// 言語コードの形: 2〜3 文字の言語と、`-` で区切った 2〜8 文字の英数字（`ja`、`pt-br`、`zh-hant`）
fn is_locale(value: &str) -> bool {
    let mut parts = value.split('-');
    let language = parts.next().unwrap_or_default();
    value.len() <= MAX_LOCALE_LEN
        && (2..=3).contains(&language.len())
        && language.bytes().all(|b| b.is_ascii_lowercase())
        && parts.all(|part| {
            (2..=8).contains(&part.len())
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
}

impl I18nConfig {
    pub fn enabled(&self) -> bool {
        !self.locales.is_empty()
    }

    /// URL の先頭の言語（`/en/about` の `en`）を取り除いた残りと、その言語。既定の言語・言語でない先頭は `None`
    pub fn split_prefix<'a>(&self, path: &'a str) -> Option<(&str, &'a str)> {
        let rest = path.strip_prefix('/')?;
        let (segment, tail) = match rest.find('/') {
            Some(i) => (&rest[..i], &rest[i..]),
            None => (rest, ""),
        };
        let locale = self.locales.iter().find(|l| l.as_str() == segment)?;
        Some((locale.as_str(), if tail.is_empty() { "/" } else { tail }))
    }

    pub fn validate(&self) -> Result<()> {
        if !self.enabled() {
            if self.translation.provider.is_some() {
                return Err(AegisError::Config(
                    "[i18n.translation] needs [i18n].locales".to_string(),
                ));
            }
            return Ok(());
        }
        self.translation.validate()?;
        let invalid = |message: String| Err(AegisError::Config(message));
        let mut seen = HashSet::new();
        for locale in &self.locales {
            if !is_locale(locale) {
                return invalid(format!(
                    "[i18n].locales: '{locale}' is not a locale code (use lowercase, e.g. \"ja\" or \"pt-br\")"
                ));
            }
            if is_reserved_public_name(locale) {
                return invalid(format!(
                    "[i18n].locales: '{locale}' is a URL the server already uses"
                ));
            }
            if !seen.insert(locale.as_str()) {
                return invalid(format!("[i18n].locales lists '{locale}' twice"));
            }
        }
        if !seen.contains(self.default_locale.as_str()) {
            return invalid(format!(
                "[i18n].default_locale '{}' must be one of [i18n].locales",
                self.default_locale
            ));
        }
        Ok(())
    }

    /// 公開 URL の先頭（`/ja` など）が、言語の接頭辞に使う名前か
    pub fn uses_path(&self, path: &str) -> bool {
        let name = path.strip_prefix('/').unwrap_or(path);
        self.locales.iter().any(|locale| locale == name)
    }

    /// 固定ページの slug が言語の接頭辞と重ならないことを確かめる（`/en` は言語の入口で、`/{slug}` のページには届かない）。
    /// 保存のときは `ensure_slug_free` が断る。ここは、言語を足す前からあるページを起動時に見つけるため
    pub async fn check_page_slugs(
        &self,
        db: &dyn aegis_db::DatabaseAdapter,
        schemas: &HashMap<String, SchemaDefinition>,
    ) -> Result<()> {
        let Some(schema) = schemas.get(PAGE_TYPE).filter(|_| self.enabled()) else {
            return Ok(());
        };
        for locale in &self.locales {
            if db.get_content_by_slug(schema, locale, "").await?.is_some() {
                return Err(AegisError::Config(format!(
                    "a page has the slug '{locale}', which is a language prefix of [i18n].locales: rename the page or drop the language"
                )));
            }
        }
        Ok(())
    }

    /// `default_locale` を、前に起動したときのものと照らす。翻訳版があるのに変えると、原文の言語が入れ替わって
    /// 行の言語が食い違うので止める（設計 2。翻訳版が無ければ、記録を今のものに直すだけ）
    pub async fn check_default_locale(
        &self,
        db: &dyn aegis_db::DatabaseAdapter,
        schemas: &HashMap<String, SchemaDefinition>,
    ) -> Result<()> {
        if !self.enabled() {
            return Ok(());
        }
        let mut translated = HashSet::new();
        let mut names: Vec<&String> = schemas.keys().collect();
        names.sort();
        for name in names {
            let page = db
                .list_contents_page(
                    &schemas[name],
                    &ContentListQuery {
                        locale: LocaleFilter::Translations,
                        ..Default::default()
                    },
                )
                .await?;
            translated.extend(page.records.into_iter().map(|r| r.locale));
        }
        let stored = db.list_settings().await?.remove(DEFAULT_LOCALE_SETTING);
        if !translated.is_empty() {
            if let Some(stored) = stored.clone().filter(|s| *s != self.default_locale) {
                return Err(AegisError::Config(format!(
                    "[i18n].default_locale is '{}' but this site was set up with '{stored}', and it has translations: change it back (or delete the translations first)",
                    self.default_locale
                )));
            }
            if translated.contains(&self.default_locale) {
                return Err(AegisError::Config(format!(
                    "[i18n].default_locale is '{}', which already has translations: it was another language's translation before. Change it back (or delete those translations first)",
                    self.default_locale
                )));
            }
        }
        if stored.as_ref() != Some(&self.default_locale) {
            db.set_setting(DEFAULT_LOCALE_SETTING, &self.default_locale)
                .await?;
        }
        Ok(())
    }

    /// どの型の `public_path` も、言語の接頭辞と重ならないことを確かめる
    pub fn check_public_paths(&self, schemas: &HashMap<String, SchemaDefinition>) -> Result<()> {
        let mut names: Vec<&String> = schemas.keys().collect();
        names.sort();
        for name in names {
            if let Some(path) = schemas[name].public_path.as_deref() {
                if self.uses_path(path) {
                    return Err(AegisError::Config(format!(
                        "schema '{name}': public_path '{path}' is a language prefix of [i18n].locales"
                    )));
                }
            }
        }
        Ok(())
    }
}

// ---- リクエストの言語（公開サイト） ----

tokio::task_local! {
    static REQUEST: Arc<RequestLocale>;
}

/// 今のリクエストの言語。URL の接頭辞で決まる（`Accept-Language` やクッキーでは変えない）
pub struct RequestLocale {
    /// 言語コード。原文（既定の言語）は空文字
    code: String,
    /// 翻訳が無く、既定の言語の内容を出したか（`canonical` を既定の言語の URL にする）
    fell_back: AtomicBool,
}

/// `code` の言語としてリクエストを処理する（原文は空文字）
pub async fn scope<F: Future>(code: String, f: F) -> F::Output {
    REQUEST
        .scope(
            Arc::new(RequestLocale {
                code,
                fell_back: AtomicBool::new(false),
            }),
            f,
        )
        .await
}

/// 今の言語コード。原文・多言語対応が無効なら空文字
pub fn current() -> String {
    REQUEST.try_with(|r| r.code.clone()).unwrap_or_default()
}

/// 公開の一覧で見る言語
pub fn list_filter() -> LocaleFilter {
    match current() {
        code if code.is_empty() => LocaleFilter::Source,
        code => LocaleFilter::Only(code),
    }
}

/// リンクの先頭に付ける接頭辞（`/en`。原文は空）
pub fn prefix() -> String {
    match current() {
        code if code.is_empty() => String::new(),
        code => format!("/{code}"),
    }
}

/// 翻訳が無いので既定の言語の内容を出した、と記録する
pub fn mark_fallback() {
    let _ = REQUEST.try_with(|r| r.fell_back.store(true, Ordering::Relaxed));
}

/// 翻訳が無く、既定の言語の内容を出したか
pub fn fell_back() -> bool {
    REQUEST
        .try_with(|r| r.fell_back.load(Ordering::Relaxed))
        .unwrap_or(false)
}

/// 言語の接頭辞を、リクエストの URI のパスから取り除いて言語の中で処理する。
/// 既定の言語の接頭辞（`/ja/about`）は、接頭辞の無い URL へ 301 で寄せる（URL を 1 つにする）
pub fn wrap(router: Router, config: &I18nConfig, base_path: &str) -> Router {
    if !config.enabled() {
        return router;
    }
    let config = Arc::new(config.clone());
    let base_path = base_path.to_string();
    Router::new().fallback_service(
        ServiceBuilder::new()
            .layer(axum::middleware::from_fn(
                move |req: Request, next: Next| {
                    let config = config.clone();
                    let base_path = base_path.clone();
                    async move { handle_prefix(&config, &base_path, req, next).await }
                },
            ))
            .service(router),
    )
}

async fn handle_prefix(
    config: &I18nConfig,
    base_path: &str,
    mut req: Request,
    next: Next,
) -> Response {
    let path = req.uri().path().to_string();
    let Some((locale, rest)) = config.split_prefix(&path) else {
        return scope(String::new(), next.run(req)).await;
    };
    let rest = rest.to_string();
    let target = match req.uri().query() {
        Some(query) => format!("{rest}?{query}"),
        None => rest,
    };
    if locale == config.default_locale {
        let safe = matches!(*req.method(), Method::GET | Method::HEAD);
        if safe {
            return (
                StatusCode::MOVED_PERMANENTLY,
                [(header::LOCATION, format!("{base_path}{target}"))],
            )
                .into_response();
        }
    }
    let code = if locale == config.default_locale {
        String::new()
    } else {
        locale.to_string()
    };
    let mut parts = req.uri().clone().into_parts();
    if let Ok(path_and_query) = PathAndQuery::try_from(target) {
        parts.path_and_query = Some(path_and_query);
        if let Ok(uri) = Uri::from_parts(parts) {
            *req.uri_mut() = uri;
        }
    }
    let prefix = (!code.is_empty()).then(|| format!("/{code}"));
    let mut response = scope(code, next.run(req)).await;
    if let Some(prefix) = prefix {
        keep_language_in_redirect(config, base_path, &prefix, &mut response);
    }
    response
}

/// 公開サイトの内側への 303（フォームを受けたあとの戻り先）に、今の言語の接頭辞を付ける。
/// 外部の URL・管理画面や API・すでに言語の接頭辞がある URL は、そのままにする
fn keep_language_in_redirect(
    config: &I18nConfig,
    base_path: &str,
    prefix: &str,
    response: &mut Response,
) {
    if response.status() != StatusCode::SEE_OTHER {
        return;
    }
    let Some(location) = response
        .headers()
        .get(header::LOCATION)
        .and_then(|v| v.to_str().ok())
    else {
        return;
    };
    let Some(inner) = location.strip_prefix(base_path) else {
        return;
    };
    if !inner.starts_with('/') || inner.starts_with("//") {
        return;
    }
    let first = inner[1..].split(['/', '?', '#']).next().unwrap_or_default();
    if config.uses_path(first) || NOT_LOCALIZED.contains(&first) {
        return;
    }
    if let Ok(value) = HeaderValue::from_str(&format!("{base_path}{prefix}{inner}")) {
        response.headers_mut().insert(header::LOCATION, value);
    }
}

/// 言語の接頭辞を付けない、公開の内容ではない URL の先頭
const NOT_LOCALIZED: &[&str] = &[
    "api",
    "admin",
    "oauth",
    "uploads",
    "static",
    "assets",
    ".well-known",
    "sso",
    "saml",
    "oidc",
];

// ---- 公開の読み取り（今の言語で。docs/i18n.md 3.3 と 4.2） ----

/// 公開中か（公開の状態で、非公開の日時を過ぎていない）
fn is_live(record: &ContentRecord) -> bool {
    crate::handlers::content::is_currently_published(
        &record.status,
        record.unpublish_at.as_deref(),
        jiff::Timestamp::now(),
    )
}

/// 翻訳版を見せてよいか。原文も公開中のときだけ見え、共通の値（閲覧の制限・価格など。`translatable` でない
/// フィールド）は、原文の公開版のものにそろえる（翻訳版を公開したあとに原文の制限を変えても、翻訳版が緩いまま
/// にならない）。原文の行は、そのまま見える
pub(crate) async fn show_translation(
    state: &AppState,
    schema: &SchemaDefinition,
    record: &mut ContentRecord,
) -> bool {
    let Some(source_id) = record.source_id.clone() else {
        return true;
    };
    let source = match state
        .db
        .get_published_content_in(schema, &source_id, "")
        .await
    {
        Ok(Some(source)) if is_live(&source) => source,
        _ => return false,
    };
    for field in schema
        .fields
        .iter()
        .filter(|f| !f.translatable && !aegis_db::is_standard_column(&f.name))
    {
        match source.custom_fields.get(&field.name) {
            Some(value) => record
                .custom_fields
                .insert(field.name.clone(), value.clone()),
            None => record.custom_fields.remove(&field.name),
        };
    }
    // 在庫だけは公開版ではなく、原文の行の今の値（注文のたびに減る。設計 3.2）
    if schema.fields.iter().any(|f| f.name == STOCK_FIELD) {
        match state.db.get_content(schema, &source_id).await {
            Ok(Some(current)) => match current.custom_fields.get(STOCK_FIELD) {
                Some(value) => {
                    record
                        .custom_fields
                        .insert(STOCK_FIELD.to_string(), value.clone());
                }
                None => {
                    record.custom_fields.remove(STOCK_FIELD);
                }
            },
            _ => return false,
        }
    }
    true
}

/// 在庫のフィールド名（商品。`[commerce]` の検査でも整数であることを求めている）
const STOCK_FIELD: &str = "stock";

/// 今の言語の公開中のコンテンツを 1 件引く（`slug_or_id` は slug か `id`）。
/// 原文の言語なら今までと同じ。ほかの言語では、翻訳版（と原文）が公開中のときだけ返し、
/// 無ければ `fallback = "default"` のときだけ原文を返す（`canonical` を原文の URL にするため、記録する）
pub async fn published(
    state: &AppState,
    schema: &SchemaDefinition,
    slug_or_id: &str,
) -> aegis_core::Result<Option<ContentRecord>> {
    let locale = current();
    if locale.is_empty() {
        return state.db.get_published_content(schema, slug_or_id).await;
    }
    let found = state
        .db
        .get_published_content_in(schema, slug_or_id, &locale)
        .await?;
    if let Some(mut record) = found {
        if record.locale == locale
            && is_live(&record)
            && show_translation(state, schema, &mut record).await
        {
            return Ok(Some(record));
        }
    }
    if state.config.i18n.fallback == Fallback::Default {
        let source = state.db.get_published_content(schema, slug_or_id).await?;
        if source.is_some() {
            mark_fallback();
        }
        return Ok(source);
    }
    Ok(None)
}

/// 今の言語の公開中の一覧。原文の言語なら今までと同じ。
/// ほかの言語では、翻訳版（原文も公開中のもの）だけを出す。`fallback = "default"` なら、原文の一覧の
/// うち、公開中の翻訳版があるものはそれに差し替え、無いものは原文のまま出す（ページ送りは原文の並びのまま）
pub async fn list_published(
    state: &AppState,
    schema: &SchemaDefinition,
    query: &ContentListQuery,
) -> aegis_core::Result<ContentPage> {
    let locale = current();
    if locale.is_empty() {
        return state.db.list_published_contents_page(schema, query).await;
    }
    let mut query = query.clone();
    if state.config.i18n.fallback == Fallback::Default {
        query.locale = LocaleFilter::Source;
        let mut page = state
            .db
            .list_published_contents_page(schema, &query)
            .await?;
        let mut records = Vec::with_capacity(page.records.len());
        for source in page.records {
            records.push(
                translation_of(state, schema, &source.id, &locale)
                    .await
                    .unwrap_or(source),
            );
        }
        page.records = records;
        return Ok(page);
    }
    query.locale = LocaleFilter::Only(locale);
    let mut page = state
        .db
        .list_published_contents_page(schema, &query)
        .await?;
    let mut records = Vec::with_capacity(page.records.len());
    for mut record in page.records {
        if is_live(&record) && show_translation(state, schema, &mut record).await {
            records.push(record);
        }
    }
    page.records = records;
    Ok(page)
}

/// この言語の公開中の翻訳版（原文も公開中のもの。サイトマップと検索の索引用）
pub async fn published_translations(
    state: &AppState,
    schema: &SchemaDefinition,
    locale: &str,
    limit: Option<u64>,
) -> Vec<ContentRecord> {
    let query = ContentListQuery {
        status: Some("published".to_string()),
        limit,
        locale: LocaleFilter::Only(locale.to_string()),
        ..Default::default()
    };
    let Ok(page) = state.db.list_published_contents_page(schema, &query).await else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for mut record in page.records {
        if is_live(&record) && show_translation(state, schema, &mut record).await {
            found.push(record);
        }
    }
    found
}

/// 商品のバリエーションを、今の言語の名前・属性の表示名にする（翻訳が無いものは原文のまま。価格・在庫・SKU は共通）
pub async fn localize_variants(
    state: &AppState,
    mut variants: Vec<aegis_db::ProductVariantRecord>,
) -> Vec<aegis_db::ProductVariantRecord> {
    let locale = current();
    if locale.is_empty() || variants.is_empty() {
        return variants;
    }
    let ids: Vec<String> = variants.iter().map(|v| v.id.clone()).collect();
    match state
        .db
        .list_variant_translations(Some(&ids), Some(&locale))
        .await
    {
        Ok(found) => {
            for variant in &mut variants {
                if let Some(translation) = found.iter().find(|t| t.variant_id == variant.id) {
                    variant.localize(translation);
                }
            }
        }
        Err(e) => tracing::warn!("Could not read the variant translations: {}", e),
    }
    variants
}

/// 原文の、この言語の公開中の翻訳版。無ければ `None`
pub async fn translation_of(
    state: &AppState,
    schema: &SchemaDefinition,
    source_id: &str,
    locale: &str,
) -> Option<ContentRecord> {
    let translations = state
        .db
        .list_contents_page(
            schema,
            &ContentListQuery {
                locale: LocaleFilter::Only(locale.to_string()),
                source_id: Some(source_id.to_string()),
                limit: Some(1),
                ..Default::default()
            },
        )
        .await
        .ok()?
        .records;
    let id = &translations.first()?.id;
    let mut record = state
        .db
        .get_published_content_in(schema, id, locale)
        .await
        .ok()??;
    (record.locale == locale
        && is_live(&record)
        && show_translation(state, schema, &mut record).await)
        .then_some(record)
}

/// 関係（カテゴリなど）の先を、今の言語の公開中の翻訳版の `title` と `slug` に差し替える（`relations` は
/// 1 件ずつの関係の組。同じ先は 1 回だけ引く）。翻訳版が無い・公開されていないものは、そのまま（原文）。
/// `id` は原文のまま
pub async fn localize_relations(
    state: &AppState,
    relations: &mut [HashMap<String, aegis_db::ResolvedRelation>],
) {
    let locale = current();
    if locale.is_empty() {
        return;
    }
    let mut found: HashMap<(String, String), Option<(String, String)>> = HashMap::new();
    for relation in relations.iter().flat_map(|m| m.values()) {
        let key = (relation.content_type.clone(), relation.id.clone());
        if found.contains_key(&key) {
            continue;
        }
        let schema = state
            .schemas
            .read()
            .await
            .get(&relation.content_type)
            .cloned();
        let translated = match schema {
            Some(schema) => translation_of(state, &schema, &relation.id, &locale)
                .await
                .map(|t| (t.title, t.slug)),
            None => None,
        };
        found.insert(key, translated);
    }
    for relation in relations.iter_mut().flat_map(|m| m.values_mut()) {
        if let Some(Some((title, slug))) =
            found.get(&(relation.content_type.clone(), relation.id.clone()))
        {
            relation.title = title.clone();
            relation.slug = slug.clone();
        }
    }
}

/// 同じ内容の、ほかの言語の公開中のもの（`hreflang` と言語の切り替え用）。
/// `(言語コード, 公開 URL のパス)` を、`default_locale` が先、残りは `locales` の並びで返す。
/// 原文が公開中でなければ空
pub async fn alternates(
    state: &AppState,
    schema: &SchemaDefinition,
    record: &ContentRecord,
) -> Vec<(String, String)> {
    let config = &state.config.i18n;
    if !config.enabled() {
        return Vec::new();
    }
    let source = if record.is_translation() {
        let id = record.source_id.as_deref().unwrap_or_default();
        match state.db.get_published_content_in(schema, id, "").await {
            Ok(Some(source)) => source,
            _ => return Vec::new(),
        }
    } else {
        record.clone()
    };
    if !is_live(&source) {
        return Vec::new();
    }
    let mut found = vec![(config.default_locale.clone(), source.slug.clone())];
    for locale in config
        .locales
        .iter()
        .filter(|l| **l != config.default_locale)
    {
        if let Some(translation) = translation_of(state, schema, &source.id, locale).await {
            found.push((locale.clone(), translation.slug));
        }
    }
    found
        .into_iter()
        .map(|(locale, slug)| {
            let prefix = if locale == config.default_locale {
                String::new()
            } else {
                format!("/{locale}")
            };
            let path =
                crate::handlers::public::public_content_path(state, &schema.content_type, &slug);
            (locale, format!("{prefix}{path}"))
        })
        .collect()
}

/// このページの、ほかの言語での URL のパス（`(言語, 接頭辞込みのパス)`。`default_locale` が先）。
/// 詳細ページは、公開中の翻訳版がある言語だけ。一覧などの `slug` の無いページは、すべての言語。
/// ほかの言語が無ければ空（`hreflang` も言語の切り替えも出さない）
pub async fn page_languages(
    state: &AppState,
    schema: &SchemaDefinition,
    content_type: &str,
    slug: &str,
    path: &str,
) -> Vec<(String, String)> {
    let config = &state.config.i18n;
    if !config.enabled() || content_type.is_empty() {
        return Vec::new();
    }
    let languages: Vec<(String, String)> = if slug.is_empty() {
        let mut locales: Vec<&String> = config.locales.iter().collect();
        locales.sort_by_key(|l| **l != config.default_locale);
        locales
            .into_iter()
            .map(|locale| {
                let prefix = if *locale == config.default_locale {
                    String::new()
                } else {
                    format!("/{locale}")
                };
                (locale.clone(), format!("{prefix}{path}"))
            })
            .collect()
    } else {
        if fell_back() {
            return Vec::new();
        }
        match published(state, schema, slug).await {
            Ok(Some(record)) => alternates(state, schema, &record).await,
            _ => Vec::new(),
        }
    };
    if languages.len() > 1 {
        languages
    } else {
        Vec::new()
    }
}

/// `<link rel="alternate" hreflang>`。`x-default` は既定の言語。絶対 URL が分からなければ出さない
pub fn hreflang_tags(state: &AppState, languages: &[(String, String)]) -> String {
    let seo = state.seo();
    let mut out = String::new();
    for (locale, path) in languages {
        let Some(url) = seo.resolve_full_url(Some(path)) else {
            return String::new();
        };
        let url = aegis_ast::renderer::escape_html(&url);
        out.push_str(&format!(
            "
  <link rel=\"alternate\" hreflang=\"{locale}\" href=\"{url}\">"
        ));
        if *locale == state.config.i18n.default_locale {
            out.push_str(&format!(
                "
  <link rel=\"alternate\" hreflang=\"x-default\" href=\"{url}\">"
            ));
        }
    }
    out
}

/// テンプレートの `languages`（`[server].base_path` 込みの URL）
pub fn language_links(
    state: &AppState,
    languages: &[(String, String)],
) -> Vec<aegis_core::LanguageLink> {
    let base = state
        .config
        .server
        .normalized_base_path()
        .unwrap_or_default();
    let current = if current().is_empty() {
        state.config.i18n.default_locale.clone()
    } else {
        current()
    };
    languages
        .iter()
        .map(|(locale, path)| aegis_core::LanguageLink {
            locale: locale.clone(),
            url: format!("{base}{path}"),
            current: *locale == current,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(default_locale: &str, locales: &[&str]) -> I18nConfig {
        I18nConfig {
            default_locale: default_locale.to_string(),
            locales: locales.iter().map(|l| l.to_string()).collect(),
            fallback: Fallback::Hide,
            translation: TranslationConfig::default(),
        }
    }

    fn redirected(status: StatusCode, location: &str, base_path: &str) -> String {
        let mut response = (status, [(header::LOCATION, location.to_string())]).into_response();
        let config = config("ja", &["ja", "en"]);
        keep_language_in_redirect(&config, base_path, "/en", &mut response);
        response.headers()[header::LOCATION]
            .to_str()
            .unwrap()
            .to_string()
    }

    #[test]
    fn a_303_inside_the_site_keeps_the_language() {
        let see = StatusCode::SEE_OTHER;
        assert_eq!(redirected(see, "/forum/a/1", ""), "/en/forum/a/1");
        assert_eq!(redirected(see, "/contact?sent=1", ""), "/en/contact?sent=1");
        assert_eq!(redirected(see, "/cms/forum/a", "/cms"), "/cms/en/forum/a");
        assert_eq!(redirected(see, "/", ""), "/en/");
        // すでに接頭辞がある・公開の内容でない・外部・303 以外は、そのまま
        assert_eq!(redirected(see, "/en/forum", ""), "/en/forum");
        assert_eq!(redirected(see, "/ja/forum", ""), "/ja/forum");
        assert_eq!(redirected(see, "/admin/x", ""), "/admin/x");
        assert_eq!(redirected(see, "/api/v1/x", ""), "/api/v1/x");
        assert_eq!(
            redirected(see, "https://pay.example/x", ""),
            "https://pay.example/x"
        );
        assert_eq!(redirected(see, "//evil.example/", ""), "//evil.example/");
        assert_eq!(redirected(StatusCode::MOVED_PERMANENTLY, "/x", ""), "/x");
    }

    #[test]
    fn validates_the_translation_provider() {
        let mut config = config("ja", &["ja", "en"]);
        assert!(config.validate().is_ok());
        assert_eq!(config.translation.plugin(), None);
        config.translation.provider = Some("plugin:official-deepl".to_string());
        assert!(config.validate().is_ok());
        assert_eq!(config.translation.plugin(), Some("official-deepl"));
        for bad in ["deepl", "plugin:", "plugin:Bad Name", "http://x"] {
            config.translation.provider = Some(bad.to_string());
            assert!(config.validate().is_err(), "{bad}");
        }
        let mut off = self::config("ja", &[]);
        off.translation.provider = Some("plugin:deepl".to_string());
        assert!(off.validate().is_err());
    }

    #[test]
    fn disabled_without_locales() {
        let config = config("ja", &[]);
        assert!(!config.enabled());
        assert!(config.validate().is_ok());
    }

    #[test]
    fn validates_locale_codes() {
        assert!(config("ja", &["ja", "en", "pt-br", "zh-hant"])
            .validate()
            .is_ok());
        for locales in [
            &["ja", "EN"][..],
            &["ja", "english"],
            &["ja", "en_us"],
            &["ja", "en-"],
            &["ja", "api"],
            &["ja", "ja"],
            &["en"],
        ] {
            assert!(config("ja", locales).validate().is_err(), "{locales:?}");
        }
    }

    #[test]
    fn rejects_public_paths_that_are_language_prefixes() {
        let schema = |path: &str| {
            let yaml = format!("content_type: works\nlabel: W\npublic_path: {path}\n");
            let schema = aegis_schema::SchemaLoader::load_from_str(&yaml).unwrap();
            HashMap::from([("works".to_string(), schema)])
        };
        let i18n = config("ja", &["ja", "en"]);
        assert!(i18n.check_public_paths(&schema("/en")).is_err());
        assert!(i18n.check_public_paths(&schema("/works")).is_ok());
        assert!(config("ja", &[]).check_public_paths(&schema("/en")).is_ok());
    }
}
