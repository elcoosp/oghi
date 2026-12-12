/** Hash router: `#/path/with/:params?query=string`.
 *
 * Hash routing keeps the SPA deployable behind any static file server (and
 * directly from `file://`); deep links always work because everything after
 * `#` never reaches the HTTP layer. Views are `{ render, mount }` pairs —
 * `render` returns the HTML string, `mount` binds behavior and returns an
 * optional cleanup that runs before the next view takes over. */

import { store } from "./store";

export interface RouteContext {
  /** Matched path segments remaining after the pattern (rest routes). */
  params: Record<string, string>;
  query: URLSearchParams;
  path: string;
}

export interface View {
  render(ctx: RouteContext): string;
  /** Binds behavior after the HTML is in the DOM; may return a cleanup. */
  mount?(ctx: RouteContext, root: HTMLElement): void | (() => void);
}

interface RouteDef {
  pattern: string;
  view: View | (() => Promise<View>);
  /** Return a path to redirect to, or null to proceed. */
  guard?(): string | null | Promise<string | null>;
}

export interface RouteMatch {
  route: RouteDef;
  params: Record<string, string>;
}

/** Current location as a parsed signal (`{ path, query }`). */
export const location = store<{ path: string; query: URLSearchParams }>({
  path: "/",
  query: new URLSearchParams(),
});

export class Router {
  private routes: RouteDef[] = [];
  private cleanup: (() => void) | void = undefined;
  private notFound: View | null = null;

  add(pattern: string, view: View | (() => Promise<View>), guard?: RouteDef["guard"]): this {
    this.routes.push({ pattern, view, guard });
    return this;
  }

  fallback(view: View): this {
    this.notFound = view;
    return this;
  }

  /** Resolves the current hash against the route table. */
  private match(path: string): RouteMatch | null {
    const segments = path.split("/").filter(Boolean);
    for (const route of this.routes) {
      const parts = route.pattern.split("/").filter(Boolean);
      const params: Record<string, string> = {};
      let ok = true;
      for (let i = 0; i < parts.length; i++) {
        const part = parts[i]!;
        if (part.startsWith(":")) {
          const seg = segments[i];
          if (seg === undefined) {
            ok = false;
            break;
          }
          params[part.slice(1)] = decodeURIComponent(seg);
        } else if (segments[i] !== part) {
          ok = false;
          break;
        }
      }
      // Exact-length match unless the pattern ends with a splat.
      const splat = parts.at(-1)?.startsWith("*") ?? false;
      if (ok && (splat || segments.length === parts.length)) {
        if (splat) {
          const rest = segments.slice(parts.length - 1).join("/");
          params["*"] = decodeURIComponent(rest);
        }
        return { route: this.routes[this.routes.indexOf(route)]!, params };
      }
    }
    return null;
  }

  /** Navigates (pushes a new history entry). Accepts `/x/y` hash-internal paths. */
  go(path: string): void {
    const target = path.startsWith("#") ? path : `#${path}`;
    if (window.location.hash === target) {
      void this.render();
    } else {
      window.location.hash = target;
    }
  }

  /** Renders the current route into `#app`. */
  async render(): Promise<void> {
    const root = document.getElementById("app");
    if (!root) return;

    const raw = window.location.hash.replace(/^#/, "") || "/";
    const [pathPart, queryPart = ""] = raw.split("?");
    const path = pathPart || "/";
    location.set({ path, query: new URLSearchParams(queryPart) });

    // Legacy links carry a secondary anchor (`#/docs#packs`): match on the
    // bare path so they resolve, and leave the anchor on `ctx.path` for
    // views that read it (docs tabs).
    const matched = this.match(path.split("#")[0] || "/");
    if (this.cleanup) {
      this.cleanup();
      this.cleanup = undefined;
    }

    let view: View | null = matched ? await resolveView(matched.route.view) : this.notFound;
    if (matched?.route.guard) {
      const redirect = await matched.route.guard();
      if (redirect !== null) {
        this.go(redirect);
        return;
      }
    }
    if (!view) {
      view = this.notFound ?? simpleNotFound;
    }

    const params = matched?.params ?? {};
    const ctx: RouteContext = { params, query: location.get().query, path };
    root.innerHTML = `<div class="view">${view.render(ctx)}</div>`;
    window.scrollTo({ top: 0 });
    if (view.mount) {
      this.cleanup = view.mount(ctx, root.firstElementChild as HTMLElement) ?? undefined;
    }
  }

  /** Starts listening; returns the initial render promise. */
  start(): Promise<void> {
    window.addEventListener("hashchange", () => void this.render());
    return this.render();
  }
}

async function resolveView(view: View | (() => Promise<View>)): Promise<View> {
  return typeof view === "function" ? await view() : view;
}

const simpleNotFound: View = {
  render: () => `
    <main class="min-h-[70vh] grid place-items-center px-6">
      <div class="text-center">
        <p class="font-mono text-faint text-sm">404</p>
        <h1 class="text-2xl font-semibold mt-2">This page does not exist</h1>
        <p class="text-muted mt-2 mb-6">The link may be stale — the platform lives under <code class="mono-chip">#/app</code>.</p>
        <a class="btn btn-primary" href="#/">Back home</a>
      </div>
    </main>`,
};

/** Builds an href for a hash route (keeps views framework-free). */
export const href = (path: string): string => `#${path}`;

/** Appends/updates a query param on a hash path. */
export function withQuery(path: string, params: Record<string, string | undefined>): string {
  const [base, existing = ""] = path.split("?");
  const query = new URLSearchParams(existing);
  for (const [key, value] of Object.entries(params)) {
    if (value === undefined || value === "") query.delete(key);
    else query.set(key, value);
  }
  const qs = query.toString();
  return `${base}${qs ? `?${qs}` : ""}`;
}
