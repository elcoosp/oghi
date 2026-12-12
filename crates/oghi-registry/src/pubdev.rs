//! `pub.dev` registry adapter (ROADMAP-COMPONENTS P2 wave 2): the Dart /
//! Flutter package document.
//!
//! `pub.dev` answers `GET /api/packages/{name}` with the full version list
//! and **no** `ETag` — freshness is governed purely by the shared cache TTL.
//! The payload's `latest.pubspec` block carries description / homepage /
//! repository, which is what the templates read.
//!
//! Install line derived downstream from the `pub` `registry_meta`
//! namespace: `flutter pub add name` (pub.dev's own copy text for Flutter
//! projects; `dart pub add` is the pure-Dart variant).

use async_trait::async_trait;
use oghi_core::{ProjectData, SourceId, SourceKind};
use serde_json::Value;

use crate::{Etag, Fetched, Source, SourceError, SourceResult};

/// Default pub.dev API root.
pub const DEFAULT_API_BASE: &str = "https://pub.dev";

/// `pub.dev` package ids: lowercase letters, digits, `_` (the pub name
/// grammar); no slashes — one flat namespace.
///
/// # Errors
/// Returns [`SourceError::InvalidId`] for anything else.
pub fn validate_package_id(id: &str) -> SourceResult<()> {
    let valid = !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    if !valid {
        return Err(SourceError::InvalidId {
            kind: SourceKind::Pub,
            id: id.to_owned(),
        });
    }
    Ok(())
}

/// Pure pub.dev `/api/packages/{name}` response interpreter (offline-tested).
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
                .map_err(|err| SourceError::Parse(format!("pub payload: {err}")))?;
            let data = normalize_package(&payload)?;
            Ok(Fetched::Fresh {
                data: Box::new(data),
                etag: etag_header.map(|value| Etag(value.to_owned())),
            })
        }
        404 => Err(SourceError::NotFound(
            "pub.dev package not found".to_owned(),
        )),
        403 | 429 => Err(SourceError::RateLimited { retry_after_secs }),
        other => Err(SourceError::Network(format!("pub.dev answered {other}"))),
    }
}

/// Normalizes the pub.dev package document onto the shared model.
///
/// The `pubspec` block supplies description / homepage; the repository URL
/// wins over `homepage` as the card link (repos render better cards than
/// marketing pages).
///
/// # Errors
/// Returns [`SourceError::Parse`] when the payload has no usable `name`.
pub fn normalize_package(payload: &Value) -> SourceResult<ProjectData> {
    let name = payload
        .get("name")
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| SourceError::Parse("pub payload misses `name`".to_owned()))?;
    let latest = payload.get("latest");
    let version = latest
        .and_then(|l| l.get("version"))
        .and_then(Value::as_str);
    let pubspec = latest
        .and_then(|l| l.get("pubspec"))
        .cloned()
        .unwrap_or(Value::Null);
    let repository = pubspec
        .get("repository")
        .and_then(Value::as_str)
        .filter(|url| url.starts_with("http://") || url.starts_with("https://"));
    let homepage = pubspec
        .get("homepage")
        .and_then(Value::as_str)
        .filter(|url| url.starts_with("http://") || url.starts_with("https://"));

    Ok(ProjectData {
        name: name.to_owned(),
        version: version.map(str::to_owned),
        description: pubspec
            .get("description")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .filter(|d| !d.trim().is_empty()),
        homepage: repository.or(homepage).map(str::to_owned),
        language: Some("Dart".to_owned()),
        registry_meta: serde_json::json!({
            "pub": {
                "name": name,
                "latest_version": version,
                "repository": repository,
                "homepage": homepage,
                "version_count": payload.get("versions").and_then(Value::as_array).map(Vec::len),
            },
        }),
        ..ProjectData::default()
    })
}

/// pub.dev adapter. Cheap to clone; share one instance per process.
#[derive(Debug, Clone)]
pub struct PubSource {
    api_base: String,
    #[cfg(feature = "http")]
    http: reqwest::Client,
}

impl PubSource {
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
        format!(
            "{}/api/packages/{}",
            self.api_base.trim_end_matches('/'),
            id
        )
    }
}

impl Default for PubSource {
    fn default() -> Self {
        Self::new().expect("pub http client")
    }
}

#[async_trait]
impl Source for PubSource {
    fn kind(&self) -> SourceKind {
        SourceKind::Pub
    }

    /// Conditional `GET /api/packages/{name}`.
    ///
    /// # Errors
    /// See [`SourceError`].
    #[cfg_attr(not(feature = "http"), allow(unused_variables))]
    async fn fetch(&self, id: &SourceId, etag: Option<&Etag>) -> SourceResult<Fetched> {
        if id.kind != SourceKind::Pub {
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
                "http feature disabled: pub live fetch unavailable".to_owned(),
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

    /// Realistic `/api/packages/{name}` payload (shape mirrored from the
    /// pub.dev API; numbers simplified).
    const PACKAGE_DOC: &str = r#"{
      "name": "provider",
      "latest": {
        "version": "6.1.5",
        "pubspec": {
          "name": "provider",
          "description": "A wrapper around InheritedWidget with dependency injection.",
          "homepage": "https://pub.dev/packages/provider",
          "repository": "https://github.com/rrousselGit/provider"
        }
      },
      "versions": [
        { "version": "6.1.5" },
        { "version": "6.1.4" },
        { "version": "6.1.3" }
      ]
    }"#;

    /// TDD: the package document maps onto the normalized model.
    #[test]
    fn normalizes_full_package_payload() {
        let payload: Value = serde_json::from_str(PACKAGE_DOC).expect("fixture");
        let data = normalize_package(&payload).expect("normalizes");
        assert_eq!(data.name, "provider");
        assert_eq!(data.version.as_deref(), Some("6.1.5"));
        assert_eq!(data.language.as_deref(), Some("Dart"));
        assert_eq!(
            data.description.as_deref(),
            Some("A wrapper around InheritedWidget with dependency injection.")
        );
        assert_eq!(
            data.homepage.as_deref(),
            Some("https://github.com/rrousselGit/provider"),
            "repository wins over homepage"
        );
        assert_eq!(data.registry_meta["pub"]["version_count"], 3);
    }

    /// TDD: degraded payloads and id validation.
    #[test]
    fn degraded_payloads_and_ids() {
        let payload = serde_json::json!({ "name": "http" });
        let data = normalize_package(&payload).expect("normalizes");
        assert_eq!(data.name, "http");
        assert!(data.version.is_none());
        assert!(data.description.is_none());
        assert_eq!(
            normalize_package(&serde_json::json!({}))
                .unwrap_err()
                .code(),
            "source_parse_failure"
        );

        assert!(validate_package_id("provider").is_ok());
        assert!(validate_package_id("js_interop").is_ok());
        for bad in ["", "Provider", "a/b", "左"] {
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
            interpret_response(None, 429, None, Some(30), "{}")
                .unwrap_err()
                .code(),
            "source_rate_limited"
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
        let source = PubSource::new().expect("adapter");
        let id = SourceId::new(SourceKind::Npm, "provider");
        assert_eq!(
            source.fetch(&id, None).await.unwrap_err().code(),
            "invalid_source_id"
        );
    }
}
