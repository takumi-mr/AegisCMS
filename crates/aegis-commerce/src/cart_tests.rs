//! 注文の前にカートの内容を拒否する条件（数量、公開状態、バリエーション、在庫）

use std::collections::HashMap;
use std::sync::Arc;

use aegis_audit::AuditService;
use aegis_db::{create_database_adapter, ContentRecord, DatabaseConfig, ProductVariantRecord};
use aegis_runtime::PluginSupervisor;
use aegis_schema::SchemaDefinition;
use serde_json::json;
use tokio::sync::RwLock;

use crate::{CartItem, CartRequest, CommerceConfig, CommerceDeps, CommerceError, CommerceService};

fn item(product: &str, variant: Option<&str>, quantity: u32) -> CartItem {
    CartItem {
        product: product.to_string(),
        variant: variant.map(str::to_string),
        quantity,
    }
}

fn product(id: &str, status: &str, stock: i64, unpublish_at: Option<&str>) -> ContentRecord {
    ContentRecord {
        id: id.to_string(),
        content_type: "product".to_string(),
        title: id.to_string(),
        slug: format!("{id}-slug"),
        status: status.to_string(),
        blocks_json: "[]".to_string(),
        author_id: None,
        published_at: Some("2026-01-01T00:00:00Z".to_string()),
        unpublish_at: unpublish_at.map(str::to_string),
        created_at: "2026-01-01T00:00:00Z".to_string(),
        updated_at: "2026-01-01T00:00:00Z".to_string(),
        custom_fields: [
            ("price".to_string(), json!(100)),
            ("stock".to_string(), json!(stock)),
        ]
        .into(),
        locale: String::new(),
        source_id: None,
        source_revision: None,
    }
}

/// 公開中の `beans`（在庫 5）と `cup`、下書き・公開終了の商品、`cup` のバリエーション（在庫 1）を持つ店
async fn shop() -> CommerceService {
    let db = create_database_adapter(&DatabaseConfig {
        url: "sqlite::memory:".to_string(),
        ..DatabaseConfig::default()
    })
    .await
    .unwrap();
    db.init().await.unwrap();
    let schema: SchemaDefinition = serde_json::from_value(json!({
        "content_type": "product",
        "label": "Products",
        "fields": [
            { "name": "price", "type": "integer", "required": true },
            { "name": "stock", "type": "integer", "nullable": true }
        ]
    }))
    .unwrap();
    let schemas = HashMap::from([("product".to_string(), schema.clone())]);
    db.run_migrations(&schemas).await.unwrap();
    for record in [
        product("beans", "published", 5, None),
        product("cup", "published", 5, None),
        product("draft", "draft", 5, None),
        product("ended", "published", 5, Some("2026-01-02T00:00:00Z")),
    ] {
        db.insert_content(&schema, &record).await.unwrap();
    }
    db.upsert_product_variant(&ProductVariantRecord {
        id: "cup-red".to_string(),
        product_id: "cup".to_string(),
        sku: Some("CUP-RED".to_string()),
        title: "Red".to_string(),
        price_override: Some(150),
        stock: Some(1),
        attributes_json: "{}".to_string(),
        position: 0,
        created_at: "2026-01-01T00:00:00Z".to_string(),
        updated_at: "2026-01-01T00:00:00Z".to_string(),
    })
    .await
    .unwrap();

    let config = CommerceConfig {
        enabled: true,
        product_type: "product".to_string(),
        max_items: 2,
        max_quantity_per_item: 10,
        ..CommerceConfig::default()
    };
    CommerceService::new(
        config,
        CommerceDeps {
            db,
            cache: Arc::new(aegis_cache::MemoryCacheBackend::new()),
            schemas: Arc::new(RwLock::new(schemas)),
            supervisor: Arc::new(RwLock::new(PluginSupervisor::new())),
            audit: Arc::new(AuditService::with_sinks(vec![])),
            notifier: None,
        },
    )
    .unwrap()
}

async fn quote(shop: &CommerceService, items: Vec<CartItem>) -> Result<i64, CommerceError> {
    let request = CartRequest {
        items,
        ..CartRequest::default()
    };
    Ok(shop.quote(&request).await?.subtotal)
}

#[tokio::test]
async fn lines_of_the_same_product_are_merged_and_priced() {
    let shop = shop().await;
    let total = quote(
        &shop,
        vec![item("beans", None, 2), item(" beans ", None, 1)],
    )
    .await
    .unwrap();
    assert_eq!(total, 300);
    // バリエーションは SKU でも指定でき、その価格になる
    let total = quote(&shop, vec![item("cup", Some("CUP-RED"), 1)])
        .await
        .unwrap();
    assert_eq!(total, 150);
}

#[tokio::test]
async fn unacceptable_carts_are_rejected() {
    let shop = shop().await;
    for (items, expected) in [
        (vec![item("beans", None, 0)], "quantity of at least 1"),
        (vec![item("  ", None, 1)], "quantity of at least 1"),
        (vec![item("beans", None, 11)], "At most 10"),
        (
            vec![
                item("beans", None, 1),
                item("cup", None, 1),
                item("draft", None, 1),
            ],
            "at most 2 different products",
        ),
        (
            vec![item("beans", Some("cup-red"), 1)],
            "does not belong to product",
        ),
        (
            vec![item("beans", None, 1), item("beans-slug", None, 1)],
            "listed twice",
        ),
        (
            vec![
                item("cup", Some("cup-red"), 1),
                item("cup-slug", Some("CUP-RED"), 1),
            ],
            "listed twice",
        ),
    ] {
        match quote(&shop, items).await {
            Err(CommerceError::Invalid(message)) => {
                assert!(message.contains(expected), "{message}")
            }
            other => panic!("{expected}: {other:?}"),
        }
    }
}

#[tokio::test]
async fn unavailable_and_out_of_stock_products_cannot_be_ordered() {
    let shop = shop().await;
    for items in [
        vec![item("missing", None, 1)],
        vec![item("draft", None, 1)],
        vec![item("ended", None, 1)],
        vec![item("cup", Some("missing"), 1)],
    ] {
        assert!(matches!(
            quote(&shop, items).await,
            Err(CommerceError::NotFound(_))
        ));
    }
    for items in [
        vec![item("beans", None, 6)],
        vec![item("cup", Some("cup-red"), 2)],
    ] {
        assert!(matches!(
            quote(&shop, items).await,
            Err(CommerceError::OutOfStock { .. })
        ));
    }
}
