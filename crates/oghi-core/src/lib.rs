//! Shared domain types for oghi.
//!
//! This crate is the dependency root of the workspace: it defines the
//! vocabulary every other crate speaks ([`ProjectData`], [`RenderSpec`],
//! [`BrandKit`]) and nothing else. It performs **no I/O** so it stays testable
//! offline (ARCHITECTURE.md, rule 1).
//!
//! Everything downstream (registry adapters, renderer, binaries) normalizes
//! its data into these types before doing any real work.

pub mod audit;
pub mod brand;
pub mod config;
pub mod error;
pub mod funding;
pub mod pack;
pub mod project;
pub mod render_spec;

pub use audit::{AuditInput, AuditReport, CheckStatus, Finding, run_audit};
pub use brand::{BrandKit, canonicalize_hex_color};
pub use config::{ProjectConfig, RenderDefaults, SCHEMA_VERSION, StaticProject};
pub use error::{CoreError, Result};
pub use funding::{FundingData, FundingEntry, funding_label, parse_funding_yml};
pub use pack::{
    PackOptions, PackPlan, PackPreset, PackSize, PlannedAnimation, PlannedOutput, budget_bytes,
    build_plan, content_type, favicon_file_name, plan_template, poster_path, rendition_path,
    sizes_for, static_formats, within_budget,
};
pub use project::{
    BarRow, BenchmarkData, CompareData, CompareSide, Contributor, DocsData, EpisodeData, EventData,
    LaunchData, OrgData, PostData, ProjectData, QuoteData, Release, RoadmapData, SourceId,
    SourceKind, SponsorsData,
};
pub use render_spec::{
    AnimationFormat, AnimationPreset, DimensionPreset, OutputFormat, RenderSpec, ResolvedTheme,
    StaticFormat, Theme,
};

/// Workspace-wide crate identifier, used in logs and metrics.
pub const CRATE_NAME: &str = env!("CARGO_PKG_NAME");

#[cfg(test)]
mod tests {
    use super::*;

    /// Contract: the crate exposes the full domain vocabulary.
    #[test]
    fn domain_types_are_re_exported() {
        // Compile-time smoke test: construct each exported type.
        let _id = SourceId::new(SourceKind::Github, "owner/repo");
        let _data = ProjectData::new("demo");
        let _spec = RenderSpec::default();
        let _brand = BrandKit::default();
        assert_eq!(CRATE_NAME, "oghi-core");
    }
}
