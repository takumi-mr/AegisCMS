//! 見積もり・注文・在庫・決済（手動 / Stripe のモック）・期限切れの結合テスト（実際のルーターを通す）

use std::sync::{Arc, Mutex};

use aegis_core::{
    AuditAction, AuditOutcome, NotificationEvent, Notifier, OrderAdjustment, OrderContext,
    OrderStatusChange, PluginCapabilities, PluginManifest, Recipient,
};
use aegis_runtime::{AegisPlugin, PluginSupervisor};
use aegis_schema::SchemaDefinition;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::{json, Value};
use tower::ServiceExt;

use super::*;
use crate::audit::AuditContext;
use crate::config::AegisConfig;
use aegis_commerce::{stripe, CartItem};
use aegis_db::{ContentRecord, DatabaseAdapter};

fn product_schema() -> SchemaDefinition {
    serde_json::from_value(json!({
        "content_type": "product",
        "label": "Products",
        "fields": [
            { "name": "title", "type": "string", "required": true },
            { "name": "price", "type": "integer", "required": true },
            { "name": "price_usd", "type": "integer", "nullable": true },
            { "name": "price_eur", "type": "integer", "nullable": true },
            { "name": "stock", "type": "integer", "nullable": true },
            { "name": "sku", "type": "string", "nullable": true }
        ]
    }))
    .unwrap()
}

/// 送料 500 円（5,000 円以上で無料）とクーポン `SAVE10`（10% 引き）を加え、ついでに単価を
/// 書き換えようとする（無視されるはず）プラグイン。通知は `notifications` に記録する
struct ShopRulesPlugin {
    manifest: PluginManifest,
    notifications: Arc<Mutex<Vec<OrderStatusChange>>>,
}

#[async_trait::async_trait]
impl AegisPlugin for ShopRulesPlugin {
    fn manifest(&self) -> &PluginManifest {
        &self.manifest
    }

    async fn calculate_order(&self, mut ctx: OrderContext) -> aegis_core::Result<OrderContext> {
        if ctx.coupon_code.as_deref() == Some("BOGUS") {
            return Err(aegis_core::AegisError::PluginRejected(
                "This coupon is not valid".to_string(),
            ));
        }
        let shipping = if ctx.subtotal >= 5000 { 0 } else { 500 };
        ctx.adjustments.push(OrderAdjustment {
            kind: "shipping".to_string(),
            label: "Shipping".to_string(),
            amount: shipping,
            ..Default::default()
        });
        if ctx.coupon_code.as_deref() == Some("SAVE10") {
            ctx.adjustments.push(OrderAdjustment {
                kind: "discount".to_string(),
                label: "SAVE10".to_string(),
                amount: -(ctx.subtotal / 10),
                code: Some("SAVE10".to_string()),
                ..Default::default()
            });
        }
        // Prices are the host's: this must be ignored
        ctx.lines[0].unit_price = 1;
        ctx.total = 1;
        Ok(ctx)
    }

    async fn on_order_status_changed(&self, change: OrderStatusChange) -> aegis_core::Result<()> {
        self.notifications.lock().unwrap().push(change);
        Ok(())
    }
}

/// Records the notifications (emails) the shop asks for
#[derive(Default)]
struct RecordingNotifier {
    events: Mutex<Vec<NotificationEvent>>,
}

impl Notifier for RecordingNotifier {
    fn notify(&self, event: NotificationEvent) {
        self.events.lock().unwrap().push(event);
    }
}

struct Shop {
    state: Arc<AppState>,
    notifications: Arc<Mutex<Vec<OrderStatusChange>>>,
    mails: Arc<RecordingNotifier>,
    staff_token: String,
}

async fn shop(configure: impl FnOnce(&mut AegisConfig)) -> Shop {
    let mut config = AegisConfig::default();
    config.commerce.enabled = true;
    config.commerce.max_quantity_per_item = 5;
    configure(&mut config);
    let adapter = aegis_db::SqliteAdapter::connect("sqlite::memory:", 1)
        .await
        .unwrap();
    adapter.init().await.unwrap();
    shop_with_db(Arc::new(adapter), config).await
}

async fn shop_with_db(db: Arc<dyn aegis_db::DatabaseAdapter>, config: AegisConfig) -> Shop {
    let notifications = Arc::new(Mutex::new(Vec::new()));
    let mut supervisor = PluginSupervisor::new();
    supervisor.register(Arc::new(ShopRulesPlugin {
        manifest: PluginManifest {
            name: "shop-rules".to_string(),
            version: "1.0.0".to_string(),
            entrypoint: "plugin.wasm".to_string(),
            capabilities: PluginCapabilities {
                csp: None,
                render_page: None,
                inline_scripts: false,
                local_scripts: false,
                translate: None,
                embed: None,
                network: None,
                storage: None,
                hooks: vec![
                    "calculate-order".to_string(),
                    "on-order-status-changed".to_string(),
                ],
            },
            ..Default::default()
        },
        notifications: notifications.clone(),
    }));
    let state =
        crate::test_support::test_app_state_with_db(db, config, supervisor, vec![product_schema()])
            .await;
    let mails = Arc::new(RecordingNotifier::default());
    let mut deps = state.commerce_deps();
    deps.notifier = Some(mails.clone());
    let commerce = CommerceService::new(state.config.commerce.clone(), deps).unwrap();
    let state = state.with_commerce(commerce);
    let state = Arc::new(state);
    let schemas = state.schemas.read().await.clone();
    state
        .commerce
        .as_ref()
        .unwrap()
        .check_product_schema(&schemas)
        .unwrap();

    let schema = schemas["product"].clone();
    for (id, slug, price, stock, status) in [
        ("p-mug", "mug", 1200, Some(3), "published"),
        ("p-shirt", "shirt", 3000, None, "published"),
        ("p-draft", "secret", 100, Some(10), "draft"),
    ] {
        let mut fields = std::collections::HashMap::from([("price".to_string(), json!(price))]);
        if let Some(stock) = stock {
            fields.insert("stock".to_string(), json!(stock));
        }
        state
            .db
            .insert_content(
                &schema,
                &ContentRecord {
                    id: id.to_string(),
                    content_type: "product".to_string(),
                    title: slug.to_uppercase(),
                    slug: slug.to_string(),
                    status: status.to_string(),
                    blocks_json: "[]".to_string(),
                    author_id: None,
                    published_at: None,
                    unpublish_at: None,
                    created_at: "2026-10-22T00:00:00Z".to_string(),
                    updated_at: "2026-10-22T00:00:00Z".to_string(),
                    custom_fields: fields,
                    locale: String::new(),
                    source_id: None,
                    source_revision: None,
                },
            )
            .await
            .unwrap();
    }
    let staff = state
        .sessions
        .create_session("clerk", "editor", Default::default(), None)
        .await
        .unwrap();
    Shop {
        state,
        notifications,
        mails,
        staff_token: staff.id,
    }
}

impl Shop {
    async fn call(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
        token: Option<&str>,
    ) -> (StatusCode, Value) {
        let mut request = Request::builder().method(method).uri(path);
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
        self.send(request).await
    }

    async fn send(&self, request: Request<Body>) -> (StatusCode, Value) {
        let response = crate::app::router(&self.state.config, self.state.clone())
            .oneshot(request)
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

    async fn stock(&self, slug: &str) -> Option<i64> {
        let schema = self.state.schemas.read().await["product"].clone();
        let product = self
            .state
            .db
            .get_content(&schema, slug)
            .await
            .unwrap()
            .unwrap();
        product.custom_fields.get("stock").and_then(|v| v.as_i64())
    }

    async fn checkout(&self, items: Value) -> (StatusCode, Value) {
        self.call(
            "POST",
            "/api/v1/shop/checkout",
            Some(json!({
                "items": items,
                "email": "buyer@example.com",
                "name": "Buyer",
                "shipping_address": { "postal_code": "100-0001", "region": "Tokyo", "city": "Chiyoda", "line1": "1-1" }
            })),
            None,
        )
        .await
    }

    async fn set_status(&self, id: &str, status: &str) -> (StatusCode, Value) {
        self.call(
            "POST",
            &format!("/api/v1/orders/{}/status", id),
            Some(json!({ "status": status, "note": "by test" })),
            Some(&self.staff_token),
        )
        .await
    }

    async fn audit_actions(&self) -> Vec<(AuditAction, AuditOutcome)> {
        let mut events = self
            .state
            .db
            .query_audit_events(&aegis_core::AuditQuery {
                limit: 100,
                ..Default::default()
            })
            .await
            .unwrap();
        events.reverse();
        events
            .into_iter()
            .filter(|e| {
                matches!(
                    e.action,
                    AuditAction::OrderCreate | AuditAction::OrderUpdate
                )
            })
            .map(|e| (e.action, e.outcome))
            .collect()
    }

    /// The notifications sent so far: (kind, recipients, data)
    fn mails(&self) -> Vec<(String, Vec<&'static str>, Value)> {
        self.mails
            .events
            .lock()
            .unwrap()
            .iter()
            .map(|e| {
                let recipients = e
                    .recipients
                    .iter()
                    .map(|r| match r {
                        Recipient::Person { email, .. } => {
                            assert_eq!(email, "buyer@example.com");
                            "member"
                        }
                        Recipient::Staff => "staff",
                    })
                    .collect();
                (e.kind.clone(), recipients, e.data.clone())
            })
            .collect()
    }

    /// Waits for the notifications spawned in the background
    async fn notified(&self, count: usize) -> Vec<OrderStatusChange> {
        for _ in 0..100 {
            if self.notifications.lock().unwrap().len() >= count {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        self.notifications.lock().unwrap().clone()
    }
}

#[tokio::test]
async fn test_quote_uses_server_prices_and_plugin_adjustments() {
    let shop = shop(|_| {}).await;
    let (status, quote) = shop
        .call(
            "POST",
            "/api/v1/shop/quote",
            Some(json!({ "items": [
                { "product": "mug", "quantity": 2 },
                { "product": "p-shirt", "quantity": 1 },
                { "product": "mug", "quantity": 1 }
            ], "coupon_code": "SAVE10" })),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{}", quote);
    // The two mug rows are merged; the plugin's unit price change is ignored
    assert_eq!(quote["lines"][0]["quantity"], 3);
    assert_eq!(quote["lines"][0]["unit_price"], 1200);
    assert_eq!(quote["subtotal"], 6600);
    assert_eq!(
        quote["adjustments"][0]["amount"], 0,
        "free shipping over 5,000"
    );
    assert_eq!(quote["adjustments"][1]["amount"], -660);
    assert_eq!(quote["adjustments"][1]["source"], "shop-rules");
    assert_eq!(quote["total"], 5940);

    let (status, body) = shop
        .call(
            "POST",
            "/api/v1/shop/quote",
            Some(json!({ "items": [{ "product": "mug", "quantity": 1 }], "coupon_code": "BOGUS" })),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body["error"].as_str().unwrap().contains("not valid"));

    for (items, expected) in [
        (
            json!([{ "product": "secret", "quantity": 1 }]),
            StatusCode::NOT_FOUND,
        ),
        (
            json!([{ "product": "mug", "quantity": 4 }]),
            StatusCode::CONFLICT,
        ),
        (
            json!([{ "product": "shirt", "quantity": 6 }]),
            StatusCode::BAD_REQUEST,
        ),
        (
            json!([{ "product": "shirt", "quantity": 0 }]),
            StatusCode::BAD_REQUEST,
        ),
        (json!([]), StatusCode::BAD_REQUEST),
    ] {
        let (status, body) = shop
            .call(
                "POST",
                "/api/v1/shop/quote",
                Some(json!({ "items": items })),
                None,
            )
            .await;
        assert_eq!(status, expected, "{} -> {}", items, body);
    }
}

#[tokio::test]
async fn test_manual_checkout_reserves_stock_and_follows_the_status_flow() {
    let shop = shop(|_| {}).await;
    let (status, created) = shop
        .checkout(
            json!([{ "product": "mug", "quantity": 2 }, { "product": "shirt", "quantity": 1 }]),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{}", created);
    let id = created["order"]["id"].as_str().unwrap().to_string();
    let token = created["token"].as_str().unwrap().to_string();
    assert_eq!(created["order"]["status"], "pending_payment");
    assert_eq!(created["order"]["total"], 5400);
    assert_eq!(created["redirect_url"], Value::Null);
    assert_eq!(
        created["order_url"],
        format!("/orders/{}?token={}", id, token)
    );
    assert!(created["order"]["payment_instructions"].is_string());
    assert_eq!(shop.stock("mug").await, Some(1));
    assert_eq!(
        shop.stock("shirt").await,
        None,
        "unlimited stock stays unlimited"
    );

    // Not enough left for another two
    let (status, body) = shop
        .checkout(json!([{ "product": "mug", "quantity": 2 }]))
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["product_id"], "p-mug");
    assert_eq!(shop.stock("mug").await, Some(1));

    // The member's view needs the token
    let (status, _) = shop
        .call(
            "GET",
            &format!("/api/v1/shop/orders/{}?token=wrong", id),
            None,
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, view) = shop
        .call(
            "GET",
            &format!("/api/v1/shop/orders/{}?token={}", id, token),
            None,
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(view["number"], created["order"]["number"]);
    assert!(view.get("customer_email").is_none());

    // Staff: listing needs a session; the manual payment can be confirmed by hand
    let (status, _) = shop.call("GET", "/api/v1/orders", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (_, list) = shop
        .call(
            "GET",
            "/api/v1/orders?status=pending_payment",
            None,
            Some(&shop.staff_token),
        )
        .await;
    assert_eq!(list["total"], 1);
    assert_eq!(list["orders"][0]["customer_email"], "buyer@example.com");
    assert_eq!(list["orders"][0]["can_mark_paid"], true);

    assert_eq!(
        shop.set_status(&id, "shipped").await.0,
        StatusCode::CONFLICT
    );
    let (status, paid) = shop.set_status(&id, "paid").await;
    assert_eq!(status, StatusCode::OK, "{}", paid);
    assert!(paid["paid_at"].is_string());
    assert_eq!(shop.set_status(&id, "shipped").await.0, StatusCode::OK);
    // Shipped orders are not cancelled (stock is not returned)
    assert_eq!(
        shop.set_status(&id, "cancelled").await.0,
        StatusCode::CONFLICT
    );
    assert_eq!(shop.set_status(&id, "completed").await.0, StatusCode::OK);
    assert_eq!(shop.stock("mug").await, Some(1));

    let changes: Vec<_> = shop
        .notified(4)
        .await
        .iter()
        .map(|c| {
            (
                c.from_status.map(|s| s.as_str()),
                c.to_status.unwrap().as_str(),
            )
        })
        .collect();
    assert_eq!(
        changes,
        vec![
            (None, "pending_payment"),
            (Some("pending_payment"), "paid"),
            (Some("paid"), "shipped"),
            (Some("shipped"), "completed"),
        ]
    );

    // Emails: the order with how to pay (member and staff), then payment and shipping
    let mails = shop.mails();
    let kinds: Vec<_> = mails
        .iter()
        .map(|(k, r, _)| (k.as_str(), r.clone()))
        .collect();
    assert_eq!(
        kinds,
        vec![
            ("order.placed", vec!["member", "staff"]),
            ("order.paid", vec!["member"]),
            ("order.shipped", vec!["member"]),
        ]
    );
    let placed = &mails[0].2;
    assert_eq!(placed["order"]["number"], created["order"]["number"]);
    assert_eq!(placed["order"]["status"], "pending_payment");
    assert_eq!(placed["order"]["total"], 5400);
    assert_eq!(placed["order"]["lines"].as_array().unwrap().len(), 2);
    assert!(placed["order_url"]
        .as_str()
        .unwrap()
        .ends_with(&format!("/orders/{}?token={}", id, token)));
    assert!(placed["payment_instructions"].is_string());
    assert_eq!(mails[2].2["order"]["note"], "by test");
    assert_eq!(
        shop.audit_actions().await,
        vec![
            (AuditAction::OrderCreate, AuditOutcome::Success),
            (AuditAction::OrderUpdate, AuditOutcome::Success),
            (AuditAction::OrderUpdate, AuditOutcome::Success),
            (AuditAction::OrderUpdate, AuditOutcome::Success),
        ]
    );
}

#[tokio::test]
async fn test_cancel_and_expiry_return_stock() {
    let shop = shop(|_| {}).await;
    let (_, first) = shop
        .checkout(json!([{ "product": "mug", "quantity": 1 }]))
        .await;
    let (_, second) = shop
        .checkout(json!([{ "product": "mug", "quantity": 2 }]))
        .await;
    assert_eq!(shop.stock("mug").await, Some(0));

    let first_id = first["order"]["id"].as_str().unwrap();
    assert_eq!(
        shop.set_status(first_id, "cancelled").await.0,
        StatusCode::OK
    );
    assert_eq!(shop.stock("mug").await, Some(1));
    // A second cancel is a conflict, and does not return the stock twice
    assert_eq!(
        shop.set_status(first_id, "cancelled").await.0,
        StatusCode::CONFLICT
    );
    assert_eq!(shop.stock("mug").await, Some(1));

    // Push the second order's deadline into the past, then run the expiry task once
    let second_id = second["order"]["id"].as_str().unwrap();
    shop.state
        .db
        .set_order_payment(second_id, "manual-ref", Some("2000-01-01T00:00:00Z"))
        .await
        .unwrap();
    let commerce = shop.state.commerce.clone().unwrap();
    assert_eq!(commerce.expire_orders().await.unwrap(), 1);
    assert_eq!(commerce.expire_orders().await.unwrap(), 0);
    assert_eq!(shop.stock("mug").await, Some(3));
    let order = shop.state.db.get_order(second_id).await.unwrap().unwrap();
    assert_eq!(order.status, "cancelled");

    let cancelled: Vec<_> = shop
        .mails()
        .into_iter()
        .filter(|(kind, _, _)| kind == "order.cancelled")
        .collect();
    assert_eq!(cancelled.len(), 2);
    assert_eq!(cancelled[0].1, vec!["member", "staff"]);
    assert_eq!(cancelled[0].2["reason"], "admin");
    assert_eq!(cancelled[0].2["was_paid"], false);
    assert_eq!(cancelled[1].2["reason"], "expired");
}

#[tokio::test]
async fn test_checkout_validation_and_rate_limit() {
    let shop = shop(|config| config.commerce.max_orders_per_ip_per_hour = 2).await;
    let (status, _) = shop
        .call(
            "POST",
            "/api/v1/shop/checkout",
            Some(json!({ "items": [{ "product": "shirt", "quantity": 1 }], "email": "not-an-email", "name": "x" })),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let checkout_from = |ip: &'static str| {
        let request = Request::post("/api/v1/shop/checkout")
            .header("content-type", "application/json")
            .extension(axum::extract::ConnectInfo(std::net::SocketAddr::from((
                ip.parse::<std::net::Ipv4Addr>().unwrap(),
                4000,
            ))))
            .body(Body::from(
                json!({ "items": [{ "product": "shirt", "quantity": 1 }], "email": "a@example.com", "name": "A" })
                    .to_string(),
            ))
            .unwrap();
        shop.send(request)
    };
    assert_eq!(checkout_from("203.0.113.9").await.0, StatusCode::CREATED);
    assert_eq!(checkout_from("203.0.113.9").await.0, StatusCode::CREATED);
    assert_eq!(
        checkout_from("203.0.113.9").await.0,
        StatusCode::TOO_MANY_REQUESTS
    );
    assert_eq!(checkout_from("198.51.100.1").await.0, StatusCode::CREATED);
}

/// Stripe API のモック（Checkout Session の作成だけ）。受け取ったフォームを記録する
async fn mock_stripe() -> (String, Arc<Mutex<Vec<String>>>) {
    let forms = Arc::new(Mutex::new(Vec::new()));
    let recorded = forms.clone();
    let app = axum::Router::new().route(
        "/v1/checkout/sessions",
        axum::routing::post(move |headers: axum::http::HeaderMap, body: String| {
            let recorded = recorded.clone();
            async move {
                assert_eq!(headers["authorization"], "Bearer sk_test_mock");
                let mut forms = recorded.lock().unwrap();
                forms.push(body);
                let id = format!("cs_test_{}", forms.len());
                axum::Json(
                    json!({ "id": id, "url": format!("https://checkout.stripe.test/{}", id) }),
                )
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{}", address), forms)
}

#[tokio::test]
async fn test_stripe_checkout_and_webhooks() {
    let (api_base, forms) = mock_stripe().await;
    let shop = shop(|config| {
        config.commerce.provider = PaymentProviderKind::Stripe;
        config.commerce.public_url = "https://shop.example.com".to_string();
        config.commerce.stripe.secret_key = "sk_test_mock".to_string();
        config.commerce.stripe.webhook_secret = "whsec_mock".to_string();
        config.commerce.stripe.api_base = api_base;
    })
    .await;

    let (status, created) = shop
        .checkout(json!([{ "product": "mug", "quantity": 2 }]))
        .await;
    assert_eq!(status, StatusCode::CREATED, "{}", created);
    let id = created["order"]["id"].as_str().unwrap().to_string();
    let token = created["token"].as_str().unwrap();
    assert_eq!(
        created["redirect_url"],
        "https://checkout.stripe.test/cs_test_1"
    );
    let form = forms.lock().unwrap()[0].clone();
    assert!(
        form.contains(&format!("client_reference_id={}", id)),
        "{}",
        form
    );
    assert!(
        form.contains("line_items%5B0%5D%5Bprice_data%5D%5Bunit_amount%5D=1200"),
        "{}",
        form
    );
    assert!(form.contains(&format!(
        "success_url=https%3A%2F%2Fshop.example.com%2Forders%2F{}%3Ftoken%3D{}",
        id, token
    )));
    assert_eq!(shop.stock("mug").await, Some(1));

    // Stripe orders are confirmed by the webhook only
    let (_, detail) = shop
        .call(
            "GET",
            &format!("/api/v1/orders/{}", id),
            None,
            Some(&shop.staff_token),
        )
        .await;
    assert_eq!(detail["can_mark_paid"], false);
    assert_eq!(detail["payment_ref"], "cs_test_1");
    assert_eq!(shop.set_status(&id, "paid").await.0, StatusCode::CONFLICT);

    let webhook = |event: Value, secret: &str| {
        let body = event.to_string();
        let signature = stripe::sign_webhook_payload(
            secret,
            body.as_bytes(),
            jiff::Timestamp::now().as_second(),
        );
        let request = Request::post("/api/v1/shop/webhooks/stripe")
            .header("stripe-signature", signature)
            .body(Body::from(body))
            .unwrap();
        shop.send(request)
    };
    let session_event = |kind: &str, session: &str, amount: i64| {
        json!({
            "id": format!("evt_{}", kind),
            "type": kind,
            "data": { "object": {
                "id": session,
                "client_reference_id": id,
                "payment_status": "paid",
                "amount_total": amount,
                "currency": "jpy"
            }}
        })
    };

    // Forged signature, wrong amount and another session are all ignored
    let (status, _) = webhook(
        session_event("checkout.session.completed", "cs_test_1", 2900),
        "whsec_forged",
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = webhook(
        session_event("checkout.session.completed", "cs_test_1", 1),
        "whsec_mock",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = webhook(
        session_event("checkout.session.completed", "cs_other", 2900),
        "whsec_mock",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        shop.state.db.get_order(&id).await.unwrap().unwrap().status,
        "pending_payment"
    );

    // 2 × 1,200 + 500 shipping
    let (status, _) = webhook(
        session_event("checkout.session.completed", "cs_test_1", 2900),
        "whsec_mock",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    // A duplicate delivery changes nothing
    let (status, _) = webhook(
        session_event("checkout.session.completed", "cs_test_1", 2900),
        "whsec_mock",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let order = shop.state.db.get_order(&id).await.unwrap().unwrap();
    assert_eq!(order.status, "paid");

    // An unpaid session that expires returns its stock
    let (_, second) = shop
        .checkout(json!([{ "product": "mug", "quantity": 1 }]))
        .await;
    let second_id = second["order"]["id"].as_str().unwrap().to_string();
    assert_eq!(shop.stock("mug").await, Some(0));
    let expired = json!({
        "id": "evt_expired",
        "type": "checkout.session.expired",
        "data": { "object": { "id": "cs_test_2", "client_reference_id": second_id, "payment_status": "unpaid" } }
    });
    assert_eq!(webhook(expired, "whsec_mock").await.0, StatusCode::OK);
    assert_eq!(shop.stock("mug").await, Some(1));

    // Card payments: the order is announced once it is paid, and an abandoned checkout is not
    let mails = shop.mails();
    assert_eq!(mails.len(), 1, "{:?}", mails);
    assert_eq!(mails[0].0, "order.placed");
    assert_eq!(mails[0].1, vec!["member", "staff"]);
    assert_eq!(mails[0].2["order"]["status"], "paid");
    assert!(mails[0].2.get("order_url").is_none());

    assert_eq!(
        shop.audit_actions().await,
        vec![
            (AuditAction::OrderCreate, AuditOutcome::Success),
            // the amount mismatch
            (AuditAction::OrderUpdate, AuditOutcome::Failure),
            (AuditAction::OrderUpdate, AuditOutcome::Success),
            (AuditAction::OrderCreate, AuditOutcome::Success),
            (AuditAction::OrderUpdate, AuditOutcome::Success),
        ]
    );
}

#[tokio::test]
async fn test_failed_payment_start_cancels_the_order() {
    let shop = shop(|config| {
        config.commerce.provider = PaymentProviderKind::Stripe;
        config.commerce.stripe.secret_key = "sk_test_mock".to_string();
        config.commerce.stripe.webhook_secret = "whsec_mock".to_string();
        // Nothing listens here
        config.commerce.stripe.api_base = "http://127.0.0.1:9".to_string();
    })
    .await;
    let (status, _) = shop
        .checkout(json!([{ "product": "mug", "quantity": 3 }]))
        .await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert_eq!(shop.stock("mug").await, Some(3));
}

#[tokio::test]
async fn test_storefront_pages_render() {
    let shop = shop(|_| {}).await;
    let page = |path: &'static str| {
        let request = Request::get(path).body(Body::empty()).unwrap();
        let router = crate::app::router(&shop.state.config, shop.state.clone());
        async move {
            let response = router.oneshot(request).await.unwrap();
            let status = response.status();
            let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap();
            (status, String::from_utf8(bytes.to_vec()).unwrap())
        }
    };
    let (status, html) = page("/products").await;
    assert_eq!(status, StatusCode::OK);
    assert!(html.contains("¥1,200"), "{}", html);
    assert!(!html.contains("SECRET"), "drafts are not listed");
    let (status, html) = page("/products/mug").await;
    assert_eq!(status, StatusCode::OK);
    assert!(html.contains("data-cms-add-to-cart"));
    assert!(html.contains("data-product-id=\"p-mug\""));
    assert!(html.contains("Only 3 left"));
    assert_eq!(page("/products/secret").await.0, StatusCode::NOT_FOUND);
    let (status, html) = page("/cart").await;
    assert_eq!(status, StatusCode::OK);
    assert!(html.contains("id=\"cms-cart\""));
    // Attribute values are HTML-escaped (`/` → `&#x2f;`); browsers decode them
    assert!(html
        .replace("&#x2f;", "/")
        .contains("data-api=\"/api/v1/shop\""));
    let (status, script) = page("/shop/cart.js").await;
    assert_eq!(status, StatusCode::OK);
    assert!(script.contains("cms_cart_v1"));
}

#[tokio::test]
async fn test_storefront_pages_and_cart_script_follow_the_theme_locale() {
    let get = |shop: &Shop, path: &'static str| {
        let request = Request::get(path).body(Body::empty()).unwrap();
        let router = crate::app::router(&shop.state.config, shop.state.clone());
        async move {
            let response = router.oneshot(request).await.unwrap();
            assert_eq!(response.status(), StatusCode::OK, "{}", path);
            let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap();
            String::from_utf8(bytes.to_vec()).unwrap()
        }
    };

    // 既定は英語
    let en = shop(|_| {}).await;
    let cart = get(&en, "/cart").await;
    assert!(cart.contains(r#"<html lang="en">"#) && cart.contains("Loading your cart…"));
    let script = get(&en, "/shop/cart.js").await;
    assert!(
        script.starts_with("window.CMS_CART_I18N = {"),
        "{}",
        &script[..80]
    );
    assert!(
        script.contains(r#""added":"Added to cart ✓""#),
        "{}",
        &script[..400]
    );
    assert!(script.contains(r#""locale":"en""#));
    assert!(script.contains("cms_cart_v1"));

    // [theme].locale = "ja"
    let ja = shop(|config| config.theme.locale = "ja".to_string()).await;
    let cart = get(&ja, "/cart").await;
    assert!(cart.contains(r#"<html lang="ja">"#), "{}", cart);
    assert!(cart.contains("カートを読み込んでいます…"));
    assert!(!cart.contains("Loading your cart"));
    let products = get(&ja, "/products").await;
    assert!(products.contains("すべての商品") && products.contains("カート"));
    let script = get(&ja, "/shop/cart.js").await;
    assert!(
        script.contains(r#""added":"カートに追加しました ✓""#),
        "{}",
        &script[..400]
    );
    assert!(script.contains(r#""locale":"ja""#));
    assert!(script.contains(r#""status.paid":"お支払い済み""#));
    // 関数の本体は言語に依らず同じ
    assert!(script.ends_with(&*crate::namespace::rewrite(
        include_str!("../../assets/cart.js"),
        "cms"
    )));
}

#[tokio::test]
async fn test_storefront_pages_are_not_found_when_shop_is_disabled() {
    // The product schema exists, but `[commerce].enabled` is off, so there is no commerce service
    let state = Arc::new(
        crate::test_support::test_app_state(
            AegisConfig::default(),
            PluginSupervisor::new(),
            vec![product_schema()],
        )
        .await,
    );
    assert!(state.commerce.is_none());
    for path in [
        "/products",
        "/products/mug",
        "/cart",
        "/orders/o1",
        "/shop/cart.js",
    ] {
        let request = Request::get(path).body(Body::empty()).unwrap();
        let router = crate::app::router(&state.config, state.clone());
        let response = router.oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{}", path);
    }
}

/// Wasm plugins in the checkout (`test-plugins/test-shop`, `test-plugins/test-notify`) on the real
/// host: settings from `[plugins.settings]`, KV in the cache backend, a refusal shown to the buyer,
/// and the webhook on a local server (the manifest's allowed_domains pointed at 127.0.0.1)
#[tokio::test]
async fn test_wasm_plugins_in_checkout() {
    use aegis_runtime::{HostServices, WasmEngine, WasmPluginInstance};

    // Local webhook receiver
    let received = Arc::new(Mutex::new(Vec::<Value>::new()));
    let sink = received.clone();
    let app = axum::Router::new().route(
        "/hook",
        axum::routing::post(move |axum::Json(body): axum::Json<Value>| {
            let sink = sink.clone();
            async move {
                sink.lock().unwrap().push(body);
                "ok"
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let hook_url = format!("http://{}/hook", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let mut config = AegisConfig::default();
    config.commerce.enabled = true;
    config.plugins = toml::from_str(&format!(
        r#"
        enabled = ["test-shop", "test-notify"]
        [settings.test-shop]
        shipping_fee = 600
        coupon = "WELCOME:10%:1"
        [settings.test-notify]
        webhook_url = "{}"
        notify_on = "paid"
        "#,
        hook_url
    ))
    .unwrap();

    let cache = Arc::new(aegis_cache::MemoryCacheBackend::new());
    let services: Arc<dyn HostServices> = Arc::new(
        crate::plugin_host::ServerHostServices::new_unrestricted(cache, config.plugins.clone())
            .unwrap(),
    );
    let plugins_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test-plugins");
    let engine = WasmEngine::new().unwrap();
    let mut supervisor = PluginSupervisor::new();
    for name in ["test-shop", "test-notify"] {
        let dir = plugins_dir.join(name);
        let mut manifest = aegis_core::PluginManifest::from_json_with_defaults(
            &std::fs::read_to_string(dir.join("plugin.manifest.json")).unwrap(),
            &Default::default(),
        )
        .unwrap();
        if let Some(network) = manifest.capabilities.network.as_mut() {
            network.allowed_domains = vec!["127.0.0.1".to_string()];
        }
        let wasm = std::fs::read(dir.join("plugin.wasm")).unwrap();
        supervisor.register(Arc::new(
            WasmPluginInstance::from_bytes(engine.clone(), manifest, &wasm, services.clone())
                .unwrap(),
        ));
    }

    let state =
        crate::test_support::test_app_state(config, supervisor, vec![product_schema()]).await;
    let commerce =
        CommerceService::new(state.config.commerce.clone(), state.commerce_deps()).unwrap();
    let state = Arc::new(state.with_commerce(commerce));
    let schema = state.schemas.read().await["product"].clone();
    state
        .db
        .insert_content(
            &schema,
            &ContentRecord {
                id: "p-lamp".to_string(),
                content_type: "product".to_string(),
                title: "Lamp".to_string(),
                slug: "lamp".to_string(),
                status: "published".to_string(),
                blocks_json: "[]".to_string(),
                author_id: None,
                published_at: None,
                unpublish_at: None,
                created_at: "2026-10-22T00:00:00Z".to_string(),
                updated_at: "2026-10-22T00:00:00Z".to_string(),
                custom_fields: std::collections::HashMap::from([
                    ("price".to_string(), json!(4000)),
                    ("stock".to_string(), json!(10)),
                ]),
                locale: String::new(),
                source_id: None,
                source_revision: None,
            },
        )
        .await
        .unwrap();
    let commerce = state.commerce.clone().unwrap();
    let request = |coupon: Option<&str>| CartRequest {
        items: vec![CartItem {
            product: "lamp".to_string(),
            variant: None,
            quantity: 2,
        }],
        currency: None,
        email: "buyer@example.com".to_string(),
        name: "Buyer".to_string(),
        shipping_address: None,
        coupon_code: coupon.map(str::to_string),
        member_id: None,
        locale: String::new(),
    };

    // 8,000 - 10% + 600 shipping
    let quote = commerce.quote(&request(Some("welcome"))).await.unwrap();
    let adjustments: Vec<_> = quote
        .adjustments
        .iter()
        .map(|a| (a.label.as_str(), a.amount, a.source.as_str()))
        .collect();
    assert_eq!(
        adjustments,
        vec![
            ("Coupon WELCOME", -800, "test-shop"),
            ("Shipping", 600, "test-shop"),
        ]
    );
    assert_eq!(quote.total, 7800);
    match commerce.quote(&request(Some("NOPE"))).await {
        // The member sees the plugin's message without the plugin's name
        Err(CommerceError::Rejected(message)) => {
            assert_eq!(message, "Coupon code \"NOPE\" is not valid")
        }
        other => panic!("expected a refusal, got {:?}", other.map(|c| c.total)),
    }

    let audit = AuditContext::default();
    let placed = commerce
        .checkout(&audit, &request(Some("WELCOME")), None, |_, _| ReturnUrls {
            success_url: String::new(),
            cancel_url: String::new(),
        })
        .await
        .unwrap();
    commerce
        .transition(
            &audit,
            &placed.order,
            aegis_core::OrderStatus::Paid,
            None,
            "admin",
        )
        .await
        .unwrap();

    // test-notify posts the paid order; test-shop counts the coupon's use
    for _ in 0..200 {
        if !received.lock().unwrap().is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    let posted = received.lock().unwrap().clone();
    assert_eq!(posted.len(), 1, "only 'paid' is in notify_on");
    assert_eq!(posted[0]["status"], "paid");
    assert_eq!(posted[0]["total"], 7800);
    for _ in 0..200 {
        if services
            .kv_get("test_shop:coupon:WELCOME:uses")
            .await
            .unwrap()
            .is_some()
        {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    let error = commerce.quote(&request(Some("WELCOME"))).await.unwrap_err();
    assert!(error.to_string().contains("used up"), "{}", error);
}

async fn run_db_order_lifecycle_verification(shop: Shop) {
    // 1. 見積もり計算 (POST /api/v1/shop/quote) - mug x 2
    let (status, quote) = shop
        .call(
            "POST",
            "/api/v1/shop/quote",
            Some(json!({ "items": [{"product": "mug", "quantity": 2}] })),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(quote["subtotal"], 2400);
    assert_eq!(quote["total"], 2900); // 2400 + 500 shipping

    // 2. チェックアウト (POST /api/v1/shop/checkout) - mug x 2 (stock 3 -> 1)
    assert_eq!(shop.stock("mug").await, Some(3));
    let (status, checkout) = shop
        .call(
            "POST",
            "/api/v1/shop/checkout",
            Some(json!({
                "items": [{"product": "mug", "quantity": 2}],
                "email": "member@example.com",
                "name": "Member",
                "payment_provider": "manual"
            })),
            None,
        )
        .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "Checkout response: {:?}",
        checkout
    );
    let order_id = checkout["order"]["id"].as_str().unwrap().to_string();
    let access_token = checkout["token"].as_str().unwrap().to_string();
    assert_eq!(shop.stock("mug").await, Some(1));

    // 3. 在庫不足 409 Conflict - 残 1 なのに 2 注文
    let (status, _fail) = shop
        .call(
            "POST",
            "/api/v1/shop/checkout",
            Some(json!({
                "items": [{"product": "mug", "quantity": 2}],
                "email": "another@example.com",
                "name": "Another",
                "payment_provider": "manual"
            })),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(shop.stock("mug").await, Some(1));

    // 4. 顧客による注文確認ページ取得
    let (status, order) = shop
        .call(
            "GET",
            &format!("/api/v1/shop/orders/{}?token={}", order_id, access_token),
            None,
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(order["id"], order_id);
    assert_eq!(order["status"], "pending_payment");

    // 5. スタッフによる注文一覧取得 (GET /api/v1/orders)
    let (status, page) = shop
        .call("GET", "/api/v1/orders", None, Some(&shop.staff_token))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(page["total"], 1);
    assert_eq!(page["orders"][0]["id"], order_id);

    // 6. スタッフによる注文詳細取得 (GET /api/v1/orders/{id})
    let (status, detail) = shop
        .call(
            "GET",
            &format!("/api/v1/orders/{}", order_id),
            None,
            Some(&shop.staff_token),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail["id"], order_id);
    assert_eq!(detail["status"], "pending_payment");

    // 7. スタッフによるキャンセルと在庫返却 (POST /api/v1/orders/{id}/status, stock 1 -> 3)
    let (status, cancel) = shop
        .call(
            "POST",
            &format!("/api/v1/orders/{}/status", order_id),
            Some(json!({
                "status": "cancelled",
                "note": "Restocking test"
            })),
            Some(&shop.staff_token),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "Cancel res: {:?}", cancel);
    assert_eq!(cancel["status"], "cancelled");
    assert_eq!(
        shop.stock("mug").await,
        Some(3),
        "Mug stock must be restored to 3 after cancellation"
    );
}

fn is_port_reachable(host_port: &str) -> bool {
    let Ok(addr) = host_port.parse() else {
        return false;
    };
    std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(150)).is_ok()
}

async fn connect_postgres_with_retry(url: &str) -> Option<aegis_db::PostgresAdapter> {
    for _ in 0..6 {
        if let Ok(adapter) = aegis_db::PostgresAdapter::connect(url, 5).await {
            return Some(adapter);
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
    None
}

async fn connect_mysql_with_retry(url: &str) -> Option<aegis_db::MySqlAdapter> {
    for _ in 0..6 {
        if let Ok(adapter) = aegis_db::MySqlAdapter::connect(url, 5).await {
            return Some(adapter);
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
    None
}

#[tokio::test]
async fn test_postgres_order_and_stock_e2e() {
    let _db_lock = crate::test_support::POSTGRES_TEST_LOCK.lock().await;
    let custom_url = std::env::var("POSTGRES_URL").ok();
    if custom_url.is_none() && !is_port_reachable("127.0.0.1:5432") {
        eprintln!("Skipping PostgreSQL test: 127.0.0.1:5432 is not reachable (start with task docker:dbs:up)");
        return;
    }
    let url = custom_url
        .unwrap_or_else(|| "postgres://aegis:password@127.0.0.1:5432/aegis_test".to_string());
    let adapter = match connect_postgres_with_retry(&url).await {
        Some(a) => a,
        None => {
            eprintln!("Skipping PostgreSQL test: failed to connect after retry");
            return;
        }
    };
    // 消したテーブルを `init` が作り直せるように、適用済みの手順の記録と全テーブルを消す
    aegis_db::test_support::cleanup_postgres(&adapter)
        .await
        .expect("cleanup postgres");
    if let Err(e) = adapter.init().await {
        eprintln!("Skipping PostgreSQL test: init failed: {}", e);
        return;
    }
    let mut config = AegisConfig::default();
    config.commerce.enabled = true;
    config.commerce.max_quantity_per_item = 5;
    let shop = shop_with_db(Arc::new(adapter), config).await;
    run_db_order_lifecycle_verification(shop).await;
}

#[tokio::test]
async fn test_mysql_order_and_stock_e2e() {
    let _db_lock = crate::test_support::MYSQL_TEST_LOCK.lock().await;
    let custom_url = std::env::var("MYSQL_URL").ok();
    if custom_url.is_none() && !is_port_reachable("127.0.0.1:3306") {
        eprintln!(
            "Skipping MySQL test: 127.0.0.1:3306 is not reachable (start with task docker:dbs:up)"
        );
        return;
    }
    let url = custom_url
        .unwrap_or_else(|| "mysql://aegis:password@127.0.0.1:3306/aegis_test".to_string());
    let adapter = match connect_mysql_with_retry(&url).await {
        Some(a) => a,
        None => {
            eprintln!("Skipping MySQL test: failed to connect after retry");
            return;
        }
    };
    // 消したテーブルを `init` が作り直せるように、適用済みの手順の記録と全テーブルを消す
    aegis_db::test_support::cleanup_mysql(&adapter)
        .await
        .expect("cleanup mysql");
    if let Err(e) = adapter.init().await {
        eprintln!("Skipping MySQL test: init failed: {}", e);
        return;
    }
    let mut config = AegisConfig::default();
    config.commerce.enabled = true;
    config.commerce.max_quantity_per_item = 5;
    let shop = shop_with_db(Arc::new(adapter), config).await;
    run_db_order_lifecycle_verification(shop).await;
}

#[tokio::test]
async fn test_order_refund_api_e2e() {
    let shop = shop(|_| {}).await;

    // 1. チェックアウト (p-mug 1200円 x 2 + 送料 500円 = 2900円、在庫 3 -> 1)
    let (status, body) = shop
        .call(
            "POST",
            "/api/v1/shop/checkout",
            Some(json!({
                "items": [{ "product": "mug", "quantity": 2 }],
                "email": "member@example.com",
                "name": "Member",
            })),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    let order_id = body["order"]["id"].as_str().unwrap().to_string();

    // 2. 未払い注文の返金は 409
    let (status, err) = shop
        .call(
            "POST",
            &format!("/api/v1/orders/{}/refund", order_id),
            Some(json!({ "amount": 1000 })),
            Some(&shop.staff_token),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(err["error"].as_str().unwrap().contains("unpaid"));

    // 3. スタッフにより支払い済みにマーク
    let (status, _) = shop
        .call(
            "POST",
            &format!("/api/v1/orders/{}/status", order_id),
            Some(json!({ "status": "paid" })),
            Some(&shop.staff_token),
        )
        .await;
    assert_eq!(status, StatusCode::OK);

    // 4. 部分返金 (1000円返金、在庫は戻さない)
    let (status, res) = shop
        .call(
            "POST",
            &format!("/api/v1/orders/{}/refund", order_id),
            Some(json!({
                "amount": 1000,
                "reason": "Member changed mind on 1 item",
                "restock": false,
            })),
            Some(&shop.staff_token),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(res["status"], "paid");
    assert_eq!(res["refunded_amount"], 1000);
    assert_eq!(res["can_refund"], true);
    let refunds = res["refunds"].as_array().unwrap();
    assert_eq!(refunds.len(), 1);
    assert_eq!(refunds[0]["amount"], 1000);
    assert_eq!(refunds[0]["reason"], "Member changed mind on 1 item");

    // 在庫は 1 のまま
    let (status, schema_body) = shop
        .call(
            "GET",
            "/api/v1/contents/product/p-mug",
            None,
            Some(&shop.staff_token),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(schema_body["fields"]["stock"], 1);

    // 5. 残り全額返金 (amount 省略で残り 1900 円全額返金、在庫を 2 個戻す)
    let (status, res2) = shop
        .call(
            "POST",
            &format!("/api/v1/orders/{}/refund", order_id),
            Some(json!({
                "reason": "Complete cancellation",
                "restock": true,
            })),
            Some(&shop.staff_token),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(res2["status"], "refunded");
    assert_eq!(res2["refunded_amount"], 2900);
    assert_eq!(res2["can_refund"], false); // 全額返金されたため返金不可
    let refunds2 = res2["refunds"].as_array().unwrap();
    assert_eq!(refunds2.len(), 2);
    assert_eq!(refunds2[1]["amount"], 1900);

    // 在庫が 1 -> 3 に戻っていることを確認
    let (status, schema_body2) = shop
        .call(
            "GET",
            "/api/v1/contents/product/p-mug",
            None,
            Some(&shop.staff_token),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(schema_body2["fields"]["stock"], 3);

    // 6. 全額返金済みの注文に対する再返金は 409
    let (status, err2) = shop
        .call(
            "POST",
            &format!("/api/v1/orders/{}/refund", order_id),
            Some(json!({ "amount": 100 })),
            Some(&shop.staff_token),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(err2["error"]
        .as_str()
        .unwrap()
        .contains("already fully refunded"));
}

/// 注文を作って支払い済みにし、order_id を返す（p-mug x 2、在庫 3 -> 1）
async fn paid_mug_order(shop: &Shop) -> String {
    let (status, body) = shop
        .call(
            "POST",
            "/api/v1/shop/checkout",
            Some(json!({
                "items": [{ "product": "mug", "quantity": 2 }],
                "email": "member@example.com",
                "name": "Member",
            })),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    let order_id = body["order"]["id"].as_str().unwrap().to_string();
    let (status, _) = shop
        .call(
            "POST",
            &format!("/api/v1/orders/{}/status", order_id),
            Some(json!({ "status": "paid" })),
            Some(&shop.staff_token),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    order_id
}

async fn mug_stock(shop: &Shop) -> serde_json::Value {
    let (status, body) = shop
        .call(
            "GET",
            "/api/v1/contents/product/p-mug",
            None,
            Some(&shop.staff_token),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    body["fields"]["stock"].clone()
}

#[tokio::test]
async fn test_refund_of_cancelled_order_does_not_restock_twice() {
    let shop = shop(|_| {}).await;
    let order_id = paid_mug_order(&shop).await;
    assert_eq!(mug_stock(&shop).await, 1);

    // 取り消しで在庫が 3 に戻る
    let (status, _) = shop
        .call(
            "POST",
            &format!("/api/v1/orders/{}/status", order_id),
            Some(json!({ "status": "cancelled" })),
            Some(&shop.staff_token),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(mug_stock(&shop).await, 3);

    // 取り消し済みの注文を restock: true で返金しても在庫は 3 のまま
    let (status, res) = shop
        .call(
            "POST",
            &format!("/api/v1/orders/{}/refund", order_id),
            Some(json!({ "restock": true })),
            Some(&shop.staff_token),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(res["status"], "refunded");
    assert_eq!(mug_stock(&shop).await, 3);
}

#[tokio::test]
async fn test_repeated_partial_refunds_restock_only_once() {
    let shop = shop(|_| {}).await;
    let order_id = paid_mug_order(&shop).await;

    for amount in [1000, 500] {
        let (status, _) = shop
            .call(
                "POST",
                &format!("/api/v1/orders/{}/refund", order_id),
                Some(json!({ "amount": amount, "restock": true })),
                Some(&shop.staff_token),
            )
            .await;
        assert_eq!(status, StatusCode::OK);
    }
    // 1 回目だけ在庫を 2 個戻す（1 -> 3）。2 回目では戻さない
    assert_eq!(mug_stock(&shop).await, 3);
}

#[tokio::test]
async fn test_product_variant_crud_and_checkout_flow() {
    let shop = shop(|_| {}).await;

    // 1. バリエーション作成 (Red / S)
    let (status, var1) = shop
        .call(
            "POST",
            "/api/v1/contents/product/p-shirt/variants",
            Some(json!({
                "id": "var-red-s",
                "title": "Red / Small",
                "sku": "TSH-RED-S",
                "price_override": 2500,
                "stock": 5,
                "attributes": { "color": "Red", "size": "S" },
                "position": 1
            })),
            Some(&shop.staff_token),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(var1["id"], "var-red-s");
    assert_eq!(var1["title"], "Red / Small");
    assert_eq!(var1["price_override"], 2500);
    assert_eq!(var1["stock"], 5);

    // 2. バリエーション作成 (Blue / L: 価格上書きなし、親の 3000 円を継承)
    let (status, var2) = shop
        .call(
            "POST",
            "/api/v1/contents/product/p-shirt/variants",
            Some(json!({
                "id": "var-blue-l",
                "title": "Blue / Large",
                "sku": "TSH-BLU-L",
                "price_override": null,
                "stock": 3,
                "attributes": { "color": "Blue", "size": "L" },
                "position": 2
            })),
            Some(&shop.staff_token),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(var2["id"], "var-blue-l");

    // 3. 管理者向け一覧取得
    let (status, list) = shop
        .call(
            "GET",
            "/api/v1/contents/product/p-shirt/variants",
            None,
            Some(&shop.staff_token),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let items = list.as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["id"], "var-red-s");
    assert_eq!(items[1]["id"], "var-blue-l");

    // 4. 公開ショップ向け一覧取得（slug でのアクセス）
    let (status, pub_list) = shop
        .call("GET", "/api/v1/shop/products/shirt/variants", None, None)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(pub_list.as_array().unwrap().len(), 2);

    // 5. バリエーション付き商品の見積もり (Red/S x 2: 2500 x 2 = 5000, Blue/L x 1: 3000 x 1 = 3000)
    let (status, quote) = shop
        .call(
            "POST",
            "/api/v1/shop/quote",
            Some(json!({
                "items": [
                    { "product": "p-shirt", "variant": "var-red-s", "quantity": 2 },
                    { "product": "p-shirt", "variant": "var-blue-l", "quantity": 1 }
                ]
            })),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(quote["subtotal"], 8000);
    assert_eq!(quote["total"], 8000);
    let lines = quote["lines"].as_array().unwrap();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0]["variant_id"], "var-red-s");
    assert_eq!(lines[0]["variant_title"], "Red / Small");
    assert_eq!(lines[0]["unit_price"], 2500);
    assert_eq!(lines[1]["variant_id"], "var-blue-l");
    assert_eq!(lines[1]["variant_title"], "Blue / Large");
    assert_eq!(lines[1]["unit_price"], 3000);

    // 6. チェックアウトと在庫引き当て確認
    let (status, checkout) = shop
        .call(
            "POST",
            "/api/v1/shop/checkout",
            Some(json!({
                "items": [
                    { "product": "p-shirt", "variant": "var-red-s", "quantity": 2 }
                ],
                "email": "buyer-var@example.com",
                "name": "Variant Member"
            })),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    let order_id = checkout["order"]["id"].as_str().unwrap();

    // Red/S の在庫が 5 -> 3 に減っていること
    let (status, list_after) = shop
        .call(
            "GET",
            "/api/v1/contents/product/p-shirt/variants",
            None,
            Some(&shop.staff_token),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list_after.as_array().unwrap()[0]["stock"], 3);

    // 7. 注文キャンセルによるバリエーション在庫復帰
    let (status, _) = shop
        .call(
            "POST",
            &format!("/api/v1/orders/{}/status", order_id),
            Some(json!({ "status": "cancelled" })),
            Some(&shop.staff_token),
        )
        .await;
    assert_eq!(status, StatusCode::OK);

    let (status, list_restocked) = shop
        .call(
            "GET",
            "/api/v1/contents/product/p-shirt/variants",
            None,
            Some(&shop.staff_token),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list_restocked.as_array().unwrap()[0]["stock"], 5);

    // 8. バリエーション削除
    let (status, _) = shop
        .call(
            "DELETE",
            "/api/v1/contents/product/p-shirt/variants/var-blue-l",
            None,
            Some(&shop.staff_token),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, list_deleted) = shop
        .call(
            "GET",
            "/api/v1/contents/product/p-shirt/variants",
            None,
            Some(&shop.staff_token),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list_deleted.as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn test_multi_currency_quote_and_checkout_flow() {
    let shop = shop(|config| {
        config.commerce.supported_currencies =
            vec!["jpy".to_string(), "usd".to_string(), "eur".to_string()];
        config
            .commerce
            .currency_rates
            .insert("usd".to_string(), 0.0067); // 1 JPY = 0.0067 USD
        config
            .commerce
            .currency_rates
            .insert("eur".to_string(), 0.0062); // 1 JPY = 0.0062 EUR
    })
    .await;

    // 1. GET /api/v1/shop/config で設定を確認
    let (status, cfg) = shop.call("GET", "/api/v1/shop/config", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(cfg["currency"], "jpy");
    assert_eq!(cfg["members_enabled"], false);
    assert_eq!(cfg["reviews_enabled"], false);
    assert_eq!(cfg["supported_currencies"], json!(["jpy", "usd", "eur"]));
    assert_eq!(cfg["currency_rates"]["usd"], 0.0067);

    // 2. 未対応通貨での見積もりリクエスト -> BAD_REQUEST (400)
    let (status, err) = shop
        .call(
            "POST",
            "/api/v1/shop/quote",
            Some(json!({
                "items": [{ "product": "shirt", "quantity": 1 }],
                "currency": "gbp"
            })),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(err["error"]
        .as_str()
        .unwrap()
        .contains("Currency 'gbp' is not supported"));

    // 3. 通貨指定なし（基軸 JPY）での見積もり
    // shirt: price = 3000 JPY, shipping = 500 JPY -> total = 3500 JPY
    let (status, quote_jpy) = shop
        .call(
            "POST",
            "/api/v1/shop/quote",
            Some(json!({
                "items": [{ "product": "shirt", "quantity": 1 }]
            })),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(quote_jpy["currency"], "jpy");
    assert_eq!(quote_jpy["lines"][0]["unit_price"], 3000);
    assert_eq!(quote_jpy["subtotal"], 3000);
    assert_eq!(quote_jpy["total"], 3500);

    // 4. USD での見積もり (レート換算: 3000 * 0.0067 = 20.10 USD = 2010 cents, shipping = 500 cents -> total = 2510)
    let (status, quote_usd) = shop
        .call(
            "POST",
            "/api/v1/shop/quote",
            Some(json!({
                "items": [{ "product": "shirt", "quantity": 1 }],
                "currency": "usd"
            })),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(quote_usd["currency"], "usd");
    assert_eq!(quote_usd["lines"][0]["unit_price"], 2010);
    assert_eq!(quote_usd["subtotal"], 2010);
    assert_eq!(quote_usd["total"], 2510);

    // 5. 商品に特定通貨の固定価格（price_usd）が設定されている場合
    // mug (p-mug): price = 1200 JPY に price_usd = 950 (cents = $9.50) をカスタムフィールドに追加
    let schema = shop
        .state
        .schemas
        .read()
        .await
        .get("product")
        .unwrap()
        .clone();
    let mut mug = shop
        .state
        .db
        .get_content(&schema, "mug")
        .await
        .unwrap()
        .unwrap();
    mug.custom_fields
        .insert("price_usd".to_string(), json!(950));
    shop.state.db.update_content(&schema, &mug).await.unwrap();

    let (status, quote_mug_usd) = shop
        .call(
            "POST",
            "/api/v1/shop/quote",
            Some(json!({
                "items": [{ "product": "mug", "quantity": 2 }],
                "currency": "usd"
            })),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(quote_mug_usd["currency"], "usd");
    assert_eq!(quote_mug_usd["lines"][0]["unit_price"], 950);
    assert_eq!(quote_mug_usd["subtotal"], 1900);
    assert_eq!(quote_mug_usd["total"], 2400);

    // 6. USD での購入（checkout）
    let (status, checkout_res) = shop
        .call(
            "POST",
            "/api/v1/shop/checkout",
            Some(json!({
                "items": [{ "product": "mug", "quantity": 1 }],
                "currency": "usd",
                "email": "member-usd@example.com",
                "name": "USD Member"
            })),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(checkout_res["order"]["currency"], "usd");
    assert_eq!(checkout_res["order"]["subtotal"], 950);
    assert_eq!(checkout_res["order"]["total"], 1450);

    let order_id = checkout_res["order"]["id"].as_str().unwrap();
    let order_in_db = shop.state.db.get_order(order_id).await.unwrap().unwrap();
    assert_eq!(order_in_db.currency, "usd");
    assert_eq!(order_in_db.subtotal, 950);
    assert_eq!(order_in_db.total, 1450);

    // 7. バリエーションと多通貨の組み合わせ
    // shirt にバリエーションを追加: attributes に price_usd = "2200" (cents = $22.00)
    let (status, var_res) = shop
        .call(
            "POST",
            "/api/v1/contents/product/p-shirt/variants",
            Some(json!({
                "title": "Red XL",
                "sku": "SHIRT-RED-XL",
                "price_override": 3500,
                "stock": 10,
                "attributes": { "price_usd": "2200" }
            })),
            Some(&shop.staff_token),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let var_id = var_res["id"].as_str().unwrap();

    let (status, quote_var_usd) = shop
        .call(
            "POST",
            "/api/v1/shop/quote",
            Some(json!({
                "items": [{ "product": "shirt", "variant": var_id, "quantity": 1 }],
                "currency": "usd"
            })),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(quote_var_usd["currency"], "usd");
    assert_eq!(quote_var_usd["lines"][0]["unit_price"], 2200);
    assert_eq!(quote_var_usd["subtotal"], 2200);
    assert_eq!(quote_var_usd["total"], 2700);
}

/// 在庫が閾値をまたいだ注文で、スタッフに `stock.low` を 1 回だけ知らせる
#[tokio::test]
async fn test_low_stock_is_reported_once_when_the_threshold_is_crossed() {
    let shop = shop(|config| config.commerce.low_stock_threshold = Some(2)).await;
    let low_stock = |shop: &Shop| -> Vec<NotificationEvent> {
        shop.mails
            .events
            .lock()
            .unwrap()
            .iter()
            .filter(|e| e.kind == "stock.low")
            .cloned()
            .collect()
    };
    let buy = |quantity: u32| {
        let shop = &shop;
        async move {
            let (status, _) = shop
                .call(
                    "POST",
                    "/api/v1/shop/checkout",
                    Some(json!({
                        "items": [{ "product": "mug", "quantity": quantity }],
                        "email": "member@example.com",
                        "name": "Member",
                    })),
                    None,
                )
                .await;
            assert_eq!(status, StatusCode::CREATED);
        }
    };

    // 在庫 3 → 1: 閾値 2 をまたぐので、知らせる
    buy(2).await;
    let events = low_stock(&shop);
    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!(events[0].data["product"]["id"], "p-mug");
    assert_eq!(events[0].data["product"]["stock"], 1);
    assert_eq!(events[0].data["threshold"], 2);
    assert!(matches!(
        events[0].recipients.as_slice(),
        [Recipient::Staff]
    ));

    // 在庫 1 → 0: もう閾値以下なので、重ねて知らせない
    buy(1).await;
    assert_eq!(low_stock(&shop).len(), 1);
}

#[tokio::test]
async fn test_low_stock_is_not_reported_when_stock_stays_above_the_threshold() {
    // 在庫 3 → 1 でも、閾値が 0 ならまだ超えていない
    let shop = shop(|config| config.commerce.low_stock_threshold = Some(0)).await;
    paid_mug_order(&shop).await;
    let kinds: Vec<String> = shop
        .mails
        .events
        .lock()
        .unwrap()
        .iter()
        .map(|e| e.kind.clone())
        .collect();
    assert!(!kinds.contains(&"stock.low".to_string()), "{kinds:?}");
}

#[tokio::test]
async fn test_low_stock_report_can_be_turned_off() {
    let shop = shop(|config| config.commerce.low_stock_threshold = None).await;
    paid_mug_order(&shop).await;
    let kinds: Vec<String> = shop
        .mails
        .events
        .lock()
        .unwrap()
        .iter()
        .map(|e| e.kind.clone())
        .collect();
    assert!(!kinds.contains(&"stock.low".to_string()), "{kinds:?}");
}

/// 返金額の検査: 0 以下と、返金できる残りを超える額は受け付けない（何も記録しない）
#[tokio::test]
async fn test_refund_amount_is_validated_and_nothing_is_recorded_on_rejection() {
    let shop = shop(|_| {}).await;
    let order_id = paid_mug_order(&shop).await;
    let refund = |body: Value| {
        let shop = &shop;
        let order_id = order_id.clone();
        async move {
            shop.call(
                "POST",
                &format!("/api/v1/orders/{order_id}/refund"),
                Some(body),
                Some(&shop.staff_token),
            )
            .await
        }
    };

    for amount in [0, -100] {
        let (status, err) = refund(json!({ "amount": amount })).await;
        assert!(status.is_client_error(), "{status} {err}");
        assert!(err["error"].as_str().unwrap().contains("greater than zero"));
    }
    // 合計 2900 円のところに 3000 円
    let (status, err) = refund(json!({ "amount": 3000 })).await;
    assert!(status.is_client_error(), "{status} {err}");
    assert!(err["error"].as_str().unwrap().contains("exceeds"), "{err}");

    // 何も記録されていない: 全額をまだ返金できる
    let (status, res) = refund(json!({ "amount": 2900 })).await;
    assert_eq!(status, StatusCode::OK, "{res}");
    assert_eq!(res["refunded_amount"], 2900);
    assert_eq!(res["refunds"].as_array().unwrap().len(), 1);
}

/// 注文に結びつける会員は、ログイン中の会員のセッションからだけ決まる。本文の `member_id` は読まない
/// （公開されている他人の会員 ID に、注文を結びつけさせない）
#[tokio::test]
async fn test_checkout_ignores_a_member_id_in_the_body() {
    let shop = shop(|_| {}).await;
    let (status, checkout) = shop
        .call(
            "POST",
            "/api/v1/shop/checkout",
            Some(json!({
                "items": [{"product": "mug", "quantity": 1}],
                "email": "buyer@example.com",
                "name": "Buyer",
                "payment_provider": "manual",
                "member_id": "someone-elses-member-id"
            })),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{checkout}");
    let id = checkout["order"]["id"].as_str().unwrap();
    let order = shop.state.db.get_order(id).await.unwrap().unwrap();
    assert_eq!(order.member_id, None);
}

/// 同時に何本も全額返金（在庫を戻す）を送っても、返金の記録は 1 件、在庫を戻すのも 1 回だけ。
/// 累計の返金額は注文の合計を超えない（楽観ロックで読み直し、残りを確かめ直す）
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn test_concurrent_refunds_are_recorded_and_restocked_once() {
    let shop = Arc::new(shop(|_| {}).await);
    let order_id = paid_mug_order(&shop).await;
    assert_eq!(mug_stock(&shop).await, 1);

    let mut tasks = tokio::task::JoinSet::new();
    for _ in 0..8 {
        let (shop, order_id) = (shop.clone(), order_id.clone());
        tasks.spawn(async move {
            shop.call(
                "POST",
                &format!("/api/v1/orders/{order_id}/refund"),
                Some(json!({ "restock": true })),
                Some(&shop.staff_token),
            )
            .await
            .0
        });
    }
    let mut ok = 0;
    while let Some(status) = tasks.join_next().await {
        let status = status.unwrap();
        assert!(
            status == StatusCode::OK || status == StatusCode::CONFLICT,
            "{status}"
        );
        if status == StatusCode::OK {
            ok += 1;
        }
    }
    assert_eq!(ok, 1);
    let order = shop.state.db.get_order(&order_id).await.unwrap().unwrap();
    assert_eq!(order.refunded_amount, order.total);
    let refunds: Vec<Value> = serde_json::from_str(&order.refunds_json).unwrap();
    assert_eq!(refunds.len(), 1);
    assert_eq!(mug_stock(&shop).await, 3);
}

/// Stripe のダッシュボードで返金した通知（`charge.refunded`）は、PaymentIntent の ID で注文に結びつき、
/// 累計の返金額との差分だけを記録する（再送・遅れて届いた古い通知では増えない）
#[tokio::test]
async fn test_charge_refunded_webhooks_record_the_difference_once() {
    let (api_base, _forms) = mock_stripe().await;
    let shop = shop(|config| {
        config.commerce.provider = PaymentProviderKind::Stripe;
        config.commerce.public_url = "https://shop.example.com".to_string();
        config.commerce.stripe.secret_key = "sk_test_mock".to_string();
        config.commerce.stripe.webhook_secret = "whsec_mock".to_string();
        config.commerce.stripe.api_base = api_base;
    })
    .await;
    let (status, created) = shop
        .checkout(json!([{ "product": "mug", "quantity": 2 }]))
        .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let id = created["order"]["id"].as_str().unwrap().to_string();

    let webhook = |event: Value| {
        let body = event.to_string();
        let signature = stripe::sign_webhook_payload(
            "whsec_mock",
            body.as_bytes(),
            jiff::Timestamp::now().as_second(),
        );
        shop.send(
            Request::post("/api/v1/shop/webhooks/stripe")
                .header("stripe-signature", signature)
                .body(Body::from(body))
                .unwrap(),
        )
    };
    let (status, _) = webhook(json!({
        "id": "evt_paid",
        "type": "checkout.session.completed",
        "data": { "object": {
            "id": "cs_test_1",
            "client_reference_id": id,
            "payment_intent": "pi_1",
            "payment_status": "paid",
            "amount_total": 2900,
            "currency": "jpy"
        }}
    }))
    .await;
    assert_eq!(status, StatusCode::OK);

    let refunded = |event_id: &str, total: i64, latest: &str| {
        json!({
            "id": event_id,
            "type": "charge.refunded",
            "data": { "object": {
                "id": "ch_1",
                "payment_intent": "pi_1",
                "metadata": { "order_id": id },
                "amount_refunded": total,
                "currency": "jpy",
                "refunds": { "data": [{ "id": latest }] }
            }}
        })
    };
    let order = || async { shop.state.db.get_order(&id).await.unwrap().unwrap() };

    // 1,000 円の返金（再送されても 1 回）
    for _ in 0..2 {
        let (status, _) = webhook(refunded("evt_r1", 1000, "re_1")).await;
        assert_eq!(status, StatusCode::OK);
    }
    assert_eq!(order().await.refunded_amount, 1000);
    // 累計 2,900 円になった通知: 差分の 1,900 円だけを足して、全額返金に
    let (status, _) = webhook(refunded("evt_r2", 2900, "re_2")).await;
    assert_eq!(status, StatusCode::OK);
    let after = order().await;
    assert_eq!(
        (after.refunded_amount, after.status.as_str()),
        (2900, "refunded")
    );
    let refunds: Vec<Value> = serde_json::from_str(&after.refunds_json).unwrap();
    let amounts: Vec<i64> = refunds
        .iter()
        .map(|r| r["amount"].as_i64().unwrap())
        .collect();
    assert_eq!(amounts, vec![1000, 1900]);
    // 遅れて届いた古い通知では変わらない
    let (status, _) = webhook(refunded("evt_r1_late", 1000, "re_1")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(order().await.refunded_amount, 2900);
}
