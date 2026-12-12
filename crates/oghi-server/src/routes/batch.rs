//! Batch render planning (v0.10): the CI/integration surface.
//!
//! `POST /v1/render/batch` — validate up to 25 render plans and answer
//! their hosted live URLs in one round trip. Quota-neutral by design:
//! the endpoint plans and (optionally) warms; the actual renders meter
//! where they happen (the live URLs themselves). CDN invalidation lives
//! in `routes/cache.rs` (`POST /v1/cache/purge`).

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::auth::AuthCaller;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

/// Maximum plans per batch request — one CI matrix page.
pub const BATCH_MAX: usize = 25;

/// One render plan of a batch request: the same knobs as the live URL
/// grammar (SPEC §8), minus the extension (the plan always answers the
/// default `.png` shape).
#[derive(Debug, Clone, Default, Deserialize)]
pub struct BatchPlan {
    /// Source key (`gh/owner/repo`, `npm/pkg`, `crates/pkg`, …).
    pub source: String,
    /// Template id override.
    #[serde(default)]
    pub template: Option<String>,
    /// `dark|light`.
    #[serde(default)]
    pub theme: Option<String>,
    /// Named palette preset.
    #[serde(default)]
    pub palette: Option<String>,
    /// Named style preset.
    #[serde(default)]
    pub style: Option<String>,
    /// Named font pack.
    #[serde(default)]
    pub font: Option<String>,
    /// Icon color mode (`brand|mono`).
    #[serde(default)]
    pub icons: Option<String>,
    /// Animation preset (animated-capable formats only).
    #[serde(default)]
    pub animation: Option<String>,
    /// Explicit width (with height).
    #[serde(default)]
    pub w: Option<u32>,
    /// Explicit height (with width).
    #[serde(default)]
    pub h: Option<u32>,
}

/// The planned response for one batch entry.
#[derive(Debug, Serialize)]
struct BatchEntry {
    source: String,
    url: String,
    template: String,
    theme: String,
}

/// Validates one plan into a hosted live URL + the effective template/theme
/// (the same query grammar the image routes accept).
fn plan_entry(base: &str, plan: &BatchPlan) -> Result<BatchEntry, (String, String)> {
    let id = oghi_core::SourceId::parse(&plan.source)
        .map_err(|err| (plan.source.clone(), err.to_string()))?;
    let mut spec = oghi_core::RenderSpec::default();
    if let Some(template) = &plan.template {
        spec.template_id.clone_from(template);
    }
    if let Some(theme) = &plan.theme {
        spec.theme =
            oghi_core::Theme::parse(theme).map_err(|err| (plan.source.clone(), err.to_string()))?;
    }
    if let Some(palette) = &plan.palette {
        spec.palette_overrides
            .insert("palette".to_owned(), palette.clone());
    }
    if let Some(style) = &plan.style {
        spec.palette_overrides
            .insert("style".to_owned(), style.clone());
    }
    if let Some(font) = &plan.font {
        let font = oghi_templates::typography::validate_font(font)
            .map_err(|err| (plan.source.clone(), err.to_string()))?;
        spec.palette_overrides.insert("font".to_owned(), font);
    }
    if let Some(icons) = &plan.icons {
        let icons = oghi_core::validate_icons_mode(icons)
            .map_err(|err| (plan.source.clone(), err.to_string()))?;
        spec.palette_overrides.insert("icons".to_owned(), icons);
    }
    if let Some(animation) = &plan.animation {
        let preset = oghi_core::AnimationPreset::parse(animation)
            .map_err(|err| (plan.source.clone(), err.to_string()))?;
        spec.animation = Some(preset);
    }
    match (plan.w, plan.h) {
        (Some(w), Some(h)) => {
            spec.preset = None;
            spec.custom_dimensions = Some((w, h));
        }
        (Some(_), None) | (None, Some(_)) => {
            return Err((
                plan.source.clone(),
                "w and h must be provided together".to_owned(),
            ));
        }
        (None, None) => {}
    }
    spec.validate()
        .map_err(|err| (plan.source.clone(), err.to_string()))?;

    // Hosted URL: `<base>/<kind>/<id>.png?<query>` — the id may be scoped
    // (`@scope/pkg`) but never contains `?`/`#` (validated upstream), so
    // plain percent-encoding of the path is enough; the overrides become
    // the query string.
    let kind = id.kind.to_string();
    let path = format!("{kind}/{}.png", id.id);
    let mut query = String::new();
    let mut push = |key: &str, value: &str| {
        if !query.is_empty() {
            query.push('&');
        }
        query.push_str(key);
        query.push('=');
        query.push_str(&value.replace(' ', "%20"));
    };
    for (key, value) in [
        ("template", plan.template.as_deref()),
        ("theme", plan.theme.as_deref()),
        ("palette", plan.palette.as_deref()),
        ("style", plan.style.as_deref()),
        ("font", plan.font.as_deref()),
        ("icons", plan.icons.as_deref()),
        ("animation", plan.animation.as_deref()),
    ] {
        if let Some(value) = value {
            push(key, value);
        }
    }
    if let (Some(w), Some(h)) = (plan.w, plan.h) {
        push("w", &w.to_string());
        push("h", &h.to_string());
    }
    let template = if plan.template.is_some() {
        spec.template_id.clone()
    } else {
        // No explicit template: the plan rides the registry default —
        // the URL stays minimal and the image route resolves it.
        "default".to_owned()
    };
    Ok(BatchEntry {
        source: plan.source.clone(),
        url: format!(
            "{}/{}{}{}",
            base.trim_end_matches('/'),
            path,
            if query.is_empty() { "" } else { "?" },
            query
        ),
        theme: spec.theme.resolve(false).as_str().to_owned(),
        template,
    })
}

/// `POST /v1/render/batch` — plan up to [`BATCH_MAX`] renders, Maker+.
///
/// With `"warm": true` the server also spawns background renders of the
/// planned URLs so the first real hit is cache-warm (fire-and-forget;
/// failures only surface in the served images, never in this response).
pub async fn batch(
    State(state): State<AppState>,
    caller: AuthCaller,
    Json(body): Json<serde_json::Value>,
) -> ApiResult<axum::response::Response> {
    if !caller.user.tier.batch_api() {
        return Err(ApiError::forbidden(
            "the batch render API is not on your tier",
            "batch planning opens with Maker — see the pricing page",
        ));
    }
    let plans: Vec<BatchPlan> =
        serde_json::from_value(body.get("requests").cloned().ok_or_else(|| {
            ApiError::invalid_request(
                "missing `requests` array",
                "send {\"requests\": [{\"source\": \"gh/owner/repo\"}, …]}",
            )
        })?)
        .map_err(|err| {
            ApiError::invalid_request(
                format!("invalid batch body: {err}"),
                "each entry needs at least a `source`",
            )
        })?;
    if plans.is_empty() {
        return Err(ApiError::invalid_request(
            "`requests` is empty",
            "send at least one render plan",
        ));
    }
    if plans.len() > BATCH_MAX {
        return Err(ApiError::invalid_request(
            format!(
                "{} requests exceed the batch limit of {BATCH_MAX}",
                plans.len()
            ),
            "split the matrix across multiple calls",
        ));
    }
    let warm = body.get("warm").and_then(serde_json::Value::as_bool) == Some(true);
    let base = state.config.public_url.clone();

    let mut entries = Vec::with_capacity(plans.len());
    let mut errors = Vec::new();
    for plan in &plans {
        match plan_entry(&base, plan) {
            Ok(entry) => entries.push(entry),
            Err((source, message)) => errors.push(json!({ "source": source, "message": message })),
        }
    }

    // Warm the planned sources in the background (bounded by BATCH_MAX):
    // a serve_merged pass refreshes every cached role so the first real
    // hit only pays the template render, not the registry round trips.
    // Fire-and-forget; failures surface in the served images, never here.
    if warm && errors.is_empty() {
        let registry = std::sync::Arc::clone(&state.registry);
        let mut sources: Vec<oghi_core::SourceId> = plans
            .iter()
            .filter_map(|plan| oghi_core::SourceId::parse(&plan.source).ok())
            .collect();
        sources.sort_unstable_by_key(std::string::ToString::to_string);
        sources.dedup_by(|a, b| a.to_string() == b.to_string());
        tokio::spawn(async move {
            for id in sources {
                let _ = registry.serve_merged(&id).await;
            }
        });
    }

    Ok((
        StatusCode::OK,
        Json(json!({
            "planned": entries.len(),
            "invalid": errors,
            "entries": entries,
            "warmed": warm && errors.is_empty(),
        })),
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
    use oghi_billing::Tier;
    use tower::ServiceExt;

    async fn key_for(state: &crate::state::AppState, tier: Tier) -> String {
        let (user, key) = test_support::maker_user_with_key(state).await;
        if tier != Tier::Maker {
            crate::store::UserStore::set_tier(state.stores.as_ref(), &user.id, tier)
                .await
                .expect("set tier");
        }
        key
    }

    fn authed(method: &str, uri: &str, key: &str, body: String) -> axum::http::Request<Body> {
        axum::http::Request::builder()
            .method(method)
            .uri(uri)
            .header("Authorization", format!("Bearer {key}"))
            .header("Content-Type", "application/json")
            .body(Body::from(body))
            .expect("request")
    }

    /// TDD (v0.10): a Maker key plans a batch and receives hosted URLs for
    /// every valid entry — no rendering happened (quota untouched).
    #[tokio::test]
    async fn batch_plans_urls_for_maker() {
        let state = test_support::test_state();
        let key = key_for(&state, Tier::Maker).await;
        let body = serde_json::json!({
            "requests": [
                { "source": "gh/acme/cli", "template": "repo-pulse" },
                { "source": "npm/left-pad", "theme": "light" }
            ]
        })
        .to_string();
        let response = app(state)
            .oneshot(authed("POST", "/v1/render/batch", &key, body))
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        let payload: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
        assert_eq!(payload["planned"], 2);
        assert_eq!(payload["invalid"], serde_json::Value::Array(vec![]));
        let first = &payload["entries"][0];
        assert_eq!(
            first["url"],
            "http://127.0.0.1:8080/gh/acme/cli.png?template=repo-pulse"
        );
        assert_eq!(first["template"], "repo-pulse");
    }

    /// TDD (v0.10): invalid entries are reported per-source; the valid
    /// ones still plan.
    #[tokio::test]
    async fn batch_reports_invalid_entries() {
        let state = test_support::test_state();
        let key = key_for(&state, Tier::Maker).await;
        let body = serde_json::json!({
            "requests": [
                { "source": "gh/valid/repo" },
                { "source": "bogus" },
                { "source": "gh/also/valid", "icons": "rainbow" }
            ]
        })
        .to_string();
        let response = app(state)
            .oneshot(authed("POST", "/v1/render/batch", &key, body))
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = response
            .into_body()
            .collect()
            .await
            .expect("body")
            .to_bytes();
        let payload: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
        assert_eq!(payload["planned"], 1);
        assert_eq!(payload["invalid"].as_array().expect("list").len(), 2);
    }

    /// TDD (v0.10): Free tier is gated with the canonical forbidden
    /// envelope, and an oversized batch is rejected.
    #[tokio::test]
    async fn batch_gates_tier_and_size() {
        let state = test_support::test_state();
        let (user, key) = test_support::maker_user_with_key(&state).await;
        // Demote to Free for the tier gate.
        crate::store::UserStore::set_tier(state.stores.as_ref(), &user.id, Tier::Free)
            .await
            .expect("demote");
        let response = app(state.clone())
            .oneshot(authed(
                "POST",
                "/v1/render/batch",
                &key,
                serde_json::json!({ "requests": [{ "source": "gh/a/b" }] }).to_string(),
            ))
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::FORBIDDEN);

        let key = key_for(&state, Tier::Maker).await;
        let many: Vec<serde_json::Value> = (0..26)
            .map(|i| serde_json::json!({ "source": format!("gh/a/repo{i}") }))
            .collect();
        let response = app(state)
            .oneshot(authed(
                "POST",
                "/v1/render/batch",
                &key,
                serde_json::json!({ "requests": many }).to_string(),
            ))
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }
}
