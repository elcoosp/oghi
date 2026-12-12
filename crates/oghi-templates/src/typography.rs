//! Named font packs — the typography layer (ADR-36).
//!
//! The palette (ADR-33) owns the *color* identity and a style (ADR-35) owns
//! the *chrome* language; a font pack owns the *typographic voice*: the
//! sans/mono family pair a card renders with. Every bundled pair is chosen
//! to be coherent (each sans has a mono partner cut for the same job), so
//! swapping `?font=inter` restyles every template through the same tokens
//! without breaking the design system.
//!
//! Precedence (highest wins) — *explicit beats ambient*:
//! 1. explicit token overrides inline in templates (`extra` style attr)
//! 2. a named font pack or free-form stack (`brand.font` / `--font` /
//!    `?font=`) — appended AFTER the style vars, so a user's explicit font
//!    choice wins over a style's ambient mono voice
//! 3. the default pack (`geist`) — a strict no-op against the tokens.css
//!    defaults, which is what keeps the committed golden hashes stable
//!
//! Free-form stacks: any value that is not a bundled pack name is treated
//! as a raw CSS font-family stack (for faces loaded via `OGHI_FONTS_DIR`).
//! The stack is character-allowlisted before it ever reaches a template,
//! so no CSS can be injected through the font field.

use oghi_core::{CoreError, Result};
use serde::{Deserialize, Serialize};

/// Default pack when nothing is configured: the established Geist voice.
pub const DEFAULT_FONT: &str = "geist";

/// Every bundled font pack name, sorted (validation + docs + errors).
pub const FONT_NAMES: &[&str] = &[
    "geist",
    "geist-mono",
    "ibm-plex",
    "inter",
    "jetbrains-mono",
    "space-grotesk",
];

/// A resolved typographic voice: the sans/mono family pair a card uses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FontSpec {
    /// Resolved pack name (provenance/debug renders). `custom` for
    /// free-form stacks.
    pub name: String,
    /// CSS custom-property overrides appended to the root style attribute
    /// AFTER the style vars. Empty for `geist` (the golden-stable default).
    pub vars: String,
}

/// Family stacks per pack: `(sans, mono)`. The mono partner is part of the
/// pack so mono chips/terminals stay coherent with the sans voice.
fn font_stack(name: &str) -> Option<(&'static str, &'static str)> {
    match name {
        "geist" => Some(("Geist", "Geist Mono")),
        "geist-mono" => Some(("Geist Mono", "Geist Mono")),
        "inter" => Some(("Inter", "JetBrains Mono")),
        "ibm-plex" => Some(("IBM Plex Sans", "IBM Plex Mono")),
        "jetbrains-mono" => Some(("JetBrains Mono", "JetBrains Mono")),
        "space-grotesk" => Some(("Space Grotesk", "Space Mono")),
        _ => None,
    }
}

/// Character allowlist for free-form CSS font stacks. Anything outside
/// letters, digits, spaces, dashes, dots, commas, single/double quotes and
/// parentheses is rejected — CSS cannot be injected through the font field.
fn is_safe_stack(value: &str) -> bool {
    value
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || " \t-.,'\"()".contains(c))
}

/// Resolves the font spec for a card.
///
/// A bundled pack name resolves both the sans and mono stacks. Any other
/// value is treated as a free-form CSS stack for the sans voice (the mono
/// tokens stay at their theme defaults) after safety validation.
///
/// # Errors
/// - [`CoreError::UnsafeFontStack`] when a free-form stack contains
///   characters outside the allowlist.
/// - Free-form stacks never fail on unknown *family* names: the browser/
///   engine falls through the stack to the bundled faces, and self-host
///   users load custom faces via `OGHI_FONTS_DIR`.
pub fn resolve_font(name: Option<&str>) -> Result<FontSpec> {
    let Some(name) = name.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(FontSpec {
            name: DEFAULT_FONT.to_owned(),
            vars: String::new(),
        });
    };
    if let Some((sans, mono)) = font_stack(name) {
        if name == DEFAULT_FONT {
            // The default pack IS tokens.css — a strict no-op keeps the
            // golden hashes stable.
            return Ok(FontSpec {
                name: name.to_owned(),
                vars: String::new(),
            });
        }
        return Ok(FontSpec {
            name: name.to_owned(),
            vars: format!(
                "--font-sans: '{sans}', 'DejaVu Sans', sans-serif; \
                 --font-mono: '{mono}', 'DejaVu Sans Mono', 'DejaVu Sans', monospace;"
            ),
        });
    }
    if !is_safe_stack(name) {
        return Err(CoreError::UnsafeFontStack(name.to_owned()));
    }
    // Free-form stack: keep the author's exact spelling (quotes, commas),
    // append the bundled fallbacks so missing faces degrade gracefully.
    Ok(FontSpec {
        name: "custom".to_owned(),
        vars: format!("--font-sans: {name}, Geist, 'DejaVu Sans', sans-serif;"),
    })
}

/// Brand-shaped input the `font_ctx` template global accepts.
#[derive(Debug, Default, Deserialize)]
struct FontArgs {
    font: Option<String>,
}

/// Registers the `font_ctx` global on a `MiniJinja` environment:
/// `{{ font_ctx(brand) }}` → the [`FontSpec`] fields as a dict.
///
/// # Errors
/// Unsafe stacks surface as render errors; unknown pack names are treated
/// as free-form stacks by design (they may reference `OGHI_FONTS_DIR`
/// faces), so only genuinely unsafe values fail here.
pub fn apply_font_globals(env: &mut minijinja::Environment<'_>) {
    env.add_global(
        "font_ctx",
        minijinja::Value::from_function(
            |brand: Option<minijinja::Value>| -> Result<minijinja::Value, minijinja::Error> {
                let args: FontArgs = match brand {
                    Some(value) => {
                        serde_json::from_value(serde_json::to_value(&value).map_err(|err| {
                            minijinja::Error::new(
                                minijinja::ErrorKind::InvalidOperation,
                                format!("font_ctx(brand): {err}"),
                            )
                        })?)
                        .map_err(|err| {
                            minijinja::Error::new(
                                minijinja::ErrorKind::InvalidOperation,
                                format!("font_ctx(brand): {err}"),
                            )
                        })?
                    }
                    None => FontArgs::default(),
                };
                resolve_font(args.font.as_deref())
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

/// Validates a `font` value the way the render surface does (brand view,
/// CLI flag, URL param): named packs pass through, free-form stacks are
/// allowlist-checked. Returns the canonical (trimmed) value.
///
/// # Errors
/// [`CoreError::UnsafeFontStack`] for unsafe stacks.
pub fn validate_font(value: &str) -> Result<String> {
    let trimmed = value.trim();
    if FONT_NAMES.contains(&trimmed) || is_safe_stack(trimmed) {
        Ok(trimmed.to_owned())
    } else {
        Err(CoreError::UnsafeFontStack(trimmed.to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    /// TDD: every bundled pack resolves (sanity over the table itself).
    #[test]
    fn every_pack_resolves() {
        for name in FONT_NAMES {
            let spec = resolve_font(Some(name)).unwrap_or_else(|err| panic!("{name}: {err}"));
            assert_eq!(spec.name, *name);
        }
    }

    /// TDD: nothing selected resolves to geist with EMPTY vars — the
    /// golden-stable no-op contract.
    #[test]
    fn none_defaults_to_geist_noop() {
        let spec = resolve_font(None).unwrap();
        assert_eq!(spec.name, "geist");
        assert_eq!(spec.vars, "");
        let explicit = resolve_font(Some("geist")).unwrap();
        assert_eq!(explicit.vars, "");
    }

    /// TDD: a pack overrides BOTH voices, sans and mono.
    #[test]
    fn pack_overrides_both_voices() {
        let spec = resolve_font(Some("inter")).unwrap();
        assert!(spec.vars.contains("--font-sans: 'Inter'"), "{}", spec.vars);
        assert!(spec.vars.contains("--font-mono: 'JetBrains Mono'"));
        let mono = resolve_font(Some("geist-mono")).unwrap();
        assert!(mono.vars.contains("--font-sans: 'Geist Mono'"));
        assert!(mono.vars.contains("--font-mono: 'Geist Mono'"));
    }

    /// TDD: free-form stacks pass through for the sans voice only, with
    /// bundled fallbacks appended.
    #[test]
    fn free_form_stack_passes_through() {
        let spec = resolve_font(Some("\"OGHI Sans\", system-ui")).unwrap();
        assert_eq!(spec.name, "custom");
        assert!(
            spec.vars
                .contains("--font-sans: \"OGHI Sans\", system-ui, Geist,")
        );
        assert!(!spec.vars.contains("--font-mono"));
    }

    /// TDD: unsafe stacks are rejected before any template work happens.
    #[test]
    fn unsafe_stacks_rejected() {
        for bad in [
            "x; } * { background: url(evil) }",
            "<script>",
            "a}{b",
            "f(\"onerror=alert(1))",
        ] {
            let err = resolve_font(Some(bad)).unwrap_err();
            assert_eq!(err.code(), "unsafe_font_stack", "{bad}");
        }
    }

    /// TDD: the `font_ctx` global resolves through a `MiniJinja`
    /// environment with the merged brand shape templates actually pass.
    #[test]
    fn font_global_resolves_in_env() {
        let mut env = minijinja::Environment::new();
        apply_font_globals(&mut env);
        env.add_template("t", "{{ font_ctx(brand).name }}|{{ font_ctx(brand).vars }}")
            .unwrap();
        let out = env
            .get_template("t")
            .unwrap()
            .render(minijinja::context! {
                brand => minijinja::Value::from_serialize(serde_json::json!({
                    "font": "space-grotesk",
                })),
            })
            .unwrap();
        assert!(out.starts_with("space-grotesk|"), "{out}");
        assert!(out.contains("'Space Grotesk'"), "{out}");
    }

    /// TDD: the global degrades on a missing brand (renders geist).
    #[test]
    fn font_global_handles_missing_brand() {
        let mut env = minijinja::Environment::new();
        apply_font_globals(&mut env);
        env.add_template("t", "{{ font_ctx(none).name }}").unwrap();
        let out = env
            .get_template("t")
            .unwrap()
            .render(minijinja::context! {})
            .unwrap();
        assert_eq!(out, "geist");
    }

    /// TDD: `validate_font` accepts packs and safe stacks, rejects junk.
    #[test]
    fn validate_font_gates_the_surfaces() {
        assert_eq!(validate_font("ibm-plex").unwrap(), "ibm-plex");
        assert_eq!(
            validate_font(" 'My Face', serif ").unwrap(),
            "'My Face', serif"
        );
        assert!(validate_font("x}y{").is_err());
    }
}
