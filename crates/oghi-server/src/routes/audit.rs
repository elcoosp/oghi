//! `GET /v1/audit/{owner}/{repo}` — the Audit scan (SPEC §9): score /100 +
//! actionable findings, quota-gated like any dynamic feature.
//!
//! Server-side scans grade the registry-visible checks; the checks that
//! need a repo checkout (`social_preview`, `readme_banner`, …) report
//! `unknown` with their fix text — `oghi doctor` completes them locally.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use oghi_billing::{CounterKind, QuotaDecision, check_audit_scan};
use oghi_core::{AuditInput, SourceId, SourceKind};
use serde_json::json;

use crate::auth::AuthCaller;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

/// `GET /v1/audit/{owner}/{repo}` — session **or** key auth.
pub async fn audit(
    State(state): State<AppState>,
    Path((owner, repo)): Path<(String, String)>,
    auth: AuthCaller,
) -> ApiResult<Response> {
    // Quota: audit scans count per tier (SPEC §6.8: Free 3, Maker 30, Pro+ ∞).
    let window = oghi_billing::current_window(oghi_billing::now_unix());
    let used = state
        .quota
        .get(&auth.user.id, CounterKind::AuditScans, &window)
        .await
        .map_err(|err| ApiError::internal(err.to_string()))?;
    let capped = u32::try_from(used).unwrap_or(u32::MAX);
    if let QuotaDecision::Exceeded { limit } = check_audit_scan(auth.user.tier, capped) {
        return Err(ApiError::quota_exceeded(
            limit,
            oghi_billing::window_reset_secs(oghi_billing::now_unix()),
            &state.config.pricing_url,
        ));
    }
    state
        .quota
        .increment(&auth.user.id, CounterKind::AuditScans, &window)
        .await
        .map_err(|err| ApiError::internal(err.to_string()))?;

    let source = SourceId::new(SourceKind::Github, format!("{owner}/{repo}"));
    let served = state
        .registry
        .serve_merged(&source)
        .await
        .map_err(|err| match &err {
            oghi_registry::SourceError::NotFound(_) => {
                ApiError::not_found(format!("repository `{owner}/{repo}` not found"))
            }
            _ => ApiError::upstream(err.to_string()),
        })?;

    let input = AuditInput::from_project(&served.data);
    let report = oghi_core::run_audit(&input);
    Ok((
        StatusCode::OK,
        Json(json!({
            "owner": owner,
            "repo": repo,
            "score": report.score,
            "potential": report.potential,
            "findings": report.findings,
            "note": "checks marked `unknown` need a local scan — run `oghi doctor` on a checkout for the full score",
        })),
    )
        .into_response())
}
