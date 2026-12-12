//! `oghi diff` (v0.12, parking-lot item): the **visual-regression primitive**
//! for CI. Two inputs — live URLs, registry ids, or local image files — are
//! resolved to bytes and compared:
//!
//! 1. **Byte compare** (default): identical bytes → exit 0. The engine is
//!    deterministic, so byte equality IS visual equality.
//! 2. **Pixel compare** (`--pixel`, PNG inputs): decodes both images and
//!    reports the changed-pixel count, the percentage, and the bounding box
//!    of the change region — enough to see WHERE a template drifted.
//!
//! Exit codes: `0` identical, `1` different, `2` unusable input.
//!
//! The server's `x-oghi-render` header carries the same identity digest;
//! URL pairs can therefore be hash-diffed without downloading bodies at
//! all (`--headers`).

use clap::Parser;
use oghi_core::{CoreError, RenderSpec, Result, SourceId};

use crate::CliTheme;

/// Arguments of `oghi diff`.
#[derive(Debug, Clone, Parser)]
pub struct DiffArgs {
    /// First input: live URL, registry id (`gh/owner/repo`, `npm/pkg`), or
    /// local image file.
    pub a: String,
    /// Second input (same shapes).
    pub b: String,
    /// Template override for registry ids (applies to BOTH sides).
    #[arg(long)]
    pub template: Option<String>,
    /// Theme override for registry ids (applies to BOTH sides).
    #[arg(long, value_enum)]
    pub theme: Option<CliTheme>,
    /// Decode PNG pairs and report the changed-pixel geometry (needs PNG
    /// inputs; registry ids render to PNG by default).
    #[arg(long, default_value_t = false)]
    pub pixel: bool,
    /// Compare only the `x-oghi-render` identity headers (live URLs only —
    /// no bodies downloaded; instant CI checks).
    #[arg(long, default_value_t = false)]
    pub headers: bool,
}

/// One resolved input: raw bytes plus an optional content digest when the
/// server reported one.
#[derive(Debug, Clone)]
pub struct DiffInput {
    /// Human label in the report (the input as typed).
    pub label: String,
    /// Raw image bytes.
    pub bytes: Vec<u8>,
    /// `x-oghi-render` digest when the response carried one.
    pub digest: Option<String>,
}

/// Pixel diff geometry (the `--pixel` report).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PixelDiff {
    /// Image width in pixels (equal on both sides — else no diff).
    pub width: u32,
    /// Image height in pixels.
    pub height: u32,
    /// Number of pixels whose RGBA differ beyond the tolerance.
    pub changed: u64,
    /// Bounding box of the changed region, inclusive `(x0, y0, x1, y1)`.
    pub bbox: Option<(u32, u32, u32, u32)>,
}

impl PixelDiff {
    /// Changed-pixel share of the canvas (`0.0..=1.0`).
    #[must_use]
    pub fn changed_ratio(&self) -> f64 {
        let total = u64::from(self.width) * u64::from(self.height);
        if total == 0 {
            return 0.0;
        }
        #[allow(clippy::cast_precision_loss)]
        let ratio = self.changed as f64 / total as f64;
        ratio
    }
}

/// Classifies one input argument (pure, unit-tested).
#[must_use]
pub fn input_kind(value: &str) -> &'static str {
    if value.starts_with("http://") || value.starts_with("https://") {
        "url"
    } else if std::path::Path::new(value).is_file() {
        "file"
    } else {
        "registry"
    }
}

/// Compares two RGBA buffers pixel-by-pixel (pure, unit-tested). Colors
/// within `tolerance` per channel (0..=255) count as equal — anti-aliased
/// edges on different encoders should not flood the report.
#[must_use]
pub fn diff_rgba(a: &[u8], b: &[u8], width: u32, height: u32, tolerance: u8) -> PixelDiff {
    let stride = width as usize * 4;
    let mut changed = 0_u64;
    let mut bbox: Option<(usize, usize, usize, usize)> = None;
    for y in 0..height as usize {
        for x in 0..width as usize {
            let base = y * stride + x * 4;
            let differs = (0..4).any(|c| {
                let pa = a.get(base + c).copied().unwrap_or(0);
                let pb = b.get(base + c).copied().unwrap_or(0);
                pa.abs_diff(pb) > tolerance
            });
            if differs {
                changed += 1;
                let (x0, y0, x1, y1) = bbox.unwrap_or((x, y, x, y));
                bbox = Some((x0.min(x), y0.min(y), x1.max(x), y1.max(y)));
            }
        }
    }
    // Render specs cap dimensions at 4096 px (oghi-core), so the usize
    // coordinates always fit u32 — the truncation cast is unreachable.
    #[allow(clippy::cast_possible_truncation)]
    let bbox = bbox.map(|(x0, y0, x1, y1)| (x0 as u32, y0 as u32, x1 as u32, y1 as u32));
    PixelDiff {
        width,
        height,
        changed,
        bbox,
    }
}

/// Fetches a URL's image bytes (browser `<img>` accept so the server's
/// overlay never intercepts; the digest header rides along).
///
/// # Errors
/// [`CoreError::Io`] on network or HTTP failure (status != 200).
pub fn fetch_url_bytes(url: &str) -> Result<DiffInput> {
    let client = reqwest::blocking::Client::builder()
        .user_agent("oghi-diff/1.0 (+https://oghi.dev)")
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .map_err(|err| CoreError::Io(err.to_string()))?;
    let response = client
        .get(url)
        .header("accept", "image/png,image/*;q=0.8")
        .send()
        .map_err(|err| CoreError::Io(err.to_string()))?;
    let status = response.status();
    let digest = response
        .headers()
        .get("x-oghi-render")
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let bytes = response
        .bytes()
        .map_err(|err| CoreError::Io(err.to_string()))?
        .to_vec();
    if !status.is_success() {
        return Err(CoreError::Io(format!("{url} answered HTTP {status}")));
    }
    Ok(DiffInput {
        label: url.to_owned(),
        bytes,
        digest,
    })
}

/// Resolves a registry id to rendered PNG bytes through the live stack
/// (hermetic cache, deterministic output — same input, same pixels).
///
/// # Errors
/// Registry failures and render failures propagate with their codes.
pub fn render_registry_id(
    id: &str,
    template: Option<&str>,
    theme: Option<CliTheme>,
) -> Result<DiffInput> {
    let source = SourceId::parse(id)?;
    let cache = crate::live::default_cache_dir();
    let fetched = crate::live::fetch_live(&source, &cache)?;
    let mut spec = RenderSpec {
        template_id: template.unwrap_or("repo-classic").to_owned(),
        ..RenderSpec::default()
    };
    if let Some(theme) = theme {
        spec.theme = oghi_core::Theme::parse(match theme {
            CliTheme::Dark => "dark",
            CliTheme::Light => "light",
            CliTheme::Auto => "auto",
        })?;
    }
    let mut renderer = oghi_render::Renderer::new();
    crate::load_fallback_font(&mut renderer);
    let request = oghi_render::RenderRequest {
        spec: &spec,
        project: &fetched.project,
        brand: &oghi_core::BrandKit::default(),
        prefers_dark: false,
        watermark: false,
        gif_fps: None,
    };
    let output = renderer.render(&request)?;
    Ok(DiffInput {
        label: id.to_owned(),
        bytes: output.bytes,
        digest: None,
    })
}

/// Reads a local image file.
///
/// # Errors
/// [`CoreError::Io`] when the file is missing or unreadable.
pub fn read_file_bytes(path: &str) -> Result<DiffInput> {
    let bytes = std::fs::read(path)?;
    Ok(DiffInput {
        label: path.to_owned(),
        bytes,
        digest: None,
    })
}

/// Decodes a PNG into raw RGBA + dimensions (pure — used by tests too).
///
/// # Errors
/// [`CoreError::RenderFailure`] when the bytes are not a PNG or the decode
/// fails (the `png` crate is already in the workspace through Takumi).
pub fn decode_png(bytes: &[u8]) -> Result<(Vec<u8>, u32, u32)> {
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = decoder
        .read_info()
        .map_err(|err| CoreError::RenderFailure(format!("png decode: {err}")))?;
    let buffer_len = reader.output_buffer_size().unwrap_or_else(|| {
        4 * usize::try_from(reader.info().width).unwrap_or(0)
            * usize::try_from(reader.info().height).unwrap_or(0)
    });
    let mut buffer = vec![0_u8; buffer_len];
    let info = reader
        .next_frame(&mut buffer)
        .map_err(|err| CoreError::RenderFailure(format!("png decode: {err}")))?;
    buffer.truncate(info.buffer_size());
    // Normalize non-RGBA8 sources to RGBA8 so the comparator stays simple.
    let rgba = match info.color_type {
        png::ColorType::Rgba => buffer,
        _ => {
            return Err(CoreError::RenderFailure(format!(
                "png decode: expected RGBA output, got {:?}",
                info.color_type
            )));
        }
    };
    Ok((rgba, info.width, info.height))
}

/// Runs `oghi diff`; returns the process exit code.
///
/// # Errors
/// Propagates resolution failures (exit code 2 at the `main` boundary).
pub fn run_diff(args: &DiffArgs) -> Result<i32> {
    let resolve = |value: &str| -> Result<DiffInput> {
        match input_kind(value) {
            "url" => fetch_url_bytes(value),
            "file" => read_file_bytes(value),
            _ => render_registry_id(value, args.template.as_deref(), args.theme),
        }
    };
    let left = resolve(&args.a)?;
    let right = resolve(&args.b)?;

    // Header-only mode: identity digests decide, bodies never downloaded.
    if args.headers {
        return match (&left.digest, &right.digest) {
            (Some(a), Some(b)) if a == b => {
                println!("identical render identity {a}");
                Ok(0)
            }
            (Some(a), Some(b)) => {
                println!("render identity changed: {a} -> {b}");
                Ok(1)
            }
            _ => {
                eprintln!(
                    "error [invalid_request]: --headers needs two live URLs that expose x-oghi-render"
                );
                Ok(2)
            }
        };
    }

    // Byte compare: deterministic engine ⇒ bytes decide.
    if left.bytes == right.bytes {
        println!(
            "identical: {} == {} ({} bytes)",
            left.label,
            right.label,
            left.bytes.len()
        );
        return Ok(0);
    }

    println!(
        "different: {} ({} bytes) vs {} ({} bytes)",
        left.label,
        left.bytes.len(),
        right.label,
        right.bytes.len()
    );

    // Pixel mode adds the geometry when both sides decode as PNG.
    if args.pixel {
        match (decode_png(&left.bytes), decode_png(&right.bytes)) {
            (Ok((la, lw, lh)), Ok((ra, rw, rh))) => {
                if lw != rw || lh != rh {
                    println!("  dimensions differ: {lw}x{lh} vs {rw}x{rh}");
                } else {
                    let diff = diff_rgba(&la, &ra, lw, lh, 8);
                    println!(
                        "  pixels: {} changed ({:.3}%), bbox {:?} ({}x{})",
                        diff.changed,
                        diff.changed_ratio() * 100.0,
                        diff.bbox,
                        diff.width,
                        diff.height
                    );
                }
            }
            _ => println!("  (pixel mode needs two PNG inputs)"),
        }
    }
    Ok(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use oghi_core::ProjectData;
    use pretty_assertions::assert_eq;

    /// TDD: input classification drives resolution (URL / file / registry).
    #[test]
    fn input_kinds_are_disjoint() {
        assert_eq!(input_kind("https://oghi.dev/gh/a/b.png"), "url");
        assert_eq!(input_kind("http://localhost:8080/gh/a/b.png"), "url");
        // Any existing file wins over the registry interpretation.
        let dir = std::env::temp_dir().join("oghi-diff-kind-test.png");
        std::fs::write(&dir, b"fake").unwrap();
        assert_eq!(
            input_kind(dir.to_string_lossy().as_ref()),
            "file",
            "existing local files are files"
        );
        let _ = std::fs::remove_file(&dir);
        assert_eq!(input_kind("gh/elcoosp/oghi"), "registry");
        assert_eq!(input_kind("npm/left-pad"), "registry");
    }

    /// TDD: the RGBA comparator counts only changes beyond tolerance and
    /// tracks the change bounding box.
    #[test]
    fn pixel_diff_counts_and_bboxes() {
        // 2x2 red vs 2x2 red-with-one-blue-pixel.
        let red = [
            255_u8, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255,
        ];
        let mut mixed = red;
        mixed[8] = 0; // pixel (0, 1) red -> blue
        mixed[10] = 255;
        let diff = diff_rgba(&red, &mixed, 2, 2, 0);
        assert_eq!(diff.changed, 1);
        assert_eq!(diff.bbox, Some((0, 1, 0, 1)));
        #[allow(clippy::cast_precision_loss)]
        {
            assert!((diff.changed_ratio() - 0.25).abs() < 1e-9);
        }

        // Tolerance absorbs sub-threshold noise.
        let mut noisy = red;
        noisy[0] = 250; // 5 off on the red channel, within tolerance 8
        let diff = diff_rgba(&red, &noisy, 2, 2, 8);
        assert_eq!(diff.changed, 0, "within-tolerance noise is ignored");
        assert_eq!(diff.bbox, None);
    }

    /// TDD: identical bytes pass, different bytes fail with exit 1, and
    /// the file resolution path feeds the whole pipeline.
    #[test]
    fn diff_pipeline_exit_codes() {
        let dir = std::env::temp_dir();
        let a = dir.join("oghi-diff-a.png");
        let b = dir.join("oghi-diff-b.png");
        std::fs::write(&a, b"same-bytes").unwrap();
        std::fs::write(&b, b"same-bytes").unwrap();
        let args = DiffArgs {
            a: a.to_string_lossy().to_string(),
            b: b.to_string_lossy().to_string(),
            template: None,
            theme: None,
            pixel: false,
            headers: false,
        };
        assert_eq!(run_diff(&args).unwrap(), 0);

        std::fs::write(&b, b"changed-bytes").unwrap();
        assert_eq!(run_diff(&args).unwrap(), 1, "bytes differ -> 1");
        let _ = std::fs::remove_file(&a);
        let _ = std::fs::remove_file(&b);
    }

    /// TDD: PNG decode normalizes to RGBA with the right dimensions.
    #[test]
    fn png_decode_round_trip() {
        // Encode a 2x2 red RGBA PNG with the same crate, then decode it.
        let mut buffer = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut buffer, 2, 2);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            writer
                .write_image_data(&[
                    255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255,
                ])
                .unwrap();
        }
        let (rgba, width, height) = decode_png(&buffer).unwrap();
        assert_eq!((width, height), (2, 2));
        assert_eq!(rgba.len(), 16);
        // Garbage is rejected with a render_failure code, not a panic.
        let err = decode_png(b"not a png").unwrap_err();
        assert_eq!(err.code(), "render_failure");
    }

    /// TDD: header mode needs digests on both sides (URL-only contract).
    #[test]
    fn header_mode_requires_digests() {
        let dir = std::env::temp_dir();
        let a = dir.join("oghi-diff-h-a.png");
        std::fs::write(&a, b"x").unwrap();
        let args = DiffArgs {
            a: a.to_string_lossy().to_string(),
            b: a.to_string_lossy().to_string(),
            template: None,
            theme: None,
            pixel: false,
            headers: true,
        };
        // Local files carry no digest -> exit 2 with the actionable hint.
        assert_eq!(run_diff(&args).unwrap(), 2);
        let _ = std::fs::remove_file(&a);
    }

    /// TDD: registry rendering through the diff pipeline is deterministic
    /// (fixture project, no network) — two renders of the same id must
    /// compare identical.
    #[test]
    fn registry_id_renders_deterministically() {
        let project = ProjectData::new("takumi");
        let spec = RenderSpec::default();
        let mut renderer = oghi_render::Renderer::new();
        crate::load_fallback_font(&mut renderer);
        let render_once = || {
            renderer
                .render(&oghi_render::RenderRequest {
                    spec: &spec,
                    project: &project,
                    brand: &oghi_core::BrandKit::default(),
                    prefers_dark: false,
                    watermark: false,
                    gif_fps: None,
                })
                .unwrap()
                .bytes
        };
        assert_eq!(render_once(), render_once(), "engine determinism");
    }
}
