//! Unified error type for the domain layer.

use std::fmt;

/// Convenience alias used across the domain layer.
pub type Result<T, E = CoreError> = std::result::Result<T, E>;

/// Errors produced while parsing or validating domain objects.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CoreError {
    /// A source identifier could not be parsed (e.g. `gh:/owner/repo`).
    #[error("invalid source id `{0}`: expected `<kind>/<path>` with kind in gh|npm|crates|pypi")]
    InvalidSourceId(String),

    /// Custom dimensions are outside the accepted bounds (10..=4096 px).
    #[error("invalid dimensions {width}x{height}: both must be within 10..=4096")]
    InvalidDimensions {
        /// Requested width in pixels.
        width: u32,
        /// Requested height in pixels.
        height: u32,
    },

    /// A color is not a valid 3, 6 or 8-digit hex value.
    #[error("invalid hex color `{0}`")]
    InvalidHexColor(String),

    /// A named palette preset does not exist (ADR-33 identity layer).
    #[error("unknown palette `{palette}`: valid palettes are {valid}")]
    InvalidPalette {
        /// The rejected palette name.
        palette: String,
        /// Comma-separated list of bundled palette names.
        valid: String,
    },

    /// A named style preset does not exist (ADR-35 style layer).
    #[error("unknown style `{style}`: valid styles are {valid}")]
    InvalidStyle {
        /// The rejected style name.
        style: String,
        /// Comma-separated list of bundled style names.
        valid: String,
    },

    /// A named font pack does not exist (ADR-36 typography layer).
    #[error("unknown font `{font}`: valid fonts are {valid}")]
    InvalidFont {
        /// The rejected font name.
        font: String,
        /// Comma-separated list of bundled font names.
        valid: String,
    },

    /// A free-form font stack contains characters that are not safe to
    /// interpolate into CSS (ADR-36: `'`, `,`, space, alphanumerics and
    /// dashes are the allowed vocabulary).
    #[error(
        "invalid font stack `{0}`: allowed characters are letters, digits, spaces, dashes, commas, quotes and dots"
    )]
    UnsafeFontStack(String),

    /// Referenced template does not exist in the gallery.
    #[error("unknown template `{0}`")]
    UnknownTemplate(String),

    /// Referenced animation preset does not exist.
    #[error("unknown animation preset `{0}`")]
    UnknownAnimationPreset(String),

    /// A pack preset id is not in the catalog (ADR-37).
    #[error("unknown pack preset `{preset}`: valid presets are {valid}")]
    UnknownPackPreset {
        /// The rejected preset id.
        preset: String,
        /// Comma-separated list of bundled preset ids.
        valid: String,
    },

    /// A required field is missing from normalized data.
    #[error("missing required field `{0}` in normalized data")]
    MissingField(&'static str),

    /// Template rendering failed (`MiniJinja` or engine-level failure).
    #[error("rendering failed: {0}")]
    RenderFailure(String),

    /// Filesystem I/O failure (output writing, font loading).
    #[error("io error: {0}")]
    Io(String),
}

impl From<std::io::Error> for CoreError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err.to_string())
    }
}

impl CoreError {
    /// Machine-readable error code, echoed in API error bodies
    /// (`{ "code", "message", "hint" }` — SPEC §6.5).
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidSourceId(_) => "invalid_source_id",
            Self::InvalidDimensions { .. } => "invalid_dimensions",
            Self::InvalidHexColor(_) => "invalid_hex_color",
            Self::InvalidPalette { .. } => "invalid_palette",
            Self::InvalidStyle { .. } => "invalid_style",
            Self::InvalidFont { .. } => "invalid_font",
            Self::UnsafeFontStack(_) => "unsafe_font_stack",
            Self::UnknownTemplate(_) => "unknown_template",
            Self::UnknownAnimationPreset(_) => "unknown_animation_preset",
            Self::UnknownPackPreset { .. } => "unknown_pack_preset",
            Self::MissingField(_) => "missing_field",
            Self::RenderFailure(_) => "render_failure",
            Self::Io(_) => "io_error",
        }
    }
}

/// Extra trait impl so errors plug into axum/serde error paths later (M4).
impl AsRef<dyn std::error::Error> for CoreError {
    fn as_ref(&self) -> &(dyn std::error::Error + 'static) {
        self
    }
}

/// Formats an error the way CLI hint lines want it: `code: message`.
impl fmt::Display for core_error_code_fmt::CodeFormatter<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.0.code(), self.0)
    }
}

/// Helper namespace for code-prefixed formatting (kept public for CLI reuse).
pub mod core_error_code_fmt {
    /// Wrapper printing `<code>: <message>` for any [`crate::CoreError`].
    pub struct CodeFormatter<'a>(pub &'a crate::CoreError);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// TDD: every error carries a stable machine code for API responses.
    #[test]
    fn error_codes_are_stable() {
        assert_eq!(
            CoreError::InvalidSourceId("nope".into()).code(),
            "invalid_source_id"
        );
        assert_eq!(
            CoreError::InvalidDimensions {
                width: 0,
                height: 0
            }
            .code(),
            "invalid_dimensions"
        );
        assert_eq!(
            CoreError::InvalidHexColor("zzz".into()).code(),
            "invalid_hex_color"
        );
        assert_eq!(
            CoreError::UnknownTemplate("x".into()).code(),
            "unknown_template"
        );
        assert_eq!(
            CoreError::UnknownAnimationPreset("x".into()).code(),
            "unknown_animation_preset"
        );
        assert_eq!(
            CoreError::InvalidPalette {
                palette: "slop".into(),
                valid: "cobalt".into(),
            }
            .code(),
            "invalid_palette"
        );
        assert_eq!(
            CoreError::InvalidStyle {
                style: "sketchy".into(),
                valid: "graphite".into(),
            }
            .code(),
            "invalid_style"
        );
        assert_eq!(CoreError::MissingField("name").code(), "missing_field");
        assert_eq!(
            CoreError::RenderFailure("boom".into()).code(),
            "render_failure"
        );
        assert_eq!(CoreError::Io("disk full".into()).code(), "io_error");
    }

    /// TDD: `CodeFormatter` prints `code: message` for CLI hint lines.
    #[test]
    fn code_formatter_prefixes_message() {
        let err = CoreError::MissingField("stars");
        let formatted = core_error_code_fmt::CodeFormatter(&err).to_string();
        assert_eq!(
            formatted,
            "missing_field: missing required field `stars` in normalized data"
        );
    }
}
