use aegis_core::time::TimestampExt;
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    Json,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashMap;
use std::sync::Arc;
use uuid::Uuid;

use crate::audit::AuditContext;
use crate::auth::authorize::{role_level, RequireRole, ADMIN};
use crate::auth::{ContributorSession, EditorSession, ViewerSession};
use crate::render;
use crate::review::{self, ReviewDecision, STATUS_PENDING};
use crate::state::AppState;
use aegis_ast::BlockNode;
use aegis_core::{AegisError, AuditAction, AuditOutcome, PostContext};
use aegis_db::{
    is_standard_column, resolve_relations_for_records, ContentListQuery, ContentPublicationChange,
    ContentRecord, ContentVersionRecord, DatabaseAdapter, ResolvedRelation,
};
use aegis_schema::{FieldType, SchemaDefinition};

pub mod auto_translate;
pub(crate) mod translations;
pub use auto_translate::{list_translation_jobs, request_translation};
pub use translations::{create_translation, get_i18n_info, list_translations};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateContentRequest {
    pub title: String,
    pub slug: String,
    /// Publication state. When left out, a new item is a `draft` and an update keeps the current state
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub blocks: Vec<BlockNode>,
    #[serde(default)]
    pub author_id: Option<String>,
    /// 予約公開（`status: "scheduled"`）の公開日時（RFC 3339）。他の状態では無視する
    #[serde(default)]
    pub published_at: Option<String>,
    /// 予約非公開（アーカイブ化）の日時（RFC 3339）。`published` または `scheduled` のみ有効
    #[serde(default)]
    pub unpublish_at: Option<String>,
    /// 明示的に公開版ポインターを最新の作業版へ切り替える
    #[serde(default)]
    pub publish: bool,
    /// レビューのメモ（依頼・承認・差し戻しの理由）。保存はせず、版の履歴のメモ・監査ログ・通知に使う
    #[serde(default)]
    pub review_note: Option<String>,
    /// スキーマのカスタムフィールド（`{"excerpt": "..."}`）。応答の `fields` と同じ形。
    /// スキーマに無いフィールドは保存しない。トップレベルに書いた未知のキーは 400 にする
    /// （以前の、カスタムフィールドをトップレベルに書く形を黙って捨てないため）
    #[serde(default)]
    pub fields: HashMap<String, serde_json::Value>,
}

/// The publication states the API accepts. Anything else is refused instead of being stored as an
/// unknown state that is neither public nor reachable from the admin screen.
const VALID_STATUSES: [&str; 5] = ["draft", "pending", "scheduled", "published", "archived"];

fn ensure_valid_status(status: &str) -> Result<(), ApiError> {
    if VALID_STATUSES.contains(&status) {
        return Ok(());
    }
    Err(api_error(
        StatusCode::BAD_REQUEST,
        format!(
            "Invalid status '{}': use one of {}",
            status,
            VALID_STATUSES.join(", ")
        ),
    ))
}

/// A unique-constraint failure from the database, in the wording of SQLite, PostgreSQL and MySQL
fn is_unique_violation(message: &str) -> bool {
    message.contains("UNIQUE constraint failed")
        || message.contains("duplicate key value violates unique constraint")
        || message.contains("Duplicate entry")
}

/// 409 when another item of the same content type already uses `slug`
async fn ensure_slug_free(
    state: &AppState,
    schema: &SchemaDefinition,
    content_type: &str,
    slug: &str,
    own_id: Option<&str>,
    locale: &str,
) -> Result<(), ApiError> {
    // 固定ページ（原文）の slug が言語の接頭辞だと、`/en` が言語の入口になってページに届かない
    if content_type == "page" && locale.is_empty() && state.config.i18n.uses_path(slug) {
        return Err(api_error(
            StatusCode::BAD_REQUEST,
            format!("The slug '{slug}' is a language prefix of [i18n].locales"),
        ));
    }
    let existing = state
        .db
        .get_content_by_slug(schema, slug, locale)
        .await
        .map_err(|e| {
            api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Database error: {}", e),
            )
        })?;
    match existing {
        Some(other) if other.slug == slug && Some(other.id.as_str()) != own_id => Err(api_error(
            StatusCode::CONFLICT,
            format!(
                "The slug '{}' is already used by another {}",
                slug, content_type
            ),
        )),
        _ => Ok(()),
    }
}

/// 予約公開の状態。`published_at` の日時になると `scheduler` が `published` にする
pub const STATUS_SCHEDULED: &str = "scheduled";
pub(crate) const STATUS_PUBLISHED: &str = "published";

/// 保存する公開状態と `published_at`, `unpublish_at` を決める。
/// - `published`: 最初に公開した日時を保つ（今まで公開されていなければ `now`）。`backdate`（admin）で
///   `requested_at` が過去なら、その日時で公開する（ほかのサイトからの移行で元の公開日を残すため）
/// - `scheduled`: `requested_at` が必須。過ぎた日時ならその場で `published` にする
/// - `unpublish_at`: `published` または `scheduled` でのみ有効。指定があれば有効なRFC 3339で、公開日時より後であること。
/// - それ以外 (`draft`, `archived`): `published_at` / `unpublish_at` はなし (`None`)
fn resolve_publication(
    status: String,
    requested_at: Option<&str>,
    requested_unpublish_at: Option<&str>,
    current: Option<&ContentRecord>,
    now: jiff::Timestamp,
    backdate: bool,
) -> Result<(String, Option<String>, Option<String>), ApiError> {
    let validate_unpublish = |unpub_str: Option<&str>,
                              pub_dt: Option<jiff::Timestamp>|
     -> Result<Option<String>, ApiError> {
        let Some(raw) = unpub_str.map(str::trim).filter(|s| !s.is_empty()) else {
            return Ok(None);
        };
        let unpub = aegis_core::time::parse_rfc3339(raw).map_err(|e| {
            api_error(
                StatusCode::BAD_REQUEST,
                format!("Invalid 'unpublish_at' '{}': {}", raw, e),
            )
        })?;

        if let Some(pub_time) = pub_dt {
            if unpub <= pub_time {
                return Err(api_error(
                    StatusCode::BAD_REQUEST,
                    "Unpublish date ('unpublish_at') must be after publication date",
                ));
            }
        }
        Ok(Some(unpub.to_rfc3339_secs()))
    };

    let published = |requested_unpub: Option<&str>,
                     backdated: Option<jiff::Timestamp>|
     -> Result<(String, Option<String>, Option<String>), ApiError> {
        let first = current
            // `pending` / `draft` over a live version keep the first publication date (a change under review)
            .filter(|c| matches!(c.status.as_str(), STATUS_PUBLISHED | STATUS_PENDING | "draft"))
            .and_then(|c| c.published_at.clone());
        let pub_str = match backdated {
            Some(at) => at.to_rfc3339_secs(),
            None => first.unwrap_or_else(|| now.to_rfc3339_auto()),
        };
        let pub_dt = aegis_core::time::parse_rfc3339(&pub_str).ok();
        let unpub = validate_unpublish(requested_unpub, pub_dt)?;
        Ok((STATUS_PUBLISHED.to_string(), Some(pub_str), unpub))
    };

    match status.as_str() {
        STATUS_PUBLISHED => {
            let backdated = requested_at
                .map(str::trim)
                .filter(|s| backdate && !s.is_empty())
                .map(|raw| {
                    aegis_core::time::parse_rfc3339(raw).map_err(|e| {
                        api_error(
                            StatusCode::BAD_REQUEST,
                            format!("Invalid 'published_at' '{}': {}", raw, e),
                        )
                    })
                })
                .transpose()?
                .filter(|at| *at <= now);
            published(requested_unpublish_at, backdated)
        }
        STATUS_SCHEDULED => {
            let requested = requested_at.map(str::trim).filter(|s| !s.is_empty());
            let Some(requested) = requested else {
                return Err(api_error(
                    StatusCode::BAD_REQUEST,
                    "Scheduled content needs 'published_at' (when to publish it)",
                ));
            };
            let at = aegis_core::time::parse_rfc3339(requested).map_err(|e| {
                api_error(
                    StatusCode::BAD_REQUEST,
                    format!("Invalid 'published_at' '{}': {}", requested, e),
                )
            })?;
            if at <= now {
                published(requested_unpublish_at, backdate.then_some(at))
            } else {
                let unpub = validate_unpublish(requested_unpublish_at, Some(at))?;
                Ok((status, Some(at.to_rfc3339_secs()), unpub))
            }
        }
        _ => Ok((status, None, None)),
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ContentResponse {
    pub id: String,
    pub content_type: String,
    pub title: String,
    pub slug: String,
    pub status: String,
    pub blocks: Vec<BlockNode>,
    pub rendered_html: String,
    pub author_id: Option<String>,
    pub published_at: Option<String>,
    pub unpublish_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comments_open: Option<bool>,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub fields: HashMap<String, serde_json::Value>,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub relations: HashMap<String, ResolvedRelation>,
    /// 言語（`[i18n]` が有効なとき。原文は `default_locale`）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locale: Option<String>,
    /// 翻訳版の、原文の `id`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_id: Option<String>,
    /// 翻訳版が、今の原文より古い版を訳したものか（単体の取得だけで調べる）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outdated: Option<bool>,
}

async fn resolve_relations_for_item(
    db: &dyn DatabaseAdapter,
    schemas: &HashMap<String, SchemaDefinition>,
    schema: &SchemaDefinition,
    fields: &HashMap<String, serde_json::Value>,
) -> HashMap<String, ResolvedRelation> {
    resolve_relations_for_records(db, schemas, schema, &[fields])
        .await
        .pop()
        .unwrap_or_default()
}

/// `GET /api/v1/contents/{content_type}` のページング（`limit` の既定値と上限）
const DEFAULT_LIST_LIMIT: u64 = 50;
const MAX_LIST_LIMIT: u64 = 500;

#[derive(Debug, Default, Deserialize)]
pub struct ListContentParams {
    /// 1 ページの件数（既定 50、最大 500）
    pub limit: Option<u64>,
    #[serde(default)]
    pub offset: u64,
    /// `published` / `draft` など。省略時はすべて
    pub status: Option<String>,
    /// タイトル・スラッグ（スキーマに `excerpt` の文字列フィールドがあれば要約も）への部分一致。
    /// 大文字小文字を区別しない（ASCII のみ）。先頭の 100 文字まで使う
    pub q: Option<String>,
    /// カテゴリの ID。`none` なら未分類。スキーマに `category_id` フィールドがあるときだけ使える
    pub category: Option<String>,
    /// 絞り込むタグの slug または ID
    pub tag: Option<String>,
    /// `summary` なら、ブロックと描画済み HTML を返さず、要約（`excerpt`）を付ける。
    /// 省略か `full` なら、これまでどおり全体のデータ
    pub view: Option<String>,
    /// キーセットページネーション用のカーソル（作成日時）
    #[serde(alias = "before_created_at")]
    pub cursor_created_at: Option<String>,
    /// キーセットページネーション用のカーソル（コンテンツID）
    #[serde(alias = "before_id")]
    pub cursor_id: Option<String>,
    /// 見る言語。省略は原文だけ。言語コードならその言語の翻訳版、`*` なら原文も翻訳版も
    pub locale: Option<String>,
}

/// `q` に使う文字数の上限
const MAX_SEARCH_CHARS: usize = 100;
/// 要約（`excerpt`）の最大文字数（本文の最初の段落から作るとき）
const SUMMARY_EXCERPT_CHARS: usize = 140;

/// 一覧の 1 件の要約（`GET /api/v1/contents/{type}?view=summary`）。一覧から探すだけなら、
/// ブロックも描画済み HTML も要らない（編集のときに 1 件ずつ取得する）
#[derive(Debug, Serialize, Deserialize)]
pub struct ContentSummaryResponse {
    pub id: String,
    pub content_type: String,
    pub title: String,
    pub slug: String,
    pub status: String,
    /// 要約。`excerpt` フィールドがあればそれ、無ければ本文の最初の段落の先頭
    pub excerpt: String,
    pub author_id: Option<String>,
    pub published_at: Option<String>,
    pub unpublish_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub fields: HashMap<String, serde_json::Value>,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub relations: HashMap<String, ResolvedRelation>,
    /// 言語（`[i18n]` が有効なとき。原文は `default_locale`）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locale: Option<String>,
    /// 翻訳版の、原文の `id`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_id: Option<String>,
    /// 原文の行だけ: 言語ごとの翻訳版の状態（`[i18n]` が有効な一覧のみ。翻訳の無い言語は含まない）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub translations: Vec<translations::TranslationState>,
}

fn bad_request(message: String) -> (StatusCode, Json<serde_json::Value>) {
    (StatusCode::BAD_REQUEST, Json(json!({ "error": message })))
}

fn has_field(schema: &SchemaDefinition, name: &str, types: &[FieldType]) -> bool {
    schema
        .fields
        .iter()
        .any(|field| field.name == name && types.contains(&field.field_type))
}

/// `excerpt` フィールドの値。無ければ本文の最初の段落の先頭
pub(crate) fn summary_excerpt(record: &ContentRecord) -> String {
    if let Some(excerpt) = record
        .custom_fields
        .get("excerpt")
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|excerpt| !excerpt.is_empty())
    {
        return excerpt.to_string();
    }
    let blocks: Vec<BlockNode> = serde_json::from_str(&record.blocks_json).unwrap_or_default();
    crate::handlers::public::extract_excerpt(&blocks, SUMMARY_EXCERPT_CHARS)
}

/// The parts of a post `on-before-save` may change
#[derive(Debug)]
struct BeforeSaveOutput {
    title: String,
    slug: String,
    blocks: Vec<BlockNode>,
}

/// Takes the title, slug and blocks from the post the `on-before-save` chain returned. `id` and
/// `author_id` stay the server's: a plugin cannot reassign the record or its authorship. Blocks a
/// plugin changed go through the built-in transforms again (heading ids) and are sanitized when
/// rendered, like any other blocks.
fn accept_before_save(
    original: &PostContext,
    original_blocks: Vec<BlockNode>,
    returned: PostContext,
) -> Result<BeforeSaveOutput, AegisError> {
    if returned.id != original.id || returned.author_id != original.author_id {
        tracing::warn!(
            "Plugin hook 'on-before-save' changed id or author_id of '{}'; the change is ignored",
            original.slug
        );
    }
    if returned.slug.trim().is_empty() {
        return Err(AegisError::PluginRuntime(
            "on-before-save returned an empty slug".to_string(),
        ));
    }
    let blocks = if returned.blocks_json == original.blocks_json {
        original_blocks
    } else if returned.blocks_json.trim().is_empty() {
        Vec::new()
    } else {
        let blocks = serde_json::from_str(&returned.blocks_json).map_err(|e| {
            AegisError::PluginRuntime(format!(
                "on-before-save returned invalid blocks_json: {}",
                e
            ))
        })?;
        render::builtin_transforms(blocks)
    };
    Ok(BeforeSaveOutput {
        title: returned.title,
        slug: returned.slug,
        blocks,
    })
}

type ApiError = (StatusCode, Json<serde_json::Value>);

fn api_error(status: StatusCode, message: impl Into<String>) -> ApiError {
    (status, Json(json!({ "error": message.into() })))
}

/// 管理画面の API の応答で、`access_password`（Argon2id ハッシュ）が設定済みであることを表すマスク文字列。
/// 生のハッシュ値はクライアントに返さず、更新時にこの値（または空・省略）が送られたときは既存のハッシュを保つ
pub const MASKED_ACCESS_PASSWORD: &str = "********";

/// 管理 API の応答に出す `fields`: `access_password` のハッシュをマスク文字列に置き換える
fn mask_secret_fields(
    mut fields: HashMap<String, serde_json::Value>,
) -> HashMap<String, serde_json::Value> {
    if fields
        .get(aegis_schema::ACCESS_PASSWORD_FIELD)
        .and_then(|v| v.as_str())
        .is_some_and(|s| !s.is_empty())
    {
        fields.insert(
            aegis_schema::ACCESS_PASSWORD_FIELD.to_string(),
            json!(MASKED_ACCESS_PASSWORD),
        );
    }
    fields
}

/// `fields.access`（閲覧に必要な会員レベル・保護方式）は、`public`・`password`・空・`null` か、
/// `[members].levels` にあるものだけ。設定にない値（タイポなど）を保存すると、だれも読めなくなるので、保存時に断る
fn ensure_known_access(
    state: &AppState,
    fields: &HashMap<String, serde_json::Value>,
) -> Result<(), ApiError> {
    let Some(value) = fields.get(aegis_schema::ACCESS_FIELD) else {
        return Ok(());
    };
    if value.is_null() {
        return Ok(());
    }
    let Some(level) = value.as_str() else {
        return Err(api_error(
            StatusCode::BAD_REQUEST,
            "access must be a string",
        ));
    };
    let levels = &state.config.members.levels;
    if aegis_core::is_public_access(Some(level))
        || aegis_core::is_password_access(Some(level))
        || levels.iter().any(|l| l == level.trim())
    {
        return Ok(());
    }
    Err((
        StatusCode::BAD_REQUEST,
        Json(json!({
            "error": format!(
                "access must be public, password or one of the member levels: {}",
                levels.join(", ")
            ),
            "code": "unknown_access_level"
        })),
    ))
}

/// `access = "password"` のとき、`access_password` を Argon2id でハッシュして `fields` に入れる。
/// すでにパスワードが設定済みの項目を更新するとき、新しいパスワードが送られなければ既存のハッシュを保つ。
/// `access` が `"password"` でないときは、`access_password` を消す
fn resolve_access_password(
    fields: &mut HashMap<String, serde_json::Value>,
    current: Option<&ContentRecord>,
) -> Result<(), ApiError> {
    if !aegis_db::is_password_protected(fields) {
        fields.remove(aegis_schema::ACCESS_PASSWORD_FIELD);
        return Ok(());
    }
    fields.insert(
        aegis_schema::ACCESS_FIELD.to_string(),
        json!(aegis_core::PASSWORD_ACCESS),
    );
    if let Some(val) = fields.get(aegis_schema::ACCESS_PASSWORD_FIELD) {
        if !val.is_null() && !val.is_string() {
            return Err(api_error(
                StatusCode::BAD_REQUEST,
                "access_password must be a string",
            ));
        }
    }
    let existing_hash = current
        .and_then(|c| aegis_db::access_password_of(&c.custom_fields))
        .map(str::to_string);
    let provided = fields
        .get(aegis_schema::ACCESS_PASSWORD_FIELD)
        .and_then(|v| v.as_str());
    if let Some(raw) = provided
        .filter(|s| !s.is_empty() && !(existing_hash.is_some() && *s == MASKED_ACCESS_PASSWORD))
    {
        let hash = aegis_auth::password::hash_content_password(raw).map_err(|e| {
            (
                StatusCode::BAD_REQUEST,
                Json(json!({
                    "error": e.to_string(),
                    "code": "invalid_access_password"
                })),
            )
        })?;
        fields.insert(aegis_schema::ACCESS_PASSWORD_FIELD.to_string(), json!(hash));
        return Ok(());
    }
    if let Some(hash) = existing_hash {
        fields.insert(aegis_schema::ACCESS_PASSWORD_FIELD.to_string(), json!(hash));
        return Ok(());
    }
    Err((
        StatusCode::BAD_REQUEST,
        Json(json!({
            "error": "access_password is required when access is 'password'",
            "code": "missing_access_password"
        })),
    ))
}

/// `fields.purchase_price`（単独購入の価格）は、`null` か 0 以上の整数（0 は単独では売らない）で、
/// Stripe が受け付ける上限以下。範囲外は保存時に断る（決済のときに初めて失敗するのを防ぐ）
fn ensure_valid_purchase_price(
    fields: &HashMap<String, serde_json::Value>,
) -> Result<(), ApiError> {
    let Some(value) = fields.get(aegis_schema::PURCHASE_PRICE_FIELD) else {
        return Ok(());
    };
    if value.is_null() {
        return Ok(());
    }
    match value.as_i64() {
        Some(price) if (0..=aegis_db::MAX_PURCHASE_PRICE).contains(&price) => Ok(()),
        _ => Err((
            StatusCode::BAD_REQUEST,
            Json(json!({
                "error": format!(
                    "purchase_price must be an integer between 0 and {} (the smallest currency unit)",
                    aegis_db::MAX_PURCHASE_PRICE
                ),
                "code": "invalid_purchase_price"
            })),
        )),
    }
}

async fn find_schema(state: &AppState, content_type: &str) -> Result<SchemaDefinition, ApiError> {
    state
        .schemas
        .read()
        .await
        .get(content_type)
        .cloned()
        .ok_or_else(|| {
            api_error(
                StatusCode::NOT_FOUND,
                format!("Schema '{}' not found", content_type),
            )
        })
}

/// What the save pipeline produced for a create or update request
struct SavedContent {
    title: String,
    slug: String,
    blocks: Vec<BlockNode>,
    rendered_html: String,
    custom_fields: HashMap<String, serde_json::Value>,
}

/// The save pipeline shared by create and update: AST transforms (built-in + plugins'
/// `transform-content-ast`), `on-before-save`, rendering and custom field extraction. Plugin
/// failures and refusals are audited (`plugin.error`, and `action` as `denied`)
async fn run_save_pipeline(
    state: &AppState,
    audit: &AuditContext,
    action: AuditAction,
    schema: &SchemaDefinition,
    id: &str,
    author_id: &str,
    payload: CreateContentRequest,
) -> Result<SavedContent, ApiError> {
    let content_type = &schema.content_type;

    // 1. AST 変換（組み込みパイプライン + プラグインの transform-content-ast フック）
    let transformed = render::transform_blocks(state, payload.blocks).await;
    if let Some(e) = &transformed.plugin_error {
        // AST 変換フックの失敗は保存を妨げない（組み込みパイプラインの結果で続行）
        tracing::warn!("Plugin hook 'transform-content-ast' failed: {}", e);
        state
            .audit
            .record(
                audit
                    .event(AuditAction::PluginError, AuditOutcome::Failure)
                    .with_resource("content", Some(id.to_string()))
                    .with_details(json!({
                        "hook": "transform-content-ast",
                        "content_type": content_type,
                        "error": e,
                    })),
            )
            .await;
    }
    let transformed_blocks = transformed.blocks;

    // 2. on-before-save フック（プラグインが返した title / slug / blocks を保存する）
    let post_ctx = PostContext {
        id: id.to_string(),
        title: payload.title.clone(),
        slug: payload.slug.clone(),
        author_id: author_id.to_string(),
        blocks_json: serde_json::to_string(&transformed_blocks).unwrap_or_default(),
    };
    let hook_result = {
        let supervisor = state.supervisor.read().await;
        supervisor.apply_before_save(post_ctx.clone()).await
    };
    let saved = match hook_result
        .and_then(|post| accept_before_save(&post_ctx, transformed_blocks, post))
    {
        Ok(saved) => saved,
        Err(e) => {
            let rejected = matches!(e, AegisError::PluginRejected(_));
            // 明示的な拒否はプラグインの失敗ではないので plugin.error は記録しない
            if !rejected {
                state
                    .audit
                    .record(
                        audit
                            .event(AuditAction::PluginError, AuditOutcome::Failure)
                            .with_resource("content", Some(id.to_string()))
                            .with_details(json!({
                                "hook": "on-before-save",
                                "content_type": content_type,
                                "error": e.to_string(),
                            })),
                    )
                    .await;
            }
            state
                .audit
                .record(
                    audit
                        .event(action, AuditOutcome::Denied)
                        .with_resource("content", Some(id.to_string()))
                        .with_details(json!({
                            "content_type": content_type,
                            "slug": payload.slug,
                            "title": payload.title,
                            "reason": e.to_string(),
                        })),
                )
                .await;
            return Err(if rejected {
                api_error(StatusCode::UNPROCESSABLE_ENTITY, e.to_string())
            } else {
                // プラグインの不具合（トラップ・タイムアウト・不正な出力）はサーバー側のエラー
                api_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("Plugin hook failed: {}", e),
                )
            });
        }
    };

    let rendered_html = render::render_content_html_for_api(state, &saved.blocks).await;

    // 3. カスタムフィールドの抽出
    let custom_fields = schema
        .fields
        .iter()
        .filter(|field| !is_standard_column(&field.name))
        .filter_map(|field| {
            payload
                .fields
                .get(&field.name)
                .map(|val| (field.name.clone(), val.clone()))
        })
        .collect();

    Ok(SavedContent {
        title: saved.title,
        slug: saved.slug,
        blocks: saved.blocks,
        rendered_html,
        custom_fields,
    })
}

/// Records the outcome of storing a content record (`content.create` / `content.update`) and
/// maps a database error to the response
async fn record_store_result(
    state: &AppState,
    audit: &AuditContext,
    action: AuditAction,
    record: &ContentRecord,
    result: aegis_core::Result<()>,
) -> Result<(), ApiError> {
    let mut details = json!({
        "content_type": record.content_type,
        "slug": record.slug,
        "title": record.title,
        "status": record.status,
    });
    let outcome = match &result {
        Ok(()) => AuditOutcome::Success,
        Err(e) => {
            details["error"] = json!(e.to_string());
            AuditOutcome::Failure
        }
    };
    state
        .audit
        .record(
            audit
                .event(action, outcome)
                .with_resource("content", Some(record.id.clone()))
                .with_details(details),
        )
        .await;
    result.map_err(|e| match e {
        // カスタムフィールドの値が列型に変換できない場合はクライアントの入力エラー
        AegisError::Validation(_) => api_error(StatusCode::BAD_REQUEST, e.to_string()),
        // Two saves with the same slug at once get past the check before the insert
        AegisError::Database(ref message) if is_unique_violation(message) => api_error(
            StatusCode::CONFLICT,
            "The slug (or another unique value) is already used by another item".to_string(),
        ),
        other => api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Database error: {}", other),
        ),
    })
}

async fn resolve_comments_open_for_item(
    state: &AppState,
    content_type: &str,
    content_id: &str,
) -> Option<bool> {
    let comments = state.comments.as_ref()?;
    if !comments.config.accepts(content_type) {
        return None;
    }
    let settings = state.db.list_settings().await.unwrap_or_default();
    comments
        .is_content_closed_in_settings(&settings, content_type, content_id)
        .map(|closed| !closed)
}

async fn content_response(
    state: &AppState,
    schema: &SchemaDefinition,
    record: ContentRecord,
    blocks: Vec<BlockNode>,
    rendered_html: String,
) -> ContentResponse {
    let relations = {
        let schemas = state.schemas.read().await;
        resolve_relations_for_item(&*state.db, &schemas, schema, &record.custom_fields).await
    };
    let comments_open = resolve_comments_open_for_item(
        state,
        &record.content_type,
        record.source_id.as_deref().unwrap_or(&record.id),
    )
    .await;
    let outdated = translations::is_outdated(state, &record).await;
    let locale = translations::locale_field(&state.config.i18n, &record.locale);
    ContentResponse {
        locale,
        source_id: record.source_id.clone(),
        outdated,
        id: record.id,
        content_type: record.content_type,
        title: record.title,
        slug: record.slug,
        status: record.status,
        blocks,
        rendered_html,
        author_id: record.author_id,
        published_at: record.published_at,
        unpublish_at: record.unpublish_at,
        created_at: record.created_at,
        updated_at: record.updated_at,
        comments_open,
        fields: mask_secret_fields(record.custom_fields),
        relations,
    }
}

pub async fn create_content(
    State(state): State<Arc<AppState>>,
    RequireRole(session): ContributorSession,
    Path(content_type): Path<String>,
    audit: AuditContext,
    Json(mut payload): Json<CreateContentRequest>,
) -> Result<impl IntoResponse, ApiError> {
    if session.role == "reviewer" {
        return Err(api_error(
            StatusCode::FORBIDDEN,
            "Reviewers cannot create new content",
        ));
    }
    // 省略したら下書き。contributor は下書き・レビュー待ちとしてだけ作れる
    let requested_status = payload.status.take().unwrap_or_else(|| "draft".to_string());
    ensure_valid_status(&requested_status)?;
    review::ensure_may_set_status(&session, &requested_status)?;
    let review_note = review::normalize_note(payload.review_note.take())?;
    // 著者は既定でログインユーザー。他人を著者にできるのは admin のみ
    match &payload.author_id {
        None => payload.author_id = Some(session.user_id.clone()),
        Some(author) if author != &session.user_id && role_level(&session.role) < ADMIN => {
            return Err(api_error(
                StatusCode::FORBIDDEN,
                "Only admins can set another user as the author",
            ));
        }
        Some(_) => {}
    }

    let schema = find_schema(&state, &content_type).await?;
    ensure_known_access(&state, &payload.fields)?;
    ensure_valid_purchase_price(&payload.fields)?;
    resolve_access_password(&mut payload.fields, None)?;
    let id = Uuid::new_v4().to_string();
    let now_at = jiff::Timestamp::now();
    let now = now_at.to_rfc3339_auto();
    let author_id = payload.author_id.clone();
    let (status, published_at, unpublish_at) = resolve_publication(
        requested_status,
        payload.published_at.as_deref(),
        payload.unpublish_at.as_deref(),
        None,
        now_at,
        role_level(&session.role) >= ADMIN,
    )?;

    let saved = run_save_pipeline(
        &state,
        &audit,
        AuditAction::ContentCreate,
        &schema,
        &id,
        author_id.as_deref().unwrap_or_default(),
        payload,
    )
    .await?;

    ensure_slug_free(&state, &schema, &content_type, &saved.slug, None, "").await?;

    // 4. ContentRecord 作成および DatabaseAdapter による永続化
    let record = ContentRecord {
        id,
        content_type,
        title: saved.title,
        slug: saved.slug,
        status,
        blocks_json: serde_json::to_string(&saved.blocks).unwrap_or_else(|_| "[]".to_string()),
        author_id,
        published_at,
        unpublish_at,
        created_at: now.clone(),
        updated_at: now,
        custom_fields: saved.custom_fields,
        locale: String::new(),
        source_id: None,
        source_revision: None,
    };
    let version = content_version_snapshot(&record, Some(&session.user_id), review_note.clone())?;
    let publication = if record.status == STATUS_PUBLISHED {
        ContentPublicationChange::PublishVersion(0)
    } else {
        ContentPublicationChange::Keep
    };
    let result = state
        .db
        .insert_content_with_versions(&schema, &record, &[version], publication)
        .await;
    record_store_result(&state, &audit, AuditAction::ContentCreate, &record, result).await?;
    if let Some(decision) = ReviewDecision::of(None, &record, &session.user_id) {
        review::record(
            &state,
            &audit,
            &schema,
            &record,
            decision,
            &session,
            review_note.as_deref(),
        )
        .await;
    }

    if record.status == STATUS_PUBLISHED {
        crate::cdn::purge_content(&state, &record.content_type, &record.id, &record.slug, None)
            .await;
        #[cfg(feature = "search")]
        crate::search::announce_change(&state, &record.content_type, &record.id).await;
        auto_translate::on_source_published(&state, &record).await;
    }

    Ok((
        StatusCode::CREATED,
        Json(content_response(&state, &schema, record, saved.blocks, saved.rendered_html).await),
    ))
}

/// `PUT /api/v1/contents/{content_type}/{slug_or_id}` — 保存済みのコンテンツを上書きする（`editor`。
/// `contributor` は自分の下書き・レビュー待ちを、下書き・レビュー待ちとしてだけ。[`review`]）。
/// 本文は作成と同じで、保存と同じパイプライン（AST 変換・`on-before-save`）を通る。
/// `author_id` を省略すると今の著者のまま。初めて `published` になったときに `published_at` を付ける
/// （`scheduled` は `published_at` に予約した日時）
pub async fn update_content(
    State(state): State<Arc<AppState>>,
    RequireRole(session): ContributorSession,
    Path((content_type, slug_or_id)): Path<(String, String)>,
    audit: AuditContext,
    Json(mut payload): Json<CreateContentRequest>,
) -> Result<Json<ContentResponse>, ApiError> {
    // A status that was sent is checked up front; one that was left out keeps the current state (below)
    if let Some(requested) = payload.status.as_deref() {
        ensure_valid_status(requested)?;
        review::ensure_may_set_status(&session, requested)?;
    }
    let review_note = review::normalize_note(payload.review_note.take())?;
    let schema = find_schema(&state, &content_type).await?;
    ensure_known_access(&state, &payload.fields)?;
    ensure_valid_purchase_price(&payload.fields)?;
    let current = state
        .db
        .get_content(&schema, &slug_or_id)
        .await
        .map_err(|e| {
            api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Database error: {}", e),
            )
        })?
        .ok_or_else(|| {
            api_error(
                StatusCode::NOT_FOUND,
                format!("Content '{}' not found", slug_or_id),
            )
        })?;
    resolve_access_password(&mut payload.fields, Some(&current))?;
    let status_omitted = payload.status.is_none();
    let requested_status = payload
        .status
        .take()
        .unwrap_or_else(|| current.status.clone());
    review::ensure_may_set_status(&session, &requested_status)?;
    review::ensure_may_update(&session, &current, &requested_status)?;

    // Seed a baseline for records saved before versioning was enabled.
    let existing_versions = state
        .db
        .list_content_versions(&content_type, &current.id)
        .await
        .map_err(|e| api_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let needs_baseline = existing_versions.is_empty();
    let mut versions = Vec::new();
    if needs_baseline {
        versions.push(content_version_snapshot(
            &current,
            Some(&session.user_id),
            Some("Initial version".into()),
        )?);
    }

    let author_id = match &payload.author_id {
        None => current.author_id.clone(),
        Some(author)
            if session.role == "reviewer" && Some(author) != current.author_id.as_ref() =>
        {
            return Err(api_error(
                StatusCode::FORBIDDEN,
                "Reviewers cannot change the author",
            ));
        }
        Some(author)
            if Some(author) != current.author_id.as_ref()
                && author != &session.user_id
                && role_level(&session.role) < ADMIN =>
        {
            return Err(api_error(
                StatusCode::FORBIDDEN,
                "Only admins can set another user as the author",
            ));
        }
        Some(author) => Some(author.clone()),
    };

    let publish_requested = payload.publish;
    let now_at = jiff::Timestamp::now();
    let now = now_at.to_rfc3339_auto();
    // Keeping a scheduled item as it is also keeps the time it is scheduled for
    let requested_at = payload.published_at.clone().or_else(|| {
        (status_omitted && requested_status == STATUS_SCHEDULED)
            .then(|| current.published_at.clone())
            .flatten()
    });
    let (status, published_at, unpublish_at) = resolve_publication(
        requested_status,
        requested_at.as_deref(),
        payload.unpublish_at.as_deref(),
        Some(&current),
        now_at,
        false,
    )?;
    let saved = run_save_pipeline(
        &state,
        &audit,
        AuditAction::ContentUpdate,
        &schema,
        &current.id,
        author_id.as_deref().unwrap_or_default(),
        payload,
    )
    .await?;

    if saved.slug != current.slug {
        ensure_slug_free(
            &state,
            &schema,
            &content_type,
            &saved.slug,
            Some(&current.id),
            &current.locale,
        )
        .await?;
    }
    let previous_status = current.status.clone();
    let previous_slug = current.slug.clone();
    // The URL visitors use now: the published version's slug, which only changes when a new version is published
    let live_before = crate::handlers::redirects::live_slug(&state, &schema, &current.id).await;
    // A change under review (`pending`), or one returned / withdrawn (`draft`), on content that has a live version:
    // the live version stays, and the working copy keeps its publication dates for when it is approved
    let keeps_live = live_before.is_some()
        && (status == STATUS_PENDING || (status == "draft" && previous_status == STATUS_PENDING));
    let (published_at, unpublish_at) = if keeps_live {
        (current.published_at.clone(), current.unpublish_at.clone())
    } else {
        (published_at, unpublish_at)
    };
    let record = ContentRecord {
        id: current.id,
        content_type,
        title: saved.title,
        slug: saved.slug,
        status,
        blocks_json: serde_json::to_string(&saved.blocks).unwrap_or_else(|_| "[]".to_string()),
        author_id,
        published_at,
        unpublish_at,
        created_at: current.created_at,
        updated_at: now,
        custom_fields: saved.custom_fields,
        locale: current.locale,
        source_id: current.source_id,
        source_revision: current.source_revision,
    };
    // 翻訳版: 共通の値は原文のものにそろえ、保存したら今の原文の版を確認したことにする
    let record = translations::sync_translation_with_source(&state, &schema, record).await?;
    versions.push(content_version_snapshot(
        &record,
        Some(&session.user_id),
        review_note.clone(),
    )?);
    let publication = match record.status.as_str() {
        _ if keeps_live => ContentPublicationChange::Keep,
        "draft" | "archived" | STATUS_PENDING => ContentPublicationChange::Unpublish,
        STATUS_SCHEDULED if previous_status == STATUS_PUBLISHED && needs_baseline => {
            ContentPublicationChange::EnsureVersion(0)
        }
        STATUS_PUBLISHED if publish_requested || previous_status != STATUS_PUBLISHED => {
            ContentPublicationChange::PublishVersion(versions.len() - 1)
        }
        STATUS_PUBLISHED if previous_status == STATUS_PUBLISHED && needs_baseline => {
            ContentPublicationChange::EnsureVersion(0)
        }
        _ => ContentPublicationChange::Keep,
    };
    let result = match state
        .db
        .update_content_with_versions(&schema, &record, &versions, publication)
        .await
    {
        Ok(true) => Ok(()),
        // 取得と更新の間に削除された
        Ok(false) => {
            return Err(api_error(
                StatusCode::NOT_FOUND,
                format!("Content '{}' not found", slug_or_id),
            ))
        }
        Err(e) => Err(e),
    };
    record_store_result(&state, &audit, AuditAction::ContentUpdate, &record, result).await?;
    translations::mirror_after_save(&state, &schema, &record).await;
    if let Some(decision) = ReviewDecision::of(Some(&previous_status), &record, &session.user_id) {
        review::record(
            &state,
            &audit,
            &schema,
            &record,
            decision,
            &session,
            review_note.as_deref(),
        )
        .await;
    }

    // 公開状態に関わる変更（公開中だった、または今回公開になった）があればCDNキャッシュをパージ
    if previous_status == STATUS_PUBLISHED || record.status == STATUS_PUBLISHED {
        crate::cdn::purge_content(
            &state,
            &record.content_type,
            &record.id,
            &record.slug,
            Some(&previous_slug),
        )
        .await;
        #[cfg(feature = "search")]
        crate::search::announce_change(&state, &record.content_type, &record.id).await;
    }
    if record.status == STATUS_PUBLISHED {
        auto_translate::on_source_published(&state, &record).await;
    }

    // 公開中の URL（公開版の slug）が変わったら、旧 URL からの転送を残す
    if let Some(old) = live_before {
        if let Some(new) = crate::handlers::redirects::live_slug(&state, &schema, &record.id).await
        {
            if new != old {
                crate::handlers::redirects::record_slug_change(
                    &state,
                    &audit,
                    &record.content_type,
                    &old,
                    &new,
                )
                .await;
            }
        }
    }

    Ok(Json(
        content_response(&state, &schema, record, saved.blocks, saved.rendered_html).await,
    ))
}

fn content_version_snapshot(
    record: &ContentRecord,
    actor: Option<&str>,
    note: Option<String>,
) -> Result<ContentVersionRecord, ApiError> {
    let snapshot_json = serde_json::to_string(record)
        .map_err(|e| api_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(ContentVersionRecord {
        content_type: record.content_type.clone(),
        content_id: record.id.clone(),
        revision: 0,
        snapshot_json,
        created_at: jiff::Timestamp::now().to_rfc3339_auto(),
        created_by: actor.map(str::to_owned),
        change_note: note,
    })
}

#[derive(Serialize)]
pub struct ContentVersionSummary {
    pub revision: i64,
    pub created_at: String,
    pub created_by: Option<String>,
    pub change_note: Option<String>,
}

pub async fn list_content_versions(
    State(state): State<Arc<AppState>>,
    _session: ViewerSession,
    Path((content_type, slug_or_id)): Path<(String, String)>,
) -> Result<Json<Vec<ContentVersionSummary>>, ApiError> {
    let schema = find_schema(&state, &content_type).await?;
    let record = state
        .db
        .get_content(&schema, &slug_or_id)
        .await
        .map_err(|e| api_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or_else(|| api_error(StatusCode::NOT_FOUND, "Content not found"))?;
    let versions = state
        .db
        .list_content_versions(&content_type, &record.id)
        .await
        .map_err(|e| api_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(
        versions
            .into_iter()
            .map(|v| ContentVersionSummary {
                revision: v.revision,
                created_at: v.created_at,
                created_by: v.created_by,
                change_note: v.change_note,
            })
            .collect(),
    ))
}

/// 1 つの版の内容（Preview と差分の表示用。復元はしない）
#[derive(Serialize)]
pub struct ContentVersionDetail {
    pub revision: i64,
    pub created_at: String,
    pub created_by: Option<String>,
    pub change_note: Option<String>,
    pub title: String,
    pub slug: String,
    pub blocks: Vec<BlockNode>,
    #[serde(skip_serializing_if = "HashMap::is_empty")]
    pub fields: HashMap<String, serde_json::Value>,
}

/// `GET /api/v1/contents/{content_type}/{slug_or_id}/versions/{revision}` — 保存した版の内容を返す
/// （版の一覧と同じ権限。状態・公開日時などは現在値のままなので返さない）
pub async fn get_content_version(
    State(state): State<Arc<AppState>>,
    _session: ViewerSession,
    Path((content_type, slug_or_id, revision)): Path<(String, String, i64)>,
) -> Result<Json<ContentVersionDetail>, ApiError> {
    let schema = find_schema(&state, &content_type).await?;
    let current = state
        .db
        .get_content(&schema, &slug_or_id)
        .await
        .map_err(|e| api_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or_else(|| api_error(StatusCode::NOT_FOUND, "Content not found"))?;
    let version = state
        .db
        .get_content_version(&content_type, &current.id, revision)
        .await
        .map_err(|e| api_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or_else(|| api_error(StatusCode::NOT_FOUND, "Content version not found"))?;
    let record: ContentRecord = serde_json::from_str(&version.snapshot_json).map_err(|e| {
        api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Invalid stored content version: {}", e),
        )
    })?;
    let blocks: Vec<BlockNode> = serde_json::from_str(&record.blocks_json).unwrap_or_default();
    Ok(Json(ContentVersionDetail {
        revision: version.revision,
        created_at: version.created_at,
        created_by: version.created_by,
        change_note: version.change_note,
        title: record.title,
        slug: record.slug,
        blocks,
        fields: mask_secret_fields(record.custom_fields),
    }))
}

pub async fn restore_content_version(
    State(state): State<Arc<AppState>>,
    RequireRole(session): ContributorSession,
    Path((content_type, slug_or_id, revision)): Path<(String, String, i64)>,
    audit: AuditContext,
) -> Result<Json<ContentResponse>, ApiError> {
    if session.role == "reviewer" {
        return Err(api_error(
            StatusCode::FORBIDDEN,
            "Reviewers cannot restore content versions",
        ));
    }
    let schema = find_schema(&state, &content_type).await?;
    let current = state
        .db
        .get_content(&schema, &slug_or_id)
        .await
        .map_err(|e| api_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or_else(|| api_error(StatusCode::NOT_FOUND, "Content not found"))?;
    review::ensure_may_change(&session, &current)?;
    let version = state
        .db
        .get_content_version(&content_type, &current.id, revision)
        .await
        .map_err(|e| api_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or_else(|| api_error(StatusCode::NOT_FOUND, "Content version not found"))?;
    let mut restored: ContentRecord =
        serde_json::from_str(&version.snapshot_json).map_err(|e| {
            api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("Invalid stored content version: {}", e),
            )
        })?;
    // Editorial rollback restores content fields only; publication state and timestamps stay current.
    restored.id = current.id.clone();
    restored.content_type = current.content_type.clone();
    restored.locale = current.locale.clone();
    restored.source_id = current.source_id.clone();
    // 翻訳版: 共通の値は原文のものにそろえる。戻した版の文章が確認済みだった原文の版
    // （スナップショットの `source_revision`）を引き継ぐので、原文がその後に変わっていれば「訳が古い」と出る。
    // 記録の無い古い版は、今の記録のまま
    let snapshot_revision = restored.source_revision;
    restored.status = current.status.clone();
    restored.author_id = current.author_id.clone();
    restored.published_at = current.published_at.clone();
    restored.unpublish_at = current.unpublish_at.clone();
    restored.created_at = current.created_at.clone();
    restored.updated_at = jiff::Timestamp::now().to_rfc3339_auto();
    restored.source_revision = current.source_revision;
    let mut restored =
        translations::sync_translation_with_source(&state, &schema, restored).await?;
    if restored.is_translation() {
        restored.source_revision = snapshot_revision.or(current.source_revision);
    }
    let restored_version = content_version_snapshot(
        &restored,
        Some(&session.user_id),
        Some(format!("Restored revision {}", revision)),
    )?;
    if !state
        .db
        .update_content_with_versions(
            &schema,
            &restored,
            &[restored_version],
            ContentPublicationChange::Keep,
        )
        .await
        .map_err(|e| api_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    {
        return Err(api_error(StatusCode::NOT_FOUND, "Content not found"));
    }
    translations::mirror_after_save(&state, &schema, &restored).await;
    state
        .audit
        .record(
            audit
                .event(AuditAction::ContentUpdate, AuditOutcome::Success)
                .with_resource("content", Some(restored.id.clone()))
                .with_details(
                    json!({ "content_type": content_type, "restored_revision": revision }),
                ),
        )
        .await;
    let blocks: Vec<BlockNode> = serde_json::from_str(&restored.blocks_json).unwrap_or_default();
    let html = render::render_content_html_for_api(&state, &blocks).await;
    Ok(Json(
        content_response(&state, &schema, restored, blocks, html).await,
    ))
}

/// `DELETE /api/v1/contents/{content_type}/{slug_or_id}` — コンテンツを削除する（`editor`。
/// `contributor` は自分の下書き・レビュー待ちだけ）
pub async fn delete_content(
    State(state): State<Arc<AppState>>,
    RequireRole(session): ContributorSession,
    Path((content_type, slug_or_id)): Path<(String, String)>,
    audit: AuditContext,
) -> Result<StatusCode, ApiError> {
    if session.role == "reviewer" {
        return Err(api_error(
            StatusCode::FORBIDDEN,
            "Reviewers cannot delete content",
        ));
    }
    let schema = find_schema(&state, &content_type).await?;
    let db_error = |e: AegisError| {
        api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Database error: {}", e),
        )
    };
    let current = state
        .db
        .get_content(&schema, &slug_or_id)
        .await
        .map_err(db_error)?
        .ok_or_else(|| {
            api_error(
                StatusCode::NOT_FOUND,
                format!("Content '{}' not found", slug_or_id),
            )
        })?;
    review::ensure_may_change(&session, &current)?;
    // 原文を消すと翻訳版も消える（残すと、原文の無い翻訳版が残る）
    let deleted_translations = translations::delete_translations(&state, &schema, &current)
        .await
        .map_err(db_error)?;
    let result = state.db.delete_content(&schema, &current.id).await;
    if !current.is_translation() {
        // 翻訳の仕事は要らなくなる（翻訳版の記録は、消した翻訳版の分も次の仕事で上書きされず残るだけ）
        let _ = state.db.delete_translation_jobs(&current.id).await;
    }
    let mut details = json!({
        "content_type": content_type,
        "slug": current.slug,
        "title": current.title,
    });
    if deleted_translations > 0 {
        details["deleted_translations"] = json!(deleted_translations);
    }
    // コメントも消す（コメントを無効にしていても、以前のコメントが残らないように）
    if result.is_ok() {
        match state
            .db
            .delete_content_comments(&content_type, &current.id)
            .await
        {
            Ok(0) => {}
            Ok(n) => details["deleted_comments"] = json!(n),
            Err(e) => tracing::warn!(
                "Could not delete the comments of {}/{}: {}",
                content_type,
                current.id,
                e
            ),
        }
    }
    // タグも外す（タグを無効にしていても、以前のタグの結びつきが残らないように）
    if result.is_ok() {
        if let Err(e) = state
            .db
            .delete_content_tags(&content_type, &current.id)
            .await
        {
            tracing::warn!(
                "Could not take the tags off {}/{}: {}",
                content_type,
                current.id,
                e
            );
        }
    }
    let outcome = match &result {
        Ok(_) => AuditOutcome::Success,
        Err(e) => {
            details["error"] = json!(e.to_string());
            AuditOutcome::Failure
        }
    };
    state
        .audit
        .record(
            audit
                .event(AuditAction::ContentDelete, outcome)
                .with_resource("content", Some(current.id.clone()))
                .with_details(details),
        )
        .await;
    result.map_err(db_error)?;
    if current.status == STATUS_PUBLISHED {
        crate::cdn::purge_content(
            &state,
            &current.content_type,
            &current.id,
            &current.slug,
            None,
        )
        .await;
        #[cfg(feature = "search")]
        crate::search::announce_change(&state, &current.content_type, &current.id).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

pub async fn list_content(
    State(state): State<Arc<AppState>>,
    _session: ViewerSession,
    Path(content_type): Path<String>,
    Query(params): Query<ListContentParams>,
) -> Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    let schema_clone = {
        let schemas = state.schemas.read().await;
        let schema = schemas.get(&content_type).ok_or_else(|| {
            (
                StatusCode::NOT_FOUND,
                Json(json!({ "error": format!("Schema '{}' not found", content_type) })),
            )
        })?;
        schema.clone()
    };

    if params.cursor_created_at.is_some() ^ params.cursor_id.is_some() {
        return Err(bad_request(
            "Both 'cursor_created_at' and 'cursor_id' must be provided together".to_string(),
        ));
    }

    let summary = match params.view.as_deref() {
        None | Some("") | Some("full") => false,
        Some("summary") => true,
        Some(other) => {
            return Err(bad_request(format!(
                "Unknown view '{}' (use 'summary' or 'full')",
                other
            )))
        }
    };
    let mut tag_id: Option<String> = None;
    if let Some(tag_str) = params
        .tag
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
    {
        if state.tags.is_none() {
            return Err((
                StatusCode::NOT_FOUND,
                Json(json!({ "error": "Tags are not enabled ([tags].enabled)" })),
            ));
        }
        let tag_record = match state.db.get_tag_by_slug(tag_str).await {
            Ok(Some(tag)) => Some(tag),
            Ok(None) => match state.db.get_tag(tag_str).await {
                Ok(t) => t,
                Err(e) => {
                    return Err((
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Json(json!({ "error": format!("Database error: {}", e) })),
                    ));
                }
            },
            Err(e) => {
                return Err((
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({ "error": format!("Database error: {}", e) })),
                ));
            }
        };
        match tag_record {
            Some(tag) => tag_id = Some(tag.id),
            None => {
                let limit = params
                    .limit
                    .unwrap_or(DEFAULT_LIST_LIMIT)
                    .clamp(1, MAX_LIST_LIMIT);
                return Ok(Json(json!({
                    "contents": [],
                    "total": 0,
                    "limit": limit,
                    "offset": params.offset,
                    "next_cursor_created_at": serde_json::Value::Null,
                    "next_cursor_id": serde_json::Value::Null,
                })));
            }
        }
    }
    let mut filters = Vec::new();
    if let Some(category) = params.category.as_deref().filter(|c| !c.is_empty()) {
        if !has_field(
            &schema_clone,
            "category_id",
            &[FieldType::Relation, FieldType::String],
        ) {
            return Err(bad_request(format!(
                "Schema '{}' has no 'category_id' field to filter by",
                content_type
            )));
        }
        let value = (category != "none").then(|| category.to_string());
        filters.push(("category_id".to_string(), value));
    }
    // `excerpt` (articles, products) and `sku` (products) are searched along with the title and slug
    let search_columns: Vec<String> = ["excerpt", "sku"]
        .into_iter()
        .filter(|name| has_field(&schema_clone, name, &[FieldType::String, FieldType::Text]))
        .map(str::to_string)
        .collect();

    let limit = params
        .limit
        .unwrap_or(DEFAULT_LIST_LIMIT)
        .clamp(1, MAX_LIST_LIMIT);
    let query = ContentListQuery {
        status: params.status.filter(|s| !s.is_empty()),
        search: params
            .q
            .as_deref()
            .map(str::trim)
            .filter(|q| !q.is_empty())
            .map(|q| q.chars().take(MAX_SEARCH_CHARS).collect()),
        search_columns,
        filters,
        tag_id,
        limit: Some(limit),
        offset: params.offset,
        cursor_created_at: params.cursor_created_at.filter(|s| !s.is_empty()),
        cursor_id: params.cursor_id.filter(|s| !s.is_empty()),
        locale: translations::list_locale_filter(&state, params.locale.as_deref())?,
        ..Default::default()
    };
    let page = state
        .db
        .list_contents_page(&schema_clone, &query)
        .await
        .map_err(|e| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": format!("Database error: {}", e) })),
            )
        })?;

    let relations = {
        let schemas = state.schemas.read().await;
        let fields: Vec<_> = page.records.iter().map(|r| &r.custom_fields).collect();
        resolve_relations_for_records(&*state.db, &schemas, &schema_clone, &fields).await
    };

    if summary {
        let mut states = translations::translation_states(&state, &page.records).await;
        let list: Vec<ContentSummaryResponse> = page
            .records
            .into_iter()
            .zip(relations)
            .map(|(r, relations)| ContentSummaryResponse {
                translations: states.remove(&r.id).unwrap_or_default(),
                excerpt: summary_excerpt(&r),
                locale: translations::locale_field(&state.config.i18n, &r.locale),
                source_id: r.source_id.clone(),
                id: r.id,
                content_type: r.content_type,
                title: r.title,
                slug: r.slug,
                status: r.status,
                author_id: r.author_id,
                published_at: r.published_at,
                unpublish_at: r.unpublish_at,
                created_at: r.created_at,
                updated_at: r.updated_at,
                fields: mask_secret_fields(r.custom_fields),
                relations,
            })
            .collect();
        let (next_cursor_created_at, next_cursor_id) = if list.len() == limit as usize {
            if let Some(last) = list.last() {
                (Some(last.created_at.clone()), Some(last.id.clone()))
            } else {
                (None, None)
            }
        } else {
            (None, None)
        };
        return Ok(Json(json!({
            "contents": list,
            "total": page.total,
            "limit": limit,
            "offset": params.offset,
            "next_cursor_created_at": next_cursor_created_at,
            "next_cursor_id": next_cursor_id,
        })));
    }

    let comment_settings = match state.comments.as_ref() {
        Some(comments) if comments.config.accepts(&content_type) => {
            Some(state.db.list_settings().await.unwrap_or_default())
        }
        _ => None,
    };

    let mut list: Vec<ContentResponse> = Vec::with_capacity(page.records.len());
    for (r, relations) in page.records.into_iter().zip(relations) {
        list.push({
            let blocks: Vec<BlockNode> = serde_json::from_str(&r.blocks_json).unwrap_or_default();
            let rendered_html = render::render_content_html_for_api(&state, &blocks).await;
            let comments_open = comment_settings.as_ref().and_then(|settings| {
                state
                    .comments
                    .as_ref()?
                    .is_content_closed_in_settings(
                        settings,
                        &r.content_type,
                        r.source_id.as_deref().unwrap_or(&r.id),
                    )
                    .map(|closed| !closed)
            });
            ContentResponse {
                locale: translations::locale_field(&state.config.i18n, &r.locale),
                source_id: r.source_id.clone(),
                outdated: None,
                id: r.id,
                content_type: r.content_type,
                title: r.title,
                slug: r.slug,
                status: r.status,
                blocks,
                rendered_html,
                author_id: r.author_id,
                published_at: r.published_at,
                unpublish_at: r.unpublish_at,
                created_at: r.created_at,
                updated_at: r.updated_at,
                comments_open,
                fields: mask_secret_fields(r.custom_fields),
                relations,
            }
        });
    }

    let (next_cursor_created_at, next_cursor_id) = if list.len() == limit as usize {
        if let Some(last) = list.last() {
            (Some(last.created_at.clone()), Some(last.id.clone()))
        } else {
            (None, None)
        }
    } else {
        (None, None)
    };

    Ok(Json(json!({
        "contents": list,
        "total": page.total,
        "limit": limit,
        "offset": params.offset,
        "next_cursor_created_at": next_cursor_created_at,
        "next_cursor_id": next_cursor_id,
    })))
}

#[derive(Debug, Default, Deserialize)]
pub struct GetContentParams {
    /// 言語コード。指定すると、`slug_or_id` を slug として、その言語の行を引く（`id` は言語に依らない）
    pub locale: Option<String>,
}

pub async fn get_content(
    State(state): State<Arc<AppState>>,
    _session: ViewerSession,
    Path((content_type, slug_or_id)): Path<(String, String)>,
    Query(params): Query<GetContentParams>,
) -> Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    let schema = find_schema(&state, &content_type).await?;
    let db_error = |e: AegisError| {
        api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Database error: {}", e),
        )
    };
    let found = match params.locale.as_deref().filter(|l| !l.is_empty()) {
        Some(locale) => {
            let locale = translations::normalize_locale(&state, locale)?;
            state
                .db
                .get_content_by_slug(&schema, &slug_or_id, &locale)
                .await
        }
        None => state.db.get_content(&schema, &slug_or_id).await,
    }
    .map_err(db_error)?;
    let record = found.ok_or_else(|| {
        api_error(
            StatusCode::NOT_FOUND,
            format!("Content '{}' not found", slug_or_id),
        )
    })?;
    let blocks: Vec<BlockNode> = serde_json::from_str(&record.blocks_json).unwrap_or_default();
    let rendered_html = render::render_content_html_for_api(&state, &blocks).await;
    Ok(Json(
        content_response(&state, &schema, record, blocks, rendered_html).await,
    ))
}

/// コンテンツが現在公開中であるか（status == "published" かつ unpublish_at を迎えていない）を判定する
pub fn is_currently_published(
    status: &str,
    unpublish_at: Option<&str>,
    now: jiff::Timestamp,
) -> bool {
    if status != STATUS_PUBLISHED {
        return false;
    }
    if let Some(unpub) = unpublish_at {
        if let Ok(due) = aegis_core::time::parse_rfc3339(unpub) {
            if due <= now {
                return false;
            }
        }
    }
    true
}

#[derive(Debug, Default, Deserialize)]
pub struct ScheduleParams {
    /// 絞り込むコンテンツタイプ（省略時は全スキーマ）
    pub content_type: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ScheduleItem {
    pub id: String,
    pub content_type: String,
    pub title: String,
    pub slug: String,
    pub status: String,
    pub published_at: Option<String>,
    pub unpublish_at: Option<String>,
    pub author_id: Option<String>,
    pub updated_at: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ScheduleResponse {
    pub items: Vec<ScheduleItem>,
    pub total: usize,
}

/// `GET /api/v1/schedule` — 公開予定（status: "scheduled"）または非公開予定（unpublish_at あり）または公開中コンテンツの一覧
pub async fn list_schedule(
    State(state): State<Arc<AppState>>,
    _session: ViewerSession,
    Query(params): Query<ScheduleParams>,
) -> Result<Json<ScheduleResponse>, (StatusCode, Json<serde_json::Value>)> {
    let schemas: Vec<SchemaDefinition> = {
        let read = state.schemas.read().await;
        if let Some(ct) = &params.content_type {
            match read.get(ct) {
                Some(s) => vec![s.clone()],
                None => {
                    return Err((
                        StatusCode::NOT_FOUND,
                        Json(json!({ "error": format!("Schema '{}' not found", ct) })),
                    ));
                }
            }
        } else {
            read.values().cloned().collect()
        }
    };

    let mut items = Vec::new();
    for schema in schemas {
        let query = ContentListQuery::default();
        if let Ok(page) = state.db.list_contents_page(&schema, &query).await {
            for record in page.records {
                if record.status == STATUS_SCHEDULED
                    || record.unpublish_at.is_some()
                    || (record.status == STATUS_PUBLISHED && record.published_at.is_some())
                {
                    items.push(ScheduleItem {
                        id: record.id,
                        content_type: record.content_type,
                        title: record.title,
                        slug: record.slug,
                        status: record.status,
                        published_at: record.published_at,
                        unpublish_at: record.unpublish_at,
                        author_id: record.author_id,
                        updated_at: record.updated_at,
                    });
                }
            }
        }
    }

    items.sort_by(|a, b| {
        let time_a = a
            .published_at
            .as_deref()
            .or(a.unpublish_at.as_deref())
            .unwrap_or(&a.updated_at);
        let time_b = b
            .published_at
            .as_deref()
            .or(b.unpublish_at.as_deref())
            .unwrap_or(&b.updated_at);
        time_a.cmp(time_b)
    });

    let total = items.len();
    Ok(Json(ScheduleResponse { items, total }))
}

/// 商品バリエーションの新規作成・更新リクエスト
#[derive(Debug, Deserialize)]
pub struct UpsertVariantRequest {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub sku: Option<String>,
    pub title: String,
    #[serde(default)]
    pub price_override: Option<i64>,
    #[serde(default)]
    pub stock: Option<i64>,
    #[serde(default)]
    pub attributes: HashMap<String, String>,
    #[serde(default)]
    pub position: i32,
}

/// `GET /api/v1/contents/{content_type}/{id}/variants`
/// 指定された商品のバリエーション一覧を取得（viewer以上）
pub async fn list_variants(
    State(state): State<Arc<AppState>>,
    _session: ViewerSession,
    Path((_content_type, id)): Path<(String, String)>,
) -> Result<Json<Vec<aegis_core::ProductVariant>>, ApiError> {
    let variants: Vec<aegis_core::ProductVariant> = state
        .db
        .list_product_variants(&id)
        .await
        .map_err(|e| api_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .into_iter()
        .map(Into::into)
        .collect();
    Ok(Json(variants))
}

/// `POST /api/v1/contents/{content_type}/{id}/variants`
/// 商品バリエーションを作成または更新（editor以上）
pub async fn upsert_variant(
    State(state): State<Arc<AppState>>,
    RequireRole(_session): EditorSession,
    Path((content_type, id)): Path<(String, String)>,
    Json(payload): Json<UpsertVariantRequest>,
) -> Result<(StatusCode, Json<aegis_core::ProductVariant>), ApiError> {
    let schema = find_schema(&state, &content_type).await?;
    let product = state
        .db
        .get_content(&schema, &id)
        .await
        .map_err(|e| api_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or_else(|| api_error(StatusCode::NOT_FOUND, format!("Product '{}' not found", id)))?;

    if payload.title.trim().is_empty() {
        return Err(api_error(
            StatusCode::BAD_REQUEST,
            "Variant title is required",
        ));
    }

    let now = jiff::Timestamp::now().to_rfc3339_secs();
    let variant_id = payload
        .id
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());

    let existing = state
        .db
        .get_product_variant(&variant_id)
        .await
        .map_err(|e| api_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let created_at = existing
        .as_ref()
        .map(|e| e.created_at.clone())
        .unwrap_or_else(|| now.clone());

    let variant = aegis_core::ProductVariant {
        id: variant_id,
        product_id: product.id.clone(),
        sku: payload.sku.filter(|s| !s.trim().is_empty()),
        title: payload.title.trim().to_string(),
        price_override: payload.price_override,
        stock: payload.stock,
        attributes: payload.attributes,
        position: payload.position,
        created_at,
        updated_at: now,
    };
    let record: aegis_db::ProductVariantRecord = (&variant).into();

    state
        .db
        .upsert_product_variant(&record)
        .await
        .map_err(|e| api_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    if product.status == STATUS_PUBLISHED {
        crate::cdn::purge_content(
            &state,
            &product.content_type,
            &product.id,
            &product.slug,
            None,
        )
        .await;
    }

    Ok((StatusCode::OK, Json(variant)))
}

/// `DELETE /api/v1/contents/{content_type}/{id}/variants/{variant_id}`
/// 商品バリエーションを削除（editor以上）
pub async fn delete_variant(
    State(state): State<Arc<AppState>>,
    RequireRole(_session): EditorSession,
    Path((content_type, id, variant_id)): Path<(String, String, String)>,
) -> Result<StatusCode, ApiError> {
    state
        .db
        .delete_product_variant(&variant_id)
        .await
        .map_err(|e| api_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    if let Ok(schema) = find_schema(&state, &content_type).await {
        if let Ok(Some(product)) = state.db.get_content(&schema, &id).await {
            if product.status == STATUS_PUBLISHED {
                crate::cdn::purge_content(
                    &state,
                    &product.content_type,
                    &product.id,
                    &product.slug,
                    None,
                )
                .await;
            }
        }
    }

    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;
    use aegis_db::SqliteAdapter;
    use aegis_schema::{FieldDefinition, FieldType};
    use sqlx::sqlite::SqlitePoolOptions;

    #[tokio::test]
    async fn test_relation_resolution() {
        let pool = SqlitePoolOptions::new()
            .connect("sqlite::memory:")
            .await
            .expect("Failed to connect to in-memory sqlite");

        let adapter = SqliteAdapter::new(pool);
        adapter.init().await.expect("init should succeed");

        // 1. スキーマ定義
        let category_schema = SchemaDefinition {
            public_path: None,
            content_type: "category".to_string(),
            label: "カテゴリ".to_string(),
            description: None,
            fields: vec![
                FieldDefinition {
                    name: "title".to_string(),
                    field_type: FieldType::String,
                    required: true,
                    nullable: false,
                    unique: false,
                    index: true,
                    max_length: Some(100),
                    target: None,
                    indexed_paths: vec![],
                    public: true,
                    translatable: false,
                },
                FieldDefinition {
                    name: "slug".to_string(),
                    field_type: FieldType::String,
                    required: true,
                    nullable: false,
                    unique: true,
                    index: true,
                    max_length: None,
                    target: None,
                    indexed_paths: vec![],
                    public: true,
                    translatable: false,
                },
            ],
        };

        let article_schema = SchemaDefinition {
            public_path: None,
            content_type: "article".to_string(),
            label: "技術記事".to_string(),
            description: None,
            fields: vec![
                FieldDefinition {
                    name: "title".to_string(),
                    field_type: FieldType::String,
                    required: true,
                    nullable: false,
                    unique: false,
                    index: true,
                    max_length: Some(255),
                    target: None,
                    indexed_paths: vec![],
                    public: true,
                    translatable: false,
                },
                FieldDefinition {
                    name: "category_id".to_string(),
                    field_type: FieldType::Relation,
                    required: false,
                    nullable: true,
                    unique: false,
                    index: true,
                    max_length: None,
                    target: Some("category.id".to_string()),
                    indexed_paths: vec![],
                    public: true,
                    translatable: false,
                },
            ],
        };

        let mut schemas_map = HashMap::new();
        schemas_map.insert("category".to_string(), category_schema.clone());
        schemas_map.insert("article".to_string(), article_schema.clone());

        // 2. マイグレーション実行
        adapter
            .run_migrations(&schemas_map)
            .await
            .expect("migrations should succeed");

        // 3. カテゴリレコード挿入
        let cat_record = ContentRecord {
            id: "cat-101".to_string(),
            content_type: "category".to_string(),
            title: "Systems Programming".to_string(),
            slug: "systems".to_string(),
            status: "published".to_string(),
            blocks_json: "[]".to_string(),
            author_id: None,
            published_at: Some("2026-10-22T00:00:00Z".to_string()),
            unpublish_at: None,
            created_at: "2026-10-22T00:00:00Z".to_string(),
            updated_at: "2026-10-22T00:00:00Z".to_string(),
            custom_fields: HashMap::new(),
            locale: String::new(),
            source_id: None,
            source_revision: None,
        };
        adapter
            .insert_content(&category_schema, &cat_record)
            .await
            .expect("insert category should succeed");

        // 4. 記事のリレーション解決テスト
        let mut article_fields = HashMap::new();
        article_fields.insert("category_id".to_string(), json!("cat-101"));

        let relations =
            resolve_relations_for_item(&adapter, &schemas_map, &article_schema, &article_fields)
                .await;

        assert_eq!(relations.len(), 1);
        let resolved_cat = relations
            .get("category_id")
            .expect("category_id relation should be resolved");
        assert_eq!(resolved_cat.id, "cat-101");
        assert_eq!(resolved_cat.content_type, "category");
        assert_eq!(resolved_cat.title, "Systems Programming");
        assert_eq!(resolved_cat.slug, "systems");

        // 5. 存在しないIDの場合はリレーションが空になることをテスト
        let mut invalid_fields = HashMap::new();
        invalid_fields.insert("category_id".to_string(), json!("non-existent-id"));

        let empty_relations =
            resolve_relations_for_item(&adapter, &schemas_map, &article_schema, &invalid_fields)
                .await;

        assert!(empty_relations.is_empty());
    }

    /// What the test `on-before-save` plugin does
    #[derive(Clone, Copy)]
    enum BeforeSave {
        /// Rewrites the title and slug, appends a heading, and tries to change the author
        Edit,
        /// Rejects the save (an SDK plugin returning `Err`)
        Reject,
        /// Fails (a trap or timeout)
        Fail,
    }

    struct BeforeSavePlugin {
        manifest: aegis_core::PluginManifest,
        mode: BeforeSave,
    }

    #[async_trait::async_trait]
    impl aegis_runtime::AegisPlugin for BeforeSavePlugin {
        fn manifest(&self) -> &aegis_core::PluginManifest {
            &self.manifest
        }

        async fn on_before_save(&self, mut post: PostContext) -> aegis_core::Result<PostContext> {
            match self.mode {
                BeforeSave::Edit => {
                    post.title = format!("{} (edited)", post.title.trim());
                    post.slug = post.slug.to_lowercase();
                    post.author_id = "mallory".to_string();
                    let mut blocks: Vec<BlockNode> = serde_json::from_str(&post.blocks_json)?;
                    let mut heading = BlockNode::new("core/heading");
                    heading.attributes = json!({ "level": 2 });
                    heading.text = Some("Added Section".to_string());
                    blocks.push(heading);
                    post.blocks_json = serde_json::to_string(&blocks)?;
                    Ok(post)
                }
                BeforeSave::Reject => Err(AegisError::PluginRejected(
                    "guard: title is required".to_string(),
                )),
                BeforeSave::Fail => Err(AegisError::PluginRuntime("trap".to_string())),
            }
        }
    }

    async fn state_with(mode: BeforeSave) -> Arc<AppState> {
        let mut supervisor = aegis_runtime::PluginSupervisor::new();
        supervisor.register(Arc::new(BeforeSavePlugin {
            manifest: aegis_core::PluginManifest {
                name: "guard".to_string(),
                version: "1.0.0".to_string(),
                entrypoint: "plugin.wasm".to_string(),
                capabilities: aegis_core::PluginCapabilities {
                    csp: None,
                    render_page: None,
                    inline_scripts: false,
                    local_scripts: false,
                    translate: None,
                    embed: None,
                    network: None,
                    storage: None,
                    hooks: vec!["on-before-save".to_string()],
                },
                resource_limits: Default::default(),
                ..Default::default()
            },
            mode,
        }));
        crate::test_support::test_state(supervisor).await
    }

    #[tokio::test]
    async fn test_list_content_pages_and_filters() {
        let state = crate::test_support::test_state(aegis_runtime::PluginSupervisor::new()).await;
        let schema = state.schemas.read().await["article"].clone();
        for n in 1..=5 {
            let status = if n == 5 { "draft" } else { "published" };
            state
                .db
                .insert_content(
                    &schema,
                    &ContentRecord {
                        id: format!("id-{}", n),
                        content_type: "article".to_string(),
                        title: format!("Post {}", n),
                        slug: format!("post-{}", n),
                        status: status.to_string(),
                        blocks_json: r#"[{"name":"core/paragraph","text":"Body"}]"#.to_string(),
                        author_id: None,
                        published_at: None,
                        unpublish_at: None,
                        created_at: format!("2026-10-22T00:00:0{}Z", n),
                        updated_at: format!("2026-10-22T00:00:0{}Z", n),
                        custom_fields: HashMap::new(),
                        locale: String::new(),
                        source_id: None,
                        source_revision: None,
                    },
                )
                .await
                .unwrap();
        }
        let viewer = || {
            RequireRole(aegis_auth::SessionData {
                id: "ses_viewer".to_string(),
                user_id: "viewer1".to_string(),
                role: "viewer".to_string(),
                created_at: String::new(),
                expires_at: String::new(),
                metadata: Default::default(),
            })
        };
        let list = |params: ListContentParams| {
            let state = state.clone();
            async move {
                let response = list_content(
                    State(state),
                    viewer(),
                    Path("article".to_string()),
                    Query(params),
                )
                .await
                .map_err(|(status, _)| status)
                .unwrap()
                .into_response();
                let body = axum::body::to_bytes(response.into_body(), usize::MAX)
                    .await
                    .unwrap();
                serde_json::from_slice::<serde_json::Value>(&body).unwrap()
            }
        };
        let slugs = |body: &serde_json::Value| -> Vec<String> {
            body["contents"]
                .as_array()
                .unwrap()
                .iter()
                .map(|c| c["slug"].as_str().unwrap().to_string())
                .collect()
        };

        let all = list(ListContentParams::default()).await;
        assert_eq!(all["total"], 5);
        assert_eq!(all["limit"], DEFAULT_LIST_LIMIT);
        assert_eq!(slugs(&all).len(), 5);
        assert!(all["contents"][0]["rendered_html"]
            .as_str()
            .unwrap()
            .contains("Body"));

        let page = list(ListContentParams {
            limit: Some(2),
            offset: 1,
            status: Some("published".to_string()),
            ..Default::default()
        })
        .await;
        assert_eq!(page["total"], 4);
        assert_eq!(slugs(&page), vec!["post-3", "post-2"]);

        let capped = list(ListContentParams {
            limit: Some(100_000),
            ..Default::default()
        })
        .await;
        assert_eq!(capped["limit"], MAX_LIST_LIMIT);

        // キーセットページネーション: 最初のページ
        let p1 = list(ListContentParams {
            limit: Some(2),
            ..Default::default()
        })
        .await;
        assert_eq!(p1["total"], 5);
        assert_eq!(slugs(&p1), vec!["post-5", "post-4"]);
        assert_eq!(p1["next_cursor_created_at"], "2026-10-22T00:00:04Z");
        assert_eq!(p1["next_cursor_id"], "id-4");

        // キーセットページネーション: カーソルによる次ページ
        let p2 = list(ListContentParams {
            limit: Some(2),
            cursor_created_at: p1["next_cursor_created_at"].as_str().map(str::to_string),
            cursor_id: p1["next_cursor_id"].as_str().map(str::to_string),
            ..Default::default()
        })
        .await;
        assert_eq!(p2["total"], 5);
        assert_eq!(slugs(&p2), vec!["post-3", "post-2"]);
        assert_eq!(p2["next_cursor_created_at"], "2026-10-22T00:00:02Z");
        assert_eq!(p2["next_cursor_id"], "id-2");

        // キーセットページネーション: 最終ページ
        let p3 = list(ListContentParams {
            limit: Some(2),
            cursor_created_at: p2["next_cursor_created_at"].as_str().map(str::to_string),
            cursor_id: p2["next_cursor_id"].as_str().map(str::to_string),
            ..Default::default()
        })
        .await;
        assert_eq!(p3["total"], 5);
        assert_eq!(slugs(&p3), vec!["post-1"]);
        assert!(p3["next_cursor_created_at"].is_null());
        assert!(p3["next_cursor_id"].is_null());

        // 片方のみ指定した場合は 400 Bad Request
        let err_res = list_content(
            State(state.clone()),
            viewer(),
            Path("article".to_string()),
            Query(ListContentParams {
                cursor_created_at: Some("2026-10-22T00:00:04Z".to_string()),
                ..Default::default()
            }),
        )
        .await;
        assert!(err_res.is_err());
        let (status, err_json) = err_res.err().unwrap();
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(
            err_json.0["error"],
            "Both 'cursor_created_at' and 'cursor_id' must be provided together"
        );
    }

    /// 検索・カテゴリの絞り込み・要約表示（`q` / `category` / `view=summary`）
    #[tokio::test]
    async fn test_list_content_search_filter_and_summary() {
        let article: SchemaDefinition = serde_json::from_value(json!({
            "content_type": "article",
            "label": "Articles",
            "fields": [
                { "name": "excerpt", "type": "string", "required": false, "nullable": true },
                { "name": "category_id", "type": "string", "required": false, "nullable": true }
            ]
        }))
        .unwrap();
        let state = crate::test_support::test_state_with_plugins(
            aegis_runtime::PluginSupervisor::new(),
            vec![article.clone()],
        )
        .await;
        // (title, slug, category, excerpt, 本文)
        let rows = [
            (
                "Rust Streaming",
                "rust-streaming",
                Some("cat-1"),
                Some("About wasm"),
                "Body one",
            ),
            (
                "Cooking 50%_off",
                "cooking",
                Some("cat-1"),
                None,
                "Boil the water first",
            ),
            ("日本語の記事", "japanese", None, None, "本文です"),
            ("Another rust note", "rust-note", Some("cat-2"), None, ""),
        ];
        for (n, (title, slug, category, excerpt, body)) in rows.iter().enumerate() {
            let mut fields = HashMap::new();
            if let Some(category) = category {
                fields.insert("category_id".to_string(), json!(category));
            }
            if let Some(excerpt) = excerpt {
                fields.insert("excerpt".to_string(), json!(excerpt));
            }
            let blocks = if body.is_empty() {
                "[]".to_string()
            } else {
                json!([{ "name": "core/paragraph", "text": body }]).to_string()
            };
            state
                .db
                .insert_content(
                    &article,
                    &ContentRecord {
                        id: format!("id-{}", n + 1),
                        content_type: "article".to_string(),
                        title: title.to_string(),
                        slug: slug.to_string(),
                        status: "draft".to_string(),
                        blocks_json: blocks,
                        author_id: None,
                        published_at: None,
                        unpublish_at: None,
                        created_at: format!("2026-10-22T00:00:0{}Z", n + 1),
                        updated_at: format!("2026-10-22T00:00:0{}Z", n + 1),
                        custom_fields: fields,
                        locale: String::new(),
                        source_id: None,
                        source_revision: None,
                    },
                )
                .await
                .unwrap();
        }
        let viewer = || {
            RequireRole(aegis_auth::SessionData {
                id: "ses_viewer".to_string(),
                user_id: "viewer1".to_string(),
                role: "viewer".to_string(),
                created_at: String::new(),
                expires_at: String::new(),
                metadata: Default::default(),
            })
        };
        let list = |content_type: &'static str, params: ListContentParams| {
            let state = state.clone();
            async move {
                match list_content(
                    State(state),
                    viewer(),
                    Path(content_type.to_string()),
                    Query(params),
                )
                .await
                {
                    Ok(response) => {
                        let body =
                            axum::body::to_bytes(response.into_response().into_body(), usize::MAX)
                                .await
                                .unwrap();
                        (
                            StatusCode::OK,
                            serde_json::from_slice::<serde_json::Value>(&body).unwrap(),
                        )
                    }
                    Err((status, Json(body))) => (status, body),
                }
            }
        };
        let slugs = |body: &serde_json::Value| -> Vec<String> {
            body["contents"]
                .as_array()
                .unwrap()
                .iter()
                .map(|c| c["slug"].as_str().unwrap().to_string())
                .collect()
        };
        let params =
            |q: Option<&str>, category: Option<&str>, view: Option<&str>| ListContentParams {
                q: q.map(str::to_string),
                category: category.map(str::to_string),
                view: view.map(str::to_string),
                ..Default::default()
            };

        // 検索: タイトル・スラッグ・要約（excerpt）。`%` は文字として探す。`total` は条件に合う件数
        let (status, body) = list("article", params(Some("RUST"), None, None)).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            (slugs(&body), body["total"].clone()),
            (
                vec!["rust-note".to_string(), "rust-streaming".to_string()],
                json!(2)
            )
        );
        let (_, body) = list("article", params(Some("wasm"), None, None)).await;
        assert_eq!(slugs(&body), vec!["rust-streaming"]);
        let (_, body) = list("article", params(Some("50%"), None, None)).await;
        assert_eq!(slugs(&body), vec!["cooking"]);
        let (_, body) = list("article", params(Some("記事"), None, None)).await;
        assert_eq!(slugs(&body), vec!["japanese"]);
        // 空の検索語は無視、100 文字を超えた分は使わない
        let (_, body) = list("article", params(Some("  "), None, None)).await;
        assert_eq!(body["total"], 4);
        let (_, body) = list("article", params(Some(&"a".repeat(500)), None, None)).await;
        assert_eq!(body["total"], 0);

        // カテゴリ: ID・未分類（`none`）・検索との組み合わせ
        let (_, body) = list("article", params(None, Some("cat-1"), None)).await;
        assert_eq!(slugs(&body), vec!["cooking", "rust-streaming"]);
        let (_, body) = list("article", params(None, Some("none"), None)).await;
        assert_eq!(slugs(&body), vec!["japanese"]);
        let (_, body) = list("article", params(Some("rust"), Some("cat-1"), None)).await;
        assert_eq!(slugs(&body), vec!["rust-streaming"]);

        // 要約表示: ブロックも描画済み HTML も無く、excerpt が付く（フィールド → 本文の最初の段落 → 空）
        let (_, body) = list("article", params(None, None, Some("summary"))).await;
        assert_eq!(body["total"], 4);
        let first = &body["contents"][0];
        assert!(
            first.get("blocks").is_none() && first.get("rendered_html").is_none(),
            "{}",
            first
        );
        let excerpts: Vec<(String, String)> = body["contents"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| {
                (
                    c["slug"].as_str().unwrap().to_string(),
                    c["excerpt"].as_str().unwrap().to_string(),
                )
            })
            .collect();
        assert_eq!(
            excerpts,
            vec![
                ("rust-note".to_string(), String::new()),
                ("japanese".to_string(), "本文です".to_string()),
                ("cooking".to_string(), "Boil the water first".to_string()),
                ("rust-streaming".to_string(), "About wasm".to_string()),
            ]
        );
        assert_eq!(first["fields"]["category_id"], "cat-2");
        // 既定（と `view=full`）は、これまでどおり全体のデータ
        for view in [None, Some("full")] {
            let (_, body) = list("article", params(None, None, view)).await;
            assert!(body["contents"][0].get("blocks").is_some());
            assert!(body["contents"][0].get("rendered_html").is_some());
            assert!(body["contents"][0].get("excerpt").is_none());
        }

        // 誤った指定は 400（知らない view、`category_id` の無いスキーマへのカテゴリ指定）
        let (status, body) = list("article", params(None, None, Some("tiny"))).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(
            body["error"].as_str().unwrap().contains("Unknown view"),
            "{}",
            body
        );
        let (status, body) = list("page", params(None, Some("cat-1"), None)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(
            body["error"].as_str().unwrap().contains("category_id"),
            "{}",
            body
        );
        // 空の `category` は指定なし
        let (status, _) = list("page", params(None, Some(""), None)).await;
        assert_eq!(status, StatusCode::OK);

        // view=summary でのキーセットページネーション
        let (_, s1) = list(
            "article",
            ListContentParams {
                limit: Some(2),
                view: Some("summary".to_string()),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(s1["total"], 4);
        assert_eq!(slugs(&s1), vec!["rust-note", "japanese"]);
        assert!(s1["next_cursor_created_at"].is_string());
        assert!(s1["next_cursor_id"].is_string());

        let (_, s2) = list(
            "article",
            ListContentParams {
                limit: Some(2),
                view: Some("summary".to_string()),
                cursor_created_at: s1["next_cursor_created_at"].as_str().map(str::to_string),
                cursor_id: s1["next_cursor_id"].as_str().map(str::to_string),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(s2["total"], 4);
        assert_eq!(slugs(&s2), vec!["cooking", "rust-streaming"]);
        assert!(s2["next_cursor_created_at"].is_string());
        assert!(s2["next_cursor_id"].is_string());

        let (_, s3) = list(
            "article",
            ListContentParams {
                limit: Some(2),
                view: Some("summary".to_string()),
                cursor_created_at: s2["next_cursor_created_at"].as_str().map(str::to_string),
                cursor_id: s2["next_cursor_id"].as_str().map(str::to_string),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(s3["total"], 4);
        assert!(s3["contents"].as_array().unwrap().is_empty());
        assert!(s3["next_cursor_created_at"].is_null());
        assert!(s3["next_cursor_id"].is_null());
    }

    async fn create(
        state: &Arc<AppState>,
    ) -> Result<ContentResponse, (StatusCode, serde_json::Value)> {
        let editor = RequireRole(aegis_auth::SessionData {
            id: "ses_test".to_string(),
            user_id: "editor1".to_string(),
            role: "editor".to_string(),
            created_at: String::new(),
            expires_at: String::new(),
            metadata: Default::default(),
        });
        let payload: CreateContentRequest = serde_json::from_value(json!({
            "title": "Hello",
            "slug": "Hello-World",
            "blocks": [{ "name": "core/paragraph", "text": "Body" }]
        }))
        .unwrap();
        let response = create_content(
            State(state.clone()),
            editor,
            Path("article".to_string()),
            AuditContext::default(),
            Json(payload),
        )
        .await
        .map_err(|(status, Json(body))| (status, body))?
        .into_response();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        Ok(serde_json::from_slice(&bytes).unwrap())
    }

    async fn audit_actions(state: &Arc<AppState>) -> Vec<(AuditAction, AuditOutcome)> {
        let mut events = state
            .db
            .query_audit_events(&aegis_core::AuditQuery {
                limit: 50,
                ..Default::default()
            })
            .await
            .unwrap();
        events.reverse();
        events.into_iter().map(|e| (e.action, e.outcome)).collect()
    }

    fn session<const LEVEL: u8>(user_id: &str, role: &str) -> RequireRole<LEVEL> {
        RequireRole(aegis_auth::SessionData {
            id: format!("ses_{}", user_id),
            user_id: user_id.to_string(),
            role: role.to_string(),
            created_at: String::new(),
            expires_at: String::new(),
            metadata: Default::default(),
        })
    }

    async fn update(
        state: &Arc<AppState>,
        actor: ContributorSession,
        slug_or_id: &str,
        payload: serde_json::Value,
    ) -> Result<ContentResponse, StatusCode> {
        update_content(
            State(state.clone()),
            actor,
            Path(("article".to_string(), slug_or_id.to_string())),
            AuditContext::default(),
            Json(serde_json::from_value(payload).unwrap()),
        )
        .await
        .map(|Json(body)| body)
        .map_err(|(status, _)| status)
    }

    #[tokio::test]
    async fn test_update_and_delete_content() {
        let state = state_with(BeforeSave::Edit).await;
        let created = create(&state).await.unwrap();
        assert_eq!(created.published_at, None);

        // Publishing sets published_at once; hooks run again on update
        let published = update(
            &state,
            session("editor2", "editor"),
            &created.id,
            json!({ "title": "Second", "slug": "second", "status": "published",
                    "blocks": [{ "name": "core/paragraph", "text": "New body" }] }),
        )
        .await
        .unwrap();
        assert_eq!(published.id, created.id);
        assert_eq!(published.title, "Second (edited)");
        assert_eq!(published.created_at, created.created_at);
        // The author stays when author_id is omitted
        assert_eq!(published.author_id.as_deref(), Some("editor1"));
        let first_published = published.published_at.clone().expect("published");

        let again = update(
            &state,
            session("editor2", "editor"),
            "second",
            json!({ "title": "Third", "slug": "second", "status": "published" }),
        )
        .await
        .unwrap();
        assert_eq!(
            again.published_at.as_deref(),
            Some(first_published.as_str())
        );

        // Only admins may hand the content to someone else
        assert_eq!(
            update(
                &state,
                session("editor2", "editor"),
                "second",
                json!({ "title": "x", "slug": "second", "author_id": "mallory" }),
            )
            .await
            .unwrap_err(),
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            update(
                &state,
                session("editor2", "editor"),
                "missing",
                json!({ "title": "x", "slug": "x" })
            )
            .await
            .unwrap_err(),
            StatusCode::NOT_FOUND
        );

        let delete = |slug: &'static str| {
            let state = state.clone();
            async move {
                delete_content(
                    State(state),
                    session("editor2", "editor"),
                    Path(("article".to_string(), slug.to_string())),
                    AuditContext::default(),
                )
                .await
                .map_err(|(status, _)| status)
            }
        };
        assert_eq!(delete("second").await, Ok(StatusCode::NO_CONTENT));
        assert_eq!(delete("second").await, Err(StatusCode::NOT_FOUND));

        let actions = audit_actions(&state).await;
        assert_eq!(
            actions,
            vec![
                (AuditAction::ContentCreate, AuditOutcome::Success),
                (AuditAction::ContentUpdate, AuditOutcome::Success),
                (AuditAction::ContentUpdate, AuditOutcome::Success),
                (AuditAction::ContentDelete, AuditOutcome::Success),
            ]
        );
    }

    #[tokio::test]
    async fn test_before_save_changes_are_saved() {
        let state = state_with(BeforeSave::Edit).await;
        let created = create(&state).await.unwrap();
        assert_eq!(created.title, "Hello (edited)");
        assert_eq!(created.slug, "hello-world");
        // A plugin cannot reassign authorship
        assert_eq!(created.author_id.as_deref(), Some("editor1"));
        // The added heading goes through the built-in transforms and the renderer
        assert_eq!(created.blocks.len(), 2);
        assert_eq!(created.blocks[1].attributes["id"], json!("added-section"));
        assert!(created
            .rendered_html
            .contains("<h2 id=\"added-section\">Added Section</h2>"));

        let schema = state.schemas.read().await["article"].clone();
        let stored = state
            .db
            .get_content(&schema, "hello-world")
            .await
            .unwrap()
            .expect("saved under the slug the plugin returned");
        assert_eq!(stored.title, "Hello (edited)");
        assert_eq!(stored.author_id.as_deref(), Some("editor1"));
        assert!(stored.blocks_json.contains("Added Section"));
    }

    #[tokio::test]
    async fn test_before_save_rejection_blocks_the_save() {
        let state = state_with(BeforeSave::Reject).await;
        let (status, body) = create(&state).await.unwrap_err();
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            body["error"],
            "Rejected by plugin: guard: title is required"
        );

        let schema = state.schemas.read().await["article"].clone();
        assert!(state.db.list_contents(&schema).await.unwrap().is_empty());
        // A rejection is not a plugin failure
        assert_eq!(
            audit_actions(&state).await,
            vec![(AuditAction::ContentCreate, AuditOutcome::Denied)]
        );
    }

    #[tokio::test]
    async fn test_before_save_failure_blocks_the_save() {
        let state = state_with(BeforeSave::Fail).await;
        let (status, _) = create(&state).await.unwrap_err();
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);

        let schema = state.schemas.read().await["article"].clone();
        assert!(state.db.list_contents(&schema).await.unwrap().is_empty());
        assert_eq!(
            audit_actions(&state).await,
            vec![
                (AuditAction::PluginError, AuditOutcome::Failure),
                (AuditAction::ContentCreate, AuditOutcome::Denied),
            ]
        );
    }

    #[test]
    fn test_accept_before_save_validates_the_returned_post() {
        let original = PostContext {
            id: "id-1".to_string(),
            title: "T".to_string(),
            slug: "t".to_string(),
            author_id: "editor1".to_string(),
            blocks_json: "[]".to_string(),
        };
        let with = |f: fn(&mut PostContext)| {
            let mut post = original.clone();
            f(&mut post);
            accept_before_save(&original, Vec::new(), post)
        };
        assert!(with(|p| p.slug = "  ".to_string()).is_err());
        assert!(with(|p| p.blocks_json = "{not json".to_string()).is_err());
        assert!(with(|p| p.blocks_json = String::new())
            .unwrap()
            .blocks
            .is_empty());
        assert_eq!(with(|_| {}).unwrap().title, "T");
    }
}

#[cfg(test)]
#[path = "content_versions_tests.rs"]
mod version_tests;
