/** Session state (single source of truth for auth + tier across the SPA). */

import { ApiError, getMe, type Me } from "./api";
import { store } from "./store";

export const session = store<{ me: Me | null; ready: boolean; offline: boolean }>({
  me: null,
  ready: false,
  offline: false,
});

/** Fetches `/v1/me` once at boot (and after login/logout navigations). */
export async function refreshSession(): Promise<Me | null> {
  try {
    const me = await getMe();
    session.set({ me, ready: true, offline: false });
    return me;
  } catch (error) {
    const offline = error instanceof ApiError && error.offline;
    session.set({ me: null, ready: true, offline });
    return null;
  }
}

/** Tier display helpers (mirrors `oghi-billing::Tier`). */
export const TIER_LABEL: Record<Me["tier"], string> = {
  free: "Free",
  maker: "Maker",
  pro: "Pro",
  enterprise: "Enterprise",
};

export const TIER_BADGE: Record<Me["tier"], string> = {
  free: "badge",
  maker: "badge-accent",
  pro: "badge-mint",
  enterprise: "badge",
};

export function isSignedIn(): boolean {
  return session.get().me !== null;
}
