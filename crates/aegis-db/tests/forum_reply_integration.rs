//! 掲示板の返信（`insert_post` に `ReplyGuard` を渡したとき）を SQLite と、コンテナ稼働時は PostgreSQL / MySQL でも
//! 確かめる。ロック済みのスレッドには足さないこと、上限のレス数に達したら同じ文でロックすること、
//! 復元（`None`）はロック済みのスレッドにも戻せること

use std::env;

use aegis_core::AegisError;
use aegis_db::{
    DatabaseAdapter, ForumCategoryRecord, ForumPostRecord, ForumThreadRecord, MySqlAdapter,
    PostgresAdapter, ReplyGuard, SqliteAdapter,
};

const AT: &str = "2026-11-01T00:00:00Z";

fn post(id: &str, thread_id: &str) -> ForumPostRecord {
    ForumPostRecord {
        id: id.to_string(),
        thread_id: thread_id.to_string(),
        post_number: 0,
        author_id: None,
        author_kind: None,
        author_name: "Guest".to_string(),
        body: format!("Body of {id}"),
        status: "approved".to_string(),
        reply_to_post_id: None,
        reply_to_number: None,
        is_deleted: false,
        ip: None,
        user_agent: None,
        created_at: AT.to_string(),
        updated_at: AT.to_string(),
    }
}

async fn run_forum_reply_test<A: DatabaseAdapter>(adapter: &A) {
    adapter.init().await.unwrap();
    adapter
        .insert_category(&ForumCategoryRecord {
            id: "c1".to_string(),
            slug: "general".to_string(),
            name: "General".to_string(),
            description: String::new(),
            position: 0,
            visibility: "public".to_string(),
            created_at: AT.to_string(),
            updated_at: AT.to_string(),
        })
        .await
        .unwrap();
    let thread = ForumThreadRecord {
        id: "t1".to_string(),
        category_id: "c1".to_string(),
        title: "Thread".to_string(),
        author_id: None,
        author_kind: None,
        author_name: "Guest".to_string(),
        status: "approved".to_string(),
        is_pinned: false,
        is_locked: false,
        post_count: 1,
        last_post_at: AT.to_string(),
        created_at: AT.to_string(),
        updated_at: AT.to_string(),
    };
    let mut first = post("p1", "t1");
    first.post_number = 1;
    adapter.insert_thread(&thread, &first).await.unwrap();

    let guard = Some(ReplyGuard {
        auto_lock_post_count: 3,
    });
    // 2 件目は足せる（まだロックしない）。3 件目で上限に達し、同じ文でロックする
    assert_eq!(
        adapter
            .insert_post(&mut post("p2", "t1"), guard)
            .await
            .unwrap(),
        2
    );
    assert!(!adapter.get_thread("t1").await.unwrap().unwrap().is_locked);
    assert_eq!(
        adapter
            .insert_post(&mut post("p3", "t1"), guard)
            .await
            .unwrap(),
        3
    );
    let locked = adapter.get_thread("t1").await.unwrap().unwrap();
    assert!(locked.is_locked);
    assert_eq!(locked.post_count, 3);
    // ロック済みのスレッドには返信できない（レス数も変わらない）
    assert!(matches!(
        adapter.insert_post(&mut post("p4", "t1"), guard).await,
        Err(AegisError::PermissionDenied(_))
    ));
    assert_eq!(
        adapter.get_thread("t1").await.unwrap().unwrap().post_count,
        3
    );
    // 無いスレッドは NotFound
    assert!(matches!(
        adapter.insert_post(&mut post("p5", "missing"), guard).await,
        Err(AegisError::NotFound(_))
    ));
    // 復元はロック済みのスレッドにも戻せる
    assert_eq!(
        adapter
            .insert_post(&mut post("p6", "t1"), None)
            .await
            .unwrap(),
        4
    );
}

#[tokio::test]
async fn test_sqlite_forum_replies() {
    let adapter = SqliteAdapter::connect("sqlite::memory:", 1).await.unwrap();
    run_forum_reply_test(&adapter).await;
}

fn is_port_reachable(host_port: &str) -> bool {
    let Ok(addr) = host_port.parse() else {
        return false;
    };
    std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(150)).is_ok()
}

#[tokio::test]
async fn test_postgres_forum_replies_real_db() {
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
    run_forum_reply_test(&adapter).await;
}

#[tokio::test]
async fn test_mysql_forum_replies_real_db() {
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
    run_forum_reply_test(&adapter).await;
}
