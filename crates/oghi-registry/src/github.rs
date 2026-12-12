//! GitHub repository adapter (SPEC §6.2).
//!
//! M1 shipped the request pipeline with the **pure response interpreter**
//! [`interpret_response`] (tested offline against real GitHub payload
//! fixtures). Since M2, sibling endpoints live in [`crate::github_extras`]
//! (releases, contributors) and the caching layer in [`crate::service`].
//!
//! Rate-limit policy (SPEC §14): conditional requests via `If-None-Match`
//! keep oghi off the 60 req/h unauthenticated budget as long as payloads
//! are unchanged; an exhausted budget surfaces as
//! [`SourceError::RateLimited`] so callers can serve stale data with a
//! "cached" banner instead of failing.

use async_trait::async_trait;
use oghi_core::{ProjectData, SourceId, SourceKind};
use serde_json::Value;

use crate::{Etag, Fetched, Source, SourceError, SourceResult};

/// Default GitHub REST API root.
pub const DEFAULT_API_BASE: &str = "https://api.github.com";

/// Shared HTTP plumbing of the GitHub adapters: API root + token + a
/// pre-configured client (user agent, timeout). Sibling endpoints
/// ([`crate::github_extras`]) reuse this so every request carries the same
/// identity and conditional-request behavior.
#[derive(Debug, Clone)]
pub struct EndpointClient {
    api_base: String,
    token: Option<String>,
    #[cfg(feature = "http")]
    http: reqwest::Client,
}

impl EndpointClient {
    /// Builds the shared client; `token` enables the higher budget.
    ///
    /// # Errors
    /// Returns [`SourceError::Network`] when the HTTP client cannot be
    /// constructed (TLS backend failure).
    pub fn new(token: Option<String>) -> SourceResult<Self> {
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
            token,
            #[cfg(feature = "http")]
            http,
        })
    }

    /// Overrides the API root (tests point it at an alternative host).
    pub fn set_api_base(&mut self, api_base: impl Into<String>) {
        self.api_base = api_base.into();
    }

    /// Full URL of one endpoint path under the API root.
    #[must_use]
    pub fn url(&self, path: &str) -> String {
        format!(
            "{}/{}",
            self.api_base.trim_end_matches('/'),
            path.trim_start_matches('/')
        )
    }

    /// Pre-configured GET builder (JSON accept + bearer auth when set).
    #[cfg(feature = "http")]
    pub fn get(&self, url: &str) -> reqwest::RequestBuilder {
        self.get_with_accept(url, "application/vnd.github+json")
    }

    /// GET builder with an explicit accept header (the `star-history`
    /// sibling needs `application/vnd.github.star+json` — ADR-38).
    #[cfg(feature = "http")]
    pub fn get_with_accept(&self, url: &str, accept: &str) -> reqwest::RequestBuilder {
        let request = self.http.get(url).header("Accept", accept);
        if let Some(token) = &self.token {
            return request.bearer_auth(token);
        }
        request
    }
}

/// GitHub repository adapter. Cheap to clone; share one instance per
/// process.
#[derive(Debug, Clone)]
pub struct GitHubSource {
    client: EndpointClient,
}

impl GitHubSource {
    /// Builds an adapter; `token` enables the higher authenticated budget.
    ///
    /// # Errors
    /// Returns [`SourceError::Network`] when the HTTP client cannot be
    /// constructed (TLS backend failure).
    pub fn new(token: Option<String>) -> SourceResult<Self> {
        Ok(Self {
            client: EndpointClient::new(token)?,
        })
    }

    /// Overrides the API root (tests point it at an alternative host).
    #[must_use]
    pub fn with_api_base(mut self, api_base: impl Into<String>) -> Self {
        self.client.set_api_base(api_base);
        self
    }

    /// Validates `owner/repo` coordinates.
    ///
    /// # Errors
    /// Returns [`SourceError::InvalidId`] unless the id is exactly
    /// `owner/repo` with two non-empty segments.
    pub fn validate_repo_id(id: &str) -> SourceResult<()> {
        let mut parts = id.split('/');
        let valid = matches!(
            (parts.next(), parts.next(), parts.next()),
            (Some(owner), Some(repo), None) if !owner.is_empty() && !repo.is_empty()
        );
        if !valid {
            return Err(SourceError::InvalidId {
                kind: SourceKind::Github,
                id: id.to_owned(),
            });
        }
        Ok(())
    }
}

#[async_trait]
impl Source for GitHubSource {
    fn kind(&self) -> SourceKind {
        SourceKind::Github
    }

    /// Conditional `GET /repos/{owner}/{repo}`.
    ///
    /// # Errors
    /// See [`SourceError`]. The status/etag/body interpretation itself lives
    /// in the pure [`interpret_response`].
    #[cfg_attr(not(feature = "http"), allow(unused_variables))]
    async fn fetch(&self, id: &SourceId, etag: Option<&Etag>) -> SourceResult<Fetched> {
        if id.kind != SourceKind::Github {
            return Err(SourceError::InvalidId {
                kind: id.kind,
                id: id.id.clone(),
            });
        }
        Self::validate_repo_id(&id.id)?;

        #[cfg(feature = "http")]
        {
            let url = self.client.url(&format!("repos/{}", id.id));
            let mut request = self.client.get(&url);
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
                "http feature disabled: GitHub live fetch unavailable".to_owned(),
            ))
        }
    }

    /// Maps the GitHub *repository* payload onto [`ProjectData`].
    /// Release and contributor enrichment are sibling endpoints
    /// ([`crate::github_extras`]) with their own etags, merged by callers.
    fn normalize(&self, payload: &Value) -> SourceResult<ProjectData> {
        normalize_repo(payload)
    }
}

/// Pure GitHub `GET /repos/{owner}/{repo}` response interpreter.
///
/// Split from the HTTP glue so the entire status/etag/payload policy is
/// unit-tested offline (no network in tests).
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
                .map_err(|err| SourceError::Parse(format!("github repo payload: {err}")))?;
            let data = normalize_repo(&payload)?;
            Ok(Fetched::Fresh {
                data: Box::new(data),
                etag: etag_header.map(|value| Etag(value.to_owned())),
            })
        }
        404 => Err(SourceError::NotFound("repository not found".to_owned())),
        403 => Err(SourceError::RateLimited { retry_after_secs }),
        other => Err(SourceError::Network(format!("github api answered {other}"))),
    }
}

/// Normalizes the GitHub repository payload (offline-fixture tested).
///
/// # Errors
/// Returns [`SourceError::Parse`] when the payload has no usable name.
pub fn normalize_repo(payload: &Value) -> SourceResult<ProjectData> {
    let str_field = |key: &str| {
        payload
            .get(key)
            .and_then(Value::as_str)
            .map(str::to_owned)
            .filter(|value| !value.trim().is_empty())
    };

    let name = str_field("name")
        .or_else(|| {
            // Fallback: last path segment of `full_name` (`owner/repo`).
            payload
                .get("full_name")
                .and_then(Value::as_str)
                .and_then(|full| full.rsplit('/').next())
                .filter(|value| !value.trim().is_empty())
                .map(str::to_owned)
        })
        .ok_or_else(|| SourceError::Parse("github payload misses `name`".to_owned()))?;

    // GitHub answers "NOASSERTION"/"OTHER" for unrecognized licenses; oghi
    // only carries real SPDX ids.
    let license = payload
        .get("license")
        .and_then(|license| license.get("spdx_id"))
        .and_then(Value::as_str)
        .filter(|spdx| !spdx.is_empty() && *spdx != "NOASSERTION" && *spdx != "OTHER")
        .map(str::to_owned);

    let mut data = ProjectData {
        name,
        description: str_field("description"),
        language: str_field("language"),
        license,
        homepage: str_field("homepage"),
        stars: payload.get("stargazers_count").and_then(Value::as_u64),
        forks: payload.get("forks_count").and_then(Value::as_u64),
        open_issues: payload.get("open_issues_count").and_then(Value::as_u64),
        avatar_url: payload
            .get("owner")
            .and_then(|owner| owner.get("avatar_url"))
            .and_then(Value::as_str)
            .map(str::to_owned),
        ..ProjectData::default()
    };
    data.homepage = data
        .homepage
        .filter(|url| url.starts_with("http://") || url.starts_with("https://"));

    // Registry-specific ride-along (SPEC §6.2) for template power users
    // and the audit engine (topics feed the §9 scoring).
    data.registry_meta = serde_json::json!({
        "github": {
            "full_name": payload.get("full_name").and_then(Value::as_str),
            "html_url": str_field("html_url"),
        },
        "topics": payload
            .get("topics")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default(),
    });
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    /// Realistic `GET /repos/kane50613/takumi` payload (field order and
    /// extra fields mirrored from the live API).
    const TAKUMI_REPO: &str = r#"{
      "id": 812345677,
      "node_id": "R_kgDOMxYLng",
      "name": "takumi",
      "full_name": "kane50613/takumi",
      "private": false,
      "owner": {
        "login": "kane50613",
        "avatar_url": "https://avatars.githubusercontent.com/u/24569722?v=4"
      },
      "html_url": "https://github.com/kane50613/takumi",
      "description": "Render your OG image & download it as PNG / JPEG with various frameworks.",
      "homepage": "https://takumi.kane.tw",
      "stargazers_count": 3100,
      "forks_count": 81,
      "open_issues_count": 12,
      "language": "Rust",
      "license": { "key": "mit", "name": "MIT License", "spdx_id": "MIT" },
      "default_branch": "main"
    }"#;

    /// TDD: the full payload maps onto the normalized model.
    #[test]
    fn normalizes_full_repo_payload() {
        let source = GitHubSource::new(None).expect("adapter");
        let data = source
            .normalize(&serde_json::from_str(TAKUMI_REPO).expect("fixture json"))
            .expect("normalizes");
        assert_eq!(data.name, "takumi");
        assert_eq!(data.stars, Some(3100));
        assert_eq!(data.forks, Some(81));
        assert_eq!(data.open_issues, Some(12));
        assert_eq!(data.language.as_deref(), Some("Rust"));
        assert_eq!(data.license.as_deref(), Some("MIT"));
        assert_eq!(data.homepage.as_deref(), Some("https://takumi.kane.tw"));
        assert_eq!(
            data.avatar_url.as_deref(),
            Some("https://avatars.githubusercontent.com/u/24569722?v=4")
        );
        assert_eq!(
            data.registry_meta["github"]["full_name"],
            "kane50613/takumi"
        );
    }

    /// TDD: degraded payloads still normalize (SPEC §6.2 graceful fallback).
    #[test]
    fn normalizes_minimal_payload() {
        let source = GitHubSource::new(None).expect("adapter");
        let payload = serde_json::json!({
            "name": "left-pad",
            "license": { "spdx_id": "NOASSERTION" },
            "homepage": "",
            "stargazers_count": 0
        });
        let data = source.normalize(&payload).expect("normalizes");
        assert_eq!(data.name, "left-pad");
        assert!(data.license.is_none(), "NOASSERTION is not an SPDX id");
        assert!(data.homepage.is_none(), "empty homepage dropped");
        assert_eq!(data.stars, Some(0));
    }

    /// TDD: name falls back to the last `full_name` segment; a payload
    /// without any name is a parse failure.
    #[test]
    fn name_fallback_and_failure() {
        let payload = serde_json::json!({ "full_name": "acme/toolkit" });
        let data = GitHubSource::new(None)
            .expect("adapter")
            .normalize(&payload)
            .expect("normalizes");
        assert_eq!(data.name, "toolkit");

        let payload = serde_json::json!({ "stars": 1 });
        let err = GitHubSource::new(None)
            .expect("adapter")
            .normalize(&payload)
            .unwrap_err();
        assert_eq!(err.code(), "source_parse_failure");
    }

    /// TDD: repo ids must be exactly `owner/repo`.
    #[test]
    fn repo_id_validation() {
        assert!(GitHubSource::validate_repo_id("kane50613/takumi").is_ok());
        for bad in ["", "takumi", "a/b/c", "/repo", "owner/"] {
            assert!(
                GitHubSource::validate_repo_id(bad).is_err(),
                "`{bad}` must be rejected"
            );
        }
    }

    /// TDD: response policy — 200 with etag, conditional 304, 404, 403
    /// rate limit with `Retry-After`, and unexpected statuses.
    #[test]
    fn interprets_response_statuses() {
        let payload = TAKUMI_REPO;

        // 200 -> fresh + etag captured for the next conditional request.
        let fresh = interpret_response(None, 200, Some("W/\"v1\""), None, payload).expect("fresh");
        let Fetched::Fresh { etag, data } = &fresh else {
            unreachable!("200 is fresh")
        };
        assert_eq!(etag.as_ref().map(|e| e.0.as_str()), Some("W/\"v1\""));
        assert_eq!(data.name, "takumi");

        // 304 with a request etag -> NotModified (quota-free, SPEC §6.2).
        assert_eq!(
            interpret_response(Some(&Etag("W/\"v1\"".to_owned())), 304, None, None, "").unwrap(),
            Fetched::NotModified
        );

        // 304 without a request etag is a protocol violation.
        assert!(interpret_response(None, 304, None, None, "").is_err());

        // 404 -> NotFound.
        assert_eq!(
            interpret_response(None, 404, None, None, "{}")
                .unwrap_err()
                .code(),
            "source_not_found"
        );

        // 403 -> RateLimited carrying the Retry-After hint.
        let err = interpret_response(None, 403, None, Some(42), "{}").unwrap_err();
        assert_eq!(err.code(), "source_rate_limited");
        assert!(
            matches!(
                err,
                SourceError::RateLimited {
                    retry_after_secs: Some(42)
                }
            ),
            "retry hint must survive: {err:?}"
        );

        // 500 -> Network.
        assert_eq!(
            interpret_response(None, 500, None, None, "boom")
                .unwrap_err()
                .code(),
            "source_network_failure"
        );

        // 200 with a non-JSON body -> Parse.
        assert_eq!(
            interpret_response(None, 200, None, None, "<html>gateway</html>")
                .unwrap_err()
                .code(),
            "source_parse_failure"
        );
    }

    /// TDD: fetch rejects ids of foreign registries instead of mis-requesting.
    #[tokio::test]
    async fn fetch_rejects_foreign_kind() {
        let source = GitHubSource::new(None).expect("adapter");
        let id = SourceId::new(SourceKind::Npm, "left-pad");
        assert_eq!(
            source.fetch(&id, None).await.unwrap_err().code(),
            "invalid_source_id"
        );
    }

    /// Opt-in live smoke test against the real API (network + rate budget):
    /// `cargo test -p oghi-registry -- --ignored`
    ///
    /// Asserts strictly on `Fresh`; on a registry rate limit (common from
    /// datacenter IPs without a token) it passes with a notice — the offline
    /// interpreter tests already pin the `RateLimited` classification.
    #[tokio::test]
    #[ignore = "live network test; run explicitly"]
    async fn live_fetch_takumi() {
        let source = GitHubSource::new(None).expect("adapter");
        let id = SourceId::parse("gh/kane50613/takumi").expect("id");
        match source.fetch(&id, None).await {
            Ok(Fetched::Fresh { data, .. }) => {
                assert_eq!(data.name, "takumi");
                assert!(data.stars.unwrap_or(0) > 1_000);
            }
            Ok(Fetched::NotModified) => unreachable!("first unconditional fetch is fresh"),
            Err(SourceError::RateLimited { .. }) => {
                eprintln!(
                    "notice: registry rate-limited this host (no token, datacenter IP); \
                     classification is pinned by the offline interpreter tests"
                );
            }
            Err(err) => panic!("unexpected live failure: {err}"),
        }
    }
}
