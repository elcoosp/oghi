# oghi

[![CI](https://github.com/oghi-dev/oghi/actions/workflows/ci.yml/badge.svg)](https://github.com/oghi-dev/oghi/actions/workflows/ci.yml)
[![Security](https://github.com/oghi-dev/oghi/actions/workflows/security.yml/badge.svg)](https://github.com/oghi-dev/oghi/actions/workflows/security.yml)

**Open Graph Hub Images** — automated social preview and README banner generation for software projects. Static **and animated**.

> Set it up once, up to date forever, everywhere.

oghi renders Open Graph images and README banners from HTML + Tailwind v4 templates, fed by live registry data (GitHub, npm, crates.io, PyPI, Docker Hub, Homebrew, VS Code Marketplace, Go, RubyGems, NuGet, Hex, Packagist, Maven Central, JSR). Powered by the [Takumi](https://github.com/kane50613/takumi) rendering engine — no headless browser, single static binary.

## Status

**M7 — launch.** All milestones (M0→M7) are implemented; see
[`docs/LAUNCH.md`](docs/LAUNCH.md) for the go-live runbook.

```bash
cargo run -p oghi-cli -- init --dir my-project          # scaffold oghi.toml
cargo run -p oghi-cli -- render ./my-project            # config-driven PNG (fully offline)
cargo run -p oghi-cli -- render gh/owner/repo --live    # real GitHub data, ETag-cached on disk
cargo run -p oghi-cli -- render npm/left-pad --live     # npm / crates / pypi / docker / brew / vscode / go work too
cargo run -p oghi-cli -- render ./my-project --format webp --animation count-up
cargo run -p oghi-cli -- watch gh/owner/repo            # LIVE local preview URL (refresh loop)
cargo run -p oghi-cli -- doctor                         # local Audit (score /100 + fixes)
cargo run -p oghi-cli -- release v1.2.0 --announce      # Release Kit bundle (SPEC §10)
cargo run -p oghi-cli -- sync --check                   # CI drift guard for committed cards
cargo run -p oghi-server                                # the whole product: API + web + dashboard
```

**The platform web (ADR 40):** a Vite + TypeScript + Tailwind v4 SPA in [`web/`](web/README.md) — marketing site, Studio (14 registries × 22 templates with live preview), dashboard, renders, API keys, Brand Kit and Lemon Squeezy billing. Zero runtime JS dependencies, ~41 KB gzipped, served by the same binary:

```bash
cd web && npm ci && npm run build          # type-check + bundle → web/dist
OGHI_WEB_DIST=web/dist cargo run -p oghi-server --release   # API + platform at /app, one process
```

**Milestone map** (details in [`docs/SPEC.md`](docs/SPEC.md) §13):

- **M0** scaffold + Takumi spike + CI · **M1** offline pipeline + 4 templates
  + `render`/`watch` · **M2** registry live wiring (ETag/304, single-flight,
  stale fallback) + 4 registry templates
- **M3** all **6 animation presets**, WebP/GIF/APNG export with posters, the
  **shared component system** (`_shared/macros.html`, preset keyframes,
  `compact_number`/`monogram_colors`/`truncate` filters) and the 4 content
  templates — the full **12-template launch gallery**
- **M4** the **axum API server**: live image URLs (`Cache-Control` + `ETag`
  + 304s, Free watermark), `POST /v1/render` (Bearer keys, `Idempotency-Key`
  replays, tier quotas with 429 + upgrade hints), quota-free playground
  previews, API-key lifecycle, `/v1/me`/`/v1/usage`/`/v1/brand-kit`, GitHub
  OAuth (signed-CSRF state, JIT provisioning, session cookies), **Lemon
  Squeezy billing ON** (signed webhooks → tier flips, checkout URLs), GitHub
  webhooks (signature-verified purge), quota counters (memory + Redis flag),
  SQL schema; store traits keep the topology swappable (hermetic default)
- **M5** web surfaces in the same binary: landing, shareable-config
  playground, **SEO permalinks** (`/owner/repo` — absolute `og:image`,
  canonical, every format URL, README snippet, live audit badge) and the
  **Audit** engine (`GET /v1/audit/…`, score /100 + actionable fixes)
- **M6** **multi-registry adapters** (npm incl. downloads, crates.io, PyPI)
  behind one `RegistryGateway` (single-flight + one cache + one purge path),
  `oghi doctor` (local audit: PNG dimensions, README banner, brand kit),
  `oghi release` (OG card + animated banner + GIF fallback + X/LinkedIn/
  Reddit sizes + snippets + `--announce`), `oghi sync` + the **oghi-sync
  GitHub Action** (`--check` drift guard / `--commit`), `[project.brand]`
  config kit
- **M7** **dashboard** (`/dashboard`: usage with the "304s never count"
  note, render history, API keys, Brand Kit editor, checkout CTA),
  **hardening** (per-IP token buckets on images/preview/auth with
  `Retry-After`), `oghi login`/`whoami`, `oghi templates new`,
  API reference ([`docs/openapi.yaml`](docs/openapi.yaml)) and the launch
  runbook

Shipped in the **identity release**: colors are a **derived identity layer**
(ADR-33) — 7 named palettes (`cobalt` default, `ocean`, `ember`, `forest`,
`rose`, `grape`, `mono`) resolve one accent pair per theme and the root
derives glow / spotlight / beam / mesh / on-accent ink from it, so **no
template hardcodes a brand hue** and the same override keys work everywhere:

```bash
oghi render gh/elcoosp/oghi --palette ember
oghi render gh/elcoosp/oghi --color primary=#22d3ee --color canvas=#050505
# live URL: …/gh/elcoosp/oghi.png?palette=ember   (&accent=&accent2=&canvas=&text=)
# config:   [project.brand] palette = "ember"
# API:      POST /v1/render { "brand": { "palette": "ember" } }
```

Also in this release: **official brand logos** (ADR-34) — package cards stamp the
registry's Simple Icons logo (Rust gear, npm box, Docker whale, GitHub octocat, …)
with theme-aware contrast, and dependency strips render real ecosystem logos
(`react`, `vite`, `nginx`, `postgres`, …) with the deterministic monogram as
fallback. Plus the `ui.install` component (`$ cargo add oghi` — command
derived from the registry namespace via `ui.install_command`, ADR-33),
`--palette`/`--color` CLI flags, palette query params on live URLs (ETag-aware),
`brand.palette` on the Brand Kit + dashboard editor, and a **dogfooded gallery**
— `scripts/render_gallery.sh` renders the product's own repo (`gh/elcoosp/oghi`,
live when `OGHI_GALLERY_LIVE=1`).

Shipped in the **style wave** (ADR-35 + standing surfaces): **4 swappable
styles** — the chrome-language layer, orthogonal to palettes. `graphite`
(default, the signature glass look), `blueprint` (drafting grid, dashed
frame, mono voice), `editorial` (print spread, hairlines on bare paper),
`terminal` (CRT scanlines). A style re-issues existing design tokens, so
every template × palette × theme composes coherently with zero template
edits — one key on five surfaces:

```bash
oghi render gh/elcoosp/oghi --style blueprint            # CLI (also --color style=…)
# live URL: …/gh/elcoosp/oghi.png?style=terminal         (ETag-aware)
# config:   [project.brand] style = "editorial"
# API:      POST /v1/render { "brand": { "style": "blueprint" } }
```

Also in this wave: two **standing-surface templates** — `docs-card`
(numbered table-of-contents spread from `project.docs`) and `roadmap-card`
(Now / Next / Later rail from `project.roadmap` via the new
`ui.roadmap_rail` component, semantic signal dots) — and dependency strips
render brand logos **chromeless** (the logo IS the badge; the circular chip
behind irregular logos is gone).

Shipped in the **asset wave** (ADR-36 + ADR-37): **6 swappable font packs** —
the typographic voice layer, orthogonal to palettes and styles. Each pack
pairs a sans with a coherent mono cut (`geist` default, `inter`+JetBrains
Mono, `ibm-plex` Sans+Mono, `space-grotesk`+Space Mono, `jetbrains-mono`,
`geist-mono`); 28 OFL faces (~0.5 MB) compile into the binary so every host
renders byte-identically, free-form CSS stacks cover `OGHI_FONTS_DIR` faces
(character-allowlisted, CSS-injection safe), and one key reaches all five
surfaces:

```bash
oghi render gh/elcoosp/oghi --font inter              # CLI (also --color font=…)
# live URL: …/gh/elcoosp/oghi.png?font=space-grotesk  (ETag-aware)
# config:   [project.brand] font = "ibm-plex"
# API:      POST /v1/render { "brand": { "font": "jetbrains-mono" } }
```

Also in this wave: seven **standing-surface templates** — `event-card`
(ticket spread with speaker stack), `compare-card` (X-vs-Y duel with hero
metrics + bars), `launch-countdown` (release poster with readiness rail),
`sponsor-wall` (supporter grid + CTA), `benchmark-report` (measured bars +
methodology terminal), `podcast-episode` (play chrome + waveform) and
`changelog-video` (animated changelog poster with per-release stagger) — and
the **developer asset pack** (`oghi pack`): the standardized output catalog —
OG, GitHub preview, README banners (static + animated), squares, terminal
demos, favicon set (SVG + PNG + ICO + webmanifest), badges (SVG + PNG) —
rendered into self-describing paths (`{asset}/{theme}/{template}-{theme}-{w}x{h}@{scale}x.{ext}`
— template and theme ride in every filename) with byte budgets,
`manifest.json` and ready-to-paste embed snippets (`embed/readme.md` with
`#gh-light-mode-only`, `og.html`, `picture.html`, `video.html`). MP4/WebM
encode from the APNG master and repeat the timeline to the 3-second floor
(a 1.2 s entrance ships as a 3.6 s, 90-frame video); skips are recorded in
the manifest, never silent:

```bash
oghi pack gh/elcoosp/oghi --out dist/   --base-url https://cdn.example.com/acme
# → og/dark/repo-classic-dark-1200x630@1x.png … favicon/favicon.ico, manifest.json, embed/
# The same catalog as a hosted-URL plan:
#   GET /v1/pack/gh/elcoosp/oghi/manifest.json
```

Also in this wave: **GitHub enrichment** (ADR-38) — two more sibling
adapters behind the same 304 economics. **Star momentum**: the 100 most
recent stargazers bucketed into a 12-bar sparkline (`ui.sparkline`, the
`stat_hero` bar grammar) rendered on repo-contributors; **sponsor links**:
`.github/FUNDING.yml` parsed into platform icons + derived sponsor URLs
(`ui.sponsor_row`) with the sponsor-wall **auto-filling** from it — zero
static config when the file exists:

```bash
oghi render gh/rust-lang/rust --template repo-contributors --live
# star momentum sparkline + FUNDING.yml-driven sponsor row, ETag-cached
```

Shipped in the **registry wave**: four more registries behind the same
`RegistryGateway` — **Docker Hub** (`docker/owner/repo`, pulls as the hero
metric), **Homebrew** (`brew/formula`, 30d installs), **VS Code Marketplace**
(`vscode/publisher.extension`, installs) and the **Go module proxy**
(`go/module/path`, `@latest`) — plus five showcase components (`browser_frame`,
`terminal_build`, `stat_hero`, `badge_row`, `dependency_logos`) and the
**`component-lab`** capability-sheet template that composes them (13th
template, full catalogue in [`docs/ROADMAP-COMPONENTS.md`](docs/ROADMAP-COMPONENTS.md)).

Shipped in the **P1 registry wave**: **RubyGems** (`gems/oghi`, total
downloads), **NuGet** (`nuget/Serilog`, exact `packageid:` search), **Hex**
(`hex/phoenix`, the mix.exs dep tuple as the install line — hex.pm's own
copy text), **Packagist** (`packagist/monolog/monolog`, total downloads),
**Maven Central** (`maven/group/artifact`, coordinate + version count,
`mvn dependency:get`) and **JSR** (`deno/@scope/name`, the Deno/TypeScript
registry, `deno add jsr:…`) — fourteen registries, one URL grammar, every
install pill derived from the registry namespace. Two more catalogue
components landed with it: `quote_wall` (1–3 testimonial panels with
deterministic monograms) and `benchmark_bars` (max-scaled comparison bars).

The 22-template gallery itself stands on the **four-layer design system**
(ADR-32) — `_shared/tokens.css` (CSS custom properties + type/surface roles,
dark/light as root-class switches, semantic `--signal-*` constants),
`_shared/macros.html` (token-driven components: `root`, `chip` variants,
`install` + `install_command`, `stat`, `badge_row`, `browser_frame`,
`terminal_build`, `stat_hero`, `dependency_logos`, `monogram`/
`avatar_stack`, `panel`, `mesh`, `glow`, `dots`, `frame`, `watermark`),
`_shared/presets.css` (shared motion staggers), and per-template art direction
that only composes the layers — plus **Geist + Geist Mono compiled into the
binary** (ADR-31) so every host renders byte-identically, new
`rgba`/`mix`/`on_color` color filters, a mechanism guard that rejects
hard-coded colors in the shared library, engine feature probes for the CSS
surface (var() in gradients/shadows, multi-layer backgrounds, blur,
background-clip text), and a redesigned `oghi templates new` scaffold.
Roadmap of next components and registries beyond GitHub:
[`docs/ROADMAP-COMPONENTS.md`](docs/ROADMAP-COMPONENTS.md).

Shipped in M3: all **6 animation presets** (entrance-rise, count-up, shimmer,
gradient-spin, carousel, terminal-type — carousel landed with the contributors
grid and the new `org-card`), **WebP / GIF / APNG** animated exports with
posters (GIF at 12 fps, per-encoder loop semantics pinned by tests), the
**shared component system** for template authors (`_shared/macros.html` UI
components + `_shared/presets.css` preset keyframes + `compact_number` /
`monogram_colors` / `truncate` filters — reusable across all templates),
the **4 remaining content templates** (`blog-post`, `changelog`, `quote`,
`org-card` — 12 total, the full P0 catalogue), and the matching
`[project]` content tables (`versions`, `post`, `quote`, `org`).

Shipped in M2: the `RegistryService` live path (file-persistent `ETag` cache +
single-flight dedup + stale-fallback), GitHub **releases** and **contributors**
sibling endpoints with independent revalidation and payload merge, 4 registry
templates (`release-notes`, `package-card`, `repo-contributors`,
`profile-banner` — 8 total), `watch gh/owner/repo` live URLs, static
`[project]` release/contributor tables for offline registry templates, and a
GitHub token via `OGHI_GITHUB_TOKEN` (or `GITHUB_TOKEN`).

Shipped in M1: `oghi.toml` project config (versioned schema), the first 4
templates, real `@keyframes` animations, SVG vector output, palette overrides,
and the `Source` trait + GitHub adapter.

See [`docs/SPEC.md`](docs/SPEC.md) for the full product & technical specification (French, founder-validated). English architecture notes: [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md).

## Workspace layout

| Crate | Role |
|---|---|
| `oghi-core` | Shared domain types: `ProjectData`, `RenderSpec`, `BrandKit`, `oghi.toml` config, errors |
| `oghi-registry` | `Source` trait, ETag cache, single-flight, `RegistryService`, GitHub repo/releases/contributors adapters |
| `oghi-templates` | Bundled HTML/MiniJinja template gallery + metadata + fixtures |
| `oghi-render` | Takumi pipeline: render, watermark layer, SVG + animation export |
| `oghi-billing` | Tiers, quotas, Lemon Squeezy glue (pure logic first) |
| `oghi-server` | axum API: live image URLs, `/v1/*`, webhooks, OAuth, stores |
| `oghi-cli` | The `oghi` binary: `init`, `render`, `watch`, `doctor`, `release` |
| `web/` | The platform SPA (Vite + TS + Tailwind v4): marketing, Studio, dashboard, billing — served at `/app` by `oghi-server` (`OGHI_WEB_DIST`) |

## Development

```bash
cargo test          # unit + fixture + golden tests
cargo clippy -- -D warnings
cargo fmt --check
scripts/check-naming.sh   # forbids the bare 3-letter short name (product name is `oghi`, SPEC §2)
```

### Engineering principles

1. **TDD** — fixture-driven tests exist before the code that satisfies them; renderers are guarded by pixel-level golden images (`golden/`).
2. **Modularity** — dependency direction is strict: `core ← everything`; no cyclic deps; network I/O lives only in `oghi-registry` / `oghi-server`.
3. **Performance** — workspace `release` profile: thin LTO, 1 codegen unit, stripped; hot path budget P95 < 50 ms cached / < 250 ms full render (SPEC §16); dependencies pinned; `unsafe` forbidden workspace-wide.

## CI/CD & observability

The repository runs a full GitHub Actions pipeline (latest major actions):

- **CI** (`.github/workflows/ci.yml`) — naming guard, `cargo fmt`, pedantic
  clippy, the full test suite (goldens included), SPA typecheck + build with a
  bundle artifact, and a `cargo audit` gate on every push/PR.
- **Security** (`.github/workflows/security.yml`) — weekly CodeQL (Rust,
  `security-extended`) with SARIF upload, RustSec + npm advisory audits and
  hardened runners.
- **Release** (`.github/workflows/release.yml`) — pushing a `v*` tag ships
  static Linux + macOS binaries with checksums, a multi-arch (amd64 + arm64)
  Docker image on GHCR with provenance + SBOM, and a GitHub Release with
  generated notes; crates.io publishing is opt-in via the `CARGO_PUBLISH`
  repository variable.
- **Deploy** — `deploy/docker-compose.yml` boots the server **and** the
  analytics stack (self-hosted Umami + Postgres) in one command; see
  [`docs/ANALYTICS.md`](docs/ANALYTICS.md) and
  [`docs/LAUNCH.md`](docs/LAUNCH.md) for the runbook.

Product analytics are privacy-friendly and cookieless: the SPA loads a
first-party tracker through a whitelisted same-origin proxy, and the server
sends funnel events (`live_image`, `api_render`, `pack_fetch`) fire-and-forget
so analytics can never tax the render path. Two env vars enable it; unset
keeps every analytics surface out of the binary's router.

## License

MIT OR Apache-2.0
