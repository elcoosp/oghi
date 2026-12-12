//! npm registry adapter (SPEC §6.2, P0-8): package document + last-month
//! downloads sibling, both conditional-request capable.
//!
//! The npm registry answers `200` with a strong `ETag` on package documents
//! and `304 Not Modified` on `If-None-Match` — the same quota-free contract
//! as the GitHub adapter. The downloads API (`api.npmjs.org`) does **not**
//! emit `ETag`s; it is treated as an enrichment: its failure is a notice,
//! never a failed render (M2 contract, mirrored from GitHub siblings).

use async_trait::async_trait;
use oghi_core::{ProjectData, SourceId, SourceKind};
use serde_json::Value;

use crate::{Etag, Fetched, Source, SourceError, SourceResult};

/// Default npm registry root.
pub const DEFAULT_API_BASE: &str = "https://registry.npmjs.org";

/// Default npm downloads API root.
pub const DEFAULT_DOWNLOADS_BASE: &str = "https://api.npmjs.org";

/// npm package names: lowercase, url-safe, scoped names keep one `/`
/// (`@scope/pkg`). Spec: <https://github.com/npm/validate-npm-package-name>.
///
/// # Errors
/// Returns [`SourceError::InvalidId`] for anything else.
pub fn validate_package_id(id: &str) -> SourceResult<()> {
    let valid = !id.is_empty()
        && id.len() <= 214
        && id.chars().all(|c| {
            c.is_ascii_lowercase() || matches!(c, '0'..='9' | '-' | '_' | '.' | '/' | '@')
        })
        && !id.starts_with('.')
        && !id.starts_with('-')
        && !id.starts_with('/')
        && !id.ends_with('/');
    if !valid {
        return Err(SourceError::InvalidId {
            kind: SourceKind::Npm,
            id: id.to_owned(),
        });
    }
    if let Some(scoped) = id.strip_prefix('@') {
        // `@scope/name` — exactly one slash, both segments non-empty.
        let valid = matches!(
            (scoped.split_once('/'), id.matches('/').count()),
            (Some((scope, name)), 1) if !scope.is_empty() && !name.is_empty()
        );
        if !valid {
            return Err(SourceError::InvalidId {
                kind: SourceKind::Npm,
                id: id.to_owned(),
            });
        }
    } else if id.contains('/') {
        return Err(SourceError::InvalidId {
            kind: SourceKind::Npm,
            id: id.to_owned(),
        });
    }
    Ok(())
}

/// Pure npm package-document response interpreter (offline-tested).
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
                .map_err(|err| SourceError::Parse(format!("npm package payload: {err}")))?;
            let data = normalize_package(&payload)?;
            Ok(Fetched::Fresh {
                data: Box::new(data),
                etag: etag_header.map(|value| Etag(value.to_owned())),
            })
        }
        404 => Err(SourceError::NotFound("package not found".to_owned())),
        403 | 429 => Err(SourceError::RateLimited { retry_after_secs }),
        other => Err(SourceError::Network(format!(
            "npm registry answered {other}"
        ))),
    }
}

/// Pure npm downloads-point response interpreter: `{"downloads": N}`.
///
/// # Errors
/// See [`SourceError`].
pub fn interpret_downloads_response(status: u16, body: &str) -> SourceResult<u64> {
    match status {
        200 => {
            let payload: Value = serde_json::from_str(body)
                .map_err(|err| SourceError::Parse(format!("npm downloads payload: {err}")))?;
            payload
                .get("downloads")
                .and_then(Value::as_u64)
                .ok_or_else(|| {
                    SourceError::Parse("npm downloads payload misses `downloads`".to_owned())
                })
        }
        404 => Err(SourceError::NotFound(
            "package downloads not found".to_owned(),
        )),
        other => Err(SourceError::Network(format!(
            "npm downloads api answered {other}"
        ))),
    }
}

/// Normalizes the npm package document (offline-fixture tested).
///
/// # Errors
/// Returns [`SourceError::Parse`] when the payload has no usable name.
pub fn normalize_package(payload: &Value) -> SourceResult<ProjectData> {
    let name = payload
        .get("name")
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| SourceError::Parse("npm payload misses `name`".to_owned()))?;

    // `license` is a string in modern documents, `{"type": …}` in legacy ones.
    let license = match payload.get("license") {
        Some(Value::String(value)) => Some(value.clone()).filter(|l| !l.trim().is_empty()),
        Some(legacy) => legacy
            .get("type")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .filter(|l| !l.trim().is_empty()),
        None => None,
    };

    // Keywords feed the audit engine (`topics`, SPEC §9).
    let keywords: Vec<Value> = payload
        .get("keywords")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let latest = payload
        .get("dist-tags")
        .and_then(|tags| tags.get("latest"))
        .and_then(Value::as_str)
        .map(str::to_owned);

    let repository = payload
        .get("repository")
        .and_then(|repo| repo.get("url"))
        .and_then(Value::as_str)
        // Normalize `git+https://…` shortcuts down to the https browse URL.
        .map(|url| {
            url.trim_start_matches("git+")
                .trim_end_matches(".git")
                .to_owned()
        })
        .filter(|url| url.starts_with("http://") || url.starts_with("https://"));

    Ok(ProjectData {
        name: name.to_owned(),
        description: payload
            .get("description")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .filter(|d| !d.trim().is_empty()),
        version: latest.clone(),
        language: Some("JavaScript".to_owned()),
        license,
        homepage: payload
            .get("homepage")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .filter(|url| url.starts_with("http://") || url.starts_with("https://")),
        registry_meta: serde_json::json!({
            "npm": {
                "latest": latest,
                "repository": repository,
            },
            "topics": keywords,
        }),
        ..ProjectData::default()
    })
}

/// npm package adapter. Cheap to clone; share one instance per process.
#[derive(Debug, Clone)]
pub struct NpmSource {
    api_base: String,
    #[cfg(feature = "http")]
    http: reqwest::Client,
}

impl NpmSource {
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

    /// Overrides the registry root (tests point it at an alternative host).
    #[must_use]
    pub fn with_api_base(mut self, api_base: impl Into<String>) -> Self {
        self.api_base = api_base.into();
        self
    }

    /// Full URL of one package document.
    #[must_use]
    pub fn url(&self, id: &str) -> String {
        // Scoped names keep their slash; encodeURIComponent semantics are
        // satisfied because npm names are already url-safe (validated).
        format!("{}/{}", self.api_base.trim_end_matches('/'), id)
    }
}

impl Default for NpmSource {
    fn default() -> Self {
        Self::new().expect("npm http client")
    }
}

/// npm downloads sibling adapter (`GET /downloads/point/last-month/{pkg}`).
///
/// Its own [`Source`] so the main document and the download counter keep
/// **independent etags**: a download spike must not invalidate the package
/// document cache (and vice versa). No etag upstream — served through the
/// freshness window instead.
#[derive(Debug, Clone)]
pub struct NpmDownloadsSource {
    api_base: String,
    #[cfg(feature = "http")]
    http: reqwest::Client,
}

impl NpmDownloadsSource {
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
            api_base: DEFAULT_DOWNLOADS_BASE.to_owned(),
            #[cfg(feature = "http")]
            http,
        })
    }

    /// Overrides the downloads root (tests).
    #[must_use]
    pub fn with_api_base(mut self, api_base: impl Into<String>) -> Self {
        self.api_base = api_base.into();
        self
    }

    /// Full URL of one downloads point document.
    #[must_use]
    pub fn url(&self, id: &str) -> String {
        format!(
            "{}/downloads/point/last-month/{}",
            self.api_base.trim_end_matches('/'),
            id
        )
    }
}

impl Default for NpmDownloadsSource {
    fn default() -> Self {
        Self::new().expect("npm downloads http client")
    }
}

/// Folds a downloads count into a package [`ProjectData`] (merge rule).
#[must_use]
pub fn merge_downloads(mut base: ProjectData, downloads: u64) -> ProjectData {
    base.downloads = Some(downloads);
    if let Some(npm) = base
        .registry_meta
        .get_mut("npm")
        .and_then(|v| v.as_object_mut())
    {
        npm.insert("downloads_last_month".to_owned(), Value::from(downloads));
    }
    base
}

#[async_trait]
impl Source for NpmDownloadsSource {
    fn kind(&self) -> SourceKind {
        SourceKind::Npm
    }

    fn cache_namespace(&self) -> String {
        "downloads".to_owned()
    }

    /// Plain `GET` of the downloads point document (no etag upstream).
    ///
    /// # Errors
    /// See [`SourceError`].
    #[cfg_attr(not(feature = "http"), allow(unused_variables))]
    async fn fetch(&self, id: &SourceId, etag: Option<&Etag>) -> SourceResult<Fetched> {
        if id.kind != SourceKind::Npm {
            return Err(SourceError::InvalidId {
                kind: id.kind,
                id: id.id.clone(),
            });
        }
        validate_package_id(&id.id)?;
        // The downloads API never answers 304; a request etag would be a
        // programming error worth surfacing.
        if etag.is_some() {
            return Err(SourceError::Network(
                "npm downloads api does not support etags".to_owned(),
            ));
        }

        #[cfg(feature = "http")]
        {
            let response = self
                .http
                .get(self.url(&id.id))
                .send()
                .await
                .map_err(|err| SourceError::Network(err.to_string()))?;
            let status = response.status().as_u16();
            let retry_after = response
                .headers()
                .get("Retry-After")
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.parse::<u64>().ok());
            let body = response.text().await.map_err(|err| {
                SourceError::Network(format!("reading body after {status}: {err}"))
            })?;
            let downloads = interpret_downloads_response_with(status, &body, retry_after)?;
            Ok(Fetched::Fresh {
                data: Box::new(ProjectData {
                    downloads: Some(downloads),
                    ..ProjectData::default()
                }),
                etag: None,
            })
        }
        #[cfg(not(feature = "http"))]
        {
            Err(SourceError::Network(
                "http feature disabled: npm downloads fetch unavailable".to_owned(),
            ))
        }
    }

    fn normalize(&self, payload: &Value) -> SourceResult<ProjectData> {
        let downloads = payload
            .get("downloads")
            .and_then(Value::as_u64)
            .ok_or_else(|| {
                SourceError::Parse("npm downloads payload misses `downloads`".to_owned())
            })?;
        Ok(ProjectData {
            downloads: Some(downloads),
            ..ProjectData::default()
        })
    }
}

/// Status interpreter for the downloads endpoint (rate limits included).
///
/// # Errors
/// See [`SourceError`].
pub fn interpret_downloads_response_with(
    status: u16,
    body: &str,
    retry_after_secs: Option<u64>,
) -> SourceResult<u64> {
    match status {
        200 => interpret_downloads_response(200, body),
        404 => Err(SourceError::NotFound(
            "package downloads not found".to_owned(),
        )),
        403 | 429 => Err(SourceError::RateLimited { retry_after_secs }),
        other => Err(SourceError::Network(format!(
            "npm downloads api answered {other}"
        ))),
    }
}

#[async_trait]
impl Source for NpmSource {
    fn kind(&self) -> SourceKind {
        SourceKind::Npm
    }

    /// Conditional `GET /{pkg}`.
    ///
    /// # Errors
    /// See [`SourceError`]. Status interpretation lives in the pure
    /// [`interpret_response`].
    #[cfg_attr(not(feature = "http"), allow(unused_variables))]
    async fn fetch(&self, id: &SourceId, etag: Option<&Etag>) -> SourceResult<Fetched> {
        if id.kind != SourceKind::Npm {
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
                "http feature disabled: npm live fetch unavailable".to_owned(),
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

    /// Realistic npm package document (left-pad, field order mirrored).
    const LEFT_PAD: &str = r#"{
      "name": "left-pad",
      "dist-tags": { "latest": "1.3.0" },
      "description": "String left pad",
      "homepage": "https://github.com/std-left-pad/left-pad#readme",
      "keywords": ["pad", "left", "string"],
      "license": "WTFPL",
      "repository": { "type": "git", "url": "git+https://github.com/std-left-pad/left-pad.git" },
      "versions": { "1.3.0": { "name": "left-pad", "version": "1.3.0" } }
    }"#;

    /// TDD: the full document maps onto the normalized model.
    #[test]
    fn normalizes_full_package_payload() {
        let payload: Value = serde_json::from_str(LEFT_PAD).expect("fixture");
        let data = normalize_package(&payload).expect("normalizes");
        assert_eq!(data.name, "left-pad");
        assert_eq!(data.version.as_deref(), Some("1.3.0"));
        assert_eq!(data.description.as_deref(), Some("String left pad"));
        assert_eq!(data.license.as_deref(), Some("WTFPL"));
        assert_eq!(data.language.as_deref(), Some("JavaScript"));
        assert_eq!(
            data.homepage.as_deref(),
            Some("https://github.com/std-left-pad/left-pad#readme")
        );
        // `git+` / `.git` shortcuts normalize to the browse URL.
        assert_eq!(
            data.registry_meta["npm"]["repository"],
            "https://github.com/std-left-pad/left-pad"
        );
        assert_eq!(
            data.registry_meta["topics"].as_array().map(Vec::len),
            Some(3)
        );
    }

    /// TDD: legacy `{"type": "MIT"}` licenses and missing optional fields.
    #[test]
    fn normalizes_legacy_and_minimal_payloads() {
        let payload = serde_json::json!({
            "name": "tiny",
            "license": { "type": "MIT" },
            "dist-tags": {}
        });
        let data = normalize_package(&payload).expect("normalizes");
        assert_eq!(data.license.as_deref(), Some("MIT"));
        assert!(data.version.is_none(), "no dist-tags.latest -> none");

        let payload = serde_json::json!({ "stars": 1 });
        assert_eq!(
            normalize_package(&payload).unwrap_err().code(),
            "source_parse_failure"
        );
    }

    /// TDD: package id validation — plain, scoped, and rejected shapes.
    #[test]
    fn package_id_validation() {
        assert!(validate_package_id("left-pad").is_ok());
        assert!(validate_package_id("@babel/core").is_ok());
        for bad in [
            "",
            "Left-Pad",       // uppercase
            "@missing-slash", // scoped without name
            "a/b/c",          // too many segments
            "/leading",
            "trailing/",
            "-leading",
            ".hidden",
        ] {
            assert!(
                validate_package_id(bad).is_err(),
                "`{bad}` must be rejected"
            );
        }
    }

    /// TDD: response policy — 200 + etag, conditional 304, 404, 429/403
    /// rate limits with `Retry-After`, unexpected statuses.
    #[test]
    fn interprets_response_statuses() {
        let fresh =
            interpret_response(None, 200, Some("\"abc123\""), None, LEFT_PAD).expect("fresh");
        let Fetched::Fresh { etag, data } = &fresh else {
            unreachable!("200 is fresh")
        };
        assert_eq!(etag.as_ref().map(|e| e.0.as_str()), Some("\"abc123\""));
        assert_eq!(data.name, "left-pad");

        assert_eq!(
            interpret_response(Some(&Etag("\"abc123\"".to_owned())), 304, None, None, "").unwrap(),
            Fetched::NotModified
        );
        assert!(interpret_response(None, 304, None, None, "").is_err());
        assert_eq!(
            interpret_response(None, 404, None, None, "{}")
                .unwrap_err()
                .code(),
            "source_not_found"
        );
        let err = interpret_response(None, 429, None, Some(7), "{}").unwrap_err();
        assert!(matches!(
            err,
            SourceError::RateLimited {
                retry_after_secs: Some(7)
            }
        ));
        assert_eq!(
            interpret_response(None, 403, None, None, "{}")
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

    /// TDD: downloads interpreter — happy path, 404, garbage.
    #[test]
    fn interprets_downloads_response() {
        assert_eq!(
            interpret_downloads_response(200, r#"{"downloads":12345}"#).unwrap(),
            12_345
        );
        assert_eq!(
            interpret_downloads_response(404, "{}").unwrap_err().code(),
            "source_not_found"
        );
        assert_eq!(
            interpret_downloads_response(200, "{}").unwrap_err().code(),
            "source_parse_failure"
        );
    }

    /// TDD: fetch rejects ids of foreign registries before any I/O.
    #[tokio::test]
    async fn fetch_rejects_foreign_kind() {
        let source = NpmSource::new().expect("adapter");
        let id = SourceId::new(SourceKind::Github, "acme/cli");
        assert_eq!(
            source.fetch(&id, None).await.unwrap_err().code(),
            "invalid_source_id"
        );
    }
}
