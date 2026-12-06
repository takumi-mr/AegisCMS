//! 自動翻訳の仕事（`TranslationJobStorage`）を SQLite と、コンテナ稼働時は PostgreSQL / MySQL でも確かめる。
//! 仕事は「原文 × 言語」で 1 行（もう一度入れると最初からやり直す）、処理の権利は 1 台だけが取れる、
//! 処理の最中の仕事は入れ直さない、翻訳の記録の入れ替え

use std::env;

use aegis_core::Result;
use aegis_db::{
    DatabaseAdapter, MySqlAdapter, PostgresAdapter, SqliteAdapter, TranslationJob,
    TranslationJobRelease, JOB_FAILED, JOB_PENDING,
};

const T0: &str = "2026-12-01T00:00:00.000000Z";
const T1: &str = "2026-12-01T00:00:01.000000Z";
const T2: &str = "2026-12-01T00:00:02.000000Z";
const T5: &str = "2026-12-01T00:00:05.000000Z";
const T9: &str = "2026-12-01T00:00:09.000000Z";

fn job(id: &str, content_id: &str, locale: &str, at: &str) -> TranslationJob {
    TranslationJob {
        id: id.to_string(),
        content_type: "article".to_string(),
        content_id: content_id.to_string(),
        locale: locale.to_string(),
        status: JOB_PENDING.to_string(),
        attempts: 0,
        next_attempt_at: at.to_string(),
        locked_until: None,
        last_error: None,
        created_at: at.to_string(),
        updated_at: at.to_string(),
    }
}

async fn run_translation_jobs_test<A: DatabaseAdapter>(adapter: &A) -> Result<()> {
    adapter.init().await?;
    // 2 回目の init（再起動）でも失敗しない
    adapter.init().await?;

    assert!(
        adapter
            .enqueue_translation_job(&job("j1", "c1", "ja", T0))
            .await?
    );
    assert!(
        adapter
            .enqueue_translation_job(&job("j2", "c1", "fr", T1))
            .await?
    );
    assert!(
        adapter
            .enqueue_translation_job(&job("j3", "c2", "ja", T9))
            .await?
    );

    // T2 の時点で処理するのは j1, j2（古い順）
    let due = adapter.due_translation_jobs(T2, 10).await?;
    let ids: Vec<_> = due.iter().map(|j| j.id.as_str()).collect();
    assert_eq!(ids, ["j1", "j2"]);
    assert_eq!(adapter.due_translation_jobs(T2, 1).await?.len(), 1);

    // 権利は 1 台だけが取れる。取った仕事は期限まで取り出されない
    assert!(adapter.claim_translation_job("j1", T2, T5).await?);
    assert!(!adapter.claim_translation_job("j1", T2, T5).await?);
    let ids: Vec<_> = adapter
        .due_translation_jobs(T2, 10)
        .await?
        .into_iter()
        .map(|j| j.id)
        .collect();
    assert_eq!(ids, ["j2"]);

    // 処理の最中の仕事は入れ直さない（元の行は 1 つのまま）
    assert!(
        !adapter
            .enqueue_translation_job(&job("j4", "c1", "ja", T2))
            .await?
    );
    assert_eq!(adapter.list_translation_jobs("c1").await?.len(), 2);

    // 失敗を残して手放すと、期限が過ぎるまで取り出されない。権利が今のものでなければ書かない
    let release = TranslationJobRelease {
        id: "j1".to_string(),
        status: JOB_PENDING.to_string(),
        attempts: 1,
        next_attempt_at: T9.to_string(),
        last_error: Some("deepl: 429".to_string()),
        updated_at: T2.to_string(),
        lease: T5.to_string(),
    };
    assert!(
        !adapter
            .release_translation_job(&TranslationJobRelease {
                lease: "other".to_string(),
                ..release.clone()
            })
            .await?
    );
    assert!(adapter.release_translation_job(&release).await?);
    let listed = adapter.list_translation_jobs("c1").await?;
    assert_eq!(listed[0].locale, "fr");
    let j1 = listed.iter().find(|j| j.id == "j1").unwrap();
    assert_eq!(
        (j1.attempts, j1.last_error.as_deref()),
        (1, Some("deepl: 429"))
    );
    assert!(j1.locked_until.is_none());

    // 待っている仕事をもう一度入れると、最初からやり直す形になる（行は増えない）
    assert!(
        adapter
            .enqueue_translation_job(&job("j5", "c1", "ja", T5))
            .await?
    );
    let j1 = adapter
        .list_translation_jobs("c1")
        .await?
        .into_iter()
        .find(|j| j.locale == "ja")
        .unwrap();
    assert_eq!(
        (j1.id.as_str(), j1.attempts, j1.next_attempt_at.as_str()),
        ("j1", 0, T5)
    );
    assert!(j1.last_error.is_none());

    // 失敗した仕事（`failed`）は取り出されないが、もう一度入れるとやり直す
    assert!(adapter.claim_translation_job("j1", T5, T9).await?);
    assert!(
        adapter
            .release_translation_job(&TranslationJobRelease {
                status: JOB_FAILED.to_string(),
                attempts: 5,
                last_error: Some("unsupported".to_string()),
                lease: T9.to_string(),
                ..release.clone()
            })
            .await?
    );
    assert!(adapter
        .due_translation_jobs(T9, 10)
        .await?
        .iter()
        .all(|j| j.id != "j1"));
    assert!(
        adapter
            .enqueue_translation_job(&job("j6", "c1", "ja", T9))
            .await?
    );
    assert_eq!(
        adapter
            .list_translation_jobs("c1")
            .await?
            .iter()
            .find(|j| j.id == "j1")
            .map(|j| j.status.as_str()),
        Some(JOB_PENDING)
    );

    // 終わった仕事は消える（権利が今のものでなければ消さない）
    assert!(adapter.claim_translation_job("j2", T2, T5).await?);
    assert!(!adapter.complete_translation_job("j2", "other").await?);
    assert!(adapter.complete_translation_job("j2", T5).await?);
    assert_eq!(adapter.list_translation_jobs("c1").await?.len(), 1);
    assert_eq!(adapter.delete_translation_jobs("c1").await?, 1);
    assert_eq!(adapter.list_translation_jobs("c2").await?.len(), 1);

    // 翻訳の記録は入れ替わる
    assert_eq!(adapter.get_translation_state("t1").await?, None);
    adapter
        .put_translation_state("t1", r#"{"a":1}"#, T0)
        .await?;
    adapter
        .put_translation_state("t1", r#"{"a":2}"#, T1)
        .await?;
    assert_eq!(
        adapter.get_translation_state("t1").await?.as_deref(),
        Some(r#"{"a":2}"#)
    );
    adapter.delete_translation_state("t1").await?;
    assert_eq!(adapter.get_translation_state("t1").await?, None);
    Ok(())
}

#[tokio::test]
async fn test_sqlite_translation_jobs() {
    let adapter = SqliteAdapter::connect("sqlite::memory:", 1).await.unwrap();
    run_translation_jobs_test(&adapter)
        .await
        .expect("SQLite translation jobs test failed");
}

fn is_port_reachable(host_port: &str) -> bool {
    let Ok(addr) = host_port.parse() else {
        return false;
    };
    std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(150)).is_ok()
}

#[tokio::test]
async fn test_postgres_translation_jobs_real_db() {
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
    run_translation_jobs_test(&adapter)
        .await
        .expect("PostgreSQL translation jobs test failed");
}

#[tokio::test]
async fn test_mysql_translation_jobs_real_db() {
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
    run_translation_jobs_test(&adapter)
        .await
        .expect("MySQL translation jobs test failed");
}
