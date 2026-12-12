//! Web surfaces (SPEC §6.6, M5): landing, SEO permalinks and the playground.
//!
//! Server-rendered HTML from the same binary — the single-binary story is
//! the product's spine (ADR 23); the Next.js split remains a documented
//! migration path for the dashboard-heavy phase.
//!
//! Page bodies that depend on dynamic data (the permalink) are built by
//! **pure functions** so the full SEO contract is unit-tested offline — the
//! same pattern the registry adapters use for payload interpretation.

use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use std::fmt::Write as _;

use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

/// Builds the landing "Palettes" section (pure — offline-tested): one
/// swatch card per named identity preset, rendered from the same
/// `resolve_identity` source the cards use — the landing can never drift
/// from the render surface. Each card links into the playground with that
/// palette preselected (the shareable `?palette=` state).
#[must_use]
pub fn palettes_section() -> String {
    let mut cards = String::new();
    for name in oghi_templates::palette::PALETTE_NAMES {
        let Ok(identity) =
            oghi_templates::palette::resolve_identity(Some(name), None, None, "dark")
        else {
            continue;
        };
        let _ = write!(
            cards,
            r#"<a class="card palette" href="/playground?palette={name}">"
              r#"<span class="swatch" style="background:{accent}"></span>"
              r#"<span class="swatch" style="background:{accent2}"></span>"
              r#"<span class="badge">{name}</span></a>"#,
            name = html_escape(name),
            accent = html_escape(&identity.accent),
            accent2 = html_escape(&identity.accent2),
        );
    }
    format!(
        r#"<h2>Palettes</h2>
<p class="muted">Every card's colors derive from one identity — pick a preset or override any color by name (<code>?palette=ocean</code>, <code>?accent=%2322d3ee</code>).</p>
<div class="grid">{cards}</div>
"#
    )
}

/// Builds the landing "Styles" section (ADR-35, pure — offline-tested):
/// one card per chrome language, deep-linking into the playground with
/// that style preselected. Orthogonal to palettes: any style × any
/// palette composes, because styles only re-issue design tokens.
#[must_use]
pub fn styles_section() -> String {
    let descriptors = [
        (
            "graphite",
            "glass surfaces & light physics — the signature look",
        ),
        ("blueprint", "drafting grid, dashed frame, mono annotations"),
        ("editorial", "print spread — hairlines on bare paper"),
        ("terminal", "CRT scanlines, mono everywhere"),
    ];
    let mut cards = String::new();
    for (name, blurb) in descriptors {
        let _ = write!(
            cards,
            r#"<a class="card palette" href="/playground?style={name}">"
              r#"<span class="badge">{name}</span>"
              r#"<span class="muted">{blurb}</span></a>"#,
            name = html_escape(name),
            blurb = html_escape(blurb),
        );
    }
    format!(
        r#"<h2>Styles</h2>
<p class="muted">Palettes change the colors; styles change the whole chrome language — geometry, surfaces, decor, type voice (<code>?style=blueprint</code>). Any style × any palette composes coherently.</p>
<div class="grid">{cards}</div>
"#
    )
}

/// Builds the landing "Fonts" section (ADR-36, pure — offline-tested):
/// one card per bundled font pack, deep-linking into the playground with
/// that font preselected. Packs pair a sans with a coherent mono voice.
#[must_use]
pub fn fonts_section() -> String {
    let descriptors = [
        ("geist", "Vercel's signature sans — the default voice"),
        ("inter", "the developer-industry standard"),
        ("ibm-plex", "the enterprise voice, sans + mono"),
        ("space-grotesk", "geometric display, Space Mono partner"),
        ("jetbrains-mono", "full-mono coding voice"),
        ("geist-mono", "mono everywhere — the terminal voice"),
    ];
    let mut cards = String::new();
    for (name, blurb) in descriptors {
        let _ = write!(
            cards,
            r#"<a class="card palette" href="/playground?font={name}">"
              r#"<span class="badge">{name}</span>"
              r#"<span class="muted">{blurb}</span></a>"#,
            name = html_escape(name),
            blurb = html_escape(blurb),
        );
    }
    format!(
        r#"<h2>Fonts</h2>
<p class="muted">Font packs swap the typographic voice of every template — each pairs a sans with a mono cut for the same job (<code>?font=inter</code>). Free-form stacks load custom faces via <code>OGHI_FONTS_DIR</code>.</p>
<div class="grid">{cards}</div>
"#
    )
}

/// Shared page chrome (header + footer + base styles). No external assets:
/// CSP-friendly, offline-friendly, golden-page-stable.
pub(crate) fn page(title: &str, description: &str, head_extra: &str, body: &str) -> String {
    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title} — oghi</title>
<meta name="description" content="{description}">
<meta property="og:title" content="{title} — oghi">
<meta property="og:description" content="{description}">
<meta name="twitter:card" content="summary_large_image">
{head_extra}<style>
  :root {{ color-scheme: dark; }}
  * {{ box-sizing: border-box; margin: 0; }}
  body {{ background: #0d1117; color: #e6edf3; font-family: Geist, system-ui, sans-serif; line-height: 1.55; }}
  main {{ max-width: 960px; margin: 0 auto; padding: 48px 24px; }}
  header {{ display: flex; justify-content: space-between; align-items: center; padding: 16px 24px; border-bottom: 1px solid #21262d; }}
  header a {{ color: #e6edf3; text-decoration: none; font-weight: 600; }}
  header nav a {{ color: #8b949e; font-weight: 400; margin-left: 16px; }}
  header nav a:hover {{ color: #e6edf3; }}
  .logo b {{ color: #1f6feb; }}
  h1 {{ font-size: 44px; letter-spacing: -0.02em; margin: 16px 0 8px; }}
  h2 {{ font-size: 26px; margin: 40px 0 12px; }}
  p.lead {{ font-size: 20px; color: #8b949e; }}
  .cta {{ display: inline-block; background: #1f6feb; color: #fff; padding: 10px 22px; border-radius: 10px; text-decoration: none; font-weight: 600; margin: 12px 12px 0 0; }}
  .cta.ghost {{ background: transparent; border: 1px solid #30363d; color: #e6edf3; }}
  code, pre {{ font-family: ui-monospace, monospace; background: #161b22; border: 1px solid #30363d; border-radius: 8px; }}
  pre {{ padding: 14px; overflow-x: auto; font-size: 13px; margin: 10px 0; }}
  code {{ padding: 2px 6px; }}
  table {{ border-collapse: collapse; width: 100%; margin: 12px 0; }}
  th, td {{ border: 1px solid #30363d; padding: 10px 12px; text-align: left; font-size: 14px; }}
  th {{ background: #161b22; }}
  .grid {{ display: grid; grid-template-columns: repeat(auto-fill, minmax(200px, 1fr)); gap: 12px; }}
  .card {{ border: 1px solid #30363d; border-radius: 12px; padding: 16px; background: #161b22; }}
  a.card {{ display: flex; align-items: center; gap: 8px; text-decoration: none; }}
  a.card:hover {{ border-color: #1f6feb; }}
  .swatch {{ width: 18px; height: 18px; border-radius: 6px; display: inline-block; }}
  .badge {{ background: #1f6feb; border-radius: 999px; padding: 3px 12px; font-size: 13px; font-weight: 600; }}
  .muted {{ color: #8b949e; }}
  footer {{ border-top: 1px solid #21262d; margin-top: 64px; padding: 20px 24px; color: #8b949e; font-size: 14px; display: flex; justify-content: space-between; }}
  form label {{ display: block; margin: 12px 0 4px; color: #8b949e; font-size: 14px; }}
  form select, form input, form button {{ width: 100%; padding: 9px 12px; background: #0d1117; color: #e6edf3; border: 1px solid #30363d; border-radius: 8px; font-size: 15px; }}
  form button {{ background: #1f6feb; border: none; font-weight: 600; cursor: pointer; margin-top: 16px; }}
  #preview {{ margin-top: 24px; border: 1px solid #30363d; border-radius: 12px; width: 100%; }}
</style>
</head>
<body>
<header>
  <a class="logo" href="/"><b>oghi</b> — set up once, up to date forever</a>
  <nav>
    <a href="/playground">Playground</a>
    <a href="/v1/templates">Templates</a>
    <a href="https://oghi.dev/pricing">Pricing</a>
    <a href="/auth/github">Sign in</a>
  </nav>
</header>
<main>{body}</main>
<footer>
  <span>oghi — Open Graph Hub Images</span>
  <span><a style="color:inherit" href="/health">status</a></span>
</footer>
</body>
</html>"#,
        title = html_escape(title),
        description = html_escape(description),
        head_extra = head_extra,
        body = body,
    )
}

/// Minimal HTML escaping for interpolated user data.
pub(crate) fn html_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub(crate) fn html_response(body: String) -> Response {
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "text/html; charset=utf-8".to_owned())],
        body,
    )
        .into_response()
}

/// `GET /` — landing: positioning, live sample card, template highlights,
/// pricing ladder. The hero card is rendered through the local image path
/// (cache-friendly, honest product demo).
pub async fn landing() -> Response {
    let mut templates = String::new();
    for id in oghi_templates::ids() {
        let Ok(template) = oghi_templates::load(id) else {
            continue;
        };
        let _ = write!(
            templates,
            r#"<div class="card"><span class="badge">{}</span><p style="color:#8b949e;margin-top:8px;font-size:14px">{}</p></div>"#,
            html_escape(&template.id),
            html_escape(&template.meta.description),
        );
    }
    let mut pricing = String::new();
    for (name, price, blurb) in [
        (
            "Free",
            "$0",
            "30 renders/mo · 2 animation presets · watermark",
        ),
        ("Maker", "$3", "1 000 renders · 3 presets · CLI + Action"),
        (
            "Pro",
            "$7",
            "25 000 renders · all 6 presets · everything unlocked",
        ),
        ("Enterprise", "from $1k/yr", "self-hosted, unlimited"),
    ] {
        let _ = write!(
            pricing,
            r#"<tr><td><b>{name}</b></td><td>{price}</td><td style="color:#8b949e">{blurb}</td></tr>"#
        );
    }
    let body = format!(
        r#"
<h1>Every repo card.<br>Always up to date.</h1>
<p class="lead">oghi generates your Open Graph images and README banners — static <em>and</em> animated — from live registry data. One URL, zero maintenance.</p>
<a class="cta" href="/playground">Try the playground</a>
<a class="cta ghost" href="/v1/templates">Browse 12 templates</a>
<pre>&lt;picture&gt;
  &lt;source media="(prefers-color-scheme: dark)"
          srcset="https://img.oghi.dev/gh/owner/repo.webp?animation=entrance-rise"&gt;
  &lt;img src="https://img.oghi.dev/gh/owner/repo.png" alt="repo"&gt;
&lt;/picture&gt;</pre>
<h2>Templates</h2>
<div class="grid">{templates}</div>
{palettes}
{styles}
{fonts}
<h2>Pricing</h2>
<table>
<tr><th>Tier</th><th>Price</th><th>What you get</th></tr>
{pricing}
</table>
"#,
        templates = templates,
        palettes = palettes_section(),
        styles = styles_section(),
        fonts = fonts_section(),
    );
    html_response(page(
        "Open Graph images for GitHub projects, static and animated",
        "oghi renders social previews and README banners from live registry data.",
        "",
        &body,
    ))
}

/// `GET /playground` — live form → `POST /v1/render/preview`; the config is
/// the query string, so playground states are shareable links.
#[allow(clippy::too_many_lines)] // one form builder: selects for template/theme/palette/animation share the same option-loop shape
pub async fn playground(
    Query(params): Query<std::collections::BTreeMap<String, String>>,
) -> Response {
    let pick = |key: &str, default: &str| {
        params
            .get(key)
            .cloned()
            .unwrap_or_else(|| default.to_owned())
    };
    let template = html_escape(&pick("template", "repo-classic"));
    let theme = pick("theme", "dark");
    let animation = pick("animation", "");
    let palette = pick("palette", "");
    let style = pick("style", "");
    let font = pick("font", "");
    let name = html_escape(&pick("name", "takumi"));
    let description = html_escape(&pick(
        "description",
        "A Rust rendering engine for OG images",
    ));
    let theme_dark_selected = if theme == "dark" { " selected" } else { "" };
    let theme_light_selected = if theme == "light" { " selected" } else { "" };
    let mut options = String::new();
    for id in oghi_templates::ids() {
        let selected = if id == template { " selected" } else { "" };
        let _ = write!(options, r#"<option value="{id}"{selected}>{id}</option>"#);
    }
    let mut palette_options = String::new();
    {
        let selected = if palette.is_empty() { " selected" } else { "" };
        let _ = write!(
            palette_options,
            r#"<option value=""{selected}>brand default (cobalt)</option>"#
        );
    }
    for name in oghi_templates::palette::PALETTE_NAMES {
        let selected = if *name == palette { " selected" } else { "" };
        let _ = write!(
            palette_options,
            r#"<option value="{name}"{selected}>{name}</option>"#
        );
    }
    let mut style_options = String::new();
    {
        let selected = if style.is_empty() { " selected" } else { "" };
        let _ = write!(
            style_options,
            r#"<option value=""{selected}>brand default (graphite)</option>"#
        );
    }
    for name in oghi_templates::style::STYLE_NAMES {
        let selected = if *name == style { " selected" } else { "" };
        let _ = write!(
            style_options,
            r#"<option value="{name}"{selected}>{name}</option>"#
        );
    }
    let mut font_options = String::new();
    {
        let selected = if font.is_empty() { " selected" } else { "" };
        let _ = write!(
            font_options,
            r#"<option value=""{selected}>brand default (geist)</option>"#
        );
    }
    for name in oghi_templates::typography::FONT_NAMES {
        let selected = if *name == font { " selected" } else { "" };
        let _ = write!(
            font_options,
            r#"<option value="{name}"{selected}>{name}</option>"#
        );
    }
    let mut animations = String::new();
    for preset in [
        "",
        "entrance-rise",
        "count-up",
        "shimmer",
        "gradient-spin",
        "carousel",
        "terminal-type",
    ] {
        let selected = if preset == animation { " selected" } else { "" };
        let label = if preset.is_empty() { "static" } else { preset };
        let _ = write!(
            animations,
            r#"<option value="{preset}"{selected}>{label}</option>"#
        );
    }
    let body = format!(
        r#"
<h1>Playground</h1>
<p class="lead">Configure a card, hit render, copy the URL — the query string <em>is</em> the config.</p>
<form id="form" onsubmit="return render(this)">
  <label>Template</label><select name="template">{options}</select>
  <label>Theme</label><select name="theme">
    <option value="dark"{theme_dark_selected}>dark</option>
    <option value="light"{theme_light_selected}>light</option>
  </select>
  <label>Palette</label><select name="palette">{palette_options}</select>
  <label>Style</label><select name="style">{style_options}</select>
  <label>Font</label><select name="font">{font_options}</select>
  <label>Animation</label><select name="animation">{animations}</select>
  <label>Project name</label><input name="name" value="{name}">
  <label>Description</label><input name="description" value="{description}">
  <button type="submit">Render preview</button>
</form>
<img id="preview" alt="preview" src="">
<script>
async function render(form) {{
  const params = new URLSearchParams({{ template: form.template.value, theme: form.theme.value,
    palette: form.palette.value, style: form.style.value, font: form.font.value,
    animation: form.animation.value, name: form.name.value, description: form.description.value }});
  if (!params.get("palette")) params.delete("palette");
  if (!params.get("style")) params.delete("style");
  if (!params.get("font")) params.delete("font");
  history.replaceState(null, "", "/playground?" + params);
  const overrides = {{}};
  if (form.palette.value) overrides.palette = form.palette.value;
  if (form.style.value) overrides.style = form.style.value;
  if (form.font.value) overrides.font = form.font.value;
  const response = await fetch("/v1/render/preview", {{
    method: "POST",
    headers: {{"content-type": "application/json"}},
    body: JSON.stringify({{ data: {{ name: form.name.value, description: form.description.value }},
      spec: {{ template_id: form.template.value, theme: form.theme.value,
        animation: form.animation.value || null,
        palette_overrides: overrides,
        format: form.animation.value ? {{ kind: "animated", value: "animated_webp" }} : {{ kind: "static", value: "png" }} }} }} }})
  }});
  const blob = await response.blob();
  document.getElementById("preview").src = URL.createObjectURL(blob);
  return false;
}}
</script>
"#
    );
    html_response(page(
        "Playground",
        "Configure and preview oghi cards live.",
        "",
        &body,
    ))
}

/// Builds the permalink page body (pure — offline-tested).
///
/// Includes the live card, every format URL, copy-paste snippets and the
/// registry-visible audit badge (SPEC §6.6 / §9). `base_url` must be
/// absolute (og:image crawlers require it).
#[must_use]
pub fn permalink_body(
    owner: &str,
    repo: &str,
    project: &oghi_core::ProjectData,
    base_url: &str,
) -> String {
    // One escaping pass up front: the values appear both in URLs (attribute
    // context — `&` must be `&amp;`) and in text nodes.
    let (owner, repo) = (html_escape(owner), html_escape(repo));
    let description = html_escape(
        &project
            .description
            .clone()
            .unwrap_or_else(|| format!("{owner}/{repo} live social cards")),
    );
    let base = format!("/gh/{owner}/{repo}");
    let image_url = format!("{base}.png?template=repo-classic");
    let mut formats = String::new();
    for ext in ["png", "jpg", "webp", "svg", "gif", "apng"] {
        let _ = write!(formats, r"<code>{base}.{ext}</code>");
    }
    let snippet = format!(
        r#"&lt;picture&gt;
  &lt;source media="(prefers-color-scheme: dark)"
          srcset="{base}.webp?template=repo-gradient&amp;theme=dark&amp;animation=entrance-rise"&gt;
  &lt;img src="{base}.png?template=repo-gradient&amp;theme=light" alt="{repo}"&gt;
&lt;/picture&gt;"#
    );
    let audit = oghi_core::run_audit(&oghi_core::AuditInput::from_project(project));
    let score = audit.score;
    let stars_suffix = project
        .stars
        .map(|stars| format!(" · {stars} stars"))
        .unwrap_or_default();
    format!(
        r#"
<h1>{owner}/{repo}{stars_suffix}</h1>
<p class="lead">{description}</p>
<p><span class="badge">audit {score}/100</span> <span class="muted">full report: <code>GET {base_url}/v1/audit/{owner}/{repo}</code></span></p>
<img src="{image_url}" alt="{repo} social card" style="width:100%;border:1px solid #30363d;border-radius:12px;margin:16px 0">
<h2>All formats</h2>
<div class="grid">{formats}</div>
<h2>README snippet</h2>
<pre>{snippet}</pre>
<a class="cta" href="/playground?template=repo-classic&amp;name={repo}">Customize in the playground</a>
"#
    )
}

/// Head extras the permalink page needs for crawlers (pure — offline-tested).
#[must_use]
pub fn permalink_head(owner: &str, repo: &str, base_url: &str) -> String {
    let image = format!("{base_url}/gh/{owner}/{repo}.png?template=repo-classic");
    let image = html_escape(&image);
    let base_url = html_escape(base_url);
    let owner = html_escape(owner);
    let repo = html_escape(repo);
    format!(
        r#"<link rel="canonical" href="{base_url}/{owner}/{repo}">
<meta property="og:type" content="website">
<meta property="og:url" content="{base_url}/{owner}/{repo}">
<meta property="og:image" content="{image}">
<meta property="og:image:width" content="1200">
<meta property="og:image:height" content="630">
<meta name="twitter:image" content="{image}">
"#
    )
}

/// `GET /{owner}/{repo}` — the SEO permalink (SPEC §6.6): og meta pointing
/// at the absolute live URL, every format, copy-paste snippets and the live
/// audit badge (registry-visible checks only).
pub async fn permalink(
    State(state): State<AppState>,
    Path((owner, repo)): Path<(String, String)>,
) -> ApiResult<Response> {
    let source = oghi_core::SourceId::new(oghi_core::SourceKind::Github, format!("{owner}/{repo}"));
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
    let base_url = state.config.public_url.trim_end_matches('/');
    let head = permalink_head(&owner, &repo, base_url);
    let body = permalink_body(&owner, &repo, &served.data, base_url);
    Ok(html_response(page(
        &format!("{owner}/{repo} — live social cards"),
        &served
            .data
            .description
            .clone()
            .unwrap_or_else(|| format!("Live social cards for {owner}/{repo}")),
        &head,
        &body,
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use oghi_core::ProjectData;

    fn sample_project() -> ProjectData {
        let mut project = ProjectData::new("takumi");
        project.description = Some("Render OG images fast".to_owned());
        project.stars = Some(3100);
        project
    }

    /// TDD — palette switcher: the landing section lists every named
    /// preset with its real identity-derived swatch colors and a deep link
    /// into the playground (the shareable `?palette=` state).
    #[test]
    fn palettes_section_lists_every_preset() {
        let section = palettes_section();
        for name in oghi_templates::palette::PALETTE_NAMES {
            assert!(
                section.contains(&format!("/playground?palette={name}")),
                "{name}"
            );
            assert!(
                section.contains(&format!("<span class=\"badge\">{name}</span>")),
                "{name}"
            );
        }
        // The swatches come from resolve_identity itself (single source of
        // truth): the cobalt dark accent appears as a literal background.
        let identity =
            oghi_templates::palette::resolve_identity(Some("cobalt"), None, None, "dark")
                .expect("cobalt resolves");
        assert!(section.contains(&identity.accent), "cobalt swatch hex");
        // The customization escape hatches are advertised.
        assert!(section.contains("?palette=ocean"), "palette param hint");
        assert!(section.contains("?accent="), "accent param hint");
    }

    /// TDD — font switcher (ADR-36): the landing section lists every
    /// bundled font pack and deep-links the playground per pack.
    #[test]
    fn fonts_section_lists_every_preset() {
        let section = fonts_section();
        for name in oghi_templates::typography::FONT_NAMES {
            assert!(
                section.contains(&format!("/playground?font={name}")),
                "fonts section missing deep link for {name}"
            );
        }
        assert!(section.contains("?font=inter"), "font param hint");
    }

    /// TDD — style switcher (ADR-35): the landing section lists every
    /// bundled chrome language with its descriptor and a deep link into
    /// the playground (the shareable `?style=` state).
    #[test]
    fn styles_section_lists_every_preset() {
        let section = styles_section();
        for name in oghi_templates::style::STYLE_NAMES {
            assert!(
                section.contains(&format!("/playground?style={name}")),
                "{name}"
            );
            assert!(
                section.contains(&format!("<span class=\"badge\">{name}</span>")),
                "{name}"
            );
        }
        assert!(section.contains("?style=blueprint"), "style param hint");
        assert!(section.contains("scanlines"), "terminal descriptor");
        assert!(section.contains("drafting grid"), "blueprint descriptor");
    }

    /// TDD — M5: the permalink body carries the SEO contract: live card,
    /// every format URL, the README snippet and the audit badge.
    #[test]
    fn permalink_body_has_seo_contract() {
        let body = permalink_body("acme", "rocket", &sample_project(), "https://oghi.dev");
        assert!(body.contains("acme/rocket"), "owner/repo title");
        assert!(
            body.contains("3,100 stars") || body.contains("3100 stars"),
            "{body}"
        );
        assert!(body.contains("audit "), "audit badge");
        assert!(body.contains("/gh/acme/rocket.png"), "card image");
        for ext in ["png", "jpg", "webp", "svg", "gif", "apng"] {
            assert!(body.contains(&format!("/gh/acme/rocket.{ext}")), "{ext}");
        }
        assert!(body.contains("prefers-color-scheme"), "picture snippet");
        assert!(body.contains("/v1/audit/acme/rocket"), "audit report link");
    }

    /// TDD — M5: og:image must be the ABSOLUTE live URL (crawler contract).
    #[test]
    fn permalink_head_uses_absolute_og_image() {
        let head = permalink_head("acme", "rocket", "https://oghi.dev");
        assert!(
            head.contains(r#"property="og:image" content="https://oghi.dev/gh/acme/rocket.png"#)
        );
        assert!(head.contains(r#"rel="canonical" href="https://oghi.dev/acme/rocket""#));
        assert!(head.contains("twitter:image"));
        assert!(head.contains("og:image:width"));
    }

    /// TDD — M5: user-controlled data is escaped (owner/repo/description).
    #[test]
    fn permalink_escapes_user_data() {
        let mut project = sample_project();
        project.description = Some("<script>alert(1)</script>".to_owned());
        let body = permalink_body("a<b>", "c&d", &project, "https://oghi.dev");
        assert!(!body.contains("<script>"), "description escaped");
        assert!(body.contains("a&lt;b&gt;/c&amp;d"), "path escaped");

        let head = permalink_head("a<b>", "c&d", "https://oghi.dev");
        assert!(!head.contains("<script>"), "head escaped");
    }

    /// TDD — M5: projects without description fall back to a generated one.
    #[test]
    fn permalink_description_fallback() {
        let project = ProjectData::new("rocket");
        let body = permalink_body("acme", "rocket", &project, "https://oghi.dev");
        assert!(body.contains("acme/rocket live social cards"));
    }
}
