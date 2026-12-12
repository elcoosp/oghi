# The oghi developer asset pack (ADR-37)

oghi standardizes developer visual assets around **presets** instead of
arbitrary sizes: `template + input props + theme → standardized renditions →
manifest + URLs + embed snippets`. This document is the catalog the CLI and
the API both speak.

## The v1 preset catalog

| Preset | Sizes | Formats | Themes | Source |
|---|---|---|---|---|
| `og` | 1200×630, 1600×840 | PNG, JPEG, WebP | dark + light | template render |
| `github` | 1280×640 | PNG, JPEG, WebP | dark + light | template render |
| `readme` | 1280×400, 2560×800 @2x | PNG, WebP | dark + light | template render |
| `readme-animated` | 1280×400 | GIF, APNG + poster PNG (+ MP4/WebM when `ffmpeg` exists) | dark + light | template render (animated) |
| `square` | 512×512, 1024×1024 | PNG, WebP | dark + light | template render |
| `terminal` | 960×600, 1200×675 | PNG, WebP + GIF (+ MP4/WebM) | dark + light | `repo-terminal` render |
| `favicon` | 16/32/48/180/192/512 | PNG + `favicon.svg` + `favicon.ico` + `site.webmanifest` | light | brand mark (executor-drawn) |
| `badge` | heights 20/28/32 @1x/@2x | PNG + SVG | light | brand mark (executor-drawn) |

Default templates: `repo-classic` (og/github/readme/square), `repo-gradient`
(readme-animated), `repo-terminal` (terminal). `--template` overrides one
voice across all template presets. Favicon/badge are brand marks drawn by
the executor (accent tile + project initial; badge values resolve from
`project.version` / `project.license`).

## Naming convention

Every filename is **self-describing** — template and theme ride in the
name, so files stay identifiable once they leave their folder tree
(unpacking a pack flat never produces ambiguous `1200x630@1x.png` twins):

```text
{asset}/{theme}/{template}-{theme}-{width}x{height}@{scale}x.{format}
readme/light/repo-classic-light-2560x800@2x.png
readme/dark/repo-gradient-dark-1280x400@1x.gif
og/dark/repo-classic-dark-1200x630@1x.png
terminal/light/repo-terminal-light-poster-960x600.png
favicon/favicon-32x32.png
favicon/apple-touch-icon-180x180.png
badge/version-28@2x.png
```

The two readme presets **share the `readme/` tree** — static and animated
renditions of the same banner live side by side. Animated outputs always
ship a first-frame poster (`{template}-{theme}-poster-{w}x{h}.png`).
Favicon files keep the fixed browser-mandated names; badges keep their
label-height names (embed snippets reference them verbatim).

## Byte budgets (recorded honestly in the manifest)

| Output | Budget |
|---|---|
| OG card (each format) | 300 KB |
| GitHub preview | 400 KB |
| README static banner | 300 KB |
| README GIF | 2 MB · APNG 2.5 MB · MP4 3 MB · WebM 2 MB |
| Terminal demo | 300 KB static / 2 MB animated |
| Square | 200 KB |
| Favicon (per file) | 20 KB |
| Badge | SVG 10 KB · PNG 30 KB |

Every manifest output carries `budget_bytes` + `within_budget`. `oghi pack`
prints a `warning [budget]` line for every over-budget rendition — a heavy
animated banner is a visible product fact, not a surprise. MP4/WebM
conversions shell out to `ffmpeg` when present and record `status:
"skipped"` + the reason when not; nothing ever skips silently.

## Formats policy

- **OG images**: PNG canonical (crawler compatibility), JPEG + WebP beside
  it. Static only — animated assets live separately.
- **README banners**: PNG/WebP static; **GIF** is the animated
  compatibility format, MP4 (H.264, `yuv420p`, `+faststart`) and WebM (VP9)
  are the small/quality formats for docs.
- **Badges/icons**: SVG first-class (self-contained, no remote fonts),
  PNG @1x/@2x beside.
- **Favicon**: `favicon.svg` + standard PNG set + multi-size `favicon.ico`
  (PNG-compressed entries) + `site.webmanifest`.

## Manifest

Every pack ships `manifest.json`:

```json
{
  "manifest_version": 1,
  "source": "gh/elcoosp/oghi",
  "project": "oghi",
  "templates": { "og": "repo-classic", "readme-animated": "repo-gradient" },
  "themes": ["dark", "light"],
  "outputs": [
    {
      "preset": "og", "role": "static", "format": "png",
      "theme": "dark", "width": 1200, "height": 630, "scale": 1,
      "path": "og/dark/repo-classic-dark-1200x630@1x.png",
      "url": "https://cdn.example.com/acme/og/dark/repo-classic-dark-1200x630@1x.png",
      "content_type": "image/png", "bytes": 104512,
      "budget_bytes": 300000, "within_budget": true,
      "status": "rendered", "encoder": "takumi"
    },
    {
      "preset": "readme-animated", "role": "animated", "format": "mp4",
      "theme": "dark", "path": "readme/dark/repo-gradient-dark-1280x400@1x.mp4",
      "bytes": 161233, "budget_bytes": 3000000, "within_budget": true,
      "status": "rendered", "encoder": "ffmpeg",
      "animation": { "fps": 25, "duration_ms": 3600, "loop": true }
    }
  ]
}
```

Video conversions (MP4/WebM) encode from the **APNG master** rendition
(full frame rate, no palette quantization; GIF is the fallback) and
repeat the source timeline until the video clears the 3-second SPEC §11
floor — a 1.2 s entrance ships as a 3.6 s, 90-frame video. The
manifest's `animation` block records the delivered fps and duration
honestly (timeline repeats included).

`generated_at` is omitted by default (deterministic, CI-friendly
byte-identical packs); pass `--timestamp` to stamp the wall clock.

## Embed snippets

`embed/readme.md` — README banner with GitHub mode fragments + animated
variants + badges:

```md
![oghi banner light](readme/light/repo-classic-light-1280x400@1x.png#gh-light-mode-only)
![oghi banner dark](readme/dark/repo-classic-dark-1280x400@1x.png#gh-dark-mode-only)
```

`embed/og.html` — Open Graph/Twitter meta (PNG primary, width/height/alt).
`embed/picture.html` — docs `<picture>` with `prefers-color-scheme` +
retina @2x. `embed/video.html` — docs `<video>` (only when an MP4 actually
rendered).

## The hosted plan endpoint

`GET /v1/pack/{kind}/{id}/manifest.json` returns the same catalog as a
**plan of hosted URLs** (`plan: true`, `status: "planned"`) — every
rendition maps onto the live-image grammar with explicit
`w`/`h`/`theme`/`template` params. Zero rendering; wire a CDN + snippets
from it, or execute the identical catalog offline with `oghi pack`.

## CLI

```bash
oghi pack gh/elcoosp/oghi --out dist/                 # full catalog, both themes
oghi pack . --presets og,readme,favicon --theme dark  # a slice
oghi pack npm/oghi --template repo-terminal --base-url https://cdn.example.com/acme
oghi pack . --no-videos --timestamp                   # no ffmpeg, wall-clock stamp
```
