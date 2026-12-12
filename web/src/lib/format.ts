/** Display formatters shared by every view. */

/** `1258291` → `"1.2 MB"` (binary-ish rounding, product convention). */
export function bytes(value: number | null | undefined): string {
  if (value === null || value === undefined) return "—";
  if (value < 1024) return `${value} B`;
  if (value < 1024 * 1024) return `${(value / 1024).toFixed(value < 10 * 1024 ? 1 : 0)} KB`;
  return `${(value / (1024 * 1024)).toFixed(1)} MB`;
}

/** `12000` → `"12k"`; `1250000` → `"1.3M"` (marketing-grade rounding). */
export function compact(value: number): string {
  if (!Number.isFinite(value)) return "—";
  if (Math.abs(value) >= 1_000_000) return `${(value / 1_000_000).toFixed(1).replace(/\.0$/, "")}M`;
  if (Math.abs(value) >= 10_000) return `${Math.round(value / 1_000)}k`;
  if (Math.abs(value) >= 1_000) return `${(value / 1_000).toFixed(1).replace(/\.0$/, "")}k`;
  return String(Math.round(value));
}

/** `1250` → `"1,250"`. */
export function num(value: number): string {
  return new Intl.NumberFormat("en-US").format(value);
}

/** Relative time for history rows (`3m ago`). */
export function ago(input: string | number | null | undefined): string {
  if (input === null || input === undefined || input === "") return "—";
  const then = typeof input === "number" ? input : Date.parse(String(input)) / 1000;
  if (!Number.isFinite(then)) return String(input);
  const delta = Math.max(0, Math.floor(Date.now() / 1000 - then));
  if (delta < 60) return `${delta}s ago`;
  if (delta < 3600) return `${Math.floor(delta / 60)}m ago`;
  if (delta < 86_400) return `${Math.floor(delta / 3600)}h ago`;
  return `${Math.floor(delta / 86_400)}d ago`;
}

/** `windows_reset_in_secs` → `"resets in 12d"`. */
export function resetsIn(secs: number): string {
  const days = Math.floor(secs / 86_400);
  const hours = Math.floor((secs % 86_400) / 3600);
  if (days > 0) return `resets in ${days}d`;
  if (hours > 0) return `resets in ${hours}h`;
  return `resets in ${Math.max(1, Math.floor(secs / 60))}m`;
}

/** Capitalizes the first letter of a registry id or preset name. */
export function titleCase(value: string): string {
  return value.charAt(0).toUpperCase() + value.slice(1);
}

/** Truncates long ids for table cells (`github.com/owner/repo` keeps the tail). */
export function shorten(value: string, max = 42): string {
  return value.length <= max ? value : `${value.slice(0, max - 1)}…`;
}
