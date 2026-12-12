//! Pixel diffing (v0.11, ADR-41): the engine behind `POST /v1/diff` and
//! `oghi diff` — the visual-regression half of the parking lot.
//!
//! Contract: decode two images, refuse on dimension mismatch, compare
//! pixel-by-pixel with a per-channel threshold, and (optionally) produce a
//! deterministic diff mask — changed pixels painted oghi-red over a dimmed
//! grayscale of image A. The comparison is exact integer math (no
//! anti-aliasing heuristics), so the same inputs always produce the same
//! report — CI-friendly by construction.

use crate::error::{CoreError, Result};
use serde::{Deserialize, Serialize};

/// Diff computation options.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DiffOptions {
    /// Per-channel delta above which a pixel counts as changed (0..=255).
    /// `0` = exact compare (default), `8` ≈ "JPEG noise tolerance".
    pub threshold: u8,
    /// Whether the report carries the rendered diff mask PNG.
    pub include_image: bool,
}

/// Result of one pixel diff.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiffReport {
    /// `true` when zero pixels exceed the threshold.
    pub identical: bool,
    /// Pixels whose max channel delta exceeds the threshold.
    pub pixels_changed: u64,
    /// Total compared pixels (`width × height`).
    pub total_pixels: u64,
    /// `pixels_changed / total_pixels` (0.0 — 1.0, two decimals of precision).
    pub ratio: f64,
    /// Largest per-channel delta seen (0 when identical).
    pub max_delta: u8,
    /// Compared `(width, height)`.
    pub dimensions: (u32, u32),
    /// Diff mask PNG (same dimensions; changed = oghi red over dimmed
    /// grayscale of image A). `None` unless requested.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diff_png: Option<Vec<u8>>,
}

/// Diffs two encoded images (PNG; anything `image` decodes).
///
/// # Errors
/// - [`CoreError::ImageDecode`] when either image cannot be decoded
/// - [`CoreError::DiffDimensionMismatch`] when the two canvases differ
pub fn diff_images(a_bytes: &[u8], b_bytes: &[u8], options: DiffOptions) -> Result<DiffReport> {
    let a = image::load_from_memory(a_bytes)
        .map_err(|err| CoreError::ImageDecode(format!("image A: {err}")))?
        .to_rgba8();
    let b = image::load_from_memory(b_bytes)
        .map_err(|err| CoreError::ImageDecode(format!("image B: {err}")))?
        .to_rgba8();

    let (aw, ah) = (a.width(), a.height());
    let (bw, bh) = (b.width(), b.height());
    if (aw, ah) != (bw, bh) {
        return Err(CoreError::DiffDimensionMismatch {
            a: (aw, ah),
            b: (bw, bh),
        });
    }

    let threshold = u16::from(options.threshold);
    let mut pixels_changed = 0_u64;
    let mut max_delta = 0_u8;
    let mut mask = Vec::new();

    for (x, y, a_px) in a.enumerate_pixels() {
        let b_px = b.get_pixel(x, y);
        // `u8::abs_diff` is branchless, overflow-free integer math — the
        // same inputs always produce the same deltas (CI-friendly).
        let deltas = [
            a_px[0].abs_diff(b_px[0]),
            a_px[1].abs_diff(b_px[1]),
            a_px[2].abs_diff(b_px[2]),
            a_px[3].abs_diff(b_px[3]),
        ];
        let pixel_delta = deltas.iter().copied().max().unwrap_or(0);
        if u16::from(pixel_delta) > threshold {
            pixels_changed += 1;
        }
        if pixel_delta > max_delta {
            max_delta = pixel_delta;
        }
        if options.include_image {
            // Diff mask: changed → oghi red; unchanged → dimmed grayscale of A.
            // Rec.601 luma over u32; /1000 bounds the result to 0..=255 so
            // the cast cannot truncate.
            #[allow(clippy::cast_possible_truncation)]
            let gray =
                ((u32::from(a_px[0]) * 299 + u32::from(a_px[1]) * 587 + u32::from(a_px[2]) * 114)
                    / 1000) as u8;
            let gray = (gray / 3).saturating_add(16); // keep a faint ghost of the original
            let px = if u16::from(pixel_delta) > threshold {
                [230, 57, 70, 255]
            } else {
                [gray, gray, gray, 255]
            };
            mask.extend_from_slice(&px);
        }
    }

    let total_pixels = u64::from(aw) * u64::from(ah);
    #[allow(clippy::cast_precision_loss)] // the ratio is reported to 4 decimals
    let ratio = if total_pixels == 0 {
        0.0
    } else {
        ((pixels_changed as f64 / total_pixels as f64) * 10_000.0).round() / 10_000.0
    };

    let diff_png = if options.include_image {
        let mut buffer = Vec::with_capacity(mask.len());
        let mut cursor = std::io::Cursor::new(&mut buffer);
        image::RgbaImage::from_raw(aw, ah, mask)
            .ok_or_else(|| CoreError::ImageDecode("mask rebuild failed".to_owned()))?
            .write_to(&mut cursor, image::ImageFormat::Png)
            .map_err(|err| CoreError::ImageDecode(format!("mask encode: {err}")))?;
        Some(buffer)
    } else {
        None
    };

    Ok(DiffReport {
        identical: pixels_changed == 0,
        pixels_changed,
        total_pixels,
        ratio,
        max_delta,
        dimensions: (aw, ah),
        diff_png,
    })
}

#[cfg(test)]
mod tests {
    // The report quantizes the ratio to 4 decimals, so test-pinned values
    // (0.25, 1.0) are exact — the plain-float asserts are intentional.
    #![allow(clippy::float_cmp)]
    use super::*;
    use pretty_assertions::assert_eq;

    /// Encodes a 2×2 RGBA image to PNG bytes.
    fn png(pixels: [[u8; 4]; 4]) -> Vec<u8> {
        let mut buffer = Vec::new();
        let img = image::RgbaImage::from_raw(2, 2, pixels.concat()).unwrap();
        let mut cursor = std::io::Cursor::new(&mut buffer);
        img.write_to(&mut cursor, image::ImageFormat::Png).unwrap();
        buffer
    }

    const RED: [u8; 4] = [255, 0, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 255, 255];
    const SAME: [u8; 4] = [30, 30, 30, 255];

    /// TDD: identical images → identical report, no changed pixels.
    #[test]
    fn identical_images_report_zero_changes() {
        let bytes = png([SAME; 4]);
        let report = diff_images(&bytes, &bytes, DiffOptions::default()).unwrap();
        assert!(report.identical);
        assert_eq!(report.pixels_changed, 0);
        assert_eq!(report.total_pixels, 4);
        assert_eq!(report.ratio, 0.0);
        assert_eq!(report.max_delta, 0);
        assert_eq!(report.dimensions, (2, 2));
        assert!(report.diff_png.is_none());
    }

    /// TDD: a changed pixel is counted, its delta reported, the ratio
    /// carries four decimals of precision.
    #[test]
    fn changed_pixels_are_counted() {
        let a = png([SAME, SAME, SAME, RED]);
        let b = png([SAME, SAME, SAME, BLUE]);
        let report = diff_images(&a, &b, DiffOptions::default()).unwrap();
        assert!(!report.identical);
        assert_eq!(report.pixels_changed, 1);
        assert_eq!(report.ratio, 0.25);
        assert_eq!(report.max_delta, 255);
    }

    /// TDD: the threshold absorbs small deltas (JPEG-noise tolerance).
    #[test]
    fn threshold_absorbs_small_deltas() {
        let quiet = [10, 10, 10, 255];
        let near = [16, 12, 10, 255];
        let a = png([quiet; 4]);
        let b = png([near; 4]);
        // Exact compare: 3 of 4 pixels changed (2,1 delta per pixel → all changed).
        let exact = diff_images(&a, &b, DiffOptions::default()).unwrap();
        assert!(!exact.identical);
        // Threshold 8: deltas of 6/2/0 are absorbed → identical.
        let tolerant = diff_images(
            &a,
            &b,
            DiffOptions {
                threshold: 8,
                include_image: false,
            },
        )
        .unwrap();
        assert!(tolerant.identical);
        assert_eq!(tolerant.max_delta, 6);
    }

    /// TDD: dimension mismatch is refused with the paired sizes.
    #[test]
    fn dimension_mismatch_is_refused() {
        let mut buffer = Vec::new();
        let img = image::RgbaImage::from_raw(3, 2, vec![0; 3 * 2 * 4]).unwrap();
        let mut cursor = std::io::Cursor::new(&mut buffer);
        img.write_to(&mut cursor, image::ImageFormat::Png).unwrap();

        let a = png([SAME; 4]);
        let err = diff_images(&a, &buffer, DiffOptions::default()).unwrap_err();
        assert_eq!(
            err,
            CoreError::DiffDimensionMismatch {
                a: (2, 2),
                b: (3, 2)
            }
        );
    }

    /// TDD: garbage bytes produce `image_decode`, not a panic.
    #[test]
    fn garbage_bytes_decode_error() {
        let err = diff_images(b"not an image", b"also not", DiffOptions::default()).unwrap_err();
        assert!(matches!(err, CoreError::ImageDecode(_)));
    }

    /// TDD: the diff mask is a red-marked PNG of the same dimensions —
    /// deterministic (byte-identical across runs) and decodable.
    #[test]
    fn diff_mask_is_deterministic_png() {
        let a = png([SAME, SAME, SAME, RED]);
        let b = png([SAME, SAME, SAME, BLUE]);
        let opts = DiffOptions {
            threshold: 0,
            include_image: true,
        };
        let first = diff_images(&a, &b, opts).unwrap();
        let second = diff_images(&a, &b, opts).unwrap();
        let mask = first.diff_png.expect("requested");
        assert_eq!(mask, second.diff_png.expect("deterministic"));

        // PNG magic + decodable back to 2×2.
        assert_eq!(
            &mask[..8],
            &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]
        );
        let decoded = image::load_from_memory(&mask).unwrap().to_rgba8();
        assert_eq!((decoded.width(), decoded.height()), (2, 2));
        // The changed pixel is oghi red.
        assert_eq!(decoded.get_pixel(1, 1)[0], 230);
        // An unchanged pixel is the dimmed grayscale ghost.
        assert_eq!(decoded.get_pixel(0, 0)[0], decoded.get_pixel(0, 0)[1]);
    }
}
