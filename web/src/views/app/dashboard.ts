/** Dashboard — usage gauges, tier card, quick actions, recent renders. */

import { icon } from "../../ui/icons";
import { pageHead, panel, statCard, empty, skeleton, liveImage, liveImageOnerror } from "../../ui/kit";
import { getUsage, listRenders, type Usage, type RenderRow } from "../../lib/api";
import { session, TIER_LABEL } from "../../lib/session";
import { ago, num, resetsIn, compact } from "../../lib/format";
import type { View } from "../../lib/router";

export const dashboard: View = {
  render: () => `
    ${pageHead(
      "Dashboard",
      "Your render footprint this window — 304 revalidations and playground previews never count.",
      `<a href="#/app/studio" class="btn btn-primary btn-sm">${icon("spark", 14)} New render</a>`,
    )}
    <div id="dash-body">${skeleton(6)}</div>`,
  mount: (_ctx, root) => {
    const body = root.querySelector<HTMLElement>("#dash-body")!;
    void Promise.all([getUsage(), listRenders(6).catch(() => ({ renders: [] as RenderRow[] }))])
      .then(([usage, { renders }]) => {
        body.innerHTML = dashboardBody(usage, renders);
        liveImageOnerror(body);
      })
      .catch((err) => {
        body.innerHTML = panel(
          empty("alert", "Could not load usage", err instanceof Error ? err.message : "try again shortly"),
        );
      });
  },
};

function dashboardBody(usage: Usage, renders: RenderRow[]): string {
  const me = session.get().me!;
  const tier = TIER_LABEL[me.tier];
  const upgrade = me.tier === "free" || me.tier === "maker" || me.tier === "pro";
  return `
    <div class="grid sm:grid-cols-2 xl:grid-cols-4 gap-4 mb-6">
      ${statCard({ label: "Dynamic renders", value: num(usage.dynamic_renders.used), sub: usage.dynamic_renders.limit === null ? "of ∞" : `of ${compact(usage.dynamic_renders.limit)}`, meter: usage.dynamic_renders, icon: "image" })}
      ${statCard({ label: "Audit scans", value: num(usage.audit_scans.used), sub: usage.audit_scans.limit === null ? "of ∞" : `of ${compact(usage.audit_scans.limit)}`, meter: usage.audit_scans, icon: "shield" })}
      ${statCard({ label: "Window", value: usage.window.slice(4) + "/" + usage.window.slice(0, 4), sub: resetsIn(usage.resets_in_secs), icon: "clock" })}
      ${statCard({ label: "Tier", value: tier, sub: me.features.watermark ? "watermarked" : "clean renders", icon: "star" })}
    </div>

    ${
      upgrade
        ? `<div class="card p-5 mb-6 flex flex-wrap items-center justify-between gap-4 border-accent/30">
            <div class="flex items-start gap-3">
              <span class="text-accent mt-0.5">${icon("zap", 16)}</span>
              <div>
                <p class="font-medium text-ink text-[14px]">Remove the watermark, unlock the API</p>
                <p class="text-muted text-[13px] mt-0.5">Maker ($7/mo) — 1,000 renders, 3 API keys, CLI + GitHub Action, Brand Kit.</p>
              </div>
            </div>
            <a href="#/app/billing" class="btn btn-primary btn-sm">Upgrade ${icon("arrow", 13)}</a>
          </div>`
        : ""
    }

    <div class="grid lg:grid-cols-[1.5fr_1fr] gap-6 items-start">
      ${panel(
        `
        <header class="flex items-center justify-between px-5 py-4 border-b hairline">
          <h2 class="font-medium text-[14.5px] text-ink">Recent renders</h2>
          <a href="#/app/renders" class="text-accent text-[12.5px] hover:underline">View all</a>
        </header>
        ${
          renders.length === 0
            ? empty("clock", "No renders yet", "Your first render through the Studio or the API will appear here.", `<a href="#/app/studio" class="btn btn-primary btn-sm">Open Studio</a>`)
            : `<div class="overflow-x-auto"><table class="tbl">
                <thead><tr><th>Source</th><th>Template</th><th>Size</th><th>When</th></tr></thead>
                <tbody>
                  ${renders
                    .map(
                      (r) => `<tr>
                      <td class="!text-ink font-mono text-[12.5px]">${r.source || "—"}</td>
                      <td><span class="mono-chip">${r.template_id}</span></td>
                      <td>${r.width}×${r.height}${r.animated ? ' <span class="badge badge-accent !py-0 !text-[10px] ml-1">anim</span>' : ""}</td>
                      <td>${ago(r.created_at)}</td>
                    </tr>`,
                    )
                    .join("")}
                </tbody>
              </table></div>`
        }`,
      )}

      <div class="space-y-6">
        ${panel(
          `
          <div class="px-5 py-4 border-b hairline"><h2 class="font-medium text-[14.5px] text-ink">Quick start</h2></div>
          <div class="p-3">
            ${([
              ["spark", "Compose a card in the Studio", "#/app/studio", "22 templates, live preview, one URL out"],
              ["key", "Create an API key", "#/app/keys", "Render from CI with one env var"],
              ["palette", "Set your Brand Kit", "#/app/brand", "Identity applied to every render"],
              ["shield", "Audit a repository", "#/docs?tab=api", "Score /100 with actionable findings"],
            ] as const)
              .map(
                ([i, t, href, s]) => `
                <a href="${href}" class="flex items-center gap-3 px-2.5 py-2.5 rounded-xl hover:bg-white/4 transition-colors group">
                  <span class="w-8 h-8 rounded-lg bg-raised border hairline grid place-items-center text-accent">${icon(i, 14)}</span>
                  <span class="flex-1 min-w-0">
                    <span class="block text-[13.5px] font-medium text-ink">${t}</span>
                    <span class="block text-[12px] text-faint truncate">${s}</span>
                  </span>
                  <span class="text-faint group-hover:text-accent transition-colors">${icon("arrow", 14)}</span>
                </a>`,
              )
              .join("")}
          </div>`,
        )}
        ${panel(
          `
          <div class="px-5 py-4 border-b hairline flex items-center justify-between">
            <h2 class="font-medium text-[14.5px] text-ink">Live preview</h2>
            <span class="mono-chip">repo-classic</span>
          </div>
          <div class="p-3">
            ${liveImage(`/gh/${me.login}/oghi.png?template=repo-classic&theme=dark`, `Live card preview`, "w-full", "1200 / 630")}
            <p class="text-faint text-[12px] mt-3 px-1">Your GitHub handle, rendered by the same endpoint every consumer hits.</p>
          </div>`,
        )}
      </div>
    </div>`;
}
