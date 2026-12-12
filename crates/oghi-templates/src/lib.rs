//! Bundled template gallery and the shared render-context builder.
//!
//! A template is a self-contained folder under `src/templates/<id>/`
//! (embedded at compile time via [`include_dir`]):
//!
//! ```text
//! templates/repo-classic/
//! ├── template.html   # HTML + `MiniJinja`; Tailwind v4 utilities via tw=""
//! └── oghi.toml       # metadata: name, description, supported animations…
//! ```
//!
//! Templates read exactly four root variables — `project`, `brand`, `theme`
//! and `meta` — produced by [`build_context`] from domain types. This is the
//! contract that lets one template serve every registry (SPEC §6.4).

use include_dir::{Dir, include_dir};
use minijinja::Environment;
use oghi_core::{
    AnimationPreset, BrandKit, CoreError, ProjectData, RenderSpec, ResolvedTheme, Result,
    canonicalize_hex_color,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Embedded gallery (compile-time).
static GALLERY: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/src/templates");

/// Shared test fixtures (crate-internal contract, hidden from public docs).
#[doc(hidden)]
pub mod fixtures;

/// Named palette presets + the derived-identity resolver (ADR-33).
pub mod palette;

/// Brand icon system (ADR-34): Simple Icons logos via `icondata_si`, with
/// theme-aware contrast. Exposes the `icon_svg` MiniJinja global.
pub mod icons;

/// Named style presets — the chrome/art-direction layer (ADR-35).
pub mod style;

/// Named font packs (ADR-36): the typographic voice layer.
pub mod typography;

/// Directory name holding the shared component library (macros, preset CSS).
/// Hidden from [`ids`] and never renderable as a template itself.
const SHARED_DIR: &str = "_shared";

/// Ids of every bundled template, sorted for stable listing (API/gallery).
#[must_use]
pub fn ids() -> Vec<&'static str> {
    let mut ids: Vec<&'static str> = GALLERY
        .dirs()
        .filter_map(|d| d.path().file_name()?.to_str())
        .filter(|name| *name != "partials" && *name != SHARED_DIR)
        .collect();
    ids.sort_unstable();
    ids
}

/// Metadata parsed from a template's `oghi.toml`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct TemplateMeta {
    /// Human-readable display name.
    pub name: String,
    /// One-line description for the gallery.
    pub description: String,
    /// Animation presets this template supports (`kebab-case` names).
    #[serde(default)]
    pub animations: Vec<String>,
    /// Dimension presets this template was designed for.
    #[serde(default)]
    pub presets: Vec<String>,
    /// Fonts the template expects (resolved against the bundled set).
    #[serde(default)]
    pub fonts: Vec<String>,
}

/// A loaded template: metadata + raw HTML source.
#[derive(Debug, Clone, PartialEq)]
pub struct Template {
    /// Template id (folder name), e.g. `repo-classic`.
    pub id: String,
    /// Parsed `oghi.toml`.
    pub meta: TemplateMeta,
    /// Raw HTML source (`MiniJinja` syntax).
    pub html: String,
    /// Origin directory for disk-loaded templates (`oghi watch`): `_shared/`
    /// partials resolve there first, then fall back to the bundled gallery.
    /// `None` for templates from the embedded gallery.
    pub source_dir: Option<std::path::PathBuf>,
}

/// Loads a template by id.
///
/// # Errors
/// Returns [`CoreError::UnknownTemplate`] when the id is not in the gallery,
/// and [`CoreError::RenderFailure`] when `oghi.toml` cannot be parsed.
pub fn load(id: &str) -> Result<Template> {
    // NOTE: include_dir! embeds `src/templates` as the *root*, and nested
    // `Dir::get_file` calls do not resolve relative paths — always resolve
    // files from the root gallery with `<id>/<file>` paths.
    if id == SHARED_DIR || GALLERY.get_dir(id).is_none() {
        return Err(CoreError::UnknownTemplate(id.to_owned()));
    }
    let file_str = |name: &str| {
        GALLERY
            .get_file(format!("{id}/{name}").as_str())
            .ok_or_else(|| CoreError::RenderFailure(format!("template `{id}` misses {name}")))
    };
    let html = file_str("template.html")?
        .contents_utf8()
        .ok_or_else(|| CoreError::RenderFailure(format!("template `{id}` is not UTF-8")))?
        .to_owned();
    let meta_raw = file_str("oghi.toml")?
        .contents_utf8()
        .ok_or_else(|| CoreError::RenderFailure(format!("template `{id}` meta is not UTF-8")))?;
    let meta: TemplateMeta = toml::from_str(meta_raw)
        .map_err(|err| CoreError::RenderFailure(format!("template `{id}` meta: {err}")))?;
    Ok(Template {
        id: id.to_owned(),
        meta,
        html,
        source_dir: None,
    })
}

/// Loads a template from a **filesystem directory** (`template.html` +
/// `oghi.toml`) instead of the embedded gallery.
///
/// This is the `oghi watch` entry point: template authors edit files on
/// disk and every save re-renders (SPEC §6.6). The id becomes the folder
/// name; overrides the bundled template of the same id for that render.
///
/// # Errors
/// Returns [`CoreError::UnknownTemplate`] when the directory is missing,
/// [`CoreError::RenderFailure`] when files are unreadable, non-UTF-8 or
/// `oghi.toml` cannot be parsed.
pub fn load_from_dir(path: &std::path::Path) -> Result<Template> {
    if !path.is_dir() {
        return Err(CoreError::UnknownTemplate(path.display().to_string()));
    }
    let id = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| {
            CoreError::RenderFailure(format!(
                "template directory `{}` has no valid UTF-8 name",
                path.display()
            ))
        })?
        .to_owned();

    let read = |name: &str| -> Result<String> {
        std::fs::read_to_string(path.join(name)).map_err(|err| {
            CoreError::RenderFailure(format!("template `{id}` misses {name}: {err}"))
        })
    };
    let html = read("template.html")?;
    let meta_raw = read("oghi.toml")?;
    let meta: TemplateMeta = toml::from_str(&meta_raw)
        .map_err(|err| CoreError::RenderFailure(format!("template `{id}` meta: {err}")))?;
    Ok(Template {
        id,
        meta,
        html,
        source_dir: Some(path.to_path_buf()),
    })
}

/// Everything a template needs, already resolved (no `Auto` theme left).
#[derive(Debug, Clone, Copy)]
pub struct RenderContext<'a> {
    /// Normalized registry data.
    pub project: &'a ProjectData,
    /// Brand identity (may be empty).
    pub brand: &'a BrandKit,
    /// Palette overrides merged over `brand` (validated hex, SPEC §6.5).
    pub palette_overrides: &'a BTreeMap<String, String>,
    /// Concrete palette to use.
    pub theme: ResolvedTheme,
    /// Effective `(width, height)` in pixels.
    pub dimensions: (u32, u32),
    /// Whether the free-tier watermark badge must be rendered (SPEC §6.3).
    pub watermark: bool,
    /// Animation preset driving `@keyframes`, when rendering animated output.
    pub animation: Option<AnimationPreset>,
}

/// Template-facing view of the context (the `meta` root variable).
#[derive(Debug, Clone, Serialize)]
struct MetaView {
    width: u32,
    height: u32,
    theme: &'static str,
    watermark: bool,
    animation: Option<String>,
}

/// Builds the `brand` view: the [`BrandKit`] serialized, then palette
/// overrides applied on top. Overrides may target known kit fields
/// (`primary`, `accent`, `background`, `text`, `font`, `logo_url`,
/// `footer_text`, `corner_style`) or introduce custom keys for templates
/// that opt in. Color values must be valid hex (canonicalized `#rrggbb`).
///
/// # Errors
/// Returns [`CoreError::InvalidHexColor`] when an override value is not a
/// valid hex color (checked eagerly: bad palettes fail before rendering).
pub fn build_brand_view(
    brand: &BrandKit,
    overrides: &BTreeMap<String, String>,
) -> Result<serde_json::Value> {
    let Ok(serde_json::Value::Object(mut view)) = serde_json::to_value(brand) else {
        return Err(CoreError::RenderFailure(
            "brand kit serialization produced a non-object".to_owned(),
        ));
    };
    // Palette names are validated eagerly (ADR-33) so unknown presets fail
    // with the `invalid_palette` code before any template work happens —
    // the `identity` global would only surface a generic render failure.
    let kit_palette = view.get("palette").and_then(serde_json::Value::as_str);
    if let Some(name) = kit_palette {
        if !palette::PALETTE_NAMES.contains(&name) {
            return Err(CoreError::InvalidPalette {
                palette: name.to_owned(),
                valid: palette::PALETTE_NAMES.join(", "),
            });
        }
    }
    // Style names validate eagerly too (ADR-35) — same fail-before-render
    // contract as palettes.
    let kit_style = view.get("style").and_then(serde_json::Value::as_str);
    if let Some(name) = kit_style {
        if !style::STYLE_NAMES.contains(&name) {
            return Err(CoreError::InvalidStyle {
                style: name.to_owned(),
                valid: style::STYLE_NAMES.join(", "),
            });
        }
    }
    // Font values validate eagerly (ADR-36): bundled pack names pass,
    // free-form stacks are character-allowlisted (unsafe CSS fails here,
    // before any template work).
    let kit_font = view.get("font").and_then(serde_json::Value::as_str);
    if let Some(stack) = kit_font {
        typography::validate_font(stack)?;
    }
    for (key, value) in overrides {
        // Color-ish keys are validated and canonicalized; non-color keys
        // (font family, footer text, custom template keys) pass through.
        let is_color_key = matches!(key.as_str(), "primary" | "accent" | "background" | "text");
        let value = if key == "palette" {
            if !palette::PALETTE_NAMES.contains(&value.as_str()) {
                return Err(CoreError::InvalidPalette {
                    palette: value.clone(),
                    valid: palette::PALETTE_NAMES.join(", "),
                });
            }
            serde_json::Value::String(value.clone())
        } else if key == "style" {
            if !style::STYLE_NAMES.contains(&value.as_str()) {
                return Err(CoreError::InvalidStyle {
                    style: value.clone(),
                    valid: style::STYLE_NAMES.join(", "),
                });
            }
            serde_json::Value::String(value.clone())
        } else if key == "font" {
            serde_json::Value::String(typography::validate_font(value)?)
        } else if is_color_key {
            serde_json::Value::String(canonicalize_hex_color(value)?)
        } else {
            serde_json::Value::String(value.clone())
        };
        view.insert(key.clone(), value);
    }
    Ok(serde_json::Value::Object(view))
}

/// Builds the `MiniJinja` root context: `project`, `brand`, `theme`, `meta`.
///
/// # Errors
/// Propagates [`build_brand_view`] hex validation failures.
pub fn build_context(ctx: &RenderContext<'_>) -> Result<serde_json::Value> {
    let brand = build_brand_view(ctx.brand, ctx.palette_overrides)?;
    Ok(serde_json::json!({
        "project": ctx.project,
        "brand": brand,
        "theme": ctx.theme.as_str(),
        // `dark` — the truthiness flag every template's decor tuning reads
        // (`opacity=… if dark else …`). It was historically MISSING from the
        // context: MiniJinja's default undefined is falsy in conditions, so
        // every `if dark` silently took the light branch on dark canvases.
        // ADR-34's theme-aware icon contrast also consumes it.
        "dark": ctx.theme.as_str() == "dark",
        "meta": MetaView {
            width: ctx.dimensions.0,
            height: ctx.dimensions.1,
            theme: ctx.theme.as_str(),
            watermark: ctx.watermark,
            animation: ctx.animation.map(|a| a.as_str().to_owned()),
        },
    }))
}

/// Renders a template to final HTML with the given context.
///
/// The environment carries:
/// - the template itself;
/// - a restricted loader exposing the shared component library
///   (`_shared/macros.html`, `_shared/presets.css`);
/// - the reusable filters every template may use
///   ([`filter_compact_number`], [`filter_monogram_colors`],
///   [`filter_truncate`]).
///
/// One-shot environment on purpose: templates are user-facing content and the
/// renderer is called at most once per template per request.
///
/// # Errors
/// Returns [`CoreError::RenderFailure`] when `MiniJinja` fails (syntax or
/// runtime error inside the template).
pub fn render_html(template: &Template, ctx: &RenderContext<'_>) -> Result<String> {
    render_html_from(template, None, ctx)
}

/// Like [`render_html`] but resolves `_shared/` partials against `dir` first
/// (the `oghi watch` path: authors can iterate on shared components locally).
///
/// # Errors
/// Propagates [`render_html`] errors.
pub fn render_html_from(
    template: &Template,
    dir: Option<&std::path::Path>,
    ctx: &RenderContext<'_>,
) -> Result<String> {
    let dir = dir.or(template.source_dir.as_deref());
    let mut env = Environment::new();
    env.add_template(&template.id, &template.html)
        .map_err(|err| {
            CoreError::RenderFailure(format!("template `{}` syntax: {err}", template.id))
        })?;

    // Restricted loader: only `_shared/<path>` names resolve, from the local
    // template folder when one is given, else from the embedded gallery.
    let root = dir.map(std::path::Path::to_path_buf);
    env.set_loader(move |name| {
        let Some(rest) = name.strip_prefix(&format!("{SHARED_DIR}/")) else {
            return Ok(None);
        };
        if rest.contains("..") {
            return Ok(None);
        }
        if let Some(root) = &root {
            let path = root.join(SHARED_DIR).join(rest);
            if let Ok(body) = std::fs::read_to_string(&path) {
                return Ok(Some(body));
            }
        }
        match GALLERY.get_file(format!("{SHARED_DIR}/{rest}").as_str()) {
            Some(file) => Ok(file.contents_utf8().map(str::to_owned)),
            None => Ok(None),
        }
    });
    apply_builtin_filters(&mut env);
    palette::apply_design_globals(&mut env);
    style::apply_style_globals(&mut env);
    typography::apply_font_globals(&mut env);
    icons::apply_icon_globals(&mut env);
    // ADR-38: FUNDING.yml platform labels (pure fn — no context needed).
    env.add_global(
        "funding_label",
        minijinja::Value::from_function(|platform: String| oghi_core::funding_label(&platform)),
    );

    let tmpl = env
        .get_template(&template.id)
        .map_err(|err| CoreError::RenderFailure(err.to_string()))?;
    let context = build_context(ctx)?;
    tmpl.render(minijinja::Value::from_serialize(context))
        .map_err(|err| {
            CoreError::RenderFailure(format!("template `{}` render: {err}", template.id))
        })
}

/// Registers the shared component filters on any environment — public so the
/// API layer (M4+ playground) can expose identical semantics to user HTML.
pub fn apply_builtin_filters(env: &mut Environment<'_>) {
    env.add_filter("compact_number", filter_compact_number);
    env.add_filter("monogram_colors", filter_monogram_colors);
    env.add_filter("truncate", filter_truncate);
    env.add_filter("rgba", filter_rgba);
    env.add_filter("mix", filter_mix);
    env.add_filter("on_color", filter_on_color);
}

/// `compact_number` — human format for big counts: `3100 -> 3.1K`,
/// `1_234_567 -> 1.2M`, `999 -> 999`. Shared by every stats-bearing template.
#[allow(clippy::needless_pass_by_value)] // minijinja filter signature requires owned values
fn filter_compact_number(value: minijinja::Value) -> String {
    let Some(n) = value.as_i64() else {
        return value.to_string();
    };
    let (divisor, suffix) = if n.abs() >= 1_000_000 {
        (1_000_000.0_f64, "M")
    } else if n.abs() >= 1_000 {
        (1_000.0, "K")
    } else {
        return n.to_string();
    };
    // One decimal, trailing `.0` trimmed (float equality tricks are not
    // stable: `3.1 * 10.0` rounds back to exactly `31.0`). `i64 -> f64`
    // rounding is acceptable for display counts by definition.
    #[allow(clippy::cast_precision_loss)]
    let scaled = n as f64 / divisor;
    let mut text = format!("{scaled:.1}");
    if text.ends_with(".0") {
        text.truncate(text.len() - 2);
    }
    format!("{text}{suffix}")
}

/// `truncate` — clips a string to `max` characters, appending an ellipsis
/// when a cut happened (`minijinja` ships no such filter — ADR M1 finding).
#[allow(clippy::needless_pass_by_value)] // minijinja filter signature requires owned values
fn filter_truncate(value: String, max: i64) -> String {
    #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
    let max = max.max(1) as usize;
    if value.chars().count() <= max {
        return value;
    }
    if max == 1 {
        return value.chars().take(1).collect();
    }
    let mut out: String = value.chars().take(max - 1).collect();
    out.push('…');
    out
}

/// `rgba` — alpha-derived CSS color from a hex (`#0d1117`, 0.08) →
/// `rgba(13, 17, 23, 0.080)`. The glass-panel primitive: hairlines, washes
/// and glows all derive from one brand/canvas hex. Accepts `#rgb` and
/// `#rrggbb`; any other input passes through unchanged (defensive — a bad
/// brand color must never fail a render). Alpha clamps to `0.0..=1.0`.
#[allow(clippy::needless_pass_by_value)] // minijinja filter signature requires owned values
fn filter_rgba(value: String, alpha: f64) -> String {
    let Some((r, g, b)) = parse_hex_rgb(&value) else {
        return value;
    };
    let a = alpha.clamp(0.0, 1.0);
    format!("rgba({r}, {g}, {b}, {a:.3})")
}

/// `mix` — linear blend of two hex colors (`a | mix(b, t)`: `t = 0` keeps
/// `a`, `t = 1` keeps `b`). Derived tones without a color library: lifted
/// borders (`fg | mix(bg, 0.1)`), soft text, tint washes. Invalid first
/// color passes through; the ratio clamps to `0.0..=1.0`.
#[allow(clippy::needless_pass_by_value)] // minijinja filter signature requires owned values
fn filter_mix(value: String, other: String, ratio: f64) -> String {
    let (Some((r1, g1, b1)), Some((r2, g2, b2))) = (parse_hex_rgb(&value), parse_hex_rgb(&other))
    else {
        return value;
    };
    let t = ratio.clamp(0.0, 1.0);
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    let channel = |from: u8, to: u8| -> String {
        let blended = f64::from(from) * (1.0 - t) + f64::from(to) * t;
        format!("{:02x}", blended.round() as u8)
    };
    format!("#{}{}{}", channel(r1, r2), channel(g1, g2), channel(b1, b2))
}

/// `on_color` — readable text color for a background by Rec.601 luma
/// (`#1f6feb | on_color` → white, `#facc15 | on_color` → near-black).
/// Contrast safety for brand-colored chips the templates cannot pre-check.
/// Invalid input defaults to white (most chip surfaces are saturated).
#[allow(clippy::needless_pass_by_value)] // minijinja filter signature requires owned values
fn filter_on_color(value: String) -> String {
    const DARK_TEXT: &str = "#0d1117";
    const LIGHT_TEXT: &str = "#ffffff";
    let Some((r, g, b)) = parse_hex_rgb(&value) else {
        return LIGHT_TEXT.to_owned();
    };
    #[allow(clippy::cast_precision_loss)]
    let luma = (0.299 * f64::from(r) + 0.587 * f64::from(g) + 0.114 * f64::from(b)) / 255.0;
    if luma > 0.55 {
        DARK_TEXT.to_owned()
    } else {
        LIGHT_TEXT.to_owned()
    }
}

/// Parses `#rgb` / `#rrggbb` into RGB channels (shared by the color
/// filters and the icon system). Returns `None` for anything else — callers
/// degrade gracefully.
pub(crate) fn parse_hex_rgb(hex: &str) -> Option<(u8, u8, u8)> {
    let canonical = canonicalize_hex_color(hex).ok()?;
    let channel = |slice: &str| u8::from_str_radix(slice, 16).ok();
    Some((
        channel(&canonical[1..3])?,
        channel(&canonical[3..5])?,
        channel(&canonical[5..7])?,
    ))
}

/// `monogram_colors` — deterministic background/foreground pair for an avatar
/// monogram (ADR-14: no remote `<img>` in the render path). The hue derives
/// from the name bytes so the same login always renders the same identity
/// color across templates and registries.
#[allow(clippy::needless_pass_by_value)] // minijinja filter signature requires owned values
fn filter_monogram_colors(name: String) -> minijinja::Value {
    const BACKGROUNDS: [&str; 8] = [
        "#1f6feb", "#8250df", "#bf3989", "#d1242f", "#bc4c00", "#1a7f37", "#0969da", "#57606a",
    ];
    let hash: u64 = name
        .bytes()
        .map(u64::from)
        .fold(5381, |acc, b| acc.wrapping_mul(33).wrapping_add(b));
    #[allow(clippy::cast_possible_truncation)]
    let index = (hash % BACKGROUNDS.len() as u64) as usize;
    minijinja::Value::from_serialize(serde_json::json!({
        "bg": BACKGROUNDS[index],
        "fg": "#ffffff",
    }))
}

/// Convenience: loads, renders and returns the final HTML in one call.
///
/// # Errors
/// Propagates [`load`] and [`render_html`] errors.
pub fn render_id(id: &str, ctx: &RenderContext<'_>) -> Result<String> {
    render_html(&load(id)?, ctx)
}

/// Ensures a [`RenderSpec`] only references capabilities its template
/// declared (animations, presets) — called by the renderer before layout.
///
/// # Errors
/// Returns [`CoreError::UnknownAnimationPreset`] when the spec requests an
/// animation the template does not declare.
pub fn validate_spec_against(template: &Template, spec: &RenderSpec) -> Result<()> {
    if let Some(animation) = spec.animation {
        let name = animation.as_str();
        if !template.meta.animations.iter().any(|a| a == name) {
            return Err(CoreError::UnknownAnimationPreset(format!(
                "`{name}` is not supported by template `{}`",
                template.id
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use oghi_core::{OutputFormat, StaticFormat};
    use pretty_assertions::assert_eq;
    use std::collections::BTreeMap;

    /// TDD — design system: the component library's API contract rests on
    /// `MiniJinja` macro kwargs (variant parameters) and `caller()` blocks
    /// (composition wrappers). Both are pinned here so a `MiniJinja` upgrade
    /// that drops either fails before every template breaks.
    #[test]
    fn minijinja_macro_kwargs_and_caller() {
        let mut env = minijinja::Environment::new();
        env.add_template(
            "m",
            r#"{% macro chip(text, variant="glass") %}<div data-v="{{ variant }}">{{ text }}</div>{% endmacro %}{% macro panel() %}<div class="p">{{ caller() }}</div>{% endmacro %}"#,
        )
        .unwrap();
        let out = env
            .render_str(
                r#"{% import "m" as ui %}{{ ui.chip("v1") }}|{{ ui.chip("v2", variant="solid") }}|{% call ui.panel() %}inner <b>html</b>{% endcall %}"#,
                minijinja::context! {},
            )
            .unwrap();
        assert_eq!(
            out,
            r#"<div data-v="glass">v1</div>|<div data-v="solid">v2</div>|<div class="p">inner <b>html</b></div>"#
        );
    }

    fn sample_context() -> RenderContext<'static> {
        use std::collections::BTreeMap;
        // Leak-free via OnceLock would be nicer; tests own tiny data so a
        // leaked static is acceptable and keeps signatures simple.
        use std::sync::OnceLock;
        static DATA: OnceLock<(ProjectData, BrandKit, BTreeMap<String, String>)> = OnceLock::new();
        let (project, brand, overrides) = DATA.get_or_init(|| {
            (
                fixtures::sample_project(),
                BrandKit::default(),
                BTreeMap::new(),
            )
        });
        RenderContext {
            project,
            brand,
            palette_overrides: overrides,
            theme: ResolvedTheme::Dark,
            dimensions: (1200, 630),
            watermark: true,
            animation: None,
        }
    }

    /// Context over a caller-owned project (variants of the shared fixture).
    fn context_for(project: &ProjectData) -> RenderContext<'_> {
        use std::sync::OnceLock;
        static EMPTY: OnceLock<(BrandKit, BTreeMap<String, String>)> = OnceLock::new();
        let (brand, overrides) = EMPTY.get_or_init(|| (BrandKit::default(), BTreeMap::new()));
        RenderContext {
            project,
            brand,
            palette_overrides: overrides,
            theme: ResolvedTheme::Dark,
            dimensions: (1200, 630),
            watermark: true,
            animation: None,
        }
    }

    /// TDD: the gallery ships exactly the announced ids (stable order).
    /// 22 templates: the 12-template launch catalogue + the component
    /// showcase sheet + the standing-surface wave (docs/roadmap, ADR-35
    /// era) + the next-template backlog wave (event/compare/launch/
    /// sponsor/benchmark/podcast/changelog-video).
    #[test]
    fn gallery_lists_bundled_templates() {
        assert_eq!(
            ids(),
            vec![
                "benchmark-report",
                "blog-post",
                "changelog",
                "changelog-video",
                "compare-card",
                "component-lab",
                "docs-card",
                "event-card",
                "launch-countdown",
                "org-card",
                "package-card",
                "podcast-episode",
                "profile-banner",
                "quote",
                "release-notes",
                "repo-classic",
                "repo-contributors",
                "repo-gradient",
                "repo-minimal",
                "repo-terminal",
                "roadmap-card",
                "sponsor-wall",
            ]
        );
    }

    /// TDD: metadata parsing covers the oghi.toml contract.
    #[test]
    fn loads_template_meta() {
        let template = load("repo-classic").expect("bundled");
        assert_eq!(template.id, "repo-classic");
        assert_ne!(template.meta.name, "", "display name present");
        assert!(
            template
                .meta
                .animations
                .contains(&"entrance-rise".to_owned())
        );
        assert!(template.meta.presets.contains(&"og".to_owned()));
    }

    /// TDD: unknown ids surface the canonical error code.
    #[test]
    fn unknown_template_rejected() {
        let err = load("does-not-exist").unwrap_err();
        assert_eq!(err.code(), "unknown_template");
    }

    /// TDD: rendered HTML carries data, the theme mechanism and watermark.
    #[test]
    fn renders_repo_classic_with_watermark() {
        let html = render_id("repo-classic", &sample_context()).expect("renders");
        assert!(html.contains("oghi"), "name missing");
        assert!(
            html.contains("Premium OG images and animated README banners"),
            "description missing"
        );
        assert!(
            html.contains("1.3K") || html.contains("1280"),
            "stars missing"
        );
        assert!(html.contains("oghi.dev"), "watermark missing");
        // Theme via the token mechanism: root classes + token sheet + the
        // composed card root (SPEC §6.4 theme contract, design system).
        assert!(html.contains(r#"class="tk tk-dark""#), "theme root missing");
        assert!(html.contains(".tk-dark"), "token sheet missing");
        assert!(html.contains("tk-frame"), "vignette frame missing");
        // No unexpanded Jinja constructs leaked through.
        assert!(!html.contains("{{"), "unexpanded expression");
        assert!(!html.contains("{%"), "unexpanded statement");
    }

    /// TDD — M2: release-notes renders the tag, title, date and highlight
    /// bullets; the M1 fixture's release data flows through untouched.
    #[test]
    fn renders_release_notes_with_highlights() {
        let html = render_id("release-notes", &sample_context()).expect("renders");
        assert!(html.contains("WHAT'S NEW"), "eyebrow missing");
        assert!(html.contains("v0.9.0"), "tag chip missing");
        assert!(
            html.contains("Derived identity layer"),
            "highlight 1 missing"
        );
        assert!(html.contains("install-command hero"), "highlight 2 missing");
        assert!(html.contains("published 2026-10-21"), "date missing");
        assert!(!html.contains("{{"), "unexpanded expression");
    }

    /// TDD — M2: release-notes empty state when the source has no release.
    #[test]
    fn release_notes_empty_state() {
        let mut project = fixtures::sample_project();
        project.latest_release = None;
        let html = render_id("release-notes", &context_for(&project)).expect("renders");
        assert!(html.contains("No release yet"), "empty state missing");
        assert!(
            !html.contains("v0.9.0"),
            "tag chip hidden without a release"
        );
        assert!(html.contains("oghi"), "project name still present");
    }

    /// TDD — M2: package-card renders the version chip and the download
    /// counter; `count-up` emits per-digit roll classes.
    #[test]
    fn renders_package_card_with_downloads() {
        let mut project = fixtures::sample_project();
        project.downloads = Some(1_234_567);
        let html = render_id("package-card", &context_for(&project)).expect("renders");
        assert!(html.contains("v0.9.0"), "version chip missing");
        assert!(html.contains("downloads"), "counter label missing");
        assert!(
            html.contains("1.2M") || html.contains("1234567"),
            "value missing"
        );

        let mut ctx = context_for(&project);
        ctx.animation = Some(AnimationPreset::CountUp);
        let html = render_id("package-card", &ctx).expect("renders");
        assert!(
            html.contains("@keyframes p-roll-"),
            "count-up keyframes missing"
        );
        assert!(html.contains("p-strip p-d"), "digit strip classes missing");
    }

    /// TDD — M2: contributors grid renders monograms, names and counts;
    /// the empty state is explicit.
    #[test]
    fn renders_contributors_grid_and_empty_state() {
        let html = render_id("repo-contributors", &sample_context()).expect("renders");
        assert!(html.contains("BUILT BY"), "header missing");
        assert!(html.contains("elcoosp"), "contributor name missing");
        assert!(html.contains("742 commits"), "commit count missing");
        assert!(html.contains("6 of the people"), "footer count missing");

        let mut project = fixtures::sample_project();
        project.contributors.clear();
        let html = render_id("repo-contributors", &context_for(&project)).expect("renders");
        assert!(
            html.contains("Contributors appear here"),
            "empty state missing"
        );
    }

    /// TDD — M2: profile-banner renders the readme band with stats.
    #[test]
    fn renders_profile_banner_layout() {
        let html = render_id("profile-banner", &sample_context()).expect("renders");
        assert!(html.contains("oghi"), "name missing");
        assert!(html.contains("1.3K"), "stars missing");
        assert!(
            html.contains("Premium OG images and animated README banners"),
            "description missing"
        );
    }

    /// TDD — v4 animation scope: the shimmer sweep is confined to terminal
    /// command lines. repo-terminal hosts it; badge/title sweeps are gone.
    #[test]
    fn shimmer_sweep_is_scoped_to_terminal_commands() {
        let mut ctx = sample_context();
        ctx.animation = Some(AnimationPreset::Shimmer);
        let html = render_id("repo-terminal", &ctx).expect("renders");
        // The sweep comes from the shared preset library (p-sweep class +
        // canonical @keyframes), applied only to the command line.
        assert!(html.contains("p-sweep"), "shared sweep class missing");
        assert!(
            html.contains("@keyframes p-sweep"),
            "shimmer keyframes missing"
        );
        let command = html
            .split("gh repo view")
            .next()
            .map(str::to_owned)
            .expect("command prefix");
        assert!(
            command.contains("p-sweep-host"),
            "sweep host not on the command line"
        );

        // Every other template: requesting shimmer is a spec error — the
        // sweep surface only exists on repo-terminal.
        for template_id in [
            "repo-classic",
            "repo-minimal",
            "package-card",
            "blog-post",
            "quote",
            "profile-banner",
        ] {
            let template = load(template_id).unwrap();
            assert!(
                !template.meta.animations.contains(&"shimmer".to_owned()),
                "{template_id} must not declare shimmer"
            );
        }
    }

    /// TDD: watermark is opt-out and theme switching changes the palette.
    #[test]
    fn watermark_and_theme_flags_flow_through() {
        let template = load("repo-classic").unwrap();
        let mut ctx = sample_context();
        ctx.watermark = false;
        let html = render_html(&template, &ctx).unwrap();
        assert!(!html.contains("oghi.dev"));

        ctx.theme = ResolvedTheme::Light;
        let html = render_html(&template, &ctx).unwrap();
        assert!(html.contains("#ffffff"), "light background missing");
    }

    /// TDD: specs cannot request animations a template did not declare.
    #[test]
    fn spec_validation_against_template_capabilities() {
        let template = load("repo-classic").unwrap();
        let mut spec = RenderSpec {
            format: oghi_core::OutputFormat::Animated(oghi_core::AnimationFormat::AnimatedWebp),
            animation: Some(AnimationPreset::TerminalType),
            ..RenderSpec::default()
        };
        assert!(validate_spec_against(&template, &spec).is_err());

        spec.animation = Some(AnimationPreset::EntranceRise);
        assert!(validate_spec_against(&template, &spec).is_ok());

        spec.format = OutputFormat::Static(StaticFormat::Png);
        spec.animation = None;
        assert!(validate_spec_against(&template, &spec).is_ok());
    }

    /// TDD: palette overrides merge over the Brand Kit — color keys are
    /// canonicalized, custom keys pass through, invalid hex fails eagerly.
    #[test]
    fn brand_view_merges_overrides() {
        use std::collections::BTreeMap;

        let mut overrides = BTreeMap::new();
        overrides.insert("primary".to_owned(), "#A5B4FC".to_owned());
        overrides.insert("tagline".to_owned(), "built with oghi".to_owned());
        let view = build_brand_view(&BrandKit::default(), &overrides).expect("valid");
        assert_eq!(view["primary"], "#a5b4fc", "hex canonicalized");
        assert_eq!(view["tagline"], "built with oghi", "custom key kept");
        assert_eq!(view["text"], serde_json::Value::Null, "unset kit field");

        // Brand values survive; overrides win on collision.
        let brand = BrandKit {
            primary: Some("#1f6feb".to_owned()),
            ..BrandKit::default()
        };
        let mut overrides = BTreeMap::new();
        overrides.insert("primary".to_owned(), "abc".to_owned());
        let view = build_brand_view(&brand, &overrides).expect("valid");
        assert_eq!(view["primary"], "#aabbcc", "override replaces brand");

        // Invalid color values fail before any rendering work happens.
        let mut overrides = BTreeMap::new();
        overrides.insert("background".to_owned(), "not-a-color".to_owned());
        assert_eq!(
            build_brand_view(&BrandKit::default(), &overrides)
                .unwrap_err()
                .code(),
            "invalid_hex_color"
        );
    }

    /// TDD — M3: `load_from_dir` reads a template folder from disk (oghi watch).
    #[test]
    fn loads_templates_from_directory() {
        let dir = std::env::temp_dir().join(format!("oghi-test-template-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("mkdir");
        std::fs::write(dir.join("template.html"), "<div>{{ project.name }}</div>")
            .expect("write html");
        std::fs::write(
            dir.join("oghi.toml"),
            "name = \"Local\"\ndescription = \"test\"\nanimations = [\"shimmer\"]\n",
        )
        .expect("write meta");

        let template = load_from_dir(&dir).expect("loads");
        assert_eq!(template.id, dir.file_name().unwrap().to_string_lossy());
        assert_eq!(template.meta.animations, vec!["shimmer".to_owned()]);

        // Missing template.html is a render failure, not a panic.
        std::fs::remove_file(dir.join("template.html")).expect("cleanup");
        assert_eq!(load_from_dir(&dir).unwrap_err().code(), "render_failure");
        // A path that is not a directory is an unknown template.
        assert_eq!(
            load_from_dir(&dir.join("template.html"))
                .unwrap_err()
                .code(),
            "unknown_template"
        );
        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    /// TDD — design system: the full component catalog renders from one
    /// import, including kwargs variants and `{% call %}` composition, and
    /// every component is driven by design tokens (the reuse mechanism).
    #[test]
    fn shared_component_catalog_renders() {
        let template = Template {
            id: "probe".to_owned(),
            meta: TemplateMeta {
                name: "probe".to_owned(),
                description: String::new(),
                animations: vec![],
                presets: vec![],
                fonts: vec![],
            },
            source_dir: None,
            html: r#"
{% import "_shared/macros.html" as ui %}
<style>{% include "_shared/tokens.css" %}</style>
{{ ui.chip("v1.2.0") }}{{ ui.chip("v2.0.0", variant="solid") }}{{ ui.chip("edge", variant="outline") }}{{ ui.mono_tag("a1b2c3") }}
{{ ui.stat("stars", "3.1K") }}
{{ ui.stat_row([]) }}
{{ ui.monogram("kane", 56) }}
{{ ui.monogram_strip(["kane", "octocat"], 48) }}
{{ ui.avatar_stack(["kane", "octocat", "hubot"], 52) }}
{{ ui.empty("nothing yet") }}
{{ ui.eyebrow("BUILT BY") }}
{{ ui.divider() }}
{% call ui.panel(padding="12px") %}panel body{% endcall %}
{{ ui.watermark() }}
{{ ui.glow(size=300) }}
{{ ui.mesh("ocean") }}
{{ ui.dots() }}
{{ ui.frame() }}
{{ ui.spotlight() }}
{{ ui.beam() }}
{{ ui.vignette() }}
{{ ui.ghost_glyph("T") }}
"#
            .to_owned(),
        };
        let html = render_html(&template, &sample_context()).expect("renders");
        for needle in [
            "v1.2.0",
            "v2.0.0",
            ">edge<",
            "a1b2c3",
            "3.1K",
            ">stars<",
            ">K<", // monogram initial
            "nothing yet",
            "BUILT BY",
            "panel body",
            "oghi.dev",
            "radial-gradient",                     // mesh backdrop
            "circle at 1px 1px",                   // dots pattern
            "filter: blur(",                       // glow orb
            "radial-gradient(120% 100% at 50% 0%", // spotlight
            "var(--beam)",                         // light beam field
            "var(--vignette)",                     // edge vignette
            ">T<",                                 // ghost glyph letter
        ] {
            assert!(html.contains(needle), "catalog output missing `{needle}`");
        }
        assert!(!html.contains("{{"), "unexpanded expression");
        // Composition: the {% call %} body lands inside the panel wrapper.
        let panel_pos = html.find("panel body").expect("panel body");
        let wrap_pos = html.find("tk-panel").expect("panel class");
        assert!(
            wrap_pos < panel_pos,
            "caller body must sit inside the panel"
        );
    }

    /// TDD — ADR-34: the registry namespace stamps the official brand logo
    /// on package-card via the canonical `ui.registry_key`, with the brand
    /// hex contrast-corrected per theme; no registry and no language falls
    /// back to the letter tile.
    #[test]
    fn package_card_stamps_registry_brand_icon() {
        let tile = |meta: serde_json::Value, theme: ResolvedTheme| {
            let mut project = fixtures::sample_project();
            project.registry_meta = meta;
            let mut ctx = context_for(&project);
            ctx.theme = theme;
            render_id("package-card", &ctx).expect("renders")
        };
        let github_dark = tile(
            serde_json::json!({ "github": { "full_name": "elcoosp/oghi" } }),
            ResolvedTheme::Dark,
        );
        assert!(github_dark.contains("aria-label=\"github\""), "github logo");
        // GitHub's near-black hex is unreadable on the dark canvas → ink.
        assert!(
            github_dark.contains("fill=\"#f3f4f6\""),
            "dark-theme contrast ink"
        );
        // …and keeps the official hue on light canvases.
        let github_light = tile(
            serde_json::json!({ "github": { "full_name": "elcoosp/oghi" } }),
            ResolvedTheme::Light,
        );
        assert!(
            github_light.contains("fill=\"#181717\""),
            "official brand hex on light"
        );
        let crates_dark = tile(
            serde_json::json!({ "crates": { "newest_version": "0.9.0" } }),
            ResolvedTheme::Dark,
        );
        assert!(crates_dark.contains("aria-label=\"rust\""), "rust gear");
        // No registry + no language → the letter tile survives untouched.
        let mut bare_project = fixtures::sample_project();
        bare_project.language = None;
        bare_project.registry_meta = serde_json::json!({});
        let bare = render_id("package-card", &context_for(&bare_project)).expect("renders");
        assert!(bare.contains("tk-gradient-ink"), "letter tile fallback");
        assert!(!bare.contains("aria-label="), "no icon for bare project");
    }

    /// TDD — ADR-34: dependency strips render official logos for known
    /// brands and keep the hash monogram for everything else, so mixed
    /// ecosystems share one visual grammar.
    #[test]
    fn dependency_logos_mix_brand_icons_and_monograms() {
        let template = Template {
            id: "probe".to_owned(),
            meta: TemplateMeta {
                name: "probe".to_owned(),
                description: String::new(),
                animations: vec![],
                presets: vec![],
                fonts: vec![],
            },
            source_dir: None,
            html: r#"{% import "_shared/macros.html" as ui %}{{ ui.dependency_logos(["react", "takumi", "typescript"]) }}"#.to_owned(),
        };
        let html = render_html(&template, &sample_context()).expect("renders");
        assert!(html.contains("aria-label=\"react\""), "react logo missing");
        assert!(
            html.contains("<path fill=\"#61dafb\""),
            "react official hex missing"
        );
        assert!(
            html.contains("aria-label=\"typescript\""),
            "typescript logo missing"
        );
        assert!(html.contains(">T<"), "monogram fallback missing");
    }

    /// TDD — ADR-34: `ui.registry_key` resolves to the SAME namespace the
    /// install command derives from (the sibling derivation) so brand art
    /// and install lines can never disagree.
    #[test]
    fn registry_key_matches_install_command_decision() {
        let key = |meta: serde_json::Value| {
            let mut project = fixtures::sample_project();
            project.registry_meta = meta;
            let template = Template {
                id: "probe".to_owned(),
                meta: TemplateMeta {
                    name: "probe".to_owned(),
                    description: String::new(),
                    animations: vec![],
                    presets: vec![],
                    fonts: vec![],
                },
                source_dir: None,
                html: "{% import \"_shared/macros.html\" as ui %}{{ ui.registry_key(project) | trim }}"
                    .to_owned(),
            };
            render_html(&template, &context_for(&project))
                .expect("renders")
                .trim()
                .to_owned()
        };
        assert_eq!(
            key(serde_json::json!({ "docker": { "full_name": "elcoosp/oghi" } })),
            "docker"
        );
        assert_eq!(
            key(serde_json::json!({ "brew": { "formula": "oghi" } })),
            "brew"
        );
        assert_eq!(
            key(serde_json::json!({ "crates": { "newest_version": "0.9.0" } })),
            "crates"
        );
        assert_eq!(key(serde_json::json!({ "hex": { "name": "oghi" } })), "hex");
        assert_eq!(
            key(serde_json::json!({ "github": { "full_name": "elcoosp/oghi" } })),
            "github"
        );
        assert_eq!(key(serde_json::json!({})), "", "no namespace → empty key");
    }

    /// TDD — roadmap Part 1 landing: the showcase component catalog
    /// (browser frame, terminal build, stat hero, badge row, dependency
    /// strip) renders from one import, degrades on missing fields, and
    /// stays token-driven (signals come from `--signal-*` tokens).
    #[test]
    fn showcase_component_catalog_renders() {
        let template = Template {
            id: "probe".to_owned(),
            meta: TemplateMeta {
                name: "probe".to_owned(),
                description: String::new(),
                animations: vec![],
                presets: vec![],
                fonts: vec![],
            },
            source_dir: None,
            html: r#"
{% import "_shared/macros.html" as ui %}
<style>{% include "_shared/tokens.css" %}</style>
{% call ui.browser_frame("oghi.dev/elcoosp/oghi") %}page body{% endcall %}
{% call ui.browser_frame() %}bare chrome{% endcall %}
{{ ui.terminal_build(["fetch deps", {"text": "compile", "ok": false}]) }}
{{ ui.stat_hero("1.3M", "pulls", spark=[20, 40, 35, 60, 85]) }}
{{ ui.stat_hero("v9", "version") }}
{{ ui.badge_row([{"label": "lang", "value": "Rust"}, {"label": "license", "value": "MIT"}]) }}
{{ ui.dependency_logos(["takumi", "minijinja"]) }}
{{ ui.quote_wall([
  {"text": "Replaced a whole SaaS with one binary.", "author": "octocat", "role": "CTO, Example Inc"},
  {"text": "Every repo on the org, zero maintenance.", "author": "elcoosp"}
]) }}
{{ ui.benchmark_bars([
  {"label": "oghi", "value": 74, "display": "74 ms"},
  {"label": "the other one", "value": 310, "display": "310 ms"}
], caption="cold render, p95") }}
{{ ui.sparkline([10, 40, 70, 100]) }}
{{ ui.sponsor_row({"entries": [
  {"platform": "github", "handle": "elcoosp", "url": "https://github.com/sponsors/elcoosp"},
  {"platform": "ko-fi", "handle": "oghi", "url": "https://ko-fi.com/oghi"}
]}) }}
{{ ui.roadmap_rail([
  {"label": "now", "status": "now", "items": ["style presets"], "empty": "nothing shipping"},
  {"label": "later", "status": "later", "items": [], "empty": "future bets"}
]) }}
"#
            .to_owned(),
        };
        let html = render_html(&template, &sample_context()).expect("renders");
        for needle in [
            // browser frame: chrome + URL pill + call body
            "oghi.dev/elcoosp/oghi",
            "page body",
            "bare chrome",
            // window dots ride the signal tokens (both frames)
            "var(--signal-stop)",
            "var(--signal-warn)",
            "var(--signal-ok)",
            // terminal build: pending ring + tick borders, both line shapes
            "compile",
            "fetch deps",
            "border: 2.5px solid var(--signal-warn)",
            "border-left: 2.5px solid var(--signal-ok)",
            // stat hero: display metric + sparkline bars + label
            ">1.3M<",
            ">pulls<",
            "border-radius: 3px 3px 0 0",
            ">v9<",
            // badge row: label/value pill pair
            ">lang<",
            ">Rust<",
            ">license<",
            ">MIT<",
            // dependency strip: caption + monograms
            "built with",
            ">T<", // takumi monogram initial
            ">M<", // minijinja monogram initial
            // quote wall: quoted text + attribution + role line
            "Replaced a whole SaaS with one binary.",
            ">octocat<",
            "CTO, Example Inc",
            ">E<", // elcoosp monogram initial (role omitted stays quiet)
            // benchmark bars: caption, labels, mono values, gradient fill
            "cold render, p95",
            ">oghi<",
            ">the other one<",
            ">74 ms<",
            ">310 ms<",
            "width: 23%", // 74/310 scaled to the max
            // sparkline (ADR-38): gradient bars, min-height floor
            "min-height: 3px",
            // sponsor row (ADR-38): platform labels + handles
            "GitHub Sponsors",
            ">elcoosp<",
            "Ko-fi",
            // roadmap rail: signal dots + items + the empty-state column
            ">now<",
            ">later<",
            "style presets",
            "future bets",
            "var(--signal-ok)",  // shipping dot rides the semantic token
            "var(--hairline-2)", // neutral exploring dot
        ] {
            assert!(html.contains(needle), "showcase output missing `{needle}`");
        }
        assert!(!html.contains("{{"), "unexpanded expression");
        // Composition: the {% call %} body lands inside the raised frame.
        let body_pos = html.find("page body").expect("page body");
        let frame_pos = html.find("tk-raised").expect("tk-raised class");
        assert!(
            frame_pos < body_pos,
            "caller body must sit inside the frame"
        );
    }

    /// TDD (ADR-35): a `style: blueprint` override flips the decor system
    /// through the same component library — the drafting grid appears,
    /// the mesh/spotlight washes vanish, the frame goes dashed.
    #[test]
    fn style_override_flips_decor_layers() {
        let mut overrides = std::collections::BTreeMap::new();
        overrides.insert("style".to_owned(), "blueprint".to_owned());
        let ctx = RenderContext {
            brand: &BrandKit::default(),
            palette_overrides: &overrides,
            ..sample_context()
        };
        let template = load("repo-classic").expect("bundled");
        let html = render_html(&template, &ctx).expect("renders");

        assert!(
            html.contains("<div class=\"tk-columns\"></div>"),
            "blueprint emits the drafting grid"
        );
        assert!(
            html.contains("<div class=\"tk-dots\""),
            "blueprint emits the dot field"
        );
        assert!(
            html.contains("border-style: dashed"),
            "blueprint frame is dashed"
        );
        assert!(
            !html.contains("radial-gradient(58% 88%"),
            "mesh wash suppressed under blueprint"
        );
        // Light-physics tokens flattened by the style vars.
        assert!(html.contains("--spot: transparent;"));

        // graphite (no override) keeps the established rendering.
        let base = render_html(&load("repo-classic").expect("bundled"), &sample_context())
            .expect("renders");
        assert!(
            !base.contains("border-style: dashed"),
            "graphite frame stays solid"
        );
        assert!(
            base.contains("radial-gradient(58% 88%"),
            "graphite keeps the mesh"
        );
    }

    /// TDD (ADR-35): terminal style emits the CRT scanline layer and the
    /// mono voice override; editorial emits neither grid nor scanlines.
    #[test]
    fn terminal_and_editorial_style_layers() {
        let render_with = |style: &str| {
            let mut overrides = std::collections::BTreeMap::new();
            overrides.insert("style".to_owned(), style.to_owned());
            let ctx = RenderContext {
                brand: &BrandKit::default(),
                palette_overrides: &overrides,
                ..sample_context()
            };
            render_html(&load("repo-classic").expect("bundled"), &ctx).expect("renders")
        };
        let terminal = render_with("terminal");
        assert!(
            terminal.contains("<div class=\"tk-scanlines\">"),
            "terminal scanlines"
        );
        assert!(
            terminal.contains("--font-sans: 'Geist Mono'"),
            "terminal mono voice"
        );
        let editorial = render_with("editorial");
        assert!(!editorial.contains("<div class=\"tk-scanlines\">"));
        assert!(!editorial.contains("<div class=\"tk-columns\""));
        assert!(!editorial.contains("--font-sans: 'Geist Mono'"));
    }

    /// TDD (ADR-34 follow-up): the dependency strip renders brand logos
    /// chromeless — no circular chip behind logos that would only peek
    /// out from behind irregular shapes (user-reported overflow fix).
    #[test]
    fn dependency_logos_render_chromeless() {
        let template = Template {
            id: "probe".to_owned(),
            meta: TemplateMeta {
                name: "probe".to_owned(),
                description: String::new(),
                animations: vec![],
                presets: vec![],
                fonts: vec![],
            },
            source_dir: None,
            html: r#"
{% import "_shared/macros.html" as ui %}
<style>{% include "_shared/tokens.css" %}</style>
{{ ui.dependency_logos(["takumi", "react"]) }}
"#
            .to_owned(),
        };
        let html = render_html(&template, &sample_context()).expect("renders");
        // Known brands keep their raw logo markup…
        assert!(html.contains("aria-label=\"react\""), "brand svg stamped");
        // …without the circular chrome (no chip surface behind the logo).
        let logo_pos = html.find("aria-label=\"react\"").expect("logo present");
        let chip_marker = "background-color: var(--surface-2); border: 1px solid var(--hairline); box-shadow: var(--shadow-raised)";
        let circular_chip = match html[..logo_pos].rfind(chip_marker) {
            Some(pos) => html[pos..logo_pos].contains("border-radius: 50%"),
            None => false,
        };
        assert!(
            !circular_chip,
            "chip chrome must not wrap brand logos in the strip"
        );
    }

    /// TDD: docs-card renders the numbered TOC from `project.docs` and
    /// degrades to the SPEC §6.4 empty state without it.
    #[test]
    fn docs_card_renders_toc_and_empty_state() {
        let template = load("docs-card").expect("bundled");
        let html = render_html(&template, &sample_context()).expect("renders");
        for needle in [
            "documentation",
            "The oghi guide",
            "01",
            "Getting started",
            "04",
            "Self-hosting",
        ] {
            assert!(html.contains(needle), "docs-card missing `{needle}`");
        }
        // Empty state: no docs payload → the outline slot degrades.
        let mut bare = fixtures::sample_project();
        bare.docs = None;
        let ctx = RenderContext {
            project: &bare,
            ..sample_context()
        };
        let empty = render_html(&template, &ctx).expect("renders");
        assert!(
            empty.contains("no docs outline"),
            "docs-card empty state missing"
        );
    }

    /// TDD (ADR-38): repo-contributors renders the star-momentum
    /// sparkline when `star_history` is present, and falls back to the
    /// plain ★ count without it.
    #[test]
    fn repo_contributors_renders_star_momentum() {
        let template = load("repo-contributors").expect("bundled");
        let html = render_html(&template, &sample_context()).expect("renders");
        assert!(html.contains("star momentum"), "sparkline caption missing");
        assert!(html.contains("min-height: 3px"), "sparkline bars missing");

        // Without the enrichment the ★ count fallback renders.
        let mut bare = fixtures::sample_project();
        bare.star_history = Vec::new();
        let ctx = RenderContext {
            project: &bare,
            ..sample_context()
        };
        let fallback = render_html(&template, &ctx).expect("renders");
        assert!(!fallback.contains("star momentum"));
        assert!(fallback.contains("★"), "star count fallback missing");
    }

    /// TDD: event-card renders the ticket (title, date/location chips,
    /// speaker stack, CTA) and degrades without `project.event`.
    #[test]
    fn event_card_renders_ticket_and_empty_state() {
        let template = load("event-card").expect("bundled");
        let html = render_html(&template, &sample_context()).expect("renders");
        for needle in [
            ">event<",
            "oghi at RustConf 2026",
            "Nov 14, 2026 · 18:30",
            "Berlin + online",
            "3 speakers",
            "Register at oghi.dev/conf",
        ] {
            assert!(html.contains(needle), "event-card missing `{needle}`");
        }
        // Empty state: no event payload → the title slot degrades.
        let mut bare = fixtures::sample_project();
        bare.event = None;
        let ctx = RenderContext {
            project: &bare,
            ..sample_context()
        };
        let empty = render_html(&template, &ctx).expect("renders");
        assert!(
            empty.contains("no event yet"),
            "event-card empty state missing"
        );
    }

    /// TDD: compare-card renders the duel (both contenders, hero values,
    /// VS seam, per-side bars) and degrades without `project.compare`.
    #[test]
    fn compare_card_renders_duel_and_empty_state() {
        let template = load("compare-card").expect("bundled");
        let html = render_html(&template, &sample_context()).expect("renders");
        for needle in [
            "oghi vs the screenshot pipeline",
            ">oghi<",
            ">headless browser<",
            "105 ms",
            "1.9 s",
            ">VS<",
            "140 ms",
            "2.4 s",
        ] {
            assert!(html.contains(needle), "compare-card missing `{needle}`");
        }
        let mut bare = fixtures::sample_project();
        bare.compare = None;
        let ctx = RenderContext {
            project: &bare,
            ..sample_context()
        };
        let empty = render_html(&template, &ctx).expect("renders");
        assert!(
            empty.contains("no duel yet"),
            "compare-card empty state missing"
        );
    }

    /// TDD: launch-countdown renders the poster (milestone eyebrow, date
    /// chip, readiness rail percentage, CTA) and degrades without
    /// `project.launch`.
    #[test]
    fn launch_countdown_renders_poster_and_empty_state() {
        let template = load("launch-countdown").expect("bundled");
        let html = render_html(&template, &sample_context()).expect("renders");
        for needle in [
            ">v1.0<",
            "Ships Nov 30",
            "86% ready",
            "Star to get notified",
            "width: 86%",
        ] {
            assert!(html.contains(needle), "launch-countdown missing `{needle}`");
        }
        let mut bare = fixtures::sample_project();
        bare.launch = None;
        let ctx = RenderContext {
            project: &bare,
            ..sample_context()
        };
        let empty = render_html(&template, &ctx).expect("renders");
        assert!(
            empty.contains("no launch scheduled"),
            "launch-countdown empty state missing"
        );
    }

    /// TDD: sponsor-wall renders the wall (headline count, supporter
    /// monograms, +N overflow chip, goal, CTA) and degrades without
    /// `project.sponsors`.
    #[test]
    fn sponsor_wall_renders_grid_and_empty_state() {
        let template = load("sponsor-wall").expect("bundled");
        let html = render_html(&template, &sample_context()).expect("renders");
        for needle in [
            ">sponsors<",
            "is backed by",
            "100 monthly sponsors",
            "Sponsor the work",
            ">V</div>",
        ] {
            assert!(html.contains(needle), "sponsor-wall missing `{needle}`");
        }
        let mut bare = fixtures::sample_project();
        bare.sponsors = None;
        bare.funding = None;
        let ctx = RenderContext {
            project: &bare,
            ..sample_context()
        };
        let empty = render_html(&template, &ctx).expect("renders");
        assert!(
            empty.contains("no supporters listed yet"),
            "sponsor-wall empty state missing"
        );

        // ADR-38 auto-fill: with FUNDING.yml present (fixture default),
        // the wall renders the platform links + the sponsor URL CTA
        // without any static sponsors config.
        let mut funded = fixtures::sample_project();
        funded.sponsors = None;
        let ctx = RenderContext {
            project: &funded,
            ..sample_context()
        };
        let filled = render_html(&template, &ctx).expect("renders");
        assert!(
            filled.contains("GitHub Sponsors"),
            "sponsor-wall funding auto-fill missing"
        );
        assert!(
            filled.contains("Sponsor · https://github.com/sponsors/elcoosp"),
            "funding-derived CTA missing"
        );
    }

    /// TDD: benchmark-report renders the sheet (title, suite caption,
    /// scaled bars with printed values, methodology terminal) and degrades
    /// without `project.benchmark`.
    #[test]
    fn benchmark_report_renders_sheet_and_empty_state() {
        let template = load("benchmark-report").expect("bundled");
        let html = render_html(&template, &sample_context()).expect("renders");
        for needle in [
            ">benchmarks<",
            "oghi render throughput",
            "criterion · nightly · 200 samples",
            "105 ms",
            "240 ms",
            "methodology",
            "cargo bench --bench render",
        ] {
            assert!(html.contains(needle), "benchmark-report missing `{needle}`");
        }
        let mut bare = fixtures::sample_project();
        bare.benchmark = None;
        let ctx = RenderContext {
            project: &bare,
            ..sample_context()
        };
        let empty = render_html(&template, &ctx).expect("renders");
        assert!(
            empty.contains("no numbers yet"),
            "benchmark-report empty state missing"
        );
    }

    /// TDD: podcast-episode renders the studio (show eyebrow, play chrome,
    /// title, duration chip, guest stack, waveform bars) and degrades
    /// without `project.episode`.
    #[test]
    fn podcast_episode_renders_studio_and_empty_state() {
        let template = load("podcast-episode").expect("bundled");
        let html = render_html(&template, &sample_context()).expect("renders");
        for needle in [
            "Rendering Rust",
            ">#142<",
            "OG images without a browser",
            "48 min",
            "border-left: 28px solid var(--on-accent)",
        ] {
            assert!(html.contains(needle), "podcast-episode missing `{needle}`");
        }
        let mut bare = fixtures::sample_project();
        bare.episode = None;
        let ctx = RenderContext {
            project: &bare,
            ..sample_context()
        };
        let empty = render_html(&template, &ctx).expect("renders");
        assert!(
            empty.contains("no episode yet"),
            "podcast-episode empty state missing"
        );
    }

    /// TDD: changelog-video renders the broadcast rail (latest chip, tags
    /// with the deep 0.28s stagger, published dates) and degrades without
    /// `project.versions`.
    #[test]
    fn changelog_video_renders_broadcast_and_empty_state() {
        let template = load("changelog-video").expect("bundled");
        let html = render_html(&template, &sample_context()).expect("renders");
        for needle in [
            "what's new",
            "latest v0.9.0",
            "animation-delay: 0.1s",
            "animation-delay: 0.38s",
            "animation-delay: 0.66s",
        ] {
            assert!(html.contains(needle), "changelog-video missing `{needle}`");
        }
        let mut bare = fixtures::sample_project();
        bare.versions = Vec::new();
        let ctx = RenderContext {
            project: &bare,
            ..sample_context()
        };
        let empty = render_html(&template, &ctx).expect("renders");
        assert!(
            empty.contains("no releases yet"),
            "changelog-video empty state missing"
        );
    }

    /// TDD: roadmap-card renders the Now/Next/Later rail with signal dots
    /// and degrades to the empty state without `project.roadmap`.
    #[test]
    fn roadmap_card_renders_rail_and_empty_state() {
        let template = load("roadmap-card").expect("bundled");
        let html = render_html(&template, &sample_context()).expect("renders");
        for needle in [
            "roadmap",
            ">now<",
            ">next<",
            ">later<",
            "Style presets (ADR-35)",
            "Sponsor row via FUNDING.yml",
            "Plugin registry",
            "var(--signal-ok)",
            "var(--signal-warn)",
            "follow along",
        ] {
            assert!(html.contains(needle), "roadmap-card missing `{needle}`");
        }
        let mut bare = fixtures::sample_project();
        bare.roadmap = None;
        let ctx = RenderContext {
            project: &bare,
            ..sample_context()
        };
        let empty = render_html(&template, &ctx).expect("renders");
        assert!(
            empty.contains("no roadmap yet"),
            "roadmap-card empty state missing"
        );
    }

    /// TDD — roadmap composition rule 2: the install command derives from
    /// the `registry_meta` namespace present on the project — every
    /// registry, one canonical implementation, no template forks.
    #[test]
    fn install_command_derives_from_registry_namespaces() {
        let derive = |meta: serde_json::Value| {
            let mut project = fixtures::sample_project();
            project.registry_meta = meta;
            let template = Template {
                id: "probe".to_owned(),
                meta: TemplateMeta {
                    name: "probe".to_owned(),
                    description: String::new(),
                    animations: vec![],
                    presets: vec![],
                    fonts: vec![],
                },
                source_dir: None,
                html: "{% import \"_shared/macros.html\" as ui %}{{ ui.install_command(project) }}"
                    .to_owned(),
            };
            render_html(&template, &context_for(&project))
                .expect("renders")
                .trim()
                .to_owned()
        };

        assert_eq!(
            derive(serde_json::json!({ "docker": { "full_name": "elcoosp/oghi" } })),
            "docker pull elcoosp/oghi"
        );
        assert_eq!(
            derive(serde_json::json!({ "brew": { "formula": "ripgrep" } })),
            "brew install ripgrep"
        );
        assert_eq!(
            derive(serde_json::json!({
                "vscode": { "extension_id": "tamasfe.even-better-toml" }
            })),
            "code --install-extension tamasfe.even-better-toml"
        );
        assert_eq!(
            derive(serde_json::json!({
                "go": { "module": "github.com/charmbracelet/lipgloss" }
            })),
            "go get github.com/charmbracelet/lipgloss"
        );
        // Realistic namespace shapes (what the adapters actually emit —
        // MiniJinja truthiness: empty maps are falsy, so real payloads
        // always carry their keys).
        assert_eq!(
            derive(serde_json::json!({ "npm": { "name": "oghi" } })),
            "npm i oghi"
        );
        assert_eq!(
            derive(serde_json::json!({ "crates": { "newest_version": "0.9.0" } })),
            "cargo add oghi"
        );
        assert_eq!(
            derive(serde_json::json!({ "pypi": { "name": "oghi" } })),
            "pip install oghi"
        );
        assert_eq!(
            derive(serde_json::json!({ "github": { "full_name": "elcoosp/oghi" } })),
            "git clone github.com/elcoosp/oghi"
        );
        // P1 wave: the six new registry namespaces derive their own
        // ecosystems' canonical lines (hex = the mix.exs dep tuple —
        // hex.pm's copy text; there is no `mix hex.install` for packages).
        assert_eq!(
            derive(serde_json::json!({ "rubygems": { "name": "oghi" } })),
            "gem install oghi"
        );
        assert_eq!(
            derive(serde_json::json!({ "nuget": { "id": "Serilog" } })),
            "dotnet add package Serilog"
        );
        assert_eq!(
            derive(serde_json::json!({
                "hex": { "name": "oghi", "latest_version": "0.9.0" }
            })),
            "{:oghi, \"~> 0.9.0\"}"
        );
        assert_eq!(
            derive(serde_json::json!({
                "packagist": { "name": "elcoosp/oghi" }
            })),
            "composer require elcoosp/oghi"
        );
        assert_eq!(
            derive(serde_json::json!({
                "maven": {
                    "coordinate": "dev.oghi:oghi",
                    "latest_version": "0.9.0"
                }
            })),
            "mvn dependency:get -Dartifact=dev.oghi:oghi:0.9.0"
        );
        assert_eq!(
            derive(serde_json::json!({ "deno": { "package": "@elcoosp/oghi" } })),
            "deno add jsr:@elcoosp/oghi"
        );
        // Maven without a latest version renders the bare coordinate.
        assert_eq!(
            derive(serde_json::json!({ "maven": { "coordinate": "io.acme:lib" } })),
            "mvn dependency:get -Dartifact=io.acme:lib"
        );
        // Namespace fallbacks: a present-but-unfilled namespace degrades
        // to the project name instead of rendering `None`.
        assert_eq!(
            derive(serde_json::json!({ "brew": { "formula": "" } })),
            "brew install oghi"
        );
        // No namespace at all: empty output (the slot's empty state).
        assert_eq!(derive(serde_json::json!({})), "");
    }

    /// TDD — design system: the mechanism guard. Components must style via
    /// design tokens (`var(--…)`), not hard-coded hex colors. The allowlist
    /// covers the *derived* color work that is intrinsic to a component's
    /// identity (monogram gradient shading + highlight rings), everything
    /// else must route through tokens so one root restyles the whole tree.
    #[test]
    fn component_library_is_token_driven() {
        let macros = GALLERY
            .get_file("_shared/macros.html")
            .expect("shared macros bundled")
            .contents_utf8()
            .expect("utf8");
        // Allowlist — colors intrinsic to a component's identity, not
        // themeable values:
        // - `#ffffff`: text on the accent gradient (readable on any brand hue)
        // - `#0b0e17`: monogram gradient shade target (identity, ADR-14)
        let allowlist = ["#ffffff", "#0b0e17"];
        for (line_no, line) in macros.lines().enumerate() {
            for token in line
                .split(|c: char| !c.is_ascii_hexdigit())
                .filter(|t| t.len() == 6 || t.len() == 3)
            {
                let candidate = format!("#{token}");
                let looks_like_hex =
                    line.contains(&candidate) || line.contains(&candidate.to_ascii_uppercase());
                if !looks_like_hex || allowlist.contains(&candidate.as_str()) {
                    continue;
                }
                panic!(
                    "macros.html:{} hard-codes `{candidate}` — route it through a design token \
                     (var(--…)) or justify it in the allowlist",
                    line_no + 1
                );
            }
        }
        assert!(
            macros.matches("var(--").count() >= 20,
            "component library must consume the token sheet"
        );
    }

    /// TDD — design system: the token sheet defines the full theme pair and
    /// every role class the components and templates reference.
    #[test]
    fn token_sheet_defines_theme_pair_and_roles() {
        let tokens = GALLERY
            .get_file("_shared/tokens.css")
            .expect("token sheet bundled")
            .contents_utf8()
            .expect("utf8");
        for role in [
            ".tk {",
            ".tk-light {",
            ".tk-display",
            ".tk-title",
            ".tk-headline",
            ".tk-body",
            ".tk-label",
            ".tk-mono",
            ".tk-panel",
            ".tk-raised",
            ".tk-rule",
            ".tk-frame",
            ".tk-dots",
        ] {
            assert!(tokens.contains(role), "token sheet missing `{role}`");
        }
        for var in [
            "--canvas",
            "--fg",
            "--muted",
            "--subtle",
            "--hairline",
            "--surface",
            "--accent",
            "--accent-2",
            "--glow",
            "--fs-display",
            "--fs-title",
            "--fs-headline",
            "--fs-body",
            "--fs-label",
            "--font-sans",
            "--font-mono",
            "--shadow-panel",
            "--shadow-ambient",
            "--ease-out",
        ] {
            assert!(tokens.contains(var), "token sheet missing `{var}`");
        }
    }

    /// TDD — M3: `_shared/presets.css` is includable from templates and the
    /// include lands inside the extracted `<style>` (renderer contract).
    #[test]
    fn shared_presets_css_includes() {
        let html = render_id("repo-contributors", &{
            let mut ctx = sample_context();
            ctx.animation = Some(AnimationPreset::Carousel);
            ctx
        })
        .expect("renders");
        assert!(
            html.contains("@keyframes p-carousel"),
            "preset css included: {html:.400}"
        );
        assert!(html.contains("p-carousel-track"), "track class present");
    }

    /// TDD — M3: non-animation renders of the same template carry no preset
    /// CSS at all (static golden stability).
    #[test]
    fn static_renders_omit_preset_css() {
        for id in [
            "org-card",
            "repo-contributors",
            "blog-post",
            "changelog",
            "quote",
        ] {
            let html = render_id(id, &sample_context()).expect("renders");
            assert!(
                !html.contains("@keyframes"),
                "{id}: static render must not embed keyframes"
            );
        }
    }

    /// TDD — M3: `compact_number` filter covers the human formats every
    /// stats template relies on.
    #[test]
    fn compact_number_filter() {
        let render = |n: i64| -> String {
            let mut env = minijinja::Environment::new();
            apply_builtin_filters(&mut env);
            env.render_str("{{ n | compact_number }}", minijinja::context! { n })
                .unwrap()
        };
        assert_eq!(render(999), "999");
        assert_eq!(render(1_000), "1K");
        assert_eq!(render(3_100), "3.1K");
        assert_eq!(render(1_234_567), "1.2M");
        assert_eq!(render(-2_500), "-2.5K");
    }

    /// TDD — M3: `truncate` filter cuts with an ellipsis and leaves short
    /// strings untouched.
    #[test]
    fn truncate_filter() {
        let render = |s: &str, n: i64| -> String {
            let mut env = minijinja::Environment::new();
            apply_builtin_filters(&mut env);
            env.render_str("{{ s | truncate(n) }}", minijinja::context! { s, n })
                .unwrap()
        };
        assert_eq!(render("short", 10), "short");
        assert_eq!(render("a-very-long-string", 9), "a-very-l…");
        assert_eq!(render("abc", 0), "a", "max clamps to 1");
    }

    /// TDD — design system: `rgba` turns a brand hex into an alpha-derived
    /// CSS color (glass panels, hairlines, glows). Invalid input passes
    /// through so a broken brand color can never crash a render.
    #[test]
    fn rgba_filter() {
        let render = |s: &str, a: f64| -> String {
            let mut env = minijinja::Environment::new();
            apply_builtin_filters(&mut env);
            env.render_str("{{ s | rgba(a) }}", minijinja::context! { s, a })
                .unwrap()
        };
        assert_eq!(render("#0d1117", 0.08), "rgba(13, 17, 23, 0.080)");
        assert_eq!(render("#fff", 0.5), "rgba(255, 255, 255, 0.500)");
        assert_eq!(render("#ffffff", 1.0), "rgba(255, 255, 255, 1.000)");
        assert_eq!(
            render("#ffffff", 2.0),
            "rgba(255, 255, 255, 1.000)",
            "alpha clamps high"
        );
        assert_eq!(
            render("#ffffff", -1.0),
            "rgba(255, 255, 255, 0.000)",
            "alpha clamps low"
        );
        assert_eq!(
            render("not-a-color", 0.5),
            "not-a-color",
            "invalid hex passes through"
        );
    }

    /// TDD — design system: `mix` blends two hex colors (derived tones:
    /// borders, muted text, hover-free tints). Ratio 0 keeps `a`, 1 keeps
    /// `b`; out-of-range ratios clamp.
    #[test]
    fn mix_filter() {
        let render = |a: &str, b: &str, t: f64| -> String {
            let mut env = minijinja::Environment::new();
            apply_builtin_filters(&mut env);
            env.render_str("{{ a | mix(b, t) }}", minijinja::context! { a, b, t })
                .unwrap()
        };
        assert_eq!(render("#000000", "#ffffff", 0.5), "#808080");
        assert_eq!(render("#0d1117", "#ffffff", 0.0), "#0d1117");
        assert_eq!(render("#0d1117", "#ffffff", 1.0), "#ffffff");
        assert_eq!(
            render("#0d1117", "#ffffff", 0.12),
            "#2a2e33",
            "12% lift off near-black"
        );
        assert_eq!(
            render("#ff0000", "#0000ff", 2.0),
            "#0000ff",
            "ratio clamps high"
        );
        assert_eq!(
            render("bogus", "#ffffff", 0.5),
            "bogus",
            "invalid first hex passes through"
        );
    }

    /// TDD — design system: `on_color` picks readable text for a background
    /// by luma (white on dark/strong hues, near-black on light). Contrast
    /// safety for brand-colored chips that templates cannot pre-check.
    #[test]
    fn on_color_filter() {
        let render = |s: &str| -> String {
            let mut env = minijinja::Environment::new();
            apply_builtin_filters(&mut env);
            env.render_str("{{ s | on_color }}", minijinja::context! { s })
                .unwrap()
        };
        assert_eq!(
            render("#0d1117"),
            "#ffffff",
            "near-black canvas takes white"
        );
        assert_eq!(render("#1f6feb"), "#ffffff", "GitHub blue takes white");
        assert_eq!(render("#ffffff"), "#0d1117", "white takes near-black");
        assert_eq!(
            render("#f6f8fa"),
            "#0d1117",
            "GitHub light canvas takes near-black"
        );
        assert_eq!(render("#facc15"), "#0d1117", "yellow takes near-black");
        assert_eq!(render("bogus"), "#ffffff", "invalid hex defaults to white");
    }

    /// TDD — M3: `monogram_colors` is deterministic per name and always
    /// yields white-on-color (identity colors stable across templates).
    #[test]
    fn monogram_colors_deterministic() {
        let template = Template {
            id: "probe".to_owned(),
            meta: TemplateMeta {
                name: String::new(),
                description: String::new(),
                animations: vec![],
                presets: vec![],
                fonts: vec![],
            },
            source_dir: None,
            html: "{% for c in project.contributors %}{{ c.name | monogram_colors }}{% endfor %}"
                .to_owned(),
        };
        let html = render_html(&template, &sample_context()).expect("renders");
        assert!(html.contains("\"bg\""), "bg key serialized: {html}");
        assert!(html.contains("\"fg\""), "fg key serialized");
        assert!(html.contains("#ffffff"), "white foreground");
    }

    /// TDD — M3: blog-post renders the fixture post (title, author, date)
    /// and an explicit empty state without one.
    #[test]
    fn renders_blog_post_and_empty_state() {
        let html = render_id("blog-post", &sample_context()).expect("renders");
        assert!(
            html.contains("OG images without a browser: the pure-Rust pipeline"),
            "post title missing"
        );
        assert!(html.contains("elcoosp"), "author missing");
        assert!(html.contains("2026-10-12"), "date missing");

        let mut project = fixtures::sample_project();
        project.post = None;
        let html = render_id("blog-post", &context_for(&project)).expect("renders");
        assert!(
            html.contains("Configure a post in [project.post]"),
            "empty state missing"
        );
    }

    /// TDD — M3: changelog renders the newest versions first (top 4) and an
    /// explicit empty state without any.
    #[test]
    fn renders_changelog_versions_and_empty_state() {
        let html = render_id("changelog", &sample_context()).expect("renders");
        assert!(html.contains("v0.9.0"), "newest tag missing");
        assert!(html.contains("v0.6.0"), "oldest of top-4 missing");
        assert!(!html.contains("v0.5"), "beyond top-4 must not render");
        assert!(html.contains("Derived identity layer"), "headline missing");

        let mut project = fixtures::sample_project();
        project.versions.clear();
        let html = render_id("changelog", &context_for(&project)).expect("renders");
        assert!(html.contains("No versions yet"), "empty state missing");
    }

    /// TDD — M3: quote renders the citation and attribution; empty state
    /// without one.
    #[test]
    fn renders_quote_and_empty_state() {
        let html = render_id("quote", &sample_context()).expect("renders");
        assert!(
            html.contains("Replaced a whole hosted image service"),
            "quote text missing"
        );
        assert!(html.contains("octocat"), "attribution missing");
        assert!(html.contains("CTO, Example Inc"), "role missing");

        let mut project = fixtures::sample_project();
        project.quote = None;
        let html = render_id("quote", &context_for(&project)).expect("renders");
        assert!(
            html.contains("Configure a testimonial in [project.quote]"),
            "empty state missing"
        );
    }

    /// TDD — M3: org-card renders identity, repos count, focus chips and the
    /// member carousel track; empty state without an org.
    #[test]
    fn renders_org_card_and_empty_state() {
        let html = render_id("org-card", &sample_context()).expect("renders");
        assert!(
            html.contains("Open Graph Hub Images"),
            "org display name missing"
        );
        assert!(html.contains("@elcoosp"), "handle missing");
        assert!(html.contains("devtools"), "focus chip missing");
        // Monograms render initials only; the avatar stack shows each
        // member once (design system v2: single stack, not a doubled track).
        assert!(html.matches(">E<").count() >= 1, "member initials missing");

        let mut project = fixtures::sample_project();
        project.org = None;
        let html = render_id("org-card", &context_for(&project)).expect("renders");
        assert!(
            html.contains("Configure an organization in [project.org]"),
            "empty state missing"
        );
    }

    /// TDD — M3: repo-contributors carries the carousel preset end-to-end at
    /// the template layer (doubled track, shared keyframes).
    #[test]
    fn repo_contributors_supports_carousel() {
        let template = load("repo-contributors").expect("bundled");
        assert!(
            template.meta.animations.contains(&"carousel".to_owned()),
            "carousel declared"
        );
        let mut ctx = sample_context();
        ctx.animation = Some(AnimationPreset::Carousel);
        let html = render_html(&template, &ctx).expect("renders");
        assert!(html.contains("p-carousel-track"), "track missing");
        assert!(
            html.matches("elcoosp").count() >= 2,
            "doubled track expected"
        );

        // Static render keeps the plain grid (no track, no keyframes).
        let html = render_html(&template, &sample_context()).expect("renders");
        assert!(!html.contains("p-carousel-track"));
        assert!(!html.contains("@keyframes"));
    }

    /// TDD — M3: the loader never resolves outside `_shared/` (no escape
    /// hatch to arbitrary template names).
    #[test]
    fn loader_is_restricted_to_shared_dir() {
        let template = Template {
            id: "probe".to_owned(),
            meta: TemplateMeta {
                name: String::new(),
                description: String::new(),
                animations: vec![],
                presets: vec![],
                fonts: vec![],
            },
            source_dir: None,
            html: "{% include \"repo-classic/template.html\" %}".to_owned(),
        };
        let err = render_html(&template, &sample_context()).unwrap_err();
        assert_eq!(err.code(), "render_failure", "non-shared include rejected");
    }
}

#[cfg(test)]
mod import_context_probe {
    /// Design-system probe: `{% import … with context %}` must give shared
    /// macros access to the caller's root variables (`theme`, `brand`) —
    /// the `ui.root` composition primitive depends on it.
    #[test]
    fn import_with_context_exposes_root_vars() {
        let mut env = minijinja::Environment::new();
        env.add_template(
            "shared.html",
            "{% macro banner() %}<div class=\"tk-{{ theme }}\" data-brand=\"{{ brand }}\">x</div>{% endmacro %}",
        )
        .unwrap();
        env.add_template(
            "page.html",
            "{% import \"shared.html\" as ui with context %}{{ ui.banner() }}",
        )
        .unwrap();
        let out = env
            .render_str(
                "{% import \"shared.html\" as ui with context %}{{ ui.banner() }}",
                minijinja::context! { theme => "dark", brand => "acme" },
            )
            .unwrap();
        assert!(
            out.contains(r#"class="tk-dark""#),
            "theme reached the macro: {out}"
        );
        assert!(
            out.contains(r#"data-brand="acme""#),
            "brand reached the macro: {out}"
        );
    }
}
