/** Shared view components (pure string builders + optional mount helpers). */

import { icon } from "./icons";
import { copyText } from "../lib/dom";
import { toast } from "./overlay";
import { esc } from "../lib/dom";

/** Page header for app views. */
export function pageHead(
  title: string,
  sub: string,
  actions = "",
): string {
  return `
    <header class="flex flex-wrap items-end justify-between gap-4 mb-7">
      <div>
        <h1 class="text-[22px] font-semibold tracking-[-0.01em]">${title}</h1>
        <p class="text-muted text-sm mt-1">${sub}</p>
      </div>
      <div class="flex items-center gap-2">${actions}</div>
    </header>`;
}

/** Card with padded body. */
export function panel(inner: string, cls = ""): string {
  return `<section class="card ${cls}">${inner}</section>`;
}

/** Stat card with label, value and optional meter. */
export function statCard(opts: {
  label: string;
  value: string;
  sub?: string;
  meter?: { used: number; limit: number | null } | null;
  icon?: string;
}): string {
  const meter = opts.meter ? meterBar(opts.meter) : "";
  return `
    <div class="card p-5 flex flex-col gap-3">
      <div class="flex items-center justify-between">
        <span class="text-[11.5px] uppercase tracking-[0.07em] text-faint font-medium">${opts.label}</span>
        ${opts.icon ? `<span class="text-faint">${icon(opts.icon, 15)}</span>` : ""}
      </div>
      <div class="flex items-baseline gap-2">
        <span class="text-[26px] font-semibold tracking-[-0.02em] text-ink">${opts.value}</span>
        ${opts.sub ? `<span class="text-muted text-[13px]">${opts.sub}</span>` : ""}
      </div>
      ${meter}
    </div>`;
}

/** Quota meter (gradient fill, warns near the cap). */
export function meterBar({ used, limit }: { used: number; limit: number | null }): string {
  if (limit === null) {
    return `<div class="meter"><span style="width:8%"></span></div>
      <p class="text-[11.5px] text-faint mt-1.5">${used.toLocaleString("en-US")} used · unlimited</p>`;
  }
  const pct = limit === 0 ? 100 : Math.min(100, Math.round((used / limit) * 100));
  const cls = pct >= 100 ? "meter-full" : pct >= 80 ? "meter-warn" : "";
  return `
    <div class="meter ${cls}"><span style="width:${pct}%"></span></div>
    <p class="text-[11.5px] text-faint mt-1.5">${used.toLocaleString("en-US")} / ${limit.toLocaleString("en-US")} used · ${pct}%</p>`;
}

/** Empty state block. */
export function empty(iconName: string, title: string, sub: string, action = ""): string {
  return `
    <div class="flex flex-col items-center justify-center text-center py-14 px-6">
      <div class="w-11 h-11 rounded-xl bg-raised border hairline grid place-items-center text-faint mb-4">${icon(iconName, 20)}</div>
      <p class="font-medium text-ink">${title}</p>
      <p class="text-muted text-[13px] mt-1 max-w-sm">${sub}</p>
      ${action ? `<div class="mt-5">${action}</div>` : ""}
    </div>`;
}

/**
 * Live render image with a graceful fallback: when the backend is not
 * reachable the layout never breaks — a crafted placeholder takes over.
 */
export function liveImage(
  url: string,
  alt: string,
  cls = "",
  ratio = "1200 / 630",
): string {
  return `
    <div class="relative overflow-hidden rounded-xl border hairline bg-canvas ${cls}" style="aspect-ratio:${ratio}">
      <img src="${esc(url)}" alt="${esc(alt)}" loading="lazy" class="absolute inset-0 w-full h-full object-cover"
           data-fallback="${esc(alt)}" />
      <div class="fallback hidden absolute inset-0 grid place-items-center grid-bg">
        <div class="text-center px-6">
          <div class="w-9 h-9 mx-auto rounded-lg bg-raised border hairline grid place-items-center text-faint mb-2">${icon("image", 17)}</div>
          <p class="text-[12.5px] text-faint">preview needs a running oghi-server</p>
        </div>
      </div>
    </div>`;
}

/** Mount helper: swaps in the fallback block on image errors. */
export function liveImageOnerror(root: HTMLElement): void {
  root.querySelectorAll<HTMLImageElement>("img[data-fallback]").forEach((img) => {
    img.addEventListener("error", () => {
      img.style.display = "none";
      img.nextElementSibling?.classList.remove("hidden");
    });
  });
}

/** Code block with click-to-copy and Shiki syntax highlighting.
 *  `lang` feeds the highlighter ("bash" default; "html", "json", "yaml",
 *  "toml", "ts" also available) — plain text is the graceful fallback. */
export function codeBlock(code: string, label = "", lang = "bash"): string {
  return `
    <div class="relative group">
      ${label ? `<span class="mono-chip absolute top-2.5 right-2.5">${label}</span>` : ""}
      <pre class="code" data-code data-lang="${lang}">${esc(code)}</pre>
      <button class="btn btn-sm btn-ghost absolute bottom-2.5 right-2.5 opacity-0 group-hover:opacity-100 transition-opacity" data-copy>${icon("copy", 13)} Copy</button>
    </div>`;
}

/** Mount helper: wire every `data-copy` button to its sibling code block,
 *  then upgrade `pre[data-code][data-lang]` blocks with Shiki highlighting. */
export function wireCopy(root: HTMLElement): void {
  root.querySelectorAll<HTMLButtonElement>("button[data-copy]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const pre = btn.parentElement?.querySelector("pre[data-code]");
      if (pre && (await copyText(pre.textContent ?? ""))) toast("Copied to clipboard", "success");
    });
  });
  void wireHighlight(root);
}

/** Upgrade every not-yet-highlighted `pre[data-code][data-lang]` in `root`
 *  to Shiki token spans (dynamic import — the grammar bundle only loads
 *  when a view actually shows code). Runs against fresh subtrees too: the
 *  `data-highlighted` guard makes repeat calls cheap. */
export async function wireHighlight(root: HTMLElement): Promise<void> {
  const targets = [...root.querySelectorAll<HTMLPreElement>("pre[data-code][data-lang]")].filter(
    (pre) => !pre.dataset.highlighted,
  );
  if (!targets.length) return;
  try {
    const { highlightLines } = await import("../lib/highlight");
    await Promise.all(
      targets.map(async (pre) => {
        pre.dataset.highlighted = "1";
        const html = await highlightLines(pre.textContent ?? "", pre.dataset.lang ?? "bash");
        if (html) pre.innerHTML = html;
      }),
    );
  } catch {
    /* escaped plain text is a fine final state */
  }
}

/** Row of `mono-chip`s. */
export function chips(items: string[]): string {
  return `<div class="flex flex-wrap gap-1.5">${items.map((i) => `<span class="mono-chip">${esc(i)}</span>`).join("")}</div>`;
}

/** Skeleton lines placeholder. */
export function skeleton(rows = 3): string {
  return `<div class="space-y-2.5 p-5">${Array.from({ length: rows }, (_, i) => `<div class="skeleton h-4 rounded-md" style="width:${90 - i * 18}%"></div>`).join("")}</div>`;
}
