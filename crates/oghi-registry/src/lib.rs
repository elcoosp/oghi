//! Data-source abstraction for oghi (SPEC §6.2): one trait, every registry.
//!
//! M2 adds the **live wiring**: [`cache::EtagCache`] persistence +
//! [`single_flight::SingleFlight`] dedup + the [`service::RegistryService`]
//! that ties them to any [`Source`] (conditional requests, stale fallback,
//! quota-free 304s). M6 adds the npm / `crates.io` / `PyPI` adapters and the
//! [`gateway::RegistryGateway`] that routes every kind (SPEC §13).
//!
//! # Quota contract (product rule)
//!
//! [`Fetched::NotModified`] means the source answered `304 Not Modified`.
//! Callers **must not** charge a render quota for it (SPEC §6.2) — the
//! invariant is documented on [`Source::fetch`] so every adapter keeps it.

use std::fmt;

use async_trait::async_trait;
use oghi_core::{ProjectData, SourceId, SourceKind};
use serde::{Deserialize, Serialize};
use thiserror::Error;
pub mod brew;
pub mod cache;
pub mod crates;
pub mod deno;
pub mod docker;
pub mod gateway;
pub mod github;
pub mod github_extras;
pub mod go;
pub mod hex;
pub mod maven;
pub mod memory;
pub mod npm;
pub mod nuget;
pub mod packagist;
pub mod pypi;
pub mod rubygems;
pub mod service;
pub mod single_flight;
pub mod stack;
pub mod vscode;

pub use brew::BrewSource;
pub use cache::{CacheEntry, EtagCache, FileEtagCache, MemoryCache};
pub use crates::CratesSource;
pub use deno::DenoSource;
pub use docker::DockerSource;
pub use gateway::RegistryGateway;
pub use github::GitHubSource;
pub use github_extras::{
    GitHubEndpointSource, github_stack, merge_project, normalize_contributors, normalize_release,
};
pub use go::GoSource;
pub use hex::HexSource;
pub use maven::MavenSource;
pub use memory::MemorySource;
pub use npm::{NpmDownloadsSource, NpmSource};
pub use nuget::NugetSource;
pub use packagist::PackagistSource;
pub use pypi::PypiSource;
pub use rubygems::RubygemsSource;
pub use service::{DataOrigin, RegistryService, Served};
pub use single_flight::SingleFlight;
pub use vscode::VscodeSource;

/// An HTTP entity tag returned by a registry, opaque to oghi.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Etag(pub String);

impl fmt::Display for Etag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Outcome of one fetch against a source.
#[derive(Debug, Clone, PartialEq)]
pub enum Fetched {
    /// The payload changed (or no cached etag was supplied): fresh
    /// normalized data plus the etag to send back on the next call.
    /// Boxed: [`ProjectData`] is large and `NotModified` is the hot path.
    Fresh {
        /// Normalized project data.
        data: Box<ProjectData>,
        /// Etag to cache for the next conditional request.
        etag: Option<Etag>,
    },
    /// The source answered `304 Not Modified`; callers skip the quota
    /// charge (SPEC §6.2) and keep serving their cached copy.
    NotModified,
}

impl Fetched {
    /// Whether this outcome carries fresh data (i.e. is quota-chargeable).
    #[must_use]
    pub fn is_fresh(&self) -> bool {
        matches!(self, Self::Fresh { .. })
    }
}

/// Failures a source adapter can produce, mapped to API error codes.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SourceError {
    /// The source id is not valid for this registry.
    #[error("invalid id for {kind}: `{id}`")]
    InvalidId {
        /// Registry kind the id was rejected by.
        kind: SourceKind,
        /// The rejected id.
        id: String,
    },

    /// The project does not exist (HTTP 404).
    #[error("not found: `{0}`")]
    NotFound(String),

    /// The registry throttled us (HTTP 403 with an exhausted rate limit).
    #[error("rate limited by registry (retry after {} secs)", retry_after_secs.map_or_else(|| "?".to_owned(), |secs| secs.to_string()))]
    RateLimited {
        /// Optional `Retry-After` hint in seconds.
        retry_after_secs: Option<u64>,
    },

    /// The registry answered but the payload could not be understood.
    #[error("registry payload parse failure: {0}")]
    Parse(String),

    /// Transport-level failure (DNS, TLS, timeout, unexpected status).
    #[error("network failure: {0}")]
    Network(String),
}

impl SourceError {
    /// Machine-readable code echoed in API error bodies (SPEC §6.5).
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidId { .. } => "invalid_source_id",
            Self::NotFound(_) => "source_not_found",
            Self::RateLimited { .. } => "source_rate_limited",
            Self::Parse(_) => "source_parse_failure",
            Self::Network(_) => "source_network_failure",
        }
    }
}

/// Convenience alias for source operations.
pub type SourceResult<T> = std::result::Result<T, SourceError>;

/// One registry adapter. Implementations must be cheap to share (`Send +
/// Sync`) and deterministic given the same payload.
#[async_trait]
pub trait Source: Send + Sync {
    /// Which registry this adapter talks to.
    fn kind(&self) -> SourceKind;

    /// Fetches and normalizes one project.
    ///
    /// # Contract
    /// - When `etag` is supplied and the registry reports `304 Not Modified`,
    ///   implementations return [`Fetched::NotModified`] — callers must not
    ///   charge quota for it (SPEC §6.2).
    /// - Implementations never panic; all failures come back as
    ///   [`SourceError`].
    ///
    /// # Errors
    /// See [`SourceError`].
    async fn fetch(&self, id: &SourceId, etag: Option<&Etag>) -> SourceResult<Fetched>;

    /// Logical role of this adapter, namespacing cache keys so several
    /// adapters can serve the same source id (repository / releases /
    /// contributors) without colliding. Empty by default.
    fn cache_namespace(&self) -> String {
        String::new()
    }

    /// Normalizes one raw registry payload into the shared
    /// [`ProjectData`] model (SPEC §6.2). Pure: no I/O, no clock.
    ///
    /// # Errors
    /// Returns [`SourceError::Parse`] when required fields are missing.
    fn normalize(&self, payload: &serde_json::Value) -> SourceResult<ProjectData>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use oghi_core::SourceKind;

    /// Fixture source used to verify the trait-level quota contract.
    struct CountingSource {
        calls: std::sync::atomic::AtomicUsize,
        etag: Etag,
        data: ProjectData,
    }

    #[async_trait]
    impl Source for CountingSource {
        fn kind(&self) -> SourceKind {
            SourceKind::Github
        }

        async fn fetch(&self, _id: &SourceId, etag: Option<&Etag>) -> SourceResult<Fetched> {
            self.calls
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if etag.is_some_and(|e| *e == self.etag) {
                return Ok(Fetched::NotModified);
            }
            Ok(Fetched::Fresh {
                data: Box::new(self.data.clone()),
                etag: Some(self.etag.clone()),
            })
        }

        fn normalize(&self, payload: &serde_json::Value) -> SourceResult<ProjectData> {
            serde_json::from_value(payload.clone())
                .map_err(|err| SourceError::Parse(err.to_string()))
        }
    }

    /// TDD — quota contract: a matching etag short-circuits to
    /// `NotModified`; without it the fetch is fresh and chargeable.
    #[tokio::test]
    async fn matching_etag_yields_not_modified() {
        let source = CountingSource {
            calls: std::sync::atomic::AtomicUsize::new(0),
            etag: Etag("W/\"abc123\"".to_owned()),
            data: ProjectData::new("takumi"),
        };
        let id = SourceId::new(SourceKind::Github, "kane50613/takumi");

        let first = source.fetch(&id, None).await.expect("first fetch");
        assert!(first.is_fresh(), "no etag -> fresh");

        let Fetched::Fresh { etag, .. } = &first else {
            unreachable!("checked above")
        };
        let cached = etag.clone().expect("adapter returns an etag");

        let second = source
            .fetch(&id, Some(&cached))
            .await
            .expect("second fetch");
        assert_eq!(second, Fetched::NotModified);

        // Only the second call short-circuits: both calls hit the adapter,
        // but callers see exactly one chargeable outcome.
        assert_eq!(source.calls.load(std::sync::atomic::Ordering::Relaxed), 2);
    }

    /// TDD: sources are usable as trait objects behind a shared registry.
    #[tokio::test]
    async fn trait_object_usage() {
        let source: Box<dyn Source> = Box::new(MemorySource::new(
            SourceKind::Github,
            ProjectData::new("takumi"),
        ));
        let id = SourceId::new(SourceKind::Github, "kane50613/takumi");
        let fetched = source.fetch(&id, None).await.expect("fetch");
        assert!(fetched.is_fresh());
        assert_eq!(source.kind(), SourceKind::Github);
    }

    /// TDD: error codes are stable strings (API contract, SPEC §6.5).
    #[test]
    fn error_codes_are_stable() {
        assert_eq!(
            SourceError::InvalidId {
                kind: SourceKind::Npm,
                id: "a/b".to_owned()
            }
            .code(),
            "invalid_source_id"
        );
        assert_eq!(SourceError::NotFound("x".into()).code(), "source_not_found");
        assert_eq!(
            SourceError::RateLimited {
                retry_after_secs: None
            }
            .code(),
            "source_rate_limited"
        );
        assert_eq!(
            SourceError::Parse("bad".into()).code(),
            "source_parse_failure"
        );
        assert_eq!(
            SourceError::Network("timeout".into()).code(),
            "source_network_failure"
        );
    }
}
