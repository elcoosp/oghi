//! OKLCH color math (ADR-44): the derivation engine behind the seed-driven
//! identity. Every brand-adjacent color on a card — accent pair, on-accent
//! ink, glow/spot/beam washes, the neutral ramp (canvas → fg) — is derived
//! in OKLCH space from one or two seed hexes, so specifying a seed restyles
//! the whole card coherently and nothing downstream hardcodes a hue.
//!
//! The module is dependency-free and fully deterministic: same inputs,
//! same bytes, on every host (golden hashes are host-independent).
//!
//! Conventions:
//! - `l` in `0.0..=1.0` (perceptual lightness), `c` in `0.0..=0.4+`
//!   (chroma), `h` in degrees `0.0..360.0)`.
//! - All emissions are sRGB hex/rgba strings, gamut-mapped by reducing
//!   chroma (binary search) — never clipped channels, so gradients stay
//!   band-free and predicable.

/// Linear-light sRGB from 8-bit channels.
#[allow(clippy::many_single_char_names)]
fn srgb_to_linear(channel: f64) -> f64 {
    let c = channel / 255.0;
    if c <= 0.040_45 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// 8-bit sRGB channel from linear light (roundtrip partner of [`srgb_to_linear`]).
#[allow(clippy::many_single_char_names)]
fn linear_to_srgb(linear: f64) -> f64 {
    let c = if linear <= 0.003_130_8 {
        linear * 12.92
    } else {
        1.055 * linear.powf(1.0 / 2.4) - 0.055
    };
    c * 255.0
}

/// Linear `sRGB` → `OKLab` (Björn Ottosson's reference matrices).
#[allow(clippy::many_single_char_names)]
fn linear_to_oklab(r: f64, g: f64, b: f64) -> (f64, f64, f64) {
    let l = 0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b;
    let m = 0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b;
    let s = 0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_705_5 * b;
    let l_ = l.cbrt();
    let m_ = m.cbrt();
    let s_ = s.cbrt();
    (
        0.210_454_255_3 * l_ + 0.793_617_785_0 * m_ - 0.004_072_046_8 * s_,
        1.977_998_495_1 * l_ - 2.428_592_205_0 * m_ + 0.450_593_709_9 * s_,
        0.025_904_037_1 * l_ + 0.782_771_766_2 * m_ - 0.808_675_766_0 * s_,
    )
}

/// `OKLab` → linear `sRGB` (inverse of [`linear_to_oklab`]).
#[allow(clippy::many_single_char_names, clippy::similar_names)]
fn oklab_to_linear(l_main: f64, a_comp: f64, b_comp: f64) -> (f64, f64, f64) {
    let l_cube = l_main + 0.396_337_777_4 * a_comp + 0.215_803_757_3 * b_comp;
    let m_cube = l_main - 0.105_561_345_8 * a_comp - 0.063_854_172_8 * b_comp;
    let s_cube = l_main - 0.089_484_177_5 * a_comp - 1.291_485_548_0 * b_comp;
    let l = l_cube * l_cube * l_cube;
    let m = m_cube * m_cube * m_cube;
    let s = s_cube * s_cube * s_cube;
    (
        4.076_741_662_1 * l - 3.307_711_591_3 * m + 0.230_969_929_2 * s,
        -1.268_438_004_6 * l + 2.609_757_401_1 * m - 0.341_319_396_5 * s,
        -0.004_196_086_3 * l - 0.703_418_614_7 * m + 1.707_614_701_0 * s,
    )
}

#[allow(clippy::many_single_char_names)]
fn parse_oklch(canonical: &str) -> Option<Oklch> {
    let raw = canonical.trim_start_matches('#');
    let (r, g, b) = match raw.len() {
        3 => (
            u8::from_str_radix(&raw[0..1], 16).ok()?,
            u8::from_str_radix(&raw[1..2], 16).ok()?,
            u8::from_str_radix(&raw[2..3], 16).ok()?,
        ),
        6 => (
            u8::from_str_radix(&raw[0..2], 16).ok()?,
            u8::from_str_radix(&raw[2..4], 16).ok()?,
            u8::from_str_radix(&raw[4..6], 16).ok()?,
        ),
        _ => return None,
    };
    let expand = |v: u8| -> f64 {
        if raw.len() == 3 {
            f64::from(v) * 17.0
        } else {
            f64::from(v)
        }
    };
    let (lr, lg, lb) = (
        srgb_to_linear(expand(r)),
        srgb_to_linear(expand(g)),
        srgb_to_linear(expand(b)),
    );
    let (l_main, a_comp, b_comp) = linear_to_oklab(lr, lg, lb);
    let chroma = (a_comp * a_comp + b_comp * b_comp).sqrt();
    let mut hue = b_comp.atan2(a_comp).to_degrees();
    if hue < 0.0 {
        hue += 360.0;
    }
    Some(Oklch {
        l: l_main,
        c: chroma,
        h: hue,
    })
}

/// A color in cylindrical `OKLab` space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Oklch {
    /// Perceptual lightness `0.0..=1.0`.
    pub l: f64,
    /// Chroma (0 = neutral gray).
    pub c: f64,
    /// Hue in degrees `0.0..360.0)`.
    pub h: f64,
}

impl Oklch {
    /// Parses any canonical `#rgb/#rgba/#rrggbb/#rrggbbaa` hex into OKLCH.
    /// Alpha is dropped (identity layers compose alpha separately).
    #[must_use]
    pub fn parse_hex(hex: &str) -> Option<Self> {
        let canonical = oghi_core::canonicalize_hex_color(hex).ok()?;
        parse_oklch(&canonical)
    }

    /// Converts to 8-bit sRGB with gamut mapping: chroma is reduced (binary
    /// search, 18 iterations ≪ 1/255 error) until the color fits sRGB.
    /// Lightness and hue are preserved; channels are never hard-clipped.
    #[must_use]
    pub fn to_srgb(&self) -> (u8, u8, u8) {
        let rad = self.h.to_radians();
        let in_gamut = |c: f64| -> Option<(f64, f64, f64)> {
            let a = c * rad.cos();
            let bb = c * rad.sin();
            let (r, g, b) = oklab_to_linear(self.l, a, bb);
            let ok = |v: f64| (-0.000_1..=1.000_1).contains(&v);
            if ok(r) && ok(g) && ok(b) {
                Some((r, g, b))
            } else {
                None
            }
        };
        let (mut r, mut g, mut b) = if let Some(rgb) = in_gamut(self.c) {
            rgb
        } else {
            let mut lo = 0.0_f64;
            let mut hi = self.c;
            for _ in 0..18 {
                let mid = f64::midpoint(lo, hi);
                if in_gamut(mid).is_some() {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            in_gamut(lo).unwrap_or((self.l, self.l, self.l))
        };
        // Guard the achromatic edge: at C≈0 the hue is meaningless and the
        // binary search may stop a hair off-gray — snap to the exact gray
        // (OKLab L → linear via the cube, NOT L treated as linear).
        if self.c < 1.0e-4 {
            let lin = self.l.clamp(0.0, 1.0).powi(3);
            r = lin;
            g = lin;
            b = lin;
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let clamp = |v: f64| -> u8 { linear_to_srgb(v).round().clamp(0.0, 255.0) as u8 };
        (clamp(r), clamp(g), clamp(b))
    }

    /// Canonical `#rrggbb` emission.
    #[must_use]
    pub fn to_hex(&self) -> String {
        let (r, g, b) = self.to_srgb();
        format!("#{r:02x}{g:02x}{b:02x}")
    }

    /// `rgba(r, g, b, alpha)` emission over the derived sRGB channels.
    #[must_use]
    pub fn to_rgba(&self, alpha: f64) -> String {
        let (r, g, b) = self.to_srgb();
        format!("rgba({r}, {g}, {b}, {alpha:.3})")
    }

    /// Same hue/chroma, new lightness (clamped to the physical range).
    #[must_use]
    pub fn with_l(&self, l: f64) -> Self {
        Self {
            l: l.clamp(0.0, 1.0),
            c: self.c,
            h: self.h,
        }
    }

    /// Same lightness, new hue (normalized into `0.0..360.0)`).
    #[must_use]
    pub fn with_h(&self, h: f64) -> Self {
        Self {
            l: self.l,
            c: self.c,
            h: h.rem_euclid(360.0),
        }
    }

    /// Scaled chroma (clamped to `0.0..=0.37` — beyond that sRGB is empty).
    #[must_use]
    pub fn with_c(&self, c: f64) -> Self {
        Self {
            l: self.l,
            c: c.clamp(0.0, 0.37),
            h: self.h,
        }
    }

    /// True when the color reads as "light" — the on-accent ink switch.
    /// Calibrated against the seven bundled presets so every preset keeps
    /// the ink choice the design system chose visually (ADR-33/44).
    #[must_use]
    pub fn reads_light(&self) -> bool {
        self.l >= 0.70
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex_roundtrip(hex: &str) -> String {
        Oklch::parse_hex(hex).expect("parse").to_hex()
    }

    #[test]
    fn parses_canonical_hex_forms() {
        let black = Oklch::parse_hex("#000000").unwrap();
        assert!((black.l).abs() < 1.0e-6);
        assert!(black.c < 1.0e-6);
        let white = Oklch::parse_hex("#ffffff").unwrap();
        assert!((white.l - 1.0).abs() < 1.0e-6);
        assert!(white.c < 1.0e-6);
        assert!(Oklch::parse_hex("nope").is_none());
    }

    #[test]
    fn hex_roundtrips_deterministically() {
        // sRGB → OKLCH → sRGB must land on the same 8-bit triple for a
        // spread of in-gamut colors (gamut-mapped, not clipped).
        for hex in [
            "#4d8dff", "#86b6ff", "#1d4ed8", "#38bdf8", "#2dd4bf", "#fb923c", "#fbbf24", "#10b981",
            "#34d399", "#fb7185", "#a78bfa", "#e4e4e7", "#0b0d10", "#f7f7f8", "#181a1d", "#ff5f57",
            "#28c840",
        ] {
            let back = hex_roundtrip(hex);
            assert_eq!(back, hex.to_ascii_lowercase(), "roundtrip {hex}");
        }
    }

    #[test]
    fn same_input_same_bytes() {
        let a = Oklch::parse_hex("#4d8dff").unwrap().with_l(0.3).to_hex();
        let b = Oklch::parse_hex("#4d8dff").unwrap().with_l(0.3).to_hex();
        assert_eq!(a, b);
    }

    #[test]
    fn gamut_mapping_reduces_chroma_never_clips() {
        // A hyper-saturated blue at mid lightness is out of sRGB; the mapped
        // result must be a valid hex whose chroma is lower but hue preserved.
        let wild = Oklch {
            l: 0.5,
            c: 0.37,
            h: 264.0,
        };
        let hex = wild.to_hex();
        let mapped = Oklch::parse_hex(&hex).unwrap();
        assert!(mapped.c < wild.c, "chroma must be reduced, got {hex}");
        assert!((mapped.l - wild.l).abs() < 0.01, "lightness preserved");
    }

    #[test]
    fn with_l_clamps_and_preserves_identity() {
        let seed = Oklch::parse_hex("#10b981").unwrap();
        let darker = seed.with_l(0.2);
        assert!((darker.h - seed.h).abs() < 1.0e-9);
        assert!((darker.c - seed.c).abs() < 1.0e-9);
        assert_eq!(seed.with_l(2.0).l, 1.0);
        assert_eq!(seed.with_l(-1.0).l, 0.0);
    }

    #[test]
    fn with_h_normalizes() {
        let seed = Oklch::parse_hex("#4d8dff").unwrap();
        assert!((seed.with_h(-30.0).h - 330.0).abs() < 1.0e-9);
        assert!((seed.with_h(400.0).h - 40.0).abs() < 1.0e-9);
    }

    #[test]
    fn achromatic_stays_gray() {
        // Near-zero chroma must emit an exactly neutral gray, not a tinted
        // near-miss from binary-search residue.
        let gray = Oklch {
            l: 0.42,
            c: 0.0,
            h: 264.0,
        };
        let (r, g, b) = gray.to_srgb();
        assert_eq!(r, g);
        assert_eq!(g, b);
    }

    #[test]
    fn rgba_emission_matches_hex_channels() {
        let color = Oklch::parse_hex("#4d8dff").unwrap();
        let rgba = color.to_rgba(0.4);
        let hex = color.to_hex();
        let expected = format!(
            "rgba({}, {}, {}, 0.400)",
            u8::from_str_radix(&hex[1..3], 16).unwrap(),
            u8::from_str_radix(&hex[3..5], 16).unwrap(),
            u8::from_str_radix(&hex[5..7], 16).unwrap(),
        );
        assert_eq!(rgba, expected);
    }

    #[test]
    fn reads_light_matches_the_preset_ink_table() {
        // Calibrated against ADR-33's visual choices: light accents take
        // dark ink, mid accents take white.
        assert!(
            !Oklch::parse_hex("#4d8dff").unwrap().reads_light(),
            "cobalt → white ink"
        );
        assert!(
            !Oklch::parse_hex("#10b981").unwrap().reads_light(),
            "forest → white ink"
        );
        assert!(
            Oklch::parse_hex("#38bdf8").unwrap().reads_light(),
            "ocean → dark ink"
        );
        assert!(
            Oklch::parse_hex("#fb923c").unwrap().reads_light(),
            "ember → dark ink"
        );
        assert!(
            Oklch::parse_hex("#fb7185").unwrap().reads_light(),
            "rose → dark ink"
        );
        assert!(
            Oklch::parse_hex("#a78bfa").unwrap().reads_light(),
            "grape → dark ink"
        );
        assert!(
            Oklch::parse_hex("#e4e4e7").unwrap().reads_light(),
            "mono → dark ink"
        );
    }

    #[test]
    fn neutral_ramp_holds_hue_with_tiny_chroma() {
        let seed = Oklch::parse_hex("#4d8dff").unwrap();
        // Whisper chroma (canvas level): stays near-neutral; 8-bit sRGB
        // cannot represent a hue this faint, so only lightness + low
        // chroma are assertable.
        let canvas_hex = seed.with_l(0.185).with_c(0.002).to_hex();
        let canvas = Oklch::parse_hex(&canvas_hex).unwrap();
        assert!(canvas.c < 0.01, "near-neutral chroma, got {canvas_hex}");
        assert!((canvas.l - 0.185).abs() < 0.01);
        // Chromatic levels preserve the seed hue precisely.
        let tinted_hex = seed.with_l(0.185).with_c(0.05).to_hex();
        let tinted = Oklch::parse_hex(&tinted_hex).unwrap();
        assert!(
            (tinted.h - seed.h).abs() < 2.0,
            "hue preserved, got {tinted_hex}"
        );
        assert!(
            (tinted.c - 0.05).abs() < 0.01,
            "chroma preserved, got {tinted_hex}"
        );
    }
}
