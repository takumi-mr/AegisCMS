//! CDN のパージ要求の形（手元の HTTP サーバーで受ける）と、設定の検査

use std::sync::{Arc, Mutex};

use aegis_cache::{create_cdn_purger, CacheTags, CdnConfig, CdnProviderKind};
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::Router;
use serde_json::{json, Value};

type Requests = Arc<Mutex<Vec<(String, HeaderMap, Value)>>>;

/// 受けた要求を記録して、`status` を返すサーバー
async fn api(status: StatusCode) -> (String, Requests) {
    let requests = Requests::default();
    let app =
        Router::new()
            .fallback(
                move |State(requests): State<Requests>,
                      uri: Uri,
                      headers: HeaderMap,
                      body: Bytes| async move {
                    let body = serde_json::from_slice(&body).unwrap_or(Value::Null);
                    requests
                        .lock()
                        .unwrap()
                        .push((uri.path().to_string(), headers, body));
                    (status, "detail from the CDN")
                },
            )
            .with_state(requests.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (url, requests)
}

fn config(provider: CdnProviderKind, base: &str) -> CdnConfig {
    let mut config = CdnConfig {
        enabled: true,
        provider,
        ..Default::default()
    };
    config.timeout_ms = 500;
    config.cloudflare.zone_id = "zone1".to_string();
    config.cloudflare.api_token = "cf-token".to_string();
    config.cloudflare.api_base = format!("{base}/");
    config.fastly.service_id = "svc1".to_string();
    config.fastly.api_token = "fastly-token".to_string();
    config.fastly.api_base = base.to_string();
    config.webhook.endpoint = format!("{base}/hook");
    config.webhook.bearer_token = "hook-token".to_string();
    config
        .webhook
        .headers
        .insert("x-site".to_string(), "blog".to_string());
    config
}

const PROVIDERS: [CdnProviderKind; 3] = [
    CdnProviderKind::Cloudflare,
    CdnProviderKind::Fastly,
    CdnProviderKind::Webhook,
];

#[tokio::test]
async fn cloudflare_requests_carry_the_token_and_the_tags() {
    let (url, requests) = api(StatusCode::OK).await;
    let purger = create_cdn_purger(&config(CdnProviderKind::Cloudflare, &url)).unwrap();
    assert_eq!(purger.name(), "cloudflare");

    // 1 回に送れる数を超えるタグは、分けて送る
    let tags: Vec<String> = (0..40).map(|i| format!("article-{i}")).collect();
    purger.purge_tags(&tags).await.unwrap();
    purger.purge_all().await.unwrap();
    purger.purge_tags(&[]).await.unwrap();

    let requests = requests.lock().unwrap();
    let sent: usize = requests[..requests.len() - 1]
        .iter()
        .map(|(_, _, body)| body["tags"].as_array().unwrap().len())
        .sum();
    assert_eq!(sent, 40);
    assert!(requests.len() > 2, "the tags are split");
    for (path, headers, _) in requests.iter() {
        assert_eq!(path, "/zones/zone1/purge_cache");
        assert_eq!(headers["authorization"], "Bearer cf-token");
    }
    assert_eq!(
        requests.last().unwrap().2,
        json!({ "purge_everything": true })
    );
}

#[tokio::test]
async fn fastly_requests_use_surrogate_keys_and_soft_purge() {
    let (url, requests) = api(StatusCode::OK).await;
    let mut config = config(CdnProviderKind::Fastly, &url);
    let purger = create_cdn_purger(&config).unwrap();
    purger
        .purge_tags(&["a".to_string(), "b".to_string()])
        .await
        .unwrap();
    purger.purge_all().await.unwrap();
    config.fastly.soft_purge = false;
    create_cdn_purger(&config)
        .unwrap()
        .purge_all()
        .await
        .unwrap();

    let requests = requests.lock().unwrap();
    assert_eq!(requests[0].0, "/service/svc1/purge");
    assert_eq!(requests[0].1["fastly-key"], "fastly-token");
    assert_eq!(requests[0].1["surrogate-key"], "a b");
    assert_eq!(requests[0].1["fastly-soft-purge"], "1");
    assert_eq!(requests[1].0, "/service/svc1/purge_all");
    assert!(requests[2].1.get("fastly-soft-purge").is_none());
}

#[tokio::test]
async fn webhook_requests_carry_the_configured_headers() {
    let (url, requests) = api(StatusCode::OK).await;
    let purger = create_cdn_purger(&config(CdnProviderKind::Webhook, &url)).unwrap();
    purger.purge_tags(&["a".to_string()]).await.unwrap();
    purger.purge_all().await.unwrap();

    let requests = requests.lock().unwrap();
    assert_eq!(requests[0].0, "/hook");
    assert_eq!(requests[0].1["authorization"], "Bearer hook-token");
    assert_eq!(requests[0].1["x-site"], "blog");
    assert_eq!(requests[0].2, json!({ "tags": ["a"], "purge_all": false }));
    assert_eq!(requests[1].2, json!({ "tags": [], "purge_all": true }));
}

#[tokio::test]
async fn refused_and_unreachable_requests_are_errors() {
    let (refusing, _) = api(StatusCode::FORBIDDEN).await;
    // 閉じたばかりのポートには、何も待ち受けていない
    let closed = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        format!("http://{}", listener.local_addr().unwrap())
    };
    for provider in PROVIDERS {
        let purger = create_cdn_purger(&config(provider, &refusing)).unwrap();
        for result in [
            purger.purge_tags(&["a".to_string()]).await,
            purger.purge_all().await,
        ] {
            let error = result.unwrap_err().to_string();
            assert!(error.contains("403"), "{error}");
            assert!(error.contains("detail from the CDN"), "{error}");
        }
        let purger = create_cdn_purger(&config(provider, &closed)).unwrap();
        assert!(purger.purge_tags(&["a".to_string()]).await.is_err());
        assert!(purger.purge_all().await.is_err());
    }
}

#[tokio::test]
async fn disabled_and_log_providers_send_nothing() {
    for (enabled, provider, name) in [
        (false, CdnProviderKind::Cloudflare, "none"),
        (true, CdnProviderKind::None, "none"),
        (true, CdnProviderKind::Log, "log"),
    ] {
        let purger = create_cdn_purger(&CdnConfig {
            enabled,
            provider,
            ..Default::default()
        })
        .unwrap();
        assert_eq!(purger.name(), name);
        assert_eq!(purger.is_enabled(), name != "none");
        purger.purge_tags(&["a".to_string()]).await.unwrap();
        purger.purge_all().await.unwrap();
    }
}

#[test]
fn incomplete_settings_are_rejected() {
    type Break = fn(&mut CdnConfig);
    use CdnProviderKind::{Cloudflare, Fastly, Log, Webhook};
    let cases: [(CdnProviderKind, Break, &str); 9] = [
        (Log, |c| c.timeout_ms = 10, "timeout_ms"),
        (Log, |c| c.cache_control = "a\r\nb".into(), "cache_control"),
        (Cloudflare, |c| c.cloudflare.zone_id.clear(), "zone_id"),
        (
            Cloudflare,
            |c| c.cloudflare.api_token = "env:AEGIS_TEST_UNSET".into(),
            "api_token",
        ),
        (
            Cloudflare,
            |c| c.cloudflare.api_base = "ftp://x".into(),
            "api_base",
        ),
        (Fastly, |c| c.fastly.service_id.clear(), "service_id"),
        (
            Fastly,
            |c| c.fastly.api_token = "env:AEGIS_TEST_UNSET".into(),
            "api_token",
        ),
        (Webhook, |c| c.webhook.endpoint.clear(), "endpoint"),
        (Webhook, |c| c.webhook.endpoint = "hook".into(), "endpoint"),
    ];
    for (provider, break_it, expected) in cases {
        let mut config = config(provider, "http://127.0.0.1:1");
        config.validate().unwrap();
        break_it(&mut config);
        let error = config.validate().unwrap_err().to_string();
        assert!(error.contains(expected), "{error}");
        config.enabled = false;
        config.validate().unwrap();
    }
}

#[test]
fn provider_names_are_parsed() {
    for (name, provider) in [
        ("", CdnProviderKind::None),
        ("noop", CdnProviderKind::None),
        ("LOG", CdnProviderKind::Log),
        ("cf", CdnProviderKind::Cloudflare),
        ("fastly", CdnProviderKind::Fastly),
        ("http", CdnProviderKind::Webhook),
    ] {
        assert_eq!(name.parse::<CdnProviderKind>(), Ok(provider), "{name}");
    }
    assert!("akamai".parse::<CdnProviderKind>().is_err());
}

#[test]
fn tags_are_merged_without_duplicates() {
    let mut tags = CacheTags::from_tags(["a", "b", "a"]);
    tags.extend(&CacheTags::from_tags(["b", "c"]));
    assert_eq!(tags.len(), 3);
    assert_eq!(tags.into_tags(), ["a", "b", "c"]);
}
