/** Sign-in view — GitHub OAuth kick-off (the server owns the flow).
 * Focused and honest: one card, one button, what a session unlocks —
 * no pricing upsell under the form. */

import { icon, githubMark } from "../ui/icons";
import { siteHead, siteFoot } from "./site";
import { track } from "../lib/analytics";
import type { View } from "../lib/router";

/** Quiet value props — what signing in actually unlocks. */
const UNLOCKS: { icon: string; title: string; sub: string }[] = [
  {
    icon: "gauge",
    title: "Usage that adds up",
    sub: "Live image URLs stay free and unlimited; the meter only watches dynamic renders.",
  },
  {
    icon: "palette",
    title: "Studio + Brand Kit",
    sub: "Palettes, styles, fonts and your logo follow the session onto every render.",
  },
  {
    icon: "key",
    title: "API keys for CI",
    sub: "Render from any pipeline with one env var — idempotent by design.",
  },
];

export const login: View = {
  render: (ctx) => {
    // Preserve the deep-link target across the OAuth round-trip. The
    // callback redirects through the server, so the target rides the URL
    // as `/#path` (hash space) — see auth::spa_redirect_target.
    const next = ctx.query.get("next") ?? "/app";
    const target = next.startsWith("/#") ? next : `/#${next}`;
    return `
      ${siteHead("#/login")}
      <main class="relative overflow-hidden">
        <div class="absolute inset-0 glow-cobalt pointer-events-none"></div>
        <div class="relative max-w-md mx-auto px-5 pt-20 pb-20">
          <div class="card p-8 shadow-pop">
            <div class="text-center mb-7">
              <div class="w-11 h-11 mx-auto rounded-xl bg-raised border hairline grid place-items-center text-accent mb-4">${icon("logo", 22)}</div>
              <h1 class="text-[20px] font-semibold tracking-[-0.01em]">Sign in to oghi</h1>
              <p class="text-muted text-[13.5px] mt-1.5">One click with GitHub — no passwords, ever.</p>
            </div>
            <a href="/auth/github?next=${encodeURIComponent(target)}" class="btn btn-primary w-full !h-11" data-oauth>
              ${githubMark(17)} Continue with GitHub
            </a>
            <p class="hidden text-amber text-[12.5px] mt-3 text-center" data-oauth-note>
              OAuth is not configured on this deployment — set
              <span class="mono-chip">OGHI_GITHUB_CLIENT_ID</span> /
              <span class="mono-chip">OGHI_GITHUB_CLIENT_SECRET</span>.
            </p>
            <p class="text-faint text-[12px] text-center mt-4">Session lasts 7 days · anonymous visitors can still use every live URL and the <a class="text-accent hover:underline" href="#/templates">template playground</a>.</p>
          </div>

          <div class="mt-6 space-y-2.5">
            ${UNLOCKS.map(
              (u) => `
              <div class="card px-4 py-3.5 flex items-start gap-3">
                <span class="w-8 h-8 shrink-0 rounded-lg bg-raised border hairline grid place-items-center text-accent mt-0.5">${icon(u.icon, 15)}</span>
                <div class="min-w-0">
                  <p class="text-[13.5px] font-medium text-ink">${u.title}</p>
                  <p class="text-muted text-[12.5px] leading-relaxed mt-0.5">${u.sub}</p>
                </div>
              </div>`,
            ).join("")}
          </div>
        </div>
      </main>
      ${siteFoot()}`;
  },

  mount: (_ctx, root) => {
    // If the deployment lacks OAuth config the server answers 404
    // not_configured — surface it instead of a dead link.
    root.querySelector<HTMLAnchorElement>("a[data-oauth]")?.addEventListener("click", async (e) => {
      e.preventDefault();
      track("login_click");
      const href = (e.currentTarget as HTMLAnchorElement).href;
      try {
        const res = await fetch(href, { method: "HEAD" });
        if (res.ok || res.status === 302) window.location.href = href;
        else root.querySelector("[data-oauth-note]")?.classList.remove("hidden");
      } catch {
        window.location.href = href;
      }
    });
  },
};
