# Golden renders

Pixel non-regression guards (SPEC §6.3, ARCHITECTURE.md decision 4).

- `<template>-<preset>-<theme>.png.hash` — XXH-style hash of the **encoded**
  PNG bytes produced by `oghi-render` tests with the shared fixture.
- First local run bootstraps missing `.hash` files; **commit them**.
- CI (`golden-committed` job) fails if hashes change without review, and
  `test::golden_*` fails on any byte diff (pinned `takumi =2.17.1` keeps the
  encoder deterministic).

## Workflow after an intentional visual change

1. `cargo test -p oghi-render` — test fails with old hash / bootstraps new one.
2. Justify the diff in the PR (screenshot rendered to `target/` artifacts).
3. Commit the new `.hash` files.

Rendered images for human inspection land under `target/` — wire an artifact
upload job when the template count grows.
