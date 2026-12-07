//! 再設定・招待を使わない設定のとき、どの入口も何もしない

use std::sync::Arc;

use aegis_runtime::PluginSupervisor;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::json;
use tower::ServiceExt;

#[tokio::test]
async fn reset_and_invitation_endpoints_are_not_found_when_disabled() {
    let config = crate::config::AegisConfig::default();
    let state = Arc::new(
        crate::test_support::test_app_state(config.clone(), PluginSupervisor::new(), Vec::new())
            .await,
    );
    let admin = state
        .sessions
        .create_session("admin", "admin", Default::default(), None)
        .await
        .unwrap()
        .id;
    let app = crate::app::router(&config, state);

    let password = "a-long-enough-password";
    for (method, path, body) in [
        (
            "POST",
            "/api/v1/auth/password-reset",
            json!({ "email": "a@example.com" }),
        ),
        (
            "POST",
            "/api/v1/auth/password-reset/confirm",
            json!({ "token": "t", "password": password }),
        ),
        (
            "POST",
            "/api/v1/auth/invitations",
            json!({ "email": "a@example.com", "role": "editor" }),
        ),
        ("GET", "/api/v1/auth/invitations/info?token=t", json!(null)),
        (
            "POST",
            "/api/v1/auth/invitations/accept",
            json!({ "token": "t", "username": "someone", "password": password }),
        ),
    ] {
        let request = Request::builder()
            .method(method)
            .uri(path)
            .header("authorization", format!("Bearer {admin}"))
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{method} {path}");
    }
}
