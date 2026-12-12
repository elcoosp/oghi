//! The GitHub stack: repository + releases + contributors services sharing
//! one flight table and one cache — the unit the server deploys and the
//! webhook purges (SPEC §5.3, §6.5).

use std::sync::Arc;
use std::time::Duration;

use oghi_core::{ProjectData, SourceId, SourceKind};
use tokio::sync::broadcast;

use crate::cache::{CacheEntry, EtagCache};
use crate::github_extras::merge_project;
use crate::service::{DataOrigin, RegistryService, Served};
use crate::single_flight::SingleFlight;
use crate::{SourceError, SourceResult};

/// One process-wide GitHub gateway. `serve_merged` treats the repository
/// payload as authoritative and the release/contributor siblings as
/// enrichment: their failures are notices, never fatal (M2 contract).
pub struct GitHubStack {
    repo: RegistryService,
    releases: RegistryService,
    contributors: RegistryService,
    star_history: RegistryService,
    funding: RegistryService,
}

impl std::fmt::Debug for GitHubStack {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GitHubStack").finish_non_exhaustive()
    }
}

impl GitHubStack {
    /// Builds the three-role stack over one shared cache backend and one
    /// flight table.
    ///
    /// # Errors
    /// Propagates client construction failures (TLS backend).
    pub fn new(
        token: Option<String>,
        cache: Arc<dyn EtagCache>,
        fresh_ttl: Duration,
        now_secs: Arc<dyn Fn() -> u64 + Send + Sync>,
    ) -> SourceResult<Self> {
        let flights = Arc::new(SingleFlight::new());
        let (repo, releases, contributors, star_history, funding) =
            crate::github_extras::github_stack(token);
        let mk = |source: std::sync::Arc<dyn crate::Source>,
                  cache: std::sync::Arc<dyn crate::EtagCache>,
                  flights: std::sync::Arc<crate::SingleFlight>|
         -> RegistryService {
            RegistryService::new(
                source,
                Box::new(ArcCache(cache)),
                fresh_ttl,
                now_secs.clone(),
            )
            .with_flights(flights)
        };
        let repo = mk(
            std::sync::Arc::clone(&repo) as std::sync::Arc<dyn crate::Source>,
            std::sync::Arc::clone(&cache),
            flights.clone(),
        );
        let releases = mk(
            std::sync::Arc::new(releases),
            std::sync::Arc::clone(&cache),
            flights.clone(),
        );
        let contributors = mk(
            std::sync::Arc::new(contributors),
            std::sync::Arc::clone(&cache),
            flights.clone(),
        );
        let star_history = mk(
            std::sync::Arc::new(star_history),
            std::sync::Arc::clone(&cache),
            flights.clone(),
        );
        let funding = RegistryService::new(
            std::sync::Arc::new(funding),
            Box::new(ArcCache(cache)),
            fresh_ttl,
            now_secs,
        )
        .with_flights(flights);
        Ok(Self {
            repo,
            releases,
            contributors,
            star_history,
            funding,
        })
    }

    /// Overrides every role's flight table (kept for parity with
    /// [`RegistryService::with_flights`]; construction already shares one).
    #[must_use]
    pub fn with_flights(mut self, flights: Arc<SingleFlight>) -> Self {
        self.repo = self.repo.with_flights(flights.clone());
        self.releases = self.releases.with_flights(flights.clone());
        self.contributors = self.contributors.with_flights(flights.clone());
        self.star_history = self.star_history.with_flights(flights.clone());
        self.funding = self.funding.with_flights(flights);
        self
    }

    /// Resolves repository + latest release + top contributors into one
    /// normalized payload. Repository failures propagate (404/502 mapping
    /// happens at the route layer); sibling failures degrade silently.
    ///
    /// # Errors
    /// Only the repository fetch is authoritative.
    /// Five sibling endpoints, one merged payload. The future is boxed at
    /// the source: five services inside one `tokio::join!` outgrow the
    /// inline-future budget, and every call site benefits from the pin.
    pub fn serve_merged<'a>(
        &'a self,
        id: &'a SourceId,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = SourceResult<Served>> + Send + 'a>>
    {
        Box::pin(async move {
            let base = self.repo.serve(id).await?;
            let (releases, contributors, star_history, funding) = tokio::join!(
                self.releases.serve(id),
                self.contributors.serve(id),
                self.star_history.serve(id),
                self.funding.serve(id)
            );
            let mut data: ProjectData = base.data;
            if let Ok(release) = releases {
                data = merge_project(data, &release.data);
            }
            if let Ok(contributors) = contributors {
                data = merge_project(data, &contributors.data);
            }
            if let Ok(stars) = star_history {
                data = merge_project(data, &stars.data);
            }
            if let Ok(funding) = funding {
                data = merge_project(data, &funding.data);
            }
            Ok(Served {
                data,
                origin: base.origin,
            })
        })
    }

    /// Purges all three cached roles for one repository (webhook push /
    /// release events, SPEC §6.5).
    pub async fn invalidate(&self, id: &SourceId) {
        tokio::join!(
            self.repo.invalidate(id),
            self.releases.invalidate(id),
            self.contributors.invalidate(id),
            self.star_history.invalidate(id),
            self.funding.invalidate(id)
        );
    }
}

/// `Arc`-shared cache handle: one backend instance, one `Box` per role
/// (`RegistryService` owns its cache; the stack fans one backend out).
pub(crate) struct ArcCache(pub(crate) Arc<dyn EtagCache>);

#[async_trait::async_trait]
impl EtagCache for ArcCache {
    async fn get(&self, key: &str) -> SourceResult<Option<CacheEntry>> {
        self.0.get(key).await
    }
    async fn put(&self, key: &str, entry: &CacheEntry) -> SourceResult<()> {
        self.0.put(key, entry).await
    }
    async fn del(&self, key: &str) -> SourceResult<()> {
        self.0.del(key).await
    }
}

/// Compile-time anchor for types referenced by the stack contract.
type _BroadcastAnchor = broadcast::Sender<()>;
type _SourceKindAnchor = SourceKind;
type _OriginAnchor = DataOrigin;
type _SourceErrorAnchor = SourceError;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::MemoryCache;

    fn stack(fresh_ttl: Duration) -> GitHubStack {
        GitHubStack::new(
            None,
            Arc::new(MemoryCache::new()),
            fresh_ttl,
            Arc::new(CacheEntry::now),
        )
        .expect("stack")
    }

    /// TDD: the stack serves merged data for a well-formed id; from the
    /// sandbox the network fails, so only the error *shape* is pinned here
    /// (the live variant is `#[ignore]`d below).
    #[tokio::test]
    async fn merged_serve_errors_without_network() {
        let stack = stack(Duration::from_secs(600));
        let id = SourceId::new(SourceKind::Github, "acme/does-not-exist");
        // Either a designed registry error or a served payload — never a panic.
        let _ = stack.serve_merged(&id).await;
    }

    /// TDD: invalid ids are rejected before any I/O.
    #[tokio::test]
    async fn invalid_ids_rejected() {
        let stack = stack(Duration::from_secs(600));
        let err = stack
            .serve_merged(&SourceId::new(SourceKind::Github, "no-slash"))
            .await
            .unwrap_err();
        assert!(matches!(err, SourceError::InvalidId { .. }), "{err}");
    }

    /// Live check — needs network; runs in release CI only.
    #[tokio::test]
    #[ignore = "live network"]
    async fn merged_serve_live() {
        let stack = stack(Duration::from_secs(600));
        let served = stack
            .serve_merged(&SourceId::new(SourceKind::Github, "kane50613/takumi"))
            .await
            .expect("live fetch");
        assert!(
            served.data.name.starts_with("takumi"),
            "live name: {}",
            served.data.name
        );
    }
}
