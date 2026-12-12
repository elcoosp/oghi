//! Hex registry adapter (ROADMAP-COMPONENTS Part 2, P1): the hex.pm package
//! document for the Elixir/Erlang ecosystem.
//!
//! `hex.pm` answers `200` with the package document and does **not** emit
//! `ETag`s on the API — freshness is governed purely by the shared cache
//! TTL. Throttling surfaces as `429`.
//!
//! Install line derived downstream from the `hex` `registry_meta`
//! namespace: the mix.exs dep tuple `{:name, "~> version"}` — hex.pm's own
//! copy text (there is no `mix hex.install` for packages; that task installs
//! Hex itself).

use async_trait::async_trait;
use oghi_core::{ProjectData, SourceId, SourceKind};
use serde_json::Value;

use crate::{Etag, Fetched, Source, SourceError, SourceResult};

/// Default Hex API root.
pub const DEFAULT_API_BASE: &str = "https://hex.pm";

/// Hex package ids: lowercase letters, digits, `_` (the hex.pm name
/// grammar); no slashes — packages live in one flat namespace.
///
/// # Errors
/// Returns [`SourceError::InvalidId`] for anything else.
pub fn validate_package_id(id: &str) -> SourceResult<()> {
    let valid = !id.is_empty()
        && id.len() <= 100
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    if !valid {
        return Err(SourceError::InvalidId {
            kind: SourceKind::Hex,
            id: id.to_owned(),
        });
    }
    Ok(())
}

/// Picks the newest release from the package document (pure).
///
/// Hex answers with a `releases` array; the adapter does not trust the
/// order and takes the maximum `inserted_at` (uniform UTC `Z` timestamps
/// compare lexically). Falls back to the first entry when timestamps are
/// absent.
#[must_use]
pub fn latest_release(payload: &Value) -> Option<&Value> {
    let releases = payload.get("releases")?.as_array()?;
    releases
        .iter()
        .max_by(|a, b| release_key(a).cmp(release_key(b)))
        .or_else(|| releases.first())
}

/// Lexical sort key for one release: `inserted_at` is a uniform UTC `Z`
/// timestamp in the hex.pm payload, so string order is time order.
fn release_key(release: &Value) -> &str {
    release
        .get("inserted_at")
        .and_then(Value::as_str)
        .unwrap_or_default()
}

/// Pure Hex `/api/packages/{name}` response interpreter (offline-tested).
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
                .map_err(|err| SourceError::Parse(format!("hex payload: {err}")))?;
            let data = normalize_package(&payload)?;
            Ok(Fetched::Fresh {
                data: Box::new(data),
                etag: etag_header.map(|value| Etag(value.to_owned())),
            })
        }
        404 => Err(SourceError::NotFound("hex package not found".to_owned())),
        403 | 429 => Err(SourceError::RateLimited { retry_after_secs }),
        other => Err(SourceError::Network(format!("hex answered {other}"))),
    }
}

/// Normalizes the Hex package document onto the shared `ProjectData` core.
///
/// `downloads.all` maps onto the shared `downloads` core; the weekly count,
/// licenses and docs link stay in the `hex` namespace.
///
/// # Errors
/// Returns [`SourceError::Parse`] when the payload has no usable `name`.
pub fn normalize_package(payload: &Value) -> SourceResult<ProjectData> {
    let name = payload
        .get("name")
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| SourceError::Parse("hex payload misses `name`".to_owned()))?;
    let latest_version = latest_release(payload)
        .and_then(|release| release.get("version"))
        .and_then(Value::as_str);
    let downloads = payload.get("downloads");
    let meta = payload.get("meta").cloned().unwrap_or(Value::Null);
    let licenses: Vec<Value> = meta
        .get("licenses")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let docs_link = meta
        .get("links")
        .and_then(|links| links.get("Docs"))
        .and_then(Value::as_str)
        .filter(|url| url.starts_with("http://") || url.starts_with("https://"));

    Ok(ProjectData {
        name: name.to_owned(),
        version: latest_version.map(str::to_owned),
        description: meta
            .get("description")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .filter(|d| !d.trim().is_empty()),
        downloads: downloads.and_then(|d| d.get("all")).and_then(Value::as_u64),
        homepage: docs_link.map(str::to_owned),
        license: licenses.first().and_then(Value::as_str).map(str::to_owned),
        registry_meta: serde_json::json!({
            "hex": {
                "name": name,
                "latest_version": latest_version,
                "downloads_week": downloads.and_then(|d| d.get("week")).and_then(Value::as_u64),
                "licenses": licenses,
                "docs_url": docs_link,
                "html_url": payload.get("html_url").and_then(Value::as_str),
            },
        }),
        ..ProjectData::default()
    })
}

/// Hex adapter. Cheap to clone; share one instance per process.
#[derive(Debug, Clone)]
pub struct HexSource {
    api_base: String,
    #[cfg(feature = "http")]
    http: reqwest::Client,
}

impl HexSource {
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

impl Default for HexSource {
    fn default() -> Self {
        Self::new().expect("hex http client")
    }
}

#[async_trait]
impl Source for HexSource {
    fn kind(&self) -> SourceKind {
        SourceKind::Hex
    }

    /// Conditional `GET /api/packages/{name}`.
    ///
    /// # Errors
    /// See [`SourceError`].
    #[cfg_attr(not(feature = "http"), allow(unused_variables))]
    async fn fetch(&self, id: &SourceId, etag: Option<&Etag>) -> SourceResult<Fetched> {
        if id.kind != SourceKind::Hex {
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
                "http feature disabled: hex live fetch unavailable".to_owned(),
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
    /// hex.pm API; numbers simplified). Releases deliberately appear
    /// newest-last to pin the timestamp scan.
    const PACKAGE_DOC: &str = r#"{
      "name": "phoenix",
      "html_url": "https://hex.pm/packages/phoenix",
      "meta": {
        "description": "Productive. Reliable. Fast.",
        "licenses": ["MIT"],
        "links": { "Docs": "https://hexdocs.pm/phoenix", "GitHub": "https://github.com/phoenixframework/phoenix" }
      },
      "downloads": { "all": 29000000, "week": 210000, "day": 30000 },
      "releases": [
        { "version": "1.7.20", "has_docs": true, "inserted_at": "2026-09-01T10:00:00.000000Z" },
        { "version": "1.7.21", "has_docs": true, "inserted_at": "2026-10-15T10:00:00.000000Z" },
        { "version": "1.8.0-rc.0", "has_docs": false, "inserted_at": "2026-10-20T10:00:00.000000Z" }
      ]
    }"#;

    /// TDD: the package document maps onto the normalized model — total
    /// downloads are the core, weekly count and links stay namespaced, and
    /// the newest release wins regardless of array order.
    #[test]
    fn normalizes_full_package_payload() {
        let payload: Value = serde_json::from_str(PACKAGE_DOC).expect("fixture");
        let data = normalize_package(&payload).expect("normalizes");
        assert_eq!(data.name, "phoenix");
        assert_eq!(data.version.as_deref(), Some("1.8.0-rc.0"));
        assert_eq!(data.downloads, Some(29_000_000));
        assert_eq!(
            data.description.as_deref(),
            Some("Productive. Reliable. Fast.")
        );
        assert_eq!(data.homepage.as_deref(), Some("https://hexdocs.pm/phoenix"));
        assert_eq!(data.license.as_deref(), Some("MIT"));
        assert_eq!(data.registry_meta["hex"]["downloads_week"], 210_000);
        assert_eq!(
            data.registry_meta["hex"]["html_url"],
            "https://hex.pm/packages/phoenix"
        );
    }

    /// TDD: degraded payloads — no releases keeps the version unset; a
    /// missing `meta` block degrades to empty; no name is a parse error.
    #[test]
    fn normalizes_degraded_payloads() {
        let payload = serde_json::json!({
            "name": "jason",
            "downloads": { "all": 14_000_000, "week": 90_000 },
            "meta": null
        });
        let data = normalize_package(&payload).expect("normalizes");
        assert_eq!(data.name, "jason");
        assert!(data.version.is_none());
        assert!(data.description.is_none());
        assert!(data.license.is_none());

        assert_eq!(
            normalize_package(&serde_json::json!({}))
                .unwrap_err()
                .code(),
            "source_parse_failure"
        );
    }

    /// TDD: the newest release is the max `inserted_at`, not the first
    /// array entry.
    #[test]
    fn latest_release_scans_timestamps() {
        let payload: Value = serde_json::from_str(PACKAGE_DOC).expect("fixture");
        let release = latest_release(&payload).expect("release");
        assert_eq!(release["version"], "1.8.0-rc.0");
        assert!(latest_release(&serde_json::json!({"releases": []})).is_none());
        assert!(latest_release(&serde_json::json!({})).is_none());
    }

    /// TDD: package id validation — hex.pm's lowercase name grammar.
    #[test]
    fn package_id_validation() {
        assert!(validate_package_id("phoenix").is_ok());
        assert!(validate_package_id("phx_new").is_ok());
        for bad in ["", "Phoenix", "a/b", "with space", "左"] {
            assert!(
                validate_package_id(bad).is_err(),
                "`{bad}` must be rejected"
            );
        }
    }

    /// TDD: response policy — 200 (+ optional etag passthrough), 304, 404,
    /// 429 rate limit, 5xx, malformed JSON.
    #[test]
    fn interprets_response_statuses() {
        let fresh =
            interpret_response(None, 200, Some("\"etag-1\""), None, PACKAGE_DOC).expect("fresh");
        let Fetched::Fresh { etag, data } = &fresh else {
            unreachable!("200 is fresh")
        };
        assert_eq!(etag.as_ref().map(|e| e.0.as_str()), Some("\"etag-1\""));
        assert_eq!(data.name, "phoenix");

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
        let source = HexSource::new().expect("adapter");
        let id = SourceId::new(SourceKind::Npm, "phoenix");
        assert_eq!(
            source.fetch(&id, None).await.unwrap_err().code(),
            "invalid_source_id"
        );
    }
}
