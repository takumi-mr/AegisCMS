//! 何も実装しないプラグインの、各フックの既定の動き
#![allow(unsafe_code)]

#[macro_use]
mod common;

use aegis_plugin_sdk::prelude::*;
use common::{block, comment, notification, order, page, post, published, translation, user};
use serde_json::json;

#[derive(Default)]
pub struct EmptyPlugin;

impl Plugin for EmptyPlugin {}

aegis_plugin_sdk::register_plugin!(EmptyPlugin);

#[test]
fn hooks_pass_the_input_through() {
    let plugin = exports!();
    for (hook, input) in [
        (plugin.on_before_save, post("a")),
        (plugin.on_user_authenticated, user("a@example.com")),
        (plugin.transform_content_ast, json!([block("a")])),
        (plugin.on_render_page, page("a")),
    ] {
        assert_eq!(plugin.call(hook, &input), Some(input));
    }
    let calculated = plugin.call(plugin.calculate_order, &order("jpy")).unwrap();
    assert_eq!(calculated["total"], 100);
    assert_eq!(calculated["adjustments"], json!([]));
}

#[test]
fn hooks_with_nothing_to_do_say_so() {
    let plugin = exports!();
    assert_eq!(
        plugin.call(plugin.render_blocks, &json!({ "blocks": [block("a")] })),
        Some(json!({ "html": [] }))
    );
    let change = json!({ "order": order("jpy"), "occurred_at": "2026-01-01T00:00:00Z" });
    assert_eq!(plugin.call(plugin.on_order_status_changed, &change), None);
    assert_eq!(
        plugin.call(plugin.on_content_published, &published("a")),
        None
    );
    assert_eq!(
        plugin.call(plugin.send_notification, &notification("hi")),
        Some(json!({ "skipped": true }))
    );
    assert_eq!(
        plugin.call(plugin.check_comment, &comment("hi")),
        Some(json!({ "verdict": "allow" }))
    );
    // 翻訳だけは、実装していなければ失敗にする
    let translated = plugin.call(plugin.translate, &translation("ja")).unwrap();
    assert_eq!(translated["permanent"], true);
}
