//! HTTP ルーティングと `[server].base_path`（リバースプロキシのサブパス配下での公開）

use std::sync::Arc;

use axum::{
    extract::{DefaultBodyLimit, Request},
    http::{uri::PathAndQuery, StatusCode, Uri},
    response::{IntoResponse, Redirect},
    routing::{any, delete, get, patch, post, put},
    Router,
};
use tower::ServiceBuilder;
use tower_http::services::{ServeDir, ServeFile};
use tower_http::trace::TraceLayer;

use crate::config::AegisConfig;
use crate::handlers;
use crate::state::AppState;
use aegis_storage::StorageBackendKind;

/// API・公開サイト・静的ファイルのルーター（パスはすべてルート `/` 起点）
pub fn router(config: &AegisConfig, state: Arc<AppState>) -> Router {
    let cors = axum::middleware::from_fn_with_state(
        Arc::new(crate::cors::CorsPolicy::new(&config.server.cors_origins)),
        crate::cors::cors_middleware,
    );

    let mut app = Router::new()
        .route("/health", get(handlers::health_check))
        .route("/api/v1/health", get(handlers::health_check))
        .route("/setup", get(handlers::setup_page))
        .route("/api/v1/setup/status", get(handlers::setup_status))
        .route("/api/v1/setup", post(handlers::setup_init))
        .route("/api/v1/openapi.json", get(handlers::get_openapi_spec))
        .route("/api/v1/schemas", get(handlers::list_schemas))
        .route("/api/v1/schemas/{content_type}", get(handlers::get_schema))
        .route("/api/v1/queries", get(crate::queries::list_queries))
        .route(
            "/api/v1/contents/{content_type}",
            get(handlers::list_content).post(handlers::create_content),
        )
        .route(
            "/api/v1/contents/{content_type}/{slug}",
            get(handlers::get_content)
                .put(handlers::update_content)
                .delete(handlers::delete_content),
        )
        .route("/api/v1/i18n", get(handlers::get_i18n_info))
        .route(
            "/api/v1/contents/{content_type}/{slug}/translations",
            get(handlers::list_translations).post(handlers::create_translation),
        )
        .route(
            "/api/v1/contents/{content_type}/{slug}/translate",
            get(handlers::list_translation_jobs).post(handlers::request_translation),
        )
        .route(
            "/api/v1/contents/{content_type}/{slug}/versions",
            get(handlers::list_content_versions),
        )
        .route(
            "/api/v1/contents/{content_type}/{slug}/versions/{revision}",
            get(handlers::get_content_version),
        )
        .route(
            "/api/v1/contents/{content_type}/{slug}/versions/{revision}/restore",
            post(handlers::restore_content_version),
        )
        .route(
            "/api/v1/contents/{content_type}/{id}/variants",
            get(handlers::list_variants).post(handlers::upsert_variant),
        )
        .route(
            "/api/v1/contents/{content_type}/{id}/variants/{variant_id}",
            delete(handlers::delete_variant),
        )
        .route(
            "/api/v1/contents/{content_type}/{id}/variants/translations",
            get(handlers::list_variant_translations),
        )
        .route(
            "/api/v1/contents/{content_type}/{id}/variants/{variant_id}/translations/{locale}",
            put(handlers::put_variant_translation).delete(handlers::delete_variant_translation),
        )
        // --- タグ（[tags]） ---
        .route(
            "/api/v1/tags",
            get(handlers::list_tags).post(handlers::create_tag),
        )
        .route(
            "/api/v1/tags/{id}",
            put(handlers::update_tag).delete(handlers::delete_tag),
        )
        .route(
            "/api/v1/tags/{id}/translations",
            get(handlers::list_tag_translations),
        )
        .route(
            "/api/v1/tags/{id}/translations/{locale}",
            put(handlers::put_tag_translation).delete(handlers::delete_tag_translation),
        )
        .route(
            "/api/v1/contents/{content_type}/{slug}/tags",
            get(handlers::get_content_tags).put(handlers::set_content_tag_list),
        )
        // --- コメント（[comments]） ---
        .route(
            "/api/v1/contents/{content_type}/{slug}/comments",
            get(handlers::list_public_comments).post(handlers::submit_comment),
        )
        .route(
            "/api/v1/contents/{content_type}/{id}/comments/state",
            get(handlers::get_content_comments).put(handlers::set_content_comments),
        )
        .route(
            "/api/v1/contents/{content_type}/{slug}/comments/import",
            post(handlers::import_comments),
        )
        .route("/api/v1/comments", get(handlers::list_comments))
        .route(
            "/api/v1/comments/settings",
            get(handlers::get_comment_settings).put(handlers::update_comment_settings),
        )
        .route("/api/v1/comments/bulk", post(handlers::bulk_comments))
        .route(
            "/api/v1/comments/{id}",
            patch(handlers::update_comment).delete(handlers::delete_comment),
        )
        .route(
            "/api/v1/comments/{id}/replies",
            post(handlers::reply_comment),
        )
        .route("/comments/unsubscribe", get(handlers::unsubscribe_page))
        // --- ニュースレター（[newsletter]） ---
        .route(
            "/newsletter",
            get(handlers::newsletter::render_newsletter_page),
        )
        .route(
            "/newsletter/subscribe",
            post(handlers::newsletter::submit_subscribe_form),
        )
        .route(
            "/newsletter/confirm",
            get(handlers::newsletter::show_confirm).post(handlers::newsletter::do_confirm),
        )
        .route(
            "/newsletter/unsubscribe",
            get(handlers::newsletter::show_unsubscribe).post(handlers::newsletter::do_unsubscribe),
        )
        .route(
            "/api/v1/newsletter/subscribe",
            post(handlers::newsletter::subscribe_api),
        )
        .route(
            "/api/v1/newsletter/subscribers",
            get(handlers::newsletter::list_subscribers),
        )
        .route(
            "/api/v1/newsletter/subscribers/delete",
            post(handlers::newsletter::delete_subscribers),
        )
        .route(
            "/api/v1/newsletter/subscribers/export",
            get(handlers::newsletter::export_subscribers),
        )
        .route(
            "/api/v1/newsletter/issues",
            get(handlers::newsletter::list_issues).post(handlers::newsletter::send_issue),
        )
        // --- 問い合わせフォーム（[contact]） ---
        .route("/contact", get(handlers::contact::render_default_contact))
        .route(
            "/contact/{form}",
            get(handlers::contact::render_contact)
                .post(handlers::contact::submit_contact_form)
                // 添付ファイルのある multipart（大きさそのものの上限は項目ごとに確かめる）
                .layer(DefaultBodyLimit::max(
                    config.contact.max_submission_bytes().max(2 * 1024 * 1024),
                )),
        )
        .route("/api/v1/contact/forms", get(handlers::contact::list_forms))
        .route(
            "/api/v1/contact/forms/{form}",
            post(handlers::contact::submit_contact_api),
        )
        .route(
            "/api/v1/contact/messages",
            get(handlers::contact::list_messages),
        )
        .route(
            "/api/v1/contact/messages/bulk",
            post(handlers::contact::bulk_messages),
        )
        .route(
            "/api/v1/contact/messages/{id}/attachments/{field}",
            get(handlers::contact::download_attachment),
        )
        .route(
            "/api/v1/contact/messages/{id}",
            get(handlers::contact::get_message)
                .patch(handlers::contact::update_message)
                .delete(handlers::contact::delete_message),
        )
        // --- 掲示板（[forum]） ---
        .route(
            "/api/v1/forum/settings",
            get(handlers::forum::api_get_forum_settings)
                .put(handlers::forum::api_update_forum_settings),
        )
        .route(
            "/api/v1/forum/reports",
            get(handlers::forum::api_list_reports).post(handlers::forum::api_create_report),
        )
        .route(
            "/api/v1/forum/reports/{id}",
            patch(handlers::forum::api_resolve_report),
        )
        .route(
            "/api/v1/forum/categories",
            get(handlers::forum::api_list_categories).post(handlers::forum::api_create_category),
        )
        .route(
            "/api/v1/forum/categories/{slug}",
            get(handlers::forum::api_get_category)
                .put(handlers::forum::api_update_category)
                .delete(handlers::forum::api_delete_category),
        )
        .route(
            "/api/v1/forum/categories/{slug}/threads",
            get(handlers::forum::api_list_threads),
        )
        .route(
            "/api/v1/forum/threads",
            get(handlers::forum::api_list_all_threads).post(handlers::forum::api_create_thread),
        )
        .route(
            "/api/v1/forum/threads/{id}",
            get(handlers::forum::api_get_thread).delete(handlers::forum::api_delete_thread),
        )
        .route(
            "/api/v1/forum/threads/{id}/status",
            patch(handlers::forum::api_moderate_thread),
        )
        .route(
            "/api/v1/forum/threads/{id}/posts",
            get(handlers::forum::api_list_posts),
        )
        .route(
            "/api/v1/forum/posts",
            post(handlers::forum::api_create_post),
        )
        .route(
            "/api/v1/forum/threads/{id}/pin",
            post(handlers::forum::api_pin_thread),
        )
        .route(
            "/api/v1/forum/threads/{id}/lock",
            post(handlers::forum::api_lock_thread),
        )
        .route(
            "/api/v1/forum/posts/{id}/status",
            patch(handlers::forum::api_moderate_post),
        )
        .route(
            "/api/v1/forum/posts/{id}",
            delete(handlers::forum::api_delete_post),
        )
        .route("/api/v1/schedule", get(handlers::list_schedule))
        .route(
            "/api/v1/storage/upload",
            // axum の既定 (2MB) ではなく設定値をアップロードの上限にする
            post(handlers::upload_file),
        )
        .route("/api/v1/storage/objects", get(handlers::list_objects))
        .route(
            "/api/v1/storage/objects/{*key}",
            delete(handlers::delete_object),
        )
        .route("/api/v1/preview", post(handlers::preview_content))
        .route(
            "/api/v1/preview/frame/{key}",
            get(handlers::preview_frame),
        )
        .route("/api/v1/blocks", get(handlers::list_blocks))
        .route(
            "/api/v1/auth/session",
            post(handlers::create_session)
                .get(handlers::get_current_session)
                .delete(handlers::delete_session),
        )
        .route(
            "/api/v1/auth/session/verify-2fa",
            post(handlers::verify_2fa),
        )
        .route("/api/v1/auth/providers", get(handlers::list_auth_providers))
        .route("/api/v1/auth/registration", post(handlers::register))
        .route(
            "/api/v1/auth/registration/verify",
            post(handlers::verify_registration),
        )
        .route(
            "/api/v1/auth/password-reset",
            post(handlers::request_password_reset),
        )
        .route(
            "/api/v1/auth/password-reset/confirm",
            post(handlers::confirm_password_reset),
        )
        .route(
            "/api/v1/auth/invitations",
            post(handlers::create_invitation),
        )
        .route(
            "/api/v1/auth/invitations/info",
            get(handlers::get_invitation_info),
        )
        .route(
            "/api/v1/auth/invitations/accept",
            post(handlers::accept_invitation),
        )
        .route("/api/v1/auth/oidc/login", get(handlers::oidc_login))
        .route("/api/v1/auth/oidc/callback", get(handlers::oidc_callback))
        .route("/api/v1/auth/saml/login", get(handlers::saml_login))
        .route("/api/v1/auth/saml/acs", post(handlers::saml_acs))
        .route("/api/v1/auth/saml/metadata", get(handlers::saml_metadata))
        .route("/api/v1/audit-logs", get(handlers::list_audit_logs))
        .route(
            "/api/v1/users",
            get(handlers::list_users).post(handlers::create_user),
        )
        .route(
            "/api/v1/users/{username}",
            get(handlers::get_user)
                .patch(handlers::update_user)
                .delete(handlers::delete_user),
        )
        .route(
            "/api/v1/users/{username}/avatar",
            // multipart のヘッダー分の余裕を持たせる（画像そのものの上限はハンドラーで確かめる）
            put(handlers::upload_avatar)
                .delete(handlers::delete_avatar)
                .layer(DefaultBodyLimit::max(handlers::users::MAX_AVATAR_BYTES + 64 * 1024)),
        )
        .route(
            "/api/v1/users/me/tokens",
            get(handlers::list_api_tokens).post(handlers::create_api_token),
        )
        .route(
            "/api/v1/users/me/tokens/{id}",
            delete(handlers::revoke_api_token),
        )
        .route("/api/v1/users/me/2fa/setup", post(handlers::setup_2fa))
        .route("/api/v1/users/me/2fa/enable", post(handlers::enable_2fa))
        .route("/api/v1/users/me/2fa/disable", post(handlers::disable_2fa))
        .route(
            "/api/v1/users/{username}/2fa/reset",
            post(handlers::reset_user_2fa),
        )
        // --- EC（[commerce]） ---
        .route("/api/v1/shop/config", get(handlers::shop_config))
        .route("/api/v1/shop/quote", post(handlers::quote))
        .route("/api/v1/shop/checkout", post(handlers::checkout))
        .route("/api/v1/shop/orders/{id}", get(handlers::get_public_order))
        .route(
            "/api/v1/shop/products/{id}/variants",
            get(handlers::get_public_product_variants),
        )
        .route(
            "/api/v1/shop/webhooks/{provider}",
            post(handlers::payment_webhook),
        )
        .route("/api/v1/orders", get(handlers::list_orders))
        .route("/api/v1/orders/report", get(handlers::sales_report))
        .route("/api/v1/orders/{id}", get(handlers::get_order))
        .route(
            "/api/v1/orders/{id}/status",
            post(handlers::update_order_status),
        )
        .route(
            "/api/v1/orders/{id}/refund",
            post(handlers::refund_order),
        )
        // --- 記事・ページのパスワード（合言葉）保護の解除 ---
        .route(
            "/api/v1/content-auth",
            post(handlers::unlock_content_password),
        )
        // --- 会員アカウント（AegisCMS スタッフとは別管理） ---
        .route("/api/v1/members/register", post(handlers::member_register))
        .route("/api/v1/members/login", post(handlers::member_login))
        .route("/api/v1/members/logout", post(handlers::member_logout))
        .route(
            "/api/v1/members/password-reset",
            post(handlers::member_request_password_reset),
        )
        .route(
            "/api/v1/members/password-reset/complete",
            post(handlers::member_complete_password_reset),
        )
        .route("/api/v1/members/verify", post(handlers::member_verify_email))
        .route(
            "/api/v1/members/verify/resend",
            post(handlers::member_resend_verification),
        )
        .route(
            "/api/v1/members/me",
            get(handlers::get_me)
                .put(handlers::update_me)
                .delete(handlers::delete_me),
        )
        .route(
            "/api/v1/members/me/avatar",
            // multipart のヘッダー分の余裕を持たせる（画像そのものの上限はハンドラーで確かめる）
            put(handlers::upload_my_avatar)
                .delete(handlers::delete_my_avatar)
                .layer(DefaultBodyLimit::max(handlers::users::MAX_AVATAR_BYTES + 64 * 1024)),
        )
        .route("/api/v1/members/orders", get(handlers::list_my_orders))
        .route("/api/v1/members/orders/{id}", get(handlers::get_my_order))
        .route("/api/v1/members/reviews", get(handlers::list_my_reviews))
        // --- 購入（記事の単独購入。docs/members.md 16） ---
        .route(
            "/api/v1/members/purchases",
            get(handlers::list_my_purchases).post(handlers::create_purchase),
        )
        .route("/api/v1/members/plans", get(handlers::list_plans))
        .route(
            "/api/v1/members/subscriptions",
            get(handlers::list_my_subscriptions).post(handlers::create_subscription),
        )
        .route(
            "/api/v1/members/billing-portal",
            post(handlers::billing_portal),
        )
        .route(
            "/api/v1/admin/members/{id}/purchases",
            post(handlers::admin_grant_purchase),
        )
        .route(
            "/api/v1/admin/purchases/{id}/revoke",
            post(handlers::admin_revoke_purchase),
        )
        .route(
            "/api/v1/admin/purchases/{id}/refund",
            post(handlers::admin_refund_purchase),
        )
        .route(
            "/api/v1/admin/subscriptions/{id}/cancel",
            post(handlers::admin_cancel_subscription),
        )
        .route(
            "/api/v1/members/webhooks/stripe",
            post(handlers::member_purchase_webhook),
        )
        .route("/api/v1/admin/members", get(handlers::admin_list_members))
        .route(
            "/api/v1/admin/members/{id}",
            get(handlers::admin_get_member).patch(handlers::admin_set_member_status),
        )
        .route(
            "/api/v1/admin/members/{id}/level",
            put(handlers::admin_set_member_level),
        )
        // --- 商品レビュー（購入者限定・ステマ規制配慮・モデレーション） ---
        .route(
            "/api/v1/products/{product_id}/reviews",
            get(handlers::list_product_reviews).post(handlers::submit_product_review),
        )
        .route("/api/v1/admin/reviews", get(handlers::admin_list_reviews))
        .route(
            "/api/v1/admin/reviews/settings",
            get(handlers::admin_get_review_settings).put(handlers::admin_put_review_settings),
        )
        .route("/api/v1/admin/reviews/bulk", post(handlers::admin_bulk_reviews))
        .route(
            "/api/v1/admin/reviews/{id}",
            get(handlers::admin_get_review).patch(handlers::admin_patch_review),
        )
        .route(
            "/api/v1/admin/reviews/{id}/reply",
            post(handlers::admin_set_reply).delete(handlers::admin_delete_reply),
        )
        .route("/api/v1/plugins", get(handlers::list_plugins))
        .route("/api/v1/plugins/install", post(handlers::install_plugin))
        .route(
            "/api/v1/plugins/order",
            get(handlers::get_plugin_order)
                .put(handlers::set_plugin_order)
                .delete(handlers::reset_plugin_order),
        )
        .route(
            "/api/v1/plugins/{name}/settings",
            get(handlers::get_plugin_settings).put(handlers::update_plugin_settings),
        )
        .route(
            "/api/v1/plugins/{name}/enabled",
            put(handlers::set_plugin_enabled),
        )
        .route(
            "/api/v1/system/settings",
            get(handlers::get_system_settings).put(handlers::update_system_settings),
        )
        .route(
            "/api/v1/site",
            get(handlers::get_site_settings).put(handlers::update_site_settings),
        )
        .route(
            "/api/v1/site/adjacent-articles",
            get(handlers::get_adjacent_settings).put(handlers::update_adjacent_settings),
        )
        .route("/api/v1/public-paths", get(handlers::list_public_paths))
        .route(
            "/api/v1/public-paths/{content_type}",
            put(handlers::update_public_path),
        )
        .route(
            "/api/v1/seo",
            get(handlers::get_seo_settings).put(handlers::update_seo_settings),
        )
        .route(
            "/api/v1/headers",
            get(handlers::get_headers_settings).put(handlers::update_headers_settings),
        )
        // --- お知らせバナー ---
        .route(
            "/api/v1/notices",
            get(handlers::notices::list_notices).post(handlers::notices::create_notice),
        )
        .route(
            "/api/v1/notices/{id}",
            put(handlers::notices::update_notice).delete(handlers::notices::delete_notice),
        )
        // --- リダイレクト ---
        .route(
            "/api/v1/redirects",
            get(handlers::redirects::list_redirects).post(handlers::redirects::create_redirect),
        )
        .route(
            "/api/v1/redirects/{id}",
            put(handlers::redirects::update_redirect).delete(handlers::redirects::delete_redirect),
        )
        // --- リンク切れ検査 ---
        .route(
            "/api/v1/broken-links",
            get(handlers::broken_links::api_get_broken_links),
        )
        .route(
            "/api/v1/broken-links/scan",
            post(handlers::broken_links::api_trigger_scan),
        )
        // --- 通知（[notifications]） ---
        .route(
            "/api/v1/notifications",
            get(handlers::get_notification_status),
        )
        .route(
            "/api/v1/notifications/queue",
            get(handlers::list_notification_queue),
        )
        .route(
            "/api/v1/notifications/queue/{id}",
            delete(handlers::delete_queued_notification),
        )
        .route(
            "/api/v1/notifications/queue/{id}/retry",
            post(handlers::retry_queued_notification),
        )
        .route(
            "/api/v1/notifications/templates",
            get(handlers::list_notification_templates),
        )
        .route(
            "/api/v1/notifications/templates/{name}",
            get(handlers::get_notification_template)
                .put(handlers::save_notification_template)
                .delete(handlers::reset_notification_template),
        )
        .route(
            "/api/v1/notifications/preview",
            post(handlers::preview_notification),
        )
        .route(
            "/api/v1/notifications/test",
            post(handlers::send_test_notification),
        )
        .route("/api/v1/themes", get(handlers::list_themes))
        .route("/api/v1/themes/install", post(handlers::install_theme))
        .route(
            "/api/v1/store/packages",
            get(handlers::store::list_store_packages),
        )
        .route(
            "/api/v1/store/install",
            post(handlers::store::install_store_package),
        )
        .route(
            "/api/v1/store/updates",
            get(handlers::store::get_store_updates),
        )
        .route(
            "/api/v1/themes/active",
            get(handlers::get_active_theme).put(handlers::switch_active_theme),
        )
        .route(
            "/themes/{theme_id}/preview",
            get(handlers::get_theme_preview),
        )
        .route(
            "/themes/{theme_id}/assets/{*path}",
            get(handlers::get_specific_theme_asset),
        )
        .route(
            "/theme/assets/{*path}",
            get(handlers::get_active_theme_asset),
        )
        .route(
            "/plugins/{name}/assets/{*path}",
            get(handlers::get_plugin_asset),
        )
        .route("/api/v1/widgets", get(handlers::list_widgets))
        .route("/widgets/{name}", get(handlers::get_widget_index))
        .route("/widgets/{name}/", get(handlers::get_widget_index))
        .route("/widgets/{name}/{*path}", get(handlers::get_widget_asset))
        .route("/metrics", get(handlers::get_metrics))
        // --- 公開エンドポイント（robots.txt, sitemap.xml, フィード, テンプレートレンダリング） ---
        .route("/robots.txt", get(handlers::get_robots_txt))
        .route("/sitemap.xml", get(handlers::get_sitemap_xml))
        .route("/feed.xml", get(handlers::get_feed))
        .route("/oembed", get(handlers::oembed::get_oembed))
        .route("/", get(handlers::render_index))
        .route("/category/{slug}", get(handlers::render_category))
        .route("/category/{slug}/feed.xml", get(handlers::get_category_feed))
        .route("/tags", get(handlers::render_tags_index))
        .route("/tags/{slug}", get(handlers::render_tag))
        .route("/tags/{slug}/feed.xml", get(handlers::get_tag_feed))
        .route("/products", get(handlers::render_products))
        .route("/products/{slug}", get(handlers::render_product))
        .route("/cart", get(handlers::render_cart))
        .route("/orders/{id}", get(handlers::render_order))
        .route("/shop/cart.js", get(handlers::cart_script))
        .route("/shop/account.js", get(handlers::account_script))
        .route("/shop/reviews.js", get(handlers::reviews_script))
        .route("/account", get(handlers::render_account_home))
        .route("/account/purchase", get(handlers::start_purchase_page))
        .route("/account/subscribe", get(handlers::subscribe_page))
        .route("/account/billing", get(handlers::billing_page))
        .route("/account/login", get(handlers::render_account_login))
        .route("/account/register", get(handlers::render_account_register))
        .route("/account/forgot", get(handlers::render_account_forgot))
        .route("/account/reset", get(handlers::render_account_reset))
        .route("/account/verify", get(handlers::render_account_verify))
        .route("/forum", get(handlers::forum::render_forum_index))
        .route(
            "/forum/{category_slug}",
            get(handlers::forum::render_forum_category),
        )
        .route(
            "/forum/{category_slug}/threads",
            post(handlers::forum::handle_create_thread_form),
        )
        .route(
            "/forum/{category_slug}/{thread_id}",
            get(handlers::forum::render_forum_thread),
        )
        .route(
            "/forum/{category_slug}/{thread_id}/posts",
            post(handlers::forum::handle_create_post_form),
        )
        .route(
            "/forum/{category_slug}/{thread_id}/report",
            post(handlers::forum::handle_create_report_form),
        )
        // --- WordPress 攻撃・走査ボット用ハニーポット ---
        .route("/wp-login.php", any(handlers::honeypot_trap))
        .route("/xmlrpc.php", any(handlers::honeypot_trap))
        .route("/wp-admin", any(handlers::honeypot_trap))
        .route("/wp-admin/{*path}", any(handlers::honeypot_trap))
        .route("/wp-includes/{*path}", any(handlers::honeypot_trap))
        .route("/wp-content/{*path}", any(handlers::honeypot_trap))
        .route("/wp-json", any(handlers::honeypot_trap))
        .route("/wp-json/{*path}", any(handlers::honeypot_trap))
        .route("/{slug}", get(handlers::render_page_or_slug));

    // 記事の一覧・詳細。URL の先頭はスキーマの `public_path` で変えられる（既定は /articles）。
    // 変えたときは、旧 /articles を新しい URL へ 301 で転送する
    {
        let prefix = state.article_prefix().to_string();
        app = app
            .route(&prefix, get(handlers::render_articles))
            .route(&format!("{prefix}/{{slug}}"), get(handlers::render_article));
        if prefix != "/articles" {
            app = app
                .route("/articles", get(handlers::redirect_legacy_article_list))
                .route("/articles/{slug}", get(handlers::redirect_legacy_article));
        }
        // `public_path` を持つカスタム型の詳細ページ（/works/{slug} など）
        for (content_type, prefix) in state
            .public_paths
            .iter()
            .filter(|(content_type, _)| content_type.as_str() != "article")
        {
            let list_type = content_type.clone();
            let feed_type = content_type.clone();
            app = app
                .route(
                    prefix,
                    get(
                        move |axum::extract::State(state): axum::extract::State<Arc<AppState>>,
                              axum::extract::Query(params): axum::extract::Query<
                            handlers::public::IndexParams,
                        >| {
                            let content_type = list_type.clone();
                            async move {
                                handlers::render_custom_list(state, content_type, params.page).await
                            }
                        },
                    ),
                )
                .route(
                    &format!("{prefix}/feed.xml"),
                    get(
                        move |axum::extract::State(state): axum::extract::State<Arc<AppState>>,
                              headers: axum::http::HeaderMap| {
                            let content_type = feed_type.clone();
                            async move {
                                handlers::feed::get_custom_feed(state, content_type, headers).await
                            }
                        },
                    ),
                );
            let content_type = content_type.clone();
            app = app.route(
                &format!("{prefix}/{{slug}}"),
                get(
                    move |axum::extract::State(state): axum::extract::State<Arc<AppState>>,
                          axum::extract::Path(slug): axum::extract::Path<String>,
                          headers: axum::http::HeaderMap| {
                        let content_type = content_type.clone();
                        async move {
                            handlers::render_custom_detail(state, content_type, slug, headers).await
                        }
                    },
                ),
            );
        }
    }

    // サイトの機能が配信するスクリプト・スタイル（`/_<namespace>/...`。URL の `aegis` は応答時に接頭辞へ置き換わる）
    {
        let assets = format!("/_{}", config.server.namespace());
        app = app
            .route(
                &format!("{assets}/consent.js"),
                get(handlers::site_assets::consent_script),
            )
            .route(
                &format!("{assets}/consent.css"),
                get(handlers::site_assets::consent_style),
            )
            .route(
                &format!("{assets}/fonts/{{file}}"),
                get(handlers::site_assets::font_file),
            )
            .route(
                &format!("{assets}/comments.js"),
                get(handlers::site_assets::comments_script),
            )
            .route(
                &format!("{assets}/setup.js"),
                get(handlers::site_assets::setup_script),
            )
            .route(
                &format!("{assets}/notices.js"),
                get(handlers::site_assets::notices_script),
            )
            .route(
                &format!("{assets}/notices.css"),
                get(handlers::site_assets::notices_style),
            );
    }

    // サイト内検索（[search]、feature `search`）。無効なら 404 を返す
    #[cfg(feature = "search")]
    {
        app = app
            .route("/search", get(crate::search::render_search_page))
            .route("/api/v1/search", get(crate::search::search_api));
    }

    // ヘッドレス配信 API（[headless]、feature `headless`）。公開済みだけを返す読み取り専用。無効なら 404 を返す
    #[cfg(feature = "headless")]
    {
        app = app
            .route(
                "/api/v1/public/openapi.json",
                get(crate::headless::openapi_spec),
            )
            .route(
                "/api/v1/public/contents/{content_type}",
                get(crate::headless::list_contents),
            )
            .route(
                "/api/v1/public/contents/{content_type}/{slug}",
                get(crate::headless::get_content),
            );
    }

    // アクセス解析（[analytics]、feature `analytics`）。無効なら 404 を返す
    #[cfg(feature = "analytics")]
    {
        app = app
            .route(
                &format!("/_{}/analytics.js", config.server.namespace()),
                get(crate::analytics::beacon_script_file),
            )
            .route(
                "/api/v1/analytics/event",
                axum::routing::post(crate::analytics::track_event),
            )
            .route(
                "/api/v1/analytics/summary",
                get(crate::analytics::get_summary),
            )
            .route(
                "/api/v1/analytics/export",
                get(crate::analytics::export_csv),
            );
    }

    // ローカルストレージの場合、/uploads で静的ファイル配信
    if config.storage.backend == StorageBackendKind::Local {
        let _ = std::fs::create_dir_all(&config.storage.local.upload_dir);
        let prefix = config.storage.local.public_url_prefix.clone();
        // 問い合わせの添付ファイル（`contact/`）は公開しない。Admin Studio の API からだけ取り出せる
        let uploads = Router::new()
            .fallback_service(ServeDir::new(&config.storage.local.upload_dir))
            .layer(axum::middleware::from_fn(hide_private_uploads));
        app = app.nest_service(&prefix, uploads);
    }

    // Admin Studio SPA 配信（`[server].admin_path`、既定 /admin/）。ビルドはアセットを相対パス（./assets/）で
    // 参照するため、ベースパスに関係なく {admin_path}/assets/* から配信される（スラッシュ無しはリダイレクト）
    if config.paths.admin_dist_dir.exists() {
        let index_file = config.paths.admin_dist_dir.join("index.html");
        let admin_serve = ServeDir::new(&config.paths.admin_dist_dir)
            .not_found_service(ServeFile::new(index_file));
        app = app.nest_service(&config.server.admin_path(), admin_serve);
    } else {
        // ディスクに無ければ、実行ファイルに埋め込んだ Admin Studio を配信する（feature `embed-admin`）
        #[cfg(feature = "embed-admin")]
        {
            app = app.nest_service(
                &config.server.admin_path(),
                axum::routing::get(crate::admin_embed::serve),
            );
        }
    }

    // `[mcp] enabled = false` なら、MCP も OAuth も出さない
    if config.mcp.enabled {
        // MCP（`POST /mcp`）。ツールは中で REST API のルーター（この時点までのルート）を呼ぶ
        let api: Router = app.clone().with_state(state.clone());
        app = app.route(
            "/mcp",
            post(crate::mcp::handle)
                .get(crate::mcp::not_supported)
                .layer(axum::Extension(api.clone())),
        );
        // MCP クライアント向けの OAuth 2.1 認可サーバー（`oauth.rs`）
        app = app
            .route(
                "/.well-known/oauth-protected-resource",
                get(crate::oauth::protected_resource_metadata).options(crate::oauth::preflight),
            )
            .route(
                "/.well-known/oauth-protected-resource/mcp",
                get(crate::oauth::protected_resource_metadata).options(crate::oauth::preflight),
            )
            .route(
                "/.well-known/oauth-authorization-server",
                get(crate::oauth::authorization_server_metadata).options(crate::oauth::preflight),
            )
            .route(
                "/oauth/register",
                post(crate::oauth::register).options(crate::oauth::preflight),
            )
            .route(
                "/oauth/token",
                post(crate::oauth::token).options(crate::oauth::preflight),
            )
            .route("/oauth/authorize.css", get(crate::oauth::authorize_css))
            .route(
                "/oauth/authorize",
                get(crate::oauth::authorize_get)
                    .post(crate::oauth::authorize_post)
                    .layer(axum::Extension(api)),
            );
    } else {
        // 止めているときは、公開サイトの GET 専用の経路に当たって 405 にならないよう、はっきり 404 にする
        for path in [
            "/mcp",
            "/.well-known/oauth-protected-resource",
            "/.well-known/oauth-protected-resource/mcp",
            "/.well-known/oauth-authorization-server",
            "/oauth/register",
            "/oauth/token",
            "/oauth/authorize",
            "/oauth/authorize.css",
        ] {
            app = app.route(path, any(|| async { StatusCode::NOT_FOUND }));
        }
    }

    let app = app
        .layer(cors)
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            crate::inject::inject_middleware,
        ))
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            crate::namespace::namespace_middleware,
        ))
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            redirect_middleware,
        ))
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            security_headers_middleware,
        ))
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            maintenance_middleware,
        ))
        .layer(TraceLayer::new_for_http())
        .with_state(state);
    // 言語の接頭辞（`/en/...`）は、ルーティングの前に取り除いて、言語の中で処理する
    let base_path = config.server.normalized_base_path().unwrap_or_default();
    crate::i18n::wrap(app, &config.i18n, &base_path)
}

/// `/uploads/contact/...`（問い合わせの添付ファイル）を 404 にする
async fn hide_private_uploads(
    request: Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    // The nested router has already removed the uploads prefix. Check the decoded
    // storage path by component before passing it to the static file service.
    if handlers::storage::is_contact_storage_key(&percent_decode(request.uri().path())) {
        return axum::http::StatusCode::NOT_FOUND.into_response();
    }
    next.run(request).await
}

fn percent_decode(path: &str) -> String {
    fn hex(b: u8) -> Option<u8> {
        (b as char).to_digit(16).map(|d| d as u8)
    }
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push(h * 16 + l);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

async fn maintenance_middleware(
    axum::extract::State(state): axum::extract::State<Arc<AppState>>,
    request: Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    let system = state.system();
    if !system.maintenance_mode {
        return next.run(request).await;
    }

    let path = request.uri().path();
    let admin_path = state.config.server.admin_path();
    if path
        .strip_prefix(admin_path.as_str())
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        || path.starts_with("/api/")
        || path.starts_with("/uploads/")
        || path.starts_with("/theme/")
        || path.starts_with("/themes/")
        || path.starts_with("/plugins/")
        || path.starts_with("/widgets/")
        || path == "/health"
        || path == "/metrics"
        || path == "/robots.txt"
        || path == "/sitemap.xml"
        || path == "/favicon.ico"
    {
        return next.run(request).await;
    }

    if let Some(session_id) = crate::auth::extract_session_id(request.headers()) {
        if let Ok(Some(s)) = state.sessions.get_session(&session_id).await {
            if matches!(s.role.as_str(), "admin" | "editor") {
                return next.run(request).await;
            }
        }
    }

    let locale = state.config.theme.locale.as_str();
    let suffix = aegis_theme::messages::translate(locale, "maintenance.title", &[]);
    let escaped_message = aegis_ast::renderer::escape_html(&system.maintenance_message);

    let mut fields = std::collections::HashMap::new();
    fields.insert(
        "message".to_string(),
        serde_json::Value::String(system.maintenance_message.clone()),
    );

    let ctx = aegis_core::PageRenderContext {
        template: "maintenance.html".to_string(),
        content_type: "error".to_string(),
        title: suffix.clone(),
        slug: "maintenance".to_string(),
        content_html: format!("<p>{}</p>", escaped_message),
        fields,
        ..crate::render::site_page_context(&state)
    };

    let html = match state
        .theme
        .render_in(&crate::i18n::current(), &ctx.template, &ctx)
    {
        Ok(rendered) => rendered,
        Err(e) => {
            tracing::warn!(
                "Failed to render maintenance.html template, falling back to default: {}",
                e
            );
            let title = aegis_ast::renderer::escape_html(&ctx.site_title);
            format!(
                r#"<!DOCTYPE html>
<html lang="{}">
<head>
    <meta charset="utf-8">
    <meta name="viewport" content="width=device-width, initial-scale=1">
    <title>{} - {}</title>
    <style>
        body {{ font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif; display: flex; align-items: center; justify-content: center; min-height: 100vh; margin: 0; background-color: #f8fafc; color: #1e293b; }}
        .box {{ background: white; padding: 2.5rem; border-radius: 0.75rem; box-shadow: 0 4px 6px -1px rgba(0, 0, 0, 0.1); max-width: 480px; width: 90%; text-align: center; }}
        h1 {{ font-size: 1.5rem; font-weight: 600; margin-top: 0; margin-bottom: 1rem; color: #0f172a; }}
        p {{ line-height: 1.6; color: #64748b; margin-bottom: 0; }}
    </style>
</head>
<body>
    <div class="box">
        <h1>{}</h1>
        <p>{}</p>
    </div>
</body>
</html>"#,
                locale, title, suffix, title, escaped_message
            )
        }
    };

    // Strict CSP: このページの `<style>` のハッシュを CSP に足す
    aegis_core::csp::record_styles_in(&html);
    let mut response = axum::response::Html(html).into_response();
    *response.status_mut() = StatusCode::SERVICE_UNAVAILABLE;
    response.headers_mut().insert(
        axum::http::header::RETRY_AFTER,
        axum::http::HeaderValue::from_static("300"),
    );
    response
}

/// ページが 404 になったとき、リダイレクトの規則（[`crate::redirects`]）に一致すれば 301 / 302 で転送する。
/// 生きているページの URL は規則があっても奪わない。クエリは、転送先に無ければそのまま引き継ぐ
async fn redirect_middleware(
    axum::extract::State(state): axum::extract::State<Arc<AppState>>,
    request: Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    let lookup = matches!(
        *request.method(),
        axum::http::Method::GET | axum::http::Method::HEAD
    )
    .then(|| {
        (
            request.uri().path().to_string(),
            request.uri().query().map(str::to_string),
        )
    });
    let response = next.run(request).await;
    if response.status() != StatusCode::NOT_FOUND {
        return response;
    }
    let Some((path, query)) = lookup else {
        return response;
    };
    let resolved = state.redirects.read().await.resolve_target(&path);
    let Some((rule_to, rule_status)) = resolved else {
        return response;
    };

    let base_path = state
        .config
        .server
        .normalized_base_path()
        .unwrap_or_default();
    let mut target = under_base_path(&base_path, &rule_to);
    if let Some(query) = query.filter(|q| !q.is_empty() && !rule_to.contains('?')) {
        let (before, fragment) = match target.split_once('#') {
            Some((before, fragment)) => (before.to_string(), format!("#{}", fragment)),
            None => (target.clone(), String::new()),
        };
        target = format!("{}?{}{}", before, query, fragment);
    }
    let Ok(location) =
        axum::http::HeaderValue::from_str(&crate::redirects::encode_location(&target))
    else {
        return response;
    };
    let status = if rule_status == 302 {
        StatusCode::FOUND
    } else {
        StatusCode::MOVED_PERMANENTLY
    };
    let mut redirect = axum::response::Response::new(axum::body::Body::empty());
    *redirect.status_mut() = status;
    redirect
        .headers_mut()
        .insert(axum::http::header::LOCATION, location);
    redirect.headers_mut().insert(
        axum::http::header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static(if status == StatusCode::FOUND {
            "no-cache"
        } else {
            "public, max-age=3600"
        }),
    );
    redirect
}

async fn security_headers_middleware(
    axum::extract::State(state): axum::extract::State<Arc<AppState>>,
    request: Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    let path = request.uri().path().to_string();
    // Strict CSP（`[security].strict_csp`）のために、このリクエストで信頼できる出どころが出したインラインの
    // スクリプトのハッシュを集める。応答の本文は名前空間の置き換えを受けるので、ハッシュも置き換えたあとの本文で取る
    let strict = state.config.security.strict_csp;
    let (mut response, hashes) = if strict == aegis_ast::StrictCsp::Off {
        (
            next.run(request).await,
            aegis_core::csp::CollectedHashes::default(),
        )
    } else {
        let ns = state.config.server.namespace();
        aegis_core::csp::collect_hashes(
            move |body| crate::namespace::rewrite(body, &ns).into_owned(),
            next.run(request),
        )
        .await
    };
    let headers_config = state.headers();
    // 有効なプラグインのカスタムブロックが埋め込む iframe の配信元を CSP の frame-src に足す
    let mut frame_hosts = {
        let supervisor = state.supervisor.read().await;
        let mut hosts = supervisor.frame_domains();
        // 管理者が許可したホストは、それを受け入れるプラグインが有効なときだけ
        if supervisor.accepts_site_frame_domains() {
            hosts.extend(crate::embeds::site_frame_domains(&state));
        }
        hosts
    };
    frame_hosts.sort();
    frame_hosts.dedup();
    let captchas = &state.captcha;
    let others = [
        &captchas.contact,
        &captchas.newsletter,
        &captchas.comments,
        &captchas.forum,
    ]
    .map(|c| c.as_ref().map(|c| c.csp_hosts()).unwrap_or_default());
    let mut captcha_hosts: Vec<String> = Vec::new();
    for host in others.into_iter().flatten() {
        if !captcha_hosts.contains(&host) {
            captcha_hosts.push(host);
        }
    }
    let plugin_csp = state.supervisor.read().await.csp_sources();
    // Admin Studio の画面（静的ファイル）だけ、スクリプトを自分のオリジンに限る
    let admin_path = state
        .config
        .server
        .normalized_admin_path()
        .unwrap_or_else(|_| "/admin".to_string());
    let is_admin_ui = path == admin_path || path.starts_with(&format!("{admin_path}/"));
    if is_admin_ui {
        headers_config.apply_to_admin_headers_with_sources(
            response.headers_mut(),
            &frame_hosts,
            &captcha_hosts,
            &plugin_csp,
        );
    } else {
        headers_config.apply_to_headers_with_sources(
            response.headers_mut(),
            &frame_hosts,
            &captcha_hosts,
            &plugin_csp,
        );
    }

    // アクティブなテーマが `theme.json` で宣言した、外部のスタイル・フォント・画像のホスト（Google Fonts など）
    if !is_admin_ui {
        let theme_csp = state.theme.active_csp();
        if !theme_csp.is_empty() {
            let current = response
                .headers()
                .get(axum::http::header::CONTENT_SECURITY_POLICY)
                .and_then(|v| v.to_str().ok())
                .map(str::to_string);
            if let Some(current) = current {
                let merged = crate::headers::with_theme_csp_sources(&current, &theme_csp);
                if let Ok(value) = axum::http::HeaderValue::from_str(&merged) {
                    response
                        .headers_mut()
                        .insert(axum::http::header::CONTENT_SECURITY_POLICY, value);
                }
            }
        }
    }

    // 公開ページの Strict CSP: `unsafe-inline` を外し、インラインのスクリプトはハッシュで許す。
    // 管理者が CSP を上書きしているときは、その値が優先
    // （既定の CSP の定数に `unsafe-inline` は無い。`off` / `report-only` のときだけ、前の動きとして足す）
    if !is_admin_ui && headers_config.content_security_policy.is_none() {
        let current = response
            .headers()
            .get(axum::http::header::CONTENT_SECURITY_POLICY)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        if let Some(current) = current {
            let set = |response: &mut axum::response::Response, name, csp: &str| {
                if let Ok(value) = axum::http::HeaderValue::from_str(csp) {
                    response.headers_mut().insert(name, value);
                }
            };
            let enforce = axum::http::header::CONTENT_SECURITY_POLICY;
            let report = axum::http::HeaderName::from_static("content-security-policy-report-only");
            match strict {
                aegis_ast::StrictCsp::On => {
                    set(
                        &mut response,
                        enforce,
                        &crate::headers::strict_csp(&current, &hashes),
                    );
                }
                aegis_ast::StrictCsp::ReportOnly => {
                    set(
                        &mut response,
                        report,
                        &crate::headers::strict_csp(&current, &hashes),
                    );
                    set(
                        &mut response,
                        enforce,
                        &aegis_core::csp::with_legacy_inline(&current),
                    );
                }
                aegis_ast::StrictCsp::Off => {
                    set(
                        &mut response,
                        enforce,
                        &aegis_core::csp::with_legacy_inline(&current),
                    );
                }
            }
        }
    }

    // 管理画面のプレビューのページ: 公開ページと同じ CSP で、不透明なオリジンの中で動かす（管理画面の
    // セッションに触れない）。中身は公開ページと同じなので、どのオリジンの iframe にも入れてよい
    // （開発用の Vite のサーバーなど）
    if path.starts_with("/api/v1/preview/frame/") {
        let headers = response.headers_mut();
        headers.remove(axum::http::header::X_FRAME_OPTIONS);
        let csp = headers
            .get(axum::http::header::CONTENT_SECURITY_POLICY)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .replace("frame-ancestors 'self'", "frame-ancestors *");
        let mut csp = format!("{} sandbox allow-scripts;", csp.trim_end());
        // メールのプレビューは `style` 属性で作る（HTML メールの作り方）。属性だけ許す
        let attr = headers.remove("x-preview-style-attr");
        if attr.is_some_and(|v| v == "1") {
            csp.push_str(" style-src-attr 'unsafe-inline';");
        }
        if let Ok(value) = axum::http::HeaderValue::from_str(csp.trim()) {
            headers.insert(axum::http::header::CONTENT_SECURITY_POLICY, value);
        }
    }

    // SVG ドキュメントとして直接開かれた場合の XSS 防止: スクリプト実行を完全遮断
    let is_svg = path.ends_with(".svg")
        || response
            .headers()
            .get(axum::http::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|ct| ct.starts_with("image/svg+xml"));
    if is_svg {
        response.headers_mut().insert(
            axum::http::header::CONTENT_SECURITY_POLICY,
            axum::http::HeaderValue::from_static("default-src 'none'; style-src 'unsafe-inline'"),
        );
    }

    // ウィジェット（`/widgets/<name>/`）の文書は、`core/widget` の iframe と同じ `sandbox` で動かす。
    // iframe の `sandbox` 属性は、URL を直接開かれると効かないため（開かれてもサイトのオリジンにならない）
    if path.starts_with("/widgets/") {
        sandbox_widget_documents(&mut response);
    }
    // プラグインのアセットは文書の種類を配信しない（`handlers::plugin::get_plugin_asset`）。
    // それでも文書が返るとき（ハンドラーの変更など）は、スクリプトを動かさずにダウンロードさせる
    if path.starts_with("/plugins/") {
        neutralize_documents(&mut response);
    }

    // アップロードしたファイルは公開ページと同じオリジンから配る。HTML や JavaScript が置かれていても
    // （以前に保存されたもの・ストレージを直接書き換えられたもの）、スクリプトを実行させない
    let uploads = state
        .config
        .storage
        .local
        .public_url_prefix
        .trim_end_matches('/');
    if state.config.storage.backend == StorageBackendKind::Local
        && !uploads.is_empty()
        && (path == uploads || path.starts_with(&format!("{uploads}/")))
    {
        harden_upload_response(&mut response);
    }

    response
}

/// 応答の Content-Type（`;` 以降を除いた小文字）
fn response_kind(response: &axum::response::Response) -> String {
    response
        .headers()
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase()
}

/// ブラウザーが文書として開き、スクリプトを動かせる種類（HTML・XHTML・XML。SVG は別に止める）
fn is_active_document(kind: &str) -> bool {
    matches!(
        kind,
        "text/html" | "application/xhtml+xml" | "text/xml" | "application/xml" | "text/xsl"
    ) || (kind.ends_with("+xml") && kind != "image/svg+xml")
}

/// ウィジェットの HTML の CSP に `sandbox allow-scripts allow-forms` を足す（不透明なオリジンで動き、
/// サイトの Cookie・Admin Studio のセッション・同じオリジンの API に触れない）。HTML 以外の文書は
/// [`neutralize_documents`] と同じく、スクリプトを動かさずにダウンロードさせる
fn sandbox_widget_documents(response: &mut axum::response::Response) {
    use axum::http::{header, HeaderValue};
    let kind = response_kind(response);
    if kind != "text/html" && kind != "application/xhtml+xml" {
        neutralize_documents(response);
        return;
    }
    let headers = response.headers_mut();
    let csp = headers
        .get(header::CONTENT_SECURITY_POLICY)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .trim_end()
        .trim_end_matches(';')
        .to_string();
    let csp = if csp.is_empty() {
        "sandbox allow-scripts allow-forms".to_string()
    } else {
        format!("{csp}; sandbox allow-scripts allow-forms")
    };
    if let Ok(value) = HeaderValue::from_str(&csp) {
        headers.insert(header::CONTENT_SECURITY_POLICY, value);
    }
}

/// 文書の種類（[`is_active_document`]）なら、スクリプトを動かさない CSP を付けてダウンロードさせる
fn neutralize_documents(response: &mut axum::response::Response) {
    use axum::http::{header, HeaderValue};
    if !is_active_document(&response_kind(response)) {
        return;
    }
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; sandbox"),
    );
    headers.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_static("attachment"),
    );
}

/// `/uploads` の応答に付ける防御: 種類の推測を止め（`nosniff`）、スクリプトを実行できる種類
/// （HTML・XML・JavaScript）は、スクリプトを動かさない CSP を付けてダウンロードさせる
fn harden_upload_response(response: &mut axum::response::Response) {
    use axum::http::{header, HeaderValue};
    let headers = response.headers_mut();
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    let kind = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let active = matches!(
        kind.as_str(),
        "text/html"
            | "application/xhtml+xml"
            | "text/xml"
            | "application/xml"
            | "text/javascript"
            | "application/javascript"
            | "application/ecmascript"
            | "text/ecmascript"
            | "application/x-javascript"
            | "text/xsl"
    ) || (kind.ends_with("+xml") && kind != "image/svg+xml");
    if active {
        headers.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static("default-src 'none'; sandbox"),
        );
        headers.insert(
            header::CONTENT_DISPOSITION,
            HeaderValue::from_static("attachment"),
        );
    }
}

/// `router` を `base_path`（`ServerConfig::normalized_base_path` の値）配下で公開する。
///
/// `{base_path}/...` へのリクエストはベースパスを取り除いてから `router` に渡す。ベースパスの無い
/// リクエストもそのまま受け付けるため、プロキシがパスを取り除く設定でも、コンテナのヘルスチェック
/// （`/api/v1/health`）のようにサーバーへ直接アクセスする場合でも動く。
///
/// `admin_path`（`ServerConfig::normalized_admin_path` の値）はスラッシュ付きへリダイレクトする。
pub fn with_base_path(router: Router, base_path: &str, admin_path: &str) -> Router {
    let admin_index = format!("{}{}/", base_path, admin_path);
    let redirect_to_admin = get(move || async move { Redirect::temporary(&admin_index) });
    let mut app = Router::new().route(admin_path, redirect_to_admin.clone());
    if !base_path.is_empty() {
        app = app.route(&format!("{}{}", base_path, admin_path), redirect_to_admin);
    }
    let base_path = base_path.to_string();
    app.fallback_service(
        ServiceBuilder::new()
            .map_request(move |req: Request| strip_base_path(&base_path, req))
            .service(router),
    )
}

/// ルート起点のパス（`/admin/`、`/uploads` など）にベースパスを付ける。絶対 URL（`https://...`、
/// `//cdn...`）はそのまま返す
pub fn under_base_path(base_path: &str, url: &str) -> String {
    if url.starts_with('/') && !url.starts_with("//") {
        format!("{}{}", base_path, url)
    } else {
        url.to_string()
    }
}

/// リクエストの URI から先頭の `base_path` を取り除く（`/cms` → `/`、`/cms/a?x=1` → `/a?x=1`）
fn strip_base_path(base_path: &str, mut req: Request) -> Request {
    if base_path.is_empty() {
        return req;
    }
    let Some(rest) = req.uri().path().strip_prefix(base_path) else {
        return req;
    };
    if !rest.is_empty() && !rest.starts_with('/') {
        // `/cms` に対する `/cmsx` のような別のパス
        return req;
    }
    let path = if rest.is_empty() { "/" } else { rest };
    let path_and_query = match req.uri().query() {
        Some(query) => format!("{}?{}", path, query),
        None => path.to_string(),
    };
    let mut parts = req.uri().clone().into_parts();
    let Ok(path_and_query) = PathAndQuery::try_from(path_and_query) else {
        return req;
    };
    parts.path_and_query = Some(path_and_query);
    if let Ok(uri) = Uri::from_parts(parts) {
        *req.uri_mut() = uri;
    }
    req
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::{header, StatusCode};
    use tower::ServiceExt;

    #[tokio::test]
    async fn test_widget_documents_run_in_a_sandbox_even_when_opened_directly() {
        let dir = std::env::temp_dir().join(format!("aegis_widget_csp_{}", uuid::Uuid::new_v4()));
        let widget = dir.join("calc");
        std::fs::create_dir_all(widget.join("assets")).unwrap();
        std::fs::write(widget.join("index.html"), "<!doctype html><p>calc</p>").unwrap();
        std::fs::write(widget.join("assets").join("app.js"), "1").unwrap();
        std::fs::write(widget.join("data.xml"), "<x/>").unwrap();
        let mut config = crate::config::AegisConfig::default();
        config.paths.widgets_dir = dir.clone();
        let state = crate::test_support::test_state_with_config(
            config,
            aegis_runtime::PluginSupervisor::new(),
        )
        .await;
        let get = |uri: &'static str| {
            let app = router(&state.config, state.clone());
            async move {
                app.oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
                    .await
                    .unwrap()
            }
        };

        for uri in ["/widgets/calc/", "/widgets/calc/index.html"] {
            let response = get(uri).await;
            assert_eq!(response.status(), StatusCode::OK, "{uri}");
            let csp = response.headers()[header::CONTENT_SECURITY_POLICY]
                .to_str()
                .unwrap();
            // 公開ページの CSP を保ったまま、iframe と同じ sandbox が付く（allow-same-origin なし）
            assert!(csp.contains("default-src"), "{csp}");
            assert!(
                csp.ends_with("; sandbox allow-scripts allow-forms"),
                "{csp}"
            );
            assert!(!csp.contains("allow-same-origin"), "{csp}");
        }
        // スクリプトなどのアセットはそのまま（ダウンロードにしない）
        let js = get("/widgets/calc/assets/app.js").await;
        assert_eq!(js.status(), StatusCode::OK);
        assert!(js.headers().get(header::CONTENT_DISPOSITION).is_none());
        // 種類の分からないファイル（XML など）は、文書として開かれない形で返る
        let xml = get("/widgets/calc/data.xml").await;
        assert_eq!(
            xml.headers()[header::CONTENT_TYPE],
            "application/octet-stream"
        );
        assert_eq!(xml.headers()[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_documents_are_neutralized_but_other_assets_are_not() {
        let respond = |content_type: &str| {
            let mut response = axum::response::Response::new(Body::empty());
            response
                .headers_mut()
                .insert(header::CONTENT_TYPE, content_type.parse().unwrap());
            neutralize_documents(&mut response);
            response
        };
        for kind in [
            "text/html; charset=utf-8",
            "application/xhtml+xml",
            "text/xml",
            "application/rss+xml",
        ] {
            let response = respond(kind);
            assert_eq!(
                response.headers()[header::CONTENT_DISPOSITION],
                "attachment",
                "{kind}"
            );
        }
        for kind in [
            "application/javascript",
            "text/css",
            "image/png",
            "font/woff2",
            "image/svg+xml",
        ] {
            let response = respond(kind);
            assert!(
                response
                    .headers()
                    .get(header::CONTENT_DISPOSITION)
                    .is_none(),
                "{kind}"
            );
        }
    }

    #[test]
    fn test_upload_responses_never_run_scripts() {
        let respond = |content_type: &str| {
            let mut response = axum::response::Response::new(Body::empty());
            response
                .headers_mut()
                .insert(header::CONTENT_TYPE, content_type.parse().unwrap());
            harden_upload_response(&mut response);
            response
        };
        for kind in [
            "text/html",
            "text/html; charset=utf-8",
            "application/xhtml+xml",
            "text/xml",
            "application/javascript",
            "text/javascript",
            "application/atom+xml",
        ] {
            let response = respond(kind);
            let headers = response.headers();
            assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff", "{kind}");
            assert!(
                headers[header::CONTENT_SECURITY_POLICY]
                    .to_str()
                    .unwrap()
                    .contains("sandbox"),
                "{kind}"
            );
            assert_eq!(headers[header::CONTENT_DISPOSITION], "attachment", "{kind}");
        }
        // 画像・PDF は表示のまま（nosniff だけ付く）
        for kind in ["image/png", "image/svg+xml", "application/pdf"] {
            let response = respond(kind);
            let headers = response.headers();
            assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff", "{kind}");
            assert!(headers.get(header::CONTENT_DISPOSITION).is_none(), "{kind}");
        }
    }

    fn echo_router() -> Router {
        Router::new()
            .route("/", get(|| async { "index" }))
            .route("/{slug}", get(|uri: Uri| async move { uri.to_string() }))
            .route(
                "/api/v1/health",
                get(|uri: Uri| async move { uri.to_string() }),
            )
    }

    async fn get_text(app: &Router, path: &str) -> (StatusCode, String, Option<String>) {
        let res = app
            .clone()
            .oneshot(Request::get(path).body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = res.status();
        let location = res
            .headers()
            .get(header::LOCATION)
            .map(|v| v.to_str().unwrap().to_string());
        let body = axum::body::to_bytes(res.into_body(), 1 << 16)
            .await
            .unwrap();
        (status, String::from_utf8(body.to_vec()).unwrap(), location)
    }

    #[tokio::test]
    async fn test_maintenance_mode_middleware() {
        let config = AegisConfig::default();
        let state = crate::test_support::test_state_with_config(
            config.clone(),
            aegis_runtime::PluginSupervisor::new(),
        )
        .await;
        let app = router(&config, state.clone());

        // 既定ではメンテナンスモードは無効
        let (status, _, _) = get_text(&app, "/health").await;
        assert_eq!(status, StatusCode::OK);

        // メンテナンスモードを有効化
        state.system.write().unwrap().maintenance_mode = Some(true);
        state.system.write().unwrap().maintenance_message = Some("System is updating".to_string());

        // 公開ルート / は 503 Service Unavailable
        let (status, body, _) = get_text(&app, "/").await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert!(body.contains("System is updating"));

        assert!(body.contains(r#"<html lang="en">"#) && body.contains("- Maintenance</title>"));

        // 管理・ヘルスチェック・API ルートはアクセス可能
        let (status, _, _) = get_text(&app, "/health").await;
        assert_eq!(status, StatusCode::OK);
        let (status, _, _) = get_text(&app, "/api/v1/health").await;
        assert_eq!(status, StatusCode::OK);

        // 管理者セッション付きリクエストなら公開ルートもアクセス可能
        let session = state
            .sessions
            .create_session("admin1", "admin", std::collections::HashMap::new(), None)
            .await
            .unwrap();
        let res = app
            .clone()
            .oneshot(
                Request::get("/")
                    .header(header::AUTHORIZATION, format!("Bearer {}", session.id))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_ne!(res.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    #[tokio::test]
    async fn test_maintenance_page_follows_the_theme_locale() {
        let mut config = AegisConfig::default();
        config.theme.locale = "ja".to_string();
        let state = crate::test_support::test_state_with_config(
            config.clone(),
            aegis_runtime::PluginSupervisor::new(),
        )
        .await;
        state.system.write().unwrap().maintenance_mode = Some(true);
        let app = router(&config, state);
        let (status, body, _) = get_text(&app, "/").await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert!(body.contains(r#"<html lang="ja">"#), "{}", body);
        assert!(body.contains("- メンテナンス中</title>"), "{}", body);
    }

    #[tokio::test]
    async fn test_maintenance_page_can_be_overridden_by_theme() {
        let config = AegisConfig::default();
        let state = crate::test_support::test_state_with_config(
            config.clone(),
            aegis_runtime::PluginSupervisor::new(),
        )
        .await;
        state.theme.register_template(
            "maintenance.html",
            r#"<!DOCTYPE html><html><body><main class="custom-maint"><h1>{{ site_title }} | {{ title }}</h1><p class="msg">{{ fields.message }}</p></main></body></html>"#,
        );
        state.system.write().unwrap().maintenance_mode = Some(true);
        state.system.write().unwrap().maintenance_message =
            Some("Planned upgrade <soon>".to_string());

        let app = router(&config, state.clone());
        let (status, body, _) = get_text(&app, "/").await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert!(body.contains(r#"<main class="custom-maint">"#), "{}", body);
        assert!(
            body.contains(r#"<p class="msg">Planned upgrade &lt;soon&gt;</p>"#),
            "{}",
            body
        );

        // 壊れたテンプレートでも 503 フォールバックで応答する
        state
            .theme
            .register_template("maintenance.html", "{% if unclosed %}");
        let (status, body, _) = get_text(&app, "/").await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert!(body.contains("Planned upgrade &lt;soon&gt;"), "{}", body);
    }

    #[test]
    fn test_under_base_path() {
        assert_eq!(under_base_path("", "/admin/"), "/admin/");
        assert_eq!(under_base_path("/cms", "/admin/"), "/cms/admin/");
        assert_eq!(under_base_path("/cms", "/uploads"), "/cms/uploads");
        assert_eq!(
            under_base_path("/cms", "https://admin.example.com/admin/"),
            "https://admin.example.com/admin/"
        );
        assert_eq!(
            under_base_path("/cms", "//cdn.example.com/u"),
            "//cdn.example.com/u"
        );
    }

    #[tokio::test]
    async fn test_base_path_is_stripped_before_routing() {
        let app = with_base_path(echo_router(), "/sites/cms", "/admin");
        assert_eq!(get_text(&app, "/sites/cms").await.1, "index");
        assert_eq!(get_text(&app, "/sites/cms/").await.1, "index");
        assert_eq!(
            get_text(&app, "/sites/cms/api/v1/health?verbose=1").await.1,
            "/api/v1/health?verbose=1"
        );
        assert_eq!(get_text(&app, "/sites/cms/about").await.1, "/about");
        // ベースパスの無いリクエスト（パスを取り除くプロキシ・直接のヘルスチェック）
        assert_eq!(get_text(&app, "/api/v1/health").await.1, "/api/v1/health");
        // 前方一致するだけの別のパスは取り除かない
        let app = with_base_path(echo_router(), "/cms", "/admin");
        assert_eq!(get_text(&app, "/cmsx").await.1, "/cmsx");
        assert_eq!(get_text(&app, "/cms/cmsx").await.1, "/cmsx");
    }

    #[tokio::test]
    async fn test_admin_redirects_to_trailing_slash_under_base_path() {
        for (base, path, expected) in [
            ("", "/admin", "/admin/"),
            ("/cms", "/cms/admin", "/cms/admin/"),
            ("/cms", "/admin", "/cms/admin/"),
        ] {
            let app = with_base_path(echo_router(), base, "/admin");
            let (status, _, location) = get_text(&app, path).await;
            assert_eq!(status, StatusCode::TEMPORARY_REDIRECT, "{}", path);
            assert_eq!(location.as_deref(), Some(expected), "{}", path);
        }
    }

    #[tokio::test]
    async fn test_custom_admin_path_serves_the_admin_studio_instead_of_admin() {
        let dist = std::env::temp_dir().join(format!("aegis-admin-dist-{}", std::process::id()));
        std::fs::create_dir_all(&dist).unwrap();
        std::fs::write(dist.join("index.html"), "admin studio").unwrap();
        let mut config = AegisConfig::default();
        config.paths.admin_dist_dir = dist.clone();
        config.server.admin_path = "/backstage".to_string();
        let state = crate::test_support::test_state_with_config(
            config.clone(),
            aegis_runtime::PluginSupervisor::new(),
        )
        .await;
        let app = with_base_path(router(&config, state), "", "/backstage");

        let (status, _, location) = get_text(&app, "/backstage").await;
        assert_eq!(status, StatusCode::TEMPORARY_REDIRECT);
        assert_eq!(location.as_deref(), Some("/backstage/"));
        let (status, body, _) = get_text(&app, "/backstage/").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, "admin studio");
        // 既定の /admin は Admin Studio ではなくなる（公開サイトの 404）
        let (status, body, location) = get_text(&app, "/admin/").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_ne!(body, "admin studio");
        assert_eq!(get_text(&app, "/admin").await.0, StatusCode::NOT_FOUND);
        assert!(location.is_none());
        let _ = std::fs::remove_dir_all(&dist);
    }
}
