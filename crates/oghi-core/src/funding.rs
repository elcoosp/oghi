//! GitHub FUNDING.yml → structured sponsor links (ADR-38).
//!
//! `.github/FUNDING.yml` is the community-standard file telling people how
//! to support a project. The registry fetches it as a GitHub *sibling*
//! endpoint (own `ETag`, quota-free 304s) and this module owns the offline
//! half: a deliberately tiny YAML-subset parser (the file format is a flat
//! map of `platform: handle-or-[handles]` — a full YAML engine would be a
//! dependency for nothing) and deterministic URL/label derivation for the
//! templates.
//!
//! Everything degrades gracefully: a missing file, an empty body or an
//! unknown platform never fails a render — the sponsor surfaces just show
//! fewer or generic chips.

use serde::{Deserialize, Serialize};

/// One sponsorable platform with its handle (or an explicit URL for
/// `custom:` entries).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FundingEntry {
    /// Platform key, lowercased (`github`, `ko-fi`, `patreon`,
    /// `opencollective`, `custom`, …).
    pub platform: String,
    /// Handle on that platform (`elcoosp`), or the full URL for `custom`.
    pub handle: String,
    /// Absolute sponsor URL (derived, or verbatim for `custom`).
    pub url: String,
}

/// Parsed sponsor links for one project.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct FundingData {
    /// Platforms in FUNDING.yml order (file order is curation — the
    /// author listed their preferred platforms first).
    pub entries: Vec<FundingEntry>,
}

/// Human label per platform (canonical FUNDING.yml keys).
#[must_use]
pub fn funding_label(platform: &str) -> String {
    match platform {
        "github" => "GitHub Sponsors".to_owned(),
        "ko-fi" | "kofi" => "Ko-fi".to_owned(),
        "opencollective" => "Open Collective".to_owned(),
        "patreon" => "Patreon".to_owned(),
        "liberapay" => "Liberapay".to_owned(),
        "tidelift" => "Tidelift".to_owned(),
        "community_bridge" => "Community Bridge".to_owned(),
        "issuehunt" => "IssueHunt".to_owned(),
        "otechie" => "Otechie".to_owned(),
        "lfx_crowdfunding" => "LFX Crowdfunding".to_owned(),
        "custom" => "Sponsor page".to_owned(),
        other => {
            // Unknown platforms still render — title-cased, never empty.
            let mut chars = other.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => "Sponsor".to_owned(),
            }
        }
    }
}

/// Sponsor URL per platform (the canonical deep link for each key).
fn platform_url(platform: &str, handle: &str) -> Option<String> {
    let handle = handle.trim();
    if handle.is_empty() {
        return None;
    }
    let url = match platform {
        "github" => format!("https://github.com/sponsors/{handle}"),
        "ko-fi" | "kofi" => format!("https://ko-fi.com/{handle}"),
        "opencollective" => format!("https://opencollective.com/{handle}"),
        "patreon" => format!("https://patreon.com/{handle}"),
        "liberapay" => format!("https://liberapay.com/{handle}"),
        "tidelift" => format!("https://tidelift.com/funding/github/{handle}"),
        "issuehunt" => format!("https://issuehunt.io/r/{handle}"),
        "otechie" => format!("https://otechie.com/{handle}"),
        "lfx_crowdfunding" => {
            format!("https://crowdfunding.lfx.linuxfoundation.org/projects/{handle}")
        }
        "community_bridge" => format!("https://funding.communitybridge.org/projects/{handle}"),
        _ => return None,
    };
    Some(url)
}

/// Parses `.github/FUNDING.yml` into structured entries.
///
/// The subset covers the real file shape: flat `platform: handle` lines,
/// `platform: [handle, handle]` flow lists, block lists (`custom:` +
/// `- url` lines), comments and blank lines. Anything else degrades —
/// unknown keys are kept (labeled generically), malformed values skipped.
#[must_use]
pub fn parse_funding_yml(yaml: &str) -> FundingData {
    let mut entries = Vec::new();
    let mut push = |platform: &str, handle: &str| {
        let platform = platform.trim().to_ascii_lowercase();
        let handle = handle
            .trim()
            .trim_matches('"')
            .trim_matches('\'')
            .to_owned();
        if platform.is_empty() || handle.is_empty() {
            return;
        }
        let url = if platform == "custom" {
            handle.clone()
        } else {
            platform_url(&platform, &handle).unwrap_or_else(|| handle.clone())
        };
        entries.push(FundingEntry {
            platform,
            handle,
            url,
        });
    };

    let mut current_block_key: Option<String> = None;
    for raw in yaml.lines() {
        let line = raw.split('#').next().unwrap_or(raw).trim_end();
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(handle) = trimmed.strip_prefix("- ") {
            // Block-list item under the previous key.
            if let Some(key) = &current_block_key {
                push(key, handle);
            }
            continue;
        }
        if let Some((key, value)) = trimmed.split_once(':') {
            let key = key.trim().to_ascii_lowercase();
            let value = value.trim();
            if value.is_empty() {
                // Block list follows (`custom:` + `- url` lines).
                current_block_key = Some(key);
            } else {
                current_block_key = None;
                // Flow list: `github: [a, b]`.
                let flow = value
                    .strip_prefix('[')
                    .and_then(|rest| rest.strip_suffix(']'));
                if let Some(list) = flow {
                    for item in list.split(',') {
                        push(&key, item);
                    }
                } else {
                    push(&key, value);
                }
            }
        }
    }
    FundingData { entries }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    /// TDD: the canonical FUNDING.yml shape parses with derived URLs.
    #[test]
    fn parses_canonical_funding_file() {
        let data = parse_funding_yml("ko-fi: elcoosp\ngithub: [elcoosp, octocat]\npatreon: oghi\n");
        assert_eq!(data.entries.len(), 4);
        assert_eq!(data.entries[0].platform, "ko-fi");
        assert_eq!(data.entries[0].url, "https://ko-fi.com/elcoosp");
        assert_eq!(data.entries[1].handle, "elcoosp");
        assert_eq!(data.entries[1].url, "https://github.com/sponsors/elcoosp");
        assert_eq!(data.entries[3].platform, "patreon");
    }

    /// TDD: block lists + comments + quotes degrade gracefully.
    #[test]
    fn parses_block_lists_and_comments() {
        let data = parse_funding_yml(
            "# sponsor me\ncustom:\n  - https://oghi.dev/sponsor\n  - https://example.com\nopencollective: \"oghi\"\n",
        );
        assert_eq!(data.entries.len(), 3);
        assert_eq!(data.entries[0].platform, "custom");
        assert_eq!(data.entries[0].url, "https://oghi.dev/sponsor");
        assert_eq!(data.entries[2].handle, "oghi");
    }

    /// TDD: malformed input yields no entries, never an error.
    #[test]
    fn malformed_input_degrades() {
        assert_eq!(parse_funding_yml("").entries, []);
        assert_eq!(parse_funding_yml(":::not yaml:::").entries, []);
        assert_eq!(parse_funding_yml("github:\n  - \n").entries, []);
    }

    /// TDD: labels are human and unknown platforms stay renderable.
    #[test]
    fn labels_cover_known_and_unknown_platforms() {
        assert_eq!(funding_label("github"), "GitHub Sponsors");
        assert_eq!(funding_label("ko-fi"), "Ko-fi");
        assert_eq!(funding_label("opencollective"), "Open Collective");
        assert_eq!(funding_label("custom"), "Sponsor page");
        assert_eq!(funding_label("mystery"), "Mystery");
        assert_eq!(funding_label(""), "Sponsor");
    }

    /// TDD: every entry carries an absolute https URL (custom is verbatim).
    #[test]
    fn urls_are_absolute() {
        let data = parse_funding_yml(
            "github: elcoosp\nko-fi: oghi\ncustom: https://x.example\nliberapay: oghi\n",
        );
        for entry in &data.entries {
            assert!(entry.url.starts_with("https://"), "{}", entry.url);
        }
    }

    /// TDD: the data model round-trips through JSON (API + manifest use).
    #[test]
    fn funding_data_round_trips() {
        let data = parse_funding_yml("github: elcoosp\nko-fi: oghi\n");
        let json = serde_json::to_string(&data).expect("serialize");
        let back: FundingData = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, data);
    }
}
