//! 宣言的クエリ（docs/queries.md）: 公開・取り下げに追従して結果が変わり、テーマの `queries` に出る

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use aegis_core::PageRenderContext;
use aegis_db::{ContentPublicationChange, ContentRecord, ContentVersionRecord, DatabaseAdapter};
use aegis_runtime::PluginSupervisor;
use aegis_schema::SchemaLoader;
use serde_json::json;

use crate::config::AegisConfig;
use crate::queries::QueryService;
use crate::state::AppState;
use crate::test_support::test_app_state;

fn product(id: &str, brand: &str, price: i64, on_sale: bool, day: u32) -> ContentRecord {
    ContentRecord {
        id: id.to_string(),
        content_type: "product".to_string(),
        title: format!("Product {id}"),
        slug: format!("p-{id}"),
        status: "published".to_string(),
        blocks_json: "[]".to_string(),
        author_id: None,
        published_at: Some(format!("2026-03-{day:02}T00:00:00Z")),
        unpublish_at: None,
        created_at: format!("2026-03-{day:02}T00:00:00Z"),
        updated_at: format!("2026-03-{day:02}T00:00:00Z"),
        custom_fields: HashMap::from([
            ("brand".to_string(), json!(brand)),
            ("price".to_string(), json!(price)),
            ("on_sale".to_string(), json!(on_sale)),
        ]),
        locale: String::new(),
        source_id: None,
        source_revision: None,
    }
}

async fn render(state: &AppState) -> String {
    state
        .theme
        .render("q.html", &PageRenderContext::default())
        .unwrap()
        .trim()
        .to_string()
}

/// 期待する出力になるまで待つ（知らせはバス経由で届くため）
async fn render_until(state: &AppState, expected: &str) -> String {
    let mut last = String::new();
    for _ in 0..100 {
        last = render(state).await;
        if last == expected {
            return last;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    last
}

#[tokio::test]
async fn queries_follow_publication_and_render_in_the_theme() {
    let schema = SchemaLoader::load_from_str(
        "content_type: product\nlabel: P\nfields:\n  - name: price\n    type: integer\n    required: true\n  - name: brand\n    type: string\n  - name: on_sale\n    type: boolean\n",
    )
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let queries_dir = dir.path().join("queries");
    std::fs::create_dir_all(&queries_dir).unwrap();
    std::fs::write(
        queries_dir.join("by_brand.yaml"),
        "name: by_brand\nfrom: product\ngroup_by: [{ field: brand }]\nselect:\n  - { fn: count, as: n }\n  - { fn: sum, field: price, as: total }\norder_by: [{ field: total, dir: desc }]\n",
    )
    .unwrap();
    std::fs::write(
        queries_dir.join("latest_sale.yaml"),
        "name: latest_sale\nfrom: product\nwhere: { on_sale: { eq: true } }\norder_by: [{ field: published_at, dir: desc }]\nlimit: 2\n",
    )
    .unwrap();

    let mut state = test_app_state(
        AegisConfig::default(),
        PluginSupervisor::new(),
        vec![schema.clone()],
    )
    .await;
    let schemas = state.schemas.read().await.clone();
    let service = Arc::new(
        QueryService::load(&state.config.queries, &queries_dir, &schemas).expect("queries load"),
    );
    state.queries = service.clone();
    state.theme = Arc::new(
        aegis_theme::ThemeEngine::new(std::path::Path::new("themes"), "default")
            .with_queries(service.handle()),
    );
    state.theme.register_template(
        "q.html",
        "{% for r in queries.by_brand %}{{ r.brand }}={{ r.n }}/{{ r.total }};{% endfor %}|{% for p in queries.latest_sale %}{{ p.title }};{% endfor %}",
    );
    let state = Arc::new(state);
    crate::cluster::spawn_listener(state.clone(), state.bus.subscribe());
    state.queries.prepare(&state).await.unwrap();
    assert_eq!(render(&state).await, "|");

    let publish = |record: ContentRecord, change: ContentPublicationChange| {
        let state = state.clone();
        let schema = schema.clone();
        async move {
            let version = ContentVersionRecord {
                content_type: record.content_type.clone(),
                content_id: record.id.clone(),
                revision: 0,
                snapshot_json: serde_json::to_string(&record).unwrap(),
                created_at: record.updated_at.clone(),
                created_by: None,
                change_note: None,
            };
            if state
                .db
                .get_content(&schema, &record.id)
                .await
                .unwrap()
                .is_some()
            {
                state
                    .db
                    .update_content_with_versions(&schema, &record, &[version], change)
                    .await
                    .unwrap();
            } else {
                state
                    .db
                    .insert_content_with_versions(&schema, &record, &[version], change)
                    .await
                    .unwrap();
            }
            // 本番の書き込み経路と同じ、変更の知らせ
            crate::cdn::purge_content(&state, "product", &record.id, &record.slug, None).await;
        }
    };

    publish(
        product("a1", "A", 1000, true, 1),
        ContentPublicationChange::PublishVersion(0),
    )
    .await;
    publish(
        product("a2", "A", 3000, false, 2),
        ContentPublicationChange::PublishVersion(0),
    )
    .await;
    publish(
        product("b1", "B", 500, true, 3),
        ContentPublicationChange::PublishVersion(0),
    )
    .await;
    assert_eq!(
        render_until(&state, "A=2/4000;B=1/500;|Product b1;Product a1;").await,
        "A=2/4000;B=1/500;|Product b1;Product a1;"
    );

    // 取り下げると結果から消える
    publish(
        product("a2", "A", 3000, false, 2),
        ContentPublicationChange::Unpublish,
    )
    .await;
    assert_eq!(
        render_until(&state, "A=1/1000;B=1/500;|Product b1;Product a1;").await,
        "A=1/1000;B=1/500;|Product b1;Product a1;"
    );

    // 別の種類のコンテンツの変更は、このクエリを計算し直さない（知らせも出さない）
    let before = state.queries.handle().read().unwrap().clone();
    crate::queries::content_changed(&state, "article").await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(Arc::ptr_eq(
        &before,
        &state.queries.handle().read().unwrap()
    ));

    // `GET /api/v1/queries`: 未認証は 401、viewer 以上でクエリ一覧と現在の結果を返す
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    let app = crate::app::router(&state.config.clone(), state.clone());
    let unauth = app
        .clone()
        .oneshot(Request::get("/api/v1/queries").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);

    let viewer_token = state
        .sessions
        .create_session("v1", "viewer", Default::default(), None)
        .await
        .unwrap()
        .id;
    let res = app
        .oneshot(
            Request::get("/api/v1/queries")
                .header("authorization", format!("Bearer {viewer_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(res.into_body(), 1 << 20)
        .await
        .unwrap();
    let payload: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(payload["timezone"], "UTC");
    assert_eq!(payload["total"], 2);
    let queries = payload["queries"].as_array().unwrap();
    assert_eq!(queries[0]["name"], "by_brand");
    assert_eq!(queries[0]["mode"], "aggregate");
    assert_eq!(queries[0]["rows"].as_array().unwrap().len(), 2);
    assert_eq!(queries[1]["name"], "latest_sale");
    assert_eq!(queries[1]["mode"], "list");
    assert_eq!(queries[1]["rows"].as_array().unwrap().len(), 2);

    // Simulate a publication change while the bus listener is disconnected.
    assert!(state.db.delete_content(&schema, "a1").await.unwrap());
    crate::cluster::handle(&state, aegis_cache::BusMessage::Resync).await;
    assert_eq!(render(&state).await, "B=1/500;|Product b1;");
}

#[tokio::test]
async fn queries_follow_changes_of_referenced_content() {
    let category =
        SchemaLoader::load_from_str("content_type: category\nlabel: C\nfields: []\n").unwrap();
    let item_schema = SchemaLoader::load_from_str(
        "content_type: product\nlabel: P\nfields:\n  - name: category_id\n    type: relation\n    target: category.id\n",
    )
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("by_category.yaml"),
        "name: by_category\nfrom: product\ngroup_by: [{ field: category_id }]\nselect:\n  - { fn: count, as: n }\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("latest.yaml"),
        "name: latest\nfrom: product\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("total.yaml"),
        "name: total\nfrom: product\nselect:\n  - { fn: count, as: n }\n",
    )
    .unwrap();

    let mut state = test_app_state(
        AegisConfig::default(),
        PluginSupervisor::new(),
        vec![category.clone(), item_schema.clone()],
    )
    .await;
    let schemas = state.schemas.read().await.clone();
    let service = Arc::new(
        QueryService::load(&state.config.queries, dir.path(), &schemas).expect("queries load"),
    );
    state.queries = service.clone();
    state.theme = Arc::new(
        aegis_theme::ThemeEngine::new(std::path::Path::new("themes"), "default")
            .with_queries(service.handle()),
    );
    state.theme.register_template(
        "q.html",
        "{% for r in queries.by_category %}{{ r.category_id.title }}={{ r.n }};{% endfor %}|{% for p in queries.latest %}{% if p.relations.category_id %}{{ p.relations.category_id.title }}{% endif %};{% endfor %}",
    );
    let state = Arc::new(state);
    crate::cluster::spawn_listener(state.clone(), state.bus.subscribe());
    state.queries.prepare(&state).await.unwrap();

    let record = |id: &str, content_type: &str, title: &str| ContentRecord {
        content_type: content_type.to_string(),
        title: title.to_string(),
        custom_fields: HashMap::new(),
        ..product(id, "", 0, false, 1)
    };
    let write = |schema: aegis_schema::SchemaDefinition,
                 record: ContentRecord,
                 change: ContentPublicationChange,
                 insert: bool| {
        let state = state.clone();
        async move {
            let version = ContentVersionRecord {
                content_type: record.content_type.clone(),
                content_id: record.id.clone(),
                revision: 0,
                snapshot_json: serde_json::to_string(&record).unwrap(),
                created_at: record.updated_at.clone(),
                created_by: None,
                change_note: None,
            };
            if insert {
                state
                    .db
                    .insert_content_with_versions(&schema, &record, &[version], change)
                    .await
                    .unwrap();
            } else {
                state
                    .db
                    .update_content_with_versions(&schema, &record, &[version], change)
                    .await
                    .unwrap();
            }
            crate::cdn::purge_content(&state, &record.content_type, &record.id, &record.slug, None)
                .await;
        }
    };

    let publish = ContentPublicationChange::PublishVersion(0);
    write(
        category.clone(),
        record("c1", "category", "Shoes"),
        publish.clone(),
        true,
    )
    .await;
    let mut item = record("p1", "product", "Boots");
    item.custom_fields
        .insert("category_id".to_string(), json!("c1"));
    write(item_schema.clone(), item, publish.clone(), true).await;
    assert_eq!(
        render_until(&state, "Shoes=1;|Shoes;").await,
        "Shoes=1;|Shoes;"
    );

    // 参照先のタイトルの変更
    write(
        category.clone(),
        record("c1", "category", "Footwear"),
        publish,
        false,
    )
    .await;
    assert_eq!(
        render_until(&state, "Footwear=1;|Footwear;").await,
        "Footwear=1;|Footwear;"
    );

    // 参照先の取り下げ。参照先を結果に出さないクエリは計算し直さない
    let total = state.queries.snapshot()["total"].clone();
    write(
        category.clone(),
        record("c1", "category", "Footwear"),
        ContentPublicationChange::Unpublish,
        false,
    )
    .await;
    assert_eq!(render_until(&state, "None=1;|;").await, "None=1;|;");
    assert_eq!(state.queries.snapshot()["total"], total);
}

#[tokio::test]
async fn removing_every_query_and_restoring_them_rebuilds_the_columns() {
    let schema = SchemaLoader::load_from_str(
        "content_type: product
label: P
fields:
  - name: price
    type: integer
",
    )
    .unwrap();
    let schemas = HashMap::from([("product".to_string(), schema.clone())]);
    let dir = tempfile::tempdir().unwrap();
    let with_query = dir.path().join("with");
    let without_query = dir.path().join("without");
    std::fs::create_dir_all(&with_query).unwrap();
    std::fs::create_dir_all(&without_query).unwrap();
    std::fs::write(
        with_query.join("total.yaml"),
        "name: total
from: product
select: [{ fn: count, as: n }]
",
    )
    .unwrap();
    let config = AegisConfig::default().queries;
    let db = aegis_db::SqliteAdapter::connect("sqlite::memory:", 1)
        .await
        .unwrap();
    db.init().await.unwrap();
    db.run_migrations(&schemas).await.unwrap();

    let prepare = |queries| crate::queries::prepare_columns(&db, &config, queries, &schemas, false);
    prepare(&with_query).await.unwrap();
    prepare(&without_query).await.unwrap();
    let record = product("a1", "A", 1000, true, 1);
    let version = ContentVersionRecord {
        content_type: record.content_type.clone(),
        content_id: record.id.clone(),
        revision: 0,
        snapshot_json: serde_json::to_string(&record).unwrap(),
        created_at: record.updated_at.clone(),
        created_by: None,
        change_note: None,
    };
    db.insert_content_with_versions(
        &schema,
        &record,
        &[version],
        ContentPublicationChange::PublishVersion(0),
    )
    .await
    .unwrap();
    prepare(&with_query).await.unwrap();

    let service = QueryService::load(&config, &with_query, &schemas).unwrap();
    let rows = db
        .run_query(&service.definitions()[0], &schema, 100)
        .await
        .unwrap();
    let aegis_db::published_exec::QueryRows::Rows(rows) = rows else {
        panic!("expected aggregate rows");
    };
    assert_eq!(rows[0]["n"], json!(1));
}

#[tokio::test]
async fn a_broken_query_stops_the_server_from_starting() {
    let schema = SchemaLoader::load_from_str(
        "content_type: product\nlabel: P\nfields:\n  - name: price\n    type: integer\n",
    )
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("bad.yaml"),
        "name: bad\nfrom: product\nwhere: { price: { eq: null } }\n",
    )
    .unwrap();
    let schemas = HashMap::from([("product".to_string(), schema)]);
    let err = QueryService::load(&AegisConfig::default().queries, dir.path(), &schemas)
        .err()
        .expect("must be refused")
        .to_string();
    assert!(err.contains("use 'is_null'"), "{err}");
}
