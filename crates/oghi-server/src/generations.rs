//! Cache generations (v0.10 "pulse" shortlist): the purge primitive behind
//! `POST /v1/cache/purge`. The server never caches rendered bytes — CDNs
//! do, keyed on the strong [`ETag`](crate::routes::images) over the render
//! inputs. Bumping a generation changes every `ETag` in its scope, so the
//! next conditional request revalidates against fresh bytes: a purge
//! without a byte cache to drop.
//!
//! Two scopes exist:
//! - **global** — every render (`scope: "all"`, brand-kit flushes);
//! - **template** — one template id (`scope: "template"`).

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

/// Monotonic generation counters, one global + one per template id.
#[derive(Default)]
pub struct CacheGenerations {
    global: AtomicU64,
    templates: Mutex<HashMap<String, u64>>,
}

impl CacheGenerations {
    /// Empty counters (generation 0).
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Bumps the global generation, returning the new value.
    pub fn bump_global(&self) -> u64 {
        self.global.fetch_add(1, Ordering::Relaxed) + 1
    }

    /// Bumps one template's generation, returning the new value.
    pub fn bump_template(&self, template_id: &str) -> u64 {
        let mut templates = self.templates.lock().expect("generations mutex");
        let entry = templates.entry(template_id.to_owned()).or_insert(0);
        *entry += 1;
        *entry
    }

    /// Current global generation.
    #[must_use]
    pub fn global(&self) -> u64 {
        self.global.load(Ordering::Relaxed)
    }

    /// Current generation of one template (0 when never purged).
    #[must_use]
    pub fn template(&self, template_id: &str) -> u64 {
        self.templates
            .lock()
            .expect("generations mutex")
            .get(template_id)
            .copied()
            .unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// TDD: generations are monotonic per scope and independent across
    /// scopes — a template purge never moves the global counter.
    #[test]
    fn generations_are_monotonic_and_scoped() {
        let gens = CacheGenerations::new();
        assert_eq!(gens.global(), 0);
        assert_eq!(gens.bump_global(), 1);
        assert_eq!(gens.bump_global(), 2);
        assert_eq!(gens.global(), 2);
        assert_eq!(gens.template("repo-pulse"), 0);
        assert_eq!(gens.bump_template("repo-pulse"), 1);
        assert_eq!(gens.bump_template("repo-pulse"), 2);
        assert_eq!(gens.template("repo-classic"), 0, "other template untouched");
        assert_eq!(gens.global(), 2, "template purge does not move global");
    }
}
