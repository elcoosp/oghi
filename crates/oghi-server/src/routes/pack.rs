//! `GET /v1/pack/{kind}/{id}/manifest.json` — the standardized asset-pack
//! plan (ADR-37) as a hosted-URL manifest.
//!
//! This endpoint is CHEAP on purpose: it renders nothing. The pack plan is
//! pure data (`oghi-core::pack`), and every planned rendition maps onto the
//! existing live-image URL grammar (`/{kind}/{id}.{ext}?w=&h=&theme=`),
//! so the response is a ready-to-consume manifest of hosted URLs exactly
//! the way a rendered pack's `manifest.json` looks — minus `bytes`,
//! plus a `plan: true` marker. Execute the same catalog offline with
//! `oghi pack`.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use serde_json::json;

use crate::analytics::VisitorInfo;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

/// Pack plan manifest for a live project.
///
/// # Errors
/// [`ApiError::NotFound`] when the path does not parse into registry
/// coordinates, and validation errors for unknown kinds.
pub async fn pack_manifest(
    State(state): State<AppState>,
    Path(tail): Path<String>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    // Path shape: /v1/pack/{*tail} — tail is `{kind}/{id}/manifest.json`
    // where `{id}` may itself contain slashes (packagist/monolog/monolog,
    // docker/elcoosp/oghi, go/github.com/owner/repo…).
    let Some(rest) = tail.strip_suffix("/manifest.json") else {
        return Err(ApiError::not_found("pack manifest path"));
    };
    let mut parts = rest.splitn(2, '/');
    let Some(kind) = parts.next().filter(|kind| !kind.is_empty()) else {
        return Err(ApiError::not_found("pack manifest path"));
    };
    let Some(id) = parts.next().filter(|id| !id.is_empty()) else {
        return Err(ApiError::not_found("pack manifest path"));
    };
    let source = format!("{kind}/{id}");
    let project_name = id.rsplit('/').next().unwrap_or(id);

    // Funnel: the standardized asset-pack plan was fetched (CLI, Action,
    // or a curious human — the analytics stack decides).
    state.track_analytics(
        VisitorInfo::from_headers(&headers),
        "pack_fetch",
        serde_json::json!({ "source": source, "kind": kind }),
    );

    let options = oghi_core::PackOptions::default();
    let plan = oghi_core::pack::build_plan(&source, project_name, &options);

    // Template presets map onto live-image URLs. The template id rides as
    // the `?template=` override so the URL renders the same art the offline
    // pack would.
    let template_for = |preset: oghi_core::PackPreset| -> Option<String> {
        plan.templates.get(preset.as_str()).cloned()
    };
    let url = |preset: oghi_core::PackPreset,
               theme: &str,
               output: &oghi_core::pack::PlannedOutput|
     -> String {
        let mut url = format!("/{kind}/{id}.{}", output.format);
        let mut params: Vec<String> = Vec::new();
        if let (Some(width), Some(height)) = (output.width, output.height) {
            if width > 0 {
                params.push(format!("w={width}"));
                params.push(format!("h={height}"));
            }
        }
        params.push(format!("theme={theme}"));
        if let Some(template) = template_for(preset) {
            params.push(format!("template={template}"));
        }
        if !params.is_empty() {
            url.push('?');
            url.push_str(&params.join("&"));
        }
        url
    };

    let outputs = plan
        .outputs
        .iter()
        .map(|output| {
            json!({
                "preset": output.preset.as_str(),
                "role": output.role.as_str(),
                "format": output.format,
                "theme": output.theme,
                "width": output.width,
                "height": output.height,
                "scale": output.scale,
                "path": output.path,
                "url": url(output.preset, &output.theme, output),
                "content_type": output.content_type,
                "budget_bytes": output.budget_bytes,
                "status": "planned",
            })
        })
        .collect::<Vec<_>>();

    let body = json!({
        "manifest_version": plan.manifest_version,
        "plan": true,
        "source": plan.source,
        "project": plan.project,
        "templates": plan.templates,
        "themes": plan.themes,
        "outputs": outputs,
        "hint": "this is the pack PLAN (no bytes); render the full pack offline with `oghi pack`",
    });
    Ok(Json(body).into_response())
}

#[cfg(test)]
mod tests {
    use crate::test_support::test_state;
    use axum::body::Body;
    use axum::http::StatusCode;
    use tower::ServiceExt;

    async fn get(uri: &str) -> axum::response::Response {
        crate::app(test_state())
            .oneshot(
                axum::http::Request::builder()
                    .uri(uri)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .expect("route exists")
    }

    /// TDD: the pack manifest is a plan of hosted URLs, one per rendition.
    #[tokio::test]
    async fn pack_manifest_plans_hosted_urls() {
        let response = get("/v1/pack/gh/elcoosp/oghi/manifest.json").await;
        let (parts, body) = response.into_parts();
        let status = parts.status;
        let bytes = axum::body::to_bytes(body, usize::MAX).await.unwrap();
        assert_eq!(
            status,
            StatusCode::OK,
            "{}",
            String::from_utf8_lossy(&bytes)
        );
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["plan"], true);
        assert_eq!(body["source"], "gh/elcoosp/oghi");
        let outputs = body["outputs"].as_array().expect("outputs");
        // og(12) + github(6) + readme(8) + readme-animated(10) + square(8)
        // + terminal(28) + favicon(9) + badge(14) = 95 planned outputs.
        assert_eq!(outputs.len(), 95);
        let og = outputs
            .iter()
            .find(|entry| entry["path"] == "og/dark/repo-classic-dark-1200x630@1x.png")
            .expect("og rendition");
        assert!(
            og["url"]
                .as_str()
                .unwrap()
                .starts_with("/gh/elcoosp/oghi.png?")
        );
        assert!(og["url"].as_str().unwrap().contains("w=1200"));
        assert!(og["url"].as_str().unwrap().contains("theme=dark"));
        assert!(
            og["url"]
                .as_str()
                .unwrap()
                .contains("template=repo-classic")
        );
        // Brand marks carry no template (executor-drawn).
        let favicon = outputs
            .iter()
            .find(|entry| entry["path"] == "favicon/favicon.svg")
            .expect("favicon svg");
        assert!(!favicon["url"].as_str().unwrap().contains("template="));
    }

    /// TDD: the endpoint 404s for malformed paths (no manifest suffix).
    #[tokio::test]
    async fn pack_manifest_404s_on_bad_path() {
        let response = get("/v1/pack/gh/elcoosp/oghi/other.json").await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }
}
