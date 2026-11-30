# サンプルの LP「ひより予約」

[English](README.md) | **日本語**

架空の予約管理サービス「ひより予約」の、1 ページで完結するランディングページ（LP）のサンプルです。サービス・会社・数値・お客さまの声はすべて架空のものです。

![サンプルの LP「ひより予約」のファーストビュー](../../docs/images/landing-page-hero.png)

ヘッダー、ファーストビュー、実績の数字、お悩み、機能、導入の 3 ステップ、お客さまの声、料金プラン、よくある質問、申し込みフォーム、フッターという、よくある LP の構成です。テーマを作らず、AegisCMS に組み込みの機能だけで組んでいます。

| 仕組み                                     | 使っている機能                                                                                                                                                                                                               |
| ------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| トップページ（`/`）を LP にする            | `[theme].front_page = "page:home"`（[テーマ作成ガイドの 3.1.1](../../docs/theme_authoring_guide.ja.md)）                                                                                                                     |
| テーマのヘッダー・フッター・幅の制限を外す | 固定ページのレイアウト「ブランクLP」（`layout = "blank"`。組み込みの `blank.html`）                                                                                                                                          |
| LP の本文（HTML）                          | 「カスタム HTML」ブロック（`core/html`。[本文のブロック](../../docs/blocks.ja.md)）。危険な要素や属性（script・`on*` など）は取り除かれる                                                                                    |
| LP の見た目（CSS）                         | `aegis.toml` の `[theme].custom_css`。公開ページの CSP では、本文に書いた style 要素や style 属性は止められるため（[docs/csp.ja.md の 6.1](../../docs/csp.ja.md)）。サイトの全ページに入るので、`lp-` のクラスにだけ効かせる |
| 申し込みフォーム                           | お問い合わせフォーム（`[contact]` と、本文の `core/contact-form` ブロック。[docs/contact.ja.md](../../docs/contact.ja.md)）。届いたものは管理画面の「問い合わせ」で読む                                                      |
| よくある質問の開閉                         | HTML の details 要素（JavaScript なし）                                                                                                                                                                                      |
| 運営会社・プライバシーポリシー             | ふつうの固定ページ（同梱の `default` テーマで表示）                                                                                                                                                                          |

| 内容                                                          | 場所                                        |
| ------------------------------------------------------------- | ------------------------------------------- |
| 設定（トップページ・LP の CSS・申し込みフォーム・通知）       | [`aegis.toml`](aegis.toml)                  |
| LP の本文（ブロックの区切りとフォームの位置をコメントで示す） | [`home.html`](home.html)                    |
| 投入スクリプト（LP と固定ページ 2）                           | [`seed.mjs`](seed.mjs)                      |
| データベースとアップロードしたファイル（Git の管理外）        | `site.db`・`uploads/`（起動すると作られる） |

## 起動する

リポジトリのルートで実行します。Rust・Node.js 18 以上と [go-task](https://taskfile.dev) が必要です。

```bash
# Admin Studio をビルド（初回のみ）
task build:admin

# 管理者 owner（パスワード sample-password）を作ってサーバーを起動
task demo:lp

# 別のターミナルで LP と固定ページを投入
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

`custom_css` を変えたときは、サーバーを起動し直します（設定ファイルは起動時に読みます）。

最初からやり直すときは、サーバーを止めて `examples/landing-page/` の `site.db*`・`uploads/`・`plugins/`・`themes/` を削除します。

## 試せること

| 機能           | 試し方                                                                                                                                                                                |
| -------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| LP の表示      | `/`。ヘッダーのリンク（機能・料金・よくある質問）はページ内へ移動する。幅を 390px ほどに狭めると、1 列の並びに変わる                                                                  |
| 申し込み       | ページ下のフォームから送る。入力の誤りはフォームの画面（`/contact`）に戻って表示され、送れると完了の文言（`success_message`）が出る。サーバーのログに `contact.received` の通知が出る |
| 申し込みの確認 | 管理画面の **問い合わせ** で、届いた申し込みを読む・既読や対応済みにする                                                                                                              |
| LP の編集      | 管理画面の **エディタ** で固定ページ `ひより予約` を開く。レイアウトは「ブランクLP」で、本文はセクションごとのカスタム HTML ブロック。保存して公開すると `/` に反映される             |
| ほかのページ   | フッターの「運営会社」「プライバシーポリシー」（`/company`・`/privacy`）は、テーマの固定ページとして表示される                                                                        |
| CSP            | ブラウザの開発者ツールで、`Content-Security-Policy` の `style-src` に `custom_css` のハッシュが入り、`'unsafe-inline'` がないことを確かめられる                                       |

## 自分の LP にするには

- 文言と構成は `home.html` を書き換えて `--force` で投入するか、管理画面で直接編集します。セクションを足すときは `<!-- block -->` で区切ると、1 つのカスタム HTML ブロックになります。
- 色は `custom_css` の先頭の変数（`--lp-accent` など）を変えます。
- 画像を使うときは、管理画面からアップロードして、その URL を `img` 要素の `src` に書きます（このサンプルの絵は、外部のファイルを使わないようにインライン SVG にしています）。
- 申し込みの項目は `[[contact.forms.fields]]` で変えます。担当者にメールで知らせるには、`[notifications]` の `channels = ["email"]` と SMTP サーバーを設定します（[docs/notifications.ja.md](../../docs/notifications.ja.md)）。
