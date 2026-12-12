//! `RubyGems` registry adapter (ROADMAP-COMPONENTS Part 2, P1): the
//! `rubygems.org` gem document with downloads, version and metadata links.
//!
//! `rubygems.org` answers `200` with the gem document and does **not** emit
//! `ETag`s on the v1 endpoint — freshness is governed purely by the shared
//! cache TTL. Throttling surfaces as `429`.
//!
//! Install command derived downstream from the `rubygems` `registry_meta`
//! namespace: `gem install {name}`.

use async_trait::async_trait;
use oghi_core::{ProjectData, SourceId, SourceKind};
use serde_json::Value;

use crate::{Etag, Fetched, Source, SourceError, SourceResult};

/// Default `RubyGems.org` API root.
pub const DEFAULT_API_BASE: &str = "https://rubygems.org";

/// `RubyGems` gem ids: letters, digits, `_`, `-`, `.` (the gemspec name
/// grammar); no slashes — gems live in one flat namespace.
///
/// # Errors
/// Returns [`SourceError::InvalidId`] for anything else.
pub fn validate_gem_id(id: &str) -> SourceResult<()> {
    let valid = !id.is_empty()
        && id.len() <= 100
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    if !valid {
        return Err(SourceError::InvalidId {
            kind: SourceKind::Rubygems,
            id: id.to_owned(),
        });
    }
    Ok(())
}

/// Pure `RubyGems` `/api/v1/gems/{name}.json` response interpreter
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
                .map_err(|err| SourceError::Parse(format!("rubygems payload: {err}")))?;
            let data = normalize_gem(&payload)?;
            Ok(Fetched::Fresh {
                data: Box::new(data),
                etag: etag_header.map(|value| Etag(value.to_owned())),
            })
        }
        404 => Err(SourceError::NotFound("gem not found".to_owned())),
        403 | 429 => Err(SourceError::RateLimited { retry_after_secs }),
        other => Err(SourceError::Network(format!("rubygems answered {other}"))),
    }
}

/// Normalizes the `RubyGems` gem document onto the shared `ProjectData` core.
///
/// Total downloads are the shared `downloads` core; version-scoped stats,
/// licenses and the project URI stay in the `rubygems` namespace.
///
/// # Errors
/// Returns [`SourceError::Parse`] when the payload has no usable `name`.
pub fn normalize_gem(payload: &Value) -> SourceResult<ProjectData> {
    let name = payload
        .get("name")
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| SourceError::Parse("rubygems payload misses `name`".to_owned()))?;
    let homepage = ["homepage_uri", "project_uri"]
        .iter()
        .find_map(|key| payload.get(key).and_then(Value::as_str))
        .filter(|url| url.starts_with("http://") || url.starts_with("https://"));
    let licenses: Vec<Value> = payload
        .get("licenses")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    Ok(ProjectData {
        name: name.to_owned(),
        version: payload
            .get("version")
            .and_then(Value::as_str)
            .map(str::to_owned),
        description: payload
            .get("info")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .filter(|d| !d.trim().is_empty()),
        downloads: payload.get("downloads").and_then(Value::as_u64),
        homepage: homepage.map(str::to_owned),
        license: licenses.first().and_then(Value::as_str).map(str::to_owned),
        registry_meta: serde_json::json!({
            "rubygems": {
                "name": name,
                "version": payload.get("version").and_then(Value::as_str),
                "version_downloads": payload.get("version_downloads").and_then(Value::as_u64),
                "version_created_at": payload.get("version_created_at").and_then(Value::as_str),
                "licenses": licenses,
                "project_uri": payload.get("project_uri").and_then(Value::as_str),
                "authors": payload.get("authors").and_then(Value::as_str),
            },
        }),
        ..ProjectData::default()
    })
}

/// `RubyGems` adapter. Cheap to clone; share one instance per process.
#[derive(Debug, Clone)]
pub struct RubygemsSource {
    api_base: String,
    #[cfg(feature = "http")]
    http: reqwest::Client,
}

impl RubygemsSource {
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

    /// Full URL of one gem document.
    #[must_use]
    pub fn url(&self, id: &str) -> String {
        format!(
            "{}/api/v1/gems/{}.json",
            self.api_base.trim_end_matches('/'),
            id
        )
    }
}

impl Default for RubygemsSource {
    fn default() -> Self {
        Self::new().expect("rubygems http client")
    }
}

#[async_trait]
impl Source for RubygemsSource {
    fn kind(&self) -> SourceKind {
        SourceKind::Rubygems
    }

    /// Conditional `GET /api/v1/gems/{name}.json`.
    ///
    /// # Errors
    /// See [`SourceError`].
    #[cfg_attr(not(feature = "http"), allow(unused_variables))]
    async fn fetch(&self, id: &SourceId, etag: Option<&Etag>) -> SourceResult<Fetched> {
        if id.kind != SourceKind::Rubygems {
            return Err(SourceError::InvalidId {
                kind: id.kind,
                id: id.id.clone(),
            });
        }
        validate_gem_id(&id.id)?;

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
                "http feature disabled: rubygems live fetch unavailable".to_owned(),
            ))
        }
    }

    fn normalize(&self, payload: &Value) -> SourceResult<ProjectData> {
        normalize_gem(payload)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    /// Realistic `/api/v1/gems/{name}.json` payload (shape mirrored from
    /// guides.rubygems.org; numbers simplified).
    const GEM_DOC: &str = r#"{
      "name": "oghi",
      "downloads": 842133,
      "version": "0.9.0",
      "version_created_at": "2026-10-20T09:15:00.000Z",
      "version_downloads": 12400,
      "platform": "ruby",
      "authors": "elcoosp",
      "info": "Open Graph images for every registry, rendered in pure Rust",
      "licenses": ["MIT"],
      "metadata": { "source_code_uri": "https://github.com/elcoosp/oghi" },
      "yanked": false,
      "sha": "ccd11a36",
      "project_uri": "https://rubygems.org/gems/oghi",
      "homepage_uri": "https://oghi.dev",
      "dependencies": { "development": [], "runtime": [] }
    }"#;

    /// TDD: the gem document maps onto the normalized model — total
    /// downloads are the core, version stats stay namespaced.
    #[test]
    fn normalizes_full_gem_payload() {
        let payload: Value = serde_json::from_str(GEM_DOC).expect("fixture");
        let data = normalize_gem(&payload).expect("normalizes");
        assert_eq!(data.name, "oghi");
        assert_eq!(data.version.as_deref(), Some("0.9.0"));
        assert_eq!(data.downloads, Some(842_133));
        assert_eq!(
            data.description.as_deref(),
            Some("Open Graph images for every registry, rendered in pure Rust")
        );
        assert_eq!(data.homepage.as_deref(), Some("https://oghi.dev"));
        assert_eq!(data.license.as_deref(), Some("MIT"));
        assert_eq!(data.registry_meta["rubygems"]["version_downloads"], 12_400);
        assert_eq!(
            data.registry_meta["rubygems"]["project_uri"],
            "https://rubygems.org/gems/oghi"
        );
    }

    /// TDD: degraded payloads — null URIs and empty licenses degrade to
    /// empty; missing name is a parse error.
    #[test]
    fn normalizes_degraded_payloads() {
        let payload = serde_json::json!({
            "name": "rails", "downloads": 769_153_204u64, "version": "8.1.1",
            "homepage_uri": null, "project_uri": null, "licenses": null
        });
        let data = normalize_gem(&payload).expect("normalizes");
        assert_eq!(data.name, "rails");
        assert!(data.homepage.is_none());
        assert!(data.license.is_none());

        assert_eq!(
            normalize_gem(&serde_json::json!({})).unwrap_err().code(),
            "source_parse_failure"
        );
    }

    /// TDD: gem id validation — the gemspec name grammar, no slashes.
    #[test]
    fn gem_id_validation() {
        assert!(validate_gem_id("rails").is_ok());
        assert!(validate_gem_id("activerecord-import").is_ok());
        assert!(validate_gem_id("json.v2").is_ok());
        for bad in ["", "a/b", "with space", "左", "x/y/z"] {
            assert!(validate_gem_id(bad).is_err(), "`{bad}` must be rejected");
        }
    }

    /// TDD: response policy — 200 (+ optional etag passthrough), 304, 404,
    /// 429 rate limit, 5xx, malformed JSON.
    #[test]
    fn interprets_response_statuses() {
        let fresh =
            interpret_response(None, 200, Some("\"etag-1\""), None, GEM_DOC).expect("fresh");
        let Fetched::Fresh { etag, data } = &fresh else {
            unreachable!("200 is fresh")
        };
        assert_eq!(etag.as_ref().map(|e| e.0.as_str()), Some("\"etag-1\""));
        assert_eq!(data.name, "oghi");

        assert_eq!(
            interpret_response(Some(&Etag("\"etag-1\"".to_owned())), 304, None, None, "").unwrap(),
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
            interpret_response(None, 503, None, None, "unavailable")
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
        let source = RubygemsSource::new().expect("adapter");
        let id = SourceId::new(SourceKind::Npm, "rails");
        assert_eq!(
            source.fetch(&id, None).await.unwrap_err().code(),
            "invalid_source_id"
        );
    }
}
