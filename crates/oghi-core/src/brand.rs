//! Brand Kit: the reusable identity applied to every template (SPEC §P0-16).

use serde::{Deserialize, Serialize};

use crate::error::{CoreError, Result};

/// Validates a hex color: `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`
/// (leading `#` optional). Returns the canonical `#rrggbb` (alpha kept when
/// provided) form.
///
/// # Errors
/// Returns [`CoreError::InvalidHexColor`] when the value is not valid hex.
pub fn canonicalize_hex_color(input: &str) -> Result<String> {
    let raw = input.trim().trim_start_matches('#').to_ascii_lowercase();
    let (rgb_part, alpha_part) = match raw.len() {
        3 | 4 => {
            let (rgb, alpha) = raw.split_at(3);
            (rgb, if alpha.is_empty() { None } else { Some(alpha) })
        }
        6 | 8 => {
            let (rgb, alpha) = raw.split_at(6);
            (rgb, if alpha.is_empty() { None } else { Some(alpha) })
        }
        _ => return Err(CoreError::InvalidHexColor(input.to_owned())),
    };
    if !rgb_part.bytes().all(|b| b.is_ascii_hexdigit())
        || alpha_part.is_some_and(|a| !a.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Err(CoreError::InvalidHexColor(input.to_owned()));
    }
    let expand3 = |s: &str| {
        s.bytes()
            .map(|b| char::from(b).to_string().repeat(2))
            .collect::<String>()
    };
    let rgb = if rgb_part.len() == 3 {
        expand3(rgb_part)
    } else {
        rgb_part.to_owned()
    };
    let alpha = alpha_part.map(|a| {
        if a.len() == 1 {
            expand3(a)
        } else {
            a.to_owned()
        }
    });
    Ok(match alpha {
        Some(a) => format!("#{rgb}{a}"),
        None => format!("#{rgb}"),
    })
}

/// Visual identity shared by every render of a user or org.
///
/// Stored per user (`brand_kits` table, SPEC §7) and injected in the template
/// context as `brand`. Templates must degrade gracefully on every `None`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BrandKit {
    /// Primary brand color (canonical `#rrggbb`).
    pub primary: Option<String>,
    /// Accent color for highlights/badges.
    pub accent: Option<String>,
    /// Background color; templates fall back to their theme default.
    pub background: Option<String>,
    /// Foreground text color.
    pub text: Option<String>,
    /// Named palette preset selecting the accent identity (ADR-33):
    /// `cobalt` (default), `ocean`, `ember`, `forest`, `rose`, `grape`, `mono`.
    /// Explicit `primary`/`accent` colors still win field-by-field.
    pub palette: Option<String>,
    /// Named style preset selecting the chrome language (ADR-35):
    /// `graphite` (default), `blueprint`, `editorial`, `terminal`. Orthogonal
    /// to `palette` — any style composes with any palette on any theme.
    pub style: Option<String>,
    /// Font family name, resolved against bundled fonts (SPEC §6.3).
    pub font: Option<String>,
    /// Absolute URL of the uploaded logo (Pro tier, SPEC §6.8).
    pub logo_url: Option<String>,
    /// Small footer text (e.g. org name) rendered bottom-left.
    pub footer_text: Option<String>,
    /// Corner style hint passed through to templates (`rounded`, `squircle`…).
    pub corner_style: Option<String>,
}

impl Default for BrandKit {
    /// Fully empty kit — templates use their own theme defaults.
    fn default() -> Self {
        Self {
            primary: None,
            accent: None,
            background: None,
            text: None,
            palette: None,
            style: None,
            font: None,
            logo_url: None,
            footer_text: None,
            corner_style: None,
        }
    }
}

impl BrandKit {
    /// Validates every color field and canonicalizes it to `#rrggbb[aa]`.
    ///
    /// # Errors
    /// Returns [`CoreError::InvalidHexColor`] naming the offending field.
    pub fn validate(&mut self) -> Result<()> {
        let fields = [
            ("primary", &mut self.primary),
            ("accent", &mut self.accent),
            ("background", &mut self.background),
            ("text", &mut self.text),
        ];
        for (name, value) in fields {
            if let Some(color) = value.as_mut() {
                *color = canonicalize_hex_color(color)
                    .map_err(|_| CoreError::InvalidHexColor(format!("{name}: {color}")))?;
            }
        }
        if let Some(palette) = self.palette.as_deref() {
            if !palette
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            {
                return Err(CoreError::InvalidPalette {
                    palette: palette.to_owned(),
                    valid: "lowercase letters, digits and dashes".to_owned(),
                });
            }
        }
        if let Some(style) = self.style.as_deref() {
            if !style
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            {
                return Err(CoreError::InvalidStyle {
                    style: style.to_owned(),
                    valid: "lowercase letters, digits and dashes".to_owned(),
                });
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    /// TDD: 3/6/8-digit hex colors canonicalize; short forms expand.
    #[test]
    fn hex_colors_canonicalize() {
        assert_eq!(canonicalize_hex_color("#0f8").unwrap(), "#00ff88");
        assert_eq!(canonicalize_hex_color("0f8").unwrap(), "#00ff88");
        assert_eq!(canonicalize_hex_color("#1A2B3C").unwrap(), "#1a2b3c");
        assert_eq!(canonicalize_hex_color("1a2b3c80").unwrap(), "#1a2b3c80");
        assert_eq!(canonicalize_hex_color("#abc").unwrap(), "#aabbcc");
    }

    /// TDD: invalid colors are rejected with the offending value.
    #[test]
    fn invalid_hex_colors_rejected() {
        for bad in ["", "#12", "#12345", "zzzzzz", "#1a2b3g"] {
            assert!(
                canonicalize_hex_color(bad).is_err(),
                "expected `{bad}` to be rejected"
            );
        }
    }

    /// TDD: `validate()` canonicalizes every color field in place.
    #[test]
    fn brand_kit_validates_all_color_fields() {
        let mut kit = BrandKit {
            primary: Some("#0f8".into()),
            accent: Some("1a2b3c".into()),
            background: Some("#ffffff".into()),
            text: Some("#000".into()),
            ..BrandKit::default()
        };
        kit.validate().unwrap();
        assert_eq!(kit.primary.as_deref(), Some("#00ff88"));
        assert_eq!(kit.accent.as_deref(), Some("#1a2b3c"));
        assert_eq!(kit.background.as_deref(), Some("#ffffff"));
        assert_eq!(kit.text.as_deref(), Some("#000000"));
    }

    /// TDD: an empty kit is valid (templates fall back to theme defaults).
    #[test]
    fn empty_brand_kit_is_valid() {
        let mut kit = BrandKit::default();
        assert!(kit.validate().is_ok());
    }
}
