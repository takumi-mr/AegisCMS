//! プラグインが使う型の補助メソッド

use aegis_plugin_sdk::{
    types::{InjectedScript, PageRenderContext},
    OrderAdjustment, OrderContext, PluginError, PostContext,
};

#[test]
fn only_decisions_and_unreadable_input_are_permanent_errors() {
    let cases = [
        (PluginError::Rejected("no".into()), true, "no"),
        (
            PluginError::Serialization("bad".into()),
            true,
            "Serialization error: bad",
        ),
        (
            PluginError::Execution("boom".into()),
            false,
            "Execution error: boom",
        ),
        (
            PluginError::Host("down".into()),
            false,
            "Host API error: down",
        ),
    ];
    for (error, permanent, message) in cases {
        assert_eq!(error.is_permanent(), permanent, "{message}");
        assert_eq!(error.to_string(), message);
    }
    let error: PluginError = serde_json::from_str::<u8>("x").unwrap_err().into();
    assert!(error.is_permanent());
}

#[test]
fn blocks_are_read_from_and_written_to_the_post() {
    let mut post = PostContext::default();
    assert!(post.blocks().unwrap().is_empty());
    post.set_blocks(&[]).unwrap();
    assert_eq!(post.blocks_json, "[]");
    post.blocks_json = "not json".into();
    assert!(post.blocks().is_err());
}

#[test]
fn discounts_but_not_charges_reduce_the_discounted_subtotal() {
    let order = OrderContext {
        subtotal: 1000,
        adjustments: vec![
            OrderAdjustment::new("discount", "Sale", -200),
            OrderAdjustment::new("shipping", "Post", 500),
        ],
        ..OrderContext::default()
    };
    assert_eq!(order.discounted_subtotal(), 800);
}

#[test]
fn script_tags_follow_the_requested_attributes() {
    let page = PageRenderContext {
        extra_head: "<meta>".into(),
        prepend_content: "a".into(),
        content_html: "b".into(),
        append_content: "c".into(),
        scripts: vec![InjectedScript::external("https://example.com/a.js")
            .async_load()
            .deferred()
            .crossorigin()
            .with_consent("analytics")],
        ..PageRenderContext::default()
    };
    assert_eq!(page.composed_html(), "abc");
    let head = page.head_html();
    assert!(head.starts_with("<meta>\n<script"), "{head}");
    for expected in [
        "type=\"text/plain\"",
        "data-aegis-consent=\"analytics\"",
        "src=\"https://example.com/a.js\"",
        " async",
        " defer",
        "crossorigin=\"anonymous\"",
    ] {
        assert!(head.contains(expected), "{expected}: {head}");
    }
}
