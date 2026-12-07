[← ドキュメント一覧に戻る](README.ja.md)

[English](plugin_abi_specification.ja.md) | **日本語**

# AegisCMS WebAssembly プラグイン 共通 ABI 仕様書 (ABI Specification)

本ドキュメントは、AegisCMS のゼロ・トラスト WebAssembly プラグインとホストランタイム (`aegis-runtime`) 間で取り交わされる低レイヤー ABI (Application Binary Interface)、メモリモデル、ホスト API、ライフサイクルフック、およびデータ交換規約を定義する言語非依存の標準仕様書です。

Rust のみならず、**AssemblyScript**、**TinyGo**、**C/C++**、**Zig** などの任意の WebAssembly 対応言語でプラグインや SDK を実装する際の準拠標準となります。

---

## 1. アーキテクチャと実行モデル

AegisCMS のプラグインシステムは、Bytecode Alliance 製 WebAssembly ランタイム `Wasmtime` をホストエンジンとして採用しています。

- **サンドボックス隔離**: プラグインはゲストの 32bit リニアメモリ空間内に完全に隔離され、ホストの物理メモリや OS リソースへの直接アクセスは不可能です。
- **インスタンス完全分離**: フック呼び出しごとに独立した `Store` および `Instance` が生成され、状態の汚染やプラグイン間メモリ共有を防ぎます（永続状態はホスト提供の KVS を使用）。
- **ゼロ・トラスト実行制御**:
    - **Fuel（CPU クォータ）**: 各フック呼び出しで使用可能な命令数を厳格に制限（無限ループや DoS 対策）。
    - **非同期タイムアウト**: 指定ミリ秒（例: 250ms）を超過したフック呼び出しはホストによって強制終了。
    - **ケイパビリティガード**: `plugin.manifest.json` で宣言されていないネットワークやストレージアクセスは、ホスト API 呼び出し時に即座に遮断。

---

## 2. メモリ管理 & パスバイバリュー規約

### 2.1 WebAssembly メモリエクスポート

プラグインモジュールは、自身のリニアメモリを `"memory"` という名前で必ずエクスポートする必要があります。

```wat
(export "memory" (memory 0))
```

### 2.2 メモリアロケータエクスポート (`allocate`)

ホストがプラグインへ文字列や JSON データを書き込む領域を確保するため、プラグインは以下のシグネチャを持つアロケーション関数を必ずエクスポートしなければなりません。

```text
allocate(len: i32) -> i32
```

- **引数**:
    - `len` (i32): 確保したいバイトサイズ。
- **戻り値**:
    - 確保されたゲストリニアメモリ上の先頭オフセットアドレス (`ptr`: i32)。
    - メモリ枯渇等で確保に失敗した場合は `0` を返します。

### 2.3 ホストからゲストへのデータ渡し手順

1. ホストはプラグインのエクスポート関数 `allocate(len)` を呼び出し、必要なバイト長 `len` 分のバッファをゲストメモリ内に確保させます。
2. ホストは返却された先頭アドレス `ptr` を起点として、UTF-8 エンコードされた JSON バイト列をゲストメモリに直接書き込みます。
3. ホストは対象のライフサイクルフック関数（例: `on_before_save(ptr, len)`）を呼び出します。
4. ゲスト側は `ptr` から `len` バイトを読み取り、JSON をデシリアライズします。使用後の入力バッファはゲスト側の責任でメモリ解放または GC に委ねます。

### 2.4 ゲストからホストへの結果返却 (Fat Pointer パッキング)

ライフサイクルフック関数は、変換後のデータや実行結果を単一の **64bit 符号付き整数 (`i64`)** にパックしてホストへ返却します。

#### パッキング規則

- **上位 32bit**: 結果データが格納されたゲストメモリの先頭ポインタ (`ptr` as i32)
- **下位 32bit**: 結果データのバイト長 (`len` as u32)

```text
packed_result (i64) = ((ptr as i64) << 32) | ((len as u32) as i64)
```

#### 各言語でのパッキング実装例

- **Rust**:
    ```rust
    ((ptr as i64) << 32) | ((len as u32) as i64)
    ```
- **AssemblyScript**:
    ```typescript
    ((ptr as i64) << 32) | ((len as i64) & 0xFFFFFFFF)
    ```
- **TinyGo / Go**:
    ```go
    (int64(ptr) << 32) | (int64(uint32(length)) & 0xFFFFFFFF)
    ```

#### ホスト側のアンパック処理

ホストは受け取った `i64` から `(packed >> 32) as i32` でポインタを、`packed as u32` でバイト長を復元し、ゲストメモリから結果バイト列を読み取ります。

---

## 3. ホスト API インポート仕様 (`host` モジュール)

プラグインは、ホスト環境から提供される機能を以下のインポートシグネチャを通じて利用できます。モジュール名はすべて `"host"` です。

**インポートできるのは以下の `host` モジュールの関数だけです。** それ以外（`env.abort`、`wasi_snapshot_preview1.*` など）をインポートするモジュールは読み込み時に拒否されます。

- AssemblyScript: 既定の `env.abort` を `asconfig.json` の `"use": ["abort=assembly/sdk/host/abort"]` で SDK の実装に差し替える。
- TinyGo: `-target=wasm-unknown` でビルドする（`wasi` ターゲットは WASI をインポートする）。

モジュールが `_initialize`（引数・戻り値なし）をエクスポートしている場合、ホストはインスタンス化の直後、他のエクスポートより先に呼び出します（WASI のリアクター形式の慣例。TinyGo の `wasm-unknown` はランタイムとグローバル変数をここで初期化する）。

### 3.1 `host.log`

ホストの構造化ログ機構（`tracing`）経由で安全にログを出力します。

```text
(import "host" "log" (func (param i32 i32 i32)))
```

- **引数**:
    - `level` (i32): ログレベル
        - `0`: DEBUG
        - `1`: INFO
        - `2`: WARN
        - `3` (またはその他): ERROR
    - `ptr` (i32): ログメッセージ文字列 (UTF-8) の先頭ポインタ
    - `len` (i32): ログメッセージ文字列のバイト長

### 3.2 `host.http_check_allowed`

アクセス先 URL がプラグインマニフェストの `capabilities.network.allowed_domains` で許可されているかをホスト側で検証します。

```text
(import "host" "http_check_allowed" (func (param i32 i32) (result i32)))
```

- **引数**:
    - `ptr` (i32): 検証対象 URL 文字列 (UTF-8) の先頭ポインタ
    - `len` (i32): URL 文字列のバイト長
- **戻り値** (i32):
    - `1`: 許可 (Allowed)
    - `0`: 拒否 (Denied / 不正な URL)

### 3.3 `host.kv_set`

プラグインの名前の下の Key-Value ストアへデータを永続化・更新します（ホストがキーにプラグインの名前を付けます）。マニフェストの `capabilities.storage.kv_namespace` で KV を使うことを宣言している必要があります。

```text
(import "host" "kv_set" (func (param i32 i32 i32 i32) (result i32)))
```

- **引数**:
    - `k_ptr` (i32): キー文字列 (UTF-8) の先頭ポインタ
    - `k_len` (i32): キー文字列のバイト長
    - `v_ptr` (i32): 値文字列 (UTF-8) の先頭ポインタ
    - `v_len` (i32): 値文字列のバイト長
- **戻り値** (i32):
    - `0`: 成功 (Ok)
    - `1`: 権限不足 (Denied: マニフェストに storage 権限が未宣言)
    - `2`: エラー (Internal Error: メモリアクセス失敗やロック競合)
- 値はサーバーの `[cache]` バックエンドに保存されます（`redis` なら再起動後も残る）。

### 3.4 ゲストメモリへ結果を返すインポートの共通規約

`kv_get` / `http_fetch` / `config_get` は結果の長さが事前に分からないため、ホストがゲストの `allocate` エクスポートを呼んで領域を確保し、そこへ UTF-8 の結果を書き込んで `(ptr << 32) | len` の `i64` を返します。ゲストは読み終えたら領域を解放します（Rust SDK の `abi::read_bytes_from_host`）。`0` は「値なし」、負の値はエラーです。

### 3.5 `host.kv_get`

```text
(import "host" "kv_get" (func (param i32 i32) (result i64)))
```

- **引数**: キー文字列 (UTF-8) の `ptr`, `len`（ネームスペースはホストが付ける）
- **戻り値** (i64): 値の `(ptr << 32) | len`、未設定なら `0`、権限不足（storage 未宣言）は `-1`、エラーは `-2`

### 3.6 `host.http_fetch`

`allowed_domains` で許可された宛先へ HTTP リクエストを送ります。

```text
(import "host" "http_fetch" (func (param i32 i32) (result i64)))
```

- **引数**: リクエスト JSON の `ptr`, `len`
    ```json
    { "method": "POST", "url": "https://hooks.slack.com/services/…",
      "headers": { "Content-Type": "application/json" }, "body": "{\"text\":\"hi\"}" }
    ```
- **戻り値** (i64): 応答 JSON `{"status": 200, "headers": {"content-type": "…"}, "body": "…"}`、または失敗時 `{"error": "<理由>"}` の `(ptr << 32) | len`（書き込めなければ `0`）
- **制限**: メソッドは GET / POST / PUT / PATCH / DELETE、本文は送受信とも 1 MiB、1 回 10 秒、1 回のフック呼び出しで 8 回まで。待ち時間はフックの `execution_timeout_ms` に含まれる
- **宛先の制限**: `http` / `https` だけで、ポートは `https` が 443、`http` が 80 か 8080 だけ。内部の IP アドレス（ループバック・プライベート・リンクローカルなど。ホスト名が解決される先も）へは通信しない。リダイレクトは 3 回までホストが追い、**移った先ごと**に許可ドメインと上の制限を確認する（許可されていない先へ移るときはエラー）

### 3.7 `host.config_get`

サーバーの `[plugins.settings.<プラグイン名>]` の値を読みます。

```text
(import "host" "config_get" (func (param i32 i32) (result i64)))
```

- **引数**: キー文字列の `ptr`, `len`
- **戻り値** (i64): 値（文字列はそのまま、それ以外は JSON）の `(ptr << 32) | len`、未設定なら `0`

---

## 4. ライフサイクルフック仕様 (ゲストエクスポート関数)

プラグインは、実行したいフックに対応する以下の関数をエクスポートします。マニフェストの `capabilities.hooks` に該当フック名（ケバブケース）が宣言されている場合のみホストから呼び出されます。

| マニフェストフック名      | Wasm エクスポート関数名   | 引数                   | 戻り値 | 役割                                                       |
| ------------------------- | ------------------------- | ---------------------- | ------ | ---------------------------------------------------------- |
| `on-before-save`          | `on_before_save`          | `(ptr: i32, len: i32)` | `i64`  | 記事保存直前の検証・値補正・保存拒否                       |
| `transform-content-ast`   | `transform_content_ast`   | `(ptr: i32, len: i32)` | `i64`  | ブロック AST 配列の変換・装飾                              |
| `on-render-page`          | `on_render_page`          | `(ptr: i32, len: i32)` | `i64`  | 公開ページ描画コンテキストの動的変更                       |
| `on-user-authenticated`   | `on_user_authenticated`   | `(ptr: i32, len: i32)` | `i64`  | ログイン成功後のロールマッピング・属性の補完・ログイン拒否 |
| `calculate-order`         | `calculate_order`         | `(ptr: i32, len: i32)` | `i64`  | 送料・税・割引の追加、注文の拒否                           |
| `on-order-status-changed` | `on_order_status_changed` | `(ptr: i32, len: i32)` | `i64`  | 注文の作成・状態の変化の通知                               |
| `send-notification`       | `send_notification`       | `(ptr: i32, len: i32)` | `i64`  | 通知の配信チャネル（Slack・SMS など）                      |
| `on-content-published`    | `on_content_published`    | `(ptr: i32, len: i32)` | `i64`  | 予約公開などコンテンツ公開時の通知                         |
| `check-comment`           | `check_comment`           | `(ptr: i32, len: i32)` | `i64`  | コメントの審査（[4.8.1](#481-check_comment)）              |
| `translate`               | `translate`               | `(ptr: i32, len: i32)` | `i64`  | コンテンツの自動翻訳（[4.10](#410-translate)）             |
| `render-blocks`           | `render_blocks`           | `(ptr: i32, len: i32)` | `i64`  | 本文のカスタムブロックの HTML（[4.9](#49-render_blocks)）  |

### 4.1 `on_before_save`

記事がデータベースに保存される直前に呼び出されます。

- **入力**: UTF-8 JSON エンコードされた `PostContext`
- **戻り値**:
    - 成功時: 変更後の `PostContext` を UTF-8 JSON 化し、パックした `i64`
    - 保存拒否時: エラーエンベロープ `{"error": "<拒否理由メッセージ>"}` を UTF-8 JSON 化し、パックした `i64`
- **保存拒否の挙動**:
    - エラーエンベロープが返されると、ホストは記事の保存処理を即座に中断し、API は `422 Unprocessable Entity` を返します。

### 4.2 `transform_content_ast`

記事本文のブロック AST 配列を変換します。保存時および管理画面のリアルタイムプレビュー時に実行されます。

- **入力**: UTF-8 JSON エンコードされた `BlockNode[]` 配列
- **戻り値**: 変換後の `BlockNode[]` 配列を UTF-8 JSON 化し、パックした `i64`
- **注意事項**:
    - ブロック配列を変更しない場合、`0`（長さ 0 = 変更なし）を返すか、引数で渡された `(ptr, len)` をそのままパックして返却できます。入力の領域を解放した後は `(ptr, len)` を返さず、`0` を返してください（Rust SDK は読み取ると同時に解放するため `0` を返します）。
    - プレビューのたびに実行されるため、外部副作用（HTTP リクエストや KVS 書き込み）を持たせないでください。

### 4.3 `on_render_page`

一般公開ページ (`GET /`, `GET /articles/{slug}`) またはプレビュー全体のレンダリング直前に呼び出されます。

- **入力**: UTF-8 JSON エンコードされた `PageRenderContext`
- **戻り値**: 変更後の `PageRenderContext` を UTF-8 JSON 化し、パックした `i64`
- **注意事項**:
    - サイトタイトル (`site_title`)、追加 CSS (`extra_css`)、追加ヘッダー (`extra_head`)、テンプレート変数 (`variables`) を動的に更新できます。

### 4.4 `on_user_authenticated`

ログイン（パスワード・OpenID Connect）で資格情報を確認した後、セッションを発行する前に呼び出されます。

- **入力**: UTF-8 JSON エンコードされた `UserAuthContext`（`provider`, `user_id`, `email`, `display_name`, `role`, `metadata`。詳細は [プラグインフック](plugin_hooks.ja.md#23-userauthcontext)）
- **戻り値**:
    - 成功時: 変更後の `UserAuthContext` を UTF-8 JSON 化し、パックした `i64`（`role` / `display_name` / `email` / `metadata` がセッションに反映。`provider` / `user_id` の変更は無視）
    - ログイン拒否時: エラーエンベロープ `{"error": "<拒否理由メッセージ>"}`。API は `403 Forbidden` を返します
- **注意事項**:
    - `role` は `admin` / `editor` / `viewer` のいずれか。それ以外やトラップ・タイムアウトもログイン失敗になります（安全側に倒す）。

### 4.5 `calculate_order`

EC のカートの見積もり・注文の確定時に呼び出されます（[プラグインフック 1.5](plugin_hooks.ja.md#15-calculate-order)）。

- **入力**: `OrderContext` の JSON（[プラグインフック 2.5](plugin_hooks.ja.md#25-ordercontext--orderstatuschange)）
- **戻り値**: 変更後の `OrderContext`（反映されるのは `adjustments` と `metadata` のみ。`{"adjustments": [...]}` だけを返してもよい）、または注文を断るエラーエンベロープ `{"error": "<顧客に見せる理由>"}`

### 4.6 `on_order_status_changed`

注文の作成・状態の変化の後に呼び出されます。

- **入力**: `OrderStatusChange` の JSON
- **戻り値**: `0`（成功）、または `{"error": "..."}`（ログと監査ログに残るだけで、注文には影響しない）

### 4.7 `send_notification`

`[notifications].channels` に `"plugin:<名前>"` と書いたプラグインが、通知のたびに呼び出されます（[プラグインフック 1.7](plugin_hooks.ja.md#17-send-notification)）。

- **入力**: `NotificationMessage` の JSON

```json
{
  "kind": "audit.session.create",
  "recipient": { "type": "staff" },
  "subject": "【Shop】ログインをロックしました（root）",
  "body": "ログインをロックしました（root）\n\n日時: ...",
  "html": "<!DOCTYPE html>...",
  "data": { "audit": { "action": "session.create", "outcome": "failure", "details": { "locked": "username" } }, "site_name": "Shop" }
}
```

`recipient` は `{"type": "staff"}` か `{"type": "person", "email": "hanako@example.com", "name": "Hanako"}`。`html` は `[notifications].html = true` のときだけ入ります（無いものとして扱えるようにしてください）。

- **戻り値**:

| 戻り値                                 | 意味                                                                             |
| -------------------------------------- | -------------------------------------------------------------------------------- |
| `0`                                    | 送った                                                                           |
| `{"skipped": true}`                    | 扱わない通知（失敗ではない。監査ログにも残らない）                               |
| `{"error": "...", "permanent": false}` | 一時的な失敗。ホストが間隔を空けて再試行する（`permanent` を省略した場合も同じ） |
| `{"error": "...", "permanent": true}`  | 再試行しても変わらない失敗（設定の不備・相手の 4xx など）                        |

### 4.8 `on_content_published`

予約公開などでコンテンツが公開状態になった直後に呼び出されます。

- **入力**: `PublishedContent` の JSON（[5.8](#58-publishedcontent)）
- **戻り値**: `0`（成功）、または `{"error": "..."}`（ログと監査ログ `plugin.error` に残るだけで、公開処理には影響しない）

### 4.8.1 `check_comment`

公開サイトからコメントが投稿され、保存される前に呼び出されます（[プラグインフック 1.9](plugin_hooks.ja.md#19-check-comment)）。

- **入力**: `CommentSubmission` の JSON（`content_type`, `content_id`, `content_title`, `content_slug`, `parent_id`, `author_name`, `author_email`, `body`, `ip`, `user_agent`, `status`）
- **戻り値**: `{"verdict": "allow" | "hold" | "spam", "reason": "..."}`（何も返さない・`verdict` が無ければ `allow`）、または投稿を断るエラーエンベロープ `{"error": "<投稿者に見せる理由>"}`

---

### 4.9 `render_blocks`

マニフェストの `blocks` で宣言したカスタムブロックを HTML にします。公開ページなどの描画のたびに、プラグインごとに 1 回呼ばれます。

- **入力**: `{"blocks": [BlockNode, ...]}`（このプラグインのブロック。文書の順）
- **戻り値**: `{"html": [string | null, ...]}`（入力と同じ順。`null` や足りない分は表示しない）。長さ 0（何も返さない）は全部表示しない
- **失敗**: エラーエンベロープ `{"error": "..."}`。そのプラグインのブロックは表示されない
- 返した HTML はホストがサニタイズします（`<script>`・`on*` 属性・`javascript:` の URL などを除去）。

### 4.10 `translate`

`[i18n.translation].provider` に `"plugin:<名前>"` と書いたプラグインが、ホストが文字列をまとめて訳すたびに呼び出されます（[プラグインフック 1.11](plugin_hooks.ja.md#111-translate)）。

- **入力**: `{"source_locale": "en", "target_locale": "ja", "segments": [{"id": "title", "text": "...", "format": "plain" | "html"}]}`
- **戻り値**: `{"segments": [{"id": "title", "text": "..."}]}`（`id` は同じもの。順は問わないが、足りない・余る・重なる `id` は失敗）
- **失敗**: `{"error": "...", "permanent": false}` はホストが再試行する一時的な失敗、`{"error": "...", "permanent": true}` は再試行しない失敗（未対応の言語の組・キーの拒否など）。何も返さないのは、再試行しない失敗

## 5. データ構造仕様 (JSON Schemas)

全データ型は JSON 形式でシリアライズされ、リニアメモリ経由で受け渡されます。

### 5.1 `PostContext`

```json
{
  "id": "post_01hgbc3...",
  "title": "記事タイトル",
  "slug": "article-slug",
  "content_type": "article",
  "status": "draft",
  "author_id": "usr_01hgbc...",
  "blocks_json": "[{\"name\":\"core/paragraph\",\"attributes\":{},\"children\":[],\"text\":\"Hello\"}]",
  "created_at": 1729600000,
  "updated_at": 1729600000
}
```

### 5.2 `BlockNode`

```json
{
  "name": "core/paragraph",
  "attributes": {
    "level": 1
  },
  "children": [],
  "text": "テキスト内容"
}
```

- `attributes`: 属性のキー・バリューオブジェクト（未指定時は `{}` または `null`）。
- `children`: 入れ子の子 `BlockNode` 配列。
- `text`: ブロックのテキスト本文（未指定時は `""` または `null`）。

### 5.3 `PageRenderContext`

```json
{
  "site_title": "AegisCMS サイト",
  "site_description": "サイトの説明",
  "template": "article.html",
  "content_type": "article",
  "title": "記事タイトル",
  "slug": "hello-world",
  "content_html": "<p>本文</p>",
  "content_length": 12,
  "author": "admin",
  "published_at": "2026-10-22T00:00:00Z",
  "updated_at": null,
  "fields": {},
  "relations": {},
  "items": [],
  "extra_css": "body { background: #fafafa; }",
  "extra_head": "<meta name=\"author\" content=\"AegisCMS\">",
  "theme_vars": { "accent": "#10b981" },
  "pagination": {
    "page": 1, "per_page": 10, "total_items": 42, "total_pages": 5,
    "prev_url": null, "next_url": "/?page=2"
  }
}
```

### 5.3.1 オブジェクトを返すフックの部分更新

`on_before_save`・`on_render_page`・`on_user_authenticated` の返り値（JSON オブジェクト）は、**トップレベルのキー単位で入力に上書き**されます。変更したフィールドだけを返してもよく、返さなかったフィールドやプラグインが知らないフィールドは入力の値のまま保たれます（例: `{"extra_css": "..."}` だけを返す）。長さ 0 を返した場合は「変更なし」です。

### 5.3.2 `on_render_page` の本文の前後に足す（`prepend_content` / `append_content`）

本文（`content_html`）に HTML を**足すだけ**のプラグインは、`content_html` を書き換えて返さず、`prepend_content`（本文の前）・`append_content`（本文の後）に足す HTML だけを返します（例: `{"append_content": "<nav>…</nav>"}`）。本文を JSON として往復させずに済むので、本文が大きいページほど速くなります（本文 64KB で 1 プラグインあたり約 6µs/KB の JSON の読み書きが無くなります）。

- **書き込み専用**: プラグインには常に空で渡されます。返した値をホストがプラグインごとに貯め、**全プラグインのあとで 1 回だけ**「前置き + `content_html` + 後置き」に結合します（結合後は両方とも空）。テンプレートやほかのフックは、結合済みの `content_html` だけを見ます。
- **順序**は、本文を直接書き換えた場合と同じです。後に実行されるプラグインの前置きほど外側、後置きほど内側の外（つまり後ろ）に付きます。
- **本文を読むプラグインが見る本文**は、ほかのプラグインが枠に足した HTML を含みません（例: 読了時間の文字数に、共有ボタンの文字は入りません）。`content_html` を直接書き換えるプラグインの結果は、従来どおり後のプラグインにも見えます。
- `content_html` を直接書き換える従来の方法も使えます（互換）。
- **`content_length`**: 本文（枠を除く）のバイト数。ホストが各プラグインの呼び出しの前に計算します。後述の `render_page.input` に `content_html` を含めないプラグインが「本文があるか」を調べるために使います。

### 5.3.3 `on_render_page` に渡すフィールドの絞り込み（`capabilities.render_page.input`）

`on_render_page` の入力 JSON は、本文（`content_html`）・記事一覧（`items`）・カスタムフィールド（`fields`）などを含み、プラグインが使わなくても Wasm のメモリへのコピーと JSON の読み書きの分だけ時間がかかります。マニフェストの `capabilities.render_page.input` に**必要な重いフィールドだけ**を書くと、それ以外は空の値（`""`・`{}`・`[]`・省略）で渡されます。

```json
"capabilities": {
  "hooks": ["on-render-page"],
  "render_page": { "input": ["fields", "prev_article", "next_article"] }
}
```

- 書ける名前は `content_html`・`fields`・`relations`・`items`・`related_articles`・`prev_article`・`next_article`・`comments`。それ以外（`title`・`template`・`extra_head`・`theme_vars` など）は常に渡されます。
- `render_page` を省略する（または `input` を省略する）と、従来どおり全フィールドを渡します。`"input": []` は重いフィールドを 1 つも要らない宣言です。
- 渡さなかったフィールドは、プラグインが書き換えて返しても**反映されません**（ホストが元の値に戻します）。本文を足すには前述の枠を使います。
- 書けない名前を宣言したプラグインは読み込めません。

#### 宣言的クエリの結果（`capabilities.render_page.queries`）

`queries/<name>.yaml` で宣言した集計・一覧（[queries.md](queries.ja.md)）の結果を受け取るには、マニフェストに**名前**を書きます。

```json
"render_page": { "queries": ["by_brand", "case_count"] }
```

- 書いた名前の結果だけが `PageRenderContext.queries`（名前 → 結果）に入ります。書かなければ空です。`input` とは独立です。
- **読み取り専用**: 返した値は反映されず、次のプラグインにも見えません。プラグインは DB にもクエリの定義にも触れません。
- 名前は英小文字・数字・`_`（先頭は英小文字）、32 個まで。存在しない名前は黙って空になります。結果が変わると入力の JSON が変わるので、`on-render-page` の結果のキャッシュ（architecture.md の 10.8）も自然に追従します。

### 5.3.3a `on_render_page` でスクリプトを足す（`scripts`。ABI 2）

**スクリプトは、構造化した `scripts` でだけ足せます**。`extra_head`・`prepend_content`・`append_content`（と、書き換えた `content_html`）の中の `<script>` と `on*` 属性（`onclick`・`onload` など）は、**ホストが取り除きます**（`<meta>`・`<link>`・`<style>` などは今までどおり）。設計は [csp.md の 4](csp.ja.md#4-プラグインの-abi破壊的変更)。

```json
"scripts": [
  { "kind": "external", "url": "https://cdn.example.com/lib.js", "async_load": true, "crossorigin": false },
  { "kind": "inline", "code": "window.x = 1;", "consent": "analytics" }
]
```

- **書き込み専用**: プラグインには常に空で渡されます。ホストが検査して `<script>` のタグにし、全プラグインのあとで `extra_head` の後ろに足します。**属性はホストが決めます**（`onload` などを書けない）。順序は、返した順（プラグインの順）です。
- **`external`**: `url` は、ホストがマニフェストの `capabilities.csp.script_domains` にある `https://` の URL（ユーザー情報・ポート・引用符・空白を含むものは不可）か、マニフェストに **`capabilities.local_scripts: true`** の宣言があるときの、このサイトのパス（`/assets/x.js`・`/plugins/<自分の名前>/assets/x.js`）。ほかのプラグインのアセット（`/plugins/<別の名前>/…`）は、宣言があっても読めません。`async_load`・`defer`・`crossorigin`（`crossorigin="anonymous"`）は任意。
- **`inline`**: マニフェストに **`capabilities.inline_scripts: true`** の宣言が要ります（宣言がなければ捨てます）。本文は 64 KB まで、NUL を含まないこと。`</script` と `<!--` は、ホストが JavaScript の意味を変えない形にします。
- **`consent`**: 同意の区分（`[a-z0-9_-]` の 1〜32 文字）。あれば、ホストが `type="text/plain" data-aegis-consent="区分"` の形で出し、同意のあとにバナーのスクリプトが実行します（[consent.md](consent.ja.md)）。プラグインが HTML を組み立てる必要はありません。
- **違反したスクリプトは捨てます**（ページは壊しません）。理由は警告ログに残ります。`aegis-plugin-dev` のプレビューは、捨てた理由を表示します。
- ABI 1 のプラグインは今までどおり読み込めますが、`extra_head` に書いた `<script>` は取り除かれます（`scripts` に移す）。

### 5.3.4 `on_render_page` の結果のキャッシュ

`kv_get` / `kv_set` / `http_fetch` を呼ばず、`config_get` で読んだ設定値が変わっていない呼び出しは、出力が入力の JSON だけで決まるので、ホストが結果を覚えて同じ入力では Wasm を呼びません（宣言は要りません。ホストが呼び出しごとに確かめます）。プラグイン側で必要な対応はありませんが、次の点に注意してください。

- **`on_render_page` に副作用を持たせない**: 覚えた結果を返すときは関数が呼ばれないので、`host::log` も出ません。KV や HTTP を使うと、その呼び出しは覚えられません（毎回呼ばれます）。
- 設定値は `config_get` で読んでください（読んだ値が変わると結果を使い直さず、呼び直します）。
- 予算は `[runtime].render_cache_mb`（既定 32、0 で無効）。仕組みは [architecture.md 10.8](architecture.ja.md#108-on-render-page-の結果のキャッシュ-aegis-runtimesrcwasmresult_cachers)。

### 5.4 エラーエンベロープ (Error Envelope)

```json
{
  "error": "タイトルは必須入力項目です"
}
```

フックが処理を拒否したい場合、この JSON をホストへ返却します。

### 5.5 `PublishedContent`

```json
{
  "id": "c0a80101-0000-0000-0000-000000000001",
  "content_type": "articles",
  "title": "AegisCMS 予約公開の仕組み",
  "slug": "scheduled-publishing-deep-dive",
  "published_at": "2026-10-24T12:00:00Z",
  "author_id": "editor1",
  "fields": {
    "category": "Tech",
    "featured": true
  }
}
```

`on_content_published` フックに渡される公開完了コンテンツの情報です。

---

## 6. プラグインマニフェスト仕様 (`plugin.manifest.json`)

```json
{
  "name": "sample-plugin",
  "version": "1.0.0",
  "entrypoint": "plugin.wasm",
  "abi_version": 2,
  "capabilities": {
    "network": {
      "allowed_domains": ["api.example.com"]
    },
    "storage": {
      "kv_namespace": "sample_state"
    },
    "hooks": [
      "on-before-save",
      "transform-content-ast",
      "on-render-page"
    ]
  },
  "resource_limits": {
    "max_memory_mb": 16,
    "max_fuel_units": 100000000,
    "execution_timeout_ms": 250
  }
}
```

- **`capabilities.hooks`**: プラグインが受領するフックの一覧（ケバブケース）。ここに未列挙のフックは、Wasm 側に関数がエクスポートされていても呼び出されません。
- **`name`**: プラグインの識別子（英小文字・数字・`-`・`_`）。インストール先は `plugins/<name>/` で、`[plugins].enabled` に書くと有効になる。
- **`display_name` / `description` / `author` / `license` / `tags` / `homepage` / `repository`**: ストア・一覧表示用のメタデータ（任意）。
- **`min_aegis_version`**: 動かせる AegisCMS 本体の最小バージョン（SemVer。任意）。本体がこれより古いと読み込まない。
- **`abi_version`**: プラグインが前提にするこの ABI のバージョン（整数。現在は `2`。任意だが公式プラグイン・テンプレートは必ず書く。`2` は、`on-render-page` で `scripts`（構造化したスクリプトの注入。[5.3.3a](#533a-on_render_page-でスクリプトを足すscriptsabi-2)）を使うプラグイン。`1` のプラグインも読み込めるが、`extra_head` などに書いた `<script>` は取り除かれる）。ホストが対応するバージョンより新しい値、または `0` だと読み込まない。互換性を壊す変更を入れたときだけホストが上げる（[versioning.md](versioning.ja.md#2-プラグインの互換性)）。
- **`resource_limits`**: メモリ上限（MB単位）、Fuel 上限、タイムアウト（ミリ秒単位）。
- **`capabilities.embed.frame_domains`**: カスタムブロックの HTML に残せる `<iframe>` の配信元のホスト（CSP の `frame-src` にも足される）。形式は [plugin_hooks.md 3.2](plugin_hooks.ja.md#32-外部のページの埋め込み-capabilitiesembed)。
- **`capabilities.embed.site_domains`**: `true` なら、サイトの管理者が許可したホスト（`[embed].frame_domains` と Settings › Headers）の `<iframe>` も残す。詳細は [plugin_hooks.md 3.2](plugin_hooks.ja.md#32-外部のページの埋め込み-capabilitiesembed)。
- **`capabilities.inline_scripts`**: `on-render-page` の `scripts` でインラインのスクリプトを足す宣言（真偽値。既定 `false`）。形式は [5.3.3a](#533a-on_render_page-でスクリプトを足すscriptsabi-2)。外部のスクリプトのホストは `capabilities.csp.script_domains`。
- **`capabilities.local_scripts`**: `on-render-page` の `scripts` で、このサイトのパスのスクリプト（プラグインが同梱した `/plugins/<自分の名前>/assets/` の JS など）を足す宣言（真偽値。既定 `false`）。Admin Studio のプラグインの一覧の「機能・権限」に「公開ページで JavaScript を実行」と表示されます。
- **`capabilities.render_page.input`**: `on-render-page` に渡す重いフィールドの絞り込み。形式は [5.3.3](#533-on_render_page-に渡すフィールドの絞り込みcapabilitiesrender_pageinput)。
- **`blocks`**: 本文に置けるカスタムブロックの宣言（名前・表示名・入力欄）。`render-blocks` フックが必要。形式は [plugin_hooks.md 3.1](plugin_hooks.ja.md#31-カスタムブロック-blocks)。

---

## 7. 言語別実装ガイドライン

| 項目                  | Rust                                                           | AssemblyScript                                 | TinyGo                                                     |
| --------------------- | -------------------------------------------------------------- | ---------------------------------------------- | ---------------------------------------------------------- |
| **公式 SDK**          | `crates/aegis-plugin-sdk`                                      | `sdk/assemblyscript` (`@takumi-mr/plugin-sdk`) | `sdk/tinygo` (`github.com/takumi-mr/AegisCMS/sdk/tinygo`)  |
| **公式テンプレート**  | `sdk/templates/rust`（ブロック用: `sdk/templates/rust-block`） | `sdk/templates/assemblyscript`                 | `sdk/templates/tinygo`                                     |
| **ビルドコマンド**    | `cargo build --target wasm32-unknown-unknown --release`        | `npm run asbuild`                              | `tinygo build -target=wasm-unknown -o plugin.wasm main.go` |
| **ホストインポート**  | `#[link(wasm_import_module = "host")] extern "C"`              | `@external("host", "...")`                     | `//go:wasmimport host ...`                                 |
| **メモリアロケータ**  | `std::alloc::alloc`                                            | `heap.alloc`                                   | `unsafe.Pointer(&buf[0])` / `malloc`                       |
| **JSON ハンドリング** | `serde_json`                                                   | 軽量 JSON ビルダー / パーサー                  | `encoding/json`                                            |
