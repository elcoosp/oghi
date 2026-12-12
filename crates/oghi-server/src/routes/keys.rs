//! `/v1/keys` — API key lifecycle (SPEC §6.5: max 3 per user, session auth).
//! Plaintext keys are returned **once** at creation; only hashes are stored.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use oghi_billing::Tier;
use serde::Deserialize;
use serde_json::json;

use crate::auth::{AuthCaller, SessionUser, generate_api_key};
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use crate::store::ApiKeyRecord;
use crate::store::ApiKeyStore;

/// Request body of `POST /v1/keys`.
#[derive(Debug, Deserialize)]
pub struct CreateKeyBody {
    /// Display name for the dashboard table.
    pub name: String,
}

/// `GET /v1/keys` — the caller's keys (masked; prefixes only).
pub async fn list(State(state): State<AppState>, auth: AuthCaller) -> ApiResult<Response> {
    let keys = state
        .stores
        .list(&auth.user.id)
        .await
        .map_err(|err| ApiError::internal(err.to_string()))?;
    let masked: Vec<serde_json::Value> = keys
        .iter()
        .map(|key| {
            json!({
                "id": key.id,
                "name": key.name,
                "prefix": key.prefix,
                "last_used_at": key.last_used_at,
                "revoked": key.revoked_at.is_some(),
            })
        })
        .collect();
    Ok((
        StatusCode::OK,
        Json(json!({ "keys": masked, "max": auth.user.tier.max_api_keys() })),
    )
        .into_response())
}

/// `POST /v1/keys` — creates a key if the tier allows it.
pub async fn create(
    State(state): State<AppState>,
    auth: SessionUser,
    Json(body): Json<CreateKeyBody>,
) -> ApiResult<Response> {
    let tier: Tier = auth.user.tier;
    if tier.max_api_keys() == 0 {
        return Err(ApiError::forbidden(
            "the Free tier has no API keys — live URLs and the playground are public",
            format!(
                "upgrade at {} to drive the API from CI",
                state.config.pricing_url
            ),
        ));
    }
    let existing = state
        .stores
        .list(&auth.user.id)
        .await
        .map_err(|err| ApiError::internal(err.to_string()))?;
    let live = existing
        .iter()
        .filter(|key| key.revoked_at.is_none())
        .count();
    if live >= usize::from(tier.max_api_keys()) {
        return Err(ApiError::forbidden(
            format!(
                "tier limit reached: {live} active keys (max {})",
                tier.max_api_keys()
            ),
            "revoke a key first (DELETE /v1/keys/:id) or upgrade",
        ));
    }
    let name = body.name.trim();
    if name.is_empty() {
        return Err(ApiError::invalid_request(
            "key name must not be empty",
            "name keys after their use (`ci`, `docs-build`, …)",
        ));
    }
    let (plaintext, hash, prefix) = generate_api_key();
    let record = ApiKeyRecord {
        id: format!("key_{}", oghi_billing::now_unix()),
        user_id: auth.user.id.clone(),
        name: name.to_owned(),
        key_hash: hash,
        prefix,
        last_used_at: None,
        revoked_at: None,
    };
    state
        .stores
        .insert(record.clone())
        .await
        .map_err(|err| ApiError::internal(err.to_string()))?;
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "id": record.id,
            "name": record.name,
            "prefix": record.prefix,
            // Shown exactly once — only the hash is stored server-side.
            "key": plaintext,
            "hint": "store it now; this value cannot be retrieved again",
        })),
    )
        .into_response())
}

/// `DELETE /v1/keys/:id` — revokes one of the caller's keys.
pub async fn revoke(
    State(state): State<AppState>,
    auth: SessionUser,
    Path(key_id): Path<String>,
) -> ApiResult<Response> {
    let revoked = state
        .stores
        .revoke(&key_id, &auth.user.id, oghi_billing::now_unix())
        .await
        .map_err(|err| ApiError::internal(err.to_string()))?;
    if !revoked {
        return Err(ApiError::not_found(format!(
            "key `{key_id}` does not belong to you or does not exist"
        )));
    }
    Ok((
        StatusCode::OK,
        Json(json!({ "revoked": true, "id": key_id })),
    )
        .into_response())
}
