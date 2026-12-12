# Architecture

Companion to [`SPEC.md`](SPEC.md) (product spec, French). This file records the
technical decisions that bind the code to the spec.

## Dependency graph

```text
                 ┌───────────────┐
                 │   oghi-core   │  domain types, errors, config
                 └───────▲───────┘
                         │  (everything depends on core, core depends on nothing)
     ┌───────────────────┼───────────────────────┐
     │                   │                       │
┌────┴───────┐    ┌──────┴──────┐         ┌──────┴──────┐
│ oghi-registry│   │ oghi-templates│       │ oghi-billing│
│ Source trait │  │ gallery + meta│       │ tiers/quotas│
└────┬───────┘    └──────┬──────┘         └──────┬──────┘
     │                   │                       │
     └───────────┬───────┴───────────────────────┘
                 │
         ┌───────┴───────┐
         │  oghi-render  │  Takumi + MiniJinja + watermark + animation
         └───────┬───────┘
                 │
    ┌────────────┴────────────┐
    │                         │
┌───┴─────────┐        ┌──────┴──────┐
│ oghi-server │        │  oghi-cli   │  binaries only; no business logic here
└─────────────┘        └─────────────┘
```

Rules:

1. `oghi-core` has **zero** I/O dependencies (no reqwest, no sqlx). It must stay
   testable offline.
2. Network I/O lives only in `oghi-registry` (outbound) and `oghi-server`
   (inbound). The CLI shells out to library functions, never to HTTP.
3. Binaries (`oghi-server`, `oghi-cli`) are thin: parse args/env, wire
   dependencies, call libraries.

## Rendering pipeline (hot path)

```text
RenderSpec + ProjectData + BrandKit
  → template context (minijinja::Value)
  → template.html rendered by MiniJinja  →  HTML string
  → takumi::from_html (feature "from-html")  →  node tree
  → takumi::render            → RGBA image  → write_image(OutputFormat::…)
  → takumi::render_animation  → frames      → write_animation(WebP/APNG/GIF)
  → watermark: injected as a DOM element by the template wrapper, never as a
    bitmap post-process (stays crisp in animated WebP/GIF).
```

## Decisions log (ADR-style, newest last)

| # | Decision | Rationale |
|---|---|---|
| 1 | Takumi pinned `=2.17.1` with `from-html` feature | Engine churn is the top technical risk (SPEC §14); pin + golden pixel tests make upgrades deliberate |
| 2 | Fixture-based `Source` tests, no live HTTP in unit tests | Deterministic, offline, fast; live fetch lands in M2 behind the same trait |
| 3 | Quota logic as pure functions in `oghi-billing` | Redis wiring (M4) plugs in behind `QuotaStore`; logic stays unit-testable |
| 4 | Golden images under `golden/`, compared by pixel hash | Non-regression on rendering; PRs must justify any visual diff |
| 5 | Fonts: loaded explicitly at runtime, never from system defaults | Takumi never reads system fonts; the test harness gracefully skips when the fallback TTF is absent |
| 6 | Naming guard as a shell script + CI job | SPEC §2 is a Definition-of-Done item; the token is assembled from fragments so the script self-scans clean |
| 7 | `Fetched::Fresh` boxes its `ProjectData` | The enum sits on the hot path; `NotModified` (quota-free) must not pay the large-variant move cost |
| 8 | Palette overrides merge in `oghi-templates::build_brand_view` | Overrides are validated (hex canonicalized) *before* any layout work; templates see one `brand` object and stay override-agnostic |
| 9 | Animation state is class-gated per preset, never default-on | Static renders must be pixel-stable (golden tests); motion CSS only exists when `meta.animation` selects a preset |
| 10 | `oghi watch` polls mtimes instead of fs-event crates | Zero extra dependencies, portable, 400 ms latency is fine for a single-template loop; generation counter + browser poller |
| 11 | CLI tokio runtime is lazy (built only for `watch`/`--live`) | Preserves the < 100 ms cold-start DX contract for pure-offline commands |
| 12 | Dev/test profiles use `debug = "line-tables-only"` | Full DWARF inflated test artifacts by gigabytes (sandbox/CI disk limits); line tables keep backtraces actionable |
| 13 | Registry cache is file-persistent JSON keyed `<role>:<kind>:<id>` (FNV-1a file names) | `--live` stays cheap across CLI invocations; entries survive restarts; corrupt files degrade to misses so the cache can never block a render |
| 14 | Registry templates render monogram avatars, never remote `<img>` | Remote fetches in the render path would make golden tests non-deterministic and couple renders to network health; avatar images arrive with the server-side image fetcher (M4/M5) |
| 15 | Releases/contributors are sibling `Source` adapters, merged by callers | A new release does not change the repository payload — folding endpoints together would serve stale release data until the repo etag rotated; siblings revalidate independently, each with its own 304 = quota-free path |
| 16 | `watch gh/owner/repo` polls through the cached stack and bumps a generation only on payload change | The live-URL exit criterion of M2 with zero repaint churn; failures keep the last snapshot (SPEC §14 stale policy) |
| 17 | Templates share a component library: `_shared/macros.html` (chip/stat/monogram/empty/eyebrow/watermark), `_shared/presets.css` (canonical §11 keyframes), and env-wide filters (`compact_number`, `monogram_colors`, `truncate`) | The user-facing contract is component reuse: one watermark, one monogram identity, one count format across all 12 templates. The loader resolves only `_shared/*` (never gallery templates), and disk-loaded templates override partials locally for `oghi watch` authoring |
| 18 | `ProjectData` always serializes every key (no `skip_serializing_if`) | `MiniJinja` raises "undefined" on skipped attributes (`project.versions | length` after a runtime `.clear()`), which no template should ever see; absent data is `[]`/`null` — falsy in Jinja and defined for filters |
| 19 | Loop metadata is mapped per encoder: WebP/GIF play-once = `loop_count 0`, APNG play-once = `num_plays 1` | APNG `num_plays = 0` means *infinite* per the APNG spec while WebP/GIF treat 0 as finite — a shared constant would silently loop (or freeze) the wrong presets; GIF drops to 12 fps (SPEC §11) to halve palette-quantized file size |
| 20 | Store traits + in-memory default; SQL schema ships as `migrations/0001_init.sql`, Redis counters behind a feature flag | Tests, demos and self-host stay hermetic (single binary, zero services); production swaps implementations behind the same traits instead of forking routes — the §7 schema is the contract both sides mirror |
| 21 | Stateless HMAC-signed session cookies + signed OAuth `state` | No session table to purge, horizontal scaling for free; CSRF safety without server-side state. Revocation story: rotate the deployment secret (documented trade-off; per-user bans live in the user store) |
| 22 | Anonymous live URLs render Free-tier (watermark on), dynamic-render quota applies to authenticated `/v1/render` only | Matches the §6.8 matrix literally: live URLs are CDN-public for every tier, dynamic renders are the metered unit; 304 image responses (conditional `If-None-Match`) and previews never count |

## Design-system decisions (ADRs 31–32)

| # | Decision | Rationale |
|---|---|---|
| 31 | The **Geist + Geist Mono families are compiled into the binary** (`oghi-render::fonts`, WOFF2 latin subsets, ~90 KB total, OFL 1.1) and registered before any render; host DejaVu stays as an optional symbol fallback | Takumi never reads system fonts, so per-host fallback silently varied (and could break golden hashes); the templates' `font-family: Geist` contract was aspirational until now — bundling the real face is the single largest visual-quality lever and makes every render byte-identical on every host. `OGHI_FONTS_DIR` still allows custom brand faces (loaded last, overriding the bundle) |
| 32 | The template gallery is rebuilt on a **four-layer design system**: `_shared/tokens.css` (CSS custom properties + role classes, dark/light as root-class switches), `_shared/macros.html` (token-driven components incl. `root`/`panel`/`mesh`/`glow`/`frame`/`avatar_stack`/`chip` variants), `_shared/presets.css` (shared motion staggers), and per-template art direction that only composes the layers | The user-facing contract is component reuse with premium output: colors flow through `var(--token)` so Brand Kit + theme changes restyle whole cards without template edits; a mechanism guard test rejects hard-coded hex in the shared library; engine feature probes (var() in gradients/shadows, multi-layer backgrounds, blur, background-clip text) pin the Takumi surface the system relies on |
| 33 | Colors are a **derived identity layer**: named palette presets (`oghi-templates::palette`) resolve ONE accent pair per theme, and the root macro derives `--glow/--spot/--beam/--on-accent/--muted/--subtle` plus the mesh wash from the resolved accents — no template, component or token sheet hardcodes a brand hue (the only hex allowlist left: `#ffffff` on accent gradients pre-`on-accent`, traffic-light constants, monogram shade) | The default indigo→pink pair read as generic AI output ("purple slop"), and the light-physics tokens did not follow brand overrides — overriding `--accent` recolored nothing else. Derivation makes `?palette=ember` (CLI `--palette`, URL, API, Brand Kit — same override keys) restyle the whole card coherently, light accents flip chip ink by luma automatically, and new palettes are table rows, not CSS |
| 34 | Brand logos render as **inline SVG stamped from the Simple Icons dataset** (`icondata_si`, CC0 icons) via `oghi-templates::icons`: a curated slug + official-hex table (compile-time checked against the dataset), alias resolution over languages / registry route keys / ecosystem names, and the `icon_svg` MiniJinja global emitting the fill stamped on the root element *and* every `<path>` with Rec.601 luma contrast against the theme canvas (unreadable hues fall back to the theme ink — never a fabricated color). `ui.brand_icon` wraps it in the chip chrome with the hash-monogram fallback; `ui.registry_key` derives the namespace as the sibling of `ui.install_command`; the `dark` context flag is now actually provided (it was silently falsy before, so every `if dark` decor branch took the light values) | Real registry/language logos were the last "cheap" tell on package cards. Static dataset + inline SVG = no network, deterministic bytes, golden-safe; the contrast rule keeps official brand color legible on both themes; unknown names degrade to the monogram so one visual grammar holds everywhere; the `registry_key`/`install_command` pair means brand art can never disagree with the derived install line |
| 35 | Style presets are a **chrome-language layer** (`oghi-templates::style`), orthogonal to the palette: 4 bundled presets (`graphite` default — a strict no-op, `blueprint` drafting grid/dashed frame/mono voice, `editorial` print spread, `terminal` CRT scanlines/mono) resolve to CSS custom-property overrides (radii, surfaces, shadow/glow suppression) + decor flags (`mesh/spotlight/vignette/beam/dots/seam/frame/grid/scanlines`) that the shared macros consult; the card root applies the vars after the identity ones so a style wins the cascade without touching `palette.rs` — One art direction per card was the remaining flatness: users asked to swap the overall theme, not just its colors. Because a style only re-issues existing design tokens and flips macro flags, every template × every palette × every theme composes coherently through the same component library, zero template edits — the same override key (`style`) reaches all 5 surfaces (Brand Kit, CLI `--style`, URL `?style=`, `/v1/render` body, playground/dashboard pickers) and the ETag picks it up through the hashed override map |
| 36 | Typography is a **font-pack layer** (`oghi-templates::typography`), orthogonal to palette and style: 6 bundled packs (`geist` default — a strict no-op, `inter`+JetBrains Mono, `ibm-plex` Sans+Mono, `space-grotesk`+Space Mono, `jetbrains-mono` full-mono, `geist-mono`) each pair a sans with a coherent mono cut; the card root emits `--font-sans/--font-mono` AFTER the style vars (explicit font beats a style's ambient mono voice); values validate eagerly (`invalid_font` for unknown packs when named, character-allowlist `unsafe_font_stack` otherwise — CSS cannot be injected through the font field) and 21 new OFL faces compile into the binary (~0.5 MB, `oghi-render::fonts`) | Users asked to bring their own voice, not just colors and chrome. Packs (not raw family names) keep the pairing coherent — every mono chip/terminal matches its sans. The same key (`font`) reaches all 5 surfaces (Brand Kit + datalist, CLI `--font`/`--color font=`, URL `?font=`, `/v1/render` body, playground select + landing strip); free-form stacks keep `OGHI_FONTS_DIR` custom faces first-class while the allowlist keeps renders injectable-safe |
| 37 | Developer assets are **standardized packs, not arbitrary sizes** (`oghi-core::pack` = pure plan/manifest model, `oghi-render::pack` = executor): 8 presets (`og` 1200×630+1600×840, `github` 1280×640, `readme` static 1280×400+2560×800@2x, `readme-animated` 1280×400 GIF/APNG + poster, `square` 512/1024, `terminal` 960×600+1200×675 static+animated, `favicon` SVG+PNG+ICO+webmanifest, `badge` SVG+PNG 20/28/32 @1x/@2x) with deterministic paths (`{asset}/{theme}/{w}x{h}@{scale}x.{ext}`), per-format byte budgets recorded honestly in `manifest.json` (`within_budget`), embed snippets (`readme.md` with `#gh-*-mode-only`, `og.html`, `picture.html`, conditional `video.html`), and MP4/WebM via host ffmpeg with recorded skips | "Generate images" became "generate the developer asset standard": one command (`oghi pack`) produces every surface a project needs with naming/budgets/manifests per the pack standard, and the server exposes the same catalog as a plan-of-hosted-URLs manifest (`GET /v1/pack/{kind}/{id}/manifest.json`, zero rendering). Budget honesty surfaced a real fact immediately — the demo APNG blows 2.5 MB while the ffmpeg MP4 lands at 51 KB, exactly the trade the standard documents |
| 38 | GitHub enrichment ships as **two more sibling `Source` adapters** (`star-history` + `funding`, ADR-34's sibling pattern): `star-history` = `GET /repos/{o}/{r}/stargazers?per_page=100&page=1` with the `star+json` accept header (`EndpointClient::get_with_accept`), timestamps bucketed by even spans and max-scaled to 0–100 (`star_history` on `ProjectData`); `funding` = `GET /repos/{o}/{r}/contents/.github/FUNDING.yml` → base64 → a deliberately tiny YAML-subset parser (`oghi-core::funding`, `FundingData` with derived sponsor URLs — no YAML-engine dependency for a flat `platform: handle` file). `merge_project` fills both without clobbering static config; templates consume `ui.sparkline` (the `stat_hero` bar grammar) and `ui.sponsor_row`, and sponsor-wall AUTO-FILLS from FUNDING.yml when no static supporters exist | The standing "Next" queue since Task 12. Siblings keep the 304 economics (FUNDING.yml rarely changes — its ETag goes stale for weeks). One page = recent momentum, honestly documented rather than faking all-time history with 5 paginated requests; the YAML subset covers the real file shape (flow lists, block lists, comments, quotes) and degrades gracefully on everything else — unknown platforms render with generic labels, malformed files render with fewer chips, missing files hit the designed empty state |
| 39 | Review-hardening wave (v3.1): pack filenames are **self-describing** — `{asset}/{theme}/{template}-{theme}-{w}x{h}@{scale}x.{ext}` (naming v2; `oghi-core::pack::rendition_path` gained the template id, `plan_template` resolves the effective one); MP4/WebM conversions encode from the **APNG master** (full frame rate, GIF fallback) and repeat the source timeline via ffmpeg `-stream_loop` until the video clears the SPEC §11 3-second floor (`video_loops`, capped at 8 repeats), with the delivered fps/duration recorded honestly in the manifest (fixing the APNG-fps-metadata bug too — the ladder only ever applied to GIF); and content surfaces are **opaque** (`--surface`/`--surface-2` become the exact composites over `--canvas`: dark `#181a1d`/`#212326`, light `#fdfdfd`/`#ffffff`) | User review on the shipped demo: bare `1200x630@1x.png` names are ambiguous once pack files leave their folders (template + theme must ride in the name); 15-frame 1.3-second MP4s flicker on landing pages (the entrance timeline now ships as a 3.6 s, 90-frame video — the GIF budget ladder stays untouched for the compat format); and translucent glass surfaces let the decor dot grid bleed through panels and window chrome, reading as "dots painted above the window bars" — same composited color on plain canvas, zero bleed-through, one design contract: decor stays behind content |
| 40 | The platform web ships as a **Vite + TypeScript + Tailwind v4 SPA** (`web/`) served by the same binary at `/` (`OGHI_WEB_DIST`, root fallback): hash-routed marketing (landing/templates/pricing/docs) + authenticated app (dashboard, Studio, renders, keys, Brand Kit, billing, settings) over the existing JSON seam (`/v1/…`), zero runtime JS dependencies, Geist self-hosted, preview streamed from the real image endpoints (WYSIWYG against the renderer); server-side glue stays minimal — `GET /v1/renders` (history as JSON), `checkout` links inside `/v1/me`, OAuth `?next=/local/path` carried inside the HMAC-signed state (open-redirect guarded), root fallback static serving (`/assets` + `/fonts` nested) with index.html fallback | The dashboard-heavy phase called for a real customer surface: the SSR pages remain the zero-build fallback while the SPA gives paying users a studio-grade product from one binary. The JSON API was already the stable seam (ADR 23 note), so the SPA needs no new render logic — the four small server additions close the last data gaps (history, checkout, redirect continuity, static serving) and stay TDD-pinned |


| # | Decision | Rationale |
|---|---|---|
| 23 | Web surfaces (landing, playground, permalink, dashboard) are **server-rendered HTML inside `oghi-server`**, not a separate `oghi-web` crate | One binary stays the product spine: no build step, no CORS, no second deployment, CSP-friendly inline styles. The `/v1` JSON API remains the stable seam for a later Next.js split (dashboard-heavy phase) |
| 24 | Permalink page bodies are **pure functions** (`web::permalink_body` / `permalink_head`), unit-tested offline | The SEO contract (absolute `og:image`, canonical, escaping, format URLs) is data-shaped, not HTTP-shaped; testing it without a network keeps the same rigor as the registry interpreters |
| 25 | `RegistryGateway` fans one flight table + one cache over **GitHub (3 roles) + npm (+downloads sibling) + crates + PyPI**; npm/crates/pypi ids are single-segment (`/npm/pkg.png`) while GitHub keeps `owner/repo` | One route map, one purge path (webhooks invalidate through the gateway); the shared 2-segment position disambiguates package URLs from permalinks by extension (permalinks never end in a renderable extension) |
| 26 | The `oghi-sync` GitHub Action is a **composite action shelling the `oghi` binary** (`oghi sync --check` / `--commit`) | No Node toolchain, no `dist/` to commit, same binary as local dev; `--check` is a byte-exact CI drift guard because renders are deterministic (golden tests prove it) |
| 27 | Release Kit and sync write **`[project.brand]` from `oghi.toml`** (config-side Brand Kit) in addition to the server-side `PUT /v1/brand-kit` | CLI/self-host users must get identical identity without a server; the kit type is shared (`oghi-core::BrandKit`) so templates degrade identically on `None` |
| 28 | Anonymous-traffic hardening is an **in-memory token bucket** keyed by `X-Forwarded-For` (leftmost) with continuous refill, three classes (images 240 rpm, preview 30, auth 10 by default) | Protects the free paths from single-node abuse without touching the billing quota model; dynamic/audit quota stays per-account. Multi-node deployments front it with the CDN + Redis limiter (documented, not built) |
| 29 | The dashboard is **session-SSR + fetch() against the existing JSON API** — no new mutating endpoints | One auth model (session cookie), zero duplicated form validation; the render log gained `user_id` scoping so history is the account's own |
| 30 | `oghi login` binds an **API key pasted from the dashboard** (`$HOME/.oghi/credentials.json`, 0600) instead of the OAuth device flow | The device flow needs a hosted verification endpoint; key paste is equivalent security (same bearer surface), zero extra endpoints, and works for self-host on day one |
