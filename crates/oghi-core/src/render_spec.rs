//! Render request vocabulary: themes, formats, dimensions, animation presets.

use serde::{Deserialize, Serialize};

use crate::error::{CoreError, Result};

/// Color-scheme variant a template is rendered with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    /// Renders the dark palette.
    Dark,
    /// Renders the light palette.
    Light,
    /// Caller serves both variants and switches via `<picture>` (SPEC §8).
    #[default]
    Auto,
}

impl Theme {
    /// Resolves `Auto` against the caller-known scheme; `Dark`/`Light` pass through.
    #[must_use]
    pub fn resolve(self, prefers_dark: bool) -> ResolvedTheme {
        let dark = match self {
            Self::Dark => true,
            Self::Light => false,
            Self::Auto => prefers_dark,
        };
        if dark {
            ResolvedTheme::Dark
        } else {
            ResolvedTheme::Light
        }
    }

    /// Parses the query-string form (`theme=dark|light|auto`).
    ///
    /// # Errors
    /// Returns [`CoreError::InvalidSourceId`] carrying the bad value (reuses
    /// the "invalid input" code rather than inventing a sixth one).
    pub fn parse(value: &str) -> Result<Self> {
        match value.to_ascii_lowercase().as_str() {
            "dark" => Ok(Self::Dark),
            "light" => Ok(Self::Light),
            "auto" | "" => Ok(Self::Auto),
            other => Err(CoreError::InvalidSourceId(format!("theme:{other}"))),
        }
    }
}

/// A theme after `Auto` has been collapsed to a concrete palette.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolvedTheme {
    /// Dark palette selected.
    Dark,
    /// Light palette selected.
    Light,
}

impl ResolvedTheme {
    /// `"dark"` / `"light"` — used in cache keys and file names.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
        }
    }
}

/// Static (single-frame) output encodings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StaticFormat {
    /// Default social-crawler-safe format.
    Png,
    /// Smaller photos/hero cards.
    Jpeg,
    /// Best size/quality ratio for README banners.
    Webp,
    /// Vector output (SVG backend feature).
    Svg,
}

impl StaticFormat {
    /// File extension used by the CLI and live URLs.
    #[must_use]
    pub fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Webp => "webp",
            Self::Svg => "svg",
        }
    }
}

/// Animated output encodings (README surfaces, SPEC §8/§11).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnimationFormat {
    /// Default: best size/quality for READMEs.
    AnimatedWebp,
    /// Maximum-compatibility fallback (256 colors).
    Gif,
    /// Lossless fallback.
    Apng,
}

impl AnimationFormat {
    /// File extension used by the CLI and live URLs.
    #[must_use]
    pub fn extension(self) -> &'static str {
        match self {
            Self::AnimatedWebp => "webp",
            Self::Gif => "gif",
            Self::Apng => "apng",
        }
    }
}

/// Everything the renderer can be asked to emit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum OutputFormat {
    /// Single-frame output.
    Static(StaticFormat),
    /// Frame-timeline output; a poster PNG always accompanies it.
    Animated(AnimationFormat),
}

impl OutputFormat {
    /// Whether this output carries a frame timeline.
    #[must_use]
    pub fn is_animated(self) -> bool {
        matches!(self, Self::Animated(_))
    }

    /// Canonical extension (used in URLs and output file names).
    // Both arms map to the same method on *different* types (StaticFormat /
    // AnimationFormat share no trait), so identical bodies are intended.
    #[allow(clippy::match_same_arms)]
    #[must_use]
    pub fn extension(self) -> &'static str {
        match self {
            Self::Static(f) => f.extension(),
            Self::Animated(f) => f.extension(),
        }
    }

    /// Parses a URL file extension into an output format.
    ///
    /// `png|jpg|jpeg|webp|svg` map to static, `gif|apng` map to animated
    /// (webp is ambiguous: static by default; callers wanting animated WebP
    /// pass the `animation` query param — SPEC §8).
    ///
    /// # Errors
    /// Returns [`CoreError::InvalidSourceId`] for unknown extensions.
    pub fn from_extension(ext: &str) -> Result<Self> {
        match ext.to_ascii_lowercase().as_str() {
            "png" => Ok(Self::Static(StaticFormat::Png)),
            "jpg" | "jpeg" => Ok(Self::Static(StaticFormat::Jpeg)),
            "webp" => Ok(Self::Static(StaticFormat::Webp)),
            "svg" => Ok(Self::Static(StaticFormat::Svg)),
            "gif" => Ok(Self::Animated(AnimationFormat::Gif)),
            "apng" => Ok(Self::Animated(AnimationFormat::Apng)),
            other => Err(CoreError::InvalidSourceId(format!("extension:{other}"))),
        }
    }
}

/// Named dimension presets (SPEC §6.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DimensionPreset {
    /// Open Graph standard 1200×630.
    Og,
    /// X (Twitter) large 1600×900.
    X,
    /// `LinkedIn` 1200×627.
    Linkedin,
    /// Wide README banner 1280×320.
    Readme,
    /// Square 1080×1080.
    Square,
}

impl DimensionPreset {
    /// `(width, height)` in pixels.
    #[must_use]
    pub fn dimensions(self) -> (u32, u32) {
        match self {
            Self::Og => (1200, 630),
            Self::X => (1600, 900),
            Self::Linkedin => (1200, 627),
            Self::Readme => (1280, 320),
            Self::Square => (1080, 1080),
        }
    }

    /// Preset name in `oghi.toml` / query strings.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Og => "og",
            Self::X => "x",
            Self::Linkedin => "linkedin",
            Self::Readme => "readme",
            Self::Square => "square",
        }
    }
}

/// Bundled animation presets (SPEC §11).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AnimationPreset {
    /// Fade + slide-up, sequenced, freeze on final frame.
    EntranceRise,
    /// Numbers count from 0 to their real value.
    CountUp,
    /// Light sweep across badge/title.
    Shimmer,
    /// Slow rotating gradient background.
    GradientSpin,
    /// Contributor avatars carousel.
    Carousel,
    /// Terminal typing + blinking cursor.
    TerminalType,
}

impl AnimationPreset {
    /// Preset name (`kebab-case`) used in templates and URLs.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::EntranceRise => "entrance-rise",
            Self::CountUp => "count-up",
            Self::Shimmer => "shimmer",
            Self::GradientSpin => "gradient-spin",
            Self::Carousel => "carousel",
            Self::TerminalType => "terminal-type",
        }
    }

    /// Fixed (v1) duration in milliseconds.
    #[must_use]
    pub fn duration_ms(self) -> u32 {
        match self {
            Self::EntranceRise => 1200,
            Self::CountUp => 1500,
            Self::Shimmer | Self::TerminalType => 2000,
            Self::GradientSpin => 6000,
            Self::Carousel => 4000,
        }
    }

    /// Whether the animation loops forever or freezes on its last frame.
    #[must_use]
    pub fn loops(self) -> bool {
        matches!(self, Self::Shimmer | Self::GradientSpin | Self::Carousel)
    }

    /// Parses `kebab-case` names.
    ///
    /// # Errors
    /// Returns [`CoreError::UnknownAnimationPreset`] for unknown names.
    pub fn parse(value: &str) -> Result<Self> {
        let found = [
            (Self::EntranceRise, "entrance-rise"),
            (Self::CountUp, "count-up"),
            (Self::Shimmer, "shimmer"),
            (Self::GradientSpin, "gradient-spin"),
            (Self::Carousel, "carousel"),
            (Self::TerminalType, "terminal-type"),
        ]
        .into_iter()
        .find(|(_, name)| *name == value.to_ascii_lowercase())
        .map(|(preset, _)| preset);
        found.ok_or_else(|| CoreError::UnknownAnimationPreset(value.to_owned()))
    }
}

/// Fully specified render request — the single input of `oghi-render`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RenderSpec {
    /// Template id (`repo-gradient`, …). Must exist in the gallery.
    pub template_id: String,
    /// Color scheme.
    pub theme: Theme,
    /// Output encoding.
    pub format: OutputFormat,
    /// Named dimensions preset (mutually exclusive with `custom_dimensions`).
    pub preset: Option<DimensionPreset>,
    /// Explicit dimensions overriding `preset`.
    pub custom_dimensions: Option<(u32, u32)>,
    /// Animation preset; required when `format` is animated.
    pub animation: Option<AnimationPreset>,
    /// Free-form palette overrides merged over the Brand Kit (hex strings).
    pub palette_overrides: std::collections::BTreeMap<String, String>,
}

impl Default for RenderSpec {
    /// Spec defaults: OG dimensions, static PNG, light-resolved-at-render theme.
    fn default() -> Self {
        Self {
            template_id: "repo-classic".to_owned(),
            theme: Theme::Auto,
            format: OutputFormat::Static(StaticFormat::Png),
            preset: Some(DimensionPreset::Og),
            custom_dimensions: None,
            animation: None,
            palette_overrides: std::collections::BTreeMap::new(),
        }
    }
}

impl RenderSpec {
    /// Effective `(width, height)`, validating custom bounds (10..=4096 px).
    ///
    /// # Errors
    /// Returns [`CoreError::InvalidDimensions`] when custom dimensions are out
    /// of bounds.
    pub fn dimensions(&self) -> Result<(u32, u32)> {
        const MIN: u32 = 10;
        const MAX: u32 = 4096;
        match (self.custom_dimensions, self.preset) {
            (Some((w, h)), _) if !(MIN..=MAX).contains(&w) || !(MIN..=MAX).contains(&h) => {
                Err(CoreError::InvalidDimensions {
                    width: w,
                    height: h,
                })
            }
            (Some(dims), _) => Ok(dims),
            (None, Some(preset)) => Ok(preset.dimensions()),
            (None, None) => Ok(DimensionPreset::Og.dimensions()),
        }
    }

    /// Validates cross-field invariants before the spec reaches the renderer.
    ///
    /// # Errors
    /// Returns the first violated invariant:
    /// - animated output requires an [`AnimationPreset`]
    /// - static output must not carry one
    pub fn validate(&self) -> Result<()> {
        self.dimensions()?;
        match (self.format.is_animated(), self.animation) {
            (true, None) => Err(CoreError::UnknownAnimationPreset("<none>".to_owned())),
            (false, Some(_)) => Err(CoreError::UnknownAnimationPreset(
                "static output must not carry an animation preset".to_owned(),
            )),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    /// TDD: preset dimensions match SPEC §6.4 exactly (cache keys depend on it).
    #[test]
    fn preset_dimensions_match_spec() {
        assert_eq!(DimensionPreset::Og.dimensions(), (1200, 630));
        assert_eq!(DimensionPreset::X.dimensions(), (1600, 900));
        assert_eq!(DimensionPreset::Linkedin.dimensions(), (1200, 627));
        assert_eq!(DimensionPreset::Readme.dimensions(), (1280, 320));
        assert_eq!(DimensionPreset::Square.dimensions(), (1080, 1080));
    }

    /// TDD: theme parsing is case-insensitive; unknown values are rejected.
    #[test]
    fn theme_parse_round_trip() {
        assert_eq!(Theme::parse("DARK").unwrap(), Theme::Dark);
        assert_eq!(Theme::parse("auto").unwrap(), Theme::Auto);
        assert_eq!(Theme::parse("").unwrap(), Theme::Auto);
        assert!(Theme::parse("solarized").is_err());
        assert_eq!(Theme::Auto.resolve(true), ResolvedTheme::Dark);
        assert_eq!(Theme::Auto.resolve(false), ResolvedTheme::Light);
        assert_eq!(Theme::Dark.resolve(false), ResolvedTheme::Dark);
    }

    /// TDD: extension → format mapping drives live URLs (SPEC §8).
    #[test]
    fn extension_mapping_matches_url_scheme() {
        assert_eq!(
            OutputFormat::from_extension("png").unwrap(),
            OutputFormat::Static(StaticFormat::Png)
        );
        assert_eq!(
            OutputFormat::from_extension("jpg").unwrap(),
            OutputFormat::Static(StaticFormat::Jpeg)
        );
        assert_eq!(
            OutputFormat::from_extension("svg").unwrap(),
            OutputFormat::Static(StaticFormat::Svg)
        );
        assert_eq!(
            OutputFormat::from_extension("gif").unwrap(),
            OutputFormat::Animated(AnimationFormat::Gif)
        );
        assert_eq!(
            OutputFormat::from_extension("apng").unwrap(),
            OutputFormat::Animated(AnimationFormat::Apng)
        );
        assert!(OutputFormat::from_extension("bmp").is_err());
        // gif/apng are animated, webp is static-by-default.
        assert!(OutputFormat::from_extension("gif").unwrap().is_animated());
        assert!(!OutputFormat::from_extension("webp").unwrap().is_animated());
    }

    /// TDD: animation presets carry their SPEC §11 durations and loop flags.
    #[test]
    fn animation_presets_match_spec() {
        assert_eq!(
            AnimationPreset::parse("entrance-rise").unwrap(),
            AnimationPreset::EntranceRise
        );
        assert_eq!(AnimationPreset::EntranceRise.duration_ms(), 1200);
        assert_eq!(AnimationPreset::GradientSpin.duration_ms(), 6000);
        assert!(AnimationPreset::Shimmer.loops());
        assert!(AnimationPreset::GradientSpin.loops());
        assert!(AnimationPreset::Carousel.loops());
        assert!(!AnimationPreset::CountUp.loops());
        assert!(!AnimationPreset::TerminalType.loops());
        assert!(!AnimationPreset::EntranceRise.loops());
        assert!(AnimationPreset::parse("explode").is_err());
    }

    /// TDD: dimension resolution honors custom > preset > default, with bounds.
    #[test]
    fn dimensions_resolution_and_bounds() {
        let mut spec = RenderSpec::default();
        assert_eq!(spec.dimensions().unwrap(), (1200, 630));

        spec.preset = Some(DimensionPreset::Readme);
        assert_eq!(spec.dimensions().unwrap(), (1280, 320));

        spec.custom_dimensions = Some((800, 200));
        assert_eq!(spec.dimensions().unwrap(), (800, 200));

        spec.custom_dimensions = Some((5, 200));
        assert_eq!(
            spec.dimensions(),
            Err(CoreError::InvalidDimensions {
                width: 5,
                height: 200
            })
        );
    }

    /// TDD: animated output requires a preset; static output must not carry one.
    #[test]
    fn validation_of_animation_consistency() {
        let mut spec = RenderSpec {
            format: OutputFormat::Animated(AnimationFormat::AnimatedWebp),
            animation: Some(AnimationPreset::CountUp),
            ..RenderSpec::default()
        };
        assert!(spec.validate().is_ok());

        spec.animation = None;
        assert!(spec.validate().is_err());

        spec.format = OutputFormat::Static(StaticFormat::Png);
        spec.animation = Some(AnimationPreset::Shimmer);
        assert!(spec.validate().is_err());
    }
}
