//! `/v1/me`, `/v1/usage`, `/v1/brand-kit` — account surface (SPEC §6.5).
//! The usage response always reminds callers that 304s never count
//! (SPEC §6.8 product contract).

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use oghi_billing::Tier;
use oghi_core::BrandKit;
use serde_json::json;

use crate::auth::SessionUser;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use crate::store::{BrandKitStore, SubscriptionStore};

/// `GET /v1/me` — profile + tier feature summary.
pub async fn me(State(state): State<AppState>, auth: SessionUser) -> ApiResult<Response> {
    let subscription = state
        .stores
        .get_by_user(&auth.user.id)
        .await
        .map_err(|err| ApiError::internal(err.to_string()))?;
    let tier: Tier = auth.user.tier;
    // Hosted checkout links (ADR-40): the SPA billing page opens Lemon
    // Squeezy directly from here — only present on configured deployments.
    let checkout = state.config.checkout.as_ref().map(|config| {
        let url = |t: Tier| config.checkout_url(t);
        json!({
            "maker": url(Tier::Maker),
            "pro": url(Tier::Pro),
        })
    });
    Ok((
        StatusCode::OK,
        Json(json!({
            "id": auth.user.id,
            "login": auth.user.login,
            "email": auth.user.email,
            "avatar_url": auth.user.avatar_url,
            "tier": tier,
            "features": {
                "watermark": tier.watermark(),
                "dynamic_renders_per_month": tier.dynamic_renders(),
                "audit_scans_per_month": tier.audit_scans(),
                "max_api_keys": tier.max_api_keys(),
                "animation_presets": tier.animation_presets().iter().map(|p| p.as_str()).collect::<Vec<_>>(),
                "cli_and_action": tier.cli_and_action(),
            },
            "subscription": subscription,
            "lemon_customer_id": auth.user.lemon_customer_id,
            "checkout": checkout,
        })),
    )
        .into_response())
}

/// `GET /v1/usage` — current-window counters (quota gauge, dashboard).
pub async fn usage(State(state): State<AppState>, auth: SessionUser) -> ApiResult<Response> {
    let now = oghi_billing::now_unix();
    let window = oghi_billing::current_window(now);
    let dynamic = state
        .quota
        .get(
            &auth.user.id,
            oghi_billing::CounterKind::DynamicRenders,
            &window,
        )
        .await
        .map_err(|err| ApiError::internal(err.to_string()))?;
    let audits = state
        .quota
        .get(
            &auth.user.id,
            oghi_billing::CounterKind::AuditScans,
            &window,
        )
        .await
        .map_err(|err| ApiError::internal(err.to_string()))?;
    let tier: Tier = auth.user.tier;
    let dynamic_capped = u32::try_from(dynamic).unwrap_or(u32::MAX);
    let audits_capped = u32::try_from(audits).unwrap_or(u32::MAX);
    Ok((
        StatusCode::OK,
        Json(json!({
            "window": window,
            "resets_in_secs": oghi_billing::window_reset_secs(now),
            "dynamic_renders": {
                "used": dynamic,
                "limit": tier.dynamic_renders(),
                "remaining": tier.dynamic_renders().map(|limit| limit.saturating_sub(dynamic_capped)),
            },
            "audit_scans": {
                "used": audits,
                "limit": tier.audit_scans(),
                "remaining": tier.audit_scans().map(|limit| limit.saturating_sub(audits_capped)),
            },
            "note": "304 responses never count against any quota (SPEC §6.8)",
        })),
    )
        .into_response())
}

/// `GET /v1/brand-kit` — the caller's kit (empty kit before first save).
pub async fn get_brand_kit(
    State(state): State<AppState>,
    auth: SessionUser,
) -> ApiResult<Response> {
    let kit = BrandKitStore::get(state.stores.as_ref(), &auth.user.id)
        .await
        .map_err(|err| ApiError::internal(err.to_string()))?;
    Ok((
        StatusCode::OK,
        Json(json!({
            "brand_kit": kit.unwrap_or_default(),
            "hint": "PUT the fields you want: primary, accent, background, text, font, logo_url, footer_text, corner_style",
        })),
    )
        .into_response())
}

/// `PUT /v1/brand-kit` — upserts the kit applied to every tier-gated render.
pub async fn put_brand_kit(
    State(state): State<AppState>,
    auth: SessionUser,
    Json(kit): Json<BrandKit>,
) -> ApiResult<Response> {
    // Eager hex validation: a bad palette must fail here, not at render time.
    if let Some(primary) = &kit.primary {
        oghi_core::canonicalize_hex_color(primary).map_err(ApiError::from)?;
    }
    if let Some(accent) = &kit.accent {
        oghi_core::canonicalize_hex_color(accent).map_err(ApiError::from)?;
    }
    if let Some(background) = &kit.background {
        oghi_core::canonicalize_hex_color(background).map_err(ApiError::from)?;
    }
    if let Some(text) = &kit.text {
        oghi_core::canonicalize_hex_color(text).map_err(ApiError::from)?;
    }
    BrandKitStore::put(state.stores.as_ref(), &auth.user.id, kit.clone())
        .await
        .map_err(|err| ApiError::internal(err.to_string()))?;
    Ok((StatusCode::OK, Json(json!({ "brand_kit": kit }))).into_response())
}
