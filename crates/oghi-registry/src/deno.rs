//! JSR (the Deno/TypeScript registry) adapter — ROADMAP-COMPONENTS Part 2,
//! P1 "Deno": the documented `jsr.io/@{scope}/{package}/meta.json` registry
//! document.
//!
//! `jsr.io` understands conditional requests (registry metadata is immutable
//! per version), so `ETag` revalidation works the same way as the other
//! document registries. The meta document is intentionally thin — scope,
//! name, latest version and the version map; descriptions, downloads and
//! stars are **not** exposed here, so those core fields stay unset and
//! templates fall back to their empty states (SPEC §6.4).
//!
//! Install command derived downstream from the `deno` `registry_meta`
//! namespace: `deno add jsr:@scope/name`.

use async_trait::async_trait;
use oghi_core::{ProjectData, SourceId, SourceKind};
use serde_json::Value;

use crate::{Etag, Fetched, Source, SourceError, SourceResult};

/// Default JSR registry root.
pub const DEFAULT_API_BASE: &str = "https://jsr.io";

/// JSR package ids: `@scope/name` — exactly one `/` inside, lowercase
/// letters/digits/hyphens on both segments, leading `@`.
///
/// # Errors
/// Returns [`SourceError::InvalidId`] for anything else.
pub fn validate_package_id(id: &str) -> SourceResult<()> {
    let Some(package) = id.strip_prefix('@') else {
        return Err(SourceError::InvalidId {
            kind: SourceKind::Deno,
            id: id.to_owned(),
        });
    };
    let valid = package.matches('/').count() == 1
        && !package.starts_with('/')
        && !package.ends_with('/')
        && id.len() <= 120
        && package
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '/'));
    if !valid {
        return Err(SourceError::InvalidId {
            kind: SourceKind::Deno,
            id: id.to_owned(),
        });
    }
    Ok(())
}

/// Pure JSR `/@{scope}/{name}/meta.json` response interpreter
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
                .map_err(|err| SourceError::Parse(format!("jsr payload: {err}")))?;
            let data = normalize_meta(&payload)?;
            Ok(Fetched::Fresh {
                data: Box::new(data),
                etag: etag_header.map(|value| Etag(value.to_owned())),
            })
        }
        404 => Err(SourceError::NotFound("jsr package not found".to_owned())),
        403 | 429 => Err(SourceError::RateLimited { retry_after_secs }),
        other => Err(SourceError::Network(format!("jsr answered {other}"))),
    }
}

/// Picks the newest non-yanked version from the JSR version map (pure).
///
/// The live registry echoes a `latest` field; the adapter still scans the
/// map when it is absent (or yanked) using the same numeric-triple ranking
/// the Packagist adapter uses — registry metadata is immutable per version,
/// so the scan is deterministic.
#[must_use]
pub fn newest_version(payload: &Value) -> Option<String> {
    let echoed = payload
        .get("latest")
        .and_then(Value::as_str)
        .filter(|latest| {
            payload
                .get("versions")
                .and_then(Value::as_object)
                .and_then(|versions| versions.get(*latest))
                .and_then(|meta| meta.get("yanked"))
                .and_then(Value::as_bool)
                != Some(true)
        });
    if let Some(latest) = echoed {
        return Some(latest.to_owned());
    }
    let versions = payload.get("versions")?.as_object()?;
    versions
        .iter()
        .filter(|(_, meta)| meta.get("yanked").and_then(Value::as_bool) != Some(true))
        .map(|(name, _)| version_key(name))
        .max()
        .and_then(|key| {
            versions
                .keys()
                .find(|name| version_key(name) == key)
                .cloned()
        })
}

/// Lenient numeric-triple sort key (`v` prefixes and suffixes stripped).
fn version_key(name: &str) -> (u64, u64, u64, String) {
    let stem = name.strip_prefix('v').unwrap_or(name);
    let stem = stem.split(['-', '+']).next().unwrap_or(stem);
    let mut triple = [0u64; 3];
    for (index, segment) in stem.split('.').take(3).enumerate() {
        triple[index] = segment.parse().unwrap_or(0);
    }
    (triple[0], triple[1], triple[2], name.to_owned())
}

/// Normalizes the JSR meta document onto the shared `ProjectData` core.
///
/// The name becomes the full `@scope/package` coordinate and the homepage
/// points at the jsr.io package page; description/downloads stay unset (the
/// registry does not expose them here). The linked GitHub repository (when
/// present) and the version count stay in the `deno` namespace.
///
/// # Errors
/// Returns [`SourceError::Parse`] when the payload has no usable name.
pub fn normalize_meta(payload: &Value) -> SourceResult<ProjectData> {
    let scope = payload
        .get("scope")
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| SourceError::Parse("jsr payload misses `scope`".to_owned()))?;
    let package = payload
        .get("name")
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| SourceError::Parse("jsr payload misses `name`".to_owned()))?;
    let full_name = format!("@{scope}/{package}");
    let newest = newest_version(payload);
    let version_count = payload
        .get("versions")
        .and_then(Value::as_object)
        .map_or(0, serde_json::Map::len);
    let github = payload.get("githubRepository").and_then(|repo| {
        let owner = repo.get("owner").and_then(Value::as_str)?;
        let name = repo.get("name").and_then(Value::as_str)?;
        Some(format!("{owner}/{name}"))
    });

    Ok(ProjectData {
        name: full_name.clone(),
        version: newest.clone(),
        homepage: format!("https://jsr.io/@{scope}/{package}").into(),
        registry_meta: serde_json::json!({
            "deno": {
                "package": full_name,
                "scope": scope,
                "latest": newest,
                "version_count": version_count,
                "github": github,
            },
        }),
        ..ProjectData::default()
    })
}

/// JSR adapter. Cheap to clone; share one instance per process.
#[derive(Debug, Clone)]
pub struct DenoSource {
    api_base: String,
    #[cfg(feature = "http")]
    http: reqwest::Client,
}

impl DenoSource {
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

    /// Full URL of one package meta document.
    #[must_use]
    pub fn url(&self, id: &str) -> String {
        format!("{}/{}/meta.json", self.api_base.trim_end_matches('/'), id)
    }
}

impl Default for DenoSource {
    fn default() -> Self {
        Self::new().expect("jsr http client")
    }
}

#[async_trait]
impl Source for DenoSource {
    fn kind(&self) -> SourceKind {
        SourceKind::Deno
    }

    /// Conditional `GET /@{scope}/{name}/meta.json`.
    ///
    /// # Errors
    /// See [`SourceError`].
    #[cfg_attr(not(feature = "http"), allow(unused_variables))]
    async fn fetch(&self, id: &SourceId, etag: Option<&Etag>) -> SourceResult<Fetched> {
        if id.kind != SourceKind::Deno {
            return Err(SourceError::InvalidId {
                kind: id.kind,
                id: id.id.clone(),
            });
        }
        validate_package_id(&id.id)?;

        #[cfg(feature = "http")]
        {
            let mut request = self
                .http
                .get(self.url(&id.id))
                .header("Accept", "application/json");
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
                "http feature disabled: jsr live fetch unavailable".to_owned(),
            ))
        }
    }

    fn normalize(&self, payload: &Value) -> SourceResult<ProjectData> {
        normalize_meta(payload)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    /// Realistic `meta.json` payload (shape captured live from
    /// `jsr.io/@luca/flag/meta.json`, plus the documented
    /// `githubRepository` and a yanked version).
    const META_DOC: &str = r#"{
      "scope": "luca",
      "name": "flag",
      "latest": "1.0.1",
      "githubRepository": { "owner": "lucacasonato", "name": "flag" },
      "versions": {
        "1.0.1": {},
        "1.0.0": { "yanked": true }
      }
    }"#;

    /// TDD: the meta document maps onto the normalized model — the full
    /// coordinate is the name, the version count and GitHub link stay
    /// namespaced, description/downloads stay unset.
    #[test]
    fn normalizes_full_meta_payload() {
        let payload: Value = serde_json::from_str(META_DOC).expect("fixture");
        let data = normalize_meta(&payload).expect("normalizes");
        assert_eq!(data.name, "@luca/flag");
        assert_eq!(data.version.as_deref(), Some("1.0.1"));
        assert!(data.description.is_none());
        assert!(data.downloads.is_none());
        assert_eq!(data.homepage.as_deref(), Some("https://jsr.io/@luca/flag"));
        assert_eq!(data.registry_meta["deno"]["version_count"], 2);
        assert_eq!(data.registry_meta["deno"]["github"], "lucacasonato/flag");
    }

    /// TDD: degraded payloads — missing scope/name is a parse error; a
    /// missing `latest` falls back to the map scan; no GitHub link stays
    /// null.
    #[test]
    fn normalizes_degraded_payloads() {
        assert_eq!(
            normalize_meta(&serde_json::json!({ "name": "flag" }))
                .unwrap_err()
                .code(),
            "source_parse_failure"
        );

        let scan = normalize_meta(&serde_json::json!({
            "scope": "std", "name": "path",
            "versions": { "0.1.0": {}, "0.2.1": {}, "0.2.10": {}, "0.2.9-rc.1": {} }
        }))
        .expect("normalizes");
        assert_eq!(scan.name, "@std/path");
        assert_eq!(scan.version.as_deref(), Some("0.2.10"));
        assert!(scan.registry_meta["deno"]["github"].is_null());
    }

    /// TDD: newest-version rules — the echoed `latest` wins when not
    /// yanked; a yanked echo falls back to the scan; yanked versions are
    /// skipped by the scan.
    #[test]
    fn newest_version_rules() {
        let payload: Value = serde_json::from_str(META_DOC).expect("fixture");
        assert_eq!(newest_version(&payload).as_deref(), Some("1.0.1"));

        let yanked_echo = serde_json::json!({
            "latest": "1.0.1",
            "versions": { "1.0.1": { "yanked": true }, "1.0.0": {} }
        });
        assert_eq!(newest_version(&yanked_echo).as_deref(), Some("1.0.0"));

        let only_yanked = serde_json::json!({
            "latest": "1.0.0",
            "versions": { "1.0.0": { "yanked": true } }
        });
        assert_eq!(newest_version(&only_yanked), None);
    }

    /// TDD: package id validation — `@scope/name`, lowercase JSR charset.
    #[test]
    fn package_id_validation() {
        assert!(validate_package_id("@std/path").is_ok());
        assert!(validate_package_id("@luca/flag").is_ok());
        assert!(validate_package_id("@std/media-types").is_ok());
        for bad in [
            "",
            "std/path",
            "@/path",
            "@std/",
            "@std/a/b",
            "@STD/path",
            "@std/with space",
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
            interpret_response(None, 200, Some("\"etag-1\""), None, META_DOC).expect("fresh");
        let Fetched::Fresh { etag, data } = &fresh else {
            unreachable!("200 is fresh")
        };
        assert_eq!(etag.as_ref().map(|e| e.0.as_str()), Some("\"etag-1\""));
        assert_eq!(data.name, "@luca/flag");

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
        let err = interpret_response(None, 429, None, Some(30), "{}").unwrap_err();
        assert!(matches!(
            err,
            SourceError::RateLimited {
                retry_after_secs: Some(30)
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
        let source = DenoSource::new().expect("adapter");
        let id = SourceId::new(SourceKind::Npm, "@std/path");
        assert_eq!(
            source.fetch(&id, None).await.unwrap_err().code(),
            "invalid_source_id"
        );
    }
}
