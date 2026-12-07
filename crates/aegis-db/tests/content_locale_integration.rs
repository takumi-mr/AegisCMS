//! 多言語対応の列（docs/i18n.md 3.1）: 以前の版の表（`slug` だけで一意）が、起動時の移行で行を残したまま
//! 言語ごとの一意になることを、SQLite と、コンテナ稼働時は PostgreSQL / MySQL でも確かめる

use std::collections::HashMap;
use std::env;

use aegis_db::{
    ContentListQuery, ContentRecord, DatabaseAdapter, LocaleFilter, MySqlAdapter, PostgresAdapter,
    SqliteAdapter,
};
use aegis_schema::{SchemaDefinition, SchemaLoader};
use sqlx::AssertSqlSafe;

const TABLE: &str = "content_i18nup";

fn schema() -> SchemaDefinition {
    SchemaLoader::load_from_str(
        "content_type: i18nup\nlabel: I\nfields:\n  - name: sku\n    type: string\n    unique: true\n",
    )
    .unwrap()
}

/// 以前の版が作った形の表（言語の列が無く、`slug` が単独で一意）。`legacy_note` はスキーマから消えた列
fn legacy_table(text: &str, key: &str) -> String {
    format!(
        "CREATE TABLE {TABLE} (id {key} PRIMARY KEY, content_type {key} NOT NULL, title {key} NOT NULL, \
         slug {key} NOT NULL UNIQUE, status {key} NOT NULL DEFAULT 'draft', blocks_json {text} NOT NULL, \
         author_id {key}, published_at {key}, unpublish_at {key}, created_at {key} NOT NULL, \
         updated_at {key} NOT NULL, sku {key} UNIQUE, legacy_note {key})"
    )
}

const LEGACY_ROW: &str =
    "INSERT INTO content_i18nup (id, content_type, title, slug, blocks_json, created_at, updated_at, sku, legacy_note) \
     VALUES ('1', 'i18nup', 'Old', 'about', '[]', '2026-01-01', '2026-01-01', 'a', 'kept')";

fn translation_row(id: &str, locale: &str, sku: &str) -> String {
    format!(
        "INSERT INTO {TABLE} (id, content_type, title, slug, blocks_json, created_at, updated_at, sku, i18n_locale, i18n_source_id) \
         VALUES ('{id}', 'i18nup', 'T', 'about', '[]', '2026-01-01', '2026-01-01', '{sku}', '{locale}', '1')"
    )
}

fn record(id: &str, slug: &str) -> ContentRecord {
    ContentRecord {
        id: id.to_string(),
        content_type: "i18nup".to_string(),
        title: "New".to_string(),
        slug: slug.to_string(),
        status: "draft".to_string(),
        blocks_json: "[]".to_string(),
        author_id: None,
        published_at: None,
        unpublish_at: None,
        created_at: "2026-01-02".to_string(),
        updated_at: "2026-01-02".to_string(),
        custom_fields: HashMap::new(),
        locale: String::new(),
        source_id: None,
        source_revision: None,
    }
}

/// 移行の前の表と行は作ってある。`execute` は表に直接 SQL を流し、成否を返す
async fn check_upgrade<A, F, Fut>(adapter: &A, execute: F)
where
    A: DatabaseAdapter,
    F: Fn(String) -> Fut,
    Fut: std::future::Future<Output = bool>,
{
    let schema = schema();
    let schemas = HashMap::from([(schema.content_type.clone(), schema.clone())]);
    adapter.run_migrations(&schemas).await.unwrap();
    // 2 回目は何もしない
    adapter.run_migrations(&schemas).await.unwrap();

    let old = adapter
        .get_content(&schema, "about")
        .await
        .unwrap()
        .unwrap();
    assert_eq!((old.id.as_str(), old.title.as_str()), ("1", "Old"));
    // 原文は空文字の言語。同じ言語の同じ slug は、今までどおり断る
    assert!(adapter
        .insert_content(&schema, &record("2", "about"))
        .await
        .is_err());
    adapter
        .insert_content(&schema, &record("3", "other"))
        .await
        .unwrap();
    // ほかの言語は同じ slug を使える（言語ごとに 1 つ）
    assert!(execute(translation_row("4", "en", "b")).await);
    assert!(!execute(translation_row("5", "en", "c")).await);
    // フィールドの一意制約と、スキーマから消えた列は残る
    assert!(!execute(translation_row("6", "fr", "a")).await);
    assert!(
        execute(format!(
            "UPDATE {TABLE} SET legacy_note = legacy_note WHERE id = '1' AND legacy_note = 'kept'"
        ))
        .await
    );

    // slug で引くリレーションは、同じ slug の翻訳版ではなく原文に当たる
    let found = adapter
        .resolve_relations(&schema, "slug", &["about".to_string()])
        .await
        .unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found["about"].id, "1");
    // `id` なら、翻訳版の行も引ける
    let by_id = adapter
        .resolve_relations(&schema, "id", &["4".to_string()])
        .await
        .unwrap();
    assert_eq!(by_id["4"].id, "4");

    // 言語を指定した引き方と、一覧の言語の絞り込み
    let en = adapter
        .get_content_by_slug(&schema, "about", "en")
        .await
        .unwrap()
        .unwrap();
    assert_eq!((en.id.as_str(), en.locale.as_str()), ("4", "en"));
    assert_eq!(en.source_id.as_deref(), Some("1"));
    assert_eq!(
        adapter
            .get_content(&schema, "about")
            .await
            .unwrap()
            .unwrap()
            .id,
        "1"
    );
    let ids = |filter: LocaleFilter| {
        let adapter = &adapter;
        let schema = &schema;
        async move {
            let mut ids: Vec<String> = adapter
                .list_contents_page(
                    schema,
                    &ContentListQuery {
                        locale: filter,
                        ..Default::default()
                    },
                )
                .await
                .unwrap()
                .records
                .into_iter()
                .map(|r| r.id)
                .collect();
            ids.sort();
            ids
        }
    };
    assert_eq!(ids(LocaleFilter::Source).await, ["1", "3"]);
    assert_eq!(ids(LocaleFilter::Translations).await, ["4"]);
    assert_eq!(ids(LocaleFilter::Only("en".into())).await, ["4"]);
    assert_eq!(ids(LocaleFilter::All).await, ["1", "3", "4"]);
    // 翻訳版の更新は版の番号を持ち、原文の行は変わらない。一意のフィールド（sku）は写さない
    let mut updated = en.clone();
    updated.source_revision = Some(7);
    adapter.update_content(&schema, &updated).await.unwrap();
    adapter.mirror_shared_fields(&schema, &old).await.unwrap();
    let en = adapter
        .get_content_by_slug(&schema, "about", "en")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(en.source_revision, Some(7));

    // 公開版: 同じ slug を言語ごとに公開でき、言語を指定して引ける
    let publish = |mut record: ContentRecord, locale: &str, source: Option<&str>| {
        record.status = "published".to_string();
        record.published_at = Some("2026-01-03T00:00:00Z".to_string());
        record.locale = locale.to_string();
        record.source_id = source.map(str::to_string);
        record
    };
    for record in [
        publish(record("p1", "pub"), "", None),
        publish(record("p2", "pub"), "en", Some("p1")),
    ] {
        let version = aegis_db::ContentVersionRecord {
            content_type: record.content_type.clone(),
            content_id: record.id.clone(),
            revision: 0,
            snapshot_json: serde_json::to_string(&record).unwrap(),
            created_at: "2026-01-03T00:00:00Z".to_string(),
            created_by: None,
            change_note: None,
        };
        adapter
            .insert_content_with_versions(
                &schema,
                &record,
                &[version],
                aegis_db::ContentPublicationChange::PublishVersion(0),
            )
            .await
            .unwrap();
    }
    let published = |locale: &'static str| {
        let (adapter, schema) = (&adapter, &schema);
        async move {
            adapter
                .get_published_content_in(schema, "pub", locale)
                .await
                .unwrap()
                .map(|r| (r.id, r.locale))
        }
    };
    assert_eq!(published("").await, Some(("p1".into(), "".into())));
    assert_eq!(published("en").await, Some(("p2".into(), "en".into())));
    assert_eq!(published("fr").await, None);
    // 公開の一覧も言語で分かれ、`id` なら言語を問わない
    let published_ids = |filter: LocaleFilter| {
        let (adapter, schema) = (&adapter, &schema);
        async move {
            adapter
                .list_published_contents_page(
                    schema,
                    &ContentListQuery {
                        status: Some("published".to_string()),
                        locale: filter,
                        ..Default::default()
                    },
                )
                .await
                .unwrap()
                .records
                .into_iter()
                .map(|r| r.id)
                .collect::<Vec<_>>()
        }
    };
    assert_eq!(published_ids(LocaleFilter::Source).await, ["p1"]);
    assert_eq!(published_ids(LocaleFilter::Only("en".into())).await, ["p2"]);
    assert_eq!(published_ids(LocaleFilter::All).await.len(), 2);
    assert_eq!(
        adapter
            .get_published_content_in(&schema, "p2", "")
            .await
            .unwrap()
            .map(|r| r.locale),
        Some("en".to_string())
    );

    // タグは原文に付く。翻訳版を見る一覧のタグの絞り込みは、原文のタグを引き継ぐ
    let tag = aegis_db::TagRecord {
        id: "tag1".to_string(),
        slug: "lang".to_string(),
        name: "Language".to_string(),
        description: None,
        created_at: "2026-01-03".to_string(),
        updated_at: "2026-01-03".to_string(),
    };
    adapter.insert_tag(&tag).await.unwrap();
    adapter
        .set_content_tags("i18nup", "p1", &["tag1".to_string()], "2026-01-03")
        .await
        .unwrap();
    let tagged = |filter: LocaleFilter| {
        let (adapter, schema) = (&adapter, &schema);
        async move {
            let query = ContentListQuery {
                status: Some("published".to_string()),
                locale: filter,
                tag_id: Some("tag1".to_string()),
                ..Default::default()
            };
            let mut published: Vec<String> = adapter
                .list_published_contents_page(schema, &query)
                .await
                .unwrap()
                .records
                .into_iter()
                .map(|r| r.id)
                .collect();
            published.sort();
            let mut stored: Vec<String> = adapter
                .list_contents_page(
                    schema,
                    &ContentListQuery {
                        locale: query.locale.clone(),
                        tag_id: query.tag_id.clone(),
                        ..Default::default()
                    },
                )
                .await
                .unwrap()
                .records
                .into_iter()
                .filter(|r| r.id.starts_with('p'))
                .map(|r| r.id)
                .collect();
            stored.sort();
            (published, stored)
        }
    };
    assert_eq!(
        tagged(LocaleFilter::Source).await,
        (vec!["p1".to_string()], vec!["p1".to_string()])
    );
    assert_eq!(
        tagged(LocaleFilter::Only("en".into())).await,
        (vec!["p2".to_string()], vec!["p2".to_string()])
    );
    assert_eq!(tagged(LocaleFilter::All).await.0, ["p1", "p2"]);
    assert_eq!(tagged(LocaleFilter::Only("fr".into())).await.0.len(), 0);

    // タグの名前の翻訳: 保存し直すと置き換わり、タグを消すと消える
    let translation = |name: &str| aegis_db::TagTranslation {
        tag_id: "tag1".to_string(),
        locale: "en".to_string(),
        name: name.to_string(),
        description: Some("d".to_string()),
        updated_at: "2026-01-04".to_string(),
    };
    adapter
        .upsert_tag_translation(&translation("One"))
        .await
        .unwrap();
    adapter
        .upsert_tag_translation(&translation("Two"))
        .await
        .unwrap();
    let ids = ["tag1".to_string()];
    let found = adapter
        .list_tag_translations(Some(&ids), Some("en"))
        .await
        .unwrap();
    assert_eq!(found, [translation("Two")]);
    assert!(adapter
        .list_tag_translations(Some(&ids), Some("fr"))
        .await
        .unwrap()
        .is_empty());
    assert_eq!(
        adapter
            .list_tag_translations(None, None)
            .await
            .unwrap()
            .len(),
        1
    );
    assert!(adapter.delete_tag("tag1").await.unwrap());
    assert!(adapter
        .list_tag_translations(None, None)
        .await
        .unwrap()
        .is_empty());
    assert!(!adapter.delete_tag_translation("tag1", "en").await.unwrap());

    // バリエーションの名前と属性の翻訳（バリエーションを消すと一緒に消える）
    let variant = aegis_db::ProductVariantRecord {
        id: "v1".to_string(),
        product_id: "1".to_string(),
        title: "Red".to_string(),
        attributes_json: r#"{"color":"red"}"#.to_string(),
        created_at: "2026-01-01".to_string(),
        updated_at: "2026-01-01".to_string(),
        ..Default::default()
    };
    adapter.upsert_product_variant(&variant).await.unwrap();
    let variant_translation = |title: &str| aegis_db::VariantTranslation {
        variant_id: "v1".to_string(),
        locale: "en".to_string(),
        title: title.to_string(),
        attributes_json: r#"{"color":"rouge"}"#.to_string(),
        updated_at: "2026-01-02".to_string(),
    };
    adapter
        .upsert_variant_translation(&variant_translation("One"))
        .await
        .unwrap();
    adapter
        .upsert_variant_translation(&variant_translation("Two"))
        .await
        .unwrap();
    let ids = ["v1".to_string()];
    let found = adapter
        .list_variant_translations(Some(&ids), Some("en"))
        .await
        .unwrap();
    assert_eq!(found, [variant_translation("Two")]);
    let mut localized = variant.clone();
    localized.localize(&found[0]);
    assert_eq!(localized.title, "Two");
    assert_eq!(localized.attributes_json, r#"{"color":"rouge"}"#);
    assert!(adapter
        .list_variant_translations(Some(&ids), Some("fr"))
        .await
        .unwrap()
        .is_empty());
    assert!(adapter.delete_product_variant("v1").await.unwrap());
    assert!(adapter
        .list_variant_translations(None, None)
        .await
        .unwrap()
        .is_empty());
    adapter.upsert_product_variant(&variant).await.unwrap();
    adapter
        .upsert_variant_translation(&variant_translation("Three"))
        .await
        .unwrap();
    assert_eq!(
        adapter
            .delete_product_variants_by_product_id("1")
            .await
            .unwrap(),
        1
    );
    assert!(adapter
        .list_variant_translations(None, None)
        .await
        .unwrap()
        .is_empty());

    let columns = adapter.content_columns(&schema).await.unwrap();
    let column = |name: &str| columns.iter().find(|c| c.name == name).cloned().unwrap();
    assert!(!column("slug").unique);
    assert!(column("sku").unique);
    assert!(column("i18n_locale").has_default);
}

#[tokio::test]
async fn sqlite_upgrades_legacy_content_table() {
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    let adapter = SqliteAdapter::new(pool.clone());
    adapter.init().await.unwrap();
    for sql in [
        legacy_table("TEXT", "TEXT"),
        format!("CREATE INDEX idx_{TABLE}_custom ON {TABLE} (legacy_note)"),
        LEGACY_ROW.to_string(),
    ] {
        sqlx::query(AssertSqlSafe(sql))
            .execute(&pool)
            .await
            .unwrap();
    }
    check_upgrade(&adapter, |sql| {
        let pool = pool.clone();
        async move { sqlx::query(AssertSqlSafe(sql)).execute(&pool).await.is_ok() }
    })
    .await;
    // 表を作り直しても、自分で足した索引は残る
    let indexes: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name = 'idx_content_i18nup_custom'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(indexes, 1);
}

fn is_port_reachable(host_port: &str) -> bool {
    let Ok(addr) = host_port.parse() else {
        return false;
    };
    std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(150)).is_ok()
}

/// 実機の DB の接続先。起動していなければ `None`
fn server_url(variable: &str, host_port: &str, default: &str) -> Option<String> {
    match env::var(variable) {
        Ok(url) => Some(url),
        Err(_) if is_port_reachable(host_port) => Some(default.to_string()),
        Err(_) => {
            eprintln!(
                "Skipping test: {host_port} is not reachable (start with task docker:dbs:up)"
            );
            None
        }
    }
}

#[tokio::test]
async fn postgres_upgrades_legacy_content_table_real_db() {
    let Some(url) = server_url(
        "POSTGRES_URL",
        "127.0.0.1:5432",
        "postgres://aegis:password@127.0.0.1:5432/aegis_test",
    ) else {
        return;
    };
    let Ok(adapter) = PostgresAdapter::connect(&url, 5).await else {
        eprintln!("Skipping test: failed to connect to Postgres");
        return;
    };
    aegis_db::test_support::cleanup_postgres(&adapter)
        .await
        .expect("cleanup postgres");
    adapter.init().await.unwrap();
    let pool = sqlx::postgres::PgPool::connect(&url).await.unwrap();
    for sql in [
        format!("DROP TABLE IF EXISTS {TABLE}"),
        legacy_table("TEXT", "VARCHAR(255)"),
        LEGACY_ROW.to_string(),
    ] {
        sqlx::query(AssertSqlSafe(sql))
            .execute(&pool)
            .await
            .unwrap();
    }
    check_upgrade(&adapter, |sql| {
        let pool = pool.clone();
        async move { sqlx::query(AssertSqlSafe(sql)).execute(&pool).await.is_ok() }
    })
    .await;
    sqlx::query(AssertSqlSafe(format!("DROP TABLE {TABLE}")))
        .execute(&pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn mysql_upgrades_legacy_content_table_real_db() {
    let Some(url) = server_url(
        "MYSQL_URL",
        "127.0.0.1:3306",
        "mysql://aegis:password@127.0.0.1:3306/aegis_test",
    ) else {
        return;
    };
    let Ok(adapter) = MySqlAdapter::connect(&url, 5).await else {
        eprintln!("Skipping test: failed to connect to MySql");
        return;
    };
    aegis_db::test_support::cleanup_mysql(&adapter)
        .await
        .expect("cleanup mysql");
    adapter.init().await.unwrap();
    let pool = sqlx::mysql::MySqlPool::connect(&url).await.unwrap();
    for sql in [
        format!("DROP TABLE IF EXISTS {TABLE}"),
        // MySQL の TEXT は既定値を持てないが、ここでは値を必ず入れる
        legacy_table("LONGTEXT", "VARCHAR(64)"),
        LEGACY_ROW.to_string(),
    ] {
        sqlx::query(AssertSqlSafe(sql))
            .execute(&pool)
            .await
            .unwrap();
    }
    check_upgrade(&adapter, |sql| {
        let pool = pool.clone();
        async move { sqlx::query(AssertSqlSafe(sql)).execute(&pool).await.is_ok() }
    })
    .await;
    sqlx::query(AssertSqlSafe(format!("DROP TABLE {TABLE}")))
        .execute(&pool)
        .await
        .unwrap();
}
