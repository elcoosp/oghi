/** Privacy-friendly product analytics — self-hosted Umami, first-party.
 *
 * The server owns the configuration: `GET /v1/bootstrap` reports whether
 * analytics is enabled for this deployment and where the tracker lives
 * (`/analytics/script.js`, proxied to the self-hosted instance). The SPA
 * injects that tracker once, mirrors hash-navigation as pageviews and
 * exposes {@link track} for product events (checkout clicks, studio
 * renders, …). No cookies, no third-party endpoints, no personal data in
 * event payloads — and when analytics is off every call is a silent
 * no-op, so views never depend on it. */

import { location } from "./router";

interface UmamiApi {
  track(callback?: (props: Record<string, unknown>) => Record<string, unknown>): void;
  track(eventName: string, eventData?: Record<string, unknown>): void;
}

declare global {
  interface Window {
    umami?: UmamiApi;
  }
}

interface Bootstrap {
  analytics?: { script: string; websiteId: string } | null;
}

/** Collect endpoint derived from the tracker script's own path. */
let collectPath: string | null = null;
/** Umami website id (public by design — identifies the site, not a user). */
let websiteId: string | null = null;
/** Dedupes SPA pageviews across re-renders of the same route. */
let lastPageview: string | null = null;
/** The injected tracker fires the initial pageview itself — the first
 * store tick is the boot render, so it must not double-count. */
let bootViewSeen = false;

/** Loads the runtime config, injects the tracker when enabled and wires
 * SPA navigation tracking. Fire-and-forget — call it once at boot. */
export function initAnalytics(): void {
  location.sub(() => pageview());
  void load();
}

async function load(): Promise<void> {
  try {
    const response = await fetch("/v1/bootstrap", {
      headers: { accept: "application/json" },
    });
    if (!response.ok) return;
    const body = (await response.json()) as Bootstrap;
    const config = body.analytics;
    if (!config?.script || !config.websiteId) return;
    websiteId = config.websiteId;
    // Tracker lives at `/analytics/script.js`; Umami's script derives its
    // collect endpoint from its own src, so the proxy covers both. The
    // fallback POST mirrors that: same directory, `/api/send`.
    collectPath =
      new URL(config.script, window.location.origin).pathname.replace(
        /[^/]+$/,
        "",
      ) + "api/send";
    const script = document.createElement("script");
    script.defer = true;
    script.src = config.script;
    script.setAttribute("data-website-id", config.websiteId);
    document.head.appendChild(script);
  } catch {
    /* analytics is best-effort by contract */
  }
}

/** Current SPA location as Umami sees it (hash URLs are opaque to the
 * server, so the hash rides inside the `url` prop). */
function currentUrl(): string {
  return `#${location.get().path}`;
}

/** Mirrors SPA hash-navigation as pageviews. */
function pageview(): void {
  const url = currentUrl();
  if (url === lastPageview) return;
  lastPageview = url;
  if (!bootViewSeen) {
    bootViewSeen = true;
    return;
  }
  if (window.umami) {
    window.umami.track((props) => ({ ...props, url }));
  } else {
    void send({ url });
  }
}

/** Tracks a named product event with (small, non-identifying) data. */
export function track(name: string, data?: Record<string, unknown>): void {
  if (window.umami) {
    window.umami.track(name, data ?? {});
  } else {
    void send({ name, data: data ?? {}, type: "event" });
  }
}

/** Direct collect-API fallback for when the tracker script is blocked. */
async function send(payload: Record<string, unknown>): Promise<void> {
  if (!collectPath || !websiteId) return;
  try {
    await fetch(collectPath, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        payload: {
          website: websiteId,
          hostname: window.location.hostname,
          language: navigator.language,
          screen: `${window.screen.width}x${window.screen.height}`,
          ...payload,
        },
      }),
    });
  } catch {
    /* best-effort */
  }
}
