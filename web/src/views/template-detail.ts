/** Template detail — the public playground. Anyone can point a template at
 * any source and see it render live, no account required (anonymous renders
 * carry the free-tier watermark by design). "Open in Studio" hands the exact
 * configuration to the signed-in creator — a deliberate click, never a wall. */

import { icon } from "../ui/icons";
import { siteHead, siteFoot } from "./site";
import { codeBlock, liveImage, wireCopy, liveImageOnerror, empty } from "../ui/kit";
import {
  TEMPLATES,
  REGISTRIES,
  PALETTES,
  STYLES,
  FONTS,
  DIMENSIONS,
  parseSource,
} from "../data/catalog";
import type { TemplateMeta } from "../data/catalog";
import type { View } from "../lib/router";

interface PlayState {
  kind: string;
  source: string;
  theme: "dark" | "light";
  palette: string;
  style: string;
  font: string;
  animation: string;
  preset: string;
}

const DEFAULTS: PlayState = {
  kind: "gh",
  source: "gh/vercel/next.js",
  theme: "dark",
  palette: "",
  style: "",
  font: "",
  animation: "",
  preset: "og",
};

let state: PlayState = { ...DEFAULTS };
let template: TemplateMeta | null = null;

/** Default demo source per template family — npm for packages, an org for
 * org cards, GitHub otherwise. */
function defaultSourceFor(t: TemplateMeta): string {
  if (t.tags.includes("package")) return "npm/typescript";
  if (t.tags.includes("org")) return "gh/rust-lang/rust";
  return "gh/vercel/next.js";
}

export const templateDetail: View = {
  render: (ctx) => {
    const meta = TEMPLATES.find((t) => t.id === ctx.params.id);
    template = meta ?? null;
    if (!template) {
      return `
        ${siteHead("#/templates")}
        <main class="max-w-6xl mx-auto px-5 pt-16">
          ${empty(
            "grid",
            "Unknown template",
            "That template id does not exist — browse the gallery for the real list.",
            `<a href="#/templates" class="btn btn-primary">Back to the gallery</a>`,
          )}
        </main>
        ${siteFoot()}`;
    }

    // Deep links: #/templates/repo-gradient?theme=light&palette=ember&source=…
    state = {
      ...DEFAULTS,
      source: defaultSourceFor(template),
      preset: template.presets[0] ?? "og",
      animation: template.animations[0] ?? "",
    };
    const initial = parseSource(state.source);
    if (initial) state.kind = initial.kind; // registry select matches the demo source
    const q = ctx.query;
    const source = q.get("source");
    if (source) {
      const parsed = parseSource(source);
      if (parsed) {
        state.kind = parsed.kind;
        state.source = source;
      }
    }
    const theme = q.get("theme");
    if (theme === "dark" || theme === "light") state.theme = theme;
    for (const key of ["palette", "style", "font", "preset"] as const) {
      const value = q.get(key);
      if (value) (state as unknown as Record<string, string>)[key] = value;
    }
    const anim = q.get("animation");
    if (anim !== null) state.animation = template.animations.includes(anim) ? anim : "";

    return `
      ${siteHead("#/templates")}
      <main class="max-w-6xl mx-auto px-5 pt-10">
        <a href="#/templates" class="text-faint text-[13px] hover:text-ink transition-colors inline-flex items-center gap-1.5"><span class="rotate-90 inline-flex">${icon("chevron", 13)}</span> Template gallery</a>
        <div class="flex flex-wrap items-end justify-between gap-4 mt-4">
          <div>
            <div class="flex items-center gap-2.5">
              <h1 class="text-[30px] font-semibold tracking-[-0.02em]">${template.name}</h1>
              <span class="mono-chip">${template.id}</span>
            </div>
            <p class="text-muted max-w-2xl mt-2 leading-relaxed">${template.description}</p>
          </div>
          <div class="flex items-center gap-2">
            <div class="seg" data-seg-theme>
              <button data-theme="dark" data-active="${state.theme === "dark"}">Dark</button>
              <button data-theme="light" data-active="${state.theme === "light"}">Light</button>
            </div>
            ${template.animations.length > 0 ? `<span class="badge badge-accent">${icon("film", 11)} ${template.animations.length} animations</span>` : `<span class="badge">static composition</span>`}
          </div>
        </div>

        <div class="grid lg:grid-cols-[1fr_360px] gap-6 items-start mt-8">
          <div class="space-y-4 min-w-0">
            <div id="play-preview">${previewHtml()}</div>
            <div id="play-output" class="space-y-3">${outputHtml()}</div>
          </div>
          <aside class="card p-5 space-y-5 lg:sticky lg:top-20">
            <p class="text-[11.5px] uppercase tracking-[0.07em] text-faint font-medium">Try it — no account needed</p>
            <div>
              <label class="label">Registry</label>
              <select class="select" data-kind>
                ${REGISTRIES.map((r) => `<option value="${r.id}" ${r.id === state.kind ? "selected" : ""}>${r.label}</option>`).join("")}
              </select>
            </div>
            <div>
              <label class="label">Source</label>
              <input class="input font-mono !text-[13px]" data-source value="${state.source}" spellcheck="false" />
              <p class="text-rose text-[12px] mt-1.5 hidden" data-source-err></p>
            </div>
            <div>
              <label class="label">Palette</label>
              <div class="flex flex-wrap gap-2" data-palettes>
                <button data-palette="" data-on="${state.palette === ""}" class="w-7 h-7 rounded-lg border hairline grid place-items-center text-[10px] text-faint bg-canvas" title="Template default">auto</button>
                ${PALETTES.map(
                  (p) => `<button data-palette="${p.id}" data-on="${state.palette === p.id}" class="w-7 h-7 rounded-lg border hairline" title="${p.label}" style="background:linear-gradient(135deg, ${p.accent}, ${p.accent2})"></button>`,
                ).join("")}
              </div>
            </div>
            <div>
              <label class="label">Style</label>
              <select class="select" data-style>
                <option value="">Default (graphite)</option>
                ${STYLES.map((s) => `<option value="${s.id}" ${state.style === s.id ? "selected" : ""}>${s.label}</option>`).join("")}
              </select>
            </div>
            <div>
              <label class="label">Font pack</label>
              <select class="select" data-font>
                <option value="">Default (Geist)</option>
                ${FONTS.map((f) => `<option value="${f.id}" ${state.font === f.id ? "selected" : ""}>${f.label}</option>`).join("")}
              </select>
            </div>
            ${template.animations.length > 0
              ? `<div>
                  <label class="label">Animation</label>
                  <select class="select" data-animation>
                    <option value="">None (static)</option>
                    ${template.animations.map((a) => `<option value="${a}" ${state.animation === a ? "selected" : ""}>${a}</option>`).join("")}
                  </select>
                </div>`
              : ""}
            <div>
              <label class="label">Preset</label>
              <select class="select" data-preset>
                ${template.presets.map((p) => {
                  const dim = DIMENSIONS.find((d) => d.id === p);
                  return `<option value="${p}" ${state.preset === p ? "selected" : ""}>${dim ? dim.label : p} — ${dim ? `${dim.w}×${dim.h}` : p}</option>`;
                }).join("")}
              </select>
            </div>
            <div class="pt-1">
              <a href="${studioHref()}" class="btn btn-primary w-full">${icon("spark", 15)} Open in Studio</a>
              <p class="text-faint text-[11.5px] leading-relaxed mt-2.5">Anonymous renders carry the oghi watermark — a paid tier removes it and unlocks every animation.</p>
            </div>
          </aside>
        </div>
      </main>
      ${siteFoot()}`;
  },

  mount: (_ctx, root) => {
    if (!template) return;
    wireCopy(root);
    liveImageOnerror(root);

    const apply = (): void => {
      const kind = root.querySelector<HTMLSelectElement>("[data-kind]")?.value ?? "gh";
      const source = root.querySelector<HTMLInputElement>("[data-source]")?.value ?? "";
      const preset = root.querySelector<HTMLSelectElement>("[data-preset]")?.value ?? template!.presets[0] ?? "og";
      const parsed = parseSource(source);
      const err = root.querySelector("[data-source-err]");
      const known = REGISTRIES.find((r) => r.id === kind);
      if (err) {
        const expected = known ? known.parts.map((p) => p.placeholder).join("/") : "id";
        if (source && !parsed) {
          err.textContent = `Expected ${kind}/${expected}`;
          err.classList.remove("hidden");
        } else {
          err.classList.add("hidden");
        }
      }
      state.kind = kind;
      state.source = parsed ? source : DEFAULTS.source;
      state.preset = preset;
      refresh(root);
    };

    root.querySelector<HTMLSelectElement>("[data-kind]")?.addEventListener("change", (e) => {
      // Swap the source for a valid example of the newly picked registry.
      const example = REGISTRIES.find((r) => r.id === (e.target as HTMLSelectElement).value)?.example;
      const input = root.querySelector<HTMLInputElement>("[data-source]");
      if (input && example) input.value = example;
      apply();
    });
    root.querySelector<HTMLInputElement>("[data-source]")?.addEventListener("change", apply);
    root.querySelectorAll<HTMLElement>("[data-theme]").forEach((btn) =>
      btn.addEventListener("click", () => {
        state.theme = (btn.dataset.theme as "dark" | "light") ?? "dark";
        root.querySelectorAll<HTMLElement>("[data-theme]").forEach((b) => b.setAttribute("data-active", String(b.dataset.theme === state.theme)));
        refresh(root);
      }),
    );
    root.querySelectorAll<HTMLElement>("[data-palette]").forEach((btn) =>
      btn.addEventListener("click", () => {
        state.palette = btn.dataset.palette ?? "";
        root.querySelectorAll<HTMLElement>("[data-palette]").forEach((b) => b.setAttribute("data-on", String(b.dataset.palette === state.palette)));
        refresh(root);
      }),
    );
    for (const key of ["style", "font", "animation"] as const) {
      root.querySelector<HTMLSelectElement>(`[data-${key}]`)?.addEventListener("change", (e) => {
        (state as unknown as Record<string, string>)[key] = (e.target as HTMLSelectElement).value;
        refresh(root);
      });
    }
    root.querySelector<HTMLSelectElement>("[data-preset]")?.addEventListener("change", (e) => {
      state.preset = (e.target as HTMLSelectElement).value;
      refresh(root);
    });
  },
};

/* ---------------------------------------------------------------- helpers */

/** Current query string (identity + geometry), mirroring the URL grammar. */
function playQuery(ext: string): string {
  const params = new URLSearchParams();
  params.set("template", template!.id);
  params.set("theme", state.theme);
  if (state.palette) params.set("palette", state.palette);
  if (state.style) params.set("style", state.style);
  if (state.font) params.set("font", state.font);
  if (ext === "webp" && state.animation) params.set("animation", state.animation);
  const dim = DIMENSIONS.find((d) => d.id === state.preset) ?? DIMENSIONS[0]!;
  if (state.preset !== "og") {
    params.set("w", String(dim.w));
    params.set("h", String(dim.h));
  }
  return params.toString();
}

function parsedSource(): string | null {
  const parsed = parseSource(state.source);
  return parsed ? `${parsed.kind}/${parsed.parts.join("/")}` : null;
}

function previewHtml(): string {
  const source = parsedSource();
  const dim = DIMENSIONS.find((d) => d.id === state.preset) ?? DIMENSIONS[0]!;
  const animated = state.animation !== "";
  const url = source
    ? `/${source}.${animated ? "webp" : "png"}?${playQuery(animated ? "webp" : "png")}`
    : "";
  return `
    <div class="card p-2.5">
      ${
        url
          ? liveImage(url, `${template!.name} live render`, "w-full", `${dim.w} / ${dim.h}`)
          : empty("alert", "Check the source", "The source id does not match the selected registry shape.")
      }
      ${
        animated
          ? `<p class="text-faint text-[11.5px] mt-2.5 flex items-center gap-1.5 px-1">${icon("film", 12)} animated webp — swap the extension to .gif or .apng for README embedding</p>`
          : ""
      }
    </div>`;
}

function outputHtml(): string {
  const source = parsedSource();
  if (!source) return "";
  const rel = `/${source}.${state.animation ? "webp" : "png"}?${playQuery(state.animation ? "webp" : "png")}`;
  const abs = `${window.location.origin}${rel}`;
  const alt = `${template!.name} card for ${source}`;
  return `
    ${codeBlock(abs, "live url", "bash")}
    ${codeBlock(`![${alt}](${abs})`, "markdown", "bash")}`;
}

/** Studio deep link carrying the exact playground configuration. */
function studioHref(): string {
  const params = new URLSearchParams();
  params.set("template", template!.id);
  if (parsedSource()) params.set("source", state.source);
  params.set("theme", state.theme);
  if (state.palette) params.set("palette", state.palette);
  if (state.style) params.set("style", state.style);
  if (state.font) params.set("font", state.font);
  if (state.animation) params.set("animation", state.animation);
  params.set("preset", state.preset);
  return `#/app/studio?${params.toString()}`;
}

/** Re-renders the preview + output columns after a control change. */
function refresh(root: HTMLElement): void {
  const preview = root.querySelector("#play-preview");
  if (preview) preview.innerHTML = previewHtml();
  const output = root.querySelector("#play-output");
  if (output) output.innerHTML = outputHtml();
  liveImageOnerror(root);
  void wireCopy(root);
}
