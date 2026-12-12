/** Template gallery — filterable, each card renders LIVE through the image
 * endpoint (anonymous renders carry the free-tier watermark by design). */

import { icon } from "../ui/icons";
import { siteHead, siteFoot } from "./site";
import { liveImage, liveImageOnerror, empty } from "../ui/kit";
import { TEMPLATES, type TemplateMeta } from "../data/catalog";
import { listTemplates, type TemplateEntry } from "../lib/api";
import { session } from "../lib/session";
import type { View } from "../lib/router";

const TAGS = ["all", "repo", "package", "org", "content", "community"];

interface State {
  tag: string;
  query: string;
  theme: "dark" | "light";
  animated: boolean;
  templates: TemplateMeta[];
}

const state: State = { tag: "all", query: "", theme: "dark", animated: false, templates: TEMPLATES };

export const templates: View = {
  render: (ctx) => {
    // Deep-link: #/templates?tag=package
    const tag = ctx.query.get("tag");
    if (tag && TAGS.includes(tag)) state.tag = tag;
    return `
      ${siteHead("#/templates")}
      <main class="max-w-6xl mx-auto px-5 pt-12">
        <p class="text-accent text-[12.5px] font-semibold uppercase tracking-[0.1em] mb-3">The gallery</p>
        <h1 class="text-[34px] font-semibold tracking-[-0.025em]">22 templates, one identity</h1>
        <p class="text-muted max-w-2xl mt-3 leading-relaxed">
          Every template renders from every registry, in both themes, with any palette × style × font
          composition. Cards below stream from the live endpoint — click one to open the public
          playground and wire your own project in. No account needed.
        </p>

        <div class="flex flex-wrap items-center gap-3 mt-8 mb-8">
          <div class="seg" data-seg="tag">
            ${TAGS.map((t) => `<button data-tag="${t}" data-active="${state.tag === t}">${t === "all" ? "All" : t[0]!.toUpperCase() + t.slice(1)}</button>`).join("")}
          </div>
          <div class="seg" data-seg="theme">
            <button data-theme="dark" data-active="${state.theme === "dark"}">Dark</button>
            <button data-theme="light" data-active="${state.theme === "light"}">Light</button>
          </div>
          <label class="flex items-center gap-2 text-[13px] text-muted cursor-pointer select-none">
            <input type="checkbox" data-animated class="accent-[#4d8dff] w-3.5 h-3.5" ${state.animated ? "checked" : ""} />
            Animated only
          </label>
          <div class="relative ml-auto">
            <span class="absolute left-3 top-1/2 -translate-y-1/2 text-faint">${icon("search", 14)}</span>
            <input class="input !w-56 !pl-9" placeholder="Search templates…" value="${state.query}" data-search />
          </div>
        </div>

        <div id="gallery" class="grid sm:grid-cols-2 lg:grid-cols-3 gap-4 pb-4">${galleryHtml()}</div>
      </main>
      ${siteFoot()}`;
  },

  mount: (ctx, root) => {
    liveImageOnerror(root);

    const rerender = (): void => {
      const gallery = root.querySelector("#gallery");
      if (gallery) gallery.innerHTML = galleryHtml();
      liveImageOnerror(root);
      // sync control states
      root.querySelectorAll<HTMLElement>("[data-tag]").forEach((b) => b.setAttribute("data-active", String(b.dataset.tag === state.tag)));
      root.querySelectorAll<HTMLElement>("[data-theme]").forEach((b) => b.setAttribute("data-active", String(b.dataset.theme === state.theme)));
    };

    root.querySelectorAll<HTMLElement>("[data-tag]").forEach((btn) =>
      btn.addEventListener("click", () => {
        state.tag = btn.dataset.tag ?? "all";
        rerender();
      }),
    );
    root.querySelectorAll<HTMLElement>("[data-theme]").forEach((btn) =>
      btn.addEventListener("click", () => {
        state.theme = (btn.dataset.theme as "dark" | "light") ?? "dark";
        rerender();
      }),
    );
    root.querySelector<HTMLInputElement>("[data-animated]")?.addEventListener("change", (e) => {
      state.animated = (e.target as HTMLInputElement).checked;
      rerender();
    });
    root.querySelector<HTMLInputElement>("[data-search]")?.addEventListener("input", (e) => {
      state.query = (e.target as HTMLInputElement).value;
      rerender();
    });

    // Best-effort live catalog refresh (offline: the static table stands).
    if (session.get().offline) return;
    void listTemplates()
      .then(({ templates: entries }) => {
        state.templates = mergeCatalog(entries);
        rerender();
      })
      .catch(() => undefined);

    void ctx; // (deep-link already applied in render)
  },
};

function mergeCatalog(entries: TemplateEntry[]): TemplateMeta[] {
  return TEMPLATES.map((t) => {
    const live = entries.find((e) => e.id === t.id);
    return live ? { ...t, name: live.name, description: live.description, animations: live.animations, presets: live.presets } : t;
  }).concat(entries.filter((e) => !TEMPLATES.some((t) => t.id === e.id)).map((e) => ({ ...e, tags: ["repo"] })));
}

function galleryHtml(): string {
  const q = state.query.trim().toLowerCase();
  const filtered = state.templates.filter((t) => {
    if (state.tag !== "all" && !t.tags.includes(state.tag)) return false;
    if (state.animated && t.animations.length === 0) return false;
    if (q && !`${t.id} ${t.name} ${t.description}`.toLowerCase().includes(q)) return false;
    return true;
  });
  if (filtered.length === 0) {
    return empty("search", "No template matches", "Loosen the filters or clear the search to see the full gallery.");
  }
  return filtered
    .map((t) => {
      const anim = state.animated && t.animations.length > 0 ? `&animation=${t.animations[0]}` : "";
      const url = `/${t.id === "package-card" ? "npm/typescript" : t.id === "org-card" ? "gh/rust-lang" : "gh/vercel/next.js"}.png?template=${t.id}&theme=${state.theme}${anim}`;
      return `
      <a href="#/templates/${t.id}?theme=${state.theme}" class="card p-2.5 group flex flex-col hover:border-edge-strong transition-colors" title="Open ${t.name} in the playground">
        ${liveImage(url, `${t.name} — ${t.description}`, "w-full", "1200 / 630")}
        <div class="px-1.5 pt-3 pb-1.5">
          <div class="flex items-center justify-between gap-2">
            <p class="font-medium text-[14px] text-ink">${t.name}</p>
            <span class="mono-chip group-hover:border-accent/40 group-hover:text-accent-hi transition-colors">${t.id}</span>
          </div>
          <p class="text-muted text-[12.5px] leading-relaxed mt-1.5 line-clamp-2">${t.description}</p>
          <div class="flex items-center gap-1.5 mt-3">
            ${t.animations.length > 0 ? `<span class="badge badge-accent !py-0.5">${icon("film", 11)} ${t.animations.length}</span>` : ""}
            ${t.presets.map((p) => `<span class="mono-chip !text-[10px]">${p}</span>`).join("")}
          </div>
        </div>
      </a>`;
    })
    .join("");
}
