//! `GET /v1/public-config` — the browser-safe slice of deployment config
//! (SPEC §6.5): what the SPA needs before any session exists (hosted
//! checkout availability, Umami analytics script + website id). Never
//! carries secrets; unauthenticated and cache-friendly by contract.

use axum::Json;
use axum::extract::State;
use axum::http::header;
use axum::response::{IntoResponse, Response};
use serde::Serialize;

use crate::state::AppState;

/// Analytics half of the public config: everything the SPA needs to load
/// Umami itself (script tag + website id).
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PublicAnalytics {
    /// Full Umami script URL (`{base}/script.js`).
    pub script_url: String,
    /// Umami website id for this deployment.
    pub website_id: String,
}

/// The `200 OK` body (`snake_case` via serde field names).
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PublicConfig {
    /// Hosted checkout is configured — pricing CTAs can deep-link.
    pub checkout_enabled: bool,
    /// Umami analytics when configured, `null` otherwise.
    pub analytics: Option<PublicAnalytics>,
}

/// `GET /v1/public-config` — unauthenticated, `Cache-Control: public,
/// max-age=300` (safe: the body only mirrors deployment config flags).
pub async fn public_config(State(state): State<AppState>) -> Response {
    let config = PublicConfig {
        checkout_enabled: state.config.checkout.is_some(),
        analytics: state
            .config
            .analytics
            .as_ref()
            .map(|analytics| PublicAnalytics {
                script_url: analytics.script_url.clone(),
                website_id: analytics.website_id.clone(),
            }),
    };
    (
        [(header::CACHE_CONTROL, "public, max-age=300")],
        Json(config),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use crate::analytics::AnalyticsConfig;
    use crate::test_support::test_state;
    use axum::body::Body;
    use axum::http::StatusCode;
    use tower::ServiceExt;

    async fn get_config(
        state: crate::AppState,
    ) -> (StatusCode, axum::http::HeaderValue, serde_json::Value) {
        let response = crate::app(state)
            .oneshot(
                axum::http::Request::builder()
                    .uri("/v1/public-config")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = response.status();
        let cache_control = response
            .headers()
            .get("cache-control")
            .cloned()
            .unwrap_or_else(|| axum::http::HeaderValue::from_static(""));
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let json = serde_json::from_slice(&bytes).unwrap_or(serde_json::json!(null));
        (status, cache_control, json)
    }

    /// TDD: checkout enabled, analytics null when not configured — and the
    /// route is cacheable for 5 minutes.
    #[tokio::test]
    async fn public_config_shape_without_analytics() {
        let (status, cache_control, json) = get_config(test_state()).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(cache_control, "public, max-age=300");
        assert_eq!(json["checkout_enabled"], true, "test_state has checkout");
        assert!(json["analytics"].is_null(), "analytics stays null");
    }

    /// TDD: with analytics configured the SPA gets script URL + website id.
    #[tokio::test]
    async fn public_config_carries_analytics_when_configured() {
        let mut state = test_state();
        state.config.analytics = Some(AnalyticsConfig {
            script_url: "https://umami.oghi.dev/script.js".to_owned(),
            website_id: "abc-123".to_owned(),
            server_push: true,
        });
        let (status, _, json) = get_config(state).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            json["analytics"]["script_url"],
            "https://umami.oghi.dev/script.js"
        );
        assert_eq!(json["analytics"]["website_id"], "abc-123");
        // No secrets ever leak through this endpoint.
        let rendered = serde_json::to_string(&json).unwrap();
        assert!(
            !rendered.contains("server_push"),
            "server-side flag stays server-side"
        );
    }
}
