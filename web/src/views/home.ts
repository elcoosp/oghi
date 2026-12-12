/** Landing page — positioning, live gallery strip, identity layers, packs,
 * pricing teaser, FAQ. Every card image is a REAL live render URL. */

import { icon, githubMark } from "../ui/icons";
import { siteHead, siteFoot } from "./site";
import { codeBlock, liveImage, wireCopy, liveImageOnerror } from "../ui/kit";
import { PALETTES, STYLES, FONTS, PACK_PRESETS, REGISTRIES } from "../data/catalog";
import { PLANS } from "../data/plans";
import { session } from "../lib/session";
import type { View } from "../lib/router";

const HERO_LEFT = "/gh/vercel/next.js.png?template=repo-classic&theme=dark";
const HERO_RIGHT = "/gh/tokio-rs/tokio.png?template=repo-gradient&theme=dark&animation=count-up";

const STRIP = [
  { tpl: "repo-terminal", url: "/gh/rust-lang/rust.png?template=repo-terminal&theme=dark&animation=terminal-type", label: "repo-terminal", ratio: "1200 / 630" },
  { tpl: "repo-minimal", url: "/gh/ast-grep/ast-grep.png?template=repo-minimal&theme=dark", label: "repo-minimal", ratio: "1200 / 630" },
  { tpl: "package-card", url: "/npm/typescript.png?template=package-card&theme=dark&animation=count-up", label: "package-card", ratio: "1200 / 630" },
  { tpl: "blog-post", url: "/gh/obi1kenobi/trustfall.png?template=blog-post&theme=dark", label: "blog-post", ratio: "1200 / 630" },
];

export const home: View = {
  render: () => {
    const signedIn = Boolean(session.get().me);
    return `
    ${siteHead("")}
    <main>
      <!-- hero ----------------------------------------------------------- -->
      <section class="relative overflow-hidden">
        <div class="absolute inset-0 glow-cobalt pointer-events-none"></div>
        <div class="absolute inset-0 grid-bg pointer-events-none"></div>
        <div class="relative max-w-6xl mx-auto px-5 pt-20 pb-16 text-center">
          <div class="inline-flex items-center gap-2 badge badge-accent mb-6">
            ${icon("zap", 12)} pure Rust · no headless browser · 16 MB binary
          </div>
          <h1 class="text-[44px] sm:text-[62px] leading-[1.04] font-semibold tracking-[-0.035em]">
            Social cards that<br class="hidden sm:block" /> <span class="text-gradient">move.</span>
          </h1>
          <p class="text-muted text-[17px] leading-relaxed max-w-2xl mx-auto mt-5">
            oghi turns any repository, package or module into animated Open Graph images,
            README banners and a full standardized asset kit — rendered deterministically,
            served from live URLs, metered through one API.
          </p>
          <div class="flex flex-wrap items-center justify-center gap-3 mt-8">
            ${
              signedIn
                ? `<a href="#/app/studio" class="btn btn-lg btn-primary">${icon("spark", 16)} Open the Studio</a>`
                : `<a href="#/templates" class="btn btn-lg btn-primary">${icon("grid", 16)} Browse the templates</a>`
            }
            <a href="#/pricing" class="btn btn-lg btn-ghost">See the pricing ${icon("arrow", 15)}</a>
          </div>

          <div class="mt-14 grid sm:grid-cols-[1.15fr_0.85fr] gap-4 max-w-4xl mx-auto items-start">
            <div class="card p-2 shadow-pop">${liveImage(HERO_LEFT, "Repo Classic card for vercel/next.js", "w-full", "1200 / 630")}</div>
            <div class="card p-2 shadow-pop sm:mt-8">${liveImage(HERO_RIGHT, "Repo Gradient animated card for tokio-rs/tokio", "w-full", "1200 / 630")}</div>
          </div>
        </div>
      </section>

      <!-- stats band ------------------------------------------------------ -->
      <section class="border-y hairline bg-surface/40">
        <div class="max-w-6xl mx-auto px-5 py-7 grid grid-cols-2 sm:grid-cols-5 gap-6 text-center">
          ${([
            ["22", "templates"],
            ["14", "registries"],
            ["6", "animation presets"],
            ["8", "asset-pack presets"],
            ["1", "binary"],
          ] as const)
            .map(([v, l]) => `<div><p class="text-[22px] font-semibold tracking-tight">${v}</p><p class="text-faint text-[12px] uppercase tracking-[0.08em] mt-0.5">${l}</p></div>`)
            .join("")}
        </div>
      </section>

      <!-- URL grammar ------------------------------------------------------ -->
      <section class="max-w-6xl mx-auto px-5 py-20">
        <div class="grid lg:grid-cols-2 gap-12 items-center">
          <div>
            <p class="text-accent text-[12.5px] font-semibold uppercase tracking-[0.1em] mb-3">The whole product is a URL</p>
            <h2 class="text-[30px] font-semibold tracking-[-0.02em] leading-tight">Every card, every format, one grammar</h2>
            <p class="text-muted leading-relaxed mt-4">
              No SDK, no dashboard lock-in. Drop an <span class="mono-chip">img.oghi.dev</span> URL into
              any meta tag, README or docs page and the CDN serves the render — ETag-cached,
              theme-aware, and parameterized down to the accent color.
            </p>
            <ul class="mt-6 space-y-3 text-[14px] text-muted">
              ${([
                ["globe", "14 registries — GitHub, npm, crates.io, PyPI, Docker, Go, Maven…"],
                ["palette", "Query overrides: template, theme, palette, style, font, animation"],
                ["shield", "Conditional requests are free — 304s never touch your quota"],
                ["film", "Swap the extension for the motion version: .gif · .apng · animated webp"],
              ] as const)
                .map(([i, t]) => `<li class="flex items-start gap-3"><span class="text-accent mt-0.5">${icon(i, 15)}</span>${t}</li>`)
                .join("")}
            </ul>
          </div>
          <div class="space-y-3">
            ${codeBlock(
              `<meta property="og:image" content="https://img.oghi.dev/gh/owner/repo.png">`,
              "meta tag", "html",
            )}
            ${codeBlock(
              `img.oghi.dev/gh/owner/repo.png\n  ?template=repo-gradient&theme=dark\n  &palette=ember&style=terminal&animation=count-up`,
              "full grammar",
            )}
            ${codeBlock(
              `curl -s -o og.png -X POST https://api.oghi.dev/v1/render \\\n  -H "Authorization: Bearer ogi_live_…" \\\n  -d '{"source":"gh/owner/repo","spec":{"template_id":"repo-classic"}}'`,
              "API",
            )}
          </div>
        </div>
      </section>

      <!-- gallery strip ------------------------------------------------------ -->
      <section class="border-t hairline bg-surface/30">
        <div class="max-w-6xl mx-auto px-5 py-20">
          <div class="flex items-end justify-between mb-8">
            <div>
              <h2 class="text-[30px] font-semibold tracking-[-0.02em]">Rendered live, right now</h2>
              <p class="text-muted mt-2">These are not screenshots — every card below is the live endpoint doing its job.</p>
            </div>
            <a href="#/templates" class="btn btn-sm btn-ghost hidden sm:inline-flex">All templates ${icon("arrow", 13)}</a>
          </div>
          <div class="grid sm:grid-cols-2 gap-4">
            ${STRIP.map(
              (s) => `
              <a href="#/templates/${s.tpl}" class="card p-2 hover:border-edge-strong transition-colors group block">
                ${liveImage(s.url, `${s.label} live render`, "w-full", s.ratio)}
                <div class="flex items-center justify-between px-2 py-2.5">
                  <span class="mono-chip">${s.label}</span>
                  <span class="text-faint group-hover:text-accent transition-colors">${icon("arrow", 14)}</span>
                </div>
              </a>`,
            ).join("")}
          </div>
        </div>
      </section>

      <!-- identity layers ------------------------------------------------------ -->
      <section class="max-w-6xl mx-auto px-5 py-20">
        <p class="text-accent text-[12.5px] font-semibold uppercase tracking-[0.1em] mb-3">Identity layers</p>
        <h2 class="text-[30px] font-semibold tracking-[-0.02em]">Palette × style × font — composed, not bolted on</h2>
        <p class="text-muted max-w-2xl mt-3 mb-10">Three orthogonal layers: the color identity, the chrome language, the typographic voice. Any layer composes with any template on any theme.</p>
        <div class="grid md:grid-cols-3 gap-4">
          <div class="card p-5">
            <p class="font-medium mb-1 flex items-center gap-2">${icon("palette", 15)} 7 palettes</p>
            <p class="text-muted text-[13px] mb-4">Cobalt to mono — glow, spot and mesh re-derive from the accent.</p>
            <div class="flex flex-wrap gap-2">
              ${PALETTES.map((p) => `<a href="#/templates/repo-gradient?palette=${p.id}" class="group relative w-8 h-8 rounded-lg border hairline overflow-hidden" title="${p.label}" style="background:linear-gradient(135deg, ${p.accent}, ${p.accent2})"></a>`).join("")}
            </div>
          </div>
          <div class="card p-5">
            <p class="font-medium mb-1 flex items-center gap-2">${icon("brush", 15)} 4 styles</p>
            <p class="text-muted text-[13px] mb-4">The chrome language: geometry, surfaces, light physics, decor.</p>
            <div class="space-y-1.5">
              ${STYLES.map((s) => `<div class="flex items-baseline justify-between gap-2"><span class="text-[13px] text-ink">${s.label}</span><span class="text-faint text-[12px] truncate">${s.blurb.split("—")[0]?.trim()}</span></div>`).join("")}
            </div>
          </div>
          <div class="card p-5">
            <p class="font-medium mb-1 flex items-center gap-2">${icon("type", 15)} 6 font packs</p>
            <p class="text-muted text-[13px] mb-4">A sans + coherent mono pair, bundled as woff2 — or bring your own.</p>
            <div class="space-y-1.5">
              ${FONTS.slice(0, 4).map((f) => `<div class="flex items-baseline justify-between gap-2"><span class="text-[13px] text-ink">${f.label}</span><span class="text-faint text-[12px] truncate">${f.blurb}</span></div>`).join("")}
            </div>
          </div>
        </div>
      </section>

      <!-- registries marquee ------------------------------------------------------ -->
      <section class="border-y hairline bg-surface/30">
        <div class="max-w-6xl mx-auto px-5 py-10">
          <div class="flex flex-wrap items-center justify-center gap-x-8 gap-y-4">
            ${REGISTRIES.map((r) => `<span class="flex items-center gap-2 text-muted text-[13.5px]"><span class="w-2.5 h-2.5 rounded-full" style="background:${r.id === "gh" ? "#9aa4b2" : (r.id === "mono" ? "#9aa4b2" : REGISTRY_DOT(r.id))}"></span>${r.label}</span>`).join("")}
          </div>
        </div>
      </section>

      <!-- asset packs ------------------------------------------------------ -->
      <section class="max-w-6xl mx-auto px-5 py-20">
        <div class="flex items-end justify-between mb-10">
          <div>
            <p class="text-accent text-[12.5px] font-semibold uppercase tracking-[0.1em] mb-3">Beyond the OG image</p>
            <h2 class="text-[30px] font-semibold tracking-[-0.02em]">One command, the whole asset kit</h2>
            <p class="text-muted max-w-2xl mt-3">Standardized packs with deterministic names, size budgets, a manifest and embed snippets — badges and video clips included.</p>
          </div>
          <a href="#/docs?tab=packs" class="btn btn-sm btn-ghost hidden sm:inline-flex">Pack docs ${icon("arrow", 13)}</a>
        </div>
        <div class="grid sm:grid-cols-2 lg:grid-cols-4 gap-4">
          ${PACK_PRESETS.map(
            (p) => `
            <div class="card p-4">
              <div class="flex items-center gap-2 mb-2 text-ink"><span class="text-accent">${icon("box", 15)}</span><span class="mono-chip">${p.id}</span></div>
              <p class="text-[13px] text-muted leading-relaxed">${p.blurb} · ${p.outputs}</p>
            </div>`,
          ).join("")}
        </div>
      </section>

      <!-- pricing teaser ------------------------------------------------------ -->
      <section class="max-w-6xl mx-auto px-5 pb-20">
        <div class="card p-8 md:p-10 relative overflow-hidden">
          <div class="absolute inset-0 glow-cobalt pointer-events-none"></div>
          <div class="relative grid lg:grid-cols-[1.2fr_1fr] gap-10 items-center">
            <div>
              <h2 class="text-[28px] font-semibold tracking-[-0.02em]">Free to start. Fair when you grow.</h2>
              <p class="text-muted mt-3 leading-relaxed">Live URLs are free forever. Paid tiers remove the watermark, unlock the API for CI, all animations and the full asset kit — from $7/month, metered transparently.</p>
              <div class="flex flex-wrap gap-3 mt-6">
                <a href="#/pricing" class="btn btn-primary">See the plans</a>
                <a href="#/login" class="btn btn-ghost">${githubMark(15)} Sign in with GitHub</a>
              </div>
            </div>
            <div class="grid grid-cols-3 gap-3">
              ${PLANS.slice(1, 4).map(
                (p) => `
                <div class="card p-4 text-center ${p.featured ? "border-accent/40" : ""}">
                  <p class="text-faint text-[12px] uppercase tracking-[0.06em]">${p.name}</p>
                  <p class="text-[22px] font-semibold mt-1.5">${p.price}</p>
                  <p class="text-faint text-[11.5px] mt-0.5">${p.cadence}</p>
                </div>`,
              ).join("")}
            </div>
          </div>
        </div>
      </section>
    </main>
    ${siteFoot()}`;
  },

  mount: (_ctx, root) => {
    wireCopy(root);
    liveImageOnerror(root);
  },
};

/** Registry brand dot colors (display only). */
function REGISTRY_DOT(id: string): string {
  const map: Record<string, string> = {
    npm: "#cb3837",
    crates: "#f74c00",
    pypi: "#3775a9",
    docker: "#2496ed",
    brew: "#fbb040",
    vscode: "#22a6f2",
    go: "#00add8",
    gems: "#cc342d",
    nuget: "#004880",
    hex: "#7c4fc3",
    packagist: "#f28d1a",
    maven: "#c71a36",
    deno: "#70ffaf",
  };
  return map[id] ?? "#9aa4b2";
}
