/** Tiny DOM helpers for the string-rendered views (no framework). */

/** Escapes a value for safe interpolation into HTML. */
export function esc(value: unknown): string {
  const s = String(value);
  return s
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;")
    .replaceAll("'", "&#39;");
}

/** `qs(root, sel)` — typed querySelector. */
export function qs<T extends Element = HTMLElement>(root: ParentNode, sel: string): T | null {
  return root.querySelector<T>(sel);
}

/** `qsa(root, sel)` — typed querySelectorAll as a real array. */
export function qsa<T extends Element = HTMLElement>(root: ParentNode, sel: string): T[] {
  return [...root.querySelectorAll<T>(sel)];
}

/**
 * Event delegation with `data-action` attributes:
 * `on<event>` handlers declared as `data-action="save"` resolve through the
 * provided map. Returns a cleanup function (views unregister on leave).
 */
export function wireActions(
  root: ParentNode,
  actions: Record<string, (target: HTMLElement, event: Event) => void>,
): () => void {
  const handler = (event: Event) => {
    const target = (event.target as HTMLElement | null)?.closest<HTMLElement>("[data-action]");
    if (!target || !root.contains(target)) return;
    const action = target.dataset.action;
    if (action && actions[action]) {
      event.preventDefault();
      actions[action](target, event);
    }
  };
  document.addEventListener("click", handler);
  return () => document.removeEventListener("click", handler);
}

/** Reads all named fields of a form into a plain object. */
export function formValues(form: HTMLFormElement): Record<string, string> {
  const out: Record<string, string> = {};
  for (const el of form.elements) {
    if (el instanceof HTMLInputElement || el instanceof HTMLSelectElement || el instanceof HTMLTextAreaElement) {
      if (el.name) out[el.name] = el.value;
    }
  }
  return out;
}

/** Clipboard write with a toast-friendly boolean result. */
export async function copyText(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    return false;
  }
}

/** Replaces clipboard selection styling for `code` blocks (click to select). */
export function selectAll(el: HTMLElement): void {
  const range = document.createRange();
  range.selectNodeContents(el);
  const selection = window.getSelection();
  selection?.removeAllRanges();
  selection?.addRange(range);
}
