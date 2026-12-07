//! MCP サーバー（`POST /mcp`）の結合テスト（実際のルーターを通す）

use std::sync::Arc;

use aegis_runtime::PluginSupervisor;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::{json, Value};
use tower::ServiceExt;

use crate::config::AegisConfig;
use crate::state::AppState;

async fn state() -> Arc<AppState> {
    Arc::new(
        crate::test_support::test_app_state(
            AegisConfig::default(),
            PluginSupervisor::new(),
            Vec::new(),
        )
        .await,
    )
}

async fn session(state: &AppState, role: &str) -> String {
    state
        .sessions
        .create_session(&format!("{role}-user"), role, Default::default(), None)
        .await
        .unwrap()
        .id
}

async fn rpc(state: &Arc<AppState>, token: Option<&str>, message: Value) -> (StatusCode, Value) {
    let mut request = Request::builder()
        .method("POST")
        .uri("/mcp")
        .header("content-type", "application/json");
    if let Some(token) = token {
        request = request.header("authorization", format!("Bearer {token}"));
    }
    let response = crate::app::router(&state.config, state.clone())
        .oneshot(request.body(Body::from(message.to_string())).unwrap())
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

/// ツールを呼び、`(isError, 本文の JSON)` を返す
async fn call(state: &Arc<AppState>, token: &str, name: &str, args: Value) -> (bool, Value) {
    let (status, reply) = rpc(
        state,
        Some(token),
        json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                "params": { "name": name, "arguments": args } }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reply}");
    let result = &reply["result"];
    let text = result["content"][0]["text"].as_str().expect("text content");
    (
        result["isError"].as_bool().unwrap(),
        serde_json::from_str(text).unwrap(),
    )
}

#[tokio::test]
async fn test_requires_a_bearer_token() {
    let state = state().await;
    let (status, _) = rpc(
        &state,
        None,
        json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn test_initialize_and_tool_list() {
    let state = state().await;
    let editor = session(&state, "editor").await;

    let (_, reply) = rpc(
        &state,
        Some(&editor),
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize",
                "params": { "protocolVersion": "2025-03-26" } }),
    )
    .await;
    assert_eq!(reply["result"]["protocolVersion"], "2025-03-26");
    assert_eq!(reply["result"]["serverInfo"]["name"], "aegiscms");
    // 知らない版には、こちらの最新で答える
    let (_, reply) = rpc(
        &state,
        Some(&editor),
        json!({ "jsonrpc": "2.0", "id": 2, "method": "initialize",
                "params": { "protocolVersion": "1999-01-01" } }),
    )
    .await;
    assert_eq!(reply["result"]["protocolVersion"], "2025-06-18");

    // 通知には本文を返さない
    let (status, _) = rpc(
        &state,
        Some(&editor),
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED);

    let (_, reply) = rpc(
        &state,
        Some(&editor),
        json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/list" }),
    )
    .await;
    let names: Vec<&str> = reply["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"create_draft") && names.contains(&"get_content"));
    // editor には公開・削除も見える
    assert!(names.contains(&"publish_content") && names.contains(&"delete_content"));

    // 見えるツールはロールで変わる: contributor は公開できず、viewer は読むだけ
    let contributor = session(&state, "contributor").await;
    let viewer = session(&state, "viewer").await;
    for (token, has_draft, has_publish) in [(&contributor, true, false), (&viewer, false, false)] {
        let (_, reply) = rpc(
            &state,
            Some(token),
            json!({ "jsonrpc": "2.0", "id": 4, "method": "tools/list" }),
        )
        .await;
        let names: Vec<&str> = reply["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert!(names.contains(&"get_content"));
        assert_eq!(names.contains(&"create_draft"), has_draft);
        assert_eq!(names.contains(&"upload_media"), has_draft);
        assert_eq!(names.contains(&"publish_content"), has_publish);
        assert!(!names.contains(&"delete_content"));
    }
}

#[tokio::test]
async fn test_create_draft_cannot_publish_and_can_be_read_back() {
    let state = state().await;
    let editor = session(&state, "editor").await;

    let (is_error, created) = call(
        &state,
        &editor,
        "create_draft",
        json!({ "content_type": "page", "title": "Via MCP", "slug": "via-mcp",
                // 余計な引数は無視され、公開にはならない
                "status": "published", "publish": true,
                "blocks": [{ "name": "core/paragraph", "attributes": {}, "text": "Hi", "children": [] }],
                "fields": { "layout": "blank" } }),
    )
    .await;
    assert!(!is_error, "{created}");
    assert_eq!(created["status"], "draft");

    let (_, found) = call(
        &state,
        &editor,
        "list_content",
        json!({ "content_type": "page", "q": "via-mcp" }),
    )
    .await;
    assert_eq!(found["contents"][0]["slug"], "via-mcp", "{found}");

    let (_, got) = call(
        &state,
        &editor,
        "get_content",
        json!({ "content_type": "page", "slug_or_id": "via-mcp" }),
    )
    .await;
    assert_eq!(got["fields"]["layout"], "blank");
    assert_eq!(got["blocks"][0]["text"], "Hi");

    // スラッグの重複は失敗として返る（ステータスは REST と同じ。409 になるのは別 PR の修正後）
    let (is_error, dup) = call(
        &state,
        &editor,
        "create_draft",
        json!({ "content_type": "page", "title": "Again", "slug": "via-mcp" }),
    )
    .await;
    assert!(is_error, "{dup}");
}

#[tokio::test]
async fn test_update_merges_fields_and_keeps_the_status() {
    let state = state().await;
    let editor = session(&state, "editor").await;
    // 公開済みのコンテンツを REST で用意する
    let response = crate::app::router(&state.config, state.clone())
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/contents/page")
                .header("authorization", format!("Bearer {editor}"))
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({ "title": "Live", "slug": "live", "status": "published", "publish": true,
                            "blocks": [{ "name": "core/paragraph", "attributes": {}, "text": "v1", "children": [] }],
                            "fields": { "layout": "blank", "custom_meta": { "a": 1 } } })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);

    let (is_error, updated) = call(
        &state,
        &editor,
        "update_content",
        json!({ "content_type": "page", "slug_or_id": "live", "title": "Live 2",
                "fields": { "custom_meta": { "b": 2 } } }),
    )
    .await;
    assert!(!is_error, "{updated}");
    assert_eq!(updated["status"], "published");
    assert_eq!(updated["title"], "Live 2");
    // 送らなかった本文とフィールドは残り、送ったフィールドは差し替わる
    assert_eq!(updated["blocks"][0]["text"], "v1");
    assert_eq!(updated["fields"]["layout"], "blank");
    assert_eq!(updated["fields"]["custom_meta"], json!({ "b": 2 }));
}

#[tokio::test]
async fn test_roles_still_apply() {
    let state = state().await;
    let viewer = session(&state, "viewer").await;
    let (is_error, denied) = call(
        &state,
        &viewer,
        "create_draft",
        json!({ "content_type": "page", "title": "No", "slug": "no" }),
    )
    .await;
    assert!(is_error);
    assert_eq!(denied["status"], 403, "{denied}");

    let (is_error, missing) = call(
        &state,
        &viewer,
        "get_content",
        json!({ "content_type": "page", "slug_or_id": "nothing" }),
    )
    .await;
    assert!(is_error);
    assert_eq!(missing["status"], 404);
}

async fn rest(
    state: &Arc<AppState>,
    token: &str,
    method: &str,
    path: &str,
    body: Value,
) -> (StatusCode, Value) {
    let response = crate::app::router(&state.config, state.clone())
        .oneshot(
            Request::builder()
                .method(method)
                .uri(path)
                .header("authorization", format!("Bearer {token}"))
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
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

#[tokio::test]
async fn test_publish_unpublish_schedule_and_delete() {
    let state = state().await;
    let editor = session(&state, "editor").await;
    let (is_error, _) = call(
        &state,
        &editor,
        "create_draft",
        json!({ "content_type": "page", "title": "Launch", "slug": "launch",
                "blocks": [{ "name": "core/paragraph", "attributes": {}, "text": "Hi", "children": [] }] }),
    )
    .await;
    assert!(!is_error);
    let target = json!({ "content_type": "page", "slug_or_id": "launch" });

    // 公開すると訪問者に見える
    let (is_error, published) = call(&state, &editor, "publish_content", target.clone()).await;
    assert!(!is_error, "{published}");
    assert_eq!(published["status"], "published");
    assert!(published["published_at"].is_string());

    // 公開をやめると、下書きに戻り、訪問者には見えなくなる
    let (_, back) = call(&state, &editor, "unpublish_content", target.clone()).await;
    assert_eq!(back["status"], "draft");
    let (_, archived) = call(
        &state,
        &editor,
        "unpublish_content",
        json!({ "content_type": "page", "slug_or_id": "launch", "to": "archived" }),
    )
    .await;
    assert_eq!(archived["status"], "archived");
    let (is_error, bad_to) = call(
        &state,
        &editor,
        "unpublish_content",
        json!({ "content_type": "page", "slug_or_id": "launch", "to": "deleted" }),
    )
    .await;
    assert!(is_error, "{bad_to}");

    // 予約公開
    let (is_error, scheduled) = call(
        &state,
        &editor,
        "publish_content",
        json!({ "content_type": "page", "slug_or_id": "launch",
                "publish_at": "2099-01-31T09:00:00+09:00" }),
    )
    .await;
    assert!(!is_error, "{scheduled}");
    assert_eq!(scheduled["status"], "scheduled");
    let (is_error, _) = call(
        &state,
        &editor,
        "publish_content",
        json!({ "content_type": "page", "slug_or_id": "launch", "publish_at": "tomorrow" }),
    )
    .await;
    assert!(is_error);

    // 削除
    let (is_error, deleted) = call(&state, &editor, "delete_content", target.clone()).await;
    assert!(!is_error, "{deleted}");
    assert_eq!(deleted["deleted"], true);
    let (is_error, gone) = call(&state, &editor, "get_content", target).await;
    assert!(is_error);
    assert_eq!(gone["status"], 404);
}

#[tokio::test]
async fn test_contributor_reviews_but_cannot_publish_or_delete() {
    let state = state().await;
    let contributor = session(&state, "contributor").await;
    call(
        &state,
        &contributor,
        "create_draft",
        json!({ "content_type": "page", "title": "Mine", "slug": "mine" }),
    )
    .await;
    let target = json!({ "content_type": "page", "slug_or_id": "mine" });

    let (is_error, pending) = call(
        &state,
        &contributor,
        "request_review",
        json!({ "content_type": "page", "slug_or_id": "mine", "review_note": "Please check" }),
    )
    .await;
    assert!(!is_error, "{pending}");
    assert_eq!(pending["status"], "pending");

    // 見えないだけでなく、呼んでも REST と同じ権限の確認で断られる
    let (is_error, denied) = call(&state, &contributor, "publish_content", target.clone()).await;
    assert!(is_error);
    assert_eq!(denied["status"], 403, "{denied}");
    let (_, still) = call(&state, &contributor, "get_content", target).await;
    assert_eq!(still["status"], "pending");
}

#[tokio::test]
async fn test_set_tags_by_slug_or_id() {
    let mut config = AegisConfig::default();
    config.tags.enabled = true;
    let state =
        crate::test_support::test_app_state(config, PluginSupervisor::new(), Vec::new()).await;
    let tags = aegis_tags::TagService::new(state.db.clone(), state.config.tags.clone());
    let state = Arc::new(state.with_tags(tags));
    let editor = session(&state, "editor").await;
    call(
        &state,
        &editor,
        "create_draft",
        json!({ "content_type": "page", "title": "Tagged", "slug": "tagged" }),
    )
    .await;
    let (status, tag) = rest(
        &state,
        &editor,
        "POST",
        "/api/v1/tags",
        json!({ "name": "Rust" }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{tag}");

    let (is_error, set) = call(
        &state,
        &editor,
        "set_tags",
        json!({ "content_type": "page", "slug_or_id": "tagged", "tags": ["RUST"] }),
    )
    .await;
    assert!(!is_error, "{set}");
    assert_eq!(set["tags"][0]["id"], tag["id"]);

    // 無いタグは、何も変えずに断る
    let (is_error, unknown) = call(
        &state,
        &editor,
        "set_tags",
        json!({ "content_type": "page", "slug_or_id": "tagged", "tags": ["rust", "nope"] }),
    )
    .await;
    assert!(is_error);
    assert!(unknown["error"].as_str().unwrap().contains("nope"));
    let (_, cleared) = call(
        &state,
        &editor,
        "set_tags",
        json!({ "content_type": "page", "slug_or_id": "tagged", "tags": [] }),
    )
    .await;
    assert_eq!(cleared["tags"], json!([]));
}

#[tokio::test]
async fn test_upload_media() {
    let dir = std::env::temp_dir().join(format!("aegis-mcp-{}", uuid::Uuid::new_v4().simple()));
    let mut config = AegisConfig::default();
    config.storage.local.upload_dir = dir.clone();
    let state = Arc::new(
        crate::test_support::test_app_state(config, PluginSupervisor::new(), Vec::new()).await,
    );
    let contributor = session(&state, "contributor").await;

    // 1x1 の PNG
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/q842iQAAAABJRU5ErkJggg==";
    let (is_error, uploaded) = call(
        &state,
        &contributor,
        "upload_media",
        json!({ "filename": "dot \"x\".png", "data_base64": png }),
    )
    .await;
    assert!(!is_error, "{uploaded}");
    assert_eq!(uploaded["content_type"], "image/png");
    assert!(uploaded["url"].as_str().unwrap().starts_with("/uploads/"));
    assert!(uploaded["size"].as_u64().unwrap() > 10);

    for bad in [
        json!({ "filename": "a.png", "data_base64": "%%%not base64%%%" }),
        json!({ "filename": "a.png" }),
        json!({ "filename": "/", "data_base64": png }),
    ] {
        let (is_error, _) = call(&state, &contributor, "upload_media", bad).await;
        assert!(is_error);
    }
    let _ = std::fs::remove_dir_all(dir);
}

const SITE_TOOLS: [&str; 11] = [
    "list_comments",
    "moderate_comment",
    "reply_to_comment",
    "list_orders",
    "get_order",
    "sales_report",
    "list_reviews",
    "moderate_review",
    "reply_to_review",
    "list_members",
    "get_member",
];

async fn tool_names(state: &Arc<AppState>, token: &str) -> Vec<String> {
    let (_, reply) = rpc(
        state,
        Some(token),
        json!({ "jsonrpc": "2.0", "id": 9, "method": "tools/list" }),
    )
    .await;
    reply["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn test_site_tools_are_for_editors_only() {
    let state = state().await;
    let editor = session(&state, "editor").await;
    let contributor = session(&state, "contributor").await;
    let editor_tools = tool_names(&state, &editor).await;
    let contributor_tools = tool_names(&state, &contributor).await;
    for name in SITE_TOOLS {
        assert!(editor_tools.iter().any(|n| n == name), "{name}");
        assert!(!contributor_tools.iter().any(|n| n == name), "{name}");
    }

    // 見えないだけでなく、呼んでも REST の権限の確認で断られる
    for (name, args) in [
        ("list_comments", json!({})),
        ("list_orders", json!({})),
        ("list_members", json!({})),
        (
            "moderate_comment",
            json!({ "id": "x", "status": "approved" }),
        ),
    ] {
        let (is_error, denied) = call(&state, &contributor, name, args).await;
        assert!(is_error, "{name}");
        assert_eq!(denied["status"], 403, "{name}: {denied}");
    }
}

#[tokio::test]
async fn test_site_tools_reach_features_that_are_turned_off_as_errors() {
    let state = state().await;
    let editor = session(&state, "editor").await;
    for (name, args) in [
        ("list_comments", json!({})),
        ("list_orders", json!({})),
        ("get_order", json!({ "id": "o1" })),
        (
            "sales_report",
            json!({ "start": "2026-01-01", "end": "2026-01-31" }),
        ),
        ("list_reviews", json!({})),
        ("list_members", json!({})),
        ("get_member", json!({ "id": "m1" })),
    ] {
        let (is_error, reply) = call(&state, &editor, name, args).await;
        assert!(is_error, "{name}: {reply}");
        assert!(reply["status"].is_number(), "{name}: {reply}");
    }
    // 引数が足りないときは、REST を呼ばずに断る
    let (is_error, missing) = call(&state, &editor, "moderate_comment", json!({ "id": "x" })).await;
    assert!(is_error);
    assert!(missing["error"].as_str().unwrap().contains("status"));
    let (is_error, _) = call(
        &state,
        &editor,
        "sales_report",
        json!({ "start": "2026-01-01" }),
    )
    .await;
    assert!(is_error);
}

#[tokio::test]
async fn test_moderate_and_reply_to_comments() {
    let mut config = AegisConfig::default();
    config.comments.enabled = true;
    let captchas = config.resolve_captcha().unwrap();
    let state =
        crate::test_support::test_app_state(config, PluginSupervisor::new(), Vec::new()).await;
    let state = state.with_captcha(captchas);
    let comments =
        aegis_comments::CommentService::new(state.config.comments.clone(), state.comment_deps())
            .unwrap();
    let state = Arc::new(state.with_comments(comments));
    let editor = session(&state, "editor").await;

    // 公開済みの記事に、訪問者がコメントする
    call(
        &state,
        &editor,
        "create_draft",
        json!({ "content_type": "article", "title": "Hello", "slug": "hello" }),
    )
    .await;
    let (is_error, _) = call(
        &state,
        &editor,
        "publish_content",
        json!({ "content_type": "article", "slug_or_id": "hello" }),
    )
    .await;
    assert!(!is_error);
    let (status, posted) = rest(
        &state,
        "",
        "POST",
        "/api/v1/contents/article/hello/comments",
        json!({ "name": "Hanako", "email": "hanako@example.com", "body": "Nice post" }),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{posted}");

    // 承認待ちに見える
    let (is_error, listed) = call(
        &state,
        &editor,
        "list_comments",
        json!({ "status": "pending" }),
    )
    .await;
    assert!(!is_error, "{listed}");
    let first = &listed["comments"][0];
    assert_eq!(first["body"], "Nice post");
    let id = first["id"].as_str().unwrap().to_string();

    // 承認する
    let (is_error, moderated) = call(
        &state,
        &editor,
        "moderate_comment",
        json!({ "id": id, "status": "approved" }),
    )
    .await;
    assert!(!is_error, "{moderated}");
    let (_, approved) = call(
        &state,
        &editor,
        "list_comments",
        json!({ "status": "approved" }),
    )
    .await;
    assert_eq!(approved["comments"][0]["id"], id.as_str());

    // 知らない状態は REST が断る
    let (is_error, refused) = call(
        &state,
        &editor,
        "moderate_comment",
        json!({ "id": id, "status": "deleted" }),
    )
    .await;
    assert!(is_error);
    assert_eq!(refused["status"], 400, "{refused}");

    // 返信する
    let (is_error, replied) = call(
        &state,
        &editor,
        "reply_to_comment",
        json!({ "id": id, "body": "Thank you!" }),
    )
    .await;
    assert!(!is_error, "{replied}");
    let (_, after) = call(&state, &editor, "list_comments", json!({})).await;
    assert!(after.to_string().contains("Thank you!"));
}

#[tokio::test]
async fn test_mcp_and_oauth_can_be_turned_off() {
    let mut config = AegisConfig::default();
    config.mcp.enabled = false;
    let state = Arc::new(
        crate::test_support::test_app_state(config, PluginSupervisor::new(), Vec::new()).await,
    );
    let editor = session(&state, "editor").await;

    let (status, _) = rpc(
        &state,
        Some(&editor),
        json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // OAuth のエンドポイントも、案内も出ない
    for (method, path) in [
        ("GET", "/mcp"),
        ("GET", "/.well-known/oauth-protected-resource"),
        ("GET", "/.well-known/oauth-protected-resource/mcp"),
        ("GET", "/.well-known/oauth-authorization-server"),
        ("POST", "/oauth/register"),
        ("POST", "/oauth/token"),
        ("GET", "/oauth/authorize"),
        ("POST", "/oauth/authorize"),
        ("GET", "/oauth/authorize.css"),
    ] {
        let response = crate::app::router(&state.config, state.clone())
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri(path)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{method} {path}");
    }

    // REST API は今までどおり使える
    let (status, me) = rest(&state, &editor, "GET", "/api/v1/auth/session", json!(null)).await;
    assert_eq!(status, StatusCode::OK, "{me}");
}

#[tokio::test]
async fn test_mcp_is_on_by_default() {
    let state = state().await;
    assert!(state.config.mcp.enabled);
    let editor = session(&state, "editor").await;
    let (status, _) = rpc(
        &state,
        Some(&editor),
        json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn test_translations_are_listed_read_and_created_with_a_locale() {
    let mut config = AegisConfig::default();
    config.i18n.default_locale = "ja".to_string();
    config.i18n.locales = vec!["ja".to_string(), "en".to_string()];
    let state = Arc::new(
        crate::test_support::test_app_state(config, PluginSupervisor::new(), Vec::new()).await,
    );
    let contributor = session(&state, "contributor").await;
    let editor = session(&state, "editor").await;

    let (is_error, _) = call(
        &state,
        &editor,
        "create_draft",
        json!({ "content_type": "page", "title": "概要", "slug": "about" }),
    )
    .await;
    assert!(!is_error);

    // 翻訳は下書きで作る（contributor でも使える）
    let (is_error, created) = call(
        &state,
        &contributor,
        "create_translation",
        json!({ "content_type": "page", "slug_or_id": "about", "locale": "en",
                "title": "About", "slug": "about-en", "status": "published",
                "blocks": [{ "name": "core/paragraph", "attributes": {}, "text": "Hello", "children": [] }] }),
    )
    .await;
    assert!(!is_error, "{created}");
    assert_eq!(created["locale"], "en");
    assert_eq!(created["status"], "draft");
    assert_eq!(created["blocks"][0]["text"], "Hello");

    // 一覧は既定で原文だけ。`locale` で言語を選べる
    let (_, sources) = call(
        &state,
        &editor,
        "list_content",
        json!({ "content_type": "page" }),
    )
    .await;
    assert_eq!(
        sources["contents"].as_array().unwrap().len(),
        1,
        "{sources}"
    );
    let (_, english) = call(
        &state,
        &editor,
        "list_content",
        json!({ "content_type": "page", "locale": "en" }),
    )
    .await;
    assert_eq!(english["contents"][0]["slug"], "about-en", "{english}");

    // slug で引くときは言語を添える
    let (is_error, got) = call(
        &state,
        &editor,
        "get_content",
        json!({ "content_type": "page", "slug_or_id": "about-en", "locale": "en" }),
    )
    .await;
    assert!(!is_error, "{got}");
    assert_eq!(got["title"], "About");

    // viewer には作るツールが見えない
    let viewer = session(&state, "viewer").await;
    let (_, reply) = rpc(
        &state,
        Some(&viewer),
        json!({ "jsonrpc": "2.0", "id": 9, "method": "tools/list" }),
    )
    .await;
    let names: Vec<&str> = reply["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert!(!names.contains(&"create_translation"));
}
