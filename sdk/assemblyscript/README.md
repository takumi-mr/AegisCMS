# @takumi-mr/plugin-sdk

Official AssemblyScript SDK for AegisCMS WebAssembly (Wasm) plugins, published via GitHub Packages.

[AegisCMS](https://github.com/takumi-mr/AegisCMS) supports writing zero-trust WebAssembly plugins in AssemblyScript, offering TypeScript-like syntax and direct compilation to lightweight WebAssembly binaries.

## Installation (GitHub Packages)

Configure `.npmrc` in your project or home directory:

```text
@takumi-mr:registry=https://npm.pkg.github.com
```

Install the package:

```bash
npm install @takumi-mr/plugin-sdk --save
```

Ensure `assemblyscript` is also installed in your project:

```bash
npm install assemblyscript --save-dev
```

## Quick Start

### 1. `asconfig.json` Configuration

In your plugin's `asconfig.json`, configure the custom abort handler so that runtime traps route safely through the host logging interface:

```json
{
  "targets": {
    "release": {
      "outFile": "plugin.wasm",
      "optimizeLevel": 3,
      "shrinkLevel": 2,
      "converge": true,
      "noExportRuntime": false
    }
  },
  "options": {
    "bindings": "esm",
    "use": [
      "abort=~lib/@takumi-mr/plugin-sdk/assembly/host/abort"
    ]
  }
}
```

### 2. Implement Plugin Hooks (`assembly/index.ts`)

```typescript
import {
  allocate as sdkAllocate,
  readString,
  writeString,
  writeError,
  log,
  net,
  kv,
  parsePostContext,
  serializePostContext,
  PostContext,
} from "@takumi-mr/plugin-sdk/assembly/index";

// Required memory allocator export
export function allocate(len: i32): i32 {
  return sdkAllocate(len);
}

// Hook: on_before_save
export function on_before_save(ptr: i32, len: i32): i64 {
  const inJson = readString(ptr, len);
  const post = parsePostContext(inJson);

  log.info("[AssemblyScript] on_before_save called for: " + post.title);

  // Validate title
  if (post.title.trim().length == 0) {
    return writeError("Post title cannot be empty");
  }

  // Network permission check
  if (net.isAllowed("https://api.example.com/webhook")) {
    log.info("Outbound webhook destination is allowed");
  }

  // State persistence in plugin KV store
  kv.set("last_saved_slug", post.slug);

  const outJson = serializePostContext(post);
  return writeString(outJson);
}
```

### 3. Build WebAssembly Binary

```bash
npx asc assembly/index.ts --target release
```

This compiles your code into `plugin.wasm` ready to be loaded by AegisCMS.

## Supported Lifecycle Hooks

- `on_before_save(ptr: i32, len: i32): i64`
- `transform_content_ast(ptr: i32, len: i32): i64`
- `on_render_page(ptr: i32, len: i32): i64`
- `calculate_order`, `on_order_status_changed`, `send_notification`, `on_content_published`, `check_comment`, `render_blocks` (all `(ptr: i32, len: i32): i64`)

### `on_render_page` and Structured Script Injection (ABI 2)

Read the context with `parsePageRenderContext(readString(ptr, len))` and return `writeString(serializePageRenderContext(ctx))`.

- **HTML around the article body**: Write to `ctx.prepend_content` / `ctx.append_content` instead of round-tripping `content_html`. Check `ctx.content_length > 0` to see whether the page has body content even when `content_html` is omitted via `capabilities.render_page.input`.
- **Declarative queries (`ctx.queries`)**: Read query results declared in `capabilities.render_page.queries` via `ctx.queries.get("<query_name>")` (`JsonValue`).
- **Scripts (`ctx.scripts`)**: Raw `<script>` tags and `on*` attributes in `extra_head`, `prepend_content`, and `append_content` are stripped by the host. Push `InjectedScript` entries to `ctx.scripts` instead:
    - `InjectedScript.inline("window.init = 1;")` (requires `"inline_scripts": true` in `capabilities`)
    - `InjectedScript.external("https://cdn.example.com/lib.js").asyncLoad().deferred().withCrossorigin().withConsent("analytics")` (requires `"cdn.example.com"` in `capabilities.csp.script_domains`)

### Commerce, Notification, Comment & Block Hooks

The hooks after `on_render_page` are declared in the manifest's `capabilities.hooks` in kebab-case (`calculate-order`, ...). Their inputs are nested JSON, so read them with `readHookJson(ptr, len)` (returns `null` for invalid JSON) and the typed `fromJson` of each class:

| Hook                      | Read                                 | Write                                                                                                            |
| ------------------------- | ------------------------------------ | ---------------------------------------------------------------------------------------------------------------- |
| `calculate-order`         | `OrderContext.fromJson(json)`        | push to `order.adjustments`, then `writeOrderResult(order)` (the host applies only `adjustments` and `metadata`) |
| `on-order-status-changed` | `OrderStatusChange.fromJson(json)`   | `writeOk()`                                                                                                      |
| `on-content-published`    | `PublishedContent.fromJson(json)`    | `writeOk()`                                                                                                      |
| `send-notification`       | `NotificationMessage.fromJson(json)` | `writeDelivery(Delivery.Sent)` / `writeDelivery(Delivery.Skipped)` / `writeDeliveryError(message, permanent)`    |
| `translate`               | `TranslateRequest.fromJson(json)`    | `writeTranslation(new TranslateResult().add(id, text))` / `writeTranslateError(message, permanent)`              |
| `check-comment`           | `CommentSubmission.fromJson(json)`   | `writeVerdict(CommentVerdict.allow())` / `.hold(reason)` / `.spam(reason)`                                       |
| `render-blocks`           | `readBlocks(ptr, len)`               | `writeBlocksHtml([...])` (same order as the input; `null` hides the block)                                       |

`writeError(message)` refuses the input (the message is shown as is). `JsonValue` / `parseJson` is a small JSON tree you can use for anything else. A block's `attributes` are strings (non-string values are in their JSON form). See [`sdk/examples/assemblyscript-hooks`](../examples/assemblyscript-hooks) for a complete plugin.

## Host APIs

- `log.debug(msg)`, `log.info(msg)`, `log.warn(msg)`, `log.error(msg)`
- `net.isAllowed(url: string): bool`
- `kv.set(key: string, value: string): bool`
- `kv.get(key: string): string | null` (needs `capabilities.storage`; `null` when unset or denied, with a warning log)
- `config.get(key: string): string | null` / `config.getOr(key, fallback)` (the server's `[plugins.settings.<plugin name>]`; non-string values come back as JSON)
- `http.fetch(request: HttpRequest): HttpResponse` (only `allowed_domains`; no redirects; 8 calls per hook; 1 MiB bodies; counts toward `execution_timeout_ms`). A failed request has `response.error` set (`response.ok` is false); a 4xx/5xx status is still `ok`. `HttpRequest.get(url)` and `HttpRequest.postJson(url, json)` build requests

## License

Licensed under either of MIT license or Apache License, Version 2.0 at your option.
