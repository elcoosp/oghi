# Launch runbook (M7)

Everything is built; this is the checklist that turns the codebase into the
public product. Owner-facing, in launch order.

## 1. Infrastructure (P0 blockers)

- [ ] Domain `oghi.dev` + `img.oghi.dev` (CDN in front of `oghi-server` —
      the responses already carry `Cache-Control: public, max-age=300,
      stale-while-revalidate=86400` and strong `ETag`s).
- [ ] Deploy `oghi-server` (single static binary):
      ```bash
      OGHI_SESSION_SECRET=…        # 32+ random bytes (rotatable)
      OGHI_PUBLIC_URL=https://oghi.dev
      OGHI_GITHUB_CLIENT_ID=…      # OAuth app, callback /auth/github/callback
      OGHI_GITHUB_CLIENT_SECRET=…
      OGHI_GITHUB_WEBHOOK_SECRET=… # repo webhooks → /v1/webhooks/github
      OGHI_LS_SIGNING_SECRET=…     # Lemon Squeezy → /v1/webhooks/lemonsqueezy
      OGHI_LS_STORE_HOST=… OGHI_LS_MAKER_VARIANT=… OGHI_LS_PRO_VARIANT=… OGHI_LS_TEAM_VARIANT=…
      OGHI_GITHUB_TOKEN=…          # raises the registry budget (recommended)
      OGHI_CACHE_DIR=/var/cache/oghi
      ```
- [ ] Set the same limits consciously: `OGHI_ANON_RPM` (240), `OGHI_PREVIEW_RPM`
      (30), `OGHI_AUTH_RPM` (10) — tune against real CDN traffic.
- [ ] Analytics on (self-hosted Umami, [`docs/ANALYTICS.md`](ANALYTICS.md)):
      `docker compose -f deploy/docker-compose.yml up -d`, create the website
      in the Umami UI, set `OGHI_ANALYTICS_BASE_URL=http://umami:3000` +
      `OGHI_ANALYTICS_WEBSITE_ID=<id>` on `oghi-server`. Funnel events
      (`checkout_click`, `api_render`, `live_image`, `pack_fetch`) land in
      one dashboard — the §4 metrics below become observable from day one.
- [ ] CI/CD is repo-side (`.github/workflows/`): CI gates every push
      (fmt, clippy pedantic, tests, SPA typecheck + build, cargo audit),
      `Security` runs CodeQL + dependency audits weekly, and pushing a
      `v*` tag ships release binaries + a multi-arch GHCR image + a GitHub
      Release — the deploy story is `docker compose -f deploy/docker-compose.yml up -d`.
- [ ] Publish crates `oghi-*` to crates.io + build release artifacts
      (`oghi-x86_64-unknown-linux-gnu.tar.gz`) — the Action downloads them.
- [ ] Swap `MemoryStores` for the SQL topology (`migrations/0001_init.sql`)
      and enable the `redis` quota counters when the user base justifies it;
      the store traits are the seam (ADR 20) — routes do not change.

## 2. Product go-live

- [ ] Landing (`/`) + playground (`/playground`) smoke-test against the
      deployed domain (og:image URLs must be absolute — `OGHI_PUBLIC_URL`).
- [ ] GitHub OAuth app live → `/dashboard` reachable end-to-end.
- [ ] Lemon Squeezy store: Maker/Pro/Team variants mapped (webhook flips
      tiers — pinned by `lemonsqueezy_webhook_flips_tiers`).
- [ ] `oghi-sync` Action published (`oghi-dev/oghi/action@main`) + a dogfood
      repo running it in `--check` mode.
- [ ] Dogfood: oghi's own repo runs oghi (README banner + social preview).

## 3. Announcement assets (generated with oghi itself)

```bash
cargo run -p oghi-cli -- release v1.0.0 --announce   # bundle + post drafts
```

- [ ] Show HN draft (positioning: "Show HN: oghi — animated social cards for
      GitHub repos, pure Rust, no headless browser") — lead with the demo
      GIF + the playground link.
- [ ] r/rust post: engineering angle (Takumi layout engine, single 16 MB
      binary, ETag/single-flight registry stack, golden pixel tests).
- [ ] X thread: before/after repo cards + the 6 animation presets.
- [ ] Every asset carries the oghi watermark off (dogfooding = Pro).

## 4. Success metrics to watch (SPEC §12, J+90)

| Metric | Target |
|---|---|
| Repos with an oghi card | 10 000 |
| Live-URL requests / month | 5 M |
| P95 render (hot cache) | < 50 ms (contract: full render < 250 ms) |
| Free → paid conversion | 2–5 % (OpenView/ChartMogul band) |
| oghi-sync Actions installed | 500 |

## 5. Known trade-offs accepted at launch (ADRs)

- Memory stores + in-memory rate limiter (single-node) — swap via store
  traits / CDN+Redis when scale demands (ADRs 20, 28).
- API-key paste instead of OAuth device flow for the CLI (ADR 30).
- Social preview commits via the Action — GitHub has no upload API (§14).
