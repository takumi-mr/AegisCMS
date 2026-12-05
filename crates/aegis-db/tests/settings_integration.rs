//! 設定の「無ければ入れる」（`insert_setting_if_absent`）を SQLite と、コンテナ稼働時は PostgreSQL / MySQL でも確かめる。
//! 最初の 1 回だけが入り、あとからの値で上書きしないこと（OAuth の署名鍵を初回起動の同時実行で取り違えない）

use std::env;

use aegis_db::{DatabaseAdapter, MySqlAdapter, PostgresAdapter, SqliteAdapter};

async fn run_settings_test<A: DatabaseAdapter>(adapter: &A) {
    adapter.init().await.unwrap();
    assert!(adapter
        .insert_setting_if_absent("test.key", "first")
        .await
        .unwrap());
    assert!(!adapter
        .insert_setting_if_absent("test.key", "second")
        .await
        .unwrap());
    let settings = adapter.list_settings().await.unwrap();
    assert_eq!(settings.get("test.key").map(String::as_str), Some("first"));
    // 上書きは今までどおり set_setting で
    adapter.set_setting("test.key", "third").await.unwrap();
    let settings = adapter.list_settings().await.unwrap();
    assert_eq!(settings.get("test.key").map(String::as_str), Some("third"));
    adapter
        .apply_settings(&[
            ("test.key", None),
            ("test.batch", Some("committed".to_string())),
        ])
        .await
        .unwrap();
    let settings = adapter.list_settings().await.unwrap();
    assert!(!settings.contains_key("test.key"));
    assert_eq!(
        settings.get("test.batch").map(String::as_str),
        Some("committed")
    );
}

#[tokio::test]
async fn test_sqlite_insert_setting_if_absent() {
    let adapter = SqliteAdapter::connect("sqlite::memory:", 1).await.unwrap();
    run_settings_test(&adapter).await;
}

#[tokio::test]
async fn settings_batch_rolls_back_earlier_writes_on_error() {
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    let adapter = SqliteAdapter::new(pool.clone());
    adapter.init().await.unwrap();
    adapter.set_setting("test.key", "original").await.unwrap();
    sqlx::query(
        "CREATE TRIGGER reject_test_setting BEFORE INSERT ON _aegis_settings
         WHEN NEW.name = 'test.reject'
         BEGIN SELECT RAISE(ABORT, 'Rejected test setting'); END;",
    )
    .execute(&pool)
    .await
    .unwrap();

    assert!(adapter
        .apply_settings(&[
            ("test.key", None),
            ("test.reject", Some("value".to_string()))
        ])
        .await
        .is_err());
    let settings = adapter.list_settings().await.unwrap();
    assert_eq!(
        settings.get("test.key").map(String::as_str),
        Some("original")
    );
}

fn is_port_reachable(host_port: &str) -> bool {
    let Ok(addr) = host_port.parse() else {
        return false;
    };
    std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(150)).is_ok()
}

#[tokio::test]
async fn test_postgres_insert_setting_if_absent_real_db() {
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
    run_settings_test(&adapter).await;
}

#[tokio::test]
async fn test_mysql_insert_setting_if_absent_real_db() {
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
    run_settings_test(&adapter).await;
}
