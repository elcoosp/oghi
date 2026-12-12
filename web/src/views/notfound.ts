/** 404 for unmatched routes. */

import { siteHead, siteFoot } from "./site";
import type { View } from "../lib/router";

export const notFound: View = {
  render: () => `
    ${siteHead("")}
    <main class="min-h-[64vh] grid place-items-center px-5">
      <div class="text-center">
        <p class="font-mono text-faint text-sm tracking-[0.2em]">404 · not found</p>
        <h1 class="text-[26px] font-semibold mt-3 tracking-[-0.02em]">Nothing renders here</h1>
        <p class="text-muted mt-2 mb-7 max-w-md">The card you are looking for might live under a URL grammar path — <span class="mono-chip">/gh/owner/repo.png</span> — or the link is simply stale.</p>
        <div class="flex items-center justify-center gap-3">
          <a class="btn btn-primary" href="#/">Back home</a>
          <a class="btn btn-ghost" href="#/docs">Read the docs</a>
        </div>
      </div>
    </main>
    ${siteFoot()}`,
};
