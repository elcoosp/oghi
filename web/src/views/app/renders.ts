/** Renders — the caller's render history (GET /v1/renders). */

import { icon } from "../../ui/icons";
import { pageHead, panel, empty, skeleton } from "../../ui/kit";
import { listRenders, type RenderRow } from "../../lib/api";
import { ago, shorten } from "../../lib/format";
import type { View } from "../../lib/router";

export const renders: View = {
  render: () => `
    ${pageHead(
      "Renders",
      "Every dynamic render attributed to your account — 90-day retention (SPEC §7).",
      `<a href="#/app/studio" class="btn btn-primary btn-sm">${icon("spark", 14)} New render</a>`,
    )}
    <div id="renders-body">${skeleton(8)}</div>`,
  mount: (_ctx, root) => {
    const body = root.querySelector<HTMLElement>("#renders-body")!;
    void listRenders(50)
      .then(({ renders }) => {
        body.innerHTML = table(renders);
      })
      .catch((err) => {
        body.innerHTML = panel(
          empty("alert", "History unavailable", err instanceof Error ? err.message : "try again shortly"),
        );
      });
  },
};

function table(rows: RenderRow[]): string {
  if (rows.length === 0) {
    return panel(
      empty(
        "clock",
        "Nothing rendered yet",
        "Renders fired through the Studio or the API land here with source, geometry and duration.",
        `<a href="#/app/studio" class="btn btn-primary btn-sm">Open the Studio</a>`,
      ),
    );
  }
  return panel(`
    <div class="overflow-x-auto">
      <table class="tbl">
        <thead><tr>
          <th>Source</th><th>Template</th><th>Geometry</th><th>Kind</th><th>Duration</th><th>When</th>
        </tr></thead>
        <tbody>
          ${rows
            .map(
              (r) => `<tr>
                <td class="!text-ink font-mono text-[12.5px]">${shorten(r.source || "inline data", 44)}</td>
                <td><span class="mono-chip">${r.template_id}</span></td>
                <td>${r.width}×${r.height}</td>
                <td>${r.animated ? `<span class="badge badge-accent !py-0.5">${icon("film", 11)} animated</span>` : `<span class="badge !py-0.5">static</span>`}</td>
                <td>${r.duration_ms} ms</td>
                <td>${ago(r.created_at)}</td>
              </tr>`,
            )
            .join("")}
        </tbody>
      </table>
    </div>`);
}
