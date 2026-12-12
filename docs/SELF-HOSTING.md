# Self-hosting oghi (v0.11, parking lot D5)

One binary serves the whole product: the live URL grammar, the `/v1` API,
the platform SPA and the webhooks. This document is the complete,
honest environment reference — every variable below is read by the
server (`oghi-server/src/state.rs`); nothing else exists.

## Quickstart (Compose)

```bash
cd docker
cp .env.example .env && $EDITOR .env   # at minimum: the OAuth pair + public URL
docker compose up -d --build
```

Then verify from any machine — `oghi doctor --server` is the v0.11 deploy
probe (health, catalog, render path, then the bound key):

```bash
oghi doctor --server http://localhost:8080
#   [ok  ] health: GET /health → 200 OK
#   [ok  ] templates: GET /v1/templates → 24 templates
#   [ok  ] render: POST /v1/render/preview → 64 KB PNG (render path healthy)
#   [ok  ] auth: GET /v1/me → key valid for octocat        (when a key is bound)
```

## Environment reference

### Required for a real deployment

| Variable                  | Purpose                                                              |
| ------------------------- | -------------------------------------------------------------------- |
| `OGHI_SESSION_SECRET`     | HMAC secret for session cookies. **Must be set in production** — without it every boot mints an ephemeral secret and logs everyone out. |
| `OGHI_PUBLIC_URL`         | Public base URL (`https://img.example.com`) — OAuth redirects, checkout returns, permalink pages. |
| `OGHI_GITHUB_CLIENT_ID`   | GitHub OAuth app client id. Both unset → `/auth/github` answers `503 not_configured`. |
| `OGHI_GITHUB_CLIENT_SECRET` | GitHub OAuth app client secret.                                    |

### Optional integrations

| Variable                    | Purpose                                                            |
| --------------------------- | ------------------------------------------------------------------ |
| `OGHI_GITHUB_TOKEN`         | GitHub token for registry enrichment — raises rate limits dramatically for the live URLs. Strongly recommended on any public deployment. |
| `OGHI_GITHUB_WEBHOOK_SECRET`| Shared secret validating `POST /v1/webhooks/github` (push/release events purge the URL cache). |
| `OGHI_LS_SIGNING_SECRET`    | Lemon Squeezy webhook signature secret.                            |
| `OGHI_LS_STORE_HOST` + `OGHI_LS_MAKER_VARIANT` + `OGHI_LS_PRO_VARIANT` + `OGHI_LS_TEAM_VARIANT` | All four together enable hosted checkout links in `/v1/me` and the billing page. |
| `OGHI_WEB_DIST`             | Directory of the built platform SPA (`web/dist`) served at `/app`. Unset → server-rendered surfaces only. |
| `OGHI_CACHE_DIR`            | File-backed registry ETag cache (persists across restarts). Unset → in-memory cache. |
| `OGHI_FONTS_DIR`            | Extra brand font faces (`.ttf/.otf/.woff/.woff2`); free-form CSS stacks are allowlisted (ADR-36). |
| `OGHI_PRICING_URL`          | Upgrade link in 429 hints (default `https://oghi.dev/pricing`).    |

### Traffic budgets (M7 hardening)

| Variable           | Default | Purpose                                   |
| ------------------ | ------- | ----------------------------------------- |
| `OGHI_ANON_RPM`    | 240     | Anonymous live-URL budget, per IP per min |
| `OGHI_PREVIEW_RPM` | 30      | Playground `/v1/render/preview` budget    |
| `OGHI_AUTH_RPM`    | 10      | OAuth start budget                        |

## State tiers (what persists where)

1. **Hermetic default** — memory stores, memory quota counters, memory
   registry cache. A restart clears accounts, keys, render history and
   cached registry documents. Perfect for demos and evaluation.
2. **`OGHI_CACHE_DIR`** — the registry ETag cache lands on disk; upstream
   registries are not re-fetched after restarts. Accounts still live in
   memory.
3. **`redis` feature** (`cargo build --features redis`) — the crate ships
   `RedisQuotaCounter::connect(url)` for quota counters + single-flight
   keys in multi-replica deployments; wire it at boot through the existing
   quota-trait seam (routes never change).
4. **Durable stores** — `migrations/0001_init.sql` defines the SQL schema
   (users, keys, brand kits, render history, subscriptions). The store
   traits (ADR-20) are the seam: routes never change, the memory
   implementations swap for SQL ones.

## Reverse proxy notes

- Serve the proxy with `client_max_body_size 4m;` (the API guards bodies
  at 1–2 MiB; leave the proxy headroom, not unlimited).
- Pass `X-Forwarded-Proto: https` so OAuth redirects keep the right scheme
  (`OGHI_PUBLIC_URL` must match the externally visible URL exactly).
- The live URLs are CDN-shaped on purpose: `Cache-Control: public,
  max-age=300, stale-while-revalidate=86400` + strong ETags. Point any
  HTTP cache at the image routes and 304s keep your quota untouched.

## Building the container

`docker/Dockerfile` is a two-stage build: node compiles `web/dist`, cargo
compiles the server, and the runtime image carries only the binary + the
static SPA. The compose file wires `.env` straight through.
