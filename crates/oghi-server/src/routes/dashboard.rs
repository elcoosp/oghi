//! `GET /dashboard` (M7, SPEC §6.7 / P0-20): the authenticated control
//! room — usage gauges, render history, API keys, Brand Kit, checkout.
//!
//! Server-rendered like every web surface (ADR 23); the mutating actions
//! go through the existing JSON API (`POST /v1/keys`, `DELETE /v1/keys/:id`,
//! `PUT /v1/brand-kit`) with the session cookie — one auth model, no
//! duplicated form handlers.

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use oghi_billing::{CounterKind, Tier, current_window, now_unix};
use std::fmt::Write as _;

use crate::error::ApiResult;
use crate::session::{SESSION_COOKIE, cookie_value};
use crate::state::AppState;
use crate::store::{ApiKeyStore, BrandKitStore, RenderLogStore, UserStore};
use crate::web::{html_escape, html_response, page};

/// `GET /dashboard` — 303 to the OAuth flow when anonymous.
///
/// One section per product surface (usage / history / keys / brand kit),
/// kept flat on purpose — the section comments are the structure
/// (same readability trade-off as the audit engine, ADR 24).
#[allow(clippy::too_many_lines)]
pub async fn dashboard(State(state): State<AppState>, headers: HeaderMap) -> ApiResult<Response> {
    // Manual session extraction (an `Option<SessionUser>` extractor would
    // also work; explicit keeps the redirect control local).
    let session_user = cookie_value(
        headers
            .get(axum::http::header::COOKIE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default(),
        SESSION_COOKIE,
    )
    .and_then(|cookie| state.sessions.verify(&cookie, now_unix()));
    let Some(user_id) = session_user else {
        return Ok((
            StatusCode::SEE_OTHER,
            [(
                axum::http::header::LOCATION,
                "/auth/github?next=/dashboard".to_owned(),
            )],
            Vec::new(),
        )
            .into_response());
    };
    let Some(user) = UserStore::get(state.stores.as_ref(), &user_id)
        .await
        .ok()
        .flatten()
    else {
        return Ok((
            StatusCode::SEE_OTHER,
            [(axum::http::header::LOCATION, "/logout".to_owned())],
            Vec::new(),
        )
            .into_response());
    };

    // --- usage (quota gauge + the 304 note, SPEC §6.8) --------------------
    let window = current_window(now_unix());
    let dynamic = state
        .quota
        .get(&user.id, CounterKind::DynamicRenders, &window)
        .await
        .unwrap_or(0);
    let audits = state
        .quota
        .get(&user.id, CounterKind::AuditScans, &window)
        .await
        .unwrap_or(0);
    let tier: Tier = user.tier;
    let dynamic_limit = tier
        .dynamic_renders()
        .map_or("∞".to_owned(), |limit| limit.to_string());
    let audit_limit = tier
        .audit_scans()
        .map_or("∞".to_owned(), |limit| limit.to_string());

    // --- history (90-day retention, SPEC §7) -------------------------------
    let history = RenderLogStore::list_by_user(state.stores.as_ref(), &user.id, 10)
        .await
        .unwrap_or_default();
    let mut history_rows = String::new();
    if history.is_empty() {
        history_rows.push_str(
            "<tr><td colspan=\"5\" class=\"muted\">no renders yet — try the playground or an API key</td></tr>",
        );
    } else {
        for render in &history {
            let _ = write!(
                history_rows,
                "<tr><td><code>{}</code></td><td>{}</td><td>{}×{}</td><td>{}</td><td>{} ms</td></tr>",
                html_escape(&render.source),
                html_escape(&render.template_id),
                render.width,
                render.height,
                if render.animated {
                    "animated"
                } else {
                    "static"
                },
                render.duration_ms,
            );
        }
    }

    // --- API keys (max 3 per tier, prefixes only) ---------------------------
    let keys = ApiKeyStore::list(state.stores.as_ref(), &user.id)
        .await
        .unwrap_or_default();
    let mut key_rows = String::new();
    if keys.is_empty() {
        key_rows.push_str("<tr><td colspan=\"4\" class=\"muted\">no keys yet</td></tr>");
    } else {
        for key in &keys {
            let revoked = key.revoked_at.is_some();
            let action = if revoked {
                "<span class=\"muted\">revoked</span>".to_owned()
            } else {
                format!(
                    r#"<button class="danger" onclick="revokeKey('{}')">revoke</button>"#,
                    html_escape(&key.id)
                )
            };
            let _ = write!(
                key_rows,
                "<tr><td><code>{}</code></td><td>{}</td><td>{}</td><td>{}</td></tr>",
                html_escape(&key.prefix),
                html_escape(&key.name),
                if revoked { "revoked" } else { "active" },
                action,
            );
        }
    }

    // --- Brand Kit (values feed every template render) ---------------------
    let kit = BrandKitStore::get(state.stores.as_ref(), &user.id)
        .await
        .unwrap_or_default()
        .unwrap_or_default();
    let field = |value: &Option<String>, placeholder: &str| {
        format!(
            r#"value="{}" placeholder="{placeholder}""#,
            html_escape(value.as_deref().unwrap_or_default()),
        )
    };
    // Palette preset picker (ADR-33 identity layer): the named presets are
    // the one-click path; custom colors below stay field-by-field wins.
    let current_palette = kit.palette.as_deref().unwrap_or_default();
    let mut palette_options = String::new();
    {
        let selected = if current_palette.is_empty() {
            " selected"
        } else {
            ""
        };
        let _ = write!(
            palette_options,
            r#"<option value=""{selected}>no preset (custom colors)</option>"#
        );
    }
    for name in oghi_templates::palette::PALETTE_NAMES {
        let selected = if *name == current_palette {
            " selected"
        } else {
            ""
        };
        let _ = write!(
            palette_options,
            r#"<option value="{name}"{selected}>{name}</option>"#
        );
    }
    // Style preset picker (ADR-35 style layer): the chrome language.
    let current_style = kit.style.as_deref().unwrap_or_default();
    let mut style_options = String::new();
    {
        let selected = if current_style.is_empty() {
            " selected"
        } else {
            ""
        };
        let _ = write!(
            style_options,
            r#"<option value=""{selected}>no preset (graphite)</option>"#
        );
    }
    for name in oghi_templates::style::STYLE_NAMES {
        let selected = if *name == current_style {
            " selected"
        } else {
            ""
        };
        let _ = write!(
            style_options,
            r#"<option value="{name}"{selected}>{name}</option>"#
        );
    }

    // --- checkout (Lemon Squeezy, configured deployments only) -------------
    let checkout = state
        .config
        .checkout
        .as_ref()
        .and_then(|config| config.checkout_url(tier));
    let checkout_html = match (&tier, checkout) {
        (Tier::Free, Some(url)) => {
            format!(r#"<a class="cta" href="{url}">Upgrade to Maker — $3/mo</a>"#)
        }
        (Tier::Maker, Some(url)) => {
            format!(r#"<a class="cta" href="{url}">Upgrade to Pro — $7/mo</a>"#)
        }
        (Tier::Pro, Some(_)) => {
            r#"<span class="muted">Pro is the top hosted tier — thank you for the support. Need unlimited? Self-host.</span>"#
                .to_owned()
        }
        _ => r#"<span class="muted">checkout not configured on this deployment</span>"#.to_owned(),
    };

    let body = format!(
        r#"
<h1>Dashboard</h1>
<p class="lead">signed in as <b>{login}</b> · tier <span class="badge">{tier:?}</span></p>

<h2>Usage this month</h2>
<table>
<tr><th>Counter</th><th>Used</th><th>Limit</th></tr>
<tr><td>Dynamic renders</td><td>{dynamic}</td><td>{dynamic_limit}</td></tr>
<tr><td>Audit scans</td><td>{audits}</td><td>{audit_limit}</td></tr>
</table>
<p class="muted">304 revalidations and playground previews never count (SPEC §6.8).</p>
{checkout_html}

<h2>Render history</h2>
<table>
<tr><th>Source</th><th>Template</th><th>Size</th><th>Kind</th><th>Duration</th></tr>
{history_rows}
</table>

<h2>API keys</h2>
<table>
<tr><th>Key</th><th>Name</th><th>Status</th><th></th></tr>
{key_rows}
</table>
<form onsubmit="return createKey(this)">
  <label>New key name (plaintext is shown once)</label>
  <input name="name" placeholder="ci-deploy">
  <button type="submit">Create key</button>
</form>
<pre id="new-key" class="muted"></pre>

<h2>Brand Kit</h2>
<form onsubmit="return saveBrand(this)">
  <label>Palette preset (one-click identity)</label><select name="palette">{palette_options}</select>
  <label>Style preset (chrome language)</label><select name="style">{style_options}</select>
  <label>Primary color (#rrggbb)</label><input name="primary" {primary}>
  <label>Accent color</label><input name="accent" {accent}>
  <label>Background color</label><input name="background" {background}>
  <label>Text color</label><input name="text" {text}>
  <label>Font pack (ADR-36)</label><input name="font" list="font-packs" {font}>
  <datalist id="font-packs">
    <option value="geist">Geist — the default voice</option>
    <option value="inter">Inter + JetBrains Mono</option>
    <option value="ibm-plex">IBM Plex Sans + Mono</option>
    <option value="space-grotesk">Space Grotesk + Space Mono</option>
    <option value="jetbrains-mono">JetBrains Mono voice</option>
    <option value="geist-mono">Geist Mono voice</option>
  </datalist>
  <label>Footer text</label><input name="footer_text" {footer_text}>
  <button type="submit">Save Brand Kit</button>
</form>
<p id="brand-status" class="muted"></p>

<script>
async function createKey(form) {{
  const response = await fetch("/v1/keys", {{
    method: "POST", headers: {{"content-type": "application/json"}},
    body: JSON.stringify({{ name: form.name.value }})}});
  const payload = await response.json();
  document.getElementById("new-key").textContent =
    response.ok ? `Key (copy now, shown once): ${{payload.key}}` : `Error: ${{payload.error?.message}}`;
  return false;
}}
async function revokeKey(id) {{
  await fetch(`/v1/keys/${{id}}`, {{ method: "DELETE" }});
  location.reload();
}}
async function saveBrand(form) {{
  const body = Object.fromEntries(new FormData(form).entries());
  for (const key of Object.keys(body)) if (!body[key]) delete body[key];
  const response = await fetch("/v1/brand-kit", {{
    method: "PUT", headers: {{"content-type": "application/json"}},
    body: JSON.stringify(body)}});
  document.getElementById("brand-status").textContent = response.ok
    ? "saved — every new render uses it"
    : "error: " + (await response.json()).error?.message;
  return false;
}}
</script>
"#,
        login = html_escape(&user.login),
        tier = tier,
        palette_options = palette_options,
        style_options = style_options,
        primary = field(&kit.primary, "#1f6feb"),
        accent = field(&kit.accent, "#388bfd"),
        background = field(&kit.background, "#0d1117"),
        text = field(&kit.text, "#e6edf3"),
        font = field(&kit.font, "geist"),
        footer_text = field(&kit.footer_text, "your org"),
    );

    Ok(html_response(page(
        "Dashboard",
        "Usage, history, keys and brand identity for your oghi account.",
        "",
        &body,
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app;
    use axum::body::Body;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    async fn session_state() -> (crate::AppState, String, crate::store::User, String) {
        let state = crate::test_support::test_state();
        let (user, key) = crate::test_support::maker_user_with_key(&state).await;
        let cookie = state.sessions.issue(&user.id, now_unix());
        (state, cookie, user, key)
    }

    /// TDD — M7: anonymous visitors are bounced to the OAuth flow.
    #[tokio::test]
    async fn anonymous_is_redirected_to_oauth() {
        let response = app(crate::test_support::test_state())
            .oneshot(
                axum::http::Request::builder()
                    .uri("/dashboard")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(
            response
                .headers()
                .get("location")
                .and_then(|value| value.to_str().ok()),
            Some("/auth/github?next=/dashboard")
        );
    }

    /// TDD — M7: the signed-in dashboard shows usage, history, keys and
    /// the brand kit form; renders logged through the API appear here.
    #[tokio::test]
    async fn signed_in_dashboard_renders_account_surfaces() {
        let (state, cookie, user, key) = session_state().await;
        // One user-scoped render in the history (through the API path).
        let body = serde_json::json!({
            "data": { "name": "acme" },
            "spec": { "template_id": "repo-classic" }
        });
        let state_clone = state.clone();
        let render_response = app(state_clone)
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
        assert_eq!(render_response.status(), StatusCode::OK);

        let response = app(state)
            .oneshot(
                axum::http::Request::builder()
                    .uri("/dashboard")
                    .header("cookie", format!("oghi_session={cookie}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let html = String::from_utf8(bytes.to_vec()).unwrap();
        assert!(html.contains("Dashboard"), "title");
        assert!(html.contains(&html_escape(&user.login)), "login shown");
        assert!(html.contains("Usage this month"));
        assert!(html.contains("304 revalidations"), "quota note");
        assert!(html.contains("repo-classic"), "history row present");
        assert!(html.contains("Brand Kit"));
        assert!(html.contains("Create key"));
        assert!(html.contains("Upgrade to Pro"), "maker tier CTA");
        // Palette picker (ADR-33): every named preset is selectable and the
        // "custom colors" escape hatch is present.
        assert!(html.contains("name=\"palette\""), "palette select present");
        for name in oghi_templates::palette::PALETTE_NAMES {
            assert!(
                html.contains(&format!(">{name}</option>")),
                "palette option {name}"
            );
        }
        assert!(html.contains("no preset (custom colors)"));
    }

    /// TDD — M7: usage counters surface the current-window values.
    #[tokio::test]
    async fn usage_gauges_show_counters() {
        let (state, cookie, user, _key) = session_state().await;
        state
            .quota
            .increment(
                &user.id,
                CounterKind::DynamicRenders,
                &current_window(now_unix()),
            )
            .await
            .unwrap();
        let response = app(state)
            .oneshot(
                axum::http::Request::builder()
                    .uri("/dashboard")
                    .header("cookie", format!("oghi_session={cookie}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let html = String::from_utf8(bytes.to_vec()).unwrap();
        assert!(html.contains("<td>1</td>"), "counter value rendered");
    }
}
