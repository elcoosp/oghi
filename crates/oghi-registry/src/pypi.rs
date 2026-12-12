//! `PyPI` registry adapter (SPEC §6.2, P0-8): the public JSON API
//! (`/pypi/{pkg}/json`) with conditional requests.
//!
//! `PyPI` answers `200` with an `ETag` and honors `If-None-Match`; missing
//! packages answer `404`. The API exposes no download counters in the
//! stable document — `downloads` stays `None` (the template renders the
//! version chip without a count-up strip instead of a fake number).

use async_trait::async_trait;
use oghi_core::{ProjectData, SourceId, SourceKind};
use serde_json::Value;

use crate::{Etag, Fetched, Source, SourceError, SourceResult};

/// Default `PyPI` API root.
pub const DEFAULT_API_BASE: &str = "https://pypi.org";

/// PEP 508 package names: letters, digits, `.`, `-`, `_` (normalized
/// comparisons are `PyPI`'s job; we validate the charset only).
///
/// # Errors
/// Returns [`SourceError::InvalidId`] for anything else.
pub fn validate_package_id(id: &str) -> SourceResult<()> {
    let valid = !id.is_empty()
        && id.len() <= 214
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'));
    if !valid {
        return Err(SourceError::InvalidId {
            kind: SourceKind::Pypi,
            id: id.to_owned(),
        });
    }
    Ok(())
}

/// Pure `PyPI` JSON response interpreter (offline-tested).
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
                .map_err(|err| SourceError::Parse(format!("pypi payload: {err}")))?;
            let data = normalize_package(&payload)?;
            Ok(Fetched::Fresh {
                data: Box::new(data),
                etag: etag_header.map(|value| Etag(value.to_owned())),
            })
        }
        404 => Err(SourceError::NotFound("package not found".to_owned())),
        403 | 429 => Err(SourceError::RateLimited { retry_after_secs }),
        other => Err(SourceError::Network(format!("pypi answered {other}"))),
    }
}

/// Normalizes the `PyPI` `/pypi/{pkg}/json` payload (`{ info: {…}, urls:
/// [...], releases: {…} }`).
///
/// # Errors
/// Returns [`SourceError::Parse`] when the payload has no `info` object.
pub fn normalize_package(payload: &Value) -> SourceResult<ProjectData> {
    let info = payload
        .get("info")
        .ok_or_else(|| SourceError::Parse("pypi payload misses `info`".to_owned()))?;
    let name = info
        .get("name")
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| SourceError::Parse("pypi payload misses `info.name`".to_owned()))?;

    // Keywords are a free-form comma/space separated string on `PyPI`.
    let topics: Vec<Value> = info
        .get("keywords")
        .and_then(Value::as_str)
        .map(|keywords| {
            keywords
                .split([',', ' '])
                .map(str::trim)
                .filter(|topic| !topic.is_empty())
                .map(|topic| Value::String(topic.to_owned()))
                .collect()
        })
        .unwrap_or_default();

    // `project_urls` is a map; the homepage wins, then Documentation, then
    // the first https URL (deterministic order via sorted keys).
    let project_urls: Vec<(String, String)> = info
        .get("project_urls")
        .and_then(Value::as_object)
        .map(|map| {
            map.iter()
                .filter_map(|(k, v)| v.as_str().map(|v| (k.clone(), v.to_owned())))
                .collect()
        })
        .unwrap_or_default();
    let url_for = |needle: &str| {
        project_urls
            .iter()
            .find(|(label, _)| label.eq_ignore_ascii_case(needle))
            .map(|(_, url)| url.clone())
    };
    let homepage = info
        .get("home_page")
        .and_then(Value::as_str)
        .filter(|url| url.starts_with("http://") || url.starts_with("https://"))
        .map(str::to_owned)
        .or_else(|| url_for("Homepage"))
        .or_else(|| url_for("homepage"))
        .or_else(|| url_for("Documentation"));

    // `latest_release` is not a concept on `PyPI`; the current version with
    // its upload date (newest file) fills the slot for the release templates.
    let latest_release = info.get("version").and_then(Value::as_str).map(|version| {
        let published_at = payload
            .get("urls")
            .and_then(Value::as_array)
            .and_then(|files| {
                files
                    .iter()
                    .filter_map(|file| file.get("upload_time_iso_8601").and_then(Value::as_str))
                    .min() // oldest file of this release = publication instant
                    .map(|date| date.get(..10).unwrap_or(date).to_owned())
            });
        oghi_core::Release {
            tag: version.to_owned(),
            published_at,
            title: None,
            highlights: Vec::new(),
        }
    });

    Ok(ProjectData {
        name: name.to_owned(),
        description: info
            .get("summary")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .filter(|d| !d.trim().is_empty()),
        version: info
            .get("version")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .filter(|v| !v.trim().is_empty()),
        language: Some("Python".to_owned()),
        license: info
            .get("license")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .filter(|l| !l.trim().is_empty() && l.len() <= 100),
        homepage,
        latest_release,
        registry_meta: serde_json::json!({
            "pypi": {
                "version": info.get("version").and_then(Value::as_str),
                "requires_python": info.get("requires_python").and_then(Value::as_str),
                "project_urls": project_urls,
            },
            "topics": topics,
        }),
        ..ProjectData::default()
    })
}

/// `PyPI` adapter. Cheap to clone; share one instance per process.
#[derive(Debug, Clone)]
pub struct PypiSource {
    api_base: String,
    #[cfg(feature = "http")]
    http: reqwest::Client,
}

impl PypiSource {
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
        format!("{}/pypi/{}/json", self.api_base.trim_end_matches('/'), id)
    }
}

impl Default for PypiSource {
    fn default() -> Self {
        Self::new().expect("pypi http client")
    }
}

#[async_trait]
impl Source for PypiSource {
    fn kind(&self) -> SourceKind {
        SourceKind::Pypi
    }

    /// Conditional `GET /pypi/{pkg}/json`.
    ///
    /// # Errors
    /// See [`SourceError`].
    #[cfg_attr(not(feature = "http"), allow(unused_variables))]
    async fn fetch(&self, id: &SourceId, etag: Option<&Etag>) -> SourceResult<Fetched> {
        if id.kind != SourceKind::Pypi {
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
                "http feature disabled: pypi live fetch unavailable".to_owned(),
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

    /// Realistic `/pypi/requests/json` payload (trimmed to the fields we use).
    const REQUESTS: &str = r#"{
      "info": {
        "name": "requests",
        "version": "2.32.5",
        "summary": "Python HTTP for Humans.",
        "license": "Apache-2.0",
        "home_page": "",
        "project_urls": {
          "Documentation": "https://requests.readthedocs.io",
          "Homepage": "https://requests.readthedocs.io",
          "Source": "https://github.com/psf/requests"
        },
        "keywords": "http,https,clients"
      },
      "urls": [
        { "filename": "requests-2.32.5.tar.gz", "upload_time_iso_8601": "2026-08-10T09:00:00.000000Z" },
        { "filename": "requests-2.32.5-py3-none-any.whl", "upload_time_iso_8601": "2026-08-10T08:59:00.000000Z" }
      ]
    }"#;

    /// TDD: the full payload maps onto the normalized model.
    #[test]
    fn normalizes_full_package_payload() {
        let payload: Value = serde_json::from_str(REQUESTS).expect("fixture");
        let data = normalize_package(&payload).expect("normalizes");
        assert_eq!(data.name, "requests");
        assert_eq!(data.version.as_deref(), Some("2.32.5"));
        assert_eq!(data.description.as_deref(), Some("Python HTTP for Humans."));
        assert_eq!(data.license.as_deref(), Some("Apache-2.0"));
        assert_eq!(data.language.as_deref(), Some("Python"));
        assert_eq!(
            data.homepage.as_deref(),
            Some("https://requests.readthedocs.io")
        );
        assert_eq!(
            data.registry_meta["topics"].as_array().map(Vec::len),
            Some(3)
        );
        let release = data.latest_release.expect("release slot");
        assert_eq!(release.tag, "2.32.5");
        assert_eq!(
            release.published_at.as_deref(),
            Some("2026-08-10"),
            "oldest upload instant = publication date"
        );
    }

    /// TDD: degraded payloads — minimal info, missing info object.
    #[test]
    fn normalizes_degraded_payloads() {
        let payload = serde_json::json!({ "info": { "name": "tiny" } });
        let data = normalize_package(&payload).expect("normalizes");
        assert_eq!(data.name, "tiny");
        assert!(data.version.is_none());
        assert!(data.homepage.is_none());

        let payload = serde_json::json!({ "urls": [] });
        assert_eq!(
            normalize_package(&payload).unwrap_err().code(),
            "source_parse_failure"
        );
    }

    /// TDD: package id validation (PEP 508 charset).
    #[test]
    fn package_id_validation() {
        assert!(validate_package_id("requests").is_ok());
        assert!(validate_package_id("typing-extensions").is_ok());
        assert!(validate_package_id("zope.interface").is_ok());
        for bad in ["", "with space", "acme/rocket", "左", "@scope/pkg"] {
            assert!(
                validate_package_id(bad).is_err(),
                "`{bad}` must be rejected"
            );
        }
    }

    /// TDD: response policy — 200 + etag, 304, 404, 429, 5xx, non-JSON.
    #[test]
    fn interprets_response_statuses() {
        let fresh =
            interpret_response(None, 200, Some("\"W/2.32.5\""), None, REQUESTS).expect("fresh");
        let Fetched::Fresh { etag, data } = &fresh else {
            unreachable!("200 is fresh")
        };
        assert_eq!(etag.as_ref().map(|e| e.0.as_str()), Some("\"W/2.32.5\""));
        assert_eq!(data.name, "requests");

        assert_eq!(
            interpret_response(Some(&Etag("\"W/2.32.5\"".to_owned())), 304, None, None, "")
                .unwrap(),
            Fetched::NotModified
        );
        assert_eq!(
            interpret_response(None, 404, None, None, "Not Found")
                .unwrap_err()
                .code(),
            "source_not_found"
        );
        let err = interpret_response(None, 429, None, Some(12), "{}").unwrap_err();
        assert!(matches!(
            err,
            SourceError::RateLimited {
                retry_after_secs: Some(12)
            }
        ));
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
        let source = PypiSource::new().expect("adapter");
        let id = SourceId::new(SourceKind::Npm, "left-pad");
        assert_eq!(
            source.fetch(&id, None).await.unwrap_err().code(),
            "invalid_source_id"
        );
    }
}
