//! Rendering pipeline for oghi: [`RenderSpec`] + registry data in, encoded
//! image bytes out.
//!
//! Pipeline (ARCHITECTURE.md):
//! 1. load template from the gallery and validate the spec against it
//! 2. build the `MiniJinja` context and render final HTML
//! 3. extract `<style>` blocks — `from_html` drops them, so they are fed to
//!    the engine as a proper `StyleSheet` (this is what makes `@keyframes`
//!    templates work end-to-end)
//! 4. parse HTML into a node tree, lay out and rasterize with Takumi
//! 5. encode: single frame via `write_image`, timelines via `write_animation`
//!
//! Takumi loads **no** system fonts: register fonts explicitly on the
//! [`Renderer`] (see [`Renderer::load_font`]). The Geist family is compiled
//! into the binary — [`fonts::register_all`] — so every host renders
//! byte-identically (golden hashes are host-independent).

use std::sync::Arc;

use oghi_core::{
    AnimationFormat as DomainAnimationFormat, AnimationPreset, BrandKit, CoreError,
    OutputFormat as DomainOutputFormat, ProjectData, RenderSpec, Result, StaticFormat,
};
use oghi_templates::RenderContext;

pub mod fonts;

/// Developer asset packs (ADR-37): plan execution, brand marks, manifest.
pub mod pack;

#[cfg(test)]
pub mod probes;

use takumi::prelude::*;
use takumi::{from_html, render, render_svg, write_animation, write_image};

/// Fixed animation frame rate for WebP/APNG (SPEC §11: WebP ≤ 300 KB budget,
/// 25 fps is a safe ceiling under every encoder's `max_fps`).
pub const ANIMATION_FPS: u32 = 25;

/// Frame rate for long ambient loops (carousel, gradient-spin): slow linear
/// motion reads identically at 12 fps, and halving the frame count keeps
/// frame-heavy loops inside the SPEC §11 budget while cutting encode time.
pub const AMBIENT_FPS: u32 = 12;

/// Durations above this are ambient loops, not entrances.
pub const AMBIENT_THRESHOLD_MS: u64 = 2500;

/// GIF frame rate (SPEC §11: the compatibility fallback encodes at 12 fps —
/// halving the frame count keeps palette-quantized GIF files usable).
pub const GIF_FPS: u32 = 12;

/// Budget-ladder GIF frame rates (ADR-37): the pack executor retries an
/// over-budget GIF at these rates (frame-count ∝ fps) before recording
/// the honest over-budget verdict.
pub const GIF_BUDGET_LADDER: [u32; 2] = [10, 8];

/// SPEC §11 floor for delivered animations (3 s). MP4/WebM conversions
/// repeat the source timeline until the video clears this duration, so a
/// 1.2 s entrance ships as a multi-second, multi-frame video instead of a
/// 15-frame flicker (review feedback: "the mp4 video do not have many
/// frames").
pub const VIDEO_MIN_DURATION_MS: u64 = 3_000;

/// Safety cap on timeline repeats for one video conversion (a pathological
/// sub-300 ms source would otherwise need 10+ repeats; beyond this the
/// honest answer is "the source timeline is too short" — still encoded,
/// still recorded).
pub const VIDEO_MAX_LOOPS: u64 = 8;

/// Timeline repeats needed for one video conversion to reach
/// [`VIDEO_MIN_DURATION_MS`]: `ceil(min/duration) - 1`, capped at
/// [`VIDEO_MAX_LOOPS`]. Sources already at/over the floor repeat zero
/// times; a zero/unknown duration degrades to zero repeats (the plain
/// 1:1 conversion).
#[must_use]
pub fn video_loops(duration_ms: u64) -> u64 {
    if duration_ms == 0 || duration_ms >= VIDEO_MIN_DURATION_MS {
        return 0;
    }
    (VIDEO_MIN_DURATION_MS.div_ceil(duration_ms) - 1).min(VIDEO_MAX_LOOPS)
}

/// Frame rate for one animation encoding: entrances/count-ups run at 25 fps,
/// ambient loops longer than [`AMBIENT_THRESHOLD_MS`] drop to [`AMBIENT_FPS`],
/// GIF always encodes at [`GIF_FPS`] (SPEC §11).
#[must_use]
pub fn animation_fps(format: DomainAnimationFormat, duration_ms: u64) -> u32 {
    animation_fps_with_override(format, duration_ms, None)
}

/// Like [`animation_fps`] with a GIF fps override (ADR-37 budget ladder).
#[must_use]
pub fn animation_fps_with_override(
    format: DomainAnimationFormat,
    duration_ms: u64,
    gif_fps: Option<u32>,
) -> u32 {
    match format {
        DomainAnimationFormat::Gif => gif_fps.unwrap_or(GIF_FPS),
        _ if duration_ms > AMBIENT_THRESHOLD_MS => AMBIENT_FPS,
        _ => ANIMATION_FPS,
    }
}

/// Per-encoder loop metadata for a preset's looping semantics (SPEC §11:
/// shimmer/gradient-spin/carousel loop forever; the others freeze on their
/// final frame).
///
/// Encoder semantics differ and are pinned here:
/// - WebP / GIF: `loop_count = Some(0)` plays exactly once, `None` loops
///   forever (takumi maps `None` to `Repeat::Infinite` / infinite metadata).
/// - APNG: `num_plays = 0` means **infinite** per the APNG spec, so
///   play-once is `Some(1)` and infinite stays `None`.
#[must_use]
pub fn animation_options(
    format: DomainAnimationFormat,
    loops: bool,
) -> takumi::prelude::AnimationFormat {
    use takumi::prelude::{AnimatedGifOptions, AnimatedPngOptions};
    match (format, loops) {
        (DomainAnimationFormat::AnimatedWebp, true) => AnimationFormat::WebP(webp_options(None)),
        (DomainAnimationFormat::AnimatedWebp, false) => {
            AnimationFormat::WebP(webp_options(Some(0)))
        }
        (DomainAnimationFormat::Gif, true) => {
            AnimationFormat::Gif(AnimatedGifOptions::builder().build())
        }
        (DomainAnimationFormat::Gif, false) => {
            AnimationFormat::Gif(AnimatedGifOptions::builder().loop_count(Some(0)).build())
        }
        (DomainAnimationFormat::Apng, true) => {
            AnimationFormat::Apng(AnimatedPngOptions::builder().build())
        }
        // APNG `num_plays = 0` means infinite; play-once is `Some(1)`.
        (DomainAnimationFormat::Apng, false) => {
            AnimationFormat::Apng(AnimatedPngOptions::builder().loop_count(Some(1)).build())
        }
    }
}

/// Animated WebP encoding profile (design-system v3): the richer light
/// layers cost bytes per frame, so the encoder trades CPU for size —
/// `speed 6` (best compression) at quality 68 keeps gradients band-free
/// while comfortably inside the SPEC §11 300 KB animated budget.
fn webp_options(loop_count: Option<u16>) -> AnimatedWebpOptions {
    match loop_count {
        Some(count) => AnimatedWebpOptions::builder()
            .quality(68)
            .speed(Some(6))
            .loop_count(Some(count))
            .build(),
        None => AnimatedWebpOptions::builder()
            .quality(68)
            .speed(Some(6))
            .build(),
    }
}

/// Everything the renderer needs for one job.
#[derive(Debug, Clone)]
pub struct RenderRequest<'a> {
    /// What to render (template, theme, format, dimensions, animation).
    pub spec: &'a RenderSpec,
    /// Normalized registry data.
    pub project: &'a ProjectData,
    /// Brand identity (may be empty).
    pub brand: &'a BrandKit,
    /// Caller-known color scheme, resolving `Theme::Auto`.
    pub prefers_dark: bool,
    /// Free-tier watermark badge (billing decision, SPEC §6.3).
    pub watermark: bool,
    /// GIF frame-rate override (ADR-37 budget ladder: the pack executor
    /// retries over-budget GIFs at 10/8 fps). `None` = the SPEC §11
    /// default ([`GIF_FPS`]).
    pub gif_fps: Option<u32>,
}

/// Encoded output of one render job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderOutput {
    /// Primary artifact (static image or animation).
    pub bytes: Vec<u8>,
    /// Static PNG poster accompanying animated output (SPEC §8).
    pub poster: Option<Vec<u8>>,
    /// Timeline duration, when animated.
    pub animation_ms: Option<u32>,
}

/// Stateful renderer: font registry + Takumi engine.
pub struct Renderer {
    fonts: Fonts,
}

impl Default for Renderer {
    fn default() -> Self {
        Self::new()
    }
}

impl Renderer {
    /// Renderer with an empty font registry (register fonts before rendering).
    #[must_use]
    pub fn new() -> Self {
        Self {
            fonts: Fonts::default(),
        }
    }

    /// Registers one font from raw bytes (TTF/OTF/WOFF/WOFF2).
    ///
    /// Returns the number of families the font contributed.
    ///
    /// # Errors
    /// Returns [`CoreError::RenderFailure`] when the font cannot be decoded.
    pub fn load_font(&mut self, bytes: Vec<u8>) -> Result<usize> {
        self.fonts
            .register(FontResource::new(bytes))
            .map(|families| families.len())
            .map_err(|err| CoreError::RenderFailure(format!("font registration: {err}")))
    }

    /// Renders one request using the **bundled gallery** template.
    ///
    /// # Errors
    /// Propagates domain validation ([`oghi_core::CoreError`]) and wraps all
    /// engine failures into [`CoreError::RenderFailure`].
    pub fn render(&self, request: &RenderRequest<'_>) -> Result<RenderOutput> {
        let template = oghi_templates::load(&request.spec.template_id)?;
        self.render_template(&template, request)
    }

    /// Renders one request against a caller-supplied template (the `oghi
    /// watch` path for local template folders under development).
    ///
    /// # Errors
    /// Propagates domain validation and engine failures like [`Renderer::render`].
    pub fn render_template(
        &self,
        template: &oghi_templates::Template,
        request: &RenderRequest<'_>,
    ) -> Result<RenderOutput> {
        let spec = request.spec;
        spec.validate()?;

        oghi_templates::validate_spec_against(template, spec)?;

        let theme = spec.theme.resolve(request.prefers_dark);
        let dimensions = spec.dimensions()?;
        let context = RenderContext {
            project: request.project,
            brand: request.brand,
            palette_overrides: &spec.palette_overrides,
            theme,
            dimensions,
            watermark: request.watermark,
            animation: spec.animation,
        };

        let html = oghi_templates::render_html_from(template, None, &context)?;
        let (body_html, css) = extract_styles(&html);
        let stylesheet = Arc::new(build_stylesheet(css.as_str())?);

        let node = from_html(&body_html, FromHtmlOptions::default())
            .map_err(|err| CoreError::RenderFailure(format!("html parse: {err}")))?;

        match spec.format {
            DomainOutputFormat::Static(format) => self
                .render_static(node, stylesheet, dimensions, format)
                .map(|bytes| RenderOutput {
                    bytes,
                    poster: None,
                    animation_ms: None,
                }),
            DomainOutputFormat::Animated(format) => {
                let preset = spec
                    .animation
                    .expect("validated: animated output carries a preset");
                self.render_animated(
                    node,
                    stylesheet,
                    dimensions,
                    format,
                    preset,
                    &body_html,
                    request.gif_fps,
                )
            }
        }
    }

    /// Single-frame render + encode (raster and vector backends).
    fn render_static(
        &self,
        node: Node,
        stylesheet: Arc<StyleSheet>,
        dimensions: (u32, u32),
        format: StaticFormat,
    ) -> Result<Vec<u8>> {
        match format {
            StaticFormat::Png | StaticFormat::Jpeg | StaticFormat::Webp => {
                let options = self.options(node, stylesheet, dimensions, 0);
                let image = render(options)
                    .map_err(|err| CoreError::RenderFailure(format!("render: {err}")))?;
                let encode = |format| {
                    let mut bytes = Vec::new();
                    write_image(&image, &mut bytes, format)
                        .map_err(|err| CoreError::RenderFailure(format!("encode: {err}")))?;
                    Ok(bytes)
                };
                match format {
                    StaticFormat::Png => encode(takumi::prelude::OutputFormat::Png),
                    StaticFormat::Jpeg => encode(takumi::prelude::OutputFormat::Jpeg {
                        quality: Quality::new(90),
                    }),
                    StaticFormat::Webp => encode(takumi::prelude::OutputFormat::WebP {
                        quality: Quality::new(90),
                    }),
                    StaticFormat::Svg => unreachable!("svg handled below"),
                }
            }
            // Vector backend (SPEC §6.3): same node tree, no rasterization —
            // output stays crisp at any zoom and scales losslessly.
            StaticFormat::Svg => {
                let svg = render_svg(
                    SvgOptions::builder()
                        .viewport(Viewport::new(dimensions))
                        .node(node)
                        .fonts(&self.fonts)
                        .stylesheet(stylesheet)
                        .build(),
                )
                .map_err(|err| CoreError::RenderFailure(format!("render svg: {err}")))?;
                Ok(svg.into_bytes())
            }
        }
    }

    /// Frame-timeline render + encode, with a PNG poster. The parameter
    /// list mirrors the render dispatch inputs one-to-one (parsing once,
    /// encoding twice in the pack budget ladder).
    #[allow(clippy::too_many_arguments)]
    fn render_animated(
        &self,
        node: Node,
        stylesheet: Arc<StyleSheet>,
        dimensions: (u32, u32),
        format: DomainAnimationFormat,
        preset: AnimationPreset,
        poster_html: &str,
        gif_fps: Option<u32>,
    ) -> Result<RenderOutput> {
        let duration_ms = preset.duration_ms();
        let scene = SequentialScene::builder()
            .options(self.options(node, stylesheet.clone(), dimensions, 0))
            .duration_ms(duration_ms)
            .build();

        let animation_format = animation_options(format, preset.loops());

        let mut bytes = Vec::new();
        write_animation(
            &[scene],
            animation_fps_with_override(format, u64::from(duration_ms), gif_fps),
            animation_format,
            &mut bytes,
        )
        .map_err(|err| CoreError::RenderFailure(format!("encode animation: {err}")))?;

        // Poster: first frame as PNG (SPEC §8 requires it beside every
        // animation). Re-parsing is cheap and keeps `Node` single-ownership.
        let poster_node = from_html(poster_html, FromHtmlOptions::default())
            .map_err(|err| CoreError::RenderFailure(format!("html parse: {err}")))?;
        let poster_options = self.options(poster_node, stylesheet, dimensions, 0);
        let poster_image = render(poster_options)
            .map_err(|err| CoreError::RenderFailure(format!("render poster: {err}")))?;
        let mut poster = Vec::new();
        write_image(
            &poster_image,
            &mut poster,
            takumi::prelude::OutputFormat::Png,
        )
        .map_err(|err| CoreError::RenderFailure(format!("encode poster: {err}")))?;

        Ok(RenderOutput {
            bytes,
            poster: Some(poster),
            animation_ms: Some(duration_ms),
        })
    }

    /// Builds Takumi render options: viewport, fonts, injected stylesheet.
    fn options(
        &self,
        node: Node,
        stylesheet: Arc<StyleSheet>,
        dimensions: (u32, u32),
        time_ms: u64,
    ) -> RenderOptions<'_> {
        RenderOptions::builder()
            .viewport(Viewport::new(dimensions))
            .node(node)
            .fonts(&self.fonts)
            .stylesheet(stylesheet)
            .time_ms(time_ms)
            .build()
    }
}

/// Parses template CSS into the engine stylesheet (empty CSS stays empty).
fn build_stylesheet(css: &str) -> Result<StyleSheet> {
    if css.trim().is_empty() {
        return Ok(StyleSheet::default());
    }
    StyleSheet::parse(css)
        .map_err(|err| CoreError::RenderFailure(format!("stylesheet parse: {err}")))
}

/// Extracts every `<style>…</style>` block from rendered HTML.
///
/// Returns `(html_without_style_blocks, concatenated_css)`. `from_html` drops
/// `<style>` elements, so the pipeline must lift their content into the
/// engine's stylesheet instead (module docs).
#[must_use]
pub fn extract_styles(html: &str) -> (String, String) {
    let mut body = String::with_capacity(html.len());
    let mut css = String::new();
    let mut rest = html;

    while let Some(open) = find_tag(rest) {
        body.push_str(&rest[..open.start]);
        let Some(close) = rest[open.content_end..].find("</style>") else {
            // Unterminated block: drop the remainder from the body, keep
            // whatever CSS content we saw for the engine to parse loosely.
            css.push_str(&rest[open.content_end..]);
            rest = "";
            break;
        };
        css.push_str(&rest[open.content_end..open.content_end + close]);
        css.push('\n');
        rest = &rest[open.content_end + close + "</style>".len()..];
    }
    body.push_str(rest);

    (body, css)
}

/// Byte offsets of one `<style …>` opening tag in a haystack.
struct StyleTag {
    start: usize,
    content_end: usize,
}

/// Finds the next `<style` opening tag and the offset where its CSS content
/// starts (after the closing `>` of the opening tag).
fn find_tag(haystack: &str) -> Option<StyleTag> {
    let start = haystack.find("<style")?;
    let tag_end = haystack[start..].find('>')? + start;
    Some(StyleTag {
        start,
        content_end: tag_end + 1,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use oghi_core::{AnimationFormat as DomainAnimationFormat, OutputFormat as DomainOutputFormat};
    use pretty_assertions::assert_eq;
    use std::hash::Hasher;

    const SAMPLE_HTML: &str =
        "<style>a{color:red}</style><div>ok</div><style>b{color:blue}</style>";

    /// TDD: `<style>` blocks move from body to CSS, in order, all occurrences.
    #[test]
    fn extracts_all_style_blocks() {
        let (body, css) = extract_styles(SAMPLE_HTML);
        assert_eq!(body, "<div>ok</div>");
        assert_eq!(css, "a{color:red}\nb{color:blue}\n");
    }

    /// TDD: HTML without styles passes through untouched (empty CSS).
    #[test]
    fn html_without_style_is_untouched() {
        let (body, css) = extract_styles("<div>plain</div>");
        assert_eq!(body, "<div>plain</div>");
        assert_eq!(css, "", "css must stay empty");
    }

    /// TDD: attributes on the opening tag are skipped, not treated as CSS.
    #[test]
    fn style_tag_attributes_are_skipped() {
        let (body, css) = extract_styles("<style type=\"text/css\">x{y:1}</style>");
        assert_eq!(body, "");
        assert_eq!(css, "x{y:1}\n");
    }

    /// TDD: unterminated style block does not panic; content goes to CSS.
    #[test]
    fn unterminated_style_block_is_handled() {
        let (body, css) = extract_styles("<div>a</div><style>x{y:1}");
        assert_eq!(body, "<div>a</div>");
        assert_eq!(css, "x{y:1}");
    }

    /// Renderer with the bundled Geist faces (+ host `DejaVu` as symbol
    /// fallback when present). Bundled fonts make goldens host-independent;
    /// the harness can never fail to produce a renderer anymore.
    fn font_renderer() -> Renderer {
        let mut renderer = Renderer::new();
        fonts::register_all(&mut renderer);
        fonts::register_host_fallback(&mut renderer);
        renderer
    }

    fn fixture_request(spec: &RenderSpec, watermark: bool) -> RenderRequest<'_> {
        use std::sync::OnceLock;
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
            prefers_dark: false,
            watermark,
            gif_fps: None,
        }
    }

    /// TDD — M0 exit criterion 1: a bundled template renders to a real PNG.
    #[test]
    fn renders_repo_classic_static_png() {
        let renderer = font_renderer();
        let spec = RenderSpec::default();
        let request = fixture_request(&spec, true);
        let output = renderer.render(&request).expect("renders");
        assert_eq!(&output.bytes[..4], &[0x89, b'P', b'N', b'G'], "PNG magic");
        assert!(output.poster.is_none());
        assert!(output.animation_ms.is_none());
    }

    /// TDD — M0 exit criterion 2: `@keyframes` in a template `<style>` renders
    /// an animated WebP plus its PNG poster.
    #[test]
    fn renders_keyframes_to_animated_webp_with_poster() {
        let renderer = font_renderer();
        let spec = RenderSpec {
            template_id: "repo-classic".to_owned(),
            format: DomainOutputFormat::Animated(DomainAnimationFormat::AnimatedWebp),
            animation: Some(AnimationPreset::EntranceRise),
            ..RenderSpec::default()
        };
        let output = renderer
            .render(&fixture_request(&spec, false))
            .expect("renders");
        assert_eq!(&output.bytes[..4], b"RIFF", "WebP container magic (RIFF)");
        assert_eq!(&output.bytes[8..12], b"WEBP", "WebP format tag");
        let poster = output.poster.as_ref().expect("poster beside animation");
        assert_eq!(&poster[..4], &[0x89, b'P', b'N', b'G'], "poster is PNG");
        assert_eq!(output.animation_ms, Some(1200), "entrance-rise duration");
    }

    /// TDD: golden image guard — each bundled template's encoded PNG must
    /// match the committed hash. Missing golden files bootstrap themselves
    /// on first run; once committed, any pixel diff fails the suite
    /// (SPEC §6.3 golden tests).
    #[test]
    fn golden_all_templates_og_light() {
        let renderer = font_renderer();
        for template_id in oghi_templates::ids() {
            let spec = RenderSpec {
                template_id: template_id.to_owned(),
                ..RenderSpec::default()
            };
            let request = fixture_request(&spec, true);
            let output = renderer
                .render(&request)
                .unwrap_or_else(|err| panic!("golden render for `{template_id}`: {err}"));

            let golden_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../golden");
            std::fs::create_dir_all(&golden_dir).expect("golden dir");
            let golden_file = golden_dir.join(format!("{template_id}-og-light.png.hash"));

            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            std::hash::Hash::hash_slice(&output.bytes, &mut hasher);
            let hash = hasher.finish();

            if let Ok(expected) = std::fs::read_to_string(&golden_file) {
                assert_eq!(
                    hash.to_string(),
                    expected.trim(),
                    "golden mismatch for {template_id} (light, og) — \
                     justify the visual diff or re-commit the golden"
                );
            } else {
                std::fs::write(&golden_file, format!("{hash}\n")).expect("write golden");
                println!("golden bootstrapped: {}", golden_file.display());
            }
        }
    }

    /// TDD — M1: the count-up preset drives the repo-gradient digit strips
    /// through the engine (per-digit `@keyframes` emitted by the template).
    #[test]
    fn renders_count_up_to_animated_webp() {
        let renderer = font_renderer();
        let spec = RenderSpec {
            template_id: "repo-gradient".to_owned(),
            format: DomainOutputFormat::Animated(DomainAnimationFormat::AnimatedWebp),
            animation: Some(AnimationPreset::CountUp),
            ..RenderSpec::default()
        };
        let output = renderer
            .render(&fixture_request(&spec, false))
            .expect("renders");
        assert_eq!(&output.bytes[..4], b"RIFF", "WebP container magic");
        assert_eq!(&output.bytes[8..12], b"WEBP", "WebP format tag");
        let poster = output.poster.as_ref().expect("poster beside animation");
        assert_eq!(&poster[..4], &[0x89, b'P', b'N', b'G'], "poster is PNG");
        assert_eq!(output.animation_ms, Some(1500), "count-up duration");
    }

    /// TDD — M1: vector output via the SVG backend (SPEC §6.3).
    #[test]
    fn renders_repo_classic_svg() {
        let renderer = font_renderer();
        let spec = RenderSpec {
            format: DomainOutputFormat::Static(StaticFormat::Svg),
            ..RenderSpec::default()
        };
        let output = renderer
            .render(&fixture_request(&spec, true))
            .expect("renders");
        let svg = String::from_utf8(output.bytes).expect("svg is utf-8");
        assert!(svg.starts_with("<svg"), "svg document root");
        assert!(svg.contains("width=\"1200\""), "viewport width carried");
        // The default accent token resolved to concrete ink in the vector
        // output (design system: colors are tokens, resolved at paint time).
        // The default spec resolves Auto → light, so the LIGHT cobalt pair
        // is what lands in the SVG.
        assert!(svg.contains("#1d4ed8"), "theme palette present: {svg:.200}");
        assert!(!svg.contains("base64"), "true vector, not a bitmap wrapper");
    }

    /// TDD — M1: palette overrides from the spec reach the rendered tree.
    /// Vector output makes the assertion exact (the chip carries the hex).
    #[test]
    fn palette_overrides_flow_into_render() {
        let renderer = font_renderer();
        let mut overrides = std::collections::BTreeMap::new();
        // Non-collapsible hex: survives the SVG encoder's nibble compaction.
        overrides.insert("primary".to_owned(), "#4c8dff".to_owned());
        let spec = RenderSpec {
            format: DomainOutputFormat::Static(StaticFormat::Svg),
            palette_overrides: overrides,
            ..RenderSpec::default()
        };
        let output = renderer
            .render(&fixture_request(&spec, false))
            .expect("renders");
        let svg = String::from_utf8(output.bytes).expect("svg is utf-8");
        assert!(
            svg.contains("#4c8dff"),
            "override color rendered: {svg:.400}"
        );

        // Invalid hex fails before any rendering work happens.
        let mut overrides = std::collections::BTreeMap::new();
        overrides.insert("primary".to_owned(), "rgb(1,2,3)".to_owned());
        let spec = RenderSpec {
            format: DomainOutputFormat::Static(StaticFormat::Svg),
            palette_overrides: overrides,
            ..RenderSpec::default()
        };
        assert_eq!(
            renderer
                .render(&fixture_request(&spec, false))
                .unwrap_err()
                .code(),
            "invalid_hex_color"
        );
    }

    /// TDD (ADR-33): a named palette preset drives the WHOLE derived identity
    /// — accent pair, glow/spot/beam alphas and mesh wash all come from the
    /// resolved accent, not from hardcoded token defaults.
    #[test]
    fn palette_preset_drives_derived_identity() {
        let renderer = font_renderer();
        let mut overrides = std::collections::BTreeMap::new();
        overrides.insert("palette".to_owned(), "ember".to_owned());
        let spec = RenderSpec {
            theme: oghi_core::Theme::Dark,
            format: DomainOutputFormat::Static(StaticFormat::Svg),
            palette_overrides: overrides,
            ..RenderSpec::default()
        };
        let output = renderer
            .render(&fixture_request(&spec, false))
            .expect("renders");
        let svg = String::from_utf8(output.bytes).expect("svg is utf-8");
        // ember dark accent #fb923c → rgb(251, 146, 60) in the derived glow.
        // The SVG encoder serializes `rgba()` as hex + fill-opacity; the
        // accent hex AND its derived alphas must both be present.
        assert!(svg.contains("#fb923c"), "accent hex rendered: {svg:.600}");
        assert!(
            svg.contains(r##"fill="#fb923c" fill-opacity=""##),
            "derived alpha layer rendered"
        );
        // The gradient end follows the preset's second stop (#fbbf24).
        assert!(svg.contains("#fbbf24"), "accent-2 from preset: {svg:.600}");

        // Unknown palette names fail with the invalid_palette code.
        let mut overrides = std::collections::BTreeMap::new();
        overrides.insert("palette".to_owned(), "slop".to_owned());
        let spec = RenderSpec {
            format: DomainOutputFormat::Static(StaticFormat::Svg),
            palette_overrides: overrides,
            ..RenderSpec::default()
        };
        assert_eq!(
            renderer
                .render(&fixture_request(&spec, false))
                .unwrap_err()
                .code(),
            "invalid_palette"
        );
    }

    /// TDD: domain validation errors surface unchanged (no engine roundtrip).
    #[test]
    fn invalid_specs_fail_before_rendering() {
        let renderer = Renderer::new();
        // Static format carrying an animation preset: rejected.
        let spec = RenderSpec {
            animation: Some(AnimationPreset::Shimmer),
            ..RenderSpec::default()
        };
        let err = renderer.render(&fixture_request(&spec, false)).unwrap_err();
        assert_eq!(err.code(), "unknown_animation_preset");

        // Unknown template id: rejected.
        let spec = RenderSpec {
            template_id: "nope".to_owned(),
            ..RenderSpec::default()
        };
        let err = renderer.render(&fixture_request(&spec, false)).unwrap_err();
        assert_eq!(err.code(), "unknown_template");
    }

    /// TDD — M3: loop metadata per encoder semantics (SPEC §11 mapping).
    #[test]
    fn animation_loop_options_match_encoder_semantics() {
        use oghi_core::AnimationFormat as F;
        let loops = animation_options(F::AnimatedWebp, true);
        assert!(
            matches!(loops, takumi::prelude::AnimationFormat::WebP(o) if o.loop_count.is_none())
        );
        let once = animation_options(F::AnimatedWebp, false);
        assert!(
            matches!(once, takumi::prelude::AnimationFormat::WebP(o) if o.loop_count == Some(0))
        );

        let loops = animation_options(F::Gif, true);
        assert!(
            matches!(loops, takumi::prelude::AnimationFormat::Gif(o) if o.loop_count.is_none())
        );
        let once = animation_options(F::Gif, false);
        assert!(
            matches!(once, takumi::prelude::AnimationFormat::Gif(o) if o.loop_count == Some(0))
        );

        // APNG `num_plays = 0` means infinite, so play-once is `Some(1)`.
        let loops = animation_options(F::Apng, true);
        assert!(
            matches!(loops, takumi::prelude::AnimationFormat::Apng(o) if o.loop_count.is_none())
        );
        let once = animation_options(F::Apng, false);
        assert!(
            matches!(once, takumi::prelude::AnimationFormat::Apng(o) if o.loop_count == Some(1))
        );

        assert_eq!(
            animation_fps(F::Gif, 1000),
            12,
            "GIF fallback runs at 12 fps"
        );
        assert_eq!(
            animation_fps(F::AnimatedWebp, 1200),
            25,
            "entrance keeps 25 fps"
        );
        assert_eq!(animation_fps(F::Apng, 2000), 25, "short loop keeps 25 fps");
        assert_eq!(
            animation_fps(F::AnimatedWebp, 4000),
            12,
            "ambient loop drops to 12 fps"
        );
    }

    /// TDD — M3: every one of the six presets produces an animated WebP
    /// (with its PNG poster) from its bundled template.
    #[test]
    fn all_six_presets_render_animated_webp() {
        let cases = [
            ("repo-classic", AnimationPreset::EntranceRise, 1200),
            ("repo-gradient", AnimationPreset::CountUp, 1500),
            ("repo-terminal", AnimationPreset::Shimmer, 2000),
            ("repo-gradient", AnimationPreset::GradientSpin, 6000),
            ("repo-contributors", AnimationPreset::Carousel, 4000),
            ("repo-terminal", AnimationPreset::TerminalType, 2000),
        ];
        let renderer = font_renderer();
        for (template_id, preset, duration) in cases {
            let spec = RenderSpec {
                template_id: template_id.to_owned(),
                format: DomainOutputFormat::Animated(DomainAnimationFormat::AnimatedWebp),
                animation: Some(preset),
                ..RenderSpec::default()
            };
            let output = renderer
                .render(&fixture_request(&spec, false))
                .unwrap_or_else(|err| panic!("{template_id}/{}: {err}", preset.as_str()));
            assert_eq!(&output.bytes[..4], b"RIFF", "{template_id}: webp magic");
            assert_eq!(&output.bytes[8..12], b"WEBP", "{template_id}: webp tag");
            assert_eq!(output.animation_ms, Some(duration), "{template_id}");
            let poster = output.poster.as_ref().expect("poster");
            assert_eq!(&poster[..4], &[0x89, b'P', b'N', b'G'], "poster png");
        }
    }

    /// TDD — M3: the carousel preset drives the contributors track, and the
    /// org-card entrance drives its rise animation, through the engine.
    #[test]
    fn carousel_and_org_card_render() {
        let renderer = font_renderer();
        let cases = [
            ("repo-contributors", AnimationPreset::Carousel, 4000),
            ("org-card", AnimationPreset::EntranceRise, 1200),
        ];
        for (template_id, preset, duration) in cases {
            let spec = RenderSpec {
                template_id: template_id.to_owned(),
                format: DomainOutputFormat::Animated(DomainAnimationFormat::AnimatedWebp),
                animation: Some(preset),
                ..RenderSpec::default()
            };
            let output = renderer
                .render(&fixture_request(&spec, false))
                .unwrap_or_else(|err| panic!("{template_id}: {err}"));
            assert_eq!(&output.bytes[..4], b"RIFF", "{template_id} webp magic");
            assert_eq!(
                output.animation_ms,
                Some(duration),
                "{template_id} duration"
            );
        }
    }

    /// TDD — M3: the two fallback encoders produce structurally valid files:
    /// GIF (`GIF89a` + netscape looping ext handled by the encoder) and APNG
    /// (PNG signature + `acTL` animation control chunk).
    #[test]
    fn gif_and_apng_exports_are_structurally_valid() {
        let renderer = font_renderer();
        let shimmer = |format| RenderSpec {
            template_id: "repo-terminal".to_owned(),
            format,
            animation: Some(AnimationPreset::Shimmer),
            ..RenderSpec::default()
        };
        let gif = renderer
            .render(&fixture_request(
                &shimmer(DomainOutputFormat::Animated(DomainAnimationFormat::Gif)),
                false,
            ))
            .expect("gif renders");
        assert_eq!(&gif.bytes[..6], b"GIF89a", "gif signature");
        assert_eq!(gif.animation_ms, Some(2000));
        assert!(gif.poster.is_some(), "gif keeps its poster");

        let apng = renderer
            .render(&fixture_request(
                &shimmer(DomainOutputFormat::Animated(DomainAnimationFormat::Apng)),
                false,
            ))
            .expect("apng renders");
        assert_eq!(
            &apng.bytes[..8],
            &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]
        );
        let has_actl = apng.bytes.windows(4).any(|w| w == b"acTL");
        assert!(has_actl, "apng carries the animation control chunk");
    }

    /// TDD — M3: the animated WebP budget (SPEC §11: ≤ 300 KB) holds for
    /// every preset at OG dimensions on the reference fixture.
    #[test]
    fn animated_webp_respects_size_budget() {
        const BUDGET: usize = 300 * 1024;
        let presets = [
            (AnimationPreset::EntranceRise, "repo-classic"),
            (AnimationPreset::CountUp, "repo-gradient"),
            (AnimationPreset::Shimmer, "repo-terminal"),
            (AnimationPreset::GradientSpin, "repo-gradient"),
            (AnimationPreset::Carousel, "repo-contributors"),
            (AnimationPreset::TerminalType, "repo-terminal"),
        ];
        let renderer = font_renderer();
        for (preset, template_id) in presets {
            let spec = RenderSpec {
                template_id: template_id.to_owned(),
                format: DomainOutputFormat::Animated(DomainAnimationFormat::AnimatedWebp),
                animation: Some(preset),
                ..RenderSpec::default()
            };
            let output = renderer
                .render(&fixture_request(&spec, false))
                .unwrap_or_else(|err| panic!("{template_id}/{}: {err}", preset.as_str()));
            assert!(
                output.bytes.len() <= BUDGET,
                "{template_id}/{}: {} bytes exceeds the 300 KB budget",
                preset.as_str(),
                output.bytes.len()
            );
        }
    }
}
