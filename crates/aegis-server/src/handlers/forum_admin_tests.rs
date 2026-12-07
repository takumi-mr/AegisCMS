//! 掲示板の管理 API（カテゴリー、固定・ロック、削除、通報）の権限と動き

use std::sync::Arc;

use aegis_forum::ForumService;
use aegis_runtime::PluginSupervisor;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::{json, Value};
use tower::ServiceExt;

use crate::app;
use crate::config::AegisConfig;
use crate::state::AppState;

struct Forum {
    app: axum::Router,
    state: Arc<AppState>,
}

async fn forum() -> Forum {
    let mut config = AegisConfig::default();
    config.forum.enabled = true;
    config.forum.rate_limit_secs = 0;
    let state =
        crate::test_support::test_app_state(config.clone(), PluginSupervisor::new(), Vec::new())
            .await;
    let service =
        ForumService::new(config.forum.clone(), state.forum_deps(state.db.clone())).unwrap();
    let state = Arc::new(state.with_forum(service));
    Forum {
        app: app::router(&config, state.clone()),
        state,
    }
}

impl Forum {
    async fn session(&self, role: &str) -> String {
        self.state
            .sessions
            .create_session(role, role, Default::default(), None)
            .await
            .unwrap()
            .id
    }

    async fn call(
        &self,
        token: Option<&str>,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let mut request = Request::builder().method(method).uri(path);
        if let Some(token) = token {
            request = request.header("authorization", format!("Bearer {token}"));
        }
        let body = match body {
            Some(body) => {
                request = request.header("content-type", "application/json");
                Body::from(body.to_string())
            }
            None => Body::empty(),
        };
        let response = self
            .app
            .clone()
            .oneshot(request.body(body).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    /// カテゴリー `news` と、その中のスレッドを 1 つ作る。返すのは (カテゴリー, スレッド) の ID
    async fn seed(&self, admin: &str) -> (String, String) {
        let (status, body) = self
            .call(
                Some(admin),
                "POST",
                "/api/v1/forum/categories",
                Some(json!({ "slug": "news", "name": "News", "description": "", "position": 1 })),
            )
            .await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        let category = body["category"]["id"].as_str().unwrap().to_string();
        let (status, body) = self
            .call(
                Some(admin),
                "POST",
                "/api/v1/forum/threads",
                Some(json!({
                    "category_id": category,
                    "title": "Hello",
                    "body": "First post",
                    "author_name": "Taro"
                })),
            )
            .await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        let thread = body["thread"]["id"].as_str().unwrap().to_string();
        (category, thread)
    }
}

#[tokio::test]
async fn categories_and_threads_are_managed_only_with_the_right_role() {
    let forum = forum().await;
    let admin = forum.session("admin").await;
    let editor = forum.session("editor").await;
    let viewer = forum.session("viewer").await;
    let (category, thread) = forum.seed(&admin).await;

    let update = json!({ "slug": "news", "name": "N", "description": "", "position": 2 });
    let category_path = format!("/api/v1/forum/categories/{category}");
    let thread_path = format!("/api/v1/forum/threads/{thread}");

    // カテゴリーは管理者だけ
    for (method, body) in [("PUT", Some(update.clone())), ("DELETE", None)] {
        let (status, _) = forum.call(None, method, &category_path, body.clone()).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{method}");
        let (status, _) = forum
            .call(Some(&editor), method, &category_path, body)
            .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{method}");
    }
    // スレッドの管理は編集者から
    let (status, _) = forum
        .call(Some(&viewer), "DELETE", &thread_path, None)
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = forum
        .call(
            Some(&viewer),
            "POST",
            &format!("{thread_path}/pin"),
            Some(json!({ "pinned": true })),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, body) = forum
        .call(Some(&admin), "PUT", &category_path, Some(update))
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["category"]["name"], "N");
    let (_, body) = forum
        .call(None, "GET", "/api/v1/forum/categories/news", None)
        .await;
    assert_eq!(body["category"]["position"], 2);
}

#[tokio::test]
async fn a_thread_is_pinned_locked_and_deleted() {
    let forum = forum().await;
    let admin = forum.session("admin").await;
    let editor = forum.session("editor").await;
    let (_, thread) = forum.seed(&admin).await;
    let path = format!("/api/v1/forum/threads/{thread}");

    for (action, field) in [("pin", "pinned"), ("lock", "locked")] {
        let (status, body) = forum
            .call(
                Some(&editor),
                "POST",
                &format!("{path}/{action}"),
                Some(json!({ field: true })),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body[field], true);
    }

    // ロックしたスレッドには返信できない
    let (status, _) = forum
        .call(
            None,
            "POST",
            "/api/v1/forum/posts",
            Some(json!({ "thread_id": thread, "body": "Reply", "author_name": "Hanako" })),
        )
        .await;
    assert!(status.is_client_error(), "{status}");

    let (_, body) = forum
        .call(None, "GET", "/api/v1/forum/categories/news/threads", None)
        .await;
    assert_eq!(body["threads"].as_array().unwrap().len(), 1);

    let (status, _) = forum.call(Some(&editor), "DELETE", &path, None).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = forum.call(None, "GET", &path, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_report_is_listed_for_editors_and_resolved() {
    let forum = forum().await;
    let admin = forum.session("admin").await;
    let editor = forum.session("editor").await;
    let (_, thread) = forum.seed(&admin).await;

    let (status, body) = forum
        .call(
            None,
            "POST",
            "/api/v1/forum/reports",
            Some(json!({ "target_type": "thread", "target_id": thread, "reason": "spam" })),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let report = body["report"]["id"].as_str().unwrap().to_string();

    let (status, _) = forum.call(None, "GET", "/api/v1/forum/reports", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (_, body) = forum
        .call(
            Some(&editor),
            "GET",
            "/api/v1/forum/reports?status=all",
            None,
        )
        .await;
    assert_eq!(body["reports"][0]["id"], report.as_str());

    let (status, body) = forum
        .call(
            Some(&editor),
            "PATCH",
            &format!("/api/v1/forum/reports/{report}"),
            Some(json!({ "status": "resolved" })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["report"]["status"], "resolved");
}
