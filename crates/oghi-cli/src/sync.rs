//! `oghi sync` (M6, P0-13) — the engine behind the **oghi-sync GitHub
//! Action**: keeps the repository's committed card assets in sync with the
//! project data, so the social preview never goes stale.
//!
//! Three modes:
//! - default: renders `.github/social-preview.png` + `.oghi/readme-banner.webp`
//!   (+ poster + GIF fallback) from `oghi.toml`,
//! - `--check`: CI drift guard — renders to a temp dir and compares;
//!   exits 1 listing stale files (action users flip the job red),
//! - `--commit`: commits the changed outputs (Action context, bot identity).
//!
//! The paths are GitHub conventions: the social preview must be committed
//! (GitHub has no upload API — SPEC §14) and `.oghi/` holds README assets.

use oghi_core::{BrandKit, CoreError, Result};
use oghi_render::{RenderRequest, Renderer};
use std::fmt::Write as _;

use crate::load_fallback_font;

/// Committed asset the sync produces/compares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncAsset {
    /// Repo-relative path (`.github/social-preview.png`).
    pub path: &'static str,
    /// Template id used for this asset.
    pub template: &'static str,
    /// Dimensions preset.
    pub preset: oghi_core::DimensionPreset,
    /// Output extension.
    pub format: &'static str,
    /// Animation preset (`None` = static — the social preview must stay static).
    pub animation: Option<&'static str>,
}

/// The committed-asset contract of the Action (SPEC P0-13).
pub const SYNC_ASSETS: [SyncAsset; 4] = [
    SyncAsset {
        path: ".github/social-preview.png",
        template: "repo-classic",
        preset: oghi_core::DimensionPreset::Og,
        format: "png",
        animation: None,
    },
    SyncAsset {
        path: ".oghi/readme-banner.webp",
        template: "profile-banner",
        preset: oghi_core::DimensionPreset::Readme,
        format: "webp",
        animation: Some("entrance-rise"),
    },
    SyncAsset {
        path: ".oghi/readme-banner-poster.png",
        template: "profile-banner",
        preset: oghi_core::DimensionPreset::Readme,
        format: "png",
        animation: None,
    },
    SyncAsset {
        path: ".oghi/readme-banner.gif",
        template: "profile-banner",
        preset: oghi_core::DimensionPreset::Readme,
        format: "gif",
        animation: Some("entrance-rise"),
    },
];

/// Renders one asset to bytes.
///
/// # Errors
/// Template/render failures propagate.
fn render_asset(
    renderer: &mut Renderer,
    project: &oghi_core::ProjectData,
    brand: &BrandKit,
    asset: &SyncAsset,
) -> Result<(Vec<u8>, Option<Vec<u8>>)> {
    let mut format = oghi_core::OutputFormat::from_extension(asset.format)?;
    let animation = asset
        .animation
        .map(oghi_core::AnimationPreset::parse)
        .transpose()?;
    // Animated assets upgrade their container (static webp → animated webp;
    // gif/apng stay) — same rule as the CLI and the live URLs.
    if animation.is_some() && !format.is_animated() {
        format = oghi_core::OutputFormat::Animated(oghi_core::AnimationFormat::AnimatedWebp);
    }
    let spec = oghi_core::RenderSpec {
        template_id: asset.template.to_owned(),
        theme: oghi_core::Theme::Dark,
        format,
        preset: Some(asset.preset),
        custom_dimensions: None,
        animation,
        palette_overrides: std::collections::BTreeMap::new(),
    };
    let request = RenderRequest {
        spec: &spec,
        project,
        brand,
        prefers_dark: false,
        watermark: false, // committed assets are the owner's own copy
        gif_fps: None,
    };
    let output = renderer.render(&request)?;
    Ok((output.bytes, output.poster))
}

/// What `--check`/default mode observed per asset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetState {
    /// File matches the fresh render.
    UpToDate,
    /// File missing or byte-different (default mode rewrites it).
    Stale,
}

/// Sync core (pure-ish: renders, compares, writes under `root`).
///
/// With `check = true` nothing is written; the returned states report
/// drift. Returns the list of stale-or-written paths.
///
/// # Errors
/// Config/render/I/O errors propagate ([`CoreError`]).
pub fn sync_assets(
    root: &std::path::Path,
    project: &oghi_core::ProjectData,
    brand: &BrandKit,
    check: bool,
) -> Result<Vec<(&'static str, AssetState)>> {
    let mut renderer = Renderer::new();
    load_fallback_font(&mut renderer);

    let mut states = Vec::with_capacity(SYNC_ASSETS.len());
    for asset in &SYNC_ASSETS {
        let (bytes, poster) = render_asset(&mut renderer, project, brand, asset)?;
        let path = root.join(asset.path);
        let existing = std::fs::read(&path).ok();
        let up_to_date = existing.as_deref() == Some(bytes.as_slice());
        if up_to_date {
            states.push((asset.path, AssetState::UpToDate));
            continue;
        }
        if !check {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|err| CoreError::Io(format!("{}: {err}", parent.display())))?;
            }
            std::fs::write(&path, &bytes)
                .map_err(|err| CoreError::Io(format!("{}: {err}", path.display())))?;
            // Poster is a by-product of the animated banner render.
            if let (Some(poster), Some((_stem, poster_path))) = (poster, poster_target(asset.path))
            {
                let poster_path = root.join(poster_path);
                if std::fs::read(&poster_path).ok().as_deref() != Some(poster.as_slice()) {
                    std::fs::write(&poster_path, poster).map_err(|err| {
                        CoreError::Io(format!("{}: {err}", poster_path.display()))
                    })?;
                }
            }
        }
        states.push((asset.path, AssetState::Stale));
    }
    Ok(states)
}

/// Maps the banner asset to its committed poster twin (`None` for assets
/// that have no poster sibling).
#[must_use]
fn poster_target(path: &str) -> Option<(&'static str, &'static str)> {
    match path {
        ".oghi/readme-banner.webp" => Some(("readme-banner", ".oghi/readme-banner-poster.png")),
        _ => None,
    }
}

/// Formats the human summary; `changed` drives the exit code.
#[must_use]
pub fn format_summary(states: &[(&'static str, AssetState)]) -> String {
    let mut text = String::new();
    for (path, state) in states {
        let mark = if *state == AssetState::UpToDate {
            "ok  "
        } else {
            "SYNC"
        };
        let _ = writeln!(text, "  [{mark}] {path}");
    }
    let stale = states
        .iter()
        .filter(|(_, state)| *state != AssetState::UpToDate)
        .count();
    if stale == 0 {
        text.push_str("all assets up to date\n");
    } else {
        let _ = writeln!(text, "{stale} asset(s) need sync");
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn project() -> oghi_core::ProjectData {
        let mut project = oghi_core::ProjectData::new("acme");
        project.description = Some("Toolkit".to_owned());
        project
    }

    /// TDD: a fresh checkout gets every asset written; a re-run is a
    /// no-op (idempotence is what makes the Action safe).
    #[test]
    fn sync_writes_then_converges() {
        let dir = std::env::temp_dir().join(format!("oghi-sync-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("root");

        let first = sync_assets(&dir, &project(), &BrandKit::default(), false).expect("sync");
        assert_eq!(first.len(), SYNC_ASSETS.len());
        // The poster may already be UpToDate here: it is also written as the
        // animated banner's render by-product. What matters: all on disk.
        for asset in &SYNC_ASSETS {
            let size = std::fs::metadata(dir.join(asset.path))
                .expect("written")
                .len();
            assert!(size > 200, "{} suspiciously small", asset.path);
        }
        // Poster twin exists.
        assert!(dir.join(".oghi/readme-banner-poster.png").exists());

        let second = sync_assets(&dir, &project(), &BrandKit::default(), false).expect("re-sync");
        assert!(
            second
                .iter()
                .all(|(_, state)| *state == AssetState::UpToDate),
            "second run must converge: {second:?}"
        );

        // --check on a converged tree reports zero drift (exit 0).
        let check = sync_assets(&dir, &project(), &BrandKit::default(), true).expect("check");
        assert!(
            check
                .iter()
                .all(|(_, state)| *state == AssetState::UpToDate)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// TDD: --check never writes and flags drift when data changed.
    #[test]
    fn check_detects_drift_without_writing() {
        let dir = std::env::temp_dir().join(format!("oghi-sync-chk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("root");
        sync_assets(&dir, &project(), &BrandKit::default(), false).expect("seed");

        let mut changed = project();
        changed.description = Some("New positioning".to_owned());
        let before = std::fs::read(dir.join(".github/social-preview.png")).expect("seeded");
        let states = sync_assets(&dir, &changed, &BrandKit::default(), true).expect("check");
        assert!(
            states.iter().any(|(_, state)| *state == AssetState::Stale),
            "drift must be reported: {states:?}"
        );
        let after =
            std::fs::read(dir.join(".github/social-preview.png")).expect("check is read-only");
        assert_eq!(before, after, "--check must not write");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// TDD: the summary is actionable in CI logs.
    #[test]
    fn summary_is_actionable() {
        let states = vec![
            (".github/social-preview.png", AssetState::UpToDate),
            (".oghi/readme-banner.webp", AssetState::Stale),
        ];
        let text = format_summary(&states);
        assert!(text.contains("[SYNC] .oghi/readme-banner.webp"));
        assert!(text.contains("1 asset(s) need sync"));

        let clean = format_summary(&[(".github/social-preview.png", AssetState::UpToDate)]);
        assert!(clean.contains("all assets up to date"));
    }
}
