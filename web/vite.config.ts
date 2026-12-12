import { defineConfig } from "vite";
import tailwindcss from "@tailwindcss/vite";

// The SPA talks to `oghi-server` on the same origin in production (the
// single binary serves this build from `OGHI_WEB_DIST`). In dev, Vite
// proxies every backend namespace to the local server so sessions,
// images and the JSON API work without CORS.
const backend = process.env.OGHI_DEV_API ?? "http://127.0.0.1:8080";
const proxy = Object.fromEntries(
  [
    "/v1",
    "/auth",
    "/logout",
    "/health",
    "/gh",
    "/npm",
    "/crates",
    "/pypi",
    "/docker",
    "/brew",
    "/vscode",
    "/go",
    "/gems",
    "/nuget",
    "/hex",
    "/packagist",
    "/maven",
    "/deno",
  ].map((prefix) => [prefix, { target: backend, changeOrigin: true }]),
);

export default defineConfig({
  plugins: [tailwindcss()],
  // The app IS the origin: dev at http://localhost:5173/, prod served from
  // the single binary at `/` (root fallback). No mount prefix anywhere.
  base: "/",
  server: {
    port: 5173,
    proxy,
  },
  build: {
    target: "es2022",
    sourcemap: false,
    chunkSizeWarningLimit: 700,
  },
});
