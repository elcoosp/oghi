//! Named palette presets and the derived-identity resolver (ADR-33).
//!
//! One accent pair per palette per theme; everything else on the card —
//! glow, spotlight, beam, mesh wash, on-accent ink — is *derived* from the
//! resolved accents. No template or component ever hardcodes a brand hue,
//! so `?palette=ember` (or `--color accent=…`) restyles the entire light
//! stage coherently.
//!
//! Precedence (highest wins):
//! 1. explicit `primary` / `accent` colors (Brand Kit or palette overrides)
//! 2. named palette preset (`brand.palette`)
//! 3. the default preset (`cobalt`)

use oghi_core::{CoreError, Result};
use serde::{Deserialize, Serialize};

/// Default preset when nothing is configured: graphite canvas + cobalt pair.
pub const DEFAULT_PALETTE: &str = "cobalt";

/// Every bundled palette name, sorted (validation + docs + error messages).
pub const PALETTE_NAMES: &[&str] = &[
    "cobalt", "ember", "forest", "grape", "mono", "ocean", "rose",
];

/// A resolved accent pair: the only two inputs the identity layer needs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccentPair {
    /// Primary accent (chips, glow, spotlight source).
    pub accent: String,
    /// Secondary accent (gradient end).
    pub accent2: String,
}

/// Palette table: accent pair per theme. Neutrals and canvases stay on the
/// theme (tokens.css); a palette owns *only* its accent identity.
fn accent_pair(name: &str, theme: &str) -> Option<AccentPair> {
    // (dark accent, dark accent-2, light accent, light accent-2)
    let (dark, light) = match name {
        // Default: graphite canvas + cobalt — confident, never generic-purple.
        "cobalt" => (("#4d8dff", "#86b6ff"), ("#1d4ed8", "#3b82f6")),
        // Sky → teal.
        "ocean" => (("#38bdf8", "#2dd4bf"), ("#0369a1", "#0e7490")),
        // Copper → amber: the warm, workshop feel.
        "ember" => (("#fb923c", "#fbbf24"), ("#c2410c", "#b45309")),
        // Emerald: the open-source green, elevated.
        "forest" => (("#10b981", "#34d399"), ("#047857", "#059669")),
        // Opt-in pink, chosen deliberately.
        "rose" => (("#fb7185", "#fda4af"), ("#be123c", "#e11d48")),
        // Purple lives here — opt-in, tonal, never the default.
        "grape" => (("#a78bfa", "#c4b5fd"), ("#6d28d9", "#7c3aed")),
        // Pure zinc: the Vercel mode. Light accents ⇒ on-accent ink flips dark.
        "mono" => (("#e4e4e7", "#ffffff"), ("#18181b", "#52525b")),
        _ => return None,
    };
    let (accent, accent2) = if theme == "light" { light } else { dark };
    Some(AccentPair {
        accent: accent.to_owned(),
        accent2: accent2.to_owned(),
    })
}

/// The fully derived identity a card renders with. Everything except the
/// two accent hexes is an alpha-derived CSS value (see `derive`).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Identity {
    /// Resolved palette name (for provenance/debug renders).
    pub palette: String,
    /// Primary accent hex (wins over the preset when set explicitly).
    pub accent: String,
    /// Secondary accent hex.
    pub accent2: String,
    /// Readable ink on the accent gradient (Rec.601 luma pick).
    pub on_accent: String,
    /// Glow orb color: `rgba(accent, 0.4 dark / 0.24 light)`.
    pub glow: String,
    /// Stage spotlight wash: `rgba(accent, 0.26 dark / 0.10 light)`.
    pub spot: String,
    /// Light beam shaft: `rgba(accent, 0.17 dark / 0.08 light)`.
    pub beam: String,
    /// Mesh backdrop: accent/accent-2/neutral radial triple.
    pub mesh: [String; 3],
}

/// Rec.601 luma → readable ink on a saturated background (shared with the
/// `on_color` filter; duplicated here to keep the module dependency-free).
fn on_accent_ink(hex: &str) -> String {
    match oghi_core_parse(hex) {
        Some((r, g, b)) => {
            #[allow(clippy::cast_precision_loss)]
            let luma = (0.299 * f64::from(r) + 0.587 * f64::from(g) + 0.114 * f64::from(b)) / 255.0;
            if luma > 0.55 {
                "#0d1117".to_owned()
            } else {
                "#ffffff".to_owned()
            }
        }
        None => "#ffffff".to_owned(),
    }
}

/// Thin wrapper so this module does not import crate-internal filter helpers.
fn oghi_core_parse(hex: &str) -> Option<(u8, u8, u8)> {
    let canonical = oghi_core::canonicalize_hex_color(hex).ok()?;
    let channel = |slice: &str| u8::from_str_radix(slice, 16).ok();
    Some((
        channel(&canonical[1..3])?,
        channel(&canonical[3..5])?,
        channel(&canonical[5..7])?,
    ))
}

/// `rgba(...)` string from a hex + alpha (clamped). Invalid hex passes
/// through unchanged — a bad brand color must never fail a render.
fn rgba(hex: &str, alpha: f64) -> String {
    let Some((r, g, b)) = oghi_core_parse(hex) else {
        return hex.to_owned();
    };
    format!("rgba({r}, {g}, {b}, {alpha:.3})")
}

/// Resolves the full identity for a card.
///
/// `palette` selects the preset (default when `None`); explicit
/// `primary`/`accent` colors override the preset's pair field by field.
/// Glow/spot/beam/mesh/on-accent ink are always derived from the *final*
/// accents, so any override recolors the whole light stage.
///
/// # Errors
/// [`CoreError::InvalidPalette`] when `palette` names no bundled preset.
pub fn resolve_identity(
    palette: Option<&str>,
    primary: Option<&str>,
    accent: Option<&str>,
    theme: &str,
) -> Result<Identity> {
    let dark = theme != "light";
    let name = palette.unwrap_or(DEFAULT_PALETTE);
    let Some(pair) = accent_pair(name, theme) else {
        return Err(CoreError::InvalidPalette {
            palette: name.to_owned(),
            valid: PALETTE_NAMES.join(", "),
        });
    };
    // Explicit colors win field-by-field over the preset.
    let primary_hex = primary.unwrap_or(&pair.accent).to_owned();
    let secondary_hex = accent.unwrap_or(&pair.accent2).to_owned();

    let (glow_a, spot_a, beam_a, mesh_primary_a, mesh_secondary_a) = if dark {
        (0.4, 0.26, 0.17, 0.34, 0.22)
    } else {
        (0.24, 0.10, 0.08, 0.20, 0.14)
    };
    // Third mesh layer stays neutral: depth without a third hue.
    let mesh3 = if dark {
        "rgba(255, 255, 255, 0.05)".to_owned()
    } else {
        "rgba(23, 28, 44, 0.05)".to_owned()
    };

    Ok(Identity {
        palette: name.to_owned(),
        on_accent: on_accent_ink(&primary_hex),
        glow: rgba(&primary_hex, glow_a),
        spot: rgba(&primary_hex, spot_a),
        beam: rgba(&primary_hex, beam_a),
        mesh: [
            rgba(&primary_hex, mesh_primary_a),
            rgba(&secondary_hex, mesh_secondary_a),
            mesh3,
        ],
        accent: primary_hex,
        accent2: secondary_hex,
    })
}

/// Brand-shaped input the `identity` template global accepts (the merged
/// brand view: Brand Kit fields + palette overrides).
#[derive(Debug, Default, Deserialize)]
struct BrandArgs {
    palette: Option<String>,
    primary: Option<String>,
    accent: Option<String>,
}

/// Registers the `identity` global on a `MiniJinja` environment:
/// `{{ identity(theme, brand) }}` → the [`Identity`] fields as a dict.
///
/// # Errors
/// Unknown palette names surface as render errors naming the valid set.
pub fn apply_design_globals(env: &mut minijinja::Environment<'_>) {
    env.add_global(
        "identity",
        minijinja::Value::from_function(
            |theme: String,
             brand: Option<minijinja::Value>|
             -> Result<minijinja::Value, minijinja::Error> {
                let brand: BrandArgs = match brand {
                    // `minijinja::Value` is `Serialize`; route through
                    // `serde_json` rather than relying on its deserializer.
                    Some(value) => {
                        serde_json::from_value(serde_json::to_value(&value).map_err(|err| {
                            minijinja::Error::new(
                                minijinja::ErrorKind::InvalidOperation,
                                format!("identity(brand): {err}"),
                            )
                        })?)
                        .map_err(|err| {
                            minijinja::Error::new(
                                minijinja::ErrorKind::InvalidOperation,
                                format!("identity(brand): {err}"),
                            )
                        })?
                    }
                    None => BrandArgs::default(),
                };
                resolve_identity(
                    brand.palette.as_deref(),
                    brand.primary.as_deref(),
                    brand.accent.as_deref(),
                    &theme,
                )
                .map(minijinja::Value::from_serialize)
                .map_err(|err| {
                    minijinja::Error::new(minijinja::ErrorKind::InvalidOperation, err.to_string())
                })
            },
        ),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    /// TDD: every bundled palette resolves on both themes with valid hex.
    #[test]
    fn every_palette_resolves_on_both_themes() {
        for name in PALETTE_NAMES {
            for theme in ["dark", "light"] {
                let identity = resolve_identity(Some(name), None, None, theme)
                    .unwrap_or_else(|err| panic!("{name}/{theme}: {err}"));
                assert_eq!(identity.palette, *name);
                assert!(oghie_core_ok(&identity.accent), "{name}/{theme} accent");
                assert!(oghie_core_ok(&identity.accent2), "{name}/{theme} accent2");
            }
        }
    }

    fn oghie_core_ok(hex: &str) -> bool {
        oghi_core::canonicalize_hex_color(hex).is_ok()
    }

    /// TDD: no palette defaults to cobalt (the anti-slop default).
    #[test]
    fn none_defaults_to_cobalt() {
        let identity = resolve_identity(None, None, None, "dark").unwrap();
        assert_eq!(identity.palette, "cobalt");
        assert_eq!(identity.accent, "#4d8dff");
    }

    /// TDD: explicit colors override the preset field-by-field and the
    /// derived light stage follows the override (no hardcoded indigo).
    #[test]
    fn explicit_colors_override_and_derive() {
        let identity = resolve_identity(Some("ember"), Some("#22d3ee"), None, "dark").unwrap();
        assert_eq!(identity.accent, "#22d3ee");
        assert_eq!(identity.accent2, "#fbbf24"); // preset end untouched
        assert!(
            identity.glow.starts_with("rgba(34, 211, 238,"),
            "{}",
            identity.glow
        );
        assert!(
            identity.mesh[0].starts_with("rgba(34, 211, 238,"),
            "{}",
            identity.mesh[0]
        );
        assert!(
            identity.mesh[1].starts_with("rgba(251, 191, 36,"),
            "{}",
            identity.mesh[1]
        );
    }

    /// TDD: unknown palette fails fast, naming the valid set.
    #[test]
    fn unknown_palette_errors_with_valid_names() {
        let err = resolve_identity(Some("slop"), None, None, "dark").unwrap_err();
        let rendered = err.to_string();
        assert!(rendered.contains("slop"), "{rendered}");
        assert!(rendered.contains("cobalt"), "{rendered}");
    }

    /// TDD: light accents (mono preset) flip on-accent ink to dark — white
    /// text on #e4e4e7 would be unreadable.
    #[test]
    fn on_accent_ink_flips_for_light_accents() {
        let mono = resolve_identity(Some("mono"), None, None, "dark").unwrap();
        assert_eq!(mono.on_accent, "#0d1117");
        let cobalt = resolve_identity(Some("cobalt"), None, None, "dark").unwrap();
        assert_eq!(cobalt.on_accent, "#ffffff");
    }

    /// TDD: light-physics alphas differ per theme (dark stage is stronger).
    #[test]
    fn light_physics_differ_per_theme() {
        let dark = resolve_identity(Some("cobalt"), None, None, "dark").unwrap();
        let light = resolve_identity(Some("cobalt"), None, None, "light").unwrap();
        assert_ne!(dark.glow, light.glow);
        assert_ne!(dark.spot, light.spot);
        assert_ne!(dark.beam, light.beam);
    }

    /// TDD: the `identity` global resolves through a `MiniJinja` environment
    /// with the merged brand view shape templates actually pass.
    #[test]
    fn identity_global_resolves_in_env() {
        let mut env = minijinja::Environment::new();
        apply_design_globals(&mut env);
        env.add_template("t", "{{ identity(theme, brand).accent }}")
            .unwrap();
        let out = env
            .get_template("t")
            .unwrap()
            .render(minijinja::context! {
                theme => "dark",
                brand => minijinja::Value::from_serialize(serde_json::json!({
                    "palette": "forest",
                })),
            })
            .unwrap();
        assert_eq!(out, "#10b981");
    }

    /// TDD: the global degrades on a missing brand (renders default cobalt).
    #[test]
    fn identity_global_handles_missing_brand() {
        let mut env = minijinja::Environment::new();
        apply_design_globals(&mut env);
        env.add_template("t", "{{ identity('light', none).palette }}")
            .unwrap();
        let out = env
            .get_template("t")
            .unwrap()
            .render(minijinja::context! {})
            .unwrap();
        assert_eq!(out, "cobalt");
    }
}
