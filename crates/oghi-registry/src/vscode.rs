//! VS Code Marketplace adapter (ROADMAP-COMPONENTS Part 2, P0): extension
//! document with install statistics, rating and latest version.
//!
//! The public gallery API is a **POST** query
//! (`POST /_apis/public/gallery/extensionquery`) — the adapter builds the
//! canonical filter payload and interprets the response. The endpoint does
//! **not** emit `ETag`s; freshness is governed purely by the shared cache
//! TTL. Missing statistics degrade to `None` (never a failed render).
//!
//! Install command derived downstream from the `vscode` `registry_meta`
//! namespace: `code --install-extension {publisher}.{name}`.

use async_trait::async_trait;
use oghi_core::{ProjectData, SourceId, SourceKind};
use serde_json::Value;

use crate::{Etag, Fetched, Source, SourceError, SourceResult};

/// Default VS Code Marketplace root.
pub const DEFAULT_API_BASE: &str = "https://marketplace.visualstudio.com";

/// Extension ids: `publisher.extension` — both segments non-empty ASCII
/// alphanumerics with `-`/`_` allowed, exactly one `.` separating them.
///
/// # Errors
/// Returns [`SourceError::InvalidId`] for anything else.
pub fn validate_extension_id(id: &str) -> SourceResult<()> {
    let valid = !id.is_empty()
        && id.len() <= 214
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        && id.matches('.').count() == 1
        && matches!(id.split_once('.'), Some((p, e)) if !p.is_empty() && !e.is_empty());
    if !valid {
        return Err(SourceError::InvalidId {
            kind: SourceKind::Vscode,
            id: id.to_owned(),
        });
    }
    Ok(())
}

/// Builds the canonical gallery `extensionquery` request body for one
/// extension id (flags 914 = include versions + statistics + metadata).
#[must_use]
pub fn query_body(extension_id: &str) -> String {
    serde_json::json!({
        "filters": [{
            "criteria": [{ "filterType": 7, "value": extension_id }],
            "pageNumber": 1,
            "pageSize": 1,
            "sortBy": 0,
            "sortOrder": 0
        }],
        "assetTypes": [],
        "flags": 914
    })
    .to_string()
}

/// Pure VS Code Marketplace response interpreter (offline-tested).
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
                .map_err(|err| SourceError::Parse(format!("vscode payload: {err}")))?;
            let data = normalize_extension(&payload)?;
            Ok(Fetched::Fresh {
                data: Box::new(data),
                etag: etag_header.map(|value| Etag(value.to_owned())),
            })
        }
        404 => Err(SourceError::NotFound("extension not found".to_owned())),
        403 | 429 => Err(SourceError::RateLimited { retry_after_secs }),
        other => Err(SourceError::Network(format!(
            "vscode marketplace answered {other}"
        ))),
    }
}

/// Reads one statistic out of an extension's `statistics` array.
fn statistic(extension: Option<&Value>, name: &str) -> Option<f64> {
    extension?
        .get("statistics")?
        .as_array()?
        .iter()
        .find(|stat| stat.get("statisticName").and_then(Value::as_str) == Some(name))
        .and_then(|stat| stat.get("value"))
        .and_then(Value::as_f64)
}

/// Normalizes the gallery `extensionquery` response payload
/// (`{ results: [ { extensions: [ … ] } ] }`).
///
/// Installs map onto the shared `downloads` core; rating, publisher and
/// the extension id stay in the `vscode` namespace of `registry_meta`.
///
/// # Errors
/// Returns [`SourceError::Parse`] when the response carries no extension
/// (unknown ids answer `200` with an empty results array).
pub fn normalize_extension(payload: &Value) -> SourceResult<ProjectData> {
    let extension = payload
        .get("results")
        .and_then(|results| results.get(0))
        .and_then(|result| result.get("extensions"))
        .and_then(|extensions| extensions.get(0))
        .ok_or_else(|| {
            SourceError::NotFound("extension not found (empty query results)".to_owned())
        })?;

    let publisher = extension
        .get("publisher")
        .and_then(|publisher| publisher.get("publisherName"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    let raw_name = extension
        .get("extensionName")
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| SourceError::Parse("vscode payload misses `extensionName`".to_owned()))?;
    let full_id = format!("{publisher}.{raw_name}");
    let latest = extension
        .get("versions")
        .and_then(Value::as_array)
        .and_then(|versions| versions.first())
        .map(|version| {
            (
                version
                    .get("version")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                version
                    .get("lastUpdated")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
            )
        });
    // Marketplace statistics are floats by contract; installs are
    // non-negative whole counts — round, and reject anything else.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let installs = statistic(Some(extension), "install")
        .filter(|value| value.is_finite() && *value >= 0.0)
        .map(|value| value.round() as u64);

    Ok(ProjectData {
        name: extension
            .get("displayName")
            .and_then(Value::as_str)
            .filter(|display| !display.trim().is_empty())
            .unwrap_or(&full_id)
            .to_owned(),
        description: extension
            .get("shortDescription")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .filter(|d| !d.trim().is_empty()),
        version: latest.as_ref().and_then(|(version, _)| version.clone()),
        downloads: installs,
        registry_meta: serde_json::json!({
            "vscode": {
                "extension_id": full_id,
                "publisher": publisher,
                "installs": statistic(Some(extension), "install"),
                "rating": statistic(Some(extension), "averagerating"),
                "rating_count": statistic(Some(extension), "ratingcount"),
                "last_updated": latest.as_ref().and_then(|(_, updated)| updated.clone()),
            },
        }),
        ..ProjectData::default()
    })
}

/// VS Code Marketplace adapter. Cheap to clone; share one instance per
/// process.
#[derive(Debug, Clone)]
pub struct VscodeSource {
    api_base: String,
    #[cfg(feature = "http")]
    http: reqwest::Client,
}

impl VscodeSource {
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

    /// Full URL of the gallery query endpoint.
    #[must_use]
    pub fn url(&self) -> String {
        format!(
            "{}/_apis/public/gallery/extensionquery",
            self.api_base.trim_end_matches('/')
        )
    }
}

impl Default for VscodeSource {
    fn default() -> Self {
        Self::new().expect("vscode http client")
    }
}

#[async_trait]
impl Source for VscodeSource {
    fn kind(&self) -> SourceKind {
        SourceKind::Vscode
    }

    /// `POST /_apis/public/gallery/extensionquery` with the canonical
    /// filter body (`query_body`).
    ///
    /// # Errors
    /// See [`SourceError`].
    #[cfg_attr(not(feature = "http"), allow(unused_variables))]
    async fn fetch(&self, id: &SourceId, _etag: Option<&Etag>) -> SourceResult<Fetched> {
        if id.kind != SourceKind::Vscode {
            return Err(SourceError::InvalidId {
                kind: id.kind,
                id: id.id.clone(),
            });
        }
        validate_extension_id(&id.id)?;

        #[cfg(feature = "http")]
        {
            let response = self
                .http
                .post(self.url())
                .header("Accept", "application/json;api-version=3.0-preview.1")
                .header("Content-Type", "application/json")
                .body(query_body(&id.id))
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
            interpret_response(_etag, status, etag_header.as_deref(), retry_after, &body)
        }
        #[cfg(not(feature = "http"))]
        {
            Err(SourceError::Network(
                "http feature disabled: vscode live fetch unavailable".to_owned(),
            ))
        }
    }

    fn normalize(&self, payload: &Value) -> SourceResult<ProjectData> {
        normalize_extension(payload)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    /// Realistic gallery `extensionquery` response (shape mirrored;
    /// numbers simplified).
    const EVEN_TOML_QUERY: &str = r#"{
      "results": [{
        "extensions": [{
          "publisher": { "publisherName": "tamasfe", "displayName": "Tamas Fejerpataky" },
          "extensionName": "even-better-toml",
          "displayName": "Even Better TOML",
          "shortDescription": "Fully-featured TOML support for VS Code",
          "versions": [{
            "version": "0.19.2",
            "lastUpdated": "2026-09-14T10:00:00.000Z"
          }],
          "statistics": [
            { "statisticName": "install", "value": 1812334.0 },
            { "statisticName": "averagerating", "value": 4.8 },
            { "statisticName": "ratingcount", "value": 210.0 }
          ]
        }],
        "paging": { "pageNumber": 1, "totalItems": 1 }
      }]
    }"#;

    /// TDD: the query response maps onto the normalized model — installs
    /// are the shared `downloads` core, rating/publisher stay namespaced.
    #[test]
    fn normalizes_full_query_response() {
        let payload: Value = serde_json::from_str(EVEN_TOML_QUERY).expect("fixture");
        let data = normalize_extension(&payload).expect("normalizes");
        assert_eq!(data.name, "Even Better TOML");
        assert_eq!(data.version.as_deref(), Some("0.19.2"));
        assert_eq!(data.downloads, Some(1_812_334));
        assert_eq!(
            data.description.as_deref(),
            Some("Fully-featured TOML support for VS Code")
        );
        assert_eq!(
            data.registry_meta["vscode"]["extension_id"],
            "tamasfe.even-better-toml"
        );
        assert_eq!(data.registry_meta["vscode"]["publisher"], "tamasfe");
        assert_eq!(data.registry_meta["vscode"]["rating"], 4.8);
    }

    /// TDD: degraded payloads — no display name falls back to the full id;
    /// an empty results array is `NotFound` (unknown id); a missing
    /// extensionName is a parse error.
    #[test]
    fn normalizes_degraded_payloads() {
        let payload = serde_json::json!({
            "results": [{ "extensions": [{
                "publisher": { "publisherName": "acme" },
                "extensionName": "toolkit"
            }] }]
        });
        let data = normalize_extension(&payload).expect("normalizes");
        assert_eq!(data.name, "acme.toolkit");
        assert!(data.downloads.is_none(), "no statistics block");
        assert!(data.version.is_none(), "no versions array");

        assert_eq!(
            normalize_extension(&serde_json::json!({ "results": [{ "extensions": [] }] }))
                .unwrap_err()
                .code(),
            "source_not_found"
        );
        let missing_name = serde_json::json!({
            "results": [{ "extensions": [{ "publisher": { "publisherName": "acme" } }] }]
        });
        assert_eq!(
            normalize_extension(&missing_name).unwrap_err().code(),
            "source_parse_failure"
        );
    }

    /// TDD: extension id validation + canonical query body shape.
    #[test]
    fn extension_id_validation_and_query_body() {
        assert!(validate_extension_id("tamasfe.even-better-toml").is_ok());
        assert!(validate_extension_id("rust-lang.rust-analyzer").is_ok());
        for bad in [
            "",
            "nopublisher",
            ".leading",
            "trailing.",
            "a.b.c",
            "with space.x",
            "左.x",
        ] {
            assert!(
                validate_extension_id(bad).is_err(),
                "`{bad}` must be rejected"
            );
        }

        let body: Value = serde_json::from_str(&query_body("tamasfe.even-better-toml"))
            .expect("query body parses");
        assert_eq!(
            body["filters"][0]["criteria"][0]["value"],
            "tamasfe.even-better-toml"
        );
        assert_eq!(body["filters"][0]["pageSize"], 1);
    }

    /// TDD: response policy — 200 (+ etag passthrough), 304, 404, 429,
    /// 5xx, malformed JSON.
    #[test]
    fn interprets_response_statuses() {
        let fresh =
            interpret_response(None, 200, Some("\"q/7\""), None, EVEN_TOML_QUERY).expect("fresh");
        let Fetched::Fresh { etag, data } = &fresh else {
            unreachable!("200 is fresh")
        };
        assert_eq!(etag.as_ref().map(|e| e.0.as_str()), Some("\"q/7\""));
        assert_eq!(data.name, "Even Better TOML");

        assert_eq!(
            interpret_response(Some(&Etag("\"q/7\"".to_owned())), 304, None, None, "").unwrap(),
            Fetched::NotModified
        );
        assert_eq!(
            interpret_response(None, 404, None, None, "{}")
                .unwrap_err()
                .code(),
            "source_not_found"
        );
        let err = interpret_response(None, 429, None, Some(5), "{}").unwrap_err();
        assert!(matches!(
            err,
            SourceError::RateLimited {
                retry_after_secs: Some(5)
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
        let source = VscodeSource::new().expect("adapter");
        let id = SourceId::new(SourceKind::Pypi, "tamasfe.even-better-toml");
        assert_eq!(
            source.fetch(&id, None).await.unwrap_err().code(),
            "invalid_source_id"
        );
    }
}
