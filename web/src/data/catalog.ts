/** Offline-first product catalog — mirrors the Rust gallery (`oghi.toml`
 * metadata), the ADR-33/35/36 identity layers and the ADR-37 asset packs.
 * `GET /v1/templates` overrides names/descriptions when a backend answers. */

export interface TemplateMeta {
  id: string;
  name: string;
  description: string;
  animations: string[];
  presets: string[];
  tags: string[];
}

/** The 22-template gallery, stable order (oghi-templates::ids()). */
export const TEMPLATES: TemplateMeta[] = [
  { id: "repo-classic", name: "Repo Classic", description: "Classic repository card: avatar, description, stats and language chip.", animations: ["entrance-rise"], presets: ["og", "x", "linkedin", "readme", "square"], tags: ["repo"] },
  { id: "repo-gradient", name: "Repo Gradient", description: "Brand-gradient card with glass stat panels; count-up, entrance-rise and gradient-spin animations.", animations: ["entrance-rise", "count-up", "gradient-spin"], presets: ["og", "x", "square"], tags: ["repo"] },
  { id: "repo-minimal", name: "Repo Minimal", description: "Typographic monochrome card: oversized name, hairline rule, slash-separated stats.", animations: ["entrance-rise"], presets: ["og", "x", "linkedin", "readme", "square"], tags: ["repo"] },
  { id: "repo-terminal", name: "Repo Terminal", description: "Shell-session card: gh repo view output with staggered reveal, blinking cursor and a shimmer sweep across the command line.", animations: ["terminal-type", "shimmer"], presets: ["og", "x", "linkedin", "readme", "square"], tags: ["repo"] },
  { id: "repo-contributors", name: "Repo Contributors", description: "Census card: ranked contribution ledger with share bars, commit counts and a carousel option.", animations: ["entrance-rise", "carousel"], presets: ["og", "x", "linkedin"], tags: ["repo", "community"] },
  { id: "package-card", name: "Package Card", description: "Package card: version chip, download counter, language and license.", animations: ["count-up"], presets: ["og", "x", "square", "readme"], tags: ["package"] },
  { id: "org-card", name: "Org card", description: "Organization overview: repos count, focus chips and member carousel.", animations: ["entrance-rise"], presets: ["og", "readme"], tags: ["org"] },
  { id: "blog-post", name: "Blog post", description: "Featured post hero: title, author, date and a brand-gradient band.", animations: ["entrance-rise"], presets: ["og", "x"], tags: ["content"] },
  { id: "changelog", name: "Changelog", description: "Recent versions list: tag chips, dates and headline notes.", animations: ["entrance-rise"], presets: ["og"], tags: ["content"] },
  { id: "changelog-video", name: "Changelog video", description: "Animated changelog poster: version rail entering row by row — the motion-first sibling of `changelog`.", animations: ["entrance-rise"], presets: ["og"], tags: ["content"] },
  { id: "release-notes", name: "Release Notes", description: "Latest-release card: tag, title, date and changelog highlights.", animations: ["entrance-rise"], presets: ["og", "x", "linkedin"], tags: ["content"] },
  { id: "docs-card", name: "Docs card", description: "Documentation portal OG: docs title, description and a numbered table of contents.", animations: ["entrance-rise"], presets: ["og"], tags: ["content"] },
  { id: "roadmap-card", name: "Roadmap card", description: "Public roadmap OG: Now / Next / Later status rail with signal dots and a follow line.", animations: ["entrance-rise"], presets: ["og"], tags: ["content"] },
  { id: "quote", name: "Quote", description: "Testimonial card: citation, attribution and source project.", animations: ["entrance-rise"], presets: ["og", "square"], tags: ["content"] },
  { id: "event-card", name: "Event card", description: "Meetup / conference OG: title, date + location chips, speaker stack and a call to action.", animations: ["entrance-rise"], presets: ["og", "square"], tags: ["content"] },
  { id: "podcast-episode", name: "Podcast episode", description: "Episode OG: show eyebrow, play chrome, episode title, guest stack, duration chip and a waveform footer.", animations: ["entrance-rise"], presets: ["og", "square"], tags: ["content"] },
  { id: "compare-card", name: "Compare card", description: "X vs Y benchmark duel: two stat-hero contender columns with supporting bars over a VS seam.", animations: ["entrance-rise"], presets: ["og"], tags: ["repo"] },
  { id: "benchmark-report", name: "Benchmark report", description: "Full benchmark sheet: measured bars, suite caption and a methodology terminal footer.", animations: ["entrance-rise", "count-up"], presets: ["og"], tags: ["repo"] },
  { id: "launch-countdown", name: "Launch countdown", description: "Release-day poster: milestone eyebrow, display title, date chip, readiness rail and a star CTA.", animations: ["entrance-rise", "count-up"], presets: ["og", "x"], tags: ["content"] },
  { id: "sponsor-wall", name: "Sponsor wall", description: "Support-the-work OG: supporter monogram grid, headline count, goal line and a sponsor CTA.", animations: ["entrance-rise"], presets: ["og", "square"], tags: ["community"] },
  { id: "profile-banner", name: "Profile Banner", description: "Wide README banner: identity, description and inline stats in one band.", animations: ["entrance-rise"], presets: ["readme", "og", "x"], tags: ["org"] },
  { id: "component-lab", name: "Component Lab", description: "Capability sheet: browser frame, build log, stat hero, native badges, dependency strip — the showcase card.", animations: [], presets: ["og"], tags: ["repo"] },
];

/** Registry kinds with the id parts their live URL expects (openapi §images). */
export interface RegistryKind {
  id: string;
  label: string;
  /** Input parts, left to right; `{id}` joins them with the kind's separator. */
  parts: { placeholder: string; label: string }[];
  example: string;
}

export const REGISTRIES: RegistryKind[] = [
  { id: "gh", label: "GitHub", parts: [{ placeholder: "owner", label: "Owner" }, { placeholder: "repo", label: "Repository" }], example: "gh/vercel/next.js" },
  { id: "npm", label: "npm", parts: [{ placeholder: "package", label: "Package" }], example: "npm/typescript" },
  { id: "crates", label: "crates.io", parts: [{ placeholder: "crate", label: "Crate" }], example: "crates/tokio" },
  { id: "pypi", label: "PyPI", parts: [{ placeholder: "package", label: "Package" }], example: "pypi/requests" },
  { id: "docker", label: "Docker Hub", parts: [{ placeholder: "owner", label: "Owner" }, { placeholder: "image", label: "Image" }], example: "docker/library/alpine" },
  { id: "brew", label: "Homebrew", parts: [{ placeholder: "formula", label: "Formula" }], example: "brew/ripgrep" },
  { id: "vscode", label: "VS Code", parts: [{ placeholder: "publisher", label: "Publisher" }, { placeholder: "extension", label: "Extension" }], example: "vscode/rust-lang/rust-analyzer" },
  { id: "go", label: "Go", parts: [{ placeholder: "module", label: "Module path" }], example: "go/github.com/gin-gonic/gin" },
  { id: "gems", label: "RubyGems", parts: [{ placeholder: "gem", label: "Gem" }], example: "gems/rails" },
  { id: "nuget", label: "NuGet", parts: [{ placeholder: "id", label: "Package id" }], example: "nuget/Serilog" },
  { id: "hex", label: "Hex", parts: [{ placeholder: "package", label: "Package" }], example: "hex/phoenix" },
  { id: "packagist", label: "Packagist", parts: [{ placeholder: "vendor", label: "Vendor" }, { placeholder: "package", label: "Package" }], example: "packagist/monolog/monolog" },
  { id: "maven", label: "Maven", parts: [{ placeholder: "group", label: "Group id" }, { placeholder: "artifact", label: "Artifact" }], example: "maven/org.apache.commons/commons-lang3" },
  { id: "deno", label: "JSR / Deno", parts: [{ placeholder: "@scope/name", label: "Coordinate" }], example: "deno/@std/path" },
];

/** Registry id → accent swatch (pure display). */
export const REGISTRY_COLOR: Record<string, string> = {
  gh: "#e9edf4",
  npm: "#cb3837",
  crates: "#f74c00",
  pypi: "#3775a9",
  docker: "#2496ed",
  brew: "#fbb040",
  vscode: "#22a6f2",
  go: "#00add8",
  gems: "#cc342d",
  nuget: "#004880",
  hex: "#7c4fc3",
  packagist: "#f28d1a",
  maven: "#c71a36",
  deno: "#70ffaf",
};

/** ADR-33 named palettes (accent identity). */
export const PALETTES: { id: string; label: string; accent: string; accent2: string }[] = [
  { id: "cobalt", label: "Cobalt", accent: "#4d8dff", accent2: "#22d3ee" },
  { id: "ocean", label: "Ocean", accent: "#2dd4bf", accent2: "#0ea5e9" },
  { id: "ember", label: "Ember", accent: "#fb923c", accent2: "#f43f5e" },
  { id: "forest", label: "Forest", accent: "#34d399", accent2: "#84cc16" },
  { id: "rose", label: "Rose", accent: "#fb7185", accent2: "#e879f9" },
  { id: "grape", label: "Grape", accent: "#a78bfa", accent2: "#f472b6" },
  { id: "mono", label: "Mono", accent: "#9aa4b2", accent2: "#e9edf4" },
];

/** ADR-35 styles (chrome language). */
export const STYLES: { id: string; label: string; blurb: string }[] = [
  { id: "graphite", label: "Graphite", blurb: "The default voice — depth physics, glow and mesh." },
  { id: "blueprint", label: "Blueprint", blurb: "Drafting grid, dashed frame, flat surfaces, mono voice." },
  { id: "editorial", label: "Editorial", blurb: "Print spread — near-square radii, bare paper, no physics." },
  { id: "terminal", label: "Terminal", blurb: "CRT scanlines and vignette, full mono voice." },
];

/** ADR-36 font packs. */
export const FONTS: { id: string; label: string; blurb: string }[] = [
  { id: "geist", label: "Geist", blurb: "The default voice — Geist + Geist Mono." },
  { id: "inter", label: "Inter", blurb: "Inter + JetBrains Mono." },
  { id: "ibm-plex", label: "IBM Plex", blurb: "IBM Plex Sans + Mono." },
  { id: "space-grotesk", label: "Space Grotesk", blurb: "Space Grotesk + Space Mono." },
  { id: "jetbrains-mono", label: "JetBrains Mono", blurb: "Full mono voice." },
  { id: "geist-mono", label: "Geist Mono", blurb: "Geist Mono voice." },
];

/** SPEC §11 animation presets (tier-gated server-side). */
export const ANIMATIONS: { id: string; label: string; blurb: string }[] = [
  { id: "entrance-rise", label: "Entrance rise", blurb: "Fade + slide-up, sequenced, freeze on final frame." },
  { id: "count-up", label: "Count up", blurb: "Numbers count from 0 to their real value." },
  { id: "shimmer", label: "Shimmer", blurb: "Light sweep across terminal command lines." },
  { id: "gradient-spin", label: "Gradient spin", blurb: "Slow rotating gradient background." },
  { id: "carousel", label: "Carousel", blurb: "Contributor avatars carousel." },
  { id: "terminal-type", label: "Terminal type", blurb: "Terminal typing + blinking cursor." },
];

/** SPEC §6.4 dimension presets. */
export const DIMENSIONS: { id: string; label: string; w: number; h: number }[] = [
  { id: "og", label: "Open Graph", w: 1200, h: 630 },
  { id: "x", label: "X / Twitter", w: 1600, h: 900 },
  { id: "linkedin", label: "LinkedIn", w: 1200, h: 627 },
  { id: "readme", label: "README banner", w: 1280, h: 320 },
  { id: "square", label: "Square", w: 1080, h: 1080 },
];

export const STATIC_FORMATS = ["png", "jpg", "webp", "svg"] as const;
export const ANIMATED_FORMATS = ["webp", "gif", "apng"] as const;

/** ADR-37 asset-pack presets (the standardized developer kit). */
export const PACK_PRESETS: { id: string; label: string; blurb: string; outputs: string }[] = [
  { id: "og", label: "og", blurb: "Open Graph card", outputs: "1200×630 + 1600×840 · png/jpg/webp" },
  { id: "github", label: "github", blurb: "GitHub social preview", outputs: "1280×640 · png/jpg/webp" },
  { id: "readme", label: "readme", blurb: "README banner (static)", outputs: "1280×400 + 2560×800@2x · png/webp" },
  { id: "readme-animated", label: "readme-animated", blurb: "README banner (motion)", outputs: "1280×400 · gif/apng/mp4/webm + poster" },
  { id: "square", label: "square", blurb: "Square social assets", outputs: "512 + 1024 · png/webp" },
  { id: "terminal", label: "terminal", blurb: "Terminal demo clip", outputs: "960×600 + 1200×675 · static + animated" },
  { id: "badge", label: "badge", blurb: "Shields-style badges", outputs: "version + license · SVG + PNG 20/28/32" },
];

/** Parses a pasted `gh/owner/repo`-style source into its parts. */
export function parseSource(input: string): { kind: string; parts: string[] } | null {
  const trimmed = input.trim().replace(/^\/+|\/+$/g, "");
  if (!trimmed) return null;
  const slash = trimmed.indexOf("/");
  if (slash <= 0) return null;
  const kind = trimmed.slice(0, slash).toLowerCase();
  const rest = trimmed.slice(slash + 1).split("/").filter(Boolean);
  const known = REGISTRIES.find((r) => r.id === kind);
  if (!known || rest.length !== known.parts.length) return null;
  return { kind, parts: rest };
}

/** Builds a canonical source string from kind + parts. */
export function buildSource(kind: string, parts: string[]): string {
  return `${kind}/${parts.join("/")}`;
}
