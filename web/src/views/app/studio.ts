/** Studio — the creator: source → template → identity → output, with a live
 * preview streamed from the real endpoint (WYSIWYG against the renderer).
 *
 * Preview strategy: GET live URL whenever the path shape allows it (cached,
 * free, quota-free); `go` modules (multi-segment ids) and hard-refreshes go
 * through the anonymous `POST /v1/render/preview`. Signed-in "render &
 * download" uses the metered `POST /v1/render` with an Idempotency-Key. */

import { icon } from "../../ui/icons";
import { codeBlock, wireCopy, empty } from "../../ui/kit";
import { modal, toast } from "../../ui/overlay";
import { track } from "../../lib/analytics";
import { renderDynamic, packManifest, type PackManifest, type PackOutput } from "../../lib/api";
import { session } from "../../lib/session";
import { num } from "../../lib/format";
import {
  TEMPLATES,
  REGISTRIES,
  PALETTES,
  STYLES,
  FONTS,
  ANIMATIONS,
  DIMENSIONS,
  STATIC_FORMATS,
  ANIMATED_FORMATS,
  parseSource,
  buildSource,
} from "../../data/catalog";
import type { RouteContext, View } from "../../lib/router";

interface StudioState {
  kind: string;
  parts: string[];
  template: string;
  theme: "dark" | "light";
  palette: string;
  style: string;
  font: string;
  animation: string;
  preset: string;
  customW: number;
  customH: number;
  format: string;
  accent: string;
  accent2: string;
  canvas: string;
  text: string;
}

const DEFAULTS: StudioState = {
  kind: "gh",
  parts: ["vercel", "next.js"],
  template: "repo-classic",
  theme: "dark",
  palette: "",
  style: "",
  font: "",
  animation: "",
  preset: "og",
  customW: 1200,
  customH: 630,
  format: "png",
  accent: "",
  accent2: "",
  canvas: "",
  text: "",
};

let state: StudioState = { ...DEFAULTS };

/* --------------------------------------------------------------- helpers */

function registryKind(): (typeof REGISTRIES)[number] {
  return REGISTRIES.find((r) => r.id === state.kind) ?? REGISTRIES[0]!;
}

function sourceString(): string {
  return buildSource(state.kind, state.parts.length ? state.parts : [""]);
}

/** The GET live URL — null when the id shape cannot ride the path (`go`). */
function liveUrl(ext: string): string | null {
  const parts = state.parts.filter(Boolean);
  const q = queryFor(ext);
  const kind = state.kind;
  if (kind === "go") return null; // multi-segment module path
  if (parts.length === 2) {
    if (kind === "vscode") return `/${kind}/${parts.join(".")}.${ext}?${q}`;
    return `/${kind}/${parts[0]}/${parts[1]}.${ext}?${q}`;
  }
  if (parts.length === 1) return `/${kind}/${parts[0]}.${ext}?${q}`;
  return null;
}

function queryFor(ext: string): string {
  const params = new URLSearchParams();
  params.set("template", state.template);
  params.set("theme", state.theme);
  if (state.palette) params.set("palette", state.palette);
  if (state.style) params.set("style", state.style);
  if (state.font) params.set("font", state.font);
  if (ext === "webp" && state.animation) {
    params.set("animation", state.animation); // webp + animation → animated webp
  }
  const [w, h] = effectiveDimensions();
  if (state.preset === "custom" || !DIMENSIONS.some((d) => d.id === state.preset)) {
    params.set("w", String(w));
    params.set("h", String(h));
  } else if (state.preset !== "og") {
    params.set("w", String(w));
    params.set("h", String(h));
  }
  for (const [key, value] of [
    ["accent", state.accent],
    ["accent2", state.accent2],
    ["canvas", state.canvas],
    ["text", state.text],
  ] as const) {
    if (value) params.set(key, value);
  }
  return params.toString();
}

function effectiveDimensions(): [number, number] {
  if (state.preset === "custom") return [state.customW, state.customH];
  const dim = DIMENSIONS.find((d) => d.id === state.preset) ?? DIMENSIONS[0]!;
  return [dim.w, dim.h];
}

function isAnimated(): boolean {
  return ANIMATED_FORMATS.some((f) => f === state.format);
}

/** Absolute URL for embed snippets (uses the current origin). */
function absoluteUrl(ext = state.format): string {
  const rel = liveUrl(ext);
  return rel ? `${window.location.origin}${rel}` : `${window.location.origin}/v1/render`;
}

/* ------------------------------------------------------------------ view */

export const studio: View = {
  render: (ctx) => {
    hydrateFromQuery(ctx);
    return `
      ${studioHead()}
      <div class="grid xl:grid-cols-[400px_1fr] gap-6 items-start" data-studio>
        ${controlsHtml()}
        ${previewHtml()}
      </div>`;
  },

  mount: (_ctx, root) => {
    wireCopy(root);
    bindControls(root);
    void refreshPreview(root);
  },
};

function hydrateFromQuery(ctx: RouteContext): void {
  const q = ctx.query;
  const pick = <K extends keyof StudioState>(key: K): void => {
    const value = q.get(key as string);
    if (value !== null && value !== undefined && value !== "") {
      (state as unknown as Record<string, unknown>)[key as string] = value;
    }
  };
  if (q.get("source")) {
    const parsed = parseSource(q.get("source")!);
    if (parsed) {
      state.kind = parsed.kind;
      state.parts = parsed.parts;
    }
  }
  (["template", "theme", "palette", "style", "font", "animation", "preset", "format"] as const).forEach((k) => pick(k));
  state.theme = state.theme === "light" ? "light" : "dark";
  if (!TEMPLATES.some((t) => t.id === state.template)) state.template = "repo-classic";
  if (!REGISTRIES.some((r) => r.id === state.kind)) {
    state.kind = "gh";
    state.parts = ["vercel", "next.js"];
  }
  const w = Number(q.get("w"));
  const h = Number(q.get("h"));
  if (Number.isFinite(w) && w >= 10 && w <= 4096) state.customW = w;
  if (Number.isFinite(h) && h >= 10 && h <= 4096) state.customH = h;
}

function studioHead(): string {
  return `
    <header class="flex flex-wrap items-end justify-between gap-4 mb-6">
      <div>
        <h1 class="text-[22px] font-semibold tracking-[-0.01em]">Studio</h1>
        <p class="text-muted text-sm mt-1">Compose against the real renderer — the preview is the product.</p>
      </div>
      <div class="flex items-center gap-2" data-actions></div>
    </header>`;
}

/* ------------------------------------------------------------- controls */

function controlsHtml(): string {
  const kind = registryKind();
  return `
    <div class="space-y-5">
      ${panelInner("Source", "globe", `
        <div class="grid grid-cols-2 gap-3">
          <div>
            <label class="label">Registry</label>
            <select class="select" data-set="kind">
              ${REGISTRIES.map((r) => `<option value="${r.id}" ${r.id === state.kind ? "selected" : ""}>${r.label}</option>`).join("")}
            </select>
          </div>
          <div>
            <label class="label">Or paste a source</label>
            <input class="input" data-parse placeholder="${kind.example}" />
          </div>
        </div>
        <div class="grid grid-cols-${Math.min(2, Math.max(1, kind.parts.length))} gap-3 mt-3">
          ${kind.parts
            .map(
              (p, i) => `
              <div>
                <label class="label">${p.label}</label>
                <input class="input" data-part="${i}" value="${state.parts[i] ?? ""}" placeholder="${p.placeholder}" />
              </div>`,
            )
            .join("")}
        </div>
        <p class="mono-chip mt-3 inline-block">${sourceString()}</p>`)}

      ${panelInner("Template", "layers", `
        <div class="grid grid-cols-2 gap-2 max-h-[240px] overflow-y-auto pr-1" data-templates>
          ${TEMPLATES.map(
            (t) => `
            <button class="text-left p-2.5 rounded-lg border transition-colors ${t.id === state.template ? "border-accent/55 bg-accent/10" : "border-edge hover:border-edge-strong"}" data-template="${t.id}" title="${t.description}">
              <span class="block text-[12.5px] font-medium text-ink truncate">${t.name}</span>
              <span class="block text-[11px] text-faint truncate mt-0.5">${t.animations.length > 0 ? t.animations[0] : "static"}</span>
            </button>`,
          )
          .join("")}
        </div>`)}

      ${panelInner("Identity", "palette", `
        <div class="grid grid-cols-3 gap-3">
          <div>
            <label class="label">Palette</label>
            <select class="select" data-set="palette">
              <option value="">Default</option>
              ${PALETTES.map((p) => `<option value="${p.id}" ${p.id === state.palette ? "selected" : ""}>${p.label}</option>`).join("")}
            </select>
          </div>
          <div>
            <label class="label">Style</label>
            <select class="select" data-set="style">
              <option value="">Graphite</option>
              ${STYLES.slice(1).map((s) => `<option value="${s.id}" ${s.id === state.style ? "selected" : ""}>${s.label}</option>`).join("")}
            </select>
          </div>
          <div>
            <label class="label">Font pack</label>
            <select class="select" data-set="font">
              <option value="">Geist</option>
              ${FONTS.slice(1).map((f) => `<option value="${f.id}" ${f.id === state.font ? "selected" : ""}>${f.label}</option>`).join("")}
            </select>
          </div>
        </div>`)}

      ${panelInner("Output", "image", `
        <div class="grid grid-cols-2 gap-3">
          <div>
            <label class="label">Dimensions</label>
            <select class="select" data-set="preset">
              ${DIMENSIONS.map((d) => `<option value="${d.id}" ${d.id === state.preset ? "selected" : ""}>${d.label} · ${d.w}×${d.h}</option>`).join("")}
              <option value="custom" ${state.preset === "custom" ? "selected" : ""}>Custom…</option>
            </select>
          </div>
          <div>
            <label class="label">Format</label>
            <select class="select" data-set="format">
              ${isAnimated()
                ? ""
                : STATIC_FORMATS.map((f) => `<option value="${f}" ${f === state.format ? "selected" : ""}>${f.toUpperCase()}</option>`).join("")}
              ${isAnimated()
                ? ANIMATED_FORMATS.map((f) => `<option value="${f}" ${f === state.format ? "selected" : ""}>${f.toUpperCase()} · animated</option>`).join("")
                : `<option value="webp" ${state.format === "webp" ? "selected" : ""}>WEBP · animated</option>`}
            </select>
          </div>
        </div>
        ${state.preset === "custom"
          ? `<div class="grid grid-cols-2 gap-3 mt-3">
              <div><label class="label">Width</label><input class="input" type="number" min="10" max="4096" data-set-num="customW" value="${state.customW}" /></div>
              <div><label class="label">Height</label><input class="input" type="number" min="10" max="4096" data-set-num="customH" value="${state.customH}" /></div>
            </div>`
          : ""}
        ${isAnimated()
          ? `<div class="mt-3">
              <label class="label">Animation</label>
              <select class="select" data-set="animation">
                ${ANIMATIONS.map((a) => `<option value="${a.id}" ${a.id === state.animation ? "selected" : ""}>${a.label}</option>`).join("")}
              </select>
              <p class="text-[11.5px] text-faint mt-1.5">Tier-gated server-side — Free carries entrance-rise + count-up.</p>
            </div>`
          : ""}`)}

      ${panelInner("Color overrides", "brush", `
        <div class="grid grid-cols-4 gap-2">
          ${([
            ["accent", "Accent"],
            ["accent2", "Accent 2"],
            ["canvas", "Canvas"],
            ["text", "Text"],
          ] as const).map(
            ([key, label]) => `
            <div>
              <label class="label">${label}</label>
              <input class="input !px-2 !font-mono !text-[12px]" data-set="${key}" value="${state[key]}" placeholder="#hex" />
            </div>`,
          ).join("")}
        </div>
        <p class="text-[11.5px] text-faint mt-2">Wins over the palette preset, field by field.</p>`)}
    </div>`;
}

function panelInner(title: string, iconName: string, body: string): string {
  return `
    <section class="card">
      <header class="flex items-center gap-2 px-4 py-3 border-b hairline">
        <span class="text-accent">${icon(iconName, 14)}</span>
        <h2 class="text-[13.5px] font-medium text-ink">${title}</h2>
      </header>
      <div class="p-4">${body}</div>
    </section>`;
}

/* -------------------------------------------------------------- preview */

function previewHtml(): string {
  const [w, h] = effectiveDimensions();
  return `
    <div class="space-y-5 xl:sticky xl:top-6">
      <section class="card">
        <header class="flex items-center justify-between px-4 py-3 border-b hairline">
          <div class="flex items-center gap-2">
            <span class="text-accent">${icon("eye", 14)}</span>
            <h2 class="text-[13.5px] font-medium text-ink">Live preview</h2>
          </div>
          <div class="flex items-center gap-2">
            <div class="seg" data-seg="theme">
              <button data-theme-btn="dark" data-active="${state.theme === "dark"}">Dark</button>
              <button data-theme-btn="light" data-active="${state.theme === "light"}">Light</button>
            </div>
            <button class="btn btn-sm btn-ghost !px-2.5" data-refresh title="Hard refresh (bypasses the CDN)">${icon("refresh", 13)}</button>
          </div>
        </header>
        <div class="p-4">
          <div id="preview-stage" class="rounded-xl overflow-hidden border hairline bg-canvas" style="aspect-ratio:${w} / ${h}">
            <div class="skeleton w-full h-full"></div>
          </div>
          <div class="flex flex-wrap items-center gap-2 mt-3">
            <span class="mono-chip">${w}×${h}</span>
            <span class="mono-chip">${isAnimated() ? `animated · ${state.format}` : state.format.toUpperCase()}</span>
            ${state.animation && isAnimated() ? `<span class="mono-chip">${state.animation}</span>` : ""}
            ${session.get().me?.features.watermark ? `<span class="badge badge-amber !py-0.5">watermarked (free tier)</span>` : ""}
          </div>
        </div>
      </section>

      <section class="card" data-actions-panel>
        <header class="px-4 py-3 border-b hairline flex items-center justify-between">
          <h2 class="text-[13.5px] font-medium text-ink flex items-center gap-2"><span class="text-accent">${icon("download", 14)}</span> Render &amp; ship</h2>
          <button class="btn btn-sm btn-ghost" data-pack>${icon("box", 13)} Asset-pack plan</button>
        </header>
        <div class="p-4 space-y-4">
          <div class="flex flex-wrap gap-2" data-render-actions></div>
          <div>
            <label class="label">Live URL</label>
            ${codeBlock(absoluteUrl(), "", "bash")}
          </div>
          <div>
            <label class="label">og:image snippet</label>
            ${codeBlock(`<meta property="og:image" content="${absoluteUrl()}">`, "", "html")}
          </div>
        </div>
      </section>
    </div>`;
}

/* -------------------------------------------------------------- behavior */

let previewTimer: number | undefined;
let previewBlob: string | null = null;

async function refreshPreview(root: HTMLElement, bust = false): Promise<void> {
  const stage = root.querySelector<HTMLElement>("#preview-stage");
  if (!stage) return;
  const [w, h] = effectiveDimensions();
  stage.style.aspectRatio = `${w} / ${h}`;

  const url = liveUrl(state.format);
  if (url) {
    if (previewBlob) {
      URL.revokeObjectURL(previewBlob);
      previewBlob = null;
    }
    const img = document.createElement("img");
    img.alt = "render preview";
    img.className = "w-full h-full object-cover";
    img.src = bust ? `${url}&_=${Date.now()}` : url;
    img.onerror = () => showPreviewFallback(stage);
    stage.replaceChildren(img);
    renderActions(root, true);
    return;
  }

  // `go` (or any unbuildable path): anonymous preview endpoint → blob.
  renderActions(root, false);
  try {
    const response = await fetch("/v1/render/preview", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ source: sourceString(), spec: specFor() }),
    });
    if (!response.ok) throw new Error(`${response.status}`);
    const blob = await response.blob();
    if (previewBlob) URL.revokeObjectURL(previewBlob);
    previewBlob = URL.createObjectURL(blob);
    const img = document.createElement("img");
    img.alt = "render preview";
    img.className = "w-full h-full object-cover";
    img.src = previewBlob;
    stage.replaceChildren(img);
  } catch {
    showPreviewFallback(stage);
  }
}

function showPreviewFallback(stage: HTMLElement): void {
  stage.innerHTML = `
    <div class="w-full h-full grid place-items-center grid-bg">
      <div class="text-center px-6">
        <div class="w-9 h-9 mx-auto rounded-lg bg-raised border hairline grid place-items-center text-faint mb-2">${icon("image", 17)}</div>
        <p class="text-[12.5px] text-faint">the renderer is unreachable — is oghi-server running?</p>
      </div>
    </div>`;
}

/** Spec for POST bodies (mirrors openapi RenderSpec). Animated outputs ride
 * the GET live URL (extension IS the format); the metered POST renders the
 * static default, so `format`/`animation` are deliberately omitted here —
 * `RenderSpec::validate` rejects animations on static output. */
function specFor(): Record<string, unknown> {
  const [w, h] = effectiveDimensions();
  const overrides: Record<string, string> = {};
  if (state.palette) overrides["palette"] = state.palette;
  if (state.style) overrides["style"] = state.style;
  if (state.font) overrides["font"] = state.font;
  if (state.accent) overrides["accent"] = state.accent;
  if (state.accent2) overrides["accent2"] = state.accent2;
  if (state.canvas) overrides["canvas"] = state.canvas;
  if (state.text) overrides["text"] = state.text;
  return {
    template_id: state.template,
    theme: state.theme,
    preset: state.preset === "custom" ? null : state.preset,
    custom_dimensions: state.preset === "custom" ? [w, h] : null,
    ...(Object.keys(overrides).length ? { palette_overrides: overrides } : {}),
  };
}

function renderActions(root: HTMLElement, urlDownloadable: boolean): void {
  const slot = root.querySelector<HTMLElement>("[data-render-actions]");
  if (!slot) return;
  const me = session.get().me;
  slot.innerHTML = `
    ${
      me
        ? `<button class="btn btn-primary btn-sm" data-render-api>${icon("download", 14)} Render via API</button>
           <span class="text-faint text-[12px] self-center">1 of ${me.features.dynamic_renders_per_month === null ? "∞" : num(me.features.dynamic_renders_per_month)} monthly renders</span>`
        : `<a class="btn btn-primary btn-sm" href="#/login?next=${encodeURIComponent("/app/studio")}">${icon("zap", 14)} Sign in to render</a>
           ${urlDownloadable ? `<a class="btn btn-ghost btn-sm" href="${liveUrl(state.format)}" target="_blank" rel="noopener">Open live URL ${icon("external", 12)}</a>` : ""}
           <span class="text-faint text-[12px] self-center">signed-out renders are watermarked</span>`
    }`;
  slot.querySelector("[data-render-api]")?.addEventListener("click", () => void renderViaApi());
}

async function renderViaApi(): Promise<void> {
  const btn = document.querySelector<HTMLButtonElement>("[data-render-api]");
  if (btn) {
    btn.disabled = true;
    btn.innerHTML = `${icon("refresh", 14)} Rendering…`;
  }
  try {
    const url = liveUrl(state.format);
    let blob: Blob;
    let name: string;
    if (url) {
      // The live URL with the session cookie: clean renders for paid tiers,
      // watermarked for Free — the same contract as any consumer.
      const response = await fetch(url, { credentials: "same-origin" });
      if (!response.ok) throw new Error(`${response.status} ${response.statusText}`);
      blob = await response.blob();
      name = `${state.parts.join("-") || "render"}-${state.template}-${state.theme}.${state.format}`;
    } else {
      const response = await renderDynamic({ source: sourceString(), spec: specFor() }, crypto.randomUUID());
      blob = await response.blob();
      name = `${state.parts.join("-") || "render"}-${state.template}-${state.theme}.png`;
    }
    const url2 = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url2;
    a.download = name;
    a.click();
    URL.revokeObjectURL(url2);
    track("studio_render", {
      template: state.template,
      format: state.format,
      via: url ? "live_url" : "api",
    });
    toast("Rendered and downloaded", "success");
  } catch (error) {
    const message = error instanceof Error ? error.message : "render failed";
    toast(message, "error", 5200);
  } finally {
    if (btn) {
      btn.disabled = false;
      btn.innerHTML = `${icon("download", 14)} Render via API`;
    }
  }
}

function bindControls(root: HTMLElement): void {
  const schedule = (): void => {
    window.clearTimeout(previewTimer);
    previewTimer = window.setTimeout(() => void refreshPreview(root), 350);
  };

  // selects / color overrides
  root.querySelectorAll<HTMLSelectElement | HTMLInputElement>("select[data-set], input[data-set]").forEach((el) => {
    el.addEventListener("change", () => {
      const key = el.dataset.set as keyof StudioState;
      (state as unknown as Record<string, unknown>)[key] = el.value;
      if (key === "format" || key === "preset") {
        // Re-render the whole control column (format select switches modes).
        const container = root.querySelector("[data-studio]");
        if (container) {
          const scroll = window.scrollY;
          container.innerHTML = `${controlsHtml()}${previewHtml()}`;
          window.scrollTo({ top: scroll });
          bindControls(root);
          wireCopy(root);
        }
      }
      schedule();
    });
  });

  // numeric custom dims
  root.querySelectorAll<HTMLInputElement>("input[data-set-num]").forEach((el) => {
    el.addEventListener("change", () => {
      const key = el.dataset.setNum as "customW" | "customH";
      const value = Number(el.value);
      if (Number.isFinite(value) && value >= 10 && value <= 4096) {
        state[key] = Math.round(value);
        state.preset = "custom";
        schedule();
      }
    });
  });

  // part inputs
  root.querySelectorAll<HTMLInputElement>("input[data-part]").forEach((el) => {
    el.addEventListener("change", () => {
      const index = Number(el.dataset.part);
      state.parts[index] = el.value.trim();
      schedule();
    });
  });

  // paste-a-source
  root.querySelector<HTMLInputElement>("input[data-parse]")?.addEventListener("change", (e) => {
    const parsed = parseSource((e.target as HTMLInputElement).value);
    if (parsed) {
      state.kind = parsed.kind;
      state.parts = parsed.parts;
      rerenderAll(root);
    } else {
      toast("Parse that as `kind/id` first — e.g. gh/vercel/next.js", "warn");
    }
  });

  // template grid
  root.querySelectorAll<HTMLElement>("[data-template]").forEach((btn) => {
    btn.addEventListener("click", () => {
      state.template = btn.dataset.template ?? state.template;
      root.querySelectorAll<HTMLElement>("[data-template]").forEach((b) => {
        const active = b.dataset.template === state.template;
        b.classList.toggle("border-accent/55", active);
        b.classList.toggle("bg-accent/10", active);
      });
      schedule();
    });
  });

  // theme segment
  root.querySelectorAll<HTMLElement>("[data-theme-btn]").forEach((btn) => {
    btn.addEventListener("click", () => {
      state.theme = (btn.dataset.themeBtn as "dark" | "light") ?? "dark";
      root.querySelectorAll<HTMLElement>("[data-theme-btn]").forEach((b) =>
        b.setAttribute("data-active", String(b.dataset.themeBtn === state.theme)),
      );
      schedule();
    });
  });

  // hard refresh
  root.querySelector("[data-refresh]")?.addEventListener("click", () => void refreshPreview(root, true));

  // asset-pack plan modal
  root.querySelector("[data-pack]")?.addEventListener("click", () => void showPackPlan());
}

/** Full control-column rebuild (after source parses / mode switches). */
function rerenderAll(root: HTMLElement): void {
  const container = root.querySelector("[data-studio]");
  if (!container) return;
  const scroll = window.scrollY;
  container.innerHTML = `${controlsHtml()}${previewHtml()}`;
  window.scrollTo({ top: scroll });
  bindControls(root);
  wireCopy(root);
  void refreshPreview(root);
}

/* ------------------------------------------------------------ pack modal */

async function showPackPlan(): Promise<void> {
  const m = modal("Asset-pack plan", '<div class="skeleton h-24 rounded-lg"></div>', { width: "max-w-2xl" });
  try {
    const manifest = await packManifest(state.kind, state.parts.join("/"));
    m.el.querySelector("div")!.innerHTML = packBody(manifest);
  } catch (error) {
    m.el.querySelector("div")!.innerHTML = empty(
      "box",
      "Pack plan unavailable",
      error instanceof Error ? error.message : "the manifest endpoint did not answer",
    );
  }
}

function packBody(manifest: PackManifest): string {
  const byPreset = new Map<string, PackOutput[]>();
  for (const output of manifest.outputs) {
    const list = byPreset.get(output.preset) ?? [];
    list.push(output);
    byPreset.set(output.preset, list);
  }
  const budgeted = manifest.outputs.filter((o) => o.budget_bytes !== null).length;
  return `
    <div class="flex flex-wrap items-center gap-2 mb-4">
      <span class="mono-chip">${manifest.source}</span>
      <span class="badge">${manifest.outputs.length} outputs</span>
      <span class="badge">${manifest.themes.join(" · ")}</span>
      ${budgeted > 0 ? `<span class="badge badge-mint">${budgeted} with size budgets</span>` : ""}
    </div>
    <div class="space-y-4">
      ${[...byPreset.entries()]
        .map(
          ([preset, outputs]) => `
          <div>
            <p class="text-[12px] uppercase tracking-[0.08em] text-faint font-semibold mb-2">${preset} · ${outputs.length}</p>
            <div class="max-h-44 overflow-y-auto rounded-lg border hairline divide-y divide-white/5">
              ${outputs
                .slice(0, 30)
                .map(
                  (o) => `
                  <div class="flex items-center justify-between gap-3 px-3 py-2">
                    <span class="font-mono text-[11.5px] text-muted truncate">${o.path}</span>
                    <span class="mono-chip !text-[10px] shrink-0">${o.width && o.height ? `${o.width}×${o.height}` : o.format}</span>
                  </div>`,
                )
                .join("")}
              ${outputs.length > 30 ? `<div class="px-3 py-2 text-[11.5px] text-faint">+ ${outputs.length - 30} more…</div>` : ""}
            </div>
          </div>`,
        )
        .join("")}
    </div>
    <p class="text-[12px] text-faint mt-4 leading-relaxed">This is the pure plan (zero rendering). Execute the identical catalog offline with <span class="mono-chip">oghi pack ${manifest.source} --out dist/pack</span> — deterministic names, budgets, manifest and embed snippets included (ADR-37).</p>`;
}
