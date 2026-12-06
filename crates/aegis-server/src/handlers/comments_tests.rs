//! コメントの API と公開ページの結合テスト（実際のルーターを通す）

use std::sync::{Arc, Mutex};

use aegis_core::{NotificationEvent, Notifier};
use aegis_runtime::PluginSupervisor;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::{json, Value};
use tower::ServiceExt;

use super::*;
use crate::config::AegisConfig;
use aegis_db::ContentRecord;

#[derive(Default)]
struct RecordingNotifier {
    events: Mutex<Vec<NotificationEvent>>,
}

impl Notifier for RecordingNotifier {
    fn notify(&self, event: NotificationEvent) {
        self.events.lock().unwrap().push(event);
    }
}

impl RecordingNotifier {
    fn kinds(&self) -> Vec<String> {
        std::mem::take(&mut *self.events.lock().unwrap())
            .into_iter()
            .map(|e| e.kind)
            .collect()
    }
}

struct Site {
    state: Arc<AppState>,
    mails: Arc<RecordingNotifier>,
    editor: String,
    admin: String,
}

async fn site(configure: impl FnOnce(&mut AegisConfig)) -> Site {
    let mut config = AegisConfig::default();
    config.comments.enabled = true;
    config.audit.enabled = true;
    configure(&mut config);
    let captchas = config.resolve_captcha().unwrap();
    let state =
        crate::test_support::test_app_state(config, PluginSupervisor::new(), Vec::new()).await;
    let mails = Arc::new(RecordingNotifier::default());
    let state = state.with_notifier(mails.clone()).with_captcha(captchas);
    let comments =
        CommentService::new(state.config.comments.clone(), state.comment_deps()).unwrap();
    let state = Arc::new(state.with_comments(comments));

    let schema = state.schemas.read().await["article"].clone();
    for (id, slug, status) in [("a1", "hello", "published"), ("a2", "draft", "draft")] {
        state
            .db
            .insert_content(
                &schema,
                &ContentRecord {
                    id: id.to_string(),
                    content_type: "article".to_string(),
                    title: slug.to_uppercase(),
                    slug: slug.to_string(),
                    status: status.to_string(),
                    blocks_json: "[]".to_string(),
                    author_id: None,
                    published_at: Some("2026-10-01T00:00:00Z".to_string()),
                    unpublish_at: None,
                    created_at: "2026-10-01T00:00:00Z".to_string(),
                    updated_at: "2026-10-01T00:00:00Z".to_string(),
                    custom_fields: Default::default(),
                    locale: String::new(),
                    source_id: None,
                    source_revision: None,
                },
            )
            .await
            .unwrap();
    }
    let editor = state
        .sessions
        .create_session("editor1", "editor", Default::default(), None)
        .await
        .unwrap()
        .id;
    let admin = state
        .sessions
        .create_session("admin", "admin", Default::default(), None)
        .await
        .unwrap()
        .id;
    Site {
        state,
        mails,
        editor,
        admin,
    }
}

impl Site {
    async fn send(&self, request: Request<Body>) -> (StatusCode, String) {
        let response = crate::app::router(&self.state.config, self.state.clone())
            .oneshot(request)
            .await
            .unwrap();
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        (status, String::from_utf8_lossy(&bytes).to_string())
    }

    async fn call(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
        token: Option<&str>,
    ) -> (StatusCode, Value) {
        let mut request =
            Request::builder()
                .method(method)
                .uri(path)
                .extension(axum::extract::ConnectInfo(std::net::SocketAddr::from((
                    [203, 0, 113, 7],
                    40000,
                ))));
        if let Some(token) = token {
            request = request.header("authorization", format!("Bearer {}", token));
        }
        let request = match body {
            Some(body) => request
                .header("content-type", "application/json")
                .body(Body::from(body.to_string())),
            None => request.body(Body::empty()),
        }
        .unwrap();
        let (status, text) = self.send(request).await;
        (status, serde_json::from_str(&text).unwrap_or(Value::Null))
    }

    async fn page(&self, path: &str) -> (StatusCode, String) {
        self.send(Request::get(path).body(Body::empty()).unwrap())
            .await
    }

    async fn post_comment(&self, body: Value) -> (StatusCode, Value) {
        self.call(
            "POST",
            "/api/v1/contents/article/hello/comments",
            Some(body),
            None,
        )
        .await
    }
}

#[tokio::test]
async fn test_post_moderate_and_show_on_the_article_page() {
    let site = site(|_| {}).await;

    // The article page has an empty comment section with a form
    let (status, html) = site.page("/articles/hello").await;
    assert_eq!(status, StatusCode::OK);
    assert!(html.contains("id=\"comments\""), "{}", html);
    assert!(html.contains("No comments yet."));
    // minijinja escapes `/` in attributes (`&#x2f;`); the browser decodes it
    assert!(
        html.contains(
            "data-post-url=\"&#x2f;api&#x2f;v1&#x2f;contents&#x2f;article&#x2f;a1&#x2f;comments\""
        ),
        "{}",
        html
    );

    let (status, body) = site
        .post_comment(json!({
            "name": "Hanako", "email": "hanako@example.com", "body": "<b>Hi</b> there",
            "notify_replies": true
        }))
        .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{}", body);
    assert_eq!(body, json!({ "status": "pending" }));
    assert_eq!(site.mails.kinds(), ["comment.pending"]);

    // Waiting comments are not public
    let (_, public) = site
        .call("GET", "/api/v1/contents/article/hello/comments", None, None)
        .await;
    assert_eq!(public["count"], 0);

    // Moderation needs a session
    let (status, _) = site.call("GET", "/api/v1/comments", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, list) = site
        .call(
            "GET",
            "/api/v1/comments?status=pending",
            None,
            Some(&site.editor),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{}", list);
    assert_eq!(list["total"], 1);
    assert_eq!(list["counts"]["pending"], 1);
    let comment = &list["comments"][0];
    assert_eq!(comment["ip"], "203.0.113.7");
    assert_eq!(comment["content"]["title"], "HELLO");
    assert!(comment.get("notify_token").is_none());
    let id = comment["id"].as_str().unwrap().to_string();

    let (status, _) = site
        .call(
            "PATCH",
            &format!("/api/v1/comments/{}", id),
            Some(json!({ "status": "approved" })),
            Some(&site.editor),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    // Approving tells the reader who asked for emails
    assert_eq!(site.mails.kinds(), ["comment.approved"]);
    site.mails.events.lock().unwrap().clear();
    let (status, _) = site
        .call(
            "PATCH",
            "/api/v1/comments/missing",
            Some(json!({ "status": "approved" })),
            Some(&site.editor),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = site
        .call(
            "PATCH",
            &format!("/api/v1/comments/{}", id),
            Some(json!({ "status": "published" })),
            Some(&site.editor),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Now it is on the page, escaped
    let (_, html) = site.page("/articles/hello").await;
    assert!(html.contains("1 comment"), "{}", html);
    assert!(html.contains("&lt;b&gt;Hi&lt;/b&gt; there"), "{}", html);
    assert!(!html.contains("<b>Hi</b>"));
    assert!(!html.contains("hanako@example.com"));

    // An editor replies from Admin Studio; the reader asked to hear about replies
    let (status, reply) = site
        .call(
            "POST",
            &format!("/api/v1/comments/{}/replies", id),
            Some(json!({ "body": "Thanks!" })),
            Some(&site.editor),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{}", reply);
    assert_eq!(site.mails.kinds(), ["comment.replied"]);
    let (_, html) = site.page("/articles/hello").await;
    assert!(html.contains("2 comments"));
    assert!(html.contains("cms-comment-badge"));

    // The moderation is in the audit log
    let (_, logs) = site
        .call(
            "GET",
            "/api/v1/audit-logs?action=comment.moderate",
            None,
            Some(&site.admin),
        )
        .await;
    // (the attempt on the missing comment is recorded too, with `count: 0`)
    assert_eq!(logs["items"].as_array().map(Vec::len), Some(2), "{}", logs);
}

#[tokio::test]
async fn test_public_errors_and_spam_protection() {
    let site = site(|config| {
        config.comments.moderation.max_per_ip_per_hour = 2;
    })
    .await;

    // Drafts and types without comments are not found
    let (status, _) = site
        .call(
            "POST",
            "/api/v1/contents/article/draft/comments",
            Some(json!({ "name": "A", "email": "a@example.com", "body": "x" })),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = site
        .call("GET", "/api/v1/contents/page/hello/comments", None, None)
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, body) = site
        .post_comment(json!({ "name": "A", "email": "nope", "body": "x" }))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"], "A valid email address is required");

    // The honeypot looks accepted but stores nothing
    let (status, body) = site
        .post_comment(json!({
            "name": "Bot", "email": "bot@example.com", "body": "buy", "website": "http://x"
        }))
        .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    assert_eq!(body["status"], "pending");

    for text in ["x1", "x2"] {
        let (status, _) = site
            .post_comment(json!({ "name": "A", "email": "a@example.com", "body": text }))
            .await;
        assert_eq!(status, StatusCode::ACCEPTED);
    }
    let (status, body) = site
        .post_comment(json!({ "name": "A", "email": "a@example.com", "body": "x3" }))
        .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{}", body);

    let (_, list) = site
        .call("GET", "/api/v1/comments", None, Some(&site.editor))
        .await;
    assert_eq!(list["total"], 2);
}

#[tokio::test]
async fn test_settings_bulk_actions_and_unsubscribe() {
    let site = site(|_| {}).await;

    // Editors can read the settings, only admins can change them
    let (status, settings) = site
        .call("GET", "/api/v1/comments/settings", None, Some(&site.editor))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(settings["policy"]["require_approval"], true);
    let (status, _) = site
        .call(
            "PUT",
            "/api/v1/comments/settings",
            Some(json!({ "require_approval": false })),
            Some(&site.editor),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, settings) = site
        .call(
            "PUT",
            "/api/v1/comments/settings",
            Some(json!({ "require_approval": false })),
            Some(&site.admin),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{}", settings);
    assert_eq!(settings["policy"]["require_approval"], false);
    assert_eq!(settings["defaults"]["require_approval"], true);

    // Approval is off: published right away
    let (status, body) = site
        .post_comment(json!({
            "name": "Hanako", "email": "hanako@example.com", "body": "Hello", "notify_replies": true
        }))
        .await;
    assert_eq!(status, StatusCode::CREATED, "{}", body);
    assert_eq!(body["status"], "approved");
    assert_eq!(body["comment"]["author_name"], "Hanako");
    let parent = body["comment"]["id"].as_str().unwrap().to_string();
    assert_eq!(site.mails.kinds(), Vec::<String>::new());

    let (status, body) = site
        .post_comment(json!({
            "name": "Taro", "email": "taro@example.com", "body": "Reply", "parent_id": parent
        }))
        .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(body["comment"]["depth"], 1);
    let events = std::mem::take(&mut *site.mails.events.lock().unwrap());
    assert_eq!(events.len(), 1);
    // Without [commerce].public_url there is no link to stop the emails
    assert_eq!(events[0].data["unsubscribe_url"], "");

    // Unsubscribe page: wrong token → 404, right token → confirmation page
    let token = site
        .state
        .db
        .get_comment(&parent)
        .await
        .unwrap()
        .unwrap()
        .notify_token
        .unwrap();
    let (status, _) = site
        .page(&format!("/comments/unsubscribe?id={}&token=wrong", parent))
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, html) = site
        .page(&format!(
            "/comments/unsubscribe?id={}&token={}",
            parent, token
        ))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(html.contains("no longer receive emails"));
    assert!(
        !site
            .state
            .db
            .get_comment(&parent)
            .await
            .unwrap()
            .unwrap()
            .notify_replies
    );

    // Bulk: trash both, then delete them
    let (_, list) = site
        .call("GET", "/api/v1/comments", None, Some(&site.editor))
        .await;
    let ids: Vec<Value> = list["comments"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].clone())
        .collect();
    let (status, body) = site
        .call(
            "POST",
            "/api/v1/comments/bulk",
            Some(json!({ "ids": ids, "action": "trash" })),
            Some(&site.editor),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["count"], 2);
    let (_, html) = site.page("/articles/hello").await;
    assert!(html.contains("0 comments"));
    let (_, body) = site
        .call(
            "POST",
            "/api/v1/comments/bulk",
            Some(json!({ "ids": ids, "action": "delete" })),
            Some(&site.editor),
        )
        .await;
    assert_eq!(body["count"], 2);
}

#[tokio::test]
async fn test_deleting_content_deletes_its_comments_and_closed_comments_have_no_form() {
    let site = site(|config| {
        config.comments.moderation.require_approval = false;
        config.comments.close_after_days = 1;
    })
    .await;
    // Published on 2026-10-01: closed by now
    let (status, body) = site
        .post_comment(json!({ "name": "A", "email": "a@example.com", "body": "late" }))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{}", body);
    let (_, html) = site.page("/articles/hello").await;
    assert!(html.contains("Comments are closed."));
    assert!(!html.contains("<form class=\"cms-comment-form\""));

    // A comment from before closing is removed with its article
    site.state
        .db
        .insert_comment(&aegis_db::CommentRecord {
            id: "c1".to_string(),
            content_type: "article".to_string(),
            content_id: "a1".to_string(),
            author_name: "A".to_string(),
            author_email: "a@example.com".to_string(),
            body: "early".to_string(),
            status: "approved".to_string(),
            created_at: "2026-10-01T01:00:00Z".to_string(),
            updated_at: "2026-10-01T01:00:00Z".to_string(),
            ..Default::default()
        })
        .await
        .unwrap();
    let (status, _) = site
        .call(
            "DELETE",
            "/api/v1/contents/article/hello",
            None,
            Some(&site.editor),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(site.state.db.get_comment("c1").await.unwrap().is_none());
}

#[tokio::test]
async fn test_edit_text_close_per_content_and_reject_duplicates() {
    let site = site(|config| {
        config.comments.moderation.require_approval = false;
        config.comments.avatars = aegis_comments::AvatarProvider::Gravatar;
    })
    .await;
    let post = json!({ "name": "Hanako", "email": "hanako@example.com", "body": "Typo hrere" });
    let (status, body) = site.post_comment(post.clone()).await;
    assert_eq!(status, StatusCode::CREATED, "{}", body);
    let id = body["comment"]["id"].as_str().unwrap().to_string();
    assert!(body["comment"]["avatar_url"]
        .as_str()
        .unwrap()
        .starts_with("https://www.gravatar.com/avatar/"));

    // The same text again is a conflict
    let (status, body) = site.post_comment(post).await;
    assert_eq!(status, StatusCode::CONFLICT, "{}", body);

    // Editors fix the text; the page shows it. Nothing to change is a 400
    let path = format!("/api/v1/comments/{}", id);
    let (status, _) = site
        .call("PATCH", &path, Some(json!({})), Some(&site.editor))
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, body) = site
        .call(
            "PATCH",
            &path,
            Some(json!({ "body": "  " })),
            Some(&site.editor),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{}", body);
    let (status, _) = site
        .call(
            "PATCH",
            &path,
            Some(json!({ "body": "Typo here" })),
            Some(&site.editor),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, html) = site.page("/articles/hello").await;
    assert!(html.contains("Typo here"), "{}", html);
    assert!(!html.contains("Typo hrere"));
    assert!(html.contains("www.gravatar.com"), "{}", html);
    let (status, _) = site
        .call(
            "PATCH",
            "/api/v1/comments/missing",
            Some(json!({ "body": "x" })),
            Some(&site.editor),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, logs) = site
        .call(
            "GET",
            "/api/v1/audit-logs?action=comment.update",
            None,
            Some(&site.admin),
        )
        .await;
    assert_eq!(logs["items"].as_array().map(Vec::len), Some(1), "{}", logs);

    // Close the article to new comments: the form goes away, the comment stays
    let state_path = "/api/v1/contents/article/a1/comments/state";
    let (status, _) = site
        .call("PUT", state_path, Some(json!({ "open": false })), None)
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, body) = site.call("GET", state_path, None, Some(&site.editor)).await;
    assert_eq!(status, StatusCode::OK, "{}", body);
    assert_eq!(body["open"], true);
    let (status, body) = site
        .call(
            "PUT",
            state_path,
            Some(json!({ "open": false })),
            Some(&site.editor),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{}", body);
    assert_eq!(body["open"], false);
    let (status, body) = site.call("GET", state_path, None, Some(&site.editor)).await;
    assert_eq!(status, StatusCode::OK, "{}", body);
    assert_eq!(body["open"], false);
    let (status, content) = site
        .call(
            "GET",
            "/api/v1/contents/article/hello",
            None,
            Some(&site.editor),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(content["comments_open"], false);
    let (status, body) = site
        .post_comment(json!({ "name": "Taro", "email": "taro@example.com", "body": "Late" }))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{}", body);
    let (_, html) = site.page("/articles/hello").await;
    assert!(html.contains("Comments are closed."));
    assert!(html.contains("Typo here"));
    let (_, list) = site
        .call("GET", "/api/v1/comments", None, Some(&site.editor))
        .await;
    assert_eq!(list["comments"][0]["content"]["comments_open"], false);

    let (status, body) = site
        .call(
            "PUT",
            state_path,
            Some(json!({ "open": true })),
            Some(&site.editor),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["open"], true);
    let (status, _) = site
        .post_comment(
            json!({ "name": "Taro", "email": "taro@example.com", "body": "Welcome back" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, _) = site
        .call(
            "PUT",
            "/api/v1/contents/article/missing/comments/state",
            Some(json!({ "open": false })),
            Some(&site.editor),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn test_comments_disabled() {
    let site = site(|config| config.comments.enabled = false).await;
    let state = Arc::new(AppState {
        comments: None,
        ..(*site.state).clone()
    });
    let site = Site { state, ..site };
    let (status, _) = site
        .call("GET", "/api/v1/contents/article/hello/comments", None, None)
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, html) = site.page("/articles/hello").await;
    assert!(!html.contains("id=\"comments\""));
}

#[tokio::test]
async fn test_script_in_name_and_body_is_escaped_on_the_page() {
    let site = site(|config| config.comments.moderation.require_approval = false).await;
    let (status, body) = site
        .post_comment(json!({
            "name": "<script>alert('name')</script>",
            "email": "x@example.com",
            "body": "<script>alert(\"body\")</script>\n<img src=x onerror=alert(1)>"
        }))
        .await;
    assert_eq!(status, StatusCode::CREATED, "{}", body);

    let (_, html) = site.page("/articles/hello").await;
    assert!(html.contains("1 comment"), "{}", html);
    // Neither the name (text and the reply button's data-reply-name) nor the body runs
    assert!(!html.contains("<script>alert"), "{}", html);
    assert!(!html.contains("<img src=x"), "{}", html);
    assert!(
        html.contains("<strong>&lt;script&gt;alert(&#x27;name&#x27;)&lt;&#x2f;script&gt;</strong>"),
        "{}",
        html
    );
    assert!(html
        .contains("data-reply-name=\"&lt;script&gt;alert(&#x27;name&#x27;)&lt;&#x2f;script&gt;\""));
    assert!(html.contains(
        "<p>&lt;script&gt;alert(&quot;body&quot;)&lt;/script&gt;<br>&lt;img src=x onerror=alert(1)&gt;</p>"
    ));
}

/// 手元で動く siteverify。トークン `good` だけ通し、`down` は 500 を返す
async fn mock_siteverify() -> String {
    let app = axum::Router::new().route(
        "/siteverify",
        axum::routing::post(
            |axum::Form(form): axum::Form<std::collections::HashMap<String, String>>| async move {
                match form.get("response").map(String::as_str) {
                    Some("good") => (StatusCode::OK, r#"{"success": true}"#),
                    Some("down") => (StatusCode::INTERNAL_SERVER_ERROR, "down"),
                    _ => (StatusCode::OK, r#"{"success": false}"#),
                }
            },
        ),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/siteverify", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    url
}

use crate::test_support::shared_captcha;

#[tokio::test]
async fn test_captcha_on_comments_when_targeted() {
    use aegis_captcha::CaptchaTarget;
    let url = mock_siteverify().await;
    let site = site(|config| {
        config.comments.moderation.require_approval = false;
        config.captcha = Some(shared_captcha(url, vec![CaptchaTarget::Comments]));
    })
    .await;

    // ページにウィジェットとトークンの欄の名前が入り、CSP が通す
    let (status, html) = site.page("/articles/hello").await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        html.contains(r#"class="cf-turnstile" data-sitekey="site-key""#),
        "{}",
        html
    );
    assert!(html.contains(r#"data-captcha-field="cf-turnstile-response""#));

    let comment = |token: Option<&str>| {
        let mut body = json!({ "name": "Hanako", "email": "hanako@example.com", "body": "Hi" });
        if let Some(token) = token {
            body["captcha_token"] = json!(token);
        }
        body
    };
    let (status, body) = site.post_comment(comment(None)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{}", body);
    assert_eq!(body["code"], "captcha_failed");
    let (status, body) = site.post_comment(comment(Some("bad"))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{}", body);
    let (status, body) = site.post_comment(comment(Some("down"))).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{}", body);
    assert_eq!(body["code"], "captcha_unavailable");
    let (status, body) = site.post_comment(comment(Some("good"))).await;
    assert_eq!(status, StatusCode::CREATED, "{}", body);
}

#[tokio::test]
async fn test_captcha_skips_comments_when_not_targeted() {
    use aegis_captcha::CaptchaTarget;
    let url = mock_siteverify().await;
    let site = site(|config| {
        config.comments.moderation.require_approval = false;
        config.captcha = Some(shared_captcha(url, vec![CaptchaTarget::Contact]));
    })
    .await;

    let (_, html) = site.page("/articles/hello").await;
    assert!(!html.contains("cf-turnstile"), "{}", html);
    // 対象外なのでトークンなしで投稿できる
    let (status, body) = site
        .post_comment(json!({ "name": "Hanako", "email": "hanako@example.com", "body": "Hi" }))
        .await;
    assert_eq!(status, StatusCode::CREATED, "{}", body);
}

#[test]
fn test_shared_captcha_validation_and_routing() {
    use aegis_captcha::CaptchaTarget::*;
    let url = "http://127.0.0.1:1/siteverify".to_string();

    let mut config = AegisConfig {
        captcha: Some(shared_captcha(url.clone(), vec![])),
        ..Default::default()
    };
    assert!(config.resolve_captcha().is_err(), "empty targets");
    config.captcha = Some(shared_captcha(url.clone(), vec![Forum, Forum]));
    assert!(config.resolve_captcha().is_err(), "duplicate targets");

    // targets に挙げ、かつその機能が有効なものにだけ作る
    config.captcha = Some(shared_captcha(url, vec![Contact, Newsletter, Forum]));
    config.contact.enabled = true;
    config.newsletter.enabled = true;
    let captchas = config.resolve_captcha().unwrap();
    assert!(captchas.contact.is_some() && captchas.newsletter.is_some());
    assert!(captchas.comments.is_none(), "not in targets");
    assert!(captchas.forum.is_none(), "forum is disabled");

    config.forum.enabled = true;
    config.contact.enabled = false;
    let captchas = config.resolve_captcha().unwrap();
    assert!(captchas.forum.is_some() && captchas.contact.is_none());
}

#[tokio::test]
async fn test_import_keeps_status_dates_and_replies_without_notifications() {
    let site = site(|_| {}).await;
    let path = "/api/v1/contents/article/hello/comments/import";
    let body = json!({ "comments": [
        // The reply comes before its parent: the parent is still created first
        { "ref": "2", "parent_ref": "1", "name": "B", "email": "", "body": "reply",
          "status": "approved", "created_at": "2019-01-02T00:00:00Z" },
        { "ref": "1", "name": "A", "email": "a@example.com", "body": "first",
          "status": "approved", "created_at": "2019-01-01T00:00:00Z", "ip": "198.51.100.4" },
        { "ref": "3", "name": "Bot", "body": "buy now", "status": "spam" },
        { "ref": "4", "parent_ref": "missing", "name": "C", "body": "orphan", "status": "approved" },
        { "ref": "5", "name": "D", "body": "   ", "status": "approved" },
    ]});

    // Editors cannot import; only admins
    let (status, _) = site
        .call("POST", path, Some(body.clone()), Some(&site.editor))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, out) = site.call("POST", path, Some(body), Some(&site.admin)).await;
    assert_eq!(status, StatusCode::OK, "{out}");
    assert_eq!(out["imported"], 4, "{out}");
    assert_eq!(out["skipped"][0]["ref"], "5");

    // Nobody is emailed about imported comments
    assert!(site.mails.kinds().is_empty());

    let (_, public) = site
        .call("GET", "/api/v1/contents/article/hello/comments", None, None)
        .await;
    // The spam comment is not public; the other three approved ones are
    assert_eq!(public["count"], 3, "{public}");
    let (_, list) = site
        .call(
            "GET",
            "/api/v1/comments?status=spam",
            None,
            Some(&site.admin),
        )
        .await;
    assert_eq!(list["comments"].as_array().map(Vec::len), Some(1), "{list}");
    let text = public.to_string();
    assert!(text.contains("2019-01-01T00:00:00"), "{text}");
}
