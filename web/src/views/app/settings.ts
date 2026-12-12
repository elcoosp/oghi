/** Settings — profile, tier feature matrix, session and deployment info. */

import { icon } from "../../ui/icons";
import { pageHead, panel, chips } from "../../ui/kit";
import { session, TIER_LABEL } from "../../lib/session";
import { ANIMATIONS } from "../../data/catalog";
import type { View } from "../../lib/router";

export const settings: View = {
  render: () => {
    const me = session.get().me!;
    const f = me.features;
    const unlocked = ANIMATIONS.filter((a) => f.animation_presets.includes(a.id));
    return `
      ${pageHead("Settings", "Profile, feature matrix and session — everything the API knows about you.")}
      <div class="grid lg:grid-cols-2 gap-6 items-start">
        ${panel(`
          <header class="px-5 py-4 border-b hairline"><h2 class="font-medium text-[14.5px] text-ink">Profile</h2></header>
          <div class="p-5">
            <div class="flex items-center gap-4 mb-5">
              ${me.avatar_url ? `<img src="${me.avatar_url}" alt="" class="w-14 h-14 rounded-xl border hairline object-cover" referrerpolicy="no-referrer"/>` : `<span class="w-14 h-14 rounded-xl bg-raised border hairline grid place-items-center text-faint">${icon("user", 22)}</span>`}
              <div>
                <p class="font-semibold text-ink">${me.login}</p>
                <p class="text-muted text-[13px]">${me.email ?? "email private on GitHub"}</p>
                <a href="https://github.com/${me.login}" target="_blank" rel="noopener" class="text-accent text-[12.5px] hover:underline mt-0.5 inline-flex items-center gap-1">${icon("external", 11)} github.com/${me.login}</a>
              </div>
            </div>
            <dl class="grid grid-cols-2 gap-3 text-[13px]">
              <div class="rounded-lg border hairline p-3"><dt class="text-faint text-[11.5px] uppercase tracking-[0.06em]">User id</dt><dd class="font-mono text-[12.5px] text-ink mt-1 truncate">${me.id}</dd></div>
              <div class="rounded-lg border hairline p-3"><dt class="text-faint text-[11.5px] uppercase tracking-[0.06em]">Tier</dt><dd class="text-ink mt-1 font-medium">${TIER_LABEL[me.tier]}</dd></div>
              ${me.lemon_customer_id ? `<div class="rounded-lg border hairline p-3 col-span-2"><dt class="text-faint text-[11.5px] uppercase tracking-[0.06em]">Lemon Squeezy customer</dt><dd class="font-mono text-[12.5px] text-ink mt-1">#${me.lemon_customer_id}</dd></div>` : ""}
            </dl>
          </div>`)}
        ${panel(`
          <header class="px-5 py-4 border-b hairline"><h2 class="font-medium text-[14.5px] text-ink">Feature matrix</h2></header>
          <div class="p-5 space-y-3.5">
            ${[
              ["Watermark", f.watermark ? "Applied (free tier)" : "None — clean renders"],
              ["Dynamic renders / mo", f.dynamic_renders_per_month === null ? "Unlimited" : f.dynamic_renders_per_month.toLocaleString("en-US")],
              ["Audit scans / mo", f.audit_scans_per_month === null ? "Unlimited" : String(f.audit_scans_per_month)],
              ["API keys", String(f.max_api_keys)],
              ["CLI + GitHub Action", f.cli_and_action ? "Included" : "Maker tier and up"],
            ]
              .map(
                ([k, v]) => `
                <div class="flex items-center justify-between text-[13.5px]">
                  <span class="text-muted">${k}</span>
                  <span class="text-ink font-medium">${v}</span>
                </div>`,
              )
              .join("")}
            <div>
              <p class="text-muted text-[13px] mb-2">Animation presets</p>
              ${chips(unlocked.map((a) => a.id))}
            </div>
          </div>`)}
        ${panel(`
          <header class="px-5 py-4 border-b hairline"><h2 class="font-medium text-[14.5px] text-ink">Session</h2></header>
          <div class="p-5">
            <p class="text-muted text-[13.5px] leading-relaxed">Sessions are HMAC-signed, HttpOnly cookies valid for 7 days — no server-side table, revocation by secret rotation (deployment concern, ADR-accepted). The CLI uses API keys instead of device flow (ADR-30).</p>
            <a href="/logout" class="btn btn-danger btn-sm mt-4">${icon("logout", 13)} Sign out</a>
          </div>`)}
        ${panel(`
          <header class="px-5 py-4 border-b hairline"><h2 class="font-medium text-[14.5px] text-ink">Deployment</h2></header>
          <div class="p-5 space-y-3 text-[13px] text-muted leading-relaxed">
            <p>API base: <span class="mono-chip">${window.location.origin}</span></p>
            <p>Every surface of this app rides the same origin — images, JSON API, OAuth, webhooks. Self-hosting swaps the domain and nothing else.</p>
            <p>Full contract: <span class="mono-chip">docs/openapi.yaml</span> · launch runbook: <span class="mono-chip">docs/LAUNCH.md</span></p>
          </div>`)}
      </div>`;
  },
};
