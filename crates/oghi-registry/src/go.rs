//! Go module proxy adapter (ROADMAP-COMPONENTS Part 2, P0): module
//! version document from `proxy.golang.org`.
//!
//! The proxy answers `200` with `{"Version": …, "Time": …}` for
//! `/@latest` and does **not** emit `ETag`s — freshness is governed purely
//! by the shared cache TTL. Descriptions are not part of the proxy
//! contract; templates degrade gracefully (SPEC §6.4 empty states).
//!
//! Install command derived downstream from the `go` `registry_meta`
//! namespace: `go get {module}`.

use async_trait::async_trait;
use oghi_core::{ProjectData, SourceId, SourceKind};
use serde_json::Value;

use crate::{Etag, Fetched, Source, SourceError, SourceResult};

/// Default Go module proxy root.
pub const DEFAULT_API_BASE: &str = "https://proxy.golang.org";

/// Go module paths: slash-separated segments; the first segment of a
/// domain-rooted module carries dots (`github.com/owner/repo`). Standard-library
/// and single-segment paths (`golang.org/x` style second segments) are
/// accepted; characters are URL-safe ASCII.
///
/// # Errors
/// Returns [`SourceError::InvalidId`] for anything else.
pub fn validate_module_id(id: &str) -> SourceResult<()> {
    let valid = !id.is_empty()
        && id.len() <= 255
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/'))
        && !id.starts_with('/')
        && !id.ends_with('/')
        && !id.contains('@');
    if !valid {
        return Err(SourceError::InvalidId {
            kind: SourceKind::Go,
            id: id.to_owned(),
        });
    }
    Ok(())
}

/// Pure Go proxy response interpreter (offline-tested).
///
/// `module` is the source id the request was made for — the proxy payload
/// does not echo the module path back, so the caller supplies it.
///
/// # Errors
/// See [`SourceError`].
pub fn interpret_response(
    request_etag: Option<&Etag>,
    status: u16,
    etag_header: Option<&str>,
    retry_after_secs: Option<u64>,
    module: &str,
    body: &str,
) -> SourceResult<Fetched> {
    match status {
        304 => {
            if request_etag.is_some() {
                Ok(Fetched::NotModified)
            } else {
                Err(SourceError::Network(
                    "unexpected 304 without a request etag".to_owned(),
                ))
            }
        }
        200 => {
            let payload: Value = serde_json::from_str(body)
                .map_err(|err| SourceError::Parse(format!("go proxy payload: {err}")))?;
            let data = normalize_module(module, &payload)?;
            Ok(Fetched::Fresh {
                data: Box::new(data),
                etag: etag_header.map(|value| Etag(value.to_owned())),
            })
        }
        404 => Err(SourceError::NotFound("module not found".to_owned())),
        403 | 429 => Err(SourceError::RateLimited { retry_after_secs }),
        other => Err(SourceError::Network(format!("go proxy answered {other}"))),
    }
}

/// Normalizes the Go proxy `/@latest` payload (`{"Version", "Time"}`).
///
/// The module path is the identity (carried by the caller); the latest
/// version maps onto the shared `version` core and becomes the latest
/// release; `Time` stays in the `go` namespace of `registry_meta`.
///
/// # Errors
/// Returns [`SourceError::Parse`] when the payload carries no version.
pub fn normalize_module(module: &str, payload: &Value) -> SourceResult<ProjectData> {
    let version = payload
        .get("Version")
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| SourceError::Parse("go proxy payload misses `Version`".to_owned()))?;

    Ok(ProjectData {
        name: module.to_owned(),
        version: Some(version.to_owned()),
        latest_release: Some(oghi_core::Release {
            tag: version.to_owned(),
            published_at: payload
                .get("Time")
                .and_then(Value::as_str)
                .map(|time| time.get(..10).unwrap_or(time).to_owned()),
            title: None,
            highlights: Vec::new(),
        }),
        registry_meta: serde_json::json!({
            "go": {
                "module": module,
                "latest": version,
                "time": payload.get("Time").and_then(Value::as_str),
            },
        }),
        ..ProjectData::default()
    })
}

/// Go module proxy adapter. Cheap to clone; share one instance per
/// process.
#[derive(Debug, Clone)]
pub struct GoSource {
    api_base: String,
    #[cfg(feature = "http")]
    http: reqwest::Client,
}

impl GoSource {
    /// Builds the adapter.
    ///
    /// # Errors
    /// Returns [`SourceError::Network`] when the HTTP client cannot be
    /// constructed (TLS backend failure).
    pub fn new() -> SourceResult<Self> {
        #[cfg(feature = "http")]
        let http = reqwest::Client::builder()
            .user_agent(concat!(
                "oghi/",
                env!("CARGO_PKG_VERSION"),
                " (+https://oghi.dev)"
            ))
            .timeout(std::time::Duration::from_secs(10))
            .build()
            .map_err(|err| SourceError::Network(err.to_string()))?;
        Ok(Self {
            api_base: DEFAULT_API_BASE.to_owned(),
            #[cfg(feature = "http")]
            http,
        })
    }

    /// Overrides the API root (tests point it at an alternative host).
    #[must_use]
    pub fn with_api_base(mut self, api_base: impl Into<String>) -> Self {
        self.api_base = api_base.into();
        self
    }

    /// Full URL of one module `@latest` document (module path escaped per
    /// the proxy's case-encoding rules — uppercase letters become `!x`).
    #[must_use]
    pub fn url(&self, id: &str) -> String {
        let encoded: String = id
            .chars()
            .map(|c| {
                if c.is_ascii_uppercase() {
                    format!("!{}", c.to_ascii_lowercase())
                } else {
                    c.to_string()
                }
            })
            .collect();
        format!("{}/{}@latest", self.api_base.trim_end_matches('/'), encoded)
    }
}

impl Default for GoSource {
    fn default() -> Self {
        Self::new().expect("go http client")
    }
}

#[async_trait]
impl Source for GoSource {
    fn kind(&self) -> SourceKind {
        SourceKind::Go
    }

    /// Conditional `GET /{module}/@latest`.
    ///
    /// # Errors
    /// See [`SourceError`].
    #[cfg_attr(not(feature = "http"), allow(unused_variables))]
    async fn fetch(&self, id: &SourceId, etag: Option<&Etag>) -> SourceResult<Fetched> {
        if id.kind != SourceKind::Go {
            return Err(SourceError::InvalidId {
                kind: id.kind,
                id: id.id.clone(),
            });
        }
        validate_module_id(&id.id)?;

        #[cfg(feature = "http")]
        {
            let mut request = self.http.get(self.url(&id.id));
            if let Some(etag) = etag {
                request = request.header("If-None-Match", etag.0.clone());
            }
            let response = request
                .send()
                .await
                .map_err(|err| SourceError::Network(err.to_string()))?;
            let status = response.status().as_u16();
            let etag_header = response
                .headers()
                .get("ETag")
                .and_then(|value| value.to_str().ok())
                .map(str::to_owned);
            let retry_after = response
                .headers()
                .get("Retry-After")
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.parse::<u64>().ok());
            let body = response.text().await.map_err(|err| {
                SourceError::Network(format!("reading body after {status}: {err}"))
            })?;
            interpret_response(
                etag,
                status,
                etag_header.as_deref(),
                retry_after,
                &id.id,
                &body,
            )
        }
        #[cfg(not(feature = "http"))]
        {
            Err(SourceError::Network(
                "http feature disabled: go live fetch unavailable".to_owned(),
            ))
        }
    }

    fn normalize(&self, payload: &Value) -> SourceResult<ProjectData> {
        // The raw payload may carry the module under `Module` (fetch path
        // rehydration); without it the identity is unknown and empty.
        let module = payload
            .get("Module")
            .and_then(Value::as_str)
            .unwrap_or_default();
        normalize_module(module, payload)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    /// Realistic `/@latest` payload.
    const LIPGLOSS_LATEST: &str = r#"{
      "Version": "v1.1.0",
      "Time": "2026-09-30T18:44:12Z"
    }"#;

    /// TDD: the `@latest` payload maps onto the normalized model — version
    /// becomes the shared core, `Time` becomes the release date.
    #[test]
    fn normalizes_latest_payload() {
        let payload: Value = serde_json::from_str(LIPGLOSS_LATEST).expect("fixture");
        let data =
            normalize_module("github.com/charmbracelet/lipgloss", &payload).expect("normalizes");
        assert_eq!(data.name, "github.com/charmbracelet/lipgloss");
        assert_eq!(data.version.as_deref(), Some("v1.1.0"));
        assert_eq!(
            data.latest_release.as_ref().map(|r| r.tag.as_str()),
            Some("v1.1.0")
        );
        assert_eq!(
            data.latest_release
                .as_ref()
                .and_then(|r| r.published_at.as_deref()),
            Some("2026-09-30"),
            "RFC-3339 timestamp truncated to the date"
        );
        assert_eq!(
            data.registry_meta["go"]["module"],
            "github.com/charmbracelet/lipgloss"
        );
        assert_eq!(data.registry_meta["go"]["time"], "2026-09-30T18:44:12Z");
    }

    /// TDD: degraded payloads — no `Time` (release date `None`), missing
    /// `Version` is a parse error.
    #[test]
    fn normalizes_degraded_payloads() {
        let payload = serde_json::json!({ "Version": "v0.1.0" });
        let data = normalize_module("example.com/mod", &payload).expect("normalizes");
        assert_eq!(data.version.as_deref(), Some("v0.1.0"));
        assert!(
            data.latest_release
                .as_ref()
                .and_then(|r| r.published_at.as_deref())
                .is_none(),
            "no Time"
        );

        assert_eq!(
            normalize_module("example.com/mod", &serde_json::json!({}))
                .unwrap_err()
                .code(),
            "source_parse_failure"
        );
    }

    /// TDD: module path validation + uppercase case-encoding in URLs.
    #[test]
    fn module_id_validation_and_url_escaping() {
        assert!(validate_module_id("github.com/charmbracelet/lipgloss").is_ok());
        assert!(validate_module_id("golang.org/x/text").is_ok());
        assert!(validate_module_id("rsc.io/quote").is_ok());
        for bad in [
            "",
            "/leading",
            "trailing/",
            "mod@v1",
            "with space/mod",
            "左/mod",
        ] {
            assert!(validate_module_id(bad).is_err(), "`{bad}` must be rejected");
        }

        let source = GoSource::new().expect("adapter");
        assert_eq!(
            source.url("github.com/BurntSushi/toml"),
            "https://proxy.golang.org/github.com/!burnt!sushi/toml@latest",
            "uppercase segments are case-encoded per proxy rules"
        );
    }

    /// TDD: response policy — 200 + etag passthrough, 304, 404, 429,
    /// 5xx, malformed JSON.
    #[test]
    fn interprets_response_statuses() {
        let fresh = interpret_response(
            None,
            200,
            Some("\"v/2\""),
            None,
            "github.com/charmbracelet/lipgloss",
            LIPGLOSS_LATEST,
        )
        .expect("fresh");
        let Fetched::Fresh { etag, data } = &fresh else {
            unreachable!("200 is fresh")
        };
        assert_eq!(etag.as_ref().map(|e| e.0.as_str()), Some("\"v/2\""));
        assert_eq!(data.name, "github.com/charmbracelet/lipgloss");

        assert_eq!(
            interpret_response(
                Some(&Etag("\"v/2\"".to_owned())),
                304,
                None,
                None,
                "example.com/mod",
                "",
            )
            .unwrap(),
            Fetched::NotModified
        );
        assert_eq!(
            interpret_response(
                None,
                404,
                None,
                None,
                "example.com/mod",
                "not found: module"
            )
            .unwrap_err()
            .code(),
            "source_not_found"
        );
        let err =
            interpret_response(None, 429, None, Some(15), "example.com/mod", "{}").unwrap_err();
        assert!(matches!(
            err,
            SourceError::RateLimited {
                retry_after_secs: Some(15)
            }
        ));
        assert_eq!(
            interpret_response(None, 410, None, None, "example.com/mod", "gone")
                .unwrap_err()
                .code(),
            "source_network_failure"
        );
        assert_eq!(
            interpret_response(None, 200, None, None, "example.com/mod", "<html>")
                .unwrap_err()
                .code(),
            "source_parse_failure"
        );
    }

    /// TDD: fetch rejects ids of foreign registries before any I/O.
    #[tokio::test]
    async fn fetch_rejects_foreign_kind() {
        let source = GoSource::new().expect("adapter");
        let id = SourceId::new(SourceKind::Github, "charmbracelet/lipgloss");
        assert_eq!(
            source.fetch(&id, None).await.unwrap_err().code(),
            "invalid_source_id"
        );
    }
}
