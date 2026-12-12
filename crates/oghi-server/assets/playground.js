/* Playground interactions — served from /static/playground.js.
 *
 * Kept as a first-party asset (compiled into the binary) so the strict
 * CSP (`script-src 'self'`) holds with zero inline handlers: the form
 * binding happens here instead of `onsubmit="..."` attributes.
 */
document.addEventListener("DOMContentLoaded", () => {
  const form = document.getElementById("form");
  if (!form) return;
  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    const params = new URLSearchParams({
      template: form.template.value,
      theme: form.theme.value,
      palette: form.palette.value,
      style: form.style.value,
      font: form.font.value,
      animation: form.animation.value,
      name: form.name.value,
      description: form.description.value,
    });
    if (!params.get("palette")) params.delete("palette");
    if (!params.get("style")) params.delete("style");
    if (!params.get("font")) params.delete("font");
    history.replaceState(null, "", "/playground?" + params);
    const overrides = {};
    if (form.palette.value) overrides.palette = form.palette.value;
    if (form.style.value) overrides.style = form.style.value;
    if (form.font.value) overrides.font = form.font.value;
    const response = await fetch("/v1/render/preview", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        data: { name: form.name.value, description: form.description.value },
        spec: {
          template_id: form.template.value,
          theme: form.theme.value,
          animation: form.animation.value || null,
          palette_overrides: overrides,
          format: form.animation.value
            ? { kind: "animated", value: "animated_webp" }
            : { kind: "static", value: "png" },
        },
      }),
    });
    const blob = await response.blob();
    document.getElementById("preview").src = URL.createObjectURL(blob);
  });
});
