//! crates.io registry adapter (SPEC §6.2, P0-8): crate document with
//! versions list → normalized package + latest release.
//!
//! crates.io answers `200` with a strong `ETag` and honors
//! `If-None-Match`; throttling surfaces as `429` (with `Retry-After`).
//! A custom `User-Agent` is mandatory per their API policy — the shared
//! builder already sends one.

use async_trait::async_trait;
use oghi_core::{ProjectData, SourceId, SourceKind};
use serde_json::Value;

use crate::{Etag, Fetched, Source, SourceError, SourceResult};

/// Default crates.io API root.
pub const DEFAULT_API_BASE: &str = "https://crates.io";

/// Crate names: alphanumeric + `-`/`_`, 1..=64 chars, no leading digit-only
/// guards beyond the API's own rules (kept permissive here, strict on 404).
///
/// # Errors
/// Returns [`SourceError::InvalidId`] for anything else.
pub fn validate_crate_id(id: &str) -> SourceResult<()> {
    let valid = !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if !valid {
        return Err(SourceError::InvalidId {
            kind: SourceKind::Crates,
            id: id.to_owned(),
        });
    }
    Ok(())
}

/// Pure crates.io crate-document response interpreter (offline-tested).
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
                .map_err(|err| SourceError::Parse(format!("crates payload: {err}")))?;
            let data = normalize_crate(&payload)?;
            Ok(Fetched::Fresh {
                data: Box::new(data),
                etag: etag_header.map(|value| Etag(value.to_owned())),
            })
        }
        404 => Err(SourceError::NotFound("crate not found".to_owned())),
        403 | 429 => Err(SourceError::RateLimited { retry_after_secs }),
        other => Err(SourceError::Network(format!("crates.io answered {other}"))),
    }
}

/// Normalizes the crates.io `/api/v1/crates/{name}` payload
/// (`{ crate: {…}, versions: [...] }`).
///
/// # Errors
/// Returns [`SourceError::Parse`] when the payload has no `crate` object.
pub fn normalize_crate(payload: &Value) -> SourceResult<ProjectData> {
    let crate_doc = payload
        .get("crate")
        .ok_or_else(|| SourceError::Parse("crates payload misses `crate`".to_owned()))?;
    let name = crate_doc
        .get("name")
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| SourceError::Parse("crates payload misses `crate.name`".to_owned()))?;

    // Newest stable version wins; `max_version` falls back to any prerelease.
    let newest = crate_doc
        .get("max_stable_version")
        .or_else(|| crate_doc.get("max_version"))
        .and_then(Value::as_str)
        .map(str::to_owned);

    // Latest release derived from the newest version's publish date
    // (ISO-8601 truncated to the calendar date for the shared model).
    let latest_release = newest.as_ref().and_then(|num| {
        let version = payload
            .get("versions")?
            .as_array()?
            .iter()
            .find(|v| v.get("num").and_then(Value::as_str) == Some(num.as_str()))?;
        let created = version.get("created_at").and_then(Value::as_str)?;
        Some(oghi_core::Release {
            tag: num.clone(),
            published_at: created.get(..10).map(str::to_owned),
            title: None,
            highlights: Vec::new(),
        })
    });

    let keywords: Vec<Value> = crate_doc
        .get("keywords")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    Ok(ProjectData {
        name: name.to_owned(),
        description: crate_doc
            .get("description")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .filter(|d| !d.trim().is_empty()),
        version: newest,
        language: Some("Rust".to_owned()),
        license: crate_doc
            .get("license")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .filter(|l| !l.trim().is_empty()),
        downloads: crate_doc.get("downloads").and_then(Value::as_u64),
        homepage: crate_doc
            .get("homepage")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .filter(|url| url.starts_with("http://") || url.starts_with("https://")),
        latest_release,
        registry_meta: serde_json::json!({
            "crates": {
                "newest_version": crate_doc.get("max_version").and_then(Value::as_str),
                "newest_stable": crate_doc.get("max_stable_version").and_then(Value::as_str),
                "recent_downloads": crate_doc.get("recent_downloads").and_then(Value::as_u64),
                "repository": crate_doc.get("repository").and_then(Value::as_str),
                "documentation": crate_doc.get("documentation").and_then(Value::as_str),
            },
            "topics": keywords,
        }),
        ..ProjectData::default()
    })
}

/// crates.io adapter. Cheap to clone; share one instance per process.
#[derive(Debug, Clone)]
pub struct CratesSource {
    api_base: String,
    #[cfg(feature = "http")]
    http: reqwest::Client,
}

impl CratesSource {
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

    /// Full URL of one crate document.
    #[must_use]
    pub fn url(&self, id: &str) -> String {
        format!(
            "{}/api/v1/crates/{}",
            self.api_base.trim_end_matches('/'),
            id
        )
    }
}

impl Default for CratesSource {
    fn default() -> Self {
        Self::new().expect("crates http client")
    }
}

#[async_trait]
impl Source for CratesSource {
    fn kind(&self) -> SourceKind {
        SourceKind::Crates
    }

    /// Conditional `GET /api/v1/crates/{name}`.
    ///
    /// # Errors
    /// See [`SourceError`].
    #[cfg_attr(not(feature = "http"), allow(unused_variables))]
    async fn fetch(&self, id: &SourceId, etag: Option<&Etag>) -> SourceResult<Fetched> {
        if id.kind != SourceKind::Crates {
            return Err(SourceError::InvalidId {
                kind: id.kind,
                id: id.id.clone(),
            });
        }
        validate_crate_id(&id.id)?;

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
                "http feature disabled: crates live fetch unavailable".to_owned(),
            ))
        }
    }

    fn normalize(&self, payload: &Value) -> SourceResult<ProjectData> {
        normalize_crate(payload)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    /// Realistic `/api/v1/crates/takumi` payload (shape mirrored; numbers
    /// simplified).
    const TAKUMI_CRATE: &str = r#"{
      "crate": {
        "id": "takumi",
        "name": "takumi",
        "description": "Render your OG image & download it as PNG / JPEG",
        "homepage": "https://takumi.kane.tw",
        "documentation": "https://docs.rs/takumi",
        "repository": "https://github.com/kane50613/takumi",
        "license": "MIT OR Apache-2.0",
        "downloads": 1234567,
        "recent_downloads": 105000,
        "max_stable_version": "0.5.1",
        "max_version": "0.6.0-rc.2",
        "keywords": ["og-image", "rendering", "rust"]
      },
      "versions": [
        { "num": "0.6.0-rc.2", "created_at": "2026-09-30T10:00:00.000000+00:00", "yanked": false },
        { "num": "0.5.1", "created_at": "2026-08-12T08:00:00.000000+00:00", "yanked": false },
        { "num": "0.5.0", "created_at": "2026-07-01T08:00:00.000000+00:00", "yanked": false }
      ],
      "keywords": [
        { "id": "og-image", "keyword": "og-image" },
        { "id": "rendering", "keyword": "rendering" },
        { "id": "rust", "keyword": "rust" }
      ]
    }"#;

    /// TDD: the crate document maps onto the normalized model, including
    /// latest release from the newest version's publish date.
    #[test]
    fn normalizes_full_crate_payload() {
        let payload: Value = serde_json::from_str(TAKUMI_CRATE).expect("fixture");
        let data = normalize_crate(&payload).expect("normalizes");
        assert_eq!(data.name, "takumi");
        // Stable version wins over the prerelease `max_version`.
        assert_eq!(data.version.as_deref(), Some("0.5.1"));
        assert_eq!(data.downloads, Some(1_234_567));
        assert_eq!(data.license.as_deref(), Some("MIT OR Apache-2.0"));
        assert_eq!(data.language.as_deref(), Some("Rust"));
        assert_eq!(
            data.latest_release.as_ref().map(|r| r.tag.as_str()),
            Some("0.5.1")
        );
        assert_eq!(
            data.latest_release
                .as_ref()
                .and_then(|r| r.published_at.as_deref()),
            Some("2026-08-12"),
            "ISO timestamp truncated to the date"
        );
        assert_eq!(data.registry_meta["crates"]["recent_downloads"], 105_000);
        assert_eq!(
            data.registry_meta["topics"].as_array().map(Vec::len),
            Some(3)
        );
    }

    /// TDD: degraded payloads — no versions list (release `None`), no
    /// stable version (falls back to `max_version`), missing crate object.
    #[test]
    fn normalizes_degraded_payloads() {
        let payload = serde_json::json!({
            "crate": { "name": "tiny", "max_version": "0.1.0" }
        });
        let data = normalize_crate(&payload).expect("normalizes");
        assert_eq!(data.version.as_deref(), Some("0.1.0"));
        assert!(data.latest_release.is_none(), "no versions list");

        let payload = serde_json::json!({ "versions": [] });
        assert_eq!(
            normalize_crate(&payload).unwrap_err().code(),
            "source_parse_failure"
        );
    }

    /// TDD: crate id validation.
    #[test]
    fn crate_id_validation() {
        assert!(validate_crate_id("takumi").is_ok());
        assert!(validate_crate_id("tokio-tungstenite_wasm").is_ok());
        for bad in ["", "ta.kumi", "acme/rocket", "with space", "左", "a/b"] {
            assert!(validate_crate_id(bad).is_err(), "`{bad}` must be rejected");
        }
    }

    /// TDD: response policy — 200 + etag, 304, 404, 429 rate limit, 5xx.
    #[test]
    fn interprets_response_statuses() {
        let fresh =
            interpret_response(None, 200, Some("\"v7\""), None, TAKUMI_CRATE).expect("fresh");
        let Fetched::Fresh { etag, data } = &fresh else {
            unreachable!("200 is fresh")
        };
        assert_eq!(etag.as_ref().map(|e| e.0.as_str()), Some("\"v7\""));
        assert_eq!(data.name, "takumi");

        assert_eq!(
            interpret_response(Some(&Etag("\"v7\"".to_owned())), 304, None, None, "").unwrap(),
            Fetched::NotModified
        );
        assert_eq!(
            interpret_response(None, 404, None, None, "{}")
                .unwrap_err()
                .code(),
            "source_not_found"
        );
        let err = interpret_response(None, 429, None, Some(30), "{}").unwrap_err();
        assert!(matches!(
            err,
            SourceError::RateLimited {
                retry_after_secs: Some(30)
            }
        ));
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
        let source = CratesSource::new().expect("adapter");
        let id = SourceId::new(SourceKind::Npm, "left-pad");
        assert_eq!(
            source.fetch(&id, None).await.unwrap_err().code(),
            "invalid_source_id"
        );
    }
}
