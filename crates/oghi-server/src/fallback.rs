//! Upstream-failure demo fallback (ADR-42 companion): live browsing must
//! never dead-end on a broken image.
//!
//! The problem it solves: anonymous GitHub API quota is 60 requests/hour
//! per IP and a single gallery page fires dozens of live URLs through the
//! same server IP. Once the quota is gone (or the registry is down), every
//! card on the landing page and the gallery answered `502 upstream_error`
//! and the SPA showed broken-image placeholders — the product looked dead
//! exactly when someone was evaluating it.
//!
//! Contract:
//! - **Browsable failures degrade gracefully**: `RateLimited`, `Network`
//!   and `Parse` render the per-registry demo fixture (renamed to the
//!   requested id, then ADR-42 seeded) and answer `200` with the
//!   `x-oghi-demo: upstream-fallback` response header so callers (and
//!   tests) can tell the difference. The CDN cache keys off the body `ETag`,
//!   which hashes the demo data — stable, conditional requests still work.
//! - **Honest failures stay honest**: `NotFound` (the project does not
//!   exist) and `InvalidId` (the id is malformed) still answer `404`/`400`
//!   — silently rendering a made-up card for a typo would be worse.
//! - **Deterministic**: the fixture is a pure function of the registry
//!   kind and the requested id, so repeated renders (and goldens) stay
//!   byte-identical.

use oghi_core::{ProjectData, SourceId};
use oghi_registry::SourceError;

/// True when the failure is transient/infrastructure and a demo render is
/// the better answer (`RateLimited`, `Network`, `Parse`). Honest failures
/// (`NotFound`, `InvalidId`) stay errors.
pub(crate) fn is_browsable_failure(error: &SourceError) -> bool {
    matches!(
        error,
        SourceError::RateLimited { .. } | SourceError::Network(_) | SourceError::Parse(_)
    )
}

/// The demo project for a failed upstream fetch: the registry-shaped
/// fixture (`oghi_templates::fixtures::demo_project_for`) renamed to the
/// requested id so the card reads naturally (`vercel/next.js`, not the
/// fixture's own name).
pub(crate) fn demo_fallback_project(id: &SourceId) -> ProjectData {
    let mut project = oghi_templates::fixtures::demo_project_for(id.kind);
    // The requested identity wins: the name line is what the URL promised.
    let display = id.id.rsplit('/').next().unwrap_or(&id.id).to_owned();
    project.name = display;
    project
}

/// Response header marking a demo fallback render (display + test hook).
pub(crate) const DEMO_FALLBACK_HEADER: &str = "x-oghi-demo";

#[cfg(test)]
mod tests {
    use super::*;
    use oghi_core::SourceKind;

    /// TDD: browsable failures are exactly `RateLimited` / `Network` / `Parse`.
    #[test]
    fn browsable_failure_classification() {
        assert!(is_browsable_failure(&SourceError::RateLimited {
            retry_after_secs: Some(600),
        }));
        assert!(is_browsable_failure(&SourceError::Network(
            "connection refused".to_owned()
        )));
        assert!(is_browsable_failure(&SourceError::Parse(
            "bad payload".to_owned()
        )));
        assert!(!is_browsable_failure(&SourceError::NotFound(
            "ghost/ghost".to_owned()
        )));
        assert!(!is_browsable_failure(&SourceError::InvalidId {
            kind: SourceKind::Npm,
            id: "LEFT-PAD".to_owned(),
        }));
    }

    /// TDD: the fallback project carries the requested identity.
    #[test]
    fn fallback_project_takes_the_requested_name() {
        let id = SourceId::new(SourceKind::Github, "vercel/next.js".to_owned());
        let project = demo_fallback_project(&id);
        assert_eq!(project.name, "next.js");
        // Registry-shaped fixture: stars and description are always present
        // so the card never renders an instruction placeholder.
        assert!(project.stars.is_some());
        assert!(project.description.is_some());
    }
}
