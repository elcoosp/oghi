/** `#/demo` — the public door into the logged-in interface with demo data.
 *
 * Flips the SPA into demo mode (synchronous session fixture) and hands
 * over to the real `#/app` dashboard: sidebar shell, usage gauges, render
 * history, keys, Brand Kit and billing all render with seeded data while
 * live previews keep rendering through the real endpoint. A persistent
 * banner in the shell marks demo time and offers the way out. */

import { icon } from "../ui/icons";
import { enterDemoSession, demoActive } from "../lib/session";
import { siteHead, siteFoot } from "./site";
import type { View } from "../lib/router";

export const demo: View = {
  render: () => {
    enterDemoSession();
    // Native hash assignment keeps this view dependency-free from the
    // Router instance; the TanStack history picks it up as a navigation.
    window.location.hash = "#/app";
    return `
      ${siteHead("#/demo")}
      <main class="min-h-[60vh] grid place-items-center px-5">
        <div class="text-center">
          <div class="w-11 h-11 mx-auto rounded-xl bg-raised border hairline grid place-items-center text-accent mb-4">${icon("spark", 20)}</div>
          <h1 class="text-[20px] font-semibold tracking-[-0.01em]">Loading the demo workspace…</h1>
          <p class="text-muted text-[13.5px] mt-2">Seeded projects, renders, keys and billing — nothing here is real.</p>
          <a href="#/app" class="btn btn-primary mt-6">Continue to the dashboard</a>
        </div>
      </main>
      ${siteFoot()}`;
  },
};

/** The persistent demo banner shown by the app shell while demo is on. */
export function demoBanner(): string {
  if (!demoActive()) return "";
  return `
    <div class="sticky top-0 z-[60] flex flex-wrap items-center gap-x-3 gap-y-1 px-5 py-2 text-[12.5px] bg-gradient-to-r from-[#12294f] via-[#16345f] to-[#12294f] border-b border-accent/30 text-[#cfe0ff]">
      <span class="inline-flex items-center gap-1.5 font-semibold">${icon("eye", 13)} Demo mode</span>
      <span class="opacity-80">Every account surface here is seeded sample data — live card previews are the real renderer.</span>
      <a href="#/login" class="ml-auto underline decoration-dotted hover:text-white transition-colors">Sign in with GitHub</a>
      <button class="btn btn-sm !h-7 !px-2.5 !text-[11.5px]" data-exit-demo>Exit demo</button>
    </div>`;
}
