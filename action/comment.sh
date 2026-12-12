#!/usr/bin/env bash
# oghi-action — PR preview comment (v0.12, parking-lot item).
#
# Posts (or idempotently refreshes) ONE sticky PR comment carrying the
# rendered card and — when a base image is given — the `oghi diff`
# visual-regression verdict. The comment is found by a hidden HTML marker
# so repeated pushes update in place instead of flooding the thread.
#
# Inputs arrive as environment variables (GitHub composite convention):
#   INPUT_COMMENT_IMAGE   live URL of the card to embed (required)
#   INPUT_DIFF_BASE_IMAGE live URL/registry id of the base rendering (optional)
#   GH_TOKEN / GITHUB_TOKEN, GITHUB_REPOSITORY, PR_NUMBER
#
# Requires `gh` (preinstalled on GitHub runners) and the rendered image
# from the sync step (oghi sync --dir before this step).

set -euo pipefail

: "${INPUT_COMMENT_IMAGE:?comment image URL is required}"
: "${GITHUB_REPOSITORY:?GitHub repository context missing}"
: "${PR_NUMBER:?pull-request number missing}"

MARKER="<!-- oghi-preview-comment -->"

echo "diffing (visual regression)…"
DIFF_SECTION=""
if [ -n "${INPUT_DIFF_BASE_IMAGE:-}" ]; then
  # The diff never fails the job: a changed card is INFORMATION here.
  DIFF_OUTPUT="$(oghi diff "${INPUT_DIFF_BASE_IMAGE}" "${INPUT_COMMENT_IMAGE}" --pixel 2>&1 || true)"
  DIFF_SECTION="
**Visual regression** (\`oghi diff --pixel\`, base \`${INPUT_DIFF_BASE_IMAGE}\`):

\`\`\`
${DIFF_OUTPUT}
\`\`\`
"
fi

BODY="${MARKER}
## 🖼️ oghi card preview

![preview](${INPUT_COMMENT_IMAGE})

\`${INPUT_COMMENT_IMAGE}\`
${DIFF_SECTION}
<sub>Updated by the [oghi action](https://github.com/oghi-dev/oghi) — this comment refreshes on every push.</sub>"

# Find an existing comment by marker, then create or patch it.
COMMENT_ID="$(gh api \
  "repos/${GITHUB_REPOSITORY}/issues/${PR_NUMBER}/comments" \
  --jq ".[] | select(.body | startswith(\"${MARKER}\")) | .id" \
  | head -n1 || true)"

PAYLOAD="$(printf '{"body": %s}' "$(printf '%s' "${BODY}" | jq -Rs .)")"

if [ -n "${COMMENT_ID}" ]; then
  gh api -X PATCH \
    "repos/${GITHUB_REPOSITORY}/issues/comments/${COMMENT_ID}" \
    --input - <<< "${PAYLOAD}" >/dev/null
  echo "refreshed comment ${COMMENT_ID}"
else
  gh api -X POST \
    "repos/${GITHUB_REPOSITORY}/issues/${PR_NUMBER}/comments" \
    --input - <<< "${PAYLOAD}" >/dev/null
  echo "posted preview comment"
fi
