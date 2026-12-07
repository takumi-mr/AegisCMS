use axum::{
    extract::{Multipart, Path, State},
    http::StatusCode,
    response::IntoResponse,
    Json,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::path::Path as FilePath;
use std::sync::Arc;

use crate::audit::AuditContext;
use crate::auth::authorize::RequireRole;
use crate::auth::{AdminSession, ViewerSession};
use crate::state::AppState;
use crate::store::InstallError;
use aegis_cache::CacheTags;
use aegis_core::{guess_content_type, AuditAction, AuditOutcome};
use aegis_theme::ThemeInfo;

#[derive(Debug, Deserialize, Serialize)]
pub struct SwitchThemePayload {
    pub theme_id: String,
}

/// `GET /api/v1/themes` — インストールされているテーマ一覧を取得
pub async fn list_themes(
    State(state): State<Arc<AppState>>,
    RequireRole(_session): ViewerSession,
) -> Json<Vec<ThemeInfo>> {
    let themes = state.theme.list_installed_themes();
    Json(themes)
}

/// `GET /api/v1/themes/active` — 現在アクティブなテーマ情報を取得
pub async fn get_active_theme(
    State(state): State<Arc<AppState>>,
    RequireRole(_session): ViewerSession,
) -> Result<Json<ThemeInfo>, (StatusCode, String)> {
    let active_id = state.theme.active_theme();
    match state.theme.get_theme_info(&active_id) {
        Some(info) => Ok(Json(info)),
        None => Err((
            StatusCode::NOT_FOUND,
            format!("Active theme '{}' not found in registry", active_id),
        )),
    }
}

/// `PUT /api/v1/themes/active` — アクティブなテーマを動的に切り替える（admin 権限必須）
pub async fn switch_active_theme(
    State(state): State<Arc<AppState>>,
    RequireRole(session): AdminSession,
    audit_ctx: AuditContext,
    Json(payload): Json<SwitchThemePayload>,
) -> Result<Json<ThemeInfo>, (StatusCode, String)> {
    let old_theme = state.theme.active_theme();
    let new_theme = payload.theme_id.trim();

    if new_theme.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "Theme ID cannot be empty".to_string(),
        ));
    }

    // テーマ切り替えの適用。保存できなければ元に戻す（再起動やほかのサーバーと食い違わせない）
    {
        let _guard = state.theme_switch_lock.lock().await;
        let previous = state.theme.active_theme();
        if let Err(e) = state.theme.set_active_theme(new_theme) {
            return Err((
                StatusCode::BAD_REQUEST,
                format!("Failed to activate theme: {}", e),
            ));
        }
        if let Err(e) = state
            .db
            .set_setting(crate::active_theme::SETTING, new_theme)
            .await
        {
            tracing::error!("Could not save the active theme: {e}");
            if let Err(e) = state.theme.set_active_theme(&previous) {
                tracing::error!("Could not restore the theme '{previous}': {e}");
            }
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                "Could not save the active theme".to_string(),
            ));
        }
    }
    crate::cluster::announce(&state, crate::cluster::TOPIC_THEME, "").await;

    let event = audit_ctx
        .event(AuditAction::ThemeSwitch, AuditOutcome::Success)
        .with_actor(Some(aegis_core::AuditActor {
            user_id: session.user_id,
            role: session.role,
        }))
        .with_details(json!({
            "from_theme": old_theme,
            "to_theme": new_theme,
        }));
    state.audit.record(event).await;

    // テーマ切り替えにより公開ページ全体・テーマアセットが変わるためCDNキャッシュをパージ
    crate::cdn::purge_site_global(&state).await;

    // 更新後のテーマ情報を取得して返却
    match state.theme.get_theme_info(new_theme) {
        Some(info) => Ok(Json(info)),
        None => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Theme '{}' activated but failed to fetch info", new_theme),
        )),
    }
}

/// `POST /api/v1/themes/install` — テーマ ZIP パッケージを検証・展開・インストールする（admin 権限必須）
pub async fn install_theme(
    State(state): State<Arc<AppState>>,
    RequireRole(session): AdminSession,
    audit_ctx: AuditContext,
    mut multipart: Multipart,
) -> Result<Json<ThemeInfo>, (StatusCode, String)> {
    let mut zip_bytes: Option<Vec<u8>> = None;
    while let Ok(Some(field)) = multipart.next_field().await {
        if field.name() == Some("file") || field.name() == Some("package") {
            let bytes = field.bytes().await.map_err(|e| {
                (
                    StatusCode::BAD_REQUEST,
                    format!("Failed to read upload: {}", e),
                )
            })?;
            zip_bytes = Some(bytes.to_vec());
            break;
        }
    }

    let bytes = zip_bytes.ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            "No 'file' field found in multipart request".to_string(),
        )
    })?;

    let actor = aegis_core::AuditActor {
        user_id: session.user_id,
        role: session.role,
    };
    install_theme_package(&state, actor, &audit_ctx, &bytes, None)
        .await
        .map(Json)
        .map_err(|e| match e {
            InstallError::Invalid(m) => (
                StatusCode::BAD_REQUEST,
                format!("Theme package validation failed: {}", m),
            ),
            InstallError::Internal(m) => (StatusCode::INTERNAL_SERVER_ERROR, m),
        })
}

/// テーマの ZIP を検証して `themes_dir/<id>/` に置く（アップロードとストアで共通）。
/// `from_store` があれば、カタログのエントリと中身が一致することも確かめる。有効化はしない
pub(crate) async fn install_theme_package(
    state: &AppState,
    actor: aegis_core::AuditActor,
    audit_ctx: &AuditContext,
    bytes: &[u8],
    from_store: Option<&crate::store::StoreSource<'_>>,
) -> Result<ThemeInfo, InstallError> {
    let temp_root = std::env::temp_dir().join(format!(
        "aegis_theme_inst_{}_{}",
        std::process::id(),
        uuid::Uuid::new_v4()
    ));
    let _ = std::fs::remove_dir_all(&temp_root);
    std::fs::create_dir_all(&temp_root)
        .map_err(|e| InstallError::Internal(format!("Failed to create temp dir: {}", e)))?;

    let res = (|| -> aegis_core::Result<(aegis_theme::ThemeManifest, std::path::PathBuf)> {
        aegis_core::extract_zip_safely(bytes, &temp_root, None)?;
        let pkg_root = find_theme_package_root(&temp_root)?;

        let trusted_keys = if state.config.theme.trusted_public_keys.is_empty() {
            None
        } else {
            Some(state.config.theme.trusted_public_keys.as_slice())
        };

        let manifest = state.theme.validate_theme_package_with_policy(
            &pkg_root,
            trusted_keys,
            state.config.theme.require_signatures,
        )?;
        if let Some(source) = from_store {
            source.check_package(&pkg_root)?;
        }

        Ok((manifest, pkg_root))
    })();

    let (manifest, pkg_root) = match res {
        Ok(val) => val,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&temp_root);
            return Err(InstallError::Invalid(e.to_string()));
        }
    };

    let themes_dir = state.theme.themes_dir();
    let target_dir = themes_dir.join(&manifest.id);

    // 一時ディレクトリにコピーしてから名前の付け替えで入れ替える（失敗しても元のテーマは残る）。
    // 複数台なら、先にほかのサーバー向けに保存する
    let lock = state.package_lock.lock().await;
    let placed = async {
        let sha256 =
            crate::package_sync::record(state, crate::package_sync::THEME, &manifest.id, bytes)
                .await?;
        super::package_dir::replace_package_dir(&pkg_root, &target_dir)
            .map_err(InstallError::Internal)?;
        if let Some(sha256) = &sha256 {
            crate::package_sync::mark(themes_dir, &manifest.id, sha256);
        }
        Ok::<_, InstallError>(sha256.is_some())
    }
    .await;
    drop(lock);
    let _ = std::fs::remove_dir_all(&temp_root);
    if placed? {
        crate::cluster::announce(state, crate::cluster::TOPIC_PACKAGES, "").await;
    }

    // 動いているテーマを入れ直した（更新した・設定の active が入れる前から指していた）ときは、読み直す。
    // 読み直さないと、コンパイル済みのテンプレート・CSP・文言が古いまま（無かったテーマは組み込みのまま）
    if manifest.id == state.theme.active_theme() {
        if let Err(e) = state.theme.set_active_theme(&manifest.id) {
            tracing::warn!(
                "Installed the active theme '{}' but could not reload it: {}",
                manifest.id,
                e
            );
        }
        crate::cdn::purge_site_global(state).await;
    }

    let mut details = json!({
        "theme_id": manifest.id,
        "version": manifest.version,
        "name": manifest.name,
    });
    if let Some(source) = from_store {
        details["source"] = source.audit_details();
    }
    state
        .audit
        .record(
            audit_ctx
                .event(AuditAction::ThemeInstall, AuditOutcome::Success)
                .with_actor(Some(actor))
                .with_details(details),
        )
        .await;

    Ok(state
        .theme
        .get_theme_info(&manifest.id)
        .unwrap_or(ThemeInfo {
            is_active: state.theme.active_theme() == manifest.id,
            has_templates: target_dir.join("templates").exists(),
            has_assets: target_dir.join("assets").exists(),
            preview_url: None,
            manifest,
        }))
}

pub(crate) fn find_theme_package_root(
    dir: &std::path::Path,
) -> aegis_core::Result<std::path::PathBuf> {
    if dir.join("theme.json").is_file() {
        return Ok(dir.to_path_buf());
    }
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() && path.join("theme.json").is_file() {
                return Ok(path);
            }
        }
    }
    Err(aegis_core::AegisError::Validation(
        "Missing 'theme.json' in archive".to_string(),
    ))
}

/// `GET /themes/{theme_id}/preview` — テーマのプレビュー画像を配信
pub async fn get_theme_preview(
    State(state): State<Arc<AppState>>,
    Path(theme_id): Path<String>,
) -> impl IntoResponse {
    let preview_file = state.theme.theme_preview_file(&theme_id);
    match preview_file {
        Some(path) if path.is_file() => match std::fs::read(&path) {
            Ok(bytes) => {
                let mime =
                    guess_content_type(path.file_name().and_then(|s| s.to_str()).unwrap_or(""));
                ([(axum::http::header::CONTENT_TYPE, mime)], bytes).into_response()
            }
            Err(_) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to read preview image",
            )
                .into_response(),
        },
        _ => (StatusCode::NOT_FOUND, "Theme preview not found").into_response(),
    }
}

/// `GET /theme/assets/{*path}` — 現在アクティブなテーマのアセットを動的に解決して配信
pub async fn get_active_theme_asset(
    State(state): State<Arc<AppState>>,
    Path(path): Path<String>,
) -> impl IntoResponse {
    let assets_dir = state.theme.active_assets_dir();
    match assets_dir {
        Some(dir) => {
            let resp = serve_file_safely(&dir, &path);
            let mut tags = CacheTags::new();
            tags.add_url(&format!("/theme/assets/{}", path));
            tags.add_tag("site-global");
            tags.add_dependency("theme", &state.theme.active_theme());
            crate::cdn::apply_cache_tags(&state, resp, &tags)
        }
        None => (StatusCode::NOT_FOUND, "No assets found for active theme").into_response(),
    }
}

/// `GET /themes/{theme_id}/assets/{*path}` — 指定したテーマのアセットを配信
pub async fn get_specific_theme_asset(
    State(state): State<Arc<AppState>>,
    Path((theme_id, path)): Path<(String, String)>,
) -> impl IntoResponse {
    let assets_dir = state.theme.theme_assets_dir(&theme_id);
    match assets_dir {
        Some(dir) => serve_file_safely(&dir, &path),
        None => (
            StatusCode::NOT_FOUND,
            format!("Assets not found for theme '{}'", theme_id),
        )
            .into_response(),
    }
}

fn serve_file_safely(base_dir: &FilePath, rel_path: &str) -> axum::response::Response {
    let clean_path = FilePath::new(rel_path);
    // パストラバーサル脆弱性の防止
    for comp in clean_path.components() {
        if matches!(
            comp,
            std::path::Component::ParentDir
                | std::path::Component::Prefix(_)
                | std::path::Component::RootDir
        ) {
            return (StatusCode::BAD_REQUEST, "Invalid file path").into_response();
        }
    }

    let target = base_dir.join(clean_path);
    if !target.is_file() {
        return (StatusCode::NOT_FOUND, "Asset not found").into_response();
    }

    match std::fs::read(&target) {
        Ok(bytes) => {
            let mime =
                guess_content_type(target.file_name().and_then(|s| s.to_str()).unwrap_or(""));
            ([(axum::http::header::CONTENT_TYPE, mime)], bytes).into_response()
        }
        Err(_) => (StatusCode::INTERNAL_SERVER_ERROR, "Failed to read asset").into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::test_state;
    use aegis_auth::SessionData;
    use aegis_runtime::PluginSupervisor;

    fn viewer() -> ViewerSession {
        RequireRole(SessionData {
            id: "ses_viewer".to_string(),
            user_id: "viewer1".to_string(),
            role: "viewer".to_string(),
            created_at: String::new(),
            expires_at: String::new(),
            metadata: Default::default(),
        })
    }

    fn admin() -> AdminSession {
        RequireRole(SessionData {
            id: "ses_admin".to_string(),
            user_id: "admin1".to_string(),
            role: "admin".to_string(),
            created_at: String::new(),
            expires_at: String::new(),
            metadata: Default::default(),
        })
    }

    #[tokio::test]
    async fn test_theme_list_and_active_theme() {
        let state = test_state(PluginSupervisor::new()).await;

        // 1. テーマ一覧取得
        let Json(themes) = list_themes(State(state.clone()), viewer()).await;
        assert!(!themes.is_empty());
        assert!(themes.iter().any(|t| t.manifest.id == "default"));
    }

    #[tokio::test]
    async fn test_theme_lifecycle_handlers() {
        let state = test_state(PluginSupervisor::new()).await;

        // 1. アクティブテーマ取得
        let Json(active) = get_active_theme(State(state.clone()), viewer())
            .await
            .expect("active theme should be found");
        assert_eq!(active.manifest.id, "default");
        assert!(active.is_active);

        // 2. Admin によるテーマ切り替え
        let Json(updated) = switch_active_theme(
            State(state.clone()),
            admin(),
            AuditContext::default(),
            Json(SwitchThemePayload {
                theme_id: "default".to_string(),
            }),
        )
        .await
        .expect("Switching to default should succeed");

        assert_eq!(updated.manifest.id, "default");

        // 3. 存在しないテーマへの切り替えは 400 Bad Request
        let err = switch_active_theme(
            State(state.clone()),
            admin(),
            AuditContext::default(),
            Json(SwitchThemePayload {
                theme_id: "non-existent-theme-xyz".to_string(),
            }),
        )
        .await;

        assert!(err.is_err());
        let (status, _) = err.unwrap_err();
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn test_switched_theme_is_saved_and_applied_by_other_servers() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("ink").join("templates")).unwrap();
        let engine = || Arc::new(aegis_theme::ThemeEngine::new(dir.path(), "default"));
        let mut state = crate::test_support::test_app_state(
            Default::default(),
            PluginSupervisor::new(),
            Vec::new(),
        )
        .await;
        state.theme = engine();
        let state = Arc::new(state);

        switch_active_theme(
            State(state.clone()),
            admin(),
            AuditContext::default(),
            Json(SwitchThemePayload {
                theme_id: "ink".to_string(),
            }),
        )
        .await
        .unwrap();

        // After a restart the saved theme wins over [theme].active
        let resolved = crate::active_theme::resolve(state.db.as_ref(), "default")
            .await
            .unwrap();
        assert_eq!(resolved, "ink");

        // Another server (still on the old theme) catches up from the database
        let mut other = (*state).clone();
        other.theme = engine();
        crate::cluster::handle(
            &other,
            aegis_cache::BusMessage::Event {
                topic: crate::cluster::TOPIC_THEME.to_string(),
                payload: String::new(),
            },
        )
        .await;
        assert_eq!(other.theme.active_theme(), "ink");
    }
}
