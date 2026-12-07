//! `register_plugin!` で作るエクスポート
#![allow(unsafe_code)]

#[macro_use]
mod common;

use aegis_plugin_sdk::prelude::*;
use aegis_plugin_sdk::{
    CommentSubmission, CommentVerdict, Delivery, NotificationMessage, OrderAdjustment,
    OrderContext, OrderStatusChange, PublishedContent, TranslateRequest, TranslateResponse,
    TranslatedSegment, UserAuthContext,
};

#[derive(Default)]
pub struct ScenarioPlugin;

scenario_hooks!(ScenarioPlugin);
aegis_plugin_sdk::register_plugin!(ScenarioPlugin);
scenario_tests!();
