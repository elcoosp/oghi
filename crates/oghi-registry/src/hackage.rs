//! Hackage registry adapter (P2 wave 2): the Haskell package document.
//!
//! Hackage answers `GET /package/{name}` with JSON when the request sends
//! `Accept: application/json` and does **not** emit an `ETag` on that
//! document — freshness is governed purely by the shared cache TTL.
//!
//! Install line derived downstream from the `hackage` `registry_meta`
//! namespace: the cabal dependency `name == version` (hackage's own copy
//! text; `cabal install name` remains the direct command).

use async_trait::async_trait;
use oghi_core::{ProjectData, SourceId, SourceKind};
use serde_json::Value;

use crate::{Etag, Fetched, Source, SourceError, SourceResult};

/// Default Hackage root.
pub const DEFAULT_API_BASE: &str = "https://hackage.haskell.org";

/// Hackage package ids: lowercase letters, digits and `-` (the cabal name
/// grammar); no slashes.
///
/// # Errors
/// Returns [`SourceError::InvalidId`] for anything else.
pub fn validate_package_id(id: &str) -> SourceResult<()> {
    let valid = !id.is_empty()
        && id.len() <= 80
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if !valid {
        return Err(SourceError::InvalidId {
            kind: SourceKind::Hackage,
            id: id.to_owned(),
        });
    }
    Ok(())
}

/// Pure Hackage `/package/{name}` JSON response interpreter
/// (offline-tested).
///
/// # Errors
/// See [`SourceError`].
pub fn interpret_response(
    request_etag: Option<&Etag>,
    status: u16,
    etag_header: Option<&str>,
    retry_after_secs: Option<u64>,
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
                .map_err(|err| SourceError::Parse(format!("hackage payload: {err}")))?;
            let data = normalize_package(&payload)?;
            Ok(Fetched::Fresh {
                data: Box::new(data),
                etag: etag_header.map(|value| Etag(value.to_owned())),
            })
        }
        404 => Err(SourceError::NotFound(
            "hackage package not found".to_owned(),
        )),
        403 | 429 => Err(SourceError::RateLimited { retry_after_secs }),
        other => Err(SourceError::Network(format!("hackage answered {other}"))),
    }
}

/// Normalizes the Hackage package document onto the shared model.
///
/// `synopsis` is the one-line voice (cards), `description` the long body —
/// only the synopsis reaches the shared core; the rest stays namespaced.
///
/// # Errors
/// Returns [`SourceError::Parse`] when the payload has no usable `name`.
pub fn normalize_package(payload: &Value) -> SourceResult<ProjectData> {
    let name = payload
        .get("name")
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| SourceError::Parse("hackage payload misses `name`".to_owned()))?;
    let homepage = payload
        .get("homepage")
        .and_then(Value::as_str)
        .filter(|url| url.starts_with("http://") || url.starts_with("https://"));

    Ok(ProjectData {
        name: name.to_owned(),
        version: payload
            .get("version")
            .and_then(Value::as_str)
            .map(str::to_owned),
        description: payload
            .get("synopsis")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .filter(|d| !d.trim().is_empty()),
        homepage: homepage.map(str::to_owned),
        license: payload
            .get("license")
            .and_then(Value::as_str)
            .map(str::to_owned),
        language: Some("Haskell".to_owned()),
        registry_meta: serde_json::json!({
            "hackage": {
                "name": name,
                "version": payload.get("version"),
                "synopsis": payload.get("synopsis"),
                "author": payload.get("author"),
                "downloads_recent": payload.get("downloads"),
                "html_url": format!("https://hackage.haskell.org/package/{name}"),
            },
        }),
        ..ProjectData::default()
    })
}

/// Hackage adapter. Cheap to clone; share one instance per process.
#[derive(Debug, Clone)]
pub struct HackageSource {
    api_base: String,
    #[cfg(feature = "http")]
    http: reqwest::Client,
}

impl HackageSource {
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

    /// Full URL of one package document.
    #[must_use]
    pub fn url(&self, id: &str) -> String {
        format!("{}/package/{}", self.api_base.trim_end_matches('/'), id)
    }
}

impl Default for HackageSource {
    fn default() -> Self {
        Self::new().expect("hackage http client")
    }
}

#[async_trait]
impl Source for HackageSource {
    fn kind(&self) -> SourceKind {
        SourceKind::Hackage
    }

    /// Conditional `GET /package/{name}` with the JSON accept header —
    /// Hackage serves HTML to browsers and JSON to API callers.
    ///
    /// # Errors
    /// See [`SourceError`].
    #[cfg_attr(not(feature = "http"), allow(unused_variables))]
    async fn fetch(&self, id: &SourceId, etag: Option<&Etag>) -> SourceResult<Fetched> {
        if id.kind != SourceKind::Hackage {
            return Err(SourceError::InvalidId {
                kind: id.kind,
                id: id.id.clone(),
            });
        }
        validate_package_id(&id.id)?;

        #[cfg(feature = "http")]
        {
            let mut request = self.http.get(self.url(&id.id));
            request = request.header("Accept", "application/json");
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
            interpret_response(etag, status, etag_header.as_deref(), retry_after, &body)
        }
        #[cfg(not(feature = "http"))]
        {
            Err(SourceError::Network(
                "http feature disabled: hackage live fetch unavailable".to_owned(),
            ))
        }
    }

    fn normalize(&self, payload: &Value) -> SourceResult<ProjectData> {
        normalize_package(payload)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    /// Realistic `/package/{name}` JSON payload (accept-header variant).
    const PACKAGE_DOC: &str = r#"{
      "name": "aeson",
      "version": "2.2.3.0",
      "synopsis": "Fast JSON parsing and encoding",
      "description": "JSON (JavaScript Object Notation) is a lightweight, human-readable data-interchange format.",
      "homepage": "https://github.com/haskell/aeson",
      "license": "BSD-3-Clause",
      "author": "Adam Bergmark",
      "downloads": 12800
    }"#;

    /// TDD: the package document maps onto the normalized model.
    #[test]
    fn normalizes_full_package_payload() {
        let payload: Value = serde_json::from_str(PACKAGE_DOC).expect("fixture");
        let data = normalize_package(&payload).expect("normalizes");
        assert_eq!(data.name, "aeson");
        assert_eq!(data.version.as_deref(), Some("2.2.3.0"));
        assert_eq!(data.language.as_deref(), Some("Haskell"));
        assert_eq!(
            data.description.as_deref(),
            Some("Fast JSON parsing and encoding")
        );
        assert_eq!(
            data.homepage.as_deref(),
            Some("https://github.com/haskell/aeson")
        );
        assert_eq!(data.license.as_deref(), Some("BSD-3-Clause"));
        assert_eq!(
            data.registry_meta["hackage"]["html_url"],
            "https://hackage.haskell.org/package/aeson"
        );
    }

    /// TDD: degraded payloads and id validation.
    #[test]
    fn degraded_payloads_and_ids() {
        let payload = serde_json::json!({ "name": "vector", "version": "0.13.1.0" });
        let data = normalize_package(&payload).expect("normalizes");
        assert_eq!(data.name, "vector");
        assert!(data.description.is_none());
        assert_eq!(
            normalize_package(&serde_json::json!({}))
                .unwrap_err()
                .code(),
            "source_parse_failure"
        );

        assert!(validate_package_id("aeson").is_ok());
        assert!(validate_package_id("optparse-applicative").is_ok());
        for bad in ["", "Aeson", "a/b", "with_underscore", "左"] {
            assert!(
                validate_package_id(bad).is_err(),
                "`{bad}` must be rejected"
            );
        }
    }

    /// TDD: response policy — 200 / 304 / 404 / 429 / 5xx / malformed.
    #[test]
    fn interprets_response_statuses() {
        let fresh = interpret_response(None, 200, None, None, PACKAGE_DOC).expect("fresh");
        assert!(fresh.is_fresh());
        assert_eq!(
            interpret_response(Some(&Etag("\"e\"".to_owned())), 304, None, None, "").unwrap(),
            Fetched::NotModified
        );
        assert_eq!(
            interpret_response(None, 404, None, None, "{}")
                .unwrap_err()
                .code(),
            "source_not_found"
        );
        assert_eq!(
            interpret_response(None, 429, None, Some(12), "{}")
                .unwrap_err()
                .code(),
            "source_rate_limited"
        );
        assert_eq!(
            interpret_response(None, 500, None, None, "boom")
                .unwrap_err()
                .code(),
            "source_network_failure"
        );
        assert_eq!(
            interpret_response(None, 200, None, None, "<html>")
                .unwrap_err()
                .code(),
            "source_parse_failure"
        );
    }

    /// TDD: fetch rejects ids of foreign registries before any I/O.
    #[tokio::test]
    async fn fetch_rejects_foreign_kind() {
        let source = HackageSource::new().expect("adapter");
        let id = SourceId::new(SourceKind::Npm, "aeson");
        assert_eq!(
            source.fetch(&id, None).await.unwrap_err().code(),
            "invalid_source_id"
        );
    }
}
