//! Homebrew formulae adapter (ROADMAP-COMPONENTS Part 2, P0): formula
//! document with install analytics, version and description.
//!
//! `formulae.brew.sh` answers `200` with the full formula JSON and does
//! **not** emit `ETag`s — freshness is governed purely by the shared cache
//! TTL. The analytics block (`analytics.install_on_request`) carries
//! rolling `30d` / `90d` / `365d` install counts; failures to find them
//! degrade to `None` (never a failed render).
//!
//! Install command derived downstream from the `brew` `registry_meta`
//! namespace: `brew install {formula}`.

use async_trait::async_trait;
use oghi_core::{ProjectData, SourceId, SourceKind};
use serde_json::Value;

use crate::{Etag, Fetched, Source, SourceError, SourceResult};

/// Default Homebrew formulae API root.
pub const DEFAULT_API_BASE: &str = "https://formulae.brew.sh";

/// Homebrew formula names: lowercase alphanumeric plus `-`, `@`, `.`, `_`
/// (versioned formulae like `openssl@3`, head-only names like `libgit2`).
///
/// # Errors
/// Returns [`SourceError::InvalidId`] for anything else.
pub fn validate_formula_id(id: &str) -> SourceResult<()> {
    let valid = !id.is_empty()
        && id.len() <= 100
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || matches!(c, '0'..='9' | '-' | '@' | '.' | '_'))
        && !id.starts_with('.')
        && !id.starts_with('-');
    if !valid {
        return Err(SourceError::InvalidId {
            kind: SourceKind::Brew,
            id: id.to_owned(),
        });
    }
    Ok(())
}

/// Pure Homebrew formula-document response interpreter (offline-tested).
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
                .map_err(|err| SourceError::Parse(format!("brew payload: {err}")))?;
            let data = normalize_formula(&payload)?;
            Ok(Fetched::Fresh {
                data: Box::new(data),
                etag: etag_header.map(|value| Etag(value.to_owned())),
            })
        }
        404 => Err(SourceError::NotFound("formula not found".to_owned())),
        403 | 429 => Err(SourceError::RateLimited { retry_after_secs }),
        other => Err(SourceError::Network(format!(
            "formulae.brew.sh answered {other}"
        ))),
    }
}

/// Reads one rolling window out of a Homebrew analytics block. The real
/// shape nests one level deeper than the window key:
/// `{"install": {"30d": {"ripgrep": 123}}, …}` — the inner object maps
/// per-formula (or per-os/version keys) to counts, so values are summed.
fn analytics_window(analytics: Option<&Value>, key: &str, window: &str) -> Option<u64> {
    analytics?
        .get(key)?
        .get(window)?
        .as_object()
        .map(|counts| counts.values().filter_map(Value::as_u64).sum())
}

/// Normalizes the Homebrew `/api/formula/{name}.json` payload.
///
/// Request-installs (30d) map onto the shared `downloads` core; all three
/// windows and the raw version stay in the `brew` namespace of
/// `registry_meta`.
///
/// # Errors
/// Returns [`SourceError::Parse`] when the payload has no usable name.
pub fn normalize_formula(payload: &Value) -> SourceResult<ProjectData> {
    let name = payload
        .get("name")
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| SourceError::Parse("brew payload misses `name`".to_owned()))?;
    let stable = payload
        .get("versions")
        .and_then(|versions| versions.get("stable"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    let analytics = payload.get("analytics");

    Ok(ProjectData {
        name: payload
            .get("full_name")
            .and_then(Value::as_str)
            .filter(|full| !full.trim().is_empty())
            .unwrap_or(name)
            .to_owned(),
        description: payload
            .get("desc")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .filter(|d| !d.trim().is_empty()),
        version: stable.clone(),
        homepage: payload
            .get("homepage")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .filter(|url| url.starts_with("http://") || url.starts_with("https://")),
        downloads: analytics_window(analytics, "install_on_request", "30d"),
        registry_meta: serde_json::json!({
            "brew": {
                "formula": name,
                "stable": stable,
                "installs_30d": analytics_window(analytics, "install", "30d"),
                "installs_90d": analytics_window(analytics, "install", "90d"),
                "installs_365d": analytics_window(analytics, "install", "365d"),
                "installs_on_request_30d": analytics_window(analytics, "install_on_request", "30d"),
            },
        }),
        ..ProjectData::default()
    })
}

/// Homebrew adapter. Cheap to clone; share one instance per process.
#[derive(Debug, Clone)]
pub struct BrewSource {
    api_base: String,
    #[cfg(feature = "http")]
    http: reqwest::Client,
}

impl BrewSource {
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

    /// Full URL of one formula document.
    #[must_use]
    pub fn url(&self, id: &str) -> String {
        format!(
            "{}/api/formula/{}.json",
            self.api_base.trim_end_matches('/'),
            id
        )
    }
}

impl Default for BrewSource {
    fn default() -> Self {
        Self::new().expect("brew http client")
    }
}

#[async_trait]
impl Source for BrewSource {
    fn kind(&self) -> SourceKind {
        SourceKind::Brew
    }

    /// Conditional `GET /api/formula/{name}.json`.
    ///
    /// # Errors
    /// See [`SourceError`].
    #[cfg_attr(not(feature = "http"), allow(unused_variables))]
    async fn fetch(&self, id: &SourceId, etag: Option<&Etag>) -> SourceResult<Fetched> {
        if id.kind != SourceKind::Brew {
            return Err(SourceError::InvalidId {
                kind: id.kind,
                id: id.id.clone(),
            });
        }
        validate_formula_id(&id.id)?;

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
                "http feature disabled: brew live fetch unavailable".to_owned(),
            ))
        }
    }

    fn normalize(&self, payload: &Value) -> SourceResult<ProjectData> {
        normalize_formula(payload)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    /// Realistic `/api/formula/ripgrep.json` payload (shape mirrored;
    /// numbers simplified).
    const RIPGREP_FORMULA: &str = r#"{
      "name": "ripgrep",
      "full_name": "ripgrep",
      "desc": "Search tool like grep and The Silver Searcher",
      "homepage": "https://github.com/BurntSushi/ripgrep",
      "versions": { "stable": "14.1.1", "head": "HEAD", "bottle": true },
      "analytics": {
        "install": {
          "30d": { "ripgrep": 212345 },
          "90d": { "ripgrep": 640112 },
          "365d": { "ripgrep": 2912004 }
        },
        "install_on_request": {
          "30d": { "ripgrep": 181002 },
          "90d": { "ripgrep": 540338 },
          "365d": { "ripgrep": 2401556 }
        }
      }
    }"#;

    /// TDD: the formula document maps onto the normalized model —
    /// request-installs (30d) are the shared `downloads` core, all windows
    /// stay namespaced.
    #[test]
    fn normalizes_full_formula_payload() {
        let payload: Value = serde_json::from_str(RIPGREP_FORMULA).expect("fixture");
        let data = normalize_formula(&payload).expect("normalizes");
        assert_eq!(data.name, "ripgrep");
        assert_eq!(data.version.as_deref(), Some("14.1.1"));
        assert_eq!(
            data.description.as_deref(),
            Some("Search tool like grep and The Silver Searcher")
        );
        assert_eq!(data.downloads, Some(181_002));
        assert_eq!(data.registry_meta["brew"]["installs_30d"], 212_345);
        assert_eq!(data.registry_meta["brew"]["installs_90d"], 640_112);
        assert_eq!(data.registry_meta["brew"]["installs_365d"], 2_912_004);
    }

    /// TDD: degraded payloads — no analytics block (downloads `None`), no
    /// description, missing formula name is a parse error.
    #[test]
    fn normalizes_degraded_payloads() {
        let payload = serde_json::json!({
            "name": "tiny", "versions": { "stable": "0.1.0" }
        });
        let data = normalize_formula(&payload).expect("normalizes");
        assert_eq!(data.version.as_deref(), Some("0.1.0"));
        assert!(data.downloads.is_none(), "no analytics block");
        assert!(data.description.is_none());

        assert_eq!(
            normalize_formula(&serde_json::json!({ "analytics": {} }))
                .unwrap_err()
                .code(),
            "source_parse_failure"
        );
    }

    /// TDD: formula id validation.
    #[test]
    fn formula_id_validation() {
        assert!(validate_formula_id("ripgrep").is_ok());
        assert!(validate_formula_id("openssl@3").is_ok());
        assert!(validate_formula_id("libgit2").is_ok());
        for bad in ["", "RipGrep", "with space", "a/b", "左", ".hidden", "-lead"] {
            assert!(
                validate_formula_id(bad).is_err(),
                "`{bad}` must be rejected"
            );
        }
    }

    /// TDD: response policy — 200 + etag passthrough, 304, 404, 429,
    /// 5xx, malformed JSON.
    #[test]
    fn interprets_response_statuses() {
        let fresh =
            interpret_response(None, 200, Some("\"w/1\""), None, RIPGREP_FORMULA).expect("fresh");
        let Fetched::Fresh { etag, data } = &fresh else {
            unreachable!("200 is fresh")
        };
        assert_eq!(etag.as_ref().map(|e| e.0.as_str()), Some("\"w/1\""));
        assert_eq!(data.name, "ripgrep");

        assert_eq!(
            interpret_response(Some(&Etag("\"w/1\"".to_owned())), 304, None, None, "").unwrap(),
            Fetched::NotModified
        );
        assert_eq!(
            interpret_response(None, 404, None, None, "404: Not Found")
                .unwrap_err()
                .code(),
            "source_not_found"
        );
        let err = interpret_response(None, 429, None, Some(10), "{}").unwrap_err();
        assert!(matches!(
            err,
            SourceError::RateLimited {
                retry_after_secs: Some(10)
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
        let source = BrewSource::new().expect("adapter");
        let id = SourceId::new(SourceKind::Crates, "ripgrep");
        assert_eq!(
            source.fetch(&id, None).await.unwrap_err().code(),
            "invalid_source_id"
        );
    }
}
