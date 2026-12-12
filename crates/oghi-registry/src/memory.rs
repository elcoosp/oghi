//! In-memory [`Source`] — fixtures, tests and offline demos.
//!
//! Encodes the same conditional-request contract as the live adapters so
//! downstream code (quota, cache) is exercised against the real trait
//! semantics even in unit tests.

use async_trait::async_trait;
use oghi_core::{ProjectData, SourceId, SourceKind};

use crate::{Etag, Fetched, Source, SourceResult};

/// A [`Source`] that serves one fixed [`ProjectData`] from memory.
///
/// The optional etag enables the full conditional flow: a fetch carrying a
/// matching etag answers [`Fetched::NotModified`].
#[derive(Debug, Clone)]
pub struct MemorySource {
    kind: SourceKind,
    data: ProjectData,
    etag: Option<Etag>,
}

impl MemorySource {
    /// Serves `data` for `kind` without an etag (always fresh).
    #[must_use]
    pub fn new(kind: SourceKind, data: ProjectData) -> Self {
        Self {
            kind,
            data,
            etag: None,
        }
    }

    /// Serves `data` with an etag (enables the `304` flow).
    #[must_use]
    pub fn with_etag(kind: SourceKind, data: ProjectData, etag: Etag) -> Self {
        Self {
            kind,
            data,
            etag: Some(etag),
        }
    }
}

#[async_trait]
impl Source for MemorySource {
    fn kind(&self) -> SourceKind {
        self.kind
    }

    async fn fetch(&self, id: &SourceId, etag: Option<&Etag>) -> SourceResult<Fetched> {
        if id.kind != self.kind {
            return Err(crate::SourceError::InvalidId {
                kind: id.kind,
                id: id.id.clone(),
            });
        }
        if self.etag.is_some() && etag.is_some_and(|given| Some(given) == self.etag.as_ref()) {
            return Ok(Fetched::NotModified);
        }
        Ok(Fetched::Fresh {
            data: Box::new(self.data.clone()),
            etag: self.etag.clone(),
        })
    }

    /// The payload *is* a serialized [`ProjectData`].
    fn normalize(&self, payload: &serde_json::Value) -> SourceResult<ProjectData> {
        serde_json::from_value(payload.clone())
            .map_err(|err| crate::SourceError::Parse(err.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    /// TDD: the etag round-trip — fresh, then `304 Not Modified`.
    #[tokio::test]
    async fn conditional_fetch_flow() {
        let source = MemorySource::with_etag(
            SourceKind::Crates,
            ProjectData::new("takumi"),
            Etag("\"v7\"".to_owned()),
        );
        let id = SourceId::new(SourceKind::Crates, "takumi");

        let fresh = source.fetch(&id, None).await.expect("fresh");
        let Fetched::Fresh { etag, data } = fresh else {
            unreachable!("first fetch without etag is fresh")
        };
        assert_eq!(data.name, "takumi");
        let cached = etag.expect("source advertises an etag");
        assert_eq!(cached.0, "\"v7\"");

        let revalidated = source.fetch(&id, Some(&cached)).await.expect("conditional");
        assert_eq!(revalidated, Fetched::NotModified);
    }

    /// TDD: ids of a foreign kind are rejected (same contract as live
    /// adapters).
    #[tokio::test]
    async fn foreign_kind_rejected() {
        let source = MemorySource::new(SourceKind::Npm, ProjectData::new("left-pad"));
        let id = SourceId::new(SourceKind::Pypi, "requests");
        assert_eq!(
            source.fetch(&id, None).await.unwrap_err().code(),
            "invalid_source_id"
        );
    }

    /// TDD: `normalize` deserializes a serialized `ProjectData`.
    #[test]
    fn normalize_round_trips_project_data() {
        let source = MemorySource::new(SourceKind::Github, ProjectData::new("takumi"));
        let payload = serde_json::to_value(ProjectData::new("takumi")).expect("serialize");
        let data = source.normalize(&payload).expect("normalizes");
        assert_eq!(data.name, "takumi");

        let err = source.normalize(&serde_json::json!(42)).unwrap_err();
        assert_eq!(err.code(), "source_parse_failure");
    }

    /// TDD: equality derives cover the etag variant (used by quota tests).
    #[test]
    fn etag_equality() {
        assert_eq!(Etag("W/\"a\"".to_owned()), Etag("W/\"a\"".to_owned()));
        assert_ne!(Etag("W/\"a\"".to_owned()), Etag("W/\"b\"".to_owned()));
    }
}
