//! Registry-agnostic project model (`ProjectData`) and source identifiers.
//!
//! Every registry adapter (GitHub, npm, `crates.io`, `PyPI`, …) normalizes its
//! payload into [`ProjectData`] (SPEC §6.2). Templates only ever read this
//! type, which is what makes a single template work across registries.

use serde::{Deserialize, Serialize};

use crate::error::{CoreError, Result};
use crate::funding::FundingData;

/// Known data sources. Registry-specific extras ride along in
/// [`ProjectData::registry_meta`] so adding a source never breaks templates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum SourceKind {
    /// GitHub repository, user or organization.
    Github,
    /// npm package.
    Npm,
    /// crates.io crate.
    Crates,
    /// `PyPI` package.
    Pypi,
    /// Docker Hub image repository (`owner/repo`).
    Docker,
    /// Homebrew formula.
    Brew,
    /// VS Code Marketplace extension (`publisher.extension`).
    Vscode,
    /// Go module (proxy.golang.org module path).
    Go,
    /// `RubyGems` gem (`rubygems.org/api/v1/gems/{name}.json`).
    Rubygems,
    /// `NuGet` package (search service `packageid:` query).
    Nuget,
    /// Hex package (hex.pm API, Elixir/Erlang ecosystem).
    Hex,
    /// Packagist package (`vendor/package`, PHP/Composer).
    Packagist,
    /// Maven Central artifact (`group/artifact` coordinates).
    Maven,
    /// JSR package (`@scope/name`, the Deno/TypeScript registry).
    Deno,
}

impl SourceKind {
    /// Canonical URL path segment for live image URLs (`img.oghi.dev/<seg>/…`).
    #[must_use]
    pub fn path_segment(self) -> &'static str {
        match self {
            Self::Github => "gh",
            Self::Npm => "npm",
            Self::Crates => "crates",
            Self::Pypi => "pypi",
            Self::Docker => "docker",
            Self::Brew => "brew",
            Self::Vscode => "vscode",
            Self::Go => "go",
            Self::Rubygems => "gems",
            Self::Nuget => "nuget",
            Self::Hex => "hex",
            Self::Packagist => "packagist",
            Self::Maven => "maven",
            Self::Deno => "deno",
        }
    }

    /// Parses the path segment back into a kind (inverse of
    /// [`SourceKind::path_segment`]).
    ///
    /// # Errors
    /// Returns [`CoreError::InvalidSourceId`] for unknown segments.
    pub fn from_path_segment(segment: &str) -> Result<Self> {
        match segment {
            "gh" => Ok(Self::Github),
            "npm" => Ok(Self::Npm),
            "crates" => Ok(Self::Crates),
            "pypi" => Ok(Self::Pypi),
            "docker" => Ok(Self::Docker),
            "brew" => Ok(Self::Brew),
            "vscode" => Ok(Self::Vscode),
            "go" => Ok(Self::Go),
            "gems" => Ok(Self::Rubygems),
            "nuget" => Ok(Self::Nuget),
            "hex" => Ok(Self::Hex),
            "packagist" => Ok(Self::Packagist),
            "maven" => Ok(Self::Maven),
            "deno" => Ok(Self::Deno),
            _ => Err(CoreError::InvalidSourceId(segment.to_owned())),
        }
    }
}

impl std::fmt::Display for SourceKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.path_segment())
    }
}

/// Fully resolved coordinates of one data fetch: kind + registry-specific id.
///
/// Canonical textual form: `<segment>/<id>`, e.g. `gh/acme/cli`,
/// `npm/left-pad`, `crates/takumi`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SourceId {
    /// Which registry this id points at.
    pub kind: SourceKind,
    /// Registry-native id (`owner/repo`, package name, …).
    pub id: String,
}

impl SourceId {
    /// Builds a source id without validation (adapters validate their own ids).
    #[must_use]
    pub fn new(kind: SourceKind, id: impl Into<String>) -> Self {
        Self {
            kind,
            id: id.into(),
        }
    }

    /// Parses `<segment>/<id>`.
    ///
    /// # Errors
    /// Returns [`CoreError::InvalidSourceId`] when the kind segment is unknown
    /// or the id part is empty.
    pub fn parse(input: &str) -> Result<Self> {
        let (segment, id) = input
            .split_once('/')
            .ok_or_else(|| CoreError::InvalidSourceId(input.to_owned()))?;
        let kind = SourceKind::from_path_segment(segment)?;
        if id.trim().is_empty() {
            return Err(CoreError::InvalidSourceId(input.to_owned()));
        }
        Ok(Self {
            kind,
            id: id.to_owned(),
        })
    }
}

impl std::fmt::Display for SourceId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}/{}", self.kind, self.id)
    }
}

/// One contributor avatar entry (top N, SPEC §6.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Contributor {
    /// Display login or name.
    pub name: String,
    /// Absolute avatar image URL. `#[serde(default)]`: static `oghi.toml`
    /// tables and frugal registries may omit it (templates fall back to
    /// monograms).
    #[serde(default)]
    pub avatar_url: String,
    /// Number of commits, when the source exposes it.
    pub contributions: Option<u64>,
}

/// Latest release summary, when the registry exposes one.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Release {
    /// Tag name, e.g. `v2.1.0`.
    pub tag: String,
    /// ISO-8601 publication date.
    pub published_at: Option<String>,
    /// Release title, when different from the tag.
    pub title: Option<String>,
    /// Top changelog entries (already truncated upstream, max ~3 lines).
    pub highlights: Vec<String>,
}

/// One blog post, feeding the `blog-post` template (SPEC §6.4).
///
/// Registries never produce posts today: the field is populated from the
/// `[project.post]` table of `oghi.toml` or inline render payloads (M4),
/// which is what makes the template deterministic offline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PostData {
    /// Post title.
    pub title: String,
    /// Author display name.
    pub author: String,
    /// ISO-8601 publication date.
    pub published_at: Option<String>,
    /// Absolute URL of the post (footer link on the card).
    pub url: Option<String>,
}

/// One quote / testimonial, feeding the `quote` template (SPEC §6.4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuoteData {
    /// Quote body (templates truncate gracefully, no ellipsis promises).
    pub text: String,
    /// Attribution name.
    pub author: String,
    /// Attribution role / company line, when available.
    pub role: Option<String>,
}

/// Documentation outline, feeding the `docs-card` template. Registries
/// never produce docs data: the field is populated from the
/// `[project.docs]` table of `oghi.toml` or inline render payloads (M4),
/// which keeps the template deterministic offline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocsData {
    /// Docs title (`Guide`, `Handbook`, `API reference`); templates fall
    /// back to `Documentation` when unset.
    pub title: Option<String>,
    /// Section headings, in reading order (3–6 render best).
    pub sections: Vec<String>,
}

/// Public roadmap, feeding the `roadmap-card` template. Same offline
/// contract as [`DocsData`]: `oghi.toml` or inline payloads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoadmapData {
    /// Items shipping now.
    pub now: Vec<String>,
    /// Items planned next.
    pub next: Vec<String>,
    /// Later / exploring.
    pub later: Vec<String>,
}

/// One numeric row of a benchmark/compare sheet (`compare-card`,
/// `benchmark-report`). `value` is a NUMBER (bars scale against the row
/// maximum); `display` optionally overrides the printed value (`"74 ms"`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BarRow {
    /// Row label (`this crate`, `serde_json`).
    pub label: String,
    /// Numeric magnitude the bar scales from.
    pub value: f64,
    /// Printed value override (`"74 ms"`, `"1.2×"`).
    #[serde(default)]
    pub display: Option<String>,
}

/// Meetup / conference, feeding the `event-card` template. Registries
/// never produce events: the field is populated from the
/// `[project.event]` table of `oghi.toml` or inline payloads, which keeps
/// the template deterministic offline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventData {
    /// Event title (`RustConf 2026`, `Paris.rs #12`).
    pub title: String,
    /// Human date line (`Nov 14, 2026`, `2026-11-14 18:30`).
    pub date: Option<String>,
    /// Location line (`Berlin`, `Berlin + online`).
    pub location: Option<String>,
    /// Call-to-action line (`Register at oghi.dev/conf`).
    pub cta: Option<String>,
    /// Speakers (deterministic monograms — no avatar fetches).
    #[serde(default)]
    pub speakers: Vec<Contributor>,
}

/// One side of a duel, feeding the `compare-card` template.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompareSide {
    /// Contender name (`oghi`, `the other one`).
    pub name: String,
    /// Hero metric, already formatted (`74 ms`).
    pub value_display: String,
    /// Metric caption under the hero value (`cold build`).
    pub caption: Option<String>,
    /// Supporting rows rendered as bars (optional).
    #[serde(default)]
    pub bars: Vec<BarRow>,
}

/// X vs Y duel, feeding the `compare-card` template. Static config
/// (`[project.compare]`) or inline payloads.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompareData {
    /// Sheet title; templates fall back to `left.name vs right.name`.
    pub title: Option<String>,
    /// Left contender.
    pub left: CompareSide,
    /// Right contender.
    pub right: CompareSide,
}

/// Release-day countdown, feeding the `launch-countdown` template.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaunchData {
    /// Human date line (`Ships Nov 30`, `2026-11-30`).
    pub date: String,
    /// Milestone name (`v1.0`, `public beta`).
    pub milestone: Option<String>,
    /// Readiness percent 0–100 (drives the progress rail).
    pub progress: Option<u8>,
    /// Call-to-action line (`Star to get notified`).
    pub cta: Option<String>,
}

/// Sponsor wall, feeding the `sponsor-wall` template. GitHub enrichment
/// (FUNDING.yml) will populate this automatically later; today it is
/// static config (`[project.sponsors]`) or inline payloads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SponsorsData {
    /// Supporter names (deterministic monograms, top N set upstream).
    #[serde(default)]
    pub supporters: Vec<Contributor>,
    /// Total sponsor count, when larger than the listed strip.
    pub count: Option<u64>,
    /// Goal line (`100 monthly sponsors`).
    pub goal: Option<String>,
    /// Call-to-action line (`Sponsor the work`).
    pub cta: Option<String>,
}

/// Full benchmark sheet, feeding the `benchmark-report` template.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BenchmarkData {
    /// Sheet title; templates fall back to the project name.
    pub title: Option<String>,
    /// Suite caption (`criterion, nightly, 200 samples`).
    pub suite: Option<String>,
    /// Methodology command shown in the terminal footer.
    pub command: Option<String>,
    /// Rows (bars scale against the row maximum).
    #[serde(default)]
    pub bars: Vec<BarRow>,
}

/// Podcast episode, feeding the `podcast-episode` template.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EpisodeData {
    /// Show name (`The Changelog`, `Rust Game Dev`).
    pub show: Option<String>,
    /// Episode title.
    pub title: String,
    /// Episode number (`#142`).
    pub number: Option<String>,
    /// Duration line (`48 min`).
    pub duration: Option<String>,
    /// Guests (deterministic monograms).
    #[serde(default)]
    pub guests: Vec<Contributor>,
}

/// Organization summary, feeding the `org-card` template (SPEC §6.4).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrgData {
    /// Organization handle (`octo-org`).
    pub login: String,
    /// Display name, when different from the handle.
    pub name: Option<String>,
    /// Public repository count.
    pub repos_count: Option<u64>,
    /// Focus areas rendered as chips (topics, tagline words…).
    pub focus: Vec<String>,
    /// Member entries (monogram grid / carousel, top N set upstream).
    pub members: Vec<Contributor>,
}

/// The normalized project model every template reads.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ProjectData {
    /// Display name (repo name or package name).
    pub name: String,
    /// Short description, already trimmed (may be empty).
    pub description: Option<String>,
    /// Current version string (`2.1.0`, `1.0.0-rc.1`, …).
    pub version: Option<String>,
    /// Stars / watchers — `None` for registries without the concept.
    pub stars: Option<u64>,
    /// Forks (GitHub only).
    pub forks: Option<u64>,
    /// Open issues (GitHub only).
    pub open_issues: Option<u64>,
    /// Primary language (GitHub) or ecosystem label (`Rust`, `JavaScript`…).
    pub language: Option<String>,
    /// License SPDX id when known.
    pub license: Option<String>,
    /// Cumulative downloads for package registries.
    pub downloads: Option<u64>,
    /// Homepage / repository URL.
    pub homepage: Option<String>,
    /// Project avatar / logo URL, when the source exposes one.
    pub avatar_url: Option<String>,
    /// Top contributors (top N defined by the adapter).
    pub contributors: Vec<Contributor>,
    /// Latest release, when available.
    pub latest_release: Option<Release>,
    /// Recent releases, newest first (changelog template, SPEC §6.4).
    ///
    /// NOTE: deliberately **not** `skip_serializing_if` — the template
    /// context must always define attributes (`project.versions | length`
    /// on a skipped key raises "undefined" inside `MiniJinja`).
    #[serde(default)]
    pub versions: Vec<Release>,
    /// Featured blog post (`blog-post` template).
    #[serde(default)]
    pub post: Option<PostData>,
    /// Featured quote / testimonial (`quote` template).
    #[serde(default)]
    pub quote: Option<QuoteData>,
    /// Organization summary (`org-card` template).
    #[serde(default)]
    pub org: Option<OrgData>,
    /// Documentation outline (`docs-card` template).
    #[serde(default)]
    pub docs: Option<DocsData>,
    /// Public roadmap columns (`roadmap-card` template).
    #[serde(default)]
    pub roadmap: Option<RoadmapData>,
    /// Meetup / conference (`event-card` template).
    #[serde(default)]
    pub event: Option<EventData>,
    /// X vs Y duel (`compare-card` template).
    #[serde(default)]
    pub compare: Option<CompareData>,
    /// Release-day countdown (`launch-countdown` template).
    #[serde(default)]
    pub launch: Option<LaunchData>,
    /// Sponsor wall (`sponsor-wall` template).
    #[serde(default)]
    pub sponsors: Option<SponsorsData>,
    /// Full benchmark sheet (`benchmark-report` template).
    #[serde(default)]
    pub benchmark: Option<BenchmarkData>,
    /// Podcast episode (`podcast-episode` template).
    #[serde(default)]
    pub episode: Option<EpisodeData>,
    /// Star momentum buckets, 0–100 max-scaled (GitHub enrichment:
    /// `star-history` sibling over `GET /repos/{o}/{r}/stargazers` with
    /// the `star+json` accept — the 100 most recent stargazers bucketed
    /// by `starred_at`; the `sparkline` component consumes it). Empty =
    /// no data (template renders nothing).
    #[serde(default)]
    pub star_history: Vec<u8>,
    /// Sponsor links (`[project.funding]` static config, or the GitHub
    /// `funding` sibling over `.github/FUNDING.yml` — ADR-38). Feeds
    /// `ui.sponsor_row` + the sponsor-wall auto-fill.
    #[serde(default)]
    pub funding: Option<FundingData>,
    /// Registry-specific extras (npm downloads breakdown, crates versions…).
    pub registry_meta: serde_json::Value,
}

impl ProjectData {
    /// Minimal valid project data with just a name.
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ..Self::default()
        }
    }

    /// Fallback description when none was fetched.
    #[must_use]
    pub fn description_or<'a>(&'a self, fallback: &'a str) -> &'a str {
        self.description.as_deref().unwrap_or(fallback).trim()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    /// TDD: canonical `<segment>/<id>` forms parse into typed ids.
    #[test]
    fn parses_canonical_source_ids() {
        let id = SourceId::parse("gh/acme/cli").expect("valid");
        assert_eq!(id.kind, SourceKind::Github);
        assert_eq!(id.id, "acme/cli");

        assert_eq!(
            SourceId::parse("npm/left-pad").unwrap().kind,
            SourceKind::Npm
        );
        assert_eq!(
            SourceId::parse("crates/takumi").unwrap().kind,
            SourceKind::Crates
        );
        assert_eq!(
            SourceId::parse("pypi/requests").unwrap().kind,
            SourceKind::Pypi
        );
        assert_eq!(
            SourceId::parse("docker/elcoosp/oghi").unwrap().kind,
            SourceKind::Docker
        );
        assert_eq!(
            SourceId::parse("brew/ripgrep").unwrap().kind,
            SourceKind::Brew
        );
        assert_eq!(
            SourceId::parse("vscode/tamasfe.even-better-toml")
                .unwrap()
                .kind,
            SourceKind::Vscode
        );
        assert_eq!(
            SourceId::parse("go/github.com/charmbracelet/lipgloss")
                .unwrap()
                .kind,
            SourceKind::Go
        );
        assert_eq!(
            SourceId::parse("gems/rails").unwrap().kind,
            SourceKind::Rubygems
        );
        assert_eq!(
            SourceId::parse("nuget/Serilog").unwrap().kind,
            SourceKind::Nuget
        );
        assert_eq!(
            SourceId::parse("hex/phoenix").unwrap().kind,
            SourceKind::Hex
        );
        assert_eq!(
            SourceId::parse("packagist/monolog/monolog").unwrap().kind,
            SourceKind::Packagist
        );
        assert_eq!(
            SourceId::parse("maven/org.apache.commons/commons-io")
                .unwrap()
                .kind,
            SourceKind::Maven
        );
        assert_eq!(
            SourceId::parse("deno/@std/path").unwrap().kind,
            SourceKind::Deno
        );
    }

    /// TDD: round-trip `Display` reproduces the canonical form.
    #[test]
    fn display_round_trips() {
        let id = SourceId::parse("crates/takumi").unwrap();
        assert_eq!(id.to_string(), "crates/takumi");
        assert_eq!(SourceId::parse(&id.to_string()).unwrap(), id);
    }

    /// TDD: every kind round-trips through its URL path segment — the
    /// grammar contract behind `img.oghi.dev/{kind}/{id}.{ext}` (roadmap
    /// composition rule 1: a new registry is a new `kind`).
    #[test]
    fn every_kind_round_trips_path_segment() {
        for kind in [
            SourceKind::Github,
            SourceKind::Npm,
            SourceKind::Crates,
            SourceKind::Pypi,
            SourceKind::Docker,
            SourceKind::Brew,
            SourceKind::Vscode,
            SourceKind::Go,
            SourceKind::Rubygems,
            SourceKind::Nuget,
            SourceKind::Hex,
            SourceKind::Packagist,
            SourceKind::Maven,
            SourceKind::Deno,
        ] {
            assert_eq!(
                SourceKind::from_path_segment(kind.path_segment()).unwrap(),
                kind,
                "{kind:?} segment must round-trip"
            );
        }
    }

    /// TDD: malformed ids are rejected with the canonical error.
    #[test]
    fn rejects_malformed_source_ids() {
        let cases = ["", "gh", "nope/acme", "gh/", "github/acme/cli"];
        for case in cases {
            let err = SourceId::parse(case).expect_err("should fail");
            assert_eq!(err.code(), "invalid_source_id", "case: {case}");
        }
    }

    /// TDD: `registry_meta` defaults to null JSON and round-trips serde.
    #[test]
    fn project_data_serializes_with_defaults() {
        let data = ProjectData::new("takumi");
        let json = serde_json::to_string(&data).expect("serialize");
        let back: ProjectData = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, data);
        assert_eq!(back.description_or("n/a"), "n/a");
    }

    /// TDD — M3: the content tables (post / quote / org / versions) default
    /// to empty, round-trip serde and skip when absent (frugal JSON).
    #[test]
    fn content_tables_default_and_round_trip() {
        let data = ProjectData {
            name: "blog".to_owned(),
            post: Some(PostData {
                title: "Shipping Rust at the edge".to_owned(),
                author: "kane".to_owned(),
                published_at: Some("2026-10-01".to_owned()),
                url: Some("https://example.com/post".to_owned()),
            }),
            quote: Some(QuoteData {
                text: "Replaced a whole SaaS with one binary.".to_owned(),
                author: "octocat".to_owned(),
                role: Some("CTO, Example Inc".to_owned()),
            }),
            org: Some(OrgData {
                login: "octo-org".to_owned(),
                name: Some("Octo Org".to_owned()),
                repos_count: Some(42),
                focus: vec!["rust".to_owned(), "web".to_owned()],
                members: vec![Contributor {
                    name: "octocat".to_owned(),
                    avatar_url: String::new(),
                    contributions: None,
                }],
            }),
            versions: vec![Release {
                tag: "v1.1.0".to_owned(),
                published_at: Some("2026-09-30".to_owned()),
                title: None,
                highlights: vec!["Faster cold start".to_owned()],
            }],
            ..ProjectData::new("blog")
        };

        let json = serde_json::to_string(&data).expect("serialize");
        // Every table key serializes (template contexts need defined
        // attributes), unset ones as `null`.
        assert!(json.contains("\"post\":{"), "post object serialized");
        let back: ProjectData = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(back, data);

        // Defaults stay empty so old payloads keep deserializing.
        let bare = ProjectData::new("x");
        assert_eq!(bare.versions, [] as [Release; 0]);
        assert!(bare.post.is_none());
        assert!(bare.quote.is_none());
        assert!(bare.org.is_none());
    }
}
