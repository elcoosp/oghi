/** Marketing chrome: public header + footer shared by all public views. */

import { icon, githubMark } from "../ui/icons";
import { session } from "../lib/session";

const NAV = [
  { href: "#/templates", label: "Templates" },
  { href: "#/pricing", label: "Pricing" },
  { href: "#/docs", label: "Docs" },
];

export function siteHead(active: string): string {
  const me = session.get().me;
  return `
    <header class="sticky top-0 z-50 backdrop-blur-xl bg-canvas/75 border-b hairline">
      <div class="max-w-6xl mx-auto px-5 h-16 flex items-center gap-6">
        <a href="#/" class="flex items-center gap-2.5 font-semibold text-[16px] tracking-[-0.01em]">
          <span class="w-8 h-8 rounded-[10px] bg-raised border hairline grid place-items-center text-accent">${icon("logo", 18)}</span>
          <span>oghi</span>
        </a>
        <nav class="hidden md:flex items-center gap-1 ml-4">
          ${NAV.map((n) => `<a href="${n.href}" class="nav-link !py-2 ${active === n.href ? "!text-ink" : ""}">${n.label}</a>`).join("")}
        </nav>
        <div class="ml-auto flex items-center gap-2.5">
          <a href="https://github.com/elcoosp/oghi" target="_blank" rel="noopener" class="hidden sm:grid place-items-center w-9 h-9 rounded-[10px] border hairline text-muted hover:text-ink hover:bg-white/5 transition-colors" aria-label="GitHub repository">${githubMark(17)}</a>
          ${
            me
              ? `<a href="#/app" class="btn btn-sm btn-ghost">Dashboard</a><a href="#/app/studio" class="btn btn-sm btn-primary">Open Studio</a>`
              : `<a href="#/login" class="btn btn-sm btn-ghost">Sign in</a><a href="#/templates" class="btn btn-sm btn-primary">Browse templates</a>`
          }
        </div>
      </div>
    </header>`;
}

export function siteFoot(): string {
  const year = new Date().getFullYear();
  return `
    <footer class="border-t hairline mt-24">
      <div class="max-w-6xl mx-auto px-5 py-12 grid gap-10 md:grid-cols-[1.4fr_1fr_1fr_1fr]">
        <div>
          <a href="#/" class="flex items-center gap-2.5 font-semibold">
            <span class="w-7 h-7 rounded-lg bg-raised border hairline grid place-items-center text-accent">${icon("logo", 15)}</span>
            <span>oghi</span>
          </a>
          <p class="text-muted text-[13px] mt-3 max-w-xs leading-relaxed">Animated social cards, README banners and complete asset packs for every public project — pure Rust rendering, no headless browser.</p>
          <p class="text-faint text-[12px] mt-4">© ${year} oghi — Open Graph Hub Images</p>
        </div>
        <div>
          <p class="text-[12px] uppercase tracking-[0.08em] text-faint font-medium mb-3">Product</p>
          <ul class="space-y-2 text-[13.5px] text-muted">
            <li><a href="#/templates" class="hover:text-ink transition-colors">Template gallery</a></li>
            <li><a href="#/pricing" class="hover:text-ink transition-colors">Pricing</a></li>
            <li><a href="#/app/studio" class="hover:text-ink transition-colors">Studio</a></li>
            <li><a href="#/docs?tab=packs" class="hover:text-ink transition-colors">Asset packs</a></li>
          </ul>
        </div>
        <div>
          <p class="text-[12px] uppercase tracking-[0.08em] text-faint font-medium mb-3">Developers</p>
          <ul class="space-y-2 text-[13.5px] text-muted">
            <li><a href="#/docs" class="hover:text-ink transition-colors">API reference</a></li>
            <li><a href="#/docs?tab=cli" class="hover:text-ink transition-colors">CLI &amp; Action</a></li>
            <li><a href="/v1/templates" class="hover:text-ink transition-colors inline-flex items-center gap-1.5">JSON API ${icon("external", 12)}</a></li>
            <li><a href="/health" class="hover:text-ink transition-colors inline-flex items-center gap-1.5">Status ${icon("external", 12)}</a></li>
          </ul>
        </div>
        <div>
          <p class="text-[12px] uppercase tracking-[0.08em] text-faint font-medium mb-3">Sign in</p>
          <p class="text-muted text-[13px] leading-relaxed">GitHub OAuth, one click. Your Brand Kit, keys and history follow the session.</p>
          <a href="#/login" class="btn btn-sm btn-ghost mt-3">${githubMark(14)} Sign in with GitHub</a>
        </div>
      </div>
    </footer>`;
}
