//! Packagist registry adapter (ROADMAP-COMPONENTS Part 2, P1): the
//! `packagist.org` package document for the PHP/Composer ecosystem.
//!
//! `packagist.org` answers `200` with the package document (downloads,
//! favers, version map) and does **not** emit `ETag`s — freshness is
//! governed purely by the shared cache TTL. Throttling surfaces as `429`.
//!
//! Install command derived downstream from the `packagist` `registry_meta`
//! namespace: `composer require {vendor}/{package}`.

use async_trait::async_trait;
use oghi_core::{ProjectData, SourceId, SourceKind};
use serde_json::{Map, Value};

use crate::{Etag, Fetched, Source, SourceError, SourceResult};

/// Default Packagist API root.
pub const DEFAULT_API_BASE: &str = "https://packagist.org";

/// Packagist package ids: exactly one `/` separating two non-empty segments
/// of lowercase letters, digits, `_`, `-`, `.` (Composer's canonical
/// `vendor/package` form).
///
/// # Errors
/// Returns [`SourceError::InvalidId`] for anything else.
pub fn validate_package_id(id: &str) -> SourceResult<()> {
    let valid = id.matches('/').count() == 1
        && !id.starts_with('/')
        && !id.ends_with('/')
        && id.len() <= 200
        && id.chars().all(|c| {
            c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_' | '.' | '/')
        });
    if !valid {
        return Err(SourceError::InvalidId {
            kind: SourceKind::Packagist,
            id: id.to_owned(),
        });
    }
    Ok(())
}

/// Extracts the newest version name from a Packagist `versions` map (pure).
///
/// Branch heads (`dev-main`, `2.x-dev`) are skipped; the rest are ranked by
/// their numeric triple (`v` prefixes and `-beta.1`-style suffixes are
/// stripped before parsing, unparsable segments rank as zero). When no
/// numeric candidate exists (pre-release-only maps) the first entry is kept
/// so the card still shows something truthful.
#[must_use]
pub fn latest_version(versions: &Map<String, Value>) -> Option<&str> {
    let candidates: Vec<&String> = versions
        .keys()
        .filter(|name| {
            let name = name.as_str();
            let stem = name.strip_prefix('v').unwrap_or(name);
            !name.contains("dev")
                && stem.split('.').next().is_some_and(|major| {
                    !major.is_empty() && major.chars().all(|c| c.is_ascii_digit())
                })
        })
        .collect();
    let best = candidates
        .iter()
        .max_by(|a, b| version_key(a.as_str()).cmp(&version_key(b.as_str())));
    best.map(|name| name.as_str()).or_else(|| {
        // No numeric candidate at all (pre-release-only packages): keep the
        // first entry so the card still shows something truthful.
        versions.keys().next().map(String::as_str)
    })
}

/// Sort key for a version name: `(major, minor, patch)` parsed leniently —
/// unparsable segments rank as zero, suffixes (`-beta.1`) are ignored for
/// ordering beyond the triple.
fn version_key(name: &str) -> (u64, u64, u64) {
    let stem = name.strip_prefix('v').unwrap_or(name);
    let stem = stem.split(['-', '+']).next().unwrap_or(stem);
    let mut triple = [0u64; 3];
    for (index, segment) in stem.split('.').take(3).enumerate() {
        triple[index] = segment.parse().unwrap_or(0);
    }
    (triple[0], triple[1], triple[2])
}

/// Pure Packagist `/packages/{vendor}/{package}.json` response interpreter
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
                .map_err(|err| SourceError::Parse(format!("packagist payload: {err}")))?;
            let data = normalize_package(&payload)?;
            Ok(Fetched::Fresh {
                data: Box::new(data),
                etag: etag_header.map(|value| Etag(value.to_owned())),
            })
        }
        404 => Err(SourceError::NotFound(
            "packagist package not found".to_owned(),
        )),
        403 | 429 => Err(SourceError::RateLimited { retry_after_secs }),
        other => Err(SourceError::Network(format!("packagist answered {other}"))),
    }
}

/// Normalizes the Packagist package document onto the shared `ProjectData`
/// core.
///
/// Total downloads map onto the shared `downloads` core; monthly/daily
/// counts, the favers count and the source repository stay in the
/// `packagist` namespace. The document wraps its payload in a `package`
/// key; the legacy flat form is accepted too.
///
/// # Errors
/// Returns [`SourceError::Parse`] when the payload has no usable `name`.
pub fn normalize_package(payload: &Value) -> SourceResult<ProjectData> {
    let package = payload.get("package").unwrap_or(payload);
    let name = package
        .get("name")
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| SourceError::Parse("packagist payload misses `name`".to_owned()))?;
    let downloads = package.get("downloads");
    let versions = package.get("versions").and_then(Value::as_object);
    let newest = versions.and_then(latest_version);
    let repository = package
        .get("repository")
        .and_then(Value::as_str)
        .filter(|url| url.starts_with("http://") || url.starts_with("https://"));

    Ok(ProjectData {
        name: name.to_owned(),
        version: newest.map(str::to_owned),
        description: package
            .get("description")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .filter(|d| !d.trim().is_empty()),
        downloads: downloads
            .and_then(|d| d.get("total"))
            .and_then(Value::as_u64),
        homepage: repository.map(str::to_owned),
        registry_meta: serde_json::json!({
            "packagist": {
                "name": name,
                "latest_version": newest,
                "downloads_monthly": downloads
                    .and_then(|d| d.get("monthly"))
                    .and_then(Value::as_u64),
                "downloads_daily": downloads
                    .and_then(|d| d.get("daily"))
                    .and_then(Value::as_u64),
                "favers": package.get("favers").and_then(Value::as_u64),
                "repository": repository,
            },
        }),
        ..ProjectData::default()
    })
}

/// Packagist adapter. Cheap to clone; share one instance per process.
#[derive(Debug, Clone)]
pub struct PackagistSource {
    api_base: String,
    #[cfg(feature = "http")]
    http: reqwest::Client,
}

impl PackagistSource {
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
            "{}/packages/{}.json",
            self.api_base.trim_end_matches('/'),
            id
        )
    }
}

impl Default for PackagistSource {
    fn default() -> Self {
        Self::new().expect("packagist http client")
    }
}

#[async_trait]
impl Source for PackagistSource {
    fn kind(&self) -> SourceKind {
        SourceKind::Packagist
    }

    /// Conditional `GET /packages/{vendor}/{package}.json`.
    ///
    /// # Errors
    /// See [`SourceError`].
    #[cfg_attr(not(feature = "http"), allow(unused_variables))]
    async fn fetch(&self, id: &SourceId, etag: Option<&Etag>) -> SourceResult<Fetched> {
        if id.kind != SourceKind::Packagist {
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
                "http feature disabled: packagist live fetch unavailable".to_owned(),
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

    /// Realistic `/packages/{vendor}/{package}.json` payload (shape mirrored
    /// from packagist.org/apidoc; numbers and version map simplified).
    const PACKAGE_DOC: &str = r#"{
      "package": {
        "name": "monolog/monolog",
        "description": "Sends your logs to files, sockets, inboxes, databases and various web services",
        "repository": "https://github.com/Seldaek/monolog",
        "downloads": { "total": 2100000000, "monthly": 34000000, "daily": 1100000 },
        "favers": 24800,
        "versions": {
          "dev-main": { "version": "dev-main" },
          "3.x-dev": { "version": "3.x-dev" },
          "2.0.2": { "version": "2.0.2" },
          "v3.8.1": { "version": "v3.8.1" },
          "3.8.0": { "version": "3.8.0" }
        }
      }
    }"#;

    /// TDD: the package document maps onto the normalized model — total
    /// downloads are the core, monthly/daily and favers stay namespaced,
    /// and the newest numeric version wins over dev branches.
    #[test]
    fn normalizes_full_package_payload() {
        let payload: Value = serde_json::from_str(PACKAGE_DOC).expect("fixture");
        let data = normalize_package(&payload).expect("normalizes");
        assert_eq!(data.name, "monolog/monolog");
        assert_eq!(data.version.as_deref(), Some("v3.8.1"));
        assert_eq!(data.downloads, Some(2_100_000_000));
        assert_eq!(
            data.homepage.as_deref(),
            Some("https://github.com/Seldaek/monolog")
        );
        assert_eq!(data.registry_meta["packagist"]["favers"], 24_800);
        assert_eq!(
            data.registry_meta["packagist"]["downloads_monthly"],
            34_000_000
        );
    }

    /// TDD: version scan — dev branches are skipped, `v` prefixes and
    /// suffixes rank leniently, pre-release-only maps fall back to the
    /// first entry.
    #[test]
    fn version_scan_rules() {
        let versions = serde_json::json!({
            "dev-main": {}, "2.x-dev": {}, "1.0.0": {}, "v2.10.0": {}, "2.9.0": {}
        });
        let map = versions.as_object().expect("map");
        assert_eq!(latest_version(map), Some("v2.10.0"));

        let suffix = serde_json::json!({ "2.0.0": {}, "2.1.0-beta.1": {} });
        assert_eq!(
            latest_version(suffix.as_object().expect("map")),
            Some("2.1.0-beta.1")
        );

        let prerelease_only = serde_json::json!({ "dev-main": {} });
        assert_eq!(
            latest_version(prerelease_only.as_object().expect("map")),
            Some("dev-main")
        );
        assert_eq!(latest_version(&Map::new()), None);
    }

    /// TDD: degraded payloads — the flat (unwrapped) document form is
    /// accepted; missing name is a parse error.
    #[test]
    fn normalizes_degraded_payloads() {
        let flat = serde_json::json!({
            "name": "psr/log", "downloads": { "total": 900_000_000u64 }
        });
        let data = normalize_package(&flat).expect("normalizes");
        assert_eq!(data.name, "psr/log");
        assert_eq!(data.downloads, Some(900_000_000));

        assert_eq!(
            normalize_package(&serde_json::json!({ "package": {} }))
                .unwrap_err()
                .code(),
            "source_parse_failure"
        );
    }

    /// TDD: package id validation — exactly one slash, lowercase composer
    /// charset.
    #[test]
    fn package_id_validation() {
        assert!(validate_package_id("monolog/monolog").is_ok());
        assert!(validate_package_id("symfony/console").is_ok());
        assert!(validate_package_id("laravel/framework").is_ok());
        for bad in [
            "",
            "monolog",
            "a/b/c",
            "Monolog/monolog",
            "/leading",
            "trailing/",
            "with space/x",
        ] {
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
        assert_eq!(data.name, "monolog/monolog");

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
        let source = PackagistSource::new().expect("adapter");
        let id = SourceId::new(SourceKind::Npm, "monolog/monolog");
        assert_eq!(
            source.fetch(&id, None).await.unwrap_err().code(),
            "invalid_source_id"
        );
    }
}
