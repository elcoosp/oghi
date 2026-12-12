//! Anonymous-traffic hardening (M7, SPEC §13 "durcissement"): a token-
//! bucket rate limiter in front of the public surfaces.
//!
//! Buckets are keyed by client IP (X-Forwarded-For → X-Real-IP → "direct"
//! for direct connections / oneshot tests) and refilled continuously, so a
//! burst cannot pre-burn a whole window. Dynamic renders and audit scans
//! keep their own **quota** counters (billing); this layer only protects
//! the anonymous paths from abuse:
//!
//! - live image URLs (`/gh/...`, `/npm/...`, permalinks),
//! - the playground preview endpoint (session-free by design),
//! - the OAuth start (credential-stuffing noise).
//!
//! The limiter is deliberately in-memory and process-local: it caps
//! single-node abuse; the CDN and multi-node deployments add their own
//! layers (documented in ADR 29).

use std::collections::HashMap;
use std::sync::Mutex;

use axum::extract::{Request, State};
use axum::http::HeaderMap;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use crate::error::ApiError;
use crate::state::AppState;

/// Which anonymous surface a request belongs to (per-class budgets).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RateClass {
    /// Live image URLs + permalinks (CDN-fronted, generous).
    Images,
    /// Playground preview renders (expensive: full render per call).
    Preview,
    /// OAuth start (tiny budget, blocks credential noise).
    Auth,
}

impl RateClass {
    /// Per-minute budget from the deployment config.
    #[must_use]
    pub fn rpm(self, config: &crate::state::ServerConfig) -> u32 {
        match self {
            Self::Images => config.anonymous_rpm,
            Self::Preview => config.preview_rpm,
            Self::Auth => config.auth_rpm,
        }
    }
}

/// One client's bucket: `tokens` refill at `rpm / 60` per second.
#[derive(Debug, Clone, Copy)]
struct Bucket {
    tokens: f64,
    last_refill: f64,
}

/// In-memory token bucket keyed by `(class, client key)`.
pub struct RateLimiter {
    buckets: Mutex<HashMap<(RateClass, String), Bucket>>,
    now_secs: Box<dyn Fn() -> f64 + Send + Sync>,
}

/// Outcome of one check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// Spend one token and proceed.
    Allowed,
    /// No budget left; retry after this many seconds.
    Limited {
        /// Seconds until the next token (feeds `Retry-After`).
        retry_after_secs: u64,
    },
}

impl RateLimiter {
    /// Builds a limiter reading the wall clock (tests inject their own).
    #[must_use]
    pub fn new() -> Self {
        Self {
            buckets: Mutex::new(HashMap::new()),
            now_secs: Box::new(|| {
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs_f64())
                    .unwrap_or_default()
            }),
        }
    }

    /// Builds a limiter over an injected clock (deterministic tests).
    #[must_use]
    pub fn with_clock(now_secs: Box<dyn Fn() -> f64 + Send + Sync>) -> Self {
        Self {
            buckets: Mutex::new(HashMap::new()),
            now_secs,
        }
    }

    /// Consumes one token for `(class, key)`.
    #[must_use]
    pub fn check(&self, class: RateClass, key: &str, rpm: u32) -> Decision {
        let now = (self.now_secs)();
        let rate = f64::from(rpm.max(1)) / 60.0;
        let capacity = f64::from(rpm.max(1));
        let mut buckets = self.buckets.lock().expect("rate limiter mutex");
        let bucket = buckets.entry((class, key.to_owned())).or_insert(Bucket {
            tokens: capacity,
            last_refill: now,
        });
        // Continuous refill (max `capacity`).
        bucket.tokens = (bucket.tokens + (now - bucket.last_refill) * rate).min(capacity);
        bucket.last_refill = now;
        if bucket.tokens >= 1.0 {
            bucket.tokens -= 1.0;
            Decision::Allowed
        } else {
            let wait = (1.0 - bucket.tokens) / rate;
            // Ceiling is the point; the value is bounded by 60/rpm (f64 math
            // on a small positive range — truncation/sign lints don't apply).
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let retry_after_secs = wait.ceil().max(1.0) as u64;
            Decision::Limited { retry_after_secs }
        }
    }
}

impl Default for RateLimiter {
    fn default() -> Self {
        Self::new()
    }
}

/// Extracts the client key from proxy headers, falling back to "direct".
#[must_use]
pub fn client_key(headers: &HeaderMap) -> String {
    let forwarded = headers
        .get("x-forwarded-for")
        .and_then(|value| value.to_str().ok())
        .and_then(|chain| chain.split(',').next())
        .map(str::trim)
        .filter(|ip| !ip.is_empty());
    let real = headers
        .get("x-real-ip")
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|ip| !ip.is_empty());
    forwarded.or(real).unwrap_or("direct").to_owned()
}

/// The shared middleware body (one class, extracted state).
pub async fn enforce(state: AppState, class: RateClass, request: Request, next: Next) -> Response {
    let headers = request.headers().clone();
    let key = client_key(&headers);
    let rpm = class.rpm(&state.config);
    if let Decision::Limited { retry_after_secs } = state.rate_limiter.check(class, &key, rpm) {
        return limited_response(retry_after_secs);
    }
    next.run(request).await
}

/// Builds the axum middleware for one class (`from_fn` shape); the inner
/// `enforce` takes the extracted `State`.
pub async fn enforce_images(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    enforce(state, RateClass::Images, request, next).await
}

/// Playground preview budget (stricter: full render per call).
pub async fn enforce_preview(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    enforce(state, RateClass::Preview, request, next).await
}

/// OAuth start budget (blocks credential noise).
pub async fn enforce_auth(State(state): State<AppState>, request: Request, next: Next) -> Response {
    enforce(state, RateClass::Auth, request, next).await
}

/// Canonical 429 body + `Retry-After`.
fn limited_response(retry_after_secs: u64) -> Response {
    let mut response = ApiError::rate_limited(retry_after_secs).into_response();
    if let Ok(value) = retry_after_secs.to_string().parse() {
        response
            .headers_mut()
            .insert(axum::http::header::RETRY_AFTER, value);
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::StatusCode;
    use pretty_assertions::assert_eq;
    use std::sync::atomic::{AtomicU64, Ordering};

    /// TDD: the bucket empties then refills with time (deterministic clock).
    #[tokio::test]
    async fn bucket_drains_and_refills() {
        let clock = std::sync::Arc::new(AtomicU64::new(1_000));
        let clock_handle = std::sync::Arc::clone(&clock);
        let limiter = RateLimiter::with_clock(Box::new(move || {
            f64::from(u32::try_from(clock_handle.load(Ordering::Relaxed)).unwrap_or(u32::MAX))
        }));
        // 3 rpm = 3 tokens, refill 1 per 20 s.
        for _ in 0..3 {
            assert_eq!(limiter.check(RateClass::Preview, "a", 3), Decision::Allowed);
        }
        let next = limiter.check(RateClass::Preview, "a", 3);
        assert!(
            matches!(
                next,
                Decision::Limited {
                    retry_after_secs: 20
                }
            ),
            "next token in 20 s: {next:?}"
        );
        // 20 s later the refill buys exactly one more token.
        clock.fetch_add(20, Ordering::Relaxed);
        assert_eq!(limiter.check(RateClass::Preview, "a", 3), Decision::Allowed);
        assert!(matches!(
            limiter.check(RateClass::Preview, "a", 3),
            Decision::Limited { .. }
        ));
    }

    /// TDD: classes and clients are independent buckets.
    #[tokio::test]
    async fn buckets_are_independent() {
        let limiter = RateLimiter::new();
        assert_eq!(limiter.check(RateClass::Images, "a", 1), Decision::Allowed);
        assert!(matches!(
            limiter.check(RateClass::Images, "a", 1),
            Decision::Limited { .. }
        ));
        // Different client: full budget.
        assert_eq!(limiter.check(RateClass::Images, "b", 1), Decision::Allowed);
        // Different class, same client: full budget.
        assert_eq!(limiter.check(RateClass::Preview, "a", 1), Decision::Allowed);
    }

    /// TDD: client key extraction follows the proxy chain.
    #[test]
    fn client_key_prefers_forwarded_for() {
        let mut headers = HeaderMap::new();
        assert_eq!(client_key(&headers), "direct");
        headers.insert("x-real-ip", "203.0.113.9".parse().unwrap());
        assert_eq!(client_key(&headers), "203.0.113.9");
        headers.insert("x-forwarded-for", "198.51.100.7, 10.0.0.1".parse().unwrap());
        assert_eq!(
            client_key(&headers),
            "198.51.100.7",
            "leftmost is the client"
        );
    }

    /// TDD: the 429 body is the canonical error shape.
    #[test]
    fn limited_body_is_canonical() {
        let response = limited_response(7);
        assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
        let retry = response
            .headers()
            .get("retry-after")
            .and_then(|value| value.to_str().ok());
        assert_eq!(retry, Some("7"));
    }

    /// TDD — M7: the live image budget is enforced end-to-end (burst →
    /// 429 with Retry-After; the limiter fires before any registry call).
    #[tokio::test]
    async fn image_burst_hits_429() {
        use axum::body::Body;
        use tower::ServiceExt;

        let mut state = crate::test_support::test_state();
        state.config.anonymous_rpm = 2; // tiny budget for the test
        let router = crate::app(state);

        let mut statuses = Vec::new();
        for _ in 0..4 {
            let response = router
                .clone()
                .oneshot(
                    axum::http::Request::builder()
                        .uri("/gh/acme/rocket.png")
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            statuses.push(response.status());
        }
        // First two pass the limiter (then fail upstream in the sandbox —
        // 502 or 200), the rest are hard 429s.
        assert_eq!(statuses[2], StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(statuses[3], StatusCode::TOO_MANY_REQUESTS);
    }

    /// TDD — M7: authenticated /v1 calls are NOT throttled by the
    /// anonymous limiter (quota accounting governs them).
    #[tokio::test]
    async fn authenticated_render_bypasses_anonymous_limiter() {
        use axum::body::Body;
        use tower::ServiceExt;

        let state = crate::test_support::test_state();
        let (_user, key) = crate::test_support::maker_user_with_key(&state).await;
        let router = crate::app(state);
        for _ in 0..3 {
            let response = router
                .clone()
                .oneshot(
                    axum::http::Request::builder()
                        .method("POST")
                        .uri("/v1/render")
                        .header("authorization", format!("Bearer {key}"))
                        .header("content-type", "application/json")
                        .body(Body::from(r#"{"data":{"name":"acme"}}"#))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_ne!(
                response.status(),
                StatusCode::TOO_MANY_REQUESTS,
                "authenticated calls use quota, not the IP limiter"
            );
        }
    }
}
