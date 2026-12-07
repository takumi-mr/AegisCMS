//! テーマのアセットとプレビュー画像の配信（ルーター経由）

use std::sync::Arc;

use aegis_runtime::PluginSupervisor;
use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use tower::ServiceExt;

use crate::app::router;
use crate::config::AegisConfig;
use crate::test_support::test_app_state;

/// テーマ `ink`（アセットとプレビュー画像あり）と、その外に置いたファイルを持つサイト
async fn site() -> (axum::Router, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let theme = dir.path().join("ink");
    std::fs::create_dir_all(theme.join("assets/css")).unwrap();
    std::fs::create_dir_all(theme.join("templates")).unwrap();
    std::fs::write(theme.join("assets/css/site.css"), "body{}").unwrap();
    std::fs::write(theme.join("preview.svg"), "<svg/>").unwrap();
    std::fs::write(
        theme.join("theme.json"),
        r#"{"id":"ink","name":"Ink","version":"1.0.0"}"#,
    )
    .unwrap();
    std::fs::write(theme.join("secret.txt"), "secret").unwrap();

    let config = AegisConfig::default();
    let mut state = test_app_state(config.clone(), PluginSupervisor::new(), Vec::new()).await;
    state.theme = Arc::new(aegis_theme::ThemeEngine::new(dir.path(), "ink"));
    (router(&config, Arc::new(state)), dir)
}

async fn get(app: &axum::Router, path: &str) -> (StatusCode, String, String) {
    let response = app
        .clone()
        .oneshot(Request::get(path).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    (
        status,
        content_type,
        String::from_utf8_lossy(&bytes).into_owned(),
    )
}

#[tokio::test]
async fn assets_are_served_from_the_active_and_the_named_theme() {
    let (app, _dir) = site().await;
    for path in [
        "/theme/assets/css/site.css",
        "/themes/ink/assets/css/site.css",
    ] {
        let (status, content_type, body) = get(&app, path).await;
        assert_eq!(status, StatusCode::OK, "{path}");
        assert!(content_type.starts_with("text/css"), "{content_type}");
        assert_eq!(body, "body{}");
    }
    let (status, content_type, body) = get(&app, "/themes/ink/preview").await;
    assert_eq!(status, StatusCode::OK);
    assert!(content_type.starts_with("image/svg"), "{content_type}");
    assert_eq!(body, "<svg/>");
}

#[tokio::test]
async fn files_outside_the_assets_directory_are_not_served() {
    let (app, _dir) = site().await;
    for path in [
        "/theme/assets/..%2Fsecret.txt",
        "/theme/assets/css/..%2F..%2Fsecret.txt",
        "/themes/ink/assets/..%2Fsecret.txt",
        "/themes/ink/assets/%2E%2E%2Fsecret.txt",
        "/themes/..%2Fink/assets/css/site.css",
    ] {
        let (status, _, body) = get(&app, path).await;
        assert!(
            matches!(status, StatusCode::BAD_REQUEST | StatusCode::NOT_FOUND),
            "{path}: {status}"
        );
        assert!(!body.contains("secret"), "{path}");
    }
}

#[tokio::test]
async fn missing_assets_and_themes_are_not_found() {
    let (app, _dir) = site().await;
    for path in [
        "/theme/assets/missing.css",
        "/themes/ink/assets/css",
        "/themes/none/assets/css/site.css",
        "/themes/none/preview",
    ] {
        let (status, _, _) = get(&app, path).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
    }
}
