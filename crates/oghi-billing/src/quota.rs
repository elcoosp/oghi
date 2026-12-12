//! Quota counting for oghi (SPEC §6.8): monthly-window counters behind a
//! store trait. The pure [`MemoryQuotaCounter`] powers tests, demos and
//! self-host single-binary deployments; the Redis implementation (production
//! topology, SPEC §5.2) lives in `oghi-server` where I/O belongs.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

/// Which consumable a counter tracks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CounterKind {
    /// Dynamic renders (dashboard/API renders — live-URL cache misses route
    /// here for authenticated users; `304` responses never reach it).
    DynamicRenders,
    /// Audit scans (SPEC §9).
    AuditScans,
}

impl CounterKind {
    /// Stable key fragment (`usage:{user}:{yyyymm}:{kind}`).
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::DynamicRenders => "dynamic_renders",
            Self::AuditScans => "audit_scans",
        }
    }
}

/// Current calendar month in `yyyymm` form (the quota window key).
#[must_use]
pub fn current_window(now: u64) -> String {
    // Days since epoch -> civil date (Howard Hinnant's algorithm).
    let days = i64::try_from(now / 86_400).unwrap_or(0);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}{m:02}")
}

/// Seconds until the current monthly window rolls over (for `429` retry
/// hints and `X-RateLimit-Reset`).
#[must_use]
pub fn window_reset_secs(now: u64) -> u64 {
    let window = current_window(now);
    let year: i64 = window[..4].parse().unwrap_or(1970);
    let month: i64 = window[4..].parse().unwrap_or(1);
    // First day of next month as epoch seconds.
    let (ny, nm) = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    let yy = if nm <= 2 { ny - 1 } else { ny };
    let era = yy.div_euclid(400);
    let yoe = yy - era * 400;
    let mp = if nm > 2 { nm - 3 } else { nm + 9 };
    let doy = (153 * mp + 2) / 5 + 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy - 1;
    let days = era * 146_097 + doe - 719_468;
    u64::try_from(days * 86_400)
        .unwrap_or(u64::MAX)
        .saturating_sub(now)
}

/// Async quota store (one window counter per user/kind).
///
/// Implementations must be atomic per key — two concurrent increments may
/// interleave, but a lost update means a free render, so best-effort atomicity
/// (Redis `INCR`, `Mutex` here) is the contract.
#[async_trait::async_trait]
pub trait QuotaCounter: Send + Sync {
    /// Increments the counter and returns the **new** value.
    ///
    /// # Errors
    /// Implementation-specific I/O failure (surfaced as `500`, never a 429).
    async fn increment(
        &self,
        user: &str,
        kind: CounterKind,
        window: &str,
    ) -> oghi_core::Result<u64>;

    /// Reads the current value without incrementing.
    ///
    /// # Errors
    /// Implementation-specific I/O failure.
    async fn get(&self, user: &str, kind: CounterKind, window: &str) -> oghi_core::Result<u64>;
}

/// Process-local counters — the hermetic default (tests, demos, self-host).
#[derive(Default)]
pub struct MemoryQuotaCounter {
    cells: Mutex<HashMap<String, u64>>,
}

fn cell(user: &str, kind: CounterKind, window: &str) -> String {
    format!("usage:{user}:{}:{window}", kind.as_str())
}

impl MemoryQuotaCounter {
    /// Empty counter table.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

#[async_trait::async_trait]
impl QuotaCounter for MemoryQuotaCounter {
    async fn increment(
        &self,
        user: &str,
        kind: CounterKind,
        window: &str,
    ) -> oghi_core::Result<u64> {
        let mut cells = self.cells.lock().expect("quota mutex");
        let value = cells.entry(cell(user, kind, window)).or_insert(0);
        *value += 1;
        Ok(*value)
    }

    async fn get(&self, user: &str, kind: CounterKind, window: &str) -> oghi_core::Result<u64> {
        let cells = self.cells.lock().expect("quota mutex");
        Ok(cells.get(&cell(user, kind, window)).copied().unwrap_or(0))
    }
}

/// Wall-clock seconds since the Unix epoch (test seam: the caller usually
/// injects its own clock).
#[must_use]
pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    /// TDD: window keys are `yyyymm` of the UTC month.
    #[test]
    fn window_keys_are_calendar_months() {
        // 2026-10-16T20:00:00Z.
        assert_eq!(current_window(1_792_180_800), "202610");
        // 2026-01-01T00:00:00Z.
        assert_eq!(current_window(1_767_225_600), "202601");
        // 2026-12-31T23:59:59Z still December.
        assert_eq!(current_window(1_798_761_599), "202612");
    }

    /// TDD: reset seconds land on the first second of next month.
    #[test]
    fn reset_counts_to_next_month() {
        let now = 1_792_180_800; // 2026-10-16T20:00:00Z.
        let reset = window_reset_secs(now);
        assert_eq!(now + reset, 1_793_491_200, "2026-11-01T00:00:00Z");
    }

    /// TDD: increments are sequential and per (user, kind, window).
    #[tokio::test]
    async fn memory_counter_increments_per_cell() {
        let counter = MemoryQuotaCounter::new();
        assert_eq!(
            counter
                .increment("u1", CounterKind::DynamicRenders, "202610")
                .await
                .unwrap(),
            1
        );
        assert_eq!(
            counter
                .increment("u1", CounterKind::DynamicRenders, "202610")
                .await
                .unwrap(),
            2
        );
        // Different cells stay independent.
        assert_eq!(
            counter
                .increment("u2", CounterKind::DynamicRenders, "202610")
                .await
                .unwrap(),
            1
        );
        assert_eq!(
            counter
                .increment("u1", CounterKind::AuditScans, "202610")
                .await
                .unwrap(),
            1
        );
        assert_eq!(
            counter
                .increment("u1", CounterKind::DynamicRenders, "202611")
                .await
                .unwrap(),
            1
        );
        assert_eq!(
            counter
                .get("u1", CounterKind::DynamicRenders, "202610")
                .await
                .unwrap(),
            2
        );
        assert_eq!(
            counter
                .get("nobody", CounterKind::DynamicRenders, "202610")
                .await
                .unwrap(),
            0
        );
    }
}
