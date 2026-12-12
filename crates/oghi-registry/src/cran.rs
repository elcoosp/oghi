//! CRAN registry adapter (P2 wave 2): the R package document from the
//! `crandb` JSON API.
//!
//! `crandb.r-pkg.org` answers `GET /{name}` with the DESCRIPTION metadata
//! as JSON and **no** `ETag` — freshness is governed purely by the shared
//! cache TTL. There is no documented 429; throttling surfaces as network
//! errors and degrades through the normal stale-fallback path.
//!
//! Install line derived downstream from the `cran` `registry_meta`
//! namespace: `install.packages("name")` — CRAN's own copy text.

use async_trait::async_trait;
use oghi_core::{ProjectData, SourceId, SourceKind};
use serde_json::Value;

use crate::{Etag, Fetched, Source, SourceError, SourceResult};

/// Default crandb API root.
pub const DEFAULT_API_BASE: &str = "https://crandb.r-pkg.org";

/// CRAN package ids: letters, digits and `.` (the R name grammar), must
/// start with a letter; no slashes.
///
/// # Errors
/// Returns [`SourceError::InvalidId`] for anything else.
pub fn validate_package_id(id: &str) -> SourceResult<()> {
    let first_ok = id.chars().next().is_some_and(|c| c.is_ascii_alphabetic());
    let valid = !id.is_empty()
        && id.len() <= 64
        && first_ok
        && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '.');
    if !valid {
        return Err(SourceError::InvalidId {
            kind: SourceKind::Cran,
            id: id.to_owned(),
        });
    }
    Ok(())
}

/// Pure crandb `/{name}` response interpreter (offline-tested).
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
                .map_err(|err| SourceError::Parse(format!("cran payload: {err}")))?;
            let data = normalize_package(&payload)?;
            Ok(Fetched::Fresh {
                data: Box::new(data),
                etag: etag_header.map(|value| Etag(value.to_owned())),
            })
        }
        404 => Err(SourceError::NotFound("CRAN package not found".to_owned())),
        429 => Err(SourceError::RateLimited { retry_after_secs }),
        other => Err(SourceError::Network(format!("crandb answered {other}"))),
    }
}

/// Normalizes the crandb document onto the shared model.
///
/// crandb carries DESCRIPTION fields verbatim: `Package` / `Version` /
/// `Description` / `License` / `URL` / `date`. The maintainer line stays in
/// the `cran` namespace (it is an email-mangled string, ugly on cards).
///
/// # Errors
/// Returns [`SourceError::Parse`] when the payload has no usable `Package`.
pub fn normalize_package(payload: &Value) -> SourceResult<ProjectData> {
    let name = payload
        .get("Package")
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| SourceError::Parse("cran payload misses `Package`".to_owned()))?;
    let url = payload
        .get("URL")
        .and_then(Value::as_str)
        .and_then(|field| field.split(',').next())
        .map(str::trim)
        .filter(|url| url.starts_with("http://") || url.starts_with("https://"));

    Ok(ProjectData {
        name: name.to_owned(),
        version: payload
            .get("Version")
            .and_then(Value::as_str)
            .map(str::to_owned),
        description: payload
            .get("Description")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .filter(|d| !d.trim().is_empty()),
        homepage: url.map(str::to_owned),
        license: payload
            .get("License")
            .and_then(Value::as_str)
            .map(str::to_owned),
        language: Some("R".to_owned()),
        registry_meta: serde_json::json!({
            "cran": {
                "name": name,
                "version": payload.get("Version"),
                "date": payload.get("date"),
                "maintainer": payload.get("Maintainer"),
            },
        }),
        ..ProjectData::default()
    })
}

/// CRAN adapter. Cheap to clone; share one instance per process.
#[derive(Debug, Clone)]
pub struct CranSource {
    api_base: String,
    #[cfg(feature = "http")]
    http: reqwest::Client,
}

impl CranSource {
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
        format!("{}/{}", self.api_base.trim_end_matches('/'), id)
    }
}

impl Default for CranSource {
    fn default() -> Self {
        Self::new().expect("cran http client")
    }
}

#[async_trait]
impl Source for CranSource {
    fn kind(&self) -> SourceKind {
        SourceKind::Cran
    }

    /// Conditional `GET /{name}`.
    ///
    /// # Errors
    /// See [`SourceError`].
    #[cfg_attr(not(feature = "http"), allow(unused_variables))]
    async fn fetch(&self, id: &SourceId, etag: Option<&Etag>) -> SourceResult<Fetched> {
        if id.kind != SourceKind::Cran {
            return Err(SourceError::InvalidId {
                kind: id.kind,
                id: id.id.clone(),
            });
        }
        validate_package_id(&id.id)?;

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
            interpret_response(etag, status, etag_header.as_deref(), retry_after, &body)
        }
        #[cfg(not(feature = "http"))]
        {
            Err(SourceError::Network(
                "http feature disabled: cran live fetch unavailable".to_owned(),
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

    /// Realistic crandb `/{name}` payload (DESCRIPTION metadata as JSON).
    const PACKAGE_DOC: &str = r#"{
      "Package": "ggplot2",
      "Version": "3.5.1",
      "Description": "A system for creating graphics based on The Grammar of Graphics.",
      "License": "MIT + file LICENSE",
      "URL": "https://ggplot2.tidyverse.org, https://github.com/tidyverse/ggplot2",
      "Maintainer": "Hadley Wickham <hadley@posit.co>",
      "date": "2026-02-26T18:20:00Z"
    }"#;

    /// TDD: the DESCRIPTION document maps onto the normalized model — the
    /// first `URL` entry wins and the maintainer stays namespaced.
    #[test]
    fn normalizes_full_package_payload() {
        let payload: Value = serde_json::from_str(PACKAGE_DOC).expect("fixture");
        let data = normalize_package(&payload).expect("normalizes");
        assert_eq!(data.name, "ggplot2");
        assert_eq!(data.version.as_deref(), Some("3.5.1"));
        assert_eq!(data.language.as_deref(), Some("R"));
        assert_eq!(
            data.homepage.as_deref(),
            Some("https://ggplot2.tidyverse.org"),
            "first comma-separated URL wins"
        );
        assert_eq!(data.license.as_deref(), Some("MIT + file LICENSE"));
        assert_eq!(
            data.registry_meta["cran"]["maintainer"],
            "Hadley Wickham <hadley@posit.co>"
        );
    }

    /// TDD: degraded payloads and id validation (R grammar: letter-first).
    #[test]
    fn degraded_payloads_and_ids() {
        let payload = serde_json::json!({ "Package": "dplyr", "Version": "1.1.4" });
        let data = normalize_package(&payload).expect("normalizes");
        assert_eq!(data.name, "dplyr");
        assert!(data.description.is_none());
        assert_eq!(
            normalize_package(&serde_json::json!({ "Version": "1.0" }))
                .unwrap_err()
                .code(),
            "source_parse_failure"
        );

        assert!(validate_package_id("ggplot2").is_ok());
        assert!(validate_package_id("data.table").is_ok());
        for bad in ["", "1table", "_r", "a-b", "a/b", "左"] {
            assert!(
                validate_package_id(bad).is_err(),
                "`{bad}` must be rejected"
            );
        }
    }

    /// TDD: response policy — 200 / 304 / 404 / 5xx / malformed.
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
            interpret_response(None, 503, None, None, "down")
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
        let source = CranSource::new().expect("adapter");
        let id = SourceId::new(SourceKind::Npm, "ggplot2");
        assert_eq!(
            source.fetch(&id, None).await.unwrap_err().code(),
            "invalid_source_id"
        );
    }
}
