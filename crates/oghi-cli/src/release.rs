//! `oghi release <tag>` (M6, SPEC §10) — the **Release Kit**: one command
//! renders the whole announcement bundle from the project's data.
//!
//! Bundle (all files under `oghi-output/release-<tag>/`):
//! 1. `og.png` — release-notes card 1200×630 (OG),
//! 2. `banner.webp` + `banner-poster.png` + `banner.gif` — README banner
//!    1280×320, animated + poster + GIF fallback,
//! 3. `x.png` 1600×900, `linkedin.png` 1200×627, `reddit.png` 1080×1080,
//! 4. `snippets.md` — README Markdown/HTML + meta tags,
//! 5. `--announce` adds `announce.txt` (X plus `LinkedIn` post drafts).
//!
//! Data priority: `[project.latest_release]` in `oghi.toml` filled with the
//! CLI tag when absent; `--live` refreshes the release from GitHub first.

use oghi_core::{BrandKit, Release, RenderSpec, Theme};
use oghi_render::{RenderRequest, Renderer};
use std::fmt::Write as _;

use crate::load_fallback_font;

/// One render of the bundle.
struct BundleItem {
    file: &'static str,
    template: &'static str,
    preset: oghi_core::DimensionPreset,
    format: &'static str,
    animation: Option<&'static str>,
}

/// The SPEC §10 bundle layout (order = generation order).
const BUNDLE: [BundleItem; 6] = [
    BundleItem {
        file: "og.png",
        template: "release-notes",
        preset: oghi_core::DimensionPreset::Og,
        format: "png",
        animation: None,
    },
    BundleItem {
        file: "banner.webp",
        template: "profile-banner",
        preset: oghi_core::DimensionPreset::Readme,
        format: "webp",
        animation: Some("entrance-rise"),
    },
    BundleItem {
        file: "banner.gif",
        template: "profile-banner",
        preset: oghi_core::DimensionPreset::Readme,
        format: "gif",
        animation: Some("entrance-rise"),
    },
    BundleItem {
        file: "x.png",
        template: "release-notes",
        preset: oghi_core::DimensionPreset::X,
        format: "png",
        animation: None,
    },
    BundleItem {
        file: "linkedin.png",
        template: "release-notes",
        preset: oghi_core::DimensionPreset::Linkedin,
        format: "png",
        animation: None,
    },
    BundleItem {
        file: "reddit.png",
        // Square lives on repo-classic (release-notes has no square preset).
        template: "repo-classic",
        preset: oghi_core::DimensionPreset::Square,
        format: "png",
        animation: None,
    },
];

/// Merges the CLI tag into the project data (config release wins for
/// highlights/title; the CLI tag wins for the tag name).
#[must_use]
pub fn release_project(mut project: oghi_core::ProjectData, tag: &str) -> oghi_core::ProjectData {
    let release = project.latest_release.get_or_insert_with(Release::default);
    release.tag.clone_from(&tag.to_owned());
    if release.title.is_none() {
        release.title = Some(format!("Release {tag}"));
    }
    project
        .version
        .get_or_insert_with(|| tag.trim_start_matches('v').to_owned());
    project
}

/// Builds the snippets document (README + meta tags, SPEC §10 item 4).
#[must_use]
pub fn build_snippets(project: &oghi_core::ProjectData, tag: &str) -> String {
    let name = &project.name;
    format!(
        r#"# Release Kit — {name} {tag}

## README (Markdown)

```markdown
![{name} {tag}](.oghi/banner.webp)
```

## README (HTML, dark/light aware)

```html
<picture>
  <source media="(prefers-color-scheme: dark)"
          srcset=".oghi/banner.webp">
  <img src=".oghi/banner-poster.png" alt="{name} {tag}">
</picture>
```

## Social meta tags

```html
<meta property="og:title" content="{name} {tag}">
<meta property="og:image" content="og.png">
<meta name="twitter:card" content="summary_large_image">
<meta name="twitter:image" content="x.png">
```

## Files

| File | Purpose |
|---|---|
| og.png | Open Graph card 1200×630 |
| banner.webp | Animated README banner (GitHub renders WebP) |
| banner.gif | GIF fallback |
| banner-poster.png | Static poster (first frame) |
| x.png | X/Twitter 1600×900 |
| linkedin.png | LinkedIn 1200×627 |
| reddit.png | Square 1080×1080 |
"#
    )
}

/// Builds the announcement drafts (`--announce`, SPEC §10 item 4).
#[must_use]
pub fn build_announce(project: &oghi_core::ProjectData, tag: &str) -> String {
    let name = &project.name;
    let highlights = project
        .latest_release
        .as_ref()
        .map(|release| release.highlights.clone())
        .unwrap_or_default();
    let mut text = String::new();
    let _ = write!(text, "=== X / Twitter ===\n\n{name} {tag} is out 🚀\n\n");
    if highlights.is_empty() {
        text.push_str("Fresh release, fresh cards — details in the changelog.\n");
    } else {
        for highlight in &highlights {
            let _ = writeln!(text, "• {highlight}");
        }
    }
    text.push_str("\n#opensource #release\n\n=== LinkedIn ===\n\n");
    let _ = write!(text, "{name} {tag} just shipped. Highlights:\n\n");
    if highlights.is_empty() {
        text.push_str("- refreshed release assets generated with oghi\n");
    } else {
        for highlight in &highlights {
            let _ = writeln!(text, "- {highlight}");
        }
    }
    text.push_str(
        "\nEvery social card above was generated automatically — set it up once, up to date forever.\n",
    );
    text
}

/// Renders the bundle. Returns the written file paths (relative).
///
/// # Errors
/// Config/template/render errors propagate ([`oghi_core::CoreError`]).
pub fn render_bundle(
    project: &oghi_core::ProjectData,
    tag: &str,
    brand: &BrandKit,
    out_dir: &std::path::Path,
) -> oghi_core::Result<Vec<String>> {
    let mut renderer = Renderer::new();
    load_fallback_font(&mut renderer);

    std::fs::create_dir_all(out_dir)
        .map_err(|err| oghi_core::CoreError::Io(format!("{}: {err}", out_dir.display())))?;

    let mut written = Vec::with_capacity(BUNDLE.len() + 3);
    for item in &BUNDLE {
        let mut format = oghi_core::OutputFormat::from_extension(item.format)?;
        let animation = item
            .animation
            .map(oghi_core::AnimationPreset::parse)
            .transpose()?;
        // `--animation` implies animated output (same upgrade as the CLI:
        // static webp → animated webp; gif/apng stay).
        if animation.is_some() && !format.is_animated() {
            format = oghi_core::OutputFormat::Animated(oghi_core::AnimationFormat::AnimatedWebp);
        }
        let spec = RenderSpec {
            template_id: item.template.to_owned(),
            theme: Theme::Dark,
            format,
            preset: Some(item.preset),
            custom_dimensions: None,
            animation,
            palette_overrides: std::collections::BTreeMap::new(),
        };
        let request = RenderRequest {
            spec: &spec,
            project,
            brand,
            prefers_dark: false,
            watermark: false, // paid-tier surface (Maker+), per SPEC §6.8
            gif_fps: None,
        };
        let output = renderer.render(&request)?;
        let path = out_dir.join(item.file);
        std::fs::write(&path, &output.bytes)
            .map_err(|err| oghi_core::CoreError::Io(format!("{}: {err}", path.display())))?;
        written.push(item.file.to_owned());
        if let Some(poster) = &output.poster {
            let poster_name = format!(
                "{}-poster.png",
                item.file
                    .rsplit_once('.')
                    .map_or("poster", |(stem, _)| stem)
            );
            let poster_path = out_dir.join(&poster_name);
            std::fs::write(&poster_path, poster).map_err(|err| {
                oghi_core::CoreError::Io(format!("{}: {err}", poster_path.display()))
            })?;
            if !written.iter().any(|w| w == &poster_name) {
                written.push(poster_name);
            }
        }
    }

    let snippets = build_snippets(project, tag);
    std::fs::write(out_dir.join("snippets.md"), snippets)
        .map_err(|err| oghi_core::CoreError::Io(err.to_string()))?;
    written.push("snippets.md".to_owned());
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn sample() -> oghi_core::ProjectData {
        let mut project = oghi_core::ProjectData::new("acme");
        project.description = Some("Toolkit".to_owned());
        project.latest_release = Some(Release {
            tag: "v0.1.0".to_owned(),
            published_at: None,
            title: None,
            highlights: vec!["SVG output".to_owned(), "Faster renders".to_owned()],
        });
        project
    }

    /// TDD: the CLI tag wins; title/version fall back sensibly.
    #[test]
    fn release_project_merges_tag() {
        let project = release_project(sample(), "v2.0.0");
        let release = project.latest_release.expect("release");
        assert_eq!(release.tag, "v2.0.0");
        assert_eq!(release.title.as_deref(), Some("Release v2.0.0"));
        assert_eq!(release.highlights.len(), 2, "config highlights kept");
        assert_eq!(project.version.as_deref(), Some("2.0.0"), "v stripped");

        // A project without any release gets the full slot.
        let bare = release_project(oghi_core::ProjectData::new("bare"), "v0.2.0");
        assert_eq!(bare.latest_release.expect("slot").tag, "v0.2.0");
    }

    /// TDD: snippets carry README + meta tags + file map.
    #[test]
    fn snippets_are_complete() {
        let snippets = build_snippets(&sample(), "v2.0.0");
        assert!(snippets.contains("![acme v2.0.0](.oghi/banner.webp)"));
        assert!(snippets.contains("og:image"));
        assert!(snippets.contains("| og.png |"));
        assert!(snippets.contains("banner-poster.png"));
    }

    /// TDD: announce drafts carry highlights for both networks.
    #[test]
    fn announce_carries_highlights() {
        let text = build_announce(&sample(), "v2.0.0");
        assert!(text.contains("acme v2.0.0 is out"));
        assert!(text.contains("- SVG output"));
        assert!(text.contains("=== LinkedIn ==="));
    }

    /// TDD: the bundle writes every SPEC §10 file with plausible sizes and
    /// the poster + GIF fallback.
    #[test]
    fn bundle_writes_all_files() {
        let tag = "v2.0.0";
        let project = release_project(sample(), tag);
        let dir = std::env::temp_dir().join(format!("oghi-release-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let written = render_bundle(&project, tag, &BrandKit::default(), &dir).expect("bundle");
        for expected in [
            "og.png",
            "banner.webp",
            "banner.gif",
            "banner-poster.png",
            "x.png",
            "linkedin.png",
            "reddit.png",
            "snippets.md",
        ] {
            assert!(written.iter().any(|w| w == expected), "missing {expected}");
            let path = dir.join(expected);
            let size = std::fs::metadata(&path).expect("file exists").len();
            assert!(size > 200, "{expected} suspiciously small ({size} B)");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
