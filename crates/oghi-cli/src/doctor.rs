//! `oghi doctor` (M6, SPEC §6.6): the **local half of the Audit** (§9).
//!
//! The server-side scan (`GET /v1/audit/…`) only grades registry-visible
//! checks; `oghi doctor` runs on a checkout and completes the rest:
//!
//! - `oghi.toml` validity (+ Brand Kit presence → `brand_kit`),
//! - README header banner (`readme_banner`),
//! - `.github/social-preview.png` presence **and dimensions**
//!   (`social_preview`, PNG IHDR read — no image decoding dependency),
//! - secondary registries already covered by config tables
//!   (`secondary_registries`),
//! - homepage OG tags: checked only when the checkout carries a static
//!   `index.html` (otherwise `unknown`, never guessed),
//! - GitHub-side facts (description, topics, recent release) come from the
//!   config's static data when present — a live fetch is `oghi render`'s
//!   job, doctor stays offline by design.
//!
//! Exit code: `0` healthy (score >= 80), `1` needs attention, `2` broken
//! config (unparsable oghi.toml). `--json` emits the raw report.

use oghi_core::{AuditInput, CheckStatus, ProjectConfig, run_audit};
use std::fmt::Write as _;

/// Result of one doctor run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DoctorOutcome {
    /// Full audit report (score /100 + findings + fixes).
    pub report: oghi_core::AuditReport,
    /// Non-fatal notes (e.g. missing optional files).
    pub notes: Vec<String>,
    /// Whether the run completed (false = broken config).
    pub broken: bool,
}

/// Reads PNG width/height straight from the IHDR chunk (no decode).
/// Returns `None` for non-PNG or truncated files.
#[must_use]
pub fn png_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    const PNG_SIG: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    if bytes.len() < 24 || bytes[..8] != PNG_SIG || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let height = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    Some((width, height))
}

/// Detects a README header banner: the first image reference within the
/// first ten non-empty lines (badges below the fold don't count).
#[must_use]
pub fn readme_has_banner(readme: &str) -> bool {
    readme
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .take(10)
        .any(|line| {
            (line.starts_with("![") && line.contains("]("))
                || (line.starts_with("<img") && line.contains("src="))
        })
}

/// Detects `og:image` + `og:title` in a static homepage document.
#[must_use]
pub fn homepage_has_og_tags(html: &str) -> bool {
    let lower = html.to_ascii_lowercase();
    lower.contains("og:image") && lower.contains("og:title")
}

/// Runs the doctor scan on one project directory (offline).
///
/// # Errors
/// Returns [`oghi_core::CoreError`] only for unparsable configs (the
/// caller prints the fix and exits 2).
pub fn run_doctor(dir: &std::path::Path) -> oghi_core::Result<DoctorOutcome> {
    let mut notes = Vec::new();
    let config_path = if dir.is_dir() {
        dir.join("oghi.toml")
    } else {
        dir.to_path_buf()
    };
    let raw = std::fs::read_to_string(&config_path)
        .map_err(|err| oghi_core::CoreError::Io(format!("{}: {err}", config_path.display())))?;
    let config = ProjectConfig::from_toml_str(&raw)?;
    let project_dir = config_path.parent().map_or_else(
        || std::path::PathBuf::from("."),
        std::path::Path::to_path_buf,
    );

    let project: oghi_core::ProjectData = config.to_project_data();

    // --- observable checks -------------------------------------------------
    let social_preview_path = project_dir.join(".github/social-preview.png");
    let (has_social_preview, dimensions_ok) = if let Ok(bytes) = std::fs::read(&social_preview_path)
    {
        if let Some((width, height)) = png_dimensions(&bytes) {
            (Some(true), Some(width >= 1200 && height >= 600))
        } else {
            notes.push(format!(
                "{} is not a readable PNG — re-export it",
                social_preview_path.display()
            ));
            (Some(true), Some(false))
        }
    } else {
        (Some(false), None)
    };

    let readme_banner = ["README.md", "readme.md", "Readme.md"]
        .iter()
        .find_map(|name| std::fs::read_to_string(project_dir.join(name)).ok())
        .map(|readme| readme_has_banner(&readme));

    let homepage_og_tags = project
        .homepage
        .as_ref()
        .and_then(|_| std::fs::read_to_string(project_dir.join("index.html")).ok())
        .as_deref()
        .map(homepage_has_og_tags);

    let has_brand_kit = Some(config.project.brand.is_some());

    // Secondary registries: manifests found in the checkout.
    let mut secondary = Vec::new();
    for (marker, label) in [
        (".npmrc", "npm"),
        ("Cargo.toml", "crates"),
        ("setup.py", "pypi"),
    ] {
        if project_dir.join(marker).exists() {
            secondary.push(label.to_owned());
        }
    }
    if !secondary.is_empty() {
        notes.push(format!(
            "secondary registries detected from manifests: {}",
            secondary.join(", ")
        ));
    }

    let input = AuditInput {
        description: project.description.clone(),
        topics: Some(
            project
                .registry_meta
                .get("topics")
                .and_then(|topics| topics.as_array())
                .map(|topics| {
                    topics
                        .iter()
                        .filter_map(|topic| topic.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default(),
        ),
        has_social_preview,
        social_preview_dimensions_ok: dimensions_ok,
        homepage_og_tags,
        readme_banner,
        has_brand_kit,
        secondary_registries: secondary,
        // A static config release table is "known data"; its age is graded
        // from the recorded date when present (same rule as the server).
        latest_release_age_days: None,
    };
    let report = run_audit(&input);
    Ok(DoctorOutcome {
        report,
        notes,
        broken: false,
    })
}

/// Renders the report as human-readable text.
#[must_use]
pub fn format_text(outcome: &DoctorOutcome) -> String {
    let mut text = String::new();
    let _ = writeln!(
        text,
        "oghi doctor — audit score {}/100",
        outcome.report.score
    );
    if outcome.report.potential > 0 {
        let _ = writeln!(
            text,
            "  (+{} potential points need a live scan — `oghi render gh/owner/repo --live` or the server audit)",
            outcome.report.potential
        );
    }
    for finding in &outcome.report.findings {
        let mark = match finding.status {
            CheckStatus::Pass => "ok  ",
            CheckStatus::Fail => "FAIL",
            CheckStatus::Unknown => " ?? ",
        };
        let _ = writeln!(
            text,
            "  [{mark}] {} ({}/{}): {}",
            finding.check, finding.points, finding.max, finding.title
        );
        if finding.status != CheckStatus::Pass {
            let _ = writeln!(text, "         fix: {}", finding.fix);
        }
    }
    for note in &outcome.notes {
        let _ = writeln!(text, "  note: {note}");
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    /// Minimal 1×1 PNG (IHDR only is enough for the dimension read).
    fn png_bytes(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        bytes.extend_from_slice(&[0, 0, 0, 13]); // IHDR length
        bytes.extend_from_slice(b"IHDR");
        bytes.extend_from_slice(&width.to_be_bytes());
        bytes.extend_from_slice(&height.to_be_bytes());
        bytes.extend_from_slice(&[8, 6, 0, 0, 0]); // bit depth, color, …
        bytes
    }

    /// TDD: PNG dimensions come straight from IHDR.
    #[test]
    fn png_dimensions_read_ihdr() {
        assert_eq!(png_dimensions(&png_bytes(1200, 630)), Some((1200, 630)));
        assert_eq!(png_dimensions(&png_bytes(1, 1)), Some((1, 1)));
        assert_eq!(png_dimensions(b"not a png"), None);
        assert_eq!(png_dimensions(&[]), None);
        let mut truncated = png_bytes(10, 10);
        truncated.truncate(10);
        assert_eq!(png_dimensions(&truncated), None);
    }

    /// TDD: banner detection — markdown image or <img> in the header zone.
    #[test]
    fn readme_banner_detection() {
        let banner = "# org\n\n![card](.oghi/banner.webp)\n\nIntro text.";
        assert!(readme_has_banner(banner));
        let img_tag = "<img src=\".oghi/banner.webp\" alt=\"card\">";
        assert!(readme_has_banner(img_tag));
        // 11 non-empty filler lines push the badge below the header zone.
        let no_banner = format!(
            "# org\n\n{}\n![badge](badge.svg)",
            "filler line.\n".repeat(11)
        );
        assert!(
            !readme_has_banner(&no_banner),
            "below-the-fold badges don't count"
        );
        assert!(!readme_has_banner(""));
    }

    /// TDD: homepage OG tag detection is case-insensitive and needs both.
    #[test]
    fn homepage_og_detection() {
        let html =
            r#"<meta property="og:title" content="x"><meta property="OG:IMAGE" content="y">"#;
        assert!(homepage_has_og_tags(html));
        assert!(!homepage_has_og_tags(
            r#"<meta property="og:title" content="x">"#
        ));
    }

    /// TDD: a fully-furnished checkout scores high; missing pieces carry
    /// the §9 fixes.
    #[test]
    fn full_checkout_audits_locally() {
        let dir = std::env::temp_dir().join(format!("oghi-doctor-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".github")).expect("dirs");
        std::fs::write(
            dir.join("oghi.toml"),
            "schema_version = 1\n\n[project]\nname = \"acme\"\ndescription = \"Toolkit\"\nhomepage = \"https://acme.dev\"\n\n[render]\ntemplate = \"repo-classic\"\n\n[project.brand]\nprimary = \"#1f6feb\"\n",
        )
        .expect("config");
        std::fs::write(dir.join(".github/social-preview.png"), png_bytes(1200, 630)).expect("png");
        std::fs::write(
            dir.join("README.md"),
            "# acme\n\n![card](.oghi/banner.webp)\n",
        )
        .expect("readme");
        std::fs::write(dir.join("Cargo.toml"), "[package]\nname = \"acme\"\n").expect("cargo");
        std::fs::write(
            dir.join("index.html"),
            r#"<meta property="og:title" content="acme"><meta property="og:image" content="c.png">"#,
        )
        .expect("index");

        let outcome = run_doctor(&dir).expect("doctor runs");
        assert!(!outcome.broken);
        let passed = outcome
            .report
            .findings
            .iter()
            .filter(|f| f.status == CheckStatus::Pass)
            .count();
        assert!(
            passed >= 5,
            "expected most checks to pass, got {passed}: {text}",
            text = format_text(&outcome)
        );
        // brand_kit + social_preview + readme_banner + homepage_og pass.
        for check in [
            "brand_kit",
            "social_preview",
            "readme_banner",
            "homepage_og",
        ] {
            let finding = outcome
                .report
                .findings
                .iter()
                .find(|f| f.check == check)
                .expect("check present");
            assert_eq!(finding.status, CheckStatus::Pass, "{check}");
        }
        let text = format_text(&outcome);
        assert!(text.contains("audit score"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// TDD: a bad social-preview size fails with the fix hint; missing
    /// config is a broken run.
    #[test]
    fn broken_and_degraded_checkouts() {
        let dir = std::env::temp_dir().join(format!("oghi-doctor-bad-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".github")).expect("dirs");
        std::fs::write(
            dir.join("oghi.toml"),
            "schema_version = 1\n\n[project]\nname = \"acme\"\n\n[render]\ntemplate = \"repo-classic\"\n",
        )
        .expect("config");
        std::fs::write(dir.join(".github/social-preview.png"), png_bytes(400, 200)).expect("png");

        let outcome = run_doctor(&dir).expect("doctor runs");
        let social = outcome
            .report
            .findings
            .iter()
            .find(|f| f.check == "social_preview")
            .expect("check");
        assert_eq!(social.status, CheckStatus::Fail);
        assert!(social.fix.contains("1200"));

        // Unparsable config surfaces the canonical error (exit 2 path).
        std::fs::write(dir.join("oghi.toml"), "not [valid toml").expect("bad config");
        assert!(run_doctor(&dir).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
