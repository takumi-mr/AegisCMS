# AegisCMS ドキュメントポータル (Documentation Index)

[English](README.md) | **日本語**

AegisCMS の設計、設定、機能仕様、拡張開発（テーマ・プラグイン）、運用に関する公式ドキュメント集です。  
知りたい内容や担当ロール（サイト運用者、テーマ制作者、プラグイン開発者、コア開発者）に応じて最適なドキュメントを参照してください。

---

## 🗺️ ドキュメントマップ

### 0. 🚀 導入・運用（利用者向け）

| ドキュメント                                                                 | 概要                                                                                                       | 対象           |
| ---------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------- | -------------- |
| [導入 (`install.md`)](install.ja.md)                                         | Docker・Linux バイナリ・Windows バイナリでの起動と、最初の管理者の作成                                     | 運用者         |
| [インターネットへの公開 (`publish.md`)](publish.ja.md)                       | Caddy 構成または自前のリバースプロキシでの HTTPS 化                                                        | 運用者         |
| [複数台で動かす (`scaling.md`)](scaling.ja.md)                               | 1 つのサイトを複数のインスタンスで動かすときの条件、変更の反映、更新手順                                   | 運用者         |
| [バックアップと復元 (`backup-restore.md`)](backup-restore.ja.md)             | バックアップの取得・検証・復元                                                                             | 運用者         |
| [WordPress からの移行 (`wordpress-migration.md`)](wordpress-migration.ja.md) | WordPress の書き出しの取り込みとテーマの移行。投稿・メディア・コメント・リダイレクト・テンプレートの対応表 | 運用者         |
| [更新 (`upgrade.md`)](upgrade.ja.md)                                         | Docker・バイナリの更新手順と、元に戻す方法                                                                 | 運用者         |
| [Admin Studio をはじめる (`admin-studio.md`)](admin-studio.ja.md)            | 最初のログイン、画面の見方、ロール、二段階認証                                                             | 運用者・編集者 |
| [コンテンツを書いて公開する (`admin-editing.md`)](admin-editing.ja.md)       | エディタ、プレビュー、状態、予約公開、レビュー、版履歴                                                     | 編集者・執筆者 |
| [サイトの設定 (`admin-settings.md`)](admin-settings.ja.md)                   | 「設定」の各項目をやさしく説明                                                                             | 運用者         |
| [トラブル対応 (`troubleshooting.md`)](troubleshooting.ja.md)                 | ログイン・起動・アップロード・復元で困ったとき                                                             | 運用者         |

### 1. 🏗️ コアアーキテクチャ & 設計

| ドキュメント                                                         | 概要                                                                                                                      | 対象               |
| -------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------- | ------------------ |
| [アーキテクチャ設計書 (`architecture.md`)](architecture.ja.md)       | 全クレート構成、DB抽象化、公開パイプライン、キャッシュ/セッション、Wasmランタイム、バックアップなどシステム全体の詳細設計 | コア開発者・運用者 |
| [設定ファイルリファレンス (`configuration.md`)](configuration.ja.md) | `config/default.toml` の全項目リファレンス、環境変数オーバーライド、Admin Studio からの動的システム設定（`system.*`）     | 運用者・コア開発者 |
| [開発ガイド (`development.md`)](development.ja.md)                   | `task` コマンド、ビルド手順、CI、ローカルDB検証、E2Eテスト、Storybook、CLIリファレンス、開発Tips                          | コア開発者         |
| [REST API 仕様書 (`openapi.json`)](openapi.json)                     | OpenAPI 3.0 準拠の REST API 仕様定義ファイル                                                                              | API連携者・開発者  |

### 2. 🔐 セキュリティ・認証・監査

| ドキュメント                                                                       | 概要                                                                                                                         | 対象               |
| ---------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------- | ------------------ |
| [認証 & ユーザー管理 (`authentication.md`)](authentication.ja.md)                  | ローカル認証（Argon2id）、セッション管理、OpenID Connect、SAML 2.0、アカウント登録・招待フロー、API トークン（LLM・CI 向け） | 運用者・コア開発者 |
| [監査ログリファレンス (`audit.md`)](audit.ja.md)                                   | 操作監査ログの出力先（DB/ログ/Prometheus）、イベント種別一覧、保持期間、Admin Studio での閲覧                                | 運用者・監査者     |
| [ペネトレーションテスト手順 (`penetration-testing.md`)](penetration-testing.ja.md) | Docker Compose を用いた安全なローカル検証環境の構築と脆弱性スキャン手順                                                      | セキュリティ担当   |
| [WordPress との比較ベンチマーク (`benchmark.md`)](benchmark.ja.md)                 | Docker で AegisCMS と WordPress を同じ条件で動かした比較結果（キャッシュあり・なし）と再現手順                               | 運用担当・評価者   |

### 3. 🎨 テーマ開発 & フロントエンド

| ドキュメント                                                                                                    | 概要                                                                                                   | 対象                     |
| --------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------ | ------------------------ |
| [テーマ作成ガイド (`theme_authoring_guide.md`)](theme_authoring_guide.ja.md)                                    | テーマのディレクトリ構成、`theme.json`、テンプレート変数、CSS設計、`theme dev`・Theme Builder の使い方 | テーマ制作者             |
| [コンテンツ公開 & テーマエンジン開発ガイド (`theme_and_publishing_guide.md`)](theme_and_publishing_guide.ja.md) | MiniJinja 3層フォールバック機構、予約公開/非公開、Atom フィード、公開ルーティング設計                  | テーマ制作者・開発者     |
| [本文ブロック & Markdown リファレンス (`blocks.md`)](blocks.ja.md)                                              | 見出し、段落、表、TOC、コールアウト、カスタム HTML（sanitized / sandbox）、プラグインブロック仕様      | コンテンツ作成者・制作者 |

### 4. 🔌 WebAssembly プラグイン拡張

| ドキュメント                                                                                | 概要                                                                                                                                                                 | 対象                 |
| ------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------- |
| [Wasm プラグイン開発公式ガイド (`plugin_sdk_guide.md`)](plugin_sdk_guide.ja.md)             | Rust / AssemblyScript / TinyGo SDK によるプラグイン開発、ビルド、テスト、配布・署名手順                                                                              | プラグイン開発者     |
| [最初のブロックプラグインを作る (`plugin_block_tutorial.md`)](plugin_block_tutorial.ja.md)  | テンプレートから本文に置けるカスタムブロックのプラグインを作り、実サーバーの記事に表示するまでの手順（15 分）                                                        | プラグイン開発者     |
| [プラグイン開発サーバー & Plugin Builder (`plugin_dev_server.md`)](plugin_dev_server.ja.md) | 軽量開発サーバー（`aegis-server plugin dev`）とリアルタイム検証 UI（Plugin Builder）によるプラグイン開発・デバッグ                                                   | プラグイン開発者     |
| [バージョニングとリリース (`versioning.md`)](versioning.ja.md)                              | コア・SDK・プラグインのバージョン方針、プラグインの互換性（`min_aegis_version` / `abi_version`）、release-please によるリリース手順                                  | 開発者・リリース担当 |
| [パッケージストア (`store.md`)](store.ja.md)                                                | 署名したカタログと GitHub Releases の ZIP で公式のプラグイン・テーマを配る仕組み、公式パッケージの置き場所、更新のお知らせ。第三者のパッケージを受け入れる将来の設計 | 開発者・リリース担当 |
| [プラグインフック & ホスト API リファレンス (`plugin_hooks.md`)](plugin_hooks.ja.md)        | 利用可能な全フック仕様、データ構造、マニフェスト定義、ホスト API、動的実行順制御                                                                                     | プラグイン開発者     |
| [共通 ABI 仕様書 (`plugin_abi_specification.md`)](plugin_abi_specification.ja.md)           | Wasm モジュールとホスト間の低レベル ABI シグネチャ、メモリレイアウト、データ交換規約                                                                                 | SDK開発者            |

### 5. 🧩 組み込み機能・サービス

| ドキュメント                                                     | 概要                                                                                                                                                                                              | 対象                         |
| ---------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------- |
| [メディア & ストレージ管理 (`media.md`)](media.ja.md)            | アップロード処理、画像最適化、ファイルサイズ制限、ストレージ操作 API                                                                                                                              | 運用者・開発者               |
| [サイト内検索 (`search.md`)](search.ja.md)                       | tantivy を用いた全文検索、インデックス構築・自動更新、検索 API / 画面表示                                                                                                                         | 運用者・開発者               |
| [会員アカウント (`members.md`)](members.ja.md)                   | 訪問者のアカウント（管理アカウントとは別）。ショップ（注文履歴・レビュー）と掲示板で共通。API、購入者向けの画面、パスワードの再設定とメールの確認、退会、管理画面、設定、顧客アカウントからの移行 | 運用者・テーマ制作者・開発者 |
| [記事・コンテンツ投稿 API (`content-api.md`)](content-api.ja.md) | 外部ツール・CI/CD・スクリプトから記事を自動投稿・下書き保存・更新・管理する REST API ガイド                                                                                                       | 開発者・運用者               |
| [AI エージェントから使う (`mcp.md`)](mcp.ja.md)                  | 組み込みの MCP サーバー。Claude Code・Cursor などのアシスタントがサイトを読み、下書きを保存できる（API トークンで認証）                                                                           | 開発者・運用者               |
| [ヘッドレス配信 API (`headless.md`)](headless.ja.md)             | 認証なしで公開済みコンテンツだけを JSON で返す読み取り API。使い方、スキーマ駆動の応答、クレート構成、安全性、キャッシュ                                                                          | コア開発者                   |
| [アクセス解析 (`analytics.md`)](analytics.ja.md)                 | Cookie を使用しないプライバシー配慮型軽量アクセス解析、統計収集と Admin Studio 表示                                                                                                               | 運用者                       |
| [問い合わせフォーム (`contact.md`)](contact.ja.md)               | 設定ファイルによるフォーム動的生成、ボット対策、通知連携、Admin Studio 受信箱                                                                                                                     | 運用者・制作者               |
| [Cookie の同意バナー (`consent.md`)](consent.ja.md)              | 同意が要る広告・解析・埋め込みを、同意があるまで実行しないバナー、`data-aegis-consent` の書き方、JavaScript の API                                                                                | 運用者・制作者               |
| [CSP の方針 (`csp.md`)](csp.ja.md)                               | 公開サイトと Admin Studio の Content-Security-Policy の現状、公開ページを Strict CSP にする設計（ハッシュ方式、プラグインの構造化した注入、`[security].strict_csp`）                              | 開発者・運用者               |
| [お知らせバナー (`notices.md`)](notices.ja.md)                   | 期間を決めて全ページの上部に出す告知（メンテナンス・セール）、閉じるボタン、`notices.html` の書き方、API                                                                                          | 運用者・制作者               |
| [ニュースレター (`newsletter.md`)](newsletter.ja.md)             | メールアドレスの申し込み（ダブルオプトイン）、配信停止リンク、公開中の記事の一斉配信、Admin Studio での管理                                                                                       | 運用者・制作者               |
| [リダイレクト (`redirects.md`)](redirects.ja.md)                 | 旧 URL から新 URL への 301 / 302 転送、slug 変更時の自動の規則、API、Admin Studio での管理                                                                                                        | 運用者・制作者               |
| [多言語対応の設計 (`i18n.md`)](i18n.ja.md)                       | コンテンツの多言語対応の設計（未実装）: データモデル、公開 URL、ショップ、翻訳プラグイン、実装の順序                                                                                              | コア開発者・運用者           |
| [タグ (`tags.md`)](tags.ja.md)                                   | どのコンテンツにも付けられる管理されたタグ、API、Admin Studio での管理と付与、バックアップ                                                                                                        | 運用者・制作者・開発者       |
| [コメント管理 (`comments.md`)](comments.ja.md)                   | 記事・商品へのコメント受付、モデレーション（承認制・NGワード・IP制限）、通知                                                                                                                      | 運用者・制作者               |
| [掲示板システム (`forum.md`)](forum.ja.md)                       | スレッド式掲示板、独立 DB 構成、キーセットページネーション、通報・モデレーション                                                                                                                  | 運用者・制作者               |
| [EC・コマース機能 (`commerce.md`)](commerce.ja.md)               | 商品・バリエーション、カート、在庫引き当て、注文ステータス遷移、決済連携                                                                                                                          | 運用者・開発者               |
| [宣言的クエリ (`queries.md`)](queries.ja.md)                     | YAML で宣言する集計・条件つき一覧（件数・合計・上位 N 件）。ホストが実行して結果だけをテーマ・プラグインに渡す。`[queries]` の設定、副表（公開側の列）、タイムゾーン                              | 制作者・開発者               |
| [通知サービス (`notifications.md`)](notifications.ja.md)         | メール（SMTP）および Webhook によるイベント通知、多言語テンプレート、キュー配信                                                                                                                   | 運用者・開発者               |

---

## 🎯 ロール別おすすめ読書順

### 👩‍💼 サイト運用者 / 管理者

0. [導入](install.ja.md) → [公開](publish.ja.md) → [バックアップと復元](backup-restore.ja.md) → [更新](upgrade.ja.md)（困ったら[トラブル対応](troubleshooting.ja.md)）
1. [設定ファイルリファレンス (`configuration.md`)](configuration.ja.md) - 基本設定および管理画面からの動的設定（`system.*`）
2. [認証 & ユーザー管理 (`authentication.md`)](authentication.ja.md) - ユーザー登録、ロール権限、SSO 連携
3. [監査ログ (`audit.md`)](audit.ja.md) / [アクセス解析 (`analytics.md`)](analytics.ja.md) - 運用監視とアクセス統計
4. [記事・コンテンツ投稿 API (`content-api.md`)](content-api.ja.md) - 外部ツールやスクリプトからの自動投稿・更新フロー

### 🎨 Webデザイナー / テーマ制作者

1. [テーマ作成ガイド (`theme_authoring_guide.md`)](theme_authoring_guide.ja.md) - テーマ構成と `theme dev` / Theme Builder による高速開発
2. [本文ブロック & Markdown リファレンス (`blocks.md`)](blocks.ja.md) - 記事本文に挿入される要素と CSS スタイリング
3. [コンテンツ公開 & テーマエンジン開発ガイド (`theme_and_publishing_guide.md`)](theme_and_publishing_guide.ja.md) - 公開URLルーティングと MiniJinja 詳細仕様

### 🧩 プラグイン拡張開発者

1. [Wasm プラグイン開発公式ガイド (`plugin_sdk_guide.md`)](plugin_sdk_guide.ja.md) - テンプレートからの開発開始とデバッグ
2. [プラグイン開発サーバー & Plugin Builder (`plugin_dev_server.md`)](plugin_dev_server.ja.md) - ローカルでの即時検証とインタラクティブテスト
3. [プラグインフック & ホスト API リファレンス (`plugin_hooks.md`)](plugin_hooks.ja.md) - フックとホスト API の完全仕様
4. [共通 ABI 仕様書 (`plugin_abi_specification.md`)](plugin_abi_specification.ja.md) - 低レベルメモリ ABI（新言語 SDK 開発時など）

### 🛠️ AegisCMS コア開発者 / コントリビューター

1. [エージェント運用規約 (`AGENTS.md`)](../AGENTS.md) - ブランチ規約、コミット規約、PR 検証ルール
2. [開発ガイド (`development.md`)](development.ja.md) - `task` コマンド、テスト実行、ローカル検証環境
3. [アーキテクチャ設計書 (`architecture.md`)](architecture.ja.md) - システム全体のアーキテクチャと内部構造
4. [タスク管理 (`TODO.md`)](../TODO.md) - 現在のステータスと未着手タスク
