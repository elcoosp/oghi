/** Preview parity harness (ADR-45): runs the EXACT browser runtime in Node
 * over the crates template directory and renders every bundled template on
 * both themes with the canonical fixture project — plus a palette override,
 * an animation preset and escaped-markup drift detection. Run via:
 *   node scripts/preview-parity.mjs
 * (esbuild-bundles runtime.ts first so import.meta.glob-free code runs raw.)
 *
 * Exit 0 = all 68 templates × 2 themes render + identity parity holds. */

import { execSync } from "node:child_process";
import { mkdirSync, readFileSync, readdirSync, rmSync, statSync } from "node:fs";
import { join, resolve } from "node:path";

const ROOT = resolve(import.meta.dirname, "..");
const CRATES = resolve(ROOT, "../crates/oghi-templates/src/templates");
const TMP = resolve(ROOT, ".parity-tmp");

// 1. Bundle the runtime (browser-only `sources.ts` is NOT part of this path).
mkdirSync(TMP, { recursive: true });
execSync(
  `npx esbuild ${join(ROOT, "src/preview/runtime.ts")} --bundle --platform=node ` +
    `--format=esm --external:nunjucks --outfile=${join(TMP, "runtime.mjs")}`,
  { stdio: "inherit" },
);

// 2. Load sources from disk with gallery-relative keys.
const sources = {};
for (const entry of readdirSync(CRATES)) {
  const dir = join(CRATES, entry);
  if (!statSync(dir).isDirectory()) continue;
  for (const file of readdirSync(dir)) {
    sources[`${entry}/${file}`] = readFileSync(join(dir, file), "utf8");
  }
}

const { createRuntime } = await import(join(TMP, "runtime.mjs"));
const runtime = createRuntime(sources);

// 3. Canonical fixture — dumped from `oghi-core`/`oghi-templates` Rust so the
// browser previews exactly what the server seeds (ADR-45 lockstep).
const bundle = JSON.parse(
  readFileSync(resolve(ROOT, "src/data/web-parity.generated.json"), "utf8"),
);
const project = bundle.project;

const templateIds = Object.keys(sources)
  .filter((key) => key.endsWith("/template.html"))
  .map((key) => key.replace("/template.html", ""))
  .sort();

let failures = 0;
const fail = (message) => {
  failures += 1;
  console.error(`FAIL ${message}`);
};

// 4. Every template × both themes.
for (const id of templateIds) {
  for (const theme of ["dark", "light"]) {
    try {
      const html = runtime.render({
        template: id,
        theme,
        width: 1200,
        height: 630,
        project,
      });
      if (!html.includes(`class="tk tk-`)) fail(`${id}/${theme}: missing tk root`);
      if (!html.includes(`--accent:`)) fail(`${id}/${theme}: identity vars missing`);
      // Escaped markup inside the output is the signature of a runtime
      // semantics drift (e.g. list-append degrading to string concat).
      if (html.includes("&lt;d") || html.includes("&lt;s")) fail(`${id}/${theme}: escaped markup leaked`);
    } catch (error) {
      fail(`${id}/${theme}: ${error.message}`);
    }
  }
}

// 5. Identity knobs flow through.
const themed = runtime.render({
  template: "repo-classic",
  theme: "light",
  width: 1200,
  height: 630,
  project,
  brand: { palette: "ember", primary: "#22d3ee" },
});
if (!themed.includes("#22d3ee")) fail("primary seed missing from output");

// 6. Animation context flows through (styles gated on meta.animation).
const animated = runtime.render({
  template: "repo-classic",
  theme: "dark",
  width: 1200,
  height: 630,
  project,
  animation: "entrance-rise",
});
if (!animated.includes("p-rise")) fail("animation preset styles missing");

// 7. Identity parity against the Rust-resolved fixture (dump_web example):
// the TS OKLCH port must reproduce the server's exact values.
{
  const cases = bundle.identity_cases;
  for (const c of cases) {
    let got;
    try {
      got = runtime.resolveIdentity(c.theme, c.brand);
    } catch (error) {
      fail(`identity ${c.name}: ${error.message}`);
      continue;
    }
    for (const [field, want] of Object.entries(c.expect)) {
      const gotValue = got[field];
      const same =
        typeof want === "object"
          ? JSON.stringify(gotValue) === JSON.stringify(want)
          : gotValue === want;
      if (!same) {
        fail(`identity ${c.name}.${field}: got ${JSON.stringify(gotValue)}, want ${JSON.stringify(want)}`);
      }
    }
  }
  console.log(`identity parity: ${cases.length} cases checked`);
}

console.log(`templates rendered: ${templateIds.length} × 2 themes`);
rmSync(TMP, { recursive: true, force: true });
if (failures > 0) {
  console.error(`PARITY FAILURES: ${failures}`);
  process.exit(1);
}
console.log("PARITY OK");
