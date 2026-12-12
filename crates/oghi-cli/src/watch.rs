//! `oghi watch` — local hot-reload preview server (SPEC §6.6).
//!
//! Serves a single page on `127.0.0.1:<port>` that re-renders on change:
//!
//! ```text
//! GET /            → preview page (img + poller script)
//! GET /gen         → current generation counter (text)
//! GET /preview.png → fresh render (HTTP 500 with the message on failure)
//! ```
//!
//! Two watch modes:
//! - **local** (template folder / project dir): a background thread polls
//!   the watched files' mtimes every 400 ms and bumps the generation —
//!   deliberately no filesystem-event dependency: polling is portable,
//!   has zero cold-start cost and is plenty for a single-template loop.
//! - **live** (M2, `oghi watch gh/owner/repo`): the poller re-serves the
//!   registry through the cached [`crate::live::LiveRegistry`] stack on a
//!   slower interval and bumps the generation when the merged data
//!   actually changed — the local live URL of SPEC §13's M2 exit test.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::http::header;
use axum::response::IntoResponse;
use axum::routing::get;
use clap::Parser;
use oghi_core::{
    AnimationPreset, BrandKit, CoreError, DimensionPreset, ProjectConfig, ProjectData, RenderSpec,
    Result, Theme,
};
use oghi_render::RenderRequest;

use crate::{CliPreset, CliTheme, live};

/// Arguments of `oghi watch`.
#[derive(Debug, Clone, Parser)]
pub struct WatchArgs {
    /// Template directory (`template.html`), project dir (`oghi.toml`), or
    /// registry coordinates (`gh/owner/repo` — live preview).
    pub path: String,

    /// Local port for the preview server.
    #[arg(long, default_value_t = 7403)]
    pub port: u16,

    /// Color scheme for the preview.
    #[arg(long, value_enum, default_value_t = CliTheme::Dark)]
    pub theme: CliTheme,

    /// Dimensions preset (defaults to OG).
    #[arg(long, value_enum)]
    pub preset: Option<CliPreset>,

    /// Animation preset to preview (`None` = static render).
    #[arg(long)]
    pub animation: Option<String>,

    /// Template id for registry targets (default `repo-classic`).
    #[arg(long)]
    pub template: Option<String>,

    /// Live-refresh interval in seconds (registry targets only).
    #[arg(long, default_value_t = 30)]
    pub interval_secs: u64,

    /// `ETag` cache directory (registry targets only).
    #[arg(long)]
    pub cache_dir: Option<String>,
}

/// How often the watcher polls file mtimes (local targets).
pub const POLL_INTERVAL: Duration = Duration::from_millis(400);

/// What the preview server renders.
#[derive(Debug, Clone)]
pub enum WatchTarget {
    /// A template folder on disk (`template.html` + `oghi.toml`) — the
    /// template-author loop; sample data stands in for registry data.
    LocalTemplate(PathBuf),
    /// A project directory whose `oghi.toml` carries static data; the
    /// template comes from the embedded gallery (id from `[render]`).
    Project(PathBuf),
    /// A registry id (`gh/owner/repo`) — the M2 live URL: data is re-served
    /// through the cached registry stack every `live_interval`.
    Registry(oghi_core::SourceId),
}

impl WatchTarget {
    /// Files whose modification bumps the generation counter (local modes).
    #[must_use]
    pub fn watched_files(&self) -> Vec<PathBuf> {
        match self {
            Self::LocalTemplate(dir) => {
                vec![dir.join("template.html"), dir.join("oghi.toml")]
            }
            Self::Project(dir) => vec![dir.join("oghi.toml")],
            Self::Registry(_) => Vec::new(),
        }
    }

    /// The registry id when this target is live.
    #[must_use]
    pub fn registry_id(&self) -> Option<&oghi_core::SourceId> {
        match self {
            Self::Registry(id) => Some(id),
            _ => None,
        }
    }
}

/// Resolves a source id to fresh merged data. The indirection keeps the
/// watch server testable: production wires [`live::LiveRegistry`], tests
/// wire in-memory services.
pub type LiveResolver = dyn Fn(&oghi_core::SourceId) -> Result<live::LiveFetch> + Send + Sync;

/// Shared server state: what to render and the current generation.
pub struct WatchState {
    /// What to render.
    pub target: WatchTarget,
    /// Color scheme for the preview.
    pub theme: Theme,
    /// Dimensions preset (defaults to the template/config's OG).
    pub preset: Option<DimensionPreset>,
    /// Animation preset forced onto the preview (`None` = static).
    pub animation: Option<AnimationPreset>,
    /// Template id for registry targets (default `repo-classic`).
    pub template_id: String,
    /// Watermark badge in the preview (off by default: authors preview).
    pub watermark: bool,
    /// Bumped by the watcher on every observed change (file or data).
    pub generation: AtomicU64,
    /// Live resolver + refresh cadence (registry targets only). Opaque to
    /// `Debug`: resolvers are closures.
    pub live: Option<(Arc<LiveResolver>, Duration)>,
    /// Last successfully served live data (the preview renders this).
    pub live_snapshot: std::sync::RwLock<Option<ProjectData>>,
}

impl std::fmt::Debug for WatchState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WatchState")
            .field("target", &self.target)
            .field("theme", &self.theme)
            .field("preset", &self.preset)
            .field("animation", &self.animation)
            .field("template_id", &self.template_id)
            .field("watermark", &self.watermark)
            .field("generation", &self.generation.load(Ordering::Relaxed))
            .field("live", &self.live.is_some())
            .field(
                "live_snapshot",
                &self.live_snapshot.read().expect("snapshot lock").is_some(),
            )
            .finish()
    }
}

impl WatchState {
    /// Builds the state for a target (local modes; see [`with_live`]).
    #[must_use]
    pub fn new(
        target: WatchTarget,
        theme: Theme,
        preset: Option<DimensionPreset>,
        animation: Option<AnimationPreset>,
    ) -> Self {
        Self {
            target,
            theme,
            preset,
            animation,
            template_id: "repo-classic".to_owned(),
            watermark: false,
            generation: AtomicU64::new(0),
            live: None,
            live_snapshot: std::sync::RwLock::new(None),
        }
    }

    /// Attaches the live resolver and its refresh interval (registry mode).
    #[must_use]
    pub fn with_live(mut self, resolver: Arc<LiveResolver>, interval: Duration) -> Self {
        self.live = Some((resolver, interval));
        self
    }

    /// Seeds the live snapshot (primed before the server accepts requests
    /// so the first browser hit renders immediately).
    pub fn set_live_snapshot(&self, project: ProjectData) {
        *self.live_snapshot.write().expect("snapshot lock") = Some(project);
    }

    /// Renders one preview PNG (fresh every call — ~20 ms, no cache needed).
    ///
    /// # Errors
    /// Config/template/render failures surface with their canonical codes;
    /// live mode errors when the snapshot has not been primed yet.
    pub fn render_png(&self) -> Result<Vec<u8>> {
        let (spec, project, template) = self.assemble()?;
        let mut renderer = oghi_render::Renderer::new();
        load_fallback_font(&mut renderer);
        let request = RenderRequest {
            spec: &spec,
            project: &project,
            brand: &BrandKit::default(),
            prefers_dark: self.theme.resolve(false) == oghi_core::ResolvedTheme::Dark,
            watermark: self.watermark,
            gif_fps: None,
        };
        let output = renderer.render_template(&template, &request)?;
        Ok(output.bytes)
    }

    fn assemble(&self) -> Result<(RenderSpec, ProjectData, oghi_templates::Template)> {
        match &self.target {
            WatchTarget::LocalTemplate(dir) => {
                let template = oghi_templates::load_from_dir(dir)?;
                let project = oghi_templates::fixtures::sample_project();
                let spec = RenderSpec {
                    template_id: template.id.clone(),
                    theme: self.theme,
                    preset: self.preset,
                    animation: self.animation,
                    ..RenderSpec::default()
                };
                Ok((spec, project, template))
            }
            WatchTarget::Project(dir) => {
                let raw = std::fs::read_to_string(dir.join("oghi.toml"))
                    .map_err(|err| CoreError::Io(err.to_string()))?;
                let config = ProjectConfig::from_toml_str(&raw)?;
                let template = oghi_templates::load(&config.render.template)?;
                let mut spec = RenderSpec {
                    template_id: config.render.template.clone(),
                    theme: self.theme,
                    preset: self.preset.or(config.render.preset),
                    animation: self.animation,
                    ..RenderSpec::default()
                };
                if spec.animation.is_none() {
                    // Honor the config's animation unless overridden by flags.
                    spec.animation = config
                        .render
                        .animation
                        .as_deref()
                        .map(AnimationPreset::parse)
                        .transpose()?;
                }
                spec.validate()?;
                Ok((spec, config.to_project_data(), template))
            }
            WatchTarget::Registry(_) => {
                let project = self
                    .live_snapshot
                    .read()
                    .expect("snapshot lock")
                    .clone()
                    .ok_or_else(|| {
                        CoreError::RenderFailure(
                            "live preview still warming up — first refresh pending".to_owned(),
                        )
                    })?;
                let template = oghi_templates::load(&self.template_id)?;
                let spec = RenderSpec {
                    template_id: self.template_id.clone(),
                    theme: self.theme,
                    preset: self.preset,
                    animation: self.animation,
                    ..RenderSpec::default()
                };
                spec.validate()?;
                Ok((spec, project, template))
            }
        }
    }

    /// One live-refresh pass: re-serve the registry, bump the generation
    /// only when the merged data actually changed (no repaint churn).
    pub fn poll_live_once(&self) {
        let Some((resolver, _)) = &self.live else {
            return;
        };
        let Some(id) = self.target.registry_id() else {
            return;
        };
        match resolver(id) {
            Ok(fetch) => {
                let mut snapshot = self.live_snapshot.write().expect("snapshot lock");
                if snapshot.as_ref() != Some(&fetch.project) {
                    *snapshot = Some(fetch.project);
                    self.generation.fetch_add(1, Ordering::Relaxed);
                }
            }
            Err(err) => {
                // Keep serving the last snapshot (SPEC §14 stale policy).
                eprintln!("watch: live refresh failed: {err}");
            }
        }
    }
}

/// mtime snapshot of the watched files; `None` marks a missing file so a
/// newly created file also counts as a change.
#[must_use]
pub fn mtime_snapshot(files: &[PathBuf]) -> Vec<Option<(u64, u64)>> {
    files
        .iter()
        .map(|path| {
            std::fs::metadata(path).ok().and_then(|meta| {
                let systime = meta.modified().ok()?;
                Some((
                    systime
                        .duration_since(std::time::UNIX_EPOCH)
                        .map_or(0, |d| d.as_secs()),
                    systime
                        .duration_since(std::time::UNIX_EPOCH)
                        .map_or(0, |d| d.subsec_nanos().into()),
                ))
            })
        })
        .collect()
}

/// One watcher pass: bumps the generation when any watched file changed.
pub fn poll_once(state: &WatchState, last: &mut Vec<Option<(u64, u64)>>) {
    let files = state.target.watched_files();
    let now = mtime_snapshot(&files);
    if *last != now {
        *last = now;
        state.generation.fetch_add(1, Ordering::Relaxed);
    }
}

/// Spawns the watcher thread: mtime polling for local targets, live data
/// polling for registry targets.
pub fn spawn_watcher(state: Arc<WatchState>) {
    std::thread::spawn(move || {
        let mut last = mtime_snapshot(&state.target.watched_files());
        loop {
            let interval = state
                .live
                .as_ref()
                .map_or(POLL_INTERVAL, |(_, interval)| *interval);
            std::thread::sleep(interval);
            if state.live.is_some() {
                state.poll_live_once();
            } else {
                poll_once(&state, &mut last);
            }
        }
    });
}

/// The preview page: image + generation poller.
#[must_use]
pub fn page_html() -> String {
    r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<title>oghi watch</title>
<style>
  :root { color-scheme: dark; }
  body { margin: 0; min-height: 100vh; display: grid; place-items: center;
         background: #0d1117; color: #e6edf3;
         font-family: ui-sans-serif, system-ui, sans-serif; }
  main { display: flex; flex-direction: column; align-items: center; gap: 14px; padding: 28px; }
  img { max-width: 96vw; max-height: 82vh; border-radius: 8px;
        box-shadow: 0 24px 80px rgba(0, 0, 0, 0.55); }
  pre { display: none; max-width: 80vw; white-space: pre-wrap; color: #ff7b72;
        background: #161b22; padding: 16px 20px; border-radius: 8px; font-size: 14px; }
  span { opacity: 0.55; font-size: 13px; }
</style>
</head>
<body>
<main>
  <img id="preview" alt="preview">
  <pre id="error"></pre>
  <span>oghi watch — save any watched file to re-render</span>
</main>
<script>
  const img = document.getElementById("preview");
  const err = document.getElementById("error");
  let gen = "-1";
  async function tick() {
    try {
      const res = await fetch("/gen");
      const current = await res.text();
      if (current !== gen) {
        gen = current;
        const render = await fetch("/preview.png");
        if (!render.ok) {
          err.textContent = await render.text();
          err.style.display = "block";
          img.style.display = "none";
        } else {
          img.src = URL.createObjectURL(await render.blob());
          img.style.display = "block";
          err.style.display = "none";
        }
      }
    } catch (_) { /* server restarting */ }
  }
  setInterval(tick, 400);
  tick();
</script>
</body>
</html>
"#
    .to_owned()
}

/// GET / — the preview page.
async fn index() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
        page_html(),
    )
}

/// GET /gen — current generation counter.
async fn generation(State(state): State<Arc<WatchState>>) -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
        state.generation.load(Ordering::Relaxed).to_string(),
    )
}

/// GET /preview.png — fresh render; 500 with the error message on failure
/// so the page surfaces template mistakes immediately.
async fn preview(State(state): State<Arc<WatchState>>) -> impl IntoResponse {
    match state.render_png() {
        Ok(bytes) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "image/png"),
                (header::CACHE_CONTROL, "no-store"),
            ],
            bytes,
        )
            .into_response(),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            [
                (header::CONTENT_TYPE, "text/plain; charset=utf-8"),
                (header::CACHE_CONTROL, "no-store"),
            ],
            format!("{err}\nhint: fix the template or config and save to re-render"),
        )
            .into_response(),
    }
}

/// Builds the axum router (public for testing via tower oneshot).
pub fn router(state: Arc<WatchState>) -> Router {
    Router::new()
        .route("/", get(index))
        .route("/gen", get(generation))
        .route("/preview.png", get(preview))
        .with_state(state)
}

/// Binds `127.0.0.1:<port>` and serves until the process is interrupted.
///
/// # Errors
/// Propagates bind/serve I/O failures.
pub async fn serve(state: Arc<WatchState>, port: u16) -> Result<()> {
    spawn_watcher(state.clone());
    let router = router(state);
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .map_err(|err| CoreError::Io(format!("bind {addr}: {err}")))?;
    axum::serve(listener, router)
        .await
        .map_err(|err| CoreError::Io(format!("serve: {err}")))
}

/// Registers the bundled Geist faces + host symbol fallback (same policy as
/// the CLI, ARCHITECTURE.md decision 31).
fn load_fallback_font(renderer: &mut oghi_render::Renderer) {
    oghi_render::fonts::register_all(renderer);
    oghi_render::fonts::register_host_fallback(renderer);
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use pretty_assertions::assert_eq;
    use tower::ServiceExt;

    fn test_state(target: WatchTarget) -> Arc<WatchState> {
        Arc::new(WatchState::new(
            target,
            Theme::Dark,
            Some(DimensionPreset::Og),
            None,
        ))
    }

    fn temp_template_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("oghi-watch-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("mkdir");
        std::fs::write(
            dir.join("template.html"),
            "<div tw=\"w-full h-full\" style=\"background-color:#0d1117;color:#e6edf3\">{{ project.name }}</div>",
        )
        .expect("write html");
        std::fs::write(
            dir.join("oghi.toml"),
            "name = \"Local\"\ndescription = \"watch test\"\n",
        )
        .expect("write meta");
        dir
    }

    /// TDD: the preview renders a real PNG from a local template folder.
    #[test]
    fn renders_local_template_png() {
        let dir = temp_template_dir("png");
        let state = test_state(WatchTarget::LocalTemplate(dir.clone()));
        let png = state.render_png().expect("renders");
        assert_eq!(&png[..4], &[0x89, b'P', b'N', b'G'], "PNG magic");
        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    /// TDD: generation bumps exactly once when a watched file changes.
    #[test]
    fn watcher_bumps_generation_on_change() {
        let dir = temp_template_dir("gen");
        let state = test_state(WatchTarget::LocalTemplate(dir.clone()));
        let mut last = mtime_snapshot(&state.target.watched_files());

        // No change -> no bump.
        poll_once(&state, &mut last);
        assert_eq!(state.generation.load(Ordering::Relaxed), 0);

        // Touch template.html (rewrite content so the mtime moves).
        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(dir.join("template.html"), "<div>updated</div>").expect("touch");
        poll_once(&state, &mut last);
        assert_eq!(state.generation.load(Ordering::Relaxed), 1);

        // Unchanged again -> still 1.
        poll_once(&state, &mut last);
        assert_eq!(state.generation.load(Ordering::Relaxed), 1);
        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    /// TDD: the poller notices a file that appears later (None -> Some).
    #[test]
    fn watcher_notices_created_file() {
        let dir = temp_template_dir("create");
        std::fs::remove_file(dir.join("oghi.toml")).expect("remove meta");
        let state = test_state(WatchTarget::LocalTemplate(dir.clone()));
        let mut last = mtime_snapshot(&state.target.watched_files());

        std::fs::write(dir.join("oghi.toml"), "name = \"x\"\n").expect("create meta");
        poll_once(&state, &mut last);
        assert_eq!(state.generation.load(Ordering::Relaxed), 1);
        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    /// TDD: the preview page carries the poller and the image element.
    #[test]
    fn page_has_poller_and_image() {
        let html = page_html();
        assert!(html.contains("id=\"preview\""));
        assert!(html.contains("/gen"));
        assert!(html.contains("/preview.png"));
        assert!(html.contains("setInterval"));
    }

    /// TDD: routes respond — page HTML, generation text, preview PNG bytes.
    #[tokio::test]
    async fn routes_serve_page_gen_and_preview() {
        let dir = temp_template_dir("routes");
        let state = test_state(WatchTarget::LocalTemplate(dir.clone()));

        let page = router(state.clone())
            .oneshot(Request::get("/").body(Body::empty()).unwrap())
            .await
            .expect("response");
        assert_eq!(page.status(), StatusCode::OK);

        let generation = router(state.clone())
            .oneshot(Request::get("/gen").body(Body::empty()).unwrap())
            .await
            .expect("response");
        assert_eq!(generation.status(), StatusCode::OK);

        let png = router(state)
            .oneshot(Request::get("/preview.png").body(Body::empty()).unwrap())
            .await
            .expect("response");
        assert_eq!(png.status(), StatusCode::OK);
        assert_eq!(
            png.headers()
                .get(header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok()),
            Some("image/png")
        );
        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    /// TDD: a broken template surfaces as HTTP 500 with the message.
    #[tokio::test]
    async fn broken_template_yields_500_with_message() {
        let dir = temp_template_dir("broken");
        std::fs::write(
            dir.join("template.html"),
            "<div>{{ project.nope | bogus }}</div>",
        )
        .expect("write broken html");
        let state = test_state(WatchTarget::LocalTemplate(dir.clone()));

        let response = router(state)
            .oneshot(Request::get("/preview.png").body(Body::empty()).unwrap())
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
        let body = axum::body::to_bytes(response.into_body(), 4096)
            .await
            .expect("body");
        assert!(!body.is_empty(), "error message surfaced");
        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    /// TDD: project mode renders from oghi.toml static data (gallery
    /// template), honoring the config animation.
    #[test]
    fn project_mode_renders_from_config() {
        let dir = std::env::temp_dir().join(format!("oghi-watch-proj-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("mkdir");
        std::fs::write(
            dir.join("oghi.toml"),
            concat!(
                "schema_version = 1\n",
                "[project]\n",
                "name = \"acme\"\n",
                "description = \"watch project mode\"\n",
                "stars = 42\n",
                "[render]\n",
                "template = \"repo-classic\"\n",
                "theme = \"dark\"\n",
            ),
        )
        .expect("write config");

        let state = test_state(WatchTarget::Project(dir.clone()));
        let png = state.render_png().expect("renders");
        assert_eq!(&png[..4], &[0x89, b'P', b'N', b'G'], "PNG magic");
        std::fs::remove_dir_all(&dir).expect("cleanup");
    }

    /// Live-mode harness: registry target over a mutable shared payload
    /// (offline: the resolver closure stands in for the live stack).
    fn live_test_state(data: Arc<std::sync::RwLock<ProjectData>>) -> Arc<WatchState> {
        let id = oghi_core::SourceId::parse("gh/acme/takumi").expect("id");
        let resolver: Arc<LiveResolver> = Arc::new(move |_| {
            Ok(live::LiveFetch {
                project: data.read().expect("data lock").clone(),
                provenance: vec!["repo: test".to_owned()],
            })
        });
        Arc::new(
            WatchState::new(
                WatchTarget::Registry(id),
                Theme::Dark,
                Some(DimensionPreset::Og),
                None,
            )
            .with_live(resolver, Duration::from_secs(30)),
        )
    }

    /// TDD — M2 live URL: the poller bumps the generation exactly when the
    /// merged registry data changes, and the preview renders the snapshot.
    #[test]
    fn live_watch_bumps_generation_on_data_change() {
        let data = Arc::new(std::sync::RwLock::new(ProjectData::new("takumi")));
        let state = live_test_state(Arc::clone(&data));

        // First poll: snapshot appears (a change), generation bumps once.
        state.poll_live_once();
        assert_eq!(state.generation.load(Ordering::Relaxed), 1);

        // Unchanged data: no repaint churn.
        state.poll_live_once();
        assert_eq!(state.generation.load(Ordering::Relaxed), 1);

        // Upstream changed: bump.
        data.write().expect("data lock").stars = Some(4242);
        state.poll_live_once();
        assert_eq!(state.generation.load(Ordering::Relaxed), 2);

        // The preview renders the fresh snapshot through the gallery
        // template (no file watching involved).
        let png = state.render_png().expect("renders");
        assert_eq!(&png[..4], &[0x89, b'P', b'N', b'G'], "PNG magic");
    }

    /// TDD — M2 live URL: an unprimed snapshot surfaces a clear error
    /// instead of rendering demo data silently.
    #[test]
    fn unprimed_live_snapshot_errors() {
        let data = Arc::new(std::sync::RwLock::new(ProjectData::new("takumi")));
        let state = live_test_state(data);
        let err = state.render_png().unwrap_err();
        assert!(err.to_string().contains("warming up"), "{err}");
    }

    /// TDD: a failing live resolver keeps the last snapshot served (SPEC
    /// §14) and does not bump the generation.
    #[test]
    fn failing_resolver_keeps_last_snapshot() {
        let id = oghi_core::SourceId::parse("gh/acme/takumi").expect("id");
        let mut state = WatchState::new(
            WatchTarget::Registry(id),
            Theme::Dark,
            Some(DimensionPreset::Og),
            None,
        );
        state.set_live_snapshot(ProjectData::new("snapshot"));
        let failing: Arc<LiveResolver> =
            Arc::new(|_| Err(CoreError::RenderFailure("registry down".to_owned())));
        state.live = Some((failing, Duration::from_secs(30)));

        state.poll_live_once();
        let snapshot = state.live_snapshot.read().expect("snapshot lock");
        assert_eq!(snapshot.as_ref().expect("kept").name, "snapshot");
        assert_eq!(state.generation.load(Ordering::Relaxed), 0);
    }
}
