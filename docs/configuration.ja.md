[← ドキュメント一覧に戻る](README.ja.md)

[English](configuration.ja.md) | **日本語**

# AegisCMS 設定リファレンス (Configuration Reference)

AegisCMS コアサーバー (`aegis-server`) の設定ファイル (`config/*.toml`) で指定できる項目の一覧です。
設定値の定義元は [`crates/aegis-server/src/config.rs`](../crates/aegis-server/src/config.rs) の `AegisConfig` です。各セクションの型はそれを使うクレートの `config` モジュールにあります（例: `[database]` は `aegis-db`、`[storage]` は `aegis-storage`、`[commerce]` は `aegis-commerce`）。

---

## 1. 設定ファイルの読み込み

### 1.1 読み込むファイルの決定

| 優先度 | 指定方法                   | 例                                           |
| ------ | -------------------------- | -------------------------------------------- |
| 1      | CLI 引数 `-c` / `--config` | `aegis-server --config config/prod.toml run` |
| 2      | 環境変数 `AEGIS_CONFIG`    | `AEGIS_CONFIG=/app/config/docker.toml`       |
| 3      | 既定値                     | `config/default.toml`                        |

同梱の設定ファイル:

- [`config/default.toml`](../config/default.toml): ローカル開発用
- [`config/docker.toml`](../config/docker.toml): コンテナ用 (`Dockerfile` が `AEGIS_CONFIG` に設定)

### 1.2 CLI / 環境変数によるオーバーライド

`run` サブコマンドに限り、以下で `[server]` の値を上書きできます。

| CLI 引数              | 環境変数 | 上書き対象    |
| --------------------- | -------- | ------------- |
| `-p`, `--port <PORT>` | `PORT`   | `server.port` |
| `-H`, `--host <HOST>` | `HOST`   | `server.host` |

ログレベルは標準の `RUST_LOG` 環境変数で制御します（未指定時: `info,aegis_server=debug,tower_http=debug`）。

### 1.3 パース時の注意事項

- **すべてのセクション・項目は省略可能**です。省略した項目には下表の既定値が使われます。
    - 例: `[server]` に `port = 9000` だけを書いた場合、`host` は既定値の `"127.0.0.1"` になります。
- **ファイルが存在しない場合**は警告ログ (`Config file ... not found`) を出して、組み込みの既定値で起動します。
- **`"env:NAME"` は、読み込み時に環境変数 `NAME` の値に置き換わります**。ファイル内のすべての文字列値で使えます（配列の要素も対象。テーブルのキーは対象外）。例: `port = "env:PORT"`、`url = "env:DATABASE_URL"`。シークレットを設定ファイルに書かないために使います。
    - 環境変数が**未設定**のときは、エラーにせず警告ログを出し、その項目を書かなかったものとして既定値にします（配列の要素は取り除きます）。空文字列で設定されている場合は、その空文字列を使います。
    - 環境変数の値は文字列なので、既定値が数値・真偽値の項目は、その型に変換します（真偽値は `true` / `false`）。変換できないときは警告を出して既定値にします。
    - 値そのものはログに出しません。`env:` で始まる値をそのまま使いたい場合は、対応していません。
- **ファイルの読み込みやパースに失敗した場合**（型の誤り、未知の `backend` 値など）は、エラーメッセージを表示して起動を中止します（終了コード 1）。
- バックエンド種別（`backend`）は TOML 上では下表に記載した値のみ受け付けます（大文字・小文字も区別）。`"r2"` や `"minio"` などの別名は使えません。

---

## 2. 設定項目一覧

### 2.1 `[server]` — HTTP サーバー

| キー           | 型            | 既定値        | 説明                                                                                                                                                                                                                                                                                                                                                  |
| -------------- | ------------- | ------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `host`         | string        | `"127.0.0.1"` | リッスンするアドレス。コンテナでは `"0.0.0.0"` を指定                                                                                                                                                                                                                                                                                                 |
| `port`         | integer (u16) | `8080`        | リッスンするポート                                                                                                                                                                                                                                                                                                                                    |
| `base_path`    | string        | `""`          | サブパス配下で公開する場合のパス（例: `"/cms"`）。空ならルート `/` で公開。使える文字は英数字と `- . _ ~`（不正な値はサーバーが起動しない）。[4.2](#42-サブパスで公開する) を参照                                                                                                                                                                     |
| `admin_path`   | string        | `"/admin"`    | Admin Studio を配信するパス。1 階層だけで、使える文字は `base_path` と同じ。公開サイト・API のパス（`/api`、`/uploads`、`/theme`、`/articles` など）とは重ねられない（不正な値はサーバーが起動しない）。[4.6](#46-使っている-cms-を特定されにくくする) を参照                                                                                         |
| `namespace`    | string        | `"cms"`       | 公開ページに出る識別子（CSS のクラス名・`id`・`data-*` 属性・Cookie と localStorage のキー・JS のグローバル名・`/_<namespace>/` の配信パス）の接頭辞。英小文字で始まり、英小文字と数字だけの 16 文字以内（不正な値はサーバーが起動しない）。`admin_path` と `/_<namespace>` を同じにはできない。[4.6](#46-使っている-cms-を特定されにくくする) を参照 |
| `cors_origins` | string の配列 | `[]`          | 別のオリジンから認証つきの API を呼ぶことを許すオリジン（例: `["https://admin.example.com"]`）。既定（空）は、公開の読み取りだけ全オリジン（`*`）で、認証が要る API・書き込みは同一オリジンだけ。`"*"` で前の動き（全オリジンに全メソッド）。不正な値はサーバーが起動しない。[4.3.1](#431-corsserver-cors_origins) を参照                             |

### 2.2 `[database]` — データベース

| キー              | 型                                      | 既定値                         | 説明                   |
| ----------------- | --------------------------------------- | ------------------------------ | ---------------------- |
| `backend`         | `"sqlite"` \| `"postgres"` \| `"mysql"` | `"sqlite"`                     | 使用する RDBMS         |
| `url`             | string                                  | `"sqlite://aegis.db?mode=rwc"` | 接続 URL               |
| `max_connections` | integer (u32)                           | `10`                           | 接続プールの最大接続数 |

`backend` が `"sqlite"`（既定値）の場合は、`url` のスキームから実際のバックエンドが推論されます。

SQLite のファイルは WAL モード（`journal_mode = WAL`、`synchronous = NORMAL`）で開きます。読み込みが書き込みを待たず、コミットごとのディスク同期も減ります（監査ログのようにリクエストのたびに書く処理が詰まりにくい）。DB ファイルの横に `<名前>-wal` / `<名前>-shm` ができるので、バックアップやボリュームでは 3 つをまとめて扱ってください。WAL は NFS などのネットワークファイルシステムでは使えないため、DB はローカルのディスク（コンテナならボリューム）に置きます。

| `url` のスキーム               | 推論されるバックエンド |
| ------------------------------ | ---------------------- |
| `postgres://`, `postgresql://` | PostgreSQL             |
| `mysql://`, `mariadb://`       | MySQL                  |
| それ以外                       | SQLite                 |

```toml
[database]
url = "postgres://user:password@localhost:5432/aegis"  # backend を省略しても postgres になる
max_connections = 10
```

### 2.3 `[storage]` — アセットストレージ

| キー            | 型                  | 既定値    | 説明                                                                                                                                                                  |
| --------------- | ------------------- | --------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `backend`       | `"local"` \| `"s3"` | `"local"` | アップロードファイルの保存先                                                                                                                                          |
| `max_upload_mb` | integer (u64)       | `10`      | アップロード 1 回あたりの最大サイズ（MB）。超過すると `413 Payload Too Large`。リバースプロキシを置く場合はその上限（nginx の `client_max_body_size` など）も合わせる |

#### `[storage.local]` — ローカルディスク

`backend = "local"` のとき使用されます。サーバー起動時に `upload_dir` が作成され、`public_url_prefix` のパスで静的配信されます。

| キー                | 型     | 既定値           | 説明                                              |
| ------------------- | ------ | ---------------- | ------------------------------------------------- |
| `upload_dir`        | path   | `"data/uploads"` | 保存先ディレクトリ                                |
| `public_url_prefix` | string | `"/uploads"`     | 配信 URL のプレフィックス（ルーティングにも使用） |

#### `[storage.s3]` — S3 互換オブジェクトストレージ

`backend = "s3"` のとき使用されます。AWS S3 / Cloudflare R2 / MinIO / Wasabi などに対応しています。

| キー                | 型     | 既定値           | 説明                                                                                                 |
| ------------------- | ------ | ---------------- | ---------------------------------------------------------------------------------------------------- |
| `bucket`            | string | `"aegis-bucket"` | バケット名                                                                                           |
| `region`            | string | `"auto"`         | リージョン（SigV4 署名に使用。R2 は `"auto"`）                                                       |
| `endpoint`          | string | なし             | カスタムエンドポイント。R2 / MinIO では必須。未指定時は `https://{bucket}.s3.{region}.amazonaws.com` |
| `access_key_id`     | string | `""`             | アクセスキー ID                                                                                      |
| `secret_access_key` | string | `""`             | シークレットアクセスキー                                                                             |
| `force_path_style`  | bool   | `false`          | `true` でパススタイル URL (`{endpoint}/{bucket}/{key}`) を使用。MinIO では `true`                    |
| `public_url_prefix` | string | なし             | 公開 URL のプレフィックス（CDN / カスタムドメイン）。未指定時はエンドポイント URL を返す             |

```toml
[storage]
backend = "s3"

[storage.s3]
bucket = "aegis-assets"
region = "auto"
endpoint = "https://<account_id>.r2.cloudflarestorage.com"
access_key_id = "..."
secret_access_key = "..."
force_path_style = false
public_url_prefix = "https://cdn.example.com"
```

### 2.4 `[cache]` — キャッシュ & セッション

| キー               | 型                      | 既定値     | 説明                                                                                                            |
| ------------------ | ----------------------- | ---------- | --------------------------------------------------------------------------------------------------------------- |
| `backend`          | `"memory"` \| `"redis"` | `"memory"` | `memory`: プロセス内 TTL キャッシュ（1 台構成専用） / `redis`: 複数インスタンスでセッション・変更の知らせを共有 |
| `default_ttl_secs` | integer (u64)           | `3600`     | キャッシュ・セッションの既定 TTL（秒）。ログイン時に指定する `ttl_secs` の上限も兼ねる                          |

- キャッシュと同じバックエンドで、Admin Studio での変更（プラグインの切り替え・並べ替え・設定値）をサーバー間で知らせます（[プラグインフックリファレンス 5.3](./plugin_hooks.ja.md#53-複数台での反映)）。`redis` では Pub/Sub のチャネル `aegis:events` を使います。
- **`memory` は 1 台構成専用です。** 起動時に DB（`_aegis_settings` の `server.memory_cache_instance`）に印を書き、10 秒ごとに書き直します。同じ DB で `memory` のサーバーがすでに動いていると、2 台目は起動しません（`Another AegisCMS server with [cache].backend = "memory" is running on this database`）。複数台で動かすときは `redis` にしてください。
    - 普通に止めた（Ctrl+C・SIGTERM）サーバーは印を消すので、すぐに再起動できます。強制終了した直後（30 秒以内）の再起動は、前のサーバーが止まっていることを確かめるため 20 秒ほど待ってから起動します。

#### `[cache.redis]`

`backend = "redis"` のとき使用されます。

| キー         | 型            | 既定値                     | 説明                                                                                                                                                                                                    |
| ------------ | ------------- | -------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `url`        | string        | `"redis://127.0.0.1:6379"` | Redis 接続 URL                                                                                                                                                                                          |
| `timeout_ms` | integer (u64) | `2000`                     | Redis への接続 1 回あたりのタイムアウト、および各コマンドの応答タイムアウト（ミリ秒）。接続に失敗した場合は最大 2 回まで再試行し（待機は最大 1 秒）、それでも失敗すれば起動エラー・コマンドエラーになる |

### 2.5 `[paths]` — ディレクトリ

| キー                  | 型   | 既定値         | 説明                                                                                                                                                                                                                                         |
| --------------------- | ---- | -------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `schemas_dir`         | path | `"schemas"`    | 宣言的スキーマ (`*.yaml`) の読み込み元                                                                                                                                                                                                       |
| `queries_dir`         | path | `"queries"`    | 宣言的クエリの定義（`*.yaml`）の読み込み元（[queries.md](queries.ja.md)）                                                                                                                                                                    |
| `plugins_dir`         | path | `"plugins"`    | Wasm プラグインのインストール先（`<plugins_dir>/<name>/` に 1 プラグイン）。Admin Studio のアップロードとストアはここに置く。読み込むのは有効化リスト（`[plugins].enabled`、または Admin Studio で切り替えた一覧）にあるものだけ             |
| `bundled_plugins_dir` | path | なし           | 同梱のプラグインの置き場所（読み取り専用。ここには書き込まない）。`plugins_dir` → `bundled_plugins_dir` の順に探し、同じ名前は `plugins_dir` のものを使う（同梱のものを、入れたもので置き換えられる）。書かなければ `plugins_dir` だけを使う |
| `themes_dir`          | path | `"themes"`     | テーマのインストール先（`<themes_dir>/<id>/`）。Admin Studio のアップロードとストアはここに置く                                                                                                                                              |
| `bundled_themes_dir`  | path | なし           | 同梱のテーマの置き場所（読み取り専用）。探す順と優先は `bundled_plugins_dir` と同じ                                                                                                                                                          |
| `admin_dist_dir`      | path | `"admin/dist"` | Admin Studio ビルド成果物。存在すれば `/` で SPA として配信。なければ、`embed-admin` feature でビルドしたバイナリは、埋め込んだ Admin Studio を配信（`task build:standalone`）                                                               |

同梱の設定ファイル（`config/default.toml`・`config/docker.toml`）は、入れたものを `data/` の下（Docker は `/app/data/`。ボリュームに残る）に、同梱のものを `plugins/`・`themes/`（Docker はイメージの中。更新で入れ替わる）に分けています。

```toml
[paths]
plugins_dir = "data/plugins"
bundled_plugins_dir = "plugins"
themes_dir = "data/themes"
bundled_themes_dir = "themes"
```

### 2.6 `[runtime]` — Wasm プラグインランタイム

| キー                     | 型            | 既定値      | 説明                                                                                                                                                                                                                                                                                    |
| ------------------------ | ------------- | ----------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `enable_wasm_plugins`    | bool          | `true`      | `false` でプラグインの読み込みを無効化                                                                                                                                                                                                                                                  |
| `default_max_memory_mb`  | integer (u32) | `16`        | マニフェストが `max_memory_mb` を省略したプラグインのメモリ上限（MiB）                                                                                                                                                                                                                  |
| `default_max_fuel_units` | integer (u64) | `100000000` | マニフェストが `max_fuel_units` を省略したプラグインの Fuel 上限                                                                                                                                                                                                                        |
| `default_timeout_ms`     | integer (u64) | `250`       | マニフェストが `execution_timeout_ms` を省略したプラグインのタイムアウト（ミリ秒）                                                                                                                                                                                                      |
| `fuel_per_input_byte`    | integer (u64) | `150`       | フック入力 1 バイトあたりに追加する燃料上限（動的スケール）。`0` で無効（固定上限）。巨大な記事で JSON シリアライズや本文走査が `all fuel consumed` でトラップするのを防ぐ                                                                                                              |
| `instance_pool_size`     | integer (u32) | `64`        | Wasm インスタンスのプール（Wasmtime のプーリングアロケータ）の枠数 = 同時に実行できるフック呼び出しの数。超えた呼び出しは空きを待つ。`0` で無効（呼び出しごとにメモリを確保・解放する）                                                                                                 |
| `pool_max_memory_mb`     | integer (u32) | `64`        | プール 1 枠あたりの線形メモリの上限（MiB）。マニフェストの `max_memory_mb` がこれを超えるプラグインは読み込めない（起動しない）                                                                                                                                                         |
| `render_cache_mb`        | integer (u32) | `32`        | `on-render-page` の結果のキャッシュの予算（MiB）。`0` で無効。出力が渡されたページの内容だけで決まるプラグインの呼び出しを覚えて、同じ入力では Wasm を呼ばない（[architecture.md 10.8](./architecture.ja.md#108-on-render-page-の結果のキャッシュ-aegis-runtimesrcwasmresult_cachers)） |

> [!NOTE]
> `default_*` は既定値であり上限ではありません。プラグインの `plugin.manifest.json` の `resource_limits` に値があればそちらが優先され、省略した項目（または `resource_limits` 全体）だけがこの設定で補われます（[プラグインフックリファレンス](./plugin_hooks.ja.md#4-リソース制限-resource_limits) を参照）。読み込んだプラグインごとの実際の値は起動時の `INFO` ログに出力されます。

> [!NOTE]
> **インスタンスのプール**: フックは今までどおり呼び出しごとに新しいインスタンスで実行します（前の呼び出しの状態は残りません。返却された枠は Wasmtime がゼロに戻します）。プールは線形メモリ・テーブル・非同期スタックの確保を起動時に済ませておき、呼び出しごとの `mmap` / `munmap` を無くすためのものです。同時実行時のカーネル内の競合が無くなり、`official-code-enhancer` を有効にした記事ページは約 1.7 倍速くなりました。
> 枠ごとに約 6 GiB の**仮想**アドレス空間を予約します（64 枠で約 390 GiB。境界チェックを省いた高速なコードにするため。実メモリは使った分だけ）。`ulimit -v` などで仮想メモリを制限している環境では予約に失敗し、警告を出して従来の方式で動きます。枠数を減らすか `0` にしてください。

#### `[plugins]` — プラグインの有効化

`plugins_dir` にインストールしたプラグインのうち、読み込むものを指定します（テーマの `[theme].active` と同じく、インストールと有効化を分けています）。

| キー                  | 型              | 既定値  | 説明                                                                                                                                                                                           |
| --------------------- | --------------- | ------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `enabled`             | array of string | `[]`    | 有効にするプラグイン名（マニフェストの `name` = `plugins_dir` 直下のディレクトリ名）。フックはこの順に実行される                                                                               |
| `settings.<name>`     | table           | なし    | プラグインごとの設定値。プラグインは `host.config_get`（SDK の `config::get`）で読む。文字列の値 `env:NAME` は環境変数 `NAME` の値になる（API キーなどを設定ファイルに書かないため）           |
| `require_signatures`  | bool            | `false` | ZIP でのインストール時に署名（`signature.json`）を必須にする（[パッケージのインストール](./plugin_hooks.ja.md#54-zip-パッケージからのインストールと署名)）                                     |
| `trusted_public_keys` | string[]        | `[]`    | 受け入れる Ed25519 公開鍵（32 バイトの hex）。`require_signatures = true` のときは 1 件以上必須（空だと起動しない）。`require_signatures = false` で空なら署名が正しければどの鍵でも受け入れる |

```toml
[plugins]
enabled = ["official-shop-rules"]

[plugins.settings.official-shop-rules]
shipping_fee = 600
coupons = "WELCOME10:10%"
```

- プラグインが外部へ通信するときの許可ドメイン（`capabilities.network.allowed_domains`）に、サイトの設定でドメインを足せます: `[plugins.settings.<プラグイン名>]` の `extra_allowed_domains = "qiita.com, zenn.dev"`（サブドメインを含む）。通信できるのは公開されたアドレスの `http`（80・8080）と `https`（443）だけで、内部の IP アドレスへは常に通信しません（[プラグインフックリファレンス 5.4](./plugin_hooks.ja.md#54-http-リクエスト-hosthttp_fetch)）。
- 列挙したプラグインが未インストール・読み込めない（マニフェストの不備、ホストに無い関数のインポートなど）場合、名前の形式が不正・重複している場合は**サーバーが起動しません**。
- `[runtime].enable_wasm_plugins = false` の場合は読み込みません。
- Admin Studio（`PUT /api/v1/plugins/{name}/enabled`・`PUT /api/v1/plugins/order`）で有効・無効や順序を変えると、その一覧が DB に保存され、以後は `enabled` より優先されます（[プラグインフックリファレンス 5.1](./plugin_hooks.ja.md#51-admin-studio-からの有効無効の切り替え)）。Admin Studio の「設定ファイルの値に戻す」（`DELETE /api/v1/plugins/order`）で `enabled` に戻ります。
- 状態は `aegis-server plugin list` で確認できます（[プラグインフックリファレンス](./plugin_hooks.ja.md#5-インストールと有効化)）。

### 2.7 `[security]` — HTML 出力のセキュリティ / 最適化

コンテンツ作成時に、レンダリング済み HTML へストリーミングリライター (`lol-html`) で適用されます。
「外部リンク」は `http://` / `https://` / `//` で始まる絶対 URL のうち、`internal_domains` に一致しないものです（相対パス、`#`, `mailto:`, `tel:` などは対象外）。

| キー                             | 型       | 既定値  | 説明                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| -------------------------------- | -------- | ------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `strict_csp`                     | string   | `"on"`  | 公開ページの Content-Security-Policy。`"on"`（既定）は Strict を強制する（`script-src` と `style-src` から `'unsafe-inline'` を外し、プラグインとテンプレートが出したインラインのスクリプトと `<style>` は本文のハッシュで許す。`style=""` 属性も止まる）。`"report-only"` は、前の CSP（`script-src 'self' 'unsafe-inline'`）のまま、Strict の CSP を `Content-Security-Policy-Report-Only` でも出し、止まるものをブラウザーのコンソールで確かめられる。`"off"` は前の CSP に戻す。**テーマ自身のインラインの `<script>`・`<style>`・`style=""`・`on*` 属性は、`on` では動かない**（[テーマの書き方](./theme_authoring_guide.ja.md#6a-スクリプトの書き方インラインを書かない)）。管理画面の「設定 › ヘッダー」で CSP を上書きしているときは、その値が優先。詳しくは [csp.md](./csp.ja.md) |
| `enforce_external_link_rel`      | bool     | `true`  | 外部リンクの `<a>` に `rel="noopener noreferrer"` を付与（既存の `rel` とマージ）                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| `open_external_links_in_new_tab` | bool     | `false` | `target` 未指定の外部リンクに `target="_blank"` を付与                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| `internal_domains`               | string[] | `[]`    | 内部扱いするドメイン（サブドメインも一致、大文字・小文字は区別しない）。これらへのリンクは上記の対象外                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| `enforce_image_lazy_loading`     | bool     | `true`  | `loading` 未指定の `<img>` に `loading="lazy"` を付与                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| `enforce_image_async_decoding`   | bool     | `true`  | `decoding` 未指定の `<img>` に `decoding="async"` を付与                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |

### 2.8 `[audit]` — 監査ログ

操作の監査イベントを記録します。記録対象・出力形式・参照 API の詳細は [監査ログリファレンス](./audit.ja.md) を参照してください。

| キー                  | 型                                            | 既定値         | 説明                                                                                                                                                                                                            |
| --------------------- | --------------------------------------------- | -------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `enabled`             | bool                                          | `true`         | `false` で監査ログの記録を無効化                                                                                                                                                                                |
| `sinks`               | (`"database"` \| `"log"` \| `"prometheus"`)[] | `["database"]` | 出力先（複数指定可）。`database`: DB テーブル + 参照 API / `log`: 構造化ログ / `prometheus`: `/metrics` のカウンタ                                                                                              |
| `forwarded_for_hops`  | integer (u32)                                 | `1`            | `trust_forwarded_for = true` のとき、`X-Forwarded-For` に追記する信頼できるプロキシの段数。右端から数えてこの段数目のアドレスをクライアント IP とする（先頭は偽装できるため使わない）                           |
| `trust_forwarded_for` | bool                                          | `false`        | `true` で `X-Forwarded-For`（右端から `forwarded_for_hops` 段目）をクライアント IP として扱う（監査ログの記録と、`[auth.login_rate_limit]` の IP 単位の制限に使用）。信頼できるリバースプロキシ配下でのみ有効化 |
| `retention_days`      | integer (u32)                                 | `0`            | `database` 出力先の監査ログを保持する日数。これより古いログを定期的に削除（`0` で無期限）                                                                                                                       |
| `purge_interval_secs` | integer (u64)                                 | `3600`         | 保持期間切れのログを削除する間隔（秒、最小 60）。起動直後にも 1 回実行                                                                                                                                          |

### 2.9 `[auth.login_rate_limit]` — ログイン試行のレート制限

`POST /api/v1/auth/session` の認証失敗をユーザー名・クライアント IP 単位で数え、上限に達すると一定時間 `429 Too Many Requests` で拒否します（詳細は [認証ドキュメント](./authentication.ja.md#5-セキュリティ上の挙動)）。失敗回数は `[cache]` のバックエンドに保存するため、複数インスタンスで制限を共有するには `backend = "redis"` にしてください。

| キー                    | 型            | 既定値 | 説明                                                                                                                          |
| ----------------------- | ------------- | ------ | ----------------------------------------------------------------------------------------------------------------------------- |
| `enabled`               | bool          | `true` | `false` でレート制限を無効化                                                                                                  |
| `max_failures_per_user` | integer (u64) | `5`    | 同じユーザー名（大文字・小文字を区別しない）で `window_secs` 内に失敗できる回数。到達でそのユーザー名をロック（`0` で無制限） |
| `max_failures_per_ip`   | integer (u64) | `20`   | 同じクライアント IP から `window_secs` 内に失敗できる回数。到達でその IP をロック（`0` で無制限）                             |
| `window_secs`           | integer (u64) | `900`  | 失敗回数を数える期間（秒）。最初の失敗から数え、過ぎると 0 に戻る                                                             |
| `lockout_secs`          | integer (u64) | `900`  | ロックの継続時間（秒）。ロック中は正しいパスワードでもログインできない                                                        |

### 2.10 `[auth.oidc]` — シングルサインオン (OpenID Connect)

外部 IdP によるログイン（認可コードフロー + PKCE）。使い方は [認証ドキュメント](./authentication.ja.md#6-シングルサインオン-openid-connect) を参照してください。`enabled = true` で必須項目が欠けている、またはロール名が不正な場合はサーバーが起動しません。

| キー                  | 型              | 既定値                           | 説明                                                                                                                                                                                                |
| --------------------- | --------------- | -------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `enabled`             | bool            | `false`                          | `true` で SSO を有効化                                                                                                                                                                              |
| `display_name`        | string          | `"SSO"`                          | ログイン画面のボタン名（`Sign in with ...`）                                                                                                                                                        |
| `issuer_url`          | string          | `""`                             | IdP の Issuer（必須）。`{issuer_url}/.well-known/openid-configuration` からエンドポイントを取得する                                                                                                 |
| `client_id`           | string          | `""`                             | クライアント ID（必須）                                                                                                                                                                             |
| `client_secret`       | string          | `""`                             | クライアントシークレット                                                                                                                                                                            |
| `redirect_url`        | string          | `""`                             | IdP に登録したコールバック URL（必須）。`https://<ホスト>/api/v1/auth/oidc/callback`                                                                                                                |
| `scopes`              | array of string | `["openid", "profile", "email"]` | 要求するスコープ（`openid` は常に付ける）                                                                                                                                                           |
| `username_claim`      | string          | `"preferred_username"`           | 新規ユーザーのユーザー名にするクレーム（無ければ `email`）                                                                                                                                          |
| `auto_create_users`   | bool            | `true`                           | 未登録のユーザーを初回ログイン時に作成する。`false` なら `aegis-server user link-oidc` で紐付けたユーザーのみ                                                                                       |
| `default_role`        | string          | `"viewer"`                       | 新規ユーザーのロール。`role_claim` 使用時はどのグループにも一致しない場合のロール                                                                                                                   |
| `role_claim`          | string          | `""`                             | ロールを決めるクレーム（例: `groups`）。空ならロールは AegisCMS のユーザーアカウントで決まる                                                                                                        |
| `role_mapping`        | table           | `{}`                             | `role_claim` の値 → ロール（`admin` / `editor` / `viewer`）。複数一致した場合は最も強いロール                                                                                                       |
| `post_login_redirect` | string          | `"/admin/"`                      | ログイン後に戻る Admin Studio の URL（`#session=` / `#login_error=` を付ける）。`/` で始まる場合は `[server].base_path` が付く。Admin Studio を別オリジン（開発サーバーなど）で動かす場合は絶対 URL |

> [!NOTE]
> `client_secret` は設定ファイルに平文で書くため、ファイルの権限を制限してください。

### 2.11 `[auth.registration]` — アカウント登録

Admin Studio のログイン画面からのアカウント登録（メールアドレスの確認つき）。使い方は [認証ドキュメント](./authentication.ja.md#7-アカウント登録) を参照してください。`enabled = true` のとき、通知（`[notifications]`）が無効、確認リンクの開き先が決まらない、`default_role` が `admin` または不明なロールの場合はサーバーが起動しません。

| キー                    | 型              | 既定値     | 説明                                                                                                                                                                                                  |
| ----------------------- | --------------- | ---------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `enabled`               | bool            | `false`    | `true` でアカウント登録を有効化                                                                                                                                                                       |
| `admin_url`             | string          | `""`       | 確認リンクの開き先の Admin Studio の URL（例: `"https://cms.example.com/admin/"`。`#verify-email=<トークン>` を付ける）。空なら `[commerce].public_url` + `/admin/`。リクエストの Host からは作らない |
| `default_role`          | string          | `"viewer"` | 登録したユーザーのロール（`editor` / `contributor` / `viewer`）                                                                                                                                       |
| `require_approval`      | bool            | `true`     | `true` なら確認後のアカウントを無効の状態で作り、admin が有効にするまでログインできない                                                                                                               |
| `allowed_email_domains` | array of string | `[]`       | 登録できるメールアドレスのドメイン（`"example.com"` ならサブドメインも可）。空ならどのドメインでも登録できる                                                                                          |
| `token_ttl_secs`        | integer (u64)   | `86400`    | 確認リンクの有効期間（秒）                                                                                                                                                                            |
| `max_per_ip_per_hour`   | integer (u64)   | `5`        | 同じクライアント IP から 1 時間に受け付ける申し込みの数（`0` で無制限）                                                                                                                               |

### 2.12 `[commerce]` — EC

カート・注文・在庫・決済（[EC ドキュメント](./commerce.ja.md)）。`enabled = true` で設定が不正な場合（通貨コードの形式、Stripe のキーが無いなど）や商品スキーマに `price`（integer）が無い場合はサーバーが起動しません。

| キー                         | 型                    | 既定値      | 説明                                                                                                                                                           |
| ---------------------------- | --------------------- | ----------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `enabled`                    | bool                  | `false`     | `true` でカート・注文を有効化（無効でも商品一覧・商品ページは表示される）                                                                                      |
| `product_type`               | string                | `"product"` | 商品のコンテンツタイプ                                                                                                                                         |
| `currency`                   | string                | `"jpy"`     | ISO 4217 の通貨コード（小文字）。金額はすべてこの通貨の最小単位の整数                                                                                          |
| `supported_currencies`       | string[]              | `[]`        | 顧客が選べる通貨（小文字 3 文字）。空なら `currency` だけ。`currency` は常に含まれる（[複数通貨](./commerce.ja.md#22-複数通貨)）                               |
| `currency_rates`             | table                 | `{}`        | `currency` の 1 単位に対する各通貨のレート（例: `{ usd = 0.0067 }`）。正の数のみ                                                                               |
| `public_url`                 | string                | `""`        | 公開サイトの URL（決済後の戻り先。サブパス運用なら `base_path` 込み）。空ならリクエストの Host（`trust_forwarded_for` なら `X-Forwarded-Host` / `-Proto`）から |
| `provider`                   | string                | `"manual"`  | `manual`（銀行振込・代引きなど。管理者が入金を確認）または `stripe`                                                                                            |
| `reservation_minutes`        | integer               | `60`        | Stripe の決済ページの有効期限 = 在庫を確保しておく時間（Stripe では 30〜1440）                                                                                 |
| `max_quantity_per_item`      | integer               | `99`        | 1 商品あたりの最大数量                                                                                                                                         |
| `max_items`                  | integer               | `50`        | 1 注文の最大商品数                                                                                                                                             |
| `max_orders_per_ip_per_hour` | integer               | `20`        | 同じ IP からの 1 時間あたりの注文数（0 で無制限。`[cache]` で数える）                                                                                          |
| `low_stock_threshold`        | integer または `null` | `5`         | 在庫が閾値に達したときスタッフ通知。`null` で無効                                                                                                              |

#### `[commerce.manual]`

| キー                | 型      | 既定値 | 説明                                                   |
| ------------------- | ------- | ------ | ------------------------------------------------------ |
| `instructions`      | string  | 案内文 | 注文確認ページに表示する支払い方法の案内（振込先など） |
| `payment_due_hours` | integer | `72`   | 未払いの注文を取り消して在庫を戻すまでの時間           |

#### `[commerce.stripe]`

| キー                      | 型      | 既定値                     | 説明                                                                                    |
| ------------------------- | ------- | -------------------------- | --------------------------------------------------------------------------------------- |
| `secret_key`              | string  | `""`                       | シークレットキー。空なら環境変数 `AEGIS_STRIPE_SECRET_KEY`                              |
| `webhook_secret`          | string  | `""`                       | Webhook の署名シークレット（`whsec_...`）。空なら環境変数 `AEGIS_STRIPE_WEBHOOK_SECRET` |
| `api_base`                | string  | `"https://api.stripe.com"` | API の URL（テスト用）                                                                  |
| `async_payment_due_hours` | integer | `72`                       | コンビニ払いなど後払いの支払い期限（その間は在庫を確保したまま）                        |

### 2.12a `[members]` — 会員アカウント

訪問者のアカウント（会員登録・ログイン。ショップの注文履歴・レビュー、掲示板で共通。[会員アカウント](./members.ja.md)）。管理アカウントとは別です。以前の `[commerce.customers]` はここに移りました（古い書き方が残っていると、起動時にエラーになります）。

| キー                         | 型          | 既定値             | 説明                                                                                                                                                                                                                                                                                           |
| ---------------------------- | ----------- | ------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `enabled`                    | bool        | `false`            | `true` で会員アカウントを使う。`false` なら会員の API と画面は 404（ゲスト購入は使える）                                                                                                                                                                                                       |
| `registration`               | string      | `"open"`           | `"open"` は誰でも登録できる。`"closed"` は新規の登録だけを止める（403。登録済みの会員はログインできる）                                                                                                                                                                                        |
| `session_days`               | integer     | `30`               | ログインの有効期間（日。1〜365）                                                                                                                                                                                                                                                               |
| `require_email_verification` | bool        | `false`            | `true` で、会員登録のあと、確認メールのリンクを開くまでログインできない。確認メールを送れること（`[notifications]` が有効で、`public_url` がある）が要る。満たさないと起動しない                                                                                                               |
| `password_reset`             | bool        | `true`             | パスワードの再設定（メールのリンク）を使う。`[notifications]` が有効で、`public_url` が設定されているときだけ動く（メールのリンクは `Host` ヘッダーではなく `public_url` から作る）                                                                                                            |
| `public_url`                 | string      | `""`               | 会員のメール（再設定・確認）のリンクの元になるサイトの URL（例 `https://example.com`）。注文確認のリンクの `[commerce].public_url` とは別                                                                                                                                                      |
| `levels`                     | string 配列 | `["free", "paid"]` | 会員の権限レベル（低 → 高）。先頭が新規会員のレベル。高いレベルは低いレベルの内容も見られる。1〜32 文字の英小文字・数字・`-`・`_`、重複なし、`public` は使えない（起動時に検査）。記事・ページの `access` で必要なレベルを指定する（[members.md 15](./members.ja.md#15-閲覧の制限会員レベル)） |
| `upgrade_url`                | string      | `""`               | レベルが足りない会員に出す「アップグレードの案内」のリンク先。`/` で始まるサイト内のパスか `https://` の URL（それ以外は起動時に断る）。空ならリンクを出さない                                                                                                                                 |

#### `[members.purchase]` — 記事の購入

記事・ページの単独購入に使う設定です（[会員 16](./members.ja.md#16-購入記事の単独購入サブスク)）。Stripe Checkout で決済します。使うには `[members].enabled = true` と `[members].public_url`（決済後の戻り先の元になります）が要ります。

| キー                    | 型     | 既定値                     | 説明                                                                                                                                                                                                                                                                                                         |
| ----------------------- | ------ | -------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `enabled`               | bool   | `false`                    | `true` で購入を使う。`false` なら購入の API と画面は 404、案内に購入のリンクを出さない                                                                                                                                                                                                                       |
| `currency`              | string | `"jpy"`                    | 記事の購入に使う通貨（ISO 4217 の英小文字 3 文字）。記事の `purchase_price` はこの通貨の最小単位                                                                                                                                                                                                             |
| `stripe.secret_key`     | string | `""`                       | Stripe のシークレットキー。空なら環境変数 `AEGIS_STRIPE_SECRET_KEY`                                                                                                                                                                                                                                          |
| `stripe.webhook_secret` | string | `""`                       | Webhook の署名シークレット（`whsec_...`）。空なら環境変数 `AEGIS_MEMBERS_STRIPE_WEBHOOK_SECRET`。ショップの Webhook とはエンドポイントが別なので、シークレットも別                                                                                                                                           |
| `stripe.api_base`       | string | `"https://api.stripe.com"` | テスト用のモックサーバーに向けるときだけ変える                                                                                                                                                                                                                                                               |
| `stripe.tax_code`       | string | `""`                       | Stripe の商品の税コード（`txcd_` と 8 桁。例 `"txcd_10000000"`）。記事の購入と、`tax_code` の無いプランの商品に付ける。Stripe の **Managed Payments** を有効にしたアカウントでは必須（無いと決済ページを作れず、購入は `502`）。空なら付けない。使えるコードは Stripe の Managed Payments の対象の説明を見る |

`enabled = true` で、会員アカウントが無効・`public_url` が無い・通貨が不正・キーが無い・税コードの形が不正、のいずれかなら起動時にエラーです。

##### `[[members.purchase.plans]]` — サブスクのプラン

自動更新のサブスクです（[会員 16](./members.ja.md#16-購入記事の単独購入サブスク)）。プランを 1 つ以上書くと、マイページに契約の案内が出ます。支払いの単位は `interval` × `interval_count` で決まります。金額の通貨は `[members.purchase].currency` です。

```toml
[[members.purchase.plans]]
id = "monthly"
label = "Monthly"
level = "paid"
amount = 800
interval = "month"
interval_count = 1

[[members.purchase.plans]]
id = "quarterly"       # 3 か月ごと
level = "paid"
amount = 2200
interval = "month"
interval_count = 3
```

| キー             | 型      | 既定値            | 説明                                                                                                                                   |
| ---------------- | ------- | ----------------- | -------------------------------------------------------------------------------------------------------------------------------------- |
| `id`             | string  | 必須              | プランの ID（英小文字・数字・`-`・`_` の 1〜32 文字、重複なし）                                                                        |
| `label`          | string  | `id`              | 決済ページとマイページに出る名前（100 文字まで）                                                                                       |
| `level`          | string  | 必須              | 契約中に得るレベル（`[members].levels` のどれか）                                                                                      |
| `amount`         | integer | 必須              | 1 回の支払い（通貨の最小単位。1〜99,999,999）                                                                                          |
| `interval`       | string  | 必須              | `"day"` / `"week"` / `"month"` / `"year"`                                                                                              |
| `interval_count` | integer | `1`               | `interval` を何回分で 1 回払うか。上限は日 365・週 52・月 12・年 1（Stripe の上限）                                                    |
| `tax_code`       | string  | `stripe.tax_code` | このプランの商品に付ける Stripe の税コード（例 サブスクのサービスなら `"txcd_10103000"`）。空なら `[members.purchase].stripe.tax_code` |

不正なプラン（ID の重複・知らないレベル・範囲外の値）は起動時にエラーです。Stripe の Webhook には、上のイベントに加えて `customer.subscription.updated`・`customer.subscription.deleted` を選びます。解約・カード変更に使う Customer Portal は、Stripe のダッシュボードで有効にしてください。Stripe には Webhook のエンドポイント `https://example.com/api/v1/members/webhooks/stripe` を作り、`checkout.session.completed`・`checkout.session.async_payment_succeeded`・`checkout.session.async_payment_failed`・`checkout.session.expired`・`charge.refunded`（サブスクを使うなら `customer.subscription.updated`・`customer.subscription.deleted` も）を選びます。

### 2.13 `[notifications]` — 通知（メール）

注文の受付・入金確認・発送・取り消しを顧客と運営者に知らせます（[通知ドキュメント](./notifications.ja.md)）。`enabled = true` で設定が不正な場合（`email` チャネルで `smtp_host` / `from` が無い、アドレスの形式が不正など）はサーバーが起動しません。

| キー              | 型       | 既定値      | 説明                                                                                                                                                                    |
| ----------------- | -------- | ----------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `enabled`         | bool     | `false`     | `true` で通知を送る                                                                                                                                                     |
| `channels`        | string[] | `["email"]` | 配信チャネル。`email`（SMTP）/ `log`（サーバーのログ。動作確認用）/ `plugin:<名前>`（`send-notification` フックを持つ Wasm プラグイン。`[plugins].enabled` にあること） |
| `locale`          | string   | `"en"`      | 組み込みテンプレートの言語（`en` / `ja`）                                                                                                                               |
| `templates_dir`   | string   | なし        | テンプレートの置き場所（`<種類>.subject` / `<種類>.txt` / `<種類>.html`）。無いファイルは組み込みを使う。Admin Studio で編集したものはこれより優先する                  |
| `disabled_events` | string[] | `[]`        | 送らない通知の種類（`order.shipped` など）                                                                                                                              |
| `max_attempts`    | integer  | `3`         | 一時的な失敗（SMTP の 4xx・接続失敗）の試行回数（1〜10。間隔は 2 秒・8 秒・32 秒…）                                                                                     |
| `html`            | bool     | `true`      | HTML の本文も作る（メールはプレーンテキストと HTML の両方を送る。[通知 3.1](./notifications.ja.md#31-html-メール)）                                                     |

#### `[notifications.queue]`

送信待ち（[通知 4](./notifications.ja.md#4-配信と信頼性)）。

| キー                 | 型      | 既定値 | 説明                                                                                                                                              |
| -------------------- | ------- | ------ | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| `persistent`         | bool    | `true` | 送信待ちを DB（`_aegis_notification_queue`）に保存する。再起動しても失われず、複数台では 1 台だけが送る。`false` ならメモリ上（再起動で失われる） |
| `poll_interval_secs` | integer | `10`   | 再試行の時刻を迎えた通知を確かめる間隔（秒、1〜3600）。新しい通知は待たずに送る                                                                   |
| `retention_days`     | integer | `7`    | 送れなかった通知を残す日数（Admin Studio から再送できる期間）。0 なら消さない                                                                     |

#### `[notifications.email]`

| キー               | 型       | 既定値       | 説明                                                                                           |
| ------------------ | -------- | ------------ | ---------------------------------------------------------------------------------------------- |
| `smtp_host`        | string   | `""`         | SMTP サーバー（必須）                                                                          |
| `smtp_port`        | integer  | `0`          | ポート。0 なら `tls` に応じて 587 / 465 / 25                                                   |
| `tls`              | string   | `"starttls"` | `starttls`（STARTTLS 必須）/ `tls`（最初から TLS）/ `none`（暗号化しない。ローカルのリレー用） |
| `username`         | string   | `""`         | SMTP 認証のユーザー名（空なら認証しない）                                                      |
| `password`         | string   | `""`         | SMTP 認証のパスワード。空なら環境変数 `AEGIS_SMTP_PASSWORD`                                    |
| `from`             | string   | `""`         | 差出人（`"Shop <shop@example.com>"`。必須）                                                    |
| `reply_to`         | string   | `""`         | 返信先（空なら差出人）                                                                         |
| `staff_recipients` | string[] | `[]`         | 運営者向けの通知（新しい注文・取り消し）の宛先。空なら運営者には送らない                       |
| `timeout_secs`     | integer  | `15`         | 接続・送信のタイムアウト（秒）                                                                 |

#### `[[notifications.audit.rules]]`

監査イベント（管理者のログイン・ログインのロックなど）を通知する条件（[通知ドキュメント 2.1](./notifications.ja.md#21-監査イベントの通知)）。`[audit].enabled = false` のままルールを書くとサーバーが起動しません。

| キー           | 型       | 既定値   | 説明                                                                |
| -------------- | -------- | -------- | ------------------------------------------------------------------- |
| `action`       | string   | （必須） | 監査ログの操作（`session.create` など。`notification.send` は不可） |
| `outcomes`     | string[] | `[]`     | `success` / `failure` / `denied`（空ならすべて）                    |
| `roles`        | string[] | `[]`     | 操作者のロール（空ならすべて）                                      |
| `details`      | table    | `{}`     | `details` の値（`"*"` はキーがあれば何でも）                        |
| `title`        | string   | `""`     | 件名・本文の見出し                                                  |
| `recipients`   | string[] | `[]`     | 宛先（空なら `staff_recipients`）                                   |
| `max_per_hour` | integer  | `20`     | 1 時間あたりの上限（0 で無制限）                                    |

---

### 2.14 `[auth.saml]` — シングルサインオン (SAML 2.0)

SAML 2.0 の IdP によるログイン（SP-initiated。AuthnRequest は HTTP-Redirect、応答は HTTP-POST）。使い方は [認証ドキュメント](./authentication.ja.md#8-シングルサインオン-saml-20) を参照してください。`enabled = true` で必須項目が欠けている、証明書を読めない、またはロール名が不正な場合はサーバーが起動しません。

| キー                     | 型              | 既定値          | 説明                                                                                                                                                                                       |
| ------------------------ | --------------- | --------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `enabled`                | bool            | `false`         | `true` で SAML ログインを有効化                                                                                                                                                            |
| `display_name`           | string          | `"SSO"`         | ログイン画面のボタン名（`Sign in with ...`）                                                                                                                                               |
| `entity_id`              | string          | `""`            | AegisCMS（SP）の Entity ID（必須）。AuthnRequest の Issuer、アサーションの Audience。慣例でメタデータの URL（`https://<ホスト>/api/v1/auth/saml/metadata`）                                |
| `acs_url`                | string          | `""`            | Assertion Consumer Service の URL（必須）。`https://<ホスト>/api/v1/auth/saml/acs`                                                                                                         |
| `idp_entity_id`          | string          | `""`            | IdP の Entity ID（必須）。応答・アサーションの Issuer と一致しなければ拒否                                                                                                                 |
| `idp_sso_url`            | string          | `""`            | IdP の Single Sign-On サービスの URL（必須。HTTP-Redirect バインディング）                                                                                                                 |
| `idp_certificates`       | array of string | `[]`            | IdP の署名用証明書（必須）。PEM（`-----BEGIN CERTIFICATE-----`）、PEM の公開鍵、または IdP のメタデータの `<X509Certificate>` の Base64。鍵の切り替え中は新旧を並べる。RSA 2048 ビット以上 |
| `name_id_format`         | string          | `""`            | AuthnRequest で求める NameID の形式（例: `urn:oasis:names:tc:SAML:2.0:nameid-format:persistent`）。空なら IdP に任せる。`transient` は使えない                                             |
| `username_attribute`     | string          | `""`            | 新規ユーザーのユーザー名にする属性。空なら NameID                                                                                                                                          |
| `email_attribute`        | string          | `"email"`       | メールアドレスの属性（無ければ、NameID の形式が `emailAddress` のとき NameID）                                                                                                             |
| `display_name_attribute` | string          | `"displayName"` | 表示名の属性                                                                                                                                                                               |
| `auto_create_users`      | bool            | `true`          | 未登録のユーザーを初回ログイン時に作成する。`false` なら `aegis-server user link-saml` で紐付けたユーザーのみ                                                                              |
| `default_role`           | string          | `"viewer"`      | 新規ユーザーのロール。`role_attribute` 使用時はどの値にも一致しない場合のロール                                                                                                            |
| `role_attribute`         | string          | `""`            | ロールを決める属性（例: `groups`）。空ならロールは AegisCMS のユーザーアカウントで決まる                                                                                                   |
| `role_mapping`           | table           | `{}`            | `role_attribute` の値 → ロール（`admin` / `editor` / `viewer`）。複数一致した場合は最も強いロール                                                                                          |
| `post_login_redirect`    | string          | `"/admin/"`     | ログイン後に戻る Admin Studio の URL（`[auth.oidc]` と同じ）                                                                                                                               |

属性は `Name` で探し、一致するものが無ければ `FriendlyName` で探します（Entra ID の `http://schemas.xmlsoap.org/ws/2005/05/identity/claims/emailaddress` のような URI 形式の名前もそのまま書けます）。

### 2.15 `[comments]` — コメント

公開ページへの読者のコメント（[コメントのドキュメント](./comments.ja.md)）。`enabled = true` で値が不正な場合（`content_types` が空、`max_length` が範囲外など）や `content_types` のスキーマが無い場合はサーバーが起動しません。

| キー                | 型       | 既定値        | 説明                                                                                                                   |
| ------------------- | -------- | ------------- | ---------------------------------------------------------------------------------------------------------------------- |
| `enabled`           | bool     | `false`       | `true` でコメントを受け付ける                                                                                          |
| `content_types`     | string[] | `["article"]` | コメントを受け付けるコンテンツの種類                                                                                   |
| `max_depth`         | integer  | `3`           | 返信できる深さ（0 で返信なし。最大 10）                                                                                |
| `max_length`        | integer  | `5000`        | 本文の最大文字数（最大 100,000）                                                                                       |
| `close_after_days`  | integer  | `0`           | 公開からこの日数を過ぎたら新しいコメントを受け付けない（0 で閉じない）                                                 |
| `notify_author`     | bool     | `true`        | コメントが付いたこと（承認待ちを含む）をコンテンツの著者に知らせる（`comment.posted` / `comment.pending`）             |
| `notify_staff`      | bool     | `true`        | 承認待ちのコメントを運営者に知らせる（`comment.pending`）                                                              |
| `avatars`           | string   | `"none"`      | 投稿者のアバター画像。`none`（出さない）/ `gravatar`（[コメント 3.1](./comments.ja.md#31-アバター)）                   |
| `avatar_default`    | string   | `"identicon"` | Gravatar に画像が無い人の画像（`mp` / `identicon` / `monsterid` / `wavatar` / `retro` / `robohash` / `blank` / `404`） |
| `reject_duplicates` | bool     | `true`        | 同じコンテンツに、同じ人（メールアドレスか IP アドレスが同じ）が同じ本文を投稿したら断る（`409`）                      |

#### `[comments.moderation]`

| キー                  | 型       | 既定値 | 説明                                                                                                                      |
| --------------------- | -------- | ------ | ------------------------------------------------------------------------------------------------------------------------- |
| `require_approval`    | bool     | `true` | 承認してから公開する。Admin Studio から切り替えられる（そちらが優先）                                                     |
| `auto_approve_known`  | bool     | `true` | 承認制のとき、同じ名前とメールアドレスの承認済みコメントがある人は承認を待たずに公開する。Admin Studio から切り替えられる |
| `max_links`           | integer  | `2`    | 本文のリンクがこれより多いと承認待ち                                                                                      |
| `hold_words`          | string[] | `[]`   | 含むと承認待ちにする語（大文字・小文字を区別しない）                                                                      |
| `spam_words`          | string[] | `[]`   | 含むとスパムにする語                                                                                                      |
| `max_per_ip_per_hour` | integer  | `10`   | 同じ IP からの 1 時間あたりの投稿数（0 で無制限。`[cache]` で数える）                                                     |

### 2.16 `[forum]` — 掲示板

カテゴリ・スレッド・レスの掲示板（[掲示板のドキュメント](./forum.ja.md)）。`enabled = true` で値が不正な場合（最小・最大の文字数の矛盾、`default_page_size` が範囲外など）はサーバーが起動しません。

| キー                                    | 型      | 既定値        | 説明                                                                                                                                                                                                                                                        |
| --------------------------------------- | ------- | ------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `enabled`                               | bool    | `false`       | `true` で `/forum` と API を有効化                                                                                                                                                                                                                          |
| `database_url`                          | string  | なし          | 掲示板専用の DB（例: `sqlite:data/forum.db?mode=rwc`）。省略時は `[database].url` を共有                                                                                                                                                                    |
| `title_min_length` / `title_max_length` | integer | `2` / `200`   | スレッドのタイトルの文字数（最大 1,000）                                                                                                                                                                                                                    |
| `body_min_length` / `body_max_length`   | integer | `1` / `10000` | 本文の文字数（最大 100,000）                                                                                                                                                                                                                                |
| `rate_limit_secs`                       | integer | `5`           | 同じ IP・ユーザーの投稿の間隔（秒。`[cache]` で数える）                                                                                                                                                                                                     |
| `posting`                               | string  | `"anyone"`    | 投稿できる人。`"anyone"` はだれでも（会員は公開名で、匿名は名前を入れて）、`"members"` は会員とスタッフだけ（`[members].enabled = true` が要る）。前の `allow_anonymous` は廃止（残っていると起動しない）。カテゴリの公開範囲は [掲示板 4.0](./forum.ja.md) |
| `auto_lock_post_count`                  | integer | `1000`        | この数のレスでスレッドを自動でロック（0 で無制限）                                                                                                                                                                                                          |
| `default_page_size`                     | integer | `50`          | 1 ページの件数（1〜200）                                                                                                                                                                                                                                    |

### 2.17 `[cdn]` — On-demand Cache-Tag Purge (CDN エッジキャッシュ連携)

バックエンド側で HTML ページキャッシュを持たず、公開ページの HTTP レスポンスに `Cache-Tag`（カンマ区切り: Cloudflare / BunnyCDN / Netlify 等）および `Surrogate-Key`（スペース区切り: Fastly / Varnish / Google Cloud CDN 等）ヘッダーを付与し、コンテンツの公開・更新・削除・予約公開/非公開やサイト設定変更時にタグ指定で CDN キャッシュをパージします。CDN を使わない環境では `enabled = false`（既定）のままにすることでオーバーヘッド 0 で動作します。

| キー            | 型                                                                 | 既定値                                                           | 説明                                                                                                                                                                                                                                                                                                                                                                                         |
| --------------- | ------------------------------------------------------------------ | ---------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `enabled`       | bool                                                               | `false`                                                          | `true` で `Cache-Tag` / `Surrogate-Key` ヘッダー付与とパージを有効化                                                                                                                                                                                                                                                                                                                         |
| `provider`      | `"none"` \| `"log"` \| `"cloudflare"` \| `"fastly"` \| `"webhook"` | `"none"`                                                         | パージ先の CDN プロバイダ。`"none"` はレスポンスヘッダーの送出のみ行い外部 API は呼ばない。`"log"` はパージ対象タグを構造化ログ（`aegis::cdn`）に出力                                                                                                                                                                                                                                        |
| `emit_headers`  | bool                                                               | `true`                                                           | `200 OK` の公開ページ応答にタグのヘッダーを付与する。`provider = "cloudflare"` は `Cache-Tag` だけ、`"fastly"` は `Surrogate-Key` だけ、`"none"` / `"log"` / `"webhook"` は両方（同じタグが 2 つの形式で出るので、一覧ページでヘッダーが約 3 KB になる。nginx を前に置くときは `proxy_buffer_size 16k;` など。[benchmark.md](benchmark.ja.md)）。タグ（と API パージ）を使わないなら `false` |
| `cache_control` | string                                                             | `"public, max-age=0, s-maxage=86400, stale-while-revalidate=60"` | 公開ページ応答に `Cache-Control` が未設定の場合に付与する値（空文字列なら付与しない）                                                                                                                                                                                                                                                                                                        |
| `timeout_ms`    | integer (u64)                                                      | `5000`                                                           | CDN パージ API 呼び出しの HTTP タイムアウト（ミリ秒、100〜60000）                                                                                                                                                                                                                                                                                                                            |

#### `[cdn.cloudflare]` (`provider = "cloudflare"`)

Cloudflare の `POST /zones/{zone_id}/purge_cache`（`{"tags": [...]}`）を呼び出します（30 タグずつ自動分割）。

| キー        | 型     | 既定値                                   | 説明                                                                                                         |
| ----------- | ------ | ---------------------------------------- | ------------------------------------------------------------------------------------------------------------ |
| `zone_id`   | string | `""`                                     | Cloudflare Zone ID（必須）                                                                                   |
| `api_token` | string | `""`                                     | Cache Purge 権限を持つ API トークン。`"env:VAR_NAME"` または環境変数 `AEGIS_CLOUDFLARE_API_TOKEN` でも指定可 |
| `api_base`  | string | `"https://api.cloudflare.com/client/v4"` | Cloudflare API ベース URL                                                                                    |

#### `[cdn.fastly]` (`provider = "fastly"`)

Fastly の `POST /service/{service_id}/purge`（`Surrogate-Key` ヘッダー、256 キーずつ自動分割）を呼び出します。

| キー         | 型     | 既定値                     | 説明                                                                                                     |
| ------------ | ------ | -------------------------- | -------------------------------------------------------------------------------------------------------- |
| `service_id` | string | `""`                       | Fastly Service ID（必須）                                                                                |
| `api_token`  | string | `""`                       | Fastly API トークン（`Fastly-Key`）。`"env:VAR_NAME"` または環境変数 `AEGIS_FASTLY_API_TOKEN` でも指定可 |
| `soft_purge` | bool   | `true`                     | `true` で `Fastly-Soft-Purge: 1` を付与（即削除せず stale 化してバックグラウンド再検証を行う）           |
| `api_base`   | string | `"https://api.fastly.com"` | Fastly API ベース URL                                                                                    |

#### `[cdn.webhook]` (`provider = "webhook"`)

Varnish、Nginx、BunnyCDN、AWS CloudFront 用の Lambda / Cloudflare Workers アダプター、または独自リバースプロキシに対し、`{"action": "purge_tags" | "purge_all", "tags": [...], "surrogate_key": "..."}` の JSON ペイロードを HTTP リクエストで送信します。

| キー           | 型     | 既定値   | 説明                                                                                                                     |
| -------------- | ------ | -------- | ------------------------------------------------------------------------------------------------------------------------ |
| `url`          | string | `""`     | 送信先エンドポイント URL（`http://` または `https://`、必須）                                                            |
| `method`       | string | `"POST"` | HTTP メソッド（`"POST"`, `"PURGE"`, `"DELETE"` など）                                                                    |
| `bearer_token` | string | `""`     | `Authorization: Bearer <token>` に付与するトークン。`"env:VAR_NAME"` または環境変数 `AEGIS_CDN_WEBHOOK_TOKEN` でも指定可 |
| `headers`      | table  | `{}`     | 追加で付与する任意のカスタム HTTP ヘッダー                                                                               |

### 2.18 `[search]` — サイト内検索

公開中のコンテンツの全文検索（[サイト内検索のドキュメント](./search.ja.md)）。サーバーの Cargo の feature `search`（既定で有効）で組み込みます。

| キー            | 型       | 既定値                | 説明                                                                 |
| --------------- | -------- | --------------------- | -------------------------------------------------------------------- |
| `enabled`       | bool     | `true`                | `true` で `/search` と `GET /api/v1/search` を有効化                 |
| `index_dir`     | string   | `"data/search"`       | 索引を置くディレクトリ（空ならメモリの中だけ。起動のたびに作り直す） |
| `content_types` | string[] | `["article", "page"]` | 検索の対象にするコンテンツの種類                                     |

### 2.19 `[analytics]` — アクセス解析

Cookie を使わないアクセス解析（[アクセス解析のドキュメント](./analytics.ja.md)）。サーバーの Cargo の feature `analytics`（既定で組み込み）で組み込みます。`exclude_paths` が `/` で始まらない場合はサーバーが起動しません。

| キー                  | 型       | 既定値  | 説明                                                                              |
| --------------------- | -------- | ------- | --------------------------------------------------------------------------------- |
| `enabled`             | bool     | `false` | `true` で公開ページにビーコンを入れて集計し、Admin Studio に Analytics タブを出す |
| `retention_days`      | integer  | `400`   | 集計を残す日数（0 で消さない）                                                    |
| `flush_interval_secs` | integer  | `30`    | メモリで溜めた集計を DB に書く間隔（秒）                                          |
| `exclude_paths`       | string[] | `[]`    | 数えないパス（前方一致。`"/preview"` なら `/preview` と `/preview/...`）          |

### 2.20 `[contact]` — 問い合わせフォーム

公開サイトの問い合わせフォームと Admin Studio の受信箱（[問い合わせフォームのドキュメント](./contact.ja.md)）。`enabled = true` で値が不正な場合（フォーム・項目の名前の重なり、`select` に選択肢が無い、`auto_reply` なのに必須のメールアドレスの項目が無いなど）はサーバーが起動しません。

| キー                  | 型       | 既定値                  | 説明                                                                                                                                                                                                              |
| --------------------- | -------- | ----------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `enabled`             | bool     | `false`                 | `true` で `/contact`・API・受信箱を有効化                                                                                                                                                                         |
| `retention_days`      | integer  | `365`                   | 届いた問い合わせを残す日数（0 で消さない）                                                                                                                                                                        |
| `max_per_ip_per_hour` | integer  | `5`                     | 同じ IP からの 1 時間あたりの送信数（0 で無制限。`[cache]` で数える）                                                                                                                                             |
| `max_links`           | integer  | `3`                     | 入力のリンクがこれより多いとスパム                                                                                                                                                                                |
| `spam_words`          | string[] | `[]`                    | 含むとスパムにする語                                                                                                                                                                                              |
| `notify_staff`        | bool     | `true`                  | 届いたことを運営者に知らせる（`contact.received`）                                                                                                                                                                |
| `locale`              | string   | `"en"`                  | 組み込みの文言（入力の誤り・既定の見出しや項目名）の言語。`en` / `ja`                                                                                                                                             |
| `forms`               | table[]  | `default` フォーム 1 つ | `[[contact.forms]]`（`name`・`title`・`description`・`submit_label`・`success_message`・`auto_reply`・`subject_field`・`fields`）。項目は `[[contact.forms.fields]]`（[contact.md 1.1](./contact.ja.md#11-項目)） |

### 2.21 `[tags]` — タグ

記事・固定ページ・商品など、どの種類のコンテンツにも付けられるタグ（[タグのドキュメント](./tags.ja.md)）。既定で有効です。`max_per_content` が範囲外だとサーバーが起動しません。

| キー              | 型      | 既定値 | 説明                                                                                 |
| ----------------- | ------- | ------ | ------------------------------------------------------------------------------------ |
| `enabled`         | bool    | `true` | `false` でタグの API・Admin Studio の画面を使わない（`404`）。付けたタグは DB に残る |
| `max_per_content` | integer | `20`   | 1 つのコンテンツに付けられるタグの数（1〜100）                                       |

### 2.22 `[newsletter]` — ニュースレター

メールアドレスの申し込み（確認メールのダブルオプトイン）と、公開中の記事の一斉配信（[ニュースレターのドキュメント](./newsletter.ja.md)）。メールは `[notifications]` で送るので、`[notifications].enabled = true` と SMTP の設定が先に要ります。`enabled = true` のとき、`[commerce].public_url` が空だったり値が不正だったりするとサーバーが起動しません。

| キー                  | 型      | 既定値  | 説明                                                                        |
| --------------------- | ------- | ------- | --------------------------------------------------------------------------- |
| `enabled`             | bool    | `false` | `true` で `/newsletter`・API・Admin Studio の画面を有効化                   |
| `max_per_ip_per_hour` | integer | `10`    | 同じ IP からの 1 時間あたりの申し込みの数（0 で無制限。`[cache]` で数える） |
| `confirm_ttl_hours`   | integer | `48`    | 確認リンクの有効期限（時間。1〜336）                                        |
| `locale`              | string  | `"en"`  | 申し込み・確認・停止のページの文言の言語。`en` / `ja`                       |

### 2.23 `[consent]` — Cookie の同意バナー

同意が要る広告・アクセス解析・外部の埋め込みを、同意があるまで実行しないための同意バナー（[Cookie の同意バナーのドキュメント](./consent.ja.md)）。バナーの HTML と文言はテーマの `consent.html`（無ければ組み込み）で、文言の言語は `[theme].locale`。`enabled = true` で値が不正なときはサーバーが起動しません。

| キー            | 型      | 既定値                     | 説明                                                                                                                  |
| --------------- | ------- | -------------------------- | --------------------------------------------------------------------------------------------------------------------- |
| `enabled`       | bool    | `false`                    | `true` で公開ページにバナーを出す                                                                                     |
| `layout`        | string  | `"banner"`                 | バナーの形。`banner`（画面の端の帯）/ `box`（隅のカード）/ `modal`（中央）                                            |
| `position`      | string  | 形の既定                   | 位置。`banner`: `bottom` / `top`、`box`: `bottom-right` / `bottom-left` / `top-right` / `top-left`、`modal`: `center` |
| `backdrop`      | bool    | `modal` だけ `true`        | 背景を暗くしてページを操作できなくする                                                                                |
| `delay_ms`      | integer | `0`                        | 表示を遅らせる時間（0〜10000）                                                                                        |
| `cookie_days`   | integer | `180`                      | 選択を残す日数（1〜395）                                                                                              |
| `policy_url`    | string  | `""`                       | プライバシーポリシーの URL（`/` で始まるパスか `http(s)://`）                                                         |
| `message`       | string  | `""`                       | 説明文（600 文字まで）。空ならテーマの既定の文                                                                        |
| `reopen_button` | bool    | `true`                     | 選択したあとの設定ボタンを出す                                                                                        |
| `revision`      | integer | `1`                        | 増やすと、全員にもう一度聞く                                                                                          |
| `categories`    | table[] | `analytics` と `marketing` | `[[consent.categories]]`（`id`・`label`・`description`。10 個まで）                                                   |

### 2.23a `[embed]` — プラグインのブロックの埋め込み（iframe）

プラグインのカスタムブロックが出す `<iframe>` についての、サイトの設定です。値が不正なときはサーバーが起動しません。

```toml
[embed]
frame_domains = ["forms.example.com"]       # 管理者が許可するホスト（汎用の埋め込みブロック向け）
consent = "marketing"                       # この区分の同意まで、埋め込みを読み込まない（空なら待たない）
consent_exempt = ["www.openstreetmap.org"]  # 同意を待たないホスト
```

| キー             | 型       | 既定値 | 説明                                                                                                                                                                                                                                                                                                                                                                                                  |
| ---------------- | -------- | ------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `frame_domains`  | string[] | `[]`   | 管理者が許可するホスト（50 個まで。書き方は `embed.frame_domains` と同じホスト名だけ）。マニフェストで `capabilities.embed.site_domains` を宣言したプラグインのブロックに限り、このホストの `<iframe>` を残し、そのプラグインが有効な間は CSP の `frame-src` に足す。Admin Studio の **Settings › Headers** で足したものと合わせて使う。このサイト自身のホスト（正規 URL のもの）は、書いても効かない |
| `consent`        | string   | `""`   | `[consent]` の区分の ID。公開ページ・プレビューのプラグインのブロックの `<iframe>` を、この区分の同意まで読み込まない（[Cookie の同意 2.2](./consent.ja.md#23-プラグインのブロックの埋め込み)）。`[consent]` が無効なら書けない                                                                                                                                                                       |
| `consent_exempt` | string[] | `[]`   | 同意を待たないホスト（Cookie を使わない埋め込みなど）。`consent` が要る                                                                                                                                                                                                                                                                                                                               |

### 2.24 `[captcha]` — 共通の CAPTCHA

Cloudflare Turnstile・hCaptcha・reCAPTCHA などの CAPTCHA を、`targets` に挙げた送信先にまとめてかけます（[問い合わせフォーム 1.2](./contact.ja.md#12-captcha任意)）。キーを 1 か所に書き、どこにかけるかを `targets` で切り替えます。`targets` が空・重複、またはキーが不正なときはサーバーが起動しません。

```toml
[captcha]
targets = ["contact", "newsletter", "comments", "forum"]   # かける送信先
provider = "turnstile"
site_key = "0x4AAAA..."
secret = "env:TURNSTILE_SECRET"
```

| キー                                                         | 型       | 既定値         | 説明                                                                                                                                                           |
| ------------------------------------------------------------ | -------- | -------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `targets`                                                    | string[] | （必須）       | `contact`（問い合わせ）/ `newsletter`（ニュースレターの申し込み）/ `comments`（コメント）/ `forum`（掲示板のスレッド作成・レス）。その機能が無効なら何もしない |
| `provider`                                                   | string   | （必須）       | `turnstile` / `hcaptcha` / `recaptcha` / `custom`                                                                                                              |
| `site_key`                                                   | string   | （必須）       | サイトキー（公開してよい）                                                                                                                                     |
| `secret`                                                     | string   | （必須）       | シークレットキー。`"env:VAR_NAME"` で環境変数から読める                                                                                                        |
| `fail_open`                                                  | bool     | `false`        | 検証サービスに届かないときに通す（既定は断る）                                                                                                                 |
| `timeout_secs`                                               | integer  | `5`            | 検証サービスの応答を待つ秒数（1〜30）                                                                                                                          |
| `verify_url`・`script_url`・`widget_class`・`response_field` | string   | 提供元の既定値 | `custom` では必須。ほかの提供元では書くと既定値を置き換える                                                                                                    |

### 2.25 `[headless]` — ヘッドレス配信 API

認証なしで、公開済みのコンテンツだけを JSON で返す読み取り専用の API（`GET /api/v1/public/contents/{type}`・`.../{type}/{slug}`。[ヘッドレス配信 API の設計](./headless.ja.md)）。サーバーの Cargo の feature `headless`（既定で組み込み）で組み込みます。**既定は無効**で、無効のときは 404 を返します。

| キー                    | 型       | 既定値                | 説明                                                                                                                                                         |
| ----------------------- | -------- | --------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `enabled`               | bool     | `false`               | `true` で配信 API を有効化                                                                                                                                   |
| `content_types`         | string[] | `["article", "page"]` | 配信する型。ここに無い型は存在しないものとして 404 を返す（商品など内部向けの値を持つ型は、明示しない限り出ない）                                            |
| `max_page_size`         | integer  | `100`                 | 一覧の 1 ページの件数の上限（`limit` はこの値に丸める）                                                                                                      |
| `cache_max_age`         | integer  | `60`                  | 応答の `Cache-Control: public, max-age=...`（秒）。`[cdn].cache_control` より優先する（キャッシュ全体を無効にしている場合は `no-store`）                     |
| `rate_limit_per_minute` | integer  | `600`                 | IP ごとの 1 分あたりの上限（超えると 429）。0 で制限しない。`[audit].trust_forwarded_for` が無効だと、リバースプロキシの背後では全員が同じ IP になるので注意 |

### 2.26 `[queries]` — 宣言的クエリ

条件つきの集計・一覧を YAML（`[paths].queries_dir` の `*.yaml`）で宣言し、結果をテーマの `queries` とプラグインに渡す。定義の書き方・動き・注意は [queries.md](queries.ja.md)。

| キー              | 既定    | 内容                                                                                                                          |
| ----------------- | ------- | ----------------------------------------------------------------------------------------------------------------------------- |
| `max_limit`       | `100`   | クエリの `limit` の最大値（行数。1〜1000）                                                                                    |
| `timeout_ms`      | `2000`  | 1 回の実行のタイムアウト（ミリ秒。100〜60000）。超えたクエリは前の結果を残す                                                  |
| `max_concurrency` | `8`     | 同時に実行できるクエリの数（1〜64）                                                                                           |
| `max_in_items`    | `100`   | `in` のリストの最大の長さ（1〜1000）                                                                                          |
| `timezone`        | `"UTC"` | 日付の区切り（`bucket`）と日時の条件に使うタイムゾーン（IANA 名。例: `"Asia/Tokyo"`）。変えると、起動時に公開側の列を作り直す |

誤った定義やこの設定の誤りは、起動時にエラーにして止める。

### 2.27 `[mcp]` — MCP サーバー

AI アシスタント向けの MCP サーバー（`POST /mcp`）と、それがサインインに使う OAuth のエンドポイント（`/.well-known/oauth-*`、`/oauth/*`）です。使い方は [mcp.md](mcp.ja.md) を参照してください。

| キー      | 既定値 | 説明                                                                                                                                                                                                                      |
| --------- | ------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `enabled` | `true` | `false` にすると、両方を止めます。`/mcp` と OAuth のエンドポイントは 404 を返し、どのアシスタントもつなげません。REST API と API トークンには影響せず、すでにアシスタントに渡したトークンは `/mcp` でだけ使えなくなります |

起動時に読むので、変えたらサーバーを再起動してください。特定のアシスタントだけを止めたいときは、Admin Studio（プロフィール › API トークン）でそのトークンを失効させます。

### 2.28 `[store]` — パッケージストア

署名したカタログからプラグイン・テーマの一覧を読みます（設計と今後の予定は [store.md](store.ja.md)）。API（いずれも `admin`）:

- `GET /api/v1/store/packages`: パッケージの一覧。インストール済みのバージョン・このサーバーで動く最新版・更新の有無つき。`installed_from_catalog` は、インストール済みのものが、このカタログがそのパッケージに挙げる鍵で署名されているか（そのときだけ更新を出す）。`installed_capabilities` は、インストール済みの版に許可されていること（更新で増えるものを示すため）。
- `GET /api/v1/store/updates`（`?refresh=true` で今すぐ確認）: カタログに新しい版のある、インストール済みのパッケージ。取ってあるカタログとインストール済みのものをサーバーの中で比べ（インストール済みの一覧は外に送らない）、カタログを取り直すのは `refresh=true` のときか、`check_updates` が有効で前の取得から `update_check_hours` 経ったときだけ。取れなかったカタログは `code` で知らせ、前に確かめた結果を `checked_at` つきで使う。
- `POST /api/v1/store/install`: `{"catalog": "official", "kind": "plugin" | "theme", "id": "...", "version": "..."}`（`version` を省くとこのサーバーで動く最新版）。ZIP を取得し、カタログの `size`・`sha256` と、中身の ID・バージョン・署名の鍵・`capabilities`（テーマは `csp`）がカタログと一致するときだけ入れます。同じ ID のものは置き換えます（更新）。有効化はしません。署名を必須にしていないサーバー（`require_signatures = false`）でも、ストアからは署名の無いものを入れません。失敗の `code` は `catalog_*`・`package_not_found`・`version_not_found`・`incompatible_version`・`package_fetch_failed`・`package_mismatch`・`package_invalid`・`plugins_disabled` です。監査ログ（`plugin.install` / `theme.install`）の `details.source` に取得元が残ります。

Admin Studio では、テーマ・プラグインの画面の**ストア**のタブがこれらを使います（[admin-settings.md](admin-settings.ja.md#ストアテーマプラグインの画面)）。

| キー                 | 既定値    | 説明                                                                                                                                                                                                               |
| -------------------- | --------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `enabled`            | `true`    | `false` でストアを止める（API は `404 store_disabled`）。カタログを取得するのは、管理者がストアのタブか Admin Studio を開いたとき（`check_updates`）と、API を呼んだときだけで、起動時や裏では取得しない           |
| `max_catalog_bytes`  | `1048576` | `catalog.json` の大きさの上限（バイト）                                                                                                                                                                            |
| `timeout_secs`       | `15`      | 1 回の取得のタイムアウト（秒）                                                                                                                                                                                     |
| `check_updates`      | `true`    | 更新の確認。管理者が Admin Studio を開いたとき、前の取得から `update_check_hours` 経っていればカタログを取り直す。`false` で自動の確認を止める（「今すぐ確認」は使える）。起動時・裏・訪問者のアクセスでは取らない |
| `update_check_hours` | `24`      | 更新の確認の間隔（時間。1 以上）                                                                                                                                                                                   |
| `catalogs`           | 公式      | 読むカタログ（`[[store.catalogs]]`）。書かなければ公式のカタログ（下記）を読む。書くと置き換わる（公式も読むなら並べて書く）。空（`catalogs = []`）だと、`enabled = false` でなければ起動しない                    |

`[[store.catalogs]]` の項目:

| キー         | 説明                                                                                    |
| ------------ | --------------------------------------------------------------------------------------- |
| `name`       | 識別名（英小文字・数字・`-`・`_`。重複不可）                                            |
| `url`        | `catalog.json` の URL（`https://` のみ）。署名は同じ URL に `.sig` を付けた場所から取る |
| `public_key` | カタログの署名を確かめる Ed25519 公開鍵（32 バイトの hex）                              |

公式のカタログを読むだけなら、`enabled` だけで足ります。

```toml
[store]
enabled = true
```

既定の公式のカタログは次のとおりです（[AegisCMS-Store](https://github.com/takumi-mr/AegisCMS-Store) が公開）。ほかのカタログを足すときは、公式のものも並べて書きます。

```toml
[[store.catalogs]]
name = "official"
url = "https://takumi-mr.github.io/AegisCMS-Store/catalog.json"
public_key = "f0addc0ea8e0d47a0fa8706ccb06e8352e3042174228cb567a92ec6c30ec15e9"

[[store.catalogs]]
name = "mine"
url = "https://example.com/aegis-store/catalog.json"
public_key = "<64 文字の hex>"
```

- 取得は公開された IP アドレスにだけ接続し、リダイレクトは 3 回まで・`https://` の公開されたホストだけを追います。環境変数のプロキシは使いません。社内ネットワークに置いたカタログは読めません。
- 署名が正しくない・`schema_version` が読めない・期限（`expires_at`）切れ・前に受け入れたものより古い（`sequence`）カタログは使いません。一覧の応答の `catalogs` に理由（`code`）が出ます。受け入れた `sequence` は DB（`_aegis_settings` の `store.catalog_sequences`）に残ります。

### 2.29 `[adjacent_articles]` — 前後の記事

記事のページで、前の記事・次の記事としてどの記事にリンクするか。テーマには `prev_article` / `next_article` として渡り、プラグイン（`official-post-navigation` など）にも `on-render-page` で同じ記事が渡ります。

| キー              | 型     | 既定値           | 説明                                                           |
| ----------------- | ------ | ---------------- | -------------------------------------------------------------- |
| `same_category`   | bool   | `true`           | 記事と同じカテゴリから選ぶ。カテゴリの無い記事は全記事から選ぶ |
| `fallback_to_all` | bool   | `true`           | 同じカテゴリに前（または次）の記事が無ければ、全記事から選ぶ   |
| `order_by`        | string | `"published_at"` | `"published_at"`（公開日時）か `"created_at"`（作成日時）      |

Admin Studio（Settings › Site）で、再起動せずにそれぞれを変えられます。その値は DB に残り、この節より優先されます。v0.13.0 までは、これらを `[plugins.settings.official-post-navigation]`（`mode = "category"` / `"date"`・`fallback_to_all`・`order_by`）から読んでいました。この節で書いていない項目は今もそこから読み、起動時に警告を出します。こちらに移してください。

```toml
[adjacent_articles]
same_category = true
fallback_to_all = true
order_by = "published_at"
```

### 2.30 `[i18n]` — コンテンツの多言語対応

[多言語対応の設計](i18n.ja.md)。翻訳版はコンテンツ API で作れ、公開サイトは言語の接頭辞（`/en/...`）の下で出します。Admin Studio では編集画面の「翻訳」パネルで編集できます。

| キー             | 既定     | 説明                                                                                                                          |
| ---------------- | -------- | ----------------------------------------------------------------------------------------------------------------------------- |
| `default_locale` | `"en"`   | 原文の言語。`locales` に含める                                                                                                |
| `locales`        | `[]`     | サイトが持つ言語（`ja`・`pt-br` など）。空なら多言語対応は無効                                                                |
| `fallback`       | `"hide"` | 訳が無いとき: `"hide"`（詳細は 404、一覧・フィードに出さない）/ `"default"`（既定の言語の内容を出し、`canonical` はその URL） |

言語コードがサーバーの使っている URL の名前や、型の `public_path` と重なると、起動しません。

`[i18n.translation]` は自動翻訳の設定です（プラグインの `translate` フック。[多言語対応の設計 6](i18n.ja.md#6-自動翻訳)）。`locales` が必要です。

| キー       | 既定       | 説明                                                                                                                              |
| ---------- | ---------- | --------------------------------------------------------------------------------------------------------------------------------- |
| `provider` | （なし）   | `"plugin:<名前>"`: `translate` フックを持つプラグイン（`[plugins].enabled` にあること）。省略すると手動の翻訳だけ                 |
| `trigger`  | `"manual"` | `"manual"`（頼んだ時だけ）/ `"on_publish"`（原文を公開・更新した時）                                                              |
| `publish`  | `"draft"`  | `"draft"`（いつも下書きで止める）/ `"auto"`（原文が公開済みで、手で直した所が無く、検査を通ったときに公開する。それ以外は下書き） |

`provider` のプラグインが読み込まれていない・フックを持たないと、起動しません。

## 3. 完全な設定例

すべての項目を明示した、そのままパース可能な設定例です。

```toml
[server]
host = "127.0.0.1"
port = 8080
base_path = ""

[database]
backend = "sqlite"
url = "sqlite://aegis.db?mode=rwc"
max_connections = 10

[storage]
backend = "local"
max_upload_mb = 10

[storage.local]
upload_dir = "data/uploads"
public_url_prefix = "/uploads"

[storage.s3]
bucket = "aegis-bucket"
region = "auto"
# endpoint = "https://<account_id>.r2.cloudflarestorage.com"
access_key_id = ""
secret_access_key = ""
force_path_style = false
# public_url_prefix = "https://cdn.example.com"

[cache]
backend = "memory"
default_ttl_secs = 3600

[cache.redis]
url = "redis://127.0.0.1:6379"
timeout_ms = 2000

[paths]
schemas_dir = "schemas"
plugins_dir = "plugins"
admin_dist_dir = "admin/dist"

[runtime]
enable_wasm_plugins = true
default_max_memory_mb = 16
default_max_fuel_units = 100000000
default_timeout_ms = 250
instance_pool_size = 64
pool_max_memory_mb = 64

[plugins]
enabled = []

[security]
enforce_external_link_rel = true
open_external_links_in_new_tab = false
internal_domains = []
enforce_image_lazy_loading = true
enforce_image_async_decoding = true

[audit]
enabled = true
sinks = ["database"]
trust_forwarded_for = false
retention_days = 0
purge_interval_secs = 3600

[auth.login_rate_limit]
enabled = true
max_failures_per_user = 5
max_failures_per_ip = 20
window_secs = 900
lockout_secs = 900

[auth.oidc]
enabled = false
display_name = "SSO"
issuer_url = ""
client_id = ""
client_secret = ""
redirect_url = ""
scopes = ["openid", "profile", "email"]
username_claim = "preferred_username"
auto_create_users = true
default_role = "viewer"
role_claim = ""
post_login_redirect = "/admin/"

[auth.oidc.role_mapping]

[auth.saml]
enabled = false
display_name = "SSO"
entity_id = ""
acs_url = ""
idp_entity_id = ""
idp_sso_url = ""
idp_certificates = []
name_id_format = ""
username_attribute = ""
email_attribute = "email"
display_name_attribute = "displayName"
auto_create_users = true
default_role = "viewer"
role_attribute = ""
post_login_redirect = "/admin/"

[auth.saml.role_mapping]

[auth.registration]
enabled = false
admin_url = ""
default_role = "viewer"
require_approval = true
allowed_email_domains = []
token_ttl_secs = 86400
max_per_ip_per_hour = 5

[commerce]
enabled = false
product_type = "product"
currency = "jpy"
public_url = ""
provider = "manual"
reservation_minutes = 60
max_quantity_per_item = 99
max_items = 50
max_orders_per_ip_per_hour = 20
low_stock_threshold = 5

[commerce.manual]
instructions = "ご注文ありがとうございます。お支払い方法はメールでご案内します。"
payment_due_hours = 72

[commerce.stripe]
secret_key = ""
webhook_secret = ""
api_base = "https://api.stripe.com"
async_payment_due_hours = 72

[notifications]
enabled = false
channels = ["email"]
locale = "en"
# templates_dir = "notifications"
disabled_events = []
max_attempts = 3
html = true

[notifications.queue]
persistent = true
poll_interval_secs = 10
retention_days = 7

[notifications.email]
smtp_host = ""
smtp_port = 0
tls = "starttls"
username = ""
password = ""
from = ""
reply_to = ""
staff_recipients = []
timeout_secs = 15

# [[notifications.audit.rules]]
# action = "session.create"
# outcomes = ["success"]
# roles = ["admin"]

[tags]
enabled = true
max_per_content = 20

[newsletter]
enabled = false
max_per_ip_per_hour = 10
confirm_ttl_hours = 48
locale = "en"

[consent]
enabled = false
layout = "banner"
position = ""
delay_ms = 0
cookie_days = 180
policy_url = ""
message = ""
reopen_button = true
revision = 1

[embed]
frame_domains = []
consent = ""
consent_exempt = []

[comments]
enabled = false
content_types = ["article"]
max_depth = 3
max_length = 5000
close_after_days = 0
notify_author = true
notify_staff = true
avatars = "none"
avatar_default = "identicon"
reject_duplicates = true

[comments.moderation]
require_approval = true
auto_approve_known = true
max_links = 2
hold_words = []
spam_words = []
max_per_ip_per_hour = 10

[search]
enabled = true
index_dir = "data/search"
content_types = ["article", "page"]

[headless]
enabled = false
content_types = ["article", "page"]
max_page_size = 100
cache_max_age = 60
rate_limit_per_minute = 600

[analytics]
enabled = false
retention_days = 400
flush_interval_secs = 30
exclude_paths = []

[contact]
enabled = false
retention_days = 365
max_per_ip_per_hour = 5
max_links = 3
spam_words = []
notify_staff = true
locale = "en"

[[contact.forms]]
name = "default"
title = "Contact"
description = ""
submit_label = "Send"
success_message = "Thank you. We have received your message."
auto_reply = false
subject_field = "subject"

[[contact.forms.fields]]
name = "name"
label = "Name"
type = "text"
required = true

[[contact.forms.fields]]
name = "email"
label = "Email"
type = "email"
required = true

[[contact.forms.fields]]
name = "subject"
label = "Subject"
type = "text"
required = false

[[contact.forms.fields]]
name = "message"
label = "Message"
type = "textarea"
required = true
```

---

## 4. リバースプロキシ配下での運用

nginx / Caddy / ALB などのリバースプロキシの後ろで、サブドメイン（`cms.example.com`）のルートにも、サブパス（`example.com/cms/`）にも公開できます。公開サイト（`/`）、Admin Studio（`/admin/`）、API（`/api/v1`）、アップロード（`/uploads`）、テーマアセット（`/theme/assets`）は同じオリジン・同じパスの配下で動きます。

### 4.1 サブドメインで公開する

例: `https://cms.example.com/`

`[server]` の設定は不要です。プロキシから AegisCMS にそのまま転送してください（下の nginx の例）。

### 4.2 サブパスで公開する

例: `https://example.com/cms/`

`[server].base_path` に公開するパスを指定します。

```toml
[server]
base_path = "/cms"
```

- サーバーが生成する URL（テーマのリンク、アップロードしたファイルの URL、`/admin` のリダイレクト、SSO ログイン後の戻り先）にベースパスが付きます。
- プロキシはパスを**そのまま**（`/cms/...` のまま）転送してください。ベースパスを取り除いて転送する設定でも動きますが、ベースパスと同じ名前のスラッグ（`/cms/cms`）が開けなくなります。ベースパスの無いリクエスト（`/api/v1/health` など）もそのまま受け付けるため、コンテナのヘルスチェックは変更不要です。
- 独自テーマのテンプレートでは、リンクにグローバル変数 `base_path` を付けてください（`<a href="{{ base_path }}/articles/{{ item.slug }}">`。[テーマガイド](./theme_and_publishing_guide.ja.md#テンプレートで使えるグローバル変数)）。
- 本文に手で書いたルート起点のリンク（`/about` など）は書き換えません。`/cms/about` のようにベースパスを含めて書いてください。
- アップロードしたファイルの URL はベースパス込みで本文に保存されます。**後から `base_path` を変えると、保存済みのコンテンツ内の画像・リンクは古いパスのまま**になるため、運用開始前に決めてください。

### 4.3 Admin Studio の接続先

本番ビルドは、自分を配信したサーバー（`{サーバー}/admin/assets/*.js` から逆算したオリジンとベースパス）の `/api/v1` に接続するため、ドメインやベースパスごとのビルドは不要です。

Admin Studio だけを別の場所で配信する場合（例: `admin.example.com` から `example.com/cms` の API を使う）は、ビルド時に `VITE_AEGIS_SERVER_URL=https://example.com/cms` を指定してください（Docker では `docker build --build-arg VITE_AEGIS_SERVER_URL=...`）。API は Bearer トークンで認証しますが、**認証が要る API は既定で同一オリジンだけ**（CORS を返さない）なので、Admin Studio のオリジンを `[server].cors_origins = ["https://admin.example.com"]` に書いてください（4.3.1）。プレビューのテーマアセット・アップロード画像や SSO のログイン URL もこの URL を使います。

#### 4.3.1 CORS（`[server].cors_origins`）

| 対象                                                                                                                                                      | 既定（`cors_origins = []`）                                               | オリジンを書いたとき                                                                                         |
| --------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------ |
| 公開の読み取り（`GET` / `HEAD`。公開ページ・`/uploads/`・テーマの静的ファイルなど `/api/` の外と、`/api/v1/public/`・`/api/v1/search`・`/api/v1/health`） | 全オリジンに `Access-Control-Allow-Origin: *`                             | 同じ                                                                                                         |
| 認証が要る API・書き込み（`POST` / `PUT` / `PATCH` / `DELETE`）                                                                                           | CORS なし（同一オリジンだけ。ほかのオリジンのブラウザーは応答を読めない） | 書いたオリジンにだけ、そのオリジンの値を返し（`Vary: Origin`）、メソッドとプリフライトが求めたヘッダーを許す |

- 値は `https://admin.example.com` のようなオリジン（スキーム・ホスト・任意のポート。パスなし）。`"*"` を書くと前の動き（全オリジンに全メソッド）に戻る。不正な値だと起動しない。
- `Access-Control-Allow-Credentials` は返さない（認証は Cookie ではなく Bearer トークン）。
- 別のドメインで配信する Admin Studio、ヘッドレスのクライアントが認証つきの API を呼ぶときに、そのオリジンを足す。

### 4.4 あわせて確認する設定

| 設定                                                                  | 内容                                                                                                                                                                                       |
| --------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `[audit].trust_forwarded_for = true`                                  | 監査ログ・ログインのレート制限のクライアント IP を `X-Forwarded-For` から取る。無効のままだと全員がプロキシの IP として数えられ、IP 単位のロックが全ユーザーに効く                         |
| `[auth.oidc].redirect_url`                                            | 公開 URL（`https://cms.example.com/api/v1/auth/oidc/callback`、サブパスなら `https://example.com/cms/api/v1/auth/oidc/callback`）にする。既定の `127.0.0.1` のままでは IdP から戻れない    |
| `[auth.saml].entity_id` / `acs_url`                                   | 公開 URL にする（`https://cms.example.com/api/v1/auth/saml/acs`、サブパスなら `https://example.com/cms/api/v1/auth/saml/acs`）。応答の `Destination`・`Recipient` と一致しないと拒否される |
| `[auth.oidc].post_login_redirect` / `[auth.saml].post_login_redirect` | `/` で始まる値（既定の `/admin/`）にはベースパスが自動で付く。Admin Studio を別の場所に置く場合は絶対 URL（`https://admin.example.com/admin/`）                                            |
| `[security].internal_domains`                                         | 本文中の自サイトへの絶対 URL を外部リンク扱い（`rel="noopener ..."` 付与）にしないよう、`["example.com"]` のように指定（サブドメインも含めて内部扱い）                                     |
| `[storage].max_upload_mb`                                             | プロキシ側の上限（nginx の `client_max_body_size` など）も同じ値以上にする                                                                                                                 |

nginx の例（サブドメイン）:

```nginx
server {
    listen 443 ssl;
    server_name cms.example.com;

    client_max_body_size 10m;  # [storage].max_upload_mb に合わせる

    location / {
        proxy_pass http://127.0.0.1:8080;
        proxy_set_header Host $host;
        # AegisCMS は先頭のアドレスを使うため、クライアントが送った値は引き継がない
        proxy_set_header X-Forwarded-For $remote_addr;
        proxy_set_header X-Forwarded-Proto $scheme;
    }
}
```

nginx の例（サブパス、`base_path = "/cms"`）:

```nginx
server {
    listen 443 ssl;
    server_name example.com;

    client_max_body_size 10m;

    # proxy_pass に URI（末尾の / など）を付けないことで、/cms/... のまま転送する
    location /cms/ {
        proxy_pass http://127.0.0.1:8080;
        proxy_set_header Host $host;
        proxy_set_header X-Forwarded-For $remote_addr;
        proxy_set_header X-Forwarded-Proto $scheme;
    }
    location = /cms {
        return 308 /cms/;
    }
}
```

> [!NOTE]
> `X-Forwarded-For` はクライアントが自由に設定できます。`trust_forwarded_for` を有効にする場合は、AegisCMS に直接アクセスできないようにし（`[server].host = "127.0.0.1"` やファイアウォール）、上の例のようにプロキシ側で受け取った `X-Forwarded-For` を上書きしてください（`$proxy_add_x_forwarded_for` は受け取った値の後ろに追記するため、先頭を偽装できます）。プロキシを多段にする場合は、最も外側のプロキシで上書きしてください。

### 4.5 Caddy でまとめて公開する（`deploy/`）

[`deploy/`](../deploy) に、AegisCMS と Caddy（Let's Encrypt の証明書を自動で取得・更新）を Docker Compose で起動する構成があります。`deploy/sites.toml` にドメインとサイトの設定を書き、`./deploy.sh up` で起動します。サイトごとに AegisCMS のコンテナを分けるので、`[[sites]]` を足すだけで複数のサイト（ドメイン）を同じサーバーで公開できます。各サイトの `aegis.toml` は `aegis-server deploy generate` が `config/docker.toml` を土台に生成し、`[audit].trust_forwarded_for = true` を設定します。手順は [deploy/README.md](../deploy/README.ja.md)。

---

### 4.6 使っている CMS を特定されにくくする

攻撃者の自動スキャンは、製品名・バージョン・決まった URL から CMS を判定して既知の脆弱性を試します。次の設定で手がかりを減らせます（隠すだけなので、アップデート・二段階認証・管理画面への経路の制限の代わりにはなりません）。

| 設定                                            | 効果                                                                                                                                                                                                                                                                                                                                                         |
| ----------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `[server].admin_path = "/<推測されにくい名前>"` | Admin Studio を別のパスで配信する。既定の `/admin` は Admin Studio ではなくなる（公開サイトの 404）。同じ名前のスラッグの固定ページは開けなくなる                                                                                                                                                                                                            |
| `[server].namespace = "<好きな名前>"`           | 公開ページの HTML・CSS・JS に出る識別子の接頭辞（`aegis-consent` → `<名前>-consent`、`/_aegis/consent.js` → `/_<名前>/consent.js`、`window.AegisConsent` → `window.<名前>Consent` など）を変える。既定は `cms`（`aegis` を指定すると元の名前のまま）。HTML・CSS・JS の応答が返る直前に置き換えるので、テンプレートや自作テーマは `aegis-` と書いたままでよい |
| `[theme].show_powered_by = false`               | 組み込みテンプレートと同梱テーマのフッターから「Powered by AegisCMS」などの表記を消す                                                                                                                                                                                                                                                                        |
| `[theme].show_admin_link`                       | 公開ページ（組み込みテンプレートと同梱テーマのヘッダー・フッター）に Admin Studio へのリンクを出すか。**未指定なら、`admin_path` が既定の `/admin` のときだけ出す**（パスを変えたのは隠すためなので、変えたらリンクも出さない）。`true` で変えたパスへのリンクを出し、`false` でパスが既定でも出さない                                                       |

- `namespace` の置き換え対象は、`text/html`・`text/css`・JavaScript の応答（`/api/`・Admin Studio・アップロードは除く）の `aegis-`・`aegis_`・`aegis:`・`/_aegis/`・`AegisConsent` のような名前・`AEGIS_` で始まる定数名です。記事の本文に同じ形の文字列（例: コード例の `aegis-server`）があると、それも置き換わります。HTML の応答ではない記事本文の HTML も、その文字列だけを置き換えます（Atom フィードの `<content>`、コンテンツ API・ヘッドレス API の `rendered_html` / `html`。`blocks` などほかの JSON の値は保存したまま）。URL の一部（`/aegis-…`）と製品名の `AegisCMS` は置き換えません。変えると保存済みの Cookie・localStorage（同意の選択、カート）は引き継がれず、テーマの CSS を `aegis-` 以外の名前に直書きしている場合は合わせて直してください。
- 変えたパスを `robots.txt` に書かないでください（`Disallow` に書くとパスが公開されます）。既定の `robots.txt` の `Disallow: /admin/` はそのままで構いません。
- `[auth.oidc]` / `[auth.saml]` の `post_login_redirect` が既定（`/admin/`）のままなら、新しいパスに自動で合わせます。`[auth.registration].admin_url` を書いている場合は新しいパスに直してください。
- `admin_path` を変えたら、ブックマークや IdP に登録した戻り先 URL も更新してください。
- `GET /api/v1/health` は製品名とバージョンを `admin` のセッションにだけ返します。あわせてリバースプロキシで `/health`・`/api/v1/health`・`/metrics` を外部から遮断し（`deploy/` の Caddy 構成では既定で遮断。[deploy/README.md](../deploy/README.ja.md#5-運用)）、Admin Studio のパスを IP 制限や VPN で守るとより効果的です。

## 5. 管理画面から設定する動的サイト・SEO設定

サーバーの再起動を伴わずに即時反映できるよう、サイトの基本情報および検索エンジン・Bot制御はデータベースの `_aegis_settings` テーブルに保存され、Admin Studio の「設定」画面からリアルタイムに変更できます。

### 5.1 一般設定 (`site.*`)

| 項目名     | DB キー        | 説明                                                                                           |
| ---------- | -------------- | ---------------------------------------------------------------------------------------------- |
| サイト名   | `site.title`   | 公開サイトおよび管理画面のタイトル表示                                                         |
| ファビコン | `site.favicon` | `<link rel="icon">` で読み込むアイコン画像 URL（メディアライブラリから選択またはアップロード） |

### 5.2 SEO & Bot 対策設定 (`seo.*`)

| 項目名                     | DB キー                  | 型 / 値の形式                          | 既定値                  | 説明                                                                                                  |
| -------------------------- | ------------------------ | -------------------------------------- | ----------------------- | ----------------------------------------------------------------------------------------------------- |
| インデックス全体除外       | `seo.noindex_all`        | `"true"`                               | `"false"`               | 有効時、サイト全体の `<head>` に `noindex, nofollow` を強制注入（開発環境や非公開環境向け）           |
| Canonical Base URL         | `seo.canonical_base_url` | URL 文字列                             | `""`                    | サイトの正規ドメイン（例: `https://example.com`）。設定時、全ページに `<link rel="canonical">` を出力 |
| デフォルト Meta 説明文     | `seo.meta_description`   | 文字列（最大 500 文字）                | `""`                    | ページ個別の要約がない場合にフォールバック出力される `<meta name="description">`                      |
| デフォルト Meta キーワード | `seo.meta_keywords`      | 文字列（カンマ区切り）                 | `""`                    | `<meta name="keywords">` の出力                                                                       |
| デフォルト OGP 画像        | `seo.og_image`           | 画像 URL                               | `""`                    | SNS シェア時のデフォルトアイキャッチ画像（メディアライブラリから選択可能）                            |
| Twitter Card 種別          | `seo.twitter_card`       | `"summary"` \| `"summary_large_image"` | `"summary_large_image"` | Twitter / X 共有時のカード表示形式                                                                    |
| カスタム robots.txt        | `seo.robots_txt`         | テキスト（最大 64 KB）                 | 空（自動生成）          | クローラー巡回制御。空の場合は安全なデフォルトルールおよび動的 Sitemap 参照を出力                     |

> [!TIP]
> Admin Studio の SEO 設定画面では「標準設定」「開発環境（全ブロック）」「生成AIクローラー拒否」のワンクリックプリセットが用意されており、安全かつ迅速に `robots.txt` を構成できます。

### 5.3 システム運用設定 (`system.*`)

サーバープロセスの再起動を行わずに、Admin Studio の「設定 › システム」から即時反映できます。設定値はデータベースの `_aegis_settings` に保存され、設定ファイル（TOML）の初期値をオーバーライドします。

| 項目名                 | DB キー                       | 型 / 値の形式            | 既定値                                        | 説明                                                                                                                    |
| ---------------------- | ----------------------------- | ------------------------ | --------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------- |
| メンテナンスモード     | `system.maintenance_mode`     | `"true"` \| `"false"`    | `"false"`                                     | 有効時、一般リクエストに対し `503 Service Unavailable` とメンテナンス画面を返却。管理画面や管理者は通常通りアクセス可能 |
| メンテナンスメッセージ | `system.maintenance_message`  | 文字列（最大 1000 文字） | `"Site is currently under maintenance..."`    | メンテナンス画面に表示する案内メッセージ                                                                                |
| 最大アップロードサイズ | `system.max_upload_mb`        | 整数 (1〜1024)           | `[storage].max_upload_mb`                     | アセットアップロード時の最大ファイルサイズ（MB）                                                                        |
| キャッシュ有効化       | `system.cache_enabled`        | `"true"` \| `"false"`    | `[cdn].enabled`                               | 公開ページのレスポンスキャッシュの有効/無効                                                                             |
| キャッシュ TTL         | `system.cache_ttl_secs`       | 整数（秒）               | `[cache].default_ttl_secs`                    | 公開ページの `Cache-Control: max-age={ttl}` の秒数                                                                      |
| 新規ユーザー登録受付   | `system.registration_enabled` | `"true"` \| `"false"`    | `[auth.registration].enabled`                 | Admin Studio ログイン画面からの自己アカウント新規登録受付の可否                                                         |
| ログイン試行制限回数   | `system.max_login_attempts`   | 整数 (0 で無制限)        | `[auth.login_rate_limit].max_failures_per_ip` | 同一 IP アドレスからの最大ログイン失敗許容回数                                                                          |
| コメント投稿受付       | `system.comments_enabled`     | `"true"` \| `"false"`    | `[comments].enabled`                          | 公開サイトからの新規コメント投稿受付の一時停止/再開                                                                     |
| 掲示板投稿受付         | `system.forum_enabled`        | `"true"` \| `"false"`    | `[forum].enabled`                             | フォーラムへの新規スレッド・返信投稿受付の一時停止/再開                                                                 |
