//! 自動翻訳（docs/i18n.md の 6）。翻訳の依頼は仕事（`_aegis_translation_jobs`）として DB に入れ、
//! ワーカーが 1 つずつ、`translate` フックのプラグインで訳して翻訳版に保存する。保存のリクエストの中では訳さない。
//!
//! 手で直した所を守る（6.5）: 翻訳版ごとに、文字列ごとの「原文の指紋」と「機械翻訳の指紋」を残す。
//! 原文が変わった文字列だけを訳し直し、今の訳が機械翻訳と違う（手で直された）文字列は上書きしない。

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use super::{
    api_error, content_version_snapshot, ensure_slug_free, record_store_result, run_save_pipeline,
    translations, ApiError, CreateContentRequest, STATUS_PUBLISHED,
};
use crate::audit::AuditContext;
use crate::auth::authorize::RequireRole;
use crate::auth::{ContributorSession, ViewerSession};
use crate::i18n::TranslationPublish;
use crate::state::AppState;
use crate::translation_segments::{self as segments, SegmentState, Translatable};
use aegis_core::time::TimestampExt;
use aegis_core::{AegisError, AuditAction, Segment, TranslateError, TranslateRequest};
use aegis_db::{
    ContentListQuery, ContentPublicationChange, ContentRecord, LocaleFilter, TranslationJob,
    TranslationJobRelease, JOB_FAILED, JOB_PENDING,
};
use aegis_schema::SchemaDefinition;

/// 仕事を確かめる間隔
const POLL_INTERVAL: Duration = Duration::from_secs(5);
/// 1 回に取り出す仕事の数
const BATCH: u64 = 5;
/// 処理の権利を持てる時間。これを過ぎると、ほかのサーバーが取り直せる
const LEASE_SECONDS: i64 = 15 * 60;
/// 試行の上限。超えると `failed`
const MAX_ATTEMPTS: u32 = 5;
/// `translate` フックの 1 回の呼び出しに渡す、文字列の数と文字数の上限
const BATCH_SEGMENTS: usize = 30;
const BATCH_CHARS: usize = 12_000;

fn now_micros() -> String {
    jiff::Timestamp::now().to_rfc3339_micros()
}

fn after_micros(seconds: i64) -> String {
    jiff::Timestamp::now()
        .checked_add(jiff::SignedDuration::from_secs(seconds))
        .unwrap_or_else(|_| jiff::Timestamp::now())
        .to_rfc3339_micros()
}

/// 翻訳先の言語（`default_locale` 以外のすべて）
pub(crate) fn target_locales(state: &AppState) -> Vec<String> {
    let config = &state.config.i18n;
    config
        .locales
        .iter()
        .filter(|l| **l != config.default_locale)
        .cloned()
        .collect()
}

/// 翻訳の仕事を入れる。すでに待っている・失敗している仕事は、最初からやり直す形になる。
/// 処理の最中の仕事があれば入れない。入れた言語を返す
pub(crate) async fn enqueue(
    state: &AppState,
    content_type: &str,
    content_id: &str,
    locales: &[String],
) -> Result<Vec<String>, AegisError> {
    let now = now_micros();
    let mut queued = Vec::new();
    for locale in locales {
        let job = TranslationJob {
            id: Uuid::new_v4().to_string(),
            content_type: content_type.to_string(),
            content_id: content_id.to_string(),
            locale: locale.clone(),
            status: JOB_PENDING.to_string(),
            attempts: 0,
            next_attempt_at: now.clone(),
            created_at: now.clone(),
            updated_at: now.clone(),
            ..Default::default()
        };
        if state.db.enqueue_translation_job(&job).await? {
            queued.push(locale.clone());
        }
    }
    Ok(queued)
}

/// 原文が公開された・公開中の原文が更新されたときに、`trigger = "on_publish"` なら翻訳を頼む。
/// 失敗しても保存は成功のまま（ログだけ）
pub(crate) async fn on_source_published(state: &AppState, record: &ContentRecord) {
    let config = &state.config.i18n;
    if state.translator.is_none()
        || record.is_translation()
        || record.status != STATUS_PUBLISHED
        || config.translation.trigger != crate::i18n::TranslationTrigger::OnPublish
    {
        return;
    }
    if let Err(e) = enqueue(
        state,
        &record.content_type,
        &record.id,
        &target_locales(state),
    )
    .await
    {
        tracing::warn!("Could not queue the translation of '{}': {}", record.id, e);
    }
}

// ---- API ----

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RequestTranslationBody {
    /// 訳す言語。省略すると、`default_locale` 以外のすべて
    #[serde(default)]
    pub locales: Option<Vec<String>>,
}

#[derive(Debug, Serialize)]
pub struct TranslationJobResponse {
    pub locale: String,
    /// `pending`（待っている・処理中）/ `failed`
    pub status: String,
    pub attempts: u32,
    pub last_error: Option<String>,
    pub updated_at: String,
}

impl From<TranslationJob> for TranslationJobResponse {
    fn from(job: TranslationJob) -> Self {
        Self {
            locale: job.locale,
            status: job.status,
            attempts: job.attempts,
            last_error: job.last_error,
            updated_at: job.updated_at,
        }
    }
}

async fn source_id(
    state: &AppState,
    content_type: &str,
    slug_or_id: &str,
) -> Result<String, ApiError> {
    let schema = super::find_schema(state, content_type).await?;
    let record = state
        .db
        .get_content(&schema, slug_or_id)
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
    Ok(record.id)
}

/// `POST /api/v1/contents/{content_type}/{slug_or_id}/translate` — 自動翻訳を頼む。仕事を入れて 202 で返し、
/// 訳すのはワーカー。訳した結果は翻訳版（下書き、設定によっては公開）になる
pub async fn request_translation(
    State(state): State<Arc<AppState>>,
    RequireRole(session): ContributorSession,
    Path((content_type, slug_or_id)): Path<(String, String)>,
    body: Option<Json<RequestTranslationBody>>,
) -> Result<(StatusCode, Json<Vec<TranslationJobResponse>>), ApiError> {
    if session.role == "reviewer" {
        return Err(api_error(
            StatusCode::FORBIDDEN,
            "Reviewers cannot create new content",
        ));
    }
    if state.translator.is_none() {
        return Err(api_error(
            StatusCode::CONFLICT,
            "Automatic translation is not configured: set [i18n.translation].provider",
        ));
    }
    let targets = target_locales(&state);
    let locales = match body.and_then(|Json(b)| b.locales) {
        None => targets,
        Some(requested) => {
            for locale in &requested {
                if !targets.contains(locale) {
                    return Err(api_error(
                        StatusCode::BAD_REQUEST,
                        format!("'{locale}' is not a language to translate into"),
                    ));
                }
            }
            requested
        }
    };
    if locales.is_empty() {
        return Err(api_error(
            StatusCode::BAD_REQUEST,
            "There is no language to translate into: add one to [i18n].locales",
        ));
    }
    let id = source_id(&state, &content_type, &slug_or_id).await?;
    enqueue(&state, &content_type, &id, &locales)
        .await
        .map_err(|e| api_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let jobs = state
        .db
        .list_translation_jobs(&id)
        .await
        .map_err(|e| api_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok((
        StatusCode::ACCEPTED,
        Json(jobs.into_iter().map(Into::into).collect()),
    ))
}

/// `GET /api/v1/contents/{content_type}/{slug_or_id}/translate` — 待っている・失敗した翻訳の仕事。
/// 終わった仕事は残らない（結果は翻訳版にある）
pub async fn list_translation_jobs(
    State(state): State<Arc<AppState>>,
    _session: ViewerSession,
    Path((content_type, slug_or_id)): Path<(String, String)>,
) -> Result<Json<Vec<TranslationJobResponse>>, ApiError> {
    let id = source_id(&state, &content_type, &slug_or_id).await?;
    let jobs = state
        .db
        .list_translation_jobs(&id)
        .await
        .map_err(|e| api_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(jobs.into_iter().map(Into::into).collect()))
}

// ---- ワーカー ----

/// 仕事を処理するタスクを起動する（`[i18n.translation].provider` があるときだけ）
pub fn spawn_worker(state: Arc<AppState>) {
    if state.translator.is_none() {
        return;
    }
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(POLL_INTERVAL).await;
            if let Err(e) = run_due_jobs(&state).await {
                tracing::warn!("Translation jobs: {}", e);
            }
        }
    });
}

/// 時刻を迎えた仕事を処理して、処理した数を返す
pub async fn run_due_jobs(state: &AppState) -> Result<usize, AegisError> {
    let now = now_micros();
    let due = state.db.due_translation_jobs(&now, BATCH).await?;
    let mut done = 0;
    for job in due {
        let lease = after_micros(LEASE_SECONDS);
        if !state
            .db
            .claim_translation_job(&job.id, &now, &lease)
            .await?
        {
            continue;
        }
        done += 1;
        match translate_job(state, &job).await {
            Ok(note) => {
                tracing::info!(
                    "Translated {} '{}' into {}: {}",
                    job.content_type,
                    job.content_id,
                    job.locale,
                    note
                );
                state.db.complete_translation_job(&job.id, &lease).await?;
            }
            Err(e) => {
                let attempts = job.attempts + 1;
                let give_up = e.permanent || attempts >= MAX_ATTEMPTS;
                tracing::warn!(
                    "Translating {} '{}' into {} failed (attempt {}{}): {}",
                    job.content_type,
                    job.content_id,
                    job.locale,
                    attempts,
                    if give_up { ", giving up" } else { "" },
                    e
                );
                // 30 秒から倍々に、最長 1 時間
                let wait = (30_i64 << attempts.min(7)).min(3600);
                state
                    .db
                    .release_translation_job(&TranslationJobRelease {
                        id: job.id.clone(),
                        status: if give_up { JOB_FAILED } else { JOB_PENDING }.to_string(),
                        attempts,
                        next_attempt_at: after_micros(wait),
                        last_error: Some(e.message),
                        updated_at: now_micros(),
                        lease,
                    })
                    .await?;
            }
        }
    }
    Ok(done)
}

// ---- 1 つの仕事 ----

fn internal(e: impl std::fmt::Display) -> TranslateError {
    TranslateError::temporary(e.to_string())
}

fn from_api(e: ApiError) -> TranslateError {
    let message = e.1 .0["error"]
        .as_str()
        .unwrap_or("save failed")
        .to_string();
    // プラグインの拒否（422）・重複する slug（409）などは、繰り返しても変わらない
    if e.0.is_server_error() {
        TranslateError::temporary(message)
    } else {
        TranslateError::permanent(message)
    }
}

/// カスタムブロックのうち、訳すと宣言した入力
async fn custom_block_inputs(state: &AppState) -> segments::CustomBlockInputs {
    let supervisor = state.supervisor.read().await;
    supervisor
        .block_definitions()
        .into_iter()
        .filter_map(|(plugin, block)| {
            let inputs: Vec<String> = block
                .fields
                .iter()
                .filter(|f| f.translatable)
                .map(|f| f.name.clone())
                .collect();
            (!inputs.is_empty()).then(|| (format!("{}/{}", plugin, block.name), inputs))
        })
        .collect()
}

fn translatable_of(schema: &SchemaDefinition, record: &ContentRecord) -> Translatable {
    Translatable {
        title: record.title.clone(),
        fields: schema
            .fields
            .iter()
            .filter(|f| f.translatable)
            .filter_map(|f| {
                record
                    .custom_fields
                    .get(&f.name)
                    .map(|v| (f.name.clone(), v.clone()))
            })
            .collect(),
        blocks: serde_json::from_str(&record.blocks_json).unwrap_or_default(),
    }
}

/// 文字列を `translate` フックにまとめて渡す
async fn translate_segments(
    state: &AppState,
    source_locale: &str,
    target_locale: &str,
    pending: &[Segment],
) -> Result<HashMap<String, String>, TranslateError> {
    let translator = state
        .translator
        .as_ref()
        .ok_or_else(|| TranslateError::permanent("automatic translation is not configured"))?;
    let mut out = HashMap::new();
    let mut batch: Vec<Segment> = Vec::new();
    let mut chars = 0;
    let flush = |batch: Vec<Segment>| {
        let request = TranslateRequest {
            source_locale: source_locale.to_string(),
            target_locale: target_locale.to_string(),
            segments: batch,
        };
        async move { translator.translate(request).await }
    };
    for segment in pending {
        if !batch.is_empty()
            && (batch.len() >= BATCH_SEGMENTS || chars + segment.text.len() > BATCH_CHARS)
        {
            for t in flush(std::mem::take(&mut batch)).await?.segments {
                out.insert(t.id, t.text);
            }
            chars = 0;
        }
        chars += segment.text.len();
        batch.push(segment.clone());
    }
    if !batch.is_empty() {
        for t in flush(batch).await?.segments {
            out.insert(t.id, t.text);
        }
    }
    Ok(out)
}

/// 1 つの仕事: 原文を訳して、翻訳版を作る・更新する。結果の説明を返す
async fn translate_job(state: &AppState, job: &TranslationJob) -> Result<String, TranslateError> {
    let schema = state
        .schemas
        .read()
        .await
        .get(&job.content_type)
        .cloned()
        .ok_or_else(|| TranslateError::permanent("the content type no longer exists"))?;
    let source = state
        .db
        .get_content(&schema, &job.content_id)
        .await
        .map_err(internal)?
        .filter(|s| !s.is_translation());
    // 原文が消えた仕事は、もう要らない
    let Some(source) = source else {
        return Ok("the source no longer exists".to_string());
    };
    let config = &state.config.i18n;
    if !config.locales.contains(&job.locale) || job.locale == config.default_locale {
        return Err(TranslateError::permanent(format!(
            "'{}' is not a language to translate into",
            job.locale
        )));
    }
    let existing = state
        .db
        .list_contents_page(
            &schema,
            &ContentListQuery {
                locale: LocaleFilter::Only(job.locale.clone()),
                source_id: Some(source.id.clone()),
                limit: Some(1),
                ..Default::default()
            },
        )
        .await
        .map_err(internal)?
        .records
        .into_iter()
        .next();

    let custom = custom_block_inputs(state).await;
    let source_content = translatable_of(&schema, &source);
    let source_segments = segments::extract(&source_content, &schema, &custom);

    // 今の翻訳版の文字列と、前に訳したときの記録
    let existing_content = existing.as_ref().map(|t| translatable_of(&schema, t));
    let mut existing_text: HashMap<String, String> = existing_content
        .as_ref()
        .map(|c| {
            segments::extract(c, &schema, &custom)
                .into_iter()
                .map(|s| (s.id, s.text))
                .collect()
        })
        .unwrap_or_default();
    let recorded = match &existing {
        Some(t) => segments::parse_state(
            state
                .db
                .get_translation_state(&t.id)
                .await
                .map_err(internal)?
                .as_deref(),
        ),
        None => None,
    };
    let latest_revision = state
        .db
        .list_content_versions(&source.content_type, &source.id)
        .await
        .map_err(internal)?
        .iter()
        .map(|v| v.revision)
        .max()
        .unwrap_or(0);
    let up_to_date = existing
        .as_ref()
        .is_some_and(|t| t.source_revision == Some(latest_revision));

    // 本文の構造が変わっていて文字列の `id` が対応しない: 手で直した所があるなら、そのままにする
    let structure_changed = existing_content
        .as_ref()
        .is_some_and(|c| segments::shape(&c.blocks) != segments::shape(&source_content.blocks));
    let recorded_ref = recorded.as_ref();
    let hand_edited = |id: &str, current: &str, source_text: Option<&str>| -> bool {
        match recorded_ref.and_then(|r| r.get(id)) {
            Some(entry) => segments::hash_text(current) != entry.m,
            // 記録が無い: 原文のままの写しなら、手は入っていない
            None => source_text.is_some_and(|s| s != current) || source_text.is_none(),
        }
    };
    let source_text: HashMap<&str, &str> = source_segments
        .iter()
        .map(|s| (s.id.as_str(), s.text.as_str()))
        .collect();
    let any_hand_edit = existing_text
        .iter()
        .any(|(id, text)| hand_edited(id, text, source_text.get(id.as_str()).copied()));
    if structure_changed && any_hand_edit {
        return Ok(
            "kept the translation as it is: the body structure changed and it has hand edits"
                .to_string(),
        );
    }
    if structure_changed {
        // 手が入っていないので、原文の構造で全部訳し直す
        existing_text.clear();
    }

    // 訳す文字列を決める
    let mut to_translate: Vec<Segment> = Vec::new();
    let mut protected_changed = false;
    for seg in &source_segments {
        let Some(current) = existing_text.get(&seg.id) else {
            to_translate.push(seg.clone());
            continue;
        };
        match recorded_ref.and_then(|r| r.get(&seg.id)) {
            Some(entry) if entry.s == segments::hash_text(&seg.text) => {}
            Some(entry) if segments::hash_text(current) == entry.m => {
                to_translate.push(seg.clone())
            }
            Some(_) => protected_changed = true,
            None if current == &seg.text => to_translate.push(seg.clone()),
            None if up_to_date => {}
            None => protected_changed = true,
        }
    }
    let (source_locale, target_locale) = (&config.default_locale, &job.locale);
    let translated = translate_segments(state, source_locale, target_locale, &to_translate).await?;

    // 訳の検査（通らなくても保存するが、公開はしない）
    let mut failures = Vec::new();
    for seg in &to_translate {
        if let Some(text) = translated.get(&seg.id) {
            if let Some(reason) = segments::check_translation(seg, text) {
                failures.push(reason);
            }
        }
    }

    // 翻訳版の中身を作る: 今の翻訳版（構造が同じなら）か原文を土台に、訳した文字列を入れる
    let mut content = match (&existing_content, structure_changed) {
        (Some(c), false) => c.clone(),
        _ => source_content.clone(),
    };
    segments::apply(&mut content, &schema, &custom, &translated);

    let author = existing
        .as_ref()
        .and_then(|t| t.author_id.clone())
        .or_else(|| source.author_id.clone())
        .unwrap_or_default();
    let audit = AuditContext::default();
    let id = existing
        .as_ref()
        .map(|t| t.id.clone())
        .unwrap_or_else(|| Uuid::new_v4().to_string());
    let action = if existing.is_some() {
        AuditAction::ContentUpdate
    } else {
        AuditAction::ContentCreate
    };
    let saved = run_save_pipeline(
        state,
        &audit,
        action,
        &schema,
        &id,
        &author,
        CreateContentRequest {
            title: content.title.clone(),
            slug: existing
                .as_ref()
                .map(|t| t.slug.clone())
                .unwrap_or_else(|| source.slug.clone()),
            status: None,
            blocks: content.blocks.clone(),
            author_id: Some(author.clone()),
            published_at: None,
            unpublish_at: None,
            publish: false,
            review_note: None,
            fields: content.fields.clone(),
        },
    )
    .await
    .map_err(from_api)?;

    // 公開してよいか（6.4）: 原文が公開済み・手で直した所が無い・検査を通った
    let auto_publish = config.translation.publish == TranslationPublish::Auto
        && source.status == STATUS_PUBLISHED
        && !any_hand_edit
        && !protected_changed
        && failures.is_empty();
    let now = jiff::Timestamp::now().to_rfc3339_auto();
    let previous_status = existing.as_ref().map(|t| t.status.clone());
    let status = if auto_publish {
        STATUS_PUBLISHED.to_string()
    } else {
        match previous_status.as_deref() {
            // 公開中の翻訳版は、公開版を残したまま、新しい訳を承認待ちの作業版にする
            Some(STATUS_PUBLISHED) => crate::review::STATUS_PENDING.to_string(),
            Some(other) => other.to_string(),
            None => "draft".to_string(),
        }
    };
    if existing.is_none() {
        ensure_slug_free(
            state,
            &schema,
            &job.content_type,
            &saved.slug,
            None,
            &job.locale,
        )
        .await
        .map_err(from_api)?;
    }
    let record = ContentRecord {
        id: id.clone(),
        content_type: job.content_type.clone(),
        title: saved.title,
        slug: existing
            .as_ref()
            .map(|t| t.slug.clone())
            .unwrap_or(saved.slug),
        status: status.clone(),
        blocks_json: serde_json::to_string(&saved.blocks).unwrap_or_else(|_| "[]".to_string()),
        author_id: Some(author.clone()).filter(|a| !a.is_empty()),
        published_at: if status == STATUS_PUBLISHED {
            existing
                .as_ref()
                .and_then(|t| t.published_at.clone())
                .or_else(|| Some(now.clone()))
        } else {
            existing.as_ref().and_then(|t| t.published_at.clone())
        },
        unpublish_at: existing.as_ref().and_then(|t| t.unpublish_at.clone()),
        created_at: existing
            .as_ref()
            .map(|t| t.created_at.clone())
            .unwrap_or_else(|| now.clone()),
        updated_at: now,
        custom_fields: saved.custom_fields,
        locale: job.locale.clone(),
        source_id: Some(source.id.clone()),
        source_revision: existing.as_ref().and_then(|t| t.source_revision),
    };
    let mut record = translations::sync_translation_with_source(state, &schema, record)
        .await
        .map_err(from_api)?;
    // 手で直した文字列の原文が変わっている: 確認が済むまで「原文が新しい」ままにする
    if protected_changed {
        record.source_revision = existing.as_ref().and_then(|t| t.source_revision);
    }

    let mut versions = Vec::new();
    if existing.is_some() {
        let current = state
            .db
            .list_content_versions(&record.content_type, &record.id)
            .await
            .map_err(internal)?;
        if current.is_empty() {
            if let Some(t) = &existing {
                versions.push(
                    content_version_snapshot(t, None, Some("Initial version".into()))
                        .map_err(from_api)?,
                );
            }
        }
    }
    versions.push(
        content_version_snapshot(&record, None, Some("Machine translation".to_string()))
            .map_err(from_api)?,
    );
    let publication = match (record.status.as_str(), previous_status.as_deref()) {
        (STATUS_PUBLISHED, _) => ContentPublicationChange::PublishVersion(versions.len() - 1),
        (crate::review::STATUS_PENDING, Some(STATUS_PUBLISHED)) => ContentPublicationChange::Keep,
        (crate::review::STATUS_PENDING, _) => ContentPublicationChange::Keep,
        ("draft" | "archived", Some(_)) => ContentPublicationChange::Unpublish,
        _ => ContentPublicationChange::Keep,
    };
    let result = if existing.is_some() {
        match state
            .db
            .update_content_with_versions(&schema, &record, &versions, publication)
            .await
        {
            Ok(true) => Ok(()),
            Ok(false) => {
                return Err(TranslateError::temporary(
                    "the translation was deleted while it was being saved",
                ))
            }
            Err(e) => Err(e),
        }
    } else {
        state
            .db
            .insert_content_with_versions(&schema, &record, &versions, publication)
            .await
    };
    record_store_result(state, &audit, action, &record, result)
        .await
        .map_err(from_api)?;

    // 次の回のために、文字列ごとの指紋を残す
    let mut new_state = recorded.unwrap_or_default();
    if structure_changed || existing.is_none() {
        new_state.clear();
    }
    for seg in &to_translate {
        if let Some(text) = translated.get(&seg.id) {
            new_state.insert(
                seg.id.clone(),
                SegmentState {
                    s: segments::hash_text(&seg.text),
                    m: segments::hash_text(text),
                },
            );
        }
    }
    new_state.retain(|id, _| source_text.contains_key(id.as_str()));
    state
        .db
        .put_translation_state(
            &record.id,
            &serde_json::to_string(&new_state).unwrap_or_else(|_| "{}".to_string()),
            &now_micros(),
        )
        .await
        .map_err(internal)?;

    if record.status == STATUS_PUBLISHED || previous_status.as_deref() == Some(STATUS_PUBLISHED) {
        crate::cdn::purge_content(state, &record.content_type, &record.id, &record.slug, None)
            .await;
        #[cfg(feature = "search")]
        crate::search::announce_change(state, &record.content_type, &record.id).await;
    }
    Ok(json!({
        "status": record.status,
        "translated": to_translate.len(),
        "protected": protected_changed,
        "check_failures": failures,
    })
    .to_string())
}
