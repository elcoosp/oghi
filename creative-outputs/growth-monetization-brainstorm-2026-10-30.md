# growth & monetization brainstorm — 2026-10-30

**Session:** follow-up to `bmad-cis-brainstorming-2026-10-26.md` (feature
lens). This one asks a narrower question: **what makes people actually pay
— and what did we ship today to find out?**

**Context:** the ladder is now Free $0 / Maker $3 / Pro $7 / Enterprise
(Team retired). Live URLs are free forever; money is in dynamic renders,
branding and automation. The gap was never features — it was
**instrumentation** (we couldn't see the funnel) and **distribution**
(the product had no built-in growth loop).

---

## 1. The conversion physics of this product

Money in this niche follows a mechanical path; every step must be
measurable before it can be improved:

```
sees a card in the wild ─→ lands on oghi.dev ─→ tries a live URL or studio
──→ embeds (watermarked) ─→ hits a limit / resents the watermark ─→ $3
──→ needs brand kit + animations + API ─→ $7 ─→ needs scale/SLA ─→ quoted
```

Two structural insights fall out of it:

1. **The embed IS the ad.** Every watermarked card on a real repo is an
   impression on the exact audience (maintainers, their visitors) that
   buys. The watermark must stay — and should be a *delightful* chip, not
   a scar (SCAMPER "modify" from the 10-26 session, now validated by the
   funnel above).
2. **The pricing trigger is resentment, not generosity.** $3 is priced to
   be below the moment someone would rather self-host than pay — the
   ladder's job is to be *easier* than the alternative at the exact
   moment the watermark or the 30-render cap bites.

**But none of this is tunable while blind.** Hence today's work.

## 2. Shipped today: the measurement layer (analytics)

Self-hosted Umami (OSS, cookieless) is now a first-class subsystem —
`docs/ANALYTICS.md`, `deploy/docker-compose.yml`,
`crates/oghi-server/src/analytics.rs`, SPA `lib/analytics.ts`:

- **First-party tracker** via a whitelisted same-origin proxy
  (`/analytics/script.js` → Umami), config delivered at runtime by
  `GET /v1/bootstrap` — no build-time coupling, off = invisible.
- **Server-side funnel events** (fire-and-forget, can never tax the
  render path): `live_image` (fresh serves), `api_render` (with tier),
  `pack_fetch` (CI/automation adoption).
- **Client events**: `checkout_click` (plan + surface),
  `studio_render` (template, format, via), `login_click`, plus
  hash-router pageviews.

**Readouts this unlocks immediately:**

| Question | Where to look |
|---|---|
| Which surface converts: pricing page vs billing page? | `checkout_click` by `from` |
| Which plan do buyers want? | `checkout_click` by `plan` |
| Which templates drive API adoption? | `api_render` + `studio_render` by `template` |
| Do studios become embedders? | `studio_render` → `live_image` path pairing |
| Is the CI/Action story landing? | `pack_fetch` volume + UA mix |

## 3. Idea pool — monetization levers (impact × effort)

*(●●● high / ●●○ med / ●○○ low — effort includes tests + docs)*

**A. Conversion levers (turn free users into $3)**

| Idea | Impact | Effort | Note |
|---|---|---|---|
| A1. Usage honesty meters on `/v1/usage` + dashboard ("62% of Maker renders used") | ●●● | ●○○ | Inverse-brainstorm R5 item; trust = conversion |
| A2. 429 response teaches the fix: link straight to checkout variant | ●●● | ●○○ | Hints exist; add `checkout` URL field to the 429 envelope |
| A3. Watermark → A/B the chip copy ("rendered with oghi.dev" vs "oghi.dev — free OG cards") | ●●○ | ●○○ | The embed is the ad; measure `checkout_click` by referrer |
| A4. Free-tier 48h premium taste (asset packs) with visible countdown | ●●○ | ●●○ | Honest trial, no dark patterns (R5) |
| A5. Price-anchor the Enterprise card with a real "from $49" | ●●○ | ●○○ | "quoted" hides the category; anchoring lifts middle-tier picks |

**B. Value levers (make $7 feel inevitable)**

| Idea | Impact | Effort | Note |
|---|---|---|---|
| B1. `repo-pulse` flagship card (languages + CI + issues + stars in one) | ●●● | ●●○ | Shortlist #1 from 10-26; the "check it every morning" pull |
| B2. View analytics: per-URL serve counters + most-viewed dashboard | ●●● | ●●○ | The only niche player that says what images DID; pure Pro retention |
| B3. Brand-diff alerts (email when a re-render changes pixels) | ●●○ | ●●○ | Fears of silent drift kill embeds |
| B4. Scoped API keys with per-key meters | ●●○ | ●●○ | "What are we paying for" → a screenshot |
| B5. `?icons=mono\|brand` quick win | ●●○ | ●○○ | Standing queue |

**C. Distribution levers (the loop that compounds)**

| Idea | Impact | Effort | Note |
|---|---|---|---|
| C1. Studio share links ("remix this card") — state in the URL hash, gallery button | ●●● | ●●○ | Every card is a template ad; the viral loop |
| C2. GitHub App slice: release-triggered warm cache + release comment with the card | ●●● | ●●● | Post where maintainers already are |
| C3. PR-comment Action: render branding diffs on PRs | ●●○ | ●●○ | Review visuals where code is reviewed |
| C4. Weekly digest: "your top images + what's new" | ●●○ | ●●○ | Needs B2 counters first |
| C5. Gallery SEO: template pages with real rendered examples (dogfooded) | ●●○ | ●○○ | The gallery exists; make it crawlable |

## 4. Converged: the next three shippable levers

1. **A1+A2 (honesty meters + checkout-linked 429s)** — a day of work on
   data that already exists (`quota`, `checkout`); converts the moment of
   pain into the moment of purchase.
2. **C1 (studio remix links)** — the only lever that compounds without
   spend; pairs with C5 so every remix lands on an indexed gallery page.
3. **B2 (view analytics)** — now that the analytics subsystem exists, a
   Redis-backed per-URL counter + one dashboard panel is a small build
   with outsized Pro retention; it also feeds C4.

Everything else holds position on the 10-26 shortlist (`repo-pulse`,
batch API, TS SDK) — sequencing note: **measure (shipped today) → convert
(A1/A2) → loop (C1) → retain (B2)**, then deep features.

## 5. Pricing guardrails (unchanged, validated)

- Free stays unlimited-live-URLs — the embed channel is the business.
- $3/$7 must never require a sales conversation; Enterprise quoted ≥ $49.
- No seats, no "contact us" friction below Enterprise (Team's lesson).
- Any experiment that adds dark patterns (fake timers, hidden cancels)
  loses by default — trust is the product's only durable moat in a
  commodity niche.

---

*Implements today: measurement layer (§2). Next: §4 items in order.
Raw ideas preserved for re-mining; convergence is a recommendation.*
