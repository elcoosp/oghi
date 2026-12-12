//! Single-flight dedup for concurrent fetches (M2, SPEC §6.2 / §14).
//!
//! When N tasks request the same source at the same time (a burst of
//! `img.oghi.dev/gh/...` misses, or `oghi watch` racing its poller), exactly
//! one "leader" performs the network fetch while the others subscribe to its
//! outcome — the registry sees one request, not N.
//!
//! Implementation: the flight table maps each key to a **`Weak`** broadcast
//! sender; the leader owns the strong reference inside its future. This is
//! what makes cancellation safe by construction: if the leader's task is
//! dropped mid-flight, its sender drops with it, every follower's `recv`
//! resolves to `Closed` (no hang), and the next caller promotes itself to
//! leader after sweeping the dead entry. No locks are held across `.await`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, Weak};

use tokio::sync::broadcast;

/// Outcome shared between leader and followers. `Clone` is required by the
/// broadcast fan-out (for the registry this is `SourceResult<Fetched>`,
/// whose clone deep-copies the payload — fine on the cold path it guards).
type SharedOutcome = crate::SourceResult<crate::Fetched>;

type Flight = broadcast::Sender<SharedOutcome>;

/// What [`SingleFlight::register`] decided for one caller. Created and
/// dropped entirely inside a **synchronous** function, so no lock guard can
/// ever span an `.await` (the future stays `Send`).
enum Action {
    /// Join the current leader's outcome.
    Follow(broadcast::Receiver<SharedOutcome>),
    /// Execute the future and fan the outcome out.
    Lead(Arc<Flight>, Weak<Flight>),
}

/// Deduplicates concurrent same-key futures: all callers of [`run`] with an
/// equal key share one execution.
#[derive(Debug, Default)]
pub struct SingleFlight {
    inflight: Mutex<HashMap<String, Weak<Flight>>>,
}

impl SingleFlight {
    /// Empty flight table.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Runs `future` as the leader for `key`, or subscribes to the current
    /// leader's outcome when one is already in flight.
    ///
    /// Followers of a cancelled leader receive
    /// [`crate::SourceError::Network`] (never a hang) and sweep the dead
    /// entry, so the *next* caller leads a fresh attempt.
    pub async fn run<F>(&self, key: &str, future: F) -> crate::SourceResult<crate::Fetched>
    where
        F: std::future::Future<Output = SharedOutcome>,
    {
        match self.register(key) {
            Action::Follow(mut rx) => match rx.recv().await {
                Ok(outcome) => outcome,
                Err(broadcast::error::RecvError::Lagged(_)) => Err(crate::SourceError::Network(
                    "single-flight follower lagged behind the leader".to_owned(),
                )),
                Err(broadcast::error::RecvError::Closed) => {
                    // Leader cancelled: sweep the dead entry so the next
                    // caller leads a fresh attempt, then surface a normal
                    // error (never a hang, never a fabricated success).
                    self.sweep_if_dead(key);
                    Err(crate::SourceError::Network(
                        "single-flight leader was cancelled".to_owned(),
                    ))
                }
            },
            Action::Lead(_handle, weak) => self.lead(key, weak, future).await,
        }
    }

    /// Synchronous flight registration: subscribe to a live leader, or
    /// sweep any dead entry and take over as leader. The lock guard never
    /// leaves this function.
    fn register(&self, key: &str) -> Action {
        let mut map = self.inflight.lock().expect("flight lock");
        if let Some(handle) = map.get(key).and_then(Weak::upgrade) {
            return Action::Follow(handle.subscribe());
        }
        map.remove(key);
        let (tx, _) = broadcast::channel(16);
        let handle = Arc::new(tx);
        map.insert(key.to_owned(), Arc::downgrade(&handle));
        Action::Lead(Arc::clone(&handle), Arc::downgrade(&handle))
    }

    /// Removes the entry for `key` when it points at a dead flight (its
    /// strong sender is gone); a live flight is left untouched.
    fn sweep_if_dead(&self, key: &str) {
        let mut map = self.inflight.lock().expect("flight lock");
        if map.get(key).is_some_and(|weak| weak.upgrade().is_none()) {
            map.remove(key);
        }
    }

    /// Leader path: await the future, fan the outcome out, deregister.
    async fn lead<F>(
        &self,
        key: &str,
        handle: Weak<Flight>,
        future: F,
    ) -> crate::SourceResult<crate::Fetched>
    where
        F: std::future::Future<Output = SharedOutcome>,
    {
        let outcome = future.await;
        // Fan out before deregistering so subscribers already inside `recv`
        // receive the value; `send` errs only with zero receivers (harmless).
        if let Some(sender) = handle.upgrade() {
            let _ = sender.send(outcome.clone());
        }
        let mut map = self.inflight.lock().expect("flight lock");
        // Remove only our own entry: a successor may already be leading a
        // new attempt under the same key.
        if map
            .get(key)
            .is_some_and(|stored| Weak::ptr_eq(stored, &handle))
        {
            map.remove(key);
        }
        outcome
    }

    /// Number of tracked flights (tests, metrics; may briefly include dead
    /// entries awaiting their sweep).
    #[must_use]
    pub fn len(&self) -> usize {
        self.inflight.lock().expect("flight lock").len()
    }

    /// Whether nothing is in flight.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Etag, Fetched, SourceError};
    use oghi_core::ProjectData;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn fresh(tag: &str) -> Fetched {
        Fetched::Fresh {
            data: Box::new(ProjectData::new(tag)),
            etag: Some(Etag("\"e\"".to_owned())),
        }
    }

    /// TDD: 32 concurrent callers of the same key produce exactly one
    /// execution, and every caller receives the leader's payload.
    #[tokio::test]
    async fn concurrent_same_key_runs_once() {
        let flights = Arc::new(SingleFlight::new());
        let executions = Arc::new(AtomicUsize::new(0));

        // The leader awaits a gate so followers deterministically join the
        // in-flight window (a fast future would finish before the spawns).
        let gate = Arc::new(tokio::sync::Notify::new());
        let mut tasks = Vec::new();
        for i in 0..32 {
            let flights = Arc::clone(&flights);
            let executions = Arc::clone(&executions);
            let gate = Arc::clone(&gate);
            tasks.push(tokio::spawn(async move {
                flights
                    .run("gh/acme/cli", async {
                        executions.fetch_add(1, Ordering::Relaxed);
                        gate.notified().await;
                        Ok(fresh("cli"))
                    })
                    .await
                    .map(|fetched| (i, fetched))
            }));
        }

        for _ in 0..8 {
            tokio::task::yield_now().await;
        }
        gate.notify_one();

        let mut payloads = Vec::new();
        for task in tasks {
            let (_, fetched) = task.await.expect("join").expect("shared outcome");
            let Fetched::Fresh { data, .. } = fetched else {
                unreachable!("leader produced fresh data")
            };
            payloads.push(data.name);
        }
        assert_eq!(executions.load(Ordering::Relaxed), 1, "one network fetch");
        assert_eq!(payloads.len(), 32, "every caller served");
        assert!(payloads.iter().all(|name| name == "cli"), "shared payload");
        assert_eq!(flights.len(), 0, "flight table drains after completion");
    }

    /// TDD: distinct keys do not dedup against each other.
    #[tokio::test]
    async fn different_keys_run_independently() {
        let flights = SingleFlight::new();
        let executions = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&executions);

        let (a, b) = tokio::join!(
            flights.run("gh/acme/cli", async {
                counter.fetch_add(1, Ordering::Relaxed);
                Ok(fresh("cli"))
            }),
            flights.run("gh/acme/toolkit", async {
                counter.fetch_add(1, Ordering::Relaxed);
                Ok(fresh("toolkit"))
            }),
        );
        a.expect("first");
        b.expect("second");
        assert_eq!(executions.load(Ordering::Relaxed), 2, "no cross-key dedup");
        assert!(flights.is_empty());
    }

    /// TDD: errors propagate to every follower unchanged (no retry storm,
    /// no fabricated success).
    #[tokio::test]
    async fn errors_fan_out_to_followers() {
        let flights = Arc::new(SingleFlight::new());
        let gate = Arc::new(tokio::sync::Notify::new());
        let mut tasks = Vec::new();
        for _ in 0..4 {
            let flights = Arc::clone(&flights);
            let gate = Arc::clone(&gate);
            tasks.push(tokio::spawn(async move {
                flights
                    .run("gh/acme/broken", async {
                        gate.notified().await;
                        Err(SourceError::RateLimited {
                            retry_after_secs: Some(30),
                        })
                    })
                    .await
            }));
        }
        for _ in 0..8 {
            tokio::task::yield_now().await;
        }
        gate.notify_one();

        for task in tasks {
            let err = task.await.expect("join").expect_err("shared error");
            assert_eq!(err.code(), "source_rate_limited");
        }
        assert!(flights.is_empty(), "erroring leader deregisters too");
    }

    /// TDD: a cancelled leader leaves followers with a prompt error (never
    /// a hang) and sweeps the dead entry so the next caller leads fresh.
    #[tokio::test]
    async fn cancelled_leader_does_not_hang_followers() {
        let flights = Arc::new(SingleFlight::new());
        let gate = Arc::new(tokio::sync::Notify::new());

        let leader_flights = Arc::clone(&flights);
        let leader_gate = Arc::clone(&gate);
        let leader = tokio::spawn(async move {
            leader_flights
                .run("gh/acme/drop", async move {
                    leader_gate.notified().await;
                    Ok(fresh("never-resolved"))
                })
                .await
        });

        let follower_flights = Arc::clone(&flights);
        let follower = tokio::spawn(async move {
            follower_flights
                .run("gh/acme/drop", async {
                    unreachable!("follower of a cancelled leader must not execute")
                })
                .await
        });

        for _ in 0..8 {
            tokio::task::yield_now().await;
        }
        leader.abort(); // cancel before the gate releases

        let err = follower
            .await
            .expect("join")
            .expect_err("cancelled -> prompt error");
        assert_eq!(err.code(), "source_network_failure");

        // The follower swept the dead entry; a new caller leads fresh.
        assert!(flights.is_empty(), "dead entry swept: {}", flights.len());
        let outcome = flights
            .run("gh/acme/drop", async { Ok(fresh("recovered")) })
            .await;
        let Fetched::Fresh { data, .. } = outcome.expect("fresh run") else {
            unreachable!("new leader produced fresh data")
        };
        assert_eq!(data.name, "recovered");
    }
}
