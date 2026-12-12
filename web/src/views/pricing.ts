/** Pricing page — the five tiers, the feature matrix and the FAQ. */

import { icon, githubMark } from "../ui/icons";
import { siteHead, siteFoot } from "./site";
import { track } from "../lib/analytics";
import { FAQ, PLANS } from "../data/plans";
import { session, TIER_LABEL } from "../lib/session";
import type { View } from "../lib/router";

export const pricing: View = {
  render: () => {
    const me = session.get().me;
    const currentTier = me?.tier ?? null;
    return `
      ${siteHead("#/pricing")}
      <main class="max-w-6xl mx-auto px-5 pt-12">
        <div class="text-center max-w-2xl mx-auto">
          <p class="text-accent text-[12.5px] font-semibold uppercase tracking-[0.1em] mb-3">Pricing</p>
          <h1 class="text-[36px] font-semibold tracking-[-0.03em]">Free forever URLs.<br/>Premium when you need the API.</h1>
          <p class="text-muted mt-4 leading-relaxed">
            Live image URLs never cost a cent — metering applies to dynamic renders through the API,
            where determinism, idempotency keys and quota reporting come standard. Cancel anytime; tier
            flips are webhook-fast.
          </p>
          ${currentTier ? `<div class="mt-4 inline-flex items-center gap-2 badge badge-accent">${icon("user", 12)} your tier: ${TIER_LABEL[currentTier]}</div>` : ""}
        </div>

        <div class="grid md:grid-cols-2 lg:grid-cols-4 gap-4 mt-12 items-stretch">
          ${PLANS.map((p) => planCard(p, currentTier)).join("")}
        </div>

        ${matrix()}

        <section class="mt-20">
          <h2 class="text-[24px] font-semibold tracking-[-0.02em] text-center mb-8">Questions, answered</h2>
          <div class="max-w-3xl mx-auto space-y-3">
            ${FAQ.map(
              (f) => `
              <details class="card group px-5 py-4">
                <summary class="flex items-center justify-between cursor-pointer list-none font-medium text-[14.5px] text-ink">
                  ${f.q}
                  <span class="text-faint group-open:rotate-180 transition-transform">${icon("chevron", 15)}</span>
                </summary>
                <p class="text-muted text-[13.5px] leading-relaxed mt-3">${f.a}</p>
              </details>`,
            ).join("")}
          </div>
        </section>
      </main>
      ${siteFoot()}`;
  },

  mount: (_ctx, root) => {
    // Funnel: which plans pull clicks on the public pricing page.
    root.querySelectorAll<HTMLAnchorElement>("a[data-plan]").forEach((cta) => {
      cta.addEventListener("click", () => {
        track("checkout_click", { plan: cta.dataset.plan ?? "unknown", from: "pricing" });
      });
    });
  },
};

function planCard(p: (typeof PLANS)[number], currentTier: string | null): string {
  const isCurrent = currentTier === p.id;
  const isUpgradeTarget = currentTier && p.id !== "free" && p.id !== "enterprise" && p.id !== currentTier;
  const ctaHref = p.id === "free" ? "#/templates" : p.id === "enterprise" ? "#/docs?tab=self-host" : isUpgradeTarget ? "#/app/billing" : "#/login";
  return `
    <div class="card p-5 flex flex-col relative ${p.featured ? "border-accent/45 shadow-glow" : ""}">
      ${p.featured ? `<span class="absolute -top-2.5 left-1/2 -translate-x-1/2 badge badge-solid">most popular</span>` : ""}
      <p class="font-medium text-ink">${p.name}</p>
      <p class="text-faint text-[12.5px] mt-0.5">${p.blurb}</p>
      <div class="flex items-baseline gap-1.5 mt-4">
        <span class="text-[30px] font-semibold tracking-[-0.02em]">${p.price}</span>
        <span class="text-faint text-[12.5px]">${p.cadence}</span>
      </div>
      <div class="mt-4 space-y-2">
        ${p.highlights.map((h) => `<div class="flex items-center justify-between text-[12.5px]"><span class="text-faint">${h.label}</span><span class="text-ink font-medium">${h.value}</span></div>`).join("")}
      </div>
      <ul class="mt-5 space-y-2 text-[13px] text-muted flex-1">
        ${p.features.map((f) => `<li class="flex items-start gap-2"><span class="text-mint mt-0.5">${icon("check", 13)}</span>${f}</li>`).join("")}
      </ul>
      <a href="${ctaHref}" data-plan="${p.id}" class="btn ${p.featured ? "btn-primary" : "btn-ghost"} mt-6 w-full">${isCurrent ? "Current plan" : p.cta}</a>
    </div>`;
}

function matrix(): string {
  const rows: [string, string, string, string, string][] = [
    ["Price", "$0", "$3/mo", "$7/mo", "quoted"],
    ["Live image URLs", "Unlimited", "Unlimited", "Unlimited", "Unlimited"],
    ["Dynamic renders / mo", "30", "1,000", "25,000", "Unlimited"],
    ["Audit scans / mo", "3", "30", "Unlimited", "Unlimited"],
    ["API keys", "—", "3", "3", "3"],
    ["Watermark-free", "—", "Yes", "Yes", "Yes"],
    ["Animation presets", "2", "3", "All 6", "All 6"],
    ["CLI + GitHub Action", "—", "Yes", "Yes", "Yes"],
    ["Brand Kit", "—", "Yes", "Yes + logo", "Custom fonts"],
    ["Asset packs (badges, video)", "Manifests", "Yes", "Yes", "Yes"],
    ["Hosting", "oghi.dev", "oghi.dev", "oghi.dev", "Your infra"],
  ];
  return `
    <section class="mt-16">
      <h2 class="text-[24px] font-semibold tracking-[-0.02em] text-center mb-6">Compare every line</h2>
      <div class="card overflow-x-auto">
        <table class="tbl min-w-[640px]">
          <thead><tr>
            <th>Capability</th><th>Free</th><th>Maker</th><th>Pro</th><th>Enterprise</th>
          </tr></thead>
          <tbody>
            ${rows.map((r) => `<tr><td class="!text-ink">${r[0]}</td>${r.slice(1).map((c) => `<td>${c}</td>`).join("")}</tr>`).join("")}
          </tbody>
        </table>
      </div>
      <p class="text-faint text-[12.5px] text-center mt-4 flex items-center justify-center gap-1.5">
        ${githubMark(12)} Billing by Lemon Squeezy — merchant of record, VAT handled, portal access included.
      </p>
    </section>`;
}
