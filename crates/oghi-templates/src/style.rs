//! Named style presets — the art-direction layer (ADR-35).
//!
//! The palette (ADR-33) owns the *color* identity; a style owns the *chrome
//! language*: geometry (radius scale), surface treatment (glass vs flat),
//! light physics (glow/spot/beam on or off), decor layers (mesh, drafting
//! grid, CRT scanlines, seam, frame), and typographic voice (sans vs mono).
//!
//! Styles are orthogonal to everything else — any style × any palette × any
//! theme composes coherently, because a style never introduces a color of
//! its own. Each style re-issues **existing design tokens** at the card
//! root (after the identity vars, so it wins the cascade), and flips decor
//! flags that the shared macros consult. Components never branch on the
//! style name: swapping `?style=blueprint` restyles every template through
//! the same component library.
//!
//! Precedence (highest wins):
//! 1. explicit token overrides inline in templates (`extra` style attr)
//! 2. named style preset (`brand.style` / `--style` / `?style=`)
//! 3. the default preset (`graphite` — the established look, a strict no-op)

use oghi_core::{CoreError, Result};
use serde::{Deserialize, Serialize};

/// Default preset when nothing is configured: the established graphite look.
pub const DEFAULT_STYLE: &str = "graphite";

/// Every bundled style name, sorted (validation + docs + error messages).
pub const STYLE_NAMES: &[&str] = &["blueprint", "editorial", "graphite", "terminal"];

/// A resolved style: token overrides + decor flags a card renders with.
///
/// The many bools ARE the surface: each is one decor layer the shared
/// macros consult. Packing them into bitflags would trade readability
/// for nothing — the struct is built once per render.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StyleSpec {
    /// Resolved style name (for provenance/debug renders).
    pub name: String,
    /// CSS custom-property overrides appended to the root style attribute
    /// AFTER the identity vars — they win the cascade without touching
    /// `palette.rs`. Empty for `graphite` (the golden-stable default).
    pub vars: String,
    /// Emit the drafting grid (columns + dots) from the card root.
    pub grid: bool,
    /// Emit the CRT scanline layer from the card root.
    pub scanlines: bool,
    /// `ui.mesh` renders its wash (false = the macro returns empty).
    pub mesh: bool,
    /// `ui.spotlight` renders the stage wash.
    pub spotlight: bool,
    /// `ui.vignette` renders the edge falloff.
    pub vignette: bool,
    /// `ui.beam` renders the light shaft.
    pub beam: bool,
    /// `ui.dots` renders the dot field.
    pub dots: bool,
    /// `ui.frame` renders the top light seam.
    pub seam: bool,
    /// `ui.frame` chrome: `solid` hairline, `dashed` (drafting), or `none`.
    pub frame: String,
}

/// Token overrides per style per theme. The strings are appended verbatim
/// to the root style attribute — authored here once so every template and
/// component inherits the same chrome language.
fn style_vars(name: &str, theme: &str) -> String {
    let dark = theme != "light";
    match name {
        // Engineering drawing: sharp corners, flat surfaces, no light
        // physics, drafting grid, dashed frame, mono annotations.
        "blueprint" => {
            let surface = if dark {
                "--surface: rgba(255, 255, 255, 0.03); --surface-2: rgba(255, 255, 255, 0.06);"
            } else {
                "--surface: rgba(255, 255, 255, 0.55); --surface-2: #ffffff;"
            };
            format!(
                "--r-sm: 4px; --r-md: 6px; --r-lg: 8px; --r-xl: 10px; \
                 {surface} \
                 --shadow-ambient: none; --shadow-panel: none; --shadow-raised: none; \
                 --glow: transparent; --spot: transparent; --beam: transparent; \
                 --sheen: transparent; \
                 --font-sans: 'Geist Mono', 'DejaVu Sans Mono', 'DejaVu Sans', monospace;"
            )
        }
        // Print spread: near-square corners, hairline rules on bare paper,
        // no shadows, no glow — typography and whitespace do the work.
        "editorial" => {
            let surface = if dark {
                "--surface: rgba(255, 255, 255, 0.02); --surface-2: rgba(255, 255, 255, 0.05);"
            } else {
                "--surface: rgba(255, 255, 255, 0.4); --surface-2: #ffffff;"
            };
            format!(
                "--r-sm: 2px; --r-md: 3px; --r-lg: 4px; --r-xl: 6px; \
                 {surface} \
                 --shadow-ambient: none; --shadow-panel: none; --shadow-raised: none; \
                 --glow: transparent; --spot: transparent; --beam: transparent; \
                 --sheen: transparent;"
            )
        }
        // CRT console: small radii, flat dark glass, scanlines, mono voice,
        // edge falloff kept (the tube's vignette).
        "terminal" => {
            let surface = if dark {
                "--surface: rgba(255, 255, 255, 0.04); --surface-2: rgba(255, 255, 255, 0.07);"
            } else {
                "--surface: rgba(255, 255, 255, 0.5); --surface-2: #ffffff;"
            };
            format!(
                "--r-sm: 4px; --r-md: 6px; --r-lg: 8px; --r-xl: 12px; \
                 {surface} \
                 --shadow-ambient: none; --shadow-panel: none; --shadow-raised: none; \
                 --glow: transparent; --spot: transparent; --beam: transparent; \
                 --sheen: transparent; \
                 --font-sans: 'Geist Mono', 'DejaVu Sans Mono', 'DejaVu Sans', monospace;"
            )
        }
        // The catch-all IS graphite (the established look: identity vars +
        // tokens.css are the whole story — no overrides, byte-identical to
        // the pre-style renders). `resolve_style` rejects unknown names
        // before this table runs, so a bad preset can never reach here.
        _ => String::new(),
    }
}

/// Decor-flag table per style (theme-independent).
fn style_flags(name: &str) -> (bool, bool, bool, bool, bool, bool, bool, bool, String) {
    // (grid, scanlines, mesh, spotlight, vignette, dots, beam, seam, frame)
    match name {
        "blueprint" => (
            true,
            false,
            false,
            false,
            false,
            false,
            false,
            false,
            "dashed".to_owned(),
        ),
        "editorial" => (
            false,
            false,
            false,
            false,
            false,
            false,
            false,
            false,
            "solid".to_owned(),
        ),
        "terminal" => (
            false,
            true,
            false,
            false,
            true,
            false,
            false,
            false,
            "solid".to_owned(),
        ),
        // graphite: everything on — the pre-style rendering.
        _ => (
            false,
            false,
            true,
            true,
            true,
            true,
            true,
            true,
            "solid".to_owned(),
        ),
    }
}

/// Resolves the style spec for a card.
///
/// # Errors
/// [`CoreError::InvalidStyle`] when `name` is no bundled preset.
pub fn resolve_style(name: Option<&str>, theme: &str) -> Result<StyleSpec> {
    let name = name.unwrap_or(DEFAULT_STYLE);
    if !STYLE_NAMES.contains(&name) {
        return Err(CoreError::InvalidStyle {
            style: name.to_owned(),
            valid: STYLE_NAMES.join(", "),
        });
    }
    let (grid, scanlines, mesh, spotlight, vignette, dots, beam, seam, frame) = style_flags(name);
    Ok(StyleSpec {
        name: name.to_owned(),
        vars: style_vars(name, theme),
        grid,
        scanlines,
        mesh,
        spotlight,
        vignette,
        dots,
        beam,
        seam,
        frame,
    })
}

/// Brand-shaped input the `style_ctx` template global accepts.
#[derive(Debug, Default, Deserialize)]
struct StyleArgs {
    style: Option<String>,
}

/// Registers the `style_ctx` global on a `MiniJinja` environment:
/// `{{ style_ctx(theme, brand) }}` → the [`StyleSpec`] fields as a dict.
///
/// # Errors
/// Unknown style names surface as render errors naming the valid set.
pub fn apply_style_globals(env: &mut minijinja::Environment<'_>) {
    env.add_global(
        "style_ctx",
        minijinja::Value::from_function(
            |theme: String,
             brand: Option<minijinja::Value>|
             -> Result<minijinja::Value, minijinja::Error> {
                let args: StyleArgs = match brand {
                    Some(value) => {
                        serde_json::from_value(serde_json::to_value(&value).map_err(|err| {
                            minijinja::Error::new(
                                minijinja::ErrorKind::InvalidOperation,
                                format!("style_ctx(brand): {err}"),
                            )
                        })?)
                        .map_err(|err| {
                            minijinja::Error::new(
                                minijinja::ErrorKind::InvalidOperation,
                                format!("style_ctx(brand): {err}"),
                            )
                        })?
                    }
                    None => StyleArgs::default(),
                };
                resolve_style(args.style.as_deref(), &theme)
                    .map(minijinja::Value::from_serialize)
                    .map_err(|err| {
                        minijinja::Error::new(
                            minijinja::ErrorKind::InvalidOperation,
                            err.to_string(),
                        )
                    })
            },
        ),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    /// TDD: every bundled style resolves on both themes.
    #[test]
    fn every_style_resolves_on_both_themes() {
        for name in STYLE_NAMES {
            for theme in ["dark", "light"] {
                let spec = resolve_style(Some(name), theme)
                    .unwrap_or_else(|err| panic!("{name}/{theme}: {err}"));
                assert_eq!(spec.name, *name);
            }
        }
    }

    /// TDD: nothing selected resolves to graphite.
    #[test]
    fn none_defaults_to_graphite() {
        let spec = resolve_style(None, "dark").unwrap();
        assert_eq!(spec.name, "graphite");
    }

    /// TDD: graphite is a strict no-op — empty vars, every decor flag on,
    /// solid frame. This is what keeps the committed golden hashes stable.
    #[test]
    fn graphite_is_a_noop() {
        for theme in ["dark", "light"] {
            let spec = resolve_style(Some("graphite"), theme).unwrap();
            assert_eq!(spec.vars, "");
            assert!(spec.mesh && spec.spotlight && spec.vignette);
            assert!(spec.dots && spec.seam && spec.beam);
            assert!(!spec.grid && !spec.scanlines);
            assert_eq!(spec.frame, "solid");
        }
    }

    /// TDD: unknown style fails fast, naming the valid set.
    #[test]
    fn unknown_style_errors_with_valid_names() {
        let err = resolve_style(Some("sketchy"), "dark").unwrap_err();
        let rendered = err.to_string();
        assert!(rendered.contains("sketchy"), "{rendered}");
        assert!(rendered.contains("blueprint"), "{rendered}");
        assert_eq!(err.code(), "invalid_style");
    }

    /// TDD: blueprint flattens the physics (transparent glow/spot/beam,
    /// no shadows), sharpens the radii, flips to mono and the drafting
    /// grid with a dashed frame.
    #[test]
    fn blueprint_flattens_and_sharpens() {
        let spec = resolve_style(Some("blueprint"), "dark").unwrap();
        assert!(spec.vars.contains("--r-lg: 8px;"), "{}", spec.vars);
        assert!(spec.vars.contains("--shadow-panel: none;"));
        assert!(spec.vars.contains("--spot: transparent;"));
        assert!(spec.vars.contains("--font-sans: 'Geist Mono'"));
        assert!(spec.grid);
        assert!(!spec.mesh && !spec.spotlight && !spec.vignette);
        assert!(!spec.seam);
        assert_eq!(spec.frame, "dashed");
    }

    /// TDD: terminal keeps the vignette (tube falloff), adds scanlines,
    /// mono voice, flat chrome, solid frame.
    #[test]
    fn terminal_is_scanlined_mono() {
        let spec = resolve_style(Some("terminal"), "dark").unwrap();
        assert!(spec.scanlines);
        assert!(spec.vignette);
        assert!(spec.vars.contains("--font-sans: 'Geist Mono'"));
        assert!(!spec.mesh && !spec.spotlight);
        assert_eq!(spec.frame, "solid");
    }

    /// TDD: editorial is the print mode — everything off, near-square
    /// corners, sans voice, solid hairline frame.
    #[test]
    fn editorial_is_print() {
        let spec = resolve_style(Some("editorial"), "light").unwrap();
        assert!(!spec.grid && !spec.scanlines);
        assert!(!spec.mesh && !spec.spotlight && !spec.vignette && !spec.dots && !spec.seam);
        assert_eq!(spec.frame, "solid");
        assert!(spec.vars.contains("--r-lg: 4px;"));
        assert!(!spec.vars.contains("Geist Mono"));
    }

    /// TDD: surfaces are theme-aware — dark styles use translucent white
    /// glass, light styles sit on white chrome.
    #[test]
    fn surfaces_differ_per_theme() {
        let dark = resolve_style(Some("editorial"), "dark").unwrap();
        let light = resolve_style(Some("editorial"), "light").unwrap();
        assert!(dark.vars.contains("--surface: rgba(255, 255, 255, 0.02)"));
        assert!(light.vars.contains("--surface-2: #ffffff"));
        assert_ne!(dark.vars, light.vars);
    }

    /// TDD: the `style_ctx` global resolves through a `MiniJinja`
    /// environment with the merged brand shape templates actually pass.
    #[test]
    fn style_global_resolves_in_env() {
        let mut env = minijinja::Environment::new();
        apply_style_globals(&mut env);
        env.add_template(
            "t",
            "{{ style_ctx(theme, brand).name }}/{{ style_ctx(theme, brand).frame }}",
        )
        .unwrap();
        let out = env
            .get_template("t")
            .unwrap()
            .render(minijinja::context! {
                theme => "dark",
                brand => minijinja::Value::from_serialize(serde_json::json!({
                    "style": "blueprint",
                })),
            })
            .unwrap();
        assert_eq!(out, "blueprint/dashed");
    }

    /// TDD: the global degrades on a missing brand (renders graphite).
    #[test]
    fn style_global_handles_missing_brand() {
        let mut env = minijinja::Environment::new();
        apply_style_globals(&mut env);
        env.add_template("t", "{{ style_ctx('light', none).name }}")
            .unwrap();
        let out = env
            .get_template("t")
            .unwrap()
            .render(minijinja::context! {})
            .unwrap();
        assert_eq!(out, "graphite");
    }
}
