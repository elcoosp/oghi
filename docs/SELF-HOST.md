# Self-hosting oghi (v0.12, parking-lot item)

oghi is a **single stateless binary**. Renders happen in-process through
the bundled template gallery, registry data is fetched through the cached
ETag stack, and the only disk footprint is that cache. There is no
database requirement: the in-memory stores mirror the SPEC §7 schema 1:1
(`crates/oghi-server/migrations/` documents the SQL shape for operators
who want to project it into Postgres themselves).

Two deployment kits ship in the repo:

- **Compose** — `deploy/docker-compose.yml` (+ `deploy/Dockerfile`):
  one `docker compose up -d` for a VM or a homelab.
- **Helm** — `deploy/helm/oghi/`: the same binary as a chart with a
  PVC-backed cache, probes on `/health`, and an optional Ingress.

## Quickstart (Compose)

```bash
cd deploy
OGHI_SESSION_SECRET="$(openssl rand -hex 32)" docker compose up -d
curl -s localhost:8080/health
```

The API and SSR surfaces answer on `:8080`. Serve the platform SPA by
building `web/` and mounting it:

```bash
cd web && npm ci && npm run build && cd ..
OGHI_WEB_DIST=/app-web docker compose up -d   # with ./web/dist mounted at /app-web
```

## Configuration surface (all optional)

| Env | Effect when unset |
| --- | --- |
| `OGHI_SESSION_SECRET` | Ephemeral HMAC key — sessions reset on restart |
| `OGHI_GITHUB_TOKEN` | Anonymous 60 req/h registry ceiling |
| `OGHI_CACHE_DIR` | In-memory ETag cache |
| `OGHI_GITHUB_CLIENT_ID`/`_SECRET` | Sign-in disabled |
| `OGHI_GITHUB_WEBHOOK_SECRET` | GitHub webhook signatures rejected |
| `OGHI_LS_SIGNING_SECRET`, `OGHI_LS_STORE_HOST`, `OGHI_LS_*_VARIANT` | Billing webhooks disabled, `/v1/me.checkout` absent |
| `OGHI_PUBLIC_URL` | OAuth redirects to `http://127.0.0.1:8080` |
| `OGHI_FONTS_DIR` | Bundled faces only |
| `OGHI_WEB_DIST` | SPA not served (`/app` 404s, SSR pages remain) |
| `HOST`/`PORT` | `0.0.0.0:8080` |

## Storage model (why there is no S3)

Object storage is **deliberately absent** from the topology. Live URLs
render on demand and are CDN-friendly (`Cache-Control: public,
max-age=300, stale-while-revalidate=86400` + strong `ETag` + the
`x-oghi-render` content-hash header), so a standard HTTP cache or CDN in
front of the server IS the object store. Pre-rendered asset packs are
produced by `oghi pack` into your repository (or CI artifacts), not into
the server. If you operate at a scale where you want durable artifacts,
mount any block store at `OGHI_CACHE_DIR`-adjacent paths or put
Cloudflare/Fastly in front — no code changes needed.

## Scaling the quota layer (Redis)

The default quota counters are in-process memory — correct for one
replica. Multi-replica builds compile the Redis counter:

```bash
cargo build -p oghi-server --features redis
```

and override the counter in the boot path with
`RedisQuotaCounter::connect("redis://…")` through
`AppState::with_quota` (see `crates/oghi-server/src/quota_redis.rs`).
The compose file ships a `redis` service for exactly this build; the
default binary ignores it.

## Helm

```bash
helm upgrade --install oghi deploy/helm/oghi \
  --set image.tag=latest \
  --set config.publicUrl=https://oghi.example.com \
  --set ingress.enabled=true --set ingress.host=oghi.example.com
```

Values of interest: `persistence` (ETag cache PVC), `resources` (renders
are CPU-bound; 2 vCPU is the tested floor), `existingSecret` (bring your
own Secret with a `session-secret` key).

## Operations checklist

- **Probes**: `/health` returns the service contract — used by both kits.
- **Sessions**: set `OGHI_SESSION_SECRET` or every restart logs everyone out.
- **Backups**: nothing to back up except the ETag cache (safe to delete).
- **Upgrades**: the binary is stateless; rolling restarts are safe. The
  golden-render suite guarantees template output is deterministic per
  release, so images change only when data does.
