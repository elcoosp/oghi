//! The developer asset-pack standard (ADR-37): standardized renditions
//! instead of arbitrary sizes.
//!
//! A pack is ONE project rendered through ONE template into the preset
//! catalog below — every output carries a role, a format, a budget and a
//! deterministic path (`{asset}/{theme}/{width}x{height}@{scale}x.{ext}`),
//! and the whole pack ships with a `manifest.json` + `embed/` snippets.
//! The model is pure data: the server builds plans into hosted-URL
//! manifests without rendering, the CLI executes plans byte-for-byte.
//!
//! Budgets follow the practical ceilings documented in the pack standard
//! (OG < 300 KB, README GIF < 2 MB, badges < 30 KB, …) — every manifest
//! output records `budget_bytes` + whether it landed within budget, so a
//! heavy animated banner is a *visible* product fact, not a surprise.

use crate::error::{CoreError, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Manifest schema version (bump on breaking changes).
pub const MANIFEST_VERSION: u32 = 1;

/// The v1 preset catalog (ADR-37 §"v1 standard").
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PackPreset {
    /// Social/link-preview cards (1200×630 + 1600×840).
    Og,
    /// GitHub repository social preview (1280×640).
    Github,
    /// README banner, static (1280×400 + 2560×800 @2x).
    Readme,
    /// README banner, animated (1280×400; 2560×800 GIFs blow the budget).
    ReadmeAnimated,
    /// Square avatars/posts (512 + 1024).
    Square,
    /// Terminal/CLI demo (960×600 + 1200×675, static + animated).
    Terminal,
    /// Favicon/app icon set (SVG + PNGs + ICO + webmanifest).
    Favicon,
    /// Shields-style badges (heights 20/28/32 @1x/@2x, PNG + SVG).
    Badge,
}

/// One planned size: `{width, height, scale}` (`scale` 2 = the @2x export).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackSize {
    /// Canvas width in px.
    pub width: u32,
    /// Canvas height in px.
    pub height: u32,
    /// Export scale (1 = @1x, 2 = @2x retina).
    pub scale: u8,
}

const fn size(width: u32, height: u32, scale: u8) -> PackSize {
    PackSize {
        width,
        height,
        scale,
    }
}

/// The standardized size tables — `const` so `sizes_for` can return
/// `&'static` slices (no per-call allocation, no borrowed temporaries).
static OG_SIZES: [PackSize; 2] = [size(1200, 630, 1), size(1600, 840, 1)];
static GITHUB_SIZES: [PackSize; 1] = [size(1280, 640, 1)];
static README_SIZES: [PackSize; 2] = [size(1280, 400, 1), size(2560, 800, 2)];
static README_ANIMATED_SIZES: [PackSize; 1] = [size(1280, 400, 1)];
static SQUARE_SIZES: [PackSize; 2] = [size(512, 512, 1), size(1024, 1024, 1)];
static TERMINAL_SIZES: [PackSize; 2] = [size(960, 600, 1), size(1200, 675, 1)];
static FAVICON_SIZES: [PackSize; 6] = [
    size(16, 16, 1),
    size(32, 32, 1),
    size(48, 48, 1),
    size(180, 180, 1),
    size(192, 192, 1),
    size(512, 512, 1),
];
static BADGE_SIZES: [PackSize; 3] = [size(0, 20, 1), size(0, 28, 1), size(0, 32, 1)];

/// Sizes per preset (the standardized matrix — no arbitrary sizes).
#[must_use]
pub fn sizes_for(preset: PackPreset) -> &'static [PackSize] {
    match preset {
        PackPreset::Og => &OG_SIZES,
        PackPreset::Github => &GITHUB_SIZES,
        PackPreset::Readme => &README_SIZES,
        PackPreset::ReadmeAnimated => &README_ANIMATED_SIZES,
        PackPreset::Square => &SQUARE_SIZES,
        PackPreset::Terminal => &TERMINAL_SIZES,
        // Brand marks: fixed icon sets (documented in the standard).
        PackPreset::Favicon => &FAVICON_SIZES,
        PackPreset::Badge => &BADGE_SIZES,
    }
}

impl PackPreset {
    /// Every preset, in catalog order.
    pub const ALL: [PackPreset; 8] = [
        PackPreset::Og,
        PackPreset::Github,
        PackPreset::Readme,
        PackPreset::ReadmeAnimated,
        PackPreset::Square,
        PackPreset::Terminal,
        PackPreset::Favicon,
        PackPreset::Badge,
    ];

    /// Canonical kebab-case id (`og`, `readme-animated`, …) — unique per
    /// preset so ids round-trip through `parse`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            PackPreset::Og => "og",
            PackPreset::Github => "github",
            PackPreset::Readme => "readme",
            PackPreset::ReadmeAnimated => "readme-animated",
            PackPreset::Square => "square",
            PackPreset::Terminal => "terminal",
            PackPreset::Favicon => "favicon",
            PackPreset::Badge => "badge",
        }
    }

    /// Parses a preset id (the CLI `--presets` vocabulary).
    ///
    /// # Errors
    /// [`CoreError::UnknownPackPreset`] when the id is not in the catalog.
    pub fn parse(raw: &str) -> Result<Self> {
        // NOTE: bare "readme" resolves to the STATIC preset (Readme
        // precedes ReadmeAnimated in ALL and its as_str is also "readme");
        // the animated banner is spelled "readme-animated" explicitly.
        match raw {
            "og" => Ok(Self::Og),
            "github" => Ok(Self::Github),
            "readme" => Ok(Self::Readme),
            "readme-animated" => Ok(Self::ReadmeAnimated),
            "square" => Ok(Self::Square),
            "terminal" => Ok(Self::Terminal),
            "favicon" => Ok(Self::Favicon),
            "badge" => Ok(Self::Badge),
            _ => Err(CoreError::UnknownPackPreset {
                preset: raw.to_owned(),
                valid: Self::ALL
                    .iter()
                    .map(|p| p.as_str())
                    .collect::<Vec<_>>()
                    .join(", "),
            }),
        }
    }

    /// The preset renders through a bundled template (`None` = brand-mark
    /// preset, drawn by the pack executor itself).
    #[must_use]
    pub fn default_template(self) -> Option<&'static str> {
        match self {
            PackPreset::Og | PackPreset::Github | PackPreset::Readme | PackPreset::Square => {
                Some("repo-classic")
            }
            PackPreset::ReadmeAnimated => Some("repo-gradient"),
            PackPreset::Terminal => Some("repo-terminal"),
            PackPreset::Favicon | PackPreset::Badge => None,
        }
    }

    /// The top-level directory the preset writes into — the two readme
    /// presets SHARE `readme/` (the standard ships static + animated
    /// renditions under the same tree).
    #[must_use]
    pub fn asset_dir(self) -> &'static str {
        match self {
            PackPreset::Readme | PackPreset::ReadmeAnimated => "readme",
            other => other.as_str(),
        }
    }

    /// Whether the preset's primary outputs are animations.
    #[must_use]
    pub fn is_animated(self) -> bool {
        matches!(self, PackPreset::ReadmeAnimated)
    }

    /// Whether the preset is a brand mark (drawn by the executor, not a
    /// template render).
    #[must_use]
    pub fn is_brand_mark(self) -> bool {
        matches!(self, PackPreset::Favicon | PackPreset::Badge)
    }
}

/// File-size budget per (preset, format) in bytes — the practical
/// ceilings from the pack standard. `0` = no budget tracked.
#[must_use]
pub fn budget_bytes(preset: PackPreset, format: &str) -> u64 {
    match (preset, format) {
        // OG cards, README static banners and readme-animated posters
        // share the 300 KB card budget.
        (PackPreset::Og | PackPreset::Readme | PackPreset::Terminal, "png" | "webp")
        | (PackPreset::Og, "jpg")
        | (PackPreset::ReadmeAnimated, "png") => 300_000,
        (PackPreset::Github, "png" | "jpg" | "webp") => 400_000,
        (PackPreset::ReadmeAnimated | PackPreset::Terminal, "apng") => 2_500_000,
        (PackPreset::ReadmeAnimated, "mp4") => 3_000_000,
        // GIF/WebM are the two 2 MB animated formats (compat + quality).
        (PackPreset::ReadmeAnimated, "gif" | "webm")
        | (PackPreset::Terminal, "gif" | "mp4" | "webm") => 2_000_000,
        (PackPreset::Square, "png" | "webp") => 200_000,
        (PackPreset::Favicon, _) => 20_000,
        (PackPreset::Badge, "svg") => 10_000,
        (PackPreset::Badge, "png") => 30_000,
        _ => 0,
    }
}

/// Content type per output format (container-accurate).
#[must_use]
pub fn content_type(format: &str) -> &'static str {
    match format {
        // APNG is a valid PNG container.
        "png" | "apng" => "image/png",
        "jpg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "ico" => "image/x-icon",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "webmanifest" => "application/manifest+json",
        "json" => "application/json",
        "md" => "text/markdown",
        "html" => "text/html",
        _ => "application/octet-stream",
    }
}

/// Role of one output inside the pack.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OutputRole {
    /// Static image rendition.
    Static,
    /// Animated rendition (frames).
    Animated,
    /// First-frame PNG beside an animation.
    Poster,
    /// Vector rendition (SVG).
    Vector,
    /// Multi-size icon container (ICO).
    IconContainer,
    /// Web app manifest.
    WebManifest,
    /// Embed snippet (HTML/Markdown).
    Snippet,
    /// The pack manifest itself.
    Manifest,
}

impl OutputRole {
    /// Canonical kebab-case string for the manifest.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Static => "static",
            Self::Animated => "animated",
            Self::Poster => "poster",
            Self::Vector => "vector",
            Self::IconContainer => "icon-container",
            Self::WebManifest => "webmanifest",
            Self::Snippet => "snippet",
            Self::Manifest => "manifest",
        }
    }
}

/// One planned output: everything known BEFORE rendering (path, budget,
/// content type). The executor fills bytes + status; the server turns the
/// path into a hosted URL.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlannedOutput {
    /// Owning preset.
    pub preset: PackPreset,
    /// Role (static/animated/poster/vector/…).
    pub role: OutputRole,
    /// Format extension (`png`, `gif`, `svg`, `ico`, `webmanifest`, …).
    pub format: String,
    /// Theme variant (`dark`, `light`); brand marks render light.
    pub theme: String,
    /// Canvas width (None for non-image outputs).
    pub width: Option<u32>,
    /// Canvas height (None for non-image outputs).
    pub height: Option<u32>,
    /// Export scale (1/2; None for non-image outputs).
    pub scale: Option<u8>,
    /// Deterministic path inside the pack directory.
    pub path: String,
    /// Container-accurate content type.
    pub content_type: String,
    /// File-size budget (0 = untracked).
    pub budget_bytes: u64,
    /// Extra metadata for animations (`fps`, `duration_ms`, `loop`).
    pub animation: Option<PlannedAnimation>,
}

/// Animation facts recorded on animated/poster outputs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannedAnimation {
    /// Frames per second the encoder ran at.
    pub fps: u32,
    /// Total timeline duration in ms.
    pub duration_ms: u64,
    /// Loop semantics (all bundled presets loop).
    pub loops: bool,
}

/// Deterministic rendition path. Every filename is self-describing —
/// template AND theme ride in the name so files stay identifiable once
/// they leave their folders (review feedback: bare `1200x630@1x.png`
/// names are ambiguous when packs are unpacked flat):
/// `{asset}/{theme}/{template}-{theme}-{w}x{h}@{s}x.{ext}`.
#[must_use]
pub fn rendition_path(
    preset: PackPreset,
    template: &str,
    theme: &str,
    size: PackSize,
    ext: &str,
) -> String {
    format!(
        "{}/{}/{}-{}-{}x{}@{}x.{}",
        preset.asset_dir(),
        theme,
        template,
        theme,
        size.width,
        size.height,
        size.scale,
        ext
    )
}

/// Poster path beside an animation:
/// `{asset}/{theme}/{template}-{theme}-poster-{w}x{h}.png`.
#[must_use]
pub fn poster_path(preset: PackPreset, template: &str, theme: &str, size: PackSize) -> String {
    format!(
        "{}/{}/{}-{}-poster-{}x{}.png",
        preset.asset_dir(),
        theme,
        template,
        theme,
        size.width,
        size.height
    )
}

/// The effective template for a preset inside a plan (the plan's
/// `templates` map is resolved from [`PackOptions::template`] plus the
/// per-preset defaults before any paths are built).
#[must_use]
pub fn plan_template(plan: &PackPlan, preset: PackPreset) -> &str {
    match plan.templates.get(preset.as_str()) {
        Some(template) => template,
        None => preset.default_template().unwrap_or(""),
    }
}

/// Static formats per preset (`png` first — the canonical format policy).
#[must_use]
pub fn static_formats(preset: PackPreset) -> &'static [&'static str] {
    match preset {
        PackPreset::Og | PackPreset::Github => &["png", "jpg", "webp"],
        PackPreset::Readme | PackPreset::Square | PackPreset::Terminal => &["png", "webp"],
        _ => &["png"],
    }
}

/// Animated formats per preset. APNG is the full-frame-rate lossless
/// master rendition (the MP4/WebM conversions prefer it as their ffmpeg
/// input — the GIF is palette-quantized and budget-laddered). MP4/WebM
/// ride along when the host has `ffmpeg`; the executor records skips
/// honestly otherwise.
#[must_use]
pub fn animated_formats(preset: PackPreset) -> &'static [&'static str] {
    match preset {
        PackPreset::ReadmeAnimated | PackPreset::Terminal => &["gif", "apng", "mp4", "webm"],
        _ => &[],
    }
}

/// Options shaping a plan (CLI flags land here after validation).
#[derive(Debug, Clone, PartialEq)]
pub struct PackOptions {
    /// Presets to include (empty = the full v1 catalog).
    pub presets: Vec<PackPreset>,
    /// Themes to render per template preset.
    pub themes: Vec<String>,
    /// One template for every template-based preset (single brand voice).
    pub template: Option<String>,
    /// Public base URL for hosted URLs (`None` = pack-relative paths).
    pub base_url: Option<String>,
    /// RFC3339 timestamp stamped into the manifest (`None` = deterministic
    /// output with no wall-clock — CI-friendly byte-identical packs).
    pub generated_at: Option<String>,
    /// Attempt MP4/WebM conversions (needs `ffmpeg` on PATH).
    pub videos: bool,
}

impl Default for PackOptions {
    fn default() -> Self {
        Self {
            presets: PackPreset::ALL.to_vec(),
            themes: vec!["dark".to_owned(), "light".to_owned()],
            template: None,
            base_url: None,
            generated_at: None,
            videos: true,
        }
    }
}

/// The planned pack: identity + every output, before any bytes exist.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PackPlan {
    /// Manifest schema version.
    pub manifest_version: u32,
    /// Source coordinates as given (`gh/elcoosp/oghi`).
    pub source: String,
    /// Project display name.
    pub project: String,
    /// Effective template per template-based preset (preset id → template).
    pub templates: BTreeMap<String, String>,
    /// Themes the template presets render.
    pub themes: Vec<String>,
    /// Every planned output.
    pub outputs: Vec<PlannedOutput>,
}

/// Builds the plan for a pack (pure — no rendering, no I/O).
///
/// Brand-mark presets (favicon/badge) plan their full standard file set;
/// template presets plan `sizes × static formats × themes` (+ animated
/// formats for animated presets, poster PNGs beside every animation).
#[must_use]
pub fn build_plan(source: &str, project_name: &str, options: &PackOptions) -> PackPlan {
    let mut templates = BTreeMap::new();
    for preset in PackPreset::ALL {
        if let Some(default) = preset.default_template() {
            let chosen = options.template.as_deref().unwrap_or(default).to_owned();
            templates.insert(preset.as_str().to_owned(), chosen);
        }
    }

    let mut outputs = Vec::new();
    let mut push = |output: PlannedOutput| outputs.push(output);

    for &preset in &options.presets {
        if preset.is_brand_mark() {
            plan_brand_mark(preset, &mut push);
            continue;
        }

        let animated = animated_formats(preset);
        let ships_static = animated.is_empty() || preset == PackPreset::Terminal;
        // The effective template rides in every filename (naming v2).
        let template = match templates.get(preset.as_str()) {
            Some(chosen) => chosen.as_str(),
            None => "",
        };
        for theme in &options.themes {
            for &size in sizes_for(preset) {
                if ships_static {
                    for format in static_formats(preset) {
                        push(PlannedOutput {
                            preset,
                            role: OutputRole::Static,
                            format: (*format).to_owned(),
                            theme: theme.clone(),
                            width: Some(size.width),
                            height: Some(size.height),
                            scale: Some(size.scale),
                            path: rendition_path(preset, template, theme, size, format),
                            content_type: content_type(format).to_owned(),
                            budget_bytes: budget_bytes(preset, format),
                            animation: None,
                        });
                    }
                }
                if !animated.is_empty() {
                    for format in animated {
                        push(PlannedOutput {
                            preset,
                            role: OutputRole::Animated,
                            format: (*format).to_owned(),
                            theme: theme.clone(),
                            width: Some(size.width),
                            height: Some(size.height),
                            scale: Some(size.scale),
                            path: rendition_path(preset, template, theme, size, format),
                            content_type: content_type(format).to_owned(),
                            budget_bytes: budget_bytes(preset, format),
                            animation: Some(PlannedAnimation {
                                fps: 12,
                                duration_ms: 1500,
                                loops: true,
                            }),
                        });
                    }
                    // Poster beside the primary animated rendition.
                    push(PlannedOutput {
                        preset,
                        role: OutputRole::Poster,
                        format: "png".to_owned(),
                        theme: theme.clone(),
                        width: Some(size.width),
                        height: Some(size.height),
                        scale: Some(size.scale),
                        path: poster_path(preset, template, theme, size),
                        content_type: "image/png".to_owned(),
                        budget_bytes: budget_bytes(preset, "png"),
                        animation: None,
                    });
                }
            }
        }
    }

    PackPlan {
        manifest_version: MANIFEST_VERSION,
        source: source.to_owned(),
        project: project_name.to_owned(),
        templates,
        themes: options.themes.clone(),
        outputs,
    }
}

/// Plans the brand-mark file sets (favicon + badge standards).
fn plan_brand_mark(preset: PackPreset, push: &mut impl FnMut(PlannedOutput)) {
    // Brand marks render on light chrome (dark-mode favicons stay niche;
    // the standard ships the light set).
    let theme = "light".to_owned();
    match preset {
        PackPreset::Favicon => {
            for &size in sizes_for(preset) {
                let name = favicon_file_name(size.width);
                push(PlannedOutput {
                    preset,
                    role: OutputRole::Static,
                    format: "png".to_owned(),
                    theme: theme.clone(),
                    width: Some(size.width),
                    height: Some(size.height),
                    scale: Some(1),
                    path: format!("favicon/{name}"),
                    content_type: "image/png".to_owned(),
                    budget_bytes: budget_bytes(preset, "png"),
                    animation: None,
                });
            }
            for (format, role) in [
                ("svg", OutputRole::Vector),
                ("ico", OutputRole::IconContainer),
                ("webmanifest", OutputRole::WebManifest),
            ] {
                let path = match format {
                    "svg" => "favicon/favicon.svg".to_owned(),
                    "ico" => "favicon/favicon.ico".to_owned(),
                    _ => "favicon/site.webmanifest".to_owned(),
                };
                push(PlannedOutput {
                    preset,
                    role,
                    format: format.to_owned(),
                    theme: theme.clone(),
                    width: None,
                    height: None,
                    scale: None,
                    path,
                    content_type: content_type(format).to_owned(),
                    budget_bytes: budget_bytes(preset, format),
                    animation: None,
                });
            }
        }
        PackPreset::Badge => {
            // Two standard badges (version + license) × {png @1x/@2x, svg}.
            for badge in ["version", "license"] {
                push(PlannedOutput {
                    preset,
                    role: OutputRole::Vector,
                    format: "svg".to_owned(),
                    theme: theme.clone(),
                    width: None,
                    height: None,
                    scale: None,
                    path: format!("badge/{badge}.svg"),
                    content_type: "image/svg+xml".to_owned(),
                    budget_bytes: budget_bytes(preset, "svg"),
                    animation: None,
                });
                for scale in [1u8, 2] {
                    for &size in sizes_for(preset) {
                        push(PlannedOutput {
                            preset,
                            role: OutputRole::Static,
                            format: "png".to_owned(),
                            theme: theme.clone(),
                            width: None, // width derives from the text
                            height: Some(size.height * u32::from(scale)),
                            scale: Some(size.scale.max(scale)),
                            path: format!("badge/{badge}-{}@{}x.png", size.height, scale),
                            content_type: "image/png".to_owned(),
                            budget_bytes: budget_bytes(preset, "png"),
                            animation: None,
                        });
                    }
                }
            }
        }
        _ => {}
    }
}

/// Standard favicon file name per size (the widely-linked names).
#[must_use]
pub fn favicon_file_name(width: u32) -> String {
    match width {
        180 => "apple-touch-icon-180x180.png".to_owned(),
        192 => "android-chrome-192x192.png".to_owned(),
        512 => "android-chrome-512x512.png".to_owned(),
        other => format!("favicon-{other}x{other}.png"),
    }
}

/// Computes `within_budget` for rendered bytes (manifest honesty field).
#[must_use]
pub fn within_budget(bytes: usize, budget: u64) -> bool {
    budget == 0 || u64::try_from(bytes).is_ok_and(|size| size <= budget)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    /// TDD: every preset id parses and round-trips.
    #[test]
    fn preset_ids_round_trip() {
        for preset in PackPreset::ALL {
            assert_eq!(PackPreset::parse(preset.as_str()).unwrap(), preset);
        }
        assert!(PackPreset::parse("nope").is_err());
    }

    /// TDD: the size matrix matches the documented v1 standard.
    #[test]
    fn size_matrix_matches_standard() {
        assert_eq!(
            sizes_for(PackPreset::Og),
            &[
                PackSize {
                    width: 1200,
                    height: 630,
                    scale: 1
                },
                PackSize {
                    width: 1600,
                    height: 840,
                    scale: 1
                },
            ]
        );
        assert_eq!(
            sizes_for(PackPreset::Readme),
            &[
                PackSize {
                    width: 1280,
                    height: 400,
                    scale: 1
                },
                PackSize {
                    width: 2560,
                    height: 800,
                    scale: 2
                },
            ]
        );
        assert_eq!(sizes_for(PackPreset::Github)[0].width, 1280);
        assert_eq!(sizes_for(PackPreset::Github)[0].height, 640);
        assert_eq!(sizes_for(PackPreset::Square).len(), 2);
        assert_eq!(sizes_for(PackPreset::Terminal).len(), 2);
        assert_eq!(sizes_for(PackPreset::Favicon).len(), 6);
        assert_eq!(sizes_for(PackPreset::Badge).len(), 3);
    }

    /// TDD: the naming convention — every filename is self-describing:
    /// `{asset}/{theme}/{template}-{theme}-{w}x{h}@{s}x.{ext}`.
    #[test]
    fn naming_convention_is_deterministic() {
        let path = rendition_path(
            PackPreset::Readme,
            "repo-gradient",
            "dark",
            PackSize {
                width: 2560,
                height: 800,
                scale: 2,
            },
            "png",
        );
        assert_eq!(path, "readme/dark/repo-gradient-dark-2560x800@2x.png");
        assert_eq!(
            poster_path(
                PackPreset::ReadmeAnimated,
                "repo-gradient",
                "light",
                PackSize {
                    width: 1280,
                    height: 400,
                    scale: 1
                }
            ),
            "readme/light/repo-gradient-light-poster-1280x400.png"
        );
    }

    /// TDD: readme + readme-animated share the `readme` directory (the
    /// standard ships both under `readme/light/1280x400.*`).
    #[test]
    fn readme_presets_share_directory() {
        assert_eq!(PackPreset::Readme.asset_dir(), "readme");
        assert_eq!(PackPreset::ReadmeAnimated.asset_dir(), "readme");
    }

    /// TDD: the default plan covers the full catalog with the documented
    /// output counts (2 themes, sizes × formats).
    #[test]
    fn default_plan_covers_catalog() {
        let plan = build_plan("gh/elcoosp/oghi", "oghi", &PackOptions::default());
        assert_eq!(plan.manifest_version, MANIFEST_VERSION);
        assert_eq!(plan.project, "oghi");
        // og: 2 sizes × 3 formats × 2 themes = 12
        let og = plan
            .outputs
            .iter()
            .filter(|o| o.preset == PackPreset::Og)
            .count();
        assert_eq!(og, 12);
        // github: 1 × 3 × 2 = 6; readme: 2 sizes × 2 formats × 2 = 8
        assert_eq!(
            plan.outputs
                .iter()
                .filter(|o| o.preset == PackPreset::Github)
                .count(),
            6
        );
        assert_eq!(
            plan.outputs
                .iter()
                .filter(|o| o.preset == PackPreset::Readme)
                .count(),
            8
        );
        // readme-animated: 1 size × (4 animated + 1 poster) × 2 = 10
        assert_eq!(
            plan.outputs
                .iter()
                .filter(|o| o.preset == PackPreset::ReadmeAnimated)
                .count(),
            10
        );
        // favicon: 6 png + svg + ico + webmanifest = 9
        assert_eq!(
            plan.outputs
                .iter()
                .filter(|o| o.preset == PackPreset::Favicon)
                .count(),
            9
        );
        // badge: 2 badges × (1 svg + 3 heights × 2 scales png) = 14
        assert_eq!(
            plan.outputs
                .iter()
                .filter(|o| o.preset == PackPreset::Badge)
                .count(),
            14
        );
        // terminal: 2 sizes × (2 static + 4 animated + 1 poster) × 2 themes = 28
        assert_eq!(
            plan.outputs
                .iter()
                .filter(|o| o.preset == PackPreset::Terminal)
                .count(),
            28
        );
        // square: 2 sizes × 2 formats × 2 themes = 8
        assert_eq!(
            plan.outputs
                .iter()
                .filter(|o| o.preset == PackPreset::Square)
                .count(),
            8
        );
        // Every template-based preset has a template assigned.
        assert_eq!(plan.templates["og"], "repo-classic");
        assert_eq!(plan.templates["readme-animated"], "repo-gradient");
        assert_eq!(plan.templates["terminal"], "repo-terminal");
        assert!(!plan.templates.contains_key("favicon"));
    }

    /// TDD: a preset-filtered plan contains exactly those presets.
    #[test]
    fn plan_respects_preset_filter() {
        let options = PackOptions {
            presets: vec![PackPreset::Og, PackPreset::Favicon],
            ..PackOptions::default()
        };
        let plan = build_plan("gh/elcoosp/oghi", "oghi", &options);
        let presets: std::collections::BTreeSet<PackPreset> =
            plan.outputs.iter().map(|o| o.preset).collect();
        assert_eq!(presets.len(), 2);
    }

    /// TDD: budgets follow the standard's ceilings.
    #[test]
    fn budgets_match_standard() {
        assert_eq!(budget_bytes(PackPreset::Og, "png"), 300_000);
        assert_eq!(budget_bytes(PackPreset::ReadmeAnimated, "gif"), 2_000_000);
        assert_eq!(budget_bytes(PackPreset::Badge, "svg"), 10_000);
        assert_eq!(budget_bytes(PackPreset::Favicon, "png"), 20_000);
        assert_eq!(budget_bytes(PackPreset::Terminal, "apng"), 2_500_000);
        assert_eq!(budget_bytes(PackPreset::Og, "zip"), 0);
    }

    /// TDD: plan paths carry the template + theme prefix (naming v2) and
    /// `plan_template` resolves the effective template for lookups.
    #[test]
    fn plan_paths_are_self_describing() {
        let options = PackOptions {
            template: Some("repo-minimal".to_owned()),
            ..PackOptions::default()
        };
        let plan = build_plan("gh/elcoosp/oghi", "oghi", &options);
        let og = plan
            .outputs
            .iter()
            .find(|o| o.preset == PackPreset::Og)
            .expect("og planned");
        assert_eq!(og.path, "og/dark/repo-minimal-dark-1200x630@1x.png");
        assert_eq!(plan_template(&plan, PackPreset::Og), "repo-minimal");
        let poster = plan
            .outputs
            .iter()
            .find(|o| o.role == OutputRole::Poster)
            .expect("poster planned");
        assert!(poster.path.ends_with("-poster-1280x400.png"));
        assert!(poster.path.contains("/dark/"));
        // Brand-mark presets fall back to an empty template id.
        assert_eq!(plan_template(&plan, PackPreset::Favicon), "");
    }

    /// TDD: budget honesty — bytes at/below pass, above fail, 0 disables.
    #[test]
    fn within_budget_semantics() {
        assert!(within_budget(100, 300_000));
        assert!(within_budget(300_000, 300_000));
        assert!(!within_budget(300_001, 300_000));
        assert!(within_budget(999_999_999, 0), "0 = untracked");
    }

    /// TDD: content types are container-accurate.
    #[test]
    fn content_types_are_accurate() {
        assert_eq!(content_type("png"), "image/png");
        assert_eq!(content_type("jpg"), "image/jpeg");
        assert_eq!(content_type("svg"), "image/svg+xml");
        assert_eq!(content_type("ico"), "image/x-icon");
        assert_eq!(content_type("mp4"), "video/mp4");
        assert_eq!(content_type("webmanifest"), "application/manifest+json");
    }

    /// TDD: favicon file names hit the standard widely-linked set.
    #[test]
    fn favicon_names_match_standard() {
        assert_eq!(favicon_file_name(32), "favicon-32x32.png");
        assert_eq!(favicon_file_name(180), "apple-touch-icon-180x180.png");
        assert_eq!(favicon_file_name(192), "android-chrome-192x192.png");
        assert_eq!(favicon_file_name(512), "android-chrome-512x512.png");
    }

    /// TDD: the plan serializes losslessly (server manifests are API
    /// responses — round-trip is the contract).
    #[test]
    fn plan_round_trips_through_json() {
        let plan = build_plan("gh/elcoosp/oghi", "oghi", &PackOptions::default());
        let json = serde_json::to_string(&plan).expect("serialize");
        let back: PackPlan = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, plan);
    }

    /// TDD: a `generated_at` option lands in… (documented behavior: the
    /// executor stamps it; the plan itself stays clock-free).
    #[test]
    fn default_options_render_both_themes() {
        let options = PackOptions::default();
        assert_eq!(options.themes, vec!["dark", "light"]);
        assert!(options.videos);
    }
}
