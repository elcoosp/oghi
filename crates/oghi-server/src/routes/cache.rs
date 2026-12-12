//! `POST /v1/cache/purge` (v0.10 "pulse" shortlist): scope-scoped cache
//! invalidation for the operations tiers. The server holds no rendered
//! bytes — CDNs do, keyed on the strong image `ETag`. A purge bumps the
//! matching cache generation (`all` → global, `template` → one template
//! id), which changes every `ETag` in scope and forces the next
//! conditional request to revalidate. Pro tier and above; the response
//! reports the new generations so callers can pin them.

use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use oghi_billing::Tier;
use serde::Deserialize;
use serde_json::json;

use crate::auth::authenticate_key;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

/// Request body of `POST /v1/cache/purge`.
#[derive(Debug, Clone, Deserialize)]
pub struct PurgeBody {
    /// `all` — every render; `template` — one template id (`template`
    /// required); `source` — one registry source (`source` required).
    /// Brand-kit flushes use `all` (kit values ride every spec).
    pub scope: String,
    /// Template id when `scope` is `template`.
    #[serde(default)]
    pub template: Option<String>,
    /// Source key (`gh/owner/repo`) when `scope` is `source`.
    #[serde(default)]
    pub source: Option<String>,
}

/// `POST /v1/cache/purge` — Pro tier and above (v0.10: the operations
/// surface; the Free/Maker CDN contract stays untouched).
pub async fn purge(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<PurgeBody>,
) -> ApiResult<Response> {
    let (_record, user) = authenticate_key(&state, &headers).await?;
    if !user.tier.is_pro_or_above() {
        return Err(ApiError::forbidden(
            "cache purge is a Pro-tier operation",
            format!(
                "upgrade at {} to manage CDN invalidations",
                state.config.pricing_url
            ),
        ));
    }
    match body.scope.as_str() {
        "all" => {
            let generation = state.generations.bump_global();
            Ok((
                StatusCode::OK,
                Json(json!({
                    "scope": "all",
                    "generation": generation,
                    "hint": "every image ETag changed; CDNs revalidate on next request",
                })),
            )
                .into_response())
        }
        "template" => {
            let Some(template) = body.template.as_deref().filter(|id| !id.is_empty()) else {
                return Err(ApiError::invalid_request(
                    "scope `template` needs a `template` id",
                    "e.g. {\"scope\":\"template\",\"template\":\"repo-pulse\"}",
                ));
            };
            let generation = state.generations.bump_template(template);
            Ok((
                StatusCode::OK,
                Json(json!({
                    "scope": "template",
                    "template": template,
                    "generation": generation,
                    "hint": "this template's ETags changed; CDNs revalidate on next request",
                })),
            )
                .into_response())
        }
        "source" => {
            let Some(source) = body.source.as_deref().filter(|id| !id.is_empty()) else {
                return Err(ApiError::invalid_request(
                    "scope `source` needs a `source` key",
                    "e.g. {\"scope\":\"source\",\"source\":\"gh/owner/repo\"}",
                ));
            };
            let id = oghi_core::SourceId::parse(source).map_err(|_| {
                ApiError::invalid_request(
                    format!("`{source}` is not a valid source key"),
                    "use `<kind>/<id>` — e.g. `gh/owner/repo`, `npm/pkg`",
                )
            })?;
            // Upstream-data invalidation: every cached registry role for
            // this source is dropped, so the next render refetches fresh
            // data (the ETag changes because the rendered bytes change).
            state.registry.invalidate(&id).await;
            Ok((
                StatusCode::OK,
                Json(json!({
                    "scope": "source",
                    "source": source,
                    "hint": "every cached registry role for this source was dropped; the next render refetches",
                })),
            )
                .into_response())
        }
        other => Err(ApiError::invalid_request(
            format!("unknown purge scope `{other}`"),
            "scopes are `all`, `template` and `source` (brand-kit flushes use `all`)",
        )),
    }
}

/// Compile-time anchor: the Free tier check reads the billing ladder.
#[allow(dead_code)]
fn _tier_ladder_anchor(tier: Tier) -> bool {
    tier.is_pro_or_above()
}

#[cfg(test)]
mod tests {
    use crate::{app, test_support};
    use axum::body::Body;
    use axum::http::StatusCode;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    use crate::store::UserStore;

    async fn pro_user_with_key(state: &crate::state::AppState) -> (crate::store::User, String) {
        let (user, key) = test_support::maker_user_with_key(state).await;
        UserStore::set_tier(state.stores.as_ref(), &user.id, oghi_billing::Tier::Pro)
            .await
            .expect("tier bump");
        // Re-read so the returned row carries the new tier.
        let user = UserStore::get(state.stores.as_ref(), &user.id)
            .await
            .expect("store")
            .expect("user");
        (user, key)
    }

    /// TDD (v0.10): purge bumps the global generation for `scope: all`.
    #[tokio::test]
    async fn purge_all_bumps_global_generation() {
        let state = test_support::test_state();
        let (_user, key) = pro_user_with_key(&state).await;
        let before = state.generations.global();
        let response = app(state.clone())
            .oneshot(
                axum::http::Request::builder()
                    .method("POST")
                    .uri("/v1/cache/purge")
                    .header("authorization", format!("Bearer {key}"))
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"scope":"all"}"#.to_owned()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(json["scope"], "all");
        assert_eq!(json["generation"], before + 1);
        assert_eq!(state.generations.global(), before + 1);
    }

    /// TDD (v0.10): `scope: template` bumps only that template's
    /// generation; a missing template id is a 400.
    #[tokio::test]
    async fn purge_template_is_scoped() {
        let state = test_support::test_state();
        let (_user, key) = pro_user_with_key(&state).await;
        let response = app(state.clone())
            .oneshot(
                axum::http::Request::builder()
                    .method("POST")
                    .uri("/v1/cache/purge")
                    .header("authorization", format!("Bearer {key}"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"scope":"template","template":"repo-pulse"}"#.to_owned(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(state.generations.template("repo-pulse"), 1);
        assert_eq!(state.generations.template("repo-classic"), 0);
        assert_eq!(state.generations.global(), 0, "global untouched");

        let response = app(state)
            .oneshot(
                axum::http::Request::builder()
                    .method("POST")
                    .uri("/v1/cache/purge")
                    .header("authorization", format!("Bearer {key}"))
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"scope":"template"}"#.to_owned()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }

    /// TDD (v0.10): Free-tier keys are 403 — the CDN contract of the lower
    /// tiers stays untouched.
    #[tokio::test]
    async fn purge_requires_pro_tier() {
        let state = test_support::test_state();
        let (_user, key) = test_support::maker_user_with_key(&state).await;
        let response = app(state)
            .oneshot(
                axum::http::Request::builder()
                    .method("POST")
                    .uri("/v1/cache/purge")
                    .header("authorization", format!("Bearer {key}"))
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"scope":"all"}"#.to_owned()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }

    /// TDD (v0.10, absorbed from the batch draft): `scope: source` drops
    /// every cached registry role for one source (offline state — the call
    /// still answers); a missing source key is a 400.
    #[tokio::test]
    async fn purge_source_invalidates_one_registry_source() {
        let state = test_support::test_state();
        let (_user, key) = pro_user_with_key(&state).await;
        let response = app(state.clone())
            .oneshot(
                axum::http::Request::builder()
                    .method("POST")
                    .uri("/v1/cache/purge")
                    .header("authorization", format!("Bearer {key}"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"scope":"source","source":"gh/acme/cli"}"#.to_owned(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(json["scope"], "source");
        assert_eq!(json["source"], "gh/acme/cli");
        assert_eq!(state.generations.global(), 0, "generations untouched");

        // Missing source key → 400 with the canonical envelope.
        let response = app(state)
            .oneshot(
                axum::http::Request::builder()
                    .method("POST")
                    .uri("/v1/cache/purge")
                    .header("authorization", format!("Bearer {key}"))
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"scope":"source"}"#.to_owned()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }
}
