/** OKLCH seed-derived identity (ADR-44) — the TypeScript mirror of
 * `oghi-templates/src/palette.rs`. One accent seed (+ optional gradient-end
 * seed) derives the whole card identity; an optional background/text seed
 * re-roots the neutral ramp. The server (Takumi) and this runtime MUST stay
 * in lockstep — `scripts/preview-parity.mjs` pins the values against a
 * fixture dumped from the Rust tests. */

/** OKLCH color. `l` 0..1, `c` chroma, `h` degrees 0..360. */
export interface Oklch {
  l: number;
  c: number;
  h: number;
}

const clamp = (v: number, lo: number, hi: number): number => Math.min(hi, Math.max(lo, v));

function srgbToLinear(channel: number): number {
  const c = channel / 255;
  return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
}

function linearToSrgb(linear: number): number {
  const c = linear <= 0.003_130_8 ? linear * 12.92 : 1.055 * linear ** (1 / 2.4) - 0.055;
  return c * 255;
}

function linearToOklab(r: number, g: number, b: number): [number, number, number] {
  const l = 0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b;
  const m = 0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b;
  const s = 0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_705_5 * b;
  const l_ = Math.cbrt(l);
  const m_ = Math.cbrt(m);
  const s_ = Math.cbrt(s);
  return [
    0.210_454_255_3 * l_ + 0.793_617_785 * m_ - 0.004_072_046_8 * s_,
    1.977_998_495_1 * l_ - 2.428_592_205 * m_ + 0.450_593_709_9 * s_,
    0.025_904_037_1 * l_ + 0.782_771_766_2 * m_ - 0.808_675_766 * s_,
  ];
}

function oklabToLinear(L: number, a: number, b: number): [number, number, number] {
  const l_ = L + 0.396_337_777_4 * a + 0.215_803_757_3 * b;
  const m_ = L - 0.105_561_345_8 * a - 0.063_854_172_8 * b;
  const s_ = L - 0.089_484_177_5 * a - 1.291_485_548 * b;
  const l = l_ * l_ * l_;
  const m = m_ * m_ * m_;
  const s = s_ * s_ * s_;
  return [
    4.076_741_662_1 * l - 3.307_711_591_3 * m + 0.230_969_929_2 * s,
    -1.268_438_004_6 * l + 2.609_757_401_1 * m - 0.341_319_396_5 * s,
    -0.004_196_086_3 * l - 0.703_418_614_7 * m + 1.707_614_701 * s,
  ];
}

const inRange = (v: number): boolean => v >= -0.0001 && v <= 1.0001;

/** Canonical `#rgb/#rgba/#rrggbb/#rrggbbaa` → OKLCH (alpha dropped). */
export function parseHex(hex: string): Oklch | null {
  const raw = hex.trim().replace(/^#/, "").toLowerCase();
  const valid = /^[0-9a-f]+$/.test(raw);
  if (!valid || ![3, 4, 6, 8].includes(raw.length)) return null;
  const rgb = raw.slice(0, raw.length === 3 || raw.length === 4 ? 3 : 6);
  const expand = (s: string): number =>
    s.length === 1 ? Number.parseInt(s, 16) * 17 : Number.parseInt(s, 16);
  const r = expand(rgb.slice(0, 1));
  const g = expand(rgb.slice(1, 2));
  const b = expand(rgb.slice(2, 3));
  if (rgb.length === 6) {
    // Reparse as full pairs for precision.
    const r6 = Number.parseInt(rgb.slice(0, 2), 16);
    const g6 = Number.parseInt(rgb.slice(2, 4), 16);
    const b6 = Number.parseInt(rgb.slice(4, 6), 16);
    const [L, a, bb] = linearToOklab(srgbToLinear(r6), srgbToLinear(g6), srgbToLinear(b6));
    const c = Math.sqrt(a * a + bb * bb);
    let h = (Math.atan2(bb, a) * 180) / Math.PI;
    if (h < 0) h += 360;
    return { l: L, c, h };
  }
  const [L, a, bb] = linearToOklab(srgbToLinear(r), srgbToLinear(g), srgbToLinear(b));
  const c = Math.sqrt(a * a + bb * bb);
  let h = (Math.atan2(bb, a) * 180) / Math.PI;
  if (h < 0) h += 360;
  return { l: L, c, h };
}

/** sRGB emission with gamut mapping: chroma reduced (binary search) until
 * in-gamut — lightness and hue preserved, channels never clipped. */
export function toSrgb(color: Oklch): [number, number, number] {
  const rad = (color.h * Math.PI) / 180;
  const inGamut = (c: number): [number, number, number] | null => {
    const a = c * Math.cos(rad);
    const bb = c * Math.sin(rad);
    const [r, g, b] = oklabToLinear(color.l, a, bb);
    return inRange(r) && inRange(g) && inRange(b) ? [r, g, b] : null;
  };
  let [r, g, b] =
    inGamut(color.c) ??
    (() => {
      let lo = 0;
      let hi = color.c;
      for (let i = 0; i < 18; i++) {
        const mid = (lo + hi) / 2;
        if (inGamut(mid)) lo = mid;
        else hi = mid;
      }
      return inGamut(lo) ?? [color.l, color.l, color.l];
    })();
  if (color.c < 1.0e-4) {
    const lin = clamp(color.l, 0, 1) ** 3;
    r = lin;
    g = lin;
    b = lin;
  }
  const ch = (v: number): number => Math.round(clamp(linearToSrgb(v), 0, 255));
  return [ch(r), ch(g), ch(b)];
}

const hex2 = (v: number): string => v.toString(16).padStart(2, "0");

export function toHex(color: Oklch): string {
  const [r, g, b] = toSrgb(color);
  return `#${hex2(r)}${hex2(g)}${hex2(b)}`;
}

export function toRgba(color: Oklch, alpha: number): string {
  const [r, g, b] = toSrgb(color);
  return `rgba(${r}, ${g}, ${b}, ${alpha.toFixed(3)})`;
}

export const withL = (color: Oklch, l: number): Oklch => ({ ...color, l: clamp(l, 0, 1) });
export const withH = (color: Oklch, h: number): Oklch => ({
  ...color,
  h: ((h % 360) + 360) % 360,
});
export const withC = (color: Oklch, c: number): Oklch => ({ ...color, c: clamp(c, 0, 0.37) });

/** True when the color reads "light" — the on-accent ink switch
 * (calibrated against the seven bundled presets, ADR-33/44). */
export const readsLight = (color: Oklch): boolean => color.l >= 0.7;

/* ------------------------------------------------------------------ seeds */

/** Palette presets expressed as seeds — the mirror of `SeedPreset`. */
interface SeedPreset {
  accent: string;
  accent2: string;
  lightL: number;
  tint: number;
}

export const DEFAULT_PALETTE = "cobalt";

export const PALETTE_NAMES = [
  "cobalt",
  "ember",
  "forest",
  "grape",
  "mono",
  "ocean",
  "rose",
] as const;

const PRESETS: Record<string, SeedPreset> = {
  cobalt: { accent: "#4d8dff", accent2: "#86b6ff", lightL: 0.46, tint: 0 },
  ocean: { accent: "#38bdf8", accent2: "#2dd4bf", lightL: 0.45, tint: 0.5 },
  ember: { accent: "#fb923c", accent2: "#fbbf24", lightL: 0.5, tint: 0.5 },
  forest: { accent: "#10b981", accent2: "#34d399", lightL: 0.47, tint: 0.5 },
  rose: { accent: "#fb7185", accent2: "#fda4af", lightL: 0.47, tint: 0.5 },
  grape: { accent: "#a78bfa", accent2: "#c4b5fd", lightL: 0.47, tint: 0.5 },
  mono: { accent: "#e4e4e7", accent2: "#ffffff", lightL: 0.22, tint: 0 },
};

const NEUTRALS_DARK = [0.183, 0.223, 0.252, 0.3, 0.958];
const NEUTRALS_LIGHT = [0.971, 0.939, 0.991, 1.0, 0.237];
const NEUTRAL_CHROMA = [0.01, 0.01, 0.012, 0.012, 0.006];

/** Brand-shaped input (the merged brand view the templates receive). */
export interface BrandSeeds {
  palette?: string;
  primary?: string;
  accent?: string;
  background?: string;
  text?: string;
}

/** The full derived identity — the mirror of `palette::Identity`. */
export interface Identity {
  palette: string;
  accent: string;
  accent2: string;
  on_accent: string;
  glow: string;
  spot: string;
  beam: string;
  mesh: [string, string, string];
  canvas: string;
  canvas2: string;
  surface: string;
  surface2: string;
  fg: string;
  muted: string;
  subtle: string;
  hairline: string;
  hairline2: string;
  ghost: string;
  sheen: string;
  vignette: string;
}

function resolvedPair(preset: SeedPreset, dark: boolean): [Oklch, Oklch] {
  const seed = parseHex(preset.accent)!;
  const seed2 = parseHex(preset.accent2)!;
  if (dark) return [seed, seed2];
  return [
    withC(withL(seed, preset.lightL), seed.c * 0.92),
    withC(withL(seed2, Math.min(preset.lightL + 0.1, 0.94)), seed2.c * 0.92),
  ];
}

/** Resolves the full identity (throws on unknown palette / bad hex — the
 * same fail-fast contract as the server). */
export function resolveIdentity(
  theme: string,
  brand: BrandSeeds | null | undefined,
): Identity {
  const dark = theme !== "light";
  const name = brand?.palette || DEFAULT_PALETTE;
  const preset = PRESETS[name];
  if (!preset) {
    throw new Error(`invalid palette \`${name}\` — valid: ${PALETTE_NAMES.join(", ")}`);
  }
  const [pairAccent, pairAccent2] = resolvedPair(preset, dark);
  const primary = brand?.primary ? parseHex(brand.primary) : null;
  const secondary = brand?.accent ? parseHex(brand.accent) : null;
  if (brand?.primary && !primary) throw new Error(`invalid hex ${brand.primary}`);
  if (brand?.accent && !secondary) throw new Error(`invalid hex ${brand.accent}`);
  const accent = primary ?? pairAccent;
  const accent2 = secondary ?? pairAccent2;

  const [glowA, spotA, beamA, meshPrimaryA, meshSecondaryA] = dark
    ? [0.4, 0.26, 0.17, 0.34, 0.22]
    : [0.24, 0.1, 0.08, 0.2, 0.14];
  const mesh3 = toRgba({ l: dark ? 1.0 : 0.235, c: 0, h: 0 }, 0.05);

  // Neutral ramp: explicit background seed wins, else the accent hue.
  const bgSeed = brand?.background ? parseHex(brand.background) : null;
  if (brand?.background && !bgSeed) throw new Error(`invalid hex ${brand.background}`);
  const hue = bgSeed ? bgSeed.h : accent.h;
  const tint = bgSeed ? Math.max(preset.tint, 0.5) : preset.tint;
  const targets = dark ? NEUTRALS_DARK : NEUTRALS_LIGHT;
  const ramp: [string, string, string, string, string] = [
    toHex({ l: targets[0]!, c: NEUTRAL_CHROMA[0]! * tint, h: hue }),
    toHex({ l: targets[1]!, c: NEUTRAL_CHROMA[1]! * tint, h: hue }),
    toHex({ l: targets[2]!, c: NEUTRAL_CHROMA[2]! * tint, h: hue }),
    toHex({ l: targets[3]!, c: NEUTRAL_CHROMA[3]! * tint, h: hue }),
    toHex({ l: targets[4]!, c: NEUTRAL_CHROMA[4]! * tint, h: hue }),
  ];
  const canvas = bgSeed ? toHex(bgSeed) : ramp[0];

  const textSeed = brand?.text ? parseHex(brand.text) : null;
  if (brand?.text && !textSeed) throw new Error(`invalid hex ${brand.text}`);
  const fg = textSeed ? toHex(textSeed) : ramp[4];
  const fgColor = parseHex(fg)!;
  const hairlineA = dark ? 0.1 : 0.11;
  const hairline2A = dark ? 0.17 : 0.18;
  const ghostA = dark ? 0.05 : 0.045;
  const sheen = toRgba({ l: 1, c: 0, h: 0 }, dark ? 0.14 : 0.85);
  const vignette = dark
    ? toRgba({ l: 0.06, c: 0.008 * tint, h: hue }, 0.6)
    : toRgba(fgColor, 0.08);

  return {
    palette: name,
    on_accent: readsLight(accent) ? "#0d1117" : "#ffffff",
    glow: toRgba(accent, glowA),
    spot: toRgba(accent, spotA),
    beam: toRgba(accent, beamA),
    mesh: [toRgba(accent, meshPrimaryA), toRgba(accent2, meshSecondaryA), mesh3],
    accent: toHex(accent),
    accent2: toHex(accent2),
    canvas,
    canvas2: ramp[1],
    surface: ramp[2],
    surface2: ramp[3],
    fg,
    muted: toRgba(fgColor, 0.62),
    subtle: toRgba(fgColor, 0.38),
    hairline: toRgba(fgColor, hairlineA),
    hairline2: toRgba(fgColor, hairline2A),
    ghost: toRgba(fgColor, ghostA),
    sheen,
    vignette,
  };
}
