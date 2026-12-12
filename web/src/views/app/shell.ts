/** App shell — sidebar navigation, mobile drawer, session guard.
 * Every `#/app/*` route renders through this chrome. */

import { icon } from "../../ui/icons";
import { session, TIER_BADGE, TIER_LABEL } from "../../lib/session";
import type { View } from "../../lib/router";

/** Router guard: unauthenticated visitors bounce to sign-in with a
 * return path; the session was resolved at boot (main.ts awaits it). */
export function requireSession(path: string): string | null {
  if (session.get().me) return null;
  return `#/login?next=${encodeURIComponent(path)}`;
}

const NAV: { section: string; items: { href: string; label: string; icon: string }[] }[] = [
  {
    section: "Create",
    items: [
      { href: "#/app", label: "Dashboard", icon: "gauge" },
      { href: "#/app/studio", label: "Studio", icon: "spark" },
      { href: "#/app/renders", label: "Renders", icon: "clock" },
    ],
  },
  {
    section: "Account",
    items: [
      { href: "#/app/keys", label: "API keys", icon: "key" },
      { href: "#/app/brand", label: "Brand Kit", icon: "palette" },
      { href: "#/app/billing", label: "Billing", icon: "card" },
      { href: "#/app/settings", label: "Settings", icon: "settings" },
    ],
  },
];

export function appShell(active: string, body: string, wide = false): string {
  const me = session.get().me;
  return `
    <div class="min-h-screen flex">
      <!-- sidebar -->
      <aside class="hidden lg:flex w-60 shrink-0 flex-col border-r hairline bg-surface/40 sticky top-0 h-screen" data-sidebar>
        <a href="#/" class="flex items-center gap-2.5 px-5 h-16 border-b hairline font-semibold tracking-[-0.01em]">
          <span class="w-8 h-8 rounded-[10px] bg-raised border hairline grid place-items-center text-accent">${icon("logo", 18)}</span>
          <span>oghi</span>
          <span class="mono-chip ml-auto">beta</span>
        </a>
        <nav class="flex-1 overflow-y-auto px-3 py-4 space-y-5">
          ${NAV.map(
            (group) => `
            <div>
              <p class="text-[10.5px] uppercase tracking-[0.12em] text-faint font-semibold px-2 mb-1.5">${group.section}</p>
              <div class="space-y-0.5">
                ${group.items
                  .map(
                    (i) =>
                      `<a href="${i.href}" class="nav-link" data-active="${active === i.href}">${icon(i.icon, 15)} ${i.label}</a>`,
                  )
                  .join("")}
              </div>
            </div>`,
          )
          .join("")}
        </nav>
        ${
          me
            ? `<div class="border-t hairline p-3">
                <div class="flex items-center gap-2.5 px-2 py-1.5">
                  ${me.avatar_url ? `<img src="${me.avatar_url}" alt="" class="w-8 h-8 rounded-lg border hairline object-cover" referrerpolicy="no-referrer"/>` : `<span class="w-8 h-8 rounded-lg bg-raised border hairline grid place-items-center text-faint">${icon("user", 15)}</span>`}
                  <div class="min-w-0 flex-1">
                    <p class="text-[13px] font-medium text-ink truncate">${me.login}</p>
                    <span class="badge ${TIER_BADGE[me.tier]} !py-0 mt-0.5">${TIER_LABEL[me.tier]}</span>
                  </div>
                  <a href="/logout" class="text-faint hover:text-rose transition-colors p-1.5" title="Sign out">${icon("logout", 15)}</a>
                </div>
              </div>`
            : ""
        }
      </aside>

      <!-- main -->
      <div class="flex-1 min-w-0 flex flex-col">
        <!-- mobile topbar -->
        <header class="lg:hidden sticky top-0 z-40 flex items-center gap-3 h-14 px-4 border-b hairline backdrop-blur-xl bg-canvas/75">
          <button class="btn btn-sm btn-ghost !px-2.5" data-drawer-open aria-label="Menu">${icon("menu", 16)}</button>
          <a href="#/app" class="flex items-center gap-2 font-semibold"><span class="text-accent">${icon("logo", 17)}</span> oghi</a>
          <a href="#/app/studio" class="btn btn-sm btn-primary ml-auto">Studio</a>
        </header>
        <div class="${wide ? "" : "max-w-6xl"} w-full mx-auto px-5 py-8 flex-1">${body}</div>
      </div>

      <!-- mobile drawer -->
      <div class="lg:hidden fixed inset-0 z-[70] hidden" data-drawer>
        <div class="absolute inset-0 bg-black/60" data-drawer-close></div>
        <aside class="absolute left-0 top-0 bottom-0 w-64 bg-surface border-r hairline flex flex-col">
          <div class="flex items-center justify-between px-4 h-14 border-b hairline">
            <span class="font-semibold flex items-center gap-2"><span class="text-accent">${icon("logo", 17)}</span> oghi</span>
            <button class="btn btn-sm btn-ghost !px-2" data-drawer-close aria-label="Close">${icon("close", 14)}</button>
          </div>
          <nav class="p-3 space-y-4 overflow-y-auto">
            ${NAV.map(
              (group) => `
              <div>
                <p class="text-[10.5px] uppercase tracking-[0.12em] text-faint font-semibold px-2 mb-1.5">${group.section}</p>
                ${group.items.map((i) => `<a href="${i.href}" class="nav-link" data-active="${active === i.href}" data-drawer-close>${icon(i.icon, 15)} ${i.label}</a>`).join("")}
              </div>`,
            )
            .join("")}
          </nav>
        </aside>
      </div>
    </div>`;
}

/** Mount helper for the shell chrome (drawer behavior). */
export function shellChrome(root: HTMLElement): void {
  const drawer = root.querySelector<HTMLElement>("[data-drawer]");
  root.querySelector("[data-drawer-open]")?.addEventListener("click", () => drawer?.classList.remove("hidden"));
  root.querySelectorAll("[data-drawer-close]").forEach((el) => el.addEventListener("click", () => drawer?.classList.add("hidden")));
}

/** Convenience wrapper: view factory for `#/app/*` pages. */
export function appView(
  active: string,
  render: () => string,
  extraMount?: (root: HTMLElement) => void,
  opts: { wide?: boolean } = {},
): View {
  return {
    render: () => appShell(active, render(), opts.wide),
    mount: (_ctx, root) => {
      shellChrome(root);
      extraMount?.(root);
    },
  };
}
