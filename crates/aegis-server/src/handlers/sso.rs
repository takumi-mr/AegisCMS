//! シングルサインオン（OpenID Connect / SAML）のハンドラーの共通部分: ログイン方法の一覧、IdP への
//! リダイレクト、検証済みのログインの完了と Admin Studio への戻り

use axum::{
    extract::State,
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;
use std::sync::Arc;

use super::auth::{complete_login, LoginRefusal};
use crate::audit::AuditContext;
use crate::state::{AppState, SsoLogin};
use aegis_core::{AegisError, AuditAction, AuditOutcome, AuthCredentials};

/// `login_error` for failures on the server side (details go to the log and the audit log)
const SERVER_ERROR: &str = "server_error";

/// SSO を始めたブラウザを覚えておく Cookie（ログイン CSRF 対策）。IdP からの戻りが、始めたのと同じ
/// ブラウザからだと確かめる。無いと、攻撃者が自分のアカウントで済ませた戻りの URL（SAMLResponse）を
/// 被害者に開かせて、被害者のブラウザを攻撃者のアカウントでログインさせられる
const SSO_BINDING_COOKIE: &str = "aegis_sso_binding";
/// 始めたログインを覚えておく時間（IdP でのログインに使える時間）
const SSO_BINDING_TTL_SECS: u64 = 600;
const SSO_BINDING_PREFIX: &str = "sso_binding:";

fn random_value() -> String {
    format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
}

/// 紐付けの Cookie。SAML の戻りは IdP のサイトからの POST なので `SameSite=None`（`Secure` が要る）、
/// OIDC の戻りは画面の移動なので `SameSite=Lax`
fn binding_cookie(
    state: &AppState,
    value: &str,
    max_age: u64,
    cross_site_post: bool,
    secure: bool,
) -> HeaderValue {
    let same_site = if cross_site_post { "None" } else { "Lax" };
    // 戻り（`/api/v1/auth/oidc/callback`・`/api/v1/auth/saml/acs`）にだけ送る。`[server].base_path` の下で動くときも
    let base_path = state
        .config
        .server
        .normalized_base_path()
        .unwrap_or_default();
    HeaderValue::from_str(&format!(
        "{SSO_BINDING_COOKIE}={value}; Max-Age={max_age}; Path={base_path}/api/v1/auth; HttpOnly; SameSite={same_site}{}",
        if secure { "; Secure" } else { "" }
    ))
    .unwrap_or_else(|_| HeaderValue::from_static("aegis_sso_binding=; Max-Age=0"))
}

/// `GET /api/v1/auth/providers` — ログイン画面に表示するログイン方法
pub async fn list_auth_providers(State(state): State<Arc<AppState>>) -> Json<serde_json::Value> {
    Json(json!({
        "local": true,
        // Admin Studio のログイン画面に「アカウントを作成」を出す（`[auth.registration]`）
        "registration": state.registration.is_some() && state.system().registration_enabled,
        // ログイン画面に「パスワードを忘れた」を出す（`[auth.password_reset]`）
        "password_reset": state.password_reset.is_some(),
        "invitation": state.invitation.is_some(),
        "oidc": state.oidc.as_ref().map(|oidc| json!({
            "display_name": oidc.display_name,
            "login_url": "/api/v1/auth/oidc/login",
        })),
        "saml": state.saml.as_ref().map(|saml| json!({
            "display_name": saml.sso.display_name,
            "login_url": "/api/v1/auth/saml/login",
        })),
    }))
}

pub(super) fn sso_disabled(name: &str) -> Response {
    (
        StatusCode::NOT_FOUND,
        Json(json!({ "error": format!("{} login is not enabled", name) })),
    )
        .into_response()
}

/// Minimal percent-encoding for a URL fragment value (RFC 3986 unreserved characters kept)
fn encode_fragment_value(value: &str) -> String {
    value
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{:02X}", b),
        })
        .collect()
}

/// Sends the browser back to Admin Studio with `#{key}={value}` (`session` or `login_error`).
/// A fragment never reaches servers or `Referer` headers, unlike a query string.
pub(super) fn back_to_admin(sso: &SsoLogin, key: &str, value: &str) -> Response {
    let base = sso
        .post_login_redirect
        .split('#')
        .next()
        .unwrap_or_default();
    let location = format!("{}#{}={}", base, key, encode_fragment_value(value));
    (
        StatusCode::SEE_OTHER,
        [
            (header::LOCATION, location),
            (header::CACHE_CONTROL, "no-store".to_string()),
            (header::REFERRER_POLICY, "no-referrer".to_string()),
        ],
    )
        .into_response()
}

/// Redirects to the IdP (`AuthProvider::initiate_login`); failures go back to the login screen
/// IdP へ送る。始めたログイン（OIDC は `state`、SAML は付け足した `RelayState`）とこのブラウザを
/// 結びつけて覚え、戻り（[`finish_sso_login`]）で同じブラウザか確かめる
pub(super) async fn redirect_to_idp(
    state: &AppState,
    headers: &HeaderMap,
    sso: &SsoLogin,
) -> Response {
    let redirect = match sso.provider.initiate_login("").await {
        Ok(Some(redirect)) => redirect,
        Ok(None) => return back_to_admin(sso, "login_error", SERVER_ERROR),
        Err(e) => {
            tracing::error!(
                "Failed to start the {} login: {}",
                sso.provider.provider_id(),
                e
            );
            return back_to_admin(sso, "login_error", SERVER_ERROR);
        }
    };
    let Ok(mut url) = url::Url::parse(&redirect.url) else {
        return back_to_admin(sso, "login_error", SERVER_ERROR);
    };
    // OIDC は IdP がそのまま返す `state` を使う。SAML（`state` が無い）は `RelayState` を足す（IdP が POST で返す）
    let oidc_state = url
        .query_pairs()
        .find(|(k, _)| k == "state")
        .map(|(_, v)| v.into_owned());
    let cross_site_post = oidc_state.is_none();
    let flow = match oidc_state {
        Some(flow) => flow,
        None => {
            let relay = random_value();
            url.query_pairs_mut().append_pair("RelayState", &relay);
            relay
        }
    };
    let secure = crate::handlers::feed::public_base_url(state, headers).starts_with("https://");
    // SAML の戻りに Cookie を付けるには `SameSite=None; Secure` が要る。HTTPS でない（開発用の）サイトでは
    // ブラウザが受け取らないので、SAML だけは紐付けを省く（docs/authentication.md）
    let bind = !cross_site_post || secure;
    let binding = random_value();
    let entry = json!({ "binding": bind.then(|| crate::oauth::sha256_hex(&binding)) });
    if let Err(e) = state
        .cache
        .set(
            &format!("{SSO_BINDING_PREFIX}{flow}"),
            &entry.to_string(),
            Some(SSO_BINDING_TTL_SECS),
        )
        .await
    {
        tracing::error!("Failed to remember the SSO login: {}", e);
        return back_to_admin(sso, "login_error", SERVER_ERROR);
    }
    let mut response = (
        StatusCode::SEE_OTHER,
        [
            (header::LOCATION, url.to_string()),
            (header::CACHE_CONTROL, "no-store".to_string()),
        ],
    )
        .into_response();
    if bind {
        response.headers_mut().append(
            header::SET_COOKIE,
            binding_cookie(
                state,
                &binding,
                SSO_BINDING_TTL_SECS,
                cross_site_post,
                secure,
            ),
        );
    }
    response
}

/// 戻りが、このブラウザで始めたログインのものか。使った記録は消す（1 回だけ）
async fn started_in_this_browser(
    state: &AppState,
    headers: &HeaderMap,
    credentials: &AuthCredentials,
) -> bool {
    let Some(flow) = credentials
        .parameters
        .get("state")
        .or_else(|| credentials.parameters.get("RelayState"))
        .filter(|f| !f.is_empty())
    else {
        return false;
    };
    let Ok(Some(raw)) = state
        .cache
        .take(&format!("{SSO_BINDING_PREFIX}{flow}"))
        .await
    else {
        return false;
    };
    let Ok(entry) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return false;
    };
    match entry["binding"].as_str() {
        // 紐付けを省いた（HTTPS でない SAML）
        None => true,
        Some(expected) => crate::oauth::cookie_value(headers, SSO_BINDING_COOKIE)
            .map(crate::oauth::sha256_hex)
            .is_some_and(|hash| hash == expected),
    }
}

/// Verifies what the IdP sent back, issues a session and returns to Admin Studio with
/// `#session=<トークン>`（失敗時は `#login_error=<理由>`）
pub(super) async fn finish_sso_login(
    state: &AppState,
    audit: &AuditContext,
    sso: &SsoLogin,
    headers: &HeaderMap,
    credentials: AuthCredentials,
) -> Response {
    let login_started = jiff::Timestamp::now();
    let provider = sso.provider.provider_id().to_string();
    let secure = crate::handlers::feed::public_base_url(state, headers).starts_with("https://");
    let mut response = finish_bound_login(
        state,
        audit,
        sso,
        headers,
        credentials,
        login_started,
        &provider,
    )
    .await;
    // 紐付けの Cookie は 1 回で使い終わり
    response.headers_mut().append(
        header::SET_COOKIE,
        binding_cookie(state, "", 0, provider == aegis_auth::SAML_PROVIDER, secure),
    );
    response
}

async fn finish_bound_login(
    state: &AppState,
    audit: &AuditContext,
    sso: &SsoLogin,
    headers: &HeaderMap,
    credentials: AuthCredentials,
    login_started: jiff::Timestamp,
    provider: &str,
) -> Response {
    let provider = provider.to_string();
    if !started_in_this_browser(state, headers, &credentials).await {
        state
            .audit
            .record(
                audit
                    .event(AuditAction::SessionCreate, AuditOutcome::Denied)
                    .with_resource("session", None)
                    .with_details(json!({
                        "provider": provider,
                        "error": aegis_auth::sso::REASON_INVALID_STATE,
                        "detail": "the login was not started in this browser",
                    })),
            )
            .await;
        return back_to_admin(sso, "login_error", aegis_auth::sso::REASON_INVALID_STATE);
    }
    let identity = match sso.provider.authenticate(&credentials).await {
        Ok(identity) => identity,
        Err(e) => {
            let reason = match &e {
                AegisError::Authentication(reason) => reason.clone(),
                other => {
                    tracing::error!("{} login failed: {}", provider, other);
                    SERVER_ERROR.to_string()
                }
            };
            state
                .audit
                .record(
                    audit
                        .event(AuditAction::SessionCreate, AuditOutcome::Failure)
                        .with_resource("session", None)
                        .with_details(json!({
                            "provider": provider,
                            "error": reason,
                            "detail": e.to_string(),
                        })),
                )
                .await;
            return back_to_admin(sso, "login_error", &reason);
        }
    };
    match complete_login(state, audit, &provider, identity, None, login_started).await {
        Ok(session) => back_to_admin(sso, "session", &session.id),
        Err(LoginRefusal::Rejected(message)) => back_to_admin(sso, "login_error", &message),
        Err(LoginRefusal::Failed(_)) => back_to_admin(sso, "login_error", SERVER_ERROR),
    }
}
