//! GitHub sibling endpoints — releases and contributors (M2).
//!
//! Each endpoint is its own [`Source`] so the service layer can cache and
//! revalidate it independently: a new release does not change the repository
//! payload (and vice versa), so folding them into one request would serve
//! stale release data until the repo etag rotated. With sibling adapters,
//! each endpoint keeps its own etag and the CLI merges the results.
//!
//! All response interpretation lives in pure functions (offline-tested):
//! [`interpret_endpoint_status`] + the `normalize_*` payload mappers.

use std::sync::Arc;

use async_trait::async_trait;
use oghi_core::{Contributor, ProjectData, Release, SourceId, SourceKind};
use serde_json::Value;

use crate::github::{EndpointClient, GitHubSource};
use crate::{Etag, Fetched, Source, SourceError, SourceResult};

/// Interprets an HTTP status for a sibling endpoint — same policy as the
/// repository adapter ([`crate::github::interpret_response`]).
///
/// # Errors
/// See [`SourceError`]. A `200` does *not* parse the body here: callers
/// keep control of payload-shape-specific normalization.
pub fn interpret_endpoint_status(
    request_etag: Option<&Etag>,
    status: u16,
    retry_after_secs: Option<u64>,
) -> SourceResult<Option<()>> {
    match status {
        304 if request_etag.is_some() => Ok(None),
        304 => Err(SourceError::Network(
            "unexpected 304 without a request etag".to_owned(),
        )),
        200 => Ok(Some(())),
        404 => Err(SourceError::NotFound(
            "endpoint resource not found".to_owned(),
        )),
        403 => Err(SourceError::RateLimited { retry_after_secs }),
        other => Err(SourceError::Network(format!("github api answered {other}"))),
    }
}

/// Normalizes the `GET /repos/{o}/{r}/releases/latest` payload into a
/// one-field [`ProjectData`] (merged by the caller, SPEC §6.2).
///
/// The release body is compressed to the first three non-empty lines, each
/// hard-truncated to 96 characters — highlights are banner material, not a
/// changelog.
///
/// # Errors
/// Returns [`SourceError::Parse`] when `tag_name` is missing/empty (a
/// release without a tag is not renderable) — a `404` upstream maps to
/// "no release" at the call site instead of an error.
pub fn normalize_release(payload: &Value) -> SourceResult<ProjectData> {
    let tag = payload
        .get("tag_name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|tag| !tag.is_empty())
        .ok_or_else(|| SourceError::Parse("release payload misses `tag_name`".to_owned()))?;

    let highlights: Vec<String> = payload
        .get("body")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        // Changelog structure, not content: headings and list bullets.
        .filter(|line| !line.starts_with('#'))
        .map(|line| {
            line.trim_start_matches("- ")
                .trim_start_matches("* ")
                .to_owned()
        })
        .filter(|line| !line.is_empty())
        .take(3)
        .map(|line| line.chars().take(96).collect())
        .collect();

    Ok(ProjectData {
        latest_release: Some(Release {
            tag: tag.to_owned(),
            published_at: payload
                .get("published_at")
                .and_then(Value::as_str)
                .map(str::to_owned),
            title: payload
                .get("name")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|name| !name.is_empty() && *name != tag)
                .map(str::to_owned),
            highlights,
        }),
        ..ProjectData::default()
    })
}

/// Normalizes the `GET /repos/{o}/{r}/contributors?per_page=N` array into a
/// contributors-only [`ProjectData`].
///
/// # Errors
/// Returns [`SourceError::Parse`] when the payload is not an array or an
/// entry misses `login`.
pub fn normalize_contributors(payload: &Value, max: usize) -> SourceResult<ProjectData> {
    let Some(entries) = payload.as_array() else {
        return Err(SourceError::Parse(
            "contributors payload is not an array".to_owned(),
        ));
    };
    let contributors: Vec<Contributor> = entries
        .iter()
        .filter_map(|entry| {
            let name = entry.get("login").and_then(Value::as_str)?;
            Some(Contributor {
                name: name.to_owned(),
                avatar_url: entry
                    .get("avatar_url")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                contributions: entry.get("contributions").and_then(Value::as_u64),
            })
        })
        .take(max)
        .collect();
    Ok(ProjectData {
        contributors,
        ..ProjectData::default()
    })
}

/// Merges an enrichment payload into the primary repository data: fields
/// the repo endpoint cannot provide (`latest_release`, `contributors`) are
/// filled from the sibling adapters; everything else stays primary.
#[must_use]
pub fn merge_project(mut base: ProjectData, extra: &ProjectData) -> ProjectData {
    if base.latest_release.is_none() {
        base.latest_release.clone_from(&extra.latest_release);
    }
    if base.contributors.is_empty() {
        base.contributors.clone_from(&extra.contributors);
    }
    if base.star_history.is_empty() {
        base.star_history.clone_from(&extra.star_history);
    }
    if base.funding.is_none() {
        base.funding.clone_from(&extra.funding);
    }
    base
}

/// Bucket count of the star-momentum sparkline (ADR-38): 12 bars read at
/// every canvas size and stay legible down to the smallest chip.
pub const STAR_HISTORY_BUCKETS: usize = 12;

/// Normalizes the `GET /repos/{o}/{r}/stargazers?per_page=100&page=1`
/// payload (`Accept: application/vnd.github.star+json` — entries carry
/// `starred_at`) into a star-momentum [`ProjectData`]: the timestamps are
/// bucketed by even time spans and max-scaled to 0–100 so the `sparkline`
/// component can render the bars verbatim.
///
/// Honest scope: one page = the 100 most recent stargazers — this is
/// recent momentum, not all-time history (documented, not hidden).
///
/// # Errors
/// Returns [`SourceError::Parse`] when the payload is not an array.
pub fn normalize_star_history(payload: &Value) -> SourceResult<ProjectData> {
    let Some(entries) = payload.as_array() else {
        return Err(SourceError::Parse(
            "stargazers payload is not an array".to_owned(),
        ));
    };
    let mut stamps: Vec<i64> = entries
        .iter()
        .filter_map(|entry| entry.get("starred_at").and_then(Value::as_str))
        .filter_map(starred_at_epoch)
        .collect();
    stamps.sort_unstable();

    let buckets = bucketize(&stamps, STAR_HISTORY_BUCKETS);
    Ok(ProjectData {
        star_history: buckets,
        ..ProjectData::default()
    })
}

/// ISO-8601 → epoch seconds (the `starred_at` prefix `YYYY-MM-DDTHH:MM:SSZ`
/// is enough — bucket spans are weeks, seconds of precision are noise).
/// Civil-days math matches the pack's RFC3339 stamper (Hinnant).
fn starred_at_epoch(iso: &str) -> Option<i64> {
    let b = iso.as_bytes();
    if b.len() < 10 {
        return None;
    }
    let num = |from: usize, to: usize| -> Option<i64> { iso.get(from..to)?.parse().ok() };
    let year = num(0, 4)?;
    let month = num(5, 7)?;
    let day = num(8, 10)?;
    let mut y = year;
    let m = month;
    let d = day;
    if m <= 2 {
        y -= 1;
    }
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

/// Even-span bucket counts, max-scaled to 0–100 (the `sparkline` bar
/// heights). Empty/one-point inputs yield all-zero bars (a one-star repo
/// has no momentum to chart — the template hides empty sparklines).
#[must_use]
pub fn bucketize(stamps: &[i64], buckets: usize) -> Vec<u8> {
    if stamps.len() < 2 || buckets == 0 {
        return vec![0; buckets];
    }
    let (min, max) = (stamps[0], stamps[stamps.len() - 1]);
    let span = (max - min).max(1);
    let mut counts = vec![0usize; buckets];
    for stamp in stamps {
        let index = usize::try_from(((stamp - min) * i64::try_from(buckets).unwrap_or(1)) / span)
            .unwrap_or(buckets - 1);
        let index = index.min(buckets - 1);
        counts[index] += 1;
    }
    let peak = counts.iter().copied().max().unwrap_or(0);
    if peak == 0 {
        return vec![0; buckets];
    }
    // Integer math keeps the scale exact (count * 100 overflows only
    // past u32::MAX / 100 — unreachable for a stargazer page).
    counts
        .into_iter()
        .map(|count| u8::try_from(count * 100 / peak).unwrap_or(100))
        .collect()
}

/// Normalizes the `GET /repos/{o}/{r}/contents/.github/FUNDING.yml` payload
/// (base64 `content`) into a funding-only [`ProjectData`] (ADR-38).
///
/// A missing/empty body yields `funding: None` — the caller decides the
/// empty state; a malformed YAML degrades to whatever entries parse.
///
/// # Errors
/// Returns [`SourceError::Parse`] when the payload is not an object with a
/// string `content` field that is not valid base64.
pub fn normalize_funding(payload: &Value) -> SourceResult<ProjectData> {
    use base64::Engine as _;
    let Some(content) = payload.get("content").and_then(Value::as_str) else {
        // A 404 upstream maps to NotFound at the call site; an object
        // without content here means the file exists but is empty.
        return Ok(ProjectData::default());
    };
    let cleaned: String = content.chars().filter(|c| !c.is_whitespace()).collect();
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(cleaned.as_bytes())
        .map_err(|err| SourceError::Parse(format!("FUNDING.yml base64: {err}")))?;
    let yaml = String::from_utf8_lossy(&decoded);
    let data = oghi_core::parse_funding_yml(&yaml);
    Ok(ProjectData {
        funding: Some(data),
        ..ProjectData::default()
    })
}

/// A GitHub endpoint adapter described by a small config — the releases and
/// contributors adapters are instances of this shape (DRY plumbing, distinct
/// roles for cache namespacing).
#[derive(Debug, Clone)]
pub struct GitHubEndpointSource {
    /// Logical role ("releases" / "contributors" / "star-history" /
    /// "funding") — also the cache namespace.
    role: &'static str,
    /// URL path under `/repos/{owner}/{repo}` (with query when needed).
    path: &'static str,
    /// Pure payload mapper.
    normalize: fn(&Value) -> SourceResult<ProjectData>,
    /// Accept-header override (`None` = the default JSON accept).
    accept: Option<&'static str>,
    client: EndpointClient,
}

impl GitHubEndpointSource {
    /// Adapter for `GET /repos/{o}/{r}/releases/latest`.
    ///
    /// # Errors
    /// Returns [`SourceError::Network`] when the HTTP client cannot be
    /// constructed (TLS backend failure).
    pub fn releases(token: Option<String>) -> SourceResult<Self> {
        Ok(Self {
            role: "releases",
            path: "releases/latest",
            normalize: normalize_release,
            accept: None,
            client: EndpointClient::new(token)?,
        })
    }

    /// Adapter for `GET /repos/{o}/{r}/contributors` (top 8 entries).
    ///
    /// # Errors
    /// Returns [`SourceError::Network`] when the HTTP client cannot be
    /// constructed (TLS backend failure).
    pub fn contributors(token: Option<String>) -> SourceResult<Self> {
        Ok(Self {
            role: "contributors",
            path: "contributors?per_page=8&anon=0",
            normalize: |payload| normalize_contributors(payload, 8),
            accept: None,
            client: EndpointClient::new(token)?,
        })
    }

    /// Adapter for `GET /repos/{o}/{r}/stargazers` with the `star+json`
    /// accept (ADR-38): the 100 most recent stargazers, bucketed into the
    /// star-momentum sparkline.
    ///
    /// # Errors
    /// Returns [`SourceError::Network`] when the HTTP client cannot be
    /// constructed (TLS backend failure).
    pub fn star_history(token: Option<String>) -> SourceResult<Self> {
        Ok(Self {
            role: "star-history",
            path: "stargazers?per_page=100&page=1",
            normalize: normalize_star_history,
            accept: Some("application/vnd.github.star+json"),
            client: EndpointClient::new(token)?,
        })
    }

    /// Adapter for `GET /repos/{o}/{r}/contents/.github/FUNDING.yml`
    /// (ADR-38): base64 content → structured sponsor links.
    ///
    /// # Errors
    /// Returns [`SourceError::Network`] when the HTTP client cannot be
    /// constructed (TLS backend failure).
    pub fn funding(token: Option<String>) -> SourceResult<Self> {
        Ok(Self {
            role: "funding",
            path: "contents/.github/FUNDING.yml",
            normalize: normalize_funding,
            accept: None,
            client: EndpointClient::new(token)?,
        })
    }

    /// Overrides the API root (tests).
    #[must_use]
    pub fn with_api_base(mut self, api_base: impl Into<String>) -> Self {
        self.client.set_api_base(api_base);
        self
    }

    /// Validates `owner/repo` (same shape as the repository adapter).
    ///
    /// # Errors
    /// [`SourceError::InvalidId`] unless the id is exactly `owner/repo`.
    pub fn validate_id(&self, id: &str) -> SourceResult<()> {
        GitHubSource::validate_repo_id(id)
    }
}

#[async_trait]
impl Source for GitHubEndpointSource {
    fn kind(&self) -> SourceKind {
        SourceKind::Github
    }

    fn cache_namespace(&self) -> String {
        self.role.to_owned()
    }

    /// Conditional `GET` of the endpoint path with `If-None-Match`.
    ///
    /// # Errors
    /// See [`SourceError`]; status handling goes through
    /// [`interpret_endpoint_status`], payload through `normalize`.
    #[cfg_attr(not(feature = "http"), allow(unused_variables))]
    async fn fetch(&self, id: &SourceId, etag: Option<&Etag>) -> SourceResult<Fetched> {
        if id.kind != SourceKind::Github {
            return Err(SourceError::InvalidId {
                kind: id.kind,
                id: id.id.clone(),
            });
        }
        self.validate_id(&id.id)?;

        #[cfg(feature = "http")]
        {
            let url = self.client.url(&format!("repos/{}", id.id)) + self.path_suffix();
            let mut request = match self.accept {
                Some(accept) => self.client.get_with_accept(&url, accept),
                None => self.client.get(&url),
            };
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

            if interpret_endpoint_status(etag, status, retry_after)?.is_none() {
                return Ok(Fetched::NotModified);
            }
            let body = response.text().await.map_err(|err| {
                SourceError::Network(format!("reading body after {status}: {err}"))
            })?;
            let payload: Value = serde_json::from_str(&body).map_err(|err| {
                SourceError::Parse(format!("github {} payload: {err}", self.role))
            })?;
            Ok(Fetched::Fresh {
                data: Box::new((self.normalize)(&payload)?),
                etag: etag_header.map(|value| Etag(value.clone())),
            })
        }
        #[cfg(not(feature = "http"))]
        {
            Err(SourceError::Network(
                "http feature disabled: GitHub endpoint fetch unavailable".to_owned(),
            ))
        }
    }

    /// Pure payload mapper of this endpoint.
    fn normalize(&self, payload: &Value) -> SourceResult<ProjectData> {
        (self.normalize)(payload)
    }
}

impl GitHubEndpointSource {
    /// `path` doubles as the URL suffix (query included for contributors).
    fn path_suffix(&self) -> &str {
        self.path
    }
}

/// Convenience bundle used by the CLI: the three GitHub adapters sharing
/// one token and one API root.
///
/// # Panics
/// Never in practice: only a broken TLS backend fails client construction,
/// and the binary cannot render anything without one anyway.
#[must_use]
pub fn github_stack(
    token: Option<String>,
) -> (
    Arc<GitHubSource>,
    GitHubEndpointSource,
    GitHubEndpointSource,
    GitHubEndpointSource,
    GitHubEndpointSource,
) {
    let repo = GitHubSource::new(token.clone()).expect("reqwest client with a working TLS backend");
    let releases = GitHubEndpointSource::releases(token.clone())
        .expect("reqwest client with a working TLS backend");
    let contributors = GitHubEndpointSource::contributors(token.clone())
        .expect("reqwest client with a working TLS backend");
    let star_history = GitHubEndpointSource::star_history(token.clone())
        .expect("reqwest client with a working TLS backend");
    let funding =
        GitHubEndpointSource::funding(token).expect("reqwest client with a working TLS backend");
    (
        Arc::new(repo),
        releases,
        contributors,
        star_history,
        funding,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    const RELEASE_PAYLOAD: &str = r##"{
      "url": "https://api.github.com/repos/kane50613/takumi/releases/1",
      "tag_name": "v2.17.1",
      "name": "SVG backend",
      "body": "# What's new\n\n- SVG vector output via the svg-backend feature\n- Count-up digit strips for stats\n- Bug fixes all around\n\n## Internal\n\n- Refactors",
      "draft": false,
      "prerelease": false,
      "published_at": "2026-10-20T09:00:00Z"
    }"##;

    const CONTRIBUTORS_PAYLOAD: &str = r#"[
      { "login": "kane", "avatar_url": "https://avatars.githubusercontent.com/u/1?v=4", "contributions": 900 },
      { "login": "octocat", "avatar_url": "https://avatars.githubusercontent.com/u/2?v=4", "contributions": 240 },
      { "login": "dependabot[bot]", "contributions": 88 },
      { "login": "renovate[bot]", "contributions": 12 }
    ]"#;

    /// TDD: the release payload maps onto the release model — tag, title
    /// (dropped when equal to the tag), date, highlights (max 3 lines,
    /// headings filtered, hard-truncated).
    #[test]
    fn normalizes_release_payload() {
        let payload: Value = serde_json::from_str(RELEASE_PAYLOAD).expect("fixture");
        let data = normalize_release(&payload).expect("normalizes");
        let release = data.latest_release.expect("release present");
        assert_eq!(release.tag, "v2.17.1");
        assert_eq!(release.title.as_deref(), Some("SVG backend"));
        assert_eq!(
            release.published_at.as_deref(),
            Some("2026-10-20T09:00:00Z")
        );
        assert_eq!(release.highlights.len(), 3, "max three highlights");
        assert_eq!(
            release.highlights[0],
            "SVG vector output via the svg-backend feature"
        );
        assert!(
            !release.highlights.iter().any(|h| h.starts_with('#')),
            "headings are not highlights"
        );
        assert!(data.contributors.is_empty(), "endpoint-scoped data only");
        assert_eq!(data.name, "", "merge fills the rest from the repo card");
    }

    /// TDD: stargazers (star+json) bucket into max-scaled 0–100 bars —
    /// even spans, one-point and empty inputs all-zero.
    #[test]
    fn normalizes_star_history_payload() {
        let payload = serde_json::json!([
            { "user": { "login": "a" }, "starred_at": "2026-10-20T10:00:00Z" },
            { "user": { "login": "b" }, "starred_at": "2026-10-21T10:00:00Z" },
            { "user": { "login": "c" }, "starred_at": "2026-10-21T10:00:00Z" },
            { "user": { "login": "d" }, "starred_at": "2026-10-22T10:00:00Z" }
        ]);
        let data = normalize_star_history(&payload).expect("normalizes");
        assert_eq!(data.star_history.len(), 12);
        // Two of the four stars landed at the same instant (bucket 6 of
        // 12 across the two-day span) — that IS the momentum peak.
        assert_eq!(data.star_history[6], 100);
        assert_eq!(data.star_history[0], 50);
        assert_eq!(data.star_history[11], 50);
        assert!(data.star_history.iter().all(|h| (0..=100).contains(h)));

        // Non-array is a parse failure.
        assert_eq!(
            normalize_star_history(&serde_json::json!({}))
                .unwrap_err()
                .code(),
            "source_parse_failure"
        );

        // Entries without starred_at are skipped (anon stargazers).
        let payload = serde_json::json!([{ "user": { "login": "x" } }, { "starred_at": "2026-10-20T10:00:00Z" }]);
        let data = normalize_star_history(&payload).expect("normalizes");
        assert!(
            data.star_history.iter().all(|h| *h == 0),
            "one point = no momentum"
        );
    }

    /// TDD: bucketize spans evenly and max-scales (deterministic math).
    #[test]
    fn bucketize_scales_to_hundred() {
        assert_eq!(bucketize(&[], 12), vec![0; 12]);
        assert_eq!(bucketize(&[100], 12), vec![0; 12]);
        let stamps = [
            0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20,
        ];
        let buckets = bucketize(&stamps, 4);
        assert_eq!(buckets.len(), 4);
        assert_eq!(buckets.last(), Some(&100));
        // Evenly spread stamps → near-equal buckets.
        for height in &buckets {
            assert!((50..=100).contains(height), "{buckets:?}");
        }
    }

    /// TDD: the contents payload decodes base64 into structured funding.
    #[test]
    fn normalizes_funding_payload() {
        use base64::Engine as _;
        let yaml = "ko-fi: elcoosp\ngithub: [elcoosp]\n";
        let encoded = base64::engine::general_purpose::STANDARD.encode(yaml);
        let payload = serde_json::json!({
            "name": ".github/FUNDING.yml",
            "content": format!("{encoded}\n"),
            "encoding": "base64"
        });
        let data = normalize_funding(&payload).expect("normalizes");
        let funding = data.funding.expect("funding present");
        assert_eq!(funding.entries.len(), 2);
        assert_eq!(funding.entries[0].platform, "ko-fi");
        assert_eq!(
            funding.entries[1].url,
            "https://github.com/sponsors/elcoosp"
        );

        // Empty content object → no funding (template empty state).
        let data = normalize_funding(&serde_json::json!({})).expect("normalizes");
        assert!(data.funding.is_none());
    }

    /// TDD: `merge_project` fills the enrichment fields without clobbering.
    #[test]
    fn merge_fills_enrichment_fields() {
        let mut base = ProjectData::new("oghi");
        base.funding = Some(oghi_core::parse_funding_yml("ko-fi: base"));
        let extra = ProjectData {
            star_history: vec![10, 50, 100],
            funding: Some(oghi_core::parse_funding_yml("ko-fi: extra")),
            ..ProjectData::default()
        };
        let merged = merge_project(base, &extra);
        assert_eq!(merged.star_history, vec![10, 50, 100]);
        // Existing funding is NOT clobbered by the sibling's answer.
        assert_eq!(merged.funding.expect("kept").entries[0].handle, "base");
    }

    /// TDD: degraded release payloads behave — missing tag is a parse
    /// failure, a title equal to the tag is dropped, empty body means no
    /// highlights.
    #[test]
    fn normalizes_degraded_release_payloads() {
        let payload = serde_json::json!({ "name": "x", "body": "" });
        assert_eq!(
            normalize_release(&payload).unwrap_err().code(),
            "source_parse_failure"
        );

        let payload = serde_json::json!({ "tag_name": "v1.0.0", "name": "v1.0.0" });
        let release = normalize_release(&payload)
            .expect("normalizes")
            .latest_release
            .expect("release");
        assert_eq!(release.title, None, "title equal to tag is redundant");

        let payload = serde_json::json!({ "tag_name": "v1.0.0", "body": "line one" });
        let release = normalize_release(&payload)
            .expect("normalizes")
            .latest_release
            .expect("release");
        assert_eq!(release.highlights, vec!["line one".to_owned()]);
    }

    /// TDD: the contributors array maps onto the model, bot noise included,
    /// capped at the adapter max; a non-array is a parse failure.
    #[test]
    fn normalizes_contributors_payload() {
        let payload: Value = serde_json::from_str(CONTRIBUTORS_PAYLOAD).expect("fixture");
        let data = normalize_contributors(&payload, 8).expect("normalizes");
        assert_eq!(data.contributors.len(), 4);
        assert_eq!(data.contributors[0].name, "kane");
        assert_eq!(data.contributors[0].contributions, Some(900));
        assert!(
            data.contributors[2].avatar_url.is_empty(),
            "missing avatar_url defaults to empty (monogram fallback)"
        );
        assert!(data.latest_release.is_none(), "endpoint-scoped data only");

        let data = normalize_contributors(&payload, 2).expect("normalizes");
        assert_eq!(data.contributors.len(), 2, "max applied");

        assert_eq!(
            normalize_contributors(&serde_json::json!({}), 8)
                .unwrap_err()
                .code(),
            "source_parse_failure"
        );

        // An entry without `login` is skipped, not fatal.
        let payload = serde_json::json!([{ "contributions": 5 }, { "login": "kane" }]);
        let data = normalize_contributors(&payload, 8).expect("normalizes");
        assert_eq!(data.contributors.len(), 1);
    }

    /// TDD: merge fills only the fields the repository endpoint cannot
    /// provide — primary data always wins.
    #[test]
    fn merge_fills_release_and_contributors() {
        let mut base = ProjectData::new("takumi");
        base.stars = Some(3100);
        let extras = normalize_release(&serde_json::from_str::<Value>(RELEASE_PAYLOAD).expect("f"))
            .expect("release");
        let merged = merge_project(base.clone(), &extras);
        assert_eq!(merged.stars, Some(3100), "primary preserved");
        assert_eq!(
            merged.latest_release.expect("release merged").tag,
            "v2.17.1"
        );

        // Primary data is never overwritten.
        let mut with_release = base.clone();
        with_release.latest_release = Some(Release {
            tag: "v9.9.9".to_owned(),
            published_at: None,
            title: None,
            highlights: vec![],
        });
        let merged = merge_project(with_release, &extras);
        assert_eq!(
            merged.latest_release.expect("kept").tag,
            "v9.9.9",
            "existing release wins"
        );

        // Contributors merge the same way.
        let with_people = ProjectData {
            contributors: vec![Contributor {
                name: "primary".to_owned(),
                avatar_url: String::new(),
                contributions: None,
            }],
            ..ProjectData::new("takumi")
        };
        let merged = merge_project(with_people, &extras);
        assert_eq!(merged.contributors.len(), 1, "primary contributors win");
    }

    /// TDD: endpoint status policy mirrors the repository adapter.
    #[test]
    fn interprets_endpoint_statuses() {
        assert!(
            interpret_endpoint_status(None, 200, None)
                .unwrap()
                .is_some()
        );
        assert!(
            interpret_endpoint_status(Some(&Etag("W/\"1\"".to_owned())), 304, None)
                .unwrap()
                .is_none()
        );
        assert!(interpret_endpoint_status(None, 304, None).is_err());
        assert_eq!(
            interpret_endpoint_status(None, 404, None)
                .unwrap_err()
                .code(),
            "source_not_found"
        );
        assert_eq!(
            interpret_endpoint_status(None, 403, Some(17))
                .unwrap_err()
                .code(),
            "source_rate_limited"
        );
        assert_eq!(
            interpret_endpoint_status(None, 500, None)
                .unwrap_err()
                .code(),
            "source_network_failure"
        );
    }

    /// TDD: the adapters expose the right roles/namespaces so the service
    /// cache keys never collide between repository, releases, contributors.
    #[test]
    fn cache_namespaces_are_distinct() {
        let token = Some("t".to_owned());
        let (repo, releases, contributors, star_history, funding) = github_stack(token);
        assert_eq!(repo.cache_namespace(), "");
        assert_eq!(releases.cache_namespace(), "releases");
        assert_eq!(contributors.cache_namespace(), "contributors");
        assert_eq!(star_history.cache_namespace(), "star-history");
        assert_eq!(funding.cache_namespace(), "funding");
        let id = SourceId::parse("gh/acme/cli").expect("id");
        let repo_ns = repo.cache_namespace();
        let releases_ns = releases.cache_namespace();
        let contributors_ns = contributors.cache_namespace();
        let star_ns = star_history.cache_namespace();
        let funding_ns = funding.cache_namespace();
        let key = |ns: &str| {
            if ns.is_empty() {
                format!("{}:{}", id.kind, id.id)
            } else {
                format!("{ns}:{}:{}", id.kind, id.id)
            }
        };
        assert_ne!(key(&repo_ns), key(&releases_ns));
        assert_ne!(key(&releases_ns), key(&contributors_ns));
        assert_ne!(key(&repo_ns), key(&contributors_ns));
        assert_ne!(key(&repo_ns), key(&star_ns));
        assert_ne!(key(&funding_ns), key(&star_ns));
    }

    /// TDD: foreign kinds are rejected before any request is built.
    #[tokio::test]
    async fn endpoint_sources_reject_foreign_kinds() {
        let releases = GitHubEndpointSource::releases(None).expect("client");
        let id = SourceId::new(SourceKind::Npm, "acme/cli");
        assert_eq!(
            releases.fetch(&id, None).await.unwrap_err().code(),
            "invalid_source_id"
        );
    }

    /// Opt-in live smoke tests (network + rate budget):
    /// `cargo test -p oghi-registry -- --ignored`
    #[tokio::test]
    #[ignore = "live network test; run explicitly"]
    async fn live_release_and_contributors() {
        let (_, releases, contributors, _star_history, _funding) = github_stack(None);
        let id = SourceId::parse("gh/kane50613/takumi").expect("id");
        match releases.fetch(&id, None).await {
            Ok(Fetched::Fresh { data, .. }) => {
                assert!(data.latest_release.is_some(), "release normalized");
            }
            Err(SourceError::NotFound(_)) => panic!("takumi has releases"),
            Err(SourceError::RateLimited { .. }) => {
                eprintln!("notice: rate limited; offline tests pin classification");
            }
            other => panic!("unexpected: {other:?}"),
        }
        match contributors.fetch(&id, None).await {
            Ok(Fetched::Fresh { data, .. }) => {
                assert!(!data.contributors.is_empty(), "top contributors normalized");
            }
            Err(SourceError::RateLimited { .. }) => {
                eprintln!("notice: rate limited; offline tests pin classification");
            }
            other => panic!("unexpected: {other:?}"),
        }
    }
}
