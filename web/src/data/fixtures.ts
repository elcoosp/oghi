/** Seeded demo projects for the shared-source preview (ADR-42 mirrored to
 * the web, ADR-45): the SAME deterministic fill the server applies — FNV-1a
 * over the name picks pool variants, no clocks, no randomness — so a repo
 * preview shows a complete, credible card even fully offline. */

const enc = new TextEncoder();

/** FNV-1a 64-bit — exact mirror of `oghi-core::seed::fnv1a`. */
function fnv1a(input: string): bigint {
  let hash = 0xcbf2_9ce4_8422_2325n;
  const mask = 0xffff_ffff_ffff_ffffn;
  for (const byte of enc.encode(input)) {
    hash = ((hash ^ BigInt(byte)) * 0x100_0000_01b3n) & mask;
  }
  return hash;
}

function pick<T>(pool: readonly T[], name: string, salt: string): T {
  return pool[Number(fnv1a(`${name}::${salt}`) % BigInt(pool.length))] as T;
}

function number(base: number, spread: number, name: string, salt: string): number {
  return base + Number(fnv1a(`${name}::${salt}`) % BigInt(spread));
}

/* ------------------------------------------------------------- seed pools */

const PEOPLE = [
  "sofia", "tcrass", "jorge", "mei", "kostas", "lena", "dmitri", "priya",
  "amara", "nils", "tobias", "iris", "marcus", "yuki",
] as const;

const DESCRIPTIONS = [
  "The fast, premium way to ship social previews",
  "Premium OG images and animated README banners",
  "One identity, every registry, both themes",
  "Social cards your project deserves",
] as const;

const QUOTES = [
  "We replaced a headless-browser farm with this one binary. p95 went from 2.4 seconds to 110 milliseconds.",
  "The cards just look expensive. Our README links get noticeably more clicks and nobody believes it is generated.",
  "Wired it into CI in one afternoon. Every repo in the org ships a matching social card now, no designer in the loop.",
  "One template, every registry, both themes. It is the only image pipeline we have never had to fix after a deploy.",
  "Self-hosted it behind our proxy, pointed our webhooks at it, forgot about it. It has been quietly rendering for months.",
  "The identity layer is the trick — change one accent and all forty cards follow. That is what sold the team.",
] as const;

const POSTS = [
  "Shipping the new renderer: 40% faster cards at the same pixel quality",
  "Why we moved OG image generation out of the browser for good",
  "A field guide to social previews that actually get clicked",
  "One identity layer: how every card stays on-brand automatically",
  "From zero to a full asset pack in a single CI step",
] as const;

const DOCS = [
  "Getting started", "Configuration reference", "CLI and CI usage",
  "Template gallery", "Self-hosting guide",
] as const;

const ROADMAP_NOW = ["Live editor presets", "More registry adapters", "Star-history sparklines"] as const;
const ROADMAP_NEXT = ["Video posters for every card", "Webhook purge keys", "Font packs v2"] as const;
const ROADMAP_LATER = ["Plugin registry", "Team brand kits", "Scheduled snapshots"] as const;

const EVENT_CTAS = [
  "Register on the community page", "RSVP to save a seat", "Add it to your calendar",
] as const;

const EPISODE_SHOWS = ["Rendering Rust", "The Changelog", "Ship It", "DevTools Weekly"] as const;
const EPISODE_TITLES = [
  "OG images without a browser", "The identity layer, explained",
  "Rendering at the edge", "From template to asset pack",
] as const;

const VERSIONS = ["1.4.0", "1.3.2", "1.2.0", "1.1.5"] as const;
const VERSION_DATES = ["2026-10-14", "2026-09-30", "2026-09-02", "2026-08-11"] as const;
const VERSION_NOTES = [
  "New template family + identity polish", "Faster animated WebP encoding",
  "Two new registry adapters", "First stable asset-pack presets",
] as const;

const LANGUAGES = ["Rust", "TypeScript", "Go", "Python", "Elixir", "Ruby"] as const;

const FOCUS = ["rust", "devtools", "og-images", "webperf", "design-systems", "oss"] as const;

/* ------------------------------------------------------------- generator */

export interface SourceShape {
  kind: string;
  parts: string[];
}

/** Builds a canonical seeded ProjectData for a source — the preview-side
 * mirror of `oghi-core::seed_demo` (fill-only, deterministic). */
export function seededProject(source: SourceShape): Record<string, unknown> {
  const [owner, repo] = source.parts;
  const name = repo ?? owner ?? "oghi";
  const org = owner ?? "oghi";
  const lang = pick(LANGUAGES, name, "lang");

  const contributors = PEOPLE.slice(0, 6).map((_person, index) => ({
    name: pick(PEOPLE, name, `person-${index}`),
    avatar_url: "",
    contributions: number(620, 700, name, `contrib-${index}`) - index * 97,
  }));

  const versions = VERSIONS.map((tag, index) => ({
    tag: `v${tag}`,
    published_at: VERSION_DATES[index],
    title: null,
    highlights: [pick(VERSION_NOTES, name, `note-${index}`)],
  }));

  return {
    name,
    description: `${pick(DESCRIPTIONS, name, "desc")} — ${lang} · ${org}`,
    version: VERSIONS[0],
    stars: number(820, 4200, name, "stars"),
    forks: number(48, 380, name, "forks"),
    open_issues: number(3, 34, name, "issues"),
    language: lang,
    license: "MIT OR Apache-2.0",
    downloads: number(12_000, 180_000, name, "downloads"),
    homepage: `https://${org}.dev/${name}`,
    avatar_url: "",
    contributors,
    latest_release: versions[0],
    versions,
    post: {
      title: pick(POSTS, name, "post"),
      author: pick(PEOPLE, name, "author"),
      published_at: "2026-10-12",
      url: `https://${org}.dev/blog`,
    },
    quote: {
      text: pick(QUOTES, name, "quote"),
      author: pick(PEOPLE, name, "quote-author"),
      role: `CTO, ${org}`,
    },
    org: {
      login: org,
      name: `${org} — open source`,
      repos_count: number(6, 40, org, "repos"),
      focus: [pick(FOCUS, org, "focus-1"), pick(FOCUS, org, "focus-2"), pick(FOCUS, org, "focus-3")],
      members: contributors.slice(0, 5).map((c) => ({ name: c.name, avatar_url: "", contributions: null })),
    },
    registry_meta: {
      github: { full_name: `${org}/${name}` },
      topics: [pick(FOCUS, name, "topic-1"), lang.toLowerCase(), "og-images"],
      dependencies: ["takumi", "minijinja", "serde", "tokio"],
    },
    docs: {
      title: `The ${name} guide`,
      sections: [...DOCS],
    },
    roadmap: {
      now: [...ROADMAP_NOW],
      next: [...ROADMAP_NEXT],
      later: [...ROADMAP_LATER],
    },
    event: {
      title: `${name} at RustConf 2026`,
      date: "Nov 14, 2026 · 18:30",
      location: "Berlin + online",
      cta: pick(EVENT_CTAS, name, "cta"),
      speakers: contributors.slice(0, 3).map((c) => ({ name: c.name, avatar_url: "", contributions: null })),
    },
    episode: {
      show: pick(EPISODE_SHOWS, name, "show"),
      number: number(12, 88, name, "ep"),
      title: pick(EPISODE_TITLES, name, "ep-title"),
      guests: contributors.slice(0, 2).map((c) => c.name),
      duration: `${number(38, 46, name, "dur")} min`,
    },
    launch: {
      date: "Ships Nov 30",
      milestone: "v1.0",
      progress: number(58, 41, name, "progress"),
      cta: "Star to get notified",
    },
    sponsors: {
      supporters: PEOPLE.slice(3, 9).map((person) => ({ name: person, avatar_url: "", contributions: null })),
      goal: { progress: number(41, 58, name, "goal"), total: "next milestone" },
    },
    star_history: Array.from({ length: 12 }, (_, index) =>
      number(4, 30, name, `star-${index}`) + index * 3,
    ),
  };
}

/** The canonical parity fixture (dumped from Rust) — used where the preview
 * wants to show exactly what the server's own sample renders. */
export async function parityProject(): Promise<Record<string, unknown>> {
  const mod = await import("./web-parity.generated.json");
  return (mod.default as { project: Record<string, unknown> }).project;
}
