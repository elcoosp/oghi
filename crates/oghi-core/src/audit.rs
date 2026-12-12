//! `oghi` Audit — the acquisition hook (SPEC §9): scans a project's social
//! presence and produces a **score /100** plus actionable fixes.
//!
//! The engine is **pure**: callers assemble [`AuditInput`] from whatever
//! they can observe (registry stack for the server, repo checkout for
//! `oghi doctor`) and get a deterministic report. Checks a caller cannot
//! observe are reported [`CheckStatus::Unknown`] — they neither earn nor
//! lose points, and the fix text tells the user how to verify manually.

use serde::{Deserialize, Serialize};

/// One check's outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckStatus {
    /// Check passed — full points.
    Pass,
    /// Check failed — zero points, fix available.
    Fail,
    /// The caller could not observe this check (remote audits): excluded
    /// from the earned score and shown as potential points.
    Unknown,
}

/// A single audit finding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    /// Stable check id (`description`, `topics`, `social_preview`, …).
    /// Owned: findings cross the API boundary as JSON.
    pub check: String,
    /// Human title.
    pub title: String,
    /// Points earned (0 for `Unknown`).
    pub points: u16,
    /// Maximum points for this check.
    pub max: u16,
    /// Outcome.
    pub status: CheckStatus,
    /// Actionable fix (SPEC §9: every check has one).
    pub fix: String,
}

/// What a caller observed about one project. Every field is optional:
/// `None` means "not observable by this caller" (→ [`CheckStatus::Unknown`]).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AuditInput {
    /// Repository description.
    pub description: Option<String>,
    /// Repository topics/tags.
    pub topics: Option<Vec<String>>,
    /// `.github/social-preview.png`-style banner present (repo checkout or
    /// contents API).
    pub has_social_preview: Option<bool>,
    /// Social preview image has OG-like dimensions (>= 1200×600).
    pub social_preview_dimensions_ok: Option<bool>,
    /// Homepage OG tags (`og:image` + `og:title` present).
    pub homepage_og_tags: Option<bool>,
    /// README embeds a header banner image.
    pub readme_banner: Option<bool>,
    /// A consistent visual identity was detected (Brand Kit in oghi.toml or
    /// repeated palette across cards).
    pub has_brand_kit: Option<bool>,
    /// Secondary registries already covered (npm/crates/PyPI cards).
    pub secondary_registries: Vec<String>,
    /// Age of the latest release in days (`None` = never released).
    pub latest_release_age_days: Option<u64>,
}

impl AuditInput {
    /// Assembles the registry-visible subset: what a server-side scan can
    /// see from the normalized payload alone.
    #[must_use]
    pub fn from_project(project: &crate::ProjectData) -> Self {
        let topics = project
            .registry_meta
            .get("topics")
            .and_then(|value| value.as_array())
            .map(|topics| {
                topics
                    .iter()
                    .filter_map(|topic| topic.as_str().map(str::to_owned))
                    .collect::<Vec<_>>()
            });
        let release_age = project.latest_release.as_ref().and_then(|release| {
            release.published_at.as_deref().map(|date| {
                // Accepts `YYYY-MM-DD…`; parse the calendar date without a
                // full chrono dependency (days-based arithmetic only).
                days_since_iso_date(date).unwrap_or(u64::MAX)
            })
        });
        Self {
            description: project.description.clone().filter(|d| !d.trim().is_empty()),
            topics,
            latest_release_age_days: release_age,
            ..Self::default()
        }
    }
}

/// Days between an ISO date (`YYYY-MM-DD…`) and `now_days` (days since epoch).
/// Returns `None` on unparsable dates (never fails the audit).
#[must_use]
pub fn days_since_iso_date(date: &str) -> Option<u64> {
    let bytes = date.as_bytes();
    if bytes.len() < 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let year: i64 = date.get(..4)?.parse().ok()?;
    let month: i64 = date.get(5..7)?.parse().ok()?;
    let day: i64 = date.get(8..10)?.parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    // Civil date -> days since epoch (Howard Hinnant's algorithm).
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    u64::try_from(days).ok()
}

/// Points table (SPEC §9). `(check id, max points)`.
pub const CHECK_TABLE: [(&str, u16); 8] = [
    ("description", 10),
    ("topics", 10),
    ("social_preview", 15),
    ("homepage_og", 15),
    ("readme_banner", 15),
    ("brand_kit", 10),
    ("secondary_registries", 15),
    ("recent_release", 10),
];

/// Maximum reachable score (100).
#[must_use]
pub fn max_score() -> u16 {
    CHECK_TABLE.iter().map(|(_, points)| points).sum()
}

/// The full audit report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditReport {
    /// Earned score (unknown checks excluded, 0..=100).
    pub score: u16,
    /// Points still reachable through unknown checks.
    pub potential: u16,
    /// One finding per check, table order (SPEC §9 order).
    pub findings: Vec<Finding>,
}

/// Runs the audit. Deterministic: same input, same report.
#[allow(clippy::too_many_lines)] // one block per SPEC §9 check, kept flat
#[must_use]
pub fn run_audit(input: &AuditInput) -> AuditReport {
    let mut findings = Vec::with_capacity(CHECK_TABLE.len());
    let mut score = 0u16;
    let mut potential = 0u16;

    let mut push =
        |check: &'static str, title: &str, max: u16, outcome: (bool, CheckStatus), fix: String| {
            let (passed, status) = outcome;
            let points = match status {
                CheckStatus::Pass if passed => max,
                _ => 0,
            };
            if status == CheckStatus::Unknown {
                potential += max;
            }
            score += points;
            findings.push(Finding {
                check: check.to_owned(),
                title: title.to_owned(),
                points,
                max,
                status,
                fix,
            });
        };

    // 1. Description (10).
    push(
        "description",
        "Repository description",
        10,
        match &input.description {
            Some(_) => (true, CheckStatus::Pass),
            None => (false, CheckStatus::Fail),
        },
        "Set a one-line description on GitHub (About ⚙) — it feeds every social card.".to_owned(),
    );

    // 2. Topics (10): at least 3.
    push(
        "topics",
        "Topics (>= 3)",
        10,
        match input.topics.as_deref() {
            Some(topics) if topics.len() >= 3 => (true, CheckStatus::Pass),
            Some(_) => (false, CheckStatus::Fail),
            None => (false, CheckStatus::Unknown),
        },
        "Add at least 3 topics on GitHub — suggested from the primary language and ecosystem."
            .to_owned(),
    );

    // 3. Social preview (15): present + OG dimensions.
    push(
        "social_preview",
        "Social preview image",
        15,
        match (input.has_social_preview, input.social_preview_dimensions_ok) {
            (Some(true), Some(true)) => (true, CheckStatus::Pass),
            (Some(_), _) => (false, CheckStatus::Fail),
            (None, _) => (false, CheckStatus::Unknown),
        },
        "Upload a 1200×630 `.github/social-preview.png` — or let the oghi Action commit one for you.".to_owned(),
    );

    // 4. Homepage OG tags (15).
    push(
        "homepage_og",
        "Homepage OG tags",
        15,
        match input.homepage_og_tags {
            Some(true) => (true, CheckStatus::Pass),
            Some(false) => (false, CheckStatus::Fail),
            None => (false, CheckStatus::Unknown),
        },
        "Add og:image and og:title to the homepage — the oghi blog template ships them.".to_owned(),
    );

    // 5. README banner (15).
    push(
        "readme_banner",
        "README banner",
        15,
        match input.readme_banner {
            Some(true) => (true, CheckStatus::Pass),
            Some(false) => (false, CheckStatus::Fail),
            None => (false, CheckStatus::Unknown),
        },
        "Add an animated oghi card to the README header — snippet included on the permalink page."
            .to_owned(),
    );

    // 6. Brand kit (10).
    push(
        "brand_kit",
        "Consistent visual identity",
        10,
        match input.has_brand_kit {
            Some(true) => (true, CheckStatus::Pass),
            Some(false) => (false, CheckStatus::Fail),
            None => (false, CheckStatus::Unknown),
        },
        "Define a Brand Kit (palette + font) so every card matches your identity.".to_owned(),
    );

    // 7. Secondary registries (15): any of npm/crates/pypi covered.
    push(
        "secondary_registries",
        "Secondary registries",
        15,
        if input.secondary_registries.is_empty() {
            (false, CheckStatus::Fail)
        } else {
            (true, CheckStatus::Pass)
        },
        "Publish the package card for npm/crates.io/PyPI — one card serves every registry."
            .to_owned(),
    );

    // 8. Recent release (10): < 90 days.
    push(
        "recent_release",
        "Release in the last 90 days",
        10,
        match input.latest_release_age_days {
            Some(age) if age < 90 => (true, CheckStatus::Pass),
            Some(_) | None => (false, CheckStatus::Fail),
        },
        "Tag a release — fresh releases keep cards and changelogs alive.".to_owned(),
    );

    AuditReport {
        score,
        potential,
        findings,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    /// TDD: the table sums to exactly 100 (SPEC §9 contract).
    #[test]
    fn check_table_sums_to_100() {
        assert_eq!(max_score(), 100);
    }

    /// TDD: a perfect input scores 100 with every check passing.
    #[test]
    fn perfect_input_scores_100() {
        let report = run_audit(&AuditInput {
            description: Some("Fast".to_owned()),
            topics: Some(vec!["rust".to_owned(), "cli".to_owned(), "web".to_owned()]),
            has_social_preview: Some(true),
            social_preview_dimensions_ok: Some(true),
            homepage_og_tags: Some(true),
            readme_banner: Some(true),
            has_brand_kit: Some(true),
            secondary_registries: vec!["npm".to_owned()],
            latest_release_age_days: Some(3),
        });
        assert_eq!(report.score, 100);
        assert_eq!(report.potential, 0);
        assert!(
            report
                .findings
                .iter()
                .all(|f| f.status == CheckStatus::Pass)
        );
    }

    /// TDD: an empty input fails everything observable and marks the rest
    /// unknown; earned + potential + failed = 100.
    #[test]
    fn empty_input_reports_unknowns() {
        let report = run_audit(&AuditInput {
            secondary_registries: vec![],
            ..AuditInput::default()
        });
        // Observable failures: description, secondary_registries, recent_release.
        assert_eq!(
            report
                .findings
                .iter()
                .filter(|f| f.status == CheckStatus::Fail)
                .count(),
            3
        );
        // Not observable remotely: topics, social_preview, homepage_og,
        // readme_banner, brand_kit.
        assert_eq!(
            report
                .findings
                .iter()
                .filter(|f| f.status == CheckStatus::Unknown)
                .count(),
            5
        );
        // Failed points: description 10 + secondary 15 + release 10.
        let failed_points: u16 = report
            .findings
            .iter()
            .filter(|f| f.status == CheckStatus::Fail)
            .map(|f| f.max)
            .sum();
        assert_eq!(report.score + report.potential + failed_points, 100);
    }

    /// TDD: a registry-derived input (no topics key, stale release) scores
    /// deterministically and carries fixes for every failure.
    #[test]
    fn registry_derived_audit_is_deterministic() {
        let project = crate::ProjectData {
            name: "acme".to_owned(),
            description: Some("Does things".to_owned()),
            latest_release: Some(crate::Release {
                tag: "v1.0.0".to_owned(),
                published_at: Some("2026-01-01".to_owned()),
                title: None,
                highlights: vec![],
            }),
            ..crate::ProjectData::new("acme")
        };
        let input = AuditInput::from_project(&project);
        let report = run_audit(&input);
        // description passes; release age = 2026-01-01 -> Oct 2026 > 90d fails.
        let description = report
            .findings
            .iter()
            .find(|f| f.check == "description")
            .unwrap();
        assert_eq!(description.status, CheckStatus::Pass);
        let release = report
            .findings
            .iter()
            .find(|f| f.check == "recent_release")
            .unwrap();
        assert_eq!(release.status, CheckStatus::Fail);
        assert!(release.fix.contains("Tag a release"));
        // Score is stable across runs.
        assert_eq!(report, run_audit(&input));
    }

    /// TDD: date arithmetic is civil-calendar exact.
    #[test]
    fn days_since_iso_date_matches_calendar() {
        // 2026-01-01 is 20454 days after 1970-01-01.
        assert_eq!(days_since_iso_date("2026-01-01"), Some(20454));
        assert_eq!(days_since_iso_date("1970-01-01"), Some(0));
        assert_eq!(days_since_iso_date("2024-02-29"), Some(19782), "leap day");
        assert_eq!(days_since_iso_date("2026-13-01"), None);
        assert_eq!(days_since_iso_date("garbage"), None);
        assert_eq!(days_since_iso_date("2026-1-1"), None, "zero-padded only");
    }

    /// TDD: the topics boundary is exactly 3.
    #[test]
    fn topics_boundary_is_three() {
        let two = run_audit(&AuditInput {
            topics: Some(vec!["a".to_owned(), "b".to_owned()]),
            ..AuditInput::default()
        });
        assert_eq!(
            two.findings
                .iter()
                .find(|f| f.check == "topics")
                .unwrap()
                .status,
            CheckStatus::Fail
        );
        let three = run_audit(&AuditInput {
            topics: Some(vec!["a".to_owned(), "b".to_owned(), "c".to_owned()]),
            ..AuditInput::default()
        });
        assert_eq!(
            three
                .findings
                .iter()
                .find(|f| f.check == "topics")
                .unwrap()
                .status,
            CheckStatus::Pass
        );
    }

    /// TDD: a bad social-preview size fails with the Action fix hint.
    #[test]
    fn wrong_social_preview_size_fails() {
        let report = run_audit(&AuditInput {
            has_social_preview: Some(true),
            social_preview_dimensions_ok: Some(false),
            ..AuditInput::default()
        });
        let finding = report
            .findings
            .iter()
            .find(|f| f.check == "social_preview")
            .unwrap();
        assert_eq!(finding.status, CheckStatus::Fail);
        assert_eq!(finding.points, 0);
        assert!(finding.fix.contains("1200"));
    }
}
