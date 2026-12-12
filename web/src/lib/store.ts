/** Minimal observable store (signals-lite) — the SPA's whole state layer. */

export interface Store<T> {
  get(): T;
  set(value: T): void;
  update(fn: (value: T) => T): void;
  /** Registers a subscriber; returns the unsubscribe function. */
  sub(fn: () => void): () => void;
}

export function store<T>(initial: T): Store<T> {
  let value = initial;
  const subs = new Set<() => void>();
  return {
    get: () => value,
    set(next: T) {
      value = next;
      for (const fn of subs) fn();
    },
    update(fn: (value: T) => T) {
      this.set(fn(value));
    },
    sub(fn: () => void): () => void {
      subs.add(fn);
      return () => {
        subs.delete(fn);
      };
    },
  };
}
