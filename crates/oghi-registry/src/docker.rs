//! Docker Hub registry adapter (ROADMAP-COMPONENTS Part 2, P0): image
//! repository document with pulls, stars and last-push metadata.
//!
//! `hub.docker.com` answers `200` with the repository document and does
//! **not** emit `ETag`s — freshness is governed purely by the shared cache
//! TTL. Throttling surfaces as `429` (with `Retry-After` when provided).
//!
//! Install command derived downstream from the `docker` `registry_meta`
//! namespace: `docker pull {owner}/{repo}`.

use async_trait::async_trait;
use oghi_core::{ProjectData, SourceId, SourceKind};
use serde_json::Value;

use crate::{Etag, Fetched, Source, SourceError, SourceResult};

/// Default Docker Hub API root.
pub const DEFAULT_API_BASE: &str = "https://hub.docker.com";

/// Docker Hub repository ids: exactly one `/` separating two non-empty
/// URL-safe segments (`owner/repo`); official images may omit the owner
/// (`library/nginx` is canonical, bare `nginx` is accepted and normalized
/// to the `library` namespace by callers upstream of this adapter).
///
/// # Errors
/// Returns [`SourceError::InvalidId`] for anything else.
pub fn validate_repo_id(id: &str) -> SourceResult<()> {
    let valid = !id.is_empty()
        && id.len() <= 255
        && id.matches('/').count() == 1
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/'))
        && !id.starts_with('/')
        && !id.ends_with('/');
    if !valid {
        return Err(SourceError::InvalidId {
            kind: SourceKind::Docker,
            id: id.to_owned(),
        });
    }
    Ok(())
}

/// Pure Docker Hub repository-document response interpreter (offline-tested).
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
                .map_err(|err| SourceError::Parse(format!("docker hub payload: {err}")))?;
            let data = normalize_repo(&payload)?;
            Ok(Fetched::Fresh {
                data: Box::new(data),
                etag: etag_header.map(|value| Etag(value.to_owned())),
            })
        }
        404 => Err(SourceError::NotFound(
            "docker repository not found".to_owned(),
        )),
        403 | 429 => Err(SourceError::RateLimited { retry_after_secs }),
        other => Err(SourceError::Network(format!("docker hub answered {other}"))),
    }
}

/// Normalizes the Docker Hub `/v2/repositories/{owner}/{repo}` payload.
///
/// Pulls map onto the shared `downloads` core so every template works on
/// day one (roadmap composition rule 3); stars and last-push stay in the
/// `docker` namespace of `registry_meta`.
///
/// # Errors
/// Returns [`SourceError::Parse`] when the payload has no usable name.
pub fn normalize_repo(payload: &Value) -> SourceResult<ProjectData> {
    let name = payload
        .get("name")
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| SourceError::Parse("docker payload misses `name`".to_owned()))?;
    let owner = payload
        .get("owner")
        .and_then(|owner| owner.get("username"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    let full_name = if owner.is_empty() {
        name.to_owned()
    } else {
        format!("{owner}/{name}")
    };

    let categories: Vec<Value> = payload
        .get("categories")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("name").and_then(Value::as_str))
                .map(|name| Value::String(name.to_owned()))
                .collect()
        })
        .unwrap_or_default();

    Ok(ProjectData {
        name: full_name.clone(),
        description: payload
            .get("description")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .filter(|d| !d.trim().is_empty()),
        downloads: payload.get("pull_count").and_then(Value::as_u64),
        homepage: payload
            .get("homepage_url")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .filter(|url| url.starts_with("http://") || url.starts_with("https://")),
        registry_meta: serde_json::json!({
            "docker": {
                "full_name": full_name,
                "pulls": payload.get("pull_count").and_then(Value::as_u64),
                "stars": payload.get("star_count").and_then(Value::as_u64),
                "last_push": payload.get("last_updated").and_then(Value::as_str),
                "is_official": payload.get("is_official").and_then(Value::as_bool),
            },
            "topics": categories,
        }),
        ..ProjectData::default()
    })
}

/// Docker Hub adapter. Cheap to clone; share one instance per process.
#[derive(Debug, Clone)]
pub struct DockerSource {
    api_base: String,
    #[cfg(feature = "http")]
    http: reqwest::Client,
}

impl DockerSource {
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

    /// Full URL of one repository document.
    #[must_use]
    pub fn url(&self, id: &str) -> String {
        format!(
            "{}/v2/repositories/{}/",
            self.api_base.trim_end_matches('/'),
            id
        )
    }
}

impl Default for DockerSource {
    fn default() -> Self {
        Self::new().expect("docker http client")
    }
}

#[async_trait]
impl Source for DockerSource {
    fn kind(&self) -> SourceKind {
        SourceKind::Docker
    }

    /// Conditional `GET /v2/repositories/{owner}/{repo}/`.
    ///
    /// # Errors
    /// See [`SourceError`].
    #[cfg_attr(not(feature = "http"), allow(unused_variables))]
    async fn fetch(&self, id: &SourceId, etag: Option<&Etag>) -> SourceResult<Fetched> {
        if id.kind != SourceKind::Docker {
            return Err(SourceError::InvalidId {
                kind: id.kind,
                id: id.id.clone(),
            });
        }
        validate_repo_id(&id.id)?;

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
                "http feature disabled: docker live fetch unavailable".to_owned(),
            ))
        }
    }

    fn normalize(&self, payload: &Value) -> SourceResult<ProjectData> {
        normalize_repo(payload)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    /// Realistic `/v2/repositories/{owner}/{repo}` payload (shape mirrored;
    /// numbers simplified).
    const NGINX_REPO: &str = r#"{
      "name": "oghi",
      "description": "Open Graph images for every registry, rendered in pure Rust",
      "is_official": false,
      "star_count": 1312,
      "pull_count": 8421337,
      "last_updated": "2026-10-20T09:15:00.123456Z",
      "homepage_url": "https://oghi.dev",
      "owner": { "username": "elcoosp" },
      "categories": [
        { "name": "Dev Ops", "slug": "dev-ops" },
        { "name": "Web Servers", "slug": "web-servers" }
      ]
    }"#;

    /// TDD: the repository document maps onto the normalized model —
    /// pulls are the shared `downloads` core, stars/last-push stay
    /// namespaced.
    #[test]
    fn normalizes_full_repo_payload() {
        let payload: Value = serde_json::from_str(NGINX_REPO).expect("fixture");
        let data = normalize_repo(&payload).expect("normalizes");
        assert_eq!(data.name, "elcoosp/oghi");
        assert_eq!(data.downloads, Some(8_421_337));
        assert_eq!(
            data.description.as_deref(),
            Some("Open Graph images for every registry, rendered in pure Rust")
        );
        assert_eq!(data.homepage.as_deref(), Some("https://oghi.dev"));
        assert_eq!(data.registry_meta["docker"]["stars"], 1_312);
        assert_eq!(
            data.registry_meta["docker"]["last_push"],
            "2026-10-20T09:15:00.123456Z"
        );
        assert_eq!(data.registry_meta["docker"]["is_official"], false);
        assert_eq!(
            data.registry_meta["topics"].as_array().map(Vec::len),
            Some(2)
        );
    }

    /// TDD: degraded payloads — missing owner keeps the bare name; no
    /// description / homepage / categories degrade to empty; no name is a
    /// parse error.
    #[test]
    fn normalizes_degraded_payloads() {
        let payload = serde_json::json!({
            "name": "nginx", "pull_count": 1_000_000_000u64, "is_official": true
        });
        let data = normalize_repo(&payload).expect("normalizes");
        assert_eq!(data.name, "nginx");
        assert_eq!(data.downloads, Some(1_000_000_000));
        assert!(data.description.is_none());
        assert_eq!(
            data.registry_meta["topics"].as_array().map(Vec::len),
            Some(0),
            "no categories → empty topic list"
        );

        assert_eq!(
            normalize_repo(&serde_json::json!({})).unwrap_err().code(),
            "source_parse_failure"
        );
    }

    /// TDD: repository id validation — exactly one slash, URL-safe.
    #[test]
    fn repo_id_validation() {
        assert!(validate_repo_id("elcoosp/oghi").is_ok());
        assert!(validate_repo_id("library/nginx").is_ok());
        assert!(validate_repo_id("grafana/grafana-oss").is_ok());
        for bad in [
            "",
            "nginx",
            "a/b/c",
            "/leading",
            "trailing/",
            "with space/x",
            "左/x",
        ] {
            assert!(validate_repo_id(bad).is_err(), "`{bad}` must be rejected");
        }
    }

    /// TDD: response policy — 200 (+ optional etag passthrough), 304, 404,
    /// 429 rate limit, 5xx, malformed JSON.
    #[test]
    fn interprets_response_statuses() {
        let fresh =
            interpret_response(None, 200, Some("\"etag-1\""), None, NGINX_REPO).expect("fresh");
        let Fetched::Fresh { etag, data } = &fresh else {
            unreachable!("200 is fresh")
        };
        assert_eq!(etag.as_ref().map(|e| e.0.as_str()), Some("\"etag-1\""));
        assert_eq!(data.name, "elcoosp/oghi");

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
        let source = DockerSource::new().expect("adapter");
        let id = SourceId::new(SourceKind::Npm, "elcoosp/oghi");
        assert_eq!(
            source.fetch(&id, None).await.unwrap_err().code(),
            "invalid_source_id"
        );
    }
}
