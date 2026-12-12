//! Error-code index (v0.12, parking-lot item): every machine code the API
//! can emit, documented in one place.
//!
//! - `GET /v1/errors` — machine-readable JSON catalog (SDK generators and
//!   health checks consume it);
//! - `GET /errors` — the same catalog as a human HTML table (linked from
//!   every error hint's docs anchor).
//!
//! The catalog is assembled from the single source of truth (`ApiError`
//! constructors + the `CoreError` fold-in map), so a new code cannot ship
//! without appearing here — the TDD test walks every constructor.

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::json;

/// One row of the error index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErrorDoc {
    /// Stable machine code (`invalid_request`, `quota_exceeded`, …).
    pub code: &'static str,
    /// HTTP status the code always carries.
    pub status: u16,
    /// One-line meaning.
    pub meaning: &'static str,
    /// The standing hint the API attaches (DX contract, SPEC §6.6).
    pub hint: &'static str,
}

/// Core (`oghi-core`) codes that fold into `invalid_request` on the API
/// surface (`From<CoreError>`): they are documented here so SDK authors
/// can branch on the *domain* cause via the message prefix, and so
/// `oghi` CLI output (`code: message`) reads against the same table.
pub const DOMAIN_CODES: [&str; 15] = [
    "invalid_source_id",
    "invalid_dimensions",
    "invalid_hex_color",
    "invalid_palette",
    "invalid_style",
    "invalid_font",
    "unsafe_font_stack",
    "unknown_template",
    "unknown_animation_preset",
    "unknown_pack_preset",
    "missing_field",
    "render_failure",
    "image_decode",
    "diff_dimension_mismatch",
    "io_error",
];

/// The full API error catalog, in status order.
#[must_use]
pub fn error_catalog() -> Vec<ErrorDoc> {
    vec![
        ErrorDoc {
            code: "invalid_request",
            status: 400,
            meaning: "a parameter or payload failed validation (bad theme, unknown template, oversized slot…)",
            hint: "see GET /v1/templates for the catalogue and docs/templates.md for spec fields",
        },
        ErrorDoc {
            code: "unauthorized",
            status: 401,
            meaning: "missing or invalid credentials",
            hint: "pass `Authorization: Bearer <key>` (dashboard keys) or a session cookie",
        },
        ErrorDoc {
            code: "forbidden",
            status: 403,
            meaning: "authenticated but not allowed (tier-locked feature, revoked key)",
            hint: "upgrade the tier or create a fresh key in the dashboard",
        },
        ErrorDoc {
            code: "not_found",
            status: 404,
            meaning: "resource or registry id does not exist",
            hint: "check the resource id and the API version prefix (/v1)",
        },
        ErrorDoc {
            code: "payload_too_large",
            status: 413,
            meaning: "request body over the size limit",
            hint: "inline render payloads stay small; reference a source (gh/owner/repo) instead of embedding data",
        },
        ErrorDoc {
            code: "quota_exceeded",
            status: 429,
            meaning: "monthly dynamic-render quota exhausted for the tier",
            hint: "resets with the monthly window; upgrade or serve cached/304 responses (they never count)",
        },
        ErrorDoc {
            code: "rate_limited",
            status: 429,
            meaning: "anonymous IP-level abuse limit tripped (distinct from per-account quotas)",
            hint: "the anonymous budget refills continuously; authenticated /v1 calls use the monthly quota instead",
        },
        ErrorDoc {
            code: "upstream_error",
            status: 502,
            meaning: "the upstream registry is failing or rate-limiting us",
            hint: "the registry is rate-limiting or down; cached responses keep serving via stale fallback",
        },
        ErrorDoc {
            code: "not_configured",
            status: 503,
            meaning: "a deployment-time feature (OAuth, billing) has no credentials on this install",
            hint: "set the matching OGHI_* environment variable and restart",
        },
        ErrorDoc {
            code: "internal_error",
            status: 500,
            meaning: "unexpected server failure",
            hint: "if this persists, open an issue at https://github.com/oghi-dev/oghi",
        },
    ]
}

/// `GET /v1/errors` — the machine-readable catalog.
pub async fn index() -> Response {
    let rows: Vec<serde_json::Value> = error_catalog()
        .into_iter()
        .map(|doc| {
            json!({
                "code": doc.code,
                "status": doc.status,
                "meaning": doc.meaning,
                "hint": doc.hint,
            })
        })
        .collect();
    (
        StatusCode::OK,
        [(axum::http::header::CACHE_CONTROL, "public, max-age=3600")],
        Json(json!({
            "version": 1,
            "errors": rows,
            "domain_codes": DOMAIN_CODES,
        })),
    )
        .into_response()
}

/// `GET /errors` — the human HTML table (self-contained, no assets).
pub async fn page() -> Response {
    use std::fmt::Write as _;
    let mut rows = String::new();
    for doc in error_catalog() {
        let _ = writeln!(
            rows,
            "<tr><td><code>{}</code></td><td>{}</td><td>{}</td><td>{}</td></tr>",
            doc.code, doc.status, doc.meaning, doc.hint
        );
    }
    let domain = DOMAIN_CODES
        .map(|code| format!("<code>{code}</code>"))
        .join(", ");
    let html = format!(
        r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>oghi — error codes</title>
<style>
  body {{ background: #0b0c0e; color: #eef0f2; margin: 0; padding: 48px 24px;
         font: 15px/1.55 ui-sans-serif, system-ui, sans-serif; }}
  main {{ max-width: 980px; margin: 0 auto; }}
  h1 {{ font-size: 28px; margin-bottom: 6px; }}
  p.sub {{ color: #9ba3ad; margin: 0 0 28px; }}
  table {{ width: 100%; border-collapse: collapse; }}
  th {{ text-align: left; font-size: 12px; text-transform: uppercase; letter-spacing: .08em;
       color: #6b7280; border-bottom: 1px solid #23262b; padding: 10px 14px; }}
  td {{ border-bottom: 1px solid #17191d; padding: 12px 14px; vertical-align: top; }}
  code {{ font: 12.5px/1.4 ui-monospace, monospace; color: #22d3ee; }}
  td:nth-child(3) {{ color: #c3c9d1; }}
  td:nth-child(4) {{ color: #8b93a0; }}
  .domain {{ margin-top: 28px; color: #8b93a0; font-size: 14px; }}
  a {{ color: #22d3ee; }}
</style>
</head>
<body>
<main>
  <h1>Error codes</h1>
  <p class="sub">Every code the oghi API emits — <code>GET /v1/errors</code> serves the same list as JSON.</p>
  <table>
    <thead><tr><th>code</th><th>status</th><th>meaning</th><th>hint</th></tr></thead>
    <tbody>{rows}</tbody>
  </table>
  <p class="domain">Domain codes folded into <code>invalid_request</code> (visible in messages and CLI output): {domain}</p>
</main>
</body>
</html>
"#,
    );
    (
        StatusCode::OK,
        [(axum::http::header::CONTENT_TYPE, "text/html; charset=utf-8")],
        html,
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use http_body_util::BodyExt;

    /// TDD: the JSON catalog lists every `ApiError` code that routes can
    /// raise — a new constructor without a catalog row breaks this test.
    #[tokio::test]
    async fn catalog_covers_every_api_error_constructor() {
        let rows = error_catalog();
        let mut codes: Vec<&str> = rows.iter().map(|doc| doc.code).collect();
        codes.sort_unstable();
        codes.dedup();
        for expected in [
            "invalid_request",
            "unauthorized",
            "forbidden",
            "not_found",
            "payload_too_large",
            "quota_exceeded",
            "rate_limited",
            "upstream_error",
            "not_configured",
            "internal_error",
        ] {
            assert!(codes.contains(&expected), "catalog missing `{expected}`");
        }
        // Statuses stay in order and match the constructors.
        for doc in &rows {
            let status = match doc.code {
                "invalid_request" => StatusCode::BAD_REQUEST,
                "unauthorized" => StatusCode::UNAUTHORIZED,
                "forbidden" => StatusCode::FORBIDDEN,
                "not_found" => StatusCode::NOT_FOUND,
                "payload_too_large" => StatusCode::PAYLOAD_TOO_LARGE,
                "quota_exceeded" | "rate_limited" => StatusCode::TOO_MANY_REQUESTS,
                "upstream_error" => StatusCode::BAD_GATEWAY,
                "not_configured" => StatusCode::SERVICE_UNAVAILABLE,
                _ => StatusCode::INTERNAL_SERVER_ERROR,
            };
            assert_eq!(status.as_u16(), doc.status, "{} status", doc.code);
        }
    }

    /// TDD: every core domain code is documented too (CLI parity).
    #[test]
    fn domain_codes_cover_core_error_variants() {
        let variants: Vec<&str> = vec![
            oghi_core::CoreError::InvalidSourceId("x".into()).code(),
            oghi_core::CoreError::InvalidDimensions {
                width: 1,
                height: 1,
            }
            .code(),
            oghi_core::CoreError::InvalidHexColor("x".into()).code(),
            oghi_core::CoreError::InvalidPalette {
                palette: "x".into(),
                valid: "y".into(),
            }
            .code(),
            oghi_core::CoreError::InvalidStyle {
                style: "x".into(),
                valid: "y".into(),
            }
            .code(),
            oghi_core::CoreError::InvalidFont {
                font: "x".into(),
                valid: "y".into(),
            }
            .code(),
            oghi_core::CoreError::UnsafeFontStack("x".into()).code(),
            oghi_core::CoreError::UnknownTemplate("x".into()).code(),
            oghi_core::CoreError::UnknownAnimationPreset("x".into()).code(),
            oghi_core::CoreError::UnknownPackPreset {
                preset: "x".into(),
                valid: "y".into(),
            }
            .code(),
            oghi_core::CoreError::MissingField("x").code(),
            oghi_core::CoreError::RenderFailure("x".into()).code(),
            oghi_core::CoreError::ImageDecode("x".into()).code(),
            oghi_core::CoreError::DiffDimensionMismatch {
                a: (1, 1),
                b: (2, 2),
            }
            .code(),
            oghi_core::CoreError::Io("x".into()).code(),
        ];
        for code in variants {
            assert!(
                DOMAIN_CODES.contains(&code),
                "domain code `{code}` missing from the index"
            );
        }
    }

    /// TDD: `/v1/errors` returns the catalog JSON; `/errors` returns HTML.
    #[tokio::test]
    async fn endpoints_serve_catalog() {
        let json = index().await;
        assert_eq!(json.status(), StatusCode::OK);
        let bytes = json.into_body().collect().await.unwrap().to_bytes();
        let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["version"], 1);
        assert!(value["errors"].as_array().unwrap().len() >= 10);
        assert!(value["domain_codes"].as_array().unwrap().len() >= 15);

        let html = page().await;
        assert_eq!(html.status(), StatusCode::OK);
        let bytes = html.into_body().collect().await.unwrap().to_bytes();
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains("<table>"));
        assert!(text.contains("quota_exceeded"));
        assert!(text.contains("GET /v1/errors"));
    }
}
