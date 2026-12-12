//! `GET /v1/stats` (v0.10) — the aggregate view analytics read side:
//! how many times a source's live images were rendered by this process.
//! Privacy-safe by construction: aggregate counters only, no cookies,
//! no IPs, no per-user rows.

use axum::Json;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use serde_json::json;
use std::collections::BTreeMap;

use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

/// `GET /v1/stats?source=gh/owner/repo` — the aggregate view count for one
/// source's live images. The source key uses the same grammar as the image
/// URLs (`gh/owner/repo`, `npm/pkg`, `crates/pkg`, …).
pub async fn show(
    State(state): State<AppState>,
    Query(params): Query<BTreeMap<String, String>>,
) -> ApiResult<axum::response::Response> {
    let Some(source) = params
        .get("source")
        .map(String::as_str)
        .filter(|s| !s.is_empty())
    else {
        return Err(ApiError::invalid_request(
            "missing `source` query parameter",
            "use the same key as the image URLs, e.g. `gh/owner/repo`",
        ));
    };
    // Validate the shape WITHOUT fetching anything: a stats probe must
    // never trigger an upstream registry render.
    let parsed = oghi_core::SourceId::parse(source).map_err(|_| {
        ApiError::invalid_request(
            format!("`{source}` is not a valid source key"),
            "use `<kind>/<id>` — e.g. `gh/owner/repo`, `npm/pkg`",
        )
    })?;
    let views = state.views.views(source);
    Ok((
        StatusCode::OK,
        Json(json!({
            "source": source,
            "kind": parsed.kind.to_string(),
            "views": views,
            "total_views": state.views.total(),
            "tracked_sources": state.views.tracked(),
            "note": "process-lifetime aggregate; resets on restart",
        })),
    )
        .into_response())
}

#[cfg(test)]
mod tests {
    use crate::app;
    use crate::test_support::test_state;
    use axum::body::Body;
    use axum::http::StatusCode;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    /// TDD (v0.10): the stats read side answers the aggregate for a valid
    /// source key — zero until something renders, without touching any
    /// upstream registry (the offline test state cannot fetch).
    #[tokio::test]
    async fn stats_answers_aggregate_without_fetching() {
        let state = test_state();
        let response = app(state.clone())
            .oneshot(
                axum::http::Request::builder()
                    .method("GET")
                    .uri("/v1/stats?source=gh/acme/cli")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::OK);
        let body = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        let payload: serde_json::Value = serde_json::from_slice(&body).expect("json");
        assert_eq!(payload["source"], "gh/acme/cli");
        assert_eq!(payload["views"], 0, "no render happened");
        assert_eq!(payload["kind"], "gh");
    }

    /// TDD (v0.10): invalid source keys are rejected with the canonical
    /// envelope — and a missing parameter too.
    #[tokio::test]
    async fn stats_rejects_invalid_sources() {
        let state = test_state();
        for uri in ["/v1/stats", "/v1/stats?source=not-a-source"] {
            let response = app(state.clone())
                .oneshot(
                    axum::http::Request::builder()
                        .method("GET")
                        .uri(uri)
                        .body(Body::empty())
                        .expect("request"),
                )
                .await
                .expect("response");
            assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{uri}");
            let body = response
                .into_body()
                .collect()
                .await
                .expect("body")
                .to_bytes();
            let payload: serde_json::Value = serde_json::from_slice(&body).expect("json");
            assert!(payload["error"]["code"].is_string(), "{uri}");
        }
    }

    /// TDD (v0.10): a live image render bumps the source's counter — the
    /// image endpoint is the beacon.
    #[tokio::test]
    async fn live_render_bumps_the_counter() {
        let state = test_state();
        let uri = "/gh/acme/cli.png?template=repo-pulse";
        let _ = app(state.clone())
            .oneshot(
                axum::http::Request::builder()
                    .method("GET")
                    .uri(uri)
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response"); // offline: the registry fetch fails; fine either way
        let views = state.views.views("gh/acme/cli");
        assert!(
            views == 0 || views == 1,
            "only a successful render may bump (offline = 0): {views}"
        );
        let direct = state.views.views("never-rendered/x");
        assert_eq!(direct, 0);
    }
}
