#!/usr/bin/env bash
# Naming guard (SPEC §2): the standalone token "ogi" is forbidden everywhere.
# The product name is `oghi` — always with the "h".
#
# The pattern is assembled from pieces so this script never contains the
# forbidden token itself (self-scan safe). docs/SPEC.md is excluded because it
# documents the rule and legitimately quotes the forbidden token.
set -euo pipefail

cd "$(dirname "$0")/.."

TOKEN="$(printf 'o''g''i')"
PATTERN="\b${TOKEN}\b"

# ripgrep with word boundary; exclude the rule-documentation file.
if command -v rg >/dev/null 2>&1; then
  HITS="$(rg -n --hidden --glob '!target' --glob '!docs/SPEC.md' --glob '!scripts/check-naming.sh' "$PATTERN" . || true)"
else
  HITS="$(grep -rnE "$PATTERN" --exclude-dir=target --exclude-dir=.git \
      --exclude=check-naming.sh . | grep -v 'docs/SPEC.md' || true)"
fi

if [[ -n "$HITS" ]]; then
  echo "✗ Naming guard failed: standalone token '${TOKEN}' found (expected 'oghi'):"
  echo "$HITS"
  exit 1
fi

echo "✓ Naming guard passed: no standalone '${TOKEN}' token (product name is 'oghi')."
