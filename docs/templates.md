# Template author guide

Everything you need to write an oghi template — "any front-end developer in
20 minutes" (SPEC §6.4). A template is a **self-contained folder** embedded
in the gallery at compile time:

```text
crates/oghi-templates/src/templates/<id>/
├── template.html   # HTML + MiniJinja; inline styles; Tailwind v4 via tw=""
└── oghi.toml       # metadata: name, description, animations, presets, fonts
```

## The four root variables

| Variable | Type | Notes |
|---|---|---|
| `project` | `ProjectData` (oghi-core) | normalized registry data; every key is **always defined** (absent data is `null`/`[]`) |
| `brand` | Brand Kit view + palette overrides | `palette`, `primary`, `accent`, `background`, `text`, `font`, `logo_url`, `footer_text`, `corner_style` |
| `theme` | `"dark"` \| `"light"` | already resolved — no `Auto` reaches a template |
| `meta` | `{width, height, theme, watermark, animation}` | `animation` is the preset name or `null` |

## The design system (four layers)

Templates never hand-roll colors or typography. Four shared layers compose:

| Layer | File | Owns |
|---|---|---|
| L1 tokens | `_shared/tokens.css` | CSS custom properties (`--canvas`, `--fg`, `--accent`, `--fs-*`, `--shadow-panel`, …) + role classes (`.tk-display`, `.tk-panel`, `.tk-frame`, `.tk-dots`) |
| L2 components | `_shared/macros.html` | token-driven `ui.*` components |
| L3 motion | `_shared/presets.css` | shared `@keyframes` + stagger utilities |
| L4 art direction | each `template.html` | layout + decor choices only |

**Surface contract (v3.1, ADR-39)** — content surfaces are opaque:
`--surface`/`--surface-2` hold the exact composite of the old glass washes
over `--canvas`, so decor layers (dot grids, mesh, spotlight) always stay
behind panels and window chrome instead of bleeding through.

**Root composition** — every card starts with `ui.root`, which owns the theme
class switch (the only theme branch you write), the **derived identity**
(ADR-33: palette preset + brand colors → `--accent/--accent-2/--on-accent/
--glow/--spot/--beam`, with `--muted/--subtle` re-derived from a custom
`text`), full-bleed geometry and the base font:

```jinja
{% import "_shared/macros.html" as ui with context %}
{%- set ID = identity(theme, brand) -%}
<style>{% include "_shared/tokens.css" %}</style>

{% call ui.root(justify="space-between") %}
  {{ ui.mesh(ID.mesh, opacity=0.45) }}  {# mesh recolors with the identity #}
  {{ ui.dots(opacity=0.5) }}            {# fine dot grid #}
  {{ ui.frame() }}                      {# inset hairline vignette #}

  <div class="tk-display">{{ project.name }}</div>
  {{ ui.chip("v1.2.0", variant="solid", mono=true) }}
  {{ ui.install("cargo add " ~ project.name) }}
  {{ ui.stat_row([ui.stat("stars", project.stars | compact_number)]) }}

  {% if meta.watermark %}{{ ui.watermark() }}{% endif %}
{% endcall %}
```

Because components read `var(--token)`, and the root re-derives those tokens
from `identity(theme, brand)`, swapping `brand.palette` (or a single accent
color) restyles the entire tree — mesh, glow, spotlight, beam and on-accent
ink included — with **zero template edits and zero hardcoded hex**. The
dark/light switch is `tk-dark` / `tk-light` on the root; re-scale a template
for a non-OG preset by overriding the `--fs-*` tokens inline (see
`profile-banner`).

### The identity layer (ADR-33)

`identity(theme, brand)` resolves one accent pair, then derives everything
else. Precedence: explicit `primary`/`accent` colors > named `palette` >
the `cobalt` default. Bundled palettes:

| Palette | Dark pair | Light pair | Feel |
|---|---|---|---|
| `cobalt` *(default)* | `#4d8dff → #86b6ff` | `#1d4ed8 → #3b82f6` | graphite canvas, confident blue |
| `ocean` | `#38bdf8 → #2dd4bf` | `#0369a1 → #0e7490` | sky → teal |
| `ember` | `#fb923c → #fbbf24` | `#c2410c → #b45309` | copper workshop, warm |
| `forest` | `#10b981 → #34d399` | `#047857 → #059669` | open-source emerald |
| `rose` | `#fb7185 → #fda4af` | `#be123c → #e11d48` | deliberate pink |
| `grape` | `#a78bfa → #c4b5fd` | `#6d28d9 → #7c3aed` | purple, opt-in only |
| `mono` | `#e4e4e7 → #ffffff` | `#18181b → #52525b` | pure zinc, Vercel mode |

Derived values (recomputed from the FINAL accent pair, per theme):
`--glow` (0.4 / 0.24 alpha), `--spot` (0.26 / 0.10), `--beam` (0.17 / 0.08),
`ID.mesh` (accent 0.34 / accent-2 0.22 / neutral lift) and `--on-accent` ink
by luma — light accents (e.g. `mono`) automatically flip solid chips to dark
text.

**Where customization reaches the user** (same override keys on every
surface: `palette`, `primary`, `accent`, `background`, `text`):

| Surface | Syntax |
|---|---|
| `oghi.toml` | `[project.brand] palette = "ember"` (or `primary = "#22d3ee"`) |
| CLI | `oghi render gh/o/r --palette ember --color primary=#22d3ee --color canvas=#050505` |
| Live URL | `img.oghi.dev/gh/o/r.png?palette=ember` (plus `&accent=&accent2=&canvas=&text=`) |
| `POST /v1/render` | `"spec": {"palette_overrides": {…}}` or the top-level `"brand"` map |
| Brand Kit API | `PUT /v1/brand-kit` (`palette` field) + dashboard editor |

**Component catalog** (`_shared/macros.html`, all token-driven):

| Component | Purpose |
|---|---|
| `root(padding, justify, extra)` | card root: theme + Brand Kit tokens + geometry |
| `chip(text, variant, mono)` | status chip — `glass` (default) / `solid` / `outline` / `mono` |
| `mono_tag(text)` | monospace tag (versions, commands) |
| `stat(label, value)` / `stat_row(items)` | tabular-mono stat + hairline-divided row |
| `monogram(name, size, radius)` | deterministic identity gradient + ring |
| `monogram_strip(names)` / `avatar_stack(names)` | flat row / overlapping ringed stack |
| `eyebrow(text)` | accent tick + tracked uppercase label |
| `panel(radius, padding)` | glass panel wrapper (`{% call %}` composition) |
| `install(command, prefix)` | install-command pill (`$ cargo add oghi`) — accent prompt, mono command |
| `install_command(project)` / `install_prefix(project)` | THE canonical install-line derivation — the registry namespace decides (`docker pull`, `brew install`, `gem install`, `dotnet add package`, `composer require`, `mvn dependency:get`, `deno add jsr:`, the mix.exs dep tuple for hex, `git clone` fallback); `install_prefix` returns `mix.exs` for hex, `$` otherwise |
| `divider()` | hairline rule |
| `empty(message)` | explicit empty state |
| `glow(size, color, opacity, left, top, blur)` | blurred ambient-light orb |
| `mesh(colors, opacity)` | layered radial mesh — pass `ID.mesh` (identity-derived, ADR-33) |
| `spotlight(x, opacity)` / `beam(...)` | accent-tinted stage light / light shaft (token-driven) |
| `ghost_glyph(text, ...)` | oversized ghosted display character |
| `dots(opacity)` / `frame()` / `vignette()` | dot grid / inset vignette / edge falloff |
| `watermark()` | free-tier badge (SPEC §6.3), canonical implementation |
| `badge_row(items)` / `dependency_logos(names)` | native shields pills / "built with" brand-icon credit line (official Simple Icons logos, ADR-34, **chromeless** — the logo IS the badge; monogram fallback for unknown names) |
| `brand_icon(name, size, radius, chrome)` | official brand logo — registries, languages, ecosystems (ADR-34); `chrome=true` (default) wraps it in the chip circle, `chrome=false` renders the raw logo; unknown names fall back to the hash monogram |
| `registry_key(project)` | canonical registry namespace decision (`docker`/`brew`/…/`github`) — the sibling of `install_command`; derive brand art from the same answer |
| `browser_frame(url)` | macOS window chrome around a `{% call %}` body (signal-token traffic lights) |
| `terminal_build(lines)` | build log with CSS-border ticks (`{text, ok}` shape) |
| `stat_hero(value, label, spark?)` | oversized metric + CSS sparkline bars |
| `quote_wall(quotes)` | 1–3 testimonial panels — `{text, author, role?}`, deterministic monograms |
| `benchmark_bars(items, caption?)` | max-scaled comparison bars — numeric `value`, optional `display` |
| `roadmap_rail(columns)` | Now / Next / Later planning rail — `{label, status, items, empty}` columns, semantic signal dots, equal-height panels |
| `sparkline(points, height, gap)` | star-momentum bars (0–100 max-scaled, ADR-38) — the `stat_hero` bar grammar for any time series; renders nothing on empty input |
| `sponsor_row(funding, size)` | FUNDING.yml links (ADR-38): platform brand icons + labels + handles; pairs with the sponsor-wall auto-fill |
| `progress_rail` *(inline in launch-countdown)* | percentage-driven readiness rail — accent gradient fill + mono `% ready` caption |

Filters registered on every render environment:

| Filter | Example | Output |
|---|---|---|
| `compact_number` | `{{ 3100 \| compact_number }}` | `3.1K` (`1_234_567` → `1.2M`) |
| `rgba(hex, a)` | `{{ fg \| rgba(0.08) }}` | `rgba(238, 242, 248, 0.080)` — glass/hairline primitive |
| `mix(a, b, t)` | `{{ fg \| mix(bg, 0.12) }}` | blended hex — derived tones |
| `on_color(bg)` | `{{ chip_bg \| on_color }}` | readable `#ffffff`/`#0d1117` by luma |
| `monogram_colors` | `{{ name \| monogram_colors }}` | `{"bg": "#57606a", "fg": "#ffffff"}` — stable per name |
| `truncate` | `{{ text \| truncate(110) }}` | clipped + `…` when cut |

Typography: the bundled **Geist** (sans) and **Geist Mono** faces are compiled
into the binary (`oghi-render::fonts`, ADR-31) — `font-family: Geist` Just
Works on every host and renders byte-identically. Use the `tk-mono` class for
tabular numerals in stats.

## The font layer (ADR-36)

The style layer owns the chrome; a **font pack** owns the *typographic
voice* — the sans/mono family pair every template renders with. Six packs
ship, each pairing a sans with a mono cut for the same job:

| Pack | Sans | Mono |
|---|---|---|
| `geist` *(default)* | Geist | Geist Mono |
| `inter` | Inter | JetBrains Mono |
| `ibm-plex` | IBM Plex Sans | IBM Plex Mono |
| `space-grotesk` | Space Grotesk | Space Mono |
| `jetbrains-mono` | JetBrains Mono | JetBrains Mono |
| `geist-mono` | Geist Mono | Geist Mono |

All 28 faces (OFL 1.1, latin subsets, ~0.5 MB total) compile into the binary
so every render stays byte-identical on every host. The card root emits the
font vars **after** the style vars — an explicit user font wins over a
style's ambient mono voice (`--font terminal --font inter` = terminal chrome,
Inter ink). Free-form stacks are allowed for `OGHI_FONTS_DIR` faces and are
character-allowlisted before they ever reach a template.

Same DX contract as palettes and styles — one key, five surfaces (all
validated eagerly):

| Surface | How |
|---|---|
| Brand Kit (`oghi.toml` / `PUT /v1/brand-kit`) | `[project.brand] font = "inter"` (dashboard ships the pack datalist) |
| CLI | `oghi render gh/elcoosp/oghi --font ibm-plex` (also `--color font=…`) |
| Live URL | `img.oghi.dev/gh/elcoosp/oghi.png?font=space-grotesk` (hashed into the ETag) |
| `/v1/render` body | `{"spec": {"palette_overrides": {"font": "jetbrains-mono"}}}` |
| Web | playground select + landing "Fonts" strip |

## The style layer (ADR-35)

Palettes (ADR-33) own the *colors*; a **style** owns the *chrome language* —
geometry (radius scale), surface treatment (glass vs flat), light physics
(glow/spot/beam on or off), decor layers (mesh, drafting grid, CRT scanlines,
seam, frame) and the typographic voice (sans vs mono). Four presets ship:

| Style | Voice |
|---|---|
| `graphite` (default) | glass surfaces & light physics — the signature look, a strict no-op |
| `blueprint` | engineering drawing: drafting grid, flat surfaces, dashed frame, mono annotations |
| `editorial` | print spread: near-square corners, hairlines on bare paper, no decor physics |
| `terminal` | CRT console: scanlines, edge falloff, mono everywhere |

Styles are orthogonal: any style × any palette × any theme composes
coherently, because a style never introduces a color — it only re-issues
existing design tokens at the card root (after the identity vars, so it wins
the cascade) and flips decor flags the shared macros consult. Decor macros
(`ui.mesh`, `ui.spotlight`, `ui.vignette`, `ui.beam`, `ui.dots`, `ui.frame`)
render empty when the active style turns them off; `ui.root` emits the
drafting grid / scanline layers itself when the style wants them.

**Optimal DX — one key, five surfaces** (all validate eagerly against the
bundled preset names):

| Surface | How |
|---|---|
| Brand Kit (`oghi.toml` / `PUT /v1/brand-kit`) | `[project.brand] style = "blueprint"` |
| CLI | `oghi render gh/elcoosp/oghi --style blueprint` (also `--color style=…`) |
| Live URL | `img.oghi.dev/gh/elcoosp/oghi.png?style=blueprint` (hashed into the ETag) |
| `/v1/render` body | `{"spec": {"palette_overrides": {"style": "terminal"}}}` |
| Web | playground + dashboard Brand Kit selects, landing "Styles" strip |

## Animation presets (SPEC §11)

Guard all motion on `meta.animation` so **static renders stay byte-identical**
(golden pixel hashes depend on it):

```jinja
{% if meta.animation == "shimmer" %}
<style>{% include "_shared/presets.css" %}</style>
{% endif %}
```

Available preset CSS in `_shared/presets.css`: `p-rise` (+ `p-rise-d0..d5`
delays), `p-fade` (decor fades), `p-pulse` (glow breathing), `p-sweep`/
`p-sweep-host` (shimmer), `p-spin`/`p-spin-host` (gradient-spin),
`p-carousel-host` + `p-carousel-track` (carousel), `p-blink` (terminal-type).
Count-up stays template-local (per-digit keyframes depend on
the real values). Looping presets must be **seamless**: for a carousel, render
the member set **twice** inside the track — translating `-50%` then loops
without a visible seam.

Declare what you support in `oghi.toml`; the renderer rejects anything else:

```toml
name = "Org card"
description = "Organization overview: repos count, focus chips and member carousel."
animations = ["carousel"]
presets = ["og", "readme"]
fonts = ["Geist"]
```

## Hard rules

1. **Inline styles + `tw` attributes only** — the engine guarantees this
   subset; no external CSS files, no JS.
2. **No remote `<img>`** — avatars are monograms (ADR-14); remote fetches
   would break deterministic goldens.
3. **Every data slot has an explicit empty state** (`ui.empty` or text).
4. **Never branch layout on live-data shape alone** — a card must render
   sensibly with `ProjectData::new("x")`.
5. Colors come from `brand.*` with dark/light fallbacks — never hardcode a
   theme without a fallback arm.

## Workflow

```bash
cargo run -p oghi-cli -- templates                     # list the gallery
cargo run -p oghi-cli -- watch ./my-template-dir       # hot-reload preview
cargo test -p oghi-render golden                       # goldens (bootstraps new ids)
```

`watch` resolves `_shared/` from your template folder first, so you can iterate
on shared components locally before proposing them upstream. New templates get
a golden hash on their first `cargo test -p oghi-render` run — commit it; any
later pixel diff fails CI unless you consciously re-commit (SPEC §6.3).
