/** Static gallery stand-in for dev/preview (no-backend browsing).
 *
 * The complaint this kills: "right now in index images do not show up".
 * A fresh clone that runs `pnpm dev` without `cargo run -p oghi-server`
 * used to answer every `/gh/*.png` style URL with a proxy ECONNREFUSED —
 * the landing page, the gallery and template detail pages all showed
 * broken images, and the product looked dead before it even started.
 *
 * What this middleware does:
 * - Intercepts image-shaped URLs (`/{registry}/{id}.png|webp|jpg`) BEFORE
 *   the dev proxy. A cached `/health` probe decides who serves:
 *   - backend reachable  → `next()` — the proxy answers with a real,
 *     live render (the honest "Rendered live" path is untouched);
 *   - backend unreachable → the middleware answers from the committed
 *     `gallery/` renders (`{template}-{theme}.png`), or with an honest
 *     SVG placeholder when no gallery shot exists for that template.
 * - Dev/preview only (`apply: "serve"`); the production single binary
 *   serves images itself, so this code never ships.
 * - The probe result is cached for 30 s, so a mid-session backend start
 *   is picked up quickly and healthy sessions pay one cheap local probe
 *   per half minute, not per image.
 */

import { existsSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import type { Connect, Plugin } from "vite";

/** Registries whose image URLs ride the dev proxy (mirror of the proxy
 * table in `vite.config.ts` — plus the registries added later). */
const REGISTRY_PREFIXES = [
  "gh", "npm", "crates", "pypi", "docker", "brew", "vscode", "go", "gems",
  "nuget", "hex", "packagist", "maven", "deno", "cran", "cocoapods",
  "wordpress", "huggingface",
];

/** `/gh/vercel/next.js.png` → registry `gh`, slug `vercel/next.js`. */
const IMAGE_URL = new RegExp(
  `^/(${REGISTRY_PREFIXES.join("|")})/(.+)\\.(png|jpe?g|webp|avif)$`,
);

/** How long a health-probe verdict is trusted (ms). */
const PROBE_TTL_MS = 30_000;

/** The committed gallery renders, one directory up from `web/`. */
const GALLERY_DIR = resolve(import.meta.dirname ?? ".", "../gallery");

interface ProbeState {
  up: boolean | null;
  checkedAt: number;
}

/** True when `oghi-server` answers `/health` (cached for PROBE_TTL_MS). */
async function backendReachable(backendOrigin: string, state: ProbeState): Promise<boolean> {
  if (state.up !== null && Date.now() - state.checkedAt < PROBE_TTL_MS) {
    return state.up;
  }
  try {
    const response = await fetch(`${backendOrigin}/health`, {
      signal: AbortSignal.timeout(400),
    });
    state.up = response.ok;
  } catch {
    state.up = false;
  }
  state.checkedAt = Date.now();
  return state.up;
}

/** Finds a committed gallery render for the template + theme. */
function galleryShot(template: string, theme: string): { bytes: Buffer; type: string } | null {
  const candidates = [
    `${template}-${theme}.png`,
    `${template}-${theme}.jpg`,
    `${template}-light.png`,
    `${template}-dark.png`,
  ];
  for (const name of candidates) {
    const file = join(GALLERY_DIR, name);
    if (existsSync(file)) {
      return { bytes: readFileSync(file), type: name.endsWith(".png") ? "image/png" : "image/jpeg" };
    }
  }
  return null;
}

/** Escapes text for safe SVG embedding. */
function svgEscape(text: string): string {
  return text
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;");
}

/** Honest placeholder: names the project, states what is missing. */
function placeholderSvg(registry: string, slug: string): Buffer {
  const label = svgEscape(`${registry}/${slug}`);
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="630" viewBox="0 0 1200 630">
  <rect width="1200" height="630" fill="#0b1220"/>
  <rect x="1" y="1" width="1198" height="628" rx="18" fill="none" stroke="#1e293b" stroke-width="2"/>
  <text x="60" y="300" font-family="ui-monospace, monospace" font-size="34" fill="#e2e8f0">${label}</text>
  <text x="60" y="352" font-family="ui-monospace, monospace" font-size="19" fill="#64748b">static dev preview — start oghi-server for the live render</text>
</svg>`;
  return Buffer.from(svg, "utf8");
}

/** The Vite plugin: dev + preview middleware, installed ahead of the
 * internal middlewares (and therefore ahead of the proxy). */
export function staticGallery(backendOrigin: string): Plugin {
  const probe: ProbeState = { up: null, checkedAt: 0 };

  const handler: Connect.NextHandleFunction = async (req, res, next) => {
    const url = new URL(req.url ?? "/", "http://localhost");
    const match = IMAGE_URL.exec(url.pathname);
    if (!match) {
      next();
      return;
    }
    if (await backendReachable(backendOrigin, probe)) {
      // Backend is up — let the proxy deliver the real, live render.
      next();
      return;
    }
    const [, registry, slug] = match;
    const template = url.searchParams.get("template") ?? "repo-classic";
    const theme = url.searchParams.get("theme") === "light" ? "light" : "dark";
    const shot = galleryShot(template, theme);
    const bytes = shot?.bytes ?? placeholderSvg(registry ?? "gh", slug ?? "");
    res.statusCode = 200;
    res.setHeader("Content-Type", shot?.type ?? "image/svg+xml");
    res.setHeader("Cache-Control", "no-store");
    res.setHeader("x-oghi-static-gallery", shot ? "gallery" : "placeholder");
    res.end(bytes);
  };

  return {
    name: "oghi-static-gallery",
    apply: "serve",
    configureServer(server) {
      server.middlewares.use(handler);
    },
    configurePreviewServer(server) {
      server.middlewares.use(handler);
    },
  };
}
