//! 商品のバリエーションの名前と属性の翻訳の API（管理。docs/i18n.md 5）。
//! バリエーションの行（価格・在庫・SKU）は原文の商品に 1 組で、言語ごとに持つのは名前と属性の表示名だけ

use std::collections::HashMap;
use std::sync::Arc;

use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::auth::{EditorSession, ViewerSession};
use crate::state::AppState;
use aegis_db::{ContentRecord, VariantTranslation};

type ApiError = (StatusCode, Json<serde_json::Value>);

fn api_error(status: StatusCode, message: impl Into<String>) -> ApiError {
    (status, Json(json!({ "error": message.into() })))
}

fn internal(e: impl std::fmt::Display) -> ApiError {
    tracing::error!("Variant translation: {}", e);
    api_error(StatusCode::INTERNAL_SERVER_ERROR, "Internal server error")
}

/// バリエーションの翻訳の応答
#[derive(Debug, Serialize)]
pub struct VariantTranslationResponse {
    pub variant_id: String,
    pub locale: String,
    pub title: String,
    pub attributes: HashMap<String, String>,
    pub updated_at: String,
}

impl From<VariantTranslation> for VariantTranslationResponse {
    fn from(t: VariantTranslation) -> Self {
        Self {
            variant_id: t.variant_id,
            locale: t.locale,
            title: t.title,
            attributes: serde_json::from_str(&t.attributes_json).unwrap_or_default(),
            updated_at: t.updated_at,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct VariantTranslationRequest {
    pub title: String,
    /// 属性の表示名（キーは原文のバリエーションの属性のもの。ほかのキーは受け付けない）
    #[serde(default)]
    pub attributes: HashMap<String, String>,
}

/// 商品を引く。翻訳版の `id` や slug で指されても、バリエーションは原文の商品のもの
async fn find_product(
    state: &AppState,
    content_type: &str,
    id: &str,
) -> Result<ContentRecord, ApiError> {
    let schema = state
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
        })?;
    let record = state
        .db
        .get_content(&schema, id)
        .await
        .map_err(internal)?
        .ok_or_else(|| api_error(StatusCode::NOT_FOUND, format!("Product '{}' not found", id)))?;
    match record.source_id.clone() {
        Some(source_id) => state
            .db
            .get_content(&schema, &source_id)
            .await
            .map_err(internal)?
            .ok_or_else(|| api_error(StatusCode::NOT_FOUND, "The source product was not found")),
        None => Ok(record),
    }
}

/// 翻訳先の言語（`[i18n].locales` のうち原文の言語以外）
fn translation_locale(state: &AppState, locale: &str) -> Result<String, ApiError> {
    let i18n = &state.config.i18n;
    if !i18n.enabled() {
        return Err(api_error(
            StatusCode::BAD_REQUEST,
            "Multilingual support is not enabled ([i18n].locales)",
        ));
    }
    let locale = locale.trim().to_lowercase();
    if locale == i18n.default_locale {
        return Err(api_error(
            StatusCode::BAD_REQUEST,
            "The default language is the variant itself: translate into another locale",
        ));
    }
    if !i18n.locales.contains(&locale) {
        return Err(api_error(
            StatusCode::BAD_REQUEST,
            format!("Locale '{}' is not in [i18n].locales", locale),
        ));
    }
    Ok(locale)
}

/// `GET /api/v1/contents/{content_type}/{id}/variants/translations` — 商品のすべてのバリエーションの翻訳
/// （バリエーション・言語順。`viewer`）。`[i18n]` が無効なら空
pub async fn list_variant_translations(
    State(state): State<Arc<AppState>>,
    _session: ViewerSession,
    Path((content_type, id)): Path<(String, String)>,
) -> Result<Json<Vec<VariantTranslationResponse>>, ApiError> {
    let product = find_product(&state, &content_type, &id).await?;
    let variants = state
        .db
        .list_product_variants(&product.id)
        .await
        .map_err(internal)?;
    let ids: Vec<String> = variants.into_iter().map(|v| v.id).collect();
    let found = state
        .db
        .list_variant_translations(Some(&ids), None)
        .await
        .map_err(internal)?;
    Ok(Json(found.into_iter().map(Into::into).collect()))
}

/// `PUT /api/v1/contents/{content_type}/{id}/variants/{variant_id}/translations/{locale}` — バリエーションの
/// 名前と属性の表示名を、その言語で保存する（`editor`）。価格・在庫・SKU は全言語で共通
pub async fn put_variant_translation(
    State(state): State<Arc<AppState>>,
    _session: EditorSession,
    Path((content_type, id, variant_id, locale)): Path<(String, String, String, String)>,
    Json(payload): Json<VariantTranslationRequest>,
) -> Result<Json<VariantTranslationResponse>, ApiError> {
    let locale = translation_locale(&state, &locale)?;
    let product = find_product(&state, &content_type, &id).await?;
    let variant = state
        .db
        .get_product_variant(&variant_id)
        .await
        .map_err(internal)?
        .filter(|v| v.product_id == product.id)
        .ok_or_else(|| {
            api_error(
                StatusCode::NOT_FOUND,
                format!("Variant '{}' not found", variant_id),
            )
        })?;
    let title = payload.title.trim().to_string();
    if title.is_empty() {
        return Err(api_error(
            StatusCode::BAD_REQUEST,
            "Variant title is required",
        ));
    }
    let source: HashMap<String, String> =
        serde_json::from_str(&variant.attributes_json).unwrap_or_default();
    let mut attributes = HashMap::new();
    for (key, value) in payload.attributes {
        if !source.contains_key(&key) {
            return Err(api_error(
                StatusCode::BAD_REQUEST,
                format!("The variant has no attribute '{}'", key),
            ));
        }
        let value = value.trim().to_string();
        if !value.is_empty() {
            attributes.insert(key, value);
        }
    }
    let translation = VariantTranslation {
        variant_id: variant.id,
        locale,
        title,
        attributes_json: serde_json::to_string(&attributes).map_err(internal)?,
        updated_at: jiff::Timestamp::now().to_string(),
    };
    state
        .db
        .upsert_variant_translation(&translation)
        .await
        .map_err(internal)?;
    purge_product(&state, &product).await;
    Ok(Json(translation.into()))
}

/// `DELETE /api/v1/contents/{content_type}/{id}/variants/{variant_id}/translations/{locale}` — 翻訳を消す
/// （`editor`）。その言語の公開サイトでは、また原文の名前が出る
pub async fn delete_variant_translation(
    State(state): State<Arc<AppState>>,
    _session: EditorSession,
    Path((content_type, id, variant_id, locale)): Path<(String, String, String, String)>,
) -> Result<StatusCode, ApiError> {
    let locale = translation_locale(&state, &locale)?;
    let product = find_product(&state, &content_type, &id).await?;
    let own = state
        .db
        .get_product_variant(&variant_id)
        .await
        .map_err(internal)?
        .is_some_and(|v| v.product_id == product.id);
    let removed = own
        && state
            .db
            .delete_variant_translation(&variant_id, &locale)
            .await
            .map_err(internal)?;
    if !removed {
        return Err(api_error(
            StatusCode::NOT_FOUND,
            format!("Variant '{}' has no '{}' translation", variant_id, locale),
        ));
    }
    purge_product(&state, &product).await;
    Ok(StatusCode::NO_CONTENT)
}

async fn purge_product(state: &AppState, product: &ContentRecord) {
    if product.status == "published" {
        crate::cdn::purge_content(
            state,
            &product.content_type,
            &product.id,
            &product.slug,
            None,
        )
        .await;
    }
}
