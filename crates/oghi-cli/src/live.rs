//! Live registry fetching for the CLI (M2 + M6 multi-registry, SPEC §13).
//!
//! One [`oghi_registry::RegistryGateway`] resolves any source id —
//! `gh/owner/repo`, `npm/pkg`, `crates/name`, `pypi/pkg` — through the
//! cached, single-flight stack (one on-disk [`FileEtagCache`], one flight
//! table) and merges every role into a single [`ProjectData`] for the
//! renderer.
//!
//! Resilience policy (unchanged since M2): a registry failure is fatal
//! **unless** a cached copy exists (the service degrades to
//! [`DataOrigin::StaleFallback`]).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use oghi_core::{CoreError, ProjectData, Result, SourceId};
use oghi_registry::{DataOrigin, FileEtagCache};

/// Freshness window for CLI live fetches: within it, `--live` never touches
/// the network (fast repeated runs, zero quota).
pub const FRESH_TTL_SECS: u64 = 300;

/// Default on-disk cache directory (project-local, greppable, disposable).
#[must_use]
pub fn default_cache_dir() -> PathBuf {
    PathBuf::from("oghi-output/cache")
}

/// Picks the GitHub token: `OGHI_GITHUB_TOKEN` wins over `GITHUB_TOKEN`.
/// Pure helper so precedence is unit-tested without env mutation.
#[must_use]
pub fn resolve_token(oghi: Option<String>, github: Option<String>) -> Option<String> {
    let usable = |value: Option<String>| value.filter(|token| !token.trim().is_empty());
    usable(oghi).or_else(|| usable(github))
}

/// Reads the token from the process environment.
#[must_use]
pub fn token_from_env() -> Option<String> {
    resolve_token(
        std::env::var("OGHI_GITHUB_TOKEN").ok(),
        std::env::var("GITHUB_TOKEN").ok(),
    )
}

/// Short provenance tag for the render log (quota UX, SPEC §6.2).
#[must_use]
pub fn origin_tag(origin: DataOrigin) -> &'static str {
    match origin {
        DataOrigin::Fresh => "fresh",
        DataOrigin::CacheHit => "cache",
        DataOrigin::Revalidated => "304",
        DataOrigin::StaleFallback => "stale",
    }
}

/// Result of one live fetch: merged payload + human-readable provenance.
#[derive(Debug, Clone)]
pub struct LiveFetch {
    /// Merged project data ready for the renderer.
    pub project: ProjectData,
    /// One line per endpoint: `repo: fresh`, `releases: 304`, …
    pub provenance: Vec<String>,
}

impl LiveFetch {
    /// Joins the provenance lines for one-line printing.
    #[must_use]
    pub fn provenance_line(&self) -> String {
        self.provenance.join(" · ")
    }
}

/// One process-wide registry gateway over an on-disk cache — built once per
/// CLI process (render or watch server) and reused.
pub struct LiveRegistry {
    gateway: oghi_registry::RegistryGateway,
}

impl std::fmt::Debug for LiveRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LiveRegistry").finish_non_exhaustive()
    }
}

impl LiveRegistry {
    /// Builds the gateway with a shared cache at `cache_dir`.
    ///
    /// # Errors
    /// Client construction failure (broken TLS backend) — rare and loud.
    pub fn build(cache_dir: &Path) -> Result<Self> {
        let gateway = oghi_registry::RegistryGateway::new(
            token_from_env(),
            Arc::new(FileEtagCache::new(cache_dir)),
            Duration::from_secs(FRESH_TTL_SECS),
            Arc::new(oghi_registry::cache::CacheEntry::now),
        )
        .map_err(|err| CoreError::RenderFailure(err.to_string()))?;
        Ok(Self { gateway })
    }

    /// Serves one id through the gateway (GitHub roles merged, npm package
    /// + downloads merged, crates/`PyPI` documents as-is).
    ///
    /// # Errors
    /// When the primary document is unservable (no cache, failed fetch).
    pub async fn fetch(&self, id: &SourceId) -> Result<LiveFetch> {
        let served = self.gateway.serve_merged(id).await.map_err(|err| {
            CoreError::RenderFailure(format!(
                "{err} — hint: registry rate limits are common without a token \
                 (set OGHI_GITHUB_TOKEN); omit --live for demo data"
            ))
        })?;
        Ok(LiveFetch {
            project: served.data,
            provenance: vec![format!("{}: {}", id, origin_tag(served.origin))],
        })
    }

    /// Blocking variant for non-async call sites (the CLI render path and
    /// the watch poller thread, which owns its tiny runtime).
    ///
    /// # Errors
    /// See [`LiveRegistry::fetch`].
    pub fn fetch_blocking(&self, id: &SourceId) -> Result<LiveFetch> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|err| CoreError::Io(err.to_string()))?;
        runtime.block_on(self.fetch(id))
    }
}

/// Serves one id through a freshly built stack (one-shot CLI render).
///
/// # Errors
/// See [`LiveRegistry::fetch`].
pub fn fetch_live(id: &SourceId, cache_dir: &Path) -> Result<LiveFetch> {
    LiveRegistry::build(cache_dir)?.fetch_blocking(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// TDD: token precedence — `OGHI_GITHUB_TOKEN` wins, empty strings are
    /// treated as unset, bare `GITHUB_TOKEN` still works.
    #[test]
    fn token_precedence_and_blanks() {
        assert_eq!(
            resolve_token(Some("oghi-t".to_owned()), Some("gh-t".to_owned())).as_deref(),
            Some("oghi-t")
        );
        assert_eq!(
            resolve_token(None, Some("gh-t".to_owned())).as_deref(),
            Some("gh-t")
        );
        assert_eq!(
            resolve_token(Some("   ".to_owned()), Some("gh-t".to_owned())).as_deref(),
            Some("gh-t"),
            "blank first choice falls through"
        );
        assert_eq!(resolve_token(None, None), None);
        assert_eq!(resolve_token(Some(String::new()), None), None);
    }

    /// TDD: provenance tags cover every origin (quota UX contract).
    #[test]
    fn origin_tags_are_stable() {
        assert_eq!(origin_tag(DataOrigin::Fresh), "fresh");
        assert_eq!(origin_tag(DataOrigin::CacheHit), "cache");
        assert_eq!(origin_tag(DataOrigin::Revalidated), "304");
        assert_eq!(origin_tag(DataOrigin::StaleFallback), "stale");
    }

    /// TDD: default cache dir is project-local and stable.
    #[test]
    fn default_cache_dir_is_stable() {
        assert_eq!(default_cache_dir(), PathBuf::from("oghi-output/cache"));
    }

    /// TDD — M6: invalid package ids fail fast per-kind, **before** any
    /// network I/O (deterministic offline test of the gateway dispatch).
    #[test]
    fn invalid_npm_id_fails_before_network() {
        let dir = std::env::temp_dir().join("oghi-live-test-cache");
        let registry = LiveRegistry::build(&dir).expect("gateway");
        let id = SourceId::parse("npm/LEFT-PAD").expect("id");
        let err = registry.fetch_blocking(&id).unwrap_err();
        assert!(
            err.to_string().contains("invalid id for"),
            "validation error expected, got: {err}"
        );
    }
}
