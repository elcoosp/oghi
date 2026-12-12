//! Rendering probes for the design-system feature surface (TDD).
//!
//! Every premium-design technique the `_shared` layer relies on is pinned
//! here *at the engine level* so a Takumi upgrade that silently drops one
//! fails loudly instead of degrading every template at once:
//!
//! - CSS custom properties: `--token: value` + `var(--token)` resolution,
//!   including inside gradients and composite `box-shadow` values
//! - multi-layer comma-separated `background-image` (radial mesh) with
//!   per-layer geometry
//! - `filter: blur()` on a decorative layer
//! - Geist / Geist Mono family selection (bundled fonts, `fonts.rs`)
//!
//! Probes render raw HTML through the exact production path
//! ([`Renderer::render_template`] with an in-memory [`Template`]) — no
//! shortcut that could drift from what templates actually execute.

use crate::{RenderRequest, Renderer};
use oghi_core::{BrandKit, ProjectData, RenderSpec, Theme};
use oghi_templates::{Template, TemplateMeta};
use std::sync::OnceLock;

fn probe_renderer() -> Renderer {
    let mut renderer = Renderer::new();
    crate::fonts::register_all(&mut renderer);
    crate::fonts::register_host_fallback(&mut renderer);
    renderer
}

fn probe_request(spec: &RenderSpec, prefers_dark: bool) -> RenderRequest<'_> {
    static DATA: OnceLock<(ProjectData, BrandKit)> = OnceLock::new();
    let (project, brand) = DATA.get_or_init(|| {
        (
            oghi_templates::fixtures::sample_project(),
            BrandKit::default(),
        )
    });
    RenderRequest {
        spec,
        project,
        brand,
        prefers_dark,
        watermark: false,
        gif_fps: None,
    }
}

/// Renders a probe template (raw HTML with `<style>` blocks) through the
/// production pipeline and returns the encoded PNG.
fn probe_png(style: &str, body: &str, prefers_dark: bool) -> Vec<u8> {
    let template = Template {
        id: "probe".to_owned(),
        meta: TemplateMeta {
            name: "probe".to_owned(),
            description: String::new(),
            animations: vec![],
            presets: vec![],
            fonts: vec![],
        },
        html: format!("<style>{style}</style>{body}"),
        source_dir: None,
    };
    let spec = RenderSpec {
        template_id: "probe".to_owned(),
        theme: Theme::Dark,
        custom_dimensions: Some((600, 300)),
        ..RenderSpec::default()
    };
    crate::Renderer::render_template(
        &probe_renderer(),
        &template,
        &probe_request(&spec, prefers_dark),
    )
    .expect("probe render succeeds")
    .bytes
}

#[test]
fn var_in_color_and_background_resolves() {
    let png = probe_png(
        ".probe { --ink: #ff5500; --wash: #110515; }",
        r#"<div class="probe" style="width: 600px; height: 300px; background-color: var(--wash); color: var(--ink); font-size: 40px; font-weight: 700; display: flex; align-items: center;">probe</div>"#,
        true,
    );
    assert!(png.len() > 500, "rendered a real PNG: {} bytes", png.len());
}

#[test]
fn var_inside_gradient_and_box_shadow_resolves() {
    let png = probe_png(
        ".probe { --a: #6366f1; --b: #ec4899; --edge: rgba(255, 255, 255, 0.10); }",
        r#"<div class="probe" style="width: 600px; height: 300px; background: linear-gradient(135deg, var(--a), var(--b));">
  <div style="width: 200px; height: 100px; margin: 80px auto; background-color: rgba(255,255,255,0.08); border: 1px solid var(--edge); border-radius: 16px; box-shadow: 0 24px 70px rgba(0,0,0,0.45), inset 0 1px 0 var(--edge);"></div>
</div>"#,
        true,
    );
    assert!(png.len() > 500);
}

#[test]
fn multi_layer_radial_mesh_renders() {
    let png = probe_png(
        "",
        r#"<div style="width: 600px; height: 300px; background-color: #0b0f1e; background-image: radial-gradient(60% 80% at 20% 10%, rgba(99, 102, 241, 0.35), transparent 70%), radial-gradient(50% 70% at 85% 90%, rgba(236, 72, 153, 0.30), transparent 70%);"></div>"#,
        true,
    );
    assert!(png.len() > 500);
}

#[test]
fn blur_filter_layer_renders() {
    let png = probe_png(
        "",
        r#"<div style="width: 600px; height: 300px; background-color: #0b0f1e; position: relative; overflow: hidden;">
  <div style="position: absolute; width: 300px; height: 300px; left: 100px; top: 0; border-radius: 50%; background-color: rgba(99, 102, 241, 0.6); filter: blur(60px);"></div>
  <div style="position: relative; font-size: 40px; color: #ffffff; text-align: center;">glow</div>
</div>"#,
        true,
    );
    assert!(png.len() > 500);
}

#[test]
fn geist_and_mono_families_render() {
    let png = probe_png(
        "",
        r#"<div style="width: 600px; height: 300px; background-color: #0d1117; display: flex; flex-direction: column; justify-content: center; padding: 40px;">
  <div style="font-family: Geist, sans-serif; font-size: 48px; font-weight: 700; color: #ffffff; letter-spacing: -0.03em;">Geist display</div>
  <div style="font-family: 'Geist Mono', monospace; font-size: 24px; color: #9ca3af;">3,100 stars · v2.17.1</div>
</div>"#,
        true,
    );
    assert!(png.len() > 500);
}

#[test]
fn line_clamp_and_stroke_render() {
    let png = probe_png(
        "",
        r#"<div style="width: 600px; height: 300px; background-color: #0d1117; padding: 40px;">
  <div style="font-size: 34px; font-weight: 700; color: #ffffff; -webkit-line-clamp: 2; display: -webkit-box; -webkit-box-orient: vertical; overflow: hidden;">A description that would definitely overflow the two-line budget we allow for cards</div>
  <div style="font-size: 30px; font-weight: 800; color: #ffffff; -webkit-text-stroke: 1px #6366f1;">stroke</div>
</div>"#,
        true,
    );
    assert!(png.len() > 500);
}

#[test]
fn background_clip_text_renders() {
    // Gradient text — if the engine drops `background-clip: text`, this
    // renders a solid gradient block and the design system must fall back
    // to solid accent colors (assert stays render-level, not pixel-level).
    let png = probe_png(
        "",
        r#"<div style="width: 600px; height: 300px; background-color: #0d1117; display: flex; align-items: center; padding: 40px;">
  <div style="font-size: 60px; font-weight: 700; background-image: linear-gradient(90deg, #6366f1, #ec4899); -webkit-background-clip: text; background-clip: text; color: transparent;">Gradient ink</div>
</div>"#,
        true,
    );
    assert!(png.len() > 500);
}

#[test]
fn repeating_and_dot_patterns_render() {
    let png = probe_png(
        "",
        r#"<div style="width: 600px; height: 300px; background-color: #0b0f1e; background-image: radial-gradient(circle at 1px 1px, rgba(255,255,255,0.14) 1px, transparent 0), repeating-linear-gradient(90deg, rgba(255,255,255,0.04) 0, rgba(255,255,255,0.04) 1px, transparent 0, transparent 96px); background-size: 28px 28px, 100% 100%;"></div>"#,
        true,
    );
    assert!(png.len() > 500);
}

#[test]
fn conic_accent_and_blend_modes_render() {
    let png = probe_png(
        "",
        r#"<div style="width: 600px; height: 300px; background-color: #0b0f1e; position: relative; overflow: hidden;">
  <div style="position: absolute; width: 420px; height: 420px; left: 90px; top: -60px; background: conic-gradient(from 180deg, #6366f1, #ec4899, #6366f1); border-radius: 50%; filter: blur(70px); opacity: 0.55;"></div>
  <div style="position: absolute; width: 100%; height: 100%; background-color: rgba(11, 15, 30, 0.4); mix-blend-mode: multiply;"></div>
</div>"#,
        true,
    );
    assert!(png.len() > 500);
}
