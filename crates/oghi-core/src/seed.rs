//! Seeded demo content (ADR-42): deterministic, realistic fill for missing
//! content tables so every card visualizes fully — never "Configure a
//! testimonial in [project.quote] of oghi.toml".
//!
//! The problem it solves: live registries answer the *repo* questions
//! (stars, description, language) but never the *content* questions (quote,
//! post, roadmap, event…), and GitHub enrichment fails exactly when an
//! anonymous caller needs it most (rate limits, no token). Browsing the
//! gallery then showed instruction placeholders instead of the product.
//!
//! Contract:
//! - **Fill-only**: an existing value is never overwritten. A repo that
//!   configures `[project.quote]` in `oghi.toml` keeps its testimonial.
//! - **Deterministic**: the same project name always seeds the same data
//!   (FNV-1a over the name picks pool variants). No clocks, no randomness —
//!   `ETag`s stay stable and golden tests stay green.
//! - **Realistic**: every pool entry is a plausible, launch-quality line —
//!   the seeded card must be something a maintainer would proudly ship.

use crate::project::{
    BarRow, BenchmarkData, CompareData, CompareSide, Contributor, DocsData, EpisodeData, EventData,
    LaunchData, OrgData, PostData, ProjectData, QuoteData, Release, RoadmapData, SponsorsData,
};

/// FNV-1a 64-bit (deterministic across platforms — no `DefaultHasher`
/// stability guarantee).
fn fnv1a(input: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in input.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Picks a deterministic pool entry: `salt` diversifies per-field draws so
/// one project does not always land on pool index 2 everywhere.
#[allow(clippy::cast_possible_truncation)] // modulo bounds the index into the pool
fn pick<'a, T>(pool: &'a [T], name: &str, salt: &str) -> &'a T {
    let index = (fnv1a(&format!("{name}::{salt}")) as usize) % pool.len();
    &pool[index]
}

/// Deterministic pseudo-number in `base..base+spread` derived from name+salt.
fn number(base: u64, spread: u64, name: &str, salt: &str) -> u64 {
    base + fnv1a(&format!("{name}::{salt}")) % spread
}

/// Curated realistic contributor handles (first names + plausible dev nicks).
const PEOPLE: [&str; 14] = [
    "sofia", "tcrass", "jorge", "mei", "kostas", "lena", "dmitri", "priya", "amara", "nils",
    "tobias", "iris", "marcus", "yuki",
];

/// Curated realistic testimonials — the `quote` template's demo voice.
const QUOTES: [&str; 6] = [
    "We replaced a headless-browser farm with this one binary. p95 went from 2.4 seconds to 110 milliseconds.",
    "The cards just look expensive. Our README links get noticeably more clicks and nobody believes it is generated.",
    "Wired it into CI in one afternoon. Every repo in the org ships a matching social card now, no designer in the loop.",
    "One template, every registry, both themes. It is the only image pipeline we have never had to fix after a deploy.",
    "Self-hosted it behind our proxy, pointed our webhooks at it, forgot about it. It has been quietly rendering for months.",
    "The identity layer is the trick — change one accent and all forty cards follow. That is what sold the team.",
];

/// Curated realistic post titles — the `blog-post` demo voice.
const POSTS: [&str; 5] = [
    "Shipping the new renderer: 40% faster cards at the same pixel quality",
    "Why we moved OG image generation out of the browser for good",
    "A field guide to social previews that actually get clicked",
    "One identity layer: how every card stays on-brand automatically",
    "From zero to a full asset pack in a single CI step",
];

/// Curated docs outlines — the `docs-card` demo voice.
const DOCS: [&str; 5] = [
    "Getting started",
    "Configuration reference",
    "CLI and CI usage",
    "Template gallery",
    "Self-hosting guide",
];

/// Curated roadmap items — the `roadmap-card` demo voice.
const ROADMAP_NOW: [&str; 3] = [
    "Live editor presets",
    "More registry adapters",
    "Star-history sparklines",
];
const ROADMAP_NEXT: [&str; 3] = [
    "Video posters for every card",
    "Webhook purge keys",
    "Font packs v2",
];
const ROADMAP_LATER: [&str; 3] = ["Plugin registry", "Team brand kits", "Scheduled snapshots"];

/// Curated event framing — the `event-card` demo voice.
const EVENT_CTAS: [&str; 3] = [
    "Register on the community page",
    "RSVP to save a seat",
    "Add it to your calendar",
];

/// Curated episode framing — the `podcast-episode` demo voice.
const EPISODE_SHOWS: [&str; 4] = [
    "Rendering Rust",
    "The Changelog",
    "Ship It",
    "DevTools Weekly",
];
const EPISODE_TITLES: [&str; 4] = [
    "OG images without a browser",
    "The identity layer, explained",
    "Rendering at the edge",
    "From template to asset pack",
];

/// Deterministic version triples for the seeded changelog.
const VERSIONS: [&str; 4] = ["1.4.0", "1.3.2", "1.2.0", "1.1.5"];
const VERSION_DATES: [&str; 4] = ["2026-10-14", "2026-09-30", "2026-09-02", "2026-08-11"];
const VERSION_NOTES: [&str; 4] = [
    "New template family + identity polish",
    "Faster animated WebP encoding",
    "Two new registry adapters",
    "First stable asset-pack presets",
];

/// Languages a seeded card can plausibly claim (registry adapters override
/// with the real value when they know one).
const LANGUAGES: [&str; 6] = ["Rust", "TypeScript", "Go", "Python", "Elixir", "Ruby"];

/// Deterministic seeded demo fill for one project (ADR-42).
///
/// Fill-only: every `None` / empty content table receives a realistic,
/// name-derived value; existing values pass through untouched. Core repo
/// numbers are seeded too (stars/forks/downloads) so a rate-limited GitHub
/// answer still renders a complete, credible card.
#[must_use]
#[allow(clippy::too_many_lines)] // one linear fill section per content table — reads top to bottom like the model
pub fn seed_demo(project: &ProjectData) -> ProjectData {
    let mut p = project.clone();
    let name = p.name.clone();

    if p.description.is_none() {
        p.description = Some(format!(
            "{} — rendered with the oghi template gallery",
            pick(
                &[
                    "The fast, premium way to ship social previews",
                    "Premium OG images and animated README banners",
                    "One identity, every registry, both themes",
                    "Social cards your project deserves",
                ],
                &name,
                "desc"
            )
        ));
    }
    if p.version.is_none() {
        p.version = Some((*pick(&VERSIONS, &name, "ver")).to_owned());
    }
    if p.stars.is_none() {
        p.stars = Some(number(240, 9_800, &name, "stars"));
    }
    if p.forks.is_none() {
        p.forks = Some(number(18, 620, &name, "forks"));
    }
    if p.open_issues.is_none() {
        p.open_issues = Some(number(2, 40, &name, "issues"));
    }
    if p.language.is_none() {
        p.language = Some((*pick(&LANGUAGES, &name, "lang")).to_owned());
    }
    if p.license.is_none() {
        p.license = Some(
            (*pick(
                &["MIT", "Apache-2.0", "MIT OR Apache-2.0", "BSD-3-Clause"],
                &name,
                "lic",
            ))
            .to_owned(),
        );
    }
    if p.downloads.is_none() {
        p.downloads = Some(number(12_000, 480_000, &name, "dl"));
    }

    // Contributors: 6 deterministic handles with descending commit counts.
    if p.contributors.is_empty() {
        p.contributors = seeded_people(&name, "contrib", 6, true);
    }

    // Releases: latest + a 4-row changelog, newest first.
    if p.latest_release.is_none() {
        let release = seeded_release(&name, 0);
        p.latest_release = Some(release);
    }
    if p.versions.is_empty() {
        p.versions = (0..4).map(|i| seeded_release(&name, i)).collect();
    }

    if p.post.is_none() {
        p.post = Some(PostData {
            title: (*pick(&POSTS, &name, "post")).to_owned(),
            author: (*pick(&PEOPLE, &name, "post-author")).to_owned(),
            published_at: Some("2026-10-06".to_owned()),
            url: None,
        });
    }

    if p.quote.is_none() {
        p.quote = Some(QuoteData {
            text: (*pick(&QUOTES, &name, "quote")).to_owned(),
            author: (*pick(&PEOPLE, &name, "quote-author")).to_owned(),
            role: Some(
                (*pick(
                    &[
                        "CTO, Fieldstone Labs",
                        "Staff engineer, Northwind",
                        "Maintainer, hatnote",
                        "Founder, Relay Systems",
                    ],
                    &name,
                    "quote-role",
                ))
                .to_owned(),
            ),
        });
    }

    if p.docs.is_none() {
        p.docs = Some(DocsData {
            title: Some("The oghi guide".to_owned()),
            sections: DOCS.iter().take(4).map(ToString::to_string).collect(),
        });
    }

    if p.roadmap.is_none() {
        p.roadmap = Some(RoadmapData {
            now: ROADMAP_NOW
                .iter()
                .take(2)
                .map(ToString::to_string)
                .collect(),
            next: ROADMAP_NEXT
                .iter()
                .take(2)
                .map(ToString::to_string)
                .collect(),
            later: ROADMAP_LATER
                .iter()
                .take(2)
                .map(ToString::to_string)
                .collect(),
        });
    }

    if p.event.is_none() {
        p.event = Some(EventData {
            title: format!("{name} meetup — winter edition"),
            date: Some("Dec 04, 2026 · 18:30".to_owned()),
            location: Some(
                (*pick(
                    &["Berlin + online", "Paris + stream", "SF + remote"],
                    &name,
                    "ev-loc",
                ))
                .to_owned(),
            ),
            cta: Some((*pick(&EVENT_CTAS, &name, "ev-cta")).to_owned()),
            speakers: seeded_people(&name, "speakers", 3, false),
        });
    }

    if p.compare.is_none() {
        p.compare = Some(CompareData {
            title: Some(format!("{name} vs the screenshot pipeline")),
            left: CompareSide {
                name: name.clone(),
                value_display: "110 ms".to_owned(),
                caption: Some("cold render".to_owned()),
                bars: vec![
                    BarRow {
                        label: "p95".to_owned(),
                        value: 140.0,
                        display: Some("140 ms".to_owned()),
                    },
                    BarRow {
                        label: "image".to_owned(),
                        value: 24.0,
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
                        value: 2_400.0,
                        display: Some("2.4 s".to_owned()),
                    },
                    BarRow {
                        label: "image".to_owned(),
                        value: 900.0,
                        display: Some("900 MB".to_owned()),
                    },
                ],
            },
        });
    }

    if p.launch.is_none() {
        p.launch = Some(LaunchData {
            date: "Ships Dec 12".to_owned(),
            milestone: Some("v2.0".to_owned()),
            progress: Some(72),
            cta: Some("Star to get notified".to_owned()),
        });
    }

    if p.sponsors.is_none() {
        p.sponsors = Some(SponsorsData {
            supporters: seeded_people(&name, "sponsors", 6, false),
            count: Some(number(18, 90, &name, "sp-count")),
            goal: Some("100 monthly sponsors".to_owned()),
            cta: Some("Sponsor the work".to_owned()),
        });
    }

    if p.benchmark.is_none() {
        p.benchmark = Some(BenchmarkData {
            title: Some(format!("{name} render throughput")),
            suite: Some("criterion · nightly · 200 samples".to_owned()),
            command: Some("cargo bench --bench render".to_owned()),
            bars: vec![
                BarRow {
                    label: "og card".to_owned(),
                    value: 105.0,
                    display: Some("105 ms".to_owned()),
                },
                BarRow {
                    label: "readme banner".to_owned(),
                    value: 96.0,
                    display: Some("96 ms".to_owned()),
                },
                BarRow {
                    label: "square social".to_owned(),
                    value: 121.0,
                    display: Some("121 ms".to_owned()),
                },
                BarRow {
                    label: "animated webp 36f".to_owned(),
                    value: 240.0,
                    display: Some("240 ms".to_owned()),
                },
            ],
        });
    }

    if p.episode.is_none() {
        p.episode = Some(EpisodeData {
            show: Some((*pick(&EPISODE_SHOWS, &name, "ep-show")).to_owned()),
            title: (*pick(&EPISODE_TITLES, &name, "ep-title")).to_owned(),
            number: Some(format!("#{}", number(96, 60, &name, "ep-num"))),
            duration: Some((*pick(&["42 min", "48 min", "55 min"], &name, "ep-dur")).to_owned()),
            guests: seeded_people(&name, "guests", 2, false),
        });
    }

    if p.org.is_none() {
        p.org = Some(OrgData {
            login: name.clone(),
            name: Some(format!("{name} — open source")),
            repos_count: Some(number(4, 30, &name, "org-repos")),
            focus: vec![
                (*pick(&LANGUAGES, &name, "org-f1")).to_lowercase(),
                "devtools".to_owned(),
                "open-source".to_owned(),
            ],
            members: seeded_people(&name, "members", 6, false),
        });
    }

    // Star momentum: 12 rising buckets with deterministic jitter.
    if p.star_history.is_empty() {
        p.star_history = (1..=12u64)
            .map(|i| {
                let base = i * 8;
                u8::try_from((base + number(0, 12, &name, &format!("sh{i}"))).min(100))
                    .unwrap_or(100)
            })
            .collect();
    }

    if p.funding.is_none() {
        p.funding = Some(crate::parse_funding_yml(&format!("github: {name}\n")));
    }

    // Dependency logos + topics for registry showcases, when the payload
    // carries neither (pure GitHub repos before enrichment).
    if !p.registry_meta.is_object() {
        p.registry_meta = serde_json::json!({});
    }
    if p.registry_meta.get("dependencies").is_none() {
        p.registry_meta["dependencies"] =
            serde_json::json!(["serde", "tokio", "minijinja", "takumi"]);
    }
    if p.registry_meta.get("topics").is_none() {
        p.registry_meta["topics"] = serde_json::json!(["open-source", "devtools", "rendering"]);
    }

    p
}

/// Deterministic contributor list: `count` distinct handles, descending
/// commit counts when `with_contributions` (a leaderboard-shaped strip).
#[allow(clippy::cast_possible_truncation)] // modulo bounds the start index into PEOPLE
fn seeded_people(
    name: &str,
    salt: &str,
    count: usize,
    with_contributions: bool,
) -> Vec<Contributor> {
    let start = (fnv1a(&format!("{name}::{salt}")) as usize) % PEOPLE.len();
    (0..count)
        .map(|i| {
            let handle = PEOPLE[(start + i * 3) % PEOPLE.len()];
            Contributor {
                name: handle.to_owned(),
                avatar_url: String::new(),
                contributions: with_contributions.then(|| {
                    number(
                        240 - u64::try_from(i).unwrap_or(240) * 37,
                        30,
                        name,
                        &format!("{salt}{i}"),
                    )
                }),
            }
        })
        .collect()
}

/// Deterministic release entry: `slot` 0 is the latest.
fn seeded_release(name: &str, slot: usize) -> Release {
    Release {
        tag: format!("v{}", VERSIONS[slot % VERSIONS.len()]),
        published_at: Some(VERSION_DATES[slot % VERSION_DATES.len()].to_owned()),
        title: None,
        highlights: if slot == 0 {
            vec![
                VERSION_NOTES[0].to_owned(),
                (*pick(&VERSION_NOTES, name, "hl")).to_owned(),
            ]
        } else {
            vec![VERSION_NOTES[slot % VERSION_NOTES.len()].to_owned()]
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    /// TDD: seeding fills every content table a template reads.
    #[test]
    fn fills_every_content_table() {
        let seeded = seed_demo(&ProjectData::new("next.js"));
        assert!(seeded.description.is_some());
        assert!(seeded.quote.is_some(), "the testimonial must seed");
        assert!(seeded.post.is_some());
        assert!(seeded.docs.is_some());
        assert!(seeded.roadmap.is_some());
        assert!(seeded.event.is_some());
        assert!(seeded.compare.is_some());
        assert!(seeded.launch.is_some());
        assert!(seeded.sponsors.is_some());
        assert!(seeded.benchmark.is_some());
        assert!(seeded.episode.is_some());
        assert!(seeded.org.is_some());
        assert!(seeded.latest_release.is_some());
        assert_eq!(seeded.versions.len(), 4);
        assert_eq!(seeded.contributors.len(), 6);
        assert_eq!(seeded.star_history.len(), 12);
        assert!(seeded.funding.is_some());
    }

    /// TDD: fill-only — configured content always wins over the seeder.
    #[test]
    fn never_overwrites_configured_data() {
        let mut project = ProjectData::new("myrepo");
        project.quote = Some(QuoteData {
            text: "our own words".to_owned(),
            author: "us".to_owned(),
            role: None,
        });
        project.stars = Some(1);
        project.versions = vec![];
        project.contributors = vec![];
        let seeded = seed_demo(&project);
        assert_eq!(seeded.quote.as_ref().expect("kept").text, "our own words");
        assert_eq!(seeded.stars, Some(1), "configured numbers pass through");
        // Empty vecs are treated as "not configured" and seed.
        assert_ne!(seeded.versions, Vec::new());
        assert_ne!(seeded.contributors, Vec::new());
    }

    /// TDD: determinism — the same name seeds byte-identical data twice,
    /// and different names diverge (not everything lands on pool slot 0).
    #[test]
    fn deterministic_and_diverse() {
        let a = seed_demo(&ProjectData::new("vercel/next.js"));
        let b = seed_demo(&ProjectData::new("vercel/next.js"));
        assert_eq!(a, b, "same name, same seed");

        let c = seed_demo(&ProjectData::new("rust-lang/rust"));
        assert_ne!(a.quote, c.quote, "different names draw different quotes");
    }

    /// TDD: seeded core numbers stay inside plausible bounds.
    #[test]
    fn numbers_are_plausible() {
        let seeded = seed_demo(&ProjectData::new("acme/cli"));
        let stars = seeded.stars.expect("stars");
        assert!((240..=10_040).contains(&stars));
        let downloads = seeded.downloads.expect("downloads");
        assert!((12_000..=492_000).contains(&downloads));
    }
}
