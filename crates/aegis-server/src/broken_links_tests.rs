//! リンク切れ検査の、サーバーに接続できないときの内部リンクの判定（DB の公開内容で確かめる）

use std::collections::HashMap;

use aegis_ast::BlockNode;
use aegis_db::ContentRecord;
use aegis_runtime::PluginSupervisor;

use crate::broken_links::BrokenLinksService;
use crate::state::AppState;

async fn insert(state: &AppState, content_type: &str, slug: &str, status: &str, links: &[&str]) {
    let schema = state.schemas.read().await[content_type].clone();
    let blocks: Vec<BlockNode> = links
        .iter()
        .map(|link| BlockNode::paragraph(format!("[link]({link})")))
        .collect();
    let record = ContentRecord {
        id: format!("{content_type}-{slug}"),
        content_type: content_type.to_string(),
        title: slug.to_string(),
        slug: slug.to_string(),
        status: status.to_string(),
        blocks_json: serde_json::to_string(&blocks).unwrap(),
        author_id: None,
        published_at: (status == "published").then(|| "2026-11-01T00:00:00Z".to_string()),
        unpublish_at: None,
        created_at: "2026-11-01T00:00:00Z".to_string(),
        updated_at: "2026-11-01T00:00:00Z".to_string(),
        custom_fields: HashMap::new(),
        locale: String::new(),
        source_id: None,
        source_revision: None,
    };
    state.db.insert_content(&schema, &record).await.unwrap();
}

/// 自分自身への問い合わせがすぐ失敗するように、URL にならないホストを指定する
async fn offline_state() -> AppState {
    let mut config = crate::config::AegisConfig::default();
    config.server.host = "[offline".to_string();
    crate::test_support::test_app_state(config, PluginSupervisor::new(), Vec::new()).await
}

#[tokio::test]
async fn links_to_published_content_are_valid_and_the_rest_are_reported() {
    let state = offline_state().await;
    insert(&state, "page", "about", "published", &[]).await;
    insert(&state, "page", "secret", "draft", &[]).await;
    insert(&state, "article", "news", "published", &[]).await;

    let valid = [
        "/",
        "/search?q=a",
        "/feed.xml",
        "/tags",
        "/articles/news",
        "/articles/news#top",
        "/about",
        "/news",
    ];
    let broken = [
        "/articles/gone",
        "/category/gone",
        "/tags/gone",
        "/secret",
        "/no-such-page",
    ];
    let links: Vec<&str> = valid.iter().chain(&broken).copied().collect();
    insert(&state, "article", "index", "published", &links).await;

    let report = BrokenLinksService::new().run_scan(&state).await.unwrap();

    assert_eq!(report.total_links_checked, links.len());
    let mut reported: Vec<&str> = report
        .items
        .iter()
        .map(|item| item.target_url.as_str())
        .collect();
    reported.sort_unstable();
    let mut expected = broken.to_vec();
    expected.sort_unstable();
    assert_eq!(reported, expected);
    assert!(report
        .items
        .iter()
        .all(|item| item.status_code == Some(404) && !item.is_external));
}

#[tokio::test]
async fn links_to_internal_addresses_are_reported_without_being_requested() {
    let state = offline_state().await;
    insert(
        &state,
        "article",
        "index",
        "published",
        &["http://127.0.0.1:1/admin"],
    )
    .await;

    let report = BrokenLinksService::new().run_scan(&state).await.unwrap();

    assert_eq!(report.broken_count, 1);
    assert!(report.items[0].is_external);
    assert_eq!(report.items[0].status_code, None);
}
