//! `CocoaPods` registry adapter (P2 wave 2): the Apple-ecosystem dependency
//! manager's trunk API.
//!
//! The trunk answers `GET /api/v1/pods/{name}.json` with the podspec digest
//! and **no** `ETag` — freshness is governed purely by the shared cache
//! TTL. There is no download counter on trunk; cards lean on the summary
//! and version instead.
//!
//! Install line derived downstream from the `cocoapods` `registry_meta`
//! namespace: `pod 'Name', '~> version'` — the Podfile dependency syntax.

use async_trait::async_trait;
use oghi_core::{ProjectData, SourceId, SourceKind};
use serde_json::Value;

use crate::{Etag, Fetched, Source, SourceError, SourceResult};

/// Default `CocoaPods` trunk root.
pub const DEFAULT_API_BASE: &str = "https://cdn.cocoapods.org";

/// `CocoaPods` pod ids: letters, digits, `-` and `_` (the trunk name grammar
/// is broader, but this subset covers the directory); no slashes.
///
/// # Errors
/// Returns [`SourceError::InvalidId`] for anything else.
pub fn validate_pod_id(id: &str) -> SourceResult<()> {
    let valid = !id.is_empty()
        && id.len() <= 80
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if !valid {
        return Err(SourceError::InvalidId {
            kind: SourceKind::Cocoapods,
            id: id.to_owned(),
        });
    }
    Ok(())
}

/// Pure trunk `/api/v1/pods/{name}.json` response interpreter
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
                .map_err(|err| SourceError::Parse(format!("cocoapods payload: {err}")))?;
            let data = normalize_pod(&payload)?;
            Ok(Fetched::Fresh {
                data: Box::new(data),
                etag: etag_header.map(|value| Etag(value.to_owned())),
            })
        }
        404 => Err(SourceError::NotFound("cocoapods pod not found".to_owned())),
        403 | 429 => Err(SourceError::RateLimited { retry_after_secs }),
        other => Err(SourceError::Network(format!("trunk answered {other}"))),
    }
}

/// Normalizes the trunk pod document onto the shared model.
///
/// Trunk ships `version`, `summary`, `description`, `homepage`,
/// `license` (string or `{type}` object) and `authors` (map or string).
///
/// # Errors
/// Returns [`SourceError::Parse`] when the payload has no usable `name`.
pub fn normalize_pod(payload: &Value) -> SourceResult<ProjectData> {
    let name = payload
        .get("name")
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| SourceError::Parse("cocoapods payload misses `name`".to_owned()))?;
    let license = payload.get("license").and_then(|license| {
        license.as_str().map(str::to_owned).or_else(|| {
            license
                .get("type")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
    });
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
            .get("summary")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .filter(|d| !d.trim().is_empty()),
        homepage: homepage.map(str::to_owned),
        license,
        language: Some("Swift".to_owned()),
        registry_meta: serde_json::json!({
            "cocoapods": {
                "name": name,
                "version": payload.get("version"),
                "summary": payload.get("summary"),
                "authors": payload.get("authors"),
                "doc_url": payload.get("doc_url"),
            },
        }),
        ..ProjectData::default()
    })
}

/// `CocoaPods` adapter. Cheap to clone; share one instance per process.
#[derive(Debug, Clone)]
pub struct CocoapodsSource {
    api_base: String,
    #[cfg(feature = "http")]
    http: reqwest::Client,
}

impl CocoapodsSource {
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

    /// Overrides the CDN root (tests point it at an alternative host).
    #[must_use]
    pub fn with_api_base(mut self, api_base: impl Into<String>) -> Self {
        self.api_base = api_base.into();
        self
    }

    /// Full URL of one pod document.
    #[must_use]
    pub fn url(&self, id: &str) -> String {
        format!(
            "{}/api/v1/pods/{}.json",
            self.api_base.trim_end_matches('/'),
            id
        )
    }
}

impl Default for CocoapodsSource {
    fn default() -> Self {
        Self::new().expect("cocoapods http client")
    }
}

#[async_trait]
impl Source for CocoapodsSource {
    fn kind(&self) -> SourceKind {
        SourceKind::Cocoapods
    }

    /// Conditional `GET /api/v1/pods/{name}.json`.
    ///
    /// # Errors
    /// See [`SourceError`].
    #[cfg_attr(not(feature = "http"), allow(unused_variables))]
    async fn fetch(&self, id: &SourceId, etag: Option<&Etag>) -> SourceResult<Fetched> {
        if id.kind != SourceKind::Cocoapods {
            return Err(SourceError::InvalidId {
                kind: id.kind,
                id: id.id.clone(),
            });
        }
        validate_pod_id(&id.id)?;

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
                "http feature disabled: cocoapods live fetch unavailable".to_owned(),
            ))
        }
    }

    fn normalize(&self, payload: &Value) -> SourceResult<ProjectData> {
        normalize_pod(payload)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    /// Realistic trunk `/api/v1/pods/{name}.json` payload.
    const POD_DOC: &str = r#"{
      "name": "Alamofire",
      "version": "5.10.2",
      "summary": "Elegant HTTP Networking in Swift",
      "description": "Alamofire is an HTTP networking library written in Swift.",
      "homepage": "https://github.com/Alamofire/Alamofire",
      "license": { "type": "MIT" },
      "authors": { "Alamofire Software Foundation": "https://alamofire.org" },
      "doc_url": "https://alamofire.github.io/Alamofire/"
    }"#;

    /// TDD: the pod document maps onto the normalized model — object-form
    /// license unwraps to its `type`, summary is the card voice.
    #[test]
    fn normalizes_full_pod_payload() {
        let payload: Value = serde_json::from_str(POD_DOC).expect("fixture");
        let data = normalize_pod(&payload).expect("normalizes");
        assert_eq!(data.name, "Alamofire");
        assert_eq!(data.version.as_deref(), Some("5.10.2"));
        assert_eq!(data.language.as_deref(), Some("Swift"));
        assert_eq!(
            data.description.as_deref(),
            Some("Elegant HTTP Networking in Swift")
        );
        assert_eq!(
            data.homepage.as_deref(),
            Some("https://github.com/Alamofire/Alamofire")
        );
        assert_eq!(
            data.license.as_deref(),
            Some("MIT"),
            "object license unwraps"
        );
    }

    /// TDD: degraded payloads and id validation.
    #[test]
    fn degraded_payloads_and_ids() {
        let payload = serde_json::json!({ "name": "SnapKit", "version": "2.2.1" });
        let data = normalize_pod(&payload).expect("normalizes");
        assert_eq!(data.name, "SnapKit");
        assert!(data.description.is_none());
        assert_eq!(
            normalize_pod(&serde_json::json!({})).unwrap_err().code(),
            "source_parse_failure"
        );

        assert!(validate_pod_id("Alamofire").is_ok());
        assert!(validate_pod_id("SnapKit2").is_ok());
        for bad in ["", "a/b", "a b", "左"] {
            assert!(validate_pod_id(bad).is_err(), "`{bad}` must be rejected");
        }
    }

    /// TDD: response policy — 200 / 304 / 404 / 429 / 5xx / malformed.
    #[test]
    fn interprets_response_statuses() {
        let fresh = interpret_response(None, 200, None, None, POD_DOC).expect("fresh");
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
            interpret_response(None, 429, None, None, "{}")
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
        let source = CocoapodsSource::new().expect("adapter");
        let id = SourceId::new(SourceKind::Npm, "Alamofire");
        assert_eq!(
            source.fetch(&id, None).await.unwrap_err().code(),
            "invalid_source_id"
        );
    }
}
