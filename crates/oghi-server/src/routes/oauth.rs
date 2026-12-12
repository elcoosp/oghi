//! `/auth/github` + `/auth/github/callback` — OAuth flow (SPEC §6.5).
//! Stateless CSRF: the `state` nonce is HMAC-signed with the session secret.

use axum::extract::{Query, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde_json::json;

use crate::auth::{oauth_state_nonce, oauth_state_resolve_next, oauth_state_with_next};
use crate::error::{ApiError, ApiResult};
use crate::session::SESSION_COOKIE;
use crate::state::AppState;
use crate::store::UserStore;

/// `GET /auth/github` — kicks off the flow (302 to GitHub).
///
/// An optional `?next=/local/path` rides INSIDE the signed state (ADR-40) so
/// the SPA can deep-link straight back into the dashboard after GitHub.
pub async fn start(
    State(state): State<AppState>,
    Query(params): Query<std::collections::BTreeMap<String, String>>,
) -> ApiResult<Response> {
    let Some(client_id) = state.config.github_client_id.clone() else {
        return Err(ApiError::not_configured(
            "GitHub OAuth",
            "set OGHI_GITHUB_CLIENT_ID and OGHI_GITHUB_CLIENT_SECRET on the deployment",
        ));
    };
    let redirect_uri = format!("{}/auth/github/callback", state.config.public_url);
    // Open-redirect guard at the door too: only local paths enter the state.
    let next = params
        .get("next")
        .filter(|n| n.starts_with('/') && !n.starts_with("//") && n.len() <= 256);
    let oauth_state = match next {
        Some(target) => oauth_state_with_next(&state.config.session_secret, target),
        None => oauth_state_nonce(&state.config.session_secret),
    };
    let url = state
        .oauth
        .authorize_url(&client_id, &redirect_uri, &oauth_state);
    Ok((
        StatusCode::FOUND,
        [(
            header::LOCATION,
            HeaderValue::from_str(&url).unwrap_or_else(|_| HeaderValue::from_static("/")),
        )],
    )
        .into_response())
}

/// `GET /auth/github/callback?code&state` — exchange, JIT-provision, session.
pub async fn callback(
    State(state): State<AppState>,
    Query(params): Query<std::collections::BTreeMap<String, String>>,
) -> ApiResult<Response> {
    let Some(client_id) = state.config.github_client_id.clone() else {
        return Err(ApiError::not_configured(
            "GitHub OAuth",
            "set OGHI_GITHUB_CLIENT_ID and OGHI_GITHUB_CLIENT_SECRET on the deployment",
        ));
    };
    let Some(client_secret) = state.config.github_client_secret.clone() else {
        return Err(ApiError::not_configured(
            "GitHub OAuth",
            "the client secret is missing",
        ));
    };
    let returned_state = params.get("state").ok_or_else(|| {
        ApiError::invalid_request("missing state", "start the flow at /auth/github")
    })?;
    // Resolves the signed `next` (or the default) and validates the state in
    // one step — invalid/stale/forged states are rejected wholesale.
    let redirect_target = oauth_state_resolve_next(&state.config.session_secret, returned_state)
        .ok_or_else(|| {
            ApiError::forbidden(
                "OAuth state mismatch",
                "restart the login flow; a stale or forged state is rejected",
            )
        })?;
    // Hash-space translation keeps SPA deep links intact (ADR-40): with the
    // platform SPA deployed, URL-space targets become `/#…` hash routes.
    let redirect_target =
        crate::auth::spa_redirect_target(state.config.web_dist.is_some(), &redirect_target);
    let code = params.get("code").ok_or_else(|| {
        ApiError::invalid_request("missing code", "this endpoint follows a GitHub redirect")
    })?;
    let redirect_uri = format!("{}/auth/github/callback", state.config.public_url);
    let profile = state
        .oauth
        .exchange(&client_id, &client_secret, &redirect_uri, code)
        .await?;

    let user = state
        .stores
        .find_or_create_by_github(
            profile.github_id,
            &profile.login,
            profile.email.clone(),
            profile.avatar_url.clone(),
        )
        .await
        .map_err(|err| ApiError::internal(err.to_string()))?;

    let cookie = state.sessions.issue(&user.id, oghi_billing::now_unix());
    Ok((
        StatusCode::FOUND,
        [
            (
                header::LOCATION,
                HeaderValue::from_str(&redirect_target)
                    .unwrap_or_else(|_| HeaderValue::from_static("/dashboard")),
            ),
            (
                header::SET_COOKIE,
                HeaderValue::from_str(&format!(
                    "{SESSION_COOKIE}={cookie}; Path=/; HttpOnly; SameSite=Lax; Max-Age={}",
                    crate::session::SESSION_TTL_SECS
                ))
                .unwrap_or_else(|_| HeaderValue::from_static(SESSION_COOKIE)),
            ),
        ],
    )
        .into_response())
}

/// `GET /logout` — clears the session cookie.
pub async fn logout() -> Response {
    (
        StatusCode::FOUND,
        [
            (header::LOCATION, HeaderValue::from_static("/")),
            (
                header::SET_COOKIE,
                HeaderValue::from_str(&format!(
                    "{SESSION_COOKIE}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0"
                ))
                .unwrap_or_else(|_| HeaderValue::from_static(SESSION_COOKIE)),
            ),
        ],
    )
        .into_response()
}

/// Re-export anchor: the provider trait is matched by tests through this
/// module's re-export.
pub use crate::auth::StaticOAuth;

/// JSON shape shared with the web login page.
#[must_use]
pub fn login_hint_json() -> serde_json::Value {
    json!({
        "login_url": "/auth/github",
        "hint": "sign in with GitHub; a session cookie scopes the dashboard",
    })
}
