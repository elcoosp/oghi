#!/usr/bin/env bash
# Render the full 12-template gallery in dark + light at the OG preset,
# plus profile-banner at the README banner preset and a palette showcase
# strip. Dogfooded: everything renders the product's own repo
# (gh/elcoosp/oghi) — offline fixture data is the same repo, and
# OGHI_GALLERY_LIVE=1 swaps in live registry data when the network allows.
set -euo pipefail
cd "$(dirname "$0")/.."

BIN=target/debug/oghi
SOURCE="gh/elcoosp/oghi"
TPL="$PWD/crates/oghi-templates/src/templates"  # absolute: a bare `crates/…` prefix would parse as crates.io registry coordinates
OUT=gallery
mkdir -p "$OUT"

TEMPLATES=(benchmark-report blog-post changelog changelog-video compare-card component-lab docs-card event-card launch-countdown org-card package-card podcast-episode profile-banner quote release-notes repo-classic repo-contributors repo-gradient repo-minimal repo-terminal roadmap-card sponsor-wall)

for t in "${TEMPLATES[@]}"; do
  for theme in dark light; do
    "$BIN" render "$SOURCE" --template "$t" --theme "$theme" --preset og --out "$OUT/$t-$theme.png"
    echo "ok $t-$theme"
  done
done

# README banner variant for the profile banner template
"$BIN" render "$SOURCE" --template profile-banner --theme dark --preset readme --out "$OUT/profile-banner-dark-banner.png"
"$BIN" render "$SOURCE" --template profile-banner --theme light --preset readme --out "$OUT/profile-banner-light-banner.png"
echo "ok profile-banner banners"

# Palette showcase (ADR-33): one template, the five non-default identities.
for palette in ocean ember forest rose mono; do
  "$BIN" render "$SOURCE" --template repo-gradient --theme dark --preset og --palette "$palette" --out "$OUT/palette-$palette.png"
  echo "ok palette-$palette"
done

# Registry wave showcase: the same grammar, four more registries. Offline
# these render the dogfooded fixture data (same elcoosp/oghi story); with
# OGHI_GALLERY_LIVE=1 they hit the real registry APIs.
for reg in "docker/elcoosp/oghi" "brew/ripgrep" "vscode/tamasfe.even-better-toml" "go/github.com/charmbracelet/lipgloss"; do
  seg="${reg%%/*}"
  "$BIN" render "$reg" --template package-card --theme dark --preset og --out "$OUT/registry-$seg.png"
  echo "ok registry-$seg"
done

# P1 registry wave showcase: RubyGems, NuGet, Hex, Packagist, Maven Central
# and JSR (Deno). Same grammar again — a new registry is a new `kind`, the
# install pill derives itself from the registry namespace. Note `gems` is
# the URL segment (SourceKind::Rubygems); `hex` parses as the registry kind
# here because the CLI resolves `<segment>/<id>` BEFORE filesystem paths
# (a local dir named `hex/` would need a `./` prefix — same escape hatch
# as every other namespace).
for reg in "gems/oghi" "nuget/Oghi" "hex/oghi" "packagist/elcoosp/oghi" "maven/dev.oghi/oghi" "deno/@elcoosp/oghi"; do
  seg="${reg%%/*}"
  "$BIN" render "$reg" --template package-card --theme dark --preset og --out "$OUT/registry-$seg.png"
  echo "ok registry-$seg"
done

# Brand-icon showcase (ADR-34): component-lab over registry demo data — the
# dependency strip renders official Simple Icons logos for known brands
# (npm demo: react / vite / tailwindcss / typescript; docker demo:
# nginx / redis / postgres / grafana), monogram fallback for the rest.
for reg in "npm/oghi" "docker/elcoosp/oghi"; do
  seg="${reg%%/*}"
  "$BIN" render "$reg" --template component-lab --theme dark --preset og --out "$OUT/icons-$seg.png"
  echo "ok icons-$seg"
done

# Style showcase (ADR-35): the chrome-language layer — one template in each
# non-default style, both themes. Styles are orthogonal to palettes, so any
# of these also accepts --palette (the gallery keeps the default identity).
for style in blueprint editorial terminal; do
  for theme in dark light; do
    "$BIN" render "$SOURCE" --template repo-classic --theme "$theme" --preset og --style "$style" --out "$OUT/style-$style-$theme.png"
    echo "ok style-$style-$theme"
  done
done

# Font-pack showcase (ADR-36): the typographic voice layer — one template
# in each non-default pack, dark theme. Fonts are orthogonal to palettes
# and styles; every pack pairs a sans with a coherent mono partner.
for font in inter ibm-plex space-grotesk jetbrains-mono geist-mono; do
  "$BIN" render "$SOURCE" --template repo-classic --theme dark --preset og --font "$font" --out "$OUT/font-$font.png"
  echo "ok font-$font"
done

# Asset-pack demo (ADR-37): the standardized developer pack for the
# dogfooded repo — OG + GitHub preview + README (static + animated) +
# square + favicon set + badges, both themes, with manifest + snippets.
# Videos ride along when ffmpeg exists (graceful skip otherwise).
rm -rf "$OUT/pack"
"$BIN" pack "$SOURCE" --out "$OUT/pack"
echo "ok pack ($(find "$OUT/pack" -type f | wc -l) files)"
