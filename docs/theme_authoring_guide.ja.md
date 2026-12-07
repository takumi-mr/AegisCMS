[← ドキュメント一覧に戻る](README.ja.md)

[English](theme_authoring_guide.md) | **日本語**

# テーマ作成ガイド

公開サイトの見た目（テーマ）の作り方をまとめます。テーマエンジンの仕組み（テンプレートの探索順、プラグインによる書き換え）は [コンテンツ公開 & テーマエンジン開発ガイド](./theme_and_publishing_guide.ja.md) を参照してください。

お手本には [`roastery`](https://github.com/takumi-mr/AegisCMS-Plugin/tree/main/themes/roastery)（サンプルショップ「朝凪珈琲」のテーマ）が一番よくまとまっています。ショップのページまで含めてテーマの色で表示され、スマートフォンの幅にも対応しています。

---

## 1. テーマのひな形生成 (`task theme:new`)

新しいテーマを作成する際は、`task theme:new` コマンドを使用することで、すぐに動作するテンプレート群（`base.html`, `index.html`, `article.html`, `page.html`, `404.html`）、レスポンシブな `style.css`、プレビュー用 SVG、および `theme.json` を一括生成できます。

```bash
# 新規テーマのひな形を生成 (themes/my-theme/)
task theme:new -- my-theme

# 表示名や既存テーマをベースに指定して生成
task theme:new -- coffee-craft --title "Coffee Craft"
task theme:new -- my-default --from default
```

---

## 2. ディレクトリ構成

テーマは `[paths].themes_dir`（既定は `themes/`）の下に、テーマの ID と同じ名前のディレクトリとして置きます。

```text
themes/my-theme/
├── theme.json          # マニフェスト（必須）
├── preview.svg         # Admin Studio のテーマ一覧に出すプレビュー画像（preview.png / .webp / .jpg でも可）
├── templates/
│   ├── base.html       # 全ページ共通の骨組み（必須）
│   ├── index.html      # 記事一覧（トップページが記事一覧のときはトップも）
│   ├── front.html      # トップページ（[theme].front_page = "template" のとき）
│   ├── category.html   # カテゴリの記事一覧
│   ├── search.html     # サイト内検索の結果
│   ├── contact.html    # 問い合わせフォーム
│   ├── article.html    # 記事
│   ├── page.html       # 固定ページ
│   └── 404.html        # 見つからない・非公開のページ
├── locales/          # 言語ごとの文言（任意。下を参照）
│   ├── en.json
│   └── ja.json
└── assets/
    └── style.css       # /theme/assets/style.css で配信される
```

- `templates/` に無いテンプレートは組み込みのテンプレートで描画されます。最初は `base.html` だけを作り、他は組み込みのまま確かめていく進め方もできます。
- ただし将来のテーママーケットプレイスでの配布に使う検証（`validate_theme_package`）は、`theme.json` と `templates/base.html` が無いと通りません。
- `assets/` の中身は `{{ base_path }}/theme/assets/<パス>` で配信されます（画像・フォント・JS も置けます）。
- `locales/<言語>.json` に、テーマ自身の文言を置けます。1 つのテーマが、どの表示言語（`[theme].locale`）でも使えるようになります。中身はキーと文言の JSON オブジェクトで（`{"theme.my-theme.hero": "毎週焙煎したて"}` など）、テンプレートでは `{{ t("theme.my-theme.hero") }}` で出します。組み込みのキーとぶつからないように、キーは `theme.<テーマの ID>.` で始めます。組み込みのキーを書けば、その文言を置き換えることもできます。`t()` は、テーマの表示言語のファイル → 組み込みの文言 → テーマの `en.json` の順に探します。書き方は組み込みと同じで、`{名前}` はエスケープした値に置き換わり、`n` があれば `キー.one` / `キー.other` を使い分けます。文言はテンプレートと同じくそのまま出します（属性の値に使う文言には `"` と `<` を入れない）。`locales/` に置けるのは 256 KiB までの言語のファイル（`en.json`・`ja.json`・`pt-BR.json` など）だけで、ほかのものがあるとインストールで断ります。

## 3. `theme.json`

```json
{
  "id": "my-theme",
  "name": "My Theme",
  "version": "1.0.0",
  "description": "テーマの説明。Admin Studio のテーマ一覧に表示されます。",
  "author": { "name": "Your Name", "url": "https://example.com" },
  "license": "MIT OR Apache-2.0",
  "preview_image": "preview.svg",
  "tags": ["light", "blog"],
  "homepage": "https://example.com/themes/my-theme",
  "min_aegis_version": "0.1.0"
}
```

| キー                                                        | 必須 | 内容                                                                                      |
| ----------------------------------------------------------- | ---- | ----------------------------------------------------------------------------------------- |
| `id`                                                        | ○    | テーマの ID（kebab-case）。ディレクトリ名と同じにする。空ならディレクトリ名を使う         |
| `name`                                                      | ○    | 表示名                                                                                    |
| `version`                                                   |      | セマンティックバージョン（既定 `1.0.0`）                                                  |
| `description`                                               |      | 説明文                                                                                    |
| `author`                                                    |      | 文字列、または `{ "name", "email", "url" }`                                               |
| `license` / `homepage` / `repository` / `min_aegis_version` |      | 配布用の情報                                                                              |
| `preview_image`                                             |      | プレビュー画像のファイル名。無ければ `preview.svg` → `.png` → `.webp` → `.jpg` の順に探す |
| `tags`                                                      |      | 分類用のタグ                                                                              |

`theme.json` が無い・JSON として読めない場合は、ディレクトリ名から作った名前（`my-theme` → `My Theme`）と既定の説明で一覧に出ます（読めないときはサーバーのログに警告が出ます）。

## 4. テンプレート

テンプレートは [MiniJinja](https://docs.rs/minijinja)（Jinja2 互換）で書きます。`.html` のテンプレートでは変数が自動で HTML エスケープされます。

### 3.1 どの URL でどのテンプレートが使われるか

| URL                                                             | テンプレート                                                     | 主な変数                                                                                                                                                                                                                    |
| --------------------------------------------------------------- | ---------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `/`（`[theme].front_page = "posts"`、既定）                     | `index.html`                                                     | `title`（`Latest Stories`）、`items`、`pagination`                                                                                                                                                                          |
| `/`（`front_page = "template"`）                                | `front.html`                                                     | `content_type`（`front`）、`items`（最新の記事 `posts_per_page` 件）、`pagination`（続きは `/articles?page=2`）                                                                                                             |
| `/`（`front_page = "page:<slug>"`）                             | 固定ページと同じ（`page.html` など）                             | 固定ページと同じ。canonical などの URL は `/`                                                                                                                                                                               |
| `/articles`                                                     | `index.html`                                                     | `title`（`Latest Stories`）、`items`、`pagination`                                                                                                                                                                          |
| `/category/{slug}`                                              | `category.html`                                                  | `title`（カテゴリ名）、`slug`、`fields`（カテゴリのフィールド。`description` など）、`items`、`pagination`                                                                                                                  |
| `/tags/{slug}`                                                  | `tag.html`                                                       | `title`（タグの名前）、`slug`、`fields`（`description`）、`items`（記事・固定ページ・商品を新しい順。公開ページの URL は `item.fields.url`）、`pagination`（[タグ](tags.ja.md#6-公開サイト)）                               |
| `/tags`                                                         | `tags.html`                                                      | `items`（公開中のコンテンツが付いたタグ。`item.title` が名前、`item.fields.url`・`item.fields.count`・`item.fields.description`）（[タグ](tags.ja.md#6-公開サイト)）                                                        |
| `/search`                                                       | `search.html`                                                    | [サイト内検索](search.ja.md#3-検索ページsearch)（`fields.query`、`items`、`pagination`）                                                                                                                                    |
| （各ページの `</body>` の前に差し込む）                         | `consent.html`                                                   | [Cookie の同意バナー](consent.ja.md#3-テーマでバナーを作るtemplatesconsenthtml)（`base.html` を継承しない断片。`fields.consent`・`fields.categories`・`fields.message`。`data-aegis-consent-*` の属性でスクリプトが動かす） |
| （各ページの `<body>` の直後に差し込む）                        | `notices.html`                                                   | [お知らせバナー](notices.ja.md#3-テーマでお知らせを作るtemplatesnoticeshtml)（`base.html` を継承しない断片。`fields.notices`。`data-aegis-notice-*` の属性でスクリプトが動かす）                                            |
| `/newsletter`、`/newsletter/confirm`、`/newsletter/unsubscribe` | `page.html`                                                      | [ニュースレター](newsletter.ja.md#3-申し込みのページ)（`content_html` に説明とフォーム・確認や停止のボタン・結果が入る。`slug` は `newsletter`）                                                                            |
| `/contact`、`/contact/{name}`                                   | `contact.html`                                                   | [問い合わせフォーム](contact.ja.md#21-テーマのテンプレートcontacthtml)（`fields.form_html`、`fields.sent`、`fields.form`）                                                                                                  |
| `/articles/{slug}`                                              | `article.html`                                                   | `title`、`content_html`、`author`、`published_at`、`updated_at`、`fields`、`relations`、`comments`（[コメント](#6-コメント欄)）                                                                                             |
| `/{slug}`                                                       | `page.html`（固定ページ）または `article.html`                   | 同上                                                                                                                                                                                                                        |
| `/{slug}`（固定ページの `layout` が `blank`）                   | `blank.html`                                                     | 同上。ヘッダー・フッター・幅の制約の無い白紙のページ（LP 向け）。`layout` にほかの名前（例: `landing`）を入れると、テーマの `landing.html` を使う                                                                           |
| `/forum` 以下                                                   | `forum_index.html` / `forum_category.html` / `forum_thread.html` | [掲示板](forum.ja.md#2-公開サイト)                                                                                                                                                                                          |
| 見つからない・非公開                                            | `404.html`                                                       | `title`（`Page Not Found`）、`content_html`（理由の一文）                                                                                                                                                                   |
| メンテナンス中（`503 Service Unavailable`）                     | `maintenance.html`                                               | `title`（`Maintenance` / `メンテナンス中`）、`fields.message`（設定された案内文）、`content_html`（`<p>` で包んだ案内文）。既定は `base.html` を継承しない独立した HTML。`base.html` を継承することも可能                   |
| `/products`                                                     | `products.html`                                                  | `title`、`items`、`pagination`、`theme_vars`                                                                                                                                                                                |
| `/products/{slug}`                                              | `product.html`                                                   | `title`、`content_html`、`fields`（`price` / `stock` など）、`relations`、`theme_vars`（`reviews_*` を含む。レビュー欄は [会員アカウント 4.4](members.ja.md#44-商品ページのレビュー)）                                      |
| `/cart`                                                         | `cart.html`                                                      | `theme_vars`                                                                                                                                                                                                                |
| `/orders/{id}`                                                  | `order.html`                                                     | `slug`（注文 ID）、`theme_vars`                                                                                                                                                                                             |
| `/account`・`/account/login`・`/account/register`               | `account.html`                                                   | `slug`（`home` / `login` / `register`）、`theme_vars`（`account_*`。[会員アカウント 4.3](members.ja.md#43-テーマ)）                                                                                                         |

### 3.1.1 トップページ（`[theme].front_page`）

| 値                | `/` に出すもの                                                                                                                                         | 記事一覧                                                                                                                         |
| ----------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------- |
| `"posts"`（既定） | 記事一覧（`index.html`）                                                                                                                               | `/` と `/articles` の両方。テンプレートの中では区別できないので、ヒーローなどトップだけに出したい要素も `/articles` に表示される |
| `"template"`      | テーマの `front.html`。ランディングページ向け。最新の記事が `items` に入るので、「お知らせ」の欄などに使える。テーマに無ければ `index.html` と同じ表示 | `/articles`                                                                                                                      |
| `"page:<slug>"`   | 固定ページ（Admin Studio で編集できる。「ブランク LP」のレイアウトも使える）。ページが無い・非公開なら記事一覧                                         | `/articles`                                                                                                                      |

`"posts"` 以外にするときは、テーマのナビゲーションの記事一覧へのリンクを `{{ articles_url }}` にしてください。

### 3.1.1a 記事・カスタム型の URL（スキーマの `public_path`）

スキーマ（`schemas/*.yaml`）に `public_path` を書くと、その型の公開ページの URL の先頭を決められます。

```yaml
# schemas/article.yaml: /articles を /news に変える
content_type: article
public_path: /news
```

```yaml
# schemas/works.yaml: /works/{slug} に詳細ページを持たせる
content_type: works
public_path: /works
```

- `public_path: auto`（`true` でも可）と書くと、型名から `/<型名>` を決めます（`content_type: works` なら `/works`）。型を足すだけで URL とテンプレートの名前が決まるので、`news`・`blog`・`works` のように何個でも同じ書き方で増やせます。
- 書かない型は公開しません（内部用のスキーマが、足しただけで公開されないようにするため）。
- 省略したときは、`article` が `/articles`、`page` が `/{slug}`、ほかの型は公開ページを持ちません。`page` と `category` には付けられません。
- 値は `/` と小文字・数字・`-`・`_` の 1 つの区切り（`/news`）だけです。`/api`・`/category`・`/tags`・`/products` など、サーバーが使っている名前や、ほかの型と同じ値は、起動時にエラーになります。
- `article` に付けると、一覧と詳細が新しい URL になり、旧 `/articles`・`/articles/{slug}` は新しい URL へ 301 で転送します。フィード・サイトマップ・canonical・リダイレクトの対象も新しい URL に従います。
- カスタム型には、記事と同じ形で次のページが付きます（お知らせを `/news`、ブログを `/blog` のように型を分けて使えます）。
    - 一覧 `/works`（`?page=N` でページ送り）: テーマの `<content_type>_list.html`（例: `works_list.html`）、無ければ `index.html`。`title` は型の `label` です。
    - フィード `/works/feed.xml`: 一覧の `<head>` に自動検出用の `<link>` を入れます。
    - 詳細 `/works/{slug}`: テーマの `<content_type>.html`（例: `works.html`）、無ければ `article.html`。関連記事（`related_posts_limit`）、前後の記事、コメント（`[comments].content_types` に型名を入れたとき）も記事と同じ設定で出ます。
    - サイトマップに一覧と詳細が入ります。
    - トップ（`/`）、`/feed.xml`、カテゴリ・タグのページ（とそのフィード）には、既定では記事だけが載ります。ほかの型も混ぜたいときは、下の `[theme].latest_types` に型名を並べます。
- 変更はサーバーを再起動すると反映されます。YAML のほかに、Admin Studio の「設定」の「公開 URL」からも変えられます（DB に保存し、起動時に YAML の値より優先します。YAML は書き換えません。空にすると YAML の値に戻ります。[admin-settings.ja.md](admin-settings.ja.md#公開-url)）。

`[theme]` の `latest_types` に型名を並べると、トップ・`/feed.xml`・カテゴリ・タグのページ・それぞれのフィードに、その型を新しい順に混ぜて載せます（既定は `["article"]`）。

```toml
[theme]
latest_types = ["article", "works"]   # 記事と works をまとめて新着に並べる
```

- 記事以外は、スキーマに `public_path` を持つ型だけ指定できます（スキーマが無い型・`public_path` が無い型は起動時にエラー）。
- 記事の一覧（`/articles` など）と、各型の一覧・フィード（`/works`・`/works/feed.xml`）は、その型だけを載せます。
- カテゴリのページには、そのカテゴリを指す関係フィールド（`category_id` は全型に組み込み）を持つ型が載ります。
- テーマの中では、`{{ item.content_type }}` で型を見分け、リンクは `{{ item.fields.url }}` を使います。
- 型を混ぜると、型ごとに先頭から（ページ番号 × `posts_per_page`）件まで読んで並べ替えます。ページが深くなるほど読む件数が増えます。

テーマの中では URL を自分で組み立てず、サーバーが渡す値を使ってください。`public_path` を変えても、リンクが壊れません。

| 書くもの                | 意味                                                                                                     |
| ----------------------- | -------------------------------------------------------------------------------------------------------- |
| `{{ item.fields.url }}` | 一覧（`items`）・関連記事（`related_articles`）・前後の記事（`prev_article` / `next_article`）のリンク先 |
| `{{ articles_url }}`    | 記事一覧の URL（`/articles` または `public_path`）                                                       |

どちらも `base_path` を含むので、前に `{{ base_path }}` を付けないでください。`{{ base_path }}/articles/{{ item.slug }}` と書く従来のテーマは、`public_path` を変えない間は動きます。変えたあとは、そのリンクが 301 を経由します。記事の `public_path` を変えているサイトでは、有効なテーマに直書きがあると起動時のログに注意が出ます（`templates/index.html:12 links to /articles directly …`）。`theme dev` のパッケージ検証（Theme Builder の書き出し画面）にも注意として出ます。

### 3.1.2 カテゴリの記事一覧とフィード

- `/category/{slug}` は、記事のスキーマの `target: category.<フィールド>` の関係フィールド（`category_id` は全コンテンツ型に組み込みで、YAML に書かなくても使えます）がそのカテゴリを指す記事を並べます。テーマに `category.html` が無ければ組み込みのテンプレートを使います。カテゴリへのリンクは `{{ base_path }}/category/{{ item.relations.category_id.slug }}` のように書けます。
- Atom フィードは `/feed.xml`（新しい記事）と `/category/{slug}/feed.xml`（カテゴリの記事）。どちらも最新 20 件で、本文の HTML も含みます。自動検出用の `<link rel="alternate" type="application/atom+xml">` はサーバーが `extra_head` に入れるので、テーマで出力する必要はありません（カテゴリのページにはカテゴリのフィードも入ります）。
- フィードの URL は Admin Studio の **Settings › SEO** の canonical URL を基準にします。未設定ならリクエストの Host（とリバースプロキシの `X-Forwarded-Proto`）から作ります。

ショップのテンプレート（`products.html` 以降）は、テーマに無くても組み込みのテンプレートがテーマの `base.html` の中に描画されます（[5. ショップのページ](#5-ショップのページ)）。`blank.html` と掲示板のテンプレートも組み込みのものがあり、テーマに同じ名前のファイルを置くと置き換えられます。

固定ページのレイアウトは Admin Studio のエディタ（「テーマ標準」/「ブランク LP」）で選び、スキーマ `page` の `layout` フィールドに保存されます。ブランク LP の中身は「カスタム HTML」ブロック（`core/html`）で自由に書けます。このブロックの HTML はエスケープせずにそのまま出力します（`[security]` のリンク・画像の属性の付与だけが掛かり、`<script>` も残ります）。デザインを作り込んだ LP にするなら、`landing` のような独自のレイアウトにして、ヘッダー・フッター・動きをテーマで描きます。その動くサンプル（`landing.html` を持つテーマ、`front_page = "page:home"`、申し込みフォーム、宣言的クエリのお知らせ付き）が [`examples/landing-page/`](../examples/landing-page) です。

### 3.2 変数

すべてのページで使える変数:

| 変数                              | 内容                                                                                                                                                                                                                                  |
| --------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `base_path`                       | サイトを公開しているパス（例: `/cms`。ルートで公開しているときは空文字）。**サイト内のリンクとアセットには必ず先頭に付ける**                                                                                                          |
| `site_title` / `site_description` | サイト名（Admin Studio の **Settings › Site** で変更した値、無ければ `[theme].site_title`）/ `[theme].site_description`                                                                                                               |
| `title` / `slug`                  | ページのタイトル・スラッグ                                                                                                                                                                                                            |
| `content_type`                    | `index` / `article` / `page` / `error` など                                                                                                                                                                                           |
| `extra_css`                       | `[theme].custom_css` とプラグインが足した CSS                                                                                                                                                                                         |
| `extra_head`                      | `<head>` に足す HTML（サイトの favicon の `<link rel="icon">` と、プラグインが足したもの）。**`<head>` の中で必ず `{{ extra_head \| safe }}` を出力する**                                                                             |
| `theme_vars`                      | プラグインやショップが渡す文字列の辞書                                                                                                                                                                                                |
| `locale`                          | 表示言語（`[theme].locale`、`en` / `ja`）。`<html lang="{{ locale }}">` に使う                                                                                                                                                        |
| `t("キー", ...)`                  | 表示言語の文言を返す関数。テーマの文言（`locales/`。[2](#2-ディレクトリ構成)）か組み込みの文言（`{{ t("nav.home") }}`。組み込みのキーは `crates/aegis-theme/src/messages.rs`）。ループ変数に `t` を使わない（この関数を隠してしまう） |
| `admin_url`                       | Admin Studio へのリンクの URL（`base_path` と `[server].admin_path` 込み）。**出さない設定のときは空文字**なので `{% if admin_url %}...{% endif %}` で囲む。`/admin/` を直接書かない                                                  |
| `show_powered_by`                 | フッターに「Powered by AegisCMS」などの表記を出すか（`[theme].show_powered_by`、既定は `true`）。表記は `{% if show_powered_by %}...{% endif %}` で囲む                                                                               |

> [!NOTE]
> 組み込みの機能が出す名前（`aegis-consent-*`、`data-aegis-*`、`/_aegis/consent.js` など）は、応答が返る直前に `[server].namespace`（既定 `cms`）の接頭辞へ置き換わります。テンプレートや CSS には `aegis-` と書いたままでよく、HTML・CSS・JS で同じ置き換えが掛かるので食い違いません。ブラウザの開発者ツールやサイト上では `cms-consent-*` などの名前で見えます（[configuration.md 4.6](configuration.ja.md#46-使っている-cms-を特定されにくくする)）。

一覧（`items` の各要素）: `title`、`slug`、`excerpt`（本文の先頭 140 文字）、`published_at`、`created_at`、`content_type`、`fields`（カスタムフィールド）、`relations`（解決済みのリレーション。例: `item.relations.category_id.title`）。

宣言的クエリの結果（グローバル変数 `queries`）: `queries/<name>.yaml` で宣言した集計・一覧を、ページに依らず `{% for r in queries.by_brand %}{{ r.brand }}: {{ r.n }}{% endfor %}` のように読めます（どのページでも使えます）。定義の書き方は [queries.md](queries.ja.md)。結果の文字列は利用者が入力した値なので、`safe` は付けないでください。

ページ送り（`pagination`）: `page`、`per_page`、`total_items`、`total_pages`、`prev_url` / `next_url`（`base_path` 込み。無ければ空）。

### 3.3 フィルター

| フィルター       | 例                                                 | 結果                                                                      |
| ---------------- | -------------------------------------------------- | ------------------------------------------------------------------------- |
| `date_short`     | `{{ published_at \| date_short }}`                 | `2026-10-23`（先頭 10 文字）                                              |
| `datetime_short` | `{{ created_at \| datetime_short }}`               | `2026-10-23 14:05`（分まで。UTC のまま、`T` を空白に）                    |
| `truncate(n)`    | `{{ item.excerpt \| truncate(90) }}`               | n 文字を超えたら切って `...` を付ける（文字数で数えるので日本語でも安全） |
| `money(通貨)`    | `{{ fields.price \| money(theme_vars.currency) }}` | `¥1,780`（金額は最小単位の整数）                                          |
| `safe`           | `{{ content_html \| safe }}`                       | エスケープしない                                                          |

`safe` を付けてよいのは `content_html`（サーバーがサニタイズ済み）、`extra_css`、`extra_head` だけです。カスタムフィールドなど、利用者が入力した値には付けないでください。

### 3.4 `base.html` に必ず入れるもの

```html
<!DOCTYPE html>
<html lang="ja">
<head>
  <meta charset="UTF-8">
  <meta name="viewport" content="width=device-width, initial-scale=1.0">
  <title>{% if title %}{{ title }} | {% endif %}{{ site_title }}</title>
  <meta name="description" content="{{ site_description }}">
  <link rel="stylesheet" href="{{ base_path }}/theme/assets/style.css">
  {% if extra_css %}
  <style>{{ extra_css | safe }}</style>
  {% endif %}
  {{ extra_head | safe }}
</head>
<body>
  <header>
    <a href="{{ base_path }}/">{{ site_title }}</a>
    <nav>
      <a href="{{ articles_url }}">Articles</a>
    </nav>
  </header>
  <main>
    {% block content %}{% endblock %}
  </main>
</body>
</html>
```

- **`viewport` の meta**: 無いとスマートフォンで PC 幅のまま縮小表示されます。
- **`base_path`**: 付けなくてもルート公開では動きますが、サブパス公開（[設定リファレンス](./configuration.ja.md#42-サブパスで公開する)）でリンクが切れます。
- **`extra_css | safe`**: `safe` を付けないと `"` や `>` がエスケープされ、`[theme].custom_css` の CSS が壊れます。
- **`{% block content %}`**: 他のテンプレート（組み込みのショップのテンプレートを含む）はこのブロックに中身を入れます。名前を変えないでください。

他のテンプレートは `base.html` を継承します。

```html
{% extends "base.html" %}

{% block content %}
<article>
  <h1>{{ title }}</h1>
  {% if published_at %}<time>{{ published_at | date_short }}</time>{% endif %}
  <div class="prose">{{ content_html | safe }}</div>
</article>
{% endblock %}
```

### 3.5 テンプレートを部品に分ける（ツールバー・サイドメニュー・FAB）

テンプレートエンジン（minijinja）は `{% include %}`・`{% macro %}`・`{% from "x.html" import name %}` に対応しています。繰り返す部分や大きな部分は `templates/` に別のファイルとして置き、`base.html` や他のテンプレートから呼び出します。部品からは、読み込んだテンプレートと同じ変数が見えます。部品の探し方は、ほかのテンプレートと同じ（テーマの `templates/`、なければ組み込み）です。

```html
{% include "toolbar.html" %}
{% from "macros.html" import post_card %}
{{ post_card(item) }}
```

公式のサンプルテーマ [`app-shell`](https://github.com/takumi-mr/AegisCMS-Plugin/tree/main/themes/app-shell) は、この仕組みだけで作ったアプリ風のレイアウトです。上に固定のツールバー、狭い画面ではドロワーになるサイドメニュー、小さなスピードダイヤルを開く浮遊ボタン（FAB）があります。JavaScript は使いません。

- 開閉の状態は `<input type="checkbox">` が持ちます。`<label for="...">` で切り替え、CSS が `:checked` と兄弟セレクター（`~`）で読み取ります。チェックボックスは `base.html` で部品より**前**に置きます。
- FAB の項目は普通のリンク（`<a href="#top">`）です。`scroll-behavior: smooth` でなめらかに動きます。
- メニューの現在地は `content_type` で決めます（`{% if content_type == 'tag' %} is-active{% endif %}`）。
- メニューのリンクは `sidebar.html` に手で書きます。メニューの編集機能はありません。
- CSS だけでは足りない動きは、`assets/*.js` にスクリプトを置きます（[6a](#6a-スクリプトの書き方インラインを書かない)）。

## 4. CSS の書き方

### 4.1 色は CSS 変数にまとめ、`--accent` を定義する

```css
:root {
  --my-bg: #fbf8f3;
  --my-text: #2b211b;
  --my-accent: #a4552c;
  --accent: var(--my-accent); /* ショップのボタン・バッジの色 */
}
```

組み込みのショップのページは、ボタンなどの色に `--accent` を使います（無ければ紫 `#6366f1`）。それ以外の線や背景は半透明のグレーなので、明るいテーマでも暗いテーマでもそのまま読めます。

### 4.2 リセットで消したものは戻す

`* { margin: 0; padding: 0; }` のリセットを使うと、本文のリストの字下げや段落の余白も消えます。記事・固定ページの本文（`content_html` を入れる要素）には、見出し・段落・リスト・引用・コード・画像のスタイルを書いてください。

```css
.prose p { margin-bottom: 1.5rem; }
.prose h2 { margin: 2.5rem 0 1rem; }
.prose ul,
.prose ol { padding-left: 1.4rem; margin-bottom: 1.5rem; }
.prose img { max-width: 100%; height: auto; }
.prose pre { overflow-x: auto; }
```

商品ページの本文（組み込みの `product.html` の `.prose`）には、詳細度 0 の最低限の余白と字下げが組み込まれています。テーマの `.prose` の指定があればそちらが優先されます。

### 4.3 本文のブロック（表・目次・注記・引用・折りたたみ）

本文の表・目次・注記・引用の出典・折りたたみには、詳細度 0 の最低限のスタイルが組み込まれています（[本文のブロック 3](blocks.ja.md#3-見た目)）。テーマで見た目を変えるときは `.aegis-table`・`.aegis-toc`・`.aegis-callout`（種類ごとの色は `--aegis-callout`）などを指定します。テーマの `.prose table` などの指定があれば、そちらが優先されます。

### 4.4 スマートフォン（幅 320〜390px）で崩さない

実際に起きた崩れから、気をつける点をまとめます。

- **ヘッダーは折り返せるようにし、サイト名は折り返さない**。日本語は文字ごとに改行できるので、横並びのメニューに押されるとサイト名が 1 文字ずつ縦に並びます。

    ```css
    .header-inner { display: flex; justify-content: space-between; align-items: center; flex-wrap: wrap; gap: 0.75rem 1.5rem; }
    .brand { white-space: nowrap; }
    .nav { display: flex; flex-wrap: wrap; gap: 0.5rem 1rem; }
    ```

- **グリッドの最小幅は `min(..., 100%)` で包む**。`minmax(320px, 1fr)` は、画面から余白を引いた幅が 320px 未満になると横にはみ出します。

    ```css
    .cards { display: grid; grid-template-columns: repeat(auto-fill, minmax(min(320px, 100%), 1fr)); }
    ```

- **横に並べた入力欄には `min-width: 0` を付ける**。`flex: 1` の `<input>` にはブラウザが決めた最小幅があり、隣のボタンを画面の外へ押し出します。
- **固定の `width` を避ける**。`width: 900px` ではなく `max-width: 900px; width: 100%` にします。装飾用の大きな要素（背景の光など）は `position: fixed` か `overflow: hidden` の親の中に置きます。
- **余白は狭い画面で減らす**。左右 `1.5rem` の余白は 320px 幅では大きいので、`@media (max-width: 600px)` で `1rem` 程度にします。

## 5. ショップのページ

`[commerce].enabled = true` のとき、`/products`・`/products/{slug}`・`/cart`・`/orders/{id}` が使えます。テーマに `products.html` などが無ければ組み込みのテンプレートを使います。組み込みのテンプレートはテーマの `base.html` の `content` ブロックの中に描画され、色は 4.1 の `--accent` に合わせます。多くのテーマはショップのテンプレートを書かなくても足ります。

見た目を変えたいときは、まず CSS で組み込みのクラス（`.aegis-shop`、`.aegis-card`、`.aegis-button`、`.aegis-product` など）を上書きしてください。テンプレートを自分で書く場合は、組み込みのテンプレート（`crates/aegis-theme/src/builtins.rs` の `PRODUCTS_TEMPLATE` など）を写して始めます。その際は次の 2 点を守ってください。

- `{% include "shop_common.html" %}` を残す。カートのスクリプト（`/shop/cart.js`）と、カートの件数を出すナビゲーションがここに入っています。
- カートに入れるボタンは、組み込みと同じ `data-aegis-add-to-cart` などの属性を付ける。カート・注文確認の中身（`#aegis-cart`、`#aegis-order`）はスクリプトが描画します。

ショップで使える `theme_vars`: `shop_enabled`（`"true"` / `"false"`）、`currency`、`products_url`、`cart_url`、`shop_api`、`cart_script`（どれも `base_path` 込み）。

## 6. コメント欄

`[comments].enabled = true` で、`[comments].content_types` の種類のページ（`article.html` / `page.html` / `product.html`）に変数 `comments` が渡ります（[コメント](comments.ja.md#3-公開サイト)）。本文の後（`</article>` の前など）に組み込みのコメント欄を読み込んでください。コメントを受け付けないページでは `comments` が無いので、何も出ません。

```jinja
{% if comments %}{% include "comments.html" %}{% endif %}
```

- 組み込みのコメント欄は、色をテーマの文字色を基準にした半透明と `--accent` で指定しているので、多くのテーマはそのまま使えます。見た目は CSS で `.aegis-comments`、`.aegis-comment`、`.aegis-comment-form` などを上書きします。
- 自分で書く場合は、テーマの `templates/comments.html` に置きます（組み込みの `COMMENTS_TEMPLATE` を写して始める）。一覧は `comments["items"]`（`.items` は辞書のメソッド名と重なる）、各コメントの本文は `{{ c.body_html | safe }}`（エスケープ済み）、返信の字下げは `c.depth` です。フォームは `comments.post_url` に JSON で送ります。ハニーポットの欄（`website`）を残してください。

## 6a. スクリプトの書き方（インラインを書かない）

公開ページの CSP は、**既定で Strict**（`script-src` に `'unsafe-inline'` が無い。`[security].strict_csp = "on"`。[csp.md](csp.ja.md)）です。テンプレートに直接書いた **`<script>…</script>`（`src` の無いもの）と `onclick` などの `on*` 属性は動きません**。次のように書いてください（前の動きに戻すには `[security].strict_csp = "off"`）。

- **スクリプトは `themes/{名前}/assets/*.js` に置いて、`<script src="{{ base_path }}/theme/assets/x.js" defer></script>` で読む**（自分のオリジンのファイルなので、CSP で止まりません）。
- **`on*` 属性は使わず、スクリプトの側で `addEventListener` を使う**（例: `<button data-scroll-top>` を、外部のスクリプトで結ぶ。ただのページ内リンク `<a href="#">` で足りることもあります）。
- **どうしてもインラインにするときは、`{{ inline_script("コード") }}`** で出します（`{{ inline_script("コード", consent="analytics") }}` なら、同意のあとに実行する形）。ホストがタグを作り、本文のハッシュを CSP に登録します（`[security].strict_csp` が `on` のときも動く）。`<script>` を直接書いたものは、ハッシュが無いので動きません。`</script` と `<!--` は自動で無害にします。
- 値をスクリプトに渡すときは、`data-*` 属性か `<script type="application/json">`（データのブロック。実行されないので CSP に当たりません）を使います。
- **同梱のテーマと組み込みのテンプレートは、すでにインラインのコードを出しません**（`aegis-theme` のテストが、全テンプレートを描画して確かめています）。組み込みのコメント欄・初期セットアップ画面・アクセス解析のビーコンは、`/_aegis/…js` の外部ファイルです。
- プラグインのスクリプトは、プラグイン側が構造化して足します（[ABI 仕様 5.3.3a](plugin_abi_specification.ja.md#533a-on_render_page-でスクリプトを足すscriptsabi-2)）。テーマが気にすることはありません。

### 6a-2. `<style>` の書き方

`style-src` からも `'unsafe-inline'` が無い（Strict）ので、テンプレートに直接書いた `<style>…</style>` は止まります。**`{% filter inline_style %}…{% endfilter %}`** で包むか（`{{ inline_style("CSS") }}` でもよい）、`assets/*.css` を `<link>` で読んでください。ホストがタグを作り、本文のハッシュを CSP に登録します。**`style="…"` 属性も止まります**（CSP の `style-src` が属性にも効く）。クラスにして、`<style>`（`inline_style`）かスタイルシートに書いてください。値が動的なときは、値ごとのクラスを用意するか、`data-*` 属性と CSS の `attr()`／クラスの切り替えにします。同梱のテーマは `assets/style.css` のクラス（`ts-<番号>`）に置き換え済みです（[csp.md の 6.1](csp.ja.md#61-スタイルstyle-はハッシュstyle-属性は使わない)）。

## 6b. フォント（外部のスタイルシートは CSP に止められる）

公開ページの CSP は、`fonts.googleapis.com` のような外部のスタイルシートを許しません。次のどちらかにします（詳しくは [csp.md の 8](csp.ja.md#8-テーマのフォント外部のスタイルthemejson-の-csp)）。

- **フォントをテーマに入れる**: woff2 を `themes/{名前}/assets/fonts/` に置き、`style.css` の `@font-face` で読む（`url('../assets/fonts/x.woff2')` ではなく、`{{ base_path }}/theme/assets/fonts/x.woff2` のテンプレート側で出すか、`style.css` の相対パス）。外部に頼らないので、CSP も訪問者の IP も気にしなくてよい。
- **`theme.json` に `csp` を書く**: `"csp": { "style_domains": ["fonts.googleapis.com"], "font_domains": ["fonts.gstatic.com"] }`。日本語のウェブフォントなど、自分で配信しにくいとき。管理画面のテーマのカードに、外部のホストが出る。

組み込みの default テーマは、Plus Jakarta Sans と JetBrains Mono の Latin のサブセットを自分で配信しています（日本語は、システムのフォント）。

## 7. 開発の流れ

1. `themes/` に既存のテーマ（`default` や、[AegisCMS-Plugin](https://github.com/takumi-mr/AegisCMS-Plugin/tree/main/themes) の公式のテーマなど）をコピーし、ディレクトリ名と `theme.json` の `id` を変える。
2. 設定で `[theme].reload_templates = true` にする。描画のたびにテンプレートを読み直すので、サーバーを再起動せずに確かめられます（本番では `false`）。CSS などのアセットは毎回ファイルから配信されます。
3. テーマを切り替える。Admin Studio の **Settings → Themes**、`PUT /api/v1/themes/active`（`{"theme_id": "my-theme"}`、admin のみ）、または `[theme].active` で切り替えます。Admin Studio か API で切り替えると DB に保存し、以後は `[theme].active` より優先します。
4. 中身のあるサイトで確かめる。サンプルショップ（`task demo:shop` と、別のターミナルで `task demo:shop:seed`。手順は [examples/coffee-shop](../examples/coffee-shop)）を使うと、記事・固定ページ・商品・カテゴリが揃います。

### `theme dev`（DB なしで素早く確かめる）

```bash
task dev:theme -- themes/my-theme      # = cargo run -p aegis-theme-dev -- themes/my-theme（http://127.0.0.1:8090/）
```

開発サーバーは独立した軽量クレート `aegis-theme-dev` に分離されており、初回でも数秒〜十数秒で高速に起動します。テーマのフォルダーを直接読み、DB・プラグイン・ログインなしでサンプルのデータを描画します。`templates/`・`assets/`・`samples/` のファイルを保存すると、開いているページが自動で読み込み直されます。テンプレートの文法エラーは、ページ上に理由を表示します（直して保存すれば、そのまま戻ります）。エディターは自由に選べます。

- **サンプル**: `templates/` の `base.html` 以外すべてに、既定のデータ（タイトル・本文・一覧の記事 3 件・ページ送り）で `/preview/<名前>`（`index.html` なら `/preview/index`）が用意されます。 ほかのテンプレートから `{% include %}` や `{% import %}` で読み込まれている部品は、トップの一覧で「Parts」に分けて表示します（単体では `base.html` に包まれない断片として描画されます）。
- **データを変える・増やす**: `samples/<名前>.json` に `PageRenderContext` の項目（[3.2 変数](#32-変数)）を書くと、既定のデータの上書きになります（最上位のキー単位）。既定に無い名前なら、ページが増えます。`"template": "article.html"` で使うテンプレートを選べます（省くと `<名前>.html`）。`samples/` はインストール時に使われないので、そのまま置いておけます。
- **CSP（Strict）**: プレビューのページには、公開サイトの既定の CSP（[csp.md](csp.ja.md)）が付きます。直接書いたインラインの `<script>`・`<style>`・`on*` 属性など、公開したら動かなくなるものは、ページの右下に理由と直し方つきで出ます（`theme.json` の `csp` で宣言したホストは許されます）。強制しないなら `--csp report-only`、付けないなら `--csp off`。
- **アセット**: `/theme/assets/...` と `/themes/<id>/assets/...` で配信します。
- **宣言的クエリ（`queries`）のサンプル**: テンプレートが `queries.<name>`（[queries.md](queries.ja.md)）を読むときは、`samples/queries.json` に**クエリ名 → 結果の配列**を書きます。ページのサンプルではなく、全ページの `queries` になります（保存すると次の描画に反映。Theme Builder では保存していない編集中の内容でも描画できます）。無い名前は未定義になり、`queries.x[0]` のような読み方は描画のエラーになります。結果は配列でなければならず（集計は行の配列、`select` を省いた一覧は `items` と同じ形）、違うとエラーに出ます。サイトの定義から雛形を作るには:

    ```bash
    cargo run -p aegis-theme-dev -- themes/my-theme --init-queries --queries-dir ../site/queries --schemas-dir ../site/schemas
    ```

    クエリは実行せず、定義の形に合う決まった値（集計は 3 行、一覧は最大 3 件）を `samples/queries.json` に書いて終わります（サーバーは起動しません）。すでにあるクエリの結果は残し、足りない名前だけを足します（`--force` で作り直し）。値に意味は無いので、空の結果・長い文字列・0 など、確かめたい場面に合わせて手で直してください。実際のクエリは、`theme dev` では発行しません（DB を使わないため）。

- **公開サイトとの違い**: プラグインの `on-render-page`、コメント欄・ショップ・フォーラムのデータ、`[theme]` の設定（`theme_vars`・`custom_css`）は反映されません。必要なら `samples/*.json` に書いてください。最終確認は、実際のサイトで行います。
- **待ち受けと表示言語**: 既定は `127.0.0.1:8090`（`--host`・`--port`）。表示言語は `--locale <LOCALE>`（`-l`、既定 `en`。例: `-l ja`）で指定できます。テンプレートは任意のコードを実行できる開発用の機能なので、公開するネットワークには出さないでください。
- **エラーの場所**: 失敗したときは、どのテンプレートの何行目かが分かります（`{% include %}`・`{% extends %}` の先で起きたときは、その先のファイルと行）。
- **JSON API**（Theme Builder の UI 用）:
    - `GET /__dev/api/theme`: マニフェスト・テンプレート・サンプルの一覧
    - `GET /__dev/api/samples/<名前>`: 描画データ
    - `GET /__dev/api/check`: 全サンプルを描画して、失敗（`error` に `message`・`template`・`line`）を返す。CI にも使えます
    - `GET /__dev/api/package/validate`: テーマパッケージとしての適合性（マニフェスト必須項目、base.html、署名状態）を検証する
    - `POST /__dev/api/package/sign`: テーマパッケージのダイジェストを計算し Ed25519 署名ファイル（`signature.json`）を生成・保存する（鍵ペアの自動生成または秘密鍵指定）
    - `GET /__dev/api/package/export`: 配布用 ZIP アーカイブ（`samples/` や隠しファイルを除外）をダウンロードする
    - `GET /__dev/api/files`、`GET`・`PUT`・`DELETE /__dev/api/files/<パス>`、`POST /__dev/api/rename`: ファイルの一覧・読み出し・保存・削除・改名。対象は `theme.json`（削除・改名不可）と、`templates/`・`samples/`・`assets/` の下のテキストファイル（`.html`・`.css`・`.js`・`.json`・`.svg` など、1MiB まで）です。`..`・隠しファイル・フォルダーの外は拒否します
    - `POST /__dev/api/render`: 保存していない内容（`templates` に名前 → 中身、`samples` に名前 → JSON、オプショナルで `block` にブロック名）を反映して描画し、利用可能な `blocks` 一覧を返す。何も書き込みません
    - 書き込み（`PUT`・`POST`）は、ループバックで待ち受けているときだけ使えます。ヘッダー `x-aegis-dev` が必要で、`Host` がループバックの名前でないリクエストと、`Origin` が開発サーバー自身でない書き込みは拒否します（ほかのサイトのページからの書き込みと、DNS リバインディングを防ぐため）。CORS は許可しません

### Theme Builder（エディター + ライブプレビュー）

```bash
task dev:theme -- themes/my-theme      # 1 つ目のターミナル: 開発サーバー（:8090）
task dev:theme-builder                 # 2 つ目のターミナル: Theme Builder（http://localhost:5174/、初回は npm --prefix theme-builder ci）
```

左にファイル、中央にエディター（Jinja・HTML・CSS・JSON の色分け）、右にプレビューが並びます。

![Theme Builder: 左にファイル、中央にエディター、右にライブプレビュー](images/theme-builder.png)

- **未保存のままプレビュー**: 打ち込むと、約 0.25 秒後に保存前の内容で描画し直します（テンプレートとサンプルは `POST /__dev/api/render`、CSS はプレビューに追記）。保存（`Ctrl+S`、または「すべて保存」）するまで、ファイルは書き換わりません。
- **エラー**: 描画に失敗すると、エディターのその行に波線と印が付き、「問題」の一覧に出ます（クリックでその行へ移動）。プレビューは、直前に描画できた表示を薄くして残します。
- **ページと幅**: プレビューするページ（サンプル）と、幅（幅に合わせる・1280・768・390・320px）を切り替えます。編集中のファイルに合うページに、自動で切り替わります。
- **確認**: 「すべてのサンプルを確認」は、保存済みのファイルで全サンプルを描画します。
- **ほかのエディターとの併用**: VS Code などで保存したファイルは、編集していなければ自動で読み込み直します。編集中のファイルが変わったときは、通知が出ます。
- **ファイルの作成・改名・削除**: 「新しいファイル」で `templates/`・`samples/`・`assets/` の下に作成でき、ファイル一覧のアイコンから改名（インライン編集）および削除（確認付き）ができます（`theme.json` は保護のため改名・削除不可）。ファイルの改行（LF / CRLF）は、そのファイルのものを保つので、開くだけでは差分になりません。
- **theme.json のフォーム編集**: `theme.json` を開くと、マニフェスト（ID・テーマ名・バージョン・説明文・作者情報・ライセンス・タグ・リポジトリ・対応 Aegis バージョンなど）を直感的に編集できるフォーム UI が表示されます。エディタ右上の切り替えボタン（「フォーム」「JSON」）で生 JSON のコードエディタと自由に切り替えられ、未保存バッファや `Ctrl+S` での保存とも完全に同期します。構文エラーがある場合は警告と生 JSON での修正導線が表示されます。
- **ブロック単位プレビュー**: プレビュー上部の「ブロック」ドロップダウンから、テンプレートや親テンプレートで定義されているブロック（`content`、`header` など）を選択して、そのブロック単体の HTML をテーマのスタイルが当たった状態で独立プレビューできます（「（ページ全体）」を選べば通常のページ表示に戻ります）。
- **プレビュー要素から該当行へのジャンプ**: プレビューツールバーの「ジャンプ」ボタンを有効にするか、または `Alt` キー（Mac は `Option`）を押しながらプレビュー内の任意の要素をクリックすると、テンプレート内の該当行にエディタのカーソルが瞬時に移動してフォーカスされます。ホバー時には点線枠とハイライトが表示されます。
- **ZIP パッケージ書き出しと署名**: ヘッダーの「パッケージ書き出し」ボタンからモーダルを開き、パッケージ適合性検証（マニフェスト、必須テンプレート、署名）、Ed25519 鍵ペアのワンクリック自動生成・パッケージ署名（`signature.json` の作成）、および配布用 ZIP アーカイブのエクスポート（ダウンロード）を実行できます。
- プレビューは `sandbox` つきの `iframe`（`allow-same-origin` なし）で表示し、リンクを押してもページから出ません。画面の文言は日本語のみです。

![theme.json のフォーム編集](images/theme-builder-manifest.png)

![ZIP パッケージの書き出しと署名](images/theme-builder-export.png)

### 確認するページと幅

| ページ                          | URL の例（サンプルショップ）                  |
| ------------------------------- | --------------------------------------------- |
| トップ・記事一覧                | `/`、`/articles`                              |
| 記事（見出し・リスト入り）      | `/articles/how-to-brew-pour-over`             |
| 固定ページ                      | `/about`                                      |
| 商品一覧・商品                  | `/products`、`/products/ethiopia-yirgacheffe` |
| カート（空 / 商品を入れた状態） | `/cart`                                       |
| 404                             | `/no-such-page`                               |

幅 **320 / 360 / 390px**（スマートフォン）と **1280px**（PC）で確かめます。ブラウザの開発者ツールでもよいですし、Playwright などで次の値を比べると、横スクロールが出るかを機械的に調べられます。

```js
document.documentElement.scrollWidth > document.documentElement.clientWidth // true なら横にはみ出している
```

サイト名・タイトルは日本語と英語の両方で確かめてください。日本語は文字ごとに折り返すので、英語では問題ない配置でも崩れることがあります。
