//! `NuGet` registry adapter (ROADMAP-COMPONENTS Part 2, P1): the official
//! search service queried with an exact `packageid:` filter — the lightest
//! public endpoint that returns downloads, description and the latest
//! version in one document.
//!
//! `azuresearch-usnc.nuget.org` answers `200` and does **not** emit `ETag`s
//! — freshness is governed purely by the shared cache TTL. Throttling
//! surfaces as `429`.
//!
//! Install command derived downstream from the `nuget` `registry_meta`
//! namespace: `dotnet add package {id}`.

use async_trait::async_trait;
use oghi_core::{ProjectData, SourceId, SourceKind};
use serde_json::Value;

use crate::{Etag, Fetched, Source, SourceError, SourceResult};

/// Default `NuGet` search-service root.
pub const DEFAULT_API_BASE: &str = "https://azuresearch-usnc.nuget.org";

/// `NuGet` package ids: letters, digits, `_`, `-`, `.` — at least two chars
/// (the registry's own minimum), no slashes.
///
/// # Errors
/// Returns [`SourceError::InvalidId`] for anything else.
pub fn validate_package_id(id: &str) -> SourceResult<()> {
    let valid = id.len() >= 2
        && id.len() <= 100
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    if !valid {
        return Err(SourceError::InvalidId {
            kind: SourceKind::Nuget,
            id: id.to_owned(),
        });
    }
    Ok(())
}

/// Builds the exact-match search query URL for one package id.
#[must_use]
pub fn query_url(api_base: &str, id: &str) -> String {
    format!(
        "{}/query?q=packageid:{}&semVerLevel=2.0.0",
        api_base.trim_end_matches('/'),
        id
    )
}

/// Pure `NuGet` search-response interpreter (offline-tested).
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
                .map_err(|err| SourceError::Parse(format!("nuget payload: {err}")))?;
            let data = normalize_search(&payload)?;
            Ok(Fetched::Fresh {
                data: Box::new(data),
                etag: etag_header.map(|value| Etag(value.to_owned())),
            })
        }
        404 => Err(SourceError::NotFound("nuget package not found".to_owned())),
        403 | 429 => Err(SourceError::RateLimited { retry_after_secs }),
        other => Err(SourceError::Network(format!("nuget answered {other}"))),
    }
}

/// Normalizes the search-service response onto the shared `ProjectData` core.
///
/// The search endpoint answers with `{"totalHits": N, "data": [...]}`; an
/// exact `packageid:` filter yields zero or one entries. `totalDownloads`
/// maps onto the shared `downloads` core; version, tags and the project URL
/// stay in the `nuget` namespace. An empty `data` array is a `NotFound`
/// (the registry said "no such package").
///
/// # Errors
/// Returns [`SourceError::Parse`] when the payload shape is unusable.
pub fn normalize_search(payload: &Value) -> SourceResult<ProjectData> {
    let hits = payload
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| SourceError::Parse("nuget payload misses `data`".to_owned()))?;
    let entry = hits.first().ok_or_else(|| {
        SourceError::NotFound("nuget package not found (empty search result)".to_owned())
    })?;
    let id = entry
        .get("id")
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| SourceError::Parse("nuget entry misses `id`".to_owned()))?;
    let tags: Vec<Value> = entry
        .get("tags")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(|s| Value::String(s.to_owned())))
                .collect()
        })
        .unwrap_or_default();

    Ok(ProjectData {
        name: id.to_owned(),
        version: entry
            .get("version")
            .and_then(Value::as_str)
            .map(str::to_owned),
        description: entry
            .get("description")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .filter(|d| !d.trim().is_empty()),
        downloads: entry.get("totalDownloads").and_then(Value::as_u64),
        homepage: entry
            .get("projectUrl")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .filter(|url| url.starts_with("http://") || url.starts_with("https://")),
        registry_meta: serde_json::json!({
            "nuget": {
                "id": id,
                "version": entry.get("version").and_then(Value::as_str),
                "total_downloads": entry.get("totalDownloads").and_then(Value::as_u64),
                "authors": entry.get("authors").and_then(Value::as_str),
                "license_url": entry.get("licenseUrl").and_then(Value::as_str),
            },
            "topics": tags,
        }),
        ..ProjectData::default()
    })
}

/// `NuGet` adapter. Cheap to clone; share one instance per process.
#[derive(Debug, Clone)]
pub struct NugetSource {
    api_base: String,
    #[cfg(feature = "http")]
    http: reqwest::Client,
}

impl NugetSource {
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

    /// Full URL of the exact-match search query.
    #[must_use]
    pub fn url(&self, id: &str) -> String {
        query_url(&self.api_base, id)
    }
}

impl Default for NugetSource {
    fn default() -> Self {
        Self::new().expect("nuget http client")
    }
}

#[async_trait]
impl Source for NugetSource {
    fn kind(&self) -> SourceKind {
        SourceKind::Nuget
    }

    /// Conditional `GET /query?q=packageid:{id}&semVerLevel=2.0.0`.
    ///
    /// # Errors
    /// See [`SourceError`].
    #[cfg_attr(not(feature = "http"), allow(unused_variables))]
    async fn fetch(&self, id: &SourceId, etag: Option<&Etag>) -> SourceResult<Fetched> {
        if id.kind != SourceKind::Nuget {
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
                "http feature disabled: nuget live fetch unavailable".to_owned(),
            ))
        }
    }

    fn normalize(&self, payload: &Value) -> SourceResult<ProjectData> {
        normalize_search(payload)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    /// Realistic exact-match search response (shape mirrored from the
    /// `azuresearch-usnc` service; numbers simplified).
    const SEARCH_DOC: &str = r#"{
      "@context": "http://schema.nuget.org/schema#",
      "totalHits": 1,
      "data": [
        {
          "id": "Serilog",
          "version": "4.1.0",
          "description": "Serilog core logging library",
          "authors": ["Serilog Contributors"],
          "tags": ["serilog", "logging", "diagnostics"],
          "totalDownloads": 512345678,
          "projectUrl": "https://serilog.net",
          "licenseUrl": "https://www.apache.org/licenses/LICENSE-2.0",
          "versions": [
            { "version": "4.1.0", "downloads": 12000000 }
          ]
        }
      ]
    }"#;

    /// TDD: the search entry maps onto the normalized model — total
    /// downloads are the core, version/tags stay namespaced.
    #[test]
    fn normalizes_full_search_payload() {
        let payload: Value = serde_json::from_str(SEARCH_DOC).expect("fixture");
        let data = normalize_search(&payload).expect("normalizes");
        assert_eq!(data.name, "Serilog");
        assert_eq!(data.version.as_deref(), Some("4.1.0"));
        assert_eq!(data.downloads, Some(512_345_678));
        assert_eq!(data.homepage.as_deref(), Some("https://serilog.net"));
        assert_eq!(data.registry_meta["nuget"]["id"], "Serilog");
        assert_eq!(
            data.registry_meta["topics"].as_array().map(Vec::len),
            Some(3)
        );
    }

    /// TDD: degraded payloads — empty result is `NotFound` (the registry's
    /// answer for an unknown id), missing shape is a parse error.
    #[test]
    fn normalizes_degraded_payloads() {
        assert_eq!(
            normalize_search(&serde_json::json!({"totalHits": 0, "data": []}))
                .unwrap_err()
                .code(),
            "source_not_found"
        );
        assert_eq!(
            normalize_search(&serde_json::json!({"totalHits": 1}))
                .unwrap_err()
                .code(),
            "source_parse_failure"
        );

        let minimal = normalize_search(&serde_json::json!({
            "data": [{ "id": "LeftPad", "totalDownloads": 99 }]
        }))
        .expect("normalizes");
        assert_eq!(minimal.name, "LeftPad");
        assert_eq!(minimal.downloads, Some(99));
        assert!(minimal.description.is_none());
    }

    /// TDD: package id validation — `NuGet`'s id grammar, two chars minimum.
    #[test]
    fn package_id_validation() {
        assert!(validate_package_id("Serilog").is_ok());
        assert!(validate_package_id("Azure.Communication.Chat").is_ok());
        assert!(validate_package_id("Microsoft.Extensions.Logging").is_ok());
        for bad in ["", "a", "a/b", "with space", "左"] {
            assert!(
                validate_package_id(bad).is_err(),
                "`{bad}` must be rejected"
            );
        }
    }

    /// TDD: the query URL is the exact `packageid:` filter (a bare search
    /// term would answer with unrelated packages).
    #[test]
    fn builds_exact_match_query() {
        assert_eq!(
            query_url("https://azuresearch-usnc.nuget.org/", "Serilog"),
            "https://azuresearch-usnc.nuget.org/query?q=packageid:Serilog&semVerLevel=2.0.0"
        );
    }

    /// TDD: response policy — 200 (+ optional etag passthrough), 304, 404,
    /// 429 rate limit, 5xx, malformed JSON.
    #[test]
    fn interprets_response_statuses() {
        let fresh =
            interpret_response(None, 200, Some("\"etag-1\""), None, SEARCH_DOC).expect("fresh");
        let Fetched::Fresh { etag, data } = &fresh else {
            unreachable!("200 is fresh")
        };
        assert_eq!(etag.as_ref().map(|e| e.0.as_str()), Some("\"etag-1\""));
        assert_eq!(data.name, "Serilog");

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
        let err = interpret_response(None, 429, None, Some(45), "{}").unwrap_err();
        assert!(matches!(
            err,
            SourceError::RateLimited {
                retry_after_secs: Some(45)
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
        let source = NugetSource::new().expect("adapter");
        let id = SourceId::new(SourceKind::Npm, "Serilog");
        assert_eq!(
            source.fetch(&id, None).await.unwrap_err().code(),
            "invalid_source_id"
        );
    }
}
