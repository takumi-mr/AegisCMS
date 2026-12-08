# Plugin Builder

[English](README.md) | **日本語**

AegisCMS の Wasm プラグインを、エディターと即時実行サンドボックスで開発するための開発ツール（React 19 + Vite + CodeMirror 6）。
DB もログインも不要で、`aegis-server plugin dev` の JSON API に接続します。

```bash
task dev:plugin -- sdk/templates/rust-block   # 開発サーバー（http://127.0.0.1:8091）
npm --prefix plugin-builder ci                      # 初回のみ
task dev:plugin-builder                             # http://localhost:5175/
```

| コマンド                                | 内容                                                |
| --------------------------------------- | --------------------------------------------------- |
| `npm run dev`                           | 開発サーバー（`PLUGIN_DEV_URL` で接続先を変更可能） |
| `npm run test`                          | ユニットテスト（Vitest）                            |
| `npm run test:e2e`                      | E2E テスト（Playwright。下記）                      |
| `npm run lint` / `npm run format:check` | oxlint（ゼロ警告）/ Prettier                        |
| `npm run build`                         | 型チェックと本番ビルド（`dist/`）                   |

![Plugin Builder](../docs/images/plugin-builder.png)

## 機能

- **フック即時実行**: マニフェストに定義されたフックを選択し、ワンクリック（または `Ctrl+Enter`）で Wasm サンドボックス内で実行
- **標準フィクスチャ**: 各フックに対応する標準入力データをワンクリックでロード
- **サンドボックス・インスペクション**:
  - Wasm 内の `log_info!`, `log_warn!`, `log_error!` をキャプチャしたリアルタイムログ
  - CPU 命令数（Fuel）およびミリ秒単位の実行時間の可視化
  - プラグインが書き換えた KVS の差分表示
  - プラグインが送信した外部 HTTP リクエストの記録
- **モック設定**:
  - プラグイン設定値（`config_get`）の注入
  - KVS（`kv_get` / `kv_set`）の初期データ設定
  - 外部 API（Slack や Webhook 等）のモック応答ルールの定義
- **ホットリロード**: Wasm バイナリやマニフェストが再コンパイルされると自動でメタデータを同期

## E2E テスト

`npm run test:e2e`（または `task test:e2e:plugin-builder`）。`e2e/start-servers.mjs` が、`aegis-server plugin dev`（ポート 18091）と Vite（ポート 15175）を、Rust のテンプレート（`sdk/templates/rust` のマニフェストとコミット済みの `plugin.wasm`）のコピー（`target/e2e-plugins/`）に対して起動するので、`task dev:plugin` と同時でも動きます。ビルドは小さなスクリプトに差し替えるので、Wasm のツールチェーンは要りません。初回はサーバーをビルドします（`E2E_SKIP_BUILD=1` で省略）。ブラウザーは `npx playwright install chromium` で入れます。テストは 1 つずつ実行し、各テストの前にプラグインを元に戻します。
