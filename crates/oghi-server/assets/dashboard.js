/* Dashboard interactions — served from /static/dashboard.js.
 *
 * First-party asset compiled into the binary: keys + brand-kit forms
 * bind here instead of inline `onsubmit`/`onclick` attributes, keeping
 * the strict CSP (`script-src 'self'`) intact.
 */

async function createKey(form) {
  const response = await fetch("/v1/keys", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ name: form.name.value }),
  });
  const payload = await response.json();
  document.getElementById("new-key").textContent = response.ok
    ? `Key (copy now, shown once): ${payload.key}`
    : `Error: ${payload.error?.message}`;
}

async function revokeKey(id) {
  await fetch(`/v1/keys/${id}`, { method: "DELETE" });
  location.reload();
}

async function saveBrand(form) {
  const body = Object.fromEntries(new FormData(form).entries());
  for (const key of Object.keys(body)) if (!body[key]) delete body[key];
  const response = await fetch("/v1/brand-kit", {
    method: "PUT",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(body),
  });
  document.getElementById("brand-status").textContent = response.ok
    ? "saved — every new render uses it"
    : "error: " + ((await response.json()).error?.message ?? "unknown");
}

document.addEventListener("DOMContentLoaded", () => {
  for (const form of document.querySelectorAll("form[data-action]")) {
    form.addEventListener("submit", (event) => {
      event.preventDefault();
      if (form.dataset.action === "create-key") void createKey(form);
      if (form.dataset.action === "save-brand") void saveBrand(form);
    });
  }
  for (const button of document.querySelectorAll("button[data-revoke-key]")) {
    button.addEventListener("click", () => void revokeKey(button.dataset.revokeKey));
  }
});
