//! Bundled type system: **Geist** (sans) + **Geist Mono**, SIL OFL 1.1,
//! compiled into the binary via `include_bytes!`.
//!
//! Why bundled fonts (ARCHITECTURE.md decision 31):
//!
//! 1. *Determinism* — Takumi never reads system fonts, so hosts without
//!    `DejaVu` silently fell back to tofu or a different face, breaking golden
//!    pixel hashes across machines. Compiled-in fonts make every render
//!    byte-identical everywhere.
//! 2. *Quality* — the templates' `font-family: Geist` contract was a lie:
//!    production only registered `DejaVu Sans`. Registering the real face is
//!    the single largest visual-quality lever.
//! 3. *Offline* — self-host and CI need zero font provisioning
//!    (`OGHI_FONTS_DIR` remains available for custom brand faces).
//!
//! The latin subsets are deliberately small (~13 KB per weight, ~90 KB
//! total) to respect the < 20 MB binary contract. Symbol glyphs the
//! templates use (★, ↓) fall back to the host `DejaVu` when present — see
//! [`register_all`] ordering.

use crate::Renderer;

/// One compiled-in font face.
#[derive(Debug, Clone, Copy)]
pub struct BundledFont {
    /// Family name as referenced by template CSS (e.g. `Geist`).
    pub family: &'static str,
    /// CSS weight this file provides (400/500/600/700).
    pub weight: u16,
    /// Raw WOFF2 bytes.
    pub bytes: &'static [u8],
}

/// Geist (sans) — Vercel, OFL 1.1. Latin subset, static instances.
macro_rules! geist {
    ($weight:literal, $file:literal) => {
        BundledFont {
            family: "Geist",
            weight: $weight,
            bytes: include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../assets/fonts/",
                $file
            )),
        }
    };
}

/// Geist Mono — Vercel, OFL 1.1. Latin subset, static instances.
macro_rules! geist_mono {
    ($weight:literal, $file:literal) => {
        BundledFont {
            family: "Geist Mono",
            weight: $weight,
            bytes: include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../assets/fonts/",
                $file
            )),
        }
    };
}

/// ADR-36 families beyond Geist — one macro per family name. All faces are
/// SIL OFL 1.1 latin subsets (fontsource static instances).
macro_rules! face {
    ($family:literal, $weight:literal, $file:literal) => {
        BundledFont {
            family: $family,
            weight: $weight,
            bytes: include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../assets/fonts/",
                $file
            )),
        }
    };
}

/// Every compiled-in face, in registration order (sans before mono keeps
/// family resolution stable regardless of CSS order).
#[must_use]
pub fn bundled() -> &'static [BundledFont] {
    &[
        geist!(400, "Geist-400.woff2"),
        geist!(500, "Geist-500.woff2"),
        geist!(600, "Geist-600.woff2"),
        geist!(700, "Geist-700.woff2"),
        geist_mono!(400, "GeistMono-400.woff2"),
        geist_mono!(500, "GeistMono-500.woff2"),
        geist_mono!(600, "GeistMono-600.woff2"),
        // ADR-36 packs: Inter (+JetBrains Mono), IBM Plex (Sans+Mono),
        // Space Grotesk (+Space Mono), JetBrains Mono as a sans voice.
        face!("Inter", 400, "Inter-400.woff2"),
        face!("Inter", 500, "Inter-500.woff2"),
        face!("Inter", 600, "Inter-600.woff2"),
        face!("Inter", 700, "Inter-700.woff2"),
        face!("JetBrains Mono", 400, "JetBrainsMono-400.woff2"),
        face!("JetBrains Mono", 500, "JetBrainsMono-500.woff2"),
        face!("JetBrains Mono", 600, "JetBrainsMono-600.woff2"),
        face!("JetBrains Mono", 700, "JetBrainsMono-700.woff2"),
        face!("IBM Plex Sans", 400, "IBMPlexSans-400.woff2"),
        face!("IBM Plex Sans", 500, "IBMPlexSans-500.woff2"),
        face!("IBM Plex Sans", 600, "IBMPlexSans-600.woff2"),
        face!("IBM Plex Sans", 700, "IBMPlexSans-700.woff2"),
        face!("IBM Plex Mono", 400, "IBMPlexMono-400.woff2"),
        face!("IBM Plex Mono", 500, "IBMPlexMono-500.woff2"),
        face!("IBM Plex Mono", 600, "IBMPlexMono-600.woff2"),
        face!("Space Grotesk", 400, "SpaceGrotesk-400.woff2"),
        face!("Space Grotesk", 500, "SpaceGrotesk-500.woff2"),
        face!("Space Grotesk", 600, "SpaceGrotesk-600.woff2"),
        face!("Space Grotesk", 700, "SpaceGrotesk-700.woff2"),
        face!("Space Mono", 400, "SpaceMono-400.woff2"),
        face!("Space Mono", 700, "SpaceMono-700.woff2"),
    ]
}

/// Registers every bundled face on a renderer.
///
/// Returns the number of faces the engine accepted (a decode failure is a
/// build/packaging bug, so callers log rather than fail the process — but
/// tests assert the full count).
pub fn register_all(renderer: &mut Renderer) -> usize {
    bundled()
        .iter()
        .filter(|font| renderer.load_font(font.bytes.to_vec()).is_ok())
        .count()
}

/// Registers the host `DejaVu` when present, as a *symbol fallback* after the
/// bundled faces (templates fall back to `'DejaVu Sans'` for ★, ↓ and
/// friends). Returns the number of files loaded.
pub fn register_host_fallback(renderer: &mut Renderer) -> usize {
    const CANDIDATES: [&str; 3] = [
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        // Mono face so the mono token chain can resolve symbols (★, ↓)
        // that Geist's latin subsets don't carry.
        "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
    ];
    CANDIDATES
        .iter()
        .filter_map(|path| std::fs::read(path).ok())
        .filter(|bytes| renderer.load_font(bytes.clone()).is_ok())
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// TDD: every bundled file is a real WOFF2 (magic `wOF2`) — guards
    /// against a broken download sneaking into the binary.
    #[test]
    fn bundled_fonts_are_valid_woff2() {
        let fonts = bundled();
        assert_eq!(
            fonts.len(),
            28,
            "four Geist + three Geist Mono + the ADR-36 families (21 faces)"
        );
        for font in fonts {
            assert_eq!(
                &font.bytes[..4],
                b"wOF2",
                "{}/{} has a corrupted magic header",
                font.family,
                font.weight
            );
        }
    }

    /// TDD (ADR-36): every family a bundled font pack references is
    /// physically present in the binary with its expected weights — a
    /// pack name that resolves to a missing face would silently fall back
    /// to `DejaVu` and break determinism.
    #[test]
    fn every_pack_family_is_bundled() {
        let families: std::collections::BTreeMap<&str, Vec<u16>> =
            bundled()
                .iter()
                .fold(std::collections::BTreeMap::new(), |mut acc, f| {
                    acc.entry(f.family).or_default().push(f.weight);
                    acc
                });
        for (family, weights) in [
            ("Geist", vec![400, 500, 600, 700]),
            ("Geist Mono", vec![400, 500, 600]),
            ("Inter", vec![400, 500, 600, 700]),
            ("JetBrains Mono", vec![400, 500, 600, 700]),
            ("IBM Plex Sans", vec![400, 500, 600, 700]),
            ("IBM Plex Mono", vec![400, 500, 600]),
            ("Space Grotesk", vec![400, 500, 600, 700]),
            ("Space Mono", vec![400, 700]),
        ] {
            assert_eq!(
                families.get(family).map(Vec::as_slice),
                Some(weights.as_slice()),
                "{family} missing or carrying the wrong weights"
            );
        }
    }

    /// TDD: the engine accepts every compiled-in face — packaging + decoder
    /// contract in one assert (host-independent, no system fonts involved).
    #[test]
    fn register_all_accepts_every_face() {
        let mut renderer = Renderer::new();
        assert_eq!(register_all(&mut renderer), bundled().len());
    }

    /// TDD: the host fallback stays optional (graceful skip policy) and
    /// never disturbs the bundled faces.
    #[test]
    fn host_fallback_is_optional() {
        let mut renderer = Renderer::new();
        let loaded = register_host_fallback(&mut renderer);
        assert!(loaded <= 3);
    }
}
