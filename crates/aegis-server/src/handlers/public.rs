use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{Html, IntoResponse, Response},
};
use std::sync::Arc;

use crate::handlers::access::{self, Gate};
use crate::handlers::comments;
use crate::handlers::tags_public::TagLookup;
use crate::render;
use crate::state::AppState;
use aegis_ast::BlockNode;
use aegis_core::{ContentSummary, PageRenderContext, Pagination};
use aegis_db::{resolve_relations_for_records, ContentListQuery, ContentPage};
use aegis_schema::SchemaDefinition;
use aegis_theme::FrontPage;
use serde::Deserialize;
use std::collections::HashMap;

use crate::handlers::content::is_currently_published;

/// ブロックノードから先頭段落を抽出して抜粋を生成（インライン書式の記号は除く）
pub(crate) fn extract_excerpt(blocks: &[BlockNode], max_chars: usize) -> String {
    for block in blocks {
        if block.name == "core/paragraph" {
            if let Some(ref text) = block.text {
                let plain = aegis_ast::plain_text(text);
                let trimmed = plain.trim();
                if !trimmed.is_empty() {
                    if trimmed.chars().count() > max_chars {
                        let mut s: String = trimmed.chars().take(max_chars).collect();
                        s.push_str("...");
                        return s;
                    }
                    return trimmed.to_string();
                }
            }
        }
    }
    String::new()
}

/// `current` の前（`newer = false`）または後の公開中の記事を 1 件。`category` があればその
/// カテゴリの中から。公開期限が過ぎたのに状態がまだ更新されていないものは飛ばして、次の隣を探す
async fn nearest_published(
    state: &AppState,
    schema: &SchemaDefinition,
    current: &aegis_db::ContentRecord,
    order: aegis_db::PublishedOrder,
    newer: bool,
    category: Option<&str>,
) -> Option<aegis_db::ContentRecord> {
    const BATCH: u64 = 8;
    const MAX_ROUNDS: usize = 4;
    let mut key = order.key_of(current).to_string();
    let mut id = current.id.clone();
    for _ in 0..MAX_ROUNDS {
        let batch = state
            .db
            .list_published_neighbors(
                schema,
                &aegis_db::PublishedNeighborQuery {
                    order,
                    newer,
                    key: key.clone(),
                    id: id.clone(),
                    category_id: category.map(str::to_string),
                    limit: BATCH,
                    locale: crate::i18n::list_filter(),
                },
            )
            .await
            .ok()?;
        let now = jiff::Timestamp::now();
        if let Some(found) = batch
            .iter()
            .find(|r| is_currently_published(&r.status, r.unpublish_at.as_deref(), now))
        {
            return Some(found.clone());
        }
        let last = batch.last()?;
        if (batch.len() as u64) < BATCH {
            return None;
        }
        key = order.key_of(last).to_string();
        id = last.id.clone();
    }
    None
}

/// 前後の記事（前の記事・次の記事）の探索
pub(crate) async fn find_adjacent_articles(
    state: &AppState,
    schema: &SchemaDefinition,
    current_record: &aegis_db::ContentRecord,
) -> (Option<ContentSummary>, Option<ContentSummary>) {
    let settings = state.adjacent();
    let is_category_mode = settings.same_category;
    let fallback_to_all = settings.fallback_to_all;
    let order: aegis_db::PublishedOrder = settings.order_by.into();
    let current_category = current_record
        .custom_fields
        .get("category_id")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty());

    // 前後の記事は DB の索引で隣だけを引く（全件を読まない）
    let nearest = |newer: bool, category: Option<String>| async move {
        nearest_published(
            state,
            schema,
            current_record,
            order,
            newer,
            category.as_deref(),
        )
        .await
    };
    let (prev_record, next_record) = if is_category_mode && current_category.is_some() {
        let category = current_category.map(str::to_string);
        let (p, n) = tokio::join!(nearest(false, category.clone()), nearest(true, category));
        if fallback_to_all && (p.is_none() || n.is_none()) {
            let (all_p, all_n) = tokio::join!(nearest(false, None), nearest(true, None));
            (p.or(all_p), n.or(all_n))
        } else {
            (p, n)
        }
    } else {
        tokio::join!(nearest(false, None), nearest(true, None))
    };

    let to_summary = |r: aegis_db::ContentRecord| -> ContentSummary {
        let blocks: Vec<BlockNode> = serde_json::from_str(&r.blocks_json).unwrap_or_default();
        let excerpt = access::summary_excerpt(&r.custom_fields, &blocks, 140);
        ContentSummary {
            id: r.id,
            content_type: r.content_type,
            title: r.title,
            slug: r.slug,
            excerpt,
            author_id: r.author_id,
            published_at: r.published_at,
            created_at: r.created_at,
            fields: r.custom_fields,
            relations: HashMap::new(),
        }
    };

    (prev_record.map(to_summary), next_record.map(to_summary))
}

/// 404 Not Found ページをテーマテンプレートでレンダリング
pub async fn render_not_found(state: &AppState, message: &str) -> Response {
    let ctx = PageRenderContext {
        template: "404.html".to_string(),
        content_type: "error".to_string(),
        title: "Page Not Found".to_string(),
        slug: "404".to_string(),
        content_html: format!("<p>{}</p>", message),
        ..render::site_page_context(state)
    };

    let supervisor = state.supervisor.read().await;
    let final_ctx = supervisor.apply_render_page(ctx).await.unwrap_or_default();

    let rendered = state
        .theme
        .render_in(&crate::i18n::current(), &final_ctx.template, &final_ctx)
        .unwrap_or_else(|_| "<h1>404 Not Found</h1>".to_string());

    (StatusCode::NOT_FOUND, Html(rendered)).into_response()
}

#[derive(Debug, Default, Deserialize)]
pub struct IndexParams {
    /// 1 始まりのページ番号（`[theme].posts_per_page` 件ずつ）
    pub page: Option<u64>,
}

/// 記事一覧を絞り込む条件
#[derive(Debug, Clone)]
pub(crate) enum ArticleFilter {
    /// この関係フィールドがこの値の記事だけ（カテゴリの記事一覧）
    Field(String, String),
    /// このタグ（ID）が付いた記事だけ（タグのフィード）
    Tag(String),
}

impl ArticleFilter {
    fn matches(&self, record: &aegis_db::ContentRecord) -> bool {
        match self {
            Self::Field(field, value) => {
                record.custom_fields.get(field).and_then(|v| v.as_str()) == Some(value.as_str())
            }
            // タグは SQL で絞る（`list_published_articles`）。ここには来ない
            Self::Tag(_) => true,
        }
    }
}

/// 公開ページのパス（`base_path` を除く）。コンテンツの種類ごとの公開ページの URL の決まりを 1 か所に置く
pub(crate) fn public_content_path(state: &AppState, content_type: &str, slug: &str) -> String {
    match content_type {
        "article" => format!("{}/{}", state.article_prefix(), slug),
        "page" => match state.config.theme.front_page() {
            FrontPage::Page(front) if front == slug => "/".to_string(),
            _ => format!("/{}", slug),
        },
        t if t == state.config.commerce.product_type => format!("/products/{}", slug),
        // スキーマの `public_path`（`/works` など）があれば、その詳細ページ
        t => match state.public_paths.get(t) {
            Some(prefix) => format!("{}/{}", prefix, slug),
            None => format!("/{}", slug),
        },
    }
}

/// 記事一覧のページ（トップ・`/articles`・カテゴリ）ごとに違う部分
struct ArticleListView {
    template: String,
    /// 並べるコンテンツの型（記事の一覧は `article`、`public_path` を持つカスタム型の一覧はその型、
    /// トップ・カテゴリは `[theme].latest_types`。複数なら新しい順に混ぜる）
    schema_types: Vec<String>,
    content_type: &'static str,
    title: String,
    slug: String,
    fields: HashMap<String, serde_json::Value>,
    /// ページ送りの URL のパス（`base_path` を除く。例: `/articles`）
    path: String,
    /// 表示するページ（1 始まり）
    page: u64,
    /// 並べる記事の絞り込み（カテゴリの記事一覧）
    filter: Option<ArticleFilter>,
    /// `<head>` に足す HTML（カテゴリのフィードへのリンクなど）
    extra_head: Option<String>,
    tags: crate::cdn::CacheTags,
}

impl ArticleListView {
    /// 新着の一覧（`index.html`。並べる型は `[theme].latest_types`）
    fn index(state: &AppState, path: &str, page: Option<u64>) -> Self {
        let mut tags = crate::cdn::CacheTags::new();
        tags.add_url("/");
        tags.add_url(state.article_prefix());
        Self {
            template: "index.html".to_string(),
            schema_types: state.config.theme.latest_types.clone(),
            content_type: "index",
            title: "Latest Stories".to_string(),
            slug: String::new(),
            fields: HashMap::new(),
            path: path.to_string(),
            page: page.unwrap_or(1).max(1),
            filter: None,
            extra_head: None,
            tags,
        }
    }
}

/// トップページ (`/`)。`[theme].front_page` で記事一覧（`?page=N` でページ送り）・
/// テーマの `front.html`・固定ページを切り替える
pub async fn render_index(
    State(state): State<Arc<AppState>>,
    Query(params): Query<IndexParams>,
    headers: HeaderMap,
) -> Response {
    match state.config.theme.front_page() {
        FrontPage::Posts => {
            render_article_list(&state, ArticleListView::index(&state, "/", params.page)).await
        }
        FrontPage::Template => {
            // 最新の記事を渡す。続きのページ送りは記事一覧（既定は /articles）に向ける
            let view = ArticleListView {
                template: "front.html".to_string(),
                content_type: "front",
                title: String::new(),
                ..ArticleListView::index(&state, state.article_prefix(), None)
            };
            render_article_list(&state, view).await
        }
        FrontPage::Page(slug) => match render_fixed_page(&state, &headers, &slug, "/").await {
            Some(resp) => resp,
            None => {
                tracing::warn!(
                    "[theme].front_page: page '{}' is not published; showing the article list",
                    slug
                );
                render_article_list(&state, ArticleListView::index(&state, "/", params.page)).await
            }
        },
    }
}

/// 記事一覧 (`/articles`。記事のスキーマの `public_path` があればその URL。`?page=N` でページ送り)
pub async fn render_articles(
    State(state): State<Arc<AppState>>,
    Query(params): Query<IndexParams>,
) -> Response {
    let view = ArticleListView {
        schema_types: vec!["article".to_string()],
        ..ArticleListView::index(&state, state.article_prefix(), params.page)
    };
    render_article_list(&state, view).await
}

/// `public_path` を持つカスタム型の一覧 (`/works` など、`?page=N` でページ送り)。
/// テーマの `<content_type>_list.html`、なければ `index.html` で描画する
pub async fn render_custom_list(
    state: Arc<AppState>,
    content_type: String,
    page: Option<u64>,
) -> Response {
    let Some(prefix) = state.public_paths.get(&content_type).cloned() else {
        return render_not_found(&state, "This page does not exist.").await;
    };
    let label = {
        let schemas = state.schemas.read().await;
        match schemas.get(&content_type) {
            Some(schema) => schema.label.clone(),
            None => return render_not_found(&state, "Content schema not found").await,
        }
    };
    let base_path = state
        .config
        .server
        .normalized_base_path()
        .unwrap_or_default();
    // 言語の接頭辞（`/en`）の下のページは、リンクも同じ言語の URL にする
    let base_path = format!("{}{}", base_path, crate::i18n::prefix());
    let mut tags = crate::cdn::CacheTags::new();
    tags.add_url(&prefix);
    let mut extra_head = render::site_page_context(&state).extra_head;
    extra_head.push_str(&crate::handlers::feed::feed_link_tag(
        &format!("{}: {}", state.site().title, label),
        &format!("{}{}/feed.xml", base_path, prefix),
    ));
    let list_template = format!("{}_list.html", content_type);
    let template = if state.theme.has_template(&list_template) {
        list_template
    } else {
        "index.html".to_string()
    };
    let view = ArticleListView {
        template,
        schema_types: vec![content_type],
        content_type: "index",
        title: label,
        slug: String::new(),
        fields: HashMap::new(),
        path: prefix,
        page: page.unwrap_or(1).max(1),
        filter: None,
        extra_head: Some(extra_head),
        tags,
    };
    render_article_list(&state, view).await
}

/// カテゴリの記事一覧 (`/category/{slug}`、`?page=N` でページ送り)。記事のスキーマで `category` を
/// 指す関係フィールドの値で絞り込み、テンプレート `category.html` で描画する
pub async fn render_category(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    Query(params): Query<IndexParams>,
) -> Response {
    let Some((category, field)) = find_category(&state, &slug).await else {
        return render_not_found(&state, "This category does not exist.").await;
    };
    let base_path = state
        .config
        .server
        .normalized_base_path()
        .unwrap_or_default();
    // 言語の接頭辞（`/en`）の下のページは、リンクも同じ言語の URL にする
    let base_path = format!("{}{}", base_path, crate::i18n::prefix());

    let mut tags = crate::cdn::CacheTags::new();
    tags.add_url(&format!(
        "{}/category/{}",
        crate::i18n::prefix(),
        category.slug
    ));
    tags.add_dependency("category", &category.id);
    tags.add_dependency("category", &category.slug);
    // 原文の更新で、全言語のページを消す
    if let Some(source_id) = &category.source_id {
        tags.add_dependency("category", source_id);
    }

    let mut extra_head = render::site_page_context(&state).extra_head;
    extra_head.push_str(&crate::handlers::feed::feed_link_tag(
        &format!("{}: {}", state.site().title, category.title),
        &format!("{}/category/{}/feed.xml", base_path, category.slug),
    ));

    let view = ArticleListView {
        template: "category.html".to_string(),
        schema_types: state.config.theme.latest_types.clone(),
        content_type: "category",
        title: category.title,
        slug: category.slug.clone(),
        fields: category.custom_fields,
        path: format!("/category/{}", category.slug),
        page: params.page.unwrap_or(1).max(1),
        filter: Some(ArticleFilter::Field(field.0, field.1)),
        extra_head: Some(extra_head),
        tags,
    };
    render_article_list(&state, view).await
}

/// 公開中のカテゴリと、記事をそのカテゴリで絞り込む条件（記事の関係フィールド名と値）
pub(crate) async fn find_category(
    state: &AppState,
    slug: &str,
) -> Option<(aegis_db::ContentRecord, (String, String))> {
    let (category_schema, article_schema) = {
        let schemas = state.schemas.read().await;
        (
            schemas.get("category").cloned()?,
            schemas.get("article").cloned()?,
        )
    };
    // 記事のスキーマの `target: category.<フィールド>` の関係フィールド（`category_id` など）
    let (field, target_field) = article_schema.fields.iter().find_map(|f| {
        if f.field_type != aegis_schema::FieldType::Relation {
            return None;
        }
        let (target_type, target_field) = f
            .target
            .as_deref()?
            .split_once('.')
            .unwrap_or((f.target.as_deref()?, "id"));
        (target_type == "category").then(|| (f.name.clone(), target_field.to_string()))
    })?;

    // 今の言語のカテゴリ（翻訳版）。記事は原文のカテゴリを指すので、絞り込みの値は原文のもの
    let record = crate::i18n::published(state, &category_schema, slug)
        .await
        .ok()
        .flatten()
        .filter(|r| {
            is_currently_published(&r.status, r.unpublish_at.as_deref(), jiff::Timestamp::now())
        })?;
    let source = match &record.source_id {
        Some(source_id) => state
            .db
            .get_content(&category_schema, source_id)
            .await
            .ok()
            .flatten()?,
        None => record.clone(),
    };
    let value = match target_field.as_str() {
        "id" => source.id,
        "slug" => source.slug,
        other => source.custom_fields.get(other)?.as_str()?.to_string(),
    };
    Some((record, (field, value)))
}

/// 公開中の記事を新しい順に 1 ページ分（`filter` があれば絞り込んで）取得する。
/// 戻り値は（そのページの記事、条件に合う記事の総数）
pub(crate) async fn list_published_articles(
    state: &AppState,
    schema: &SchemaDefinition,
    filter: Option<&ArticleFilter>,
    limit: u64,
    offset: u64,
) -> aegis_core::Result<ContentPage> {
    let status = Some("published".to_string());
    let Some(filter) = filter else {
        let query = ContentListQuery {
            status,
            limit: Some(limit),
            offset,
            ..Default::default()
        };
        return crate::i18n::list_published(state, schema, &query).await;
    };
    // タグの絞り込みは、結びつきのテーブルを引いて DB が行う
    if let ArticleFilter::Tag(tag_id) = filter {
        let query = ContentListQuery {
            status,
            tag_id: Some(tag_id.clone()),
            limit: Some(limit),
            offset,
            ..Default::default()
        };
        return crate::i18n::list_published(state, schema, &query).await;
    }
    // カテゴリの絞り込みは、公開の記録の列で DB が行う（ページ送りも含めて全件を読まない）
    if let ArticleFilter::Field(field, value) = filter {
        if field == "category_id" {
            let query = ContentListQuery {
                status,
                filters: vec![(field.clone(), Some(value.clone()))],
                limit: Some(limit),
                offset,
                ..Default::default()
            };
            return crate::i18n::list_published(state, schema, &query).await;
        }
    }
    // それ以外の絞り込みは、公開版を全件読んでから行う
    let query = ContentListQuery {
        status,
        ..ContentListQuery::default()
    };
    let all = crate::i18n::list_published(state, schema, &query).await?;
    let matching: Vec<_> = all
        .records
        .into_iter()
        .filter(|r| filter.matches(r))
        .collect();
    Ok(ContentPage {
        total: matching.len() as u64,
        records: matching
            .into_iter()
            .skip(usize::try_from(offset).unwrap_or(usize::MAX))
            .take(usize::try_from(limit).unwrap_or(usize::MAX))
            .collect(),
    })
}

/// `[theme].latest_types` の検証。記事以外は、スキーマに `public_path`（公開ページ）を持つ型だけ指定できる
pub(crate) fn validate_latest_types(
    theme: &aegis_theme::ThemeConfig,
    schemas: &HashMap<String, SchemaDefinition>,
) -> aegis_core::Result<()> {
    for content_type in &theme.latest_types {
        let Some(schema) = schemas.get(content_type) else {
            return Err(aegis_core::AegisError::Config(format!(
                "[theme].latest_types: no schema for content type '{}'",
                content_type
            )));
        };
        if content_type != "article" && schema.public_path.is_none() {
            return Err(aegis_core::AegisError::Config(format!(
                "[theme].latest_types: '{}' has no public_path (only types with public pages can be listed)",
                content_type
            )));
        }
    }
    Ok(())
}

/// 絞り込み（カテゴリ）を、この型に掛けられるか。その関係フィールドを持たない型は、そのカテゴリに属さない
pub(crate) fn filter_applies(filter: Option<&ArticleFilter>, schema: &SchemaDefinition) -> bool {
    match filter {
        Some(ArticleFilter::Field(name, _)) => {
            name == "category_id" || schema.fields.iter().any(|f| &f.name == name)
        }
        _ => true,
    }
}

/// 公開中のコンテンツを、`types`（複数なら型を横断して）新しい順に 1 ページ分取得する。
/// 型が 1 つなら `list_published_articles` と同じ（DB がページ送りまで行う）。複数なら、型ごとに
/// 先頭から `offset + limit` 件までを読んで混ぜる
pub(crate) async fn list_published_latest(
    state: &AppState,
    types: &[String],
    filter: Option<&ArticleFilter>,
    limit: u64,
    offset: u64,
) -> aegis_core::Result<ContentPage> {
    let schemas: Vec<SchemaDefinition> = {
        let all = state.schemas.read().await;
        types
            .iter()
            .filter_map(|t| all.get(t))
            .filter(|s| filter_applies(filter, s))
            .cloned()
            .collect()
    };
    let [first, rest @ ..] = schemas.as_slice() else {
        return Ok(ContentPage {
            records: Vec::new(),
            total: 0,
        });
    };
    if rest.is_empty() {
        return list_published_articles(state, first, filter, limit, offset).await;
    }
    let window = offset.saturating_add(limit);
    let mut total = 0;
    let mut records = Vec::new();
    for schema in &schemas {
        let page = list_published_articles(state, schema, filter, window, 0).await?;
        total += page.total;
        records.extend(page.records);
    }
    // DB の並び（作成日時、同じなら ID の新しい順）と同じ
    records.sort_by(|a, b| {
        b.created_at
            .cmp(&a.created_at)
            .then_with(|| b.id.cmp(&a.id))
    });
    Ok(ContentPage {
        records: records
            .into_iter()
            .skip(usize::try_from(offset).unwrap_or(usize::MAX))
            .take(usize::try_from(limit).unwrap_or(usize::MAX))
            .collect(),
        total,
    })
}

/// 一覧の 1 件ずつをテンプレートに渡す形にする。関係とタグは、型ごとにまとめて引く（並びは元のまま）
async fn summarize_records(
    state: &AppState,
    records: Vec<aegis_db::ContentRecord>,
    tags: &mut crate::cdn::CacheTags,
) -> Vec<ContentSummary> {
    let base_path = state
        .config
        .server
        .normalized_base_path()
        .unwrap_or_default();
    // 言語の接頭辞（`/en`）の下のページは、リンクも同じ言語の URL にする
    let base_path = format!("{}{}", base_path, crate::i18n::prefix());
    let mut content_types: Vec<String> = Vec::new();
    for r in &records {
        if !content_types.contains(&r.content_type) {
            content_types.push(r.content_type.clone());
        }
    }
    let mut relations: Vec<HashMap<String, aegis_db::ResolvedRelation>> =
        vec![HashMap::new(); records.len()];
    let mut tag_lookups: HashMap<String, TagLookup> = HashMap::new();
    for content_type in &content_types {
        let indexes: Vec<usize> = records
            .iter()
            .enumerate()
            .filter(|(_, r)| &r.content_type == content_type)
            .map(|(i, _)| i)
            .collect();
        let resolved = {
            let schemas = state.schemas.read().await;
            match schemas.get(content_type) {
                Some(schema) => {
                    let fields: Vec<_> =
                        indexes.iter().map(|&i| &records[i].custom_fields).collect();
                    Some(resolve_relations_for_records(&*state.db, &schemas, schema, &fields).await)
                }
                None => None,
            }
        };
        if let Some(mut resolved) = resolved {
            // 言語の接頭辞の下では、カテゴリなどの名前を今の言語のものに
            crate::i18n::localize_relations(state, &mut resolved).await;
            for (&i, rel) in indexes.iter().zip(resolved) {
                relations[i] = rel;
            }
        }
        let ids: Vec<String> = indexes
            .iter()
            .map(|&i| crate::handlers::tags_public::tag_key(&records[i]))
            .collect();
        tag_lookups.insert(
            content_type.clone(),
            TagLookup::load(state, content_type, &ids).await,
        );
    }

    // 公開しない項目（`public: false`。記事のパスワードのハッシュ `access_password` など）は、テーマにも
    // `on-render-page` プラグインにも渡さない（ヘッドレス API と同じ約束）
    let private_fields: HashMap<String, Vec<String>> = {
        let schemas = state.schemas.read().await;
        schemas
            .iter()
            .map(|(content_type, schema)| {
                let names = schema
                    .fields
                    .iter()
                    .filter(|f| !f.public)
                    .map(|f| f.name.clone())
                    .collect();
                (content_type.clone(), names)
            })
            .collect()
    };

    let mut items = Vec::with_capacity(records.len());
    for (r, relations) in records.into_iter().zip(relations) {
        tags.add_dependency(&r.content_type, &r.id);
        tags.add_dependency(&r.content_type, &r.slug);
        crate::cdn::add_relation_tags(tags, &relations);
        let blocks: Vec<BlockNode> = serde_json::from_str(&r.blocks_json).unwrap_or_default();
        let tag_key = crate::handlers::tags_public::tag_key(&r);
        let mut fields = r.custom_fields;
        fields.remove(aegis_schema::ACCESS_PASSWORD_FIELD);
        if let Some(names) = private_fields.get(&r.content_type) {
            for name in names {
                fields.remove(name);
            }
        }
        if let Some(lookup) = tag_lookups.get(&r.content_type) {
            lookup.attach(&tag_key, &mut fields, tags);
        }
        // テーマは `{{ item.fields.url }}` でリンクする（`base_path` 込み。URL の決まりはここで 1 か所）
        fields.insert(
            "url".to_string(),
            serde_json::Value::String(format!(
                "{}{}",
                base_path,
                public_content_path(state, &r.content_type, &r.slug)
            )),
        );
        items.push(ContentSummary {
            id: r.id,
            content_type: r.content_type,
            title: r.title,
            slug: r.slug,
            excerpt: access::summary_excerpt(&fields, &blocks, 140),
            author_id: r.author_id,
            published_at: r.published_at,
            created_at: r.created_at,
            fields,
            relations: relations
                .iter()
                .map(|(name, rel)| (name.clone(), render::relation_summary(rel)))
                .collect(),
        });
    }
    items
}

/// 公開中のコンテンツの一覧ページを描画する
async fn render_article_list(state: &AppState, view: ArticleListView) -> Response {
    let per_page = state.config.theme.posts_per_page.max(1);
    let page = view.page;
    let mut items = Vec::new();
    let mut total_items = 0;
    let mut tags = view.tags;
    tags.add_dependency("site", "global");
    for content_type in &view.schema_types {
        tags.add_dependency("collection", content_type);
    }

    let offset = (page - 1).saturating_mul(per_page);
    match list_published_latest(
        state,
        &view.schema_types,
        view.filter.as_ref(),
        per_page,
        offset,
    )
    .await
    {
        Ok(content_page) => {
            total_items = content_page.total;
            items = summarize_records(state, content_page.records, &mut tags).await;
        }
        Err(e) => tracing::error!("Failed to list articles for {}: {}", view.path, e),
    }

    let total_pages = total_items.div_ceil(per_page).max(1);
    if page > total_pages {
        return render_not_found(state, "This page does not exist.").await;
    }
    let base_path = state
        .config
        .server
        .normalized_base_path()
        .unwrap_or_default();
    // 言語の接頭辞（`/en`）の下のページは、リンクも同じ言語の URL にする
    let base_path = format!("{}{}", base_path, crate::i18n::prefix());
    let page_url = |n: u64| {
        if n <= 1 {
            format!("{}{}", base_path, view.path)
        } else {
            format!("{}{}?page={}", base_path, view.path, n)
        }
    };
    let pagination = Pagination {
        page,
        per_page,
        total_items,
        total_pages,
        prev_url: (page > 1).then(|| page_url(page - 1)),
        next_url: (page < total_pages).then(|| page_url(page + 1)),
    };

    let site = render::site_page_context(state);
    let mut ctx = PageRenderContext {
        template: view.template,
        content_type: view.content_type.to_string(),
        title: view.title,
        slug: view.slug,
        fields: view.fields,
        items,
        pagination: Some(pagination),
        extra_head: view.extra_head.unwrap_or(site.extra_head.clone()),
        ..site
    };

    // プラグインによるテーマ・コンテキスト書き換えフックの適用
    {
        let supervisor = state.supervisor.read().await;
        if let Ok(hooked_ctx) = supervisor.apply_render_page(ctx.clone()).await {
            ctx = hooked_ctx;
        }
    }

    let resp = themed_response(
        state
            .theme
            .render_in(&crate::i18n::current(), &ctx.template, &ctx)
            .map_err(|e| e.to_string()),
    );
    crate::cdn::apply_cache_tags(state, resp, &tags)
}

/// 記事詳細ページ (/articles/{slug}。記事の `public_path` があればその接頭辞)
pub async fn render_article(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    headers: HeaderMap,
) -> impl IntoResponse {
    render_content_detail(&state, "article", slug, &headers).await
}

/// スキーマの `public_path` を持つカスタム型の詳細ページ（`/works/{slug}` など）。
/// テーマの `<content_type>.html`、なければ `article.html` で描画する
pub async fn render_custom_detail(
    state: Arc<AppState>,
    content_type: String,
    slug: String,
    headers: HeaderMap,
) -> Response {
    render_content_detail(&state, &content_type, slug, &headers).await
}

/// 旧 `/articles/{slug}` から、`public_path` で変えた記事の URL への 301。ブックマークや検索結果の URL を生かす
pub async fn redirect_legacy_article(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
) -> Response {
    moved_to_article_prefix(&state, Some(&slug))
}

/// 旧 `/articles`（一覧）から、`public_path` で変えた記事の一覧への 301
pub async fn redirect_legacy_article_list(State(state): State<Arc<AppState>>) -> Response {
    moved_to_article_prefix(&state, None)
}

fn moved_to_article_prefix(state: &AppState, slug: Option<&str>) -> Response {
    let base = state
        .config
        .server
        .normalized_base_path()
        .unwrap_or_default();
    let location = match slug {
        Some(slug) => format!("{}{}/{}", base, state.article_prefix(), slug),
        None => format!("{}{}", base, state.article_prefix()),
    };
    (
        StatusCode::MOVED_PERMANENTLY,
        [(axum::http::header::LOCATION, location)],
    )
        .into_response()
}

async fn render_content_detail(
    state: &AppState,
    content_type: &str,
    slug: String,
    headers: &HeaderMap,
) -> Response {
    let is_article = content_type == "article";
    let schema = {
        let schemas = state.schemas.read().await;
        schemas.get(content_type).cloned()
    };

    let schema = match schema {
        Some(s) => s,
        None => return render_not_found(state, "Content schema not found").await,
    };

    let maybe_record = match crate::i18n::published(state, &schema, &slug).await {
        Ok(rec) => rec,
        Err(e) => {
            tracing::error!("Database error fetching article '{}': {}", slug, e);
            return render_not_found(state, "Error querying database").await;
        }
    };

    let now = jiff::Timestamp::now();
    let record = match maybe_record {
        Some(r) if is_currently_published(&r.status, r.unpublish_at.as_deref(), now) => r,
        _ => return render_not_found(state, "The requested article is not published.").await,
    };

    // 閲覧の制限（会員レベル）。見せない閲覧者には、本文を描画せず案内を出す
    let entitlement = access::entitlement(state, &record).await;
    let gate = access::gate(
        state,
        headers,
        &record.custom_fields,
        &public_content_path(state, content_type, &record.slug),
        access::ContentRef {
            content_type: &record.content_type,
            id: &entitlement.0,
            slug: &entitlement.1,
        },
    )
    .await;

    // AST から HTML 変換 & ストリーミングリライター適用
    let content_html = match &gate {
        Gate::Denied { notice_html } => {
            access::teaser_with_notice(
                state,
                &record.custom_fields,
                &record.blocks_json,
                notice_html,
            )
            .await
        }
        _ => {
            let blocks: Vec<BlockNode> =
                serde_json::from_str(&record.blocks_json).unwrap_or_default();
            render::render_content_html(state, &blocks).await
        }
    };

    let mut tags = crate::cdn::CacheTags::new();
    // 言語ごとの URL のタグ。原文の `id` のタグも付け、原文の更新で全言語のページを無効にする
    tags.add_url(&format!(
        "{}{}",
        crate::i18n::prefix(),
        public_content_path(state, content_type, &record.slug)
    ));
    tags.add_dependency(
        content_type,
        record.source_id.as_deref().unwrap_or(&record.id),
    );
    tags.add_dependency("site", "global");
    tags.add_dependency(content_type, &record.id);
    tags.add_dependency(content_type, &record.slug);
    tags.add_dependency("comments", &record.id);
    crate::cdn::add_field_relation_tags(&mut tags, &schema, &record.custom_fields);

    let related_limit = state.config.theme.related_posts_limit;
    let related_articles = if related_limit > 0 && !gate.is_denied() {
        state
            .related_strategy
            .find_related(state, &schema, &record, related_limit)
            .await
    } else {
        Vec::new()
    };
    for rel in &related_articles {
        tags.add_dependency(content_type, &rel.id);
        tags.add_dependency(content_type, &rel.slug);
    }

    let (prev_article, next_article) = if gate.is_denied() {
        (None, None)
    } else {
        find_adjacent_articles(state, &schema, &record).await
    };
    if let Some(ref prev) = prev_article {
        tags.add_dependency(content_type, &prev.id);
        tags.add_dependency(content_type, &prev.slug);
    }
    if let Some(ref next) = next_article {
        tags.add_dependency(content_type, &next.id);
        tags.add_dependency(content_type, &next.slug);
    }

    let comments = if gate.is_denied() {
        None
    } else {
        comments::page_section(state, content_type, &record.id).await
    };
    let tag_key = crate::handlers::tags_public::tag_key(&record);
    let mut fields = record.custom_fields;
    TagLookup::load(state, content_type, std::slice::from_ref(&tag_key))
        .await
        .attach(&tag_key, &mut fields, &mut tags);

    let template = if is_article || state.theme.has_template(&format!("{}.html", content_type)) {
        format!("{}.html", if is_article { "article" } else { content_type })
    } else {
        "article.html".to_string()
    };
    let page = render::PageInput {
        template,
        content_type: content_type.to_string(),
        title: record.title,
        slug: record.slug,
        path: None,
        content_html,
        author: record.author_id,
        published_at: record.published_at,
        updated_at: Some(record.updated_at),
        fields,
        comments,
        related_articles,
        prev_article,
        next_article,
    };
    let resp = themed_response(render::render_page(state, &schema, page).await);
    if gate.is_restricted() {
        return access::make_private(resp);
    }
    crate::cdn::apply_cache_tags(state, resp, &tags)
}

/// Turns a rendered page (or a template error) into the HTTP response
pub(crate) fn themed_response(result: Result<String, String>) -> Response {
    match result {
        Ok(html) => (StatusCode::OK, Html(html)).into_response(),
        Err(e) => {
            tracing::error!("Template rendering error: {}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                // エラーの内容はテンプレートや記事の値を含みうるので、HTML として出さない
                Html(format!(
                    "<h1>Internal Server Error</h1><p>{}</p>",
                    aegis_ast::renderer::escape_html(&e)
                )),
            )
                .into_response()
        }
    }
}

/// 公開中の固定ページ（`page`）を描画する。無い・非公開なら `None`。
/// `path` はそのページを出している URL のパス（`/{slug}`、トップページなら `/`）
async fn render_fixed_page(
    state: &AppState,
    headers: &HeaderMap,
    slug: &str,
    path: &str,
) -> Option<Response> {
    let schema = {
        let schemas = state.schemas.read().await;
        schemas.get("page").cloned()
    }?;
    let record = crate::i18n::published(state, &schema, slug)
        .await
        .ok()
        .flatten()
        .filter(|r| {
            is_currently_published(&r.status, r.unpublish_at.as_deref(), jiff::Timestamp::now())
        })?;

    let entitlement = access::entitlement(state, &record).await;
    let gate = access::gate(
        state,
        headers,
        &record.custom_fields,
        path,
        access::ContentRef {
            content_type: &record.content_type,
            id: &entitlement.0,
            slug: &entitlement.1,
        },
    )
    .await;
    let content_html = match &gate {
        Gate::Denied { notice_html } => {
            access::teaser_with_notice(
                state,
                &record.custom_fields,
                &record.blocks_json,
                notice_html,
            )
            .await
        }
        _ => {
            let blocks: Vec<BlockNode> =
                serde_json::from_str(&record.blocks_json).unwrap_or_default();
            render::render_content_html(state, &blocks).await
        }
    };

    let comments = if gate.is_denied() {
        None
    } else {
        comments::page_section(state, "page", &record.id).await
    };
    let template = match record.custom_fields.get("layout").and_then(|v| v.as_str()) {
        Some("blank") => "blank.html".to_string(),
        Some(custom) if !custom.trim().is_empty() && custom != "default" => {
            let c = custom.trim();
            if c.ends_with(".html") {
                c.to_string()
            } else {
                format!("{}.html", c)
            }
        }
        _ => "page.html".to_string(),
    };
    let mut tags = crate::cdn::CacheTags::new();
    let prefix = crate::i18n::prefix();
    tags.add_url(&format!("{prefix}/{}", record.slug));
    tags.add_url(&format!("{prefix}{path}"));
    tags.add_dependency("page", record.source_id.as_deref().unwrap_or(&record.id));
    tags.add_dependency("site", "global");
    tags.add_dependency("page", &record.id);
    tags.add_dependency("page", &record.slug);
    tags.add_dependency("comments", &record.id);
    crate::cdn::add_field_relation_tags(&mut tags, &schema, &record.custom_fields);

    let tag_key = crate::handlers::tags_public::tag_key(&record);
    let mut fields = record.custom_fields;
    TagLookup::load(state, "page", std::slice::from_ref(&tag_key))
        .await
        .attach(&tag_key, &mut fields, &mut tags);
    let page = render::PageInput {
        template,
        content_type: "page".to_string(),
        title: record.title,
        slug: record.slug,
        path: Some(path.to_string()),
        content_html,
        author: record.author_id,
        published_at: record.published_at,
        updated_at: Some(record.updated_at),
        fields,
        comments,
        related_articles: Vec::new(),
        prev_article: None,
        next_article: None,
    };
    let resp = themed_response(render::render_page(state, &schema, page).await);
    if gate.is_restricted() {
        return Some(access::make_private(resp));
    }
    Some(crate::cdn::apply_cache_tags(state, resp, &tags))
}

/// 固定ページまたはスラッグの汎用ルーティング (/{slug})
pub async fn render_page_or_slug(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    headers: HeaderMap,
) -> impl IntoResponse {
    // 1. 固定ページ。トップページに出しているページは、canonical などの URL を `/` にする
    let path = match state.config.theme.front_page() {
        FrontPage::Page(front) if front == slug => "/".to_string(),
        _ => format!("/{}", slug),
    };
    if let Some(resp) = render_fixed_page(&state, &headers, &slug, &path).await {
        return resp;
    }

    // 2. article スキーマへのフォールバック
    let article_schema = {
        let schemas = state.schemas.read().await;
        schemas.get("article").cloned()
    };

    let now = jiff::Timestamp::now();
    if let Some(schema) = article_schema {
        if let Ok(Some(record)) = crate::i18n::published(&state, &schema, &slug).await {
            if is_currently_published(&record.status, record.unpublish_at.as_deref(), now) {
                let entitlement = access::entitlement(&state, &record).await;
                let gate = access::gate(
                    &state,
                    &headers,
                    &record.custom_fields,
                    &format!("/{}", record.slug),
                    access::ContentRef {
                        content_type: &record.content_type,
                        id: &entitlement.0,
                        slug: &entitlement.1,
                    },
                )
                .await;
                let content_html = match &gate {
                    Gate::Denied { notice_html } => {
                        access::teaser_with_notice(
                            &state,
                            &record.custom_fields,
                            &record.blocks_json,
                            notice_html,
                        )
                        .await
                    }
                    _ => {
                        let blocks: Vec<BlockNode> =
                            serde_json::from_str(&record.blocks_json).unwrap_or_default();
                        render::render_content_html(&state, &blocks).await
                    }
                };

                let mut tags = crate::cdn::CacheTags::new();
                let prefix = crate::i18n::prefix();
                tags.add_url(&format!("{prefix}/{}", record.slug));
                tags.add_url(&format!(
                    "{prefix}{}/{}",
                    state.article_prefix(),
                    record.slug
                ));
                tags.add_dependency("article", record.source_id.as_deref().unwrap_or(&record.id));
                tags.add_dependency("site", "global");
                tags.add_dependency("article", &record.id);
                tags.add_dependency("article", &record.slug);
                tags.add_dependency("comments", &record.id);
                crate::cdn::add_field_relation_tags(&mut tags, &schema, &record.custom_fields);

                let (prev_article, next_article) = if gate.is_denied() {
                    (None, None)
                } else {
                    find_adjacent_articles(&state, &schema, &record).await
                };
                if let Some(ref prev) = prev_article {
                    tags.add_dependency("article", &prev.id);
                    tags.add_dependency("article", &prev.slug);
                }
                if let Some(ref next) = next_article {
                    tags.add_dependency("article", &next.id);
                    tags.add_dependency("article", &next.slug);
                }

                let comments = if gate.is_denied() {
                    None
                } else {
                    comments::page_section(&state, "article", &record.id).await
                };
                let related_limit = state.config.theme.related_posts_limit;
                let related_articles = if related_limit > 0 && !gate.is_denied() {
                    state
                        .related_strategy
                        .find_related(&state, &schema, &record, related_limit)
                        .await
                } else {
                    Vec::new()
                };
                for rel in &related_articles {
                    tags.add_dependency("article", &rel.id);
                    tags.add_dependency("article", &rel.slug);
                }

                let page = render::PageInput {
                    template: "article.html".to_string(),
                    content_type: "article".to_string(),
                    title: record.title,
                    slug: record.slug,
                    path: None,
                    content_html,
                    author: record.author_id,
                    published_at: record.published_at,
                    updated_at: Some(record.updated_at),
                    fields: record.custom_fields,
                    comments,
                    related_articles,
                    prev_article,
                    next_article,
                };
                let resp = themed_response(render::render_page(&state, &schema, page).await);
                if gate.is_restricted() {
                    return access::make_private(resp);
                }
                return crate::cdn::apply_cache_tags(&state, resp, &tags);
            }
        }
    }

    render_not_found(&state, &format!("Content '{}' not found", slug)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use aegis_auth::SessionService;
    use aegis_cache::MemoryCacheBackend;
    use aegis_db::{ContentRecord, DatabaseAdapter, SqliteAdapter};
    use aegis_storage::LocalStorageBackend;
    use std::collections::HashMap;

    use crate::config::AegisConfig;
    use aegis_core::{
        PluginCapabilities, PluginManifest, PluginResourceLimits, Result as AegisResult,
    };
    use aegis_runtime::{AegisPlugin, PluginSupervisor};
    use aegis_schema::{FieldDefinition, FieldType, SchemaDefinition};
    use aegis_theme::ThemeEngine;
    use axum::response::IntoResponse;
    use sqlx::sqlite::SqlitePoolOptions;
    use std::path::PathBuf;

    struct TestThemePlugin {
        manifest: PluginManifest,
    }

    #[async_trait::async_trait]
    impl AegisPlugin for TestThemePlugin {
        fn manifest(&self) -> &PluginManifest {
            &self.manifest
        }

        async fn on_render_page(
            &self,
            mut ctx: PageRenderContext,
        ) -> AegisResult<PageRenderContext> {
            ctx.site_title = format!("{} [Cyberpunk Neon]", ctx.site_title);
            ctx.extra_css
                .push_str("body { background: #000; --accent: #00ffcc; }");
            Ok(ctx)
        }
    }

    async fn create_test_state(supervisor: PluginSupervisor) -> Arc<AppState> {
        let mut config = AegisConfig::default();
        config.theme.site_title = "AegisCMS Test Site".to_string();
        config.theme.site_description = "Secure sandboxed content platform".to_string();

        let pool = SqlitePoolOptions::new()
            .connect("sqlite::memory:")
            .await
            .expect("Failed to connect to in-memory sqlite");
        let adapter = SqliteAdapter::new(pool);
        adapter.init().await.expect("init should succeed");
        let db = Arc::new(adapter);

        let article_schema = SchemaDefinition {
            public_path: None,
            content_type: "article".to_string(),
            label: "Articles".to_string(),
            description: None,
            fields: vec![FieldDefinition {
                name: "title".to_string(),
                field_type: FieldType::String,
                required: true,
                nullable: false,
                unique: false,
                index: true,
                max_length: Some(255),
                target: None,
                indexed_paths: vec![],
                public: true,
                translatable: false,
            }],
        };

        let page_schema = SchemaDefinition {
            public_path: None,
            content_type: "page".to_string(),
            label: "Pages".to_string(),
            description: None,
            fields: vec![FieldDefinition {
                name: "layout".to_string(),
                field_type: FieldType::String,
                required: false,
                nullable: true,
                unique: false,
                index: false,
                max_length: Some(100),
                target: None,
                indexed_paths: vec![],
                public: true,
                translatable: false,
            }],
        };

        let mut schemas = HashMap::new();
        schemas.insert("article".to_string(), article_schema.clone());
        schemas.insert("page".to_string(), page_schema);

        db.run_migrations(&schemas)
            .await
            .expect("Migrations failed");

        let storage = Arc::new(LocalStorageBackend::new(
            PathBuf::from("target/test_uploads"),
            "/uploads".to_string(),
        ));
        let cache = Arc::new(MemoryCacheBackend::new());
        let sessions = Arc::new(SessionService::new(cache.clone(), 3600));
        let audit = Arc::new(aegis_audit::AuditService::from_config(
            &config.audit,
            db.clone(),
        ));
        let theme_engine = Arc::new(ThemeEngine::new(&PathBuf::from("themes"), "default"));

        let auth_provider = Arc::new(aegis_auth::LocalAuthProvider::new(db.clone()));
        let login_limiter = Arc::new(aegis_auth::LoginRateLimiter::new(
            cache.clone(),
            config.auth.login_rate_limit.clone(),
        ));

        Arc::new(AppState::new(
            config,
            db,
            storage,
            cache,
            sessions,
            auth_provider,
            login_limiter,
            schemas,
            supervisor,
            audit,
            theme_engine,
        ))
    }

    #[tokio::test]
    async fn test_render_index_paginates_published_posts() {
        let mut config = AegisConfig::default();
        config.theme.posts_per_page = 2;
        config.server.base_path = "/cms".to_string();
        let state =
            crate::test_support::test_state_with_config(config, PluginSupervisor::new()).await;
        let schema = state.schemas.read().await["article"].clone();
        for n in 1..=4 {
            let status = if n == 2 { "draft" } else { "published" };
            state
                .db
                .insert_content(
                    &schema,
                    &ContentRecord {
                        id: format!("id-{}", n),
                        content_type: "article".to_string(),
                        title: format!("Post {}", n),
                        slug: format!("post-{}", n),
                        status: status.to_string(),
                        blocks_json: "[]".to_string(),
                        author_id: None,
                        published_at: None,
                        unpublish_at: None,
                        created_at: format!("2026-10-22T00:00:0{}Z", n),
                        updated_at: format!("2026-10-22T00:00:0{}Z", n),
                        custom_fields: HashMap::new(),
                        locale: String::new(),
                        source_id: None,
                        source_revision: None,
                    },
                )
                .await
                .unwrap();
        }
        let page = |n: Option<u64>| {
            let state = state.clone();
            async move {
                let resp = render_index(
                    State(state),
                    Query(IndexParams { page: n }),
                    HeaderMap::new(),
                )
                .await;
                let status = resp.status();
                let body = axum::body::to_bytes(resp.into_body(), usize::MAX)
                    .await
                    .unwrap();
                // テンプレートは URL の `/` を `&#x2f;` にエスケープする（ブラウザでは同じ URL）
                let html = String::from_utf8(body.to_vec())
                    .unwrap()
                    .replace("&#x2f;", "/");
                (status, html)
            }
        };

        // 公開済み 3 件（post-4, post-3, post-1）を 2 件ずつ。下書きは含めない
        let (status, first) = page(None).await;
        assert_eq!(status, StatusCode::OK);
        assert!(first.contains("/cms/articles/post-4") && first.contains("/cms/articles/post-3"));
        assert!(!first.contains("post-1") && !first.contains("post-2"));
        assert!(
            first.contains(r#"href="/cms/?page=2" rel="next""#),
            "{}",
            first
        );
        assert!(!first.contains(r#"rel="prev""#));
        assert!(first.contains("3 posts"));

        let (_, second) = page(Some(2)).await;
        assert!(second.contains("/cms/articles/post-1") && !second.contains("post-4"));
        assert!(second.contains(r#"href="/cms/" rel="prev""#));
        assert!(!second.contains(r#"rel="next""#));

        let (status, _) = page(Some(3)).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn test_render_index_empty_and_with_published_post() {
        let state = create_test_state(PluginSupervisor::new()).await;

        // 1. 記事がない状態のトップページ
        let resp = render_index(
            State(state.clone()),
            Query(IndexParams::default()),
            HeaderMap::new(),
        )
        .await
        .into_response();
        assert_eq!(resp.status(), StatusCode::OK);
        let body_bytes = axum::body::to_bytes(resp.into_body(), 100_000)
            .await
            .unwrap();
        let html = String::from_utf8(body_bytes.to_vec()).unwrap();
        assert!(html.contains("AegisCMS Test Site"));
        assert!(html.contains("No Published Content Yet"));

        // 2. 公開記事と下書き記事を挿入
        let schema = {
            let s = state.schemas.read().await;
            s.get("article").unwrap().clone()
        };

        let pub_blocks = vec![
            BlockNode::heading(1, "Public Post Title"),
            BlockNode::paragraph("This is the lead summary of the public article."),
        ];
        let pub_record = ContentRecord {
            id: "art-1".to_string(),
            content_type: "article".to_string(),
            title: "Public Post Title".to_string(),
            slug: "public-post".to_string(),
            status: "published".to_string(),
            blocks_json: serde_json::to_string(&pub_blocks).unwrap(),
            author_id: Some("takumi".to_string()),
            published_at: Some("2026-10-22T00:00:00Z".to_string()),
            unpublish_at: None,
            created_at: "2026-10-22T00:00:00Z".to_string(),
            updated_at: "2026-10-22T00:00:00Z".to_string(),
            custom_fields: HashMap::new(),
            locale: String::new(),
            source_id: None,
            source_revision: None,
        };
        state.db.insert_content(&schema, &pub_record).await.unwrap();

        let draft_record = ContentRecord {
            id: "art-2".to_string(),
            content_type: "article".to_string(),
            title: "Draft Secret Post".to_string(),
            slug: "draft-secret".to_string(),
            status: "draft".to_string(),
            blocks_json: "[]".to_string(),
            author_id: None,
            published_at: None,
            unpublish_at: None,
            created_at: "2026-10-22T00:00:00Z".to_string(),
            updated_at: "2026-10-22T00:00:00Z".to_string(),
            custom_fields: HashMap::new(),
            locale: String::new(),
            source_id: None,
            source_revision: None,
        };
        state
            .db
            .insert_content(&schema, &draft_record)
            .await
            .unwrap();

        // 3. 再度トップページを取得
        let resp = render_index(
            State(state.clone()),
            Query(IndexParams::default()),
            HeaderMap::new(),
        )
        .await
        .into_response();
        assert_eq!(resp.status(), StatusCode::OK);
        let body_bytes = axum::body::to_bytes(resp.into_body(), 100_000)
            .await
            .unwrap();
        let html = String::from_utf8(body_bytes.to_vec())
            .unwrap()
            .replace("&#x2f;", "/");

        // 公開記事は含まれ、下書き記事は含まれないこと
        assert!(html.contains("Public Post Title"));
        assert!(html.contains("/articles/public-post"));
        assert!(html.contains("This is the lead summary"));
        assert!(!html.contains("Draft Secret Post"));
    }

    #[tokio::test]
    async fn test_render_article_published_vs_draft() {
        let state = create_test_state(PluginSupervisor::new()).await;
        let schema = {
            let s = state.schemas.read().await;
            s.get("article").unwrap().clone()
        };

        let blocks = vec![
            BlockNode::heading(1, "Deep Dive Architecture"),
            BlockNode::paragraph("Detailed explanation of sandboxed Wasm plugins."),
        ];
        let pub_record = ContentRecord {
            id: "art-pub".to_string(),
            content_type: "article".to_string(),
            title: "Deep Dive Architecture".to_string(),
            slug: "deep-dive".to_string(),
            status: "published".to_string(),
            blocks_json: serde_json::to_string(&blocks).unwrap(),
            author_id: Some("takumi".to_string()),
            published_at: Some("2026-10-22T00:00:00Z".to_string()),
            unpublish_at: None,
            created_at: "2026-10-22T00:00:00Z".to_string(),
            updated_at: "2026-10-22T00:00:00Z".to_string(),
            custom_fields: HashMap::new(),
            locale: String::new(),
            source_id: None,
            source_revision: None,
        };
        state.db.insert_content(&schema, &pub_record).await.unwrap();

        let draft_record = ContentRecord {
            id: "art-draft".to_string(),
            content_type: "article".to_string(),
            title: "Unpublished Idea".to_string(),
            slug: "unpublished-idea".to_string(),
            status: "draft".to_string(),
            blocks_json: "[]".to_string(),
            author_id: None,
            published_at: None,
            unpublish_at: None,
            created_at: "2026-10-22T00:00:00Z".to_string(),
            updated_at: "2026-10-22T00:00:00Z".to_string(),
            custom_fields: HashMap::new(),
            locale: String::new(),
            source_id: None,
            source_revision: None,
        };
        state
            .db
            .insert_content(&schema, &draft_record)
            .await
            .unwrap();

        // 1. 公開記事の取得 -> 200 OK
        let resp = render_article(
            State(state.clone()),
            Path("deep-dive".to_string()),
            HeaderMap::new(),
        )
        .await
        .into_response();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), 100_000)
            .await
            .unwrap();
        let html = String::from_utf8(bytes.to_vec()).unwrap();
        assert!(html.contains("Deep Dive Architecture"));
        assert!(html.contains("Detailed explanation of sandboxed Wasm plugins."));

        // 2. 下書き記事の取得 -> 404 NOT_FOUND
        let resp = render_article(
            State(state.clone()),
            Path("unpublished-idea".to_string()),
            HeaderMap::new(),
        )
        .await
        .into_response();
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);
        let bytes = axum::body::to_bytes(resp.into_body(), 100_000)
            .await
            .unwrap();
        let html = String::from_utf8(bytes.to_vec()).unwrap();
        assert!(html.contains("Page Not Found"));

        // 3. 存在しないスラッグ -> 404 NOT_FOUND
        let resp = render_article(
            State(state.clone()),
            Path("non-existent".to_string()),
            HeaderMap::new(),
        )
        .await
        .into_response();
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn test_plugin_theme_rewrite_and_template_override() {
        let mut supervisor = PluginSupervisor::new();
        let plugin = Arc::new(TestThemePlugin {
            manifest: PluginManifest {
                name: "theme-neon".to_string(),
                version: "1.0.0".to_string(),
                entrypoint: "plugin.wasm".to_string(),
                capabilities: PluginCapabilities {
                    csp: None,
                    render_page: None,
                    inline_scripts: false,
                    local_scripts: false,
                    translate: None,
                    embed: None,
                    network: None,
                    storage: None,
                    hooks: vec!["on-render-page".to_string()],
                },
                resource_limits: PluginResourceLimits::default(),
                ..Default::default()
            },
        });
        supervisor.register(plugin);

        let state = create_test_state(supervisor).await;

        // プラグインによるテンプレートの動的オーバーライド
        state.theme.register_template(
            "article.html",
            r#"<div class="neon-wrapper"><h1>{{ title }}</h1><div class="content">{{ content_html | safe }}</div><style>{{ extra_css | safe }}</style></div>"#,
        );

        let schema = {
            let s = state.schemas.read().await;
            s.get("article").unwrap().clone()
        };

        let blocks = vec![BlockNode::paragraph("Cyberpunk aesthetic content.")];
        let record = ContentRecord {
            id: "art-cyber".to_string(),
            content_type: "article".to_string(),
            title: "Neon Horizon".to_string(),
            slug: "neon-horizon".to_string(),
            status: "published".to_string(),
            blocks_json: serde_json::to_string(&blocks).unwrap(),
            author_id: Some("cyber-author".to_string()),
            published_at: Some("2026-10-22T00:00:00Z".to_string()),
            unpublish_at: None,
            created_at: "2026-10-22T00:00:00Z".to_string(),
            updated_at: "2026-10-22T00:00:00Z".to_string(),
            custom_fields: HashMap::new(),
            locale: String::new(),
            source_id: None,
            source_revision: None,
        };
        state.db.insert_content(&schema, &record).await.unwrap();

        // 1. トップページでプラグインの on-render-page によるタイトル書き換えとCSS注入を検証
        let resp = render_index(
            State(state.clone()),
            Query(IndexParams::default()),
            HeaderMap::new(),
        )
        .await
        .into_response();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), 100_000)
            .await
            .unwrap();
        let html = String::from_utf8(bytes.to_vec()).unwrap();
        assert!(html.contains("AegisCMS Test Site [Cyberpunk Neon]"));
        assert!(html.contains("--accent: #00ffcc"));

        // 2. 記事ページで動的オーバーライドされたテンプレートが適用されていることを検証
        let resp = render_article(
            State(state.clone()),
            Path("neon-horizon".to_string()),
            HeaderMap::new(),
        )
        .await
        .into_response();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), 100_000)
            .await
            .unwrap();
        let html = String::from_utf8(bytes.to_vec()).unwrap();
        assert!(html.contains(r#"<div class="neon-wrapper">"#));
        assert!(html.contains("Cyberpunk aesthetic content."));
        assert!(html.contains("--accent: #00ffcc"));
    }

    #[tokio::test]
    async fn test_render_page_or_slug_with_layouts() {
        let supervisor = PluginSupervisor::new();
        let state = create_test_state(supervisor).await;

        let page_schema = {
            let s = state.schemas.read().await;
            s.get("page").unwrap().clone()
        };

        // 1. テーマ標準レイアウトの固定ページ (layout: "default")
        let standard_page = ContentRecord {
            id: "page-standard".to_string(),
            content_type: "page".to_string(),
            title: "About Us".to_string(),
            slug: "about".to_string(),
            status: "published".to_string(),
            blocks_json: serde_json::to_string(&[BlockNode::paragraph("About company text.")])
                .unwrap(),
            author_id: None,
            published_at: Some("2026-10-22T00:00:00Z".to_string()),
            unpublish_at: None,
            created_at: "2026-10-22T00:00:00Z".to_string(),
            updated_at: "2026-10-22T00:00:00Z".to_string(),
            custom_fields: HashMap::from([("layout".to_string(), serde_json::json!("default"))]),
            locale: String::new(),
            source_id: None,
            source_revision: None,
        };
        state
            .db
            .insert_content(&page_schema, &standard_page)
            .await
            .unwrap();

        // 2. ブランク/フル幅LPレイアウトの固定ページ (layout: "blank")
        let blank_page = ContentRecord {
            id: "page-lp".to_string(),
            content_type: "page".to_string(),
            title: "Special LP".to_string(),
            slug: "lp".to_string(),
            status: "published".to_string(),
            blocks_json: serde_json::to_string(&[BlockNode::new("core/html")]).unwrap(),
            author_id: None,
            published_at: Some("2026-10-22T00:00:00Z".to_string()),
            unpublish_at: None,
            created_at: "2026-10-22T00:00:00Z".to_string(),
            updated_at: "2026-10-22T00:00:00Z".to_string(),
            custom_fields: HashMap::from([("layout".to_string(), serde_json::json!("blank"))]),
            locale: String::new(),
            source_id: None,
            source_revision: None,
        };
        state
            .db
            .insert_content(&page_schema, &blank_page)
            .await
            .unwrap();

        // Standard page は site-header や page-detail を含む
        let resp = render_page_or_slug(
            State(state.clone()),
            Path("about".to_string()),
            HeaderMap::new(),
        )
        .await
        .into_response();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), 100_000)
            .await
            .unwrap();
        let html = String::from_utf8(bytes.to_vec()).unwrap();
        assert!(html.contains("About Us"));
        assert!(html.contains("About company text."));
        assert!(html.contains("page-detail"));
        assert!(html.contains("site-header"));

        // Blank LP は site-header や site-footer を含まず、フル幅で出力される
        let resp = render_page_or_slug(
            State(state.clone()),
            Path("lp".to_string()),
            HeaderMap::new(),
        )
        .await
        .into_response();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), 100_000)
            .await
            .unwrap();
        let html = String::from_utf8(bytes.to_vec()).unwrap();
        assert!(html.contains("Special LP"));
        assert!(!html.contains("site-header"));
        assert!(!html.contains("site-footer"));
    }

    /// 公開中のコンテンツを 1 件入れる（`n` が大きいほど新しい）
    async fn insert_published(
        state: &AppState,
        content_type: &str,
        slug: &str,
        n: u32,
        blocks: &[BlockNode],
        fields: HashMap<String, serde_json::Value>,
    ) -> String {
        let schema = state.schemas.read().await[content_type].clone();
        let id = format!("{}-{}", content_type, slug);
        state
            .db
            .insert_content(
                &schema,
                &ContentRecord {
                    id: id.clone(),
                    content_type: content_type.to_string(),
                    title: format!("Title of {}", slug),
                    slug: slug.to_string(),
                    status: "published".to_string(),
                    blocks_json: serde_json::to_string(blocks).unwrap(),
                    author_id: None,
                    published_at: Some(format!("2026-10-22T00:00:{:02}Z", n)),
                    unpublish_at: None,
                    created_at: format!("2026-10-22T00:00:{:02}Z", n),
                    updated_at: format!("2026-10-22T00:00:{:02}Z", n),
                    custom_fields: fields,
                    locale: String::new(),
                    source_id: None,
                    source_revision: None,
                },
            )
            .await
            .unwrap();
        id
    }

    async fn body_of(resp: Response) -> (StatusCode, String) {
        let status = resp.status();
        let body = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let html = String::from_utf8(body.to_vec())
            .unwrap()
            .replace("&#x2f;", "/");
        (status, html)
    }

    /// `[theme].front_page` と、記事・カテゴリのスキーマ（記事は `category_id` でカテゴリを指す）を持つ状態
    async fn front_page_state(front_page: &str) -> Arc<AppState> {
        let mut config = AegisConfig::default();
        config.theme.front_page = front_page.to_string();
        config.theme.posts_per_page = 2;
        let article: SchemaDefinition = serde_json::from_value(serde_json::json!({
            "content_type": "article",
            "label": "Articles",
            "fields": [
                { "name": "excerpt", "type": "string", "required": false },
                { "name": "category_id", "type": "relation", "target": "category.id", "required": false, "nullable": true }
            ]
        }))
        .unwrap();
        let category: SchemaDefinition = serde_json::from_value(serde_json::json!({
            "content_type": "category",
            "label": "Categories",
            "fields": [{ "name": "description", "type": "text", "nullable": true }]
        }))
        .unwrap();
        Arc::new(
            crate::test_support::test_app_state(
                config,
                PluginSupervisor::new(),
                vec![article, category],
            )
            .await,
        )
    }

    #[tokio::test]
    async fn test_front_page_template_separates_the_article_list() {
        let state = front_page_state("template").await;
        for n in 1..=3 {
            insert_published(
                &state,
                "article",
                &format!("post-{}", n),
                n,
                &[],
                HashMap::new(),
            )
            .await;
        }
        state.theme.register_template(
            "front.html",
            "FRONT[{% for item in items %}{{ item.slug }} {% endfor %}] next={{ pagination.next_url }}",
        );

        // トップはテーマの front.html。最新の記事と、続きのページ（/articles?page=2）を渡す
        let (status, front) = body_of(
            render_index(
                State(state.clone()),
                Query(IndexParams::default()),
                HeaderMap::new(),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(front.contains("FRONT[post-3 post-2 ]"), "{}", front);
        assert!(front.contains("next=/articles?page=2"), "{}", front);

        // /articles は記事一覧（index.html）で、ページ送りも /articles のまま
        let (_, list) = body_of(
            render_articles(State(state.clone()), Query(IndexParams { page: Some(2) })).await,
        )
        .await;
        assert!(!list.contains("FRONT["));
        assert!(list.contains("/articles/post-1") && !list.contains("/articles/post-3"));
        assert!(list.contains(r#"href="/articles" rel="prev""#), "{}", list);

        // テーマに front.html が無ければ記事一覧と同じ表示
        state.theme.unregister_template("front.html");
        let (status, fallback) = body_of(
            render_index(
                State(state.clone()),
                Query(IndexParams::default()),
                HeaderMap::new(),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(fallback.contains("/articles/post-3"), "{}", fallback);
    }

    #[tokio::test]
    async fn test_front_page_fixed_page() {
        let state = front_page_state("page:home").await;
        insert_published(&state, "article", "post-1", 1, &[], HashMap::new()).await;

        // ページが無いうちは記事一覧
        let (status, html) = body_of(
            render_index(
                State(state.clone()),
                Query(IndexParams::default()),
                HeaderMap::new(),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(html.contains("/articles/post-1"), "{}", html);

        insert_published(
            &state,
            "page",
            "home",
            2,
            &[BlockNode::paragraph("Welcome to the home page.")],
            HashMap::new(),
        )
        .await;
        let (status, html) = body_of(
            render_index(
                State(state.clone()),
                Query(IndexParams::default()),
                HeaderMap::new(),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(html.contains("Welcome to the home page."), "{}", html);
        assert!(!html.contains("/articles/post-1"));

        // 記事一覧は /articles に残る
        let (_, list) =
            body_of(render_articles(State(state.clone()), Query(IndexParams::default())).await)
                .await;
        assert!(list.contains("/articles/post-1"));
    }

    #[tokio::test]
    async fn test_category_archive_lists_only_its_articles() {
        let state = front_page_state("posts").await;
        let news = insert_published(
            &state,
            "category",
            "news",
            1,
            &[],
            HashMap::from([(
                "description".to_string(),
                serde_json::json!("Announcements"),
            )]),
        )
        .await;
        let in_news =
            |id: &str| HashMap::from([("category_id".to_string(), serde_json::json!(id))]);
        for n in 1..=3 {
            insert_published(
                &state,
                "article",
                &format!("news-{}", n),
                n,
                &[],
                in_news(&news),
            )
            .await;
        }
        insert_published(&state, "article", "other", 9, &[], HashMap::new()).await;

        let category = |slug: &str, page: Option<u64>| {
            let state = state.clone();
            let slug = slug.to_string();
            async move {
                body_of(
                    render_category(State(state), Path(slug), Query(IndexParams { page })).await,
                )
                .await
            }
        };

        let (status, first) = category("news", None).await;
        assert_eq!(status, StatusCode::OK);
        assert!(first.contains("Title of news"), "{}", first);
        assert!(first.contains("Announcements"));
        assert!(first.contains("/articles/news-3") && first.contains("/articles/news-2"));
        assert!(!first.contains("/articles/other") && !first.contains("/articles/news-1"));
        assert!(
            first.contains(r#"href="/category/news?page=2" rel="next""#),
            "{}",
            first
        );
        assert!(first.contains(r#"type="application/atom+xml""#));
        assert!(first.contains("/category/news/feed.xml"));

        let (_, second) = category("news", Some(2)).await;
        assert!(second.contains("/articles/news-1") && !second.contains("/articles/news-3"));

        let (status, _) = category("news", Some(3)).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let (status, _) = category("no-such-category", None).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn test_atom_feeds() {
        let state = front_page_state("posts").await;
        let news = insert_published(&state, "category", "news", 1, &[], HashMap::new()).await;
        insert_published(
            &state,
            "article",
            "launch",
            2,
            &[BlockNode::paragraph("We <launched> today.")],
            HashMap::from([("category_id".to_string(), serde_json::json!(news))]),
        )
        .await;
        insert_published(&state, "article", "other", 3, &[], HashMap::new()).await;

        let mut headers = axum::http::HeaderMap::new();
        headers.insert(axum::http::header::HOST, "example.com".parse().unwrap());
        headers.insert("x-forwarded-proto", "https".parse().unwrap());

        let resp = crate::handlers::feed::get_feed(State(state.clone()), headers.clone()).await;
        assert_eq!(
            resp.headers()[axum::http::header::CONTENT_TYPE],
            "application/atom+xml; charset=utf-8"
        );
        let (status, xml) = body_of(resp).await;
        assert_eq!(status, StatusCode::OK);
        assert!(
            xml.contains(
                r#"<feed xmlns="http://www.w3.org/2005/Atom" xml:base="https://example.com/">"#
            ),
            "{}",
            xml
        );
        assert!(xml.contains(
            r#"<link rel="self" type="application/atom+xml" href="https://example.com/feed.xml"/>"#
        ));
        assert!(xml.contains(r#"href="https://example.com/articles/launch""#));
        assert!(xml.contains("<id>https://example.com/articles/article-launch</id>"));
        assert!(xml.contains("<updated>2026-10-22T00:00:03Z</updated>"));
        // 製品名を出さない（CMS の種類を特定させない）
        assert!(!xml.contains("<generator"), "{}", xml);
        // 本文の HTML は 1 回エスケープして入れる（テキストの < は HTML で &lt; なので &amp;lt;）
        assert!(
            xml.contains("We &amp;lt;launched&amp;gt; today."),
            "{}",
            xml
        );
        // 新しい順
        assert!(xml.find("articles/other").unwrap() < xml.find("articles/launch").unwrap());

        let resp = crate::handlers::feed::get_category_feed(
            State(state.clone()),
            Path("news".to_string()),
            headers.clone(),
        )
        .await;
        let (status, xml) = body_of(resp).await;
        assert_eq!(status, StatusCode::OK);
        assert!(xml.contains("articles/launch") && !xml.contains("articles/other"));
        assert!(xml.contains(
            r#"<link rel="alternate" type="text/html" href="https://example.com/category/news"/>"#
        ));

        let resp = crate::handlers::feed::get_category_feed(
            State(state.clone()),
            Path("missing".to_string()),
            headers,
        )
        .await;
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);

        // 各ページの <head> にフィードの自動検出用のリンクが入る
        let (_, html) = body_of(
            render_index(
                State(state.clone()),
                Query(IndexParams::default()),
                HeaderMap::new(),
            )
            .await,
        )
        .await;
        assert!(
            html.contains(r#"type="application/atom+xml""#) && html.contains(r#"href="/feed.xml""#),
            "{}",
            html
        );
    }

    #[tokio::test]
    async fn test_render_article_shows_related_articles() {
        let state = front_page_state("posts").await;
        insert_published(&state, "article", "first-post", 1, &[], HashMap::new()).await;
        insert_published(&state, "article", "second-post", 2, &[], HashMap::new()).await;

        let (status, html) = body_of(
            render_article(
                State(state.clone()),
                Path("first-post".to_string()),
                HeaderMap::new(),
            )
            .await
            .into_response(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(html.contains("related-articles"), "{}", html);
        assert!(html.contains("/articles/second-post"), "{}", html);
        assert!(
            !html.contains("href=\"/articles/first-post\""),
            "Should not include self: {}",
            html
        );
    }

    #[tokio::test]
    async fn test_render_article_disabled_related_articles_when_limit_zero() {
        let mut config = crate::config::AegisConfig::default();
        config.theme.related_posts_limit = 0;
        let state = Arc::new(
            crate::test_support::test_app_state(
                config,
                aegis_runtime::PluginSupervisor::new(),
                Vec::new(),
            )
            .await,
        );
        insert_published(&state, "article", "first-post", 1, &[], HashMap::new()).await;
        insert_published(&state, "article", "second-post", 2, &[], HashMap::new()).await;

        let (status, html) = body_of(
            render_article(
                State(state.clone()),
                Path("first-post".to_string()),
                HeaderMap::new(),
            )
            .await
            .into_response(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(!html.contains("related-articles"), "{}", html);
    }

    #[tokio::test]
    async fn test_find_adjacent_articles_chronological_and_category() {
        let state = front_page_state("posts").await;
        let schema = {
            let schemas = state.schemas.read().await;
            schemas.get("article").cloned().unwrap()
        };

        let mut cat_tech = HashMap::new();
        cat_tech.insert("category_id".to_string(), serde_json::json!("tech"));

        let mut cat_news = HashMap::new();
        cat_news.insert("category_id".to_string(), serde_json::json!("news"));

        let id1 = insert_published(&state, "article", "post-1", 1, &[], cat_tech.clone()).await;
        let id2 = insert_published(&state, "article", "post-2", 2, &[], cat_news.clone()).await;
        let _id3 = insert_published(&state, "article", "post-3", 3, &[], cat_tech.clone()).await;

        let cur_record = state.db.get_content(&schema, &id2).await.unwrap().unwrap();

        // 1. カテゴリモード（既定）: post-2 は news カテゴリなので、同カテゴリに前後記事が無い
        // fallback_to_all が true（既定）なら、全記事から post-1 (prev) と post-3 (next) が取れる
        let (prev, next) = find_adjacent_articles(&state, &schema, &cur_record).await;
        assert_eq!(prev.as_ref().map(|p| p.slug.as_str()), Some("post-1"));
        assert_eq!(next.as_ref().map(|n| n.slug.as_str()), Some("post-3"));

        // post-1 (tech カテゴリ) の前後を検索
        let cur_record_1 = state.db.get_content(&schema, &id1).await.unwrap().unwrap();
        let (prev_1, next_1) = find_adjacent_articles(&state, &schema, &cur_record_1).await;
        assert!(prev_1.is_none());
        // post-3 は同じ tech カテゴリなので next に選ばれる（post-2 は news なのでスキップ）
        assert_eq!(next_1.as_ref().map(|n| n.slug.as_str()), Some("post-3"));
    }

    /// 公開の記録に移したあと（速い経路）は、前後の記事が先頭 500 件の外でも正しく、
    /// カテゴリの一覧も SQL で絞り込める
    #[tokio::test]
    async fn test_adjacent_articles_and_category_list_do_not_read_every_article() {
        let state = front_page_state("posts").await;
        let schema = state.schemas.read().await["article"].clone();
        let total: u32 = 520;
        for n in 1..=total {
            let category = if n % 2 == 0 { "even" } else { "odd" };
            state
                .db
                .insert_content(
                    &schema,
                    &ContentRecord {
                        id: format!("id-{n}"),
                        content_type: "article".to_string(),
                        title: format!("Post {n}"),
                        slug: format!("post-{n}"),
                        status: "published".to_string(),
                        blocks_json: "[]".to_string(),
                        author_id: None,
                        published_at: Some(format!("2026-10-22T{:02}:{:02}:00Z", n / 60, n % 60)),
                        unpublish_at: None,
                        created_at: format!("2026-10-22T{:02}:{:02}:00Z", n / 60, n % 60),
                        updated_at: format!("2026-10-22T{:02}:{:02}:00Z", n / 60, n % 60),
                        custom_fields: HashMap::from([(
                            "category_id".to_string(),
                            serde_json::json!(category),
                        )]),
                        locale: String::new(),
                        source_id: None,
                        source_revision: None,
                    },
                )
                .await
                .unwrap();
        }
        // 公開の記録の無い行を公開の記録へ移す（速い経路になる）
        let schemas = state.schemas.read().await.clone();
        state.db.run_migrations(&schemas).await.unwrap();

        // 最も古い記事: 前は無く、次は同じカテゴリ（odd）の次の記事
        let first = state
            .db
            .get_content(&schema, "id-1")
            .await
            .unwrap()
            .unwrap();
        let (prev, next) = find_adjacent_articles(&state, &schema, &first).await;
        assert!(prev.is_none());
        assert_eq!(next.map(|n| n.slug), Some("post-3".to_string()));
        // 先頭 500 件の外（古い側）の記事の前後が正しい
        let tenth = state
            .db
            .get_content(&schema, "id-10")
            .await
            .unwrap()
            .unwrap();
        let (prev, next) = find_adjacent_articles(&state, &schema, &tenth).await;
        assert_eq!(prev.map(|p| p.slug), Some("post-8".to_string()));
        assert_eq!(next.map(|n| n.slug), Some("post-12".to_string()));
        // 最も新しい記事: 次は無い
        let last = state
            .db
            .get_content(&schema, &format!("id-{total}"))
            .await
            .unwrap()
            .unwrap();
        let (prev, next) = find_adjacent_articles(&state, &schema, &last).await;
        assert_eq!(prev.map(|p| p.slug), Some("post-518".to_string()));
        assert!(next.is_none());

        // カテゴリの記事一覧（新しい順のページ）と総数
        let filter = ArticleFilter::Field("category_id".to_string(), "odd".to_string());
        let page = list_published_articles(&state, &schema, Some(&filter), 3, 1)
            .await
            .unwrap();
        assert_eq!(page.total, 260);
        assert_eq!(
            page.records
                .iter()
                .map(|r| r.slug.as_str())
                .collect::<Vec<_>>(),
            ["post-517", "post-515", "post-513"]
        );
    }
}
