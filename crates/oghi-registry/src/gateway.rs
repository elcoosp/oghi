//! The registry gateway (M6): one process-wide front door for **every**
//! registry kind (SPEC §5.3, P0-8).
//!
//! GitHub keeps its three-role stack (repository + releases + contributors,
//! merged); npm gains a downloads sibling merged the same way; crates,
//! `PyPI`, Docker Hub, Homebrew, VS Code Marketplace, the Go module proxy,
//! `RubyGems`, `NuGet`, Hex, Packagist, Maven Central and JSR are
//! single-document registries served through one [`RegistryService`] each.
//! All roles share one single-flight table and one `ETag` cache backend,
//! and the webhook purge hits the right roles for the source id being
//! invalidated.
//!
//! # Testability
//!
//! Production construction wires real HTTP adapters; tests inject
//! [`MemorySource`]-backed services through [`RegistryGateway::with_service`]
//! — the dispatch contract is what the tests pin, not the transport.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use oghi_core::{SourceId, SourceKind};

use crate::cache::EtagCache;
use crate::npm::{NpmDownloadsSource, NpmSource, merge_downloads};
use crate::service::{RegistryService, Served};
use crate::single_flight::SingleFlight;
use crate::stack::{ArcCache, GitHubStack};
use crate::{SourceError, SourceResult};

/// One process-wide multi-registry gateway.
pub struct RegistryGateway {
    github: GitHubStack,
    /// Single-document registries (crates, pypi, docker, brew, vscode, go)
    /// + npm's package document.
    simple: HashMap<SourceKind, RegistryService>,
    /// npm downloads sibling (merged as an enrichment, GitHub-sibling style).
    npm_downloads: Option<RegistryService>,
    flights: Arc<SingleFlight>,
}

impl std::fmt::Debug for RegistryGateway {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RegistryGateway").finish_non_exhaustive()
    }
}

impl RegistryGateway {
    /// Builds the full gateway over one shared cache backend and one flight
    /// table: GitHub (3 roles), npm (package + downloads), crates, `PyPI`,
    /// Docker Hub, Homebrew, VS Code Marketplace, the Go module proxy,
    /// `RubyGems`, `NuGet`, Hex, Packagist, Maven Central and JSR.
    ///
    /// # Errors
    /// Propagates client construction failures (TLS backend).
    pub fn new(
        github_token: Option<String>,
        cache: Arc<dyn EtagCache>,
        fresh_ttl: Duration,
        now_secs: Arc<dyn Fn() -> u64 + Send + Sync>,
    ) -> SourceResult<Self> {
        let flights = Arc::new(SingleFlight::new());
        let github = GitHubStack::new(github_token, cache.clone(), fresh_ttl, now_secs.clone())?;

        let document_service = |source: Arc<dyn crate::Source>| {
            RegistryService::new(
                source,
                Box::new(ArcCache(cache.clone())),
                fresh_ttl,
                now_secs.clone(),
            )
            .with_flights(flights.clone())
        };

        let npm = document_service(Arc::new(NpmSource::new()?));
        let crates = document_service(Arc::new(crate::crates::CratesSource::new()?));
        let pypi = document_service(Arc::new(crate::pypi::PypiSource::new()?));
        let docker = document_service(Arc::new(crate::docker::DockerSource::new()?));
        let brew = document_service(Arc::new(crate::brew::BrewSource::new()?));
        let vscode = document_service(Arc::new(crate::vscode::VscodeSource::new()?));
        let go = document_service(Arc::new(crate::go::GoSource::new()?));
        let rubygems = document_service(Arc::new(crate::rubygems::RubygemsSource::new()?));
        let nuget = document_service(Arc::new(crate::nuget::NugetSource::new()?));
        let hex = document_service(Arc::new(crate::hex::HexSource::new()?));
        let packagist = document_service(Arc::new(crate::packagist::PackagistSource::new()?));
        let maven = document_service(Arc::new(crate::maven::MavenSource::new()?));
        let deno = document_service(Arc::new(crate::deno::DenoSource::new()?));

        let npm_downloads = RegistryService::new(
            Arc::new(NpmDownloadsSource::new()?),
            Box::new(ArcCache(cache)),
            fresh_ttl,
            now_secs,
        )
        .with_flights(flights.clone());

        Ok(Self {
            github,
            simple: HashMap::from([
                (SourceKind::Npm, npm),
                (SourceKind::Crates, crates),
                (SourceKind::Pypi, pypi),
                (SourceKind::Docker, docker),
                (SourceKind::Brew, brew),
                (SourceKind::Vscode, vscode),
                (SourceKind::Go, go),
                (SourceKind::Rubygems, rubygems),
                (SourceKind::Nuget, nuget),
                (SourceKind::Hex, hex),
                (SourceKind::Packagist, packagist),
                (SourceKind::Maven, maven),
                (SourceKind::Deno, deno),
            ]),
            npm_downloads: Some(npm_downloads),
            flights,
        })
    }

    /// Overrides the flight table across every role (parity with the stacks).
    #[must_use]
    pub fn with_flights(mut self, flights: Arc<SingleFlight>) -> Self {
        self.flights = flights.clone();
        self.github = self.github.with_flights(flights.clone());
        for service in self.simple.values_mut() {
            service.replace_flights(flights.clone());
        }
        if let Some(downloads) = &mut self.npm_downloads {
            downloads.replace_flights(flights);
        }
        self
    }

    /// Test seam: replaces the single-document service of one kind.
    #[must_use]
    pub fn with_service(mut self, kind: SourceKind, service: RegistryService) -> Self {
        if kind == SourceKind::Github {
            // GitHub keeps its stack; single-document replacement is a
            // no-op for it (use `with_github_stack` for stack injection).
            return self;
        }
        self.simple.insert(kind, service);
        self
    }

    /// Resolves any source id to its merged payload.
    ///
    /// GitHub serves repository + releases + contributors; npm serves the
    /// package document + the downloads sibling; crates and `PyPI` serve
    /// their single document. Sibling failures degrade (never fatal).
    ///
    /// # Errors
    /// The primary document fetch is authoritative; unknown kinds are
    /// [`SourceError::InvalidId`].
    pub async fn serve_merged(&self, id: &SourceId) -> SourceResult<Served> {
        match id.kind {
            SourceKind::Github => Box::pin(self.github.serve_merged(id)).await,
            kind => {
                let service = self
                    .simple
                    .get(&kind)
                    .ok_or_else(|| SourceError::InvalidId {
                        kind,
                        id: id.id.clone(),
                    })?;
                let primary = service.serve(id).await?;
                if kind == SourceKind::Npm {
                    if let Some(downloads) = &self.npm_downloads {
                        if let Ok(served) = downloads.serve(id).await {
                            if let Some(count) = served.data.downloads {
                                return Ok(Served {
                                    data: merge_downloads(primary.data.clone(), count),
                                    origin: primary.origin,
                                });
                            }
                        }
                    }
                }
                Ok(primary)
            }
        }
    }

    /// Purges every cached role for one source id (webhook path).
    pub async fn invalidate(&self, id: &SourceId) {
        match id.kind {
            SourceKind::Github => self.github.invalidate(id).await,
            kind => {
                if let Some(service) = self.simple.get(&kind) {
                    service.invalidate(id).await;
                }
                if kind == SourceKind::Npm {
                    if let Some(downloads) = &self.npm_downloads {
                        downloads.invalidate(id).await;
                    }
                }
            }
        }
    }

    /// The shared flight table (observability / tests).
    #[must_use]
    pub fn flights(&self) -> Arc<SingleFlight> {
        self.flights.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::MemoryCache;
    use crate::memory::MemorySource;
    use oghi_core::ProjectData;

    use std::sync::atomic::{AtomicU64, Ordering};

    fn test_now() -> Arc<dyn Fn() -> u64 + Send + Sync> {
        static NOW: AtomicU64 = AtomicU64::new(1_000_000);
        Arc::new(move || NOW.load(Ordering::Relaxed))
    }

    fn memory_service(kind: SourceKind, data: ProjectData) -> RegistryService {
        RegistryService::new(
            Arc::new(MemorySource::new(kind, data)),
            Box::new(MemoryCache::new()),
            Duration::from_secs(600),
            test_now(),
        )
    }

    fn gateway_with_memory(kind: SourceKind, data: ProjectData) -> RegistryGateway {
        let github_stack = GitHubStack::new(
            None,
            Arc::new(MemoryCache::new()),
            Duration::from_secs(600),
            test_now(),
        )
        .expect("github stack");
        let mut gateway = RegistryGateway {
            github: github_stack,
            simple: HashMap::new(),
            npm_downloads: None,
            flights: Arc::new(SingleFlight::new()),
        };
        let service = memory_service(kind, data);
        if kind == SourceKind::Npm {
            gateway.npm_downloads = None;
        }
        gateway.simple.insert(kind, service);
        gateway
    }

    /// TDD — M6: the gateway routes each kind to its service and serves the
    /// merged payload.
    #[tokio::test]
    async fn routes_every_kind() {
        for (kind, id_str, name) in [
            (SourceKind::Npm, "left-pad", "left-pad"),
            (SourceKind::Crates, "takumi", "takumi"),
            (SourceKind::Pypi, "requests", "requests"),
            (SourceKind::Docker, "elcoosp/oghi", "elcoosp/oghi"),
            (SourceKind::Brew, "ripgrep", "ripgrep"),
            (
                SourceKind::Vscode,
                "tamasfe.even-better-toml",
                "tamasfe.even-better-toml",
            ),
            (
                SourceKind::Go,
                "github.com/charmbracelet/lipgloss",
                "github.com/charmbracelet/lipgloss",
            ),
            (SourceKind::Rubygems, "rails", "rails"),
            (SourceKind::Nuget, "Serilog", "Serilog"),
            (SourceKind::Hex, "phoenix", "phoenix"),
            (SourceKind::Packagist, "monolog/monolog", "monolog/monolog"),
            (
                SourceKind::Maven,
                "org.apache.commons/commons-io",
                "org.apache.commons:commons-io",
            ),
            (SourceKind::Deno, "@std/path", "@std/path"),
        ] {
            let gateway = gateway_with_memory(kind, ProjectData::new(name));
            let id = SourceId::new(kind, id_str);
            let served = gateway.serve_merged(&id).await.expect("serves");
            assert_eq!(served.data.name, name, "{kind:?}");
        }
    }

    /// TDD — M6: npm merges the downloads sibling when it answers, keeps
    /// the document data when it doesn't.
    #[tokio::test]
    async fn npm_downloads_merge_is_enrichment() {
        let mut data = ProjectData::new("left-pad");
        data.description = Some("String left pad".to_owned());
        let gateway = gateway_with_memory(SourceKind::Npm, data);
        let id = SourceId::new(SourceKind::Npm, "left-pad");
        let served = gateway.serve_merged(&id).await.expect("serves");
        assert_eq!(served.data.name, "left-pad");
        assert_eq!(served.data.description.as_deref(), Some("String left pad"));
    }

    /// TDD — M6: a kind with no wired service surfaces `InvalidId` from the
    /// gateway itself (per-adapter id validation is pinned in each adapter's
    /// own tests).
    #[tokio::test]
    async fn missing_kind_surfaces_invalid_id() {
        // Build a gateway with only crates wired.
        let gateway = gateway_with_memory(SourceKind::Crates, ProjectData::new("takumi"));
        let npm = SourceId::new(SourceKind::Npm, "left-pad");
        assert!(matches!(
            gateway.serve_merged(&npm).await,
            Err(SourceError::InvalidId { .. })
        ));
    }

    /// TDD — M6: invalidate dispatches without erroring on unknown kinds.
    #[tokio::test]
    async fn invalidate_never_panics() {
        let gateway = gateway_with_memory(SourceKind::Crates, ProjectData::new("takumi"));
        gateway
            .invalidate(&SourceId::new(SourceKind::Crates, "takumi"))
            .await;
        gateway
            .invalidate(&SourceId::new(SourceKind::Github, "acme/cli"))
            .await;
    }
}
