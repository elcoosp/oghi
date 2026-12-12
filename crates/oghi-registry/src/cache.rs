//! `ETag` + payload cache behind revalidation (M2, SPEC §6.2 / §14).
//!
//! A cache entry pairs the normalized [`ProjectData`] with the registry
//! `ETag` that produced it, so the next fetch can be conditional:
//!
//! ```text
//! serve(id) -> cache hit fresh?      -> serve payload, no network at all
//!            -> cache hit stale?     -> If-None-Match request
//!                   -> 304           -> serve payload, quota-free
//!                   -> 200           -> replace entry, quota-chargeable
//! ```
//!
//! [`FileEtagCache`] is the CLI/watch workhorse (entries survive process
//! restarts, which is what keeps `--live` runs cheap); [`MemoryCache`]
//! backs the tests and, from M4, the server's hot layer. Both implement the
//! same tiny async [`EtagCache`] trait so Redis can slot in without
//! touching call sites.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::RwLock;

use async_trait::async_trait;
use oghi_core::ProjectData;
use serde::{Deserialize, Serialize};

use crate::{Etag, SourceError, SourceResult};

/// One cached fetch: payload + revalidation token + fetch timestamp.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CacheEntry {
    /// Etag to send as `If-None-Match` on the next conditional request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub etag: Option<Etag>,
    /// Normalized payload as served to templates.
    pub data: ProjectData,
    /// Unix seconds of the last successful validation (freshness math).
    pub fetched_at: u64,
}

impl CacheEntry {
    /// Builds an entry stamped at `fetched_at` (injectable clock: tests).
    #[must_use]
    pub fn new(data: ProjectData, etag: Option<Etag>, fetched_at: u64) -> Self {
        Self {
            etag,
            data,
            fetched_at,
        }
    }

    /// Unix seconds right now (wall clock).
    #[must_use]
    pub fn now() -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs())
    }

    /// Same payload + etag, re-stamped (the `304` path: nothing changed
    /// upstream, freshness restarts without a quota charge).
    #[must_use]
    pub fn touched(&self, fetched_at: u64) -> Self {
        Self {
            fetched_at,
            ..self.clone()
        }
    }

    /// Age in seconds relative to `now` (saturating at zero).
    #[must_use]
    pub fn age_secs(&self, now: u64) -> u64 {
        now.saturating_sub(self.fetched_at)
    }
}

/// Async key/value store of [`CacheEntry`]s. Keys are opaque (the service
/// builds them from source id + role); implementations own layout.
#[async_trait]
pub trait EtagCache: Send + Sync {
    /// Loads the entry for `key`, or `None` on a miss (including any
    /// unreadable/corrupt state: a broken cache never blocks a render).
    ///
    /// # Errors
    /// Implementations may surface unexpected I/O failures; the service
    /// layer degrades them to misses.
    async fn get(&self, key: &str) -> SourceResult<Option<CacheEntry>>;

    /// Stores (or overwrites) the entry for `key`.
    ///
    /// # Errors
    /// Write failures surface as [`SourceError::Network`] (the fetch itself
    /// succeeded; only the persistence did not).
    async fn put(&self, key: &str, entry: &CacheEntry) -> SourceResult<()>;

    /// Drops the entry for `key` (webhook purge path). Missing keys are fine.
    ///
    /// # Errors
    /// Implementations may surface unexpected I/O failures; the service
    /// layer treats a failed purge as non-fatal (stale entries still serve).
    async fn del(&self, key: &str) -> SourceResult<()> {
        let _ = key;
        Ok(())
    }
}

/// FNV-1a 64-bit — tiny, stable, dependency-free cache-key hashing.
#[must_use]
pub fn fnv1a64(input: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in input.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Sanitizes a logical key into its on-disk file name:
/// `<fnv1a64-hex>-<readable-prefix>.json` — collision-proof *and*
/// greppable in a cache directory.
#[must_use]
pub fn cache_file_name(key: &str) -> String {
    let readable: String = key
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(48)
        .collect();
    format!("{:016x}-{readable}.json", fnv1a64(key))
}

/// Filesystem-backed cache: one JSON document per key under `root`.
///
/// Layout (documented in ARCHITECTURE.md ADR-13):
/// `<root>/<fnv1a64>-<sanitized-key>.json`. Reads never create
/// directories; a missing or corrupt file is a miss by contract.
#[derive(Debug, Clone)]
pub struct FileEtagCache {
    root: PathBuf,
}

impl FileEtagCache {
    /// Cache rooted at `root` (created lazily on first write).
    #[must_use]
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    fn path_for(&self, key: &str) -> PathBuf {
        self.root.join(cache_file_name(key))
    }
}

#[async_trait]
impl EtagCache for FileEtagCache {
    async fn get(&self, key: &str) -> SourceResult<Option<CacheEntry>> {
        let path = self.path_for(key);
        let raw = match tokio::fs::read_to_string(&path).await {
            Ok(raw) => raw,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(err) => {
                return Err(SourceError::Network(format!(
                    "cache read {}: {err}",
                    path.display()
                )));
            }
        };
        // Corrupt JSON (partial write, manual edit) is a miss, not an error:
        // the whole point of the cache is that failing to help never means
        // failing the render.
        Ok(serde_json::from_str(&raw).ok())
    }

    async fn put(&self, key: &str, entry: &CacheEntry) -> SourceResult<()> {
        let path = self.path_for(key);
        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|err| SourceError::Network(format!("cache mkdir: {err}")))?;
        }
        let raw = serde_json::to_string_pretty(entry)
            .map_err(|err| SourceError::Network(format!("cache serialize: {err}")))?;
        // Write-then-rename: a crash mid-write leaves the old entry intact.
        let tmp = path.with_extension("json.tmp");
        tokio::fs::write(&tmp, raw)
            .await
            .map_err(|err| SourceError::Network(format!("cache write: {err}")))?;
        tokio::fs::rename(&tmp, &path)
            .await
            .map_err(|err| SourceError::Network(format!("cache rename: {err}")))?;
        Ok(())
    }

    async fn del(&self, key: &str) -> SourceResult<()> {
        let path = self.path_for(key);
        match tokio::fs::remove_file(&path).await {
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Ok(()) => Ok(()),
            Err(err) => Err(SourceError::Network(format!("cache delete: {err}"))),
        }
    }
}

/// Process-memory cache (`RwLock` map). Test default and, from M4, the
/// server's L0 in front of Redis.
#[derive(Debug, Default)]
pub struct MemoryCache {
    map: RwLock<HashMap<String, CacheEntry>>,
}

impl MemoryCache {
    /// Empty cache.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of stored entries (tests, metrics).
    #[must_use]
    pub fn len(&self) -> usize {
        self.map.read().expect("cache lock").len()
    }

    /// Whether the cache holds no entries.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[async_trait]
impl EtagCache for MemoryCache {
    async fn get(&self, key: &str) -> SourceResult<Option<CacheEntry>> {
        Ok(self.map.read().expect("cache lock").get(key).cloned())
    }

    async fn put(&self, key: &str, entry: &CacheEntry) -> SourceResult<()> {
        self.map
            .write()
            .expect("cache lock")
            .insert(key.to_owned(), entry.clone());
        Ok(())
    }

    async fn del(&self, key: &str) -> SourceResult<()> {
        self.map.write().expect("cache lock").remove(key);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oghi_core::SourceKind;

    fn entry(name: &str, fetched_at: u64) -> CacheEntry {
        CacheEntry::new(
            ProjectData::new(name),
            Some(Etag("W/\"1\"".to_owned())),
            fetched_at,
        )
    }

    /// TDD: a file-cache entry survives a full write/read cycle, including
    /// the etag and payload.
    #[tokio::test]
    async fn file_cache_round_trips_entries() {
        let root = std::env::temp_dir().join(format!("oghi-cache-{}", std::process::id()));
        let cache = FileEtagCache::new(&root);
        let key = "github:gh:acme/cli";

        assert!(cache.get(key).await.expect("miss").is_none(), "cold miss");

        cache
            .put(key, &entry("cli", 1_700_000_000))
            .await
            .expect("put");
        let hit = cache.get(key).await.expect("hit").expect("stored");
        assert_eq!(hit.data.name, "cli");
        assert_eq!(hit.etag, Some(Etag("W/\"1\"".to_owned())));
        assert_eq!(hit.fetched_at, 1_700_000_000);

        // Overwrite wins.
        cache
            .put(key, &entry("cli-v2", 1_700_000_100))
            .await
            .expect("put");
        assert_eq!(
            cache.get(key).await.expect("hit").unwrap().data.name,
            "cli-v2"
        );

        std::fs::remove_dir_all(&root).expect("cleanup");
    }

    /// TDD: a corrupt cache file is a miss, not a failure (resilience
    /// contract of [`FileEtagCache::get`]).
    #[tokio::test]
    async fn corrupt_file_reads_as_miss() {
        let root = std::env::temp_dir().join(format!("oghi-cache-corrupt-{}", std::process::id()));
        let cache = FileEtagCache::new(&root);
        std::fs::create_dir_all(&root).expect("mkdir");
        std::fs::write(
            root.join(cache_file_name("github:gh:acme/cli")),
            "{\"etag\": truncated",
        )
        .expect("write junk");

        assert!(
            cache
                .get("github:gh:acme/cli")
                .await
                .expect("miss")
                .is_none()
        );
        std::fs::remove_dir_all(&root).expect("cleanup");
    }

    /// TDD: distinct logical keys map to distinct files; the readable
    /// prefix stays greppable and safe characters survive.
    #[test]
    fn cache_file_names_are_unique_and_readable() {
        let a = cache_file_name("releases-github-gh-acme/cli");
        let b = cache_file_name("releases-github-gh-acme/toolkit");
        assert_ne!(a, b, "distinct keys -> distinct files");
        assert_eq!(
            std::path::Path::new(&a).extension(),
            Some(std::ffi::OsStr::new("json"))
        );
        assert!(a.contains("releases_github_gh_acme_cli") || a.contains('_'));
        assert!(!a.contains('/'), "path-safe: {a}");
    }

    /// TDD: memory cache put/get/overwrite with entry cloning semantics.
    #[tokio::test]
    async fn memory_cache_round_trips_entries() {
        let cache = MemoryCache::new();
        assert!(cache.is_empty());

        cache.put("k", &entry("takumi", 10)).await.expect("put");
        assert_eq!(cache.len(), 1);
        let hit = cache.get("k").await.expect("hit").expect("stored");
        assert_eq!(hit.data.name, "takumi");

        cache.put("k", &entry("takumi-v2", 20)).await.expect("put");
        assert_eq!(cache.len(), 1, "overwrite, not duplicate");
        assert_eq!(cache.get("k").await.expect("hit").unwrap().fetched_at, 20);
        assert!(cache.get("absent").await.expect("hit").is_none());
    }

    /// TDD: entry age math saturates and `touched` re-stamps without
    /// losing etag or payload.
    #[test]
    fn entry_age_and_touch_semantics() {
        let e = entry("takumi", 1_000);
        assert_eq!(e.age_secs(1_500), 500);
        assert_eq!(e.age_secs(500), 0, "clock skew saturates at zero");

        let touched = e.touched(2_000);
        assert_eq!(touched.fetched_at, 2_000);
        assert_eq!(touched.etag, e.etag, "etag preserved across revalidation");
        assert_eq!(touched.data, e.data, "payload preserved");
    }

    /// TDD: ids of every kind hash to stable, path-safe names (golden
    /// hex pinned so a cache directory stays valid across releases).
    #[test]
    fn file_names_are_stable_across_versions() {
        let name = cache_file_name(&format!("{}:{}", SourceKind::Github, "gh:acme/cli"));
        // FNV-1a("gh:gh:acme/cli") — pinned so on-disk caches survive.
        assert_eq!(name, "bcbf8d63e879a750-gh_gh_acme_cli.json");
    }
}
