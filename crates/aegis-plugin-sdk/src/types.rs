use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fmt;

/// 記事保存時にプラグインへ渡されるコンテキスト
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct PostContext {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub title: String,
    pub slug: String,
    #[serde(default)]
    pub author_id: String,
    #[serde(default)]
    pub blocks_json: String,
}

impl PostContext {
    pub fn new(title: impl Into<String>, slug: impl Into<String>) -> Self {
        Self {
            id: String::new(),
            title: title.into(),
            slug: slug.into(),
            author_id: String::new(),
            blocks_json: "[]".to_string(),
        }
    }

    /// blocks_json を BlockNode のベクタとしてパースする
    pub fn blocks(&self) -> Result<Vec<BlockNode>> {
        if self.blocks_json.is_empty() {
            return Ok(Vec::new());
        }
        serde_json::from_str(&self.blocks_json).map_err(Into::into)
    }

    /// BlockNode のベクタを JSON 文字列として blocks_json に格納する
    pub fn set_blocks(&mut self, blocks: &[BlockNode]) -> Result<()> {
        self.blocks_json = serde_json::to_string(blocks)?;
        Ok(())
    }
}

/// 構造化コンテンツの木構造ブロックノード (AST)
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BlockNode {
    pub name: String,
    /// ホストは属性の無いブロックを `"attributes": null` で渡すことがあるため、null は空として読む
    #[serde(default, deserialize_with = "null_as_empty_map")]
    pub attributes: HashMap<String, serde_json::Value>,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub children: Vec<BlockNode>,
}

fn null_as_empty_map<'de, D>(
    deserializer: D,
) -> std::result::Result<HashMap<String, serde_json::Value>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(
        Option::<HashMap<String, serde_json::Value>>::deserialize(deserializer)?
            .unwrap_or_default(),
    )
}

impl BlockNode {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            attributes: HashMap::new(),
            text: None,
            children: Vec::new(),
        }
    }

    pub fn paragraph(text: impl Into<String>) -> Self {
        Self {
            name: "core/paragraph".to_string(),
            attributes: HashMap::new(),
            text: Some(text.into()),
            children: Vec::new(),
        }
    }

    pub fn heading(level: u8, text: impl Into<String>) -> Self {
        let mut attributes = HashMap::new();
        attributes.insert("level".to_string(), serde_json::json!(level));
        Self {
            name: "core/heading".to_string(),
            attributes,
            text: Some(text.into()),
            children: Vec::new(),
        }
    }

    pub fn code(language: impl Into<String>, code: impl Into<String>) -> Self {
        let mut attributes = HashMap::new();
        attributes.insert("language".to_string(), serde_json::json!(language.into()));
        Self {
            name: "core/code".to_string(),
            attributes,
            text: Some(code.into()),
            children: Vec::new(),
        }
    }

    pub fn attribute(&self, key: &str) -> Option<&serde_json::Value> {
        self.attributes.get(key)
    }

    pub fn set_attribute(&mut self, key: impl Into<String>, value: serde_json::Value) {
        self.attributes.insert(key.into(), value);
    }
}

/// プラグイン処理中のエラー型
#[derive(Debug, Clone, PartialEq)]
pub enum PluginError {
    /// 入力を受け付けない（`on_before_save` で保存を拒否する）。メッセージはそのまま API の応答に出る
    Rejected(String),
    Execution(String),
    Serialization(String),
    Host(String),
}

impl fmt::Display for PluginError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Rejected(msg) => write!(f, "{}", msg),
            Self::Execution(msg) => write!(f, "Execution error: {}", msg),
            Self::Serialization(msg) => write!(f, "Serialization error: {}", msg),
            Self::Host(msg) => write!(f, "Host API error: {}", msg),
        }
    }
}

impl std::error::Error for PluginError {}

impl PluginError {
    /// 再試行しても同じ結果になる失敗か（`send-notification` でホストが再試行するかを決める）。
    /// `Rejected`（送らないと決めた）と `Serialization`（入力が読めない）は再試行しない
    pub fn is_permanent(&self) -> bool {
        matches!(self, Self::Rejected(_) | Self::Serialization(_))
    }
}

impl From<serde_json::Error> for PluginError {
    fn from(err: serde_json::Error) -> Self {
        Self::Serialization(err.to_string())
    }
}

pub type Result<T> = std::result::Result<T, PluginError>;

/// 認証後フック (`on-user-authenticated`) に渡されるログインユーザーの情報
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct UserAuthContext {
    /// 認証したプロバイダ (例: "local", "oidc")。変更してもホストは無視する
    pub provider: String,
    /// セッションの `user_id`。変更してもホストは無視する
    pub user_id: String,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub display_name: Option<String>,
    /// `admin` / `editor` / `viewer` のいずれか（それ以外を返すとログインは失敗する）
    pub role: String,
    /// プロバイダ固有の属性（IdP のクレーム・グループなど）。返した値はセッションの `metadata` に入る
    #[serde(default)]
    pub metadata: HashMap<String, serde_json::Value>,
}

/// ページレンダリング時にプラグインへ渡されるコンテキスト
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct ContentSummary {
    pub id: String,
    pub content_type: String,
    pub title: String,
    pub slug: String,
    #[serde(default)]
    pub excerpt: String,
    pub author_id: Option<String>,
    pub published_at: Option<String>,
    pub created_at: String,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub fields: HashMap<String, serde_json::Value>,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub relations: HashMap<String, serde_json::Value>,
}

impl PageRenderContext {
    /// ホストが `<head>` に出す HTML（`extra_head` の後ろに、`scripts` のタグ）。プラグインのテストで、
    /// ホストを通したあとの `<head>` を確かめるために使う。ホストの検査（`script_domains` や
    /// `inline_scripts` の宣言との照合、本文のエスケープ）は含まない
    pub fn head_html(&self) -> String {
        let mut html = self.extra_head.clone();
        for script in &self.scripts {
            if !html.is_empty() && !html.ends_with('\n') {
                html.push('\n');
            }
            let consent = script
                .consent
                .as_ref()
                .map(|c| format!(" type=\"text/plain\" data-aegis-consent=\"{c}\""))
                .unwrap_or_default();
            match &script.source {
                ScriptSource::External {
                    url,
                    async_load,
                    defer,
                    crossorigin,
                } => html.push_str(&format!(
                    "<script{consent} src=\"{url}\"{}{}{}></script>",
                    if *async_load { " async" } else { "" },
                    if *defer { " defer" } else { "" },
                    if *crossorigin {
                        " crossorigin=\"anonymous\""
                    } else {
                        ""
                    },
                )),
                ScriptSource::Inline { code } => {
                    html.push_str(&format!("<script{consent}>{code}</script>"))
                }
            }
        }
        html
    }

    /// ホストが `prepend_content`・`content_html`・`append_content` を結合した HTML。
    /// プラグインのテストで、ホストを通したあとの本文を確かめるために使う
    pub fn composed_html(&self) -> String {
        format!(
            "{}{}{}",
            self.prepend_content, self.content_html, self.append_content
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct PageRenderContext {
    pub site_title: String,
    pub site_description: String,
    pub template: String,
    pub content_type: String,
    pub title: String,
    pub slug: String,
    pub content_html: String,
    /// 本文の前に足す HTML（書き込み専用。ホストが全プラグインのあとで 1 回だけ本文と結合する）。
    /// 本文ごと `content_html` を返すより軽いので、HTML を足すだけのプラグインはこちらを使う
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub prepend_content: String,
    /// 本文の後ろに足す HTML（`prepend_content` と同じ）
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub append_content: String,
    /// 本文のバイト数。`content_html` を受け取らない（マニフェストの `render_page.input` に
    /// 含めない）プラグインでも、本文があるかを調べられる
    #[serde(default)]
    pub content_length: usize,
    pub author: Option<String>,
    pub published_at: Option<String>,
    pub updated_at: Option<String>,
    #[serde(default)]
    pub fields: HashMap<String, serde_json::Value>,
    #[serde(default)]
    pub relations: HashMap<String, serde_json::Value>,
    #[serde(default)]
    pub items: Vec<ContentSummary>,
    /// 記事詳細ページ等の関連記事
    #[serde(default)]
    pub related_articles: Vec<ContentSummary>,
    /// 記事詳細ページ等の直前の記事
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prev_article: Option<ContentSummary>,
    /// 記事詳細ページ等の直後の記事
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_article: Option<ContentSummary>,
    #[serde(default)]
    pub extra_css: String,
    #[serde(default)]
    pub extra_head: String,
    /// `<head>` に足すスクリプト（書き込み専用。ホストが検査して `<script>` のタグにする）。
    /// **スクリプトは、ここでだけ足せる**: `extra_head`・`prepend_content`・`append_content` の中の
    /// `<script>` と `on*` 属性は、ホストが取り除く（docs/csp.md の 4）
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scripts: Vec<InjectedScript>,
    #[serde(default)]
    pub theme_vars: HashMap<String, String>,
    /// 宣言的クエリの結果（クエリ名 → 結果）。マニフェストの `capabilities.render_page.queries` に
    /// 書いた名前の分だけ入る（読み取り専用。返しても反映されない）
    #[serde(default, skip_serializing_if = "serde_json::Map::is_empty")]
    pub queries: serde_json::Map<String, serde_json::Value>,
}

/// `<head>` に足すスクリプト 1 つ。ホストが、マニフェストの宣言と照合して検査し、タグを作る
/// （属性はホストが決める。プラグインは `onload` などを書けない）
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InjectedScript {
    #[serde(flatten)]
    pub source: ScriptSource,
    /// 同意の区分（`analytics` など）。あれば、ホストが同意のあとに実行する形で出す
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub consent: Option<String>,
}

/// スクリプトの中身
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ScriptSource {
    /// `<script src="https://..." async defer>`。URL のホストは、マニフェストの
    /// `capabilities.csp.script_domains` にあるものだけ
    External {
        url: String,
        #[serde(default)]
        async_load: bool,
        #[serde(default)]
        defer: bool,
        /// `crossorigin="anonymous"` を付ける（広告のスクリプトなど、提供元が求めるものだけ）
        #[serde(default)]
        crossorigin: bool,
    },
    /// `<script>コード</script>`。マニフェストに `capabilities.inline_scripts: true` の宣言が要る
    Inline { code: String },
}

impl InjectedScript {
    /// インラインのスクリプト（マニフェストの `capabilities.inline_scripts: true` が要る）
    pub fn inline(code: impl Into<String>) -> Self {
        Self {
            source: ScriptSource::Inline { code: code.into() },
            consent: None,
        }
    }

    /// 外部のスクリプト（ホストは `capabilities.csp.script_domains` にある `https://` の URL と、
    /// `capabilities.local_scripts: true` のときのこのサイトのパスだけ通す。ほかのプラグインのアセットは不可）
    pub fn external(url: impl Into<String>) -> Self {
        Self {
            source: ScriptSource::External {
                url: url.into(),
                async_load: false,
                defer: false,
                crossorigin: false,
            },
            consent: None,
        }
    }

    /// 同意の区分を付ける（同意があるまで実行しない）
    pub fn with_consent(mut self, category: impl Into<String>) -> Self {
        self.consent = Some(category.into());
        self
    }

    /// `async` にする（外部のスクリプトだけ）
    pub fn async_load(mut self) -> Self {
        if let ScriptSource::External { async_load, .. } = &mut self.source {
            *async_load = true;
        }
        self
    }

    /// `crossorigin="anonymous"` を付ける（外部のスクリプトだけ。CORS を許すサーバーのものに限る）
    pub fn crossorigin(mut self) -> Self {
        if let ScriptSource::External { crossorigin, .. } = &mut self.source {
            *crossorigin = true;
        }
        self
    }

    /// `defer` にする（外部のスクリプトだけ）
    pub fn deferred(mut self) -> Self {
        if let ScriptSource::External { defer, .. } = &mut self.source {
            *defer = true;
        }
        self
    }
}

/// 注文の 1 行（商品 × 数量）。価格はホストが商品から決める（プラグインが変えても無視される）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct OrderLine {
    pub product_id: String,
    #[serde(default)]
    pub variant_id: Option<String>,
    #[serde(default)]
    pub variant_title: Option<String>,
    pub slug: String,
    pub title: String,
    #[serde(default)]
    pub sku: Option<String>,
    /// 単価（通貨の最小単位の整数。JPY なら円）
    pub unit_price: i64,
    pub quantity: u32,
    pub line_total: i64,
}

/// 送料・税・割引などの加算・減算（割引は負の金額）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct OrderAdjustment {
    /// `shipping` / `tax` / `discount` / `fee` など
    pub kind: String,
    /// 表示名（カート・注文確認ページ・決済ページに出る）
    pub label: String,
    pub amount: i64,
    #[serde(default)]
    pub code: Option<String>,
    /// 追加したプラグイン（ホストが設定する）
    #[serde(default)]
    pub source: String,
}

impl OrderAdjustment {
    pub fn new(kind: impl Into<String>, label: impl Into<String>, amount: i64) -> Self {
        Self {
            kind: kind.into(),
            label: label.into(),
            amount,
            ..Default::default()
        }
    }
}

/// 配送先
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct ShippingAddress {
    pub name: String,
    pub postal_code: String,
    pub region: String,
    pub city: String,
    pub line1: String,
    pub line2: String,
    pub phone: String,
    pub country: String,
}

/// 見積もり・注文（`calculate-order` / `on-order-status-changed`）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct OrderContext {
    #[serde(default)]
    pub order_id: Option<String>,
    #[serde(default)]
    pub order_number: Option<String>,
    /// ISO 4217 の通貨コード（小文字）
    pub currency: String,
    pub lines: Vec<OrderLine>,
    #[serde(default)]
    pub adjustments: Vec<OrderAdjustment>,
    /// 商品の合計
    pub subtotal: i64,
    /// 支払う金額（ホストが `subtotal` + `adjustments` で計算し直す）
    pub total: i64,
    #[serde(default)]
    pub customer_email: String,
    #[serde(default)]
    pub customer_name: String,
    #[serde(default)]
    pub shipping_address: Option<ShippingAddress>,
    #[serde(default)]
    pub coupon_code: Option<String>,
    /// `pending_payment` / `paid` / `shipped` / `completed` / `cancelled`（見積もり中は `None`）
    #[serde(default)]
    pub status: Option<String>,
    /// プラグインが付ける任意の値（注文に保存される）
    #[serde(default)]
    pub metadata: HashMap<String, serde_json::Value>,
}

impl OrderContext {
    /// 送料・税などを除いた、割引を含む商品の金額（`subtotal` + 割引）
    pub fn discounted_subtotal(&self) -> i64 {
        self.subtotal
            + self
                .adjustments
                .iter()
                .filter(|a| a.amount < 0)
                .map(|a| a.amount)
                .sum::<i64>()
    }
}

/// 注文の作成・状態の変化（`on-order-status-changed`）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct OrderStatusChange {
    pub order: OrderContext,
    /// 変化前の状態（注文の作成時は `None`）
    #[serde(default)]
    pub from_status: Option<String>,
    #[serde(default)]
    pub to_status: Option<String>,
    pub occurred_at: String,
}

/// コンテンツ公開の通知（`on-content-published`）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct PublishedContent {
    pub id: String,
    pub content_type: String,
    pub title: String,
    pub slug: String,
    pub published_at: String,
    #[serde(default)]
    pub author_id: Option<String>,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub fields: HashMap<String, serde_json::Value>,
}

impl PublishedContent {
    pub fn new(
        id: impl Into<String>,
        content_type: impl Into<String>,
        title: impl Into<String>,
        slug: impl Into<String>,
        published_at: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            content_type: content_type.into(),
            title: title.into(),
            slug: slug.into(),
            published_at: published_at.into(),
            author_id: None,
            fields: HashMap::new(),
        }
    }
}

/// 公開サイトから投稿されたコメント（`check-comment`。保存する前）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct CommentSubmission {
    pub content_type: String,
    pub content_id: String,
    pub content_title: String,
    pub content_slug: String,
    /// 返信先のコメント
    #[serde(default)]
    pub parent_id: Option<String>,
    pub author_name: String,
    pub author_email: String,
    /// 本文（プレーンテキスト）
    pub body: String,
    #[serde(default)]
    pub ip: Option<String>,
    #[serde(default)]
    pub user_agent: Option<String>,
    /// ホストの判定（`approved` / `pending`）
    pub status: String,
}

/// コメントの審査結果（`check-comment`）。`Allow` はホストの判定のまま、`Hold` は承認待ちに、
/// `Spam` はスパムにする（ホストの判定より厳しくだけできる）。投稿そのものを断るときは
/// `Err(PluginError::Rejected(..))` を返す
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "verdict", rename_all = "lowercase")]
pub enum CommentVerdict {
    #[default]
    Allow,
    Hold {
        #[serde(default)]
        reason: Option<String>,
    },
    Spam {
        #[serde(default)]
        reason: Option<String>,
    },
}

/// 通知の宛先（`send-notification`）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Recipient {
    /// 特定の人（注文した顧客など）
    Person {
        email: String,
        #[serde(default)]
        name: Option<String>,
    },
    /// サイトの運営者（宛先はプラグインの設定で決める。Slack のチャンネルなど）
    Staff,
}

/// テンプレートから作った、1 つの宛先への通知（`send-notification`）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct NotificationMessage {
    /// 通知の種類（`order.placed` / `order.shipped` / `audit.session.create` など）
    pub kind: String,
    pub recipient: Recipient,
    pub subject: String,
    /// 本文（プレーンテキスト）
    pub body: String,
    /// HTML の本文（ホストの `[notifications].html` が有効なとき。メール API へ送るチャネル向け）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub html: Option<String>,
    /// テンプレートに渡した値（`order` / `audit` / `site_name` など）
    #[serde(default)]
    pub data: serde_json::Value,
}

/// 通知の配信結果（`send-notification`）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    Sent,
    /// 扱わない通知（種類・宛先）。失敗ではなく、ホストは監査ログにも残さない
    Skipped,
}

/// 翻訳する文字列の形式（`translate`）。`Html` はタグを残したままテキストだけを訳す
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum SegmentFormat {
    #[default]
    Plain,
    Html,
}

/// 翻訳する 1 つの文字列（`translate`）。`id` はそのまま返す
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TranslationSegment {
    pub id: String,
    pub text: String,
    #[serde(default)]
    pub format: SegmentFormat,
}

/// `translate` フックの入力
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TranslateRequest {
    pub source_locale: String,
    pub target_locale: String,
    pub segments: Vec<TranslationSegment>,
}

/// 訳された 1 つの文字列（`translate`）
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TranslatedSegment {
    pub id: String,
    pub text: String,
}

/// `translate` フックの出力。受け取った `segments` と同じ `id` を 1 つずつ返す
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct TranslateResponse {
    pub segments: Vec<TranslatedSegment>,
}

/// AegisCMS プラグインが実装するコアトレイト
pub trait Plugin: Default {
    /// 記事保存前フック (`on-before-save`)
    /// 記事の検証、タイトルの整形、自動タグ付け、監査ログ送信などを実行可能
    fn on_before_save(&mut self, post: PostContext) -> Result<PostContext> {
        Ok(post)
    }

    /// コンテンツ AST 変換フック (`transform-content-ast`)
    /// 見出しへのアンカー自動付与、ショートコード展開、シンタックスハイライト加工などを実行可能
    fn transform_content_ast(&mut self, blocks: Vec<BlockNode>) -> Result<Vec<BlockNode>> {
        Ok(blocks)
    }

    /// ページ描画前フック (`on-render-page`)
    /// テーマの動的切り替え、カスタムCSS/メタタグのインジェクション、テーマ変数の書き換えなどを実行可能
    fn on_render_page(&mut self, ctx: PageRenderContext) -> Result<PageRenderContext> {
        Ok(ctx)
    }

    /// カスタムブロックの描画フック (`render-blocks`)
    /// マニフェストの `blocks` で宣言したブロック（本文での名前は `<プラグイン名>/<ブロック名>`）を
    /// 公開ページの表示・プレビューのたびに HTML にする。1 ページのこのプラグインのブロックが
    /// 文書の順にまとめて渡されるので、同じ数・同じ順で HTML を返す（`None` はそのブロックを出さない）。
    /// 返した HTML はサニタイズされる（`<script>`・`on*` 属性・`javascript:` の URL は取り除かれる）
    fn render_blocks(&mut self, blocks: Vec<BlockNode>) -> Result<Vec<Option<String>>> {
        let _ = blocks;
        Ok(Vec::new())
    }

    /// 認証後フック (`on-user-authenticated`)
    /// ログイン成功後・セッション発行前に呼ばれる。IdP のグループからのロールマッピング、
    /// 表示名や属性の補完、ログイン通知などを実行可能。`Err` を返すとログインを拒否する
    fn on_user_authenticated(&mut self, ctx: UserAuthContext) -> Result<UserAuthContext> {
        Ok(ctx)
    }

    /// 注文の計算フック (`calculate-order`)
    /// カートの見積もり・注文の確定時に呼ばれる。送料・税・割引を `adjustments` に追加する。
    /// 変えられるのは `adjustments` と `metadata` だけで、`Err`（`PluginError::Rejected`）を返すと
    /// 注文を断る（無効なクーポン、配送できない地域など。メッセージは顧客に表示される）
    fn calculate_order(&mut self, ctx: OrderContext) -> Result<OrderContext> {
        Ok(ctx)
    }

    /// 注文の通知フック (`on-order-status-changed`)
    /// 注文の作成（`from_status` が `None`）と状態の変化のたびに呼ばれる。通知・外部サービスへの連携用で、
    /// 結果は注文に影響しない（`Err` はログと監査ログに残る）
    fn on_order_status_changed(&mut self, change: OrderStatusChange) -> Result<()> {
        let _ = change;
        Ok(())
    }

    /// 通知の配信フック (`send-notification`)
    /// サーバーの `[notifications].channels` に `"plugin:<プラグイン名>"` と書くと、通知（注文・監査イベント）の
    /// たびに呼ばれる。件名・本文はホストがテンプレートから作ってある。`http::fetch` で Slack・SMS などへ送る。
    /// 扱わない通知は `Ok(Delivery::Skipped)`。`Err` はホストが間隔を空けて再試行する
    /// （`PluginError::Rejected` / `Serialization` は再試行しない）
    fn send_notification(&mut self, message: NotificationMessage) -> Result<Delivery> {
        let _ = message;
        Ok(Delivery::Skipped)
    }

    /// 翻訳フック (`translate`)
    /// サーバーの `[i18n.translation].provider` に `"plugin:<プラグイン名>"` と書くと、コンテンツの翻訳のたびに
    /// 呼ばれる。ホストが本文・フィールドから取り出した文字列（`segments`）を、`http::fetch` で翻訳サービス
    /// （DeepL など）に送って訳し、同じ `id` で返す。`Html` の文字列はタグを壊さずに返す。
    /// `Err` はホストが間隔を空けて再試行する（`PluginError::Rejected` / `Serialization` は再試行しない。
    /// 未対応の言語の組などに使う）
    fn translate(&mut self, request: TranslateRequest) -> Result<TranslateResponse> {
        let _ = request;
        Err(PluginError::Rejected(
            "this plugin does not implement translate".to_string(),
        ))
    }

    /// コメントの審査フック (`check-comment`)
    /// 公開サイトからコメントが投稿され、保存する前に呼ばれる。スパム判定サービス（Akismet など）への
    /// 問い合わせ・独自の NG ワードなどで `Hold`（承認待ち）や `Spam` を返す。
    /// `Err(PluginError::Rejected(..))` で投稿を断る（メッセージは投稿者に表示される）
    fn check_comment(&mut self, comment: CommentSubmission) -> Result<CommentVerdict> {
        let _ = comment;
        Ok(CommentVerdict::Allow)
    }

    /// コンテンツ公開の通知フック (`on-content-published`)
    /// 予約公開した時点などに呼ばれる。通知・外部サービスへの連携・静的サイトの再ビルド用で、
    /// 結果は公開に影響しない（`Err` はログと監査ログに残る）
    fn on_content_published(&mut self, content: PublishedContent) -> Result<()> {
        let _ = content;
        Ok(())
    }
}
