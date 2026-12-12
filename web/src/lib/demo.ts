/** Demo mode — the logged-in interface with seeded demo data, no account.
 *
 * `#/demo` flips the SPA into a realistic signed-in experience: the
 * sidebar shell, dashboard gauges, render history, API keys, Brand Kit
 * and billing view all render from **fixtures shaped exactly like the
 * real API payloads** (`/v1/me`, `/v1/usage`, …), while anything the real
 * backend serves anonymously (live image URLs, `POST /v1/render/preview`,
 * the template catalogue, pack manifests) keeps hitting the real endpoint.
 *
 * Contract:
 * - `sessionStorage`-scoped: the demo survives reloads in the tab and
 *   never leaks into other tabs or a real session.
 * - Reads answer fixtures; mutations simulate success in-memory; the
 *   banner in the app shell always offers the exit back to reality.
 */

import type { BrandKit, KeyRecord, Me, RenderRow, Usage } from "./api";

const FLAG = "oghi-demo";

export function isDemo(): boolean {
  try {
    return sessionStorage.getItem(FLAG) === "1";
  } catch {
    return false;
  }
}

export function enableDemo(): void {
  try {
    sessionStorage.setItem(FLAG, "1");
  } catch {
    /* private-mode tabs: demo lives in-memory only */
  }
}

export function exitDemo(): void {
  try {
    sessionStorage.removeItem(FLAG);
  } catch {
    /* nothing to clear */
  }
  demoKeys.length = 0;
  for (const key of SEED_KEYS) demoKeys.push({ ...key });
  demoBrand = { ...SEED_BRAND };
}

/* ------------------------------------------------------------------ me */

/** The demo persona: a Pro-tier maintainer of the dogfood project. */
export const demoMe: Me = {
  id: "demo-user",
  login: "demo-maintainer",
  email: "demo@oghi.dev",
  avatar_url: null,
  tier: "pro",
  features: {
    watermark: false,
    dynamic_renders_per_month: 10_000,
    audit_scans_per_month: null,
    max_api_keys: 3,
    animation_presets: [
      "entrance-rise", "count-up", "gradient-spin", "carousel", "terminal-type",
      "versus-slam", "chart-grow", "progress-fill", "ticket-stamp", "release-pop",
      "line-draw", "digit-flip", "neon-flicker", "aurora-drift", "wave-stagger",
      "equalizer", "ping-ring", "ticker", "ken-burns", "dot-sequence",
    ],
    cli_and_action: true,
  },
  subscription: {
    tier: "pro",
    status: "active",
    store: "demo",
    renews_at: "2026-11-28",
  },
  lemon_customer_id: null,
  checkout: null,
};

/* --------------------------------------------------------------- usage */

export const demoUsage: Usage = {
  window: "202610",
  resets_in_secs: 259_200,
  dynamic_renders: { used: 1_284, limit: 10_000, remaining: 8_716 },
  audit_scans: { used: 7, limit: null, remaining: null },
  note: "Demo numbers — a real account reports its own window.",
};

/* ------------------------------------------------------------- renders */

const SEED_RENDERS: RenderRow[] = [
  { id: "r_1001", source: "gh/vercel/next.js", template_id: "repo-gradient", theme: "dark", format: "png", animated: false, width: 1200, height: 630, duration_ms: 84, created_at: "2026-10-27T18:12:00Z" },
  { id: "r_1002", source: "npm/typescript", template_id: "package-card", theme: "dark", format: "webp", animated: true, width: 1200, height: 630, duration_ms: 412, created_at: "2026-10-27T16:40:00Z" },
  { id: "r_1003", source: "crates/tokio", template_id: "repo-census", theme: "light", format: "png", animated: false, width: 1200, height: 630, duration_ms: 79, created_at: "2026-10-27T14:02:00Z" },
  { id: "r_1004", source: "gh/rust-lang/rust", template_id: "repo-terminal", theme: "dark", format: "webp", animated: true, width: 1600, height: 900, duration_ms: 388, created_at: "2026-10-26T21:55:00Z" },
  { id: "r_1005", source: "pypi/requests", template_id: "package-metrics", theme: "dark", format: "png", animated: false, width: 1200, height: 630, duration_ms: 81, created_at: "2026-10-26T19:30:00Z" },
  { id: "r_1006", source: "gh/oghi", template_id: "repo-classic", theme: "dark", format: "png", animated: false, width: 1200, height: 630, duration_ms: 76, created_at: "2026-10-26T09:05:00Z" },
  { id: "r_1007", source: "docker/library/alpine", template_id: "package-tag", theme: "dark", format: "png", animated: false, width: 1080, height: 1080, duration_ms: 88, created_at: "2026-10-25T22:18:00Z" },
  { id: "r_1008", source: "gems/rails", template_id: "package-gradient", theme: "light", format: "png", animated: false, width: 1200, height: 630, duration_ms: 83, created_at: "2026-10-25T17:47:00Z" },
];

/** In-memory demo history (mutations extend it; reload reseeds). */
export const demoRenders: RenderRow[] = [...SEED_RENDERS];

/* ---------------------------------------------------------------- keys */

const SEED_KEYS: KeyRecord[] = [
  { id: "key_demo_1", name: "CI — github actions", prefix: "oghi_9f3a1", last_used_at: "2026-10-27T16:41:00Z", revoked: false },
  { id: "key_demo_2", name: "local dev", prefix: "oghi_2c7db", last_used_at: "2026-10-26T20:03:00Z", revoked: false },
  { id: "key_demo_3", name: "old laptop", prefix: "oghi_71be4", last_used_at: "2026-09-14T11:22:00Z", revoked: true },
];

/** In-memory demo key list (create/revoke mutate it; reload reseeds). */
export const demoKeys: KeyRecord[] = SEED_KEYS.map((key) => ({ ...key }));

/* ---------------------------------------------------------- brand kit */

const SEED_BRAND: BrandKit = {
  palette: "cobalt",
  primary: null,
  accent: null,
  background: null,
  text: null,
  style: null,
  font: "inter",
  logo_url: null,
  footer_text: null,
  corner_style: null,
};

/** In-memory demo brand kit (`PUT` overwrites; reload reseeds). */
export let demoBrand: BrandKit = { ...SEED_BRAND };

export function putDemoBrand(kit: BrandKit): BrandKit {
  demoBrand = { ...demoBrand, ...kit };
  return { ...demoBrand };
}

/* -------------------------------------------------------------- renders */

const RENDER_COUNTER = { n: 1_100 };

/** Appends a demo history row (called by simulated dynamic renders). */
export function pushDemoRender(row: RenderRow): RenderRow {
  const record: RenderRow = { ...row, id: `r_${RENDER_COUNTER.n++}` };
  demoRenders.unshift(record);
  if (demoRenders.length > 50) demoRenders.pop();
  return record;
}
