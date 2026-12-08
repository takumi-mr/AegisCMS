# Plugin Builder

**English** | [日本語](README.ja.md)

A development tool for building AegisCMS Wasm plugins with an editor and an instant-execution sandbox (React 19 + Vite + CodeMirror 6).
It needs no database and no login, and connects to the JSON API of `aegis-server plugin dev`.

```bash
task dev:plugin -- sdk/templates/rust-block   # dev server (http://127.0.0.1:8091)
npm --prefix plugin-builder ci                      # first time only
task dev:plugin-builder                             # http://localhost:5175/
```

| Command                                 | Description                                          |
| --------------------------------------- | ---------------------------------------------------- |
| `npm run dev`                           | Dev server (change the target with `PLUGIN_DEV_URL`) |
| `npm run test`                          | Unit tests (Vitest)                                  |
| `npm run test:e2e`                      | E2E tests (Playwright; see below)                    |
| `npm run lint` / `npm run format:check` | oxlint (zero warnings) / Prettier                    |
| `npm run build`                         | Type check and production build (`dist/`)            |

![Plugin Builder](../docs/images/plugin-builder.png)

## Features

- **Instant hook execution**: select a hook defined in the manifest and run it inside the Wasm sandbox with one click (or `Ctrl+Enter`)
- **Standard fixtures**: load the standard input data for each hook with one click
- **Sandbox inspection**:
  - Real-time log capturing `log_info!`, `log_warn!`, and `log_error!` from inside Wasm
  - Visualization of CPU instruction count (fuel) and execution time in milliseconds
  - Diff display of the KVS changes made by the plugin
  - A record of the external HTTP requests the plugin sent
- **Mock settings**:
  - Injecting plugin settings (`config_get`)
  - Setting initial KVS data (`kv_get` / `kv_set`)
  - Defining mock response rules for external APIs (Slack, webhooks, etc.)
- **Hot reload**: metadata is synced automatically when the Wasm binary or manifest is recompiled

## E2E tests

`npm run test:e2e` (or `task test:e2e:plugin-builder`). `e2e/start-servers.mjs` starts `aegis-server plugin dev` (port 18091) and Vite (port 15175) on a copy (`target/e2e-plugins/`) of the Rust template (the manifest and the committed `plugin.wasm` of `sdk/templates/rust`), so it also works while `task dev:plugin` is running. The build is replaced by a small script, so no Wasm toolchain is needed. The first run builds the server (`E2E_SKIP_BUILD=1` skips it). Install the browser with `npx playwright install chromium`. Tests run one at a time, and the plugin is restored before each.
