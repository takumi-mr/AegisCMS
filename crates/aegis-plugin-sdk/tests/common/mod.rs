//! `register_plugin!` と `#[aegis_plugin]` が作るエクスポートを、同じ呼び出しで確かめる。
//! エクスポート関数はテストのバイナリごとに 1 組しか作れないので、マクロごとにテストのファイルを分ける

// テストのファイルごとに使う分が違う
#![allow(dead_code, unused_macros)]

use aegis_plugin_sdk::abi::{get_native_ptr, read_bytes_from_host, unpack_ptr_len};
use serde_json::{json, Value};

type Hook = extern "C" fn(i32, i32) -> i64;

/// マクロが作ったエクスポート
pub struct Exports {
    pub allocate: extern "C" fn(i32) -> i32,
    pub on_before_save: Hook,
    pub on_user_authenticated: Hook,
    pub transform_content_ast: Hook,
    pub on_render_page: Hook,
    pub render_blocks: Hook,
    pub calculate_order: Hook,
    pub on_order_status_changed: Hook,
    pub send_notification: Hook,
    pub translate: Hook,
    pub check_comment: Hook,
    pub on_content_published: Hook,
}

macro_rules! exports {
    () => {
        common::Exports {
            allocate,
            on_before_save,
            on_user_authenticated,
            transform_content_ast,
            on_render_page,
            render_blocks,
            calculate_order,
            on_order_status_changed,
            send_notification,
            translate,
            check_comment,
            on_content_published,
        }
    };
}

impl Exports {
    /// ホストと同じ手順で呼ぶ。戻り値の長さが 0（変更なし・成功）なら `None`
    pub fn call_bytes(&self, hook: Hook, input: &[u8]) -> Option<Value> {
        let len = input.len() as i32;
        let ptr = (self.allocate)(len);
        // SAFETY: `ptr` はいま確保した `len` バイトの領域
        unsafe { std::ptr::copy_nonoverlapping(input.as_ptr(), get_native_ptr(ptr), input.len()) };
        let (out_ptr, out_len) = unpack_ptr_len(hook(ptr, len));
        if out_len == 0 {
            return None;
        }
        // SAFETY: どんな値でも安全に呼べる
        let output = unsafe { read_bytes_from_host(out_ptr, out_len) };
        assert_eq!(
            output.len(),
            out_len as usize,
            "the returned range must still be allocated"
        );
        Some(serde_json::from_slice(&output).expect("the hook returns JSON"))
    }

    pub fn call(&self, hook: Hook, input: &Value) -> Option<Value> {
        self.call_bytes(hook, &serde_json::to_vec(input).unwrap())
    }
}

pub fn block(text: &str) -> Value {
    json!({ "name": "core/paragraph", "attributes": {}, "children": [], "text": text })
}

pub fn post(title: &str) -> Value {
    serde_json::to_value(aegis_plugin_sdk::PostContext::new(title, "slug")).unwrap()
}

pub fn user(email: &str) -> Value {
    let user = aegis_plugin_sdk::UserAuthContext {
        provider: "local".to_string(),
        user_id: "u1".to_string(),
        email: email.to_string(),
        role: "viewer".to_string(),
        ..Default::default()
    };
    serde_json::to_value(user).unwrap()
}

pub fn page(title: &str) -> Value {
    let page = aegis_plugin_sdk::types::PageRenderContext {
        site_title: "Site".to_string(),
        title: title.to_string(),
        ..Default::default()
    };
    serde_json::to_value(page).unwrap()
}

pub fn order(currency: &str) -> Value {
    json!({ "currency": currency, "lines": [], "subtotal": 100, "total": 100 })
}

pub fn notification(subject: &str) -> Value {
    json!({ "kind": "test", "recipient": { "type": "staff" }, "subject": subject, "body": "" })
}

pub fn translation(target: &str) -> Value {
    json!({
        "source_locale": "en",
        "target_locale": target,
        "segments": [{ "id": "title", "text": "Hello" }]
    })
}

pub fn comment(body: &str) -> Value {
    let comment = aegis_plugin_sdk::CommentSubmission {
        body: body.to_string(),
        ..Default::default()
    };
    serde_json::to_value(comment).unwrap()
}

pub fn published(title: &str) -> Value {
    let content = aegis_plugin_sdk::PublishedContent::new(
        "id",
        "article",
        title,
        "slug",
        "2026-01-01T00:00:00Z",
    );
    serde_json::to_value(content).unwrap()
}

/// 各フックを実装したプラグイン。特定の入力では失敗する
macro_rules! scenario_hooks {
    ($plugin:ident) => {
        impl Plugin for $plugin {
            fn on_before_save(&mut self, mut post: PostContext) -> Result<PostContext> {
                if post.title == "fail" {
                    return Err(PluginError::Rejected("no".to_string()));
                }
                post.title = format!("saved {}", post.title);
                Ok(post)
            }
            fn on_user_authenticated(
                &mut self,
                mut ctx: UserAuthContext,
            ) -> Result<UserAuthContext> {
                if ctx.email.is_empty() {
                    return Err(PluginError::Rejected("no email".to_string()));
                }
                ctx.role = "editor".to_string();
                Ok(ctx)
            }
            fn transform_content_ast(
                &mut self,
                mut blocks: Vec<BlockNode>,
            ) -> Result<Vec<BlockNode>> {
                if blocks.is_empty() {
                    return Err(PluginError::Execution("nothing to change".to_string()));
                }
                blocks.push(BlockNode::paragraph("added"));
                Ok(blocks)
            }
            fn on_render_page(
                &mut self,
                mut ctx: aegis_plugin_sdk::types::PageRenderContext,
            ) -> Result<aegis_plugin_sdk::types::PageRenderContext> {
                if ctx.title == "fail" {
                    return Err(PluginError::Execution("broken".to_string()));
                }
                ctx.site_title.push_str(" rendered");
                Ok(ctx)
            }
            fn render_blocks(&mut self, blocks: Vec<BlockNode>) -> Result<Vec<Option<String>>> {
                if blocks.is_empty() {
                    return Err(PluginError::Execution("no blocks".to_string()));
                }
                Ok(blocks.into_iter().map(|b| b.text).collect())
            }
            fn calculate_order(&mut self, mut ctx: OrderContext) -> Result<OrderContext> {
                if ctx.currency == "xxx" {
                    return Err(PluginError::Rejected("unsupported currency".to_string()));
                }
                ctx.adjustments.push(OrderAdjustment::new("fee", "Fee", 10));
                Ok(ctx)
            }
            fn on_order_status_changed(&mut self, change: OrderStatusChange) -> Result<()> {
                if change.order.currency == "xxx" {
                    return Err(PluginError::Host("offline".to_string()));
                }
                Ok(())
            }
            fn send_notification(&mut self, message: NotificationMessage) -> Result<Delivery> {
                match message.subject.as_str() {
                    "skip" => Ok(Delivery::Skipped),
                    "later" => Err(PluginError::Host("busy".to_string())),
                    "never" => Err(PluginError::Rejected("bad address".to_string())),
                    _ => Ok(Delivery::Sent),
                }
            }
            fn translate(&mut self, request: TranslateRequest) -> Result<TranslateResponse> {
                if request.target_locale == "xx" {
                    return Err(PluginError::Rejected("unknown language".to_string()));
                }
                Ok(TranslateResponse {
                    segments: request
                        .segments
                        .into_iter()
                        .map(|s| TranslatedSegment {
                            id: s.id,
                            text: format!("{} {}", request.target_locale, s.text),
                        })
                        .collect(),
                })
            }
            fn check_comment(&mut self, comment: CommentSubmission) -> Result<CommentVerdict> {
                if comment.body.is_empty() {
                    return Err(PluginError::Rejected("empty".to_string()));
                }
                Ok(CommentVerdict::Hold { reason: None })
            }
            fn on_content_published(&mut self, content: PublishedContent) -> Result<()> {
                if content.title == "fail" {
                    return Err(PluginError::Host("offline".to_string()));
                }
                Ok(())
            }
        }
    };
}

/// 成功したときは、結果を JSON で返す
pub fn successful_hooks_return_their_results(plugin: &Exports) {
    let saved = plugin.call(plugin.on_before_save, &post("a")).unwrap();
    assert_eq!(saved["title"], "saved a");
    let ctx = plugin
        .call(plugin.on_user_authenticated, &user("a@example.com"))
        .unwrap();
    assert_eq!(ctx["role"], "editor");
    let blocks = plugin
        .call(plugin.transform_content_ast, &json!([block("a")]))
        .unwrap();
    assert_eq!(blocks.as_array().unwrap().len(), 2);
    let rendered = plugin.call(plugin.on_render_page, &page("a")).unwrap();
    assert_eq!(rendered["site_title"], "Site rendered");
    let html = plugin
        .call(plugin.render_blocks, &json!({ "blocks": [block("a")] }))
        .unwrap();
    assert_eq!(html, json!({ "html": ["a"] }));
    let calculated = plugin.call(plugin.calculate_order, &order("jpy")).unwrap();
    assert_eq!(calculated["adjustments"][0]["amount"], 10);
    let change = json!({ "order": order("jpy"), "occurred_at": "2026-01-01T00:00:00Z" });
    assert_eq!(plugin.call(plugin.on_order_status_changed, &change), None);
    assert_eq!(
        plugin.call(plugin.send_notification, &notification("hi")),
        None
    );
    assert_eq!(
        plugin.call(plugin.send_notification, &notification("skip")),
        Some(json!({ "skipped": true }))
    );
    let translated = plugin.call(plugin.translate, &translation("ja")).unwrap();
    assert_eq!(translated["segments"][0]["text"], "ja Hello");
    assert_eq!(
        plugin.call(plugin.check_comment, &comment("hi")).unwrap()["verdict"],
        "hold"
    );
    assert_eq!(
        plugin.call(plugin.on_content_published, &published("a")),
        None
    );
}

/// 失敗をホストへ知らせるフックは、`{"error": ...}` を返す
pub fn failures_are_reported_to_the_host(plugin: &Exports) {
    let error = |message: &str| Some(json!({ "error": message }));
    assert_eq!(
        plugin.call(plugin.on_before_save, &post("fail")),
        error("no")
    );
    assert_eq!(
        plugin.call(plugin.on_user_authenticated, &user("")),
        error("no email")
    );
    assert_eq!(
        plugin.call(plugin.render_blocks, &json!({ "blocks": [] })),
        error("Execution error: no blocks")
    );
    assert_eq!(
        plugin.call(plugin.calculate_order, &order("xxx")),
        error("unsupported currency")
    );
    let change = json!({ "order": order("xxx"), "occurred_at": "2026-01-01T00:00:00Z" });
    assert_eq!(
        plugin.call(plugin.on_order_status_changed, &change),
        error("Host API error: offline")
    );
    assert_eq!(
        plugin.call(plugin.check_comment, &comment("")),
        error("empty")
    );
    assert_eq!(
        plugin.call(plugin.on_content_published, &published("fail")),
        error("Host API error: offline")
    );
    // 配信と翻訳は、再試行するかどうかも伝える
    assert_eq!(
        plugin.call(plugin.send_notification, &notification("later")),
        Some(json!({ "error": "Host API error: busy", "permanent": false }))
    );
    assert_eq!(
        plugin.call(plugin.send_notification, &notification("never")),
        Some(json!({ "error": "bad address", "permanent": true }))
    );
    assert_eq!(
        plugin.call(plugin.translate, &translation("xx")),
        Some(json!({ "error": "unknown language", "permanent": true }))
    );
}

/// 本文と描画のフックは、失敗したら何も返さない（ホストは入力をそのまま使う）
pub fn failed_content_hooks_leave_the_input_unchanged(plugin: &Exports) {
    assert_eq!(plugin.call(plugin.transform_content_ast, &json!([])), None);
    assert_eq!(plugin.call(plugin.on_render_page, &page("fail")), None);
    assert_eq!(
        plugin.call_bytes(plugin.transform_content_ast, b"not json"),
        None
    );
    assert_eq!(plugin.call_bytes(plugin.on_render_page, b"not json"), None);
}

/// 読めない入力は、素通りさせずに失敗にする
pub fn unreadable_input_is_an_error(plugin: &Exports) {
    for (hook, name) in [
        (plugin.on_before_save, "PostContext"),
        (plugin.on_user_authenticated, "UserAuthContext"),
        (plugin.render_blocks, "render-blocks input"),
        (plugin.calculate_order, "OrderContext"),
        (plugin.on_order_status_changed, "OrderStatusChange"),
        (plugin.send_notification, "NotificationMessage"),
        (plugin.translate, "TranslateRequest"),
        (plugin.check_comment, "CommentSubmission"),
        (plugin.on_content_published, "PublishedContent"),
    ] {
        let output = plugin.call_bytes(hook, b"not json").unwrap();
        let message = output["error"].as_str().unwrap();
        assert!(message.starts_with(&format!("Invalid {name}")), "{message}");
    }
}

macro_rules! scenario_tests {
    () => {
        #[test]
        fn successful_hooks_return_their_results() {
            common::successful_hooks_return_their_results(&exports!());
        }
        #[test]
        fn failures_are_reported_to_the_host() {
            common::failures_are_reported_to_the_host(&exports!());
        }
        #[test]
        fn failed_content_hooks_leave_the_input_unchanged() {
            common::failed_content_hooks_leave_the_input_unchanged(&exports!());
        }
        #[test]
        fn unreadable_input_is_an_error() {
            common::unreadable_input_is_an_error(&exports!());
        }
    };
}
