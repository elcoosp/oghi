/** Billing — current tier, metered usage, Lemon Squeezy checkout links
 * (surfaced by `/v1/me.checkout` on configured deployments). */

import { icon, githubMark } from "../../ui/icons";
import { pageHead, panel, statCard, skeleton } from "../../ui/kit";
import { toast } from "../../ui/overlay";
import { track } from "../../lib/analytics";
import { getUsage, type Usage } from "../../lib/api";
import { session, TIER_LABEL, TIER_BADGE } from "../../lib/session";
import { PLANS } from "../../data/plans";
import { resetsIn } from "../../lib/format";
import type { View } from "../../lib/router";

export const billing: View = {
  render: () => `
    ${pageHead("Billing", "Lemon Squeezy is the merchant of record — oghi never touches card data.")}
    <div id="billing-body">${skeleton(8)}</div>`,
  mount: (_ctx, root) => {
    const body = root.querySelector<HTMLElement>("#billing-body")!;
    void getUsage()
      .then((usage) => {
        body.innerHTML = bodyHtml(usage);
        bindCheckout();
      })
      .catch((error) => {
        body.innerHTML = `<p class="text-muted text-sm">${error instanceof Error ? error.message : "usage unavailable"}</p>`;
      });
  },
};

function bodyHtml(usage: Usage): string {
  const me = session.get().me!;
  const checkout = me.checkout ?? null;
  const nextTier: Record<string, "maker" | "pro" | null> = {
    free: "maker",
    maker: "pro",
    pro: null,
    enterprise: null,
  };
  const target = nextTier[me.tier] ?? null;

  return `
    <div class="grid sm:grid-cols-3 gap-4 mb-6">
      ${statCard({ label: "Current tier", value: TIER_LABEL[me.tier], sub: me.features.watermark ? "watermarked" : "clean renders", icon: "star" })}
      ${statCard({ label: "Dynamic renders", value: String(usage.dynamic_renders.used), sub: usage.dynamic_renders.limit === null ? "unlimited" : `of ${usage.dynamic_renders.limit.toLocaleString("en-US")}`, meter: usage.dynamic_renders, icon: "image" })}
      ${statCard({ label: "Window", value: usage.window.slice(4) + "/" + usage.window.slice(0, 4), sub: resetsIn(usage.resets_in_secs), icon: "clock" })}
    </div>

    ${
      target && checkout
        ? `<section class="card p-5 mb-6 border-accent/35">
            <div class="flex flex-wrap items-center justify-between gap-4">
              <div class="flex items-start gap-3">
                <span class="text-accent mt-0.5">${icon("zap", 16)}</span>
                <div>
                  <p class="font-medium text-ink text-[14px]">Upgrade to ${TIER_LABEL[target]}</p>
                  <p class="text-muted text-[13px] mt-0.5">${PLANS.find((p) => p.id === target)?.blurb} — checkout opens in a Lemon Squeezy overlay; your tier flips within seconds of payment.</p>
                </div>
              </div>
              <button class="btn btn-primary btn-sm" data-checkout="${target}">Upgrade — ${PLANS.find((p) => p.id === target)?.price}/mo</button>
            </div>
          </section>`
        : target
          ? `<section class="card p-5 mb-6">
              <p class="text-muted text-[13.5px]"><span class="badge badge-amber mr-2">self-host</span> Checkout is not configured on this deployment — set <span class="mono-chip">OGHI_LS_STORE_HOST</span> + variant ids to enable upgrades. Enterprise: run the binary yourself and metering disappears entirely.</p>
            </section>`
          : `<section class="card p-5 mb-6 flex items-center gap-3 border-mint/30">
              <span class="text-mint">${icon("check", 16)}</span>
              <p class="text-[13.5px] text-ink">${me.tier === "pro" ? "Pro is the top hosted tier — thank you for the support." : "Enterprise: the single binary, your infrastructure, unlimited metering. Talk to us."}</p>
            </section>`
    }

    <div class="grid md:grid-cols-2 xl:grid-cols-3 gap-4 mb-8">
      ${PLANS.slice(1).map((p) => planMini(p, checkout, me.tier)).join("")}
    </div>

    ${panel(`
      <header class="px-5 py-4 border-b hairline"><h2 class="font-medium text-[14.5px] text-ink">How metering works</h2></header>
      <div class="p-5 space-y-3 text-[13.5px] text-muted leading-relaxed">
        <p class="flex items-start gap-2.5"><span class="text-accent mt-0.5">${icon("check", 14)}</span> Live image URLs (the CDN grammar) are unmetered for everyone — that is the free product, forever.</p>
        <p class="flex items-start gap-2.5"><span class="text-accent mt-0.5">${icon("check", 14)}</span> Dynamic renders (POST /v1/render, studio download, live-URL cache misses while signed in) count against the monthly window; 304 revalidations never do.</p>
        <p class="flex items-start gap-2.5"><span class="text-accent mt-0.5">${icon("check", 14)}</span> Audit scans are metered separately (Free 3 / Maker 30 / Pro+ unlimited).</p>
        <p class="flex items-start gap-2.5"><span class="text-accent mt-0.5">${icon("check", 14)}</span> Over quota you get a 429 with <span class="mono-chip">X-RateLimit-*</span> headers and an upgrade hint — never a surprise bill.</p>
      </div>`)}
    <p class="text-faint text-[12px] mt-4 flex items-center gap-1.5 px-1">${githubMark(12)} Tier flips arrive through signed webhooks (<span class="mono-chip">/v1/webhooks/lemonsqueezy</span>) — pinned by <span class="mono-chip">lemonsqueezy_webhook_flips_tiers</span>.</p>`;
}

function planMini(p: (typeof PLANS)[number], checkout: Record<string, string> | null, tier: string): string {
  const isCurrent = tier === p.id;
  const url = checkout?.[p.id];
  return `
    <div class="card p-4 flex flex-col ${isCurrent ? "border-accent/45 shadow-glow" : ""}">
      <div class="flex items-center justify-between">
        <p class="font-medium text-ink">${p.name}</p>
        <span class="badge ${TIER_BADGE[p.id as keyof typeof TIER_BADGE] ?? "badge"} !py-0">${p.price}${p.cadence === "per month" ? "/mo" : ""}</span>
      </div>
      <p class="text-muted text-[12.5px] mt-2 flex-1 leading-relaxed">${p.blurb}</p>
      ${
        isCurrent
          ? `<span class="btn btn-sm btn-ghost mt-3 !cursor-default">Current plan</span>`
          : url
            ? `<button class="btn btn-sm btn-primary mt-3" data-checkout="${p.id}">Choose ${p.name}</button>`
            : `<a class="btn btn-sm btn-ghost mt-3" href="#/pricing">Details</a>`
      }
    </div>`;
}

function bindCheckout(): void {
  document.querySelectorAll<HTMLButtonElement>("[data-checkout]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const me = session.get().me;
      const url = me?.checkout?.[btn.dataset.checkout as "maker" | "pro"];
      if (!url) {
        toast("Checkout is not configured on this deployment", "warn");
        return;
      }
      track("checkout_click", { plan: btn.dataset.checkout, from: "billing" });
      toast("Opening Lemon Squeezy checkout…", "info");
      window.open(url, "_blank", "noopener");
    });
  });
}
