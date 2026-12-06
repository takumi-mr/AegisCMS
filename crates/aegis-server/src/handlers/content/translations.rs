//! 翻訳版のコンテンツ（docs/i18n.md 3 と 8）。翻訳版は言語ごとの別の行で、原文の行に `source_id` で結びつく。
//! 作成と一覧はここ、更新・削除・取得は通常のコンテンツ API が、行の言語を引き継いで扱う

use std::sync::Arc;

use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::IntoResponse,
    Json,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{
    api_error, content_response, content_version_snapshot, ensure_slug_free, record_store_result,
    run_save_pipeline, ApiError, ContentSummaryResponse, CreateContentRequest,
};
use crate::audit::AuditContext;
use crate::auth::authorize::RequireRole;
use crate::auth::{ContributorSession, ViewerSession};
use crate::i18n::I18nConfig;
use crate::state::AppState;
use aegis_ast::BlockNode;
use aegis_core::time::TimestampExt;
use aegis_core::{AegisError, AuditAction};
use aegis_db::{ContentListQuery, ContentPublicationChange, ContentRecord, LocaleFilter};
use aegis_schema::SchemaDefinition;

/// 応答の `locale`。多言語対応が無効なら出さない。原文（空文字）は `default_locale`
pub(super) fn locale_field(config: &I18nConfig, locale: &str) -> Option<String> {
    if !config.enabled() {
        return None;
    }
    Some(if locale.is_empty() {
        config.default_locale.clone()
    } else {
        locale.to_string()
    })
}

/// リクエストの言語コードを、保存する形（原文は空文字）にする。サイトの言語でなければ 400
pub(super) fn normalize_locale(state: &AppState, locale: &str) -> Result<String, ApiError> {
    let config = &state.config.i18n;
    if !config.enabled() {
        return Err(api_error(
            StatusCode::BAD_REQUEST,
            "Multilingual support is not enabled ([i18n].locales is empty)",
        ));
    }
    if locale == config.default_locale {
        return Ok(String::new());
    }
    if config.locales.iter().any(|l| l == locale) {
        return Ok(locale.to_string());
    }
    Err(api_error(
        StatusCode::BAD_REQUEST,
        format!("Unknown locale '{locale}': use one of [i18n].locales"),
    ))
}

/// 一覧の `locale` パラメーター。省略は原文だけ、`*` は全部
pub(super) fn list_locale_filter(
    state: &AppState,
    locale: Option<&str>,
) -> Result<LocaleFilter, ApiError> {
    match locale.filter(|l| !l.is_empty()) {
        None => Ok(LocaleFilter::Source),
        Some("*") => Ok(LocaleFilter::All),
        Some(locale) => Ok(LocaleFilter::Only(normalize_locale(state, locale)?)),
    }
}

/// 原文の今の版（版の履歴の最新の番号）。履歴の無い行は 0
async fn latest_revision(state: &AppState, source: &ContentRecord) -> Result<i64, ApiError> {
    let versions = state
        .db
        .list_content_versions(&source.content_type, &source.id)
        .await
        .map_err(|e| api_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(versions.iter().map(|v| v.revision).max().unwrap_or(0))
}

/// 翻訳版が、今の原文より古い版を訳したものか。翻訳版でなければ `None`
pub(super) async fn is_outdated(state: &AppState, record: &ContentRecord) -> Option<bool> {
    let source_id = record.source_id.as_deref()?;
    let versions = state
        .db
        .list_content_versions(&record.content_type, source_id)
        .await
        .ok()?;
    let latest = versions.iter().map(|v| v.revision).max().unwrap_or(0);
    Some(record.source_revision != Some(latest))
}

async fn find_source(
    state: &AppState,
    schema: &SchemaDefinition,
    translation: &ContentRecord,
) -> Result<ContentRecord, ApiError> {
    let source_id = translation.source_id.as_deref().unwrap_or_default();
    state
        .db
        .get_content(schema, source_id)
        .await
        .map_err(|e| api_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .filter(|source| !source.is_translation())
        .ok_or_else(|| {
            api_error(
                StatusCode::CONFLICT,
                "The source of this translation no longer exists",
            )
        })
}

/// 翻訳版の保存: 共通の値（`translatable` でないフィールド）は原文のものにそろえ、
/// 保存した時点の原文の版を `source_revision` に記録する。原文の行はそのまま返す
pub(super) async fn sync_translation_with_source(
    state: &AppState,
    schema: &SchemaDefinition,
    mut record: ContentRecord,
) -> Result<ContentRecord, ApiError> {
    if !record.is_translation() {
        return Ok(record);
    }
    let source = find_source(state, schema, &record).await?;
    for field in schema
        .fields
        .iter()
        .filter(|f| !f.translatable && !aegis_db::is_standard_column(&f.name))
    {
        // 一意のフィールドは翻訳版に持たせない（`mirror_shared_fields` と同じ）
        if field.unique {
            record.custom_fields.remove(&field.name);
            continue;
        }
        match source.custom_fields.get(&field.name) {
            Some(value) => record
                .custom_fields
                .insert(field.name.clone(), value.clone()),
            None => record.custom_fields.remove(&field.name),
        };
    }
    record.source_revision = Some(latest_revision(state, &source).await?);
    Ok(record)
}

/// 原文を保存したあと、共通の値を翻訳版へ写す。失敗しても原文の保存は成功のまま（次の保存で追いつく）
pub(super) async fn mirror_after_save(
    state: &AppState,
    schema: &SchemaDefinition,
    record: &ContentRecord,
) {
    if record.is_translation() {
        return;
    }
    if let Err(e) = state.db.mirror_shared_fields(schema, record).await {
        tracing::warn!(
            "Could not copy shared values of '{}' to its translations: {}",
            record.id,
            e
        );
    }
}

/// 原文を消すときに、翻訳版も消す。消した数を返す
pub(super) async fn delete_translations(
    state: &AppState,
    schema: &SchemaDefinition,
    source: &ContentRecord,
) -> Result<usize, AegisError> {
    if source.is_translation() {
        return Ok(0);
    }
    let translations = state
        .db
        .list_contents_page(
            schema,
            &ContentListQuery {
                locale: LocaleFilter::Translations,
                source_id: Some(source.id.clone()),
                ..Default::default()
            },
        )
        .await?
        .records;
    let mut deleted = 0;
    for translation in translations {
        if state.db.delete_content(schema, &translation.id).await? {
            deleted += 1;
        }
    }
    Ok(deleted)
}

async fn source_by_path(
    state: &AppState,
    schema: &SchemaDefinition,
    slug_or_id: &str,
) -> Result<ContentRecord, ApiError> {
    let record = state
        .db
        .get_content(schema, slug_or_id)
        .await
        .map_err(|e| api_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .ok_or_else(|| {
            api_error(
                StatusCode::NOT_FOUND,
                format!("Content '{slug_or_id}' not found"),
            )
        })?;
    if record.is_translation() {
        return Err(api_error(
            StatusCode::BAD_REQUEST,
            "A translation cannot be translated again: use the source item",
        ));
    }
    Ok(record)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateTranslationRequest {
    /// 翻訳先の言語（`[i18n].locales` のうち `default_locale` 以外）
    pub locale: String,
    /// 省略すると原文のまま（あとで訳す）
    #[serde(default)]
    pub title: Option<String>,
    /// 省略すると原文の slug
    #[serde(default)]
    pub slug: Option<String>,
    /// 省略すると原文の本文
    #[serde(default)]
    pub blocks: Option<Vec<BlockNode>>,
    /// `translatable` なフィールドの値。省略したものは原文の値。ほかのフィールドは原文のものが入る
    #[serde(default)]
    pub fields: std::collections::HashMap<String, serde_json::Value>,
}

/// `POST /api/v1/contents/{content_type}/{slug_or_id}/translations` — 原文の翻訳版を、下書きとして作る。
/// 内容は原文の写し（リクエストで上書きできる）。共通の値は原文と同じになる
pub async fn create_translation(
    State(state): State<Arc<AppState>>,
    RequireRole(session): ContributorSession,
    Path((content_type, slug_or_id)): Path<(String, String)>,
    audit: AuditContext,
    Json(payload): Json<CreateTranslationRequest>,
) -> Result<impl IntoResponse, ApiError> {
    if session.role == "reviewer" {
        return Err(api_error(
            StatusCode::FORBIDDEN,
            "Reviewers cannot create new content",
        ));
    }
    let locale = normalize_locale(&state, &payload.locale)?;
    if locale.is_empty() {
        return Err(api_error(
            StatusCode::BAD_REQUEST,
            "The default language is the source: translate into another locale",
        ));
    }
    let schema = super::find_schema(&state, &content_type).await?;
    let source = source_by_path(&state, &schema, &slug_or_id).await?;
    if let Some(name) = payload.fields.keys().find(|name| {
        !schema
            .fields
            .iter()
            .any(|f| &f.name == *name && f.translatable)
    }) {
        return Err(api_error(
            StatusCode::BAD_REQUEST,
            format!("Field '{name}' is not translatable: edit it on the source item"),
        ));
    }
    let existing = state
        .db
        .list_contents_page(
            &schema,
            &ContentListQuery {
                locale: LocaleFilter::Only(locale.clone()),
                source_id: Some(source.id.clone()),
                limit: Some(1),
                ..Default::default()
            },
        )
        .await
        .map_err(|e| api_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    if !existing.records.is_empty() {
        return Err(api_error(
            StatusCode::CONFLICT,
            format!("A '{}' translation already exists", payload.locale),
        ));
    }

    let source_blocks: Vec<BlockNode> =
        serde_json::from_str(&source.blocks_json).unwrap_or_default();
    // 訳す値だけを保存の流れに通す。共通の値はあとで原文のものを入れる
    let mut fields = std::collections::HashMap::new();
    for field in schema.fields.iter().filter(|f| f.translatable) {
        let value = payload
            .fields
            .get(&field.name)
            .or_else(|| source.custom_fields.get(&field.name));
        if let Some(value) = value {
            fields.insert(field.name.clone(), value.clone());
        }
    }
    let id = Uuid::new_v4().to_string();
    let now = jiff::Timestamp::now().to_rfc3339_auto();
    let saved = run_save_pipeline(
        &state,
        &audit,
        AuditAction::ContentCreate,
        &schema,
        &id,
        &session.user_id,
        CreateContentRequest {
            title: payload.title.unwrap_or_else(|| source.title.clone()),
            slug: payload.slug.unwrap_or_else(|| source.slug.clone()),
            status: None,
            blocks: payload.blocks.unwrap_or(source_blocks),
            author_id: Some(session.user_id.clone()),
            published_at: None,
            unpublish_at: None,
            publish: false,
            review_note: None,
            fields,
        },
    )
    .await?;
    ensure_slug_free(&state, &schema, &content_type, &saved.slug, None, &locale).await?;

    let record = ContentRecord {
        id,
        content_type,
        title: saved.title,
        slug: saved.slug,
        status: "draft".to_string(),
        blocks_json: serde_json::to_string(&saved.blocks).unwrap_or_else(|_| "[]".to_string()),
        author_id: Some(session.user_id.clone()),
        published_at: None,
        unpublish_at: None,
        created_at: now.clone(),
        updated_at: now,
        custom_fields: saved.custom_fields,
        locale,
        source_id: Some(source.id.clone()),
        source_revision: None,
    };
    let record = sync_translation_with_source(&state, &schema, record).await?;
    let version = content_version_snapshot(&record, Some(&session.user_id), None)?;
    let result = state
        .db
        .insert_content_with_versions(&schema, &record, &[version], ContentPublicationChange::Keep)
        .await;
    record_store_result(&state, &audit, AuditAction::ContentCreate, &record, result).await?;
    Ok((
        StatusCode::CREATED,
        Json(content_response(&state, &schema, record, saved.blocks, saved.rendered_html).await),
    ))
}

/// `GET /api/v1/contents/{content_type}/{slug_or_id}/translations` — 原文の翻訳版の一覧（言語の順）
pub async fn list_translations(
    State(state): State<Arc<AppState>>,
    _session: ViewerSession,
    Path((content_type, slug_or_id)): Path<(String, String)>,
) -> Result<Json<Vec<ContentSummaryResponse>>, ApiError> {
    if !state.config.i18n.enabled() {
        return Ok(Json(Vec::new()));
    }
    let schema = super::find_schema(&state, &content_type).await?;
    let source = source_by_path(&state, &schema, &slug_or_id).await?;
    let mut records = state
        .db
        .list_contents_page(
            &schema,
            &ContentListQuery {
                locale: LocaleFilter::Translations,
                source_id: Some(source.id.clone()),
                ..Default::default()
            },
        )
        .await
        .map_err(|e| api_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .records;
    records.sort_by(|a, b| a.locale.cmp(&b.locale));
    Ok(Json(
        records
            .into_iter()
            .map(|r| ContentSummaryResponse {
                excerpt: super::summary_excerpt(&r),
                locale: locale_field(&state.config.i18n, &r.locale),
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
                fields: super::mask_secret_fields(r.custom_fields),
                relations: Default::default(),
                translations: Vec::new(),
            })
            .collect(),
    ))
}

/// 一覧の 1 行にある、言語ごとの翻訳版の状態
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TranslationState {
    pub locale: String,
    pub status: String,
    /// 訳したあとに原文が更新された
    pub outdated: bool,
}

/// 一覧の原文の行ごとの翻訳版の状態（キーは原文の `id`）。多言語が無効なとき、翻訳版の行のとき、
/// 翻訳の無い行は含まない。1 行につき 2 回引くので、管理画面の一覧（`view=summary`）だけで使う
pub(super) async fn translation_states(
    state: &AppState,
    records: &[ContentRecord],
) -> std::collections::HashMap<String, Vec<TranslationState>> {
    let mut out = std::collections::HashMap::new();
    if !state.config.i18n.enabled() {
        return out;
    }
    let schemas = state.schemas.read().await;
    for source in records.iter().filter(|r| !r.is_translation()) {
        let Some(schema) = schemas.get(&source.content_type) else {
            continue;
        };
        let Ok(page) = state
            .db
            .list_contents_page(
                schema,
                &ContentListQuery {
                    locale: LocaleFilter::Translations,
                    source_id: Some(source.id.clone()),
                    ..Default::default()
                },
            )
            .await
        else {
            continue;
        };
        if page.records.is_empty() {
            continue;
        }
        let latest = match state
            .db
            .list_content_versions(&source.content_type, &source.id)
            .await
        {
            Ok(versions) => versions.iter().map(|v| v.revision).max().unwrap_or(0),
            Err(_) => continue,
        };
        let mut states: Vec<TranslationState> = page
            .records
            .into_iter()
            .map(|t| TranslationState {
                outdated: t.source_revision != Some(latest),
                locale: t.locale,
                status: t.status,
            })
            .collect();
        states.sort_by(|a, b| a.locale.cmp(&b.locale));
        out.insert(source.id.clone(), states);
    }
    out
}

/// `GET /api/v1/i18n` の応答
#[derive(Debug, Serialize)]
pub struct I18nInfoResponse {
    pub enabled: bool,
    /// 原文の言語（`enabled` でないときは空）
    pub default_locale: String,
    /// 翻訳先の言語（`default_locale` を除く）
    pub locales: Vec<String>,
    /// 自動翻訳の提供元（`[i18n.translation].provider`）が使えるか。Admin Studio の「自動翻訳」ボタンを出すかを決める
    pub auto_translate: bool,
}

/// `GET /api/v1/i18n` — サイトが持つ言語（Admin Studio が翻訳の操作を出すかを決める）
pub async fn get_i18n_info(
    State(state): State<Arc<AppState>>,
    _session: ViewerSession,
) -> Json<I18nInfoResponse> {
    let i18n = &state.config.i18n;
    Json(I18nInfoResponse {
        enabled: i18n.enabled(),
        default_locale: if i18n.enabled() {
            i18n.default_locale.clone()
        } else {
            String::new()
        },
        locales: i18n
            .locales
            .iter()
            .filter(|l| **l != i18n.default_locale)
            .cloned()
            .collect(),
        auto_translate: i18n.enabled() && state.translator.is_some(),
    })
}
