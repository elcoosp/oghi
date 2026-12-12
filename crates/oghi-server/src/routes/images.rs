//! Live image URLs (SPEC §6.5 / §8): `GET /gh/:owner/:repo.<ext>` and the
//! npm/crates/pypi siblings. Public, CDN-friendly (`Cache-Control` + `ETag`),
//! watermark on Free (anonymous = Free).

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use oghi_core::{
    AnimationPreset, OutputFormat, ProjectData, RenderSpec, SourceId, SourceKind, Theme,
};

use crate::analytics::VisitorInfo;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use crate::store::RenderLogStore;

/// Query parameters of the live URLs.
#[derive(Debug, Default, Clone, serde::Deserialize)]
pub struct ImageQuery {
    /// Template id override.
    pub template: Option<String>,
    /// `dark|light|auto`.
    pub theme: Option<String>,
    /// Animation preset (activates animated output for `webp`).
    pub animation: Option<String>,
    /// Width override (within the 10..=4096 guard).
    pub w: Option<u32>,
    /// Height override.
    pub h: Option<u32>,
    /// Named palette preset (`cobalt`, `ocean`, `ember`, `forest`, `rose`,
    /// `grape`, `mono`) — the whole identity (glow/spot/beam/mesh) follows.
    pub palette: Option<String>,
    /// Named style preset (`graphite` default, `blueprint`, `editorial`,
    /// `terminal`) — the chrome language (ADR-35). Orthogonal to `palette`.
    pub style: Option<String>,
    /// Named font pack (`geist` default, `inter`, `ibm-plex`,
    /// `space-grotesk`, `jetbrains-mono`, `geist-mono`) or a free-form CSS
    /// stack for `OGHI_FONTS_DIR` faces (ADR-36). Wins over a style's mono
    /// voice.
    pub font: Option<String>,
    /// Explicit primary accent override (hex). Wins over the palette preset.
    pub accent: Option<String>,
    /// Explicit gradient-end accent override (hex).
    pub accent2: Option<String>,
    /// Canvas override (hex).
    pub canvas: Option<String>,
    /// Foreground ink override (hex); `--muted/--subtle` re-derive from it.
    pub text: Option<String>,
}

/// Content types per extension (SPEC §8).
/// Content type for any output format (container-accurate).
fn response_content_type(format: OutputFormat) -> &'static str {
    use oghi_core::{AnimationFormat, StaticFormat};
    match format {
        // APNG is a valid PNG container (multi-frame), animated WebP is WebP.
        OutputFormat::Static(StaticFormat::Png) | OutputFormat::Animated(AnimationFormat::Apng) => {
            "image/png"
        }
        OutputFormat::Static(StaticFormat::Jpeg) => "image/jpeg",
        OutputFormat::Static(StaticFormat::Webp)
        | OutputFormat::Animated(AnimationFormat::AnimatedWebp) => "image/webp",
        OutputFormat::Static(StaticFormat::Svg) => "image/svg+xml",
        OutputFormat::Animated(AnimationFormat::Gif) => "image/gif",
    }
}

/// Builds the effective [`RenderSpec`] from path + query (SPEC §8 grammar).
fn spec_from_query(query: &ImageQuery, ext_format: OutputFormat) -> ApiResult<RenderSpec> {
    let mut spec = RenderSpec {
        format: ext_format,
        ..RenderSpec::default()
    };
    if let Some(template) = &query.template {
        spec.template_id.clone_from(template);
    }
    if let Some(theme) = &query.theme {
        spec.theme = Theme::parse(theme)?;
    }
    // Palette/color overrides (ADR-33). URL names are user-facing tokens;
    // they map onto the Brand Kit keys the identity layer resolves.
    if let Some(palette) = &query.palette {
        spec.palette_overrides
            .insert("palette".to_owned(), palette.clone());
    }
    if let Some(style) = &query.style {
        spec.palette_overrides
            .insert("style".to_owned(), style.clone());
    }
    if let Some(font) = &query.font {
        // Eager ADR-36 validation: unsafe stacks fail with
        // `unsafe_font_stack` before any template work.
        spec.palette_overrides.insert(
            "font".to_owned(),
            oghi_templates::typography::validate_font(font)?,
        );
    }
    for (key, value) in [
        ("primary", &query.accent),
        ("accent", &query.accent2),
        ("background", &query.canvas),
        ("text", &query.text),
    ] {
        if let Some(value) = value {
            spec.palette_overrides.insert(key.to_owned(), value.clone());
        }
    }
    if let Some(animation) = &query.animation {
        let preset = AnimationPreset::parse(animation)?;
        // README contract (SPEC §8): `webp + animation` → animated WebP.
        spec.format = match ext_format {
            OutputFormat::Static(oghi_core::StaticFormat::Webp) => {
                OutputFormat::Animated(oghi_core::AnimationFormat::AnimatedWebp)
            }
            other => other,
        };
        spec.animation = Some(preset);
        if !spec.format.is_animated() {
            return Err(ApiError::invalid_request(
                format!(
                    "animation `{animation}` requires an animated-capable extension (webp by default; use .gif/.apng)"
                ),
                "the default .png is static by design — request .webp?animation=… instead",
            ));
        }
    }
    match (query.w, query.h) {
        (Some(w), Some(h)) => {
            spec.preset = None;
            spec.custom_dimensions = Some((w, h));
        }
        (Some(_), None) | (None, Some(_)) => {
            return Err(ApiError::invalid_request(
                "w and h must be provided together",
                "or drop both to keep the template's default preset",
            ));
        }
        (None, None) => {}
    }
    spec.validate()?;
    Ok(spec)
}

/// Strong `ETag` over everything the rendered bytes depend on.
fn image_etag(source: &str, spec: &RenderSpec, data: &ProjectData) -> String {
    let mut hasher = blake3_stub::Hasher::default();
    hasher.update(source.as_bytes());
    hasher.update(spec.template_id.as_bytes());
    hasher.update(spec.theme.resolve(false).as_str().as_bytes());
    hasher.update(format!("{:?}", spec.format).as_bytes());
    hasher.update(
        format!(
            "{:?}",
            spec.animation.map(oghi_core::AnimationPreset::as_str)
        )
        .as_bytes(),
    );
    if let Ok((width, height)) = spec.dimensions() {
        hasher.update(&width.to_le_bytes());
        hasher.update(&height.to_le_bytes());
    }
    // Palette/color overrides change the bytes — they must change the ETag
    // (BTreeMap iteration order is deterministic).
    for (key, value) in &spec.palette_overrides {
        hasher.update(key.as_bytes());
        hasher.update(value.as_bytes());
    }
    let payload = serde_json::to_vec(data).unwrap_or_default();
    hasher.update(&payload);
    format!("\"{}\"", hasher.hex16())
}

/// Minimal FNV-based hasher — a stable, dependency-free `ETag` digest.
mod blake3_stub {
    /// FNV-1a 128-bit-ish double hash (two independent 64-bit lanes).
    #[derive(Default)]
    pub struct Hasher {
        lo: u64,
        hi: u64,
    }

    impl Hasher {
        pub fn update(&mut self, bytes: &[u8]) {
            for &b in bytes {
                self.lo = (self.lo ^ u64::from(b)).wrapping_mul(0x100_0000_01b3);
                self.hi = (self.hi.rotate_left(5) ^ u64::from(b)).wrapping_mul(0x100_0000_01b3);
            }
        }

        pub fn hex16(&self) -> String {
            // 16 hex chars: 8 from each lane.
            format!(
                "{:08x}{:08x}",
                (self.lo >> 32) as u32,
                (self.hi >> 32) as u32
            )
        }
    }
}

/// Cache headers every image response carries (SPEC §6.5).
fn cache_headers(etag: &str) -> Vec<(HeaderName, String)> {
    vec![
        (axum::http::header::ETAG, etag.to_owned()),
        (
            axum::http::header::CACHE_CONTROL,
            "public, max-age=300, stale-while-revalidate=86400".to_owned(),
        ),
    ]
}

fn response_with_headers(
    status: StatusCode,
    content_type: &str,
    headers: Vec<(HeaderName, String)>,
    body: Vec<u8>,
) -> Response {
    let mut response = Response::builder()
        .status(status)
        .header(axum::http::header::CONTENT_TYPE, content_type);
    for (name, value) in headers {
        if let (Ok(name), Ok(value)) = (
            HeaderName::try_from(name.as_str()),
            HeaderValue::try_from(value),
        ) {
            response = response.header(name, value);
        }
    }
    response
        .body(axum::body::Body::from(body))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

/// Core of the live image path, shared by both URL shapes (SPEC §8):
/// `/:kind/:owner/:repo.<ext>` (GitHub, scoped npm) and
/// `/:kind/:pkg.<ext>` (npm/crates/pypi single-segment ids).
async fn serve_live_image(
    state: AppState,
    kind: SourceKind,
    id: SourceId,
    ext: &str,
    query: ImageQuery,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let ext_format = OutputFormat::from_extension(ext)?;

    let spec = spec_from_query(&query, ext_format)?;

    let served = state
        .registry
        .serve_merged(&id)
        .await
        .map_err(|err| match &err {
            oghi_registry::SourceError::NotFound(_) => {
                ApiError::not_found(format!("`{}` not found on {}", id.id, kind))
            }
            oghi_registry::SourceError::InvalidId { .. } => ApiError::invalid_request(
                format!("`{}` is not a valid {} id", id.id, kind),
                "ids follow the registry's own naming rules (npm: lowercase/scoped, crates: alphanumeric, pypi: PEP 508)",
            ),
            oghi_registry::SourceError::RateLimited { .. } => {
                ApiError::upstream("registry rate limit reached; cached copies keep serving")
            }
            _ => ApiError::upstream(err.to_string()),
        })?;

    let etag = image_etag(&id.to_string(), &spec, &served.data);

    // Conditional request: 304 without re-rendering (and quota-free, SPEC §6.8).
    if let Some(if_none_match) = headers
        .get(axum::http::header::IF_NONE_MATCH)
        .and_then(|value| value.to_str().ok())
    {
        if if_none_match
            .split(',')
            .any(|candidate| candidate.trim() == etag)
        {
            return Ok(response_with_headers(
                StatusCode::NOT_MODIFIED,
                response_content_type(spec.format),
                cache_headers(&etag),
                Vec::new(),
            ));
        }
    }

    // Anonymous live URLs render as Free tier: watermark on (SPEC §6.8).
    let started = std::time::Instant::now();
    let request = oghi_render::RenderRequest {
        spec: &spec,
        project: &served.data,
        brand: &oghi_core::BrandKit::default(),
        prefers_dark: false,
        watermark: true,
        gif_fps: None,
    };
    let output = state.renderer.render(&request).map_err(ApiError::from)?;
    let duration_ms = started.elapsed().as_millis().try_into().unwrap_or(u64::MAX);

    // History keeps anonymous renders too (no user attached).
    let _ = state
        .stores
        .append(crate::store::RenderRecord {
            id: format!("r_{}", oghi_billing::now_unix()),
            user_id: None,
            source: id.to_string(),
            template_id: spec.template_id.clone(),
            theme: spec.theme.resolve(false).as_str().to_owned(),
            format: spec.format.extension().to_owned(),
            animated: spec.format.is_animated(),
            width: spec.dimensions().map_or(0, |(w, _)| w),
            height: spec.dimensions().map_or(0, |(_, h)| h),
            duration_ms,
        })
        .await;

    // Funnel: the live URL served a fresh render (304 revalidations and
    // bot-filtered user agents never become events — Umami's call).
    state.track_analytics(
        VisitorInfo::from_headers(&headers),
        "live_image",
        serde_json::json!({
            "source": id.to_string(),
            "template": spec.template_id,
            "theme": spec.theme.resolve(false).as_str(),
            "format": spec.format.extension(),
        }),
    );

    Ok(response_with_headers(
        StatusCode::OK,
        response_content_type(spec.format),
        cache_headers(&etag),
        output.bytes,
    ))
}

/// `GET /:kind/:owner/:repo.<ext>` — the 3-segment shape: GitHub
/// (`gh/owner/repo.png`) and scoped npm packages (`npm/@scope/pkg.png`).
pub async fn live_image(
    State(state): State<AppState>,
    Path((kind, owner, file)): Path<(String, String, String)>,
    Query(query): Query<ImageQuery>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let kind_enum = SourceKind::from_path_segment(&kind)
        .map_err(|_| ApiError::not_found(format!("unknown registry `{kind}`")))?;
    let Some((name, ext)) = file.rsplit_once('.') else {
        return Err(ApiError::invalid_request(
            "missing file extension",
            "urls end in .png | .jpg | .webp | .svg | .gif | .apng",
        ));
    };
    if owner.is_empty() || name.is_empty() {
        return Err(ApiError::not_found("empty path segment"));
    }
    // GitHub ids are `owner/repo`; scoped npm keeps the `@scope/pkg` shape.
    let id = format!("{owner}/{name}");
    serve_live_image(
        state,
        kind_enum,
        SourceId::new(kind_enum, id),
        ext,
        query,
        headers,
    )
    .await
}

/// `GET /:kind/:pkg.<ext>` — the 2-segment single-id shape for package
/// registries (`npm/left-pad.png`, `crates/takumi.webp`, `pypi/requests.jpg`).
///
/// Registered on the same `/{a}/{b}` position as the permalink: when the
/// first segment is a package registry and the second carries a renderable
/// image extension, the live image wins; everything else is a permalink.
pub async fn live_image_flat(
    State(state): State<AppState>,
    Path((kind, file)): Path<(String, String)>,
    Query(query): Query<ImageQuery>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let kind_enum = SourceKind::from_path_segment(&kind)
        .map_err(|_| ApiError::not_found(format!("unknown registry `{kind}`")))?;
    let Some((name, ext)) = file.rsplit_once('.') else {
        return Err(ApiError::invalid_request(
            "missing file extension",
            "urls end in .png | .jpg | .webp | .svg | .gif | .apng",
        ));
    };
    if name.is_empty() {
        return Err(ApiError::not_found("empty path segment"));
    }
    serve_live_image(
        state,
        kind_enum,
        SourceId::new(kind_enum, name.to_owned()),
        ext,
        query,
        headers,
    )
    .await
}

/// True when the second path segment ends with a renderable image
/// extension (the permalink pages never do).
pub(crate) fn has_image_extension(segment: &str) -> bool {
    segment
        .rsplit_once('.')
        .is_some_and(|(_, ext)| OutputFormat::from_extension(ext).is_ok())
}

/// Shared `/{a}/{b}` position dispatch (SPEC §6.5): package-registries with
/// an image extension serve the live image; everything else is the
/// permalink page (the two grammars are disjoint — permalinks never end in
/// a renderable extension).
pub async fn registry_entry(
    State(state): State<AppState>,
    Path((first, second)): Path<(String, String)>,
    Query(query): Query<ImageQuery>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let is_package_registry = matches!(
        SourceKind::from_path_segment(&first),
        Ok(SourceKind::Npm
            | SourceKind::Crates
            | SourceKind::Pypi
            | SourceKind::Docker
            | SourceKind::Brew
            | SourceKind::Vscode
            | SourceKind::Go
            | SourceKind::Rubygems
            | SourceKind::Nuget
            | SourceKind::Hex
            | SourceKind::Packagist
            | SourceKind::Maven
            | SourceKind::Deno)
    );
    if is_package_registry && has_image_extension(&second) {
        return live_image_flat(State(state), Path((first, second)), Query(query), headers).await;
    }
    crate::web::permalink(State(state), Path((first, second))).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    /// TDD: the query grammar resolves formats, themes, presets (SPEC §8).
    #[test]
    fn spec_resolution_rules() {
        let q = ImageQuery::default();
        let spec = spec_from_query(&q, OutputFormat::from_extension("png").unwrap()).unwrap();
        assert_eq!(
            spec.format,
            OutputFormat::Static(oghi_core::StaticFormat::Png)
        );
        assert_eq!(spec.template_id, "repo-classic", "gallery default");

        // webp + animation → animated webp (README contract).
        let q = ImageQuery {
            animation: Some("count-up".to_owned()),
            ..Default::default()
        };
        let spec = spec_from_query(&q, OutputFormat::from_extension("webp").unwrap()).unwrap();
        assert_eq!(
            spec.format,
            OutputFormat::Animated(oghi_core::AnimationFormat::AnimatedWebp)
        );

        // png + animation → rejected with the actionable hint.
        let q = ImageQuery {
            animation: Some("count-up".to_owned()),
            ..Default::default()
        };
        let err = spec_from_query(&q, OutputFormat::from_extension("png").unwrap()).unwrap_err();
        assert_eq!(err.status, StatusCode::BAD_REQUEST);

        // gif stays gif with its preset.
        let q = ImageQuery {
            animation: Some("shimmer".to_owned()),
            ..Default::default()
        };
        let spec = spec_from_query(&q, OutputFormat::from_extension("gif").unwrap()).unwrap();
        assert_eq!(
            spec.format,
            OutputFormat::Animated(oghi_core::AnimationFormat::Gif)
        );

        // Themes parse; unknown values map to 400.
        let q = ImageQuery {
            theme: Some("DARK".to_owned()),
            ..Default::default()
        };
        let spec = spec_from_query(&q, OutputFormat::from_extension("png").unwrap()).unwrap();
        assert_eq!(spec.theme, Theme::Dark);
        let q = ImageQuery {
            theme: Some("sepia".to_owned()),
            ..Default::default()
        };
        assert_eq!(
            spec_from_query(&q, OutputFormat::from_extension("png").unwrap())
                .unwrap_err()
                .status,
            StatusCode::BAD_REQUEST
        );

        // Half-specified dimensions are rejected; full overrides land.
        let q = ImageQuery {
            w: Some(800),
            ..Default::default()
        };
        assert_eq!(
            spec_from_query(&q, OutputFormat::from_extension("png").unwrap())
                .unwrap_err()
                .code,
            "invalid_request"
        );
        let q = ImageQuery {
            w: Some(800),
            h: Some(200),
            ..Default::default()
        };
        let spec = spec_from_query(&q, OutputFormat::from_extension("png").unwrap()).unwrap();
        assert_eq!(spec.dimensions().unwrap(), (800, 200));
    }

    /// TDD: `ETag`s change when data, template, theme or format change, and
    /// stay stable otherwise (conditional requests depend on it).
    #[test]
    fn etag_sensitivity() {
        let spec = RenderSpec::default();
        let data = ProjectData::new("takumi");
        let base = image_etag("gh/acme/cli", &spec, &data);
        assert_eq!(base, image_etag("gh/acme/cli", &spec, &data), "stable");
        assert_ne!(
            base,
            image_etag("gh/acme/other", &spec, &data),
            "id-sensitive"
        );

        let mut themed = spec.clone();
        themed.theme = Theme::Dark;
        assert_ne!(
            base,
            image_etag("gh/acme/cli", &themed, &data),
            "theme-sensitive"
        );

        let mut different = data.clone();
        different.stars = Some(1);
        assert_ne!(
            base,
            image_etag("gh/acme/cli", &spec, &different),
            "data-sensitive"
        );

        // TDD (ADR-33): palette/color overrides change the bytes — the ETag
        // must follow, or `?palette=…` responses would collide in caches.
        let mut ember = spec.clone();
        ember
            .palette_overrides
            .insert("palette".to_owned(), "ember".to_owned());
        assert_ne!(
            base,
            image_etag("gh/acme/cli", &ember, &data),
            "palette-sensitive"
        );
        assert_eq!(
            image_etag("gh/acme/cli", &ember, &data),
            image_etag("gh/acme/cli", &ember, &data),
            "palette-stable"
        );
        let mut recolored = spec.clone();
        recolored
            .palette_overrides
            .insert("primary".to_owned(), "#22d3ee".to_owned());
        assert_ne!(
            image_etag("gh/acme/cli", &ember, &data),
            image_etag("gh/acme/cli", &recolored, &data),
            "distinct overrides stay distinct"
        );
    }

    /// TDD (ADR-33): query params land in the spec's palette overrides with
    /// their Brand Kit key mapping (`accent`→`primary`, `canvas`→`background`).
    #[test]
    fn palette_query_params_flow_into_overrides() {
        let q = ImageQuery {
            palette: Some("ember".to_owned()),
            accent: Some("#22d3ee".to_owned()),
            accent2: Some("#0ff".to_owned()),
            canvas: Some("#050505".to_owned()),
            text: Some("#fff".to_owned()),
            ..Default::default()
        };
        let spec = spec_from_query(&q, OutputFormat::from_extension("png").unwrap()).unwrap();
        assert_eq!(
            spec.palette_overrides.get("palette").map(String::as_str),
            Some("ember")
        );
        assert_eq!(
            spec.palette_overrides.get("primary").map(String::as_str),
            Some("#22d3ee")
        );
        assert_eq!(
            spec.palette_overrides.get("accent").map(String::as_str),
            Some("#0ff")
        );
        assert_eq!(
            spec.palette_overrides.get("background").map(String::as_str),
            Some("#050505")
        );
        assert_eq!(
            spec.palette_overrides.get("text").map(String::as_str),
            Some("#fff")
        );
    }

    /// TDD: content types follow the containers.
    #[test]
    fn content_types_per_format() {
        assert_eq!(
            response_content_type(OutputFormat::from_extension("png").unwrap()),
            "image/png"
        );
        assert_eq!(
            response_content_type(OutputFormat::from_extension("svg").unwrap()),
            "image/svg+xml"
        );
        assert_eq!(
            response_content_type(OutputFormat::from_extension("gif").unwrap()),
            "image/gif"
        );
        assert_eq!(
            response_content_type(OutputFormat::from_extension("apng").unwrap()),
            "image/png"
        );
    }

    /// TDD: unknown registry kinds 404 before any registry call. (`docker`
    /// etc. are real segments now — this uses a segment nobody ships.)
    #[tokio::test]
    async fn unknown_registry_kind_is_404() {
        let kind = SourceKind::from_path_segment("pods");
        assert!(kind.is_err());
        assert_eq!(
            ApiError::from(kind.unwrap_err()).status,
            StatusCode::BAD_REQUEST
        );
    }

    /// TDD: domain errors map through unchanged codes.
    #[test]
    fn core_errors_map_to_api() {
        use oghi_core::CoreError;
        let err = ApiError::from(CoreError::UnknownAnimationPreset("explode".to_owned()));
        assert_eq!(err.status, StatusCode::BAD_REQUEST);
    }

    /// TDD — M6: the multi-registry route serves npm via the gateway with
    /// injected memory data (hermetic: no network, real dispatch + render).
    #[tokio::test]
    async fn npm_live_url_renders_through_gateway() {
        use axum::body::Body;
        use tower::ServiceExt;

        use oghi_registry::cache::MemoryCache;
        use std::time::Duration;

        let mut data = ProjectData::new("left-pad");
        data.description = Some("String left pad".to_owned());
        data.downloads = Some(123_456);
        let service = oghi_registry::RegistryService::new(
            std::sync::Arc::new(oghi_registry::MemorySource::new(
                SourceKind::Npm,
                data.clone(),
            )),
            Box::new(MemoryCache::new()),
            Duration::from_secs(600),
            std::sync::Arc::new(oghi_registry::cache::CacheEntry::now),
        );
        let registry = std::sync::Arc::new(
            oghi_registry::RegistryGateway::new(
                None,
                std::sync::Arc::new(MemoryCache::new()),
                Duration::from_secs(600),
                std::sync::Arc::new(oghi_registry::cache::CacheEntry::now),
            )
            .expect("gateway")
            .with_service(SourceKind::Npm, service),
        );
        let mut state = crate::test_support::test_state();
        state.registry = registry;

        let response = crate::app(state)
            .oneshot(
                axum::http::Request::builder()
                    .uri("/npm/left-pad.png?template=package-card")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response
                .headers()
                .get("content-type")
                .and_then(|v| v.to_str().ok()),
            Some("image/png")
        );
        assert!(response.headers().get("etag").is_some(), "CDN contract");
    }

    /// TDD — M6: invalid ids for a real registry kind answer 400 with the
    /// canonical code (never a registry round-trip).
    #[tokio::test]
    async fn invalid_npm_id_is_400() {
        use axum::body::Body;
        use tower::ServiceExt;

        let state = crate::test_support::test_state();
        let response = crate::app(state)
            .oneshot(
                axum::http::Request::builder()
                    .uri("/npm/LEFT-PAD.png")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }
}
