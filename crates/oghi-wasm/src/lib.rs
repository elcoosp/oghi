//! WebAssembly binding for the oghi render pipeline (ADR-45).
//!
//! The browser gets the **exact same** rendering stack as the server: the
//! bundled 68-template gallery, the ADR-44 OKLCH seed-derived identity, the
//! ADR-36 font packs and the Takumi engine — one source, zero re-implementation.
//! The SPA uses it for instant live previews (studio controls, brand kit,
//! template detail), including fully offline / demo-mode browsing where no
//! server render can answer.
//!
//! Static PNG only: animated timelines stay a server-side concern (the
//! SPEC §11 encoder budgets are tuned there); the SPA falls back to the
//! server's animated WebP when a backend is reachable.

use std::sync::OnceLock;

use wasm_bindgen::prelude::*;

use oghi_core::{BrandKit, OutputFormat, ProjectData, RenderSpec, StaticFormat};
use oghi_render::{RenderRequest, Renderer};

/// The font-primed renderer, built once per page load.
fn renderer() -> &'static Renderer {
    static RENDERER: OnceLock<Renderer> = OnceLock::new();
    RENDERER.get_or_init(|| {
        let mut renderer = Renderer::new();
        for font in oghi_render::fonts::bundled() {
            // A font that fails to decode must never take the whole
            // preview down — skip it; the template falls back to a
            // registered family.
            let _ = renderer.load_font(font.bytes.to_vec());
        }
        renderer
    })
}

/// Renders one card with the identical server pipeline.
///
/// `spec_json` is a [`oghi_core::RenderSpec`], `project_json` a
/// [`oghi_core::ProjectData`], `brand_json` a [`oghi_core::BrandKit`] (may
/// be `null`). Returns PNG bytes.
///
/// # Errors
/// Returns a JS `Error` carrying the domain error message (unknown
/// template, invalid dimensions, parse failures, …).
#[wasm_bindgen(js_name = renderPng)]
pub fn render_png(
    spec_json: &str,
    project_json: &str,
    brand_json: &str,
    prefers_dark: bool,
    watermark: bool,
) -> Result<Vec<u8>, JsValue> {
    let spec: RenderSpec = serde_json::from_str(spec_json)
        .map_err(|err| JsValue::from_str(&format!("spec: {err}")))?;
    if matches!(spec.format, OutputFormat::Animated(_)) {
        return Err(JsValue::from_str(
            "animated output renders server-side — preview the static PNG here",
        ));
    }
    let project: ProjectData = serde_json::from_str(project_json)
        .map_err(|err| JsValue::from_str(&format!("project: {err}")))?;
    let brand: BrandKit = if brand_json.is_empty() || brand_json == "null" {
        BrandKit::default()
    } else {
        serde_json::from_str(brand_json)
            .map_err(|err| JsValue::from_str(&format!("brand: {err}")))?
    };
    let spec = RenderSpec {
        format: OutputFormat::Static(StaticFormat::Png),
        ..spec
    };
    let request = RenderRequest {
        spec: &spec,
        project: &project,
        brand: &brand,
        prefers_dark,
        watermark,
        gif_fps: None,
    };
    renderer()
        .render(&request)
        .map(|out| out.bytes)
        .map_err(|err| JsValue::from_str(&err.to_string()))
}

/// Lists every bundled template id (the SPA catalog cross-checks its
/// static table against the engine it is actually previewing with).
#[wasm_bindgen(js_name = templateIds)]
pub fn template_ids() -> Vec<JsValue> {
    oghi_templates::ids()
        .into_iter()
        .map(JsValue::from_str)
        .collect()
}
