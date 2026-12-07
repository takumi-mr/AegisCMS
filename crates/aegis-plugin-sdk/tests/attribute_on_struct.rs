//! 構造体に付けた `#[aegis_plugin]` で作るエクスポート。`register_plugin!` と同じ動きになる
#![allow(unsafe_code)]

#[macro_use]
mod common;

use aegis_plugin_sdk::prelude::*;
use aegis_plugin_sdk::{
    CommentSubmission, CommentVerdict, Delivery, NotificationMessage, OrderAdjustment,
    OrderContext, OrderStatusChange, PublishedContent, TranslateRequest, TranslateResponse,
    TranslatedSegment, UserAuthContext,
};

#[aegis_plugin]
#[derive(Default)]
pub struct ScenarioPlugin;

scenario_hooks!(ScenarioPlugin);
scenario_tests!();
