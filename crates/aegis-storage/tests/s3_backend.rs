//! S3 互換ストレージへの要求（手元の簡易な S3 サーバーで受ける）

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use aegis_core::StorageBackend;
use aegis_storage::{S3StorageBackend, S3StorageConfig};
use axum::body::Bytes;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::Router;

type Objects = Arc<Mutex<BTreeMap<String, Vec<u8>>>>;

/// バケット `media` の PUT / GET / DELETE / 一覧。一覧は 1 回に 2 件まで返す
async fn handle(
    State(objects): State<Objects>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    Query(query): Query<BTreeMap<String, String>>,
    body: Bytes,
) -> Response {
    let signed = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("AWS4-HMAC-SHA256 Credential=key-id/"));
    if !signed {
        return StatusCode::FORBIDDEN.into_response();
    }
    let key = uri
        .path()
        .trim_start_matches("/media")
        .trim_start_matches('/')
        .to_string();
    let mut objects = objects.lock().unwrap();
    if key.starts_with("broken/") || query.get("prefix").is_some_and(|p| p == "broken/") {
        return (StatusCode::INTERNAL_SERVER_ERROR, "S3 is broken").into_response();
    }
    match method {
        Method::PUT => {
            if headers.contains_key("if-none-match") && objects.contains_key(&key) {
                return StatusCode::PRECONDITION_FAILED.into_response();
            }
            objects.insert(key, body.to_vec());
            StatusCode::OK.into_response()
        }
        Method::GET if query.contains_key("list-type") => {
            let prefix = query.get("prefix").cloned().unwrap_or_default();
            let after = query.get("continuation-token");
            let mut matching = objects
                .iter()
                .filter(|(k, _)| k.starts_with(&prefix) && after.is_none_or(|a| *k > a));
            let page: Vec<_> = matching.by_ref().take(2).collect();
            let more = matching.next().is_some();
            let mut xml = String::from("<ListBucketResult>");
            for (key, content) in &page {
                xml.push_str(&format!(
                    "<Contents><Key>{key}</Key><Size>{}</Size><LastModified>2026-01-02T03:04:05.000Z</LastModified></Contents>",
                    content.len()
                ));
            }
            xml.push_str(&format!("<IsTruncated>{more}</IsTruncated>"));
            if more {
                let last = page.last().unwrap().0;
                xml.push_str(&format!(
                    "<NextContinuationToken>{last}</NextContinuationToken>"
                ));
            }
            xml.push_str("</ListBucketResult>");
            xml.into_response()
        }
        Method::GET => match objects.get(&key) {
            Some(content) => content.clone().into_response(),
            None => (StatusCode::NOT_FOUND, "NoSuchKey").into_response(),
        },
        Method::DELETE => {
            objects.remove(&key);
            StatusCode::NO_CONTENT.into_response()
        }
        _ => StatusCode::METHOD_NOT_ALLOWED.into_response(),
    }
}

async fn storage() -> S3StorageBackend {
    let app = Router::new()
        .fallback(handle)
        .with_state(Objects::default());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    S3StorageBackend::new(S3StorageConfig {
        bucket: "media".to_string(),
        endpoint: Some(endpoint),
        access_key_id: "key-id".to_string(),
        secret_access_key: "secret".to_string(),
        force_path_style: true,
        ..S3StorageConfig::default()
    })
}

#[tokio::test]
async fn objects_are_written_read_and_deleted() {
    let storage = storage().await;
    let meta = storage
        .put("a/one.txt", b"one", "text/plain")
        .await
        .unwrap();
    assert_eq!((meta.key.as_str(), meta.size), ("a/one.txt", 3));
    assert_eq!(storage.get("a/one.txt").await.unwrap(), b"one");

    // 既にあるキーには書かない
    let skipped = storage
        .put_if_absent("a/one.txt", b"two", "text/plain")
        .await
        .unwrap();
    assert!(skipped.is_none());
    assert_eq!(storage.get("a/one.txt").await.unwrap(), b"one");
    assert!(storage
        .put_if_absent("a/two.txt", b"two", "text/plain")
        .await
        .unwrap()
        .is_some());

    storage.delete("a/one.txt").await.unwrap();
    assert!(storage.get("a/one.txt").await.is_err());
}

#[tokio::test]
async fn listing_follows_continuation_tokens_up_to_the_limit() {
    let storage = storage().await;
    for key in [
        "p/a.png",
        "p/b.png",
        "p/c.png",
        "p/d.png",
        "p/folder/",
        "q/x",
    ] {
        storage.put(key, b"data", "image/png").await.unwrap();
    }
    let all = storage.list("p/", 100).await.unwrap();
    let keys: Vec<&str> = all.iter().map(|o| o.key.as_str()).collect();
    assert_eq!(keys, ["p/a.png", "p/b.png", "p/c.png", "p/d.png"]);
    assert_eq!(all[0].size, 4);
    assert_eq!(all[0].content_type, "image/png");
    assert!(all[0]
        .last_modified
        .as_deref()
        .unwrap()
        .starts_with("2026-01-02T03:04:05"));

    assert_eq!(storage.list("p/", 3).await.unwrap().len(), 3);
}

#[tokio::test]
async fn error_responses_are_reported() {
    let storage = storage().await;
    for error in [
        storage
            .put("broken/a", b"a", "text/plain")
            .await
            .unwrap_err(),
        storage.get("broken/a").await.unwrap_err(),
        storage.delete("broken/a").await.unwrap_err(),
        storage.list("broken/", 10).await.unwrap_err(),
    ] {
        let message = error.to_string();
        assert!(message.contains("500"), "{message}");
        assert!(message.contains("S3 is broken"), "{message}");
    }
}
