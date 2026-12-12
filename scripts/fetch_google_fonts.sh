#!/usr/bin/env bash
# Downloads the ADR-43 Google Fonts wave (SIL OFL 1.1, fontsource latin
# static subsets) into assets/fonts. Idempotent: re-running re-fetches and
# overwrites in place. Every file must be a real WOFF2 or the script fails.
set -euo pipefail

DIR="$(cd "$(dirname "$0")/.." && pwd)/assets/fonts"
BASE="https://cdn.jsdelivr.net/fontsource/fonts"

# family@version-dir -> weights (latin static instances)
FONTS=(
  "manrope:400 500 600 700 800"
  "sora:400 500 600 700"
  "outfit:400 500 600 700"
  "dm-sans:400 500 600 700"
  "playfair-display:400 500 600 700"
  "lora:400 500 600 700"
)

# CamelCase output names matching the Rust `face!` registrations.
declare -A NAMES=(
  ["manrope"]="Manrope"
  ["sora"]="Sora"
  ["outfit"]="Outfit"
  ["dm-sans"]="DMSans"
  ["playfair-display"]="PlayfairDisplay"
  ["lora"]="Lora"
)

fail=0
for entry in "${FONTS[@]}"; do
  id="${entry%%:*}"
  weights="${entry#*:}"
  name="${NAMES[$id]}"
  for weight in $weights; do
    out="${name}-${weight}.woff2"
    url="${BASE}/${id}@latest/latin-${weight}-normal.woff2"
    if curl -sfL -o "${DIR}/${out}" "$url"; then
      magic=$(head -c 4 "${DIR}/${out}" | od -An -c | tr -d ' \n')
      if [ "$magic" != "wOF2" ]; then
        echo "FAIL magic: ${out}" >&2
        fail=1
      else
        echo "ok ${out} ($(wc -c < "${DIR}/${out}") bytes)"
      fi
    else
      echo "FAIL download: ${url}" >&2
      fail=1
    fi
  done
done

exit "$fail"
