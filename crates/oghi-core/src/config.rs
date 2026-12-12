//! CLI project configuration (`oghi.toml`) — SPEC §6.1 and §15.6.
//!
//! `oghi.toml` is the single file a user commits to their repository to get
//! deterministic, offline renders (`oghi render ./my-repo`, `oghi watch`).
//! It carries two blocks:
//!
//! - `[project]` — **static, normalized data** used when rendering offline
//!   (mirrors the subset of [`ProjectData`] templates actually read);
//! - `[render]` — render defaults the CLI flags override per invocation.
//!
//! The file is versioned through [`ProjectConfig::schema_version`] from day
//! one (SPEC §15.6) so the template gallery can migrate old files later
//! without breaking rendered output.

use serde::{Deserialize, Serialize};

use crate::brand::BrandKit;
use crate::error::{CoreError, Result};
use crate::project::{Contributor, OrgData, PostData, ProjectData, QuoteData, Release};
use crate::render_spec::{DimensionPreset, Theme};

/// Current [`ProjectConfig`] schema version (SPEC §15.6).
pub const SCHEMA_VERSION: u32 = 1;

/// The `oghi.toml` document: static project data + render defaults.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectConfig {
    /// Schema version; readers reject files written by a **newer** schema.
    pub schema_version: u32,
    /// Static project data for offline rendering.
    pub project: StaticProject,
    /// Render defaults applied before CLI flags.
    pub render: RenderDefaults,
}

impl Default for ProjectConfig {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            project: StaticProject::default(),
            render: RenderDefaults::default(),
        }
    }
}

impl ProjectConfig {
    /// Parses an `oghi.toml` document.
    ///
    /// # Errors
    /// Returns [`CoreError::RenderFailure`] (code `render_failure`… dedicated
    /// config code lands with the API in M4) when the TOML is malformed, and
    /// [`CoreError::MissingField`] when the document has no `[project] name`.
    /// A `schema_version` **greater** than [`SCHEMA_VERSION`] is rejected so
    /// old binaries fail loudly instead of misreading newer files.
    pub fn from_toml_str(input: &str) -> Result<Self> {
        let config: Self = toml::from_str(input)
            .map_err(|err| CoreError::RenderFailure(format!("oghi.toml: {err}")))?;
        config.validate()?;
        Ok(config)
    }

    /// Validates cross-field invariants.
    ///
    /// # Errors
    /// - future `schema_version`
    /// - empty `project.name` (a card without a name is never renderable)
    /// - `render.animation` not a known preset
    /// - `render.format` not a known extension
    pub fn validate(&self) -> Result<()> {
        if self.schema_version > SCHEMA_VERSION {
            return Err(CoreError::RenderFailure(format!(
                "oghi.toml schema_version {} is newer than this build supports ({}); \
                 upgrade the CLI",
                self.schema_version, SCHEMA_VERSION
            )));
        }
        if self.project.name.trim().is_empty() {
            return Err(CoreError::MissingField("project.name"));
        }
        if let Some(animation) = &self.render.animation {
            crate::render_spec::AnimationPreset::parse(animation)?;
        }
        if let Some(format) = &self.render.format {
            crate::render_spec::OutputFormat::from_extension(format)?;
        }
        Ok(())
    }

    /// Renders the static block into the normalized [`ProjectData`] templates
    /// read. Since M2 the config can also carry `contributors` and
    /// `latest_release` ([`StaticProject`]), so registry templates render
    /// deterministically offline (CI, GitHub Actions, air-gapped builds).
    /// Since M3 the content tables (`versions`, `post`, `quote`, `org`) ride
    /// along the same way for the four content templates (SPEC §6.4).
    #[must_use]
    pub fn to_project_data(&self) -> ProjectData {
        let p = &self.project;
        ProjectData {
            name: p.name.clone(),
            description: p.description.clone(),
            version: p.version.clone(),
            stars: p.stars,
            forks: p.forks,
            open_issues: p.open_issues,
            language: p.language.clone(),
            license: p.license.clone(),
            downloads: p.downloads,
            homepage: p.homepage.clone(),
            avatar_url: p.avatar_url.clone(),
            contributors: p.contributors.clone(),
            latest_release: p.latest_release.clone(),
            versions: p.versions.clone(),
            post: p.post.clone(),
            quote: p.quote.clone(),
            org: p.org.clone(),
            ..ProjectData::default()
        }
    }

    /// Starter `oghi.toml` written by `oghi init` (SPEC §6.6).
    ///
    /// `name` defaults to the directory name when empty.
    #[must_use]
    pub fn starter_toml(name: &str) -> String {
        format!(
            r#"# oghi configuration — https://oghi.dev/docs/oghi.toml
# Schema version — do not edit; the CLI migrates this file.
schema_version = {SCHEMA_VERSION}

[project]
name = "{name}"
description = "Describe your project in one line."
# version = "1.0.0"
# stars = 1234
# forks = 42
# language = "Rust"
# license = "MIT"
# downloads = 0
# homepage = "https://example.com"
# avatar_url = "https://example.com/logo.png"
#
# Optional: latest release + contributors (used by registry templates).
# [project.latest_release]
# tag = "v1.0.0"
# title = "First stable"
# published_at = "2026-01-15"
# highlights = ["New animated templates", "SVG output"]
# [[project.contributors]]
# name = "octocat"
# contributions = 120
#
# Optional content tables (blog-post, changelog, quote, org-card templates).
# [[project.versions]]
# tag = "v0.9.0"
# published_at = "2026-02-01"
# highlights = ["Carousel preset"]
# [project.post]
# title = "Announcing my project"
# author = "octocat"
# published_at = "2026-03-01"
# [project.quote]
# text = "This saved us hours every release."
# author = "happy user"
# [project.org]
# login = "my-org"
# repos_count = 12
# focus = ["rust", "devtools"]

[render]
template = "repo-classic"
theme = "dark"
preset = "og"
# format = "png"        # png | jpg | webp | svg | gif | apng
# animation = "entrance-rise"  # entrance-rise | count-up | shimmer | gradient-spin | carousel | terminal-type
watermark = true
"#
        )
    }
}

/// `[project]` block — the offline data mirror of [`ProjectData`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct StaticProject {
    /// Display name (required).
    pub name: String,
    /// One-line description.
    pub description: Option<String>,
    /// Current version string.
    pub version: Option<String>,
    /// Stars / watchers.
    pub stars: Option<u64>,
    /// Forks.
    pub forks: Option<u64>,
    /// Open issues.
    pub open_issues: Option<u64>,
    /// Primary language.
    pub language: Option<String>,
    /// License SPDX id.
    pub license: Option<String>,
    /// Cumulative downloads.
    pub downloads: Option<u64>,
    /// Homepage URL.
    pub homepage: Option<String>,
    /// Avatar / logo URL.
    pub avatar_url: Option<String>,
    /// Contributor list (registry templates render it offline too).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contributors: Vec<Contributor>,
    /// Latest release summary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_release: Option<Release>,
    /// Recent releases, newest first (changelog template).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub versions: Vec<Release>,
    /// Featured blog post (blog-post template).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub post: Option<PostData>,
    /// Featured quote / testimonial (quote template).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quote: Option<QuoteData>,
    /// Organization summary (org-card template).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub org: Option<OrgData>,
    /// Brand kit applied to every render of this project (SPEC P0-16):
    /// palette, font, footer — templates degrade gracefully on `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brand: Option<BrandKit>,
}

/// `[render]` block — defaults the CLI applies before its own flags.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RenderDefaults {
    /// Template id from the gallery.
    pub template: String,
    /// Color scheme.
    pub theme: Theme,
    /// Dimensions preset.
    pub preset: Option<DimensionPreset>,
    /// Output format as a file extension (`png|jpg|webp|svg|gif|apng`).
    pub format: Option<String>,
    /// Animation preset name (`kebab-case`).
    pub animation: Option<String>,
    /// Free-tier watermark (CLI can force it off for paid tiers later).
    pub watermark: bool,
}

impl Default for RenderDefaults {
    fn default() -> Self {
        Self {
            template: "repo-classic".to_owned(),
            theme: Theme::Dark,
            preset: Some(DimensionPreset::Og),
            format: None,
            animation: None,
            watermark: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render_spec::{AnimationPreset, OutputFormat, StaticFormat};
    use pretty_assertions::assert_eq;

    const FULL: &str = r#"
schema_version = 1

[project]
name = "takumi"
description = "A Rust rendering engine for OG images"
version = "2.17.1"
stars = 3100
forks = 81
open_issues = 12
language = "Rust"
license = "MIT OR Apache-2.0"
homepage = "https://takumi.kane.tw"

[project.latest_release]
tag = "v2.17.1"
published_at = "2026-10-20"
highlights = ["SVG backend", "Count-up animation"]

[[project.contributors]]
name = "kane"
contributions = 900

[[project.contributors]]
name = "octocat"

[render]
template = "repo-gradient"
theme = "light"
preset = "readme"
format = "webp"
animation = "count-up"
watermark = false
"#;

    /// TDD: a full document parses with every field intact.
    #[test]
    fn parses_full_document() {
        let config = ProjectConfig::from_toml_str(FULL).expect("valid document");
        assert_eq!(config.schema_version, 1);
        assert_eq!(config.project.name, "takumi");
        assert_eq!(config.project.stars, Some(3100));
        assert_eq!(config.render.template, "repo-gradient");
        assert_eq!(config.render.theme, Theme::Light);
        assert_eq!(config.render.preset, Some(DimensionPreset::Readme));
        assert_eq!(config.render.format.as_deref(), Some("webp"));
        assert_eq!(config.render.animation.as_deref(), Some("count-up"));
        assert!(!config.render.watermark);
    }

    /// TDD: defaults fill omitted blocks (`#[serde(default)]` contract).
    #[test]
    fn fills_defaults_for_sparse_document() {
        let config = ProjectConfig::from_toml_str("[project]\nname = \"x\"").expect("valid");
        assert_eq!(config.schema_version, SCHEMA_VERSION);
        assert_eq!(config.render.template, "repo-classic");
        assert_eq!(config.render.theme, Theme::Dark);
        assert_eq!(config.render.preset, Some(DimensionPreset::Og));
        assert!(config.render.format.is_none());
        assert!(config.render.watermark);
    }

    /// TDD: malformed TOML and an empty name are rejected.
    #[test]
    fn rejects_malformed_documents() {
        assert!(ProjectConfig::from_toml_str("not toml ===").is_err());
        let err = ProjectConfig::from_toml_str("[project]\nname = \" \"").unwrap_err();
        assert_eq!(err.code(), "missing_field");
        assert!(ProjectConfig::from_toml_str("[render]\n").is_err());
    }

    /// TDD: files from a newer schema are rejected with an actionable error
    /// (SPEC §15.6 forward-compatibility rule).
    #[test]
    fn rejects_future_schema_version() {
        let doc = "schema_version = 99\n[project]\nname = \"x\"";
        let err = ProjectConfig::from_toml_str(doc).unwrap_err();
        assert!(err.to_string().contains("upgrade the CLI"), "{err}");
    }

    /// TDD: render defaults are validated (unknown preset / format).
    #[test]
    fn validates_render_defaults() {
        let doc = "[project]\nname=\"x\"\n[render]\nanimation=\"explode\"";
        assert_eq!(
            ProjectConfig::from_toml_str(doc).unwrap_err().code(),
            "unknown_animation_preset"
        );
        let doc = "[project]\nname=\"x\"\n[render]\nformat=\"bmp\"";
        assert_eq!(
            ProjectConfig::from_toml_str(doc).unwrap_err().code(),
            "invalid_source_id"
        );
    }

    /// TDD: the static block maps onto the normalized project model —
    /// including the M2 offline registry data (contributors + release).
    #[test]
    fn maps_to_project_data() {
        let config = ProjectConfig::from_toml_str(FULL).expect("valid");
        let data = config.to_project_data();
        assert_eq!(data.name, "takumi");
        assert_eq!(data.stars, Some(3100));
        assert_eq!(data.license.as_deref(), Some("MIT OR Apache-2.0"));
        assert_eq!(data.contributors.len(), 2, "contributors carried");
        assert_eq!(data.contributors[0].name, "kane");
        assert_eq!(data.contributors[0].contributions, Some(900));
        assert_eq!(data.contributors[1].contributions, None, "optional field");
        let release = data.latest_release.expect("release carried");
        assert_eq!(release.tag, "v2.17.1");
        assert_eq!(release.highlights.len(), 2);
    }

    /// TDD: registry tables are optional — a config without them still maps
    /// to empty registry fields (backward compatible with M1 documents).
    #[test]
    fn registry_tables_default_to_empty() {
        let config = ProjectConfig::from_toml_str("[project]\nname = \"x\"").expect("valid");
        let data = config.to_project_data();
        assert_eq!(data.contributors, &[]);
        assert!(data.latest_release.is_none());
    }

    /// TDD — M3: content tables parse from TOML and ride into the project
    /// model for the four content templates.
    #[test]
    fn content_tables_map_to_project_data() {
        let doc = r#"
[project]
name = "acme"

[[project.versions]]
tag = "v0.9.0"
published_at = "2026-02-01"
highlights = ["Carousel preset"]

[project.post]
title = "Announcing acme"
author = "octocat"
published_at = "2026-03-01"

[project.quote]
text = "Saved us hours every release."
author = "happy user"
role = "CTO, Example Inc"

[project.org]
login = "acme-org"
name = "Acme Org"
repos_count = 12
focus = ["rust", "devtools"]

[[project.org.members]]
name = "octocat"
"#;
        let config = ProjectConfig::from_toml_str(doc).expect("valid");
        let data = config.to_project_data();
        assert_eq!(data.versions.len(), 1);
        assert_eq!(data.versions[0].tag, "v0.9.0");
        let post = data.post.expect("post carried");
        assert_eq!(post.title, "Announcing acme");
        let quote = data.quote.expect("quote carried");
        assert_eq!(quote.author, "happy user");
        let org = data.org.expect("org carried");
        assert_eq!(org.login, "acme-org");
        assert_eq!(org.members.len(), 1);
    }

    /// TDD: the `oghi init` starter document parses and round-trips.
    #[test]
    fn starter_document_is_valid() {
        let starter = ProjectConfig::starter_toml("my-repo");
        assert!(starter.contains("name = \"my-repo\""));
        let config = ProjectConfig::from_toml_str(&starter).expect("starter must parse");
        assert_eq!(config.project.name, "my-repo");
        assert_eq!(config.render.template, "repo-classic");
    }

    /// TDD: config render defaults resolve to a concrete output format.
    #[test]
    fn format_extension_resolves_to_output_format() {
        let config = ProjectConfig::from_toml_str(FULL).expect("valid");
        let format = OutputFormat::from_extension(config.render.format.as_deref().unwrap());
        assert_eq!(format.unwrap(), OutputFormat::Static(StaticFormat::Webp));
        let animation =
            AnimationPreset::parse(config.render.animation.as_deref().unwrap()).unwrap();
        assert_eq!(animation, AnimationPreset::CountUp);
    }
}
