//! サブスクの更新（`update_subscription`）を SQLite と、コンテナ稼働時は PostgreSQL / MySQL でも確かめる。
//! 解約した契約は、解約以外の写しで戻らないこと（遅れて届いた Stripe の通知・同時の更新で解約を消さない）

use std::env;

use aegis_db::{
    DatabaseAdapter, MySqlAdapter, PostgresAdapter, SqliteAdapter, SubscriptionRecord,
    SUBSCRIPTION_ACTIVE, SUBSCRIPTION_CANCELLED, SUBSCRIPTION_PAST_DUE,
};

fn subscription() -> SubscriptionRecord {
    SubscriptionRecord {
        id: "s1".to_string(),
        member_id: Some("m1".to_string()),
        plan_id: "monthly".to_string(),
        level: "paid".to_string(),
        status: SUBSCRIPTION_ACTIVE.to_string(),
        stripe_customer_id: "cus_1".to_string(),
        stripe_subscription_id: "sub_1".to_string(),
        current_period_end: "2026-12-10T00:00:00Z".to_string(),
        cancel_at_period_end: false,
        created_at: "2026-11-10T00:00:00Z".to_string(),
        updated_at: "2026-11-10T00:00:00Z".to_string(),
    }
}

async fn run_subscription_update_test<A: DatabaseAdapter>(adapter: &A) {
    adapter.init().await.unwrap();
    let mut s = subscription();
    adapter.insert_subscription(&s).await.unwrap();

    s.status = SUBSCRIPTION_PAST_DUE.to_string();
    assert!(adapter.update_subscription(&s).await.unwrap());
    s.status = SUBSCRIPTION_CANCELLED.to_string();
    assert!(adapter.update_subscription(&s).await.unwrap());

    // 解約のあとに「有効」の写しが来ても戻らない
    let mut revived = s.clone();
    revived.status = SUBSCRIPTION_ACTIVE.to_string();
    revived.updated_at = "2026-11-11T00:00:00Z".to_string();
    assert!(!adapter.update_subscription(&revived).await.unwrap());
    let stored = adapter.get_subscription("s1").await.unwrap().unwrap();
    assert_eq!(stored.status, SUBSCRIPTION_CANCELLED);
    assert_eq!(stored.updated_at, "2026-11-10T00:00:00Z");

    // 解約のままの更新はできる
    s.cancel_at_period_end = true;
    s.updated_at = "2026-11-12T00:00:00Z".to_string();
    assert!(adapter.update_subscription(&s).await.unwrap());
    assert_eq!(adapter.get_subscription("s1").await.unwrap().unwrap(), s);
}

#[tokio::test]
async fn test_sqlite_subscription_updates() {
    let adapter = SqliteAdapter::connect("sqlite::memory:", 1).await.unwrap();
    run_subscription_update_test(&adapter).await;
}

fn is_port_reachable(host_port: &str) -> bool {
    let Ok(addr) = host_port.parse() else {
        return false;
    };
    std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(150)).is_ok()
}

#[tokio::test]
async fn test_postgres_subscription_updates_real_db() {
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
    run_subscription_update_test(&adapter).await;
}

#[tokio::test]
async fn test_mysql_subscription_updates_real_db() {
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
    run_subscription_update_test(&adapter).await;
}
