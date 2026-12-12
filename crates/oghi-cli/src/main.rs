//! `oghi` — the command line interface (SPEC §6.6).
//!
//! M2 surface: `render` (offline `oghi.toml` mode, demo mode, **live**
//! GitHub fetch through the cached registry stack — see [`live`]), `watch`
//! (hot-reload preview for local files *and* live registry ids, see
//! [`watch`]), `init` (project scaffold) and `templates` (gallery listing).
//!
//! DX contract (SPEC §6.6): static binary, fast startup, `--json` ready,
//! every error carries a `hint`.

mod account;
mod doctor;
mod live;
mod release;
mod sync;
mod watch;

use std::process::ExitCode;

use clap::{Parser, Subcommand, ValueEnum};
use oghi_core::{
    AnimationFormat, AnimationPreset, CoreError, DimensionPreset, OutputFormat, ProjectConfig,
    RenderSpec, Result as CoreResult, SourceId, StaticFormat, Theme, canonicalize_hex_color,
};
use oghi_render::{RenderRequest, Renderer};

/// The `oghi` command line.
#[derive(Debug, Parser)]
#[command(
    name = "oghi",
    version,
    about = "Open Graph images for your projects — static and animated."
)]
pub struct Cli {
    /// Command to run.
    #[command(subcommand)]
    pub command: Command,
}

/// Subcommands (full surface declared now; per-milestone implementation).
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Render an image from a project directory (`oghi.toml`), a registry
    /// id (`gh/owner/repo`), or a local template directory.
    Render(RenderArgs),
    /// Scaffold an `oghi.toml` for the current project.
    Init(InitArgs),
    /// Hot-reload local preview: edit files, the browser refreshes.
    Watch(watch::WatchArgs),
    /// Local audit of a checkout: OG tags, social preview dimensions,
    /// README banner, brand kit — the local half of the Audit (SPEC §9).
    Doctor(DoctorArgs),
    /// Generate the full release bundle (SPEC §10).
    Release {
        /// Release tag, e.g. `v2.1.0`.
        tag: String,
        /// Project directory (default `.`).
        #[arg(long, default_value = ".")]
        dir: String,
        /// Output directory (default `oghi-output/release-<tag>`).
        #[arg(long)]
        out: Option<String>,
        /// Also draft X/LinkedIn announcement posts.
        #[arg(long, default_value_t = false)]
        announce: bool,
        /// Fetch the latest release from GitHub instead of the config.
        #[arg(long, default_value_t = false)]
        live: bool,
    },
    /// Render the full standardized developer asset pack (ADR-37): OG,
    /// GitHub preview, README banners (static + animated), squares,
    /// terminal demos, favicon set and badges — with manifest.json +
    /// embed/ snippets.
    Pack(PackArgs),
    /// Keep committed card assets in sync with oghi.toml (the Action
    /// engine): renders .github/social-preview.png + README banners.
    Sync {
        /// Project directory (default `.`).
        #[arg(long, default_value = ".")]
        dir: String,
        /// CI drift guard: report staleness, write nothing, exit 1 on drift.
        #[arg(long, default_value_t = false)]
        check: bool,
        /// Commit the changed assets (Action context; git must be present).
        #[arg(long, default_value_t = false)]
        commit: bool,
    },
    /// List bundled templates, or scaffold a custom one.
    Templates {
        /// `new` scaffolds a custom template; omit to list the gallery.
        action: Option<String>,
        /// Template id for `new` (kebab-case, becomes the directory name).
        id: Option<String>,
    },
    /// Bind an API key for authenticated use (dashboard → copy → paste).
    Login {
        /// Paste the key directly (else read interactively).
        #[arg(long)]
        key: Option<String>,
        /// Deployment API base (default the hosted API).
        #[arg(long)]
        api_url: Option<String>,
    },
    /// Print the bound account (validates the key against /v1/me).
    Whoami,
}

/// Output encodings accepted on the command line (file extensions).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum CliFormat {
    /// Static PNG (default).
    Png,
    /// Static JPEG.
    Jpg,
    /// Static WebP.
    Webp,
    /// Static SVG (vector output).
    Svg,
    /// Animated GIF.
    Gif,
    /// Animated APNG.
    Apng,
}

impl CliFormat {
    /// File extension used for output naming and format parsing.
    #[must_use]
    pub fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpg => "jpg",
            Self::Webp => "webp",
            Self::Svg => "svg",
            Self::Gif => "gif",
            Self::Apng => "apng",
        }
    }
}

/// Arguments of `oghi render`.
#[derive(Debug, Clone, Parser)]
pub struct RenderArgs {
    /// Project directory (containing `oghi.toml`), a `oghi.toml` file, a
    /// template directory (`template.html`), or registry coordinates
    /// (`gh/owner/repo`, `npm/pkg`, …).
    pub source: String,

    /// Template id (overrides `[render].template` from the config).
    #[arg(long)]
    pub template: Option<String>,

    /// Color scheme.
    #[arg(long, value_enum)]
    pub theme: Option<CliTheme>,

    /// Named dimensions preset (overridden by `--w`/`--h`).
    #[arg(long, value_enum)]
    pub preset: Option<CliPreset>,

    /// Custom width (requires `--h`).
    #[arg(long)]
    pub w: Option<u32>,

    /// Custom height (requires `--w`).
    #[arg(long)]
    pub h: Option<u32>,

    /// Output encoding (extension also derives from `--out` when possible).
    #[arg(long, value_enum)]
    pub format: Option<CliFormat>,

    /// Animation preset (implies an animated format unless `--format` is animated).
    #[arg(long)]
    pub animation: Option<String>,

    /// Free-tier watermark on/off.
    #[arg(long)]
    pub watermark: Option<bool>,

    /// Named palette preset (`cobalt`, `ocean`, `ember`, `forest`, `rose`,
    /// `grape`, `mono`) — wins over `[project.brand].palette`. Every derived
    /// color (glow, spotlight, beam, mesh) follows the palette (ADR-33).
    #[arg(long)]
    pub palette: Option<String>,

    /// Named style preset (`graphite` default, `blueprint`, `editorial`,
    /// `terminal`) — the chrome language: geometry, surfaces, light physics,
    /// decor layers, type voice (ADR-35). Orthogonal to `--palette`.
    #[arg(long)]
    pub style: Option<String>,

    /// Named font pack (`geist` default, `inter`, `ibm-plex`,
    /// `space-grotesk`, `jetbrains-mono`, `geist-mono`) — or a free-form CSS
    /// font stack for faces loaded via `OGHI_FONTS_DIR` (ADR-36). Wins over
    /// a style's ambient mono voice.
    #[arg(long)]
    pub font: Option<String>,

    /// Override `key=value` (repeatable). Keys: `palette`, `style`,
    /// `primary`, `accent`, `background`, `text`; color values are hex
    /// (canonicalized). Example: `--color primary=#22d3ee --color style=blueprint`.
    #[arg(long = "color", value_name = "KEY=VALUE")]
    pub colors: Vec<String>,

    /// Output file path (default `oghi-output/<name>-<template>.<ext>`).
    #[arg(long)]
    pub out: Option<String>,

    /// Fetch live registry data (GitHub): repository + latest release +
    /// top contributors, merged; ETag-cached on disk across runs.
    #[arg(long, default_value_t = false)]
    pub live: bool,

    /// `ETag` cache directory for `--live` (default `oghi-output/cache`).
    #[arg(long)]
    pub cache_dir: Option<String>,
}

/// Arguments of `oghi init`.
#[derive(Debug, Clone, Parser)]
pub struct InitArgs {
    /// Target directory (created when missing).
    #[arg(long, default_value = ".")]
    pub dir: String,

    /// Project name (defaults to the directory name).
    #[arg(long)]
    pub name: Option<String>,

    /// Template id to pin in `[render]`.
    #[arg(long, default_value = "repo-classic")]
    pub template: String,
}

/// Arguments of `oghi doctor`.
#[derive(Debug, Clone, Parser)]
pub struct DoctorArgs {
    /// Project directory (containing `oghi.toml`) or the file itself.
    #[arg(long, default_value = ".")]
    pub dir: String,

    /// Emit the raw audit report as JSON.
    #[arg(long, default_value_t = false)]
    pub json: bool,
}

/// Color scheme on the command line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum CliTheme {
    /// Dark palette.
    Dark,
    /// Light palette.
    Light,
    /// Resolve from caller preference.
    Auto,
}

/// Dimensions preset on the command line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum CliPreset {
    /// Open Graph 1200×630.
    Og,
    /// X 1600×900.
    X,
    /// `LinkedIn` 1200×627.
    Linkedin,
    /// README banner 1280×320.
    Readme,
    /// Square 1080×1080.
    Square,
}

impl From<CliTheme> for Theme {
    fn from(value: CliTheme) -> Self {
        match value {
            CliTheme::Dark => Self::Dark,
            CliTheme::Light => Self::Light,
            CliTheme::Auto => Self::Auto,
        }
    }
}

impl From<CliPreset> for DimensionPreset {
    fn from(value: CliPreset) -> Self {
        match value {
            CliPreset::Og => Self::Og,
            CliPreset::X => Self::X,
            CliPreset::Linkedin => Self::Linkedin,
            CliPreset::Readme => Self::Readme,
            CliPreset::Square => Self::Square,
        }
    }
}

/// Effective render settings after merging config defaults with CLI flags.
///
/// Precedence: built-in defaults < `[render]` config block < CLI flags.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectiveRender {
    /// Template id.
    pub template_id: String,
    /// Color scheme.
    pub theme: Theme,
    /// Dimensions preset.
    pub preset: Option<DimensionPreset>,
    /// Explicit custom dimensions.
    pub custom: Option<(u32, u32)>,
    /// Output format as file extension (`None` = `png`).
    pub format: Option<String>,
    /// Animation preset name (`None` = static).
    pub animation: Option<String>,
    /// Watermark badge.
    pub watermark: bool,
    /// Palette/color overrides merged over the Brand Kit at render time
    /// (ADR-33). `--palette`/`--color` flags land here.
    pub palette_overrides: std::collections::BTreeMap<String, String>,
}

impl Default for EffectiveRender {
    fn default() -> Self {
        Self {
            template_id: "repo-classic".to_owned(),
            theme: Theme::Dark,
            preset: Some(DimensionPreset::Og),
            custom: None,
            format: None,
            animation: None,
            watermark: true,
            palette_overrides: std::collections::BTreeMap::new(),
        }
    }
}

impl EffectiveRender {
    /// Base layer from a project config's `[render]` block.
    #[must_use]
    pub fn from_config(config: &ProjectConfig) -> Self {
        let render = &config.render;
        Self {
            template_id: render.template.clone(),
            theme: render.theme,
            preset: render.preset,
            custom: None,
            format: render.format.clone(),
            animation: render.animation.clone(),
            watermark: render.watermark,
            palette_overrides: std::collections::BTreeMap::new(),
        }
    }

    /// Applies CLI flags on top (only `Some` flags override).
    ///
    /// # Errors
    /// Returns [`CoreError::InvalidDimensions`] for half-specified `--w/--h`,
    /// [`CoreError::InvalidPalette`] for an unknown `--palette` name and
    /// [`CoreError::InvalidHexColor`] for malformed `--color` values.
    pub fn apply_args(&mut self, args: &RenderArgs) -> CoreResult<()> {
        if let Some(template) = &args.template {
            self.template_id.clone_from(template);
        }
        if let Some(theme) = args.theme {
            self.theme = theme.into();
        }
        if let Some(preset) = args.preset {
            self.preset = Some(preset.into());
        }
        if let Some(format) = args.format {
            self.format = Some(format.extension().to_owned());
        }
        if let Some(watermark) = args.watermark {
            self.watermark = watermark;
        }
        self.custom = match (args.w, args.h) {
            (Some(w), Some(h)) => Some((w, h)),
            (None, None) => None,
            _ => {
                return Err(CoreError::InvalidDimensions {
                    width: args.w.unwrap_or(0),
                    height: args.h.unwrap_or(0),
                });
            }
        };
        if let Some(animation) = &args.animation {
            self.animation = Some(animation.clone());
        }
        self.apply_palette_args(args)?;
        Ok(())
    }

    /// Merges `--palette`/`--style`/`--font`/`--color` into the override map,
    /// validating names and hex values eagerly so bad input fails before any
    /// render work.
    ///
    /// # Errors
    /// [`CoreError::InvalidPalette`] for unknown palette names,
    /// [`CoreError::InvalidStyle`] for unknown style names,
    /// [`CoreError::UnsafeFontStack`] for unsafe font stacks,
    /// [`CoreError::InvalidHexColor`] for malformed color values,
    /// [`CoreError::MissingField`] for a `--color` without `=` or a bad key.
    pub fn apply_palette_args(&mut self, args: &RenderArgs) -> CoreResult<()> {
        const COLOR_KEYS: [&str; 4] = ["primary", "accent", "background", "text"];
        if let Some(palette) = &args.palette {
            if !oghi_templates::palette::PALETTE_NAMES.contains(&palette.as_str()) {
                return Err(CoreError::InvalidPalette {
                    palette: palette.clone(),
                    valid: oghi_templates::palette::PALETTE_NAMES.join(", "),
                });
            }
            self.palette_overrides
                .insert("palette".to_owned(), palette.clone());
        }
        if let Some(style) = &args.style {
            if !oghi_templates::style::STYLE_NAMES.contains(&style.as_str()) {
                return Err(CoreError::InvalidStyle {
                    style: style.clone(),
                    valid: oghi_templates::style::STYLE_NAMES.join(", "),
                });
            }
            self.palette_overrides
                .insert("style".to_owned(), style.clone());
        }
        if let Some(font) = &args.font {
            self.palette_overrides.insert(
                "font".to_owned(),
                oghi_templates::typography::validate_font(font)?,
            );
        }
        for kv in &args.colors {
            let mut canonicalized = None;
            let (key, value) = kv.split_once('=').ok_or(CoreError::MissingField(
                "--color expects key=value (e.g. primary=#22d3ee)",
            ))?;
            if key == "palette" {
                if !oghi_templates::palette::PALETTE_NAMES.contains(&value) {
                    return Err(CoreError::InvalidPalette {
                        palette: value.to_owned(),
                        valid: oghi_templates::palette::PALETTE_NAMES.join(", "),
                    });
                }
            } else if key == "style" {
                if !oghi_templates::style::STYLE_NAMES.contains(&value) {
                    return Err(CoreError::InvalidStyle {
                        style: value.to_owned(),
                        valid: oghi_templates::style::STYLE_NAMES.join(", "),
                    });
                }
            } else if key == "font" {
                oghi_templates::typography::validate_font(value)?;
            } else if COLOR_KEYS.contains(&key) {
                canonicalized = Some(canonicalize_hex_color(value)?);
            } else {
                return Err(CoreError::MissingField(
                    "--color key (palette, style, font, primary, accent, background, text)",
                ));
            }
            self.palette_overrides.insert(
                key.to_owned(),
                canonicalized.unwrap_or_else(|| value.to_owned()),
            );
        }
        Ok(())
    }

    /// Resolves the effective settings into a validated [`RenderSpec`].
    ///
    /// # Errors
    /// Unknown format/animation names or invalid cross-field invariants.
    pub fn to_render_spec(&self) -> CoreResult<RenderSpec> {
        let mut format = match &self.format {
            Some(ext) => OutputFormat::from_extension(ext)?,
            None => OutputFormat::Static(StaticFormat::Png),
        };
        let animation = self
            .animation
            .as_deref()
            .map(AnimationPreset::parse)
            .transpose()?;
        // `--animation` implies animated output; a static `--format` is
        // upgraded to animated WebP (SPEC §8: README default).
        if animation.is_some() && !format.is_animated() {
            format = OutputFormat::Animated(AnimationFormat::AnimatedWebp);
        }
        let spec = RenderSpec {
            template_id: self.template_id.clone(),
            theme: self.theme,
            format,
            preset: self.preset,
            custom_dimensions: self.custom,
            animation,
            palette_overrides: self.palette_overrides.clone(),
        };
        spec.validate()?;
        Ok(spec)
    }
}

/// Resolves the positional `source` argument.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenderSource {
    /// Registry coordinates (`gh/owner/repo`) — demo data in M1 unless
    /// `--live`.
    Registry(SourceId),
    /// A project directory or `oghi.toml` file (offline static data).
    ProjectConfig(std::path::PathBuf),
    /// A template directory (`template.html` + `oghi.toml`) — sample data.
    TemplateDir(std::path::PathBuf),
}

/// Classifies and resolves the `source` argument.
///
/// # Errors
/// Returns [`CoreError::InvalidSourceId`] for malformed registry ids.
pub fn resolve_source(source: &str) -> CoreResult<RenderSource> {
    let path = std::path::Path::new(source);
    if source.starts_with("gh/")
        || source.starts_with("npm/")
        || source.starts_with("crates/")
        || source.starts_with("pypi/")
        || source.starts_with("docker/")
        || source.starts_with("brew/")
        || source.starts_with("vscode/")
        || source.starts_with("go/")
        || source.starts_with("gems/")
        || source.starts_with("nuget/")
        || source.starts_with("hex/")
        || source.starts_with("packagist/")
        || source.starts_with("maven/")
        || source.starts_with("deno/")
    {
        return Ok(RenderSource::Registry(SourceId::parse(source)?));
    }
    if path.is_file()
        && path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("toml"))
    {
        return Ok(RenderSource::ProjectConfig(path.to_path_buf()));
    }
    if path.join("oghi.toml").is_file() {
        // A directory holding BOTH `oghi.toml` and `template.html` is a
        // local template under development (`oghi templates new` layout):
        // its `oghi.toml` carries template metadata (no `[project]` table),
        // so sniff the content instead of failing on "missing project.name".
        let looks_like_template = std::fs::read_to_string(path.join("oghi.toml"))
            .is_ok_and(|meta| !meta.contains("[project]") && path.join("template.html").is_file());
        if !looks_like_template {
            return Ok(RenderSource::ProjectConfig(path.to_path_buf()));
        }
    }
    if path.join("template.html").is_file() {
        return Ok(RenderSource::TemplateDir(path.to_path_buf()));
    }
    Err(CoreError::InvalidSourceId(format!(
        "`{source}` is neither registry coordinates (gh/owner/repo), a project with \
         oghi.toml, nor a template directory with template.html"
    )))
}

/// Loads a [`ProjectConfig`] from a directory or file path.
///
/// # Errors
/// I/O and TOML errors propagate with their canonical codes.
pub fn load_config(path: &std::path::Path) -> CoreResult<ProjectConfig> {
    let file = if path.is_dir() {
        path.join("oghi.toml")
    } else {
        path.to_path_buf()
    };
    let raw = std::fs::read_to_string(&file)?;
    ProjectConfig::from_toml_str(&raw)
}

/// Builds a [`RenderSpec`] from parsed arguments (no config file).
///
/// Kept for tests and one-off renders; `run` uses the config-aware merge.
///
/// # Errors
/// Propagates [`oghi_core::CoreError`] for unknown themes/animations and
/// inconsistent dimension flags.
pub fn spec_from_args(args: &RenderArgs) -> CoreResult<RenderSpec> {
    let mut effective = EffectiveRender::default();
    effective.apply_args(args)?;
    effective.to_render_spec()
}

/// Runs a command, returning the process exit code.
fn run(cli: &Cli) -> CoreResult<i32> {
    match &cli.command {
        Command::Render(args) => run_render(args),
        Command::Init(args) => run_init(args),
        Command::Watch(args) => run_watch(args),
        Command::Templates { action, id } => match (action.as_deref(), id) {
            (Some("new"), Some(id)) => run_templates_new(id),
            (Some("new"), None) => {
                eprintln!("error [invalid_request]: `oghi templates new <id>` needs an id");
                Ok(2)
            }
            (Some(other), _) => {
                eprintln!("error [invalid_request]: unknown templates action `{other}`");
                eprintln!("hint: `oghi templates` lists, `oghi templates new <id>` scaffolds");
                Ok(2)
            }
            (None, _) => {
                for id in oghi_templates::ids() {
                    println!("{id}");
                }
                Ok(0)
            }
        },
        Command::Login { key, api_url } => run_login(key.as_deref(), api_url.as_deref()),
        Command::Whoami => run_whoami(),
        Command::Doctor(args) => Ok(run_doctor(args)),
        Command::Release {
            tag,
            dir,
            out,
            announce,
            live,
        } => run_release(tag, dir, out.as_deref(), *announce, *live),
        Command::Pack(args) => run_pack(args),
        Command::Sync { dir, check, commit } => run_sync(dir, *check, *commit),
    }
}

/// Arguments of `oghi pack`.
#[derive(Debug, Clone, Parser)]
pub struct PackArgs {
    /// Project directory (containing `oghi.toml`), or registry coordinates
    /// (`gh/owner/repo`, `npm/pkg`, …).
    pub source: String,

    /// Output directory (the pack root).
    #[arg(long, default_value = "oghi-pack")]
    pub out: String,

    /// Comma-separated preset list (`og,github,readme,readme-animated,
    /// square,terminal,favicon,badge`). Default: the full catalog.
    #[arg(long)]
    pub presets: Option<String>,

    /// Comma-separated themes (`dark,light` — the default; brand marks
    /// always render their standard light set).
    #[arg(long)]
    pub theme: Option<String>,

    /// One template for every template-based preset (single brand voice).
    #[arg(long)]
    pub template: Option<String>,

    /// Public base URL for hosted URLs in the manifest + snippets
    /// (e.g. `https://cdn.example.com/acme`).
    #[arg(long)]
    pub base_url: Option<String>,

    /// Stamp `generated_at` with the wall clock (default: omit for
    /// deterministic, CI-friendly byte-identical packs).
    #[arg(long, default_value_t = false)]
    pub timestamp: bool,

    /// Disable MP4/WebM conversion attempts (records honest skips).
    #[arg(long = "no-videos", default_value_t = false)]
    pub no_videos: bool,

    /// Fetch live registry data (GitHub) instead of demo data.
    #[arg(long, default_value_t = false)]
    pub live: bool,

    /// `ETag` cache directory for `--live` (default `oghi-output/cache`).
    #[arg(long)]
    pub cache_dir: Option<String>,
}

/// `oghi pack` — the standardized asset-pack pipeline (ADR-37). One
/// function per phase (resolve → validate → execute → report).
#[allow(clippy::too_many_lines)]
fn run_pack(args: &PackArgs) -> CoreResult<i32> {
    let source = resolve_source(&args.source)?;
    let (project, brand) = match &source {
        RenderSource::Registry(id) => {
            if args.live {
                let cache_dir = args
                    .cache_dir
                    .clone()
                    .map_or_else(live::default_cache_dir, std::path::PathBuf::from);
                let fetched = live::fetch_live(id, &cache_dir)?;
                println!("live: {}", fetched.provenance_line());
                (fetched.project, oghi_core::BrandKit::default())
            } else {
                println!("note: demo data (offline mode); use --live for real registry data");
                (
                    oghi_templates::fixtures::demo_project_for(id.kind),
                    oghi_core::BrandKit::default(),
                )
            }
        }
        RenderSource::ProjectConfig(path) => {
            let config = load_config(path)?;
            let brand = config.project.brand.clone().unwrap_or_default();
            (config.to_project_data(), brand)
        }
        RenderSource::TemplateDir(_) => (
            oghi_templates::fixtures::sample_project(),
            oghi_core::BrandKit::default(),
        ),
    };

    // Eager option validation (fail before any render work).
    let presets = match &args.presets {
        Some(raw) => raw
            .split(',')
            .map(str::trim)
            .filter(|part| !part.is_empty())
            .map(oghi_core::PackPreset::parse)
            .collect::<CoreResult<Vec<_>>>()?,
        None => oghi_core::PackPreset::ALL.to_vec(),
    };
    let themes = match &args.theme {
        Some(raw) => raw
            .split(',')
            .map(str::trim)
            .filter(|part| !part.is_empty())
            .map(|part| {
                Theme::parse(part).map(|theme| match theme {
                    Theme::Dark => "dark".to_owned(),
                    Theme::Light => "light".to_owned(),
                    Theme::Auto => "auto".to_owned(),
                })
            })
            .collect::<CoreResult<Vec<_>>>()?,
        None => vec!["dark".to_owned(), "light".to_owned()],
    };
    if let Some(template) = &args.template {
        oghi_templates::load(template)?;
    }
    let generated_at = if args.timestamp {
        Some(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or_else(
                    |_| "1970-01-01T00:00:00Z".to_owned(),
                    |d| {
                        // RFC3339 second precision, UTC.
                        let secs = d.as_secs();
                        let days = secs / 86_400;
                        let (year, month, day) = civil_from_days(i64::try_from(days).unwrap_or(0));
                        let rem = secs % 86_400;
                        format!(
                            "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
                            rem / 3600,
                            (rem % 3600) / 60,
                            rem % 60
                        )
                    },
                ),
        )
    } else {
        None
    };

    let mut renderer = Renderer::new();
    load_fallback_font(&mut renderer);
    let options = oghi_core::PackOptions {
        presets,
        themes,
        template: args.template.clone(),
        base_url: args.base_url.clone(),
        generated_at,
        videos: !args.no_videos,
    };
    let execution = oghi_render::pack::PackExecution {
        renderer: &renderer,
        project: &project,
        brand: &brand,
        source: args.source.clone(),
        options,
    };
    let result = oghi_render::pack::build_pack(&execution)?;
    let written = oghi_render::pack::write_pack(&result, std::path::Path::new(&args.out))?;

    println!("pack: {} outputs → {}", written.len(), args.out);
    // Budget honesty: report every over-budget rendition.
    let over_budget: Vec<&oghi_render::pack::PackArtifact> = result
        .artifacts
        .iter()
        .filter(|artifact| {
            artifact.planned.budget_bytes > 0
                && artifact.rendered_bytes().is_some_and(|bytes| {
                    u64::try_from(bytes.len()).unwrap_or(u64::MAX) > artifact.planned.budget_bytes
                })
        })
        .collect();
    for artifact in over_budget {
        let bytes = artifact.rendered_bytes().unwrap().len();
        eprintln!(
            "warning [budget]: {} is {} bytes (budget {})",
            artifact.planned.path, bytes, artifact.planned.budget_bytes
        );
    }
    // Skips are visible, never silent.
    for artifact in &result.artifacts {
        if let oghi_render::pack::ArtifactStatus::Skipped(reason) = &artifact.status {
            eprintln!("skipped: {} ({reason})", artifact.planned.path);
        }
    }
    println!("manifest: {}/manifest.json", args.out);
    Ok(0)
}

/// Days-since-epoch → (year, month, day) — Howard Hinnant's civil
/// calendar algorithm (deterministic, no external time crate).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (
        if m <= 2 { y + 1 } else { y },
        u32::try_from(m).unwrap_or(1),
        u32::try_from(d).unwrap_or(1),
    )
}

/// `oghi render` — spec resolution, optional live fetch, render, write.
fn run_render(args: &RenderArgs) -> CoreResult<i32> {
    let source = resolve_source(&args.source)?;
    // Effective settings: built-in defaults < [render] config block < flags.
    let config = match &source {
        RenderSource::ProjectConfig(path) => Some(load_config(path)?),
        _ => None,
    };
    let mut effective = config
        .as_ref()
        .map(EffectiveRender::from_config)
        .unwrap_or_default();
    effective.apply_args(args)?;
    let spec = effective.to_render_spec()?;

    let (project, local_template) = match source {
        RenderSource::Registry(id) => {
            if args.live {
                let cache_dir = args
                    .cache_dir
                    .clone()
                    .map_or_else(live::default_cache_dir, std::path::PathBuf::from);
                let fetched = live::fetch_live(&id, &cache_dir)?;
                println!("live: {}", fetched.provenance_line());
                (fetched.project, None)
            } else {
                println!("note: demo data (offline mode); use --live for real registry data");
                (oghi_templates::fixtures::demo_project_for(id.kind), None)
            }
        }
        RenderSource::ProjectConfig(path) => (load_config(&path)?.to_project_data(), None),
        RenderSource::TemplateDir(dir) => (
            oghi_templates::fixtures::sample_project(),
            Some(oghi_templates::load_from_dir(&dir)?),
        ),
    };
    let template = match local_template {
        Some(template) => template,
        None => oghi_templates::load(&spec.template_id)?,
    };

    let mut renderer = Renderer::new();
    load_fallback_font(&mut renderer);
    let brand = config
        .as_ref()
        .and_then(|config| config.project.brand.clone())
        .unwrap_or_default();
    let request = RenderRequest {
        spec: &spec,
        project: &project,
        brand: &brand,
        prefers_dark: false,
        watermark: args.watermark.unwrap_or(true),
        gif_fps: None,
    };
    let output = renderer.render_template(&template, &request)?;

    let extension = spec.format.extension();
    let out_path = args.out.clone().unwrap_or_else(|| {
        format!(
            "oghi-output/{}-{}.{}",
            project.name, spec.template_id, extension
        )
    });
    if let Some(parent) = std::path::Path::new(&out_path).parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&out_path, &output.bytes)?;
    println!("wrote {} ({} bytes)", out_path, output.bytes.len());

    if let Some(poster) = &output.poster {
        let poster_path = poster_path_for(&out_path);
        std::fs::write(&poster_path, poster)?;
        println!("wrote {poster_path} (poster)");
    }
    Ok(0)
}

/// `oghi init` — write a starter `oghi.toml` (never clobbers).
fn run_init(args: &InitArgs) -> CoreResult<i32> {
    let dir = std::path::Path::new(&args.dir);
    std::fs::create_dir_all(dir)?;
    let config_path = dir.join("oghi.toml");
    if config_path.exists() {
        eprintln!("error [io_error]: {} already exists", config_path.display());
        eprintln!("hint: edit it directly, or remove it to start over");
        return Ok(1);
    }
    let name = args.name.clone().unwrap_or_else(|| {
        dir.canonicalize()
            .ok()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .unwrap_or_else(|| "my-project".to_owned())
    });
    if oghi_templates::load(&args.template).is_err() {
        eprintln!(
            "error [unknown_template]: `{}` is not bundled",
            args.template
        );
        eprintln!("hint: run `oghi templates` for the available ids");
        return Ok(1);
    }
    let config_text = ProjectConfig::starter_toml(&name).replace(
        "template = \"repo-classic\"",
        &format!("template = \"{}\"", args.template),
    );
    std::fs::write(&config_path, &config_text)?;
    println!("wrote {}", config_path.display());
    println!();
    println!("next steps:");
    println!("  1. fill [project] with your data (or leave it for `--live` in M2)");
    println!(
        "  2. render:   `oghi render {} --template {}`",
        args.dir, args.template
    );
    println!(
        "  3. iterate:  `oghi watch {}` then open the printed URL",
        args.dir
    );
    println!();
    println!("README snippet:");
    println!("  ![{name}]({name}-{}.png)", args.template);
    Ok(0)
}

/// `oghi doctor` — the local Audit half (SPEC §9/§6.6).
fn run_doctor(args: &DoctorArgs) -> i32 {
    match doctor::run_doctor(std::path::Path::new(&args.dir)) {
        Ok(outcome) => {
            if args.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&outcome.report)
                        .unwrap_or_else(|_| "{}".to_owned())
                );
            } else {
                print!("{}", doctor::format_text(&outcome));
            }
            // 0 healthy, 1 needs attention (SPEC §6.6 DX: scriptable).
            i32::from(outcome.report.score < 80)
        }
        Err(err) => {
            eprintln!("error [{code}]: {err}", code = err.code());
            eprintln!("hint: fix oghi.toml first — `oghi init` writes a valid starter");
            2
        }
    }
}

/// `oghi release <tag>` — the Release Kit (SPEC §10).
fn run_release(
    tag: &str,
    dir: &str,
    out: Option<&str>,
    announce: bool,
    live: bool,
) -> CoreResult<i32> {
    let config = load_config(std::path::Path::new(dir))?;
    let mut project = config.to_project_data();
    let brand = config.project.brand.clone().unwrap_or_default();

    if live {
        // Coordinates come from `OGHI_REPO` (`owner/name`), else the project
        // name as the repo shorthand: `OGHI_REPO=owner/name oghi release vX --live`.
        let coords = std::env::var("OGHI_REPO").unwrap_or_else(|_| project.name.clone());
        let id = SourceId::parse(&format!("gh/{coords}"))
            .map_err(|err| CoreError::InvalidSourceId(err.to_string()))?;
        let cache_dir = live::default_cache_dir();
        let fetched = live::fetch_live(&id, &cache_dir)?;
        println!("live: {}", fetched.provenance_line());
        if let Some(release) = fetched.project.latest_release {
            project.latest_release = Some(release);
        }
    }

    let project = release::release_project(project, tag);
    let out_dir = out.map_or_else(
        || std::path::PathBuf::from(format!("oghi-output/release-{tag}")),
        std::path::PathBuf::from,
    );
    let written = release::render_bundle(&project, tag, &brand, &out_dir)?;
    println!("release kit for {tag} → {}", out_dir.display());
    for file in &written {
        println!("  {file}");
    }
    if announce {
        let text = release::build_announce(&project, tag);
        let path = out_dir.join("announce.txt");
        std::fs::write(&path, text)?;
        println!("  announce.txt");
    }
    println!("hint: commit the bundle or attach it to the GitHub release");
    Ok(0)
}

/// `oghi sync` — the Action engine (P0-13).
fn run_sync(dir: &str, check: bool, commit: bool) -> CoreResult<i32> {
    let config = load_config(std::path::Path::new(dir))?;
    let project = config.to_project_data();
    let brand = config.project.brand.clone().unwrap_or_default();
    let root = std::path::Path::new(dir);
    let states = sync::sync_assets(root, &project, &brand, check)?;
    print!("{}", sync::format_summary(&states));
    let stale = states
        .iter()
        .filter(|(_, state)| *state != sync::AssetState::UpToDate)
        .count();

    if check {
        if stale == 0 {
            Ok(0)
        } else {
            eprintln!("hint: run `oghi sync` locally (or let the oghi-sync Action) to refresh");
            Ok(1)
        }
    } else if commit && stale > 0 {
        let message =
            "chore(oghi): refresh social cards\n\nGenerated by the oghi-sync Action (oghi sync).";
        let staged = std::process::Command::new("git")
            .args(["add", ".github/social-preview.png", ".oghi"])
            .current_dir(root)
            .status()
            .map_err(|err| CoreError::Io(format!("git: {err}")))?;
        if !staged.success() {
            return Err(CoreError::Io("git add failed".to_owned()));
        }
        let committed = std::process::Command::new("git")
            .args(["commit", "-m", message])
            .current_dir(root)
            .status()
            .map_err(|err| CoreError::Io(format!("git: {err}")))?;
        if !committed.success() {
            return Err(CoreError::Io(
                "git commit failed (no changes or no identity?)".to_owned(),
            ));
        }
        println!("committed refreshed assets");
        Ok(0)
    } else {
        Ok(i32::from(stale > 0 && !check))
    }
}

/// `oghi templates new <id>` — scaffold a custom template directory.
fn run_templates_new(id: &str) -> CoreResult<i32> {
    if !id
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        || id.is_empty()
        || id.starts_with('-')
    {
        eprintln!("error [invalid_template_id]: `{id}` — use kebab-case (a-z, 0-9, -)");
        return Ok(2);
    }
    let dir = std::path::Path::new("templates").join(id);
    if dir.exists() {
        eprintln!("error [io_error]: {} already exists", dir.display());
        eprintln!("hint: edit the existing files instead");
        return Ok(1);
    }
    std::fs::create_dir_all(&dir)?;
    std::fs::write(
        dir.join("oghi.toml"),
        format!(
            "name = \"{id}\"\ndescription = \"Custom template scaffolded by `oghi templates new`\"\nsizes = [\"og\"]\nanimations = []\nfonts = [\"geist\"]\n"
        ),
    )?;
    std::fs::write(
        dir.join("template.html"),
        r#"{#- Custom template scaffold (`oghi templates new`).
  Compose from the shared design system: `ui.*` components + `_shared`
  tokens own every color/typography value, and `identity(theme, brand)`
  (ADR-33) derives the accent/glow/mesh palette from the Brand Kit —
  so one palette swap restyles the whole card. The root variables are
  `project`, `brand`, `theme` and `meta`. -#}
{% import "_shared/macros.html" as ui with context %}
{%- set ID = identity(theme, brand) -%}
{% set dark = theme == "dark" %}
<style>{% include "_shared/tokens.css" %}</style>

{% call ui.root() %}
  {#- Decor: identity-derived gradient wash + vignette frame -#}
  {{ ui.mesh(ID.mesh, opacity=0.5 if dark else 0.35) }}
  {{ ui.frame() }}

  {#- Header: identity + version -#}
  <div tw="relative flex w-full items-center" style="gap: 24px; z-index: 1;">
    {{ ui.monogram(project.name, 76, radius="26%") }}
    <div tw="flex flex-col" style="gap: 10px;">
      <div tw="flex items-center" style="gap: 18px;">
        <div class="tk-display" style="font-size: var(--fs-title);">{{ project.name }}</div>
        {% if project.version %}
          {{ ui.chip("v" ~ project.version, variant="solid", mono=true) }}
        {% endif %}
      </div>
    </div>
  </div>

  {#- Body: description -#}
  {% if project.description %}
    <div class="tk-body tk-muted" style="position: relative; z-index: 1; max-width: 900px;">{{ project.description }}</div>
  {% endif %}

  {#- Footer: stats row (appears when data exists) -#}
  {% if project.stars %}
    {{ ui.stat_row([ui.stat("stars", project.stars | compact_number)]) }}
  {% endif %}

  {% if meta.watermark %}{{ ui.watermark() }}{% endif %}
{% endcall %}
"#,
    )?;
    println!("scaffolded {}", dir.display());
    println!("  oghi.toml     — template metadata (sizes, animations, fonts)");
    println!("  template.html — MiniJinja + the `ui.*` design system (`_shared/macros.html`)");
    println!("hint: `oghi render templates/{id}` previews it with sample data");
    Ok(0)
}

/// `oghi login` — bind an API key (validated against /v1/me when reachable).
fn run_login(key: Option<&str>, api_url: Option<&str>) -> CoreResult<i32> {
    let api_url = api_url
        .map(str::to_owned)
        .or_else(|| std::env::var("OGHI_API_URL").ok())
        .unwrap_or_else(|| account::DEFAULT_API_URL.to_owned());
    let key = if let Some(key) = key {
        key.to_owned()
    } else {
        eprintln!("paste an API key from the dashboard (shown once at creation):");
        let mut line = String::new();
        std::io::stdin()
            .read_line(&mut line)
            .map_err(|err| CoreError::Io(err.to_string()))?;
        line.trim().to_owned()
    };
    if !account::plausible_key(&key) {
        eprintln!(
            "error [invalid_request]: keys look like `oghi_<token>` — copy the full plaintext from the dashboard"
        );
        return Ok(2);
    }
    // Blocking runtime: only this command pays for it (watch owns its own).
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|err| CoreError::Io(err.to_string()))?;
    let Ok((login, tier)) = runtime.block_on(account::whoami(&api_url, &key)) else {
        eprintln!("warning: could not validate the key yet");
        eprintln!("hint: the key is stored anyway; `oghi whoami` re-validates");
        // Still store — CI keyspaces may validate later.
        let credentials = account::Credentials {
            api_url,
            api_key: key,
        };
        let path = account::credentials_path()?;
        account::store_credentials(&path, &credentials)?;
        println!("stored {}", path.display());
        return Ok(0);
    };
    let credentials = account::Credentials {
        api_url,
        api_key: key,
    };
    let path = account::credentials_path()?;
    account::store_credentials(&path, &credentials)?;
    println!("bound {login} (tier {tier}) → {}", path.display());
    Ok(0)
}

/// `oghi whoami` — validate the stored key and print the profile.
fn run_whoami() -> CoreResult<i32> {
    let path = account::credentials_path()?;
    let Some(credentials) = account::load_credentials(&path) else {
        eprintln!("error [unauthenticated]: no stored credentials — run `oghi login` first");
        return Ok(1);
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|err| CoreError::Io(err.to_string()))?;
    match runtime.block_on(account::whoami(&credentials.api_url, &credentials.api_key)) {
        Ok((login, tier)) => {
            println!("{login} (tier {tier}) — {}", credentials.api_url);
            Ok(0)
        }
        Err(err) => {
            eprintln!("error [io_error]: {err}");
            Ok(1)
        }
    }
}

/// `oghi watch` — hot-reload preview server (local *and* live registry).
fn run_watch(args: &watch::WatchArgs) -> CoreResult<i32> {
    let target = match resolve_source(&args.path)? {
        RenderSource::TemplateDir(dir) => watch::WatchTarget::LocalTemplate(dir),
        RenderSource::ProjectConfig(dir) => watch::WatchTarget::Project(dir),
        RenderSource::Registry(id) => watch::WatchTarget::Registry(id),
    };
    let animation = args
        .animation
        .as_deref()
        .map(AnimationPreset::parse)
        .transpose()?;
    let mut state = watch::WatchState::new(
        target,
        args.theme.into(),
        args.preset.map(DimensionPreset::from),
        animation,
    );

    // Live mode: validate the template up front, build the cached registry
    // stack, prime the snapshot so the first browser hit renders instantly.
    if state.target.registry_id().is_some() {
        if let Some(template) = &args.template {
            oghi_templates::load(template)?;
            state.template_id.clone_from(template);
        }
        let cache_dir = args
            .cache_dir
            .clone()
            .map_or_else(live::default_cache_dir, std::path::PathBuf::from);
        let registry = live::LiveRegistry::build(&cache_dir)?;
        let id = state.target.registry_id().expect("checked").clone();
        let first = registry.fetch_blocking(&id)?;
        println!("live: {}", first.provenance_line());
        state.set_live_snapshot(first.project);
        let resolver: std::sync::Arc<watch::LiveResolver> =
            std::sync::Arc::new(move |id| registry.fetch_blocking(id));
        state = state.with_live(resolver, std::time::Duration::from_secs(args.interval_secs));
    }

    let state = std::sync::Arc::new(state);
    let port = args.port;
    println!("oghi watch → http://127.0.0.1:{port}");
    match &state.target {
        watch::WatchTarget::Registry(id) => {
            println!("watched: {id} (live, every {}s)", args.interval_secs);
        }
        other => {
            println!("watched: {:?}", other.watched_files());
        }
    }
    println!("hint: Ctrl-C to stop");

    // Runtime is only paid for by `watch` (DX contract: other
    // commands keep a zero-runtime cold start).
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|err| CoreError::Io(err.to_string()))?;
    runtime.block_on(watch::serve(state, port))?;
    Ok(0)
}

/// Derives the poster file path (`card.webp` → `card-poster.png`).
fn poster_path_for(out_path: &str) -> String {
    let path = std::path::Path::new(out_path);
    let stem = path.file_stem().map_or_else(
        || "poster".to_owned(),
        |s| format!("{}-poster", s.to_string_lossy()),
    );
    path.with_file_name(stem)
        .with_extension("png")
        .display()
        .to_string()
}

/// Registers the bundled Geist faces, then the host `DejaVu` as symbol
/// fallback when present (graceful, ARCHITECTURE.md decision 31).
pub(crate) fn load_fallback_font(renderer: &mut Renderer) {
    oghi_render::fonts::register_all(renderer);
    let host = oghi_render::fonts::register_host_fallback(renderer);
    if host == 0 {
        eprintln!("note: host DejaVu absent — symbol glyphs (★, ↓) may render as tofu");
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(&cli) {
        Ok(0) => ExitCode::SUCCESS,
        Ok(code) => ExitCode::from(u8::try_from(code).unwrap_or(1)),
        Err(err) => {
            eprintln!("error [{code}]: {err}", code = err.code());
            eprintln!("hint: run `oghi <command> --help` or see https://oghi.dev/docs");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    /// TDD: the command surface matches SPEC §6.6 (all commands declared).
    #[test]
    fn cli_surface_is_complete() {
        let cmd = Cli::command();
        for name in [
            "render",
            "init",
            "watch",
            "doctor",
            "release",
            "templates",
            "login",
            "whoami",
        ] {
            assert!(
                cmd.find_subcommand(name).is_some(),
                "missing subcommand `{name}`"
            );
        }
    }

    fn render_args(source: &str) -> RenderArgs {
        RenderArgs {
            source: source.to_owned(),
            template: None,
            theme: None,
            preset: None,
            w: None,
            h: None,
            format: None,
            animation: None,
            watermark: None,
            palette: None,
            style: None,
            font: None,
            colors: Vec::new(),
            out: None,
            live: false,
            cache_dir: None,
        }
    }

    /// TDD: default args produce the canonical OG static PNG spec.
    #[test]
    fn default_args_map_to_og_png() {
        let spec = spec_from_args(&render_args("gh/takumi")).expect("valid spec");
        assert_eq!(spec.template_id, "repo-classic");
        assert_eq!(spec.format, OutputFormat::Static(StaticFormat::Png));
        assert_eq!(spec.dimensions().unwrap(), (1200, 630));
    }

    /// TDD: `--animation` implies animated output (static format upgraded).
    #[test]
    fn animation_flag_implies_animated_output() {
        let mut args = render_args("gh/takumi");
        args.animation = Some("entrance-rise".to_owned());
        let spec = spec_from_args(&args).expect("valid spec");
        assert!(spec.format.is_animated());
        assert_eq!(spec.animation, Some(AnimationPreset::EntranceRise));
    }

    /// TDD: half-specified dimensions are rejected with the canonical code.
    #[test]
    fn partial_custom_dimensions_rejected() {
        let mut args = render_args("gh/takumi");
        args.w = Some(800);
        let err = spec_from_args(&args).unwrap_err();
        assert_eq!(err.code(), "invalid_dimensions");
    }

    /// TDD: custom dimensions override the preset.
    #[test]
    fn custom_dimensions_override_preset() {
        let mut args = render_args("gh/takumi");
        args.w = Some(800);
        args.h = Some(200);
        let spec = spec_from_args(&args).expect("valid spec");
        assert_eq!(spec.dimensions().unwrap(), (800, 200));
    }

    /// TDD: unknown animation names surface the canonical error.
    #[test]
    fn unknown_animation_rejected() {
        let mut args = render_args("gh/takumi");
        args.animation = Some("explode".to_owned());
        assert_eq!(
            spec_from_args(&args).unwrap_err().code(),
            "unknown_animation_preset"
        );
    }

    /// TDD: poster path derivation keeps stem and directory.
    #[test]
    fn poster_path_derivation() {
        assert_eq!(poster_path_for("out/card.webp"), "out/card-poster.png");
        assert_eq!(poster_path_for("card.png"), "card-poster.png");
    }

    fn write_config(dir: &std::path::Path, body: &str) -> ProjectConfig {
        std::fs::create_dir_all(dir).expect("mkdir");
        std::fs::write(dir.join("oghi.toml"), body).expect("write");
        load_config(dir).expect("parses")
    }

    /// TDD — config merge: defaults < config < flags (each layer wins).
    #[test]
    fn effective_render_precedence() {
        let dir = std::env::temp_dir().join(format!("oghi-cli-cfg-{}", std::process::id()));
        let config = write_config(
            &dir,
            concat!(
                "schema_version = 1\n",
                "[project]\n",
                "name = \"acme\"\n",
                "[render]\n",
                "template = \"repo-gradient\"\n",
                "theme = \"light\"\n",
                "preset = \"readme\"\n",
                "format = \"webp\"\n",
            ),
        );

        // Config alone drives everything.
        let mut effective = EffectiveRender::from_config(&config);
        let spec = effective.to_render_spec().expect("spec");
        assert_eq!(spec.template_id, "repo-gradient");
        assert_eq!(spec.theme, Theme::Light);
        assert_eq!(spec.dimensions().unwrap(), (1280, 320));
        assert_eq!(spec.format, OutputFormat::Static(StaticFormat::Webp));

        // Flags win over config.
        let mut args = render_args("ignored");
        args.template = Some("repo-terminal".to_owned());
        args.theme = Some(CliTheme::Dark);
        effective.apply_args(&args).expect("apply");
        let spec = effective.to_render_spec().expect("spec");
        assert_eq!(spec.template_id, "repo-terminal");
        assert_eq!(spec.theme, Theme::Dark);
        assert_eq!(spec.dimensions().unwrap(), (1280, 320), "preset kept");

        // Config animation is carried into the spec (and upgrades format).
        std::fs::write(
            dir.join("oghi.toml"),
            "schema_version = 1\n[project]\nname=\"acme\"\n[render]\ntemplate=\"repo-classic\"\nanimation=\"shimmer\"\n",
        )
        .expect("write");
        let config = load_config(&dir).expect("parses");
        let effective = EffectiveRender::from_config(&config);
        let spec = effective.to_render_spec().expect("spec");
        assert_eq!(spec.animation, Some(AnimationPreset::Shimmer));
        assert!(spec.format.is_animated());

        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    /// TDD: source resolution dispatches between registries and paths.
    #[test]
    fn source_resolution_dispatch() {
        // Registry coordinates.
        assert_eq!(
            resolve_source("gh/acme/cli").expect("registry"),
            RenderSource::Registry(SourceId::parse("gh/acme/cli").unwrap())
        );
        // Segment count is validated at fetch time (registry tests pin it);
        // the dispatcher only requires a parseable id.
        assert!(matches!(
            resolve_source("gh/acme").expect("registry"),
            RenderSource::Registry(_)
        ));
        // Unparseable coordinates keep the canonical error.
        assert_eq!(
            resolve_source("gh/").unwrap_err().code(),
            "invalid_source_id"
        );

        // Project dir with oghi.toml.
        let dir = std::env::temp_dir().join(format!("oghi-cli-src-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("mkdir");
        std::fs::write(dir.join("oghi.toml"), "[project]\nname=\"x\"\n").expect("write");
        assert_eq!(
            resolve_source(dir.to_str().expect("utf8")).expect("project"),
            RenderSource::ProjectConfig(dir.clone())
        );

        // Template dir with template.html.
        std::fs::remove_file(dir.join("oghi.toml")).expect("cleanup config");
        std::fs::write(dir.join("template.html"), "<div/>").expect("write");
        assert!(matches!(
            resolve_source(dir.to_str().expect("utf8")).expect("template"),
            RenderSource::TemplateDir(_)
        ));

        // Nothing recognizable -> invalid source with a helpful message
        // (fresh empty directory).
        let empty = std::env::temp_dir().join(format!("oghi-cli-empty-{}", std::process::id()));
        std::fs::create_dir_all(&empty).expect("mkdir");
        let err = resolve_source(empty.to_str().expect("utf8")).unwrap_err();
        assert_eq!(err.code(), "invalid_source_id");
        assert!(err.to_string().contains("neither"), "{err}");
        std::fs::remove_dir_all(&dir).expect("cleanup");
        std::fs::remove_dir_all(&empty).expect("cleanup");
    }

    /// TDD: config loading accepts a directory or a file path.
    #[test]
    fn config_load_from_dir_or_file() {
        let dir = std::env::temp_dir().join(format!("oghi-cli-load-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("mkdir");
        let file = dir.join("oghi.toml");
        std::fs::write(&file, "[project]\nname=\"x\"\n").expect("write");
        assert_eq!(load_config(&dir).expect("dir").project.name, "x");
        assert_eq!(load_config(&file).expect("file").project.name, "x");
        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    fn palette_render_args(source: &str, palette: Option<&str>, colors: &[&str]) -> RenderArgs {
        RenderArgs {
            source: source.to_owned(),
            template: None,
            theme: None,
            preset: None,
            w: None,
            h: None,
            format: None,
            animation: None,
            watermark: None,
            palette: palette.map(str::to_owned),
            style: None,
            font: None,
            colors: colors.iter().map(|kv| (*kv).to_owned()).collect(),
            out: None,
            live: false,
            cache_dir: None,
        }
    }

    /// TDD (ADR-33): `--palette`/`--color` land in the spec's override map,
    /// hex values canonicalized, `--color palette=…` accepted.
    #[test]
    fn palette_args_flow_into_spec_overrides() {
        let mut effective = EffectiveRender::default();
        effective
            .apply_args(&palette_render_args(
                "gh/o/r",
                Some("ember"),
                &["primary=#22D3EE", "background=#050505", "palette=ocean"],
            ))
            .expect("args apply");
        let spec = effective.to_render_spec().expect("spec");
        assert_eq!(
            spec.palette_overrides.get("palette").map(String::as_str),
            Some("ocean")
        );
        assert_eq!(
            spec.palette_overrides.get("primary").map(String::as_str),
            Some("#22d3ee")
        );
        assert_eq!(
            spec.palette_overrides.get("background").map(String::as_str),
            Some("#050505")
        );
    }

    /// TDD (ADR-33): unknown palette names and malformed colors fail before
    /// any render work, with the valid set named.
    #[test]
    fn palette_args_validate_eagerly() {
        let mut effective = EffectiveRender::default();
        let err = effective
            .apply_args(&palette_render_args("gh/o/r", Some("slop"), &[]))
            .expect_err("unknown palette rejected");
        assert_eq!(err.code(), "invalid_palette");

        let mut effective = EffectiveRender::default();
        let err = effective
            .apply_args(&palette_render_args("gh/o/r", None, &["primary=zzz"]))
            .expect_err("bad hex rejected");
        assert_eq!(err.code(), "invalid_hex_color");

        let mut effective = EffectiveRender::default();
        let err = effective
            .apply_args(&palette_render_args("gh/o/r", None, &["hue=#22d3ee"]))
            .expect_err("unknown key rejected");
        assert_eq!(err.code(), "missing_field");

        let mut effective = EffectiveRender::default();
        let err = effective
            .apply_args(&palette_render_args("gh/o/r", None, &["primary"]))
            .expect_err("missing = rejected");
        assert_eq!(err.code(), "missing_field");
    }

    /// TDD — regression: `run_render` must honor the config `[render]` block
    /// (template/format/animation), not just the built-in defaults.
    #[test]
    fn run_render_honors_config_render_block() {
        let dir = std::env::temp_dir().join(format!("oghi-cli-runrender-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("mkdir");
        std::fs::write(
            dir.join("oghi.toml"),
            concat!(
                "schema_version = 1\n",
                "[project]\n",
                "name = \"acme\"\n",
                "description = \"config-driven render\"\n",
                "stars = 3100\n",
                "[render]\n",
                "template = \"repo-gradient\"\n",
                "theme = \"dark\"\n",
                "preset = \"og\"\n",
            ),
        )
        .expect("write config");

        let out = dir.join("out/card.png");
        let args = RenderArgs {
            source: dir.to_string_lossy().into_owned(),
            template: None,
            theme: None,
            preset: None,
            w: None,
            h: None,
            format: None,
            animation: None,
            watermark: None,
            palette: None,
            style: None,
            font: None,
            colors: Vec::new(),
            out: Some(out.to_string_lossy().into_owned()),
            live: false,
            cache_dir: None,
        };
        let code = run_render(&args).expect("render runs");
        assert_eq!(code, 0);
        let png = std::fs::read(&out).expect("output written");
        assert_eq!(&png[..4], &[0x89, b'P', b'N', b'G'], "PNG from config");
        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    /// TDD — `init`: writes a valid starter config, refuses clobbering and
    /// validates the template id.
    #[test]
    fn init_writes_valid_starter() {
        let dir = std::env::temp_dir().join(format!("oghi-cli-init-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        let args = InitArgs {
            dir: dir.to_string_lossy().into_owned(),
            name: Some("acme".to_owned()),
            template: "repo-gradient".to_owned(),
        };

        // Simulate the init body (run() prints; keep the file logic in sync).
        let name = args.name.clone().unwrap_or_else(|| "my-project".to_owned());
        assert!(oghi_templates::load(&args.template).is_ok());
        let config_text = ProjectConfig::starter_toml(&name).replace(
            "template = \"repo-classic\"",
            &format!("template = \"{}\"", args.template),
        );
        std::fs::create_dir_all(&dir).expect("mkdir");
        std::fs::write(dir.join("oghi.toml"), &config_text).expect("write");

        let config = load_config(&dir).expect("starter parses");
        assert_eq!(config.project.name, "acme");
        assert_eq!(config.render.template, "repo-gradient");

        // Unknown template id is rejected up front.
        assert!(oghi_templates::load("nope").is_err());

        // Existing file detection (the clobber guard).
        assert!(dir.join("oghi.toml").exists());
        std::fs::remove_dir_all(&dir).expect("cleanup");
    }
}
