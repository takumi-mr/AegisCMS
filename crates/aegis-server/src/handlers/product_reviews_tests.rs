//! 商品ページのレビュー欄（`/shop/reviews.js`、`reviews.html`、JSON-LD）の結合テスト（ルーター経由）

use std::sync::Arc;

use aegis_db::{ContentRecord, ReviewRecord};
use aegis_runtime::PluginSupervisor;
use aegis_schema::SchemaDefinition;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::{json, Value};
use tower::ServiceExt;

use crate::app::router;
use crate::config::AegisConfig;
use crate::state::AppState;
use crate::test_support::test_app_state;

fn product_schema() -> SchemaDefinition {
    serde_json::from_value(json!({
        "content_type": "product",
        "label": "Products",
        "fields": [
            { "name": "price", "type": "integer", "required": true },
            { "name": "stock", "type": "integer", "nullable": true }
        ]
    }))
    .unwrap()
}

struct Site {
    app: axum::Router,
    state: Arc<AppState>,
}

async fn site_with(configure: impl FnOnce(&mut AegisConfig)) -> Site {
    let mut config = AegisConfig::default();
    config.commerce.enabled = true;
    config.members.enabled = true;
    config.commerce.product_type = "product".to_string();
    configure(&mut config);
    let state = test_app_state(
        config.clone(),
        PluginSupervisor::new(),
        vec![product_schema()],
    )
    .await;
    let commerce =
        aegis_commerce::CommerceService::new(config.commerce.clone(), state.commerce_deps())
            .unwrap();
    let members = aegis_members::MemberService::from_config(
        &config.members,
        state.db.clone(),
        state.cache.clone(),
        state.audit.clone(),
    );
    let reviews = aegis_commerce::ReviewService::new(
        state.db.clone(),
        state.audit.clone(),
        state.notifier.clone(),
        config.comments.moderation.clone(),
    );
    let state = state.with_commerce(commerce).with_reviews(reviews);
    let state: Arc<AppState> = Arc::new(match members {
        Some(members) => state.with_members(members),
        None => state,
    });
    Site {
        app: router(&config, state.clone()),
        state,
    }
}

impl Site {
    async fn get(&self, path: &str) -> (StatusCode, String) {
        let response = self
            .app
            .clone()
            .oneshot(Request::get(path).body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        (status, String::from_utf8_lossy(&bytes).to_string())
    }

    async fn add_product(&self, id: &str, title: &str) {
        let schemas = self.state.schemas.read().await;
        let record = ContentRecord {
            id: id.to_string(),
            content_type: "product".to_string(),
            title: title.to_string(),
            slug: id.to_string(),
            status: "published".to_string(),
            blocks_json: "[]".to_string(),
            author_id: None,
            published_at: Some("2026-10-01T00:00:00Z".to_string()),
            unpublish_at: None,
            created_at: "2026-10-01T00:00:00Z".to_string(),
            updated_at: "2026-10-01T00:00:00Z".to_string(),
            custom_fields: [("price".to_string(), json!(1200))].into(),
            locale: String::new(),
            source_id: None,
            source_revision: None,
        };
        self.state
            .db
            .insert_content(&schemas["product"], &record)
            .await
            .unwrap();
    }

    async fn add_review(&self, id: &str, product_id: &str, rating: i64, status: &str) {
        let review = ReviewRecord {
            id: id.to_string(),
            product_id: product_id.to_string(),
            order_id: format!("order-{id}"),
            member_id: None,
            author_name: "Hanako".to_string(),
            author_email: "hanako@example.com".to_string(),
            rating,
            title: "Great".to_string(),
            body: "Really good beans".to_string(),
            status: status.to_string(),
            verified_purchase: 1,
            reply: None,
            replied_at: None,
            rejection_reason: None,
            ip: None,
            user_agent: None,
            created_at: "2026-10-02T00:00:00Z".to_string(),
            updated_at: "2026-10-02T00:00:00Z".to_string(),
            locale: String::new(),
        };
        self.state.db.insert_review(&review).await.unwrap();
    }
}

/// `<script type="application/ld+json">` の中身を取り出して JSON として読む
fn json_ld(page: &str) -> Option<Value> {
    let start = page.find("<script type=\"application/ld+json\">")?;
    let rest = &page[start + "<script type=\"application/ld+json\">".len()..];
    let end = rest.find("</script>")?;
    serde_json::from_str(&rest[..end]).ok()
}

#[tokio::test]
async fn test_product_page_has_the_review_section_and_the_script_is_served() {
    let site = site_with(|config| config.theme.locale = "ja".to_string()).await;
    site.add_product("beans", "Beans").await;

    let (status, page) = site.get("/products/beans").await;
    assert_eq!(status, StatusCode::OK);
    assert!(page.contains("reviews.js"), "the page loads the script");
    assert!(page.contains("data-product-id=\"beans\""));
    assert!(
        page.contains("お客様のレビュー"),
        "the heading is in the site language"
    );

    let (status, script) = site.get("/shop/reviews.js").await;
    assert_eq!(status, StatusCode::OK);
    assert!(script.contains("_CART_I18N = "));
    assert!(script.contains("レビューを投稿する"));
}

#[tokio::test]
async fn test_json_ld_appears_only_with_approved_reviews_and_uses_schema_org_names() {
    let site = site_with(|_| {}).await;
    site.add_product("beans", "Beans").await;

    // レビューが無い・承認待ちだけ: 構造化データは出さない
    let (_, page) = site.get("/products/beans").await;
    assert!(json_ld(&page).is_none());
    site.add_review("r1", "beans", 1, "pending").await;
    let (_, page) = site.get("/products/beans").await;
    assert!(
        json_ld(&page).is_none(),
        "a review nobody approved is not counted"
    );

    site.add_review("r2", "beans", 5, "approved").await;
    site.add_review("r3", "beans", 4, "approved").await;
    let (_, page) = site.get("/products/beans").await;
    let ld = json_ld(&page).expect("structured data");
    assert_eq!(ld["@context"], "https://schema.org");
    assert_eq!(ld["@type"], "Product");
    assert_eq!(ld["name"], "Beans");
    let rating = &ld["aggregateRating"];
    assert_eq!(rating["@type"], "AggregateRating");
    assert_eq!(rating["ratingValue"], 4.5);
    assert_eq!(rating["reviewCount"], 2);
    assert_eq!(rating["bestRating"], 5);
    assert_eq!(rating["worstRating"], 1);
    // snake_case の名前は出さない（schema.org の名前ではない）
    assert!(rating.get("rating_value").is_none());
}

#[tokio::test]
async fn test_json_ld_cannot_close_the_script_tag() {
    let site = site_with(|_| {}).await;
    site.add_product("evil", "A </script><b>x</b> product")
        .await;
    site.add_review("r1", "evil", 5, "approved").await;

    let (_, page) = site.get("/products/evil").await;
    // 商品名の `<` はエスケープされ、`</script>` で閉じられない
    let ld = json_ld(&page).expect("structured data");
    assert_eq!(ld["name"], "A </script><b>x</b> product");
    let start = page.find("<script type=\"application/ld+json\">").unwrap();
    let block_end = page[start..].find("</script>").unwrap();
    assert!(!page[start..start + block_end].contains("<b>"));
}

#[tokio::test]
async fn test_the_review_api_lists_only_approved_reviews_with_schema_org_json_ld() {
    let site = site_with(|_| {}).await;
    site.add_product("beans", "Beans").await;
    site.add_review("r1", "beans", 5, "approved").await;
    site.add_review("r2", "beans", 1, "pending").await;

    let (status, body) = site.get("/api/v1/products/beans/reviews").await;
    assert_eq!(status, StatusCode::OK);
    let data: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(data["reviews"].as_array().unwrap().len(), 1);
    assert_eq!(data["json_ld"]["ratingValue"], 5.0);
    assert_eq!(data["json_ld"]["reviewCount"], 1);
    // 公開の一覧に、投稿者のメールアドレスや IP は出ない
    assert!(!body.contains("hanako@example.com"));
}

// ---------------------------------------------------------------------------
// 管理 API（/api/v1/admin/reviews）
// ---------------------------------------------------------------------------

impl Site {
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
}

#[tokio::test]
async fn test_review_admin_api_is_for_editors_only() {
    let site = site_with(|_| {}).await;
    site.add_review("r1", "beans", 5, "pending").await;
    let viewer = site.session("viewer").await;

    for (method, path, body) in [
        ("GET", "/api/v1/admin/reviews/r1", None),
        ("DELETE", "/api/v1/admin/reviews/r1/reply", None),
        (
            "POST",
            "/api/v1/admin/reviews/bulk",
            Some(json!({ "action": "delete", "ids": ["r1"] })),
        ),
    ] {
        let (status, _) = site.call(None, method, path, body.clone()).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{method} {path}");
        let (status, _) = site.call(Some(&viewer), method, path, body).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{method} {path}");
    }
    assert!(site.state.db.get_review("r1").await.unwrap().is_some());
}

#[tokio::test]
async fn test_review_can_be_approved_answered_and_the_answer_removed() {
    let site = site_with(|_| {}).await;
    site.add_review("r1", "beans", 5, "pending").await;
    let editor = site.session("editor").await;
    let get = || site.call(Some(&editor), "GET", "/api/v1/admin/reviews/r1", None);

    let (status, review) = get().await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(review["status"], "pending");

    let (status, _) = site
        .call(
            Some(&editor),
            "PATCH",
            "/api/v1/admin/reviews/r1",
            Some(json!({ "status": "approved" })),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = site
        .call(
            Some(&editor),
            "POST",
            "/api/v1/admin/reviews/r1/reply",
            Some(json!({ "reply": "Thank you" })),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, review) = get().await;
    assert_eq!(review["status"], "approved");
    assert_eq!(review["reply"], "Thank you");

    let (status, _) = site
        .call(
            Some(&editor),
            "DELETE",
            "/api/v1/admin/reviews/r1/reply",
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, review) = get().await;
    assert!(review["reply"].is_null());

    let (status, _) = site
        .call(Some(&editor), "GET", "/api/v1/admin/reviews/missing", None)
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn test_reviews_are_changed_in_bulk() {
    let site = site_with(|_| {}).await;
    site.add_review("r1", "beans", 5, "pending").await;
    site.add_review("r2", "beans", 1, "pending").await;
    let editor = site.session("editor").await;
    let bulk = |action: &'static str| {
        site.call(
            Some(&editor),
            "POST",
            "/api/v1/admin/reviews/bulk",
            Some(json!({ "action": action, "ids": ["r1", "r2"] })),
        )
    };

    for (action, expected) in [
        ("approve", "approved"),
        ("spam", "spam"),
        ("trash", "trash"),
        ("pending", "pending"),
    ] {
        let (status, body) = bulk(action).await;
        assert_eq!(status, StatusCode::OK, "{action}");
        assert_eq!(body["count"], 2, "{action}");
        let review = site.state.db.get_review("r2").await.unwrap().unwrap();
        assert_eq!(review.status, expected);
    }

    let (status, _) = bulk("publish").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, body) = bulk("delete").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["count"], 2);
    assert!(site.state.db.get_review("r1").await.unwrap().is_none());
}

#[tokio::test]
async fn test_review_moderation_settings_are_saved() {
    let site = site_with(|_| {}).await;
    let editor = site.session("editor").await;
    let path = "/api/v1/admin/reviews/settings";

    let changed = json!({ "require_approval": false, "auto_approve_known": true });
    let (status, saved) = site
        .call(Some(&editor), "PUT", path, Some(changed.clone()))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(saved, changed);
    let (status, reread) = site.call(Some(&editor), "GET", path, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(reread, changed);
}

#[tokio::test]
async fn test_a_review_records_the_language_of_the_url_it_was_sent_to() {
    let site = site_with(|config| {
        config.i18n.default_locale = "ja".to_string();
        config.i18n.locales = vec!["ja".to_string(), "en".to_string()];
    })
    .await;
    site.add_product("beans", "Beans").await;

    for (order, path, expected) in [
        ("o-source", "/api/v1/products/beans/reviews", ""),
        ("o-en", "/en/api/v1/products/beans/reviews", "en"),
    ] {
        let record = aegis_db::OrderRecord {
            id: order.to_string(),
            number: order.to_string(),
            status: "paid".to_string(),
            lines_json: json!([{
                "product_id": "beans", "slug": "beans", "title": "Beans",
                "unit_price": 1200, "quantity": 1, "line_total": 1200
            }])
            .to_string(),
            access_token_hash: hex::encode(<sha2::Sha256 as sha2::Digest>::digest(b"tok")),
            ..Default::default()
        };
        site.state
            .db
            .create_order(&record, &[])
            .await
            .unwrap()
            .unwrap();

        let (status, body) = site
            .call(
                None,
                "POST",
                path,
                Some(json!({
                    "order_id": order, "access_token": "tok", "rating": 5,
                    "title": "Great", "body": "Really good",
                    // 言語は URL で決まり、本文の値は使わない
                    "locale": "fr"
                })),
            )
            .await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        let review = site
            .state
            .db
            .get_review_by_order_product(order, "beans")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(review.locale, expected, "{path}");
    }
}
