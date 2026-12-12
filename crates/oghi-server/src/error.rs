//! Canonical API errors (SPEC §6.5): every failure is JSON
//! `{"code", "message", "hint"}` with the right status — no bare strings,
//! no silent 500s.

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::json;

/// Anything a route can fail with.
#[derive(Debug, Clone)]
pub struct ApiError {
    /// Stable machine code (`invalid_request`, `unauthorized`, `quota_exceeded`…).
    pub code: &'static str,
    /// HTTP status.
    pub status: StatusCode,
    /// Human message.
    pub message: String,
    /// Actionable hint (DX contract, SPEC §6.6).
    pub hint: String,
}

impl ApiError {
    /// 400 with a custom message.
    #[must_use]
    pub fn invalid_request(message: impl Into<String>, hint: impl Into<String>) -> Self {
        Self {
            code: "invalid_request",
            status: StatusCode::BAD_REQUEST,
            message: message.into(),
            hint: hint.into(),
        }
    }

    /// 401 — missing/invalid credentials.
    #[must_use]
    pub fn unauthorized(hint: impl Into<String>) -> Self {
        Self {
            code: "unauthorized",
            status: StatusCode::UNAUTHORIZED,
            message: "authentication required".to_owned(),
            hint: hint.into(),
        }
    }

    /// 403 — authenticated but not allowed.
    #[must_use]
    pub fn forbidden(message: impl Into<String>, hint: impl Into<String>) -> Self {
        Self {
            code: "forbidden",
            status: StatusCode::FORBIDDEN,
            message: message.into(),
            hint: hint.into(),
        }
    }

    /// 404.
    #[must_use]
    pub fn not_found(message: impl Into<String>) -> Self {
        Self {
            code: "not_found",
            status: StatusCode::NOT_FOUND,
            message: message.into(),
            hint: "check the resource id and the API version prefix (/v1)".to_owned(),
        }
    }

    /// 429 — quota exhausted; `limit` feeds `X-RateLimit-Limit`.
    #[must_use]
    pub fn quota_exceeded(limit: u32, reset_secs: u64, upgrade_url: &str) -> Self {
        Self {
            code: "quota_exceeded",
            status: StatusCode::TOO_MANY_REQUESTS,
            message: format!("monthly quota exhausted ({limit} dynamic renders)"),
            hint: format!(
                "resets in {reset_secs}s; upgrade at {upgrade_url} or serve cached/304 responses (they never count)"
            ),
        }
    }

    /// 429 — IP-level abuse limit (distinct from per-account quotas).
    #[must_use]
    pub fn rate_limited(retry_after_secs: u64) -> Self {
        Self {
            code: "rate_limited",
            status: StatusCode::TOO_MANY_REQUESTS,
            message: format!("too many requests — retry after {retry_after_secs}s"),
            hint: "the anonymous budget refills continuously; authenticated /v1 calls use the monthly quota instead"
                .to_owned(),
        }
    }

    /// 502 — upstream registry failure.
    #[must_use]
    pub fn upstream(message: impl Into<String>) -> Self {
        Self {
            code: "upstream_error",
            status: StatusCode::BAD_GATEWAY,
            message: message.into(),
            hint: "the registry is rate-limiting or down; cached responses keep serving via stale fallback".to_owned(),
        }
    }

    /// 503 — deployment-time feature not configured (OAuth secrets, …).
    #[must_use]
    pub fn not_configured(what: &str, hint: impl Into<String>) -> Self {
        Self {
            code: "not_configured",
            status: StatusCode::SERVICE_UNAVAILABLE,
            message: format!("{what} is not configured on this deployment"),
            hint: hint.into(),
        }
    }

    /// 500 — internal.
    #[must_use]
    pub fn internal(message: impl Into<String>) -> Self {
        Self {
            code: "internal_error",
            status: StatusCode::INTERNAL_SERVER_ERROR,
            message: message.into(),
            hint: "if this persists, open an issue at https://github.com/oghi-dev/oghi".to_owned(),
        }
    }

    /// 413 — request body over the limit.
    #[must_use]
    pub fn payload_too_large(limit_bytes: usize) -> Self {
        Self {
            code: "payload_too_large",
            status: StatusCode::PAYLOAD_TOO_LARGE,
            message: format!("request body exceeds {limit_bytes} bytes"),
            hint: "inline render payloads stay small; reference a source (gh/owner/repo) instead of embedding data".to_owned(),
        }
    }
}

impl From<oghi_core::CoreError> for ApiError {
    fn from(err: oghi_core::CoreError) -> Self {
        let message = err.to_string();
        match err.code() {
            "unknown_template"
            | "unknown_animation_preset"
            | "invalid_source_id"
            | "invalid_dimensions"
            | "invalid_hex_color"
            | "missing_field" => Self {
                code: "invalid_request",
                status: StatusCode::BAD_REQUEST,
                message,
                hint:
                    "see GET /v1/templates for the catalogue and docs/templates.md for spec fields"
                        .to_owned(),
            },
            _ => Self::internal(message),
        }
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for ApiError {}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let body = Json(json!({
            "error": {
                "code": self.code,
                "message": self.message,
                "hint": self.hint,
            }
        }));
        (self.status, body).into_response()
    }
}

/// Convenience alias for route fallible returns.
pub type ApiResult<T> = Result<T, ApiError>;

#[cfg(test)]
mod tests {
    use super::*;
    use http_body_util::BodyExt;
    use pretty_assertions::assert_eq;

    /// TDD: errors serialize to the canonical `{error: {code, message, hint}}`.
    #[tokio::test]
    async fn errors_serialize_canonically() {
        let response =
            ApiError::invalid_request("bad theme", "use dark|light|auto").into_response();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(json["error"]["code"], "invalid_request");
        assert_eq!(json["error"]["message"], "bad theme");
        assert_eq!(json["error"]["hint"], "use dark|light|auto");
    }

    /// TDD: quota errors carry the upgrade hint (SPEC §6.8 contract).
    #[tokio::test]
    async fn quota_error_carries_upgrade_hint() {
        let err = ApiError::quota_exceeded(30, 86_400, "https://oghi.dev/pricing");
        assert_eq!(err.status, StatusCode::TOO_MANY_REQUESTS);
        let response = err.into_response();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(json["error"]["code"], "quota_exceeded");
        assert!(json["error"]["hint"].as_str().unwrap().contains("upgrade"));
    }

    /// TDD: domain errors map to 400 (bad input) or 500 (real failures).
    #[test]
    fn domain_errors_map_by_code() {
        let err = ApiError::from(oghi_core::CoreError::UnknownTemplate("nope".to_owned()));
        assert_eq!(err.status, StatusCode::BAD_REQUEST);
        let err = ApiError::from(oghi_core::CoreError::RenderFailure("boom".to_owned()));
        assert_eq!(err.status, StatusCode::INTERNAL_SERVER_ERROR);
    }

    /// TDD: body-too-large errors are 413.
    #[test]
    fn payload_limit_is_413() {
        assert_eq!(
            ApiError::payload_too_large(1 << 20).status,
            StatusCode::PAYLOAD_TOO_LARGE
        );
    }

    /// TDD: upstream errors stay 502 with the stale-fallback hint.
    #[test]
    fn upstream_errors_are_502() {
        assert_eq!(
            ApiError::upstream("github down").status,
            StatusCode::BAD_GATEWAY
        );
    }
}
