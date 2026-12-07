[← ドキュメント一覧に戻る](README.ja.md)

[English](architecture.ja.md) | **日本語**

# AegisCMS 内部設計 (Architecture)

AegisCMS の実装上の設計判断と、コードを変更するときに守るべき前提をまとめた設計書です。設計思想と全体構成は [README](../README.ja.md)、各機能の使い方・API・設定はリファレンス（下表）を参照してください。本書はそれらに書かれていない「なぜそうなっているか」「どこを変えればよいか」を扱います。

| 文書                                                                                                                                                  | 内容                                                                 |
| ----------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------- |
| [configuration.md](configuration.ja.md)                                                                                                               | 設定ファイル（`aegis.toml`）の全項目、リバースプロキシ・サブパス運用 |
| [authentication.md](authentication.ja.md)                                                                                                             | ユーザー・ロール・セッション・OIDC・アカウント登録                   |
| [audit.md](audit.ja.md)                                                                                                                               | 監査ログのイベント・API・出力先                                      |
| [media.md](media.ja.md)                                                                                                                               | アップロード・メディア一覧・削除 API                                 |
| [commerce.md](commerce.ja.md)                                                                                                                         | EC（商品・注文・在庫・決済）                                         |
| [notifications.md](notifications.ja.md)                                                                                                               | 通知（メール・監査イベントの通知・プラグインのチャネル）             |
| [comments.md](comments.ja.md)                                                                                                                         | コメント（投稿・承認・スパム対策・通知）                             |
| [search.md](search.ja.md) / [analytics.md](analytics.ja.md)                                                                                           | サイト内検索 / アクセス解析                                          |
| [contact.md](contact.ja.md)                                                                                                                           | 問い合わせフォーム（フォームの設定・受信箱・通知）                   |
| [theme_and_publishing_guide.md](theme_and_publishing_guide.ja.md) / [theme_authoring_guide.md](theme_authoring_guide.ja.md)                           | 公開ルーティング・テーマエンジン / テーマの作り方                    |
| [plugin_sdk_guide.md](plugin_sdk_guide.ja.md) / [plugin_hooks.md](plugin_hooks.ja.md) / [plugin_abi_specification.md](plugin_abi_specification.ja.md) | プラグイン開発 / フックとホスト API / 言語共通の ABI                 |
| [development.md](development.ja.md)                                                                                                                   | 開発環境・検証・CI・Docker                                           |
| [admin/README.md](../admin/README.ja.md)                                                                                                              | Admin Studio（構成・i18n・設計メモ）                                 |

---

## 1. クレート構成

依存の向きは `aegis-core` ← ドメインクレート ← `aegis-server` の一方向です（クレートの一覧と各モジュールは [README 2.3](../README.ja.md#23-クレート構成と各モジュールの責務-crates)）。

- **`aegis-core` は共有契約だけ**: 抽象トレイト（`StorageBackend` / `CacheBackend` / `AuthProvider` / `AuditSink` / `Notifier`）、監査イベントのモデル、プラグインに渡すコンテキスト型、`PluginManifest`、`AegisError`。Wasm プラグイン SDK も依存するため、実装や重い依存を足さないこと。
- **実装はドメインクレート**: `aegis-db`（アダプタ・注文）、`aegis-storage`、`aegis-cache`、`aegis-audit`（`AuditService`・出力先・メトリクス・`AuditOrigin`）、`aegis-auth`（ユーザー・セッション・レート制限・OIDC・登録。feature `oidc` / `mock-idp`）、`aegis-notify`、`aegis-commerce`、`aegis-comments`、`aegis-tags`、`aegis-forum`、`aegis-theme`、`aegis-runtime`、`aegis-backup`（バックアップ・リストア。feature `backup`）。HTTP には依存しない。
- **`aegis-server` は HTTP 層**: ハンドラ・認可・エクストラクタ・CLI・組み立て（`main.rs`）。
- **設定**: 各クレートが自分のセクションの型を持つ（`aegis_db::DatabaseConfig`、`SecurityConfig` は `aegis-ast`、`ThemeConfig` は `aegis-theme`、`PluginsConfig` / `RuntimeConfig` は `aegis-runtime` など）。`aegis.toml` 全体の `AegisConfig` は `aegis-server/src/config.rs`。
    - 全構造体が `#[serde(default)]` 付きで、省略した項目は `Default` 実装の値になる。**設定項目を足すときは必ず `Default` に既定値を入れる**。
    - `AegisConfig::load_or_default` はファイルが無いときだけ既定値にフォールバックし、パースエラーでは起動を止める（設定ミスに気付かず既定値で動き続けないため）。
- **axum のエクストラクタはサーバー側に置く**: 監査の `AuditContext` は `aegis_audit::AuditOrigin` の newtype（孤児ルールのため）で `Deref` する。ドメインサービスは依存を構造体で受け取る（例: `CommerceService` は `CommerceDeps`、`AppState::commerce_deps()`）。

---

## 2. コンテンツと DB

### 2.1 テーブルとデータ

- スキーマ `content_type: article` のテーブルは `content_article`。本文は Block AST の JSON を `blocks_json TEXT NOT NULL DEFAULT '[]'` に保存する。描画済み HTML は保存しない（`[security]` の変更を保存済みのコンテンツにも反映するため）。
- システムテーブルは `_aegis_` 接頭辞（`_aegis_users`、`_aegis_user_identities`、`_aegis_audit_logs`、`_aegis_orders`、`_aegis_comments`、`_aegis_settings` など）。
- `_aegis_settings` は Admin Studio から変更するサイト全体の設定（`name` → `value`。サイト名 `site.title`、favicon `site.favicon`、SEO & Bot 設定 `seo.*`（`robots_txt`, `meta_description`, `meta_keywords`, `canonical_base_url`, `og_image`, `noindex_all`, `twitter_card`）、HTTP 共通ヘッダー・防御ポリシー `headers.*`（`content_security_policy`, `x_frame_options`, `x_content_type_options`, `referrer_policy`, `permissions_policy`, `cross_origin_opener_policy`, `custom_headers`）、コメントの承認の設定 `comments.require_approval` / `comments.auto_approve_known`、システム運用設定 `system.*`（`maintenance_mode`, `maintenance_message`, `max_upload_mb`, `cache_enabled`, `cache_ttl_secs`, `registration_enabled`, `max_login_attempts`, `comments_enabled`, `forum_enabled`））。カラム名は MySQL の予約語 `key` を避けて `name` にした。上書きは SQLite / PostgreSQL が `ON CONFLICT`、MySQL が `ON DUPLICATE KEY UPDATE`。設定ファイルの値は既定値として残し、行を消すと設定ファイルの値に戻る（プラグイン設定のようにキャッシュへ置くと、メモリのキャッシュでは再起動と TTL で消えるため DB にした）。
- コンテンツの書き込み API（`POST /api/v1/contents/{type}`・`PUT .../{id}`）は、`title` / `slug` / `status` / `blocks` / `author_id` などの標準の項目をトップレベルに、スキーマのカスタムフィールドを `fields` に入れる（`{"title": "...", "fields": {"excerpt": "..."}}`）。応答もカスタムフィールドは `fields`、解決済みリレーションは `relations` で、書き込みと読み取りで同じ形になる。スキーマに無いフィールドは保存せず、トップレベルの未知のキー（以前の、カスタムフィールドをトップレベルに書く形を含む）は `400` にする（黙って捨てない）。生成される型・OpenAPI（`{Type}Fields`）もこの形。

### 2.2 `DatabaseAdapter`

Admin Studio の「設定 › システム」で変更した運用設定は、`_aegis_settings` に一括でコミットしてから、更新を受けたノードに反映する。Redis 構成のほかのノードにはイベントバスで通知し、DB から設定一式を読み直す。購読の再接続・取りこぼし時と、通知の送信自体が失敗した場合に備えた 5 秒周期の照合でも読み直す。DB を読めない間は最後に適用した設定を維持する。

- **SQLite は WAL モード**（`synchronous = NORMAL`）で開く。既定の rollback journal では書き込みが読み込みを止め、コミットごとに fsync するため、監査ログ（`database` 出力先はリクエスト中に同期で INSERT する）を書くリクエストが並ぶと詰まった（認証なしの 401 が並行 50 で約 490 req/s → WAL で約 3,900 req/s、p99 610ms → 44ms）。NORMAL は電源断で直前のコミットを失うことがあるが、DB が壊れることはない。
- SQLite / PostgreSQL / MySQL の違い（プレースホルダ `?1` / `$1` / `?`、カラム情報の取得 `PRAGMA table_info` / `information_schema.columns`、接続プール）は `aegis_db::DatabaseAdapter` の実装に閉じ込める。ハンドラはアダプタ経由でのみ DB を扱う。
- **libSQL (Turso) には対応しない**: SQL は SQLite 互換だが、sqlx に libSQL のドライバがなく、公式の `libsql` クレートは独自 API のため、アダプタを別 API で書き直すことになる。得られる価値も小さい。複数ノードで動かすなら PostgreSQL / MySQL で足りる。Turso が効くのはアプリがステートレスなサーバーレス / エッジ構成だが、AegisCMS は検索インデックス（Tantivy）・アップロードファイル・インメモリのキャッシュなど DB 以外のローカルのステートを持つため、DB だけ外に出しても構成は変わらない。単体運用は SQLite、スケールは PostgreSQL / MySQL という分担とする。
- **スキーマ進化**: 起動時の `run_migrations` は、スキーマごとに `CREATE TABLE IF NOT EXISTS` し、既存テーブルに無い YAML のフィールドだけを `ALTER TABLE ... ADD COLUMN` してからインデックスを作る（列の型は `CREATE TABLE` と同じ `SchemaMigration::column_type`）。これは YAML でフィールドを足せる機能のための仕組みで、システムテーブル（`_aegis_users`・`_aegis_orders`・掲示板・公開の記録など）には使わない。システムテーブルは sqlx の migrate で作り、変える: `crates/aegis-db/migrations/{sqlite,postgres,mysql}/NNNN_*.sql` をバイナリに埋め込み（`sqlx::migrate!`）、各アダプターの `init` が、まだ適用していない手順を番号順に流す（適用済みは `_sqlx_migrations`）。手順は前向きに足すだけで、メジャーでも整理しない。方針・手順の書き方は [versioning.md の 6](versioning.ja.md#6-テーブル定義の更新方針)。`0001_baseline` は v0.4 の定義で、すべて `IF NOT EXISTS`（v0.4 の DB は何も変えずに採用する）。`init` はそのあと、v0.4 で足した列（`REQUIRED_COLUMNS`）が全部あるかを `SELECT ... LIMIT 0` で確かめ、無ければ「v0.4 より前の版で作った DB」として、移行の手順（v0.3.x でバックアップを取り、新しい版に復元）を示して起動を止める（コンテンツのテーブルの `unpublish_at` も同じ）。MySQL は `CREATE INDEX IF NOT EXISTS` が無いため、重複エラー（1061）だけを無視する。
- **カスタムフィールドの型**: `CustomFieldValue::from_json` がスキーマの型に合わせて変換する（jsonb → JSON、integer → i64、boolean → bool、その他は文字列）。変換できない値は `AegisError::Validation`（400）。SQLite は文字列で保存し、`null` は NULL で保存する（以前は空文字になり、数値の計算で 0 扱いになっていた）。読み出しは各アダプタの `custom_fields_from_row` で型ごとにデコードし、NULL は `fields` に含めない。**真偽値は、保存の形（SQLite は `1` / `0`）に依らず、どの DB でも `true` / `false` で返す**（スキーマ・TypeScript・OpenAPI の `boolean` の約束。SQLite は `boolean_value` で直す）。**フィールド型を足すときは `SchemaMigration` の型対応・`CustomFieldValue`・各アダプタのデコードを揃えて変える**。
- **リレーション**: `type: relation` / `target: <schema>.<column>` のフィールドは、応答の `relations` に参照先（`id` / `content_type` / `title` / `slug`）を入れる。解決は `resolve_relations_for_records` がリレーション列ごとに `IN (...)` の 1 回でまとめて行う（単一レコードも同じ関数）。参照の値は `relation_ref`（空文字・文字列以外は参照なし）。
- **コンテンツ版履歴と公開版**: `_aegis_content_versions` に保存時の `ContentRecord` 全体を不変スナップショットとして追加する。revision はコンテンツ ID ごとに単調増加し、`GET /api/v1/contents/{type}/{slug}/versions` で一覧、`GET .../versions/{revision}` で 1 つの版の内容（管理画面のプレビュー・差分用。差分はブラウザ側で本文を Markdown にして行単位で比べる）、`POST .../versions/{revision}/restore` で復元する。コンテンツ本体と履歴スナップショットは SQLite / PostgreSQL / MySQL 各アダプタの同一トランザクションで保存し、どちらかが失敗すれば両方をロールバックする。復元時に戻すのはタイトル・slug・本文・カスタムフィールドで、status・公開日時・著者・作成日時は現在値を維持する。
- `_aegis_content_publications` は公開中スナップショットの revision を指し、編集可能なコンテンツ行とは分離する。公開中の記事を通常保存すると作業版と履歴だけが更新され、公開ページ・公開記事一覧・サイトマップは公開ポインターのスナップショットを読む。「公開版を更新」操作または初回公開でポインターを進める。作業版保存・履歴追加・公開操作は同一トランザクションで行う。起動時に既存の `published` レコードがポインター未作成なら初期公開スナップショットを作る。
- **公開版の一覧は記事数に依らない（公開の記録の列と索引）**: `list_published_contents_page` は、公開の記録（`_aegis_content_publications`）だけを読んで、状態・`category_id`・キーセット・`offset`・`limit` と総数（`COUNT(*)`）を SQL で行う（`build_published_list` / `build_published_count`、3 つの方言で共通）。並べ替えと絞り込みに使う値はスナップショットの JSON の中ではなく列に持つ: `category_id`（記事の `category_id` フィールド。無ければ空文字、`NULL` は「まだ入れていない」）と `sort_at`（公開日時、無ければ作成日時）。索引は `(content_type, status, created_at, content_id)` / `(content_type, status, category_id, created_at, content_id)` / `(content_type, status, sort_at, content_id)`。列は公開の記録を書く `apply_publication_change` が一緒に書き、索引は `init()` が作る。
    - **前後の記事**は `list_published_neighbors`（基準のキー・ID の前または後を近い順に `limit` 件、必要ならカテゴリ内）で隣だけを引く。公開期限が過ぎたのに状態が更新されていない行は読み捨てて次の隣を探す（`nearest_published`）。以前は先頭 500 件の中でしか探さず、公開記事が 500 件を超えると古い記事の前後が間違っていた。関連記事は、タグが一致した記事（一致数の多い順に `limit` の 3 倍まで ID で引く）、同じカテゴリの新しい記事、新しい記事を、それぞれ `limit` + 1 件までだけ読む。
    - **公開の記録の無い公開中の行は一覧に出ない**: 公開版は公開の記録が決める。以前の「作業テーブルも読んで結合する遅い経路」と起動時の移行は廃止した（開発段階のため、公開の記録ができる前のデータの互換は持たない）。`insert_content` / `update_content` で公開中の行を書くと、その内容で公開の記録も作る（`ensure_publication`。テストと、版の無いバックアップの復元の用。本番の書き込みは `*_with_versions`）。
    - **対応する条件**は `status`・`offset`/`limit`・キーセット・`tag_id`（結びつきのテーブルの副問い合わせ）・`filters` の `category_id` だけ（ほかは無視する）。タグの記事一覧・タグのフィードは `tag_id` で DB が絞る。関連記事の「共通のタグが多い記事」は `list_related_by_tags`（結びつきの自己結合 + 公開の記録との結合 + `GROUP BY` で上位だけ）で、人気のタグのリンクを全部は読まない。サイトマップ・サイト内検索・壊れたリンクの検査は性質上全件を読む。
- **一覧**: `list_contents_page`（`ContentListQuery`: status / search / filters / limit / offset / cursor_created_at / cursor_id、`ORDER BY created_at DESC, id DESC`）で取得し、総件数は同じ条件の `COUNT(*)`。キーセットページネーション（`cursor_created_at` と `cursor_id`）に対応し、インデックス `(created_at, id)` / `(status, created_at, id)` で 1 万件超の大規模データでも `OFFSET` によるスキップ走査を避けて高速にページングできる（応答の `next_cursor_created_at`, `next_cursor_id` で次ページをたどる）。全件が要る処理（メディアの使用中チェック）だけ `list_contents` を使う。
    - **検索と絞り込みは SQL（`build_content_list`、3 つの方言で共通）**: `search` は `LOWER(title) LIKE ? ESCAPE '!'`（タイトル・スラッグと `search_columns`）の OR。`search_columns` には、スキーマに文字列フィールドがあれば `excerpt` と `sku` を渡す（記事・商品の一覧が要約と SKU でも探せる）。検索語の `%` `_` `!` は `!` でエスケープし、文字として探す。`LOWER` と `ESCAPE` は 3 つの方言で同じ書き方にでき（`ILIKE` は PostgreSQL だけ）、日本語の語は大文字小文字がないのでそのまま一致する（ASCII 以外の大文字小文字は区別する）。前方一致ではなく部分一致なのでインデックスは効かない（記事の本文の全文検索は公開中のものだけの[サイト内検索](search.ja.md)で、管理画面の一覧は下書きも探すためタイトル・スラッグ・要約にとどめる）。`filters` は `(列名, 値)` で `列 = ?`、値が `None` なら `(列 IS NULL OR 列 = '')`。列名はスキーマのフィールド名で、安全な識別子（英数字と `_`）でなければ何にも一致しない条件にする。値はすべてバインドする（`?` の MySQL は位置で対応づけるため、列の数だけバインドを並べる）。
    - **管理画面の一覧は要約だけ取る**: `GET /api/v1/contents/{type}?view=summary` は、ブロックの描画（`render_content_html`）も、ブロックの返却も、コメントの設定の取得もしない。`excerpt`（`excerpt` フィールド、無ければ本文の最初の段落の先頭 140 文字）を付けて返す。`q`（検索）、`category`（`category_id` の値、`none` で未分類）、`status`、`limit`、`offset` で、探して 1 ページずつ取る。`view` の既定は従来どおり全体のデータ（既存の API の利用者に影響しない）。Admin Studio は記事・固定ページを 1 ページ 20 件、商品を 1 ページ 25 件の要約だけ取り、開くときに 1 件だけ全体を取る（`GET /api/v1/contents/{type}/{id}`）。
- **注文**: 注文の DB 操作は `OrderStorage` トレイト（`DatabaseAdapter` のスーパートレイト）。`#[async_trait]` はマクロが impl ブロック内に生成したメソッドを変換しないため、`impl_order_storage!` が `#[async_trait] impl OrderStorage for ...` ごと生成する。
    - **ダイアレクト共通の SQL 構築と実機検証**: プレースホルダ（SQLite: `?1`, PostgreSQL: `$1`, MySQL: `?`）や型キャスト、排他制御（注文作成と在庫減算のアトミックトランザクション、キャンセル時の restock 復帰）は SQLite だけでなく、Docker コンテナを用いた PostgreSQL 16 および MySQL 8.0 の実機環境で統合テスト（ストレージ層: `orders_integration`、E2E: `shop_tests`）を実施・パス済み。
    - **テスト環境設計**: 専用 Compose（`docker-compose.test-dbs.yml`）と `task test:dbs` によりヘルスチェック待機付きで一括実行可能。CI や通常の開発時（コンテナ非稼働時）は高速 TCP プローブ（150ms）により即座にスキップされ、`cargo test` を阻害しない。
- **データベース別パフォーマンス特性（実測ベンチマーク比較）**:
    - 同一リリースバイナリ（Release / LTO 有効）を用いて、SQLite（WAL）、PostgreSQL 16（Docker）、MySQL 8.0（Docker）の主要エンドポイント（並行 50）を比較（詳細は [docs/development.md](development.ja.md#63-データベース別パフォーマンス比較-task-benchdbs--scriptscompare-dbsmjs) 参照）。
    - **読み込み（公開トップページ）**: SQLite (WAL) が約 2,730 req/s（p50: 17.8ms）に対し、PostgreSQL / MySQL はコネクションプール（既定 10）と TCP ラウンドトリップにより約 490 req/s（p50: 95ms）。
    - **監査ログ DB 書き込み除外（純粋パフォーマンス）**: 監査ログの DB 同期 INSERT を除外した推奨構成（`sinks = ["log"]` 等）では、未認証 401 は 3 つのエンジンとも約 1,600〜1,960 req/s（p50 約 25ms）に揃い、MySQL の 401 応答は 230 → 1,965 req/s（約 8.5 倍）へ改善。純粋なコンテンツ一覧 API（DB クエリ + リレーション解決）でも外部 DB は約 820〜860 req/s、SQLite は約 1,560 req/s を発揮。
    - **同期 INSERT（未認証 401 による監査ログ記録）**: `database` シンクを有効にした場合、SQLite (WAL) は約 2,010 req/s、PostgreSQL は約 990 req/s を維持する一方、MySQL は InnoDB のトランザクション同期コミットとプール待ちにより約 230 req/s（p50: 178ms, p99: 675ms）まで低下。
    - **示唆**: SQLite 単体では WAL モードにより同期 INSERT でも十分なスループットが出ているが、外部 RDBMS（特に MySQL）ではリクエスト中の同期 INSERT が明確なボトルネックとなる。そのため、高スループットな外部 DB 運用では、監査ログを `database` ではなく `log` 出力先（標準出力 + 外部収集）に逃がすことで本来の性能が引き出される（[audit.md 1.1](audit.ja.md#11-出力先の選び方)）。

### 2.3 スキーマからのコード生成とシステム標準カラム

- **システム標準カラムの分離**: `id`, `content_type`, `title`, `slug`, `status`, `blocks`, `blocks_json`, `author_id`, `published_at`, `unpublish_at`, `created_at`, `updated_at` は全コンテンツ共通の基本属性であり、DB テーブル作成時および各種ハンドラで最初から提供される。そのため `schemas/*.yaml` にこれらを記述する必要はなく、カスタムフィールド（`excerpt`, `price`, `layout` 等）のみを記述する。
    - **`access` も組み込みのフィールド**: 閲覧に必要な会員レベル（`string`・`nullable`・最大 32 文字・公開）。`category_id` と同じく `with_builtin_fields` が全コンテンツ型に差し込む（YAML に書く必要はなく、書いても置き換わる）。意味は [members.md の 15](members.ja.md#15-閲覧の制限会員レベル)。
    - **`purchase_price` も組み込みのフィールド**: 記事・ページを単独で買うときの価格（`integer`・`nullable`・通貨の最小単位・公開）。同じく全コンテンツ型に差し込む。名前を `price` にしないのは、商品型（ショップ）の必須の `price` を組み込みの定義で上書きしないため。保存時に 0〜99,999,999 の整数か `null` だけを受け付ける（`invalid_purchase_price`）。意味は [members.md の 16](members.ja.md#16-購入記事の単独購入サブスク)。
    - **`category_id` は組み込みのフィールド**: カテゴリへのリレーション（`target: category.id`、`nullable`、索引つき）は、`SchemaLoader` が全コンテンツ型に自動で差し込む（`SchemaDefinition::with_builtin_fields`）。YAML に書く必要はなく、書いても組み込みの定義に置き換わる。API の形は従来どおり `fields.category_id`（標準カラムの一覧 `STANDARD_COLUMNS` には入れない。入れると `fields` から外れる）。公開版の一覧の絞り込み列（上記）がこの名前を前提にするため、型ごとに変えられない。既存の DB はカラムが無い型にだけ起動時に `ADD COLUMN` される。
- **コード生成 (`task codegen`)**: `schemas/*.yaml` から TypeScript 型（`admin/src/types/schemas.ts`）と OpenAPI 3.1（`docs/openapi.json`）を生成する。生成器はシステム標準カラムを自動的に付与し、YAML 側の `fields` に重複定義があっても自動でスキップする。稼働中は `GET /api/v1/openapi.json`（`viewer` 以上）でも最新仕様を配信する。

---

## 3. レンダリングと公開

### 3.1 HTML の生成経路 (`aegis-server/src/render.rs`)

- 保存（`transform_blocks` → `render_blocks_html`）、公開ページ・コンテンツ API（保存済みブロックを `render_blocks_html`）、エディタのプレビュー（`transform_blocks` → `render_blocks_html`）はすべてこのモジュールを通る。**描画の手順を変えるときはここだけを変える**。
- `render_blocks_html` は `HtmlRenderer`（AST → HTML）の出力を `StreamingHtmlRewriter`（`lol-html`。外部リンクの `rel`、`<img>` の `loading` / `decoding`。[`[security]`](configuration.ja.md#27-security--html-出力のセキュリティ--最適化)）に通す。
- テーマ適用済みのページ全体は `render::render_page`（リレーション解決 → `on-render-page` → テンプレート）。公開ページとプレビューの `page_html` が共用する。
- プレビューは編集のたびに `transform-content-ast` を呼ぶため、このフックは副作用なしが前提（[plugin_hooks.md](plugin_hooks.ja.md)）。
- **ブロックの種類と Markdown の対応**は [blocks.md](blocks.ja.md)。テキストのインライン書式（`aegis_ast::inline`）は描画時に変換し、保存するテキストは Markdown の記号のまま（Admin Studio の Markdown 編集と往復できるように）。HTML のタグは書けず、リンクの URL はスキームの許可リストで絞る。
- **プラグインのカスタムブロック**（`<プラグイン名>/<ブロック名>`）は `render::render_content` が `HtmlRenderer` の前に解決する。そのプラグインのブロックをまとめて 1 回の `render-blocks` で HTML にし、`core/html` の標準モードと同じサニタイズ（そのプラグインの `embed.frame_domains` の `<iframe>` だけは残す。`sanitize_html_fragment_with_frames`）を掛けてから、`HtmlRenderer::render_nodes_with` で文書の中に差し込む（目次などは文書全体を見たまま）。リンク・画像のリライターは他のブロックと同じく後から掛かる。保存せずに表示のたびに呼ぶのは、プラグインの更新や設定の変更をすぐ反映するため（Wasm の呼び出しはインスタンスのプールで軽くし、ページは CDN でキャッシュできる）。HTML を描画する場所（公開ページ・フィード・コンテンツ API・プレビュー）はすべて `render_content` を通す。`render_blocks_html` を直接使うのは、プラグインを呼ばない描画だけ。
- **目次（`core/toc`）は保存せず描画のたびに作る**。`HtmlRenderer::render_nodes` が文書全体の見出しから組み立てるので、見出しを直せば目次も追従する。リンク先の見出しの `id` は `HeadingIdTransformer` が保存時に付け、文書内で重ならないよう `-2` などを足す（既にある `id` は変えないので、公開済みのリンクは切れない）。
- 表・目次・注記の最低限の CSS は `aegis_theme::BLOCK_STYLES`（`:where()` で詳細度 0）を全ページの `extra_head` に入れる。テーマごとに対応しなくても崩れず、テーマの CSS がいつも優先される。
- **カスタム HTML ブロック（`core/html`）は `HtmlRenderer` がそのまま出力する**。後段のリライターはリンク・画像の属性を足すだけで、`<script>` やイベント属性は取り除かない（書けるのは `editor` 以上）。
- **固定ページのレイアウト**: スキーマ `page` の既存の `layout` フィールドを使い（マイグレーション不要）、公開ページ（`render_page_or_slug`）とプレビューで同じ規則でテンプレートを選ぶ: `blank` → 組み込みの `blank.html`、空・`default` → `page.html`、それ以外 → テーマの `<layout>.html`。

### 3.1a core ブロックの範囲（GitHub でできることが上限）

- **core に入れる Markdown 記法・ブロックは、GitHub（GFM と GitHub が対応する記法）で書けるものまで**。それを超える表現（タブ・吹き出し・タイムライン・独自のインライン記法など）は core に入れず、すべてプラグインのカスタムブロック（`official-blocks` など）で提供する。外部のサイトを `<iframe>` で埋め込むブロック（動画・地図・CodePen・Google カレンダーなど）は `official-embeds` に置き、`official-blocks` には置かない。`embed.frame_domains` はプラグイン単位で、有効な間はすべてのページの CSP の `frame-src` に入るため、外部に依存しないブロックだけを使うサイトの CSP を広げないようにする。
- **プラグインはインライン書式や許可タグに介入できない**。プラグインが触れるのはブロック単位（`transform-content-ast` で `BlockNode` を変える、`render-blocks` で自分のブロックの HTML を返す）だけで、`aegis_ast::inline` の記法や、テキストに書けるタグは変えられない。**この境界を広げるための改造はしない**（プラグインがインラインを書き換えられると、サニタイズの前提が崩れるため）。
- そのため、**インラインで足りない表現（`<kbd>`・`==ハイライト==` など）は対応しない**。テキストには HTML のタグを書けない設計（[blocks.md の 2](blocks.ja.md)）のまま、`<kbd>` のために許可タグを足すこともしない。必要ならブロックのプラグイン（例: キー表記のブロック）で作る。
- `core/image` の `title`（CommonMark の標準）は保存・往復してよいが、`<figcaption>` を出す画像のキャプションは GitHub の範囲外なのでプラグインのブロックとして作る。
- **会員向けの区切り（`core/paywall`）は新しい例外ではない**: Markdown では HTML のコメント `<!-- paywall -->` で、GitHub ではコメントとして何も表示されない（GitHub で書けるものの内側）。ブロックとして core に置くのは、読める人を決めるのがサーバーの制御（フィード・検索・一覧・ヘッドレス API にも及ぶ）で、プラグインのブロックは閲覧者を知らないため（[members.md の 15.3](members.ja.md#153-本文のここから先)）。
- **既存の例外**: 注記の `:::warning`・折りたたみの `:::details`・`[TOC]`・`[CONTACT]` は GitHub の記法ではないが、導入済みのため維持する（新しい例外は増やさない）。
- 新しい core の記法を足すときは、Markdown ↔ ブロックの往復テスト（`admin/src/utils/markdown.test.ts`）を一緒に追加する。

### 3.2 テーマエンジン (`aegis-theme`)

- テンプレートの探索は「`register_template` で登録したもの」→「`themes/{active}/templates/`」→「バイナリに埋め込んだ組み込みテンプレート」の順。
- `ThemeEngine` は内部状態を `RwLock` で持ち、`set_active_theme` で再起動せずにテーマを切り替える。コンパイル済みの MiniJinja 環境は再利用し、テーマの切り替え・テンプレートの登録で破棄する（`[theme].reload_templates = true` なら毎回読み直す）。
- フィルター（`date_short`、`truncate` など）は引数を `&str` ではなく `minijinja::Value` で受ける。`&str` だと `None` や未定義の値で `value is not a string` の実行時エラー（500）になる。
- テーマパッケージ（`theme.json`・`preview.*`・`templates/`・`assets/`）の検証は `ThemeEngine::validate_theme_package`。ZIP 導入（`POST /api/v1/themes/install`）は署名の方針を加えた `validate_theme_package_with_policy` で検証してから `themes/<id>/` に置く（[10.2](#102-インストールと有効化-wasmpluginloader) のパッケージの共通部分を使う）。
- アセット（`GET /theme/assets/{*path}`）はアクティブテーマの `assets/` からリクエスト時に解決し、`..` や絶対パスを拒否する。MIME は `aegis_core::guess_content_type`（拡張子から。`text/css` でないと CSS がブラウザに拒否される）。
- サイト全体の値（サイト名・説明・favicon・`custom_css`）は `render::site_page_context` でまとめて作り、公開ページ・一覧・404・ショップの各ページはそこから組み立てる。サイト名と favicon は `AppState::site()`（Admin Studio の値 → `[theme]`）で、起動時に `_aegis_settings` から読み、`PUT /api/v1/site` で書き換える（再起動不要）。favicon は新しいテンプレート変数ではなく `extra_head` に `<link rel="icon">` として入れる（既存のテーマがすべて出力しているため、テーマの改修が要らない。プラグインの ABI の `PageRenderContext` も変えずに済む）。

### 3.3 サブパス公開 (`[server].base_path`)

- ルーターはすべて `/` 起点のまま、`app::with_base_path` が外側でベースパスを取り除いてから渡す（ベースパスの無いリクエストもそのまま受け付ける。ヘルスチェックやパスを取り除くプロキシのため）。**ルートを足すときにベースパスを意識する必要はない**。
- 逆に、サーバーが**出力する** URL にはベースパスを付ける。Rust では `app::under_base_path`、テンプレートではグローバル変数 `{{ base_path }}`（`ThemeEngine::with_base_path`）。対象: テーマのリンク、ローカルストレージの公開 URL、`/admin` のリダイレクト、OIDC の `post_login_redirect`。
- 値は `ServerConfig::normalized_base_path` で正規化・検証（URL で安全な文字のみ）するので、テンプレートでは自動エスケープしない（`Value::from_safe_string`）。
- アップロード URL はベースパス込みで本文に保存されるため、運用中に `base_path` を変えると既存の画像が切れる。必要になったら「保存は相対・描画時に付与」へ変える。

### 3.4 予約公開・予約非公開化・スケジュール管理 (`aegis-server/src/scheduler.rs`, `handlers/content.rs`)

使い方は [theme_and_publishing_guide.md](theme_and_publishing_guide.ja.md#予約公開スケジュール公開)。

- **予約公開（`published_at`）**:
    - 予約日時は既存の `published_at` 列に UTC（`...Z`、秒精度）で保存する。スキーマ・マイグレーションの変更は無く、公開後もその日時が公開日になる。
    - 公開側（`/`、`/articles/{slug}`、`/{slug}`、`/products`、カート）は `status == "published"` だけを見るので、`scheduled` は何もしなくても隠れる。
    - 公開は `DatabaseAdapter::publish_scheduled_content` の `UPDATE ... WHERE id = ? AND status = 'scheduled' AND published_at = ?`。一覧を取った後に編集者が日時を変えた・下書きに戻した場合や、複数台のサーバーが同時に動いた場合でも、古い予約で公開したり監査ログ `content.publish` を二重に残したりしない。
    - 公開成功時、監査ログ `content.publish` を記録した後にプラグインフック `on-content-published`（`PublishedContent`）を呼び出す。外部 Webhook や SNS 自動投稿、静的サイト再ビルドとの連携を可能にし、プラグインのエラーは `plugin.error` に記録して公開自体はロールバックしない。
    - 保存時、`published` の `published_at` は「今の状態が `published` のときだけ」引き継ぐ（`scheduled` の未来の日時を引き継がないため）。
- **予約非公開化（`unpublish_at`）**:
    - `ContentRecord` および各スキーマテーブルに `unpublish_at` 列（UTC RFC 3339 文字列）を追加（既存テーブルは起動時マイグレーションで自動追加）。
    - バリデーション: `unpublish_at` は公開日時（予約公開の `published_at` または現在時刻）より未来である必要がある（`unpublish_at <= published_at` は 400 Bad Request）。下書き（`draft`）やアーカイブ（`archived`）へ変更された場合は自動でクリアされる。
    - リクエスト時防御: 公開側（`public.rs`, `storefront.rs`）では、DB上のスケジューラ実行を待たずに `unpublish_at <= now` のコンテンツを即座に 404 と判定する。
    - スケジューラ処理: 30 秒ごとに `DatabaseAdapter::unpublish_scheduled_content` で期限を迎えたコンテンツをアトミックに `status = 'archived'` へ更新し、監査ログ `content.unpublish` を記録する。
- **公開スケジュール一覧 API (`GET /api/v1/schedule`)**:
    - 全コンテンツタイプ（記事・商品等）を横断し、予約公開中（`scheduled`）、非公開予約あり、または公開中のコンテンツを日時順（`published_at` / `unpublish_at`）で集約して返す。
    - Admin Studio のカレンダービュー・アジェンダビューのデータソースとなる。
- 確認間隔は定数 `PUBLISH_INTERVAL`（30 秒）。設定にしたくなったら `[server]` などに足す。

### 3.4a コンテンツのレビュー (`aegis-server/src/review.rs`)

使い方は [theme_and_publishing_guide.md](theme_and_publishing_guide.ja.md#レビュー寄稿者の下書きを承認して公開する)。

- **最小の 1 段だけ**: 状態 `pending` とロール `contributor` を足し、「書く人」と「公開を決める人」を分けるだけにした。段階を自由に組めるワークフロー（多段の承認、種類ごとの流れ）は持たない。要るようになったら `on-before-save` などのフックで外に出す。
- **専用の API を足さない**: 依頼・承認・差し戻しは、通常の保存（`POST` / `PUT /api/v1/contents/...`）の状態の変わり目として `ReviewDecision::of(前の状態, 保存した記録, 操作した人)` で判定する（`→ pending` = 依頼、`pending → published / scheduled` = 承認、`pending → draft` = 著者なら取り下げ・他人なら差し戻し）。公開・CDN のパージ・リダイレクト・版の履歴は既存の保存の処理をそのまま通る。理由のメモ（`review_note`）は列を足さず、版の履歴の `change_note`・監査ログ `content.review`・通知に入れる。
- **`pending` は公開版を外す。ただし公開版があれば残す**: 公開版が無いコンテンツの `pending` は `draft` / `archived` と同じ `Unpublish`。公開側は公開版のポインター（`_aegis_content_publications`）の `status == "published"` だけを見るので、ほかの変更は要らない。公開版があるコンテンツ（`live_slug` が `Some`）の `pending` と、`pending` からの差し戻し・取り下げ（`draft`）は `Keep` で、公開版を残したまま作業中の行だけが `pending` になる（= 公開中のものの変更のレビュー。列を足さない）。作業中の行は公開日時・`unpublish_at` を保ち、承認（`pending → published`）の `PublishVersion` で新しい版へ切り替わる。`contributor` は `review::ensure_may_update` で、自分の `published` のものを `pending` としてだけ保存できる。
- **権限はハンドラーで確かめる**: `contributor` は `ContributorSession`（`RequireRole<CONTRIBUTOR>`）で作成・更新・削除・版の復元・タグの付け外し・アップロードの入口を通り、`review::ensure_may_set_status`（`draft` / `pending` だけ）と `review::ensure_may_change`（自分が著者で、今の状態が `draft` / `pending`）で絞る。ロールの値（`role_level`）はセッションや DB に保存しないので、`VIEWER` と `EDITOR` の間に足しても既存のセッションに影響しない（保存するのは名前）。
- **依頼の宛先はユーザーのロールで決める**: `content.submitted` は `[notifications.email].staff_recipients`（運営者）ではなく、`editor` 以上の有効なユーザーのメールアドレスへ送る（承認できる人に届けるため。ショップの運営者の宛先とは別）。承認・差し戻しは著者へ（著者が操作した本人なら送らない）。

### 3.5 SEO & Bot 制御 (`aegis-server/src/seo.rs`, `handlers/seo.rs`)

- **設計思想**:
    - テーマのベーステンプレート（`base.html`）は `{{ extra_head | safe }}` を `<head>` 内に出力する規約を採用しており、SEO メタタグ・OGP・Twitter Card・Canonical タグ・noindex 指示は `render::build_extra_head` により自動構築されて `extra_head` に挿入される。既存テーマを改修することなく、全公開ページ・個別商品・記事へ透過的に適用される。
    - 設定値は `_aegis_settings` に永続化され、`AppState.seo`（`Arc<RwLock<SeoOverrides>>`）を通じてサーバー再起動不要で即時反映される。設定変更時は監査ログ `seo.update` を記録する。
- **エンドポイント**:
    - `GET /robots.txt`:
        - 管理画面でカスタマイズされた `robots.txt` を配信する。未設定時は安全なデフォルト（`/admin/`, `/api/` を Disallow、Sitemap への参照を含む）を自動生成する。
        - リクエストの `Host` ヘッダーまたは設定済みの Canonical Base URL を参照し、`Sitemap: http(s)://.../sitemap.xml` を動的に注入する。
    - `GET /sitemap.xml`:
        - 公開中のコンテンツ（記事、固定ページ、商品など `status == "published"` かつ未期限切れ）を DB から動的集約し、Sitemap 0.9 準拠の XML を配信する。
        - 各 URL の `<lastmod>` にはコンテンツの更新日時（`updated_at`）を使用する。
    - `GET /api/v1/seo` / `PUT /api/v1/seo`:
        - 管理画面（Admin Studio）から SEO・Bot 設定の取得・更新を行う REST API。
        - バリデーション: `canonical_base_url` は空または有効な HTTP/HTTPS URL、`robots_txt` のサイズ制限（最大 64 KB）、`twitter_card` は `"summary"` または `"summary_large_image"`。
- **メタタグ自動注入の優先順位**:
    - ページ個別設定（個別記事の `excerpt` や商品のサムネイル画像）が存在する場合はそれを優先し、未設定の場合はサイト全体の共通設定（`meta_description`, `og_image`）へフォールバックする。
    - サイト全体で `noindex_all = true` が有効化されている場合、全ページの `<head>` に `<meta name="robots" content="noindex, nofollow">` が強制注入される（ステージング環境や構築中サイトの検索流入防止）。

### 3.6 共通ページヘッダー & ブラウザー防御ポリシー (`aegis-server/src/headers.rs`, `handlers/headers.rs`)

- **設計思想**:
    - OWASP ZAP / ペネトレーションテスト（F-03）に対応し、公開サイトの全ページ（トップ、記事、固定ページ、フォーラム、EC）および Admin Studio、API を含む全 HTTP レスポンスに対して、デフォルトで安全なブラウザー防御ヘッダーを付与する。
    - レイヤーミドルウェア `security_headers_middleware`（`from_fn_with_state`）により、ルーター通過時に透過的にヘッダーを注入する。
    - 管理者（`admin`）は Admin Studio の「設定 › ヘッダー」画面から、防御ヘッダー（CSP、X-Frame-Options、nosniff 等）のカスタマイズや任意のカスタム HTTP ヘッダーの動的追加・編集・削除が行える。
- **デフォルト防御ヘッダー値**:
    - 有効なプラグインの `capabilities.embed.frame_domains` は、ミドルウェアがレスポンスごとに CSP の `frame-src` に足す（`headers::with_frame_sources`。管理者の CSP の値は書き換えず、効いている `frame-src` / `child-src` / `default-src` から作る）。プラグインの有効・無効を切り替えると次のレスポンスから変わる。
    - 管理者が許可した埋め込みのホスト（`[embed].frame_domains` と Settings › Headers の `headers.embed_frame_domains`。`embeds::site_frame_domains`）は、`capabilities.embed.site_domains` を宣言したプラグインが有効なときだけ `frame-src` に足し、そのプラグインのブロックのサニタイズにだけ使う。投稿者（本文）とプラグインはホストを足せない。`[embed].consent` があると、公開ページ・プレビューの描画（`render::render_content`。API・フィードの `render_content_html_for_api` は対象外）で、サニタイズしたあとのブロックの iframe の `src` を `data-src` に移す（`aegis_ast::renderer::hold_frames_for_consent`）。プラグインが出した属性は信頼しない。
    - `Content-Security-Policy`: SPA（Vite/React）やテーマのインラインスクリプト・フォント・メディアを壊さない安全なディレクティブ (`default-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; img-src 'self' data: https:; font-src 'self' data: https:; connect-src 'self'; frame-ancestors 'self'; object-src 'none'; base-uri 'self'; form-action 'self';`)。
        - **`'unsafe-eval'` は入れていない**（`eval`・`new Function` を使う機能が無いため）。Admin Studio のビルドは `eval` もインラインのスクリプトも使わない。`'unsafe-inline'`（スクリプト・スタイル）が残るのは、公式プラグイン・組み込みのコメント欄・テーマが `<script>` や `onclick` を HTML に直接出すため。外すには、出す側が nonce を付ける変更（テーマとプラグインに影響する破壊的変更）が要る。`eval` を要求する外部サービスを使うサイトは、管理画面の「設定 › ヘッダー」で CSP に `'unsafe-eval'` を足す。`admin/e2e/csp.spec.ts` が、Admin Studio と公開ページの主な画面を既定の CSP で動かし、スクリプトが止められていないことを検査する。
        - **公開ページの CSP は、既定で Strict**（`[security].strict_csp = "on"`）: `script-src` に `'unsafe-inline'` が無く、信頼できる出どころ（プラグインの `scripts`・テンプレートの `inline_script()`）が出したインラインのスクリプトだけを、本文のハッシュで許す。設計は [csp.md](csp.ja.md)。
        - **Admin Studio（`/admin/`）は、スクリプトもスタイルも自分のオリジンに限る**（`script-src 'self'`。`unsafe-inline` なし。`headers::ADMIN_CONTENT_SECURITY_POLICY`）。管理画面のビルドはインラインのスクリプトを使わないので、本文やプレビューの HTML がサニタイズをすり抜けても、管理者のセッションの中でスクリプトが動かない。管理者が CSP を上書きしているときは、その値を全体に使う。この制限のために、テーマ適用ページのプレビューは `iframe` の `srcdoc` をやめ、サーバーが置いた URL（`GET /api/v1/preview/frame/{key}`。公開ページと同じ CSP に `sandbox allow-scripts` と `frame-ancestors *` を足して返す）から読む（`srcdoc` は親の CSP を引き継ぐため、テーマ・プラグインのインラインのスクリプトが動かなくなる）。
    - `X-Frame-Options: SAMEORIGIN`（クリックジャッキング保護）
    - `X-Content-Type-Options: nosniff`（MIME スニッフィング防止）
    - `Referrer-Policy: strict-origin-when-cross-origin`（リファラー漏洩防止）
    - `Permissions-Policy: camera=(), microphone=(), geolocation=()`（不要なブラウザAPIの制限）
    - `Cross-Origin-Opener-Policy: same-origin`（COOP ポップアップ分離）
- **DB 永続化と即時反映**:
    - `_aegis_settings` に `headers.*` キーで保存され、`AppState.headers`（`Arc<RwLock<HeaderOverrides>>`）を通じてサーバー再起動不要で即時反映される。設定変更時は監査ログ `headers.update` を記録する。
    - フィールドを空にするとデフォルト値に戻る。特定のヘッダーを意図的に無効化したい場合は `"disabled"` を指定することでヘッダーの送出を停止できる。
- **エンドポイント**:
    - `GET /api/v1/headers`: 現在の設定値とデフォルト値を返す（admin 必須）。
    - `PUT /api/v1/headers`: 設定値を更新する（admin 必須。CRLF インジェクションや不正文字のバリデーションを実施）。

### 3.6a トップページ・記事一覧・フィード (`handlers/public.rs`, `handlers/feed.rs`)

- トップページ（`/`）は `[theme].front_page` で記事一覧・テーマの `front.html`・固定ページを切り替える。設定値は起動時に検証する（`ThemeConfig::validate`）。サイトの構成はコードで管理する方針なので、Admin Studio の設定ではなく `aegis.toml` に置いた。`front.html` の組み込みは `index.html` を継承するだけなので、`"template"` にしてもテーマが対応していなければ表示は変わらない。
- 固定ページを `/` に出すときは canonical・OGP の URL を `/` にし（`PageInput.path`）、そのページ自身の URL（`/{slug}`）でも同じ URL を指す。
- 記事一覧・カテゴリの一覧・フィードは同じ取得処理（`list_published_articles`）を使う。カテゴリの絞り込みは記事のスキーマの `target: category.<フィールド>` の関係フィールドで行う。`category_id` の絞り込みとタグの絞り込みは SQL で行い（公開の記録の列・結びつきのテーブル）、それ以外のフィールドでの絞り込みだけは公開版を全件読んでから Rust 側で行う。
- 公開ページの URL は `public_content_path` の 1 か所で決める。`public_path` を持つカスタム型の一覧・フィード・詳細も、記事と同じ処理（`render_article_list`・`feed::build_feed`・`render_content_detail`）に型名を渡して使い回す。スキーマの `public_path`（検証は `SchemaDefinition::validate_public_path`、重複は `SchemaLoader::load_dir`）は起動時に `AppState::public_paths` へ写し、同期で引けるようにしている（スキーマは起動後に変わらない）。ルートは `app::router` が起動時に `public_path` から登録する。**自由な書き換えルール（日付やカテゴリ入りの URL）は入れない**: URL が変わりやすく、旧 URL はリダイレクトで足りるため。テーマは `item.fields.url`（`render_article_list`・`render::set_public_url` が入れる。`base_path` 込み）と `articles_url` を使い、`/articles` を直書きしない。
- フィードは Atom 1.0。エントリの `<id>` は記事の ID の URL（`/articles/{id}`。`get_published_content` はスラッグと ID のどちらでも引ける）にして、スラッグを変えても購読者に別の記事として届かないようにした。自動検出用の `<link>` は `render::build_extra_head` で全ページの `extra_head` に入れるので、テーマ側の対応は要らない。

### 3.7 On-demand Cache-Tag Purge (`aegis-cache/src/cdn.rs`, `aegis-server/src/cdn.rs`)

- **設計思想（バックエンド HTML キャッシュレス + エッジ Cache-Tag パージ）**:
    - ベンチマーク上、バックエンド単体で十分な描画スループット（記事ページ数千〜1.6万 req/s）が出ているため、バックエンドプロセスや Redis 内に描画済み HTML のページキャッシュは持たず（二重キャッシュによる古いページの残留やメモリ圧迫を回避）、前段の CDN / エッジプロキシとタグベースで連携する方式を採用した。
    - クレートは新設せず既存の `aegis-cache`（`aegis_cache::cdn`）に抽象トレイト `CdnPurger`・`CacheTags`・各プロバイダ実装（`NoopCdnPurger`, `LogCdnPurger`, `CloudflareCdnPurger`, `FastlyCdnPurger`, `WebhookCdnPurger`, `RecordingCdnPurger`）を置き、Axum の `Response` / `AppState` と結合するヘルパーを `aegis-server/src/cdn.rs` に分離した。
    - `[cdn].enabled = false`（既定）のときはヘッダー生成もパージ通信も一切行わず、CDN を使わない構成でオーバーヘッド 0 となる。
- **マルチ CDN 対応のデュアルヘッダー出力 (`CacheTags`)**:
    - `CacheTags::write_headers` は、1 つのタグ集合から **`Cache-Tag`**（カンマ区切り: Cloudflare, BunnyCDN, Netlify 等）と **`Surrogate-Key`**（スペース区切り: Fastly, Varnish, Google Cloud CDN 等）を注入する。`[cdn].provider` が `cloudflare` なら `Cache-Tag` だけ、`fastly` なら `Surrogate-Key` だけ、それ以外（`none`・`log`・`webhook`）は、前にある CDN・キャッシュが分からないので両方（`write_headers_for`。`200 OK` の公開レスポンスのみ。404 等には付与しない）。
    - タグ文字列の正規化（`sanitize_tag`）: URL パス（`add_url`）はクエリ文字列を除き `/` を `-` に変換（`/` は `url-index`、`/articles/hello` は `url-articles-hello`）。日本語スラッグ等の非 ASCII 文字やスペース・カンマが含まれる場合は `:x<hex>` で安全にエスケープし、`HeaderValue` の生成失敗やタグ区切り文字の衝突を防ぐ。
- **付与されるタグ体系と自動パージのトリガー**:
    - トップ・一覧（`/`）：`url-index`, `url-articles`, `site-global`, `collection-article`, 表示中の各記事の `article-{id}`, `article-{slug}`, および参照先リレーションの `{rel_type}-{id}` / `{rel_type}-{slug}`。
    - カテゴリの記事一覧（`/category/{slug}`）・フィード（`/feed.xml`, `/category/{slug}/feed.xml`）：対応する `url-*`, `site-global`, `collection-article`, 載せた各記事の `article-{id}` / `article-{slug}`、カテゴリでは `category-{id}` / `category-{slug}`。
    - トップページに固定ページを出している場合（`[theme].front_page = "page:<slug>"`）、`/` にはそのページの `page-{id}` / `page-{slug}` が付くので、ページの更新で `/` もパージされる。
    - 個別記事（`/articles/{slug}`）・固定ページ（`/{slug}`）・商品（`/products`, `/products/{slug}`）：対応する `url-*`, `site-global`, `{type}-{id}`, `{type}-{slug}`, リレーションタグ、`comments-{id}`, `reviews-{id}`。
    - SEO・テーマ・掲示板：`url-robots.txt` (`seo-robots`), `url-sitemap.xml` (`seo-sitemap`), `theme-{active}`, `collection-forum`, `forum-category-{slug}`, `forum-thread-{id}`。
    - **パージ発火タイミング**:
        - コンテンツの作成・更新・削除・バリエーション変更（公開状態に関わる場合）、およびスケジューラによる予約公開（`publish_due_contents`）・予約非公開（`unpublish_due_contents`）の成立時に、対象コンテンツの ID・新旧スラッグ・`collection-{type}`・`seo-sitemap`・関連 URL タグを一括パージする。
        - サイト設定（`PUT /api/v1/site`）、テーマ切り替え（`PUT /api/v1/themes/active`）、共通ヘッダー更新（`PUT /api/v1/headers`）、SEO 設定更新（`PUT /api/v1/seo`）時は `site-global`（および `seo-*`）をパージする。
        - コメント・商品レビュー・フォーラム投稿が公開状態で追加または管理変更された際は `comments-{id}` / `reviews-{id}` / `collection-forum` 等をパージする。
    - 外部 CDN API の一時的な通信エラーは警告ログに記録し、CMS 側の保存・公開リクエスト自体は失敗させない。

---

## 4. メディア・ストレージ

- `StorageBackend`（`put` / `get` / `delete` / `exists` / `list` / `public_url`）で、ローカル（`LocalStorageBackend`。パストラバーサル防止）と S3 互換（`S3StorageBackend`。AWS SDK を使わず SigV4 を自前実装）を切り替える。
- `exists` の既定実装はキーを prefix にした `list` の完全一致（ローカルは `metadata` で上書き）。S3 の DELETE は存在しないキーでも成功するため、404 を返すには事前の確認が要る。
- 一覧（`GET /api/v1/storage/objects`）: ストレージに並び替え・絞り込みが無いため、最大 10,000 件（`MAX_LIST_SCAN`）を走査してからメモリ上で絞り込み・新しい順・ページングを行い、超過は `truncated: true`。mime type は保存していないので拡張子から推定。ローカルは隠しファイル・シンボリックリンク、S3 は末尾 `/` のオブジェクトを除外。アバター画像（`avatars/`）はメディアライブラリの目的外かつプライバシー保護のため、`prefix` で明示的に `avatars` を指定するか `include_avatars = true` を指定しない限り除外される。
- 使用中の判定（削除時）: 全スキーマの `list_contents` を読み、`blocks_json` とカスタムフィールドの JSON に公開 URL が含まれるかの文字列一致、および全ユーザーの `avatar_key` の完全一致を検査する。コンテンツまたはユーザーのアバターとして使用中の場合は参照元（コンテンツまたは `content_type: "user"`）を返して 409 Conflict で拒否する（使用中で拒否した 409 は監査に記録しない）。`force=true` で強制削除された場合は、参照していたユーザーの `avatar_key` を自動的にクリア（`None`）して孤立参照やリンク切れを防ぐ。遅くなったら保存時に参照 URL を別テーブルに記録する方式にする。
- サイズ上限: axum の `Multipart` は既定で 2 MB。`/api/v1/storage/upload` には `DefaultBodyLimit::max([storage].max_upload_mb)` を個別に設定している（プロキシ側の上限も合わせる）。アバターは `DefaultBodyLimit` を 2 MB + 64 KB（multipart のヘッダー分）にし、画像自体の 2 MB はハンドラで確かめる。

---

## 5. キャッシュとセッション

イベントバスの再同期ではリダイレクトとお知らせを読み直し、宣言的クエリをすべて再計算する。リダイレクトやお知らせを読み込めない間は、最後に適用した値を維持する。

- `CacheBackend`（`get` / `set` / `delete` / `exists` / `increment`）。`memory`（既定。追加のミドルウェア無しで動く）と `redis`（`ConnectionManager` で自動再接続、`[cache.redis].timeout_ms`）。
- `MemoryCacheBackend` は読まれないまま期限切れになったキーが溜まらないよう、書き込み時にエントリ数が閾値（掃除後の 2 倍、最小 1024）を超えたら期限切れを一括削除する。
- セッションは `SessionData` を JSON にしてキャッシュに置く（DB には保存しない）。トークンは `ses_{UUIDv4}`、`Authorization: Bearer` または `X-Session-Id` から取り出す。Redis にすればサーバープロセスはステートレスに水平スケールできる。
- キャッシュに置いているもの: セッション、ログイン試行の計数、OIDC の state / nonce / PKCE（10 分）、アカウント登録の申し込み、プラグインの KV。`memory` では再起動で消える。
- `RedisCacheBackend` の `get` / `set` / `delete` / `exists` は、接続のエラー（`is_connection_dropped` / `is_io_error`）のときだけ 1 回送り直す。`ConnectionManager` は切断後の最初のコマンドをエラーにしてから繋ぎ直すため（Redis の再起動直後の 1 リクエストが失敗しないように）。`increment` は二重に数えるおそれがあるので送り直さない。
- **イベントバス**（`aegis_cache::EventBus`、`aegis-server/src/cluster.rs`）: Admin Studio での変更をサーバー間で知らせる。`[cache]` と同じバックエンドで、`MemoryEventBus` は `tokio::sync::broadcast`、`RedisEventBus` は Pub/Sub（チャネル `aegis:events`、送信は `ConnectionManager`、購読は専用の接続）。どちらも**送ったサーバー自身にも届く**ので、受け取る側は「知らせが来たら共有の状態を読み直し、違っていれば差し替える」だけにしてあり（知らせの中身は話題だけで、状態そのものは載せない）、1 台でも複数台でも同じ経路を通る。順序の入れ替わり・二重の配達・送信の失敗があっても、最後は DB の値に揃う。購読が切れたら待ちを伸ばしながら（最大 30 秒）繋ぎ直し、繋ぎ直したときと受け取りが溢れたとき（`broadcast` の `Lagged`）は `Resync` を流して全部を読み直す。購読は起動時、プラグインの一覧を DB から読むより前に始める（間の変更を取りこぼさないため）。
- **`memory` は 1 台構成専用**（`cluster::SingleServerGuard`）: セッションも知らせもプロセスの中だけなので、複数台では動かない。起動時に `_aegis_settings` の `server.memory_cache_instance` に `{id, beat, at}` を書き、10 秒ごとに `beat` を増やして書き直す。起動時に別の `id` の印が 30 秒以内のものなら 20 秒待って読み直し、`beat` が進んでいれば（動いている）起動を止める。時計のずれに左右されないよう、生存は時刻ではなく値の変化で判断する。普通に止めたとき（graceful shutdown）は印を消す。2 台が同時に起動してすり抜けた場合も、書き直すたびに別の `id` を見つけてエラーログを出す。

---

## 6. 認証・認可

### 6.1 拡張の方針

認証判定と暗号処理（パスワード、OIDC の JWT / JWKS 検証、SAML の XML 署名）は Wasm プラグインに開放せず、`AuthProvider` を実装した Rust のコード（Cargo feature）として持つ。プラグインに委ねるのは認証が済んだ後の安全な拡張（ロールのマッピング、メタデータの付加、ログイン通知など）だけで、`on-user-authenticated` フックで行う。

### 6.2 ローカル認証とロール

- パスワードは Argon2id。存在しないユーザーにもダミーハッシュを検証し、応答時間でユーザーの有無を漏らさない。
- セッションの `user_id` はユーザー名（変更不可）で、監査ログの actor もユーザー名。改名機能を作る場合はこの前提を見直す。
- **セッションの即時失効**: ロール変更・無効化・削除・パスワード変更時は、キャッシュに `auth:revoked_user:{username}`（失効日時、TTL はセッション最大 TTL）を書き込む。`SessionService::get_session` はセッション作成日時が失効日時以前の場合に自動でセッションを破棄して `None` を返すため、ユーザー → セッションの全索引を持たずに一括で即時失効できる。失効後に再ログインした新セッション（作成日時 > 失効日時）は自動的に有効となる。
- 「最後の有効な admin を残す」確認は API（`users::update_user` / `delete_user`）だけで行い、CLI（`aegis-server user role` / `disable`）は締め出されたときの復旧手段として確かめない。
- アバターはストレージキー（`avatar_key`）だけを保存し、応答の `avatar_url` は `StorageBackend::public_url` で毎回求める（`base_path` や S3 の公開 URL の変更に追従する）。

### 6.3 ログイン試行のレート制限 (`aegis_auth::rate_limit::LoginRateLimiter`)

- 失敗回数は `CacheBackend::increment`（無いキーは 0 から、TTL は作成時のみの固定ウィンドウ）で数える。Redis では `INCR` と初回だけの `EXPIRE` を Lua で原子的に行う。上限に達したら `login:lock:{scope}:{id}` に解除時刻を TTL 付きで書き、計数キーは消す。ユーザー名のキーは小文字化した名前の SHA-256。
- クライアント IP は `ClientIp` エクストラクタ（`AuditContext` と同じ判定。`[audit].trust_forwarded_for`）。
- チェック時のキャッシュエラーは安全側に倒して 500、記録時のエラーは警告ログのみ。サーバー側のエラー（DB 障害など）は失敗に数えない。

### 6.4 ログインの完了と認証後フック

- パスワードと SSO は、セッション発行・監査・フックを `handlers::auth::complete_login` で共有する。
- `auth::hook::run_auth_hook` はプロバイダに依存せず `AuthIdentity` を受け取って返す（OIDC / SAML からも同じ関数を通す）。`provider` / `user_id` は変更不可（なりすまし防止）、`role` は既知のロールのみ。
- フックの拒否・失敗はログインの失敗として扱う（fail-closed。失敗時に通すと、プラグインで実装したアクセス制限を障害で迂回できる）。ただしログイン試行の失敗回数には数えない（`record_success` は資格情報の確認直後に呼ぶ）。

### 6.5 OpenID Connect (`aegis_auth::oidc`)

- `AuthProvider` の `initiate_login`（state / nonce / PKCE をキャッシュに 10 分置いて認可 URL を返す）と `authenticate`（`kind = "oidc_callback"`）で実装。ハンドラ（`handlers/oidc.rs`）は feature に依存せず `AppState::oidc: Option<OidcLogin>` を見る。
- ID 連携の subject は `oidc_subject(issuer, sub)`（`{issuer}#{sub}`、末尾 `/` を除去）。Issuer を変えると既存の紐付けは使えなくなる。
- トークンエンドポイントの認証は `client_secret_basic`（IdP が basic を挙げない場合のみ `client_secret_post`）。
- テストは `oidc_mock::MockIdp`（テスト内で起動する axum の IdP。鍵は起動ごとに生成し、秘密鍵をリポジトリに置かない）。
- IdP のユーザーをアカウントに対応付ける処理（ID 連携の検索・自動作成・同名ユーザーの拒否・ロールとプロフィールの同期）は `aegis_auth::sso::AccountPolicy` で SAML と共有する。ハンドラーの共通部分（IdP へのリダイレクト、検証後のセッション発行と `#session=` での戻り）は `handlers/sso.rs`。

### 6.5a SAML 2.0 (`aegis_auth::saml`)

- **依存の判断**: XML 署名の検証に xmlsec（libxmlsec1 / libxml2 の C ライブラリ）や `samael` は使わず、純 Rust で実装した。Windows・Docker のビルドに C ライブラリが要らず、検証する範囲を SAML に必要な最小限（Exclusive C14N、enveloped-signature、RSA-SHA256/384/512）に絞れるため。部品は `quick-xml`（字句解析）、`rsa`（PKCS#1 v1.5 の検証のみ。RUSTSEC-2023-0071 は秘密鍵の操作の問題で検証には影響しない）、`x509-cert`（証明書から公開鍵を取り出すだけ。有効期限や発行者は見ず、信頼は設定した証明書そのものに置く）、`flate2`（HTTP-Redirect の DEFLATE）。
- `saml::xml` は接頭辞を保つ最小限の木（C14N の出力に接頭辞が要る）。DTD・処理命令・未宣言の接頭辞・重複属性・深い入れ子を拒否し、コメントは捨てる（コメントなしの C14N と同じ）。属性値と改行の正規化は XML 1.0 どおり。
- `saml::c14n` は Exclusive XML Canonicalization（コメントなし、`InclusiveNamespaces` の `PrefixList` 対応）。名前空間宣言は「その要素か属性が使っていて、出力済みの祖先が同じ値で宣言していない」場合だけ出す。
- **XML Signature Wrapping**: `dsig::verify_enveloped` は、署名の親要素の `ID` と参照が一致すること・その `ID` が文書内で一意なことを確かめた上で、ダイジェストを計算した正規形をもう一度解析した木を返す。呼び出し側は検証後に受け取った文書を読まない（読むのは署名されたバイト列だけ）。署名を探すのは応答の直下とアサーションの直下だけで、アサーションが応答の直下にちょうど 1 つでなければ拒否する。
- 失敗の `StatusCode` だけは検証前の文書から読む（エラーの応答は署名されないことが多く、ログインを失敗させる方向にしか働かない）。
- リプレイ対策は AuthnRequest の `ID` の 1 回限りの消費（`saml:request:<ID>`、10 分）。bearer の `InResponseTo` を必須にしているので IdP-initiated は受け付けない。AuthnRequest は署名しない（SP の秘密鍵を持たない）。
- テストは `saml::mock::MockSamlIdp`（文字列に署名を差し込む。鍵はプロセスごとに生成）と、別の実装（libxml2 の C14N）で署名したフィクスチャ `crates/aegis-auth/tests/fixtures/saml/`。自前の署名と検証だけでは正規化の誤りが打ち消し合って見つからないため。signxml は `PrefixList` を参照の変換に置かない（自身でも検証できない）ため、アサーション側は lxml で組み立てている。RSA の鍵生成が遅いので `num-bigint-dig` は dev プロファイルでも最適化する（ルートの `Cargo.toml`）。

### 6.6 アカウント登録 (`aegis_auth::registration`, `handlers/registration.rs`)

- 申し込みはユーザーテーブルに入れず、キャッシュ（`registration:<トークンの SHA-256>`、TTL は `token_ttl_secs`）に置く。DB の変更が要らず、確認されない申し込みでユーザー名がふさがらない。
- 承認待ちは `disabled = true` かつ `pending_approval = true` のユーザーとして作成する。管理者がユーザー編集で有効化（`disabled = false`）すると、`pending_approval` が自動的に `false` にクリアされ、承認通知メール（`account.approved`）が送信される。単なるアカウント無効化の解除では `pending_approval` が `false` であるため、承認通知メールは送信されない。
- 確認リンクの URL は設定（`admin_url` / `[commerce].public_url`）だけから作る。リクエストの Host から作ると、Host を偽装した申し込みで本人に攻撃者のサイトへのリンクを送れてしまう。
- 既存ユーザーのメールアドレスでの申し込みは、応答を変えずにメールを送らない（登録済みかを伏せる）。ユーザー名の重複は伏せない（画面で知らせる必要がある）。
- エラーは `code`（`invalid_username` など）付きで返し、Admin Studio が `login.register.errors.<code>` で訳す。サーバーのエラーを訳す仕組みの先行例。

### 6.7 パスワードの再設定 (`aegis_auth::password_reset`, `handlers/password_reset.rs`)

- 再設定トークン（256ビット乱数）は、平文を保存せず SHA-256 ハッシュをキーにしてキャッシュ（`password_reset:<hash>`、TTL は `token_ttl_secs`）にユーザー名とともに保存する。
- **アカウント列挙対策**: 入力されたメールアドレスが存在しない場合や無効化されている場合でも、固定で `202 Accepted` を返すとともに、擬似ハッシュ計算（Argon2id）を実行して応答時間による判定を防止する。
- トークンは URL のフラグメント（`#reset-password=<token>`）で渡され、Admin Studio で読み取り直後にブラウザ履歴から除去される。新パスワードの確定（`POST /api/v1/auth/password-reset/confirm`）でトークンを消費し、即時キャッシュから削除（単一使用）する。

### 6.8 ユーザー招待リンク (`aegis_auth::invitation`, `handlers/invitation.rs`)

- 管理者がメールアドレスとロールを指定して発行する。トークンの SHA-256 ハッシュをキャッシュ（`invitation:<hash>`、TTL は `token_ttl_secs`）にメールアドレスおよびロールとともに保持する。
- 招待リンク（`#invite=<token>`）を開いたユーザーは、`GET /api/v1/auth/invitations/info` で招待内容（メールアドレス・ロール）を確認した上で、ユーザー名とパスワードを設定して承諾する（`POST /api/v1/auth/invitations/accept`）。
- 招待による登録では、アカウントは `disabled = false, pending_approval = false` の即時有効状態で作成され、管理者の事後承認フロー（`require_approval`）をバイパスして即座にログインが可能となる。

### 6.9 偵察・攻撃ボット防御（ハニーポット）とメディアセキュリティ (`handlers/honeypot.rs`, `app.rs`)

- **WordPress 走査ボットの自動ハニーポット遮断**:
    - インターネット上の無差別スキャナーが頻繁に探索する WordPress 特有のパス（`/wp-login.php`, `/xmlrpc.php`, `/wp-admin`, `/wp-content`, `/wp-includes`, `/wp-json` 等）を `any(handlers::honeypot_trap)` で捕捉。
    - 攻撃者には WordPress が存在しないように見せかけるため `404 Not Found` を返しつつ、裏側で送信元 IP を `LoginRateLimiter::lock_ip` により即時 3,600 秒（1 時間）ロックアウトし、以後の認証試行や総当たり攻撃を完全に遮断する。
- **Host ヘッダー偽装防止の徹底**:
    - パスワード再設定（`[auth.password_reset].admin_url`）やアカウント確認、招待メール内の URL は、リクエストの `Host` ヘッダーを一切参照せず、設定値からのみ厳格に組み立てる。
- **SVG 画像直接アクセス時の XSS 封殺**:
    - アップロードされた SVG ファイルがブラウザで直接開かれた際の Stored XSS（SVG 内 `<script>` やイベントハンドラーの実行）を防ぐため、`.svg` パスまたは `image/svg+xml` レスポンスに対して `Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'` を強制付与する。

---

## 7. 監査ログ (`aegis-audit`)

- 出力先は `AuditSink` で抽象化し、`AuditService` が `[audit].sinks` の全出力先へ順に配送する。出力先の失敗はエラーログに留め、リクエストは失敗させない。`AuditService::add_sink` で後から足せる（監査イベントの通知はこれを使う）。
- `occurred_at` は UTC・マイクロ秒・`Z` 終端の RFC 3339 に正規化して保存し、文字列比較で期間検索する（API の `since` / `until` も同じ形式に正規化）。
- 操作主体はセッションから解決する `AuditContext`（失敗しない `FromRequestParts`）。クライアント IP のため、サーバーは `into_make_service_with_connect_info::<SocketAddr>()` で起動する。
- セッショントークンは保存せず、`session_fingerprint`（SHA-256 の先頭 16 桁）で突き合わせる。パスワード・通知の宛先アドレスも残さない。
- 保持期間: `spawn_retention_task` が起動直後と `purge_interval_secs` ごとに `occurred_at` が基準より古いものを削除し、1 件以上あれば `audit.purge` を記録する。既定の `retention_days = 0` は無期限（アップデートで既存の監査ログが消えないように）。
- **出力先の同期 INSERT と DB エンジン依存性**:
    - `database` シンクはリクエストハンドラ内で直接 DB に INSERT する。SQLite (WAL モード) では約 2,000 req/s のスループットを維持できるが、外部 RDBMS（Docker コンテナ経由）では PostgreSQL で約 990 req/s、MySQL ではトランザクションコミットの fsync オーバーヘッドにより約 230 req/s まで低下する（[2.2](#22-databaseadapter)）。
    - **設計判断（非同期化はしない）**: `database` シンクは同期 INSERT のままとする。監査ログは追記専用で量が多いデータで、本体 DB に書くこと自体が性能・容量・バックアップに響く。キューを挟むと、満杯時の扱い（破棄かブロックか）、クラッシュ時の欠損、終了時のフラッシュといった設計課題が増えるうえ、恩恵があるのは外部 RDBMS だけである。高トラフィックや外部 RDBMS の運用には `log` 出力先 + 外部収集を案内し、`database` は閲覧・検索が要る管理操作の記録や小〜中規模運用向けと位置づける（[audit.md 1.1](audit.ja.md#11-出力先の選び方)）。

---

## 8. 通知 (`aegis-notify`)

- 通知を出す側は `aegis_core::Notifier` に `NotificationEvent { kind, recipients, data }` を渡すだけで、`aegis-notify` に依存しない（例: `CommerceDeps.notifier`）。宛先は `Recipient::Person`（アドレス）と `Recipient::Staff`（チャネルごとの設定で解決。メールは `staff_recipients`）。
- テンプレートは `<kind>.subject` / `<kind>.txt`（運営者向けは `<kind>.staff.*` を先に探す）。見つからなければ最後の `.` 以降を外した名前へフォールバックし（`audit.session.create` → `audit`）、それでも無ければ送らない。MiniJinja の `trim_blocks` は行末の `{% endif %}` の後の改行も消すため、行の途中の条件は `{{ "..." if cond else "" }}` で書く。
- **送信待ちは DB の outbox（`_aegis_notification_queue`）**: 外部のキュー（Redis・SQS など）は使わない。どの構成にもある DB だけで済み（1 台の SQLite でも、複数台の PostgreSQL / MySQL でも同じ）、`[cache] = memory` の 1 台構成でも再起動で失われない。Redis の Stream なども検討したが、`[cache]` が memory の構成で使えず、DB と二重の障害点になるため採らなかった。
    - **行は宛先 × チャネル**: テンプレートは入れるときに描画し、`NotificationMessage`（JSON）を保存する。チャネルごとに行を分けるので、メールは届いて Slack だけ失敗した、という場合に失敗した方だけを再試行できる。描画を送るときにしないのは、注文の状態などが「通知が起きた時点」の内容になるようにするため（テンプレートの誤りも入れる時点で分かる）。送れたら行を消す（本文にパスワード再設定などのリンクが入るため、長く残さない）。
    - **複数台の排他は条件付き UPDATE のリース**: `UPDATE … SET locked_until = <今 + 5 分> WHERE id = ? AND status = 'pending' AND (locked_until IS NULL OR locked_until < <今>)` の更新件数が 1 のサーバーだけが送る。`SELECT … FOR UPDATE SKIP LOCKED` は SQLite に無く、3 つのダイアレクトで同じ SQL にできないため使わない。送信中に止まったサーバーの行は期限が過ぎれば取り直せる（少なくとも 1 回は送る。まれに重複する）。日時は固定長の RFC 3339（UTC・マイクロ秒、`format_audit_timestamp`）で保存し、文字列の比較で前後を決める（サーバー間の時計のずれはそのまま期限のずれになる）。
    - **ワーカー**: `notify` は保存して `tokio::sync::Notify` でワーカーを起こす（新しい通知は待たない）。再試行の時刻はポーリング（`poll_interval_secs`）で拾う。1 回に 20 件を取り出し並行に送る（遅い SMTP が 1 件あっても後続が詰まらないように）。保存に失敗したら従来どおりメモリ上で送る（通知を落とさない）。`deliver` / `deliver_now`（CLI・Admin Studio のテスト送信）は送信待ちを通らない。
    - MySQL の `TEXT` は 64KB までなので、本文の列は `LONGTEXT`（HTML と注文の値で超えうる）。
- **HTML メール**: 種類ごとの HTML テンプレートを用意せず、プレーンテキストの本文を共通のレイアウト `_layout.html` に入れて作る（`html::text_to_html`: 段落・改行・URL のリンク・`--` から後をフッター）。組み込みのテンプレートを 2 言語 × 20 種類ほど二重に持たずに済み、文面の修正がテキストとHTMLでずれない。`<kind>.html` があればそれを使う（運営者向けの本文があるときに顧客向けの HTML を使わないよう、探すのは件名・本文が見つかった名前まで）。エスケープは名前が `.html` で終わるテンプレートだけ（`set_auto_escape_callback`）。
- **Admin Studio で編集したテンプレートは `_aegis_settings`（`notification_template:<名前>`）**: ローダーが DB の値 → `templates_dir` → 組み込みの順に探す。MiniJinja はローダーで読んだテンプレートをキャッシュするので、差し替えのたびに `clear_templates` する（`Templates` は `RwLock<Environment>`）。ほかのサーバーへはイベントバス（`notifications.templates`）で知らせ、受け取ったサーバーが DB から読み直す。プレビューは同じ設定の `Templates` を作り、保存前の内容だけを重ねる。
- `SendError::permanent`（SMTP の 5xx・宛先不正）は再試行しない。
- **プラグインのチャネル**: `NotificationMessage` / `Delivered` / `SendError` は `aegis_core::notify` にあり、ランタイムと共有する。`aegis-notify` はランタイムに依存せず、`plugin:<名前>` のチャネルは `NotificationService::from_config_with_plugins` に渡すファクトリでサーバー（`notify_plugins.rs`）が作る。起動時に `validate_plugin_channels` で読み込み済み・フック宣言済みかを確かめる。`Skipped` は配信結果にも監査ログにも出さない。Wasm の失敗はフック未宣言（`PermissionDenied`）だけ permanent、タイムアウト・トラップは再試行する。
- **監査イベントの通知**: `AuditNotificationSink` を `AuditService::add_sink` で加える。`NotificationService` は監査ログを使うため後から作り、`attach` で渡す（`OnceLock`）。`notification.send` 自体は通知しない（配信の失敗が通知を呼び続けるため）。`max_per_hour` はルールごとにメモリ上で数える。ログインのロックは `session.create` の `failure` で `details.locked` があるもの（ロックがかかった 1 回）、ロック中の試行は `denied` + `details.error = "rate_limited"`。
- プラグインの設定値の空文字列は、`config_get` の ABI で長さ 0 =「値なし」のため `None` として届く。

---

## 9. EC (`aegis-commerce`)

- 金額はすべて通貨の最小単位の `i64`（Stripe の `unit_amount` と同じ）。表示は `aegis_core::format_money` / テンプレートの `money` フィルター / Admin Studio の `formatMoney`。
- 在庫の確保は `UPDATE ... SET stock = stock - ? WHERE id = ? AND (stock IS NULL OR stock >= ?)` を注文の INSERT と同じトランザクションで行う（売り越し防止）。`stock` が NULL の商品は無制限。
- **バリエーションは別表 `_aegis_product_variants`**: 商品はスキーマごとに動的なコンテンツの表なので、サイズ・色ごとの価格・在庫は固定の表に分けた。`StockReservation` が `variant_id` を持ち、在庫の確保・戻しは同じトランザクションの中で親商品の表かバリエーションの表かを切り替える。カート・明細は `(product_id, Option<variant_id>)` で区別し、明細には注文時の `variant_title` / `sku` を残す。
- **売上レポート**: `_aegis_orders.paid_at` を UTC 日付・通貨で集計し、支払い済み系の状態を対象に元売上と返金額を別々に返す。日付範囲は半開区間で DB 側集計し、SQLite / PostgreSQL / MySQL 共通の `SUBSTR` を使う。Admin Studio は通貨ごとに返金後金額（売上 − 返金）を表示する。
- **在庫閾値通知**: 注文後に商品／バリエーションの残数を確認し、閾値を上から下へ越えた場合だけ `stock.low` を `Recipient::Staff` に送る。通知無効または `[commerce].low_stock_threshold = null` なら送らない。On-demand ISR はこの通知フローに含めない。
- **複数通貨**: 金額は通貨ごとの最小単位の整数のまま扱い、換算は `aegis_core::convert_currency`（`currency_decimals` で 0 / 2 / 3 桁を合わせて四捨五入、`i64` の範囲で飽和）。単価は `CommerceService::resolve_item_price` で、通貨ごとの固定価格（`price_<通貨>`）を換算より優先する（端数を店側で決められるように）。注文は 1 つの通貨で計算・保存し、Stripe にもその通貨で渡す。
- 状態の変更は `transition_order`（`WHERE status = 前の状態`）で、Webhook の重複・期限切れ処理との競合を防ぐ。プラグインへの通知（`on-order-status-changed`）は `tokio::spawn` で応答を待たない。
- **外部連携決済の抽象化層 (`PaymentProvider`)**:
    - `PaymentProvider` トレイト（`create_checkout_session`, `verify_webhook`, `supports_refund`, `refund`, `allows_manual_confirmation`）によりゲートウェイ固有の通信とロジックを分離。
    - Stripe 以外の決済サービス（PayPal, Square, 銀行振込代行サービス等）を追加する際も、`CommerceService` コアロジックや DB 層を変更することなくプロバイダ実装を追加するだけで対応可能。
    - 取引識別子の分離: チェックアウト開始時の識別子（Stripe Checkout Session ID `cs_...`）を `payment_ref`、確定取引 ID（Stripe Payment Intent ID `pi_...`）を `transaction_id` として明確に分離管理し、確実な返金処理を実現。
- **返金処理と在庫復帰の ACID 保証 (`record_order_refund`)**:
    - 返金（部分返金・全額返金）の記録、`OrderStatus::Refunded` への自動遷移（累計返金額が合計に達した場合）、およびオプションの在庫復帰（`restock`）を単一の RDBMS トランザクション内で実行。SQLite / PostgreSQL / MySQL のすべてで整合性を検証済み。
    - `can_refund`（`order.status != PendingPayment && refunded_amount < total`）による二重返金の防止と、Stripe API `Idempotency-Key` による外部呼び出しの安全性を担保。
    - Webhook の `charge.refunded` イベントによる自動同期。
- `calculate-order` の結果は `adjustments` / `metadata` だけを反映し、合計はホストが計算し直す。拒否メッセージは顧客に見せるため、ホストが付けるプラグイン名の接頭辞を外す（ログには残す）。
- Stripe の注文は支払い済みになった時点（Webhook）で `order.placed` を送る（決済ページで離脱した注文に受付メールを送らない）。注文確認ページのトークンは平文を保存しないので、URL は `order.placed` のメールにしか入らない。
- **会員アカウント (`_aegis_members`, `MemberService`。[`[members]`](members.ja.md))**:
    - CMS 管理スタッフ（`_aegis_users`）とは完全に独立したテーブルおよび専用セッショントークン（`mses_<uuid>`、キャッシュ保存）で管理。Admin Studio のロール権限・管理セッションとは混ざらない。
    - Argon2id によるパスワードハッシュ化と、タイミング攻撃を防ぐダミー計算。
    - チェックアウト時に `Authorization: Bearer mses_...` があればセッションから `member_id` を注文に自動紐付け。
    - 会員マイページ向け API: プロフィール更新、自身の注文履歴一覧・詳細、投稿レビュー一覧。
- **商品レビュー (`_aegis_reviews`, `ReviewService`)**:
    - **購入者限定 (Verified Purchase)**: 注文ステータスが支払い済み/完了（`paid`, `completed`）かつ明細に対象商品を含む顧客のみ投稿可能。アカウント無しのゲスト購入者も、注文アクセストークンによる購入証明付き投稿に対応。
    - **1 注文 1 商品 1 件の制約**: 同一注文から同一商品に対する重複レビューを厳格に拒否。
    - **モデレーション共有**: `aegis-comments::moderation`（承認制、NGワード、リンク制限等）のポリシーをそのまま流用。
    - **ステマ規制対応（景表法ステマ告示）**: 低評価（★1〜2）を機械的に非承認とせず、非承認時は `rejection_reason` の記録を可能にして運用の透明性を確保。
    - **集計と SEO**: ★1〜5 の平均評価、件数、星別分布を集計し、JSON-LD の `AggregateRating` 形式を出力。
    - **運営者返信**: 管理者からの 1 段の公式返信（`reply`）に対応。
- 結合テストは `aegis-server/src/handlers/shop_tests.rs` および `members_tests.rs`。

---

## 10. Wasm プラグインランタイム (`aegis-runtime`)

### 10.1 実行モデル

- Wasmtime は `async_support(true)` で使い、`tokio::time::timeout` と Fuel の二重で暴走を止める。Windows MSVC では同期呼び出しのトラップが `extern "C"` の non-unwinding 境界チェックと衝突して abort することがあったため。
- データの受け渡しは、ホストがゲストの `allocate(len) -> ptr` で確保した領域に JSON を書き、ゲストは `(ptr << 32) | len` の `i64` で結果を返す（[ABI 仕様](plugin_abi_specification.ja.md)）。
- フックの呼び出しは `WasmPluginInstance::call_hook`（インスタンス化・入力の書き込み・タイムアウト付き呼び出し・結果の読み出し）に集約。
- **インスタンスは呼び出しごとに新しく作る**。インスタンスそのものの再利用は、状態が呼び出し間に残る（別ユーザーのデータの持ち越し、トラップ後の壊れたヒープ）ため行わない方針。必要になったら、失敗したインスタンスの破棄・回数制限・機密フック（`on_user_authenticated`）の除外・マニフェストでの明示を条件に検討する。
- オブジェクトを返すフック（`on_before_save` / `on_render_page` / `on_user_authenticated`）の返り値は、トップレベルのキー単位で入力に上書きする（`parse_object_output`）。軽量 JSON しか持たない言語の SDK が一部のフィールドだけ返しても記事一覧などが消えない。`{"error": ...}` は `PluginRejected` に変換する（拒否できるのは `on_before_save` / `on_user_authenticated`。`transform_content_ast` / `on_render_page` の失敗はエラーログを出して入力をそのまま使う）。入力 JSON のパース失敗も拒否にする（検証フックが黙って素通りしないように）。

### 10.2 インストールと有効化 (`WasmPluginLoader`)

- インストール = `plugins_dir/<name>/plugin.manifest.json`（ディレクトリ名とマニフェストの `name` は一致必須、`is_valid_plugin_name`）。同梱のプラグインは `bundled_plugins_dir`（読み取り専用）に置き、`plugins_dir` → `bundled_plugins_dir` の順に探す（`WasmPluginLoader::discover_in` / `find_in`。同じ名前は `plugins_dir` を使う）。書き込む（アップロード・ストア）のは `plugins_dir` だけで、Docker では同梱分をイメージに、入れたものをボリュームに分けて、イメージの更新で入れたものが消えないようにする。テーマも同じ（`bundled_themes_dir`、`ThemeEngine::theme_dir`）。有効化 = `[plugins].enabled`、または Admin Studio で切り替えて DB に保存した一覧（順序 = フックの実行順）。テーマの `themes/<id>/` + `[theme].active` と同じ考え方で、ストアからのインストールもこの形に展開する前提。
- **複数台への配布**（`package_sync`。`[cache] = redis` のときだけ）: インストールした ZIP を `_aegis_packages` に保存し、各台はイベントバスの `packages` と起動時に取り込む（アップロードと同じ検査を通す）。取り込み済みかは、パッケージの隣の `.<名前>.package-sha256` で判断する（署名の対象になる中身は変えない）。置き場所を DB にしたのは、`local` ストレージでも動き、S3 の公開設定に左右されないため（ZIP のアップロードは 2 MB、配れる上限は 16 MiB）。1 台構成で記録しないのは、ディレクトリを消せば無くなる動きを変えないため。テーマの切り替えは `_aegis_settings` の `theme.active` に保存し、`[theme].active` より優先する。
- `load_enabled` は有効なものだけをコンパイルし、失敗したら起動を止める（fail-closed。アクセス制限系のプラグインが黙って外れるのを防ぐ）。無効なものは `discover` でマニフェストだけ読み、不備は警告ログ・`aegis-server plugin list`・`GET /api/v1/plugins` に出す。
- **実行時の切り替え**（`aegis-server/src/plugin_registry.rs`、`PUT /api/v1/plugins/{name}/enabled`）: 有効化リストは `[plugins].enabled` を DB の `_aegis_settings`（`plugins.enabled`、JSON 配列）で上書きする（サイト名と同じ置き場所。キャッシュは消えうるので使わない）。保存した値が壊れていれば起動を止める（fail-closed）。切り替えは `PluginRegistry` の `Mutex` で直列化し、`PluginLoader::rebuild` で新しい `PluginSupervisor` を組み立ててから `RwLock` の中身を差し替える（読み込み済みのインスタンスは `Arc` で使い回し、新しく有効にしたものだけを `spawn_blocking` でコンパイル）。順序は「読み込み → DB 保存 → 差し替え」で、どこで失敗しても状態は変わらない。`supervisor` の `Arc` は EC・通知チャネルと共有しているので中身の差し替えだけで全体に効く。プラグインの登録テンプレートも差し替え時に入れ替える。通知チャネルに使っているプラグインは外させない（起動時の `validate_plugin_channels` と同じ条件を保つため。無効化・設定ファイルの値に戻すときとも）。有効化・無効化・並べ替え（`PUT /api/v1/plugins/order`、今有効なものの並べ替えに限る）・設定ファイルの値に戻す（`DELETE`、DB の行を消す）は `handlers/plugin.rs` の `switch_plugins` を共有する。差し替えたあとイベントバスで知らせ、受け取ったサーバー（自分を含む）は `plugin_registry::sync_from_db` で DB の一覧（無ければ自分の `[plugins].enabled`）と比べ、違えば同じ `prepare` → `install` で差し替える。プラグインの設定値（メモリに載せた `plugin_settings`）も同じように知らせ、受け取ったらキャッシュから読み直す。
- **ZIP パッケージ（`aegis_core::package`）**: プラグインとテーマで共通。`extract_zip_safely`（ZipSlip・サイズ・エントリ数の制限）→ `check_min_aegis_version`（semver）→ `verify_package_signature`（Ed25519、`ring`）。署名の対象は `package`（既定・それ以外は拒否。`signature.json` 以外の全ファイルを相対パスで並べ、`パス:SHA-256\n` を連ねたものの SHA-256）。`require_signatures = true` のときは `trusted_public_keys`（32 バイト hex 1 件以上）が必須で、起動時の設定検証（`validate_signature_policy`）と `verify_package_signature` の両方で空リストを拒否する。検証は一時ディレクトリで済ませてから `plugins/<name>/` に複写するので、失敗しても既存のプラグインは変わらない（置き換えは削除 → 複写で、原子的ではない）。インストールは有効化しない。
- `WasmPluginInstance::from_bytes` で `Linker::instantiate_pre` してインポートを読み込み時に検査する。`_initialize` があればインスタンス化の直後に呼ぶ（TinyGo `wasm-unknown`）。

### 10.3 ホスト API (`HostServices`)

- ランタイムは I/O を持たず、サーバーが `HostServices`（KV・HTTP・設定値。`aegis-server/src/plugin_host.rs`）を実装して渡す。KV は `[cache]` に保存する。
- **動的プラグイン設定**: プラグインごとの設定値（`config_get`）は、静的設定（`aegis.toml` の `[plugins.settings.<plugin>]`）に加え、Admin API（`PUT /api/v1/plugins/{name}/settings`）からの動的設定に対応している。動的設定はメモリ内の `RwLock<HashMap>` とキャッシュ（`plugin_settings:{name}`）に即座に反映され、静的設定を上書きする。サーバー起動時にもキャッシュから自動復元されるため、再起動後も設定値が保持される。
- 結果を返すホスト関数（`kv_get` / `http_fetch` / `config_get`）は `func_wrap_async` で、ゲストの `allocate` を呼んで書き込み `ptr << 32 | len` を返す。
- `http_fetch` の宛先は、マニフェストの `allowed_domains` と、サイトの設定 `[plugins.settings.<name>].extra_allowed_domains` で足したドメインだけ。ドメインの判定は URL パーサーで行う（文字列の後方一致だと `https://evil.com#.allowed.com` を許してしまう）。1 MiB・1 呼び出し 8 回まで。
    - **SSRF 対策は 2 層**: ランタイム（`engine.rs`）は、リダイレクトを 3 回まで **1 回ずつ自分で追い、移った先のたびに許可ドメインを確認する**（303 と、本文つきの 301/302 は GET に変え、別のホストへは `Authorization` / `Cookie` を送らない）。サービス（`plugin_host.rs`）は **1 回の通信ごとに**、`http` / `https` だけ・ポートは `https` が 443、`http` が 80 か 8080 だけ・IP アドレスで書かれた宛先は公開されたアドレスだけ、を確認し、ホスト名のほうは reqwest の DNS リゾルバー（`PublicOnlyResolver`）が名前解決の結果から内部のアドレス（ループバック・プライベート・リンクローカル＝クラウドのメタデータ・共有アドレス・ユニークローカルなど）を除く。IPv6 は、IPv4 を中に持つ形（IPv4 射影・NAT64 `64:ff9b::/96`・6to4 `2002::/16`・IPv4 互換）は中の IPv4 で判断し、Teredo・廃棄用・NAT64 のローカル用は拒否する。環境変数のプロキシは使わない（`no_proxy()`。プロキシ経由だと名前解決がプロキシ側になりリゾルバーを通らないため。いまのビルドは reqwest の `system-proxy` 機能が無く、環境変数は元々読まれない）。確認と接続で同じ解決結果を使うので DNS リバインディングも通らない。許可ドメインに `localhost` や内部のホストを書いても通信しない。

### 10.4 インスタンスのプール (`WasmEngine::with_instance_pool`)

- サーバーは `[runtime].instance_pool_size` が 1 以上ならプーリングアロケータのエンジンを使う（`main.rs` の `create_wasm_engine`）。`WasmEngine::new()`（テスト・ツール用）は従来の方式のまま（テストで多数のエンジンを作ると枠ごとの仮想アドレス空間の予約が重なるため）。予約できない環境では警告を出して従来の方式にフォールバックする。
- 枠と同じ数のセマフォで同時実行数を制限し、`call_hook` で Store より先に枠を確保する（Store の破棄で枠が返るまで保持するため。ローカル変数は宣言の逆順に破棄される）。
- プールでは線形メモリの上限・テーブル要素数が枠の大きさで決まるため、`WasmEngine::check_fits_pool` で `max_memory_mb`・初期メモリ・テーブルを読み込み時に確かめる。GC ヒープの枠（`total_gc_heaps`）もインスタンスごとに 1 つ要る（0 にするとインスタンス化に失敗する）。
- `linear_memory_keep_resident`（解放時に `madvise` ではなく memset でゼロに戻す）は、小さいモジュールでは速くなったが Rust 製の `official-code-enhancer` では遅くなったため使っていない。

### 10.5 SDK

- Rust の `#[aegis_plugin]` は `allocate` と各フックのエクスポート、ポインタのパッキング、JSON 変換を生成する。ネイティブ（`cargo test`）ではホスト API がモックになる。
- AssemblyScript テンプレートは外部依存なしの JSON（`assembly/sdk/json.ts`）を持ち、ホスト API は `@external("host", ...)`。`env.abort` は差し替えている（ホストに無いインポートで読み込みに失敗するため）。IDE 用に `tsconfig.json` で `"ignoreDeprecations": "6.0"`、`@external` に `// @ts-ignore`。
- TinyGo テンプレートは `//go:wasmimport host <func>` でインポートし、`-target=wasm-unknown` でビルドする。ホストに渡すバッファが GC に回収されないよう `allocatedBuffers` で追跡する。
- テンプレートのビルド済み `plugin.wasm` はコミットしており、`crates/aegis-runtime/tests/sdk_plugins.rs` が実ホストで全フックを実行する（[development.md](development.ja.md#4-プラグインのビルド)）。

### 10.6 設定項目の宣言

- **設定項目の宣言（マニフェストの `settings`）**: 値の保存は従来の仕組みのまま（`plugin_settings:<名前>`、キー → 文字列）で、マニフェストは入力欄の宣言だけを足す。型（数値・真偽値・色）を保存の形式に持ち込まないので、プラグインは `config::get` の文字列を自分で型に直すだけで、設定ファイルの `[plugins.settings.<名前>]` とも同じに読める。`LocalizedText` と選択肢の形はブロックの入力欄（`blocks[].fields`）と共有する。
- **設定値の検査は 2 か所で同じ規則**: サーバー（`PUT /api/v1/plugins/{name}/settings`、`SettingDefinition::validate_value`）が正で、Admin Studio は保存前の案内として同じ規則を持つ（`utils/pluginSettings.ts`）。誤りが 1 つでもあれば何も保存せず、キーごとの理由を `errors`（`code: invalid_setting`）で返す。宣言のないキーと設定ファイルの値は検査しない（既存の値・自由なキーを壊さない。プラグインが読むときに絞る）。空欄は「未設定」で、宣言した項目の空の値は保存せずキーごと消す。`default` は表示用で保存しない（マニフェストの検査で、自分の検査を通ることだけ確かめる）。
- **色は `is_safe_css_color`**: `color` の値は CSS にそのまま入るので、`#hex`・`rgb()` 系・`var(--名前)`・色名だけを許す（`;` `}` `url(` を含むものは通らない）。

### 10.7 `on-render-page` の入力の軽量化 (`aegis-runtime/src/plugin.rs`, `wasm/instance.rs`)

- **なぜ**: 実 Wasm（公式プラグイン 9 個）で本文のサイズ別に測ると、`on-render-page` の所要時間はほぼ本文に比例し約 10µs/KB（1 プラグインあたり）だった。内訳はホストの JSON 化・Wasm への書き込みより、**ゲスト内の JSON の読み書き**が大きい（`call` が全体の約半分）。本文を連結するだけの広告プラグインでも 64KB で約 380µs かかり、固有の処理がほぼ無いので、ほぼ全部が本文サイズに比例するコストだった。コンテンツの総数は関係なく、リクエストごとのページの大きさに効く。
- **枠（`prepend_content` / `append_content`）**: HTML を足すだけのプラグインが本文を往復させないための、書き込み専用の枠。ホストはプラグインごとに空で渡し、返った分を貯めて**全プラグインのあとで 1 回だけ**結合する。前置きは後のプラグインほど外側、後置きは後のプラグインほど後ろで、`content_html` を直接書き換えていた従来と同じ順になる。**結合を最後にした**ため、本文を読むプラグイン（目次・読了時間）には、ほかのプラグインが足した HTML が見えなくなる（従来は読了時間の文字数に共有ボタンの文字が混ざっていた）。直接書き換える従来の方法も残している（互換）。
- **入力の絞り込み（`capabilities.render_page.input`）**: 重いフィールド（`content_html`・`fields`・`relations`・`items`・`related_articles`・`prev_article`・`next_article`・`comments`）のうち宣言したものだけ渡す。未宣言のものはホストが `mem::take` で預かり（本文をコピーしない）、プラグインには空の値を渡して、返ってきた値を捨てて元に戻す。「渡さなかったものは書き換えられない」を保つため、渡していないキーを返されても反映しない。省略時は全部渡す（互換）。宣言の誤り（書けない名前）は読み込み時に弾く。
- **`content_length`**: 本文を渡さないプラグインが「本文があるか」を調べるための、ホストが計算するバイト数（`official-back-to-top` が使う）。本文の中身を調べる必要が無い判断のためだけに本文を渡さなくて済む。
- **効果**（`plugin_payload_profile`、本文 64KB / 256KB、1 呼び出しの中央値）: 広告 798 → 161µs / 2,899 → 246µs、トップへ戻る 726 → 156µs / 2,496 → 185µs、共有ボタン 852 → 323µs / 2,773 → 376µs、前後の記事 764 → 232µs / 2,593 → 306µs。残りの大半はインスタンス化などの固定費（約 150µs）。
- **しなかったこと**: 本文を読むプラグイン（目次・読了時間・外部リンクなど）の入力 JSON は残るので、その分の読み取りコストは減らない。また、SDK の `PageRenderContext` は本文を含めて全体を返すので、本文を読むプラグインの返送側も軽くならない（変更したキーだけ返せば足りる、というホスト側の仕組み（[5.3.1](plugin_abi_specification.ja.md#531-オブジェクトを返すフックの部分更新)）は既にある）。この残りは結果のキャッシュ（[10.8](#108-on-render-page-の結果のキャッシュ-aegis-runtimesrcwasmresult_cachers)）で補う。

### 10.8 `on-render-page` の結果のキャッシュ (`aegis-runtime/src/wasm/result_cache.rs`)

- **なぜ**: 本文を読むプラグインは、本文を渡す限り本文に比例するコストが残る（64KB で 1 プラグインあたり約 1〜3.5ms）。最終 HTML のキャッシュは [3.7](#37-on-demand-cache-tag-purge-aegis-cachesrccdnrs-aegis-serversrccdnrs) の方針（エッジの Cache-Tag）と重なり、無効化の条件（記事・関連記事・コメント・サイト設定・テーマ・プラグインの設定と順序・同意バナーなど）が多すぎるので採らず、**プラグイン 1 回の呼び出し**の結果を覚える。
- **覚えてよい呼び出しを実行時に判定する（宣言は要らない）**: Wasm のプラグインがホストの外の状態に触れる経路は、ホスト API の `kv_get` / `kv_set` / `http_fetch` / `config_get` だけ（時計・乱数・WASI は無く、インスタンスも呼び出しごとに新しい）。そこで呼び出しごとに、`kv_*` / `http_fetch` を呼ばず、`config_get` で読んだ設定値（キーと値）を記録できていれば「出力は入力の JSON と読んだ設定値だけで決まる」とみなして覚える。マニフェストの宣言にしなかったのは、宣言を誤るとほかのページの結果を返す欠陥になり、判定を実行時にすれば誤りようがないため。覚えた結果を返すときは `host.log` が出ない（開発サーバーの `call_hook_raw` はキャッシュを通らない）。
- **キー**: プラグイン名・版・Wasm バイナリの SHA-256・入力 JSON（`render_page.input` で絞ったあと。前のプラグインが足した `extra_head` なども入る）を、各要素に長さを付けて連結した SHA-256。Wasm を差し替えれば別のプラグインになる。ハッシュは暗号学的なものにして、本文を細工して別のページの結果に当てることを許さない。
- **設定値の追従**: 設定は実行中に変わる（`PUT /api/v1/plugins/{name}/settings` はインスタンスを作り直さない）ので、覚えるときに読んだ設定値も一緒に覚え、使う前に今の値と比べる。違えば使わず、Wasm を呼び直して覚え直す。プラグインが読む設定のキーを列挙する必要は無い。
- **覚えるのは変わったキーだけ**: 出力の全体（本文を返すプラグインは本文ほど大きい）ではなく、入力から変わったトップレベルのキーだけ（枠・`extra_css`・`extra_head` など。数百バイト〜数 KB）。使うときは、変わるキーの重いフィールドだけを `ctx` に残して JSON との往復を小さくする。
- **入れ替え**: 全プラグインで共有する 1 つのキャッシュを 2 世代にして、若い世代が予算の半分に達したら古い世代を捨てる（使われたものは若い世代へ戻す）。走査をしないので O(1)、メモリは `[runtime].render_cache_mb`（既定 32MiB、0 で無効）に収まる。1 件で予算の 1/4 を超えるものは覚えない。プロセス内だけなので、複数台構成でも各サーバーが自分のものを持つ（共有しないため無効化の連絡が要らない）。
- **効果**（`plugin_payload_profile`、本文 64KB、中央値）: 目次 約 1.4〜3.6ms → 約 0.25ms、読了時間 約 1.5ms → 約 0.15ms、外部リンク 約 1.3ms → 約 0.15ms（256KB では約 3.6〜7ms → 約 0.6〜0.9ms）。残るのは入力の JSON 化・SHA-256・差分の適用で、本文に比例する。測定はノイズが大きい（同じ条件で 1.5 倍ほど揺れる）。
- **同時に直したこと**: `official-reading-time` の `extract_text` / `analyze_text` は、本文の複製・全体の小文字化・平文の文字列の確保・文字ごとの判定をしていた。本文の 1 回の走査（タグ・`<script>`・`<style>` を飛ばしながら平文の区間をそのまま数える）と ASCII の表引きに変え、固有の処理の燃料を約 2.5 分の 1 にした（64KB で 11.5M → 6.8M。旧実装との同値性は乱数の HTML で確かめる）。本文のサイズに比例して消費する燃料は、`[runtime].fuel_per_input_byte`（既定 150）による動的スケール（1MB で +1.5 億 Fuel）で安全に賄われ、長文記事でも燃料切れトラップを起こさず完走する。

---

## 11. Admin Studio の配信

- `aegis-server` は起動時に `admin/dist/index.html` があれば `/admin/` で SPA を配信する（`ServeDir` + `ServeFile` のフォールバック）。`/` はテーマの公開サイト、`/admin` はスラッシュ付きへ 307。Vite の `base: './'` でアセットを相対参照し、`/admin/assets/*` から配信する。フロントエンドを変えたら `npm --prefix admin run build` だけで反映される（サーバーの再コンパイル不要）。
- Admin Studio 側の設計（API の接続先、画面構成、モバイル・レスポンシブ設計、i18n、エディタ）は [admin/README.md の設計メモ](../admin/README.ja.md#-設計メモ)。モバイル環境（幅 900px 以下）では 3 列固定からタブ切り替えペイン（一覧・編集・プレビュー）へ動的に切り替え、ビューポートは動的アドレスバーを考慮した `height: 100dvh` を採用。

---

## 12. 性能の記録

簡易ベンチマーク（4 vCPU・同一マシンから oha・同時 50・記事 50 件）。一覧の N+1 解消・ページング・インデックス・テンプレートのキャッシュの前後:

| 対象                     | 前                             | 後                                 |
| ------------------------ | ------------------------------ | ---------------------------------- |
| トップページ             | 470 req/s（記事 200 件で 118） | 5,100 req/s（記事 200 件で 5,500） |
| 記事ページ               | 8,900                          | 16,000                             |
| プレビュー               | 4,700                          | 7,300                              |
| 一覧 API（50 件/ページ） | 1,100                          | 1,200                              |

- プラグインの呼び出しは単発で 1 回 40〜190µs（うちインスタンス化 10〜20µs。`task bench:plugins`）。遅かったのは同時実行時で、32 並列でスループットが 0.2〜0.5 倍に落ちていた（呼び出しごとの `mmap` / `munmap` のカーネル内の競合）。プールの導入で 32 並列のスループットが 3〜8 倍、`official-code-enhancer` を有効にした記事ページが 2,600 → 4,500 req/s。
- プラグイン 3 つ（描画フックあり）を有効にすると記事ページは約 1,500 req/s（フック 1 回約 1ms）。
- **記事数が増えたとき**（Windows・SQLite・同時 50・Node 製のクライアント。上の表の環境とは別で、絶対値は低い）: 公開版の一覧が公開中の全件を読んでいた間は、記事ページ 1 件が記事 3 件で約 5ms、4,500 件で約 0.8 秒（同時 50 で約 2 req/s）、トップページが約 0.4 秒だった。公開の記録の列と索引で SQL に任せたあとは、記事 5,000 件で記事ページ 約 4.5ms（約 1,100 req/s）・トップ 約 3ms（約 2,300 req/s）、1 万件で記事ページ 約 4〜6ms（約 700〜1,400 req/s）・トップ 約 3ms（約 2,000 req/s）で、件数にほぼ依らない。カテゴリ内の前後は、そのカテゴリで基準より前に 1 件も無い記事だと、索引が無いと全件を端まで読むので、`(content_type, status, category_id, sort_at, content_id)` の索引を足した（1 万件で 18ms → 6ms）。
- AssemblyScript SDK の `escapeJson` / `findStringField` は 1 文字ずつ `+=` で連結していたため入力の大きさの二乗で遅かった（`on_before_save` で約 2〜3.6ms、`official-code-enhancer` と併用すると `on_render_page` が約 13ms）。結果の長さを先に数えて `__new` で 1 回だけ確保し、UTF-16 を直接書き込む方式に変えて、テンプレートの `on-before-save` が 3,600 → 160µs、`on-render-page` が 170 → 46µs（`task bench:plugins`）。区間ごとに `substring` して `Array#join` する方式でも二乗は消えるが、確保の回数がエスケープの数に比例し、Wasmtime 上では AssemblyScript の確保 1 回が重い（同じ処理が V8 の 10〜20 倍。ランタイムを `stub` にしても残る）ため 1.5ms までしか縮まなかった。`blocks_json` は JSON の中の JSON でエスケープが多いので特に効く。

---

## 13. コメント (`aegis-comments`)

- **コメントと商品レビューは表を分け、審査の仕組みを共有する**: レビューには評価（★）の集計、購入者だけ・1 注文 1 件の制約、返信は運営者の 1 段だけ、通知先は運営者、という違いがあり、同じ表にすると（WooCommerce の `comment_type = review` のように）コメントを扱う箇所すべてに分岐が要る。そこで表は `_aegis_comments`（今後 `_aegis_reviews`）に分け、共通部分を `aegis_comments::moderation` に置いた: 承認制の設定（`ModerationConfig` / `PolicyOverrides`。`_aegis_settings` の `<接頭辞>.require_approval` など）、入力の正規化（`normalize_name` / `normalize_email` / `normalize_body`）、NG ワード・リンク数の振り分け（`screen`）、IP ごとの投稿数（`within_rate_limit`。キャッシュのキーの名前空間で分ける）、本文の HTML 化（`body_html`）。状態 `ModerationStatus` は `aegis-core`。レビューは顧客アカウント（EC フェーズ 4）と一緒に作る（購入の確認に要るため）。
- **最初の状態は「厳しい方を採る」**: NG ワード・リンク数 → 承認制（WordPress と同じく、同じ名前とメールアドレスの承認済みコメントがあれば自動承認）→ `check-comment` プラグインの順で、`moderation::stricter` で合わせる。プラグインは承認待ちを公開にできない（スパム判定サービスの誤判定で公開されないように）。プラグインの失敗は承認待ちにする（投稿を失わず、公開もしない）。
- **スパム・ハニーポットにも承認待ちと同じ応答を返す**: 判定の結果をボットに教えない。ハニーポットに掛かった投稿は保存もしない（スパムの一覧を埋めないため）。
- **承認制の設定は投稿のたびに DB から読む**: サイト名（`site.rs`）のようにメモリに持つと、複数のサーバーではイベントバスでの同期が要る。投稿は頻繁でないので、`_aegis_settings` を毎回読めば同期の仕組みが要らない。
- **本文はプレーンテキストで保存し、表示のときにエスケープする**: `body_html` は段落・改行だけの HTML を作る（リンクにしない）。テンプレートでは `body_html | safe`、Admin Studio は本文をテキストとして出す。
- **投稿日時はマイクロ秒まで**（ほかの表は秒）: 同じ秒の投稿・返信がスレッドで投稿順に並ぶように（並びは `created_at, id`）。
- **スレッド**: 公開ページは承認済みを古い順に 1 回で読み（上限 1,000 件）、`thread()` で親の直後に子を並べる。親が見えない（承認されていない・削除された）返信はトップレベルに出す。深さは `max_depth` で打ち切って表示する。返信の投稿時は親をたどって深さを確かめる。
- **返信通知の停止トークンは平文で保存する**: 後から送る `comment.replied` のメールにリンクを入れるため（注文確認のトークンと違い、ハッシュでは後から URL を作れない）。できるのは返信通知の停止だけで、Admin Studio の API でも返さない。比較は定数時間。
- **コンテンツごとの受付の切り替えは `_aegis_settings` に置く**（`comments.closed.<種類>.<ID>` = `true`。行が無ければ受付中）: コンテンツの表はスキーマごとに動的で、全ダイアレクトに列を足す移行も要るため、承認制の設定と同じ表を使った。`CommentService::target` がページ表示・投稿のたびに `list_settings` で読む（表が小さいので 1 回の軽い問い合わせ。複数のサーバーでもすぐ効く）。コンテンツを削除するときに行も消す（`delete_for_content`）。
- **重複の検出は DB の完全一致**（`has_duplicate_comment`: 種類・コンテンツ・本文が同じで、メールアドレスか IP アドレスが同じ。ゴミ箱は除く）。ボット（ハニーポット）は先に捨て、IP ごとの投稿数の判定の後に見る（探りを数えるため）。判定の結果（`409`）は本人の投稿にしか影響しないので、スパム判定の隠し方（承認待ちと同じ応答）とは違い理由を返す。
- **承認の通知は希望した人だけ**: メールアドレスは誰でも他人のものを入力できるので、`notify_replies`（フォームのチェックボックス。停止リンクのトークン付き）を選んだ人だけに `comment.approved` を送る。承認待ち・スパムからの承認だけが対象（ゴミ箱の復元・承認を待たない公開・運営者の返信は送らない）。
- **アバターは URL を作るだけ**（`CommentsConfig::avatar_url`）: Gravatar（SHA-256）の URL を `PublicComment.avatar_url` に入れ、画像は読者のブラウザが取得する。サーバーは外部に接続しない。既定は `none`。
- **コンテンツの削除でコメントも消す**: 外部キーは使わず、`delete_content` のハンドラで `delete_content_comments` を呼ぶ（コンテンツの表はスキーマごとに動的なため）。
- **MySQL の索引**: utf8mb4 の索引は 3,072 バイトまでなので、`VARCHAR(255)` の列は 1 つの索引に 3 つまで（`idx_aegis_comments_content` は `content_id, status, created_at`）。
- **テンプレート**: 公開ページの `PageRenderContext.comments`（`CommentSection`）は `skip_serializing_if` で、コメントを受け付けないページには出ない。プラグインの `on-render-page` は返したキーだけを上書きするので、SDK の `PageRenderContext` に `comments` が無くても消えない。`items` は MiniJinja の辞書のメソッド名と重なるため、テンプレートでは `comments["items"]` で参照する。
- 結合テストは `aegis-comments/src/tests.rs`（サービス）、`aegis-server/src/handlers/comments_tests.rs`（ルーター経由）、`aegis-db/tests/comments_integration.rs`（SQLite と、コンテナがあれば PostgreSQL / MySQL）。

---

## 14. 掲示板 (`aegis-forum`)

- **記事・コメントとは別の表**（`_aegis_forum_categories` / `_aegis_forum_threads` / `_aegis_forum_posts`、`aegis_db::ForumStorage`）。スレッドの最終投稿日時・レス数・ロックなど掲示板だけの列と索引が要り、記事の描画の経路（`on-render-page` などのフック）も通さないため。
- **専用の DB に分けられる（`[forum].database_url`）**: 投稿が集中したときの SQLite の書き込みロックや PostgreSQL / MySQL の接続数が、本体（記事・EC・セッション）に響かないように。分けた場合は `ForumService` にだけ別の `DatabaseAdapter` を渡し、起動時と `aegis-server migrate` でその DB に表を作る。省略時は本体の DB を共有する。
- **ページ送りはキーセット方式**: スレッドは `(is_pinned DESC, last_post_at DESC, id DESC)`、レスは `post_number > ?`。`OFFSET` だと後ろのページほど遅くなるため。
- **レス番号はスレッドごとの連番**で、レスの削除は論理削除（`is_deleted`。番号と「>>N」の参照を崩さない）。スレッドの削除は物理削除。`auto_lock_post_count` に達したら自動でロックする。
- 連投の制限は `CacheBackend` で IP・ユーザーごとに数える。監査ログは `forum.*`。
- 結合テストは `aegis-forum/src/tests.rs`（サービス）、`aegis-server/src/handlers/forum_tests.rs`（ルーター経由。専用 DB への分離も確かめる）。

## 15. サイト内検索 (`aegis-search`) とアクセス解析 (`aegis-analytics`)

- **Cargo の feature で切り離す**: `aegis-server` の feature `search` / `analytics`（どちらも既定で有効）。無効でビルドすると、設定の項目・ルート・`AppState` のフィールドごと無くなる（`cargo check -p aegis-server --no-default-features`）。どちらのクレートも HTTP に依存しない。
- **検索の索引は tantivy、正は DB**: 索引は作り直せるものとして扱い、起動時に公開中の版から作り直す。形式が読めないディレクトリは消して作り直し、使えない（別のプロセスが使っている）ときはメモリの索引にする。
- **日本語は辞書なしの 2 文字分割**: 形態素解析の辞書（数十 MB）を持たずに済み、新語・固有名詞も漏れない。索引には 1 文字のトークンも同じ位置に入れて 1 文字の検索に応え、検索語は 2 文字のトークンのフレーズ（位置の差を索引と揃える）で探して「東京都」が「京都」に一致しないようにする。
- **索引の更新はイベントバス**: コンテンツの変更（作成・更新・削除・予約公開・予約非公開）で `search.content` を流し、各サーバーが DB から公開中の版を読み直す。書き込みは 1 つずつ（tokio の Mutex）で、読み直しは順番が来てから行うので、作り直しと個別の更新が重なっても新しい方が残る。Redis への再接続（`Resync`）では作り直す。
- **アクセス解析は個々のアクセスを残さない**: 訪問者の見分けは日ごとの秘密の値（キャッシュにだけ置く）を混ぜたハッシュで、重複の判定もキャッシュの `increment`（TTL 2 日）で行う。DB（`_aegis_analytics`、`aegis_db::AnalyticsStorage`）には日 × 切り口（サイト・ページ・参照元・端末）× 値の数だけを、メモリで溜めて一定間隔と終了時にまとめて加算する（方言ごとの UPSERT）。

## 16. 問い合わせフォーム (`aegis-contact`)

- **項目は設定ファイルで決める**（`[[contact.forms]]`）: サーバー側の検査の基準（必須・長さ・種類・選択肢）が 1 か所に決まり、編集者が記事ごとに項目を変えて検査の抜けを作ることがない。本文のブロック `core/contact-form` はフォームの名前だけを持ち、描画のたびに設定から HTML を作る（プラグインのブロックと同じ「トップレベルのブロックを先に描く」経路）。
- **JavaScript なしで動く**: 普通の HTML のフォームを `POST /contact/{form}` に送り、成功は `303` で `?sent=1` へ（PRG）、入力の誤りは同じページを `400` で返して値と誤りを出す。入力を含むページは `Cache-Control: private, no-store`。
- **スパム対策はコメントと共有**（`aegis_comments::moderation` の IP ごとの数・リンク数・メールアドレスの検査）。ボット除けの見えない欄に値があれば、成功と同じ応答で何も保存しない。スパムと判定したものは保存するが通知しない（受信箱のスパムで確かめられる）。
- **CAPTCHA は任意で、提供元を抽象化する**（`aegis-captcha`、共通の `[captcha]` の `targets` でかける送信先を選ぶ）: Turnstile・hCaptcha・reCAPTCHA は「ウィジェットがトークンの欄を足す → `secret` とトークンを `siteverify` に `POST` → `success`」で同じなので、`provider` が決めるのは URL・スクリプト・class・欄の名前の既定値だけ（`custom` なら全部書く）。**fail-closed が既定**（検証サービスに届かない・読めない → `503`。`fail_open = true` で通すが、サービスが「違う」と答えたものは通さない）。検証は見えない欄・入力の検査の後、IP ごとの数を数える前に行い、ボットに IP の枠を使い切られないようにする。JSON の API も同じ検査を受ける（API にだけ検査を省くとそこが抜け道になるため。API 向けのトークン取得は用意しない）。ウィジェットが読み込む提供元のホストは、公開ページの CSP の `script-src` / `frame-src` / `connect-src` / `style-src` に自動で足す（`with_captcha_sources`）。`secret` は `env:` で環境変数から読み、設定の出力には含めない。
- **表は `_aegis_contact_messages`**（`aegis_db::ContactStorage`）。入力はフォームの項目の順に `[{name, label, value}]` の JSON で残し（後から設定の項目を変えても、届いた時点の表示名で読める）、一覧用に名前・メールアドレス・件名を列に持つ。保存期間はサービスが 1 日に 1 回消す。

## 17. バックアップとリストア (`aegis-backup`)

- **独立クレートと feature フラグ（`feature = "backup"`）**:
    - `aegis-db`（全システムテーブル・動的コンテンツテーブル）と `aegis-storage`（アップロードファイル群）の上位オーケストレーション層として `crates/aegis-backup` に分離。`aegis-server` ではオプショナルな feature（既定有効）として切り離し可能（`cargo check -p aegis-server --no-default-features` で最小限のフットプリントを維持）。
    - CLI コマンド `aegis-server dump`（バックアップ生成）および `aegis-server restore`（復元・整合性検証）として利用可能。
- **異種 DB 間のポータビリティ（ダイアレクト非依存の JSON 表現）**:
    - 特定 DB のバイナリダンプ（`pg_dump` や SQLite ファイルコピー）ではなく、各ドメインモデル（`ContentRecord`, `ContentVersionRecord`, `UserRecord`, `OrderRecord` 等）の構造化 JSON としてエクスポートする。これにより、「開発環境の SQLite から dump したアーカイブを、本番環境の PostgreSQL や MySQL へそのまま restore する」クロス DB マイグレーションを完全サポート。
- **コンテンツ版履歴と公開ポインターの完全保持**:
    - コンテンツごとに最新作業版（`record`）、編集履歴スナップショット（`versions`、リビジョン昇順）、および公開版ポインター（`published_version_index`）をバンドルして保存。復元時も `insert_content_with_versions` を通じて作業版と公開スナップショットの分離関係をそのまま再現する。
- **整合性・改ざん防止の事前検証（Fail-Safe）**:
    - アーカイブ（ZIP）のルートに `manifest.json`（フォーマットバージョン `format_version: 1`、CMS バージョン、テーブル一覧・件数、ストレージオブジェクト一覧、および全ファイルの SHA-256 チェックサム）を記録。
    - リストア時は、データベースやストレージへの書き込みを一切行う前に、ZIP 内の全エントリのパス安全性（ZipSlip・パストラバーサル防止）と SHA-256 ハッシュを完全検証し、不整合や破損・改ざんがあれば変更を 1 つも適用せずに拒否する。`--verify-only` オプションで復元せずに検証のみを実行することも可能。
- **スキーマに合わないカスタムフィールドは、警告を出して落とす**:
    - コンテンツのカスタムフィールド（YAML のスキーマで宣言した列）は、復元先の**今のスキーマ**に合わせて入れる。バックアップにあって今のスキーマに無いフィールド、値が型に合わないフィールド（数値の列に文字列など）は、復元を止めずに**落として**、`RestoreSummary.warnings` に積む（CLI は標準エラーに `Warning: ...` と出す）。警告はレコードごとではなく、コンテンツタイプ・フィールド・理由ごとに 1 件で、落としたレコード数を添える。
    - 今のスキーマに無いコンテンツタイプのレコードは、タイプごとまとめて飛ばし、警告に出す。
    - 落とすのはカスタムフィールドだけ。標準の列（タイトル・本文・公開日時など）と、システムテーブルの記録は、これまでどおり合わなければエラーにする。また、復元先で `required` になったフィールドがバックアップに無いときは、DB が NOT NULL で断るので、警告ではなくエラーのままになる。
    - コンテンツの版履歴のスナップショット（`versions[].snapshot_json`）は、保存された JSON のまま戻す（フィールドの検査はしない）。
- **復元の順序（表の更新 → データ）**:
    - `aegis-server restore` は、(1) システムテーブルの手順（[versioning.md の 6](versioning.ja.md#6-テーブル定義の更新方針)）を、DB に接続した時点で適用し、(2) データを入れる**前に**、`[paths].schemas_dir` の**今の** YAML スキーマで、コンテンツの表を作る・足りない列を `ALTER TABLE ... ADD COLUMN` で足し（`run_migrations`）、(3) そのあとでデータを入れる。そのため、スキーマに足した新しいカスタム列には、復元したレコードの値がそのまま入る。
    - (2) は列を足すだけで消さない。スキーマから消した列は DB に残り、その値は (3) で警告つきで落とされる。
    - (2) は `--no-database` のときは行わない（表の更新もデータの復元もしない）。
    - **旧いスキーマで取ったバックアップを、新しいスキーマに復元するときは、復元の前に `schemas_dir` を新しいスキーマに置き換えておく**（復元は、バックアップに入っているスキーマではなく、今の `schemas_dir` を読む）。
- **安全な衝突制御（`--overwrite`）**:
    - 既定（`overwrite = false`）では、既存のユーザーやコンテンツ、設定などの ID/キーが衝突した場合にバリデーションエラーとして処理を停止し、誤操作による既存データの破壊を防止する。`--overwrite` を指定した場合のみ、既存レコードを置換して復元する。
- **書き込み前の検査**（`crates/aegis-backup/src/restore/preflight.rs`）:
    - 全エントリを読み、ID・キーの衝突、一意の値、ストレージのキーを確かめてから書き始める。一意の値は、書き込みの順に「置き換えるレコードが手放し、取り直す」形でたどるので、先のレコードが空けた値は後のレコードが使える。
    - コンテンツの表の制約は、スキーマではなく**復元先の実際の列**（`DatabaseAdapter::content_columns`）を読む。`ALTER TABLE ADD COLUMN` で足した列には NOT NULL や UNIQUE が付かないので、スキーマから推測すると、入るはずの復元を断ってしまう。
    - 復元の節を足すとき（新しいテーブル）は、`restore.rs` の書き込みと一緒に `preflight.rs` の検査も足す。
    - 復元全体を 1 つのトランザクションにはしていない（書き込みはアダプタのメソッドごと、ストレージは DB の外）。検査で分からない失敗は、止まった場所と復旧の手順を返す（[backup-restore.ja.md](backup-restore.ja.md)）。システムテーブルの文字数の上限と、大文字小文字を区別しない MySQL の照合順序による衝突は、検査していない。

## 18. テーマ開発サーバー (`aegis-server theme dev`)

- `crates/aegis-server/src/theme_dev.rs`。`ThemeEngine`（`with_template_reload(true)`）だけで描画し、DB・プラグイン・認証・`AppState` を使わない。DB なしで動くので、`Commands::Theme` は設定の検証や接続の前に処理する。
- サンプルは `PageRenderContext::default()` ← テンプレートごとの既定 ← `samples/<名前>.json` の順に最上位のキーで重ねて作る（`PageRenderContext` の文字列項目は `serde(default)` でないので、必ずデフォルト値から始める）。
- 自動リロードは、ファイルの更新時刻・大きさ・数を 300ms ごとに調べて版を上げ、ページ側が `GET /__dev/version?since=N` を長ポーリングして（25 秒）、版が変わったら `location.reload()` する。追加の依存（ファイル監視・WebSocket・SSE）は使わない。`tokio::sync::watch` の `changed()` は受信側ごとの「見た」状態に左右されるので、ハンドラーでは `wait_for(|v| *v != since)` で現在の版を直接比べる。
- 描画に失敗したときは 500 で理由のページを返し、そのページにもリロードのスクリプトを入れて、直して保存すれば戻るようにする。
- 既定は `127.0.0.1` のみ。CORS は付けない（UI は Vite のプロキシ経由を想定）。
- **診断**: `ThemeEngine::render_diagnosed` が `RenderDiagnostic { message, template, line }` を返す（`render` は文字列のまま）。`include`・`extends` 先の描画時のエラーは外側のエラーに包まれるので、`source()` の連鎖をたどって一番内側の（行を持つ）minijinja のエラーの場所を採る。
- **ファイル API と保護**: `theme.json` と `templates/`・`samples/`・`assets/` の下のテキストファイルだけを、`is_editable_path`（`Component::Normal` のみ・隠しファイル不可・拡張子の許可リスト）と `resolve_editable`（いちばん近い既存のフォルダーを実体にして、テーマのフォルダーの外へのシンボリックリンクを拒否。作成後にもう一度確かめる）で扱う。保存（`PUT`）に加え、削除（`DELETE`）と改名（`POST /__dev/api/rename`）に対応（`theme.json` は保護のため削除・改名不可）。`guard` ミドルウェアが、ループバックで待ち受けているときの `Host` の検査（DNS リバインディング）と、読み出し以外への `x-aegis-dev` ヘッダーの要求（カスタムヘッダーはほかのサイトのページから CORS の事前確認なしに付けられない）を行う。ループバック以外で待ち受けているときは、書き込み API を 403 にする。
- **未保存のプレビュー**: `POST /__dev/api/render` は、共有のエンジンに触らず、リクエストごとに新しい `ThemeEngine` を作って `register_template`（動的な登録は、テーマのファイルより先に探される）で上書きし、サンプルは `load_samples_with` に名前 → JSON の上書きを渡して描画する。

### 18.1 Theme Builder (`theme-builder/`)

- React 19 + Vite + CodeMirror 6（`@codemirror/lang-jinja`）。`admin/` とは別のアプリ（別の `package.json`・CI のジョブ）で、`admin/` のコンポーネントは共有していない（Admin Studio の `i18n`・Storybook も入れていない。文言は日本語のみ）。Vite の開発サーバー（`:5174`）が `/__dev`・`/preview`・`/theme`・`/themes` を `:8090`（`THEME_DEV_URL`）へ中継する。`Host` を変えないので、開発サーバーの `Host` 検査を通る。
- 画面の挙動に関わる処理は、UI から切り離した純粋なモジュールに置いてユニットテストする: `buffers.ts`（開いているファイル・未保存・ディスクの変更との衝突の reducer）、`previewDoc.ts`（未保存の内容から描画の要求とプレビューの `srcdoc` を作る）、`eol.ts`（改行の検出）。
- プレビューの `iframe` は `sandbox="allow-scripts allow-forms allow-popups"`（`allow-same-origin` なし）で、`srcdoc` に未保存の CSS（`<style data-unsaved>`、`</style` は無害化）とリンクのクリックを止めるスクリプトを足す。
- 外のエディターでの変更は、`/__dev/version` の長ポーリングで受け取り、編集していないファイルは読み込み直し、編集中のファイルは `conflict` を立てて通知する。
- E2E は `theme-builder/e2e/`（Playwright。`start-servers.mjs` が専用ポートで開発サーバーと Vite を起動し、`fixtures/e2e-theme` のコピーを配る）。CI のジョブ `theme-builder-e2e`、手元では `task test:e2e:theme-builder`。
- CodeMirror は、行の区切りを `EditorState.lineSeparator`（ファイルの LF / CRLF）に合わせ、内容を `sliceDoc()` で取る。既定の `doc.toString()` は常に `\n` なので、CRLF のファイルを開いただけで「編集した」ことになり、保存すると改行が変わってしまう。

### 18.2 プラグイン開発環境 (Plugin Dev Server)

- **`aegis-server plugin dev <dir>`**（または `task dev:plugin -- <dir>`）:
    - データベース・ログイン・実コンテンツを必要とせず、プラグイン単体（plugin.manifest.json と plugin.wasm）を即時テスト・デバッグするための開発用サーバー（ポート 8091）。
    - Wasmtime 上で各フックを完全なメモリ分離環境で実行し、戻り値、CPU 命令数（Fuel）、ミリ秒単位の実行時間、プラグインが出力したログ（log_info! 等）をリアルタイムに収集して返却（POST /__dev/api/invoke）。
    - モックホストサービス（DevHostServices）により、プラグインが要求する外部 HTTP リクエスト（http_fetch）のモック応答定義と送信履歴キャプチャ、および KVS（kv_get / kv_set）の状態追跡と差分記録を提供。
    -     heme_dev と同様のセキュリティ防御を適用（ループバック限定時の Host ヘッダー検査、ミューテーション操作における x-aegis-dev ヘッダー必須化と `Origin` が開発サーバー自身であることの確認、CORS の不許可、ループバック以外でのファイル書き込み・ビルドの拒否、ディレクトリ脱出を防ぐパストラバーサル防止）。
    - GET /__dev/version のロングポーリングにより、Wasm やマニフェストの再コンパイル・変更を検知してクライアントに自動通知。

## 19. 多言語対応の方針

### 19.1 API レスポンスのエラーメッセージ（英語のみ）

**ルール: REST API のレスポンスに入るエラーメッセージ（JSON の `error` など、サーバーが返す文字列）は英語を標準とし、多言語対応しない。**

- **理由**: クライアント・プラグイン・監視は、メッセージの文字列ではなく HTTP ステータスと機械可読な値（`code` など）で判断する。メッセージを言語ごとに持つと、翻訳の保守が増え、同じエラーがログ・監査ログ・サポートで言語によって検索できなくなる。
- **守ること**: エラーを足すときは英語のメッセージだけを書く。`locale` の設定でエラーメッセージを切り替えない。クライアントが言語ごとの文言を出したいときは、`code` など機械可読な値で自分の側で訳す（問い合わせフォームの入力の誤りの `code` がその例。[contact.md](contact.ja.md)）。
- **範囲**: このルールの対象は **API が返すエラーメッセージ**。Admin Studio がその文字列をそのまま画面に出すことがあり、その場合は英語のまま表示される（画面の文言は Admin Studio 自身の i18n で多言語。[admin/README.md](../admin/README.ja.md)）。訪問者の画面に出す文言は次の [19.2](#192-公開サイトの表示言語themelocale) のとおり多言語対応する。

### 19.2 公開サイトの表示言語（`[theme].locale`）

訪問者に見せる文言（組み込みのテンプレート・コメント欄・ショップのカートのスクリプト・メンテナンスページ・`<html lang>`）は `[theme].locale`（`en` / `ja`、既定 `en`）の言語で出す。

- **カタログは Rust**（`aegis-theme/src/messages.rs`）: `(キー, en, ja)` の表。テンプレートは関数 `t("キー", n=件数, 名前=値)` で引く（`ThemeEngine::with_locale`）。テンプレートの外（`app.rs` のメンテナンスページなど）は `aegis_theme::messages::translate`。
- **テーマは自分の文言を持つ**（`locales/<言語>.json`。[テーマ制作ガイドの 2](theme_authoring_guide.ja.md#2-ディレクトリ構成)）: `t()` は、アクティブなテーマの表示言語のファイル → カタログ → テーマの `en.json` の順に探す（`messages::ThemeMessages`。テンプレートの環境と一緒に読むので、テーマの切り替えと `reload_templates` で読み直される）。カタログは本体の文言だけを持ち、テーマの文言はテーマが持つ（テーマを単独で配れるように）。インストールのときにファイルを検査する（`validate_locales_dir`）。
- **複数形は `キー.one` / `キー.other`**: パラメーター `n` が 1 のとき `.one`、それ以外は `.other`。日本語は両方に同じ文言を書く。
- **差し込む値は HTML エスケープし、結果は安全な文字列で返す**: 文言は信頼できる静的な文字列で、`<strong>{name}</strong>` のようなマークアップを含められる（語順が言語で違っても、強調の位置を文言の側で決められる）。属性（`aria-label`・`placeholder`・`title`・`data-*`）に入れる文言は `"` と `<` を含めない（テストが検査する）。
- **テンプレートのループ変数に `t` を使わない**: 関数 `t` を隠してしまう（掲示板のテンプレートは `thread`）。
- **カートのスクリプトに文言を書かない**: `/shop/cart.js` の前に、サーバーが `window.AEGIS_CART_I18N`（`{ locale, messages }`。`js.` で始まるキー）を置く。独自テーマが `<script src=".../shop/cart.js">` をそのまま使っていても、テーマの変更なしで言語が変わる。API が返したエラーメッセージ（[19.1](#191-api-レスポンスのエラーメッセージ英語のみ)）はそのまま表示する。
- **コメントの投稿スクリプト**は、フォームの `data-msg-*` 属性から文言を読む（スクリプトに言語を書かない）。
- **訳し漏れを検査する**: `aegis-theme/tests/locale_render.rs` が、全テンプレートを分岐ごとに両言語で描画し、(1) 日本語のページに英語の文言が残っていない、(2) カタログの文言が必ずどこかで使われている、(3) テンプレートの `t("...")` のキーがカタログかテーマの `locales/`（言語ごとに同じキーがそろう）にある、を確かめる。テンプレートに文言を足したら、カタログに両言語を足す（足し忘れると、そのキーの名前が画面に出る）。
- **言語を足す**: `LOCALES` と `MESSAGES` の各行に言語の文言を足す。
- **別の設定を持つ機能**: 通知メール（`[notifications].locale`）、問い合わせフォーム（`[contact].locale`）、Admin Studio（画面の言語）は、それぞれの言語の設定に従う。
- **同梱テーマ 5 種のデザイン固有の文言**: ナビゲーションや世界観に合わせた固定文言（`theme.*`）も `messages.rs` に定義され、`[theme].locale` に従って英語・日本語で切り替わる。
- **テーマ開発サーバー（`aegis-server theme dev`）の言語指定**: `--locale <LOCALE>`（`-l`、既定 `en`）で表示言語を指定できる。プレビューの未保存レンダリング API もサーバーのロケール設定を引き継ぐ。

---

## 20. タグ (`aegis-tags`)

- **タグは独立した行で、コンテンツとは結びつきの表でつなぐ**: `_aegis_tags`（id・slug・名前・説明）と `_aegis_content_tags`（`content_type`・`content_id`・`tag_id`）。コンテンツの種類ごとに表やフィールドを足さなくても、記事・固定ページ・商品、これから足す種類にも付けられる。カテゴリ（スキーマの `category_id` リレーション）とは別物で、1 つのコンテンツに複数付けられる。
- **自由入力ではなく管理されたタグ**: 先に作り（名前・slug）、コンテンツには ID で付ける。表記ゆれが起きにくく、`/tags/{slug}` の URL が安定する。名前は大文字小文字を区別せず重複できず、slug は重複できない。slug を省略した更新は今のままにする（名前を直しても URL が変わらない）。
- **外部キーは使わない**（コメントと同じ）: コンテンツの削除は `delete_content` のハンドラが結びつきを消し（`[tags].enabled = false` でも）、タグの削除は `delete_tag` がトランザクションで結びつきごと消す。
- **`set_content_tags` は置き換え**: 結びつきをトランザクションで消して入れ直す。存在しないタグ・上限（`max_per_content`）超えは入れる前に断るので、失敗しても元のタグのまま。
- **MySQL の主キー**: 結びつきの主キー `(content_type, content_id, tag_id)` は `VARCHAR(255)` が 3 つ（3,060 バイト）で、utf8mb4 の上限 3,072 バイトにほぼ収まる。列を足さない。
- **使われている数は一覧のサブクエリ**（`SELECT COUNT(*) FROM _aegis_content_tags WHERE tag_id = t.id`）: 索引 `(tag_id, content_type)` を使う。別名は `use_count`（`usage` は MySQL の予約語）。
- **バックアップ**: `database/tags.json`・`database/content_tags.json`。リストアは slug が別のタグと重なるとエラーにする（上書きの指定でも、別のタグの slug は奪わない）。
- 結合テストは `aegis-tags/src/tests.rs`（サービス）、`aegis-server/src/handlers/tags_tests.rs`（ルーター経由）、`aegis-db/tests/tags_integration.rs`（SQLite と、コンテナがあれば PostgreSQL / MySQL）、`admin/e2e/tags.spec.ts`。
- **公開サイトのタグのページは、公開中のコンテンツを読んでから絞る**（`tags_public.rs`）: `/tags/{slug}` は種類ごとに `list_published_contents_page` で公開版を読み、結びつきの ID で絞って新しい順に並べる（カテゴリの記事一覧と同じ方式。SQL でのページングに移すときは絞り込みも移す）。公開中のコンテンツが付いていないタグは、一覧とサイトマップに出さない。
- **タグは `fields.tags` で渡す**: `PageRenderContext` / `ContentSummary` の型を変えず、既存の `fields` にタグの配列を足す（スキーマに `tags` フィールドがあればそちらを優先）。プラグイン ABI（`on-render-page`）の JSON に項目が増えるだけで、既存のプラグインに影響しない。
- **キャッシュの依存タグ**: タグを表示するページは `tag-<id>` を持つ。タグの変更・削除、付け外しで `purge_tag_pages`（タグのページ・フィード・`/tags`・サイトマップ）とコンテンツ自身のページを消す。

## 21. リダイレクト (`aegis-server/src/redirects.rs`)

- **ページが 404 のときだけ見る**: ミドルウェア（`app::redirect_middleware`）が内側のルーターの応答を見て、`404` のときだけ規則を探す。ハンドラーごとに 404 を作っている（記事・固定ページ・商品・カテゴリ…）ので、各ハンドラーに入れるより 1 か所で済み、**生きているページの URL を規則が奪わない**（後から足しても安全）。通常のリクエストにはコストがかからない。`security_headers_middleware` の内側にあるので、転送のレスポンスにも防御ヘッダーが付く。`GET` / `HEAD` だけが対象。
- **規則は設定の JSON 1 つ**（`_aegis_settings` の `redirects.rules`、最大 2,000 件）: 専用の表（3 つの DB のアダプターとバックアップを足す）は、件数が少ない間は割に合わないので使わない。設定と同じくバックアップに入り、メモリ（`AppState.redirects`、`tokio::sync::RwLock`）に読む。**件数が桁違いに増えるなら表に移す**（保存の窓口は `RedirectTable::load` / `save` と `handlers/redirects.rs` の `mutate` に集約している）。一覧と一致は線形（2,000 件で十分速く、404 のときしか通らない）。
- **書き込みは「複製を変える → DB に保存 → メモリを入れ替える」**: 保存に失敗したらメモリは変わらない。書き込み中は `RwLock` の書き込みを保つので、同じサーバーの書き込みは直列。複数台は最後の書き込みが勝ち（管理者だけが触る量で、`cluster::TOPIC_REDIRECTS` で全台が DB から読み直す）。
- **一致はデコード後のパスで、末尾の `/` は無視**: ブラウザーは非 ASCII を `%XX` で送るので、保存も比較も戻した形にそろえる。`Location` を作るときに `encode_location` で、ASCII 以外・空白・制御文字・引用符・山かっこ・バックスラッシュ・バッククォート・波かっこ・`|`・`^` だけを `%XX` にする（`%` と予約文字はそのまま）。
- **自動の規則は連なりを作らない**（`add_auto`）: 向き先が旧 URL の規則を新 URL に付け替え、新 URL を `from` にしていた規則を消す。手で足すときは、たどって `from` に戻る規則（最大 16 段）を断る。
- **「slug が変わった」は公開版の slug の前後比較で決める**: 訪問者が使う URL は公開版（スナップショット）の slug で、保存しただけでは変わらず、公開（`publish`）か予約公開の時刻で変わる。そのため、保存の前後ではなく、`get_published_content` の slug を保存の前後（`update_content`）と予約公開の前後（`scheduler`）で比べる（`handlers::redirects::live_slug` / `record_slug_change`）。保存の状態（`published` → `published`）で判定すると、公開版が古い slug のまま新しい規則を作ったり、後から公開したときに作り損ねたりする。
- **置けない `from`**: `/`（トップ）、`/api`・管理画面・`/uploads` の下（`reserved_prefixes`）。`from` が `//` や `..` を含むもの、`to` が `//`・`javascript:` などのものも断る（管理者だけが書く値だが、`Location` に入るので）。

## 22. ニュースレター (`aegis-newsletter`)

- **購読者は専用の表**（`_aegis_newsletter_subscribers`）: 件数が増え、メールアドレスやトークンで引くので、設定の JSON（リダイレクトの保存先）ではなく表にした。メールアドレスとトークンに UNIQUE、`(status, created_at)` の索引と、配信の履歴（`_aegis_newsletter_issues`）。ストレージは `aegis_db::NewsletterStorage`（3 つの DB に同じ SQL）で、バックアップに含む。配信の対象は `id` のキーセットで 500 人ずつ読む（`list_active_newsletter_subscribers`）。
- **ダブルオプトインは状態遷移で表す**: `pending`（確認メールを送った日時が `updated_at`）→ `active` → `unsubscribed`。確認リンクの有効期限は `updated_at` からの経過時間で決めるので、期限を管理する列は持たない。停止した人の再登録は `pending` からやり直し、トークンを作り直す（古い確認・停止のリンクは使えなくなる）。
- **申し込みは常に同じ応答**: 登録済み・確認待ち・停止済みを応答から区別できない（アドレスの列挙を防ぐ）。登録済みには何も送らず、確認待ちには 1 分以上あけて送り直す。検査の順は、見えない欄 → アドレスの形 → CAPTCHA → IP ごとの申し込み数（形が誤りのリクエストで検証サービスや IP の枠を使わない。CAPTCHA は IP の枠を数える前なので、ボットに枠を使い切られない）。
- **確認・停止のリンクは `GET` で実行しない**: メールを自動で開くセキュリティソフトやプレビューが、購読の確定や停止を実行してしまうため。`GET` はボタンのあるページを返し、`POST` で実行する。トークンは URL のクエリ（サイト共通の `Referrer-Policy` が別オリジンへの送信を防ぐ）。
- **配信は通知の送信待ちに乗せる**: 購読者 1 人につき 1 件の `NotificationEvent`（`newsletter.issue`）。停止リンクは購読者ごとに違うので、1 つのイベントに複数の宛先を入れない。メールの本文・HTML は通知のテンプレート（Admin Studio で編集できる）で、`aegis-notify` に新しいチャネルや種類の仕組みは足していない。送信待ちが再起動や再試行を担うので、配信の呼び出しは宛先を渡すだけで戻る。
- **二重送信を止める**: 履歴（`get_latest_newsletter_issue`）で送信済みを断り（`force` で解除）、キャッシュの `increment` を鍵にして同じコンテンツの同時送信を断る。履歴は渡し終えたあとに残す（途中で止まったものを「送信済み」にしない）。
- **メールのヘッダー（`List-Unsubscribe`）は付けない**: メールのチャネル（`aegis-notify`）がヘッダーの追加に対応していない。対応するなら `NotificationMessage` にヘッダーを足し、`POST` のワンクリック解除（RFC 8058）を実装する。
- **書き出す CSV は式として読まれない**: 先頭が `= + - @` のアドレスは、登録の時点で受け付けない。
- **掃除**: 確認されないまま 7 日たった `pending` を 1 日に 1 回消す（`spawn_cleanup_task`）。

## 23. Cookie の同意バナー (`aegis-server/src/consent.rs`, `inject.rs`)

- **機能はコアにして、見た目と文言はテーマのテンプレートに置く**: 動き（選択の保存・同意が要るスクリプトの実行・API）は外部ファイル（`/_aegis/consent.js`）で配信するコア機能にした。プラグインの `on-render-page` は `extra_head` にインラインのスクリプトを足すしかなく、CSP の `'unsafe-inline'` が要る。同意は「ほかのプラグインが出す広告・解析」の前提なので、プラグインの有効・無効や実行順にも左右されないほうがよい。一方でバナーの HTML・文言・構造は、テーマが決めたいもの（デザイン・語調）なので、`consent.html`（MiniJinja。組み込みもある）にした。同意のために「プラグインが別のプラグインに依存する」仕組みを足すことも検討したが、同意を守る本体はブラウザー側の規約（下）で、依存の宣言は保証にならないので作らなかった。
- **スクリプトとテンプレートは `data-aegis-consent-*` の属性で結ぶ**: スクリプトは HTML を作らず、`[data-aegis-consent-root]`・`[data-aegis-consent-action]`・`[data-aegis-consent-details]`・`input[data-aegis-consent-category]`・`[data-aegis-consent-reopen]` を探して動かす。テーマはこれを残せば、構造も見た目も自由。「選択する」を持たない 2 ボタンのバナーも、バナーが無いテーマ（何も聞かず、同意が要るものは動かない）も、スクリプトは壊れずに扱う。属性の対応表は Rust のテスト（組み込みのテンプレートとスクリプトが同じ名前を使う）で守る。
- **文言は他の組み込みテンプレートと同じ仕組み**: 組み込みの `consent.html` は `t("consent.*")`（`[theme].locale` の言語。en / ja）を使い、`locale_render` のテストが両言語の描画と未使用の文言を検査する。区分の名前・説明は `t("consent.category." ~ id)` で引き、`[[consent.categories]]` で決めた `label` / `description` があればそれを使う。`[consent]` に独自の言語設定は持たない。
- **表示のしかたは設定、描き分けはテンプレートと CSS**: `layout`（banner / box / modal）・`position`・`backdrop`・`delay_ms` を設定にし、テンプレートには `fields.consent` で渡す。組み込みのテンプレートはそれをクラス（`aegis-consent-layout-*` / `-pos-*` / `-backdrop`）にし、`consent.css` が描き分ける。モーダルのときだけ、スクリプトが Tab のフォーカスを閉じ込める（`config.modal`）。位置は形に合うものだけを検査で通す（`banner` に `top-left` などは書けない）。
- **差し込みは応答のミドルウェア**（`inject::inject_middleware`）: `text/html` の `GET` 応答の最初の `</head>` の前（スクリプト・CSS・設定）と、最後の `</body>` の前（バナーの HTML）に足す。ハンドラーごとに足すと、404 ページ・プラグインやテーマが作るページ・今後増えるページを取りこぼす。API・Admin Studio・アップロード・`/_aegis/` は除く。足す内容が無いとき（機能がすべて無効）は本文を読まずに素通しする。`Content-Length` は消す（hyper が付け直す）。リダイレクトのミドルウェアの内側にあるので、404 ページにも付く。バナーはリクエストごとに描く（小さなテンプレートで、テーマの切り替えがそのまま効く）。描けないとき（テンプレートの誤り）はバナーだけを出さず、ページは返してログに残す。
- **「同意の前に動かさない」は、ブラウザー側の規約で守る**: 同意が要るものは `type="text/plain"`（実行されない）や `data-src`（読み込まれない）で書き、スクリプトが同意を見て実行する。サーバー側（プラグインが出す HTML など）が同意の仕組みを知る必要は無く、バナーのスクリプトが読み込めなくても（広告ブロッカーなど）、バナーが出なくても、失敗は「動かない」側に倒れる。
- **設定は実行しない JSON**（`<script type="application/json">`）: インラインのスクリプトでなければ CSP に当たらない。`<` `>` `&` と行の区切り（U+2028/2029）は `\uXXXX` にして、区分の ID などが `</script>` で自分のタグを閉じられないようにする。見た目と文言はテンプレート側にあるので、スクリプトの設定は動きに要るもの（版・日数・遅れ・モーダルか・区分の ID）だけ。
- **選択の版（`rev`）**: `revision` と区分の ID の並びのハッシュ（FNV-1a。バージョンが変わっても同じ値）。名前・説明・形の変更では聞き直さない。
- **許可の取り消しはページを読み直す**: 動いたスクリプトを止める方法が無いので、取り消した区分があれば `location.reload()`。
- **ブラウザーでの検査**: スクリプトは Storybook（実ブラウザー）に `?raw` で読み込んで動かして確かめる（`admin/src/consent/Consent.stories.tsx`。`fs.allow` で `crates/` を許可）。テストの後始末のため、`AegisConsent.destroy()` がある。テーマ開発サーバーは `consent.html` を文書で包み、組み込みの CSS を付けて表示する（`fields.preview`）。

## 24. お知らせバナー (`aegis-server/src/notices.rs`, `inject.rs`)

- **保存はサイト設定の JSON**（`notices.items`。リダイレクトの規則と同じ「複製 → 保存 → 入れ替え」）: 件数が少なく（20 件まで）、期間で絞るのもメモリー上で足りるので、テーブルは作らない（バックアップ・マイグレーションが増えない）。入力の検査は `NoticeList` に集め、不正な更新は何も変えない。
- **期間はクエリではなく表示のたびに判定**: `start_at` は含み、`end_at` は含まない。時刻は UTC の固定幅の文字列で持つ（画面のローカル時間は `fromDateTimeLocal` で UTC にして送る）。同時に出すのは作成順の先頭 3 件。
- **差し込みは同意バナーと同じミドルウェア**: 表示中のお知らせがあるときだけ、`</head>` の前に CSS とスクリプトを、`<body>` の直後に HTML（テーマの `notices.html`）を足す。`<body>` の検出は属性の引用符の中の `>` と `<bodyguard>` のような別のタグを避ける。
- **閉じた記録は版つきでブラウザーに**: `localStorage` の `{id: rev}`。`rev` は更新時刻なので、編集すると再び出る。サーバーは訪問者を識別しない。スクリプトの属性の対応は Rust のテスト（組み込みのテンプレートとスクリプトが同じ名前を使う）とブラウザーのテスト（`admin/src/consent/Notices.stories.tsx`）で守る。
- **メッセージは HTML にしない**: 1 行のテキストとして出力時にエスケープし、リンクは `/` 始まりか `http(s)://` に限る（`javascript:` と `//host` を断る）。

## 25. 宣言的クエリ (`aegis-schema/src/query.rs`, `aegis-db/src/published_columns.rs`, `aegis-server/src/queries.rs`)

仕様と使い方は [queries.md](queries.ja.md)。ここには、設計判断とその理由だけを置く。

- **読む版は「公開側の列」（副表 `_aegis_published_<type>`）**: 公開ページは公開ポインターのスナップショットを読む。作業版の列を集計すると公開後の編集中の値が出て、スナップショットの JSON を SQL で展開すると DB ごとに手段と索引が違う。そこで、クエリが使う列だけを公開操作と同じトランザクションで写す。公開の記録 `_aegis_content_publications` は全種類で共有の固定の列なので、型ごとの列は副表に持つ。
- **定義が変わったら作り直す（`ADD COLUMN` はしない）**: 副表の列・型・索引・タイムゾーンから `signature` を作り、`_aegis_published_meta` に控える。起動時に控えと違えば `DROP` → `CREATE` → 公開中のスナップショットから埋め直す。「列だけ足す」手順より状態が少なく、誤りようが少ない。副表は派生データなので作り直して失うものが無い。システム表（連番のマイグレーション）ではなく `content_<type>` と同じ「スキーマに基づく起動時の作成」の側に置く。
- **定義が変わる更新は全台停止にする**（手順は [queries.md の 4.2](queries.ja.md#42-定義を変える更新複数台)）: 新旧を同時に動かすには、定義ごとに副表を分け、公開のたびに稼働中のすべての副表へ書く仕組みと、その排他・古い表の掃除が要る。クエリの定義を変える頻度は低く、短い停止で済むので、仕組みは足さない。
- **起動時の表の準備は 1 台ずつ**: コンテンツの表の作成・列の追加（`run_migrations`）と副表の作り直し（`configure_published`）は、`IF NOT EXISTS` があっても同時に実行すると失敗する（PostgreSQL はシステムカタログの一意制約、MySQL は控えの行の重複・デッドロック）。PostgreSQL は `pg_advisory_lock`、MySQL は `GET_LOCK` で直列にする。ロックはプールの外の接続で持つ（接続 1 本の設定でも詰まらず、途中で落ちれば外れる）。
- **SQL は DB に依らない形にした**: 日時は設定のタイムゾーンの現地時刻の文字列にして持ち、`bucket` は `SUBSTR`、条件の値も同じ変換をする。集計は内側で型どおりに計算し、外側で文字列にして読む（MySQL の `ONLY_FULL_GROUP_BY` は `CAST` で包んだ式を `GROUP BY` の式と同じとは見なさない）。`NULL` は型つきでバインドする（PostgreSQL は型の違う `NULL` を列に入れられない）。並べ替えは NULL を最後にそろえ、同順位は一意なキーで決める。**この 2 点は実機の PostgreSQL / MySQL で初めて見つかった**ので、SQL を変えたら 3 つの DB で `aegis-db/tests/declarative_queries_integration.rs` を流す。
- **結果は「ページに依存しない 1 つの一式」としてメモリに持つ**: 条件が固定値だけなので、結果は閲覧者にもページにも依存しない。`[cache]` に置くとページ表示のたびに読み書きが要るので、サーバーのメモリ上の一式（`QueriesSnapshot`）を変更の知らせ（イベントバス）で差し替える。テーマはグローバル変数 `queries`（動的なオブジェクト）で読むので、環境を作り直さず、`PageRenderContext` にも載せない（そうすると約 75 か所の構造体リテラルに触る）。再計算は `cdn::purge_content`（コンテンツの変更が必ず通る場所）から知らせる。
- **プラグインへは宣言した名前の分だけ**: `PluginSupervisor::apply_render_page` が、プラグインごとに `capabilities.render_page.queries` の名前だけを `ctx.queries` に入れ、呼び出しのあとで空に戻す。プラグインは読むだけで、書き換えは反映されず次のプラグインにも見えない。
- **復元後は副表をリセットする**: 副表はバックアップに含めない派生データで、復元は公開の記録だけを書く。定義が同じだと `signature` が一致して古いまま残るので、`task restore` は復元の後に強制の作り直し（`rebuild_published_columns`）をする。クエリの定義は復元の前に検証して、誤りがあればデータを書き換える前に止める。`task migrate` は通常の用意（`configure_published_columns`。定義が同じなら何もしない）。
- **`theme dev` は `samples/queries.json` を読む**: DB を使わないためクエリは実行せず、テーマの `samples/queries.json`（クエリ名 → 結果の配列）を `queries` に入れる（`--init-queries` で定義とスキーマから雛形を生成）。サイトの DB やサーバーへつなぐ方式は、設定が増えるうえ空・0 件・長い文字列などの確認を作りにくいため採らない。
