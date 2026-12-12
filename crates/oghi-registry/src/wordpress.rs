//! `WordPress.org` plugin registry adapter (P2 wave 2): the plugin directory
//! API.
//!
//! `api.wordpress.org` answers `GET /plugins/info/1.0/{slug}.json` with the
//! plugin metadata and **no** `ETag` — freshness is governed purely by the
//! shared cache TTL. Rate limiting on the public API is opaque; throttling
//! degrades through the normal stale-fallback path.
//!
//! Install line derived downstream from the `wp` `registry_meta`
//! namespace: `wp plugin install {slug}` — WP-CLI's own copy text.

use async_trait::async_trait;
use oghi_core::{ProjectData, SourceId, SourceKind};
use serde_json::Value;

use crate::{Etag, Fetched, Source, SourceError, SourceResult};

/// Default `WordPress.org` plugin API root.
pub const DEFAULT_API_BASE: &str = "https://api.wordpress.org";

/// `WordPress` plugin slugs: lowercase letters, digits and `-` (the
/// directory's URL grammar); no slashes.
///
/// # Errors
/// Returns [`SourceError::InvalidId`] for anything else.
pub fn validate_plugin_slug(id: &str) -> SourceResult<()> {
    let valid = !id.is_empty()
        && id.len() <= 100
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if !valid {
        return Err(SourceError::InvalidId {
            kind: SourceKind::Wordpress,
            id: id.to_owned(),
        });
    }
    Ok(())
}

/// Pure plugin-info response interpreter (offline-tested).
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
                .map_err(|err| SourceError::Parse(format!("wordpress payload: {err}")))?;
            let data = normalize_plugin(&payload)?;
            Ok(Fetched::Fresh {
                data: Box::new(data),
                etag: etag_header.map(|value| Etag(value.to_owned())),
            })
        }
        404 => Err(SourceError::NotFound(
            "wordpress plugin not found".to_owned(),
        )),
        403 | 429 => Err(SourceError::RateLimited { retry_after_secs }),
        other => Err(SourceError::Network(format!(
            "wordpress.org answered {other}"
        ))),
    }
}

/// Normalizes the plugin-info document onto the shared model.
///
/// Directory semantics: `active_installs` → the shared `downloads` slot
/// (the closest usage signal), `rating` (0–100 percent) and `num_ratings`
/// stay namespaced. The `author` field can be HTML-marked up in the wild —
/// the adapter strips tags defensively.
///
/// # Errors
/// Returns [`SourceError::Parse`] when the payload has no usable `slug`.
pub fn normalize_plugin(payload: &Value) -> SourceResult<ProjectData> {
    let slug = payload
        .get("slug")
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| SourceError::Parse("wordpress payload misses `slug`".to_owned()))?;
    let name = payload
        .get("name")
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .unwrap_or(slug);
    let author = payload
        .get("author")
        .and_then(Value::as_str)
        .map(strip_markup)
        .filter(|a| !a.trim().is_empty());
    let description = payload
        .get("description")
        .and_then(Value::as_str)
        .map(strip_markup)
        .filter(|d| !d.trim().is_empty());

    Ok(ProjectData {
        name: name.to_owned(),
        version: payload
            .get("version")
            .and_then(Value::as_str)
            .map(str::to_owned),
        description,
        downloads: payload.get("active_installs").and_then(Value::as_u64),
        homepage: payload
            .get("homepage")
            .and_then(Value::as_str)
            .filter(|url| url.starts_with("http://") || url.starts_with("https://"))
            .map(str::to_owned),
        registry_meta: serde_json::json!({
            "wp": {
                "slug": slug,
                "name": name,
                "author": author,
                "rating": payload.get("rating"),
                "num_ratings": payload.get("num_ratings"),
                "active_installs": payload.get("active_installs"),
                "requires_php": payload.get("requires_php"),
            },
        }),
        ..ProjectData::default()
    })
}

/// Removes HTML tags and collapses whitespace (the directory's free-text
/// fields sometimes arrive marked up).
fn strip_markup(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_tag = false;
    for ch in input.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            c if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `WordPress.org` adapter. Cheap to clone; share one instance per process.
#[derive(Debug, Clone)]
pub struct WordpressSource {
    api_base: String,
    #[cfg(feature = "http")]
    http: reqwest::Client,
}

impl WordpressSource {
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

    /// Full URL of one plugin document.
    #[must_use]
    pub fn url(&self, id: &str) -> String {
        format!(
            "{}/plugins/info/1.0/{}.json",
            self.api_base.trim_end_matches('/'),
            id
        )
    }
}

impl Default for WordpressSource {
    fn default() -> Self {
        Self::new().expect("wordpress http client")
    }
}

#[async_trait]
impl Source for WordpressSource {
    fn kind(&self) -> SourceKind {
        SourceKind::Wordpress
    }

    /// Conditional `GET /plugins/info/1.0/{slug}.json`.
    ///
    /// # Errors
    /// See [`SourceError`].
    #[cfg_attr(not(feature = "http"), allow(unused_variables))]
    async fn fetch(&self, id: &SourceId, etag: Option<&Etag>) -> SourceResult<Fetched> {
        if id.kind != SourceKind::Wordpress {
            return Err(SourceError::InvalidId {
                kind: id.kind,
                id: id.id.clone(),
            });
        }
        validate_plugin_slug(&id.id)?;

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
                "http feature disabled: wordpress live fetch unavailable".to_owned(),
            ))
        }
    }

    fn normalize(&self, payload: &Value) -> SourceResult<ProjectData> {
        normalize_plugin(payload)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    /// Realistic `/plugins/info/1.0/{slug}.json` payload.
    const PLUGIN_DOC: &str = r#"{
      "name": "Akismet Anti-spam",
      "slug": "akismet",
      "version": "5.3.4",
      "author": "<a href=\"https://automattic.com\">Automattic</a>",
      "homepage": "https://akismet.com/",
      "description": "Used by millions, Akismet is quite possibly the best way in the world to <strong>protect your blog</strong> from spam.",
      "active_installs": 5000000,
      "rating": 96,
      "num_ratings": 4120,
      "requires_php": "5.6"
    }"#;

    /// TDD: the plugin document maps onto the normalized model — markup is
    /// stripped, active installs land on the shared downloads slot.
    #[test]
    fn normalizes_full_plugin_payload() {
        let payload: Value = serde_json::from_str(PLUGIN_DOC).expect("fixture");
        let data = normalize_plugin(&payload).expect("normalizes");
        assert_eq!(data.name, "Akismet Anti-spam");
        assert_eq!(data.version.as_deref(), Some("5.3.4"));
        assert_eq!(
            data.downloads,
            Some(5_000_000),
            "active installs map to downloads"
        );
        assert_eq!(
            data.description.as_deref(),
            Some(
                "Used by millions, Akismet is quite possibly the best way in the world to protect your blog from spam."
            ),
            "markup stripped, whitespace collapsed"
        );
        assert_eq!(data.registry_meta["wp"]["author"], "Automattic");
        assert_eq!(data.registry_meta["wp"]["rating"], 96);
    }

    /// TDD: degraded payloads and slug validation.
    #[test]
    fn degraded_payloads_and_ids() {
        let payload = serde_json::json!({ "slug": "hello-dolly", "name": "Hello Dolly" });
        let data = normalize_plugin(&payload).expect("normalizes");
        assert_eq!(data.name, "Hello Dolly");
        assert!(data.version.is_none());
        assert_eq!(
            normalize_plugin(&serde_json::json!({ "name": "no slug" }))
                .unwrap_err()
                .code(),
            "source_parse_failure"
        );

        assert!(validate_plugin_slug("akismet").is_ok());
        assert!(validate_plugin_slug("hello-dolly").is_ok());
        for bad in ["", "Akismet", "a_b", "a/b", "左"] {
            assert!(
                validate_plugin_slug(bad).is_err(),
                "`{bad}` must be rejected"
            );
        }
    }

    /// TDD: response policy — 200 / 304 / 404 / 429 / 5xx / malformed.
    #[test]
    fn interprets_response_statuses() {
        let fresh = interpret_response(None, 200, None, None, PLUGIN_DOC).expect("fresh");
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
            interpret_response(None, 429, None, Some(45), "{}")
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
        let source = WordpressSource::new().expect("adapter");
        let id = SourceId::new(SourceKind::Npm, "akismet");
        assert_eq!(
            source.fetch(&id, None).await.unwrap_err().code(),
            "invalid_source_id"
        );
    }
}
