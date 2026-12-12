//! Response header policy (M8 hardening): security headers on **every**
//! response plus long-lived caching for the hashed SPA assets.
//!
//! Applied as the outermost middleware of the router (after the SPA
//! `nest_service`), so SPA files, canonical API errors and rate-limited
//! 429s all carry the same baseline:
//!
//! - `X-Content-Type-Options: nosniff`, `Referrer-Policy`,
//!   `X-Frame-Options`, `Content-Security-Policy` (the self-hosted Umami
//!   origin is injected into `script-src`/`connect-src` only when
//!   analytics is configured),
//! - `Strict-Transport-Security` **only** for https deployments (dev on
//!   `http://127.0.0.1` stays clean),
//! - `Cache-Control: public, max-age=31536000, immutable` for
//!   `/app/assets/*` (vite content-hashed files).

use axum::extract::{Request, State};
use axum::http::HeaderMap;
use axum::http::HeaderValue;
use axum::http::header;
use axum::middleware::Next;
use axum::response::Response;

use crate::analytics;
use crate::state::AppState;

/// Middleware fn: stamps the header policy onto every response.
pub async fn security_headers(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    let umami_origin = state
        .config
        .analytics
        .as_ref()
        .and_then(|config| analytics::origin_of(&config.script_url));
    let asset_cache = static_asset_cache_control(request.uri().path());

    let mut response = next.run(request).await;
    {
        let headers = response.headers_mut();
        set(headers, header::X_CONTENT_TYPE_OPTIONS, "nosniff");
        set(
            headers,
            header::REFERRER_POLICY,
            "strict-origin-when-cross-origin",
        );
        set(headers, header::X_FRAME_OPTIONS, "SAMEORIGIN");
        let csp = content_security_policy(umami_origin.as_deref());
        set(headers, header::CONTENT_SECURITY_POLICY, &csp);
        if let Some(hsts) = strict_transport_security(&state.config.public_url) {
            set(headers, header::STRICT_TRANSPORT_SECURITY, hsts);
        }
        if let Some(cache) = asset_cache {
            set(headers, header::CACHE_CONTROL, cache);
        }
    }
    response
}

/// Best-effort header stamp (an unparseable value is skipped, never 500s).
fn set(headers: &mut HeaderMap, name: axum::http::HeaderName, value: &str) {
    if let Ok(value) = HeaderValue::from_str(value) {
        headers.insert(name, value);
    }
}

/// The CSP string: `'self'` everywhere; the Umami origin (scheme+host only)
/// widens `script-src` and `connect-src` only when analytics is configured.
#[must_use]
pub fn content_security_policy(umami_origin: Option<&str>) -> String {
    let script_src =
        umami_origin.map_or_else(|| "'self'".to_owned(), |origin| format!("'self' {origin}"));
    let connect_src =
        umami_origin.map_or_else(|| "'self'".to_owned(), |origin| format!("'self' {origin}"));
    format!(
        "default-src 'self'; script-src {script_src}; style-src 'self' 'unsafe-inline'; \
         img-src 'self' data: https:; connect-src {connect_src}; font-src 'self' data:; \
         frame-ancestors 'self'; base-uri 'self'; form-action 'self'"
    )
}

/// HSTS (2 years, includeSubDomains) only for https deployments.
#[must_use]
pub fn strict_transport_security(public_url: &str) -> Option<&'static str> {
    public_url
        .starts_with("https://")
        .then_some("max-age=63072000; includeSubDomains")
}

/// Immutable caching for the vite content-hashed SPA assets.
#[must_use]
pub fn static_asset_cache_control(path: &str) -> Option<&'static str> {
    path.starts_with("/app/assets/")
        .then_some("public, max-age=31536000, immutable")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analytics::AnalyticsConfig;
    use crate::test_support::test_state;
    use axum::body::Body;
    use axum::http::StatusCode;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    /// Reads a header as `&str` (test helper).
    fn header_str<'a>(
        response: &'a axum::response::Response,
        name: &'static str,
    ) -> Option<&'a str> {
        response
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
    }

    /// TDD: every response carries the security baseline (health route).
    #[tokio::test]
    async fn every_response_carries_security_headers() {
        let response = crate::app(test_state())
            .oneshot(
                axum::http::Request::builder()
                    .uri("/health")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            header_str(&response, "x-content-type-options"),
            Some("nosniff")
        );
        assert_eq!(
            header_str(&response, "referrer-policy"),
            Some("strict-origin-when-cross-origin")
        );
        assert_eq!(header_str(&response, "x-frame-options"), Some("SAMEORIGIN"));
        let csp = header_str(&response, "content-security-policy").unwrap_or_default();
        assert!(csp.contains("default-src 'self'"), "{csp}");
        assert!(csp.contains("frame-ancestors 'self'"), "{csp}");
        assert!(
            !csp.contains("umami"),
            "no analytics configured → no injected origin: {csp}"
        );
        // http://127.0.0.1 test deployment → no HSTS.
        assert!(header_str(&response, "strict-transport-security").is_none());
    }

    /// TDD: a configured Umami origin lands inside script-src/connect-src;
    /// an `https` `public_url` turns HSTS on.
    #[tokio::test]
    async fn umami_origin_and_https_hsts_are_injected() {
        let mut state = test_state();
        state.config.analytics = Some(AnalyticsConfig {
            script_url: "https://umami.oghi.dev/script.js".to_owned(),
            website_id: "abc-123".to_owned(),
            server_push: true,
        });
        state.config.public_url = "https://oghi.dev".to_owned();
        let response = crate::app(state)
            .oneshot(
                axum::http::Request::builder()
                    .uri("/v1/public-config")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let csp = header_str(&response, "content-security-policy").unwrap_or_default();
        assert!(
            csp.contains("script-src 'self' https://umami.oghi.dev"),
            "{csp}"
        );
        assert!(
            csp.contains("connect-src 'self' https://umami.oghi.dev"),
            "{csp}"
        );
        assert_eq!(
            header_str(&response, "strict-transport-security"),
            Some("max-age=63072000; includeSubDomains"),
            "https deployment → HSTS"
        );
    }

    /// TDD: hashed SPA assets get the immutable cache policy; the index and
    /// API responses do not.
    #[tokio::test]
    async fn hashed_spa_assets_cache_immutable() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("index.html"), "<html>platform-spa</html>").unwrap();
        let assets = dir.path().join("assets");
        std::fs::create_dir_all(&assets).unwrap();
        std::fs::write(assets.join("app-H4SH.js"), "export {};").unwrap();
        let mut state = test_state();
        state.config.web_dist = Some(dir.path().to_path_buf());
        let router = crate::app(state);

        let response = router
            .clone()
            .oneshot(
                axum::http::Request::builder()
                    .uri("/app/assets/app-H4SH.js")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            header_str(&response, "cache-control"),
            Some("public, max-age=31536000, immutable")
        );

        let response = router
            .oneshot(
                axum::http::Request::builder()
                    .uri("/app/")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert!(
            header_str(&response, "cache-control").is_none_or(|value| !value.contains("immutable")),
            "index.html is never immutable"
        );
    }

    /// TDD (2b): the SPA fallback must not leak files outside the web root
    /// (`../` traversal into the workspace is rejected by `ServeDir`).
    #[tokio::test]
    async fn spa_rejects_path_traversal() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("index.html"), "<html>platform-spa</html>").unwrap();
        let mut state = test_state();
        state.config.web_dist = Some(dir.path().to_path_buf());
        let response = crate::app(state)
            .oneshot(
                axum::http::Request::builder()
                    .uri("/app/../../../Cargo.toml")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let body = String::from_utf8_lossy(&bytes);
        assert!(
            !body.contains("[workspace]"),
            "workspace manifest must not leak: {body}"
        );
    }

    /// TDD: the pure policy builders.
    #[test]
    fn policy_builders() {
        assert!(
            content_security_policy(None).contains("script-src 'self';"),
            "no origin → bare self"
        );
        assert!(
            content_security_policy(Some("http://umami:3000"))
                .contains("script-src 'self' http://umami:3000;")
        );
        assert_eq!(strict_transport_security("http://127.0.0.1:8080"), None);
        assert_eq!(
            strict_transport_security("https://oghi.dev"),
            Some("max-age=63072000; includeSubDomains")
        );
        assert_eq!(
            static_asset_cache_control("/app/assets/app-H4SH.js"),
            Some("public, max-age=31536000, immutable")
        );
        assert_eq!(static_asset_cache_control("/app/"), None);
        assert_eq!(static_asset_cache_control("/health"), None);
    }
}
