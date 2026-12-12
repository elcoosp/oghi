# Web surfaces — server-rendered pages (M5, SPEC §6.7)

The v1 public web ships **inside `oghi-server`** as server-rendered
HTML (ADR 23): one binary, zero build step, CSP-friendly inline styles.
The Vite SPA in `web/` (ADR 40) is the dashboard-heavy phase on the same JSON seam.
The public web product ships **inside `oghi-server`** as server-rendered
HTML (ADR 23): one binary, zero build step, CSP-friendly inline styles.

| Surface | Route | Notes |
|---|---|---|
| Landing | `GET /` | positioning, template gallery, pricing ladder |
| Playground | `GET /playground` | live form → `POST /v1/render/preview`; the query string **is** the shareable config |
| Permalink | `GET /{owner}/{repo}` | SEO page: absolute `og:image`, canonical, every format URL, README snippet, audit badge |
| Dashboard | `GET /dashboard` | M7: history, usage, API keys, Brand Kit, checkout |

Permalink page construction is **pure** (`web::permalink_body` /
`web::permalink_head`) and unit-tested offline — the handler only fetches
registry data and calls them.

A Next.js + Tailwind + shadcn/ui split (dashboard-heavy phase) remains a
documented migration path; the JSON API (`/v1/…`) is the stable seam.
