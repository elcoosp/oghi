//! Webhooks (SPEC §6.5): GitHub push/release → cache purge; Lemon Squeezy
//! → tier changes. Both verify HMAC signatures; both answer fast and never
//! leak secrets in errors.

use axum::Json;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use oghi_billing::{
    BillingEventPayload, CheckoutConfig, classify_event, tier_after_event, verify_webhook_signature,
};
use serde_json::{Value, json};

use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use crate::store::{SubscriptionStore, UserStore};

/// Reads the raw body with the webhook size guard (hooks are tiny).
async fn read_webhook_body(request: Request) -> ApiResult<Vec<u8>> {
    const MAX_WEBHOOK_BODY: usize = 262_144; // 256 KiB.
    axum::body::to_bytes(request.into_body(), MAX_WEBHOOK_BODY)
        .await
        .map(|bytes| bytes.to_vec())
        .map_err(|_| ApiError::payload_too_large(MAX_WEBHOOK_BODY))
}

/// `POST /v1/webhooks/github` — signature-verified cache purge + re-render
/// trigger. Events: `push` (any branch) and `release.published` (the
/// `ping` handshake is accepted without action).
///
/// Design note (M6): the Release Kit auto-bundle is the **oghi-sync
/// Action's** job (commit-based, user-controlled, SPEC action/README);
/// the webhook stays a cache purge so the next CDN fetch re-renders
/// fresh data. That keeps the hot path side-effect-free.
pub async fn github(
    State(state): State<AppState>,
    headers: HeaderMap,
    request: Request,
) -> ApiResult<Response> {
    let Some(secret) = state.config.github_webhook_secret() else {
        return Err(ApiError::not_configured(
            "GitHub webhooks",
            "set OGHI_GITHUB_WEBHOOK_SECRET to the webhook's shared secret",
        ));
    };
    let body = read_webhook_body(request).await?;
    let signature = headers
        .get("x-hub-signature-256")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("sha256="))
        .ok_or_else(|| {
            ApiError::unauthorized(
                "missing X-Hub-Signature-256; configure the webhook with the shared secret",
            )
        })?;
    if !verify_webhook_signature(&secret, &body, signature) {
        return Err(ApiError::forbidden(
            "webhook signature mismatch",
            "re-check the shared secret on both sides",
        ));
    }
    let event = headers
        .get("x-github-event")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    let payload: Value = serde_json::from_slice(&body).unwrap_or_else(|_| json!({}));
    let full_name = payload["repository"]["full_name"]
        .as_str()
        .unwrap_or_default()
        .to_owned();

    let action_taken = match (event.as_str(), full_name.as_str()) {
        ("push" | "release", repo) if !repo.is_empty() => {
            let id = oghi_core::SourceId::new(oghi_core::SourceKind::Github, repo);
            state.registry.invalidate(&id).await;
            true
        }
        _ => false,
    };

    Ok((
        StatusCode::ACCEPTED,
        Json(json!({
            "status": "accepted",
            "event": event,
            "repository": full_name,
            "cache_purged": action_taken,
        })),
    )
        .into_response())
}

/// Flattens a Lemon Squeezy envelope into the billing event shape:
/// `meta.event_name` + `meta.custom_data` + `data.attributes.*`.
#[must_use]
pub fn flatten_lemonsqueezy_envelope(body: &Value) -> Option<BillingEventPayload> {
    let meta = body.get("meta")?;
    let data = body.get("data");
    let attributes = data.and_then(|d| d.get("attributes"));
    Some(BillingEventPayload {
        meta_event_name: meta.get("event_name")?.as_str()?.to_owned(),
        custom: meta
            .get("custom_data")
            .cloned()
            .and_then(|custom| serde_json::from_value(custom).ok()),
        variant_id: attributes
            .and_then(|a| a.get("variant_id"))
            .and_then(Value::as_u64),
        subscription_id: data
            .and_then(|d| d.get("id"))
            .and_then(Value::as_str)
            .and_then(|id| id.split('_').next_back()?.parse().ok()),
        customer_id: attributes
            .and_then(|a| a.get("customer_id"))
            .and_then(Value::as_u64),
        status: attributes
            .and_then(|a| a.get("status"))
            .and_then(Value::as_str)
            .map(str::to_owned),
    })
}

/// `POST /v1/webhooks/lemonsqueezy` — signature-verified billing events
/// (SPEC §6.8: order, upgrade, churn → tier flip).
pub async fn lemonsqueezy(
    State(state): State<AppState>,
    headers: HeaderMap,
    request: Request,
) -> ApiResult<Response> {
    let Some(secret) = state.config.ls_signing_secret.clone() else {
        return Err(ApiError::not_configured(
            "Lemon Squeezy webhooks",
            "set OGHI_LS_SIGNING_SECRET to the webhook signing secret",
        ));
    };
    let body = read_webhook_body(request).await?;
    let signature = headers
        .get("x-signature")
        .and_then(|value| value.to_str().ok())
        .ok_or_else(|| ApiError::unauthorized("missing X-Signature header"))?;
    if !verify_webhook_signature(&secret, &body, signature) {
        return Err(ApiError::forbidden(
            "webhook signature mismatch",
            "re-check the signing secret on both sides",
        ));
    }
    let envelope: Value = serde_json::from_slice(&body).map_err(|err| {
        ApiError::invalid_request(
            format!("webhook JSON: {err}"),
            "this endpoint only receives Lemon Squeezy deliveries",
        )
    })?;
    let Some(payload) = flatten_lemonsqueezy_envelope(&envelope) else {
        // Unrecognized shape: acknowledge so retries stop, log for triage.
        return Ok((
            StatusCode::OK,
            Json(json!({ "status": "ignored", "reason": "unrecognized envelope" })),
        )
            .into_response());
    };
    let Some(event) = classify_event(&payload) else {
        return Ok((
            StatusCode::OK,
            Json(json!({ "status": "ignored", "event": payload.meta_event_name })),
        )
            .into_response());
    };

    // Checkout custom data carries the oghi user id (embedded in checkout URLs).
    let Some(custom) = &payload.custom else {
        return Err(ApiError::invalid_request(
            "webhook carries no custom_data.user_id",
            "checkouts must embed the user id via the checkout URL builder",
        ));
    };
    let Some(checkout) = state.config.checkout.clone() else {
        return Err(ApiError::not_configured(
            "Lemon Squeezy checkout variants",
            "set OGHI_LS_STORE_HOST plus the three variant ids",
        ));
    };
    let Some(tier) = tier_after_event(&checkout, &payload, event) else {
        // OrderCreated / unknown variant: nothing to change.
        return Ok((
            StatusCode::OK,
            Json(json!({ "status": "acknowledged", "event": payload.meta_event_name, "tier_changed": false })),
        )
            .into_response());
    };

    state
        .stores
        .set_tier(&custom.user_id, tier)
        .await
        .map_err(|err| ApiError::internal(err.to_string()))?;
    if let (Some(subscription_id), Some(variant_id)) = (payload.subscription_id, payload.variant_id)
    {
        let _ = state
            .stores
            .upsert(
                &custom.user_id,
                subscription_id,
                variant_id,
                payload.status.as_deref().unwrap_or("unknown"),
            )
            .await;
    }
    if let Some(customer_id) = payload.customer_id {
        let _ = state
            .stores
            .set_lemon_customer(&custom.user_id, customer_id)
            .await;
    }

    Ok((
        StatusCode::OK,
        Json(json!({
            "status": "applied",
            "event": payload.meta_event_name,
            "tier": tier,
        })),
    )
        .into_response())
}

/// Test-facing anchor: `CheckoutConfig` flows through this module's handler.
#[allow(dead_code)]
fn checkout_anchor(config: &CheckoutConfig) -> Option<String> {
    config.checkout_url(oghi_billing::Tier::Maker)
}
