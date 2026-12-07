//! 翻訳版のコンテンツ API（docs/i18n.md 3 と 8）の結合テスト（実際のルーターを通す）

use std::sync::Arc;

use aegis_runtime::PluginSupervisor;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::{json, Value};
use tower::ServiceExt;

use crate::config::AegisConfig;
use crate::state::AppState;

struct Site {
    state: Arc<AppState>,
    editor: String,
}

async fn site(locales: &[&str]) -> Site {
    site_with(locales, |_| {}).await
}

async fn site_with(locales: &[&str], configure: impl FnOnce(&mut AegisConfig)) -> Site {
    let mut config = AegisConfig::default();
    config.i18n.default_locale = "ja".to_string();
    config.i18n.locales = locales.iter().map(|l| l.to_string()).collect();
    configure(&mut config);
    // 同梱の記事と同じ形: `excerpt` は訳す値、`custom_meta` は共通の値
    let article = aegis_schema::SchemaLoader::load_from_str(
        "content_type: article
label: Articles
fields:
  - name: excerpt
    type: string
    translatable: true
  - name: custom_meta
    type: jsonb
    nullable: true
  - name: category_id
    type: relation
    target: category.id
    nullable: true
",
    )
    .unwrap();
    let category = aegis_schema::SchemaLoader::load_from_str(
        "content_type: category
label: Categories
fields:
  - name: description
    type: text
    nullable: true
    translatable: true
",
    )
    .unwrap();
    let page = aegis_schema::SchemaLoader::load_from_str(
        "content_type: page
label: Pages
",
    )
    .unwrap();
    let state = crate::test_support::test_app_state(
        config,
        PluginSupervisor::new(),
        vec![article, category, page],
    )
    .await;
    let state = if state.config.tags.enabled {
        let tags = aegis_tags::TagService::new(state.db.clone(), state.config.tags.clone());
        state.with_tags(tags)
    } else {
        state
    };
    let state = Arc::new(state);
    let editor = state
        .sessions
        .create_session("admin1", "admin", Default::default(), None)
        .await
        .unwrap()
        .id;
    Site { state, editor }
}

impl Site {
    async fn send(&self, method: &str, path: &str, body: Option<Value>) -> (StatusCode, Value) {
        let mut request = Request::builder()
            .method(method)
            .uri(path)
            .header("authorization", format!("Bearer {}", self.editor));
        if body.is_some() {
            request = request.header("content-type", "application/json");
        }
        let response = crate::app::router(&self.state.config, self.state.clone())
            .oneshot(
                request
                    .body(Body::from(body.map(|b| b.to_string()).unwrap_or_default()))
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let text = String::from_utf8_lossy(&bytes).to_string();
        (
            status,
            serde_json::from_str(&text).unwrap_or(Value::String(text)),
        )
    }

    async fn page(&self, path: &str) -> StatusCode {
        self.get(path).await.0
    }

    /// 公開ページ（ログインなし）の状態・`Location`・本文
    async fn get(&self, path: &str) -> (StatusCode, String, String) {
        let response = crate::app::router(&self.state.config, self.state.clone())
            .oneshot(Request::builder().uri(path).body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let location = response
            .headers()
            .get("location")
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        (
            status,
            location,
            String::from_utf8_lossy(&bytes).replace("&#x2f;", "/"),
        )
    }

    /// 原文の記事を公開して、`locale` の翻訳版（公開済み）を作る
    async fn translated(&self, slug: &str, title: &str, translation_slug: &str) -> (Value, Value) {
        let (status, source) = self
            .send(
                "POST",
                "/api/v1/contents/article",
                Some(json!({
                    "title": title, "slug": slug, "status": "published",
                    "blocks": [{ "name": "core/paragraph", "text": "本文" }],
                })),
            )
            .await;
        assert_eq!(status, StatusCode::CREATED, "{source}");
        let (status, created) = self
            .send(
                "POST",
                &format!("/api/v1/contents/article/{slug}/translations"),
                Some(json!({ "locale": "en", "title": "Hello", "slug": translation_slug })),
            )
            .await;
        assert_eq!(status, StatusCode::CREATED, "{created}");
        let id = created["id"].as_str().unwrap();
        let (status, published) = self
            .send(
                "PUT",
                &format!("/api/v1/contents/article/{id}"),
                Some(
                    json!({ "title": "Hello", "slug": translation_slug, "status": "published",
                    "blocks": [{ "name": "core/paragraph", "text": "Body" }] }),
                ),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{published}");
        (source, published)
    }

    /// 公開した原文の記事（`custom_meta` は共通の値、`excerpt` は訳す値）
    async fn source(&self) -> Value {
        let (status, body) = self
            .send(
                "POST",
                "/api/v1/contents/article",
                Some(json!({
                    "title": "こんにちは",
                    "slug": "hello",
                    "status": "published",
                    "blocks": [{ "name": "core/paragraph", "text": "本文" }],
                    "fields": { "excerpt": "要約", "custom_meta": { "color": "red" } },
                })),
            )
            .await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        body
    }
}

#[tokio::test]
async fn translations_need_multilingual_support() {
    let site = site(&[]).await;
    site.source().await;
    let (status, body) = site
        .send(
            "POST",
            "/api/v1/contents/article/hello/translations",
            Some(json!({ "locale": "en" })),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    let (status, list) = site
        .send("GET", "/api/v1/contents/article/hello/translations", None)
        .await;
    assert_eq!((status, list), (StatusCode::OK, json!([])));
    // 多言語対応が無いと、応答に言語は出ない
    let (_, item) = site
        .send("GET", "/api/v1/contents/article/hello", None)
        .await;
    assert!(item.get("locale").is_none(), "{item}");
}

#[tokio::test]
async fn the_site_languages_are_listed_for_admin_studio() {
    let off = site(&[]).await;
    let (status, info) = off.send("GET", "/api/v1/i18n", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        info,
        json!({ "enabled": false, "default_locale": "", "locales": [], "auto_translate": false })
    );
    let on = site(&["ja", "en", "fr"]).await;
    let (_, info) = on.send("GET", "/api/v1/i18n", None).await;
    assert_eq!(info["enabled"], true);
    assert_eq!(info["default_locale"], "ja");
    assert_eq!(info["locales"], json!(["en", "fr"]));
    // 翻訳の提供元がないので自動翻訳のボタンは出さない
    assert_eq!(info["auto_translate"], false);
}

#[tokio::test]
async fn creates_a_draft_translation_copied_from_the_source() {
    let site = site(&["ja", "en"]).await;
    let source = site.source().await;
    assert_eq!(source["locale"], "ja");

    let (status, created) = site
        .send(
            "POST",
            "/api/v1/contents/article/hello/translations",
            Some(json!({ "locale": "en", "title": "Hello", "fields": { "excerpt": "Summary" } })),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["locale"], "en");
    assert_eq!(created["source_id"], source["id"]);
    assert_eq!(created["status"], "draft");
    assert_eq!(created["title"], "Hello");
    // slug と本文は原文のまま、共通の値は原文と同じ
    assert_eq!(created["slug"], "hello");
    assert_eq!(created["blocks"][0]["text"], "本文");
    assert_eq!(created["fields"]["excerpt"], "Summary");
    assert_eq!(created["fields"]["custom_meta"], json!({ "color": "red" }));
    assert_eq!(created["outdated"], false);

    // 同じ言語は 2 つ作れない。原文の言語・知らない言語・訳せない値も断る
    for (body, expected) in [
        (json!({ "locale": "en" }), StatusCode::CONFLICT),
        (json!({ "locale": "ja" }), StatusCode::BAD_REQUEST),
        (json!({ "locale": "fr" }), StatusCode::BAD_REQUEST),
    ] {
        let (status, reply) = site
            .send(
                "POST",
                "/api/v1/contents/article/hello/translations",
                Some(body),
            )
            .await;
        assert_eq!(status, expected, "{reply}");
    }
    let (status, _) = site
        .send(
            "POST",
            "/api/v1/contents/article/hello/translations",
            Some(json!({ "locale": "ja", "fields": { "custom_meta": {} } })),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let id = created["id"].as_str().unwrap();
    let (status, _) = site
        .send(
            "POST",
            &format!("/api/v1/contents/article/{id}/translations"),
            Some(json!({ "locale": "en" })),
        )
        .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "translation of a translation"
    );

    // 一覧: 既定は原文だけ。`locale` で翻訳版、`*` で全部
    let (_, list) = site.send("GET", "/api/v1/contents/article", None).await;
    let items = |value: &Value| -> Vec<String> {
        value["contents"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["locale"].as_str().unwrap().to_string())
            .collect()
    };
    assert_eq!(items(&list), ["ja"]);
    let (_, list) = site
        .send("GET", "/api/v1/contents/article?locale=en", None)
        .await;
    assert_eq!(items(&list), ["en"]);
    let (_, list) = site
        .send("GET", "/api/v1/contents/article?locale=*", None)
        .await;
    assert_eq!(items(&list).len(), 2);
    let (status, _) = site
        .send("GET", "/api/v1/contents/article?locale=fr", None)
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // 取得: slug は言語を付けると翻訳版、付けなければ原文。一覧の API もある
    let (_, item) = site
        .send("GET", "/api/v1/contents/article/hello", None)
        .await;
    assert_eq!(item["locale"], "ja");
    let (_, item) = site
        .send("GET", "/api/v1/contents/article/hello?locale=en", None)
        .await;
    assert_eq!(item["title"], "Hello");
    let (_, translations) = site
        .send("GET", "/api/v1/contents/article/hello/translations", None)
        .await;
    assert_eq!(translations[0]["locale"], "en");
}

#[tokio::test]
async fn source_changes_mark_translations_outdated_and_shared_values_follow() {
    let site = site(&["ja", "en"]).await;
    site.source().await;
    let (_, created) = site
        .send(
            "POST",
            "/api/v1/contents/article/hello/translations",
            Some(json!({ "locale": "en", "title": "Hello" })),
        )
        .await;
    let id = created["id"].as_str().unwrap().to_string();

    // 原文の共通の値を変えると、翻訳版にも写る。原文が進んだので、翻訳版は古い
    let (status, body) = site
        .send(
            "PUT",
            "/api/v1/contents/article/hello",
            Some(json!({
                "title": "こんにちは", "slug": "hello",
                "blocks": [{ "name": "core/paragraph", "text": "新しい本文" }],
                "fields": { "excerpt": "要約", "custom_meta": { "color": "blue" } },
            })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, item) = site
        .send("GET", &format!("/api/v1/contents/article/{id}"), None)
        .await;
    assert_eq!(item["fields"]["custom_meta"], json!({ "color": "blue" }));
    assert_eq!(item["outdated"], true);

    // 翻訳版を保存すると確認したことになり、共通の値は原文のまま（送った値は使わない）
    let (status, body) = site
        .send(
            "PUT",
            &format!("/api/v1/contents/article/{id}"),
            Some(json!({
                "title": "Hello", "slug": "hello",
                "blocks": [{ "name": "core/paragraph", "text": "New body" }],
                "fields": { "custom_meta": { "color": "green" } },
            })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["locale"], "en");
    assert_eq!(body["outdated"], false);
    assert_eq!(body["fields"]["custom_meta"], json!({ "color": "blue" }));
}

#[tokio::test]
async fn restoring_a_translation_keeps_the_source_version_its_text_was_checked_against() {
    let site = site(&["ja", "en"]).await;
    site.source().await;
    let (_, created) = site
        .send(
            "POST",
            "/api/v1/contents/article/hello/translations",
            Some(json!({ "locale": "en", "title": "Hello" })),
        )
        .await;
    let id = created["id"].as_str().unwrap().to_string();
    let path = format!("/api/v1/contents/article/{id}");

    // 原文が進んで、翻訳版を確認し直す（版 2）
    let (status, body) = site
        .send(
            "PUT",
            "/api/v1/contents/article/hello",
            Some(json!({
                "title": "こんにちは", "slug": "hello",
                "blocks": [{ "name": "core/paragraph", "text": "新しい本文" }],
            })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = site
        .send(
            "PUT",
            &path,
            Some(json!({
                "title": "Hello", "slug": "hello",
                "blocks": [{ "name": "core/paragraph", "text": "New body" }],
            })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["outdated"], false);

    // 最新の版を戻しても、確認済みのまま
    let (status, body) = site
        .send("POST", &format!("{path}/versions/2/restore"), None)
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["outdated"], false, "{body}");

    // 原文が進む前の版を戻すと、その文章は古い原文に対するものなので「訳が古い」と出る
    let (status, body) = site
        .send("POST", &format!("{path}/versions/1/restore"), None)
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["outdated"], true, "{body}");
    assert_eq!(body["locale"], "en");
}

#[tokio::test]
async fn the_list_shows_the_state_of_each_translation() {
    let site = site(&["ja", "en", "fr"]).await;
    site.source().await;
    let (_, created) = site
        .send(
            "POST",
            "/api/v1/contents/article/hello/translations",
            Some(json!({ "locale": "en", "title": "Hello" })),
        )
        .await;
    let id = created["id"].as_str().unwrap().to_string();
    let states = |list: &Value| list["contents"][0]["translations"].clone();

    let (status, list) = site
        .send("GET", "/api/v1/contents/article?view=summary", None)
        .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(list["contents"].as_array().unwrap().len(), 1);
    // 翻訳の無い言語（fr）は含まない
    assert_eq!(
        states(&list),
        json!([{ "locale": "en", "status": "draft", "outdated": false }])
    );

    // 原文が進むと、訳が古い
    let (status, body) = site
        .send(
            "PUT",
            "/api/v1/contents/article/hello",
            Some(json!({
                "title": "こんにちは", "slug": "hello",
                "blocks": [{ "name": "core/paragraph", "text": "新しい本文" }],
            })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, list) = site
        .send("GET", "/api/v1/contents/article?view=summary", None)
        .await;
    assert_eq!(states(&list)[0]["outdated"], true, "{list}");

    // 翻訳版の行には付かない
    let (_, all) = site
        .send(
            "GET",
            "/api/v1/contents/article?view=summary&locale=*",
            None,
        )
        .await;
    let translation = all["contents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == id.as_str())
        .unwrap();
    assert!(translation.get("translations").is_none(), "{translation}");
}

#[tokio::test]
async fn a_page_slug_cannot_be_a_language_prefix() {
    let site = site(&["ja", "en"]).await;
    for slug in ["en", "ja"] {
        let (status, body) = site
            .send(
                "POST",
                "/api/v1/contents/page",
                Some(json!({ "title": "P", "slug": slug })),
            )
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert!(body["error"].as_str().unwrap().contains("language prefix"));
    }
    let (status, body) = site
        .send(
            "POST",
            "/api/v1/contents/page",
            Some(json!({ "title": "About", "slug": "about" })),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    // 名前を言語の接頭辞にする更新も断る
    let (status, _) = site
        .send(
            "PUT",
            "/api/v1/contents/page/about",
            Some(json!({ "title": "About", "slug": "en" })),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // 言語を足す前からあるページは、起動の検査が見つける
    let schemas = site.state.schemas.read().await.clone();
    let mut later = site.state.config.i18n.clone();
    assert!(later
        .check_page_slugs(&*site.state.db, &schemas)
        .await
        .is_ok());
    later.locales.push("about".to_string());
    let err = later
        .check_page_slugs(&*site.state.db, &schemas)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("'about'"), "{err}");
}

#[tokio::test]
async fn changing_the_default_locale_is_refused_once_translations_exist() {
    let site = site(&["ja", "en"]).await;
    let schemas = site.state.schemas.read().await.clone();
    let config = site.state.config.i18n.clone();
    let db = &*site.state.db;
    // 翻訳版が無いうちは変えてよい（記録を直す）
    assert!(config.check_default_locale(db, &schemas).await.is_ok());
    let mut en_first = config.clone();
    en_first.default_locale = "en".to_string();
    assert!(en_first.check_default_locale(db, &schemas).await.is_ok());
    assert!(config.check_default_locale(db, &schemas).await.is_ok());

    site.source().await;
    site.send(
        "POST",
        "/api/v1/contents/article/hello/translations",
        Some(json!({ "locale": "en", "title": "Hello" })),
    )
    .await;
    assert!(config.check_default_locale(db, &schemas).await.is_ok());
    // 翻訳版のある言語（en）を原文の言語にすると、止める
    let err = en_first
        .check_default_locale(db, &schemas)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("default_locale"), "{err}");
    // 翻訳版の無い言語へ変えても、記録と違うので止める
    let mut fr_first = config.clone();
    fr_first.locales.push("fr".to_string());
    fr_first.default_locale = "fr".to_string();
    assert!(fr_first.check_default_locale(db, &schemas).await.is_err());
    // 元に戻せば通る
    assert!(config.check_default_locale(db, &schemas).await.is_ok());
}

#[tokio::test]
async fn related_articles_of_a_translation_follow_the_tags_of_its_source() {
    let site = site_with(&["ja", "en"], |config| config.tags.enabled = true).await;
    let (_, tag) = site
        .send(
            "POST",
            "/api/v1/tags",
            Some(json!({ "name": "言語", "slug": "lang" })),
        )
        .await;
    let tag_id = tag["id"].as_str().unwrap().to_string();
    // A と B は同じタグ。C はタグ無し（新着の候補）。A と B と C は英語の翻訳版を持つ
    for (slug, title, tagged) in [("a", "A", true), ("b", "B", true), ("c", "C", false)] {
        site.translated(slug, title, &format!("{slug}-en")).await;
        if tagged {
            let (status, _) = site
                .send(
                    "PUT",
                    &format!("/api/v1/contents/article/{slug}/tags"),
                    Some(json!({ "tag_ids": [tag_id] })),
                )
                .await;
            assert_eq!(status, StatusCode::OK);
        }
    }
    let schema = site.state.schemas.read().await["article"].clone();
    let current = site
        .state
        .db
        .get_content_by_slug(&schema, "a-en", "en")
        .await
        .unwrap()
        .unwrap();
    assert!(current.is_translation());
    let related = crate::i18n::scope(
        "en".to_string(),
        site.state
            .related_strategy
            .find_related(&site.state, &schema, &current, 2),
    )
    .await;
    let slugs: Vec<&str> = related.iter().map(|r| r.slug.as_str()).collect();
    // 同じタグの B が先頭（翻訳版の slug）。自分自身（A）は入らない
    assert_eq!(slugs.first(), Some(&"b-en"), "{slugs:?}");
    assert!(!slugs.contains(&"a-en"), "{slugs:?}");
}

#[tokio::test]
async fn the_headless_api_serves_a_language_with_locale() {
    let site = site_with(&["ja", "en"], |config| config.headless.enabled = true).await;
    let (_, translation) = site.translated("hello", "こんにちは", "hello-en").await;
    let id = translation["id"].as_str().unwrap().to_string();

    // 省略は原文の言語
    let (status, _, body) = site.get("/api/v1/public/contents/article/hello").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let item: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(item["title"], "こんにちは");
    assert!(item.get("locale").is_none(), "{item}");

    // 翻訳版は、その言語の slug か原文の slug で引ける。`locale` と `source_id` が付く
    let (status, _, body) = site
        .get("/api/v1/public/contents/article/hello-en?locale=en")
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let item: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(item["title"], "Hello");
    assert_eq!(item["locale"], "en");
    assert_eq!(item["id"], id.as_str());
    assert!(item["source_id"].is_string());

    // 一覧も言語ごと（原文は含まない）
    let (_, _, body) = site.get("/api/v1/public/contents/article?locale=en").await;
    let list: Value = serde_json::from_str(&body).unwrap();
    let items = list["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{body}");
    assert_eq!(items[0]["locale"], "en");
    let (_, _, body) = site.get("/api/v1/public/contents/article").await;
    let list: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(list["items"].as_array().unwrap().len(), 1, "{body}");
    assert!(list["items"][0].get("locale").is_none());

    // 知らない言語は 400
    let (status, _, _) = site
        .get("/api/v1/public/contents/article/hello?locale=fr")
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // 原文を非公開にすると、翻訳版も見えない
    let (status, _) = site
        .send(
            "PUT",
            "/api/v1/contents/article/hello",
            Some(json!({ "title": "こんにちは", "slug": "hello", "status": "draft" })),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) = site
        .get("/api/v1/public/contents/article/hello-en?locale=en")
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn translations_do_not_leak_into_public_pages_and_follow_the_source_on_delete() {
    let site = site(&["ja", "en"]).await;
    let source = site.source().await;
    let (_, created) = site
        .send(
            "POST",
            "/api/v1/contents/article/hello/translations",
            Some(json!({ "locale": "en", "slug": "hello-en", "title": "Hello" })),
        )
        .await;
    let id = created["id"].as_str().unwrap().to_string();
    let (status, body) = site
        .send(
            "PUT",
            &format!("/api/v1/contents/article/{id}"),
            Some(json!({ "title": "Hello", "slug": "hello-en", "status": "published" })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // 公開した翻訳版でも、言語の URL ができるまでは、今の公開ページには出ない
    assert_eq!(site.page("/articles/hello").await, StatusCode::OK);
    assert_eq!(site.page("/articles/hello-en").await, StatusCode::NOT_FOUND);

    // 原文を消すと、翻訳版も消える
    let (status, body) = site
        .send("DELETE", "/api/v1/contents/article/hello", None)
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    let (status, _) = site
        .send("GET", &format!("/api/v1/contents/article/{id}"), None)
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let _ = source;
}

#[tokio::test]
async fn public_pages_follow_the_language_prefix() {
    let site = site(&["ja", "en"]).await;
    site.translated("hello", "こんにちは", "hello-en").await;
    // 翻訳の無い記事
    let (status, _) = site
        .send(
            "POST",
            "/api/v1/contents/article",
            Some(json!({ "title": "日本語だけ", "slug": "only-ja", "status": "published" })),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);

    // 原文の言語は今までと同じ（翻訳版の slug では開けない）
    let (status, _, body) = site.get("/articles/hello").await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        body.contains("こんにちは") && !body.contains(">Hello<"),
        "{body}"
    );
    assert_eq!(site.page("/articles/hello-en").await, StatusCode::NOT_FOUND);

    // 翻訳版は言語の接頭辞の下。リンクも同じ言語、ほかの言語へのリンクがある
    let (status, _, body) = site.get("/en/articles/hello-en").await;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body.contains("Hello") && body.contains("Body"), "{body}");
    assert!(
        body.contains("href=\"/en/\""),
        "links keep the language: {body}"
    );
    assert!(
        body.contains("hreflang=\"ja\"") && body.contains("/articles/hello\""),
        "{body}"
    );
    assert!(body.contains("lang=\"en\""), "{body}");
    // 翻訳版の無い記事は、翻訳先の言語では 404（hide）
    assert_eq!(
        site.page("/en/articles/only-ja").await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(site.page("/en/articles/hello").await, StatusCode::NOT_FOUND);

    // 一覧とフィードも、その言語の翻訳版だけ
    let (_, _, list) = site.get("/en/articles").await;
    assert!(
        list.contains("/en/articles/hello-en") && !list.contains("only-ja"),
        "{list}"
    );
    let (_, _, home) = site.get("/").await;
    assert!(
        home.contains("only-ja") && !home.contains("hello-en"),
        "{home}"
    );
    let (status, _, feed) = site.get("/en/feed.xml").await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        feed.contains("/en/articles/hello-en") && !feed.contains("only-ja"),
        "{feed}"
    );
    let (_, _, sitemap) = site.get("/sitemap.xml").await;
    assert!(sitemap.contains("/en/articles/hello-en"), "{sitemap}");

    // 既定の言語の接頭辞は、接頭辞の無い URL へ寄せる
    let (status, location, _) = site.get("/ja/articles/hello?x=1").await;
    assert_eq!(status, StatusCode::MOVED_PERMANENTLY);
    assert_eq!(location, "/articles/hello?x=1");
    assert_eq!(site.page("/fr/articles/hello").await, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn translations_are_hidden_with_their_source_and_fallback_shows_the_source() {
    let site = site_with(&["ja", "en"], |config| {
        config.i18n.fallback = crate::i18n::Fallback::Default;
    })
    .await;
    let (source, _) = site.translated("hello", "こんにちは", "hello-en").await;
    // 翻訳の無い記事は、既定の言語の内容を出す（hide ではない）
    let (status, _) = site
        .send(
            "POST",
            "/api/v1/contents/article",
            Some(json!({ "title": "日本語だけ", "slug": "only-ja", "status": "published" })),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, _, body) = site.get("/en/articles/only-ja").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body.contains("日本語だけ"), "{body}");
    // 一覧は、翻訳のあるものは翻訳、無いものは原文
    let (_, _, list) = site.get("/en/articles").await;
    assert!(
        list.contains("/en/articles/hello-en") && list.contains("only-ja"),
        "{list}"
    );

    // 原文を非公開にすると、翻訳版も見えない（翻訳版が公開のままでも）
    let id = source["id"].as_str().unwrap();
    let (status, body) = site
        .send(
            "PUT",
            &format!("/api/v1/contents/article/{id}"),
            Some(json!({ "title": "こんにちは", "slug": "hello", "status": "draft" })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        site.page("/en/articles/hello-en").await,
        StatusCode::NOT_FOUND
    );
}

/// カテゴリ・タグ・サイト名は、翻訳先の言語の URL で、その言語の名前が出る
#[tokio::test]
async fn categories_tags_and_the_site_name_follow_the_language() {
    let site = site_with(&["ja", "en"], |config| {
        config.tags.enabled = true;
        config.theme.site_title = "ひなた".to_string();
    })
    .await;
    // カテゴリ（原文と翻訳版）
    let (status, category) = site
        .send(
            "POST",
            "/api/v1/contents/category",
            Some(json!({ "title": "技術", "slug": "tech", "status": "published" })),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{category}");
    let category_id = category["id"].as_str().unwrap().to_string();
    let (status, tr) = site
        .send(
            "POST",
            "/api/v1/contents/category/tech/translations",
            Some(json!({ "locale": "en", "title": "Technology", "slug": "technology" })),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{tr}");
    let (status, _) = site
        .send(
            "PUT",
            &format!("/api/v1/contents/category/{}", tr["id"].as_str().unwrap()),
            Some(json!({ "title": "Technology", "slug": "technology", "status": "published" })),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    // 記事（カテゴリとタグ付き。タグは原文だけに付ける）
    let (status, tag) = site
        .send(
            "POST",
            "/api/v1/tags",
            Some(json!({ "name": "言語", "slug": "lang" })),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{tag}");
    let tag_id = tag["id"].as_str().unwrap().to_string();
    let (source, _) = {
        let (status, source) = site
            .send(
                "POST",
                "/api/v1/contents/article",
                Some(json!({
                    "title": "こんにちは", "slug": "hello", "status": "published",
                    "fields": { "category_id": category_id },
                })),
            )
            .await;
        assert_eq!(status, StatusCode::CREATED, "{source}");
        (source, ())
    };
    let (status, _) = site
        .send(
            "PUT",
            "/api/v1/contents/article/hello/tags",
            Some(json!({ "tag_ids": [tag_id] })),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, created) = site
        .send(
            "POST",
            "/api/v1/contents/article/hello/translations",
            Some(json!({ "locale": "en", "title": "Hello", "slug": "hello-en" })),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let (status, _) = site
        .send(
            "PUT",
            &format!(
                "/api/v1/contents/article/{}",
                created["id"].as_str().unwrap()
            ),
            Some(json!({ "title": "Hello", "slug": "hello-en", "status": "published" })),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    // 翻訳版にはタグを直接付けられない（原文のものに従う）
    let (status, _) = site
        .send(
            "PUT",
            &format!(
                "/api/v1/contents/article/{}/tags",
                created["id"].as_str().unwrap()
            ),
            Some(json!({ "tag_ids": [] })),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let _ = source;

    // タグの翻訳（名前と説明）。slug は共通
    let (status, saved) = site
        .send(
            "PUT",
            &format!("/api/v1/tags/{tag_id}/translations/en"),
            Some(json!({ "name": "Languages", "description": "About languages" })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let (_, list) = site
        .send("GET", &format!("/api/v1/tags/{tag_id}/translations"), None)
        .await;
    assert_eq!(list[0]["locale"], "en");
    let (status, _) = site
        .send(
            "PUT",
            &format!("/api/v1/tags/{tag_id}/translations/ja"),
            Some(json!({ "name": "x" })),
        )
        .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "the default language is the tag itself"
    );
    let (status, _) = site
        .send(
            "PUT",
            &format!("/api/v1/tags/{tag_id}/translations/fr"),
            Some(json!({ "name": "x" })),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // サイト名
    let (status, body) = site
        .send(
            "PUT",
            "/api/v1/site",
            Some(json!({ "translations": { "en": { "title": "Hinata", "description": "A sunny site" } } })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["translations"]["en"]["title"], "Hinata");

    // 翻訳先の言語の記事ページ: カテゴリ・タグ・サイト名はその言語のもの
    let (status, _, page) = site.get("/en/articles/hello-en").await;
    assert_eq!(status, StatusCode::OK, "{page}");
    assert!(page.contains("Hinata"), "site name: {page}");
    assert!(!page.contains("ひなた"), "{page}");
    // 原文の言語は今までどおり
    let (_, _, ja) = site.get("/articles/hello").await;
    assert!(ja.contains("ひなた") && !ja.contains("Hinata"), "{ja}");

    // タグのページ: 翻訳版の記事が並び、名前は翻訳（slug は共通）
    let (status, _, tag_page) = site.get("/en/tags/lang").await;
    assert_eq!(status, StatusCode::OK, "{tag_page}");
    assert!(
        tag_page.contains("Languages") && tag_page.contains("/en/articles/hello-en"),
        "{tag_page}"
    );
    let (_, _, tag_ja) = site.get("/tags/lang").await;
    assert!(
        tag_ja.contains("言語") && tag_ja.contains("/articles/hello"),
        "{tag_ja}"
    );
    assert!(!tag_ja.contains("hello-en"), "{tag_ja}");

    // カテゴリのページ: 翻訳版の slug で開け、翻訳版の記事が並ぶ
    let (status, _, cat_page) = site.get("/en/category/technology").await;
    assert_eq!(status, StatusCode::OK, "{cat_page}");
    assert!(
        cat_page.contains("Technology") && cat_page.contains("/en/articles/hello-en"),
        "{cat_page}"
    );
    assert_eq!(
        site.page("/en/category/tech").await,
        StatusCode::NOT_FOUND,
        "the source slug is not a translation's address"
    );
    let (status, _, cat_ja) = site.get("/category/tech").await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        cat_ja.contains("技術") && !cat_ja.contains("hello-en"),
        "{cat_ja}"
    );

    // タグの翻訳を消すと、原文の言語の名前に戻る
    let (status, _) = site
        .send(
            "DELETE",
            &format!("/api/v1/tags/{tag_id}/translations/en"),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, _, tag_page) = site.get("/en/tags/lang").await;
    assert!(
        tag_page.contains("言語") && !tag_page.contains("Languages"),
        "{tag_page}"
    );
}

/// 商品: 翻訳版の商品ページ・カート・注文は、原文の商品（ID・在庫）にそろう
#[tokio::test]
async fn product_translations_share_the_source_product_stock_and_orders() {
    let mut config = AegisConfig::default();
    config.i18n.default_locale = "ja".to_string();
    config.i18n.locales = vec!["ja".to_string(), "en".to_string()];
    config.commerce.enabled = true;
    let product: aegis_schema::SchemaDefinition = serde_json::from_value(json!({
        "content_type": "product",
        "label": "Products",
        "fields": [
            { "name": "price", "type": "integer", "required": true },
            { "name": "stock", "type": "integer", "nullable": true }
        ]
    }))
    .unwrap();
    let state =
        crate::test_support::test_app_state(config, PluginSupervisor::new(), vec![product]).await;
    let deps = state.commerce_deps();
    let commerce =
        aegis_commerce::CommerceService::new(state.config.commerce.clone(), deps).unwrap();
    let state = Arc::new(state.with_commerce(commerce));
    let admin = state
        .sessions
        .create_session("admin1", "admin", Default::default(), None)
        .await
        .unwrap()
        .id;
    let site = Site {
        state,
        editor: admin,
    };

    let (status, source) = site
        .send(
            "POST",
            "/api/v1/contents/product",
            Some(
                json!({ "title": "マグ", "slug": "mug", "status": "published",
                "fields": { "price": 1200, "stock": 3 } }),
            ),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{source}");
    let source_id = source["id"].as_str().unwrap().to_string();
    let (status, created) = site
        .send(
            "POST",
            "/api/v1/contents/product/mug/translations",
            Some(json!({ "locale": "en", "title": "Mug", "slug": "mug-en" })),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["fields"]["price"], 1200, "price is shared");
    let translation_id = created["id"].as_str().unwrap().to_string();
    let (status, _) = site
        .send(
            "PUT",
            &format!("/api/v1/contents/product/{translation_id}"),
            Some(json!({ "title": "Mug", "slug": "mug-en", "status": "published" })),
        )
        .await;
    assert_eq!(status, StatusCode::OK);

    // 翻訳版の商品ページ: 翻訳版の名前で、カートに入れる ID は原文のもの
    let (status, _, page) = site.get("/en/products/mug-en").await;
    assert_eq!(status, StatusCode::OK, "{page}");
    assert!(page.contains("Mug"), "{page}");
    assert!(
        page.contains(&source_id) && !page.contains(&translation_id),
        "{page}"
    );
    assert_eq!(site.page("/products/mug-en").await, StatusCode::NOT_FOUND);
    let (_, _, list) = site.get("/en/products").await;
    assert!(list.contains("/en/products/mug-en"), "{list}");

    // 翻訳版の ID で注文しても、原文の商品として注文され、在庫は原文の行から減る
    let (status, order) = site
        .send(
            "POST",
            "/api/v1/shop/checkout",
            Some(json!({
                "items": [{ "product": translation_id, "quantity": 2 }],
                "email": "buyer@example.com",
                "name": "Buyer",
                "shipping_address": { "postal_code": "100-0001", "region": "Tokyo", "city": "Chiyoda", "line1": "1-1" }
            })),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{order}");
    assert_eq!(
        order["order"]["lines"][0]["product_id"], source_id,
        "{order}"
    );
    let (_, current) = site
        .send(
            "GET",
            &format!("/api/v1/contents/product/{source_id}"),
            None,
        )
        .await;
    assert_eq!(current["fields"]["stock"], 1);
    // 翻訳版のページに出る在庫は、原文の今の値
    let (_, _, page) = site.get("/en/products/mug-en").await;
    assert!(!page.contains("\"stock\":3"), "{page}");

    let first_id = order["order"]["id"].as_str().unwrap().to_string();
    // 言語の接頭辞の下で注文すると、注文の言語を記録し、明細の名前は翻訳版のもの。戻り先もその言語のページ
    let (status, order) = site
        .send(
            "POST",
            "/en/api/v1/shop/checkout",
            Some(json!({
                "items": [{ "product": "mug", "quantity": 1 }],
                "email": "buyer@example.com",
                "name": "Buyer",
                "shipping_address": { "postal_code": "100-0001", "region": "Tokyo", "city": "Chiyoda", "line1": "1-1" }
            })),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{order}");
    assert_eq!(order["order"]["lines"][0]["title"], "Mug", "{order}");
    assert!(
        order["order_url"]
            .as_str()
            .unwrap()
            .starts_with("/en/orders/"),
        "{order}"
    );
    let (_, stored) = site
        .send(
            "GET",
            &format!("/api/v1/orders/{}", order["order"]["id"].as_str().unwrap()),
            None,
        )
        .await;
    assert_eq!(stored["locale"], "en", "{stored}");
    // 接頭辞の無い注文は原文の名前・言語は空
    let (_, ja_order) = site
        .send("GET", &format!("/api/v1/orders/{first_id}"), None)
        .await;
    assert_eq!(ja_order["locale"], "", "{ja_order}");

    // バリエーションの名前と属性は言語ごとに訳せる。価格・在庫・SKU は共通
    let (status, variant) = site
        .send(
            "POST",
            "/api/v1/contents/product/mug/variants",
            Some(json!({ "title": "赤", "stock": 5, "attributes": { "color": "赤" } })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{variant}");
    let variant_id = variant["id"].as_str().unwrap().to_string();
    let put =
        format!("/api/v1/contents/product/{translation_id}/variants/{variant_id}/translations");
    let (status, body) = site
        .send("PUT", &format!("{put}/ja"), Some(json!({ "title": "Red" })))
        .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "the default language: {body}"
    );
    let (status, body) = site
        .send(
            "PUT",
            &format!("{put}/en"),
            Some(json!({ "title": "Red", "attributes": { "size": "L" } })),
        )
        .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "an unknown attribute: {body}"
    );
    let (status, body) = site
        .send(
            "PUT",
            &format!("{put}/en"),
            Some(json!({ "title": "Red", "attributes": { "color": "Red" } })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, listed) = site
        .send(
            "GET",
            "/api/v1/contents/product/mug/variants/translations",
            None,
        )
        .await;
    assert_eq!(listed[0]["locale"], "en", "{listed}");
    let (_, en) = site
        .send("GET", "/en/api/v1/shop/products/mug/variants", None)
        .await;
    assert_eq!(
        (en[0]["title"].clone(), en[0]["attributes"]["color"].clone()),
        (json!("Red"), json!("Red")),
        "{en}"
    );
    assert_eq!(en[0]["stock"], 5);
    let (_, ja) = site
        .send("GET", "/api/v1/shop/products/mug/variants", None)
        .await;
    assert_eq!(ja[0]["title"], "赤", "{ja}");
    let (status, order) = site
        .send(
            "POST",
            "/en/api/v1/shop/checkout",
            Some(json!({
                "items": [{ "product": "mug", "variant": variant_id, "quantity": 1 }],
                "email": "buyer@example.com",
                "name": "Buyer",
                "shipping_address": { "postal_code": "100-0001", "region": "Tokyo", "city": "Chiyoda", "line1": "1-1" }
            })),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{order}");
    assert_eq!(order["order"]["lines"][0]["title"], "Mug - Red", "{order}");
    assert_eq!(
        order["order"]["lines"][0]["variant_title"], "Red",
        "{order}"
    );
    let (status, _) = site.send("DELETE", &format!("{put}/en"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, en) = site
        .send("GET", "/en/api/v1/shop/products/mug/variants", None)
        .await;
    assert_eq!(en[0]["title"], "赤", "{en}");
}

// ---- 自動翻訳（docs/i18n.md の 6） ----

mod auto {
    use super::*;
    use crate::i18n::{TranslationPublish, TranslationTrigger};
    use aegis_core::{
        PluginCapabilities, PluginManifest, TranslateError, TranslateRequest, TranslateResponse,
        TranslatedSegment,
    };
    use aegis_runtime::AegisPlugin;
    use async_trait::async_trait;

    /// 先頭に `[<翻訳先>] ` を付けて返す翻訳プラグイン。`drop_marks` なら `**` を落として返す（検査に通らない訳）
    struct Fake {
        manifest: PluginManifest,
        drop_marks: bool,
    }

    #[async_trait]
    impl AegisPlugin for Fake {
        fn manifest(&self) -> &PluginManifest {
            &self.manifest
        }

        async fn translate(
            &self,
            request: TranslateRequest,
        ) -> Result<TranslateResponse, TranslateError> {
            Ok(TranslateResponse {
                segments: request
                    .segments
                    .iter()
                    .map(|s| {
                        let text = if self.drop_marks {
                            s.text.replace("**", "")
                        } else {
                            s.text.clone()
                        };
                        TranslatedSegment {
                            id: s.id.clone(),
                            text: format!("[{}] {}", request.target_locale, text),
                        }
                    })
                    .collect(),
            })
        }
    }

    async fn translating_site(
        publish: TranslationPublish,
        trigger: TranslationTrigger,
        drop_marks: bool,
    ) -> Site {
        let site = site_with(&["ja", "en"], |config| {
            config.i18n.translation.provider = Some("plugin:deepl".to_string());
            config.i18n.translation.publish = publish;
            config.i18n.translation.trigger = trigger;
        })
        .await;
        // `site_with` の状態に翻訳プラグインを足して作り直す（スキーマ・設定は同じ）
        let mut state = Arc::try_unwrap(site.state).ok().expect("one owner");
        {
            let mut supervisor = state.supervisor.write().await;
            supervisor.register(Arc::new(Fake {
                manifest: PluginManifest {
                    name: "deepl".to_string(),
                    version: "1.0.0".to_string(),
                    entrypoint: "plugin.wasm".to_string(),
                    capabilities: PluginCapabilities {
                        hooks: vec!["translate".to_string()],
                        ..Default::default()
                    },
                    ..Default::default()
                },
                drop_marks,
            }));
        }
        let translator =
            crate::translator::PluginTranslator::checked("deepl", state.supervisor.clone())
                .await
                .unwrap();
        state = state.with_translator(translator);
        Site {
            state: Arc::new(state),
            editor: site.editor,
        }
    }

    fn source_body(title: &str, text: &str, status: &str) -> Value {
        json!({
            "title": title,
            "slug": "hello",
            "status": status,
            "blocks": [
                { "name": "core/paragraph", "attributes": {}, "children": [], "text": text },
                { "name": "core/code", "attributes": {}, "children": [], "text": "let x = 1;" }
            ],
            "fields": { "excerpt": "A summary" }
        })
    }

    async fn run_jobs(site: &Site) -> usize {
        super::super::content::auto_translate::run_due_jobs(&site.state)
            .await
            .unwrap()
    }

    async fn translation_of(site: &Site, id: &str) -> Value {
        let (status, list) = site
            .send(
                "GET",
                &format!("/api/v1/contents/article/{id}/translations"),
                None,
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{list}");
        let Some(first) = list.as_array().and_then(|l| l.first()) else {
            return Value::Null;
        };
        let (_, one) = site
            .send(
                "GET",
                &format!("/api/v1/contents/article/{}", first["id"].as_str().unwrap()),
                None,
            )
            .await;
        one
    }

    #[tokio::test]
    async fn a_requested_translation_is_saved_as_a_draft_with_code_left_alone() {
        let site =
            translating_site(TranslationPublish::Draft, TranslationTrigger::Manual, false).await;
        let (_, source) = site
            .send(
                "POST",
                "/api/v1/contents/article",
                Some(source_body("Hello", "Some **bold** text", "published")),
            )
            .await;
        let id = source["id"].as_str().unwrap().to_string();
        // 手動のトリガー: 公開しても仕事は入らない
        assert_eq!(run_jobs(&site).await, 0);

        let (status, jobs) = site
            .send(
                "POST",
                &format!("/api/v1/contents/article/{id}/translate"),
                None,
            )
            .await;
        assert_eq!(status, StatusCode::ACCEPTED, "{jobs}");
        assert_eq!(jobs[0]["locale"], "en");
        assert_eq!(jobs[0]["status"], "pending");
        assert_eq!(run_jobs(&site).await, 1);

        let translation = translation_of(&site, &id).await;
        assert_eq!(translation["status"], "draft", "{translation}");
        assert_eq!(translation["locale"], "en");
        assert_eq!(translation["title"], "[en] Hello");
        assert_eq!(translation["slug"], "hello");
        assert_eq!(translation["fields"]["excerpt"], "[en] A summary");
        assert_eq!(translation["blocks"][0]["text"], "[en] Some **bold** text");
        assert_eq!(translation["blocks"][1]["text"], "let x = 1;");
        // 終わった仕事は残らない
        let (_, jobs) = site
            .send(
                "GET",
                &format!("/api/v1/contents/article/{id}/translate"),
                None,
            )
            .await;
        assert_eq!(jobs, json!([]));
    }

    #[tokio::test]
    async fn hand_edited_text_is_never_overwritten_and_stays_flagged() {
        let site = translating_site(
            TranslationPublish::Draft,
            TranslationTrigger::OnPublish,
            false,
        )
        .await;
        // 公開すると、トリガーで仕事が入る
        let (_, source) = site
            .send(
                "POST",
                "/api/v1/contents/article",
                Some(source_body("Hello", "First text", "published")),
            )
            .await;
        let id = source["id"].as_str().unwrap().to_string();
        assert_eq!(run_jobs(&site).await, 1);
        let translation = translation_of(&site, &id).await;
        let translation_id = translation["id"].as_str().unwrap().to_string();

        // 翻訳版の本文を手で直す
        let (status, _) = site
            .send(
                "PUT",
                &format!("/api/v1/contents/article/{translation_id}"),
                Some(json!({
                    "title": translation["title"], "slug": "hello",
                    "blocks": [
                        { "name": "core/paragraph", "attributes": {}, "children": [], "text": "手直しした文" },
                        { "name": "core/code", "attributes": {}, "children": [], "text": "let x = 1;" }
                    ],
                    "fields": { "excerpt": translation["fields"]["excerpt"] }
                })),
            )
            .await;
        assert_eq!(status, StatusCode::OK);

        // 原文のタイトルと本文を変えて公開し直す
        let (status, _) = site
            .send(
                "PUT",
                &format!("/api/v1/contents/article/{id}"),
                Some(source_body("Hello again", "Second text", "published")),
            )
            .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(run_jobs(&site).await, 1);

        let after = translation_of(&site, &id).await;
        // 手で直した本文はそのまま、手を入れていないタイトルは訳し直す
        assert_eq!(after["blocks"][0]["text"], "手直しした文", "{after}");
        assert_eq!(after["title"], "[en] Hello again");
        // 手で直した文の原文が変わった: 確認が済むまで「原文が新しい」まま
        assert_eq!(after["outdated"], true, "{after}");
        assert_ne!(after["status"], "published");
    }

    #[tokio::test]
    async fn auto_publish_needs_a_published_source_and_a_clean_result() {
        // 公開する場合
        let site = translating_site(
            TranslationPublish::Auto,
            TranslationTrigger::OnPublish,
            false,
        )
        .await;
        let (_, source) = site
            .send(
                "POST",
                "/api/v1/contents/article",
                Some(source_body("Hello", "Some text", "published")),
            )
            .await;
        let id = source["id"].as_str().unwrap().to_string();
        assert_eq!(run_jobs(&site).await, 1);
        let translation = translation_of(&site, &id).await;
        assert_eq!(translation["status"], "published", "{translation}");
        let (status, _, page) = site.get("/en/articles/hello").await;
        assert_eq!(status, StatusCode::OK, "{page}");
        assert!(page.contains("[en] Some text"), "{page}");

        // 原文が下書きなら、頼んでも下書きのまま
        let (_, draft) = site
            .send(
                "POST",
                "/api/v1/contents/article",
                Some(json!({
                    "title": "Draft", "slug": "draft", "status": "draft",
                    "blocks": [{ "name": "core/paragraph", "attributes": {}, "children": [], "text": "x" }]
                })),
            )
            .await;
        let draft_id = draft["id"].as_str().unwrap().to_string();
        let (status, _) = site
            .send(
                "POST",
                &format!("/api/v1/contents/article/{draft_id}/translate"),
                None,
            )
            .await;
        assert_eq!(status, StatusCode::ACCEPTED);
        assert_eq!(run_jobs(&site).await, 1);
        assert_eq!(translation_of(&site, &draft_id).await["status"], "draft");

        // 訳が検査に通らない（書式の記号が消えた）なら、公開しない
        let site = translating_site(
            TranslationPublish::Auto,
            TranslationTrigger::OnPublish,
            true,
        )
        .await;
        let (_, source) = site
            .send(
                "POST",
                "/api/v1/contents/article",
                Some(source_body("Hello", "Some **bold** text", "published")),
            )
            .await;
        let id = source["id"].as_str().unwrap().to_string();
        assert_eq!(run_jobs(&site).await, 1);
        assert_eq!(translation_of(&site, &id).await["status"], "draft");
    }

    #[tokio::test]
    async fn requests_are_refused_without_a_provider_or_for_unknown_languages() {
        let site = site(&["ja", "en"]).await;
        let (_, source) = site
            .send(
                "POST",
                "/api/v1/contents/article",
                Some(source_body("Hello", "Text", "published")),
            )
            .await;
        let id = source["id"].as_str().unwrap().to_string();
        let (status, _) = site
            .send(
                "POST",
                &format!("/api/v1/contents/article/{id}/translate"),
                None,
            )
            .await;
        assert_eq!(status, StatusCode::CONFLICT);

        let site =
            translating_site(TranslationPublish::Draft, TranslationTrigger::Manual, false).await;
        let (_, source) = site
            .send(
                "POST",
                "/api/v1/contents/article",
                Some(source_body("Hello", "Text", "published")),
            )
            .await;
        let id = source["id"].as_str().unwrap().to_string();
        let (status, _) = site
            .send(
                "POST",
                &format!("/api/v1/contents/article/{id}/translate"),
                Some(json!({ "locales": ["fr"] })),
            )
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
}
