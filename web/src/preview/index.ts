/** Lazy entry for the shared-source preview (ADR-45): the runtime (nunjucks
 * + React + the 68 raw template sources) ships as its own chunk and loads
 * on first mount, keeping the marketing/app shell light. */

import type { OghiCardProps } from "./OghiCard";

export type { OghiCardProps };

/** Fire-and-forget mount — resolves the chunk once, then renders. */
export function mountOghiCard(host: HTMLElement, props: OghiCardProps): void {
  void import("./OghiCard").then((mod) => mod.mountOghiCard(host, props));
}
