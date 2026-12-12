/** Toast + modal primitives — the only imperative overlays in the SPA. */

import { icon } from "./icons";

/* ------------------------------------------------------------------ toast */

let toastHost: HTMLElement | null = null;

function host(): HTMLElement {
  if (!toastHost) {
    toastHost = document.createElement("div");
    toastHost.className = "fixed z-[90] bottom-5 right-5 flex flex-col gap-2 items-end";
    document.body.append(toastHost);
  }
  return toastHost;
}

const TONE: Record<string, { icon: string; cls: string }> = {
  info: { icon: "spark", cls: "text-accent" },
  success: { icon: "check", cls: "text-mint" },
  warn: { icon: "alert", cls: "text-amber" },
  error: { icon: "alert", cls: "text-rose" },
};

export function toast(message: string, tone: keyof typeof TONE = "info", ms = 3600): void {
  const el = document.createElement("div");
  const t = TONE[tone] ?? TONE.info!;
  el.className =
    "card shadow-pop flex items-center gap-2.5 px-4 py-3 text-sm max-w-[380px] animate-[fade-up_.3s_cubic-bezier(.22,1,.36,1)_both]";
  el.innerHTML = `<span class="${t.cls}">${icon(t.icon, 16)}</span><span class="text-ink">${message}</span>`;
  host().append(el);
  window.setTimeout(() => {
    el.style.transition = "opacity .25s ease, transform .25s ease";
    el.style.opacity = "0";
    el.style.transform = "translateY(6px)";
    window.setTimeout(() => el.remove(), 260);
  }, ms);
}

/* ------------------------------------------------------------------ modal */

export interface ModalHandle {
  close(): void;
}

/** Opens a centered modal; returns a handle plus the dialog element so
 * callers can scope their own queries (no global selectors). */
export function modal(
  title: string,
  bodyHtml: string,
  opts: { width?: string; footer?: string } = {},
): ModalHandle & { el: HTMLElement } {
  const wrap = document.createElement("div");
  wrap.className = "fixed inset-0 z-[80] grid place-items-center p-4";
  wrap.innerHTML = `
    <div class="absolute inset-0 bg-black/65 backdrop-blur-[3px]" data-close></div>
    <div class="relative card shadow-pop w-full ${opts.width ?? "max-w-lg"} max-h-[86vh] flex flex-col animate-[fade-up_.25s_cubic-bezier(.22,1,.36,1)_both]" role="dialog" aria-modal="true" aria-label="${title}">
      <header class="flex items-center justify-between px-5 py-4 border-b hairline">
        <h3 class="font-semibold text-[15px]">${title}</h3>
        <button class="btn btn-sm btn-ghost !px-2" data-close aria-label="Close">${icon("close", 14)}</button>
      </header>
      <div class="px-5 py-4 overflow-y-auto text-sm text-muted">${bodyHtml}</div>
      ${opts.footer ? `<footer class="px-5 py-4 border-t hairline">${opts.footer}</footer>` : ""}
    </div>`;
  const close = (): void => {
    wrap.remove();
    document.removeEventListener("keydown", onKey);
  };
  const onKey = (e: KeyboardEvent): void => {
    if (e.key === "Escape") close();
  };
  wrap.addEventListener("click", (e) => {
    if ((e.target as HTMLElement).closest("[data-close]")) close();
  });
  document.addEventListener("keydown", onKey);
  document.body.append(wrap);
  const dialog = wrap.querySelector<HTMLElement>("[role=dialog]")!;
  return { close, el: dialog };
}

/** Confirm dialog resolving to the user's choice. */
export function confirmDialog(title: string, message: string, confirmLabel = "Confirm"): Promise<boolean> {
  return new Promise((resolve) => {
    const m = modal(title, `<p>${message}</p>`, {
      footer: `<div class="flex justify-end gap-2">
          <button class="btn btn-ghost" data-close>Cancel</button>
          <button class="btn btn-danger" data-confirm>${confirmLabel}</button>
        </div>`,
    });
    m.el.querySelector("[data-confirm]")?.addEventListener("click", () => {
      resolve(true);
      m.close();
    });
    m.el.addEventListener("click", (e) => {
      if ((e.target as HTMLElement).closest("[data-close]")) resolve(false);
    });
  });
}
