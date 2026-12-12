/** The shared-source preview runtime (ADR-45): the SAME template sources
 * the server renders through MiniJinja→Takumi, evaluated in the browser by
 * nunjucks (Jinja-compatible) and mounted as real DOM by the React
 * `<OghiCard>` component. One source, two evaluators, zero re-implementation
 * of the 68 templates.
 *
 * This module is environment-agnostic (no DOM): `createRuntime` takes a
 * source map, so `scripts/preview-parity.mjs` runs the identical runtime in
 * Node against the crates directory. */

import nunjucks from "nunjucks";
import iconTable from "./icons.generated.json";
import {
  DEFAULT_PALETTE,
  PALETTE_NAMES,
  parseHex,
  resolveIdentity,
  type BrandSeeds,
  type Identity,
} from "./oklch";

/** Raw template sources keyed by gallery path (`<id>/template.html`,
 * `_shared/macros.html`, …). */
export type TemplateSources = Record<string, string>;

const STYLE_NAMES = ["graphite", "blueprint", "editorial", "terminal"] as const;

/** Style vars — the exact mirror of `style.rs::style_vars`. */
function styleVars(name: string, theme: string): string {
  const dark = theme !== "light";
  switch (name) {
    case "blueprint": {
      const surface = dark
        ? "--surface: rgba(255, 255, 255, 0.03); --surface-2: rgba(255, 255, 255, 0.06);"
        : "--surface: rgba(255, 255, 255, 0.55); --surface-2: #ffffff;";
      return (
        `--r-sm: 4px; --r-md: 6px; --r-lg: 8px; --r-xl: 10px; ${surface} ` +
        "--shadow-ambient: none; --shadow-panel: none; --shadow-raised: none; " +
        "--glow: transparent; --spot: transparent; --beam: transparent; " +
        "--sheen: transparent; " +
        "--font-sans: 'Geist Mono', 'DejaVu Sans Mono', 'DejaVu Sans', monospace;"
      );
    }
    case "editorial": {
      const surface = dark
        ? "--surface: rgba(255, 255, 255, 0.02); --surface-2: rgba(255, 255, 255, 0.05);"
        : "--surface: rgba(255, 255, 255, 0.4); --surface-2: #ffffff;";
      return (
        `--r-sm: 2px; --r-md: 3px; --r-lg: 4px; --r-xl: 6px; ${surface} ` +
        "--shadow-ambient: none; --shadow-panel: none; --shadow-raised: none; " +
        "--glow: transparent; --spot: transparent; --beam: transparent; " +
        "--sheen: transparent;"
      );
    }
    case "terminal": {
      const surface = dark
        ? "--surface: rgba(255, 255, 255, 0.04); --surface-2: rgba(255, 255, 255, 0.07);"
        : "--surface: rgba(255, 255, 255, 0.5); --surface-2: #ffffff;";
      return (
        `--r-sm: 4px; --r-md: 6px; --r-lg: 8px; --r-xl: 12px; ${surface} ` +
        "--shadow-ambient: none; --shadow-panel: none; --shadow-raised: none; " +
        "--glow: transparent; --spot: transparent; --beam: transparent; " +
        "--sheen: transparent; " +
        "--font-sans: 'Geist Mono', 'DejaVu Sans Mono', 'DejaVu Sans', monospace;"
      );
    }
    default:
      return ""; // graphite: tokens.css is the whole story
  }
}

/** Decor flags per style — mirror of `style.rs::style_flags`. */
function styleFlags(name: string): {
  grid: boolean;
  scanlines: boolean;
  mesh: boolean;
  spotlight: boolean;
  vignette: boolean;
  dots: boolean;
  beam: boolean;
  seam: boolean;
  frame: string;
} {
  switch (name) {
    case "blueprint":
      return { grid: true, scanlines: false, mesh: false, spotlight: false, vignette: false, dots: false, beam: false, seam: false, frame: "dashed" };
    case "editorial":
      return { grid: false, scanlines: false, mesh: false, spotlight: false, vignette: false, dots: false, beam: false, seam: false, frame: "solid" };
    case "terminal":
      return { grid: false, scanlines: true, mesh: false, spotlight: false, vignette: true, dots: false, beam: false, seam: false, frame: "solid" };
    default:
      return { grid: false, scanlines: false, mesh: true, spotlight: true, vignette: true, dots: true, beam: true, seam: true, frame: "solid" };
  }
}

function resolveStyle(name: string | undefined, theme: string) {
  const resolved = name || "graphite";
  if (!STYLE_NAMES.includes(resolved as (typeof STYLE_NAMES)[number])) {
    throw new Error(`invalid style \`${resolved}\` — valid: ${STYLE_NAMES.join(", ")}`);
  }
  return { name: resolved, vars: styleVars(resolved, theme), ...styleFlags(resolved) };
}

/** Font packs — mirror of `typography.rs::font_stack`. */
const FONT_STACKS: Record<string, [string, string]> = {
  geist: ["Geist", "Geist Mono"],
  "geist-mono": ["Geist Mono", "Geist Mono"],
  inter: ["Inter", "JetBrains Mono"],
  "ibm-plex": ["IBM Plex Sans", "IBM Plex Mono"],
  "jetbrains-mono": ["JetBrains Mono", "JetBrains Mono"],
  "space-grotesk": ["Space Grotesk", "Space Mono"],
  manrope: ["Manrope", "JetBrains Mono"],
  sora: ["Sora", "Geist Mono"],
  outfit: ["Outfit", "Space Mono"],
  "dm-sans": ["DM Sans", "Geist Mono"],
  playfair: ["Playfair Display", "JetBrains Mono"],
  lora: ["Lora", "JetBrains Mono"],
};

function resolveFont(name: string | undefined | null): { name: string; vars: string } {
  const trimmed = (name ?? "").trim();
  if (!trimmed) return { name: "geist", vars: "" };
  const stack = FONT_STACKS[trimmed];
  if (stack) {
    if (trimmed === "geist") return { name: trimmed, vars: "" }; // strict no-op
    return {
      name: trimmed,
      vars:
        `--font-sans: '${stack[0]}', 'DejaVu Sans', sans-serif; ` +
        `--font-mono: '${stack[1]}', 'DejaVu Sans Mono', 'DejaVu Sans', monospace;`,
    };
  }
  // Free-form stacks pass through for the sans voice (character-allowlisted
  // upstream — the preview accepts bundled packs and simple stacks).
  if (!/^[A-Za-z0-9 \t\-.,'"]+$/.test(trimmed)) {
    throw new Error(`unsafe font stack \`${trimmed}\``);
  }
  return {
    name: "custom",
    vars: `--font-sans: ${trimmed}, Geist, 'DejaVu Sans', sans-serif;`,
  };
}

/* -------------------------------------------------------------- filters */

/** djb2 over u64 — the exact `filter_monogram_colors` hash. */
function monogramHash(name: string): bigint {
  let hash = 5381n;
  const mask = 0xffff_ffff_ffff_ffffn;
  for (const byte of new TextEncoder().encode(name)) {
    hash = (hash * 33n + BigInt(byte)) & mask;
  }
  return hash;
}

const MONOGRAM_BACKGROUNDS = [
  "#1f6feb", "#8250df", "#bf3989", "#d1242f",
  "#bc4c00", "#1a7f37", "#0969da", "#57606a",
];

/** Device ink anchor — the near-black every avatar gradient shades toward
 * (theme-invariant by design, mirrors `filter_monogram_colors` in Rust). */
const MONOGRAM_INK_ANCHOR = "#0b0e17";

function compactNumber(value: unknown): string {
  const n = typeof value === "number" ? value : Number(value);
  if (!Number.isFinite(n) || !Number.isInteger(n)) return String(value);
  const abs = Math.abs(n);
  if (abs >= 1_000_000) {
    const text = (n / 1_000_000).toFixed(1).replace(/\.0$/, "");
    return `${text}M`;
  }
  if (abs >= 1_000) {
    const text = (n / 1_000).toFixed(1).replace(/\.0$/, "");
    return `${text}K`;
  }
  return String(n);
}

function truncate(value: string, max: number): string {
  const limit = Math.max(1, Math.trunc(max));
  const chars = Array.from(value);
  if (chars.length <= limit) return value;
  if (limit === 1) return chars[0] ?? "";
  return `${chars.slice(0, limit - 1).join("")}…`;
}

function hexChannels(value: string): [number, number, number] | null {
  const parsed = parseHex(value);
  if (!parsed) return null;
  // Re-derive channels through the shared sRGB path for exactness.
  const raw = value.trim().replace(/^#/, "");
  const rgb = raw.length === 3 || raw.length === 4 ? raw.slice(0, 3) : raw.slice(0, 6);
  const expand = (s: string): number =>
    s.length === 1 ? Number.parseInt(s, 16) * 17 : Number.parseInt(s, 16);
  return [expand(rgb.slice(0, 1)), expand(rgb.slice(1, 2)), expand(rgb.slice(2, 3))];
}

function rgbaFilter(value: string, alpha: number): string {
  const channels = hexChannels(value);
  if (!channels) return value;
  const a = Math.min(1, Math.max(0, alpha));
  return `rgba(${channels[0]}, ${channels[1]}, ${channels[2]}, ${a.toFixed(3)})`;
}

function mixFilter(value: string, other: string, ratio: number): string {
  const a = hexChannels(value);
  const b = hexChannels(other);
  if (!a || !b) return value;
  const t = Math.min(1, Math.max(0, ratio));
  const channel = (from: number, to: number): string =>
    hex2(Math.round(from * (1 - t) + to * t));
  return `#${channel(a[0], b[0])}${channel(a[1], b[1])}${channel(a[2], b[2])}`;
}

const hex2 = (v: number): string => v.toString(16).padStart(2, "0");

function onColorFilter(value: string): string {
  const channels = hexChannels(value);
  if (!channels) return "#ffffff";
  const [r, g, b] = channels;
  const luma = (0.299 * r + 0.587 * g + 0.114 * b) / 255;
  return luma > 0.55 ? "#0d1117" : "#ffffff";
}

function monogramColors(name: string): { bg: string; bg2: string; fg: string } {
  const index = Number(monogramHash(name) % BigInt(MONOGRAM_BACKGROUNDS.length));
  const bg = MONOGRAM_BACKGROUNDS[index] ?? MONOGRAM_BACKGROUNDS[0]!;
  return {
    bg,
    bg2: mixFilter(bg, MONOGRAM_INK_ANCHOR, 0.45),
    fg: "#ffffff",
  };
}

function fundingLabel(platform: string): string {
  const table: Record<string, string> = {
    github: "GitHub Sponsors",
    "ko-fi": "Ko-fi",
    kofi: "Ko-fi",
    opencollective: "Open Collective",
    patreon: "Patreon",
    liberapay: "Liberapay",
    tidelift: "Tidelift",
    community_bridge: "Community Bridge",
    issuehunt: "IssueHunt",
    otechie: "Otechie",
    lfx_crowdfunding: "LFX Crowdfunding",
    custom: "Sponsor page",
  };
  if (table[platform]) return table[platform]!;
  if (!platform) return "Sponsor";
  return platform.charAt(0).toUpperCase() + platform.slice(1);
}

/* ---------------------------------------------------------------- icons */

interface IconEntry {
  slug: string;
  hex: string;
  data: string;
  view_box: string;
}

const ICONS = iconTable as IconEntry[];
const CANVAS_DARK_LUMA = 0.049_98;
const CANVAS_LIGHT_LUMA = 0.969_07;
const INK_DARK = "#f3f4f6";
const INK_LIGHT = "#141419";
const MIN_CONTRAST_GAP = 0.3;

function rec601Luma(hex: string): number | null {
  const channels = hexChannels(hex);
  if (!channels) return null;
  const [r, g, b] = channels;
  return (0.299 * r + 0.587 * g + 0.114 * b) / 255;
}

function readableFill(hex: string, dark: boolean): string {
  const l = rec601Luma(hex);
  if (l === null) return dark ? INK_DARK : INK_LIGHT;
  const bg = dark ? CANVAS_DARK_LUMA : CANVAS_LIGHT_LUMA;
  return Math.abs(l - bg) < MIN_CONTRAST_GAP ? (dark ? INK_DARK : INK_LIGHT) : `#${hex}`;
}

/** Mirror of `icons.rs::icon_svg` — same markup, same contrast rule. */
export function iconSvg(name: string, size: number, dark: boolean): string {
  const key = name.trim().toLowerCase();
  const brand = ICONS.find((icon) => icon.slug === key);
  if (!brand || !brand.data) return "";
  const clamped = Math.min(512, Math.max(8, Math.trunc(size)));
  const fill = readableFill(brand.hex, dark);
  const paths = brand.data.replaceAll("<path ", `<path fill="${fill}" `);
  return (
    `<svg width="${clamped}" height="${clamped}" viewBox="${brand.view_box}" ` +
    `fill="${fill}" xmlns="http://www.w3.org/2000/svg" role="img" ` +
    `aria-label="${brand.slug}">${paths}</svg>`
  );
}

/* --------------------------------------------------------------- runtime */

export interface PreviewContextInput {
  template: string;
  theme: "dark" | "light";
  width: number;
  height: number;
  watermark?: boolean;
  animation?: string | null;
  project: Record<string, unknown>;
  brand?: BrandSeeds & Record<string, unknown>;
}

export interface Runtime {
  /** Renders one template to final HTML (throws on unknown template /
   * invalid palette / unsafe stack — mirroring the server contract). */
  render(input: PreviewContextInput): string;
  /** The identity resolver, exposed for UI swatches + parity checks. */
  resolveIdentity(theme: string, brand: BrandSeeds | null | undefined): Identity;
}

class SourceLoader extends nunjucks.Loader {
  private readonly sources: TemplateSources;

  constructor(sources: TemplateSources) {
    super();
    this.sources = sources;
  }

  getSource(name: string): { src: string; path: string; noCache: boolean } {
    const raw = this.sources[name];
    if (raw === undefined) {
      throw new Error(`template not found: ${name}`);
    }
    return { src: prepareSource(raw), path: name, noCache: false };
  }
}

/** Rewrites the few MiniJinja-only syntaxes the gallery uses into nunjucks
 * equivalents, in one pass at load time:
 * 1. Python-style list slices (`entries[:6]`, `rail[1:4]`) → `__slice(...)`;
 * 2. `list + [item]` appends — nunjucks falls through to JS `+` (string
 *    concat!) — rewritten to a real list push;
 * 3. trailing commas in list/dict literals (`[ a, b, ]`) → dropped;
 * 4. `| map(attribute="name")` → `| map("name")` (Jinja2 kwarg form).
 * Dict literals and CSS never match: the slice rule requires digits-only
 * brackets, and the trailing-comma rules were verified byte-neutral on
 * `_shared/tokens.css` + `_shared/presets.css` (see preview-parity.mjs). */
const SLICE_RE = /([A-Za-z_][A-Za-z0-9_.$]*)\[\s*(-?\d*)\s*:\s*(-?\d*)\s*\]/g;
const TRAILING_LIST_RE = /,\s*(\])/g;
const TRAILING_DICT_RE = /,\s*(\})/g;
const MAP_ATTRIBUTE_RE = /\|\s*map\(\s*attribute\s*=\s*(?:"([^"]+)"|'([^']+)')\s*\)/g;
const LIST_APPEND_RE = /([A-Za-z_][A-Za-z0-9_.$]*)\s*\+\s*\[([^\[\]]*)\]/g;

export function prepareSource(src: string): string {
  return src
    .replace(SLICE_RE, (_match, expr: string, a: string, b: string) =>
      `__slice(${expr}, ${a === "" ? "undefined" : a}, ${b === "" ? "undefined" : b})`,
    )
    .replace(LIST_APPEND_RE, (_m, list: string, items: string) => `__list_push(${list}, ${items})`)
    .replace(TRAILING_LIST_RE, "$1")
    .replace(TRAILING_DICT_RE, "$1")
    .replace(MAP_ATTRIBUTE_RE, (_m, dq: string | undefined, sq: string | undefined) =>
      `| map("${dq ?? sq}")`,
    );
}

function buildBrandView(
  brand: (BrandSeeds & Record<string, unknown>) | undefined,
): BrandSeeds & Record<string, unknown> {
  const view: Record<string, unknown> = { ...(brand ?? {}) };
  if (view.palette !== undefined && view.palette !== null && view.palette !== "") {
    if (!PALETTE_NAMES.includes(view.palette as (typeof PALETTE_NAMES)[number])) {
      throw new Error(`invalid palette \`${view.palette}\` — valid: ${PALETTE_NAMES.join(", ")}`);
    }
  }
  if (view.style) {
    resolveStyle(String(view.style), "dark"); // fail-fast validation
  }
  if (view.font) {
    resolveFont(String(view.font)); // fail-fast validation
  }
  for (const key of ["primary", "accent", "background", "text"]) {
    const value = view[key];
    if (typeof value === "string" && value.trim() !== "") {
      if (!parseHex(value)) throw new Error(`invalid hex ${value}`);
      view[key] = `#${value.trim().replace(/^#/, "").toLowerCase()}`;
    }
  }
  return view as BrandSeeds & Record<string, unknown>;
}

/** Builds the preview runtime over a source map (browser: import.meta.glob;
 * Node parity harness: fs reads). */
export function createRuntime(sources: TemplateSources): Runtime {
  const env = new nunjucks.Environment(new SourceLoader(sources), {
    autoescape: false, // MiniJinja parity: templates emit raw HTML
    trimBlocks: false,
    lstripBlocks: false,
  });

  env.addFilter("compact_number", compactNumber);
  env.addFilter("monogram_colors", monogramColors);
  env.addFilter("truncate", truncate);
  env.addFilter("rgba", rgbaFilter);
  env.addFilter("mix", mixFilter);
  env.addFilter("on_color", onColorFilter);
  // nunjucks ships no `map` — register the attribute-projection form the
  // gallery uses (`people | map("name") | list` after the loader rewrite).
  env.addFilter(
    "map",
    (arr: unknown, attribute: string) =>
      Array.isArray(arr) ? arr.map((item) => (item == null ? "" : (item as Record<string, unknown>)[attribute])) : [],
  );
  // Sequence reducers + string helpers the gallery uses (Jinja semantics).
  env.addFilter("max", (arr: unknown) => {
    const values = (Array.isArray(arr) ? arr : []).map(Number).filter(Number.isFinite);
    return values.length === 0 ? undefined : Math.max(...values);
  });
  env.addFilter("min", (arr: unknown) => {
    const values = (Array.isArray(arr) ? arr : []).map(Number).filter(Number.isFinite);
    return values.length === 0 ? undefined : Math.min(...values);
  });
  env.addFilter("split", (value: unknown, sep: string) =>
    value === null || value === undefined ? [] : String(value).split(sep),
  );
  env.addFilter("select", (arr: unknown) =>
    Array.isArray(arr) ? arr.filter(Boolean) : [],
  );
  env.addFilter("format", (template: string, ...args: unknown[]) => {
    let index = 0;
    return String(template).replace(/%(\d*)[ds]/g, (match, width: string) => {
      const value = String(args[index++] ?? "");
      if (match.endsWith("d") && width) {
        return value.padStart(Number(width), "0");
      }
      return value;
    });
  });

  env.addGlobal("identity", (theme: string, brand: unknown) =>
    resolveIdentity(theme, (brand ?? undefined) as BrandSeeds | undefined),
  );
  env.addGlobal("style_ctx", (theme: string, brand: unknown) => {
    const b = (brand ?? {}) as { style?: string };
    return resolveStyle(b.style, theme);
  });
  env.addGlobal("font_ctx", (brand: unknown) => {
    const b = (brand ?? {}) as { font?: string };
    return resolveFont(b.font);
  });
  env.addGlobal("icon_svg", (name: string, size: number, dark: boolean) =>
    iconSvg(name, size, dark),
  );
  env.addGlobal("funding_label", fundingLabel);
  env.addGlobal(
    "__slice",
    (value: unknown[], start: number | undefined, end: number | undefined) =>
      Array.prototype.slice.call(value, start, end),
  );
  env.addGlobal("__list_push", (list: unknown, ...items: unknown[]) => [
    ...(Array.isArray(list) ? list : []),
    ...items,
  ]);

  return {
    render(input: PreviewContextInput): string {
      const name = `${input.template}/template.html`;
      if (sources[name] === undefined) {
        throw new Error(`unknown template \`${input.template}\``);
      }
      const brand = buildBrandView(input.brand);
      const context = {
        project: input.project,
        brand,
        theme: input.theme,
        dark: input.theme === "dark",
        meta: {
          width: input.width,
          height: input.height,
          theme: input.theme,
          watermark: input.watermark ?? false,
          animation: input.animation ?? null,
        },
      };
      return env.render(name, context);
    },
    resolveIdentity,
  };
}

export { DEFAULT_PALETTE };
