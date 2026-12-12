/** `oghi-server` JSON API client — canonical error envelope, session cookie
 * auth (HttpOnly cookie rides along automatically on same-origin calls).
 *
 * Every handler on the Rust side answers failures as
 * `{ "error": { "code", "message", "hint" } }` (openapi.yaml); this client
 * surfaces that triple verbatim so the UI can show the actionable hint. */

export class ApiError extends Error {
  readonly status: number;
  readonly code: string;
  readonly hint: string;

  constructor(status: number, code: string, message: string, hint = "") {
    super(message);
    this.name = "ApiError";
    this.status = status;
    this.code = code;
    this.hint = hint;
  }

  get offline(): boolean {
    return this.status === 0;
  }
}

async function parseError(response: Response): Promise<ApiError> {
  try {
    const body = (await response.json()) as { error?: { code?: string; message?: string; hint?: string } };
    const err = body?.error ?? {};
    return new ApiError(
      response.status,
      err.code ?? "http_error",
      err.message ?? response.statusText,
      err.hint ?? "",
    );
  } catch {
    return new ApiError(response.status, "http_error", response.statusText || "request failed");
  }
}

/** JSON request returning parsed JSON; throws {@link ApiError} on failure. */
export async function api<T>(path: string, init: RequestInit = {}): Promise<T> {
  let response: Response;
  try {
    response = await fetch(path, {
      credentials: "same-origin",
      headers: { "content-type": "application/json", ...(init.headers ?? {}) },
      ...init,
    });
  } catch {
    throw new ApiError(0, "network_error", "the backend is unreachable", "is oghi-server running?");
  }
  if (!response.ok) throw await parseError(response);
  if (response.status === 204) return undefined as T;
  return (await response.json()) as T;
}

/** Raw response (image downloads, blob bodies). Throws {@link ApiError}. */
export async function apiRaw(path: string, init: RequestInit = {}): Promise<Response> {
  let response: Response;
  try {
    response = await fetch(path, { credentials: "same-origin", ...init });
  } catch {
    throw new ApiError(0, "network_error", "the backend is unreachable", "is oghi-server running?");
  }
  if (!response.ok) throw await parseError(response);
  return response;
}

/* ------------------------------------------------------------------ types */

export interface Features {
  watermark: boolean;
  dynamic_renders_per_month: number | null;
  audit_scans_per_month: number | null;
  max_api_keys: number;
  animation_presets: string[];
  cli_and_action: boolean;
}

export interface Subscription {
  tier?: string;
  status?: string;
  [key: string]: unknown;
}

export interface Me {
  id: string;
  login: string;
  email: string | null;
  avatar_url: string | null;
  tier: "free" | "maker" | "pro" | "enterprise";
  features: Features;
  subscription: Subscription | null;
  lemon_customer_id: number | null;
  /** Present when the deployment configures Lemon Squeezy (ADR 40). */
  checkout?: { maker: string; pro: string } | null;
}

export interface Usage {
  window: string;
  resets_in_secs: number;
  dynamic_renders: { used: number; limit: number | null; remaining: number | null };
  audit_scans: { used: number; limit: number | null; remaining: number | null };
  note: string;
}

export interface TemplateEntry {
  id: string;
  name: string;
  description: string;
  animations: string[];
  presets: string[];
  fonts: string[];
}

export interface RenderRow {
  source: string;
  template_id: string;
  width: number;
  height: number;
  animated: boolean;
  duration_ms: number;
  created_at?: string | number | null;
  [key: string]: unknown;
}

export interface KeyRecord {
  id: string;
  name: string;
  prefix: string;
  last_used_at: string | number | null;
  revoked: boolean;
}

export interface BrandKit {
  primary?: string | null;
  accent?: string | null;
  background?: string | null;
  text?: string | null;
  palette?: string | null;
  style?: string | null;
  font?: string | null;
  logo_url?: string | null;
  footer_text?: string | null;
  corner_style?: string | null;
}

export interface PackOutput {
  preset: string;
  role: string;
  format: string;
  theme: string;
  width: number | null;
  height: number | null;
  scale: number | null;
  path: string;
  url: string;
  content_type: string;
  budget_bytes: number | null;
  status: string;
}

export interface PackManifest {
  manifest_version: number;
  plan: boolean;
  source: string;
  project: string;
  templates: Record<string, string>;
  themes: string[];
  outputs: PackOutput[];
}

/* -------------------------------------------------------------- endpoints */

export const getMe = (): Promise<Me> => api<Me>("/v1/me");

export const getUsage = (): Promise<Usage> => api<Usage>("/v1/usage");

export const listTemplates = (): Promise<{ templates: TemplateEntry[]; count: number }> =>
  api("/v1/templates");

export const listRenders = (limit = 20): Promise<{ renders: RenderRow[] }> =>
  api(`/v1/renders?limit=${encodeURIComponent(limit)}`);

export const listKeys = (): Promise<{ keys: KeyRecord[]; max: number }> => api("/v1/keys");

export const createKey = (name: string): Promise<{ id: string; name: string; prefix: string; key: string }> =>
  api("/v1/keys", { method: "POST", body: JSON.stringify({ name }) });

export const revokeKey = (id: string): Promise<{ revoked: boolean; id: string }> =>
  api(`/v1/keys/${encodeURIComponent(id)}`, { method: "DELETE" });

export const getBrandKit = (): Promise<{ brand_kit: BrandKit }> => api("/v1/brand-kit");

export const putBrandKit = (kit: BrandKit): Promise<{ brand_kit: BrandKit }> =>
  api("/v1/brand-kit", { method: "PUT", body: JSON.stringify(kit) });

/** Dynamic render through the session (`POST /v1/render`) — image bytes. */
export const renderDynamic = (
  body: Record<string, unknown>,
  idempotencyKey: string,
): Promise<Response> =>
  apiRaw("/v1/render", {
    method: "POST",
    headers: { "content-type": "application/json", "Idempotency-Key": idempotencyKey },
    body: JSON.stringify(body),
  });

export const packManifest = (kind: string, id: string): Promise<PackManifest> =>
  api(`/v1/pack/${encodeURIComponent(kind)}/${id}/manifest.json`);

export interface AuditFinding {
  check: string;
  severity?: string;
  message?: string;
  fix?: string;
  [key: string]: unknown;
}

export const auditRepo = (owner: string, repo: string): Promise<Record<string, unknown>> =>
  api(`/v1/audit/${encodeURIComponent(owner)}/${encodeURIComponent(repo)}`);
