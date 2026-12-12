//! Maven Central registry adapter (ROADMAP-COMPONENTS Part 2, P1): the
//! documented `search.maven.org` Solr endpoint queried for one
//! `group:artifact` coordinate.
//!
//! The search service answers `200` and does **not** emit `ETag`s —
//! freshness is governed purely by the shared cache TTL. Throttling
//! surfaces as `429`. Central does not expose download counts on this
//! endpoint (only `versionCount`), so the shared `downloads` core stays
//! unset — templates fall back to their empty states.
//!
//! Install command derived downstream from the `maven` `registry_meta`
//! namespace: `mvn dependency:get -Dartifact={coordinate}` with the
//! coordinate precomputed to `group:artifact:latestVersion`.

use async_trait::async_trait;
use oghi_core::{ProjectData, SourceId, SourceKind};
use serde_json::Value;

use crate::{Etag, Fetched, Source, SourceError, SourceResult};

/// Default Maven Central search root.
pub const DEFAULT_API_BASE: &str = "https://search.maven.org";

/// Maven artifact ids: exactly one `/` separating the `group` (dot-separated
/// Java package labels) from the `artifact`.
///
/// # Errors
/// Returns [`SourceError::InvalidId`] for anything else.
pub fn validate_artifact_id(id: &str) -> SourceResult<()> {
    let valid = id.matches('/').count() == 1
        && !id.starts_with('/')
        && !id.ends_with('/')
        && id.len() <= 200
        && id.split('/').all(|segment| {
            !segment.is_empty()
                && segment
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        });
    if !valid {
        return Err(SourceError::InvalidId {
            kind: SourceKind::Maven,
            id: id.to_owned(),
        });
    }
    Ok(())
}

/// Builds the coordinate query URL (`g:` + `a:` terms, JSON output).
#[must_use]
pub fn query_url(api_base: &str, id: &str) -> String {
    let (group, artifact) = id.split_once('/').unwrap_or((id, ""));
    format!(
        "{}/solrsearch/select?q=g:{}+AND+a:{}&wt=json",
        api_base.trim_end_matches('/'),
        group,
        artifact
    )
}

/// Pure Maven Solr response interpreter (offline-tested).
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
                .map_err(|err| SourceError::Parse(format!("maven payload: {err}")))?;
            let data = normalize_search(&payload)?;
            Ok(Fetched::Fresh {
                data: Box::new(data),
                etag: etag_header.map(|value| Etag(value.to_owned())),
            })
        }
        404 => Err(SourceError::NotFound("maven artifact not found".to_owned())),
        403 | 429 => Err(SourceError::RateLimited { retry_after_secs }),
        other => Err(SourceError::Network(format!("maven answered {other}"))),
    }
}

/// Normalizes the Solr search response onto the shared `ProjectData` core.
///
/// An exact `g:`+`a:` query answers with zero or one docs. The name becomes
/// the `group:artifact` coordinate, `latestVersion` the version; the
/// `versionCount` and the epoch-millisecond timestamp stay in the `maven`
/// namespace. An empty doc list is a `NotFound`.
///
/// # Errors
/// Returns [`SourceError::Parse`] when the payload shape is unusable.
pub fn normalize_search(payload: &Value) -> SourceResult<ProjectData> {
    let docs = payload
        .get("response")
        .and_then(|response| response.get("docs"))
        .and_then(Value::as_array)
        .ok_or_else(|| SourceError::Parse("maven payload misses `response.docs`".to_owned()))?;
    let entry = docs.first().ok_or_else(|| {
        SourceError::NotFound("maven artifact not found (empty search result)".to_owned())
    })?;
    let coordinate = entry
        .get("id")
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| SourceError::Parse("maven doc misses `id`".to_owned()))?;
    let latest = entry
        .get("latestVersion")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let timestamp = entry.get("timestamp").and_then(Value::as_u64);

    let docs_link = format!("https://central.sonatype.com/artifact/{coordinate}");

    Ok(ProjectData {
        name: coordinate.to_owned(),
        version: latest.clone(),
        description: None,
        downloads: None,
        homepage: Some(docs_link),
        registry_meta: serde_json::json!({
            "maven": {
                "coordinate": coordinate,
                "latest_version": latest,
                "version_count": entry.get("versionCount").and_then(Value::as_u64),
                "timestamp": timestamp,
            },
        }),
        ..ProjectData::default()
    })
}

/// Maven Central adapter. Cheap to clone; share one instance per process.
#[derive(Debug, Clone)]
pub struct MavenSource {
    api_base: String,
    #[cfg(feature = "http")]
    http: reqwest::Client,
}

impl MavenSource {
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

    /// Full URL of the coordinate query.
    #[must_use]
    pub fn url(&self, id: &str) -> String {
        query_url(&self.api_base, id)
    }
}

impl Default for MavenSource {
    fn default() -> Self {
        Self::new().expect("maven http client")
    }
}

#[async_trait]
impl Source for MavenSource {
    fn kind(&self) -> SourceKind {
        SourceKind::Maven
    }

    /// Conditional `GET /solrsearch/select?q=g:{g}+AND+a:{a}&wt=json`.
    ///
    /// # Errors
    /// See [`SourceError`].
    #[cfg_attr(not(feature = "http"), allow(unused_variables))]
    async fn fetch(&self, id: &SourceId, etag: Option<&Etag>) -> SourceResult<Fetched> {
        if id.kind != SourceKind::Maven {
            return Err(SourceError::InvalidId {
                kind: id.kind,
                id: id.id.clone(),
            });
        }
        validate_artifact_id(&id.id)?;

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
                "http feature disabled: maven live fetch unavailable".to_owned(),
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

    /// Realistic Solr response for one coordinate (shape mirrored from
    /// central.sonatype.org's REST guide; numbers simplified).
    const SEARCH_DOC: &str = r#"{
      "responseHeader": { "status": 0, "QTime": 3 },
      "response": {
        "numFound": 1,
        "start": 0,
        "docs": [
          {
            "id": "org.apache.commons:commons-io",
            "g": "org.apache.commons",
            "a": "commons-io",
            "latestVersion": "2.20.0",
            "repositoryId": "central",
            "p": "jar",
            "timestamp": 1758123456000,
            "versionCount": 46
          }
        ]
      }
    }"#;

    /// TDD: the doc maps onto the normalized model — the coordinate is the
    /// name, the version and count stay namespaced, downloads stay unset
    /// (Central does not expose them here).
    #[test]
    fn normalizes_full_search_payload() {
        let payload: Value = serde_json::from_str(SEARCH_DOC).expect("fixture");
        let data = normalize_search(&payload).expect("normalizes");
        assert_eq!(data.name, "org.apache.commons:commons-io");
        assert_eq!(data.version.as_deref(), Some("2.20.0"));
        assert!(data.downloads.is_none());
        assert_eq!(
            data.homepage.as_deref(),
            Some("https://central.sonatype.com/artifact/org.apache.commons:commons-io")
        );
        assert_eq!(data.registry_meta["maven"]["version_count"], 46);
        assert_eq!(
            data.registry_meta["maven"]["coordinate"],
            "org.apache.commons:commons-io"
        );
    }

    /// TDD: degraded payloads — empty docs is `NotFound`; a missing envelope
    /// is a parse error; absent fields degrade to null.
    #[test]
    fn normalizes_degraded_payloads() {
        assert_eq!(
            normalize_search(&serde_json::json!({
                "response": { "numFound": 0, "docs": [] }
            }))
            .unwrap_err()
            .code(),
            "source_not_found"
        );
        assert_eq!(
            normalize_search(&serde_json::json!({ "response": {} }))
                .unwrap_err()
                .code(),
            "source_parse_failure"
        );

        let minimal = normalize_search(&serde_json::json!({
            "response": { "docs": [{ "id": "io.acme:lib" }] }
        }))
        .expect("normalizes");
        assert_eq!(minimal.name, "io.acme:lib");
        assert!(minimal.registry_meta["maven"]["latest_version"].is_null());
    }

    /// TDD: artifact id validation — exactly one slash over two non-empty
    /// segments.
    #[test]
    fn artifact_id_validation() {
        assert!(validate_artifact_id("org.apache.commons/commons-io").is_ok());
        assert!(validate_artifact_id("io.dropwizard/dropwizard-core").is_ok());
        for bad in [
            "",
            "commons-io",
            "a/b/c",
            "/leading",
            "trailing/",
            "with space/x",
            "左/x",
        ] {
            assert!(
                validate_artifact_id(bad).is_err(),
                "`{bad}` must be rejected"
            );
        }
    }

    /// TDD: the query URL is the exact two-term coordinate filter.
    #[test]
    fn builds_coordinate_query() {
        assert_eq!(
            query_url("https://search.maven.org/", "org.apache.commons/commons-io"),
            "https://search.maven.org/solrsearch/select?q=g:org.apache.commons+AND+a:commons-io&wt=json"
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
        assert_eq!(data.name, "org.apache.commons:commons-io");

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
        let err = interpret_response(None, 429, None, Some(60), "{}").unwrap_err();
        assert!(matches!(
            err,
            SourceError::RateLimited {
                retry_after_secs: Some(60)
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
        let source = MavenSource::new().expect("adapter");
        let id = SourceId::new(SourceKind::Npm, "org.apache.commons/commons-io");
        assert_eq!(
            source.fetch(&id, None).await.unwrap_err().code(),
            "invalid_source_id"
        );
    }
}
