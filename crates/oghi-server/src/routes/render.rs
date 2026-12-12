//! `POST /v1/render` + `POST /v1/render/preview` (SPEC §6.5): arbitrary
//! renders with inline data or a live source ref, `Idempotency-Key` support,
//! tier-gated animation presets and quota accounting.

use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use oghi_billing::{QuotaDecision, Tier, check_dynamic_render};
use oghi_core::{BrandKit, ProjectData, RenderSpec};
use serde::Deserialize;
use std::collections::BTreeMap;

use crate::analytics::VisitorInfo;
use crate::auth::authenticate_key;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use crate::store::{IdempotencyStore, RenderLogStore, RenderRecord};

/// Request body of both render endpoints.
#[derive(Debug, Clone, Deserialize, Default)]
pub struct RenderBody {
    /// Live source ref (`gh/owner/repo`, `npm/pkg`, …). Wins over `data`.
    pub source: Option<String>,
    /// Inline normalized data (offline renders, playground drafts).
    pub data: Option<ProjectData>,
    /// What to render. `template_id` required, everything else defaulted.
    pub spec: RenderSpec,
    /// Brand overrides merged over the account Brand Kit (`PUT /v1/brand-kit`).
    #[serde(default)]
    pub brand: BTreeMap<String, String>,
}

/// Shared execution for both endpoints: resolve data → gate → render.
/// `user_id` scopes the render-log entry (dashboard history, M7).
pub(crate) async fn execute_render(
    state: &AppState,
    body: &RenderBody,
    watermark: bool,
    tier: Tier,
    user_id: Option<&str>,
) -> Result<oghi_render::RenderOutput, ApiError> {
    let (project, source_label) = match (&body.source, &body.data) {
        (Some(source), _) => {
            let id = oghi_core::SourceId::parse(source)?;
            let served = state
                .registry
                .serve_merged(&id)
                .await
                .map_err(|err| match &err {
                    oghi_registry::SourceError::NotFound(_) => {
                        ApiError::not_found(format!("`{source}` not found"))
                    }
                    _ => ApiError::upstream(err.to_string()),
                })?;
            (served.data.clone(), source.clone())
        }
        (None, Some(data)) => (data.clone(), "inline".to_owned()),
        (None, None) => {
            return Err(ApiError::invalid_request(
                "provide `source` or `data`",
                "`source: \"gh/owner/repo\"` fetches live; `data` renders inline (playground)",
            ));
        }
    };

    // Tier gating: animation presets unlock progressively (SPEC §6.8).
    if let Some(preset) = body.spec.animation {
        if !tier.allows_preset(preset) {
            return Err(ApiError::forbidden(
                format!("animation preset `{}` is not on your tier", preset.as_str()),
                format!(
                    "upgrade at {} to unlock all 6 presets",
                    state.config.pricing_url
                ),
            ));
        }
    }

    let spec = {
        let mut spec = body.spec.clone();
        // `body.brand` merges INTO the spec's palette overrides (ADR-33):
        // same key semantics (`palette`, `primary`, `accent`, `background`,
        // `text`), account Brand Kit underneath, request wins.
        for (key, value) in &body.brand {
            spec.palette_overrides.insert(key.clone(), value.clone());
        }
        spec.validate()?;
        spec
    };

    // Render (the anonymous/Free watermark flag comes from the caller).
    let started = std::time::Instant::now();
    let request = oghi_render::RenderRequest {
        spec: &spec,
        project: &project,
        brand: &BrandKit::default(),
        prefers_dark: false,
        watermark,
        gif_fps: None,
    };
    let output = state.renderer.render(&request).map_err(ApiError::from)?;
    let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(0);

    let _ = state
        .stores
        .append(RenderRecord {
            id: format!("r_{}_{}", oghi_billing::now_unix(), source_label.len()),
            user_id: user_id.map(str::to_owned),
            source: source_label,
            template_id: spec.template_id.clone(),
            theme: spec.theme.resolve(false).as_str().to_owned(),
            format: spec.format.extension().to_owned(),
            animated: spec.format.is_animated(),
            width: spec.dimensions().map_or(0, |(w, _)| w),
            height: spec.dimensions().map_or(0, |(_, h)| h),
            duration_ms,
        })
        .await;

    Ok(output)
}

/// The image response shape shared by render endpoints.
pub(crate) fn image_response(output: &oghi_render::RenderOutput, spec: &RenderSpec) -> Response {
    let content_type = match spec.format {
        oghi_core::OutputFormat::Static(oghi_core::StaticFormat::Png)
        | oghi_core::OutputFormat::Animated(oghi_core::AnimationFormat::Apng) => "image/png",
        oghi_core::OutputFormat::Static(oghi_core::StaticFormat::Jpeg) => "image/jpeg",
        oghi_core::OutputFormat::Static(oghi_core::StaticFormat::Webp)
        | oghi_core::OutputFormat::Animated(oghi_core::AnimationFormat::AnimatedWebp) => {
            "image/webp"
        }
        oghi_core::OutputFormat::Static(oghi_core::StaticFormat::Svg) => "image/svg+xml",
        oghi_core::OutputFormat::Animated(oghi_core::AnimationFormat::Gif) => "image/gif",
    };
    (
        StatusCode::OK,
        [
            (axum::http::header::CONTENT_TYPE, content_type.to_owned()),
            (
                axum::http::header::CACHE_CONTROL,
                "private, no-store".to_owned(),
            ),
        ],
        output.bytes.clone(),
    )
        .into_response()
}

/// Reads + validates the JSON body with the canonical size guard.
pub(crate) async fn parse_body(request: Request, max_bytes: usize) -> ApiResult<RenderBody> {
    let bytes = axum::body::to_bytes(request.into_body(), max_bytes)
        .await
        .map_err(|_| ApiError::payload_too_large(max_bytes))?;
    serde_json::from_slice(&bytes).map_err(|err| {
        ApiError::invalid_request(
            format!("invalid JSON body: {err}"),
            "see docs/openapi.yaml for the RenderBody schema",
        )
    })
}

/// Accounts a dynamic render: quota check + increment (SPEC §6.8: 429 with
/// `X-RateLimit-*`; 304s and previews never reach this).
pub(crate) async fn account_dynamic_render(
    state: &AppState,
    user_id: &str,
    tier: Tier,
) -> ApiResult<()> {
    let window = oghi_billing::current_window(oghi_billing::now_unix());
    let used = state
        .quota
        .get(user_id, oghi_billing::CounterKind::DynamicRenders, &window)
        .await
        .map_err(|err| ApiError::internal(err.to_string()))?;
    let capped = u32::try_from(used).unwrap_or(u32::MAX);
    match check_dynamic_render(tier, capped) {
        QuotaDecision::Allowed { .. } => {
            state
                .quota
                .increment(user_id, oghi_billing::CounterKind::DynamicRenders, &window)
                .await
                .map_err(|err| ApiError::internal(err.to_string()))?;
            Ok(())
        }
        QuotaDecision::Exceeded { limit } => {
            let mut err = ApiError::quota_exceeded(limit, 3_600, &state.config.pricing_url);
            err.hint = format!("{} (304s and previews never count)", err.hint);
            Err(err)
        }
    }
}

/// `POST /v1/render` — authenticated, quota-accounted, idempotent.
pub async fn v1_render(
    State(state): State<AppState>,
    headers: HeaderMap,
    request: Request,
) -> ApiResult<Response> {
    const MAX_BODY: usize = 1_048_576; // 1 MiB inline payload guard.
    let (record, user) = authenticate_key(&state, &headers).await?;
    let body = parse_body(request, MAX_BODY).await?;

    // Idempotency (SPEC §6.5): replays never re-render nor re-charge.
    let idem_scope = format!("render:{}", record.id);
    if let Some(idem_key) = headers
        .get("idempotency-key")
        .and_then(|value| value.to_str().ok())
        .filter(|value| !value.is_empty())
    {
        if let Some(cached) = state
            .stores
            .get(idem_key, &idem_scope)
            .await
            .map_err(|err| ApiError::internal(err.to_string()))?
        {
            let status = StatusCode::from_u16(cached.status).unwrap_or(StatusCode::OK);
            let response = Response::builder()
                .status(status)
                .header(
                    axum::http::header::CONTENT_TYPE,
                    cached.content_type.clone(),
                )
                .header("X-Idempotent-Replay", "true")
                .body(axum::body::Body::from(cached.body))
                .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
            return Ok(response);
        }
    }

    // Quota: the dynamic render is the chargeable unit (SPEC §6.8).
    account_dynamic_render(&state, &user.id, user.tier).await?;

    // Tier-aware watermark: Free renders carry the badge (SPEC §6.8).
    let watermark = user.tier.watermark();
    let output = execute_render(&state, &body, watermark, user.tier, Some(&user.id)).await?;

    // Funnel: an authenticated dynamic render (the chargeable unit).
    let tier = match user.tier {
        Tier::Free => "free",
        Tier::Maker => "maker",
        Tier::Pro => "pro",
        Tier::Enterprise => "enterprise",
    };
    state.track_analytics(
        VisitorInfo::from_headers(&headers),
        "api_render",
        serde_json::json!({
            "template": body.spec.template_id,
            "format": body.spec.format.extension(),
            "animated": body.spec.format.is_animated(),
            "tier": tier,
        }),
    );

    if let Some(idem_key) = headers
        .get("idempotency-key")
        .and_then(|value| value.to_str().ok())
        .filter(|value| !value.is_empty())
    {
        let _ = state
            .stores
            .put(
                idem_key,
                &idem_scope,
                crate::store::CachedResponse {
                    status: 200,
                    content_type: "image/png".to_owned(),
                    body: output.bytes.clone(),
                },
                3_600,
            )
            .await;
    }

    Ok(image_response(&output, &body.spec))
}

/// `POST /v1/render/preview` — playground render: never counted against
/// quota (SPEC §6.5); anonymous callers get the watermark and IP rate
/// limiting arrives with M7 hardening.
pub async fn v1_render_preview(
    State(state): State<AppState>,
    headers: HeaderMap,
    request: Request,
) -> ApiResult<Response> {
    const MAX_BODY: usize = 1_048_576;
    let body = parse_body(request, MAX_BODY).await?;
    // Anonymous previews render Free-style (watermark, teaser presets);
    // logged-in previews keep their tier. Quota is never touched.
    let watermark = true;
    let output = execute_render(&state, &body, watermark, Tier::Free, None).await?;
    let _ = headers;
    Ok(image_response(&output, &body.spec))
}
