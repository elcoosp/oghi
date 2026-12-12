# Analytics (self-hosted, OSS)

oghi ships with a privacy-friendly product analytics stack built on
[Umami](https://umami.is) (MIT-licensed, self-hosted). It answers the two
questions every paid product lives on — *what do people do here?* and
*which moments precede a purchase?* — without cookies, consent banners or
third-party endpoints.

## Design

```
┌────────────────────────── one origin (oghi.dev) ──────────────────────────┐
│                                                                           │
│  SPA (/)                            oghi-server                           │
│  ├─ fetch /v1/bootstrap             ├─ GET /v1/bootstrap                  │
│  ├─ <script src=/analytics/script.js│ │   { analytics: {script, id} }    │
│  │        data-website-id=…>        ├─ /analytics/{script.js,api/send,    │
│  └─ track("checkout_click") ──┐     │ │   api/collect}  ← whitelist proxy│
│                               │     └─ server-side events:             │
│                               └──────→  live_image / api_render /      │
│                                         pack_fetch  (fire-and-forget)    │
└───────────────────────────────│───────────────────────────────────────────┘
                                ▼
                    Umami (compose network, http://umami:3000)
                    + PostgreSQL 16 (volume: umami-db)
```

- **First-party by construction.** The tracker is served from the same
  origin through a whitelisted proxy (`script.js`, `api/send`,
  `api/collect` — nothing else forwards). The browser never opens a
  connection to a third-party host.
- **Server-side funnel events.** The moments the browser cannot see are
  sent from the server to Umami's `/api/send`, replaying the visitor's
  `User-Agent` / `X-Forwarded-For` so attribution lands on the right
  session. Sends are fire-and-forget (`tokio::spawn`) — a slow or dead
  analytics backend can never add latency or failures to a render.
- **Cookieless.** Umami builds sessions from UA + IP + hostname with no
  cookies or local storage, so no consent banner is needed under GDPR.
- **Bot-honest.** Umami filters crawler user-agents, so social-platform
  image fetches are not counted as events; the funnel counts what humans
  and CI actually do.

## Event taxonomy

| Event | Source | Data | Why it matters |
|---|---|---|---|
| `pageview` | SPA (auto + hash-router) | url | Traffic + navigation depth |
| `login_click` | SPA | — | Activation intent |
| `checkout_click` | SPA | `plan`, `from` (`pricing`/`billing`) | Purchase intent by plan |
| `studio_render` | SPA | `template`, `format`, `via` | Creator engagement |
| `live_image` | Server | `source`, `template`, `theme`, `format` | Embed adoption (fresh serves) |
| `api_render` | Server | `template`, `format`, `animated`, `tier` | Paid usage by tier |
| `pack_fetch` | Server | `source`, `kind` | Automation/CI adoption |

Payloads carry product metadata only — never user ids, emails or repo
secrets.

## Setup (docker compose)

```bash
cd deploy
cp .env.example .env        # fill OGHI_SESSION_SECRET, UMAMI_APP_SECRET, POSTGRES_PASSWORD
docker compose up -d --build
# 1. open the Umami UI   → http://127.0.0.1:3210  (default admin/umami — change it)
# 2. add a website       → e.g. "oghi.dev", copy its website id
# 3. put the id in .env  → OGHI_ANALYTICS_WEBSITE_ID=<id>
# 4. docker compose up -d
```

The oghi server picks the website id up from `OGHI_ANALYTICS_WEBSITE_ID`
and starts serving `/v1/bootstrap` + the proxy; the SPA activates on the
next load. Verify with:

```bash
curl -s http://127.0.0.1:8080/v1/bootstrap
# {"analytics":{"script":"/analytics/script.js","website_id":"…"},"version":"…"}
curl -sI http://127.0.0.1:8080/analytics/script.js | head -1
# HTTP/1.1 200 OK
```

## Setup (any other host)

Two environment variables on `oghi-server` are the whole contract:

| Variable | Meaning |
|---|---|
| `OGHI_ANALYTICS_BASE_URL` | Umami origin reachable from the server (e.g. `http://umami:3000`) |
| `OGHI_ANALYTICS_WEBSITE_ID` | Umami website id (from the Umami dashboard) |

Both unset (default) = analytics fully off: no `/v1/bootstrap` config, no
proxy route forwarding, no events, and the SPA stays silent.

Umami itself can be hosted anywhere reachable (compose file above, a
second VPS, Fly.io, Railway); point `OGHI_ANALYTICS_BASE_URL` at it.

## Alternatives considered

- **Plausible CE** — great product, but self-hosting means Elixir +
  ClickHouse + Postgres; heavy for the one-box story.
- **PostHog** — powerful product analytics, but the self-host footprint
  (ClickHouse, Kafka, object storage) dwarfs the app itself.
- **Matomo / Fathom Lite** — viable, but Umami's `/api/send` contract and
  single-container footprint fit the server-side event model best.

The integration only speaks Umami's collect API (`/api/send`); swapping
the backend later means reimplementing one small client
(`crates/oghi-server/src/analytics.rs`) and the SPA fallback.

## Roadmap hooks

- **Most-viewed renders** — a purpose-built per-URL serve counter (Redis)
  feeding a dashboard panel; Umami covers the funnel, this covers
  per-image impressions.
- **Experiment readout** — with `?ref=`/UTM support already passing
  through Umami, headline split-tests get CTR readout for free once URL
  text-slot overrides ship.
