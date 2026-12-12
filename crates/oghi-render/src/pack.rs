//! Pack execution (ADR-37): a [`PackPlan`] in, rendered artifacts +
//! `manifest.json` + `embed/` snippets out.
//!
//! The executor is deterministic end to end: same renderer state, same
//! project data, same options → byte-identical packs (no wall-clock
//! unless `PackOptions.generated_at` is set). MP4/WebM conversions shell
//! out to `ffmpeg` when present and record honest skips when not — the
//! manifest always states what actually shipped.
//!
//! Brand marks (favicon/badge) are drawn by the executor itself:
//! - favicon PNGs render a rounded accent tile + the project initial
//!   through the same engine (one mini template, all bundled faces);
//! - favicon SVG + badge SVGs are hand-built vector documents;
//! - `favicon.ico` embeds the rendered 16/32/48 PNGs (PNG-in-ICO is the
//!   standard-compliant compression for Vista+ shells).

use std::collections::BTreeMap;

use oghi_core::pack::{
    OutputRole, PackOptions, PackPlan, PackPreset, PlannedOutput, build_plan, plan_template,
    rendition_path, within_budget,
};
use oghi_core::{AnimationPreset, BrandKit, ProjectData, RenderSpec, Result, StaticFormat, Theme};
use serde_json::json;

use crate::{Renderer, animation_fps_with_override, video_loops};

/// Execution input: renderer + normalized data + the plan options.
pub struct PackExecution<'a> {
    /// Renderer with fonts loaded (use [`fonts::register_all`] first).
    pub renderer: &'a Renderer,
    /// Normalized project data.
    pub project: &'a ProjectData,
    /// Brand identity (may be empty).
    pub brand: &'a BrandKit,
    /// Source coordinates as given (`gh/elcoosp/oghi`).
    pub source: String,
    /// Plan options (presets, themes, template override, base URL…).
    pub options: PackOptions,
}

/// Whether one planned output actually rendered (and why not, when not).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArtifactStatus {
    /// Bytes are the real rendition.
    Rendered,
    /// The output did not render — the manifest states the reason.
    Skipped(String),
}

/// One executed output: the planned facts + the produced bytes.
#[derive(Debug, Clone)]
pub struct PackArtifact {
    /// The planned facts (path, budget, content type…).
    pub planned: PlannedOutput,
    /// Rendered / skipped (+ reason).
    pub status: ArtifactStatus,
    /// Produced bytes (empty when skipped).
    pub bytes: Vec<u8>,
    /// Encoder provenance (`"takumi"` for renders, `"ffmpeg"` for videos).
    pub encoder: Option<String>,
}

impl PackArtifact {
    /// Convenience: `Some(&bytes)` when rendered.
    #[must_use]
    pub fn rendered_bytes(&self) -> Option<&[u8]> {
        match self.status {
            ArtifactStatus::Rendered => Some(&self.bytes),
            ArtifactStatus::Skipped(_) => None,
        }
    }
}

/// The finished pack: plan + artifacts + the manifest bytes.
pub struct PackResult {
    /// The plan every artifact came from.
    pub plan: PackPlan,
    /// Executed outputs in plan order, then `manifest.json` + `embed/`
    /// snippets.
    pub artifacts: Vec<PackArtifact>,
    /// `manifest.json` bytes (also present in `artifacts`).
    pub manifest: Vec<u8>,
}

/// Renders every planned output into a finished pack.
///
/// # Errors
/// Template/encoding failures fail the whole pack (a broken render is a
/// product bug); *video* conversion failures and missing encoders skip
/// honestly instead.
pub fn build_pack(exec: &PackExecution<'_>) -> Result<PackResult> {
    let plan = build_plan(&exec.source, &exec.project.name, &exec.options);
    let mut artifacts: Vec<PackArtifact> = Vec::with_capacity(plan.outputs.len() + 5);
    // planned-path → rendered bytes (the ICO/video steps read earlier
    // renditions from here).
    let mut rendered: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    // Poster reuse: the animated encode already produces the first-frame
    // PNG — remember it per poster path so the poster output reuses it.
    let mut posters: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    // planned-path → (timeline ms, encoded fps) for animated renditions —
    // the video conversions read the source timing from here.
    let mut durations: BTreeMap<String, (u64, u32)> = BTreeMap::new();

    for planned in &plan.outputs {
        let artifact = execute_output(
            exec,
            planned,
            &plan,
            &mut rendered,
            &mut posters,
            &mut durations,
        )?;
        if let ArtifactStatus::Rendered = artifact.status {
            rendered.insert(artifact.planned.path.clone(), artifact.bytes.clone());
        }
        artifacts.push(artifact);
    }

    // The manifest needs every rendition — built after the loop.
    let manifest_bytes = build_manifest(&plan, &exec.options, &artifacts);
    artifacts.push(PackArtifact {
        planned: PlannedOutput {
            preset: PackPreset::Og,
            role: OutputRole::Manifest,
            format: "json".to_owned(),
            theme: String::new(),
            width: None,
            height: None,
            scale: None,
            path: "manifest.json".to_owned(),
            content_type: "application/json".to_owned(),
            budget_bytes: 0,
            animation: None,
        },
        status: ArtifactStatus::Rendered,
        bytes: manifest_bytes.clone(),
        encoder: Some("oghi".to_owned()),
    });

    artifacts.extend(build_snippets(&plan, &exec.options, &artifacts));

    Ok(PackResult {
        plan,
        artifacts,
        manifest: manifest_bytes,
    })
}

/// Writes a finished pack to disk (the CLI path). Returns the relative
/// paths written, in artifact order.
///
/// # Errors
/// [`CoreError::Io`] when directories/files cannot be created/written.
pub fn write_pack(result: &PackResult, out_dir: &std::path::Path) -> Result<Vec<String>> {
    let mut written = Vec::with_capacity(result.artifacts.len());
    for artifact in &result.artifacts {
        if artifact.status != ArtifactStatus::Rendered {
            continue;
        }
        let path = out_dir.join(&artifact.planned.path);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&path, &artifact.bytes)?;
        written.push(artifact.planned.path.clone());
    }
    Ok(written)
}

/// Executes one planned output.
///
/// The match IS the dispatch table — one arm per planned role/preset
/// pairing; splitting it would scatter the contract.
#[allow(clippy::too_many_lines)]
fn execute_output(
    exec: &PackExecution<'_>,
    planned: &PlannedOutput,
    plan: &PackPlan,
    rendered: &mut BTreeMap<String, Vec<u8>>,
    posters: &mut BTreeMap<String, Vec<u8>>,
    durations: &mut BTreeMap<String, (u64, u32)>,
) -> Result<PackArtifact> {
    let artifact = |status: ArtifactStatus, bytes: Vec<u8>, encoder: Option<&str>| PackArtifact {
        planned: planned.clone(),
        status,
        bytes,
        encoder: encoder.map(str::to_owned),
    };
    let skip = move |reason: String| artifact(ArtifactStatus::Skipped(reason), Vec::new(), None);

    let preset = planned.preset;
    let theme = planned.theme.as_str();
    let width = planned.width.unwrap_or_default();
    let height = planned.height.unwrap_or_default();

    match planned.role {
        OutputRole::Animated => {
            let format = planned.format.as_str();
            if format == "mp4" || format == "webm" {
                return Ok(execute_video(
                    planned,
                    plan,
                    rendered,
                    durations,
                    exec.options.videos,
                ));
            }
            let Some(template_id) = effective_template(exec, plan, preset) else {
                return Ok(skip("animated preset has no template".to_owned()));
            };
            let template = oghi_templates::load(&template_id)?;
            let Some(animation) = template_animation(&template) else {
                return Ok(skip(format!(
                    "template `{template_id}` declares no animation preset"
                )));
            };
            let format_enum = match format {
                "gif" => oghi_core::AnimationFormat::Gif,
                "apng" => oghi_core::AnimationFormat::Apng,
                other => {
                    return Ok(skip(format!("unsupported animated format `{other}`")));
                }
            };
            let spec = RenderSpec {
                template_id,
                theme: Theme::parse(theme)?,
                custom_dimensions: Some((width, height)),
                format: oghi_core::OutputFormat::Animated(format_enum),
                animation: Some(animation),
                ..RenderSpec::default()
            };
            let request = crate::RenderRequest {
                spec: &spec,
                project: exec.project,
                brand: exec.brand,
                prefers_dark: theme == "dark",
                watermark: false,
                gif_fps: None,
            };
            let mut output = exec.renderer.render_template(&template, &request)?;
            // The fps the encoder actually ran at (fix: the APNG/WebP
            // encodes never run the GIF ladder — they encode at the
            // format's own rate).
            let animation_ms = u64::from(output.animation_ms.unwrap_or(0));
            let mut fps_used = animation_fps_with_override(format_enum, animation_ms, None);
            // ADR-37 budget ladder: an over-budget GIF re-encodes at lower
            // frame rates (bytes ∝ frames ∝ fps) before the honest
            // over-budget verdict lands in the manifest.
            if format == "gif" {
                for &ladder_fps in &crate::GIF_BUDGET_LADDER {
                    let within = planned.budget_bytes == 0
                        || u64::try_from(output.bytes.len()).unwrap_or(u64::MAX)
                            <= planned.budget_bytes;
                    if within {
                        break;
                    }
                    let retry_request = crate::RenderRequest {
                        gif_fps: Some(ladder_fps),
                        ..crate::RenderRequest {
                            spec: &spec,
                            project: exec.project,
                            brand: exec.brand,
                            prefers_dark: theme == "dark",
                            watermark: false,
                            gif_fps: None,
                        }
                    };
                    let retry = exec.renderer.render_template(&template, &retry_request)?;
                    if retry.bytes.len() < output.bytes.len() {
                        output = retry;
                        fps_used = ladder_fps;
                    }
                }
            }
            if let Some(poster) = &output.poster {
                posters
                    .entry(format!("{}/{theme}/{width}x{height}", preset.as_str()))
                    .or_insert_with(|| poster.clone());
            }
            let mut out_artifact = artifact(ArtifactStatus::Rendered, output.bytes, Some("takumi"));
            if let Some(animation) = &mut out_artifact.planned.animation {
                animation.fps = fps_used;
                animation.duration_ms = animation_ms;
            }
            durations.insert(planned.path.clone(), (animation_ms, fps_used));
            Ok(out_artifact)
        }
        OutputRole::Static | OutputRole::Poster => {
            // Poster bytes may already exist from the animated encode.
            if planned.role == OutputRole::Poster {
                let key = format!("{}/{theme}/{width}x{height}", preset.as_str());
                if let Some(bytes) = posters.get(&key) {
                    return Ok(artifact(
                        ArtifactStatus::Rendered,
                        bytes.clone(),
                        Some("takumi"),
                    ));
                }
            }
            let bytes = match preset {
                PackPreset::Favicon => favicon_png(exec.renderer, exec.project, exec.brand, width)?,
                PackPreset::Badge => {
                    let (label, _) = badge_content(planned);
                    let value = resolved_badge_value(exec.project, &label);
                    badge_png(
                        exec.renderer,
                        exec.brand,
                        &label,
                        &value,
                        height / u32::from(planned.scale.unwrap_or(1)),
                        u32::from(planned.scale.unwrap_or(1)),
                    )?
                }
                _ => {
                    let Some(template_id) = effective_template(exec, plan, preset) else {
                        return Ok(skip("preset has no template".to_owned()));
                    };
                    let template = oghi_templates::load(&template_id)?;
                    let format = match planned.format.as_str() {
                        "png" => StaticFormat::Png,
                        "jpg" => StaticFormat::Jpeg,
                        "webp" => StaticFormat::Webp,
                        other => {
                            return Ok(skip(format!("unsupported static format `{other}`")));
                        }
                    };
                    let spec = RenderSpec {
                        template_id,
                        theme: Theme::parse(theme)?,
                        custom_dimensions: Some((width, height)),
                        format: oghi_core::OutputFormat::Static(format),
                        animation: None,
                        ..RenderSpec::default()
                    };
                    let request = crate::RenderRequest {
                        spec: &spec,
                        project: exec.project,
                        brand: exec.brand,
                        prefers_dark: theme == "dark",
                        watermark: false,
                        gif_fps: None,
                    };
                    exec.renderer.render_template(&template, &request)?.bytes
                }
            };
            Ok(artifact(ArtifactStatus::Rendered, bytes, Some("takumi")))
        }
        OutputRole::Vector if preset == PackPreset::Favicon => Ok(artifact(
            ArtifactStatus::Rendered,
            favicon_svg(exec.project, exec.brand)?.into_bytes(),
            Some("oghi"),
        )),
        OutputRole::Vector if preset == PackPreset::Badge => {
            let (label, value) = badge_content(planned);
            Ok(artifact(
                ArtifactStatus::Rendered,
                badge_svg(exec, &label, &value)?.into_bytes(),
                Some("oghi"),
            ))
        }
        OutputRole::Vector => Ok(skip(format!(
            "vector output unplanned for preset `{}`",
            planned.preset.as_str()
        ))),
        OutputRole::IconContainer => {
            // ICO embeds the 16/32/48 PNGs already rendered this run.
            let mut entries = Vec::new();
            for px in [16u32, 32, 48] {
                let name = oghi_core::pack::favicon_file_name(px);
                let path = format!("favicon/{name}");
                if let Some(png) = rendered.get(&path) {
                    entries.push((px, png.clone()));
                }
            }
            if entries.len() < 3 {
                return Ok(skip("favicon PNGs missing before the container".to_owned()));
            }
            Ok(artifact(
                ArtifactStatus::Rendered,
                ico_from_pngs(&entries),
                Some("oghi"),
            ))
        }
        OutputRole::WebManifest => Ok(artifact(
            ArtifactStatus::Rendered,
            webmanifest(exec)?,
            Some("oghi"),
        )),
        OutputRole::Manifest | OutputRole::Snippet => {
            unreachable!("manifest and snippets are built after the plan loop")
        }
    }
}

/// Clone of the rendered request shape for the budget-ladder retry (the
/// original borrows the spec; retries differ only in `gif_fps`).
/// Effective template for a preset (override wins over the plan mapping).
fn effective_template(
    exec: &PackExecution<'_>,
    plan: &PackPlan,
    preset: PackPreset,
) -> Option<String> {
    exec.options
        .template
        .clone()
        .or_else(|| plan.templates.get(preset.as_str()).cloned())
}

/// The template's first declared animation preset (`None` = static-only).
fn template_animation(template: &oghi_templates::Template) -> Option<AnimationPreset> {
    template
        .meta
        .animations
        .first()
        .and_then(|name| AnimationPreset::parse(name).ok())
}

/// Badge identity from the planned path: `badge/version-28@1x.png` →
/// ("version", project version) / ("license", project license).
fn badge_content(planned: &PlannedOutput) -> (String, String) {
    // Values are filled from project data at the call sites that have it;
    // the SVG builder resolves the same way.
    if planned.path.contains("license") {
        ("license".to_owned(), String::new())
    } else {
        ("version".to_owned(), String::new())
    }
}

/// MP4/WebM via the host `ffmpeg` (graceful skip: encoder absent or the
/// conversion fails — the manifest records the reason either way).
///
/// The input is the **APNG master rendition** when available (full frame
/// rate, no palette quantization) with the GIF as the fallback, and the
/// source timeline repeats until the video clears
/// [`crate::VIDEO_MIN_DURATION_MS`] — a 1.2 s entrance ships as a
/// multi-second, multi-frame video, not a 15-frame flicker.
fn execute_video(
    planned: &PlannedOutput,
    plan: &PackPlan,
    rendered: &BTreeMap<String, Vec<u8>>,
    durations: &BTreeMap<String, (u64, u32)>,
    videos_enabled: bool,
) -> PackArtifact {
    let artifact = |status: ArtifactStatus, bytes: Vec<u8>| PackArtifact {
        planned: planned.clone(),
        status,
        bytes,
        encoder: None,
    };
    if !videos_enabled {
        return artifact(
            ArtifactStatus::Skipped("video conversions disabled (--no-videos)".to_owned()),
            Vec::new(),
        );
    }
    let preset = planned.preset;
    let theme = planned.theme.as_str();
    let size = oghi_core::pack::PackSize {
        width: planned.width.unwrap_or_default(),
        height: planned.height.unwrap_or_default(),
        scale: planned.scale.unwrap_or(1),
    };
    let template = plan_template(plan, preset);
    let mut source = None;
    for ext in ["apng", "gif"] {
        let path = rendition_path(preset, template, theme, size, ext);
        if let Some(bytes) = rendered.get(&path) {
            source = Some((ext, path, bytes.clone()));
            break;
        }
    }
    let Some((source_ext, source_path, source_bytes)) = source else {
        return artifact(
            ArtifactStatus::Skipped("animated rendition not available as input".to_owned()),
            Vec::new(),
        );
    };
    let (source_ms, source_fps) = durations.get(&source_path).copied().unwrap_or((0, 0));
    let loops = video_loops(source_ms);
    match convert_video(&source_bytes, planned.format.as_str(), source_ext, loops) {
        Ok(bytes) => {
            let mut converted = artifact(ArtifactStatus::Rendered, bytes);
            converted.encoder = Some("ffmpeg".to_owned());
            // Honest metadata: the delivered timeline is the source
            // timeline repeated `loops` extra times at the source rate.
            if source_ms > 0 {
                converted.planned.animation = Some(oghi_core::pack::PlannedAnimation {
                    fps: source_fps,
                    duration_ms: source_ms * (loops + 1),
                    loops: true,
                });
            }
            converted
        }
        Err(reason) => artifact(ArtifactStatus::Skipped(reason), Vec::new()),
    }
}

/// Runs the ffmpeg conversion for one target format.
///
/// `loops` extra timeline repeats ride in via `-stream_loop` (input
/// option — it must precede `-i`). Zero keeps the plain 1:1 conversion.
///
/// # Errors
/// Returns the skip reason (encoder missing / non-zero exit / no output)
/// — conversion problems never fail the pack.
fn convert_video(
    input_anim: &[u8],
    format: &str,
    source_ext: &str,
    loops: u64,
) -> std::result::Result<Vec<u8>, String> {
    if !ffmpeg_available() {
        return Err("ffmpeg not on PATH (mp4/webm skipped)".to_owned());
    }
    let dir = std::env::temp_dir();
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let input = dir.join(format!("oghi-pack-{stamp}-in.{source_ext}"));
    let output = dir.join(format!("oghi-pack-{stamp}-out.{format}"));
    let cleanup = || {
        let _ = std::fs::remove_file(&input);
        let _ = std::fs::remove_file(&output);
    };
    if let Err(err) = std::fs::write(&input, input_anim) {
        cleanup();
        return Err(format!("temp write: {err}"));
    }

    let input_name = input.to_string_lossy().into_owned();
    let output_name = output.to_string_lossy().into_owned();
    let mut args: Vec<String> = vec!["-y".into()];
    if loops > 0 {
        // Input option: repeat the whole timeline `loops` extra times so
        // short entrance animations deliver as 3 s+ videos (SPEC §11).
        args.push("-stream_loop".into());
        args.push(loops.to_string());
    }
    args.extend([
        "-i".into(),
        input_name,
        // x264 yuv420p needs even dimensions (a 1200×675 banner has an
        // odd height — scale down by the parity pixel, the standard
        // `trunc` filter).
        "-vf".into(),
        "scale=trunc(iw/2)*2:trunc(ih/2)*2".into(),
    ]);
    match format {
        "mp4" => {
            args.extend([
                "-movflags".into(),
                "+faststart".into(),
                "-an".into(),
                "-c:v".into(),
                "libx264".into(),
                "-preset".into(),
                "veryfast".into(),
                "-threads".into(),
                "2".into(),
                "-pix_fmt".into(),
                "yuv420p".into(),
                "-crf".into(),
                "24".into(),
            ]);
        }
        "webm" => {
            args.extend([
                "-an".into(),
                "-c:v".into(),
                "libvpx-vp9".into(),
                "-b:v".into(),
                "0".into(),
                "-crf".into(),
                "34".into(),
                // Banner-sized content does not need the default exhaustive
                // VP9 search: `good` deadline at cpu-used 4 runs the
                // 90-frame loops an order of magnitude faster on small CI
                // boxes at visually identical quality for flat UI art.
                "-deadline".into(),
                "good".into(),
                "-cpu-used".into(),
                "4".into(),
                "-row-mt".into(),
                "1".into(),
                "-threads".into(),
                "4".into(),
            ]);
        }
        other => {
            cleanup();
            return Err(format!("unsupported video format `{other}`"));
        }
    }
    args.push(output_name);
    // Memory-bounded encodes (the pack may run on small CI boxes):
    // x264 `veryfast` + 2 threads and VP9 with row-mt keep 1200×675
    // conversions well inside ~200 MB.
    let status = std::process::Command::new("ffmpeg")
        .args(&args)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    let result = match status {
        Ok(status) if status.success() => {
            std::fs::read(&output).map_err(|err| format!("video read: {err}"))
        }
        Ok(status) => Err(format!("ffmpeg exited with {status}")),
        Err(err) => Err(format!("ffmpeg spawn: {err}")),
    };
    cleanup();
    result
}

/// Probes the host for a working `ffmpeg` (one `-version` call).
fn ffmpeg_available() -> bool {
    std::process::Command::new("ffmpeg")
        .arg("-version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

// ───────────────────────────── brand marks ─────────────────────────────

/// The uppercase initial a brand mark renders (deterministic fallback).
fn initial(project: &ProjectData) -> String {
    match project.name.chars().next() {
        Some(first) => first.to_uppercase().to_string(),
        None => "o".to_owned(),
    }
}

/// Accent identity for brand marks (palette preset + explicit colors).
fn identity_for(brand: &BrandKit) -> oghi_core::Result<oghi_templates::palette::Identity> {
    oghi_templates::palette::resolve_identity(
        brand.palette.as_deref(),
        brand.primary.as_deref(),
        brand.accent.as_deref(),
        "light",
    )
}

/// Renders one favicon PNG: the accent tile + project initial, drawn by
/// the same engine (all bundled faces available). The f64→u32 casts are
/// bounded by construction (sizes 16..=512, fractions from rounding).
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn favicon_png(
    renderer: &Renderer,
    project: &ProjectData,
    brand: &BrandKit,
    size: u32,
) -> Result<Vec<u8>> {
    let identity = identity_for(brand)?;
    let tile = (f64::from(size) * 0.86).round() as u32;
    let radius = (f64::from(tile) * 0.24).round() as u32;
    let letter = initial(project);
    let html = format!(
        r#"<div style="width: 100%; height: 100%; display: flex; align-items: center; justify-content: center; background-color: #ffffff;">
  <div style="width: {tile}px; height: {tile}px; border-radius: {radius}px; background: linear-gradient(135deg, {accent}, {accent2}); display: flex; align-items: center; justify-content: center;">
    <div style="color: {ink}; font-family: Geist; font-size: {fs}px; font-weight: 700; letter-spacing: -0.02em;">{letter}</div>
  </div>
</div>"#,
        tile = tile,
        radius = radius,
        accent = identity.accent,
        accent2 = identity.accent2,
        ink = identity.on_accent,
        fs = (f64::from(tile) * 0.5).round(),
        letter = html_escape(&letter),
    );
    render_inline_html(renderer, &html, (size, size), StaticFormat::Png)
}

/// Hand-built favicon SVG: the same tile as the PNG, lossless at any size.
fn favicon_svg(project: &ProjectData, brand: &BrandKit) -> Result<String> {
    let identity = identity_for(brand)?;
    let letter = initial(project);
    Ok(format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" role="img" aria-label="{label} logo">
  <defs>
    <linearGradient id="g" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0" stop-color="{accent}"/>
      <stop offset="1" stop-color="{accent2}"/>
    </linearGradient>
  </defs>
  <rect width="100" height="100" rx="24" fill="url(#g)"/>
  <text x="50" y="50" dy="0.36em" text-anchor="middle" font-family="Geist, Verdana, sans-serif" font-size="52" font-weight="700" fill="{ink}">{letter}</text>
</svg>"#,
        label = html_escape(&project.name),
        accent = identity.accent,
        accent2 = identity.accent2,
        ink = identity.on_accent,
        letter = html_escape(&letter),
    ))
}

/// Renders one badge PNG at `{scale}x` (`base_height` = logical 20/28/32).
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn badge_png(
    renderer: &Renderer,
    brand: &BrandKit,
    label: &str,
    value: &str,
    base_height: u32,
    scale: u32,
) -> Result<Vec<u8>> {
    let identity = identity_for(brand)?;
    let height = base_height * scale;
    // Integer metrics at BASE scale, multiplied by `scale` afterwards —
    // the @2x export stays exactly 2× the @1x geometry.
    let fs_base = (f64::from(base_height) * 0.55).round() as u32;
    let pad_base = (f64::from(base_height) * 0.30).round() as u32;
    let label_w_base =
        (text_width(label, f64::from(fs_base)) + 2.0 * f64::from(pad_base)).round() as u32;
    let value_w_base =
        (text_width(value, f64::from(fs_base)) + 2.0 * f64::from(pad_base)).round() as u32;
    let total = (label_w_base + value_w_base) * scale;
    let fs = scale * fs_base;
    let lfw = label_w_base * scale;
    let html = format!(
        r#"<div style="width: 100%; height: 100%; display: flex; background-color: rgba(0,0,0,0);">
  <div style="width: {lfw}px; height: {height}px; display: flex; align-items: center; justify-content: center; background-color: #2a3040; border-radius: {r}px 0 0 {r}px;">
    <div style="color: #ffffff; font-family: Geist; font-size: {fs}px; font-weight: 600; letter-spacing: 0.08em;">{label}</div>
  </div>
  <div style="width: {vw}px; height: {height}px; display: flex; align-items: center; justify-content: center; background-color: {accent}; border-radius: 0 {r}px {r}px 0;">
    <div style="color: {ink}; font-family: Geist; font-size: {fs}px; font-weight: 700;">{value}</div>
  </div>
</div>"#,
        height = height,
        fs = fs,
        lfw = lfw,
        vw = value_w_base * scale,
        r = (f64::from(height) * 0.15).round(),
        accent = identity.accent,
        ink = identity.on_accent,
        label = html_escape(label),
        value = html_escape(value),
    );
    render_inline_html(renderer, &html, (total, height), StaticFormat::Png)
}

/// Hand-built shields-style badge SVG (self-contained, no remote font,
/// deterministic widths from the shared estimator). The f64→u32 casts are
/// bounded by construction (heights 20..=32, positive metrics).
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn badge_svg(exec: &PackExecution<'_>, label: &str, value: &str) -> Result<String> {
    let identity = identity_for(exec.brand)?;
    let value = if value.is_empty() {
        resolved_badge_value(exec.project, label)
    } else {
        value.to_owned()
    };
    let height = badge_logical_height(label);
    let fs = (f64::from(height) * 0.55).round();
    let pad = (f64::from(height) * 0.30).round();
    let label_w = (text_width(label, fs) + 2.0 * pad).round();
    let value_w = (text_width(&value, fs) + 2.0 * pad).round();
    let total = label_w + value_w;
    let half = f64::from(height) / 2.0;
    let baseline = half + fs * 0.36;
    Ok(format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{total}" height="{height}" role="img" aria-label="{label}: {value}">
  <defs>
    <linearGradient id="s" x2="0" y2="100%">
      <stop offset="0" stop-color="#bbb" stop-opacity=".1"/>
      <stop offset="1" stop-opacity=".1"/>
    </linearGradient>
    <clipPath id="r">
      <rect width="{total}" height="{height}" rx="{r}" fill="#fff"/>
    </clipPath>
  </defs>
  <g clip-path="url(#r)">
    <rect width="{total}" height="{height}" fill="#2a3040"/>
    <rect x="{lw}" width="{vw}" height="{height}" fill="{accent}"/>
    <rect width="{total}" height="{height}" fill="url(#s)"/>
  </g>
  <g fill="#ffffff" text-anchor="middle" font-family="Verdana, Geneva, 'DejaVu Sans', sans-serif" font-size="{fs}" text-rendering="geometricPrecision">
    <text x="{lx}" y="{baseline}" fill="#ffffff" transform="translate(0 0)">{label}</text>
    <text x="{vx}" y="{baseline}" fill="{ink}">{value}</text>
  </g>
</svg>"##,
        total = total,
        height = height,
        r = (f64::from(height) * 0.15).round(),
        lw = label_w.round(),
        vw = value_w.round(),
        lx = (label_w / 2.0).round(),
        vx = (label_w + value_w / 2.0).round(),
        baseline = baseline.round(),
        fs = fs.round(),
        accent = identity.accent,
        ink = identity.on_accent,
        label = html_escape(label),
        value = html_escape(&value),
    ))
}

/// Logical badge height from the planned path (`badge/version-28@1x` → 28).
fn badge_logical_height(path_or_label: &str) -> u32 {
    for token in path_or_label.split(['-', '@', '.']) {
        if let Ok(height) = token.parse::<u32>() {
            if (10..=64).contains(&height) {
                return height;
            }
        }
    }
    28
}

/// Badge value from project data (`version` → project.version, `license`
/// → first license token). Missing data degrades to `oss`.
fn resolved_badge_value(project: &ProjectData, label: &str) -> String {
    match label {
        "license" => project
            .license
            .as_deref()
            .and_then(|license| license.split(" OR ").next())
            .unwrap_or("oss")
            .trim()
            .to_owned(),
        _ => project
            .version
            .as_deref()
            .map_or_else(|| "oss".to_owned(), |v| format!("v{v}")),
    }
}

/// Approximate text width for badge layout — deterministic per string,
/// tuned to the Geist/Verdana latin ranges the badges render.
fn text_width(text: &str, font_px: f64) -> f64 {
    let em = font_px;
    text.chars()
        .map(|c| {
            let factor: f64 = match c {
                'i' | 'l' | 'j' | 't' | 'f' | 'r' | '.' | ',' | ':' | ';' | '\'' | '!' | '|' => {
                    0.30
                }
                'm' | 'w' | 'M' | 'W' | '@' => 0.90,
                ' ' | '-' | '(' | ')' | '[' | ']' => 0.34,
                c if c.is_ascii_uppercase() => 0.68,
                c if c.is_ascii_digit() => 0.60,
                _ => 0.56,
            };
            factor * em
        })
        .sum()
}

/// Minimal XML escaping for badge/favicon text interpolation.
fn html_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Renders inline pack HTML (favicon/badge marks) through the engine.
fn render_inline_html(
    renderer: &Renderer,
    html: &str,
    dimensions: (u32, u32),
    format: StaticFormat,
) -> Result<Vec<u8>> {
    let template = oghi_templates::Template {
        id: "pack-brand-mark".to_owned(),
        meta: oghi_templates::TemplateMeta {
            name: "Pack brand mark".to_owned(),
            description: "inline pack asset".to_owned(),
            animations: Vec::new(),
            presets: Vec::new(),
            fonts: Vec::new(),
        },
        html: html.to_owned(),
        source_dir: None,
    };
    // Brand-neutral request: the inline HTML carries every value already.
    let empty_brand = BrandKit::default();
    let project = ProjectData::new("oghi");
    let spec = RenderSpec {
        custom_dimensions: Some(dimensions),
        format: oghi_core::OutputFormat::Static(format),
        ..RenderSpec::default()
    };
    // render_template builds the template context; the inline HTML ignores
    // it — the spec carries only geometry + encoding.
    let request = crate::RenderRequest {
        spec: &spec,
        project: &project,
        brand: &empty_brand,
        prefers_dark: false,
        watermark: false,
        gif_fps: None,
    };
    renderer
        .render_template(&template, &request)
        .map(|out| out.bytes)
}

// ───────────────────────────── containers ─────────────────────────────

/// Builds a multi-size ICO container from rendered PNGs (PNG-in-ICO is
/// the standard Vista+ compression; sizes ≤ 256 encode as `%256`).
fn ico_from_pngs(entries: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let count = entries.len();
    let mut out = Vec::new();
    // ICONDIR: reserved, type=1 (icon), count.
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(
        &u16::try_from(count)
            .expect("preset count < 65536")
            .to_le_bytes(),
    );

    let header_len = 6 + 16 * count;
    let mut offset = header_len;
    for (px, png) in entries {
        let side = u8::try_from(*px).unwrap_or(0);
        let side = if *px == 256 { 0 } else { side };
        out.push(side); // width
        out.push(side); // height
        out.push(0); // palette
        out.push(0); // reserved
        out.extend_from_slice(&1u16.to_le_bytes()); // planes
        out.extend_from_slice(&32u16.to_le_bytes()); // bit depth
        out.extend_from_slice(
            &u32::try_from(png.len())
                .expect("png far below u32")
                .to_le_bytes(),
        );
        out.extend_from_slice(
            &u32::try_from(offset)
                .expect("ico far below u32")
                .to_le_bytes(),
        );
        offset += png.len();
    }
    for (_, png) in entries {
        out.extend_from_slice(png);
    }
    out
}

/// `site.webmanifest` for the favicon set (PWA manifest standard).
fn webmanifest(exec: &PackExecution<'_>) -> Result<Vec<u8>> {
    let identity = identity_for(exec.brand)?;
    let icons = [
        (192, "android-chrome-192x192.png"),
        (512, "android-chrome-512x512.png"),
    ]
    .into_iter()
    .map(|(px, file)| {
        json!({
            "src": file,
            "sizes": format!("{px}x{px}"),
            "type": "image/png",
            "purpose": "any",
        })
    })
    .collect::<Vec<_>>();
    let body = json!({
        "name": exec.project.name,
        "short_name": exec.project.name,
        "icons": icons,
        "theme_color": identity.accent,
        "background_color": identity.accent,
        "display": "standalone",
    });
    let mut bytes = serde_json::to_vec_pretty(&body).expect("webmanifest serializes");
    bytes.push(b'\n');
    Ok(bytes)
}

// ───────────────────────────── manifest + snippets ─────────────────────

/// Hosted URL for a planned path (base URL or pack-relative).
fn output_url(options: &PackOptions, path: &str) -> String {
    match &options.base_url {
        Some(base) => format!("{}/{}", base.trim_end_matches('/'), path),
        None => path.to_owned(),
    }
}

/// Assembles `manifest.json` from the executed artifacts.
fn build_manifest(plan: &PackPlan, options: &PackOptions, artifacts: &[PackArtifact]) -> Vec<u8> {
    let outputs = artifacts
        .iter()
        .filter(|artifact| {
            !matches!(
                artifact.planned.role,
                OutputRole::Manifest | OutputRole::Snippet
            )
        })
        .map(|artifact| {
            let planned = &artifact.planned;
            let bytes = artifact.rendered_bytes().map_or(0, <[u8]>::len);
            let mut entry = json!({
                "preset": planned.preset.as_str(),
                "role": planned.role.as_str(),
                "format": planned.format,
                "theme": planned.theme,
                "width": planned.width,
                "height": planned.height,
                "scale": planned.scale,
                "path": planned.path,
                "url": output_url(options, &planned.path),
                "content_type": planned.content_type,
                "bytes": bytes,
                "budget_bytes": planned.budget_bytes,
                "within_budget": within_budget(bytes, planned.budget_bytes),
                "status": match artifact.status {
                    ArtifactStatus::Rendered => "rendered",
                    ArtifactStatus::Skipped(_) => "skipped",
                },
            });
            if let Some(reason) = match &artifact.status {
                ArtifactStatus::Rendered => None,
                ArtifactStatus::Skipped(reason) => Some(reason.as_str()),
            } {
                entry["skip_reason"] = json!(reason);
            }
            if let Some(encoder) = &artifact.encoder {
                entry["encoder"] = json!(encoder);
            }
            if let Some(animation) = &planned.animation {
                entry["animation"] = json!({
                    "fps": animation.fps,
                    "duration_ms": animation.duration_ms,
                    "loop": animation.loops,
                });
            }
            entry
        })
        .collect::<Vec<_>>();

    let mut root = json!({
        "manifest_version": plan.manifest_version,
        "source": plan.source,
        "project": plan.project,
        "templates": plan.templates,
        "themes": plan.themes,
        "outputs": outputs,
    });
    if let Some(stamp) = &options.generated_at {
        root["generated_at"] = json!(stamp);
    }
    let mut bytes = serde_json::to_vec_pretty(&root).expect("manifest serializes");
    bytes.push(b'\n');
    bytes
}

/// Generates the embed snippets (readme.md / og.html / picture.html /
/// video.html) from the rendered pack. One block per snippet format —
/// the length is the four documents it writes.
#[allow(clippy::too_many_lines)]
fn build_snippets(
    plan: &PackPlan,
    options: &PackOptions,
    artifacts: &[PackArtifact],
) -> Vec<PackArtifact> {
    use std::fmt::Write as _;
    let snippet_artifact = |format: &str, path: &str, body: String| PackArtifact {
        planned: PlannedOutput {
            preset: PackPreset::Og,
            role: OutputRole::Snippet,
            format: format.to_owned(),
            theme: String::new(),
            width: None,
            height: None,
            scale: None,
            path: path.to_owned(),
            content_type: content_type_of(format).to_owned(),
            budget_bytes: 0,
            animation: None,
        },
        status: ArtifactStatus::Rendered,
        bytes: body.into_bytes(),
        encoder: Some("oghi".to_owned()),
    };
    let _ = plan;

    let find = |preset: PackPreset, theme: &str, format: &str, width: u32| {
        artifacts
            .iter()
            .find(|artifact| {
                artifact.planned.preset == preset
                    && artifact.planned.theme == theme
                    && artifact.planned.format == format
                    && artifact.planned.width == Some(width)
                    && artifact.status == ArtifactStatus::Rendered
            })
            .map(|artifact| output_url(options, &artifact.planned.path))
    };

    let mut snippets = Vec::new();

    // 1. README banner (light/dark with GitHub mode fragments) + badges.
    if let (Some(light), Some(dark)) = (
        find(PackPreset::Readme, "light", "png", 1280),
        find(PackPreset::Readme, "dark", "png", 1280),
    ) {
        let project_name = &plan.project;
        let mut md = String::new();
        let _ = write!(
            md,
            "# {project_name} asset pack\n\n\
             ## README banner\n\n\
             ![{project_name} banner light]({light}#gh-light-mode-only)\n\
             ![{project_name} banner dark]({dark}#gh-dark-mode-only)\n"
        );
        if let (Some(gif_light), Some(gif_dark)) = (
            find(PackPreset::ReadmeAnimated, "light", "gif", 1280),
            find(PackPreset::ReadmeAnimated, "dark", "gif", 1280),
        ) {
            let _ = write!(
                md,
                "\nAnimated variant (GIF is the maximum-compatibility format):\n\n\
                 ![{project_name} animated banner light]({gif_light}#gh-light-mode-only)\n\
                 ![{project_name} animated banner dark]({gif_dark}#gh-dark-mode-only)\n"
            );
        }
        if artifacts
            .iter()
            .any(|artifact| artifact.planned.preset == PackPreset::Badge)
        {
            md.push_str("\n## Badges\n\n");
            for badge in ["version", "license"] {
                let path = format!("badge/{badge}.svg");
                let url = output_url(options, &path);
                let _ = write!(md, "![{badge}]({url}) ");
            }
            md.push('\n');
        }
        snippets.push(snippet_artifact("md", "embed/readme.md", md));
    }

    // 2. Open Graph meta tags (PNG first per the crawler policy).
    if let Some(og) = find(PackPreset::Og, "dark", "png", 1200) {
        let og_light = find(PackPreset::Og, "light", "png", 1200);
        let project_name = &plan.project;
        let html = format!(
            "<!-- Open Graph / Twitter card (primary: PNG, static only) -->\n\
             <meta property=\"og:image\" content=\"{og}\" />\n\
             <meta property=\"og:image:width\" content=\"1200\" />\n\
             <meta property=\"og:image:height\" content=\"630\" />\n\
             <meta property=\"og:image:alt\" content=\"{project_name}\" />\n\
             <meta name=\"twitter:card\" content=\"summary_large_image\" />\n{}",
            og_light.map_or_else(String::new, |light| {
                format!("<!-- light variant: {light} -->\n")
            })
        );
        snippets.push(snippet_artifact("html", "embed/og.html", html));
    }

    // 3. Docs `<picture>` (prefers-color-scheme, retina @2x banner).
    if let (Some(light2x), Some(dark2x)) = (
        find(PackPreset::Readme, "light", "png", 2560),
        find(PackPreset::Readme, "dark", "png", 2560),
    ) {
        let project_name = &plan.project;
        let html = format!(
            "<picture>\n  \
             <source media=\"(prefers-color-scheme: dark)\" srcset=\"{dark2x}\" />\n  \
             <img src=\"{light2x}\" width=\"1280\" height=\"400\" alt=\"{project_name} banner\" loading=\"lazy\" />\n\
             </picture>\n"
        );
        snippets.push(snippet_artifact("html", "embed/picture.html", html));
    }

    // 4. Docs `<video>` (only when an MP4 actually rendered).
    let mp4 = artifacts
        .iter()
        .find(|artifact| {
            artifact.planned.preset == PackPreset::ReadmeAnimated
                && artifact.planned.format == "mp4"
                && artifact.status == ArtifactStatus::Rendered
        })
        .map(|artifact| output_url(options, &artifact.planned.path));
    if let Some(mp4) = mp4 {
        let poster = find(PackPreset::ReadmeAnimated, "dark", "png", 1280).unwrap_or_default();
        let webm = artifacts
            .iter()
            .find(|artifact| {
                artifact.planned.preset == PackPreset::ReadmeAnimated
                    && artifact.planned.format == "webm"
                    && artifact.status == ArtifactStatus::Rendered
            })
            .map(|artifact| output_url(options, &artifact.planned.path));
        let webm_source = webm.map_or_else(String::new, |webm| {
            format!("  <source src=\"{webm}\" type=\"video/webm\" />\n")
        });
        let html = format!(
            "<video autoplay loop muted playsinline poster=\"{poster}\">\n\
             {webm_source}  <source src=\"{mp4}\" type=\"video/mp4\" />\n\
             </video>\n"
        );
        snippets.push(snippet_artifact("html", "embed/video.html", html));
    }

    snippets
}

/// `content_type` alias so snippet artifacts can resolve before the core
/// helper import above (keeps one source of truth).
#[allow(non_snake_case)]
fn content_type_of(format: &str) -> &'static str {
    oghi_core::pack::content_type(format)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fonts;
    use oghi_core::pack::{PackPreset, PackSize, rendition_path};

    fn test_renderer() -> Renderer {
        let mut renderer = Renderer::new();
        fonts::register_all(&mut renderer);
        renderer
    }

    fn exec(presets: &[PackPreset]) -> PackExecution<'static> {
        // Leak the shared fixture once — pack tests read-only.
        let project: &'static ProjectData =
            Box::leak(Box::new(oghi_templates::fixtures::sample_project()));
        let options = PackOptions {
            presets: presets.to_vec(),
            themes: vec!["dark".to_owned(), "light".to_owned()],
            ..PackOptions::default()
        };
        PackExecution {
            renderer: Box::leak(Box::new(test_renderer())),
            project,
            brand: Box::leak(Box::new(BrandKit::default())),
            source: "gh/elcoosp/oghi".to_owned(),
            options,
        }
    }

    /// TDD: the OG preset renders 12 renditions (2 sizes × 3 formats × 2
    /// themes), all within the 300 KB budget at the golden-tested sizes.
    #[test]
    fn og_preset_renders_full_matrix() {
        let exec = exec(&[PackPreset::Og]);
        let result = build_pack(&exec).expect("pack renders");
        let og: Vec<_> = result
            .artifacts
            .iter()
            .filter(|artifact| {
                artifact.planned.preset == PackPreset::Og
                    && !matches!(
                        artifact.planned.role,
                        OutputRole::Manifest | OutputRole::Snippet
                    )
            })
            .collect();
        assert_eq!(og.len(), 12, "2 sizes × 3 formats × 2 themes");
        for artifact in &og {
            assert!(
                matches!(artifact.status, ArtifactStatus::Rendered),
                "{}: {:?}",
                artifact.planned.path,
                artifact.status
            );
            let bytes = artifact.rendered_bytes().unwrap();
            assert!(!bytes.is_empty(), "{} empty", artifact.planned.path);
            assert!(
                within_budget(bytes.len(), artifact.planned.budget_bytes),
                "{} exceeds budget: {} > {}",
                artifact.planned.path,
                bytes.len(),
                artifact.planned.budget_bytes
            );
        }
        // PNG magic on the canonical format.
        let png = og
            .iter()
            .find(|artifact| artifact.planned.format == "png")
            .unwrap();
        assert_eq!(
            &png.rendered_bytes().unwrap()[..4],
            &[0x89, b'P', b'N', b'G']
        );
        // JPEG magic (SOI + APP0 marker).
        let jpg = og
            .iter()
            .find(|artifact| artifact.planned.format == "jpg")
            .unwrap();
        assert_eq!(&jpg.rendered_bytes().unwrap()[..2], &[0xFF, 0xD8]);
    }

    /// TDD: the README banner preset renders static PNG/WebP at both
    /// scales with the documented naming.
    #[test]
    fn readme_preset_naming_and_bytes() {
        let exec = exec(&[PackPreset::Readme]);
        let result = build_pack(&exec).expect("pack renders");
        let paths: Vec<String> = result
            .artifacts
            .iter()
            .map(|artifact| artifact.planned.path.clone())
            .collect();
        assert!(paths.contains(&rendition_path(
            PackPreset::Readme,
            "repo-classic",
            "dark",
            PackSize {
                width: 2560,
                height: 800,
                scale: 2
            },
            "png"
        )));
        assert!(paths.contains(&"readme/light/repo-classic-light-1280x400@1x.webp".to_owned()));
    }

    /// TDD: the animated README preset renders GIF + APNG with posters
    /// and honestly records the ffmpeg video steps.
    #[test]
    fn readme_animated_renders_gif_apng_poster() {
        let exec = exec(&[PackPreset::ReadmeAnimated]);
        let result = build_pack(&exec).expect("pack renders");
        let by_format = |format: &str, theme: &str| {
            result
                .artifacts
                .iter()
                .find(|artifact| {
                    artifact.planned.format == format
                        && artifact.planned.theme == theme
                        && artifact.planned.role == OutputRole::Animated
                })
                .expect("animated rendition planned")
        };
        for theme in ["dark", "light"] {
            let gif = by_format("gif", theme);
            assert!(
                matches!(gif.status, ArtifactStatus::Rendered),
                "gif/{theme}: {:?}",
                gif.status
            );
            assert_eq!(&gif.rendered_bytes().unwrap()[..3], b"GIF");
            let apng = by_format("apng", theme);
            assert!(matches!(apng.status, ArtifactStatus::Rendered));
            // Poster PNG rendered beside the animation.
            let poster = result
                .artifacts
                .iter()
                .find(|artifact| {
                    artifact.planned.role == OutputRole::Poster && artifact.planned.theme == theme
                })
                .expect("poster planned");
            assert!(matches!(poster.status, ArtifactStatus::Rendered));
            assert_eq!(
                &poster.rendered_bytes().unwrap()[..4],
                &[0x89, b'P', b'N', b'G']
            );
            // Video steps either rendered (ffmpeg present) or skipped with
            // a reason — never silently missing.
            let mp4 = by_format("mp4", theme);
            match &mp4.status {
                ArtifactStatus::Rendered => {
                    assert_eq!(mp4.encoder.as_deref(), Some("ffmpeg"));
                    // Videos repeat the source timeline to the 3 s floor —
                    // the manifest records the delivered duration honestly.
                    let animation = mp4.planned.animation.as_ref().expect("video metadata");
                    assert!(
                        animation.duration_ms >= crate::VIDEO_MIN_DURATION_MS,
                        "mp4 duration {} below the 3 s floor",
                        animation.duration_ms
                    );
                    assert!(animation.fps >= 12, "video fps {} too low", animation.fps);
                }
                ArtifactStatus::Skipped(reason) => {
                    assert!(!reason.is_empty(), "skip reason recorded");
                }
            }
        }
    }

    /// TDD (unit): the timeline-repeat ladder for video conversions —
    /// sources at/over the 3 s floor repeat zero times, short sources
    /// repeat just enough, everything is capped.
    #[test]
    fn video_loops_reach_the_duration_floor() {
        assert_eq!(crate::video_loops(0), 0, "unknown duration → 1:1");
        assert_eq!(crate::video_loops(3_000), 0, "exactly at the floor");
        assert_eq!(crate::video_loops(6_000), 0, "ambient loop already long");
        assert_eq!(crate::video_loops(1_500), 1, "2 × 1.5 s = 3 s");
        assert_eq!(crate::video_loops(1_300), 2, "3 × 1.3 s = 3.9 s");
        assert_eq!(crate::video_loops(1_200), 2, "3 × 1.2 s = 3.6 s");
        assert_eq!(crate::video_loops(2_100), 1, "2 × 2.1 s = 4.2 s");
        assert_eq!(
            crate::video_loops(300),
            crate::VIDEO_MAX_LOOPS,
            "pathological source hits the cap"
        );
    }

    /// TDD: the favicon set renders every PNG + SVG + ICO + webmanifest;
    /// the ICO is a valid multi-size container embedding the PNGs.
    #[test]
    fn favicon_set_renders_with_ico_container() {
        let exec = exec(&[PackPreset::Favicon]);
        let result = build_pack(&exec).expect("pack renders");
        let rendered: Vec<&PackArtifact> = result
            .artifacts
            .iter()
            .filter(|artifact| {
                matches!(artifact.status, ArtifactStatus::Rendered)
                    && artifact.planned.preset == PackPreset::Favicon
            })
            .collect();
        // 6 PNGs + SVG + ICO + webmanifest = 9 rendered artifacts.
        assert_eq!(rendered.len(), 9);
        for artifact in &rendered {
            assert!(
                within_budget(
                    artifact.rendered_bytes().unwrap().len(),
                    artifact.planned.budget_bytes
                ),
                "{} blows the favicon budget",
                artifact.planned.path
            );
        }
        let ico = rendered
            .iter()
            .find(|artifact| artifact.planned.format == "ico")
            .unwrap();
        let bytes = ico.rendered_bytes().unwrap();
        // ICONDIR: reserved=0, type=1, count=3.
        assert_eq!(&bytes[0..2], &[0, 0]);
        assert_eq!(&bytes[2..4], &[1, 0]);
        assert_eq!(&bytes[4..6], &[3, 0], "16+32+48 embedded");
        // PNG blobs start at 6 + 16*3 = 54.
        assert_eq!(&bytes[54..58], &[0x89, b'P', b'N', b'G']);
        // SVG is a real vector document with the gradient defs.
        let svg = rendered
            .iter()
            .find(|artifact| artifact.planned.format == "svg")
            .unwrap();
        let svg_text = String::from_utf8(svg.rendered_bytes().unwrap().to_vec()).unwrap();
        assert!(svg_text.starts_with("<svg"));
        assert!(svg_text.contains("linearGradient"));
        // Webmanifest carries the PWA icon entries.
        let manifest = rendered
            .iter()
            .find(|artifact| artifact.planned.format == "webmanifest")
            .unwrap();
        let text = String::from_utf8(manifest.rendered_bytes().unwrap().to_vec()).unwrap();
        assert!(text.contains("android-chrome-512x512.png"));
        assert!(text.contains("theme_color"));
    }

    /// TDD: badges render SVG + PNG at 1x/2x with version/license values
    /// resolved from project data.
    #[test]
    fn badges_render_svg_and_scaled_pngs() {
        let exec = exec(&[PackPreset::Badge]);
        let result = build_pack(&exec).expect("pack renders");
        let rendered: Vec<&PackArtifact> = result
            .artifacts
            .iter()
            .filter(|artifact| {
                matches!(artifact.status, ArtifactStatus::Rendered)
                    && artifact.planned.preset == PackPreset::Badge
            })
            .collect();
        // 2 badges × (1 SVG + 6 PNGs) = 14 rendered.
        assert_eq!(rendered.len(), 14);
        let svg = rendered
            .iter()
            .find(|artifact| artifact.planned.path == "badge/version.svg")
            .expect("version svg");
        let svg_text = String::from_utf8(svg.rendered_bytes().unwrap().to_vec()).unwrap();
        assert!(svg_text.contains("v0.9.0"), "{svg_text:.120}");
        assert!(svg_text.contains("aria-label=\"version: v0.9.0\""));
        // @2x PNGs are physically taller than @1x.
        let png1 = rendered
            .iter()
            .find(|artifact| artifact.planned.path == "badge/version-28@1x.png")
            .unwrap();
        let png2 = rendered
            .iter()
            .find(|artifact| artifact.planned.path == "badge/version-28@2x.png")
            .unwrap();
        // PNG IHDR: width/height BE u32 at offset 16/20.
        let ihdr = |bytes: &[u8]| {
            let be = |slice: &[u8]| {
                u32::from(slice[0]) << 24
                    | u32::from(slice[1]) << 16
                    | u32::from(slice[2]) << 8
                    | u32::from(slice[3])
            };
            (be(&bytes[16..20]), be(&bytes[20..24]))
        };
        let (w1, h1) = ihdr(png1.rendered_bytes().unwrap());
        let (w2, h2) = ihdr(png2.rendered_bytes().unwrap());
        assert_eq!(h1, 28);
        assert_eq!(h2, 56);
        assert_eq!(w2, w1 * 2);
    }

    /// TDD: the pack manifest is valid JSON listing every rendition with
    /// honest statuses, budgets and (when configured) hosted URLs.
    #[test]
    fn manifest_lists_outputs_with_status_and_urls() {
        let mut options = PackOptions {
            presets: vec![PackPreset::Og, PackPreset::Badge],
            base_url: Some("https://cdn.example.com/acme/".to_owned()),
            ..PackOptions::default()
        };
        options.generated_at = Some("2026-10-25T00:00:00Z".to_owned());
        let project: &'static ProjectData =
            Box::leak(Box::new(oghi_templates::fixtures::sample_project()));
        let renderer = Box::leak(Box::new(test_renderer()));
        let exec = PackExecution {
            renderer,
            project,
            brand: Box::leak(Box::new(BrandKit::default())),
            source: "gh/elcoosp/oghi".to_owned(),
            options,
        };
        let result = build_pack(&exec).expect("pack renders");
        let manifest: serde_json::Value =
            serde_json::from_slice(&result.manifest).expect("valid JSON");
        assert_eq!(manifest["manifest_version"], 1);
        assert_eq!(manifest["source"], "gh/elcoosp/oghi");
        assert_eq!(manifest["generated_at"], "2026-10-25T00:00:00Z");
        let outputs = manifest["outputs"].as_array().expect("outputs array");
        assert_eq!(outputs.len(), 12 + 14);
        let first = &outputs[0];
        assert_eq!(first["path"], "og/dark/repo-classic-dark-1200x630@1x.png");
        assert_eq!(
            first["url"], "https://cdn.example.com/acme/og/dark/repo-classic-dark-1200x630@1x.png",
            "trailing slash normalized"
        );
        assert_eq!(first["status"], "rendered");
        assert_eq!(first["within_budget"], true);
        // Badge entries carry the vector role.
        let badge = outputs
            .iter()
            .find(|entry| entry["path"] == "badge/license.svg")
            .expect("license badge");
        assert_eq!(badge["role"], "vector");
        assert_eq!(badge["content_type"], "image/svg+xml");
    }

    /// TDD: `write_pack` materializes the exact rendered tree (skips are
    /// not written) — and a second run is byte-identical.
    #[test]
    fn write_pack_is_deterministic() {
        let exec = exec(&[PackPreset::Favicon]);
        let dir1 = std::env::temp_dir().join(format!("oghi-pack-1-{}", std::process::id()));
        let dir2 = std::env::temp_dir().join(format!("oghi-pack-2-{}", std::process::id()));
        let result1 = build_pack(&exec).expect("first run");
        write_pack(&result1, &dir1).expect("write");
        let result2 = build_pack(&exec).expect("second run");
        write_pack(&result2, &dir2).expect("write");
        for path in [
            "favicon/favicon-32x32.png",
            "favicon/favicon.svg",
            "favicon/favicon.ico",
            "favicon/site.webmanifest",
            "manifest.json",
        ] {
            let a = std::fs::read(dir1.join(path)).expect(path);
            let b = std::fs::read(dir2.join(path)).expect(path);
            assert_eq!(a, b, "{path} byte-identical across runs");
        }
        let _ = std::fs::remove_dir_all(&dir1);
        let _ = std::fs::remove_dir_all(&dir2);
    }

    /// TDD: an animated preset over a static-only template records an
    /// honest skip instead of failing the pack.
    #[test]
    fn animated_over_static_template_skips_honestly() {
        let mut options = PackOptions {
            presets: vec![PackPreset::ReadmeAnimated],
            ..PackOptions::default()
        };
        options.template = Some("repo-classic".to_owned());
        let project: &'static ProjectData =
            Box::leak(Box::new(oghi_templates::fixtures::sample_project()));
        let exec = PackExecution {
            renderer: Box::leak(Box::new(test_renderer())),
            project,
            brand: Box::leak(Box::new(BrandKit::default())),
            source: "gh/elcoosp/oghi".to_owned(),
            options,
        };
        let result = build_pack(&exec).expect("pack still renders");
        // The CONTRACT: gif outputs never vanish silently — each is either
        // rendered or skipped with a recorded reason.
        let gifs: Vec<&PackArtifact> = result
            .artifacts
            .iter()
            .filter(|artifact| {
                artifact.planned.format == "gif" && artifact.planned.role == OutputRole::Animated
            })
            .collect();
        assert_eq!(gifs.len(), 2, "one per theme");
        for artifact in gifs {
            match &artifact.status {
                ArtifactStatus::Rendered => {}
                ArtifactStatus::Skipped(reason) => {
                    assert!(reason.contains("animation"), "{reason}");
                }
            }
        }
    }

    /// TDD (unit): the honest-skip path fires when the executor gets a
    /// template whose meta declares no animations.
    #[test]
    fn template_animation_helper_is_honest() {
        let mut static_template = oghi_templates::load("repo-classic").expect("bundled");
        static_template.meta.animations.clear();
        assert!(template_animation(&static_template).is_none());
        static_template
            .meta
            .animations
            .push("entrance-rise".to_owned());
        assert_eq!(
            template_animation(&static_template),
            Some(AnimationPreset::EntranceRise)
        );
    }

    /// TDD: the readme embed snippet pairs light/dark banners with the
    /// GitHub mode fragments when both themes rendered.
    #[test]
    fn readme_snippet_carries_github_fragments() {
        let exec = exec(&[PackPreset::Readme]);
        let result = build_pack(&exec).expect("pack renders");
        let snippet = result
            .artifacts
            .iter()
            .find(|artifact| artifact.planned.path == "embed/readme.md")
            .expect("readme snippet");
        let text = String::from_utf8(snippet.bytes.clone()).unwrap();
        assert!(text.contains("#gh-light-mode-only"), "{text}");
        assert!(text.contains("#gh-dark-mode-only"));
        assert!(text.contains("readme/light/repo-classic-light-1280x400@1x.png"));
        // The retina @2x banner ships in the docs <picture> snippet.
        let picture = result
            .artifacts
            .iter()
            .find(|artifact| artifact.planned.path == "embed/picture.html")
            .expect("picture snippet");
        let picture_text = String::from_utf8(picture.bytes.clone()).unwrap();
        assert!(picture_text.contains("readme/dark/repo-classic-dark-2560x800@2x.png"));
        assert!(picture_text.contains("prefers-color-scheme: dark"));
    }

    /// TDD: the video snippet only ships when an MP4 actually rendered.
    #[test]
    fn video_snippet_follows_mp4_reality() {
        let exec = exec(&[PackPreset::ReadmeAnimated]);
        let result = build_pack(&exec).expect("pack renders");
        let mp4_rendered = result.artifacts.iter().any(|artifact| {
            artifact.planned.format == "mp4" && artifact.status == ArtifactStatus::Rendered
        });
        let snippet = result
            .artifacts
            .iter()
            .find(|artifact| artifact.planned.path == "embed/video.html");
        assert_eq!(snippet.is_some(), mp4_rendered);
        if let Some(snippet) = snippet {
            let text = String::from_utf8(snippet.bytes.clone()).unwrap();
            assert!(text.contains("<video autoplay loop muted playsinline"));
            assert!(text.contains("type=\"video/mp4\""));
            assert!(text.contains("poster="));
        }
    }
}
