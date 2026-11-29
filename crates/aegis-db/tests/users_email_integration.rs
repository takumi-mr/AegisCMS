//! スタッフのメールアドレスの一意の索引（手順 0008）を、SQLite と、コンテナ稼働時は PostgreSQL / MySQL でも確かめる。
//! 同じメールアドレス（大文字・小文字の違いを含む）の 2 人目は保存できず、未設定は何人でもよい

use std::env;

use aegis_db::{DatabaseAdapter, MySqlAdapter, PostgresAdapter, SqliteAdapter, UserRecord};

fn user(id: &str, username: &str, email: Option<&str>) -> UserRecord {
    UserRecord {
        id: id.to_string(),
        username: username.to_string(),
        email: email.map(str::to_string),
        display_name: None,
        role: "editor".to_string(),
        password_hash: "hash".to_string(),
        disabled: false,
        avatar_key: None,
        created_at: "2026-11-01T00:00:00Z".to_string(),
        updated_at: "2026-11-01T00:00:00Z".to_string(),
        pending_approval: false,
        totp_secret: None,
        totp_enabled: false,
        backup_codes: None,
    }
}

async fn run_user_email_test<A: DatabaseAdapter>(adapter: &A) {
    adapter.init().await.unwrap();
    adapter
        .insert_user(&user("u1", "alice", Some("alice@example.com")))
        .await
        .unwrap();
    // 同じメールアドレス・大文字小文字だけ違うメールアドレスの 2 人目は入らない
    assert!(adapter
        .insert_user(&user("u2", "alice2", Some("alice@example.com")))
        .await
        .is_err());
    assert!(adapter
        .insert_user(&user("u3", "alice3", Some("Alice@Example.COM")))
        .await
        .is_err());
    // 未設定は何人でもよい
    for (id, name) in [("u4", "bob"), ("u5", "carol")] {
        adapter.insert_user(&user(id, name, None)).await.unwrap();
    }
    // 更新で他人のメールアドレスにすることもできない
    let mut bob = user("u4", "bob", Some("ALICE@example.com"));
    bob.updated_at = "2026-11-02T00:00:00Z".to_string();
    assert!(adapter.update_user(&bob).await.is_err());
    bob.email = Some("bob@example.com".to_string());
    adapter.update_user(&bob).await.unwrap();
}

#[tokio::test]
async fn test_sqlite_user_email_is_unique() {
    let adapter = SqliteAdapter::connect("sqlite::memory:", 1).await.unwrap();
    run_user_email_test(&adapter).await;
}

fn is_port_reachable(host_port: &str) -> bool {
    let Ok(addr) = host_port.parse() else {
        return false;
    };
    std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(150)).is_ok()
}

#[tokio::test]
async fn test_postgres_user_email_is_unique_real_db() {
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
    run_user_email_test(&adapter).await;
}

#[tokio::test]
async fn test_mysql_user_email_is_unique_real_db() {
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
    run_user_email_test(&adapter).await;
}
