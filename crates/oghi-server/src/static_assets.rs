//! Embedded first-party scripts for the server-rendered surfaces.
//!
//! The strict CSP (`script-src 'self'`, no `unsafe-inline`) forbids the
//! previous inline `<script>` blocks and `onsubmit`/`onclick` handler
//! attributes, so the playground and dashboard logic ships as tiny
//! same-origin assets compiled into the binary (the ADR-36 font pattern:
//! zero external fetches, offline-friendly).

use axum::extract::Path;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};

/// Playground form logic (binds to `#form`, replaces `onsubmit`).
pub(crate) const PLAYGROUND_JS: &str = include_str!("../assets/playground.js");

/// Dashboard interactions (API keys + Brand Kit forms).
pub(crate) const DASHBOARD_JS: &str = include_str!("../assets/dashboard.js");

/// Serves the embedded scripts under `/static/{file}`. The match is an
/// exact-name allowlist — there is no traversal or user-controlled path
/// surface here.
pub(crate) async fn serve(Path(file): Path<String>) -> Response {
    match file.as_str() {
        "playground.js" => javascript(PLAYGROUND_JS),
        "dashboard.js" => javascript(DASHBOARD_JS),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

/// Small, hash-stable scripts: an hourly cache is plenty and keeps
/// fresh deployments a restart away from every client.
fn javascript(body: &'static str) -> Response {
    (
        [
            (header::CONTENT_TYPE, "text/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, "public, max-age=3600"),
        ],
        body,
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tower::ServiceExt;

    /// The two first-party scripts are served with the right content type
    /// (the strict CSP requires real `text/javascript` responses).
    #[tokio::test]
    async fn static_scripts_are_served() {
        let app = crate::app(crate::test_support::test_state());
        for name in ["playground.js", "dashboard.js"] {
            let response = app
                .clone()
                .oneshot(
                    axum::http::Request::builder()
                        .uri(format!("/static/{name}"))
                        .body(axum::body::Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::OK, "{name}");
            assert_eq!(
                response.headers().get(header::CONTENT_TYPE).unwrap(),
                "text/javascript; charset=utf-8",
                "{name}"
            );
        }
    }

    /// Unknown script names 404 — the route is an allowlist, not a file
    /// server (no traversal surface).
    #[tokio::test]
    async fn unknown_script_names_404() {
        let app = crate::app(crate::test_support::test_state());
        for name in ["../Cargo.toml", "secret.js", "playground.js%00"] {
            let response = app
                .clone()
                .oneshot(
                    axum::http::Request::builder()
                        .uri(format!("/static/{name}"))
                        .body(axum::body::Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::NOT_FOUND, "{name}");
        }
    }
}
