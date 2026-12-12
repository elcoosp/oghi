/** Browser-side source map for the shared template gallery (ADR-45): the
 * raw files live in the Rust crate and are imported verbatim, so the
 * browser evaluates exactly what the server renders. */

const raw = import.meta.glob(
  "../../../crates/oghi-templates/src/templates/**/*",
  { query: "?raw", import: "default", eager: true },
) as Record<string, string>;

/** Strips the glob prefix down to gallery-relative paths
 * (`repo-classic/template.html`, `_shared/macros.html`). */
export const TEMPLATE_SOURCES: Record<string, string> = Object.fromEntries(
  Object.entries(raw).map(([path, source]) => [
    path.replace(/^.*\/templates\//, ""),
    source,
  ]),
);

/** The shared stylesheet sources, injected once by `<OghiCard>`. */
export const SHARED_CSS: string = [
  TEMPLATE_SOURCES["_shared/tokens.css"],
  TEMPLATE_SOURCES["_shared/presets.css"],
]
  .filter(Boolean)
  .join("\n");

/** The Jinja macro library path (the loader resolves imports against it). */
export const MACROS_PATH = "_shared/macros.html";
