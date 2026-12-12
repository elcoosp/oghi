/** Brand Kit — identity editor over `GET|PUT /v1/brand-kit`. Palette/style/
 * font presets plus field-by-field hex wins; a live thumb proves the kit. */

import { icon } from "../../ui/icons";
import { pageHead, panel, skeleton, liveImage, liveImageOnerror } from "../../ui/kit";
import { toast } from "../../ui/overlay";
import { getBrandKit, putBrandKit, type BrandKit } from "../../lib/api";
import { PALETTES, STYLES, FONTS } from "../../data/catalog";
import type { View } from "../../lib/router";

const FIELDS: { key: keyof BrandKit; label: string; placeholder: string }[] = [
  { key: "primary", label: "Primary", placeholder: "#1f6feb" },
  { key: "accent", label: "Accent", placeholder: "#388bfd" },
  { key: "background", label: "Background", placeholder: "#0d1117" },
  { key: "text", label: "Text", placeholder: "#e6edf3" },
];

export const brand: View = {
  render: () => `
    ${pageHead(
      "Brand Kit",
      "The identity merged into every tier-gated render — presets one click, hex overrides field by field.",
    )}
    <div class="grid lg:grid-cols-[1fr_420px] gap-6 items-start">
      <div id="brand-form">${skeleton(6)}</div>
      ${panel(
        `
        <header class="px-4 py-3 border-b hairline flex items-center justify-between">
          <h2 class="text-[13.5px] font-medium text-ink flex items-center gap-2"><span class="text-accent">${icon("eye", 14)}</span> Kit preview</h2>
          <span class="mono-chip">repo-gradient</span>
        </header>
        <div class="p-4">
          <div id="brand-thumb">${liveImage("/gh/vercel/next.js.png?template=repo-gradient&theme=dark", "Brand Kit preview", "w-full", "1200 / 630")}</div>
          <p class="text-faint text-[12px] mt-3 leading-relaxed">The thumb re-renders with your kit applied (palette, style, font, hex overrides) — exactly what a consumer of your live URL gets.</p>
        </div>`,
      )}
    </div>`,
  mount: (_ctx, root) => {
    liveImageOnerror(root);
    const form = root.querySelector<HTMLElement>("#brand-form")!;
    void getBrandKit()
      .then(({ brand_kit: kit }) => {
        form.innerHTML = formHtml(kit);
        bindForm(root);
      })
      .catch((error) => {
        form.innerHTML = `<p class="text-muted text-sm">${error instanceof Error ? error.message : "could not load the kit"}</p>`;
      });
  },
};

function formHtml(kit: BrandKit): string {
  return `
    ${panel(`
      <header class="px-4 py-3 border-b hairline"><h2 class="text-[13.5px] font-medium text-ink">Presets</h2></header>
      <div class="p-4 space-y-4">
        <div>
          <label class="label">Palette (ADR-33 identity)</label>
          <div class="flex flex-wrap gap-2" data-palette>
            <button class="w-8 h-8 rounded-lg border hairline grid place-items-center ${!kit.palette ? "border-accent" : ""}" data-pick-palette="" title="Default">${icon("close", 12)}</button>
            ${PALETTES.map(
              (p) => `
              <button class="w-8 h-8 rounded-lg border transition-transform hover:scale-105 ${kit.palette === p.id ? "!border-accent ring-2 ring-accent/40" : "border-edge"}" data-pick-palette="${p.id}" title="${p.label}" style="background:linear-gradient(135deg, ${p.accent}, ${p.accent2})"></button>`,
            ).join("")}
          </div>
        </div>
        <div>
          <label class="label">Style (ADR-35 chrome)</label>
          <select class="select" data-kit="style">
            <option value="">Graphite (default)</option>
            ${STYLES.slice(1).map((s) => `<option value="${s.id}" ${kit.style === s.id ? "selected" : ""}>${s.label} — ${s.blurb}</option>`).join("")}
          </select>
        </div>
        <div>
          <label class="label">Font pack (ADR-36 voice)</label>
          <select class="select" data-kit="font">
            <option value="">Geist (default)</option>
            ${FONTS.slice(1).map((f) => `<option value="${f.id}" ${kit.font === f.id ? "selected" : ""}>${f.label} — ${f.blurb}</option>`).join("")}
          </select>
        </div>
      </div>`)}
    ${panel(`
      <header class="px-4 py-3 border-b hairline"><h2 class="text-[13.5px] font-medium text-ink">Custom colors</h2></header>
      <div class="p-4">
        <div class="grid grid-cols-2 gap-3">
          ${FIELDS.map(
            (f) => `
            <div>
              <label class="label">${f.label}</label>
              <input class="input !font-mono !text-[13px]" data-kit="${f.key}" value="${String(kit[f.key] ?? "")}" placeholder="${f.placeholder}" />
            </div>`,
          ).join("")}
        </div>
        <p class="text-[11.5px] text-faint mt-2">Validated eagerly by the server — a bad hex fails here, not at render time.</p>
      </div>`)}
    ${panel(`
      <header class="px-4 py-3 border-b hairline"><h2 class="text-[13.5px] font-medium text-ink">Footer</h2></header>
      <div class="p-4">
        <label class="label">Footer text</label>
        <input class="input" data-kit="footer_text" value="${String(kit.footer_text ?? "")}" placeholder="your org" />
      </div>`)}

    <div class="flex items-center gap-3 mt-4">
      <button class="btn btn-primary" data-save>${icon("check", 14)} Save Brand Kit</button>
      <span class="text-faint text-[12.5px]" data-status></span>
    </div>`;
}

function bindForm(root: HTMLElement): void {
  const kit: BrandKit = {};
  const readKit = (): void => {
    root.querySelectorAll<HTMLInputElement | HTMLSelectElement>("[data-kit]").forEach((el) => {
      const key = (el.dataset.kit ?? "") as keyof BrandKit;
      const value = (el as HTMLInputElement).value.trim();
      kit[key] = value === "" ? undefined : value;
    });
    root.querySelectorAll<HTMLButtonElement>("[data-pick-palette]").forEach((b) => {
      if (b.dataset.pickPalette !== undefined) kit.palette = b.dataset.pickPalette || undefined;
    });
  };

  root.querySelectorAll<HTMLButtonElement>("[data-pick-palette]").forEach((btn) => {
    btn.addEventListener("click", () => {
      root.querySelectorAll<HTMLButtonElement>("[data-pick-palette]").forEach((b) => {
        const active = b.dataset.pickPalette === btn.dataset.pickPalette;
        b.classList.toggle("!border-accent", active);
        b.classList.toggle("ring-2", active && b.dataset.pickPalette !== "");
        b.classList.toggle("ring-accent/40", active && b.dataset.pickPalette !== "");
      });
    });
  });

  root.querySelector("[data-save]")?.addEventListener("click", () => {
    readKit();
    // Drop undefined fields (PUT semantics: only sent fields change).
    const body = Object.fromEntries(Object.entries(kit).filter(([, v]) => v !== undefined));
    const status = root.querySelector<HTMLElement>("[data-status]")!;
    status.textContent = "saving…";
    void putBrandKit(body)
      .then(() => {
        status.textContent = "saved — every new render uses it";
        toast("Brand Kit saved", "success");
        refreshThumb(root, body);
      })
      .catch((error) => {
        status.textContent = "";
        toast(error instanceof Error ? error.message : "save failed", "error", 5200);
      });
  });
}

function refreshThumb(root: HTMLElement, kit: Record<string, string>): void {
  const thumb = root.querySelector<HTMLElement>("#brand-thumb");
  if (!thumb) return;
  const params = new URLSearchParams({ template: "repo-gradient", theme: "dark" });
  if (kit.palette) params.set("palette", kit.palette);
  if (kit.style) params.set("style", kit.style);
  if (kit.font) params.set("font", kit.font);
  if (kit.primary) params.set("accent", kit.primary);
  if (kit.accent) params.set("accent2", kit.accent);
  if (kit.background) params.set("canvas", kit.background);
  if (kit.text) params.set("text", kit.text);
  thumb.innerHTML = liveImage(`/gh/vercel/next.js.png?${params}`, "Brand Kit preview", "w-full", "1200 / 630");
  liveImageOnerror(thumb);
}
