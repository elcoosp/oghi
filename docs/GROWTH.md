# Growth & Monetization Plan — making oghi a product people pay for

> Companion to `docs/ANALYTICS.md` (the measurement layer) and `docs/SPEC.md`
> §6.8 (the billing ladder). This document is the strategy: who pays, why
> they pay, which loops grow the product, and what to build next — ranked
> by impact per unit of effort.

## 1. Who actually pays for OG images (and why)

Nobody wakes up wanting "an OG image service". They want **more clicks on
the links they already share** — repo READMEs, HN launches, dev.to posts,
Slack/Twitter/LinkedIn shares. The people with that pain and a budget:

1. **Indie maintainers** shipping a library or CLI as a side project. They
   judge success in stars and downloads; a polished social card is the
   cheapest possible upgrade to how their project "dresses". This is the
   Maker ($3) persona — price like a coffee topping, never like a SaaS seat.
2. **Small teams / OSS-first startups** whose repos are a sales surface.
   They want identity consistency (Brand Kit), automation (API keys, CI),
   and to never think about images again. This is the Pro ($7) persona.
3. **Companies with compliance/self-host needs** — the Enterprise story:
   one binary, their VPC, air-gapped registries. Quoted, not self-served.

The willingness-to-pay trigger is **vanity + convenience**, not storage or
API calls. Every feature decision below is judged against "does it make a
maintainer's repo look undeniably better in a share preview, or save them
a recurring chore?"

## 2. The growth loops (already built — lean on them)

- **Watermark flywheel.** Free-tier renders carry the `oghi` watermark on
  every image shared across the internet. Each shared card is an ad whose
  viewer is exactly the persona in §1. Removing the watermark is the first
  thing a happy free user pays for — the freemium hook is the product.
- **GitHub Action + CLI distribution.** `action/action.yml` and
  `oghi render` put the product where developers already are (CI). Every
  install is a screenshot away from a paid tier, and CI users hit meters
  fastest (a monorepo regenerating cards on every release burns 30 free
  renders in a week — by design).
- **Programmatic SEO.** Fourteen registry adapters × 68 templates means
  millions of legitimate permalink pages (`/owner/repo`, `/npm/pkg`, …).
  Each is indexable, each renders a live image, each links to the
  playground. This is the cheapest acquisition channel the product owns.
- **Asset packs as artifact marketing.** The generated packs (badges,
  video clips, embed snippets) end up committed into users' repos —
  READMEs become durable, public, linked showcases of the tool.

## 3. The money levers, ranked

| # | Lever | Tier | Why it converts | Status |
|---|-------|------|-----------------|--------|
| 1 | Watermark removal | Maker | Instant, visible payoff; annoyance is felt every time a card is shared | ✅ shipped |
| 2 | API keys + CI usage | Maker | Automation is the habit loop; CI volume outgrows free meters fast | ✅ shipped |
| 3 | Pro animation presets (6) | Pro | The demo sells it; animated WebP cards are still rare on GitHub | ✅ shipped |
| 4 | Brand Kit (identity lock-in) | Pro | Recurring value: set once, every future render inherits it; switching costs grow monthly | ✅ shipped |
| 5 | Audit scans | Pro unlimited | Unique data (repo card hygiene); the "only we have this" moat | ✅ shipped |
| 6 | Usage meters (30 → 1k → 25k) | all | Expansion revenue without sales: successful projects simply render more | ✅ shipped |
| 7 | **Impressions analytics on live URLs** | Pro | "Your cards were served 41,203 times this month" is the retention + upgrade argument nobody else has | 🆕 analytics foundation shipped (`og_render` events + funnel) — add per-image serve counters next |
| 8 | Custom seed colors / font packs beyond the bundled six | Maker/Pro | Self-expression; the playground makes the gap obvious | 🆕 custom accents ship today via `?accent=`/Brand Kit; custom font dirs are an Enterprise lever (`OGHI_FONTS_DIR`) |
| 9 | Annual pricing (2 months free) | Maker/Pro | Halves churn events; Lemon Squeezy supports variants natively | ⏳ next |
| 10 | Template marketplace (community themes) | rev-share | Long-term moat: ecosystem > product | ⏳ later |

## 4. What would make the product genuinely awesome (prioritized)

Effort: S ≤ half a day, M ≤ 2 days, L longer. Impact: high/med/low.

### Tier 1 — do next (high impact, small-to-medium effort)

1. **Per-image impression counters + "Cards served" widget** (M, high).
   Count live-URL serves per owner/repo in the existing quota counter
   infrastructure and surface it on the dashboard and in the rendered
   history. This converts the invisible value (traffic the images earn)
   into the visible reason to subscribe. The analytics plumbing shipped
   with this milestone (Umami `og_render` events, funnel events) is the
   measurement half; this adds the product half.
2. **Sitemap + programmatic SEO pass** (S, high). Emit `sitemap.xml`
   covering the landing + top registries, give permalink pages real
   `<title>`/`<meta name=description>` from registry data, add
   JSON-LD `SoftwareApplication`. Millions of pages are already
   reachable; this makes them rank.
3. **Time-to-first-image under 60 seconds** (S, high). Landing CTA "try
   your repo right now" prefills the playground from the URL the visitor
   typed (no account, no OAuth until save). Every extra second before the
   first "wow" is lost conversion. Track the funnel
   (`templates_gallery_open → studio_open → export_copy_snippet`) — the
   events shipped today measure exactly this.
4. **Annual variants + a "supporter" tip jar** (S, med). Annual Maker/Pro
   with 2 months free; a $10 one-time "supporter" badge on the dashboard
   for people who want to back the tool without a subscription.

### Tier 2 — build after (medium impact, medium effort)

5. **Per-page OG from frontmatter** (M, med): `?title=&subtitle=` overrides
   on live URLs (validated, length-capped), so one card template serves a
   whole docs site. Upgrades the API from "image CDN" to "image function".
6. **README badge → live preview loop** (S, med): the generated badge pack
   already lands in repos; make each badge link to that card's permalink
   with a small "made with oghi" landing. Closes the loop from artifact
   back to site.
7. **Landing social proof** (S, med): a "cards served this month" counter
   (from impression counters) + 6 real template examples rendered live on
   the landing page — the product should demonstrate itself with itself.
8. **Alerting in Audit** (M, med): weekly digest email/`oghi doctor`
   output for Audit findings. Recurring touchpoint = retention.

### Tier 3 — moat builders (later)

9. **Template marketplace** with community themes and revenue share.
10. **Figma / Canva plugin** reading the same `/v1` API.
11. **Organization repos** (Enterprise): repo-scoped brand kits and
    per-repo keys without seat pricing — the "team plan without teams".

## 5. Pricing psychology (why the current ladder works)

- **$3 / $7, not $7 / $39.** OG images are a rendering problem, not a
  sales problem; the Rust renderer makes marginal cost ~zero, so price is
  a signal, not a paywall. The FAQ on `/pricing` says this out loud —
  honesty is the differentiator against enterprise-priced competitors.
- **One account, one price.** Seats and pooled quotas (the retired Team
  tier) were friction nobody asked for; solo maintainers are the ICP.
- **Free is genuinely useful** (watermarked, live URLs, unlimited CDN
  traffic) — free users are the distribution channel, so the free tier is
  a marketing budget, not a loss.
- **Enterprise = self-host** — the same binary, their infrastructure.
  This converts "we can't use your cloud" into a sales call instead of a
  lost user, at zero extra engineering.

## 6. Metrics that matter (all measurable with the shipped analytics)

1. **Activation**: visitor → first render (`studio_open` →
   `export_copy_snippet`). Target: >25% of studio opens end in a copy.
2. **Watermark friction conversion**: `upgrade_cta_click` → `checkout_start`
   → paid (Lemon Squeezy webhook). Watch the click→checkout drop-off —
   that gap is pricing-page copy work.
3. **Expansion**: dynamic-render meter consumption per tier over time
   (server quota counters + `og_render` events).
4. **Retention**: monthly active renderers; Brand Kit adoption is the
   leading indicator (identity lock-in → 90-day retention).
5. **Loop health**: watermarked shares seen in the wild vs. new signups
   (cohort the `pricing_view` event against the render counter).

## 7. 30 / 60 / 90 day plan

- **Day 0 (this milestone)**: CI/CD pipeline live (lint, tests, goldens,
  web build, audits, CodeQL, Dependabot); release automation (binaries,
  crates.io, GHCR Docker); first-party Umami analytics wired end-to-end
  (server + SPA funnel events); strict CSP, security headers, constant-
  time webhook verification; deps current.
- **Day 30**: impressions counters + dashboard widget; sitemap + SEO
  pass; annual variants; landing social proof.
- **Day 60**: frontmatter OG overrides; Audit digests; badge→permalink
  loop; first A/B of pricing-page copy using funnel analytics.
- **Day 90**: template marketplace RFC; Figma plugin spike; review
  pricing against observed conversion (the data now exists to do this
  honestly).
