//! Hugging Face registry adapter (P2 wave 2): the ML model hub document.
//!
//! `huggingface.co` answers `GET /api/models/{owner}/{name}` with the model
//! document and **no** `ETag` — freshness is governed purely by the shared
//! cache TTL. Ids keep the hub's `owner/name` shape (`meta-llama/Llama-3`).
//!
//! Hub semantics map onto the shared core: `likes` → `stars` (the closest
//! community signal), `downloads` → `downloads`, `tags` → topics. The
//! install line derived downstream from the `hf` namespace is
//! `huggingface.co/owner/name` (the hub's own copy convention).

use async_trait::async_trait;
use oghi_core::{ProjectData, SourceId, SourceKind};
use serde_json::Value;

use crate::{Etag, Fetched, Source, SourceError, SourceResult};

/// Default Hugging Face API root.
pub const DEFAULT_API_BASE: &str = "https://huggingface.co";

/// Hugging Face model ids: exactly one slash separating owner and model;
/// both halves non-empty, alphanumeric plus `-`, `_`, `.` (the hub URL
/// grammar for the vast majority of repos).
///
/// # Errors
/// Returns [`SourceError::InvalidId`] for anything else.
pub fn validate_model_id(id: &str) -> SourceResult<()> {
    let valid = |part: &str| {
        !part.is_empty()
            && part.len() <= 96
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
    };
    if let Some((owner, model)) = id.split_once('/') {
        if valid(owner) && valid(model) {
            return Ok(());
        }
    }
    Err(SourceError::InvalidId {
        kind: SourceKind::Huggingface,
        id: id.to_owned(),
    })
}

/// Pure Hugging Face `/api/models/{id}` response interpreter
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
                .map_err(|err| SourceError::Parse(format!("hugging face payload: {err}")))?;
            let data = normalize_model(&payload)?;
            Ok(Fetched::Fresh {
                data: Box::new(data),
                etag: etag_header.map(|value| Etag(value.to_owned())),
            })
        }
        404 => Err(SourceError::NotFound(
            "hugging face model not found".to_owned(),
        )),
        403 | 429 => Err(SourceError::RateLimited { retry_after_secs }),
        other => Err(SourceError::Network(format!(
            "hugging face answered {other}"
        ))),
    }
}

/// Normalizes the hub model document onto the shared model.
///
/// `modelId` wins over `id` (the hub emits both on some endpoints);
/// `likes` maps to the shared `stars` slot and `downloads` to the shared
/// downloads counter — the two signals every card already knows.
///
/// # Errors
/// Returns [`SourceError::Parse`] when the payload has no usable `modelId`.
pub fn normalize_model(payload: &Value) -> SourceResult<ProjectData> {
    let full_name = payload
        .get("modelId")
        .or_else(|| payload.get("id"))
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| SourceError::Parse("hugging face payload misses `modelId`".to_owned()))?;
    let display = full_name.rsplit('/').next().unwrap_or(full_name).to_owned();
    let tags: Vec<Value> = payload
        .get("tags")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    Ok(ProjectData {
        name: display,
        // The hub API carries no one-line description (the model card is
        // a full markdown document) — cards seed or fall back instead of
        // inventing one.
        description: None,
        stars: payload.get("likes").and_then(Value::as_u64),
        downloads: payload.get("downloads").and_then(Value::as_u64),
        homepage: format!("https://huggingface.co/{full_name}").into(),
        registry_meta: serde_json::json!({
            "hf": {
                "model_id": full_name,
                "pipeline_tag": payload.get("pipeline_tag"),
                "library_name": payload.get("library_name"),
                "last_modified": payload.get("lastModified"),
                "tags": tags,
            },
        }),
        ..ProjectData::default()
    })
}

/// Hugging Face adapter. Cheap to clone; share one instance per process.
#[derive(Debug, Clone)]
pub struct HuggingfaceSource {
    api_base: String,
    #[cfg(feature = "http")]
    http: reqwest::Client,
}

impl HuggingfaceSource {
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

    /// Full URL of one model document.
    #[must_use]
    pub fn url(&self, id: &str) -> String {
        format!("{}/api/models/{}", self.api_base.trim_end_matches('/'), id)
    }
}

impl Default for HuggingfaceSource {
    fn default() -> Self {
        Self::new().expect("hugging face http client")
    }
}

#[async_trait]
impl Source for HuggingfaceSource {
    fn kind(&self) -> SourceKind {
        SourceKind::Huggingface
    }

    /// Conditional `GET /api/models/{owner}/{name}`.
    ///
    /// # Errors
    /// See [`SourceError`].
    #[cfg_attr(not(feature = "http"), allow(unused_variables))]
    async fn fetch(&self, id: &SourceId, etag: Option<&Etag>) -> SourceResult<Fetched> {
        if id.kind != SourceKind::Huggingface {
            return Err(SourceError::InvalidId {
                kind: id.kind,
                id: id.id.clone(),
            });
        }
        validate_model_id(&id.id)?;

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
                "http feature disabled: hugging face live fetch unavailable".to_owned(),
            ))
        }
    }

    fn normalize(&self, payload: &Value) -> SourceResult<ProjectData> {
        normalize_model(payload)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    /// Realistic `/api/models/{id}` payload (shape mirrored from the hub).
    const MODEL_DOC: &str = r#"{
      "id": "meta-llama/Llama-3-8B",
      "modelId": "meta-llama/Llama-3-8B",
      "likes": 4820,
      "downloads": 1_820_000,
      "pipeline_tag": "text-generation",
      "library_name": "transformers",
      "lastModified": "2026-10-01T12:00:00.000Z",
      "tags": ["text-generation", "llama", "transformers"]
    }"#;

    /// TDD: the model document maps onto the normalized model — likes →
    /// stars, downloads pass through, display name drops the owner prefix.
    #[test]
    fn normalizes_full_model_payload() {
        let payload: Value =
            serde_json::from_str(&MODEL_DOC.replace("1_820_000", "1820000")).expect("fixture");
        let data = normalize_model(&payload).expect("normalizes");
        assert_eq!(data.name, "Llama-3-8B", "owner prefix dropped for display");
        assert_eq!(data.stars, Some(4_820));
        assert_eq!(data.downloads, Some(1_820_000));
        assert_eq!(
            data.homepage.as_deref(),
            Some("https://huggingface.co/meta-llama/Llama-3-8B")
        );
        assert_eq!(data.registry_meta["hf"]["pipeline_tag"], "text-generation");
        assert_eq!(
            data.registry_meta["hf"]["tags"].as_array().map(Vec::len),
            Some(3)
        );
    }

    /// TDD: degraded payloads and id validation (owner/name shape).
    #[test]
    fn degraded_payloads_and_ids() {
        let payload = serde_json::json!({ "id": "openai/whisper" });
        let data = normalize_model(&payload).expect("normalizes");
        assert_eq!(data.name, "whisper", "id fallback works");
        assert!(data.stars.is_none());
        assert_eq!(
            normalize_model(&serde_json::json!({})).unwrap_err().code(),
            "source_parse_failure"
        );

        assert!(validate_model_id("meta-llama/Llama-3").is_ok());
        assert!(validate_model_id("openai/whisper-large-v3").is_ok());
        for bad in [
            "",
            "no-slash",
            "/leading",
            "trailing/",
            "a/b/c",
            "has space/x",
            "左/x",
        ] {
            assert!(validate_model_id(bad).is_err(), "`{bad}` must be rejected");
        }
    }

    /// TDD: response policy — 200 / 304 / 404 / 429 / 5xx / malformed.
    #[test]
    fn interprets_response_statuses() {
        let fresh = interpret_response(
            None,
            200,
            None,
            None,
            &MODEL_DOC.replace("1_820_000", "1820000"),
        )
        .expect("fresh");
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
            interpret_response(None, 429, None, None, "{}")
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
        let source = HuggingfaceSource::new().expect("adapter");
        let id = SourceId::new(SourceKind::Npm, "openai/whisper");
        assert_eq!(
            source.fetch(&id, None).await.unwrap_err().code(),
            "invalid_source_id"
        );
    }
}
