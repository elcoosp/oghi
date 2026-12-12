# oghi-action — the `oghi-sync` GitHub Action (M6, P0-13)

Keeps a repository's committed card assets fresh: the **social preview**
(`.github/social-preview.png` — GitHub has no upload API, committing the
file is the documented approach, SPEC §14) and the **README banner**
(`.oghi/readme-banner.webp` + poster + GIF fallback).

The action shells out to the `oghi` binary (composite action — no Node
build step, same single-binary story as the product) and runs
`oghi sync` (see `crates/oghi-cli/src/sync.rs`).

## Usage

```yaml
name: social-cards
on:
  push:
    branches: [main]
    paths: ["oghi.toml", "README.md"]
  workflow_dispatch:

permissions:
  contents: write

jobs:
  sync:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: oghi-dev/oghi/action@main
        with:
          commit: "true"
```

## Drift-guard mode (CI check, no writes)

```yaml
      - uses: oghi-dev/oghi/action@main
        with:
          check: "true"
```

Exits 1 listing stale assets when committed cards no longer match
`oghi.toml` — flip the job red instead of silently shipping an outdated
preview.

## Inputs

| Input | Default | Description |
|---|---|---|
| `check` | `false` | Drift guard: report + fail, write nothing |
| `commit` | `true` | Commit refreshed assets as `oghi-bot` |
| `dir` | `.` | Directory containing `oghi.toml` |
| `oghi-version` | `latest` | CLI version (prebuilt download, cargo fallback) |

## What gets committed

| Path | Content |
|---|---|
| `.github/social-preview.png` | Static OG card 1200×630 (repo-classic) |
| `.oghi/readme-banner.webp` | Animated README banner 1280×320 (shimmer) |
| `.oghi/readme-banner-poster.png` | Static poster of the banner |
| `.oghi/readme-banner.gif` | GIF fallback for renderers without WebP |

Commit message: `chore(oghi): refresh social cards`. Re-runs are no-ops
when nothing changed (byte-exact idempotence, pinned by tests).
