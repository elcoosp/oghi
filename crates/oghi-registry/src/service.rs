//! [`RegistryService`] — the M2 live wiring: cache + single-flight + any
//! [`Source`] (SPEC §6.2, §14).
//!
//! `serve(id)` implements the full conditional-request policy:
//!
//! ```text
//! cache entry fresh (age < ttl)?  -> CacheHit        (no network, free)
//! otherwise, single-flight fetch:
//!   200 Fresh payload             -> cache.put, Fresh        (chargeable)
//!   304 Not Modified              -> cache.touch, Revalidated (quota-free)
//!   Err(rate limit, network, ...) -> cached copy if any, else the error
//!                                    (StaleFallback — SPEC §14)
//! ```
//!
//! The clock is injected (`now_secs`, Unix seconds) so freshness windows
//! are tested without sleeping.
use std::sync::Arc;
use std::time::Duration;

use crate::cache::CacheEntry;
use crate::single_flight::SingleFlight;
use crate::{EtagCache, Fetched, Source, SourceError, SourceResult};
use oghi_core::{ProjectData, SourceId};
/// How a served payload was produced. Drives quota accounting and the
/// "cached" banner (SPEC §6.2: only fresh payloads are chargeable).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataOrigin {
    /// Fetched and changed (HTTP 200 payload): the only chargeable origin.
    Fresh,
    /// Served from cache inside the freshness window: no network at all.
    CacheHit,
    /// Registry answered `304 Not Modified`: payload unchanged, quota-free.
    Revalidated,
    /// Network/registry failure served from the last known-good copy
    /// (SPEC §14 stale fallback).
    StaleFallback,
}

impl DataOrigin {
    /// Whether this origin consumed a paid/fetch-slot unit (SPEC §6.2 —
    /// 304s and cache hits are free).
    #[must_use]
    pub fn is_chargeable(self) -> bool {
        matches!(self, Self::Fresh)
    }

    /// Whether the payload may lag the registry (drives the stale banner).
    #[must_use]
    pub fn is_stale(self) -> bool {
        matches!(self, Self::StaleFallback)
    }
}

/// One [`RegistryService::serve`] outcome: payload + how it got here.
#[derive(Debug, Clone, PartialEq)]
pub struct Served {
    /// Normalized payload to render from.
    pub data: ProjectData,
    /// Provenance (quota + staleness UX).
    pub origin: DataOrigin,
}

/// Caching, deduplicating gateway in front of one [`Source`].
///
/// Cheap to share: `Arc` the whole service (or its parts) into workers —
/// the single-flight table is what keeps a burst of concurrent `serve`
/// calls on the same id to a single registry request.
///
/// # Quota note
/// Every caller sharing a flight observes the leader's [`DataOrigin::Fresh`]
/// on a cold burst; the chargeable unit is the single network fetch itself,
/// counted once per flight execution at the transport layer (server, M4).
pub struct RegistryService {
    source: Arc<dyn Source>,
    cache: Box<dyn EtagCache>,
    flights: Arc<SingleFlight>,
    fresh_ttl: Duration,
    now_secs: Arc<dyn Fn() -> u64 + Send + Sync>,
}

impl std::fmt::Debug for RegistryService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RegistryService")
            .field("kind", &self.source.kind())
            .field("cache_namespace", &self.source.cache_namespace())
            .field("fresh_ttl", &self.fresh_ttl)
            .finish_non_exhaustive()
    }
}

impl RegistryService {
    /// Builds a service over `source` with the given cache and freshness
    /// window. `now_secs` injects the clock in Unix **seconds** (tests pin
    /// time; production uses [`CacheEntry::now`]).
    #[must_use]
    pub fn new(
        source: Arc<dyn Source>,
        cache: Box<dyn EtagCache>,
        fresh_ttl: Duration,
        now_secs: Arc<dyn Fn() -> u64 + Send + Sync>,
    ) -> Self {
        Self {
            source,
            cache,
            flights: Arc::new(SingleFlight::new()),
            fresh_ttl,
            now_secs,
        }
    }

    /// Overrides the shared single-flight table (a CLI process wires one
    /// table across the repository/releases/contributors services so a
    /// burst dedups process-wide).
    #[must_use]
    pub fn with_flights(mut self, flights: Arc<SingleFlight>) -> Self {
        self.flights = flights;
        self
    }

    /// Swaps the flight table in place (crate-internal: the gateway fans
    /// one table out over every role after construction).
    pub(crate) fn replace_flights(&mut self, flights: Arc<SingleFlight>) {
        self.flights = flights;
    }

    /// Drops the cached entry for one id (webhook purge path, SPEC §6.5).
    /// A failed purge is swallowed on purpose: stale entries still serve
    /// (SPEC §14 fallback policy) and the next freshness-window rotation
    /// revalidates anyway.
    pub async fn invalidate(&self, id: &SourceId) {
        let key = self.cache_key(id);
        let _ = self.cache.del(&key).await;
    }

    /// Logical cache key for one source id: `"<namespace>-<kind>-<id>"`.
    /// The namespace (see [`Source::cache_namespace`]) keeps sibling
    /// adapters (repository vs releases vs contributors) from colliding.
    #[must_use]
    pub fn cache_key(&self, id: &SourceId) -> String {
        let namespace = self.source.cache_namespace();
        if namespace.is_empty() {
            format!("{}:{}", id.kind, id.id)
        } else {
            format!("{namespace}:{}:{}", id.kind, id.id)
        }
    }

    /// Resolves one id through cache → conditional fetch → fallback.
    ///
    /// # Errors
    /// Only when there is nothing servable: no cached copy and the fetch
    /// failed. A cached copy (any age) turns failures into
    /// [`DataOrigin::StaleFallback`] (SPEC §14).
    pub async fn serve(&self, id: &SourceId) -> SourceResult<Served> {
        let key = self.cache_key(id);
        // Read failures degrade to a miss: the cache must never block a
        // render (resilience contract of the cache layer).
        let cached = self.cache.get(&key).await.unwrap_or(None);
        let now = (self.now_secs)();

        // Freshness window: serve the stored payload without touching the
        // network at all (fast path AND quota path — nothing to charge).
        if let Some(entry) = &cached {
            if entry.age_secs(now) < self.fresh_ttl.as_secs() {
                return Ok(Served {
                    data: entry.data.clone(),
                    origin: DataOrigin::CacheHit,
                });
            }
        }

        let etag = cached.as_ref().and_then(|entry| entry.etag.clone());
        let outcome = self
            .flights
            .run(&key, self.source.fetch(id, etag.as_ref()))
            .await;

        match outcome {
            Ok(Fetched::Fresh { data, etag }) => {
                let entry = CacheEntry::new((*data).clone(), etag, (self.now_secs)());
                self.cache.put(&key, &entry).await.unwrap_or(());
                Ok(Served {
                    data: *data,
                    origin: DataOrigin::Fresh,
                })
            }
            Ok(Fetched::NotModified) => {
                let Some(entry) = cached else {
                    // Only reachable with a non-contractual adapter that
                    // 304s an unconditional request; never panic.
                    return Err(SourceError::Network(
                        "registry answered 304 without a cached payload".to_owned(),
                    ));
                };
                self.cache
                    .put(&key, &entry.touched((self.now_secs)()))
                    .await
                    .unwrap_or(());
                Ok(Served {
                    data: entry.data,
                    origin: DataOrigin::Revalidated,
                })
            }
            Err(err) => match cached {
                Some(entry) => Ok(Served {
                    data: entry.data,
                    origin: DataOrigin::StaleFallback,
                }),
                None => Err(err),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::MemoryCache;
    use crate::{Etag, MemorySource};
    use async_trait::async_trait;
    use oghi_core::SourceKind;
    use std::sync::atomic::{AtomicU64, Ordering};

    /// Wall-clock stub in Unix **seconds**: `advance(secs)` moves time
    /// forward deterministically (no sleeping in freshness tests).
    struct Clock(AtomicU64);

    impl Clock {
        fn at(secs: u64) -> Arc<Self> {
            Arc::new(Self(AtomicU64::new(secs)))
        }

        fn advance(&self, secs: u64) {
            self.0.fetch_add(secs, Ordering::Relaxed);
        }

        fn now_secs(&self) -> u64 {
            self.0.load(Ordering::Relaxed)
        }
    }

    /// Repository adapter whose payload changes whenever its etag changes —
    /// the same conditional contract as the live GitHub source. Counts
    /// fetches so dedup guarantees are observable.
    struct VersionedSource {
        version: AtomicU64,
        fetches: AtomicU64,
    }

    impl VersionedSource {
        fn new(version: u64) -> Self {
            Self {
                version: AtomicU64::new(version),
                fetches: AtomicU64::new(0),
            }
        }
    }

    #[async_trait]
    impl Source for VersionedSource {
        fn kind(&self) -> SourceKind {
            SourceKind::Github
        }

        async fn fetch(&self, _id: &SourceId, etag: Option<&Etag>) -> SourceResult<Fetched> {
            self.fetches.fetch_add(1, Ordering::Relaxed);
            let version = self.version.load(Ordering::Relaxed);
            let current = Etag(format!("W/\"v{version}\""));
            if etag.is_some_and(|given| *given == current) {
                return Ok(Fetched::NotModified);
            }
            let mut data = ProjectData::new("takumi");
            data.stars = Some(version);
            Ok(Fetched::Fresh {
                data: Box::new(data),
                etag: Some(current),
            })
        }

        fn normalize(&self, payload: &serde_json::Value) -> SourceResult<ProjectData> {
            serde_json::from_value(payload.clone())
                .map_err(|err| SourceError::Parse(err.to_string()))
        }
    }

    /// Source that always fails (stale-fallback / error-path testing).
    struct BrokenSource;

    /// Sibling adapter with a cache namespace (role namespacing testing).
    struct Namespaced;

    #[async_trait]
    impl Source for Namespaced {
        fn kind(&self) -> SourceKind {
            SourceKind::Github
        }

        async fn fetch(&self, _id: &SourceId, _etag: Option<&Etag>) -> SourceResult<Fetched> {
            Ok(Fetched::NotModified)
        }

        fn cache_namespace(&self) -> String {
            "releases".to_owned()
        }

        fn normalize(&self, payload: &serde_json::Value) -> SourceResult<ProjectData> {
            serde_json::from_value(payload.clone())
                .map_err(|err| SourceError::Parse(err.to_string()))
        }
    }

    #[async_trait]
    impl Source for BrokenSource {
        fn kind(&self) -> SourceKind {
            SourceKind::Github
        }

        async fn fetch(&self, _id: &SourceId, _etag: Option<&Etag>) -> SourceResult<Fetched> {
            Err(SourceError::RateLimited {
                retry_after_secs: Some(60),
            })
        }

        fn normalize(&self, payload: &serde_json::Value) -> SourceResult<ProjectData> {
            serde_json::from_value(payload.clone())
                .map_err(|err| SourceError::Parse(err.to_string()))
        }
    }

    fn service(
        source: Arc<dyn Source>,
        ttl_secs: u64,
        clock: Arc<Clock>,
    ) -> (RegistryService, Arc<MemoryCache>) {
        let cache = Arc::new(MemoryCache::new());
        let service = RegistryService::new(
            source,
            shared(&cache),
            Duration::from_secs(ttl_secs),
            Arc::new(move || clock.now_secs()),
        );
        (service, cache)
    }

    /// `Box<dyn EtagCache>` view over a shared in-memory cache (mirrors how
    /// the CLI/server will share one cache across several services).
    fn shared(cache: &Arc<MemoryCache>) -> Box<dyn EtagCache> {
        struct Shared(Arc<MemoryCache>);
        #[async_trait]
        impl EtagCache for Shared {
            async fn get(&self, key: &str) -> SourceResult<Option<CacheEntry>> {
                self.0.get(key).await
            }
            async fn put(&self, key: &str, entry: &CacheEntry) -> SourceResult<()> {
                self.0.put(key, entry).await
            }
        }
        Box::new(Shared(Arc::clone(cache)))
    }

    const TTL: u64 = 300;

    /// TDD: first serve fetches (Fresh, chargeable) and populates the cache.
    #[tokio::test]
    async fn first_serve_is_fresh_and_caches() {
        let clock = Clock::at(1_000);
        let source = Arc::new(VersionedSource::new(1));
        let (service, cache) = service(Arc::clone(&source) as Arc<dyn Source>, TTL, clock);
        let id = SourceId::parse("gh/acme/takumi").expect("id");

        let served = service.serve(&id).await.expect("served");
        assert_eq!(served.origin, DataOrigin::Fresh);
        assert!(served.origin.is_chargeable());
        assert_eq!(served.data.stars, Some(1));
        assert_eq!(cache.len(), 1, "entry stored");
    }

    /// TDD: a serve inside the freshness window hits the cache with zero
    /// network activity (payload served even if upstream changes mid-window).
    #[tokio::test]
    async fn fresh_window_serves_cache_without_network() {
        let clock = Clock::at(1_000);
        let source = Arc::new(VersionedSource::new(1));
        let (service, _cache) = service(
            Arc::clone(&source) as Arc<dyn Source>,
            TTL,
            Arc::clone(&clock),
        );
        let id = SourceId::parse("gh/acme/takumi").expect("id");

        service.serve(&id).await.expect("prime");
        assert_eq!(source.fetches.load(Ordering::Relaxed), 1);

        // Upstream moves AND the clock crosses half the TTL — still a hit.
        source.version.store(99, Ordering::Relaxed);
        clock.advance(TTL / 2);
        let served = service.serve(&id).await.expect("served");
        assert_eq!(served.origin, DataOrigin::CacheHit);
        assert!(!served.origin.is_chargeable());
        assert_eq!(served.data.stars, Some(1), "cached copy, not upstream");
        assert_eq!(source.fetches.load(Ordering::Relaxed), 1, "no request");
    }

    /// TDD: past the TTL, an unchanged registry answers 304 — data served,
    /// freshness re-stamped, quota-free, and the next window is a hit again.
    #[tokio::test]
    async fn stale_entry_revalidates_via_304() {
        let clock = Clock::at(1_000);
        let source = Arc::new(VersionedSource::new(1));
        let (service, cache) = service(
            Arc::clone(&source) as Arc<dyn Source>,
            TTL,
            Arc::clone(&clock),
        );
        let id = SourceId::parse("gh/acme/takumi").expect("id");

        service.serve(&id).await.expect("prime");
        clock.advance(TTL + 1);

        let served = service.serve(&id).await.expect("revalidated");
        assert_eq!(served.origin, DataOrigin::Revalidated);
        assert!(
            !served.origin.is_chargeable(),
            "304 is quota-free (SPEC §6.2)"
        );
        assert_eq!(served.data.stars, Some(1));
        assert_eq!(source.fetches.load(Ordering::Relaxed), 2, "conditional");

        // Freshness restarted: the next serve is a hit, no request.
        clock.advance(TTL - 1);
        let served = service.serve(&id).await.expect("hit after touch");
        assert_eq!(served.origin, DataOrigin::CacheHit);
        assert_eq!(source.fetches.load(Ordering::Relaxed), 2);

        // The touched entry is persisted with a re-stamped timestamp.
        let key = service.cache_key(&id);
        let entry = cache.get(&key).await.expect("get").expect("stored");
        assert_eq!(entry.fetched_at, 1_000 + TTL + 1, "re-stamped");
    }

    /// TDD: past the TTL with changed upstream data, the service returns
    /// the new payload and replaces the cache entry.
    #[tokio::test]
    async fn changed_upstream_replaces_cache() {
        let clock = Clock::at(1_000);
        let source = Arc::new(VersionedSource::new(1));
        let (service, cache) = service(
            Arc::clone(&source) as Arc<dyn Source>,
            TTL,
            Arc::clone(&clock),
        );
        let id = SourceId::parse("gh/acme/takumi").expect("id");

        service.serve(&id).await.expect("prime");
        source.version.store(2, Ordering::Relaxed);
        clock.advance(TTL + 1);

        let served = service.serve(&id).await.expect("fresh");
        assert_eq!(served.origin, DataOrigin::Fresh);
        assert!(served.origin.is_chargeable());
        assert_eq!(served.data.stars, Some(2), "new payload wins");

        let key = service.cache_key(&id);
        let entry = cache.get(&key).await.expect("get").expect("stored");
        assert_eq!(
            entry.etag,
            Some(Etag("W/\"v2\"".to_owned())),
            "etag rotated"
        );
    }

    /// TDD: a failing registry with a cached copy (any age) serves the last
    /// known-good payload as stale (SPEC §14) instead of failing the render.
    #[tokio::test]
    async fn registry_failure_falls_back_to_stale_cache() {
        let clock = Clock::at(1_000);
        let good = Arc::new(VersionedSource::new(7));
        let (good_service, cache) = service(Arc::clone(&good) as Arc<dyn Source>, TTL, clock);
        let id = SourceId::parse("gh/acme/takumi").expect("id");
        good_service.serve(&id).await.expect("prime");

        // Same cache, broken upstream.
        let broken = RegistryService::new(
            Arc::new(BrokenSource),
            shared(&cache),
            Duration::from_secs(TTL),
            Arc::new(|| 999_999),
        );
        let served = broken.serve(&id).await.expect("stale served");
        assert_eq!(served.origin, DataOrigin::StaleFallback);
        assert!(served.origin.is_stale());
        assert_eq!(served.data.stars, Some(7), "last known-good payload");
    }

    /// TDD: a failing registry with NO cache surfaces the source error
    /// (nothing to fall back to).
    #[tokio::test]
    async fn failure_without_cache_propagates() {
        let (broken, _cache) = service(Arc::new(BrokenSource), TTL, Clock::at(0));
        let id = SourceId::parse("gh/acme/takumi").expect("id");
        let err = broken.serve(&id).await.unwrap_err();
        assert_eq!(err.code(), "source_rate_limited");
    }

    /// TDD: concurrent serves dedup through the shared flight table — one
    /// registry request, one cache entry, every caller served.
    #[tokio::test]
    async fn concurrent_serves_share_one_flight() {
        let clock = Clock::at(0);
        let cache = Arc::new(MemoryCache::new());
        let flights = Arc::new(SingleFlight::new());
        let source = Arc::new(VersionedSource::new(3));

        let service = Arc::new(
            RegistryService::new(
                Arc::clone(&source) as Arc<dyn Source>,
                shared(&cache),
                Duration::from_secs(TTL),
                {
                    let clock = Arc::clone(&clock);
                    Arc::new(move || clock.now_secs())
                },
            )
            .with_flights(Arc::clone(&flights)),
        );
        let id = SourceId::parse("gh/acme/takumi").expect("id");

        let mut tasks = Vec::new();
        for _ in 0..24 {
            let service = Arc::clone(&service);
            let id = id.clone();
            tasks.push(tokio::spawn(async move { service.serve(&id).await }));
        }
        for task in tasks {
            let served = task.await.expect("join").expect("served");
            assert_eq!(served.data.stars, Some(3));
        }
        assert_eq!(source.fetches.load(Ordering::Relaxed), 1, "one flight");
        assert_eq!(cache.len(), 1, "one entry, no write storm");
    }

    /// TDD: cache keys namespace by adapter role — repository, releases and
    /// contributors of the same repo never collide.
    #[test]
    fn cache_keys_are_namespaced_per_role() {
        let repo = RegistryService::new(
            Arc::new(VersionedSource::new(1)),
            Box::new(MemoryCache::new()),
            Duration::from_secs(TTL),
            Arc::new(|| 0),
        );
        let id = SourceId::parse("gh/acme/takumi").expect("id");
        assert_eq!(repo.cache_key(&id), "gh:acme/takumi");

        // A sibling adapter overrides `cache_namespace`; key shape:
        // "<namespace>:<Kind>:<id>".
        let releases = RegistryService::new(
            Arc::new(Namespaced),
            Box::new(MemoryCache::new()),
            Duration::from_secs(TTL),
            Arc::new(|| 0),
        );
        assert_eq!(releases.cache_key(&id), "releases:gh:acme/takumi");
    }

    /// TDD: the `MemorySource` integration — a source advertising an etag
    /// rides the full happy path through the service (fresh → hit →
    /// revalidated) with the origin ledger matching the quota contract.
    #[tokio::test]
    async fn memory_source_end_to_end() {
        let clock = Clock::at(500);
        let source = MemorySource::with_etag(
            SourceKind::Github,
            ProjectData::new("takumi"),
            Etag("\"stable\"".to_owned()),
        );
        let (service, _cache) = service(Arc::new(source), TTL, Arc::clone(&clock));
        let id = SourceId::parse("gh/acme/takumi").expect("id");

        assert_eq!(
            service.serve(&id).await.expect("1st").origin,
            DataOrigin::Fresh
        );
        assert_eq!(
            service.serve(&id).await.expect("2nd").origin,
            DataOrigin::CacheHit
        );
        // Time-travel past the TTL: still 304-revalidated because the
        // memory source keeps its etag stable.
        clock.advance(TTL + 5);
        assert_eq!(
            service.serve(&id).await.expect("3rd").origin,
            DataOrigin::Revalidated
        );
    }
}
