//! 会員の行の、列を限った更新（`update_member_fields`）を SQLite と、コンテナ稼働時は PostgreSQL / MySQL でも確かめる。
//! 変える列だけが変わること（ほかの列を古い値で消さない）、空にする列、状態の条件、同じ値での更新

use std::env;

use aegis_core::Result;
use aegis_db::{
    DatabaseAdapter, MemberChanges, MemberRecord, MySqlAdapter, PostgresAdapter, SqliteAdapter,
};

fn member(id: &str, email: &str) -> MemberRecord {
    MemberRecord {
        locale: String::new(),
        id: id.to_string(),
        email: email.to_string(),
        password_hash: "hash-1".to_string(),
        name: "Hanako".to_string(),
        nickname: Some("hana".to_string()),
        avatar_key: Some("avatars/a.png".to_string()),
        phone: Some("090".to_string()),
        status: "active".to_string(),
        level: "free".to_string(),
        shipping_address_json: None,
        created_at: "2026-11-01T00:00:00Z".to_string(),
        updated_at: "2026-11-01T00:00:00Z".to_string(),
        last_login_at: None,
    }
}

async fn run_member_update_test<A: DatabaseAdapter>(adapter: &A) -> Result<()> {
    adapter.init().await?;
    adapter
        .insert_member(&member("m1", "m1@example.com"))
        .await?;
    adapter
        .insert_member(&member("m2", "m2@example.com"))
        .await?;

    // 管理者がランクを上げた後に、会員がプロフィールを変えても、ランクは消えない
    assert!(
        adapter
            .update_member_fields(
                "m1",
                &MemberChanges {
                    level: Some("vip".into()),
                    ..Default::default()
                },
                "2026-11-02T00:00:00Z",
                None,
            )
            .await?
    );
    assert!(
        adapter
            .update_member_fields(
                "m1",
                &MemberChanges {
                    name: Some("Hanako Yamada".into()),
                    phone: Some(None),
                    shipping_address_json: Some(Some(r#"{"city":"Tokyo"}"#.into())),
                    ..Default::default()
                },
                "2026-11-03T00:00:00Z",
                Some("active"),
            )
            .await?
    );
    let got = adapter.get_member_by_id("m1").await?.unwrap();
    assert_eq!(got.level, "vip");
    assert_eq!(got.name, "Hanako Yamada");
    assert_eq!(got.phone, None);
    assert_eq!(got.nickname.as_deref(), Some("hana"));
    assert_eq!(got.avatar_key.as_deref(), Some("avatars/a.png"));
    assert_eq!(
        got.shipping_address_json.as_deref(),
        Some(r#"{"city":"Tokyo"}"#)
    );
    assert_eq!(got.password_hash, "hash-1");
    assert_eq!(got.updated_at, "2026-11-03T00:00:00Z");

    // 停止された会員には、状態の条件つきの更新は効かない（停止も消さない）
    adapter
        .set_member_status("m1", "suspended", "2026-11-04T00:00:00Z")
        .await?;
    assert!(
        !adapter
            .update_member_fields(
                "m1",
                &MemberChanges {
                    password_hash: Some("hash-2".into()),
                    status: Some("active".into()),
                    ..Default::default()
                },
                "2026-11-05T00:00:00Z",
                Some("active"),
            )
            .await?
    );
    let got = adapter.get_member_by_id("m1").await?.unwrap();
    assert_eq!(got.status, "suspended");
    assert_eq!(got.password_hash, "hash-1");

    // 同じ値・同じ時刻で書いても、行が見つかれば「変えた」と答える（MySQL の変更行数でも）
    let same = MemberChanges {
        level: Some("free".into()),
        ..Default::default()
    };
    assert!(
        adapter
            .update_member_fields("m2", &same, "2026-11-01T00:00:00Z", None)
            .await?
    );
    // 無い会員は `false`
    assert!(
        !adapter
            .update_member_fields("missing", &same, "2026-11-01T00:00:00Z", None)
            .await?
    );
    // 別の会員は変わっていない
    assert_eq!(
        adapter.get_member_by_id("m2").await?.unwrap(),
        member("m2", "m2@example.com")
    );
    Ok(())
}

#[tokio::test]
async fn test_sqlite_member_updates() {
    let adapter = SqliteAdapter::connect("sqlite::memory:", 1).await.unwrap();
    run_member_update_test(&adapter)
        .await
        .expect("SQLite member update test failed");
}

fn is_port_reachable(host_port: &str) -> bool {
    let Ok(addr) = host_port.parse() else {
        return false;
    };
    std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(150)).is_ok()
}

#[tokio::test]
async fn test_postgres_member_updates_real_db() {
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
    run_member_update_test(&adapter)
        .await
        .expect("PostgreSQL member update test failed");
}

#[tokio::test]
async fn test_mysql_member_updates_real_db() {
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
    run_member_update_test(&adapter)
        .await
        .expect("MySQL member update test failed");
}
