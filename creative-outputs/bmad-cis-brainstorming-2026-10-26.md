# bmad-cis-brainstorming — 2026-10-26

**Workflow:** `bmad-cis-brainstorming` (BS) · **Agent:** Carson, Brainstorming Coach
**Subject:** the next version of **oghi** — the OG social-preview + README-banner platform (Rust render engine, 22 templates, 6 font packs, 8-preset asset packs, live URL grammar, Vite + TypeScript + Tailwind v4 SPA, 5 paid tiers)
**Mode:** progressive — divergent sweeps across seven technique families, then convergence with an impact/effort read and a prioritized shortlist.

---

## Session frame

**How might we** make the next version of oghi the version that turns
curious integrators into *paying, retaining* users — deepening the render
engine's data advantage while the new platform SPA converts and serves
real accounts?

**Where we stand (grounding, not brainstorming):**
- Engine: 22 templates, 14 shared components, style layer (4 styles), font
  layer (6 packs), asset packs (8 presets incl. favicon/badges/videos),
  GitHub enrichment (star history, FUNDING.yml), 420+ tests, deterministic
  rendering with golden pixel hashes.
- Platform: SPA (landing, gallery, pricing, docs, studio, keys, brand kit,
  billing, settings), sessions + OAuth, `/v1/me|usage|renders|render|pack`,
  Lemon Squeezy checkout hooks, 5 tiers ($0 / $7 / $15 / $39 / self-host).
- Standing queue: open-issue graph, CI check status, languages breakdown,
  per-registry icon color mode, Bun first-party fields, dashboard preview
  pane wired to enrichment data.

**Ground rules (Carson's table):** "Yes, and!" every idea before judging ·
quantity breeds quality · wild ideas are raw material, not proposals ·
we converge at the end, not during.

---

## Warm-up — Question Storming *(Deep family)*

Thirty questions in four minutes; the best ones became round seeds.

1. What would make a maintainer check the dashboard every morning?
2. Why do people keep using shields.io badges despite uglier output?
3. What if the image could *change* the day a release ships?
4. What does a $39/mo Team buyer expect that a $7 buyer forgives?
5. What part of the pipeline is still manual that a machine should do?
6. Which of our competitors' users are we one feature away from winning?
7. What data does a repo *already expose* that we don't render yet?
8. What would a DevRel team pay for that a solo maintainer wouldn't?
9. Where does a rendered image *go* after it's made — and can we follow it?
10. What breaks at 10,000 renders/day that works at 100?
11. What would make a user open the studio instead of curl?
12. If we had to lose every template but one, which survives — and what
    does that say about the core job?

*(Seeds: Q1→analytics, Q3→GitHub App automation, Q5→batch/webhooks,
Q9→view analytics, Q10→scale story, Q12→the README banner job.)*

---

## Round 1 — Role Storming *(Theatrical family)*

Five lenses, one build each; "Yes, and" continuations in italics.

**Lens: solo OSS maintainer (the $0→$7 buyer)**
- Auto-pilot mode: connect the repo once; a GitHub App warms and refreshes
  the OG image on every release tag. Zero config forever after.
  - *Yes, and: the App posts a one-line comment on the release with the
    fresh card, proving it worked.*
  - *Yes, and: stale-image protection — if the registry data goes stale
    past 24h, serve the last good render instead of an error.*
- "Release day" checklist card: one dashboard tile showing which of my
  repos still have no OG image set.

**Lens: DevRel / content team (the $15 Pro buyer)**
- Campaign variants: same repo, three headline overrides via query params
  (`?headline=Why%20Rust`), each with its own view counter — split-test
  social thumbnails without touching the config.
  - *Yes, and: the dashboard ranks variants by views so the winner is
    obvious.*
- Brand-kit presets per product line, one-click "apply to all renders".

**Lens: platform lead at a company (the $39 Team buyer)**
- Workspaces: multiple repos and multiple brand kits under one org,
  seat-based access, shared render history and audit trail.
  - *Yes, and: SSO later, but start with invite-by-GitHub-username.*
- API keys with scopes and per-key usage meters — the finance team asks
  "what are we paying for" and the answer is a screenshot.

**Lens: open-source newcomer (the influencer/user)**
- "Remix" button on every gallery card: opens the studio pre-loaded with
  that template + theme + palette; change the repo handle, hit save.
  - *Yes, and: shareable studio state in the URL hash — the remix link IS
    the marketing.*
- Preview-on-GitHub: a browser overlay showing the card where it will
  actually appear (social preview settings page).

**Lens: infra/CTO (the self-host buyer)**
- One-command self-host story: `docker compose up` with S3/Redis env vars
  documented; Helm chart as a follow-up.
  - *Yes, and: a `oghi doctor` command that validates env, cache backend,
    ffmpeg presence, and prints a readiness table.*

---

## Round 2 — SCAMPER *(Structured family)*

One pass per verb against the whole product.

- **Substitute:** serve AVIF/animated-WebP variants behind the same URL
  with content negotiation — smaller bytes for free. *(Also: substitute
  the render trigger — not "on request" but "on webhook", pre-warmed.)*
- **Combine:** merge usage + audit + renders into one "activity" stream
  with filters (the data model already exists across three endpoints).
- **Adapt:** borrow the deploy-preview pattern from Vercel — every studio
  share link gets a frozen preview snapshot so what you shared is what
  you saw, even after edits.
- **Modify:** make the watermark a brand opportunity — free-tier cards
  carry "rendered with oghi.dev" as a *well-designed* chip; it already
  does, but make it click-through-tracked so free users become a channel.
- **Put to other use:** the golden-pixel-hash determinism rig is a
  product: expose a "visual regression" endpoint that diffs two renders
  of the same input (CI users assert their branding didn't drift).
  - *Yes, and: `oghi diff a.png b.png` in the CLI with a wedge image out.*
- **Eliminate:** eliminate the cold-start surprise — a `?warm=1` no-op
  render for CI pipelines; eliminate the "which URL do I paste" moment
  with copy-buttons everywhere data lands.
- **Reverse:** instead of users coming to templates, push rendered cards
  out — a weekly digest email: "your top 3 images this week + what's new
  in the gallery."

---

## Round 3 — Analogous Inspiration *(Creative family)*

Steal the mechanic, not the look.

- **From Stripe (docs as product):** generate a TypeScript SDK from the
  OpenAPI document and embed per-language snippets in the docs tabs.
  Copy-paste is the conversion path.
- **From Cloudinary (transformations in URL):** allow *safe* text-slot
  overrides in the URL grammar (`?title=&tag=`) with per-brand
  allowlists — power users stay in the URL, never open a config.
- **From GitHub itself (the activity grid):** a `commit-activity` /
  contribution-grid template — the most recognizable data shape on the
  internet, and we already bucket star history the same way.
- **From Linear (changelog as marketing):** the product's own changelog
  rendered by its own `changelog` template on the landing page —
  dogfooding as a permanent demo.
- **From Netlify (build plugins):** an official GitHub Action that
  comments the rendered card on every PR that touches branding
  (`oghi.toml`, assets) — review visual changes where code is reviewed.
- **From Vercel (analytics you actually read):** a privacy-safe view
  beacon (1×1, no cookies, aggregate-only) on served images → "most
  viewed renders" in the dashboard. Nobody else in this niche has it.

---

## Round 4 — Brainwriting 6-3-5 *(Collaborative family)*

Three passes; each build mutates the previous row.

| Seed | Pass 2 build | Pass 3 build |
|---|---|---|
| Batch render API (`POST /v1/render/batch`) | returns a manifest of URLs + statuses, not blobs — zip download optional | plus idempotency keys so CI retries never double-bill |
| Cache purge endpoint | scoped to brand kit or template, not just URL | plus a "revalidate all after brand edit" one-tap in the dashboard |
| Languages breakdown enrichment | `ui.lang_bars` component (horizontal, token-driven) | feeds `repo-pulse` template AND the dashboard preview pane |
| CI check status enrichment | pass/fail chip with the branch named | turns `repo-pulse` into a "merge readiness" card |
| Open-issue graph enrichment | sparkline grammar reused from star history | "good first issue" counter chip for newcomer-friendly repos |
| Per-registry icon color mode | `?icons=mono|brand` URL param | brand mode pulls official Simple Icons colors for known brands |

---

## Round 5 — Reverse Brainstorming *(Wild family)*

**"How could we make users abandon oghi within a week?"** — then invert.

1. "The free tier renders but they never see why to pay." → invert: the
   free tier *experiences* one premium feature for 48h (e.g. asset packs)
   with a visible countdown. *(Honest trial, no dark patterns.)*
2. "Their branding changes and the images silently drift." → invert:
   brand-diff alerts — when a re-render changes pixels beyond a
   threshold, email the account.
3. "They can't tell whether the image they shipped is the image they
   tested." → invert: every image carries a content hash header
   (`x-oghi-render`) and the dashboard shows which hash each URL served
   when.
4. "The API fails opaquely at 2 a.m." → invert: every error envelope
   already has code/message/hint — publish the codes as a documented
   error index page.
5. "Pricing feels arbitrary." → invert: the usage page shows the exact
   counter per tier limit with "you are at 62% of Maker renders" honesty.

---

## Round 6 — Assumption Busting *(Deep family)*

Four assumptions we run on; each gets a challenge and a consequence.

- **"Templates are ours."** Challenge: third-party template packs loaded
  from `OGHI_TEMPLATES_DIR` with the same component library sandboxed.
  Consequence: a template ecosystem we don't have to maintain. *(Big bet
  — parking lot.)*
- **"One repo = one image."** Challenge: per-branch images
  (`gh/owner/repo@dev.png`) for staging previews. Consequence: cache-key
  redesign; valuable to teams. *(Parking lot.)*
- **"The dashboard reads our data."** Challenge: dashboard preview pane
  rendering *live* enrichment data (stars, sponsors, CI, languages) —
  the standing queue item, promoted to the shortlist below.
- **"Video is a pack output."** Challenge: `changelog-video`-style motion
  for any template via the entrance presets, gated to paid tiers — the
  tier-aware animation lock in the studio already anticipates this.

---

## Idea pool (affinity clusters)

*(Each idea traces to its round; the pool is the convergence input.)*

**A — Data & rendering depth**
A1. `repo-pulse` template: star sparkline + languages bars + CI chip +
    open-issue graph in one "repo health" card *(R3, R4)*
A2. Languages breakdown enrichment + `ui.lang_bars` *(R4, standing queue)*
A3. CI check status enrichment (pass/fail chip, branch named) *(R4)*
A4. Open-issue graph enrichment (sparkline grammar reuse) *(R4)*
A5. Per-registry icon color mode `?icons=mono|brand` *(R4, standing queue)*
A6. Contribution-grid template from commit activity *(R3)*
A7. Bun first-party registry fields *(standing queue)*
A8. AVIF / negotiated variants *(R2)*
A9. URL text-slot overrides with brand allowlists *(R3)*
A10. Diff endpoint + `oghi diff` visual regression *(R2)*

**B — Platform, money, trust**
B1. Team workspaces v1: org, seats, shared brand kits + history *(R1)*
B2. Scoped API keys with per-key meters *(R1)*
B3. Batch render API + idempotency keys *(R4)*
B4. Cache purge + "revalidate after brand edit" *(R4)*
B5. View analytics beacon + most-viewed dashboard *(R3, R1)*
B6. Render webhooks + GitHub App auto-refresh on release *(R1, R2)*
B7. Usage honesty meters on the usage page *(R5)*
B8. Brand-diff alerts *(R5)*
B9. Content-hash header + served-hash history *(R5)*
B10. Documented error-code index *(R5)*
B11. Free-tier 48h premium taste *(R5)*
B12. Weekly digest email with top renders *(R2)*

**C — Distribution & integrations**
C1. GitHub App: install → brand auto-fill + release-triggered warm cache
    *(R1)*
C2. GitHub Action PR comment with the rendered card *(R3)*
C3. Studio share links / "remix this card" *(R1)*
C4. Dashboard live preview pane with enrichment data *(R6, standing queue)*
C5. Browser overlay preview on GitHub *(R1)*

**D — DX**
D1. TypeScript SDK generated from openapi.yaml *(R3)*
D2. Per-language snippet tabs in docs *(R3)*
D3. Dogfooded changelog section on the landing page *(R3)*
D4. `oghi doctor` self-host readiness check *(R1)*
D5. Docker Compose / S3 / Redis self-host guide *(R1)*

---

## Convergence — impact / effort read

*(Impact on "paying, retaining users" · Effort includes tests + docs.
●●● high / ●●○ medium / ●○○ low.)*

| Idea | Impact | Effort | Verdict |
|---|---|---|---|
| A1 repo-pulse (via A2+A3+A4) | ●●● | ●●○ | **shortlist** |
| A5 icon color mode | ●●○ | ●○○ | **shortlist** |
| B5 view analytics | ●●● | ●●○ | **shortlist** |
| B3 batch API | ●●● | ●●○ | **shortlist** |
| B4 cache purge | ●●○ | ●○○ | **shortlist** |
| B1 team workspaces v1 | ●●● | ●●● | staged — v1 slice only |
| C1 GitHub App warm-cache | ●●● | ●●● | staged — webhook slice first |
| C3 studio share links | ●●○ | ●●○ | **shortlist** |
| D1 TS SDK + D2 snippets | ●●○ | ●●○ | **shortlist** |
| C4 dashboard preview pane | ●●○ | ●○○ | **shortlist** |
| A8 AVIF variants | ●●○ | ●●○ | parking lot |
| A9 URL text slots | ●●○ | ●●○ | parking lot |
| A10 diff endpoint | ●●○ | ●●○ | parking lot |
| A6 contribution grid | ●●○ | ●●○ | parking lot |
| B6 webhooks full | ●●● | ●●● | staged behind C1 slice |
| B1 rest / B8 / B9 / B10 / B11 / B12 / C2 / C5 / D3 / D4 / D5 / A7 | — | — | parking lot |

---

## The next-version shortlist (v0.10 "pulse")

1. **`repo-pulse` template + enrichment round 2** — languages breakdown,
   CI check status, open-issue graph; `ui.lang_bars` component; the
   standing queue cashes out as the flagship new card.
2. **View analytics** — privacy-safe aggregate beacon on served images,
   most-viewed renders in the dashboard; the only player in the niche
   that tells users what their images *did*.
3. **Batch render API + cache purge** — Pro/Team-tier API substance:
   `POST /v1/render/batch` with idempotency keys, `PURGE` scoped to brand
   kit or template.
4. **Per-registry icon color mode** — `?icons=mono|brand`, quick win from
   the standing queue.
5. **Studio share links ("remix")** — studio state serialized into the
   URL hash; every gallery card gets a remix button. The viral loop.
6. **Dashboard live preview pane** — the studio's live card fed by real
   enrichment data (stars, sponsors, CI, languages) — the standing
   "dashboard preview pane" item.
7. **TypeScript SDK + docs snippets** — generated from the existing
   OpenAPI document; per-language tabs lower the paste barrier.
8. **Team workspaces v1 slice** — one org, invited seats, shared brand
   kits and render history; SSO and billing granularity deliberately
   deferred to v0.11.
9. **GitHub App slice: release-triggered warm cache** — subscribe to
   `release` events, pre-warm the repo's URLs; auto-comment on the
   release. Full App scope (brand auto-fill, README rewrite) stays
   staged.

**Why this set wins the version:** items 1-2 deepen the data moat;
3-4-9 give paid tiers honest, demonstrable substance; 5-6 make the
platform sticky and shareable; 7 meets integrators where they paste.
Together they answer the session question: *check it every morning*
(2, 6, 9), *pay without hesitation* (3, 4, 8), *tell other people*
(1, 5, 7).

## Parking lot (v0.11+ candidates, in capture order)

AVIF negotiation · URL text-slot overrides · diff/visual-regression
endpoint · contribution-grid template · full GitHub App (brand auto-fill,
README rewrite) · brand-diff alerts · content-hash history · error-code
index · free-tier 48h taste · weekly digest · PR-comment Action · browser
overlay · landing changelog section · `oghi doctor` · Compose/S3/Redis
guide · Bun first-party fields · third-party template packs · per-branch
images · SSO · Helm chart.

---

*Session facilitated per the Creative Intelligence Suite brainstorming
workflow (Carson, Brainstorming Coach). Raw rounds preserved above for
re-mining; convergence is a recommendation, not a commitment.*
