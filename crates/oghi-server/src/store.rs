//! Persistence layer: async store traits + the hermetic in-memory
//! implementation. The default build is self-contained (tests, demos,
//! self-host single binary); the SQL schema lives in `migrations/` and the
//! Redis counters behind the `redis` feature (production topology, SPEC §5.2
//! / §7). Store traits are the seam that swaps implementations without
//! touching routes.

use std::collections::HashMap;
use std::sync::Mutex;

use oghi_billing::Tier;
use oghi_core::BrandKit;
use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// Domain records
// ---------------------------------------------------------------------------

/// A dashboard/API user (mirrors `users`, SPEC §7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct User {
    /// Internal id (`usr_…`).
    pub id: String,
    /// GitHub numeric id (unique).
    pub github_id: u64,
    /// GitHub login.
    pub login: String,
    /// Public email (may be empty).
    pub email: Option<String>,
    /// Avatar URL.
    pub avatar_url: Option<String>,
    /// Current tier (flipped by billing webhooks).
    pub tier: Tier,
    /// Lemon Squeezy customer id once known.
    pub lemon_customer_id: Option<u64>,
}

/// An API key record — only the **hash** is stored, never the key itself
/// (mirrors `api_keys`, SPEC §7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiKeyRecord {
    /// Internal id (`key_…`).
    pub id: String,
    /// Owner.
    pub user_id: String,
    /// Display name chosen by the user.
    pub name: String,
    /// SHA-256 hex of the full key.
    pub key_hash: String,
    /// First characters shown in the dashboard (`oghi_ab12…`).
    pub prefix: String,
    /// Last successful use (unix seconds).
    pub last_used_at: Option<u64>,
    /// Set once revoked; revoked keys never authenticate again.
    pub revoked_at: Option<u64>,
}

/// A logged render (mirrors `renders`, SPEC §7 — history kept 90 days).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenderRecord {
    /// Internal id.
    pub id: String,
    /// Owning user (`None` for anonymous live-URL renders).
    pub user_id: Option<String>,
    /// `gh/acme/cli`, `npm/left-pad`, … or `inline` for direct payloads.
    pub source: String,
    /// Template id.
    pub template_id: String,
    /// Resolved theme.
    pub theme: String,
    /// Output extension (`png`, `webp`, …).
    pub format: String,
    /// Whether the payload carried a frame timeline.
    pub animated: bool,
    /// Final width.
    pub width: u32,
    /// Final height.
    pub height: u32,
    /// Render duration in milliseconds (perf tracking, SPEC §16).
    pub duration_ms: u64,
}

/// A Lemon Squeezy subscription row (mirrors `subscriptions`, SPEC §7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubscriptionRecord {
    /// Internal id.
    pub id: String,
    /// Owning user.
    pub user_id: String,
    /// Lemon Squeezy subscription id.
    pub lemon_subscription_id: u64,
    /// Purchased variant id.
    pub variant_id: u64,
    /// Lemon Squeezy status (`active`, `cancelled`, …).
    pub status: String,
}

/// What the stores can fail with — servers map this to `500`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreError(pub String);

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for StoreError {}

/// Fallible store return type.
pub type StoreResult<T> = Result<T, StoreError>;

// ---------------------------------------------------------------------------
// Traits
// ---------------------------------------------------------------------------

/// User accounts (one row per GitHub identity).
#[async_trait::async_trait]
pub trait UserStore: Send + Sync {
    /// Finds a user by GitHub id, creating it on first sight (OAuth JIT
    /// provisioning).
    ///
    /// # Errors
    /// Backend failure.
    async fn find_or_create_by_github(
        &self,
        github_id: u64,
        login: &str,
        email: Option<String>,
        avatar_url: Option<String>,
    ) -> StoreResult<User>;

    /// Fetches one user.
    ///
    /// # Errors
    /// Backend failure.
    async fn get(&self, id: &str) -> StoreResult<Option<User>>;

    /// Updates the tier (billing webhooks).
    ///
    /// # Errors
    /// Unknown user or backend failure.
    async fn set_tier(&self, id: &str, tier: Tier) -> StoreResult<()>;

    /// Stores the Lemon Squeezy customer id after a checkout.
    ///
    /// # Errors
    /// Unknown user or backend failure.
    async fn set_lemon_customer(&self, id: &str, customer_id: u64) -> StoreResult<()>;
}

/// API keys (max 3 active per user, enforced by routes via billing rules).
#[async_trait::async_trait]
pub trait ApiKeyStore: Send + Sync {
    /// Inserts a prepared record.
    ///
    /// # Errors
    /// Backend failure.
    async fn insert(&self, record: ApiKeyRecord) -> StoreResult<()>;

    /// Lists a user's keys (including revoked, for the dashboard table).
    ///
    /// # Errors
    /// Backend failure.
    async fn list(&self, user_id: &str) -> StoreResult<Vec<ApiKeyRecord>>;

    /// Finds the live (non-revoked) record matching a key hash.
    ///
    /// # Errors
    /// Backend failure.
    async fn find_live_by_hash(&self, key_hash: &str) -> StoreResult<Option<ApiKeyRecord>>;

    /// Stamps `last_used_at`.
    ///
    /// # Errors
    /// Backend failure.
    async fn touch(&self, key_id: &str, at: u64) -> StoreResult<()>;

    /// Revokes a key; only the owner's keys are revocable (caller checks).
    ///
    /// # Errors
    /// Backend failure.
    async fn revoke(&self, key_id: &str, user_id: &str, at: u64) -> StoreResult<bool>;
}

/// One Brand Kit per user (SPEC §7 `brand_kits`).
#[async_trait::async_trait]
pub trait BrandKitStore: Send + Sync {
    /// Reads the kit (`None` before first save — templates fall back).
    ///
    /// # Errors
    /// Backend failure.
    async fn get(&self, user_id: &str) -> StoreResult<Option<BrandKit>>;

    /// Upserts the kit.
    ///
    /// # Errors
    /// Backend failure.
    async fn put(&self, user_id: &str, kit: BrandKit) -> StoreResult<()>;
}

/// Render history (append + per-user list, 90-day retention policy).
#[async_trait::async_trait]
pub trait RenderLogStore: Send + Sync {
    /// Appends one record.
    ///
    /// # Errors
    /// Backend failure.
    async fn append(&self, record: RenderRecord) -> StoreResult<()>;

    /// Lists a user's history, newest first, capped.
    ///
    /// # Errors
    /// Backend failure.
    async fn list_by_user(&self, user_id: &str, limit: usize) -> StoreResult<Vec<RenderRecord>>;
}

/// Lemon Squeezy subscriptions (one active row per user in v1).
#[async_trait::async_trait]
pub trait SubscriptionStore: Send + Sync {
    /// Upserts the subscription for a user (webhook path).
    ///
    /// # Errors
    /// Backend failure.
    async fn upsert(
        &self,
        user_id: &str,
        lemon_subscription_id: u64,
        variant_id: u64,
        status: &str,
    ) -> StoreResult<SubscriptionRecord>;

    /// Fetches the user's subscription, if any.
    ///
    /// # Errors
    /// Backend failure.
    async fn get_by_user(&self, user_id: &str) -> StoreResult<Option<SubscriptionRecord>>;
}

/// `Idempotency-Key` cache for `POST /v1/render` (SPEC §6.5): replays the
/// stored response instead of double-rendering.
#[async_trait::async_trait]
pub trait IdempotencyStore: Send + Sync {
    /// Returns the cached response for `(key, scope)` when present.
    ///
    /// # Errors
    /// Backend failure.
    async fn get(&self, key: &str, scope: &str) -> StoreResult<Option<CachedResponse>>;

    /// Stores a response under `(key, scope)` with a TTL.
    ///
    /// # Errors
    /// Backend failure.
    async fn put(
        &self,
        key: &str,
        scope: &str,
        response: CachedResponse,
        ttl_secs: u64,
    ) -> StoreResult<()>;
}

/// A stored idempotent response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedResponse {
    /// HTTP status as u16 (200, …).
    pub status: u16,
    /// `image/png`, `image/webp`, `image/svg+xml`, …
    pub content_type: String,
    /// Exact bytes.
    pub body: Vec<u8>,
}

// ---------------------------------------------------------------------------
// In-memory implementation (hermetic default)
// ---------------------------------------------------------------------------

/// Stored idempotent response + `(stored_at, ttl)` bookkeeping.
type IdempotencyCell = (CachedResponse, u64, u64);

/// Single-process in-memory stores behind one mutex — the default backend.
#[derive(Default)]
pub struct MemoryStores {
    users: Mutex<HashMap<String, User>>,
    keys: Mutex<HashMap<String, ApiKeyRecord>>,
    brand_kits: Mutex<HashMap<String, BrandKit>>,
    renders: Mutex<Vec<RenderRecord>>,
    subscriptions: Mutex<HashMap<String, SubscriptionRecord>>,
    idempotency: Mutex<HashMap<(String, String), IdempotencyCell>>,
    seq: Mutex<u64>,
}

impl MemoryStores {
    /// Empty database.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn next_id(&self, prefix: &str) -> String {
        let mut seq = self.seq.lock().expect("stores mutex");
        *seq += 1;
        format!("{prefix}_{seq}")
    }
}

#[async_trait::async_trait]
impl UserStore for MemoryStores {
    async fn find_or_create_by_github(
        &self,
        github_id: u64,
        login: &str,
        email: Option<String>,
        avatar_url: Option<String>,
    ) -> StoreResult<User> {
        let mut users = self.users.lock().expect("stores mutex");
        if let Some(existing) = users.values().find(|u| u.github_id == github_id) {
            return Ok(existing.clone());
        }
        let user = User {
            id: self.next_id("usr"),
            github_id,
            login: login.to_owned(),
            email,
            avatar_url,
            tier: Tier::Free,
            lemon_customer_id: None,
        };
        users.insert(user.id.clone(), user.clone());
        Ok(user)
    }

    async fn get(&self, id: &str) -> StoreResult<Option<User>> {
        Ok(self.users.lock().expect("stores mutex").get(id).cloned())
    }

    async fn set_tier(&self, id: &str, tier: Tier) -> StoreResult<()> {
        let mut users = self.users.lock().expect("stores mutex");
        users
            .get_mut(id)
            .ok_or_else(|| StoreError(format!("unknown user {id}")))?
            .tier = tier;
        Ok(())
    }

    async fn set_lemon_customer(&self, id: &str, customer_id: u64) -> StoreResult<()> {
        let mut users = self.users.lock().expect("stores mutex");
        users
            .get_mut(id)
            .ok_or_else(|| StoreError(format!("unknown user {id}")))?
            .lemon_customer_id = Some(customer_id);
        Ok(())
    }
}

#[async_trait::async_trait]
impl ApiKeyStore for MemoryStores {
    async fn insert(&self, record: ApiKeyRecord) -> StoreResult<()> {
        self.keys
            .lock()
            .expect("stores mutex")
            .insert(record.id.clone(), record);
        Ok(())
    }

    async fn list(&self, user_id: &str) -> StoreResult<Vec<ApiKeyRecord>> {
        let keys = self.keys.lock().expect("stores mutex");
        let mut mine: Vec<ApiKeyRecord> = keys
            .values()
            .filter(|k| k.user_id == user_id)
            .cloned()
            .collect();
        mine.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(mine)
    }

    async fn find_live_by_hash(&self, key_hash: &str) -> StoreResult<Option<ApiKeyRecord>> {
        let keys = self.keys.lock().expect("stores mutex");
        Ok(keys
            .values()
            .find(|k| k.key_hash == key_hash && k.revoked_at.is_none())
            .cloned())
    }

    async fn touch(&self, key_id: &str, at: u64) -> StoreResult<()> {
        if let Some(key) = self.keys.lock().expect("stores mutex").get_mut(key_id) {
            key.last_used_at = Some(at);
        }
        Ok(())
    }

    async fn revoke(&self, key_id: &str, user_id: &str, at: u64) -> StoreResult<bool> {
        let mut keys = self.keys.lock().expect("stores mutex");
        match keys.get_mut(key_id) {
            Some(key) if key.user_id == user_id => {
                key.revoked_at = Some(at);
                Ok(true)
            }
            _ => Ok(false),
        }
    }
}

#[async_trait::async_trait]
impl BrandKitStore for MemoryStores {
    async fn get(&self, user_id: &str) -> StoreResult<Option<BrandKit>> {
        Ok(self
            .brand_kits
            .lock()
            .expect("stores mutex")
            .get(user_id)
            .cloned())
    }

    async fn put(&self, user_id: &str, kit: BrandKit) -> StoreResult<()> {
        self.brand_kits
            .lock()
            .expect("stores mutex")
            .insert(user_id.to_owned(), kit);
        Ok(())
    }
}

#[async_trait::async_trait]
impl RenderLogStore for MemoryStores {
    async fn append(&self, record: RenderRecord) -> StoreResult<()> {
        let mut renders = self.renders.lock().expect("stores mutex");
        renders.push(record);
        let len = renders.len();
        if len > 10_000 {
            renders.drain(..len - 10_000);
        }
        Ok(())
    }

    async fn list_by_user(&self, user_id: &str, limit: usize) -> StoreResult<Vec<RenderRecord>> {
        let renders = self.renders.lock().expect("stores mutex");
        let mut mine: Vec<RenderRecord> = renders
            .iter()
            .filter(|r| r.user_id.as_deref() == Some(user_id))
            .cloned()
            .collect();
        mine.reverse();
        mine.truncate(limit);
        Ok(mine)
    }
}

#[async_trait::async_trait]
impl SubscriptionStore for MemoryStores {
    async fn upsert(
        &self,
        user_id: &str,
        lemon_subscription_id: u64,
        variant_id: u64,
        status: &str,
    ) -> StoreResult<SubscriptionRecord> {
        let mut subs = self.subscriptions.lock().expect("stores mutex");
        let record = SubscriptionRecord {
            id: self.next_id("sub"),
            user_id: user_id.to_owned(),
            lemon_subscription_id,
            variant_id,
            status: status.to_owned(),
        };
        subs.insert(user_id.to_owned(), record.clone());
        Ok(record)
    }

    async fn get_by_user(&self, user_id: &str) -> StoreResult<Option<SubscriptionRecord>> {
        Ok(self
            .subscriptions
            .lock()
            .expect("stores mutex")
            .get(user_id)
            .cloned())
    }
}

#[async_trait::async_trait]
impl IdempotencyStore for MemoryStores {
    async fn get(&self, key: &str, scope: &str) -> StoreResult<Option<CachedResponse>> {
        let table = self.idempotency.lock().expect("stores mutex");
        let now = oghi_billing::now_unix();
        if let Some((response, stored_at, ttl)) = table.get(&(key.to_owned(), scope.to_owned())) {
            if now.saturating_sub(*stored_at) < *ttl {
                return Ok(Some(response.clone()));
            }
        }
        Ok(None)
    }

    async fn put(
        &self,
        key: &str,
        scope: &str,
        response: CachedResponse,
        ttl_secs: u64,
    ) -> StoreResult<()> {
        let now = oghi_billing::now_unix();
        self.idempotency.lock().expect("stores mutex").insert(
            (key.to_owned(), scope.to_owned()),
            (response, now, ttl_secs),
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    /// TDD: OAuth JIT provisioning returns the same user on repeat logins.
    #[tokio::test]
    async fn user_jit_provisioning_is_idempotent() {
        let stores = MemoryStores::new();
        let first = stores
            .find_or_create_by_github(42, "octocat", None, None)
            .await
            .unwrap();
        let again = stores
            .find_or_create_by_github(42, "octocat", None, None)
            .await
            .unwrap();
        assert_eq!(first, again);
        assert_eq!(first.tier, Tier::Free, "new users start Free");
    }

    /// TDD: tier + customer updates land on the right user.
    #[tokio::test]
    async fn tier_and_customer_updates() {
        let stores = MemoryStores::new();
        let user = stores
            .find_or_create_by_github(7, "kane", None, None)
            .await
            .unwrap();
        stores.set_tier(&user.id, Tier::Pro).await.unwrap();
        stores.set_lemon_customer(&user.id, 9_001).await.unwrap();
        let updated = UserStore::get(&stores, &user.id).await.unwrap().unwrap();
        assert_eq!(updated.tier, Tier::Pro);
        assert_eq!(updated.lemon_customer_id, Some(9_001));
        assert!(stores.set_tier("usr_missing", Tier::Pro).await.is_err());
    }

    /// TDD: keys round-trip by hash; revocation hides them from lookup.
    #[tokio::test]
    async fn api_keys_lifecycle() {
        let stores = MemoryStores::new();
        stores
            .insert(ApiKeyRecord {
                id: "key_1".to_owned(),
                user_id: "usr_1".to_owned(),
                name: "ci".to_owned(),
                key_hash: "deadbeef".to_owned(),
                prefix: "oghi_dead".to_owned(),
                last_used_at: None,
                revoked_at: None,
            })
            .await
            .unwrap();
        let found = stores
            .find_live_by_hash("deadbeef")
            .await
            .unwrap()
            .expect("live key");
        assert_eq!(found.id, "key_1");

        stores.touch("key_1", 1_000).await.unwrap();
        assert!(stores.revoke("key_1", "usr_1", 2_000).await.unwrap());
        assert!(
            stores
                .find_live_by_hash("deadbeef")
                .await
                .unwrap()
                .is_none()
        );
        // Someone else's key is not revocable by this user.
        stores
            .insert(ApiKeyRecord {
                id: "key_2".to_owned(),
                user_id: "usr_2".to_owned(),
                name: "x".to_owned(),
                key_hash: "cafe".to_owned(),
                prefix: "oghi_cafe".to_owned(),
                last_used_at: None,
                revoked_at: None,
            })
            .await
            .unwrap();
        assert!(!stores.revoke("key_2", "usr_1", 3_000).await.unwrap());
    }

    /// TDD: history lists newest-first with a cap.
    #[tokio::test]
    async fn render_history_order_and_cap() {
        let stores = MemoryStores::new();
        for i in 0..5 {
            stores
                .append(RenderRecord {
                    id: format!("r{i}"),
                    user_id: Some("usr_1".to_owned()),
                    source: "gh/a/b".to_owned(),
                    template_id: "repo-classic".to_owned(),
                    theme: "dark".to_owned(),
                    format: "png".to_owned(),
                    animated: false,
                    width: 1200,
                    height: 630,
                    duration_ms: 20,
                })
                .await
                .unwrap();
        }
        let history = stores.list_by_user("usr_1", 3).await.unwrap();
        assert_eq!(history.len(), 3);
        assert_eq!(history[0].id, "r4", "newest first");
    }

    /// TDD: idempotency replays before TTL, misses after.
    #[tokio::test]
    async fn idempotency_ttl_semantics() {
        let stores = MemoryStores::new();
        let cached = CachedResponse {
            status: 200,
            content_type: "image/png".to_owned(),
            body: vec![1, 2, 3],
        };
        IdempotencyStore::put(&stores, "idem-1", "scope", cached, 60)
            .await
            .unwrap();
        assert!(
            IdempotencyStore::get(&stores, "idem-1", "scope")
                .await
                .unwrap()
                .is_some()
        );
        assert!(
            IdempotencyStore::get(&stores, "idem-1", "other")
                .await
                .unwrap()
                .is_none()
        );
        // TTL 0 expires immediately (now - stored_at >= 0).
        IdempotencyStore::put(
            &stores,
            "idem-2",
            "scope",
            CachedResponse {
                status: 200,
                content_type: "image/png".to_owned(),
                body: vec![],
            },
            0,
        )
        .await
        .unwrap();
        assert!(
            IdempotencyStore::get(&stores, "idem-2", "scope")
                .await
                .unwrap()
                .is_none()
        );
    }
}
