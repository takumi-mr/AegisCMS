//! 商品レビューの「1 注文・1 商品・1 件」の一意の索引（手順 0007）を、SQLite と、コンテナ稼働時は
//! PostgreSQL / MySQL でも確かめる。重複を入れられないこと、手順 0007 が重複のうち最初に投稿された
//! 1 件だけを残して消すこと（古い版の DB を、索引を一意でないものに戻して再現する）

use std::env;
use std::future::Future;

use aegis_db::{DatabaseAdapter, MySqlAdapter, PostgresAdapter, ReviewRecord, SqliteAdapter};

fn review(id: &str, order_id: &str, product_id: &str, created_at: &str) -> ReviewRecord {
    ReviewRecord {
        id: id.to_string(),
        product_id: product_id.to_string(),
        order_id: order_id.to_string(),
        member_id: None,
        author_name: "Hanako".to_string(),
        author_email: "hanako@example.com".to_string(),
        rating: 5,
        title: format!("Review {id}"),
        body: "Good".to_string(),
        status: "approved".to_string(),
        verified_purchase: 1,
        reply: None,
        replied_at: None,
        rejection_reason: None,
        ip: None,
        user_agent: None,
        created_at: created_at.to_string(),
        updated_at: created_at.to_string(),
        locale: String::new(),
    }
}

/// 手順のファイルを文ごとに分ける（`--` の行は除く）
fn statements(sql: &str) -> Vec<String> {
    sql.lines()
        .filter(|line| !line.trim_start().starts_with("--"))
        .collect::<Vec<_>>()
        .join("\n")
        .split(';')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

async fn run_review_uniqueness_test<A, F, Fut>(
    adapter: &A,
    raw: F,
    make_index_non_unique: &str,
    migration: &str,
) where
    A: DatabaseAdapter,
    F: Fn(String) -> Fut,
    Fut: Future<Output = Result<(), String>>,
{
    adapter.init().await.unwrap();

    // 新しい DB: 同じ注文・同じ商品の 2 件目は入らない
    adapter
        .insert_review(&review("r1", "o1", "p1", "2026-11-01T00:00:00Z"))
        .await
        .unwrap();
    assert!(adapter
        .insert_review(&review("r2", "o1", "p1", "2026-11-02T00:00:00Z"))
        .await
        .is_err());
    // 別の商品・別の注文なら入る
    adapter
        .insert_review(&review("r3", "o1", "p2", "2026-11-02T00:00:00Z"))
        .await
        .unwrap();
    adapter
        .insert_review(&review("r4", "o2", "p1", "2026-11-02T00:00:00Z"))
        .await
        .unwrap();

    // 古い版の DB（索引が一意でない）に、重複が入っていた状態を作る
    raw(make_index_non_unique.to_string()).await.unwrap();
    for r in [
        review("r5", "o1", "p1", "2026-11-03T00:00:00Z"),
        // r1 と同じ時刻なら、ID の小さいほうを残す
        review("r0", "o2", "p1", "2026-11-02T00:00:00Z"),
        review("r6", "o2", "p1", "2026-11-04T00:00:00Z"),
    ] {
        adapter.insert_review(&r).await.unwrap();
    }

    // 手順 0007 を流す
    for statement in statements(migration) {
        raw(statement).await.unwrap();
    }

    let mut kept: Vec<String> = Vec::new();
    for (order, product) in [("o1", "p1"), ("o1", "p2"), ("o2", "p1")] {
        let r = adapter
            .get_review_by_order_product(order, product)
            .await
            .unwrap()
            .unwrap();
        kept.push(r.id);
    }
    assert_eq!(kept, vec!["r1", "r3", "r0"]);
    for gone in ["r5", "r4", "r6"] {
        assert!(adapter.get_review(gone).await.unwrap().is_none(), "{gone}");
    }
    // 手順のあとも、重複は入らない
    assert!(adapter
        .insert_review(&review("r7", "o1", "p1", "2026-11-05T00:00:00Z"))
        .await
        .is_err());
}

const SQLITE_MIGRATION: &str =
    include_str!("../migrations/sqlite/0007_unique_review_per_order_product.sql");
const POSTGRES_MIGRATION: &str =
    include_str!("../migrations/postgres/0007_unique_review_per_order_product.sql");
const MYSQL_MIGRATION: &str =
    include_str!("../migrations/mysql/0007_unique_review_per_order_product.sql");

#[tokio::test]
async fn test_sqlite_review_uniqueness() {
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    let adapter = SqliteAdapter::new(pool.clone());
    let raw = |sql: String| {
        let pool = pool.clone();
        async move {
            sqlx::query(sqlx::AssertSqlSafe(sql.clone()))
                .execute(&pool)
                .await
                .map(|_| ())
                .map_err(|e| format!("{sql}: {e}"))
        }
    };
    run_review_uniqueness_test(
        &adapter,
        raw,
        "DROP INDEX idx_aegis_reviews_order_product; \
         CREATE INDEX idx_aegis_reviews_order_product ON _aegis_reviews (order_id, product_id)",
        SQLITE_MIGRATION,
    )
    .await;
}

fn is_port_reachable(host_port: &str) -> bool {
    let Ok(addr) = host_port.parse() else {
        return false;
    };
    std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(150)).is_ok()
}

#[tokio::test]
async fn test_postgres_review_uniqueness_real_db() {
    let custom_url = env::var("POSTGRES_URL").ok();
    if custom_url.is_none() && !is_port_reachable("127.0.0.1:5432") {
        eprintln!("Skipping PostgreSQL test: 127.0.0.1:5432 is not reachable (start with task docker:dbs:up)");
        return;
    }
    let url = custom_url
        .unwrap_or_else(|| "postgres://aegis:password@127.0.0.1:5432/aegis_test".to_string());
    let Ok(adapter) = PostgresAdapter::connect(&url, 5).await else {
        eprintln!("Skipping PostgreSQL test: failed to connect");
        return;
    };
    aegis_db::test_support::cleanup_postgres(&adapter)
        .await
        .expect("cleanup postgres");
    let pool = adapter.pool().clone();
    let raw = |sql: String| {
        let pool = pool.clone();
        async move {
            sqlx::raw_sql(sqlx::AssertSqlSafe(sql.clone()))
                .execute(&pool)
                .await
                .map(|_| ())
                .map_err(|e| format!("{sql}: {e}"))
        }
    };
    run_review_uniqueness_test(
        &adapter,
        raw,
        "DROP INDEX idx_aegis_reviews_order_product; \
         CREATE INDEX idx_aegis_reviews_order_product ON _aegis_reviews (order_id, product_id)",
        POSTGRES_MIGRATION,
    )
    .await;
}

#[tokio::test]
async fn test_mysql_review_uniqueness_real_db() {
    let custom_url = env::var("MYSQL_URL").ok();
    if custom_url.is_none() && !is_port_reachable("127.0.0.1:3306") {
        eprintln!(
            "Skipping MySQL test: 127.0.0.1:3306 is not reachable (start with task docker:dbs:up)"
        );
        return;
    }
    let url = custom_url
        .unwrap_or_else(|| "mysql://aegis:password@127.0.0.1:3306/aegis_test".to_string());
    let Ok(adapter) = MySqlAdapter::connect(&url, 5).await else {
        eprintln!("Skipping MySQL test: failed to connect");
        return;
    };
    aegis_db::test_support::cleanup_mysql(&adapter)
        .await
        .expect("cleanup mysql");
    let pool = adapter.pool().clone();
    let raw = |sql: String| {
        let pool = pool.clone();
        async move {
            sqlx::raw_sql(sqlx::AssertSqlSafe(sql.clone()))
                .execute(&pool)
                .await
                .map(|_| ())
                .map_err(|e| format!("{sql}: {e}"))
        }
    };
    run_review_uniqueness_test(
        &adapter,
        raw,
        "ALTER TABLE _aegis_reviews DROP INDEX idx_aegis_reviews_order_product, \
         ADD INDEX idx_aegis_reviews_order_product (order_id, product_id)",
        MYSQL_MIGRATION,
    )
    .await;
}
