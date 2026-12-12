/** Pricing ladder — mirrors `oghi-billing::Tier` (the server is the source
 * of truth at runtime; this is the marketing + billing-page projection).
 * v2: Team was retired — seats and pooled quotas were friction nobody
 * asked for. One account, one price, priced like a tool. */

export interface Plan {
  id: "free" | "maker" | "pro" | "enterprise";
  name: string;
  price: string;
  cadence: string;
  blurb: string;
  cta: string;
  featured?: boolean;
  highlights: { label: string; value: string }[];
  features: string[];
}

export const PLANS: Plan[] = [
  {
    id: "free",
    name: "Free",
    price: "$0",
    cadence: "forever",
    blurb: "Live URLs for every public repo — watermarked.",
    cta: "Start free",
    highlights: [
      { label: "Dynamic renders", value: "30 / mo" },
      { label: "Audit scans", value: "3 / mo" },
      { label: "API keys", value: "—" },
    ],
    features: [
      "Live image URLs, unlimited CDN traffic",
      "22 templates · 4 styles · 7 palettes",
      "Entrance-rise + count-up animations",
      "oghi watermark on renders",
      "Playground + asset-pack manifests",
    ],
  },
  {
    id: "maker",
    name: "Maker",
    price: "$3",
    cadence: "per month",
    blurb: "For maintainers shipping their own projects.",
    cta: "Upgrade to Maker",
    featured: true,
    highlights: [
      { label: "Dynamic renders", value: "1,000 / mo" },
      { label: "Audit scans", value: "30 / mo" },
      { label: "API keys", value: "3" },
    ],
    features: [
      "No watermark — clean cards everywhere",
      "API keys for CI: render from any pipeline",
      "CLI (`oghi render|pack`) + GitHub Action",
      "Shimmer sweep on terminal cards",
      "Brand Kit: palette, style, font, footer",
    ],
  },
  {
    id: "pro",
    name: "Pro",
    price: "$7",
    cadence: "per month",
    blurb: "Everything unlocked, still less than lunch.",
    cta: "Upgrade to Pro",
    highlights: [
      { label: "Dynamic renders", value: "25,000 / mo" },
      { label: "Audit scans", value: "Unlimited" },
      { label: "API keys", value: "3" },
    ],
    features: [
      "All 6 animation presets (carousel, terminal-type…)",
      "Unlimited audit scans",
      "Logo upload on every card",
      "Asset packs: badges, video clips, embed snippets",
      "Priority registry cache",
    ],
  },
  {
    id: "enterprise",
    name: "Enterprise",
    price: "Self-host",
    cadence: "quoted",
    blurb: "The single binary, your infrastructure.",
    cta: "Talk to us",
    highlights: [
      { label: "Dynamic renders", value: "Unlimited" },
      { label: "Audit scans", value: "Unlimited" },
      { label: "API keys", value: "3" },
    ],
    features: [
      "Unlimited everything, zero metering",
      "Air-gapped registries supported",
      "OGHI_FONTS_DIR custom brand type",
      "Your domain, your CDN, your data",
    ],
  },
];

/** FAQ shared by the pricing page and the landing. */
export const FAQ: { q: string; a: string }[] = [
  {
    q: "Why are the paid tiers so cheap?",
    a: "Because OG images are a rendering problem, not a sales problem. The Rust renderer is fast and cheap to run, so the price reflects the marginal cost — Maker is $3, Pro is $7, and neither hides seat counts, pooled quotas or contact-sales gates behind the button.",
  },
  {
    q: "What counts as a dynamic render?",
    a: "Every image produced through POST /v1/render or the Studio — the counters in your dashboard are the exact meter. Live image URLs served through the CDN are unmetered; 304 revalidations and playground previews never count.",
  },
  {
    q: "Do the live URLs keep working if I cancel?",
    a: "Yes. The image URL grammar (img.oghi.dev/gh/owner/repo.png) is the free tier by design — cached renders keep flowing with the watermark re-applied on fresh misses.",
  },
  {
    q: "How does billing work?",
    a: "Lemon Squeezy is the merchant of record — oghi never touches card data. Subscribing flips your tier within seconds through signed webhooks; the customer portal link lives in Billing.",
  },
  {
    q: "Can I self-host instead?",
    a: "That is the Enterprise story: the same server binary, your infrastructure, unlimited metering. Point OGHI_WEB_DIST at the platform build and the whole product — this app included — runs from one binary.",
  },
  {
    q: "Which registries are supported?",
    a: "GitHub, npm, crates.io, PyPI, Docker Hub, Homebrew, VS Code Marketplace, Go modules, RubyGems, NuGet, Hex, Packagist, Maven Central and JSR (Deno) — every card template renders from any of them.",
  },
];
