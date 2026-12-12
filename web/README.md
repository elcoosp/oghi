# web — the oghi platform SPA (ADR 40)

The customer-facing platform: **Vite + TypeScript (strict) + Tailwind v4**,
zero runtime dependencies, hash-routed, served by `oghi-server` from the same
binary. The server-rendered pages (`crates/oghi-server/src/web.rs`, see
`docs/WEB-SURFACES.md`) remain the zero-build fallback; this SPA is the
dashboard-heavy phase on the same JSON seam.

## Surfaces

| Route | What |
|---|---|
| `#/` | Landing: positioning, live render strip, identity layers, packs, pricing teaser |
| `#/templates` | The 22-template gallery, filterable, streamed from the live endpoint |
| `#/templates/:id` | Public playground: any source × theme × palette × style × font × animation, live render + URL/Markdown snippets — no login wall |
| `#/pricing` | 5-tier ladder + feature matrix + FAQ |
| `#/docs` | URL grammar / JSON API / CLI & Action / asset packs / self-host (tabbed) |
| `#/login` | GitHub OAuth kick-off (`?next=` deep-link aware) |
| `#/app` | Dashboard: usage gauges, quick start, recent renders |
| `#/app/studio` | The creator: 14 registries × 22 templates × palette/style/font/format/dimensions, live preview, URL + embed snippets, asset-pack plan viewer |
| `#/app/renders` | Render history (`GET /v1/renders`) |
| `#/app/keys` | API key lifecycle (plaintext shown exactly once) |
| `#/app/brand` | Brand Kit editor with live kit-applied preview |
| `#/app/billing` | Tier + usage + Lemon Squeezy checkout (`/v1/me.checkout`) |
| `#/app/settings` | Profile, feature matrix, session, deployment |

## Develop

```bash
cd web
npm install
npm run dev            # Vite on :5173 — proxies /v1,/auth,/gh,… to :8080
npm run check          # tsc --noEmit (strict, noUncheckedIndexedAccess)
npm run build          # type-check + production bundle → dist/
```

With `oghi-server` running (`cargo run -p oghi-server`), the dev session,
images and API all work — the vite proxy forwards every backend namespace.

## Deploy (single binary)

```bash
cd web && npm ci && npm run build && cd ..
OGHI_WEB_DIST=web/dist cargo run -p oghi-server --release
# → API on :8080, platform at / (deep links fall back to index.html)
```

`OGHI_WEB_DIST` unset keeps the SSR-only story; a path that does not exist
does the same. `/assets` and `/fonts` are nested explicitly so the static
segments beat the wildcard image grammar in matchit; every other unmatched
path falls back to index.html — the API can never be shadowed (pinned by
tests).

## Architecture notes

- **No framework.** Views are `{ render(ctx): string, mount(ctx, root) }`
  pairs; the router (`src/lib/router.ts`) resolves `#/path/:params?query`,
  runs guards, swaps views and calls cleanups. The main chunk is ~69 KB
  gzipped (JS) + 8 KB (CSS); Shiki grammar chunks load lazily per view.
- **State** is a 25-line signal store (`src/lib/store.ts`) + the session
  signal (`src/lib/session.ts`); the boot sequence resolves `/v1/me` BEFORE
  the first render so the `#/app` guard acts without flicker.
- **API client** (`src/lib/api.ts`) normalizes the canonical error envelope
  `{error: {code, message, hint}}` into `ApiError` — the UI surfaces the
  server's actionable hints verbatim.
- **Preview contract:** the Studio streams the real endpoints — GET live
  URLs when the id shape rides the path (cached, quota-free), the anonymous
  `POST /v1/render/preview` for `go` modules; signed-in downloads use the
  same live URLs (clean renders for paid tiers, watermarked for Free).
- **Catalogs** (`src/data/`) mirror the Rust truth (`oghi.toml` metadata,
  ADR-33/35/36/37 layers, `oghi-billing::Tier`) and are refreshed from
  `GET /v1/templates` when the backend answers.
- **Fonts:** Geist + Geist Mono self-hosted from `public/fonts/` (OFL, same
  faces the renderer bundles) — the UI speaks the cards' own voice.
