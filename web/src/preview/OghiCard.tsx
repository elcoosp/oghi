/** `<OghiCard>` — the React live-preview component (ADR-45).
 *
 * Renders the EXACT template sources the server renders (same HTML, same
 * shared tokens, same OKLCH seed identity, same fonts) as real DOM, so the
 * studio/brand-kit/template-detail previews respond instantly to every
 * control change — including fully offline (demo mode, backend down).
 * CSS animations from `_shared/presets.css` run natively: entrance and loop
 * presets are visible right in the preview, no render server needed.
 *
 * The card is rendered at its natural pixel size and scaled to fit the
 * stage via a transform, so compositions stay pixel-faithful. */

import { createElement, useEffect, useMemo, useRef, useState } from "react";
import { createRoot, type Root } from "react-dom/client";
import { createRuntime, type PreviewContextInput } from "./runtime";
import { TEMPLATE_SOURCES, SHARED_CSS } from "./sources";
// Raw (not a side-effect import): the @font-face URLs must be prefixed with
// the deploy base at runtime. A static `url('/fonts/…')` 404s on every
// non-root base (this SPA lives at `/app/`), so every font pack silently
// fell back to DejaVu and font switches looked like no-ops.
import fontsCss from "./fonts.css?raw";

/* ------------------------------------------------------------- singleton */

let runtimeInstance: ReturnType<typeof createRuntime> | null = null;

function runtime() {
  if (!runtimeInstance) runtimeInstance = createRuntime(TEMPLATE_SOURCES);
  return runtimeInstance;
}

let sharedCssInjected = false;

function injectSharedCss(): void {
  if (sharedCssInjected) return;
  const base = import.meta.env.BASE_URL || "/";
  const style = document.createElement("style");
  style.dataset.oghiShared = "true";
  style.textContent =
    // Base-aware @font-face srcs: `/fonts/x.woff2` → `<base>fonts/x.woff2`.
    fontsCss.replaceAll("url('/fonts/", `url('${base}fonts/`);
  document.head.appendChild(style);
  const tokens = document.createElement("style");
  tokens.dataset.oghiShared = "true";
  tokens.textContent = [
    SHARED_CSS,
    // Viewport-triggered entrance playback: while a card holds, its run-once
    // animation clock is frozen at the first frame (fill-mode both shows the
    // from-state); unholding lets it play from zero in full view.
    ".oghi-preview[data-anim-hold] .oghi-preview-canvas * { animation-play-state: paused !important; }",
  ].join("\n");
  document.head.appendChild(tokens);
  sharedCssInjected = true;
}

/** `tw="flex items-center"` → Tailwind classes (the Takumi attribute is
 * inert in the browser; the same utilities are generated from the template
 * sources via the `@source` directive in styles/app.css). */
function twToClass(html: string): string {
  return html.replace(/(<[a-zA-Z][^>]*?)\stw="([^"]*)"/g, (_match, head: string, tw: string) => {
    if (/class="/.test(head)) {
      return head.replace(/class="([^"]*)"/, `class="$1 ${tw}"`);
    }
    return `${head} class="${tw}"`;
  });
}

/* ---------------------------------------------------------------- props */

export interface OghiCardProps extends Omit<PreviewContextInput, "width" | "height"> {
  width: number;
  height: number;
  /** Fill the parent width, scaling the natural-size card to fit. */
  fit?: boolean;
  className?: string;
  /** Bump to recreate the card DOM — restarts CSS entrance animations
   * (the studio/detail "replay motion" affordance). */
  replayKey?: number;
}

/** Run-once presets the viewer would otherwise miss when a card mounts
 * off-screen (gallery rows, related strips): the animation clock starts at
 * mount and the entrance is over before the card is ever scrolled into
 * view. These hold paused at their first frame until the card actually
 * enters the viewport, then play from zero — motion becomes visible
 * everywhere, not only for whatever happened to be above the fold. */
const RUN_ONCE_ANIMATIONS = new Set([
  "entrance-rise",
  "count-up",
  "versus-slam",
  "chart-grow",
  "progress-fill",
  "ticket-stamp",
  "release-pop",
  "line-draw",
  "digit-flip",
]);

export function OghiCard(props: OghiCardProps) {
  const { width, height, fit = true, className = "", replayKey = 0, ...input } = props;
  const stageRef = useRef<HTMLDivElement>(null);
  const [scale, setScale] = useState(1);
  const [inView, setInView] = useState(false);
  const holdMotion = input.animation != null && RUN_ONCE_ANIMATIONS.has(input.animation);

  const html = useMemo(() => {
    try {
      return twToClass(runtime().render({ ...input, width, height }));
    } catch (error) {
      return `<div class="tk tk-dark" style="width:100%;height:100%;display:flex;align-items:center;justify-content:center;font-family:monospace;color:#f87171;padding:40px;">preview error: ${
        error instanceof Error ? error.message : String(error)
      }</div>`;
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [
    input.template,
    input.theme,
    input.animation,
    input.watermark,
    JSON.stringify(input.project),
    JSON.stringify(input.brand ?? null),
    width,
    height,
  ]);

  useEffect(() => {
    injectSharedCss();
  }, []);

  useEffect(() => {
    if (!fit) return;
    const stage = stageRef.current;
    if (!stage) return;
    const observer = new ResizeObserver(() => {
      setScale(stage.clientWidth / width);
    });
    observer.observe(stage);
    return () => observer.disconnect();
  }, [fit, width]);

  // Viewport-triggered entrance playback (see RUN_ONCE_ANIMATIONS): keep
  // the run-once clock paused until the card is actually seen.
  useEffect(() => {
    if (!holdMotion || inView) return;
    const stage = stageRef.current;
    if (!stage) return;
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting)) {
          setInView(true);
          observer.disconnect();
        }
      },
      { threshold: 0.15 },
    );
    observer.observe(stage);
    return () => observer.disconnect();
  }, [holdMotion, inView]);

  return createElement(
    "div",
    {
      ref: stageRef,
      className: `oghi-preview ${className}`,
      "data-anim-hold": holdMotion && !inView ? "" : undefined,
      style: {
        position: "relative",
        width: "100%",
        aspectRatio: `${width} / ${height}`,
        overflow: "hidden",
      },
    },
    createElement("div", {
      key: replayKey,
      className: "oghi-preview-canvas",
      style: {
        width: `${width}px`,
        height: `${height}px`,
        transform: `scale(${scale})`,
        transformOrigin: "top left",
        position: "absolute",
        inset: 0,
      },
      dangerouslySetInnerHTML: { __html: html },
    }),
  );
}

/* ------------------------------------------------------- mount helpers */

const roots = new WeakMap<HTMLElement, Root>();

function renderInto(host: HTMLElement, content: React.ReactNode): void {
  let root = roots.get(host);
  if (!root) {
    root = createRoot(host);
    roots.set(host, root);
  }
  root.render(content);
}

/** Mounts a React `<OghiCard>` into a host element owned by one of the
 * framework-free views (idempotent per element; updates replace props). */
export function mountOghiCard(host: HTMLElement, props: OghiCardProps): void {
  renderInto(host, createElement(OghiCard, props));
}
