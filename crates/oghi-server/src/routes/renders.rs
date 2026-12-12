//! `GET /v1/renders` — the caller's render history (ADR-40, the SPA's
//! Renders page). Same rows the server-rendered dashboard shows, as JSON:
//! source, template, geometry, duration. 90-day retention lives in the
//! store (SPEC §7); this handler never re-renders anything.

use axum::Json;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use serde_json::json;
use std::collections::BTreeMap;

use crate::auth::SessionUser;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use crate::store::RenderLogStore;

/// `GET /v1/renders?limit=50` — newest first, capped at 100 rows.
pub async fn list(
    State(state): State<AppState>,
    auth: SessionUser,
    Query(params): Query<BTreeMap<String, String>>,
) -> ApiResult<axum::response::Response> {
    let limit = params
        .get("limit")
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(20)
        .min(100);
    let records = RenderLogStore::list_by_user(state.stores.as_ref(), &auth.user.id, limit)
        .await
        .map_err(|err| ApiError::internal(err.to_string()))?;
    let renders: Vec<serde_json::Value> = records
        .iter()
        .map(|record| {
            json!({
                "id": record.id,
                "source": record.source,
                "template_id": record.template_id,
                "theme": record.theme,
                "format": record.format,
                "animated": record.animated,
                "width": record.width,
                "height": record.height,
                "duration_ms": record.duration_ms,
            })
        })
        .collect();
    Ok((
        StatusCode::OK,
        Json(json!({ "renders": renders, "count": renders.len() })),
    )
        .into_response())
}

#[cfg(test)]
mod tests {
    use crate::app;
    use crate::test_support;
    use axum::body::Body;
    use axum::http::StatusCode;
    use http_body_util::BodyExt;
    use oghi_billing::now_unix;
    use tower::ServiceExt;

    /// TDD (ADR-40): the signed-in caller sees their own history as JSON;
    /// empty accounts answer an empty list, not an error.
    #[tokio::test]
    async fn renders_list_is_scoped_and_json() {
        let state = test_support::test_state();
        let (user, key) = test_support::maker_user_with_key(&state).await;
        // Seed one render through the metered API path (logs user scope).
        let body = serde_json::json!({
            "data": { "name": "acme" },
            "spec": { "template_id": "repo-classic" }
        });
        let response = app(state.clone())
            .oneshot(
                axum::http::Request::builder()
                    .method("POST")
                    .uri("/v1/render")
                    .header("authorization", format!("Bearer {key}"))
                    .header("content-type", "application/json")
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);

        let session = state.sessions.issue(&user.id, now_unix());
        let response = app(state)
            .oneshot(
                axum::http::Request::builder()
                    .uri("/v1/renders?limit=10")
                    .header("cookie", format!("oghi_session={session}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(json["count"], 1);
        assert_eq!(json["renders"][0]["template_id"], "repo-classic");
        assert_eq!(json["renders"][0]["source"], "inline");
    }

    /// TDD (ADR-40): anonymous callers are rejected — history is account
    /// data, never public.
    #[tokio::test]
    async fn renders_list_requires_auth() {
        let response = app(test_support::test_state())
            .oneshot(
                axum::http::Request::builder()
                    .uri("/v1/renders")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
}
