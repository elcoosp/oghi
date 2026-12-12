//! Privacy-friendly product analytics (self-hosted [Umami](https://umami.is)).
//!
//! Three pieces live here:
//! 1. [`AnalyticsClient`] — the outbound half: fire-and-forget server-side
//!    events for the funnel moments the browser cannot see (API renders,
//!    asset-pack fetches, live image serves). Events go to Umami's
//!    `/api/send` endpoint carrying the original visitor's `User-Agent` /
//!    `X-Forwarded-For` so attribution lands on the right session. A
//!    dropped send never blocks or fails a request.
//! 2. Same-origin proxying — `/analytics/{rest}` forwards a tight
//!    whitelist (`script.js`, `api/send`, `api/collect`) to the
//!    self-hosted instance, so tracking runs first-party: no third-party
//!    endpoint, no cookies, and ad-blockers keying on the analytics host
//!    stay quiet.
//! 3. Bootstrap plumbing — `GET /v1/bootstrap` (route in
//!    [`crate::routes::analytics`]) hands the SPA its runtime analytics
//!    configuration; unset environment simply reports `null`.
//!
//! Umami is cookieless and filters bot user-agents server-side, so social
//! crawler image fetches are intentionally not counted as events — the
//! funnel counts what humans and CI actually do.

use axum::body::Bytes;
use axum::http::{HeaderMap, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use serde_json::Value;
use std::time::Duration;

/// Paths the same-origin analytics proxy forwards to the instance.
const PROXY_WHITELIST: [&str; 3] = ["script.js", "api/send", "api/collect"];
/// Request headers forwarded with a proxied call (session attribution:
/// language, referrer and the visitor identity Umami needs).
const FORWARD_REQUEST_HEADERS: [&str; 5] = [
    "content-type",
    "user-agent",
    "x-forwarded-for",
    "accept-language",
    "referer",
];
/// Response headers copied back from the analytics origin.
const FORWARD_RESPONSE_HEADERS: [&str; 3] = ["content-type", "cache-control", "x-umami-cache"];

/// Runtime analytics configuration handed to the platform SPA.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AnalyticsBootstrap {
    /// Tracker script path on this origin (same-origin proxy).
    pub script: String,
    /// Umami website id (public by design — it identifies the site, never a user).
    pub website_id: String,
}

/// Visitor attribution captured from the original inbound request.
///
/// Server-side events replay these so Umami attributes the event to the
/// session that actually triggered it, instead of collapsing everything
/// onto the server's own identity.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VisitorInfo {
    /// The original `User-Agent` (browser, CLI or CI runner).
    pub user_agent: Option<String>,
    /// First hop of `X-Forwarded-For` (the edge-proxy client address).
    pub ip: Option<String>,
}

impl VisitorInfo {
    /// Extracts visitor identity from inbound request headers.
    #[must_use]
    pub fn from_headers(headers: &HeaderMap) -> Self {
        let ip = headers
            .get("x-forwarded-for")
            .and_then(|value| value.to_str().ok())
            .and_then(|chain| chain.split(',').next())
            .map(str::trim)
            .filter(|ip| !ip.is_empty())
            .map(str::to_owned);
        let user_agent = headers
            .get(axum::http::header::USER_AGENT)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        Self { user_agent, ip }
    }
}

/// Outbound client for the self-hosted analytics instance.
///
/// Clone-cheap (`reqwest::Client` is an internal `Arc`); every route holds
/// one via [`crate::ServerConfig`].
pub struct AnalyticsClient {
    http: reqwest::Client,
    base_url: String,
    website_id: String,
    hostname: String,
}

impl std::fmt::Debug for AnalyticsClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AnalyticsClient")
            .field("base_url", &self.base_url)
            .field("website_id", &self.website_id)
            .field("hostname", &self.hostname)
            .finish_non_exhaustive()
    }
}

impl Clone for AnalyticsClient {
    fn clone(&self) -> Self {
        Self {
            http: self.http.clone(),
            base_url: self.base_url.clone(),
            website_id: self.website_id.clone(),
            hostname: self.hostname.clone(),
        }
    }
}

impl AnalyticsClient {
    /// Builds a client from deployment configuration.
    ///
    /// `public_url` seeds the event hostname (what the dashboard groups
    /// sessions by). Returns `None` only when the HTTP stack cannot boot,
    /// which simply disables analytics.
    #[must_use]
    pub fn new(base_url: &str, website_id: &str, public_url: &str) -> Option<Self> {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(2))
            .timeout(Duration::from_secs(5))
            .build()
            .ok()?;
        Some(Self {
            http,
            base_url: base_url.trim_end_matches('/').to_owned(),
            website_id: website_id.to_owned(),
            hostname: hostname_of(public_url),
        })
    }

    /// The SPA-facing half of the configuration.
    #[must_use]
    pub fn bootstrap(&self) -> AnalyticsBootstrap {
        AnalyticsBootstrap {
            script: "/analytics/script.js".to_owned(),
            website_id: self.website_id.clone(),
        }
    }

    /// True when `path` is on the proxy whitelist.
    #[must_use]
    pub fn proxyable(path: &str) -> bool {
        PROXY_WHITELIST.contains(&path)
    }

    /// Forwards a whitelisted analytics request to the instance.
    ///
    /// Only the attribution headers ride along; cookies never leave this
    /// origin. The upstream is operator-configured (`OGHI_ANALYTICS_BASE_URL`),
    /// never request-controlled, so this is not an open proxy.
    pub async fn proxy(
        &self,
        method: &Method,
        path: &str,
        headers: &HeaderMap,
        body: Bytes,
    ) -> Response {
        if !Self::proxyable(path) {
            return (StatusCode::NOT_FOUND, "analytics path not proxied").into_response();
        }
        let url = format!("{}/{}", self.base_url, path);
        let mut request = self.http.request(method.clone(), &url);
        for name in FORWARD_REQUEST_HEADERS {
            if let Some(value) = headers.get(name).cloned() {
                request = request.header(name, value);
            }
        }
        if method == Method::POST && !body.is_empty() {
            request = request.body(body.to_vec());
        }
        let response = match request.send().await {
            Ok(response) => response,
            Err(err) => {
                return (
                    StatusCode::BAD_GATEWAY,
                    format!("analytics upstream unreachable: {err}"),
                )
                    .into_response();
            }
        };
        let status =
            StatusCode::from_u16(response.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
        let mut builder = Response::builder().status(status);
        for name in FORWARD_RESPONSE_HEADERS {
            if let Some(value) = response.headers().get(name).cloned() {
                builder = builder.header(name, value);
            }
        }
        match response.bytes().await {
            Ok(bytes) => builder
                .body(axum::body::Body::from(bytes))
                .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response()),
            Err(err) => (
                StatusCode::BAD_GATEWAY,
                format!("analytics upstream truncated: {err}"),
            )
                .into_response(),
        }
    }

    /// Fire-and-forget server-side event; never blocks or fails the caller.
    ///
    /// The spawn is the API: analytics may lag, degrade or vanish without
    /// touching the render path's latency budget (SPEC §16).
    pub fn track(&self, visitor: VisitorInfo, name: &str, data: Value) {
        let client = self.clone();
        let name = name.to_owned();
        tokio::spawn(async move {
            if let Err(err) = client.send_event(visitor, &name, data).await {
                tracing::debug!(error = %err, event = %name, "analytics event dropped");
            }
        });
    }

    /// Synchronous twin of [`AnalyticsClient::track`] (tests + rare
    /// critical-path callers that want the failure surfaced).
    ///
    /// # Errors
    /// Network failures and non-2xx upstream responses, as strings.
    pub async fn send_event(
        &self,
        visitor: VisitorInfo,
        name: &str,
        data: Value,
    ) -> Result<(), String> {
        let mut payload = serde_json::json!({
            "website": self.website_id,
            "hostname": self.hostname,
            "url": "/server",
            "name": name,
            "data": data,
        });
        if let Some(user_agent) = visitor.user_agent.clone() {
            payload["userAgent"] = Value::String(user_agent.clone());
        }
        if let Some(ip) = visitor.ip.clone() {
            payload["ip"] = Value::String(ip);
        }
        let mut request = self
            .http
            .post(format!("{}/api/send", self.base_url))
            .header("content-type", "application/json");
        if let Some(user_agent) = visitor.user_agent {
            request = request.header("user-agent", user_agent);
        }
        if let Some(ip) = visitor.ip {
            request = request.header("x-forwarded-for", ip);
        }
        // Umami's wire format: { "payload": {…}, "type": "event" }.
        let envelope = serde_json::json!({ "payload": payload, "type": "event" });
        let response = request
            .body(envelope.to_string())
            .send()
            .await
            .map_err(|err| err.to_string())?;
        if !response.status().is_success() {
            return Err(format!("analytics send status {}", response.status()));
        }
        Ok(())
    }
}

/// Hostname (no scheme, no path) of a configured public URL.
fn hostname_of(public_url: &str) -> String {
    public_url
        .split("://")
        .nth(1)
        .unwrap_or(public_url)
        .split(['/', '?', '#'])
        .next()
        .filter(|host| !host.is_empty())
        .unwrap_or("localhost")
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::Router;
    use axum::http::HeaderValue;
    use axum::routing::any;
    use std::sync::Arc;
    use tokio::sync::Mutex;

    /// What the capture server saw, one entry per request.
    #[derive(Debug, Clone)]
    struct Captured {
        method: String,
        path: String,
        body: Vec<u8>,
        content_type: Option<String>,
        user_agent: Option<String>,
    }

    type Log = Arc<Mutex<Vec<Captured>>>;

    /// Boots a tiny axum server on an ephemeral port that records every
    /// request; returns its base URL and the capture log.
    async fn capture_server() -> (String, Log) {
        let log: Log = Arc::new(Mutex::new(Vec::new()));
        let handler_log = Arc::clone(&log);
        let app = Router::new().route(
            "/{*rest}",
            any(
                move |method: Method,
                      path: axum::extract::Path<String>,
                      headers: HeaderMap,
                      body: Bytes| {
                    let log = Arc::clone(&handler_log);
                    async move {
                        log.lock().await.push(Captured {
                            method: method.to_string(),
                            path: path.0,
                            body: body.to_vec(),
                            content_type: headers
                                .get("content-type")
                                .and_then(|value| value.to_str().ok())
                                .map(str::to_owned),
                            user_agent: headers
                                .get(axum::http::header::USER_AGENT)
                                .and_then(|value| value.to_str().ok())
                                .map(str::to_owned),
                        });
                        axum::http::Response::builder()
                            .status(200)
                            .header("content-type", "application/javascript")
                            .header("cache-control", "public, max-age=86400")
                            .body("captured-upstream".to_owned())
                            .unwrap()
                    }
                },
            ),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind ephemeral");
        let addr = listener.local_addr().expect("addr");
        tokio::spawn(async move {
            axum::serve(listener, app).await.expect("serve");
        });
        (format!("http://{addr}"), log)
    }

    /// Waits until the log holds `count` entries (events are spawned).
    async fn await_log(log: &Log, count: usize) -> Vec<Captured> {
        for _ in 0..100 {
            let entries = log.lock().await;
            if entries.len() >= count {
                return entries.clone();
            }
            drop(entries);
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("capture log never reached {count} entries");
    }

    #[test]
    fn visitor_info_reads_identity_headers() {
        let mut headers = HeaderMap::new();
        headers.insert(
            axum::http::header::USER_AGENT,
            HeaderValue::from_static("oghi-cli/0.1"),
        );
        headers.insert(
            "x-forwarded-for",
            HeaderValue::from_static("203.0.113.7, 10.0.0.1"),
        );
        let visitor = VisitorInfo::from_headers(&headers);
        assert_eq!(visitor.user_agent.as_deref(), Some("oghi-cli/0.1"));
        assert_eq!(visitor.ip.as_deref(), Some("203.0.113.7"));

        assert_eq!(
            VisitorInfo::from_headers(&HeaderMap::new()),
            VisitorInfo::default()
        );
    }

    #[test]
    fn hostname_strips_scheme_and_path() {
        assert_eq!(hostname_of("https://oghi.dev/app"), "oghi.dev");
        assert_eq!(hostname_of("http://127.0.0.1:8080"), "127.0.0.1:8080");
        assert_eq!(hostname_of("nonsense"), "nonsense");
        assert_eq!(hostname_of("https://"), "localhost");
    }

    #[test]
    fn proxy_whitelist_is_tight() {
        assert!(AnalyticsClient::proxyable("script.js"));
        assert!(AnalyticsClient::proxyable("api/send"));
        assert!(AnalyticsClient::proxyable("api/collect"));
        // No arbitrary forwarding: the proxy is not an open relay.
        assert!(!AnalyticsClient::proxyable("api/websites"));
        assert!(!AnalyticsClient::proxyable("../etc/passwd"));
        assert!(!AnalyticsClient::proxyable("settings"));
    }

    #[tokio::test]
    async fn proxy_forwards_whitelisted_paths_to_the_upstream() {
        let (base, log) = capture_server().await;
        let client = AnalyticsClient::new(&base, "site-id", "https://oghi.dev").expect("client");

        let response = client
            .proxy(&Method::GET, "script.js", &HeaderMap::new(), Bytes::new())
            .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()["content-type"], "application/javascript");
        assert_eq!(response.headers()["cache-control"], "public, max-age=86400");
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body");
        assert_eq!(&body[..], b"captured-upstream");

        let entries = await_log(&log, 1).await;
        assert_eq!(entries[0].method, "GET");
        assert_eq!(entries[0].path, "script.js");
    }

    #[tokio::test]
    async fn proxy_rejects_non_whitelisted_paths_without_touching_upstream() {
        let (base, log) = capture_server().await;
        let client = AnalyticsClient::new(&base, "site-id", "https://oghi.dev").expect("client");

        let response = client
            .proxy(
                &Method::GET,
                "api/websites",
                &HeaderMap::new(),
                Bytes::new(),
            )
            .await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert!(log.lock().await.is_empty(), "upstream never called");
    }

    #[tokio::test]
    async fn send_event_posts_umami_payload_with_visitor_identity() {
        let (base, log) = capture_server().await;
        let client = AnalyticsClient::new(&base, "site-id-42", "https://oghi.dev").expect("client");

        client
            .send_event(
                VisitorInfo {
                    user_agent: Some("oghi-cli/0.1".to_owned()),
                    ip: Some("203.0.113.7".to_owned()),
                },
                "api_render",
                serde_json::json!({ "template": "repo-classic", "tier": "maker" }),
            )
            .await
            .expect("send ok");

        let entries = await_log(&log, 1).await;
        assert_eq!(entries[0].path, "api/send");
        assert_eq!(entries[0].content_type.as_deref(), Some("application/json"));
        assert_eq!(entries[0].user_agent.as_deref(), Some("oghi-cli/0.1"));
        let payload: Value = serde_json::from_slice(&entries[0].body).expect("json");
        assert_eq!(payload["type"], "event");
        assert_eq!(payload["payload"]["website"], "site-id-42");
        assert_eq!(payload["payload"]["hostname"], "oghi.dev");
        assert_eq!(payload["payload"]["name"], "api_render");
        assert_eq!(payload["payload"]["url"], "/server");
        assert_eq!(payload["payload"]["data"]["template"], "repo-classic");
        assert_eq!(payload["payload"]["userAgent"], "oghi-cli/0.1");
        assert_eq!(payload["payload"]["ip"], "203.0.113.7");
    }

    #[tokio::test]
    async fn track_never_blocks_and_survives_a_dead_upstream() {
        // Nothing listens on the reserved documentation port.
        let client = AnalyticsClient::new("http://127.0.0.1:1", "site-id", "https://oghi.dev")
            .expect("client");
        // Fire-and-forget: returns immediately, error only logged.
        client.track(
            VisitorInfo::default(),
            "live_image",
            serde_json::json!({ "source": "gh/o/r" }),
        );
        // The explicit twin surfaces the failure for tests.
        let err = client
            .send_event(VisitorInfo::default(), "live_image", serde_json::json!({}))
            .await;
        assert!(err.is_err(), "dead upstream must surface on send_event");
    }

    #[test]
    fn bootstrap_carries_same_origin_paths() {
        let client = AnalyticsClient::new("http://umami:3000", "site-1", "https://oghi.dev")
            .expect("client");
        let bootstrap = client.bootstrap();
        assert_eq!(bootstrap.script, "/analytics/script.js");
        assert_eq!(bootstrap.website_id, "site-1");
    }
}
