# サンプルの LP「ひより予約」

[English](README.md) | **日本語**

架空の予約管理サービス「ひより予約」の、ランディングページ（LP）のサンプルです。LP 用に作ったテーマ `hiyori` と、LP の本文、お知らせ・運営会社などのページで、1 つのサイトになっています。サービス・会社・数値・お客さまの声はすべて架空のものです。

![サンプルの LP「ひより予約」のファーストビュー](../../docs/images/landing-page-hero.png)

![料金プラン（月払い・年払いの切り替え）](../../docs/images/landing-page-pricing.png)

LP の構成は、よくある並びにしています。

1. ファーストビュー
2. 導入店舗（流れるロゴ）
3. 実績の数字
4. お悩みと解決
5. 機能
6. 導入前・導入後の比較
7. 3 ステップ
8. お客さまの声
9. 料金プラン
10. よくある質問
11. 申し込みフォーム
12. お知らせ

## 仕組み

| 何を                            | どうやって                                                                                                                                                                                                                                    |
| ------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| トップページ（`/`）を LP にする | `[theme].front_page = "page:home"`（[テーマ作成ガイドの 3.1.1](../../docs/theme_authoring_guide.ja.md)）                                                                                                                                      |
| LP だけのレイアウト             | 固定ページの `layout` を `"landing"` にすると、テーマの `templates/landing.html` で表示する。ヘッダー・フッターはテーマ、幅の制限なしのセクションは本文                                                                                       |
| LP の本文                       | セクションごとの「カスタム HTML」ブロック（`core/html`。[本文のブロック](../../docs/blocks.ja.md)）。危険な要素や属性（script・`on*` など）は取り除かれる。中身は [`home.html`](home.html)                                                    |
| 見た目                          | テーマの [`assets/style.css`](themes/hiyori/assets/style.css)。公開ページの CSP では、本文に書いた style 要素や style 属性は止められるため、クラスだけで付ける（[docs/csp.ja.md の 6.1](../../docs/csp.ja.md)）                               |
| 動き                            | テーマの [`assets/site.js`](themes/hiyori/assets/site.js)（下の表）。テーマのファイルとして読み込むので、CSP の `script-src 'self'` で動く。本文の `data-*` 属性を目印にする                                                                  |
| 申し込みフォーム                | お問い合わせフォーム（`[contact]` と本文の `core/contact-form` ブロック。[docs/contact.ja.md](../../docs/contact.ja.md)）。見た目はテーマの CSS で合わせる。届いたものは管理画面の「問い合わせ」で読む                                        |
| お知らせ                        | LP の下に最新の 3 件を出す。宣言的クエリ [`queries/latest_news.yaml`](queries/latest_news.yaml) の結果を、テンプレートで `queries.latest_news` として読む（[docs/queries.ja.md](../../docs/queries.ja.md)）。一覧と記事のページもテーマで作る |
| ほかのページ                    | 運営会社・プライバシーポリシー・お問い合わせ・404 も、テーマのテンプレートで LP と同じデザインにする                                                                                                                                          |
| テーマの文言                    | [`locales/ja.json`・`en.json`](themes/hiyori/locales)（`{{ t("theme.hiyori.…") }}`）。`[theme].locale = "en"` にすると、テーマの部分は英語になる                                                                                              |

`site.js` が付ける動きは次のとおりです。JavaScript が動かなくても、内容はすべて読めます（数字は最終の値、料金は月払い、要素は最初から表示）。

| 動き                                                             | 本文の目印・テーマの部品                                   |
| ---------------------------------------------------------------- | ---------------------------------------------------------- |
| ファーストビューの上ではヘッダーを透明にし、スクロールで白くする | `[data-site-header]`                                       |
| スマホのメニュー（開閉は CSS だけ。リンクを押すと閉じる）        | チェックボックス `#site-nav-toggle`                        |
| 表示中のセクションのメニューに印を付ける                         | ヘッダーの `/#features` などのリンクと、セクションの `id`  |
| スクロールで要素がふわっと現れる                                 | `data-reveal`                                              |
| 数字のカウントアップ                                             | `data-count-to="68"`                                       |
| 料金の月払い・年払いの切り替え                                   | `data-billing`・`data-price-monthly` / `data-price-yearly` |
| スマホで画面の下に申し込みボタンを固定（申し込み欄では隠す）     | `[data-sticky-cta]`（`landing.html`）                      |
| ページの先頭へ戻るボタン                                         | `[data-to-top]`                                            |

動きを減らす設定（`prefers-reduced-motion`）のブラウザでは、アニメーションを止めます。

| 内容                                                                         | 場所                                                   |
| ---------------------------------------------------------------------------- | ------------------------------------------------------ |
| 設定（テーマ・トップページ・申し込みフォーム・通知）                         | [`aegis.toml`](aegis.toml)                             |
| テーマ `hiyori`（テンプレート・CSS・スクリプト・文言・プレビュー画像）       | [`themes/hiyori/`](themes/hiyori)                      |
| LP の本文（ブロックの区切りとフォームの位置をコメントで示す）                | [`home.html`](home.html)                               |
| お知らせのクエリ                                                             | [`queries/latest_news.yaml`](queries/latest_news.yaml) |
| 投入スクリプト（LP・固定ページ 2・お知らせ 3）                               | [`seed.mjs`](seed.mjs)                                 |
| データベース・アップロードしたファイル・ストアから入れたもの（Git の管理外） | `site.db`・`uploads/`・`data/`（起動すると作られる）   |

テーマは `[paths].bundled_themes_dir`（読み取り専用の同梱のテーマ）で読んでいます。管理画面のストアやアップロードで入れたテーマは `data/themes/` に入り、このテーマのファイルは書き換わりません。

## 起動する

リポジトリのルートで実行します。Rust・Node.js 18 以上と [go-task](https://taskfile.dev) が必要です。

```bash
# Admin Studio をビルド（初回のみ）
task build:admin

# 管理者 owner（パスワード sample-password）を作ってサーバーを起動
task demo:lp

# 別のターミナルで LP・固定ページ・お知らせを投入
task demo:lp:seed
```

<http://127.0.0.1:8080/> が LP、<http://127.0.0.1:8080/admin/> が管理画面（`owner` / `sample-password`）です。テーマやプラグインをストアから入れる必要はありません。

go-task を使わない場合:

```bash
AEGIS_USER_PASSWORD=sample-password cargo run -p aegis-server -- -c examples/landing-page/aegis.toml user add owner --role admin
cargo run -p aegis-server -- -c examples/landing-page/aegis.toml run
node examples/landing-page/seed.mjs      # 別のターミナルで
```

`seed.mjs` は作成済みの slug を飛ばすので、何度実行しても構いません。`home.html` を書き換えたあとは `task demo:lp:seed -- --force`（または `node examples/landing-page/seed.mjs --force`）で、トップページをファイルの内容に置き換えて公開し直します。別のサーバーやユーザーに投入するときは `--url` / `--user` / `--password`（または環境変数 `AEGIS_SEED_PASSWORD`）を指定します。

最初からやり直すときは、サーバーを止めて `examples/landing-page/` の `site.db*`・`uploads/`・`data/` を削除します。

## テーマを直しながら見る

テーマのテンプレートと CSS は、テーマの開発サーバーで、データベースなしに見ながら直せます（[テーマ作成ガイドの 7](../../docs/theme_authoring_guide.ja.md)）。保存するとブラウザが読み直し、CSP で止められたものは画面に出ます。

```bash
cargo run -p aegis-server -- theme dev examples/landing-page/themes/hiyori -l ja
```

サンプルのサーバー（`task demo:lp`）で実際の内容と合わせて見るときは、`aegis.toml` の `[theme]` に `reload_templates = true` を足すと、テンプレートを読み直すのにサーバーの再起動が要らなくなります（CSS とスクリプトは、ブラウザを読み直すだけで変わります）。

## 試せること

| 機能           | 試し方                                                                                                                                                                           |
| -------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| LP             | `/`。スクロールすると、ヘッダー・数字・カードが動く。料金の「年払い」を押すと、金額が変わる。幅を 390px ほどに狭めると、メニューがドロワーになり、画面の下に申し込みボタンが出る |
| 申し込み       | ページ下のフォームから送る。送れると、テーマの `contact.html` の完了の画面になる。サーバーのログに `contact.received` の通知が出る                                               |
| 申し込みの確認 | 管理画面の **問い合わせ** で、届いた申し込みを読む・既読や対応済みにする                                                                                                         |
| LP の編集      | 管理画面の **エディタ** で固定ページ `ひより予約` を開く。本文はセクションごとのカスタム HTML ブロック。保存して公開すると `/` に反映される                                      |
| お知らせ       | 管理画面で記事を公開すると、LP の「お知らせ」と `/articles` に出る                                                                                                               |
| ほかのページ   | `/company`・`/privacy`・`/contact`・存在しない URL（404）。どれも LP と同じヘッダー・フッター                                                                                    |
| CSP            | ブラウザの開発者ツールで、`Content-Security-Policy` に `'unsafe-inline'` がなく、コンソールに違反が出ていないことを確かめられる                                                  |

## 自分の LP にするには

- 文言と構成は `home.html` を書き換えて `--force` で投入するか、管理画面で直接編集します。セクションを足すときは `<!-- block -->` で区切ると、1 つのカスタム HTML ブロックになります。
- 色はテーマの `style.css` の先頭の変数（`--accent` など）を変えます。
- ヘッダーのメニュー（`#features` などへのリンク）はテーマの `templates/header.html` にあります。本文のセクションの `id` と合わせてください。
- 画像を使うときは、管理画面からアップロードして、その URL を `img` 要素の `src` に書きます（このサンプルの絵は、外部のファイルを使わないようにインライン SVG にしています）。
- 申し込みの項目は `[[contact.forms.fields]]` で変えます。担当者にメールで知らせるには、`[notifications]` の `channels = ["email"]` と SMTP サーバーを設定します（[docs/notifications.ja.md](../../docs/notifications.ja.md)）。
- テーマを別のサイトで使うときは、`themes/hiyori/` をそのサイトのテーマの置き場所にコピーするか、zip にして管理画面からアップロードします。
