//! Shared test fixtures (hidden from docs): one canonical [`ProjectData`]
//! reused by every crate's tests so golden and unit tests stay in sync.
//!
//! Since the design-system release the fixture IS the product: `oghi`
//! itself (`elcoosp/oghi`) — dogfooding the gallery the way the launched
//! repo will (SPEC §13: the landing page renders the tool with its own
//! metadata). Live renders (`--live`) replace these numbers with the real
//! registry values; offline renders stay deterministic.

use oghi_core::{
    BarRow, BenchmarkData, CompareData, CompareSide, Contributor, DocsData, EpisodeData, EventData,
    LaunchData, OrgData, PostData, ProjectData, QuoteData, Release, RoadmapData, SponsorsData,
};

/// Canonical sample project used across the test suites.
///
/// Carries the content tables (`versions`, `post`, `quote`, `org`) so the
/// four content templates render deterministically in golden tests.
/// Templates that ignore those fields are unaffected.
#[allow(clippy::too_many_lines)] // a fixture is data, not logic
#[must_use]
pub fn sample_project() -> ProjectData {
    ProjectData {
        name: "oghi".to_owned(),
        description: Some(
            "Premium OG images and animated README banners, rendered in pure Rust".to_owned(),
        ),
        version: Some("0.9.0".to_owned()),
        stars: Some(1280),
        forks: Some(64),
        open_issues: Some(9),
        language: Some("Rust".to_owned()),
        license: Some("MIT OR Apache-2.0".to_owned()),
        downloads: Some(48_300),
        homepage: Some("https://oghi.dev".to_owned()),
        avatar_url: None,
        contributors: vec![
            Contributor {
                name: "elcoosp".to_owned(),
                avatar_url: "https://example.com/a.png".to_owned(),
                contributions: Some(742),
            },
            Contributor {
                name: "octocat".to_owned(),
                avatar_url: "https://example.com/b.png".to_owned(),
                contributions: Some(118),
            },
            Contributor {
                name: "rustacean".to_owned(),
                avatar_url: "https://example.com/c.png".to_owned(),
                contributions: Some(67),
            },
            Contributor {
                name: "ada".to_owned(),
                avatar_url: "https://example.com/d.png".to_owned(),
                contributions: Some(31),
            },
            Contributor {
                name: "linus".to_owned(),
                avatar_url: "https://example.com/e.png".to_owned(),
                contributions: Some(19),
            },
            Contributor {
                name: "grace".to_owned(),
                avatar_url: "https://example.com/f.png".to_owned(),
                contributions: Some(7),
            },
        ],
        latest_release: Some(Release {
            tag: "v0.9.0".to_owned(),
            published_at: Some("2026-10-21".to_owned()),
            title: None,
            highlights: vec![
                "Derived identity layer: 7 palettes, zero hardcoded color".to_owned(),
                "Component system v2 with install-command hero".to_owned(),
            ],
        }),
        versions: vec![
            Release {
                tag: "v0.9.0".to_owned(),
                published_at: Some("2026-10-21".to_owned()),
                title: None,
                highlights: vec!["Derived identity layer".to_owned()],
            },
            Release {
                tag: "v0.8.0".to_owned(),
                published_at: Some("2026-10-08".to_owned()),
                title: None,
                highlights: vec!["12-template gallery rebuild".to_owned()],
            },
            Release {
                tag: "v0.7.0".to_owned(),
                published_at: Some("2026-09-24".to_owned()),
                title: None,
                highlights: vec!["Docker Hub registry adapter".to_owned()],
            },
            Release {
                tag: "v0.6.0".to_owned(),
                published_at: Some("2026-09-11".to_owned()),
                title: None,
                highlights: vec!["Multi-registry gateway".to_owned()],
            },
        ],
        post: Some(PostData {
            title: "OG images without a browser: the pure-Rust pipeline".to_owned(),
            author: "elcoosp".to_owned(),
            published_at: Some("2026-10-12".to_owned()),
            url: Some("https://oghi.dev/blog/pure-rust-pipeline".to_owned()),
        }),
        quote: Some(QuoteData {
            text: "Replaced a whole hosted image service with one Rust binary.".to_owned(),
            author: "octocat".to_owned(),
            role: Some("CTO, Example Inc".to_owned()),
        }),
        org: Some(OrgData {
            login: "elcoosp".to_owned(),
            name: Some("oghi — Open Graph Hub Images".to_owned()),
            repos_count: Some(6),
            focus: vec![
                "rust".to_owned(),
                "devtools".to_owned(),
                "og-images".to_owned(),
            ],
            members: vec![
                Contributor {
                    name: "elcoosp".to_owned(),
                    avatar_url: String::new(),
                    contributions: None,
                },
                Contributor {
                    name: "octocat".to_owned(),
                    avatar_url: String::new(),
                    contributions: None,
                },
                Contributor {
                    name: "rustacean".to_owned(),
                    avatar_url: String::new(),
                    contributions: None,
                },
                Contributor {
                    name: "ada".to_owned(),
                    avatar_url: String::new(),
                    contributions: None,
                },
                Contributor {
                    name: "linus".to_owned(),
                    avatar_url: String::new(),
                    contributions: None,
                },
                Contributor {
                    name: "grace".to_owned(),
                    avatar_url: String::new(),
                    contributions: None,
                },
            ],
        }),
        // GitHub-sourced demo data: `full_name` feeds the install-command
        // component (`git clone github.com/elcoosp/oghi` on package-card);
        // `dependencies` feeds the `ui.dependency_logos` strip.
        registry_meta: serde_json::json!({
            "github": { "full_name": "elcoosp/oghi" },
            "topics": ["og-images", "rust", "webp"],
            "dependencies": ["takumi", "minijinja", "serde", "tokio"]
        }),
        docs: Some(DocsData {
            title: Some("The oghi guide".to_owned()),
            sections: vec![
                "Getting started".to_owned(),
                "Template system".to_owned(),
                "The identity layer".to_owned(),
                "Self-hosting".to_owned(),
            ],
        }),
        roadmap: Some(RoadmapData {
            now: vec![
                "Style presets (ADR-35)".to_owned(),
                "Animated SVG research".to_owned(),
            ],
            next: vec![
                "GitHub enrichment: star history".to_owned(),
                "Sponsor row via FUNDING.yml".to_owned(),
            ],
            later: vec!["Video posters".to_owned(), "Plugin registry".to_owned()],
        }),
        event: Some(EventData {
            title: "oghi at RustConf 2026".to_owned(),
            date: Some("Nov 14, 2026 · 18:30".to_owned()),
            location: Some("Berlin + online".to_owned()),
            cta: Some("Register at oghi.dev/conf".to_owned()),
            speakers: vec![
                Contributor {
                    name: "elcoosp".to_owned(),
                    avatar_url: String::new(),
                    contributions: None,
                },
                Contributor {
                    name: "ada".to_owned(),
                    avatar_url: String::new(),
                    contributions: None,
                },
                Contributor {
                    name: "grace".to_owned(),
                    avatar_url: String::new(),
                    contributions: None,
                },
            ],
        }),
        compare: Some(CompareData {
            title: Some("oghi vs the screenshot pipeline".to_owned()),
            left: CompareSide {
                name: "oghi".to_owned(),
                value_display: "105 ms".to_owned(),
                caption: Some("cold render".to_owned()),
                bars: vec![
                    BarRow {
                        label: "p95".to_owned(),
                        value: 140.0,
                        display: Some("140 ms".to_owned()),
                    },
                    BarRow {
                        label: "binary".to_owned(),
                        value: 40.0,
                        display: Some("18 MB".to_owned()),
                    },
                ],
            },
            right: CompareSide {
                name: "headless browser".to_owned(),
                value_display: "1.9 s".to_owned(),
                caption: Some("cold render".to_owned()),
                bars: vec![
                    BarRow {
                        label: "p95".to_owned(),
                        value: 2400.0,
                        display: Some("2.4 s".to_owned()),
                    },
                    BarRow {
                        label: "image".to_owned(),
                        value: 900.0,
                        display: Some("900 MB".to_owned()),
                    },
                ],
            },
        }),
        launch: Some(LaunchData {
            date: "Ships Nov 30".to_owned(),
            milestone: Some("v1.0".to_owned()),
            progress: Some(86),
            cta: Some("Star to get notified".to_owned()),
        }),
        sponsors: Some(SponsorsData {
            supporters: vec![
                Contributor {
                    name: "vercel".to_owned(),
                    avatar_url: String::new(),
                    contributions: None,
                },
                Contributor {
                    name: "octocat".to_owned(),
                    avatar_url: String::new(),
                    contributions: None,
                },
                Contributor {
                    name: "rustacean".to_owned(),
                    avatar_url: String::new(),
                    contributions: None,
                },
                Contributor {
                    name: "ada".to_owned(),
                    avatar_url: String::new(),
                    contributions: None,
                },
                Contributor {
                    name: "grace".to_owned(),
                    avatar_url: String::new(),
                    contributions: None,
                },
                Contributor {
                    name: "linus".to_owned(),
                    avatar_url: String::new(),
                    contributions: None,
                },
            ],
            count: Some(42),
            goal: Some("100 monthly sponsors".to_owned()),
            cta: Some("Sponsor the work".to_owned()),
        }),
        benchmark: Some(BenchmarkData {
            title: Some("oghi render throughput".to_owned()),
            suite: Some("criterion · nightly · 200 samples".to_owned()),
            command: Some("cargo bench --bench render -- --warm-up 3".to_owned()),
            bars: vec![
                BarRow {
                    label: "repo-classic og".to_owned(),
                    value: 105.0,
                    display: Some("105 ms".to_owned()),
                },
                BarRow {
                    label: "package-card og".to_owned(),
                    value: 118.0,
                    display: Some("118 ms".to_owned()),
                },
                BarRow {
                    label: "profile-banner".to_owned(),
                    value: 131.0,
                    display: Some("131 ms".to_owned()),
                },
                BarRow {
                    label: "animated webp 36f".to_owned(),
                    value: 240.0,
                    display: Some("240 ms".to_owned()),
                },
            ],
        }),
        episode: Some(EpisodeData {
            show: Some("Rendering Rust".to_owned()),
            title: "OG images without a browser".to_owned(),
            number: Some("#142".to_owned()),
            duration: Some("48 min".to_owned()),
            guests: vec![
                Contributor {
                    name: "elcoosp".to_owned(),
                    avatar_url: String::new(),
                    contributions: None,
                },
                Contributor {
                    name: "jonas".to_owned(),
                    avatar_url: String::new(),
                    contributions: None,
                },
            ],
        }),
        star_history: vec![12, 18, 24, 30, 34, 42, 55, 48, 62, 78, 88, 100],
        funding: Some(oghi_core::parse_funding_yml(
            "github: elcoosp\nko-fi: elcoosp\n",
        )),
    }
}

/// Offline demo data shaped for the requested registry kind (ROADMAP
/// Part 2): the dogfooded `elcoosp/oghi` story, but `registry_meta`
/// carries the namespace the requested kind really produces — so an
/// offline `oghi render docker/elcoosp/oghi` demos docker-shaped data
/// (and `ui.install_command` derives `docker pull …` from it). Live
/// renders (`--live`) replace every number with real registry values.
#[must_use]
#[allow(clippy::too_many_lines)] // per-registry demo namespaces, one branch per adapter — documents every shipped registry in one place
pub fn demo_project_for(kind: oghi_core::SourceKind) -> ProjectData {
    use oghi_core::SourceKind;
    let mut project = sample_project();
    project.registry_meta = match kind {
        SourceKind::Github => project.registry_meta,
        SourceKind::Npm => serde_json::json!({
            "npm": { "name": "oghi", "type": "rust" },
            "topics": ["og-images", "rust", "webp"],
            // Real ecosystem names: `ui.dependency_logos` renders their
            // official Simple Icons logos (ADR-34) in registry showcases.
            "dependencies": ["react", "vite", "tailwindcss", "typescript"],
        }),
        SourceKind::Crates => serde_json::json!({
            "crates": {
                "newest_version": "0.9.0",
                "newest_stable": "0.9.0",
                "recent_downloads": 4_800,
                "repository": "https://github.com/elcoosp/oghi",
            },
            "topics": ["og-images", "rust", "webp"],
        }),
        SourceKind::Pypi => serde_json::json!({
            "pypi": { "name": "oghi", "requires_python": ">=3.9" },
            "topics": ["og-images", "rust", "webp"],
        }),
        SourceKind::Docker => serde_json::json!({
            "docker": {
                "full_name": "elcoosp/oghi",
                "pulls": 842_133,
                "stars": 1_280,
                "last_push": "2026-10-20T09:15:00Z",
                "is_official": false,
            },
            "topics": ["og-images", "rust", "webp"],
            // Base-image names every Dockerfile knows — official logos in
            // the dependency strip (ADR-34).
            "dependencies": ["nginx", "redis", "postgres", "grafana"],
        }),
        SourceKind::Brew => serde_json::json!({
            "brew": {
                "formula": "oghi",
                "stable": "0.9.0",
                "installs_30d": 48_300,
                "installs_90d": 141_000,
                "installs_365d": 520_000,
            },
        }),
        SourceKind::Vscode => serde_json::json!({
            "vscode": {
                "extension_id": "elcoosp.oghi",
                "publisher": "elcoosp",
                "installs": 312_400,
                "rating": 4.9,
                "last_updated": "2026-10-01T10:00:00Z",
            },
        }),
        SourceKind::Go => serde_json::json!({
            "go": {
                "module": "github.com/elcoosp/oghi",
                "latest": "v0.9.0",
                "time": "2026-10-12T18:44:12Z",
            },
        }),
        SourceKind::Rubygems => serde_json::json!({
            "rubygems": {
                "name": "oghi",
                "version": "0.9.0",
                "version_downloads": 12_400,
                "version_created_at": "2026-10-20T09:15:00.000Z",
                "licenses": ["MIT"],
                "project_uri": "https://rubygems.org/gems/oghi",
                "authors": "elcoosp",
            },
        }),
        SourceKind::Nuget => serde_json::json!({
            "nuget": {
                "id": "Oghi",
                "version": "0.9.0",
                "total_downloads": 842_133,
                "authors": "elcoosp",
            },
            "topics": ["og-images", "rust", "webp"],
        }),
        SourceKind::Hex => serde_json::json!({
            "hex": {
                "name": "oghi",
                "latest_version": "0.9.0",
                "downloads_week": 3_100,
                "licenses": ["MIT"],
                "docs_url": "https://hexdocs.pm/oghi",
                "html_url": "https://hex.pm/packages/oghi",
            },
        }),
        SourceKind::Packagist => serde_json::json!({
            "packagist": {
                "name": "elcoosp/oghi",
                "latest_version": "v0.9.0",
                "downloads_monthly": 68_400,
                "downloads_daily": 2_200,
                "favers": 1_280,
                "repository": "https://github.com/elcoosp/oghi",
            },
        }),
        SourceKind::Maven => serde_json::json!({
            "maven": {
                "coordinate": "dev.oghi:oghi",
                "latest_version": "0.9.0",
                "version_count": 34,
                "timestamp": 1_761_204_512_000u64,
            },
        }),
        SourceKind::Deno => serde_json::json!({
            "deno": {
                "package": "@elcoosp/oghi",
                "scope": "elcoosp",
                "latest": "0.9.0",
                "version_count": 34,
                "github": "elcoosp/oghi",
            },
        }),
        // `SourceKind` is `#[non_exhaustive]` — future registries fall
        // back to the GitHub story until their adapter ships.
        _ => project.registry_meta.clone(),
    };
    project
}

#[cfg(test)]
mod tests {
    use oghi_core::SourceKind;
    use pretty_assertions::assert_eq;

    /// TDD: offline demo data is namespace-correct per registry kind —
    /// `ui.install_command` can derive the right command from it.
    #[test]
    fn demo_project_carries_kind_namespace() {
        let docker = super::demo_project_for(SourceKind::Docker);
        assert_eq!(docker.registry_meta["docker"]["full_name"], "elcoosp/oghi");

        let brew = super::demo_project_for(SourceKind::Brew);
        assert_eq!(brew.registry_meta["brew"]["formula"], "oghi");
        assert_eq!(brew.registry_meta["brew"]["installs_30d"], 48_300);

        let vscode = super::demo_project_for(SourceKind::Vscode);
        assert_eq!(
            vscode.registry_meta["vscode"]["extension_id"],
            "elcoosp.oghi"
        );

        let go = super::demo_project_for(SourceKind::Go);
        assert_eq!(go.registry_meta["go"]["module"], "github.com/elcoosp/oghi");

        let rubygems = super::demo_project_for(SourceKind::Rubygems);
        assert_eq!(rubygems.registry_meta["rubygems"]["name"], "oghi");
        assert_eq!(rubygems.registry_meta["rubygems"]["version"], "0.9.0");

        let nuget = super::demo_project_for(SourceKind::Nuget);
        assert_eq!(nuget.registry_meta["nuget"]["id"], "Oghi");

        let hex = super::demo_project_for(SourceKind::Hex);
        assert_eq!(hex.registry_meta["hex"]["latest_version"], "0.9.0");

        let packagist = super::demo_project_for(SourceKind::Packagist);
        assert_eq!(packagist.registry_meta["packagist"]["name"], "elcoosp/oghi");

        let maven = super::demo_project_for(SourceKind::Maven);
        assert_eq!(maven.registry_meta["maven"]["coordinate"], "dev.oghi:oghi");

        let deno = super::demo_project_for(SourceKind::Deno);
        assert_eq!(deno.registry_meta["deno"]["package"], "@elcoosp/oghi");

        // The GitHub story is unchanged (the dogfooded default).
        let gh = super::demo_project_for(SourceKind::Github);
        assert_eq!(gh.registry_meta["github"]["full_name"], "elcoosp/oghi");
    }
}
