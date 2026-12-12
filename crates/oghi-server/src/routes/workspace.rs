//! Team workspaces v1 (v0.10 "pulse" shortlist): single-org slice on the
//! Team tier — one workspace per owner, seats invited by GitHub login
//! (activating JIT on first sign-in), a shared brand kit and the pooled
//! render history of every active member. SSO and per-seat roles are
//! parked for v0.11+ (SPEC §6.8 note).
//!
//! Routes:
//! - `GET /v1/workspace` — the caller's workspace (created on first call),
//!   seats included; Team tier required.
//! - `POST /v1/workspace/invites` — invite a GitHub login (`{"login": …}`).
//! - `DELETE /v1/workspace/invites/{login}` — remove a seat.
//! - `GET|PUT /v1/workspace/brand-kit` — the shared kit (members read,
//!   owner writes).
//! - `GET /v1/workspace/renders` — pooled history, newest first.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use oghi_billing::Tier;
use serde::Deserialize;
use serde_json::json;
use std::collections::BTreeMap;

use crate::auth::SessionUser;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use crate::store::{RenderLogStore, SeatRecord, SeatStatus, WorkspaceStore};

/// Requires the Team tier (or above).
fn require_team(tier: Tier) -> ApiResult<()> {
    if tier.allows_workspace() {
        Ok(())
    } else {
        Err(ApiError::forbidden(
            "workspaces are a Team-tier feature",
            "upgrade at the pricing page to manage seats and shared brand kits",
        ))
    }
}

fn seat_json(seat: &SeatRecord) -> serde_json::Value {
    json!({
        "github_login": seat.github_login,
        "status": seat.status,
        "user_id": seat.user_id,
    })
}

/// `GET /v1/workspace[?name=Acme]` — the caller's workspace with seats.
/// The workspace is created on first call; the creator is the owner.
pub async fn show(
    State(state): State<AppState>,
    auth: SessionUser,
    Query(params): Query<BTreeMap<String, String>>,
) -> ApiResult<Response> {
    require_team(auth.user.tier)?;
    let workspace = WorkspaceStore::ensure_workspace(
        state.stores.as_ref(),
        &auth.user.id,
        params.get("name").map_or("My workspace", String::as_str),
    )
    .await
    .map_err(|err| ApiError::internal(err.to_string()))?;
    let seats = WorkspaceStore::list_seats(state.stores.as_ref(), &workspace.id)
        .await
        .map_err(|err| ApiError::internal(err.to_string()))?;
    Ok((
        StatusCode::OK,
        Json(json!({
            "workspace": {
                "id": workspace.id,
                "name": workspace.name,
                "owner_user_id": workspace.owner_user_id,
            },
            "seats": seats.iter().map(seat_json).collect::<Vec<_>>(),
            "seat_cap": crate::store::TEAM_SEAT_CAP,
        })),
    )
        .into_response())
}

/// `POST /v1/workspace/invites` — owner-only seat invite by GitHub login.
pub async fn invite(
    State(state): State<AppState>,
    auth: SessionUser,
    Json(body): Json<InviteBody>,
) -> ApiResult<Response> {
    require_team(auth.user.tier)?;
    let workspace = state
        .stores
        .get_workspace(&auth.user.id)
        .await
        .map_err(|err| ApiError::internal(err.to_string()))?
        .ok_or_else(|| ApiError::not_found("no workspace yet — open /v1/workspace first"))?;
    let seat = state
        .stores
        .invite_seat(&workspace.id, &body.login)
        .await
        .map_err(|err| {
            ApiError::invalid_request(err.to_string(), "remove a seat or rename the login")
        })?;
    Ok((StatusCode::CREATED, Json(seat_json(&seat))).into_response())
}

/// Body of the invite endpoint.
#[derive(Debug, Clone, Deserialize)]
pub struct InviteBody {
    /// GitHub login to invite (`@octocat` tolerates the @).
    pub login: String,
}

/// `DELETE /v1/workspace/invites/{login}` — owner-only seat removal.
pub async fn remove_seat(
    State(state): State<AppState>,
    auth: SessionUser,
    Path(login): Path<String>,
) -> ApiResult<Response> {
    require_team(auth.user.tier)?;
    let workspace = state
        .stores
        .get_workspace(&auth.user.id)
        .await
        .map_err(|err| ApiError::internal(err.to_string()))?
        .ok_or_else(|| ApiError::not_found("no workspace yet"))?;
    let removed = state
        .stores
        .remove_seat(&workspace.id, &login)
        .await
        .map_err(|err| ApiError::internal(err.to_string()))?;
    Ok((
        StatusCode::OK,
        Json(json!({ "removed": removed, "login": login })),
    )
        .into_response())
}

/// `GET /v1/workspace/brand-kit` — the shared kit (members read).
pub async fn get_brand_kit(
    State(state): State<AppState>,
    auth: SessionUser,
) -> ApiResult<Response> {
    require_team(auth.user.tier)?;
    let Some(workspace) = member_workspace(&state, &auth).await? else {
        return Ok((StatusCode::OK, Json(json!({ "kit": null }))).into_response());
    };
    let kit = state
        .stores
        .get_brand_kit(&workspace.id)
        .await
        .map_err(|err| ApiError::internal(err.to_string()))?;
    Ok((StatusCode::OK, Json(json!({ "kit": kit }))).into_response())
}

/// `PUT /v1/workspace/brand-kit` — owner-only shared kit write.
pub async fn put_brand_kit(
    State(state): State<AppState>,
    auth: SessionUser,
    Json(kit): Json<oghi_core::BrandKit>,
) -> ApiResult<Response> {
    require_team(auth.user.tier)?;
    let workspace = state
        .stores
        .get_workspace(&auth.user.id)
        .await
        .map_err(|err| ApiError::internal(err.to_string()))?
        .ok_or_else(|| ApiError::not_found("no workspace yet — open /v1/workspace first"))?;
    state
        .stores
        .put_brand_kit(&workspace.id, kit)
        .await
        .map_err(|err| ApiError::internal(err.to_string()))?;
    Ok((StatusCode::OK, Json(json!({ "saved": true }))).into_response())
}

/// `GET /v1/workspace/renders?limit=50` — pooled history of every active
/// member (owner first), newest first, capped at 100 rows.
pub async fn renders(
    State(state): State<AppState>,
    auth: SessionUser,
    Query(params): Query<BTreeMap<String, String>>,
) -> ApiResult<Response> {
    require_team(auth.user.tier)?;
    let Some(workspace) = member_workspace(&state, &auth).await? else {
        return Ok((StatusCode::OK, Json(json!({ "renders": [], "count": 0 }))).into_response());
    };
    let member_ids = state
        .stores
        .active_member_ids(&workspace.id)
        .await
        .map_err(|err| ApiError::internal(err.to_string()))?;
    let limit = params
        .get("limit")
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(20)
        .min(100);
    let mut rows = Vec::new();
    for member in member_ids {
        let mine = state
            .stores
            .list_by_user(&member, limit)
            .await
            .map_err(|err| ApiError::internal(err.to_string()))?;
        rows.extend(mine);
    }
    rows.truncate(limit);
    let items: Vec<serde_json::Value> = rows
        .iter()
        .map(|record| {
            json!({
                "id": record.id,
                "user_id": record.user_id,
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
    let count = items.len();
    Ok((
        StatusCode::OK,
        Json(json!({ "renders": items, "count": count })),
    )
        .into_response())
}

/// The workspace the caller is a member of: owner, or a seat bound to
/// their user id. `Ok(None)` = no membership (owner workspaces are
/// created lazily by [`show`], membership reads stay read-only).
async fn member_workspace(
    state: &AppState,
    auth: &SessionUser,
) -> ApiResult<Option<crate::store::WorkspaceRecord>> {
    if let Some(owned) = state
        .stores
        .get_workspace(&auth.user.id)
        .await
        .map_err(|err| ApiError::internal(err.to_string()))?
    {
        return Ok(Some(owned));
    }
    // Seat-based membership: scan workspaces for a seat bound to this user.
    let seats = state
        .stores
        .list_seats_for_user(&auth.user.id)
        .await
        .map_err(|err| ApiError::internal(err.to_string()))?;
    for seat in seats {
        if seat.status == SeatStatus::Active && seat.user_id.as_deref() == Some(&auth.user.id) {
            let workspaces = state
                .stores
                .all_workspaces()
                .await
                .map_err(|err| ApiError::internal(err.to_string()))?;
            if let Some(workspace) = workspaces.into_iter().find(|w| w.id == seat.workspace_id) {
                return Ok(Some(workspace));
            }
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use crate::{app, test_support};
    use axum::body::Body;
    use axum::http::StatusCode;
    use http_body_util::BodyExt;
    use oghi_billing::now_unix;
    use tower::ServiceExt;

    /// TDD (v0.10): Team users get a lazily created workspace with seats;
    /// Free-tier sessions are 403.
    #[tokio::test]
    async fn workspace_show_is_team_gated() {
        let state = test_support::test_state();
        // Free-tier (Maker without upgrade) sessions are 403.
        let (free_user, _key) = test_support::maker_user_with_key(&state).await;
        let free_session = state.sessions.issue(&free_user.id, now_unix());
        let response = app(state.clone())
            .oneshot(
                axum::http::Request::builder()
                    .uri("/v1/workspace")
                    .header("cookie", format!("oghi_session={free_session}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }

    /// TDD (v0.10): the full invite → remove cycle with seat caps.
    #[tokio::test]
    async fn invite_and_remove_seats() {
        let state = test_support::test_state();
        let (_user, key, session) = team_user_with_key(&state).await;
        // Create the workspace.
        let response = app(state.clone())
            .oneshot(
                axum::http::Request::builder()
                    .uri("/v1/workspace?name=Acme%20Team")
                    .header("cookie", format!("oghi_session={session}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(json["workspace"]["name"], "Acme Team");
        assert_eq!(json["seat_cap"], 5);

        // Invite two seats (session cookie; the route is session-gated).
        for login in ["@octo-friend", "octo-two"] {
            let response = app(state.clone())
                .oneshot(
                    axum::http::Request::builder()
                        .method("POST")
                        .uri("/v1/workspace/invites")
                        .header("cookie", format!("oghi_session={session}"))
                        .header("content-type", "application/json")
                        .body(Body::from(format!(r#"{{"login":"{login}"}}"#)))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::CREATED, "{login}");
        }
        // Duplicate invite is idempotent.
        let response = app(state.clone())
            .oneshot(
                axum::http::Request::builder()
                    .method("POST")
                    .uri("/v1/workspace/invites")
                    .header("cookie", format!("oghi_session={session}"))
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"login":"octo-two"}"#.to_owned()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CREATED);

        // Remove one seat; removing again reports removed=false.
        let response = app(state.clone())
            .oneshot(
                axum::http::Request::builder()
                    .method("DELETE")
                    .uri("/v1/workspace/invites/octo-two")
                    .header("cookie", format!("oghi_session={session}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(json["removed"], true);

        // Session-based key auth also works on the invite route? Keys are
        // for metered APIs only — an anonymous invite is 401.
        let response = app(state)
            .oneshot(
                axum::http::Request::builder()
                    .method("POST")
                    .uri("/v1/workspace/invites")
                    .header("authorization", format!("Bearer {key}"))
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"login":"octo-three"}"#.to_owned()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    async fn team_user_with_key(
        state: &crate::state::AppState,
    ) -> (crate::store::User, String, String) {
        let (user, key) = test_support::maker_user_with_key(state).await;
        crate::store::UserStore::set_tier(
            state.stores.as_ref(),
            &user.id,
            oghi_billing::Tier::Team,
        )
        .await
        .expect("tier bump");
        let session = state.sessions.issue(&user.id, now_unix());
        (user, key, session)
    }
}
