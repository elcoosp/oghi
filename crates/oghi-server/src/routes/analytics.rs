//! `GET /v1/bootstrap` + the same-origin `/analytics/{rest}` proxy — the
//! server-side half of the analytics stack (Umami, self-hosted).
//!
//! The SPA reads its runtime analytics configuration from `/v1/bootstrap`
//! (no build-time coupling), loads the tracker through the same-origin
//! proxy and never talks to a third-party endpoint. When analytics is not
//! configured the bootstrap reports `null` and the proxy answers 404 —
//! the SPA treats both as "analytics off".

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use serde_json::json;

use crate::state::AppState;

/// `GET /v1/bootstrap` — public runtime configuration for the platform SPA.
///
/// Deliberately boring: analytics setup and the binary version, nothing
/// account-scoped (the endpoint is anonymous).
pub async fn bootstrap(State(state): State<AppState>) -> Json<serde_json::Value> {
    let analytics = state
        .config
        .analytics
        .as_ref()
        .map(crate::analytics::AnalyticsClient::bootstrap);
    Json(json!({
        "analytics": analytics,
        "version": env!("CARGO_PKG_VERSION"),
    }))
}

/// `/analytics/{rest}` — same-origin proxy to the self-hosted instance.
///
/// Only the whitelisted tracker paths forward (`script.js`, `api/send`,
/// `api/collect`); the upstream is operator-configured, so the proxy is
/// not request-controlled. Unconfigured deployments answer 404.
pub async fn proxy(
    State(state): State<AppState>,
    Path(rest): Path<String>,
    method: Method,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let Some(client) = state.config.analytics.as_ref() else {
        return (StatusCode::NOT_FOUND, "analytics is not configured").into_response();
    };
    client.proxy(&method, &rest, &headers, body).await
}
