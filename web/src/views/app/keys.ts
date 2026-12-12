/** API keys — lifecycle UI over `GET|POST /v1/keys`, `DELETE /v1/keys/:id`.
 * Plaintext is shown exactly once in a dedicated modal (server stores only
 * the hash — the hint is the product). */

import { icon } from "../../ui/icons";
import { pageHead, panel, empty, skeleton } from "../../ui/kit";
import { modal, toast, confirmDialog } from "../../ui/overlay";
import { listKeys, createKey, revokeKey, type KeyRecord } from "../../lib/api";
import { ago } from "../../lib/format";
import type { View } from "../../lib/router";

export const keys: View = {
  render: () => `
    ${pageHead(
      "API keys",
      "Drive renders from CI with one env var. Max 3 active keys per tier; the Free tier has none (live URLs stay public).",
      `<button class="btn btn-primary btn-sm" data-create>${icon("plus", 14)} Create key</button>`,
    )}
    <div id="keys-body">${skeleton(4)}</div>`,
  mount: (_ctx, root) => {
    const body = root.querySelector<HTMLElement>("#keys-body")!;
    const reload = (): void => {
      body.innerHTML = skeleton(4);
      void load(body);
    };
    root.querySelector("[data-create]")?.addEventListener("click", () => void createModal(reload));
    void load(body, reload);
  },
};

async function load(body: HTMLElement, reload?: () => void): Promise<void> {
  try {
    const { keys: rows, max } = await listKeys();
    body.innerHTML = listHtml(rows, max);
    bindList(reload);
  } catch (error) {
    body.innerHTML = panel(
      empty("key", "Keys unavailable", error instanceof Error ? error.message : "try again shortly"),
    );
  }
}

function listHtml(rows: KeyRecord[], max: number): string {
  if (rows.length === 0) {
    return panel(
      empty(
        "key",
        "No keys yet",
        "A key is a bearer token for POST /v1/render — name it after its pipeline and store the plaintext the moment it is shown.",
        `<button class="btn btn-primary btn-sm" data-create2>Create your first key</button>`,
      ),
    );
  }
  const active = rows.filter((r) => !r.revoked).length;
  return `
    ${panel(`
      <div class="overflow-x-auto">
        <table class="tbl">
          <thead><tr><th>Key</th><th>Name</th><th>Status</th><th>Last used</th><th></th></tr></thead>
          <tbody>
            ${rows
              .map(
                (k) => `<tr>
                  <td class="!text-ink font-mono text-[12.5px]">${k.prefix}…</td>
                  <td>${k.name}</td>
                  <td>${k.revoked ? `<span class="badge badge-rose !py-0.5">revoked</span>` : `<span class="badge badge-mint !py-0.5">active</span>`}</td>
                  <td>${ago(k.last_used_at)}</td>
                  <td class="text-right">${k.revoked ? "" : `<button class="btn btn-sm btn-danger" data-revoke="${k.id}" data-name="${k.name}">${icon("trash", 12)} Revoke</button>`}</td>
                </tr>`,
              )
              .join("")}
          </tbody>
        </table>
      </div>`)}
    <p class="text-faint text-[12.5px] mt-3 px-1">${active} / ${max} active keys · revocation is immediate and irreversible</p>`;
}

function bindList(reload?: () => void): void {
  document.querySelectorAll<HTMLButtonElement>("[data-revoke]").forEach((btn) => {
    btn.onclick = async () => {
      const id = btn.dataset.revoke!;
      const name = btn.dataset.name ?? "this key";
      if (!(await confirmDialog("Revoke key", `Revoke <b>${name}</b>? Pipelines using it will start failing with 401 within a request.`, "Revoke"))) return;
      try {
        await revokeKey(id);
        toast("Key revoked", "success");
        reload?.();
      } catch (error) {
        toast(error instanceof Error ? error.message : "revoke failed", "error");
      }
    };
  });
  document.querySelector("[data-create2]")?.addEventListener("click", () => void createModal(reload));
}

async function createModal(reload?: () => void): Promise<void> {
  const m = modal(
    "Create an API key",
    `
      <label class="label">Key name</label>
      <input class="input" data-key-name placeholder="ci-deploy" maxlength="60" />
      <p class="text-[12px] text-faint mt-2">Name keys after their use — <span class="mono-chip">ci</span>, <span class="mono-chip">docs-build</span>, <span class="mono-chip">cron</span>.</p>`,
    {
      footer: `<div class="flex justify-end gap-2">
        <button class="btn btn-ghost" data-close>Cancel</button>
        <button class="btn btn-primary" data-go>Create key</button>
      </div>`,
    },
  );
  const input = m.el.querySelector<HTMLInputElement>("input[data-key-name]")!;
  input.focus();
  const submit = async (): Promise<void> => {
    const name = input.value.trim();
    if (!name) {
      toast("Give the key a name first", "warn");
      return;
    }
    try {
      const created = await createKey(name);
      m.close();
      modal(
        "Store it now — shown once",
        `
        <p class="mb-3">Only a hash is stored server-side. This plaintext will never be shown again.</p>
        <pre class="code !text-[13px] select-all" data-plaintext>${created.key}</pre>
        <p class="text-[12px] text-faint mt-3">Use it: <span class="mono-chip">Authorization: Bearer ogi_live_…</span></p>`,
        {
          footer: `<div class="flex justify-end gap-2">
            <button class="btn btn-ghost" data-copy-key>${icon("copy", 13)} Copy</button>
            <button class="btn btn-primary" data-close>Done</button>
          </div>`,
        },
      );
      document.querySelector("[data-copy-key]")?.addEventListener("click", async () => {
        const text = document.querySelector("[data-plaintext]")?.textContent ?? "";
        await navigator.clipboard.writeText(text);
        toast("Copied — treat it like a password", "success");
      });
      reload?.();
    } catch (error) {
      toast(error instanceof Error ? error.message : "creation failed", "error", 5200);
    }
  };
  m.el.querySelector("[data-go]")?.addEventListener("click", () => void submit());
  input.addEventListener("keydown", (e) => {
    if (e.key === "Enter") void submit();
  });
}
