//! パッケージの保存（`_aegis_packages`）を SQLite と、コンテナ稼働時は PostgreSQL / MySQL でも確かめる

use std::env;

use aegis_db::{DatabaseAdapter, MySqlAdapter, PackageRecord, PostgresAdapter, SqliteAdapter};

async fn run_packages_test<A: DatabaseAdapter>(adapter: &A) {
    adapter.init().await.unwrap();
    let name = format!("it-{}", std::process::id());
    let record = |sha: &str| PackageRecord {
        kind: "plugin".to_string(),
        name: name.clone(),
        sha256: sha.to_string(),
    };

    // 64 KiB を超えるバイト列（MySQL の BLOB では入らない大きさ）を、そのまま読み戻せる
    let data: Vec<u8> = (0..3 * 1024 * 1024).map(|i| (i % 256) as u8).collect();
    adapter.save_package(&record("first"), &data).await.unwrap();
    assert_eq!(
        adapter.get_package("plugin", &name).await.unwrap(),
        Some(data)
    );

    adapter
        .save_package(&record("second"), b"new")
        .await
        .unwrap();
    let saved: Vec<_> = adapter
        .list_packages()
        .await
        .unwrap()
        .into_iter()
        .filter(|p| p.name == name)
        .collect();
    assert_eq!(saved, vec![record("second")]);
    assert_eq!(adapter.get_package("theme", &name).await.unwrap(), None);

    assert!(adapter.delete_package("plugin", &name).await.unwrap());
    assert!(!adapter.delete_package("plugin", &name).await.unwrap());
}

#[tokio::test]
async fn test_sqlite_packages() {
    let adapter = SqliteAdapter::connect("sqlite::memory:", 1).await.unwrap();
    run_packages_test(&adapter).await;
}

fn is_port_reachable(host_port: &str) -> bool {
    let Ok(addr) = host_port.parse() else {
        return false;
    };
    std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(150)).is_ok()
}

#[tokio::test]
async fn test_postgres_packages_real_db() {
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
    run_packages_test(&adapter).await;
}

#[tokio::test]
async fn test_mysql_packages_real_db() {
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
    run_packages_test(&adapter).await;
}
