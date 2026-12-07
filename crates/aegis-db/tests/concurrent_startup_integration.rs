//! 複数台が同時に起動しても、コンテンツの表と宣言的クエリの副表の準備が失敗しないこと
//! （docs/scaling.md）。コンテナ稼働時の PostgreSQL / MySQL で確かめる（SQLite は 1 台構成）

use std::collections::HashMap;
use std::env;
use std::sync::Arc;

use aegis_db::published_columns::PublishedColumnsPlan;
use aegis_db::{DatabaseAdapter, MySqlAdapter, PostgresAdapter};
use aegis_schema::{QueryDefinition, SchemaDefinition};

const SERVERS: usize = 4;
const ROUNDS: usize = 5;

async fn run_concurrent_startup_test<A: DatabaseAdapter + 'static>(servers: Vec<Arc<A>>) {
    servers[0].init().await.unwrap();
    let stamp = jiff::Timestamp::now().as_millisecond();
    for round in 0..ROUNDS {
        // 毎回、まだ表の無い型で、空の状態からの起動にする
        let content_type = format!("boot{stamp}r{round}");
        let schema: SchemaDefinition = serde_json::from_value(serde_json::json!({
            "content_type": content_type,
            "label": "Boot",
            "fields": [{ "name": "rating", "type": "integer", "index": true }]
        }))
        .unwrap();
        let query: QueryDefinition = serde_json::from_value(serde_json::json!({
            "name": "top",
            "from": content_type,
            "order_by": [{ "field": "rating", "dir": "desc" }],
            "limit": 3
        }))
        .unwrap();
        let schemas = HashMap::from([(content_type.clone(), schema.clone())]);
        let plan = PublishedColumnsPlan::build(&[query], &[schema], jiff::tz::TimeZone::UTC);

        let mut starting = tokio::task::JoinSet::new();
        for server in &servers {
            let (server, schemas, plan) = (server.clone(), schemas.clone(), plan.clone());
            starting.spawn(async move {
                server.run_migrations(&schemas).await?;
                server.configure_published_columns(plan).await
            });
        }
        while let Some(result) = starting.join_next().await {
            result.unwrap().unwrap();
        }
    }
}

fn is_port_reachable(host_port: &str) -> bool {
    let Ok(addr) = host_port.parse() else {
        return false;
    };
    std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(150)).is_ok()
}

#[tokio::test]
async fn test_postgres_concurrent_startup_real_db() {
    let custom_url = env::var("POSTGRES_URL").ok();
    if custom_url.is_none() && !is_port_reachable("127.0.0.1:5432") {
        eprintln!("Skipping PostgreSQL test: 127.0.0.1:5432 is not reachable (start with task docker:dbs:up)");
        return;
    }
    let url = custom_url
        .unwrap_or_else(|| "postgres://aegis:password@127.0.0.1:5432/aegis_test".to_string());
    // 1 台ごとに別の接続プール。接続が 1 本でも、ロックの接続で詰まらないことも兼ねて確かめる
    let mut servers = Vec::new();
    for _ in 0..SERVERS {
        match PostgresAdapter::connect(&url, 1).await {
            Ok(adapter) => servers.push(Arc::new(adapter)),
            Err(e) => {
                eprintln!("Skipping PostgreSQL test: failed to connect ({e})");
                return;
            }
        }
    }
    run_concurrent_startup_test(servers).await;
}

#[tokio::test]
async fn test_mysql_concurrent_startup_real_db() {
    let custom_url = env::var("MYSQL_URL").ok();
    if custom_url.is_none() && !is_port_reachable("127.0.0.1:3306") {
        eprintln!(
            "Skipping MySQL test: 127.0.0.1:3306 is not reachable (start with task docker:dbs:up)"
        );
        return;
    }
    let url = custom_url
        .unwrap_or_else(|| "mysql://aegis:password@127.0.0.1:3306/aegis_test".to_string());
    // 1 台ごとに別の接続プール。接続が 1 本でも、ロックの接続で詰まらないことも兼ねて確かめる
    let mut servers = Vec::new();
    for _ in 0..SERVERS {
        match MySqlAdapter::connect(&url, 1).await {
            Ok(adapter) => servers.push(Arc::new(adapter)),
            Err(e) => {
                eprintln!("Skipping MySQL test: failed to connect ({e})");
                return;
            }
        }
    }
    run_concurrent_startup_test(servers).await;
}
