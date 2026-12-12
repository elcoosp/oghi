//! Redis-backed quota counters (`redis` feature) — the production topology
//! per SPEC §5.2/§7: atomic `INCR` per `usage:{user}:{kind}:{yyyymm}` cell.
//! The default build stays hermetic (see [`oghi_billing::MemoryQuotaCounter`]).

use oghi_billing::{CounterKind, QuotaCounter};
use oghi_core::Result;
use redis::AsyncCommands;

/// Counters on a Redis connection manager (pool handled by the manager).
pub struct RedisQuotaCounter {
    connection: redis::aio::ConnectionManager,
}

impl RedisQuotaCounter {
    /// Connects to `url` (`redis://host:6379`).
    ///
    /// # Errors
    /// Connection failure (surfaced at boot; the server fails fast rather
    /// than silently mis-counting quota).
    pub async fn connect(url: &str) -> oghi_core::Result<Self> {
        let client = redis::Client::open(url)
            .map_err(|err| oghi_core::CoreError::RenderFailure(format!("redis client: {err}")))?;
        let connection = redis::aio::ConnectionManager::new(client)
            .await
            .map_err(|err| oghi_core::CoreError::RenderFailure(format!("redis connect: {err}")))?;
        Ok(Self { connection })
    }

    fn cell(user: &str, kind: CounterKind, window: &str) -> String {
        format!("usage:{user}:{}:{window}", kind.as_str())
    }
}

#[async_trait::async_trait]
impl QuotaCounter for RedisQuotaCounter {
    async fn increment(&self, user: &str, kind: CounterKind, window: &str) -> Result<u64> {
        let mut connection = self.connection.clone();
        let value: u64 = connection
            .incr(Self::cell(user, kind, window), 1u64)
            .await
            .map_err(|err| oghi_core::CoreError::RenderFailure(format!("redis incr: {err}")))?;
        // Windows roll monthly; the TTL is the safety net for orphan cells.
        let _: () = connection
            .expire(Self::cell(user, kind, window), 40 * 86_400)
            .await
            .map_err(|err| oghi_core::CoreError::RenderFailure(format!("redis expire: {err}")))?;
        Ok(value)
    }

    async fn get(&self, user: &str, kind: CounterKind, window: &str) -> Result<u64> {
        let mut connection = self.connection.clone();
        let value: Option<u64> = connection
            .get(Self::cell(user, kind, window))
            .await
            .map_err(|err| oghi_core::CoreError::RenderFailure(format!("redis get: {err}")))?;
        Ok(value.unwrap_or(0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// TDD (offline): the cell key layout is pinned — dashboards and the
    /// purge tooling read the same cells.
    #[test]
    fn cell_keys_match_spec_layout() {
        assert_eq!(
            RedisQuotaCounter::cell("usr_1", CounterKind::DynamicRenders, "202610"),
            "usage:usr_1:dynamic_renders:202610"
        );
        assert_eq!(
            RedisQuotaCounter::cell("usr_1", CounterKind::AuditScans, "202610"),
            "usage:usr_1:audit_scans:202610"
        );
    }
}
