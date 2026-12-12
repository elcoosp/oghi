# Component & registry roadmap

The brainstorm the design system was built to absorb: what else the gallery
can render and what else it can render FROM. Every item below lands as one of
the four system layers (ADR-32) plus one registry adapter — no template
forks, no hardcoded colors.

## Part 1 — components we could add

All token-driven (`ui.*` in `_shared/macros.html`); cost is one macro + one
catalog test each. Ordered by paid-product value.

| Component | Sketch | Data it needs | Tier | Status |
|---|---|---|---|---|
| `install` | **shipped** — `$ cargo add oghi` pill; command derived per registry namespace | none (derived from `registry_meta`) | Free | ✅ |
| `badge_row` | shields-style pills rendered natively (no remote images, ADR-14) | derived (`version`/`language`/`license`/`stars`) | Free | ✅ shipped |
| `browser_frame` | macOS window chrome (signal-token traffic lights + URL pill) around a `{% call %}` body | none | Free | ✅ shipped |
| `terminal_build` | build log with CSS-border ticks (no icon glyphs — deterministic) | static copy or `{text, ok}` lines | Free | ✅ shipped |
| `stat_hero` | one oversized metric + CSS sparkline bars (downloads/stars growth story) | one number (`downloads`/`stars`) | Maker | ✅ shipped (core) |
| `dependency_logos` | "built with" caption + hash-identity monogram strip | `registry_meta.dependencies` | Free | ✅ shipped |
| `quote_wall` | 1–3 testimonial panels with deterministic monograms + attribution | `[{text, author, role?}]` (static config / enrichment) | Maker | ✅ shipped |
| `benchmark_bars` | max-scaled comparison bars on the accent gradient | `[{label, value, display?}]` (static config) | Pro | ✅ shipped |
| `star_history` | star-momentum sparkline (12 buckets, 0–100) via `ui.sparkline` — the 100 most recent stargazers bucketed by `starred_at` | `star-history` GitHub sibling | ✅ `github_extras.rs` + `project.star_history` |
| `roadmap_rail` | Now / Next / Later planning rail with semantic signal dots — `{label, status, items, empty}` columns, equal-height panels | `project.roadmap` (static config; GH milestones later) | Maker | ✅ shipped (style wave) |
| `sponsor_row` | FUNDING.yml → platform icons + handles + derived sponsor URLs | `funding` GitHub sibling (`contents/.github/FUNDING.yml`) | ✅ `github_extras.rs` + `oghi-core::funding` |
| `qr_cta` | QR code to the homepage + "try it" caption | homepage URL | Pro | backlog |
| `screenshot_montage` | 2–3 tilted repo screenshots (uploads) | Brand Kit `logo_url`-style uploads | Pro | backlog |

The six shipped components live on the **`component-lab`** template — a
capability sheet that doubles as a real landing-page OG for tooling
products (browser frame around the derived install command, build log
beside the stat hero, badges and the dependency strip as the credit line).

Design notes:

- **Everything stays on-token.** A component that needs a new color must add
  a token, not a hex — the `component-library-hex-allowlist` test enforces it.
- **Data-driven slots get empty states** (`ui.empty`) — the gallery never
  renders a hole (SPEC §6.4 contract).
- Animated variants reuse L3 presets (`p-rise-d*`, `p-fade`, `p-pulse`);
  new motion only ships with a probe test (engine surface is pinned).

## Part 2 — metadata beyond GitHub

Registry adapters follow the M6 pattern: `Source` trait + pure
`interpret_response` + fixture tests, mounted on the shared `RegistryGateway`
(one flight table, one ETag cache). Shipped today: **GitHub, npm, crates.io,
PyPI, Docker Hub, Homebrew, VS Code Marketplace, Go (proxy), RubyGems, NuGet,
Hex, Packagist, Maven Central, JSR (Deno)** — fourteen registries, one URL
grammar.

### Next up (P0 — plain JSON APIs, fixture-testable offline) — DONE

| Registry | Payload | Install command | Notes | Status |
|---|---|---|---|---|
| **Docker Hub** | pulls, stars, last push, description | `docker pull <owner>/<repo>` | `hub.docker.com/v2/repositories/{owner}/{repo}` | ✅ `docker.rs` |
| **Homebrew** | installs (30/90/365d), versions, description | `brew install <formula>` | `formulae.brew.sh/api/formula/{name}.json` (analytics windows summed per formula) | ✅ `brew.rs` |
| **VS Code Marketplace** | installs, rating, publisher, latest version | `code --install-extension <id>` | POST `extensionquery` with the canonical filter body (`query_body`) | ✅ `vscode.rs` |
| **Go (proxy)** | module versions, publish time | `go get <module>` | `proxy.golang.org/{module}/@latest`; uppercase segments case-encoded (`!x`) per proxy rules | ✅ `go.rs` |

All four normalize onto the same `ProjectData` core (pulls/installs →
`downloads`, registry facts → their own `registry_meta` namespace), so every
template works with every registry on day one — and `ui.install_command`
derives the right install line from the namespace alone.

### Later (P1) — DONE

| Registry | URL | Payload | Install line | Notes | Status |
|---|---|---|---|---|---|
| **RubyGems** | `gems/{name}` | total/version downloads, info, licenses | `gem install {name}` | `rubygems.org/api/v1/gems/{name}.json` | ✅ `rubygems.rs` |
| **NuGet** | `nuget/{id}` | exact `packageid:` search: totalDownloads, description | `dotnet add package {id}` | `azuresearch-usnc.nuget.org/query` | ✅ `nuget.rs` |
| **Hex** | `hex/{name}` | downloads (all/week), releases, licenses, docs link | `{:name, "~> version"}` (mix.exs, hex.pm's copy text) | `hex.pm/api/packages/{name}`; newest release = max `inserted_at` (order not trusted) | ✅ `hex.rs` |
| **Packagist** | `packagist/{vendor}/{package}` | total/monthly/daily downloads, favers, version map | `composer require {vendor}/{package}` | `packagist.org/packages/{v}/{p}.json`; newest = numeric-triple max over non-dev keys | ✅ `packagist.rs` |
| **Maven Central** | `maven/{group}/{artifact}` | latestVersion, versionCount, timestamp | `mvn dependency:get -Dartifact={g}:{a}:{v}` | `search.maven.org/solrsearch/select` (documented REST API); no download counts exposed → core stays unset | ✅ `maven.rs` |
| **JSR (Deno)** | `deno/{@scope/name}` | scope, name, latest, version map, linked GitHub | `deno add jsr:{@scope/name}` | `jsr.io/@scope/name/meta.json` (live-verified shape); description/downloads not exposed → empty states | ✅ `deno.rs` |

Component wave riding along: **`quote_wall`** + **`benchmark_bars`** (both
token-driven, catalog-tested). **Bun** stays covered by the npm adapter
(npm-compatible registry; own registry fields would ride `registry_meta.npm`).

### Remaining backlog

- **GitHub enrichment**: open-issue graph, CI check status, languages
  breakdown. (`star_history` + `sponsor_row` shipped — ADR-38.)
- **Bun** first-party fields (installs from its own API) as a namespace
  sibling to npm.

### Next-template backlog (standing surfaces, ADR-35 era)

Templates are composable from the shared library + static config tables, so
each candidate is one art direction + one data payload — the `docs-card` /
`roadmap-card` pattern (style wave):

| Template | Sketch | Data it needs | Status |
|---|---|---|---|
| `event-card` | meetup/conference OG: date + location chips, speaker `avatar_stack`, CTA line | `project.event` (static config) | ✅ `templates/event-card` |
| `compare-card` | X vs Y benchmark spread: two `stat_hero` columns + `benchmark_bars` | two project payloads (static config) | ✅ `templates/compare-card` |
| `launch-countdown` | release-day poster: date chip, progress rail, "star to get notified" | `project.launch` (static config) | ✅ `templates/launch-countdown` |
| `sponsor-wall` | supporter monogram grid + "support the work" CTA | `[project.sponsors]` (static config; FUNDING.yml enrichment lands with GitHub enrichment) | ✅ `templates/sponsor-wall` (static data) |
| `benchmark-report` | full benchmark sheet: `benchmark_bars` + `terminal_build` methodology footer | static config | ✅ `templates/benchmark-report` |
| `podcast-episode` | episode OG: title, guest monogram, duration chip, play CTA | `project.episode` (static config) | ✅ `templates/podcast-episode` |
| `changelog-video` | animated changelog poster: version rail with per-release entrance stagger | `project.versions` (already flows) | ✅ `templates/changelog-video` |

### Composition rules (what makes this "not only GitHub")

1. The URL grammar stays: `img.oghi.dev/{kind}/{id}.{ext}` — a new registry
   is a new `kind`, never a template change.
2. `registry_meta` is namespaced per registry (`{"npm": …, "crates": …}`) —
   templates derive behavior (e.g. `ui.install` commands) from the namespace,
   never from hardcoded registries.
3. Normalization maps every registry onto the SAME `ProjectData` core
   (name/version/description/downloads/homepage/topics) so every template
   works with every registry on day one.
4. Siblings (downloads, releases, contributors) stay per-registry
   `Source`s with their own cache keys and ETags — quota-free 304s scale
   the same way.
