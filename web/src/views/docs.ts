/** Docs — URL grammar, JSON API, CLI + Action, asset packs, self-host.
 * Tabbed, copy-ready, anchored (`#/docs#packs` selects the pack tab). */

import { siteHead, siteFoot } from "./site";
import { codeBlock, wireCopy } from "../ui/kit";
import { PACK_PRESETS } from "../data/catalog";
import type { View } from "../lib/router";

const TABS = [
  { id: "urls", label: "URL grammar" },
  { id: "api", label: "JSON API" },
  { id: "cli", label: "CLI & Action" },
  { id: "packs", label: "Asset packs" },
  { id: "self-host", label: "Self-host" },
];

export const docs: View = {
  render: (ctx) => {
    const anchor = (ctx.query.get("tab") ?? ctx.path.split("#")[1] ?? "urls").replace(/^#/, "");
    const active = TABS.some((t) => t.id === anchor) ? anchor : "urls";
    return `
      ${siteHead("#/docs")}
      <main class="max-w-6xl mx-auto px-5 pt-12">
        <p class="text-accent text-[12.5px] font-semibold uppercase tracking-[0.1em] mb-3">Documentation</p>
        <h1 class="text-[34px] font-semibold tracking-[-0.025em]">Everything is a URL, a form field or one command</h1>
        <p class="text-muted max-w-2xl mt-3">oghi ships three ways to render — the live URL grammar, the metered JSON API and the offline CLI — plus a standardized asset-pack system on top of all three.</p>

        <div class="seg mt-8 mb-8 flex-wrap" role="tablist">
          ${TABS.map((t) => `<a href="#/docs?tab=${t.id}" role="tab"><button data-active="${active === t.id}">${t.label}</button></a>`).join("")}
        </div>

        <div class="pb-6 max-w-4xl">${TABS.find((t) => t.id === active)!.id === "urls" ? urls() : active === "api" ? apiDocs() : active === "cli" ? cli() : active === "packs" ? packs() : selfHost()}</div>
      </main>
      ${siteFoot()}`;
  },

  mount: (_ctx, root) => wireCopy(root),
};

/* -------------------------------------------------------------------- tabs */

function urls(): string {
  return `
    ${section("The grammar", "Every registry exposes the same shape — kind, id, extension. The extension IS the format; query parameters steer everything else.")}
    ${codeBlock(`https://img.oghi.dev/{kind}/{id}.{ext}\n\nkind: gh | npm | crates | pypi | docker | brew | vscode\n      | go | gems | nuget | hex | packagist | maven | deno\next:  png | jpg | webp | svg  (static)\n      gif | apng | webp+animation=…  (animated)`)}
    ${section("Parameters", "Every parameter composes; the server validates eagerly and answers canonical errors with a fix hint.")}
    ${codeBlock(`?template=repo-gradient   # gallery id (22 available)\n&theme=dark|light|auto\n&palette=cobalt|ocean|ember|forest|rose|grape|mono\n&style=graphite|blueprint|editorial|terminal\n&font=geist|inter|ibm-plex|space-grotesk|jetbrains-mono|geist-mono\n&animation=entrance-rise|count-up|shimmer|gradient-spin|carousel|terminal-type\n&w=1200&h=630            # explicit size override (10..=4096)\n&accent=%23ff5c1f        # hex identity overrides: accent2, canvas, text`)}
    ${section("Embedding both themes", "The README pattern uses GitHub's mode-only comments with a <picture> fallback for everything else.")}
    ${codeBlock(`#gh-dark-mode-only\n![oghi](https://img.oghi.dev/gh/owner/repo.png?theme=dark)\n\n<picture>\n  <source media="(prefers-color-scheme: dark)"\n          srcset="https://img.oghi.dev/gh/owner/repo.png?theme=dark">\n  <img src="https://img.oghi.dev/gh/owner/repo.png?theme=light"\n       alt="oghi card for owner/repo">\n</picture>`, "", "html")}
    ${section("Caching contract", "Responses carry strong ETags and Cache-Control: public, max-age=300, stale-while-revalidate=86400. If-None-Match hits answer 304 and never consume quota. GitHub push/release webhooks purge the cache automatically.")}
  `;
}

function apiDocs(): string {
  return `
    ${section("Authentication", "Two models, one seam: the browser session (GitHub OAuth, HttpOnly cookie) for this dashboard, and Bearer API keys for machines. Keys are created in <a class='text-accent' href='#/app/keys'>Keys</a> and shown exactly once.")}
    ${codeBlock(`curl https://api.oghi.dev/v1/render \\\n  -H "Authorization: Bearer $OGHI_KEY" \\\n  -H "Idempotency-Key: $(git rev-parse HEAD)" \\\n  -H "content-type: application/json" \\\n  -d '{\n    "source": "gh/owner/repo",\n    "spec": {\n      "template_id": "repo-classic",\n      "theme": "dark",\n      "preset": "og",\n      "format": "png"\n    },\n    "brand": { "palette": "ember", "style": "editorial" }\n  }' --output og.png`)}
    ${section("Endpoints", "The full contract lives in <span class='mono-chip'>docs/openapi.yaml</span>. Conditional requests are quota-free; every failure carries <span class='mono-chip'>{code, message, hint}</span>.")}
    ${codeBlock(`GET  /v1/templates              # catalogue (public)\nGET  /v1/templates/:id\nPOST /v1/render                 # metered (key or session), idempotent\nPOST /v1/render/preview         # anonymous playground preview (IP-limited)\nGET  /v1/me                     # profile + tier feature matrix\nGET  /v1/usage                  # current-window counters\nGET  /v1/renders                # your render history\nGET  /v1/keys / POST /v1/keys / DELETE /v1/keys/:id\nGET|PUT /v1/brand-kit           # identity applied to every render\nGET  /v1/audit/:owner/:repo     # score /100 + findings\nGET  /v1/pack/:kind/:id/manifest.json   # asset-pack plan`)}
    ${section("Quota semantics", "429 answers carry X-RateLimit-* headers plus an upgrade hint. Counters are calendar-month windows; the dashboard shows live gauges with the exact reset time. Playground previews and 304 revalidations never count — the product contract baked into the server (SPEC §6.8).")}
  `;
}

function cli(): string {
  return `
    ${section("The CLI", "The same renderer, offline and deterministic — byte-identical output across machines (golden pixel tests pin it).")}
    ${codeBlock(`# one card\noghi render gh/owner/repo --template repo-gradient --theme dark \\\n  --palette ember --style terminal --out og.png\n\n# the full standardized asset kit\noghi pack gh/owner/repo --out dist/pack --base-url https://img.oghi.dev\n# → og/ github/ readme/ square/ terminal/ badge/ + manifest.json\n#   + embed snippets (readme.md, og.html, picture.html, video.html)`)}
    ${section("GitHub Action", "Commit refreshed cards on every release — no upload API exists, so the Action commits to the repo (SPEC §14 trade-off, ADR-accepted).")}
    ${codeBlock(`- uses: oghi-dev/oghi/action@main\n  with:\n    source: gh/owner/repo\n    presets: og,readme,readme-animated\n    check: false   # true = fail when the repo is out of sync`, "", "yaml")}
    ${section("Sync mode", "<span class='mono-chip'>oghi sync --check</span> diffs the repo's committed assets against a fresh pack — CI fails when a release changes the visuals and the assets were not re-generated.")}
  `;
}

function packs(): string {
  return `
    ${section("The standardized kit (ADR-37)", "Seven presets cover the full developer surface — not just OG images. Every output follows one deterministic naming scheme, carries a size budget, and ships with a manifest plus ready-to-paste embed snippets.")}
    <div class="card overflow-x-auto mb-6">
      <table class="tbl min-w-[560px]">
        <thead><tr><th>Preset</th><th>What you get</th></tr></thead>
        <tbody>
          ${PACK_PRESETS.map((p) => `<tr><td class="!text-ink"><span class="mono-chip">${p.id}</span></td><td>${p.blurb} — ${p.outputs}</td></tr>`).join("")}
        </tbody>
      </table>
    </div>
    ${section("Naming", "Self-describing paths — template, theme and geometry are IN the file name; no bare dimensions-dump folders.")}
    ${codeBlock(`og/dark/repo-classic-dark-1200x630@1x.png\nog/light/repo-classic-light-1600x840@1x.jpg\nreadme/dark/repo-gradient-dark-1280x400@1x.gif\nterminal/dark/repo-terminal-dark-1200x675@1x.mp4`)}
    ${section("Manifest + snippets", "Every run writes <span class='mono-chip'>manifest.json</span> (statuses, budgets, encoder metadata, hosted URLs) and the embed kit: readme.md, og.html, picture.html, video.html. The hosted plan API returns the same catalog mapped onto live URLs — zero rendering, pure planning:")}
    ${codeBlock(`curl https://api.oghi.dev/v1/pack/gh/owner/repo/manifest.json`)}
    ${section("Budgets", "OG ≤ 300 KB · README GIF ≤ 2 MB (auto-downgrades 10 → 8 fps) · badge SVG ≤ 10 KB. Videos encode through bundled ffmpeg at the 3 s duration floor — 25 fps masters, honest metadata in the manifest.")}
  `;
}

function selfHost(): string {
  return `
    ${section("One binary, whole product", "The Enterprise story is not a license tier bolted on — the server was designed self-host-first: in-memory stores by default, no external dependencies, the platform SPA served from the same binary.")}
    ${codeBlock(`# build the platform SPA once\ncd web && npm ci && npm run build && cd ..\n\n# serve API + SPA + images from a single process\nOGHI_WEB_DIST=web/dist \\\nOGHI_SESSION_SECRET=$(openssl rand -hex 32) \\\nOGHI_PUBLIC_URL=https://img.internal.example \\\nOGHI_GITHUB_CLIENT_ID=… OGHI_GITHUB_CLIENT_SECRET=… \\\n  cargo run -p oghi-server --release\n# → API on :8080, SPA at /app, live images on the URL grammar`)}
    ${section("Identity beyond the bundled fonts", "Point <span class='mono-chip'>OGHI_FONTS_DIR</span> at your brand faces: free-form CSS stacks are accepted and character-allowlisted (ADR-36) — the whole gallery speaks your type in seconds.")}
    ${section("Production topology", "Memory stores are the hermetic default. When scale justifies it: <span class='mono-chip'>migrations/0001_init.sql</span> for durable stores and the <span class='mono-chip'>redis</span> feature for quota counters — the store traits (ADR-20) are the seam; routes do not change.")}
  `;
}

function section(title: string, lead: string): string {
  return `<section class="mb-8">
    <h2 class="text-[19px] font-semibold tracking-[-0.01em] text-ink mb-2">${title}</h2>
    <p class="text-muted text-[13.5px] leading-relaxed mb-4">${lead}</p>
  </section>`;
}
