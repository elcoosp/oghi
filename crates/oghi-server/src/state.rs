//! Application state: renderer, registry stack, stores, quota counter,
//! session signer and deployment configuration. Built once per process;
//! every route reads it through `axum`'s `State` extractor.

use std::sync::Arc;

use oghi_billing::{CheckoutConfig, MemoryQuotaCounter, QuotaCounter};
use oghi_registry::gateway::RegistryGateway;
use oghi_render::Renderer;

use crate::auth::GitHubProfileProvider;
use crate::store::{
    ApiKeyStore, BrandKitStore, IdempotencyStore, MemoryStores, RenderLogStore, SubscriptionStore,
    UserStore,
};

/// Deployment configuration (environment-provided in production).
#[derive(Debug, Clone)]
pub struct ServerConfig {
    /// HMAC secret for sessions (env `OGHI_SESSION_SECRET`).
    pub session_secret: Vec<u8>,
    /// Lemon Squeezy webhook signing secret (`OGHI_LS_SIGNING_SECRET`).
    pub ls_signing_secret: Option<String>,
    /// Checkout configuration (`OGHI_LS_STORE_HOST`, `OGHI_LS_MAKER_VARIANT`, …).
    pub checkout: Option<CheckoutConfig>,
    /// Public base URL for OAuth redirects (`OGHI_PUBLIC_URL`).
    pub public_url: String,
    /// GitHub OAuth client id/secret (`OGHI_GITHUB_CLIENT_ID`/`_SECRET`).
    /// GitHub OAuth client id.
    pub github_client_id: Option<String>,
    /// GitHub OAuth client secret.
    pub github_client_secret: Option<String>,
    /// GitHub webhook shared secret (`OGHI_GITHUB_WEBHOOK_SECRET`).
    pub github_webhook_secret: Option<String>,
    /// Public pricing page for 429 hints.
    pub pricing_url: String,
    /// Anonymous image-URL budget, requests per minute per IP (M7).
    pub anonymous_rpm: u32,
    /// Playground preview budget, requests per minute per IP (M7).
    pub preview_rpm: u32,
    /// OAuth start budget, requests per minute per IP (M7).
    pub auth_rpm: u32,
    /// Built platform-SPA directory served at `/` (env `OGHI_WEB_DIST`).
    /// Unset or missing simply keeps the server-rendered surfaces alone.
    pub web_dist: Option<std::path::PathBuf>,
    /// Self-hosted analytics (Umami) client when both `OGHI_ANALYTICS_BASE_URL`
    /// and `OGHI_ANALYTICS_WEBSITE_ID` are configured; unset keeps every
    /// analytics surface (bootstrap, proxy, events) out of the router.
    pub analytics: Option<crate::analytics::AnalyticsClient>,
}

impl ServerConfig {
    /// The GitHub webhook secret, if configured.
    #[must_use]
    pub fn github_webhook_secret(&self) -> Option<String> {
        self.github_webhook_secret.clone()
    }

    /// Reads the deployment environment; missing pieces simply disable the
    /// corresponding routes (they answer `503 not_configured`).
    #[must_use]
    pub fn from_env() -> Self {
        let var = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
        let checkout = match (
            var("OGHI_LS_STORE_HOST"),
            var("OGHI_LS_MAKER_VARIANT").and_then(|v| v.parse().ok()),
            var("OGHI_LS_PRO_VARIANT").and_then(|v| v.parse().ok()),
        ) {
            (Some(store_host), Some(maker), Some(pro)) => Some(CheckoutConfig {
                store_host,
                maker_variant: maker,
                pro_variant: pro,
            }),
            _ => None,
        };
        let public_url =
            var("OGHI_PUBLIC_URL").unwrap_or_else(|| "http://127.0.0.1:8080".to_owned());
        let analytics = match (
            var("OGHI_ANALYTICS_BASE_URL"),
            var("OGHI_ANALYTICS_WEBSITE_ID"),
        ) {
            (Some(base_url), Some(website_id)) => {
                crate::analytics::AnalyticsClient::new(&base_url, &website_id, &public_url)
            }
            _ => None,
        };
        Self {
            session_secret: var("OGHI_SESSION_SECRET")
                .map_or_else(Self::ephemeral_secret, String::into_bytes),
            ls_signing_secret: var("OGHI_LS_SIGNING_SECRET"),
            checkout,
            public_url,
            github_client_id: var("OGHI_GITHUB_CLIENT_ID"),
            github_client_secret: var("OGHI_GITHUB_CLIENT_SECRET"),
            github_webhook_secret: var("OGHI_GITHUB_WEBHOOK_SECRET"),
            pricing_url: var("OGHI_PRICING_URL")
                .unwrap_or_else(|| "https://oghi.dev/pricing".to_owned()),
            anonymous_rpm: var("OGHI_ANON_RPM")
                .and_then(|value| value.parse().ok())
                .unwrap_or(240),
            preview_rpm: var("OGHI_PREVIEW_RPM")
                .and_then(|value| value.parse().ok())
                .unwrap_or(30),
            auth_rpm: var("OGHI_AUTH_RPM")
                .and_then(|value| value.parse().ok())
                .unwrap_or(10),
            web_dist: var("OGHI_WEB_DIST").map(std::path::PathBuf::from),
            analytics,
        }
    }

    fn ephemeral_secret() -> Vec<u8> {
        use rand::RngCore;
        let mut secret = vec![0u8; 32];
        rand::rng().fill_bytes(&mut secret);
        secret
    }
}

/// Shared state of the whole server (`Clone` — axum state contract).
#[derive(Clone)]
pub struct AppState {
    /// Render engine (fonts registered at boot).
    pub renderer: Arc<Renderer>,
    /// Multi-registry gateway (GitHub 3-role stack + npm/crates/PyPI behind
    /// one flight table and one `ETag` cache, SPEC §5.3).
    pub registry: Arc<RegistryGateway>,
    /// Monthly quota counters.
    pub quota: Arc<dyn QuotaCounter>,
    /// Store backend (users, keys, kits, history, subscriptions, idempotency).
    pub stores: Arc<MemoryStores>,
    /// Session signer.
    pub sessions: Arc<crate::session::SessionSigner>,
    /// Deployment config.
    pub config: ServerConfig,
    /// Anonymous-traffic rate limiter (M7 hardening).
    pub rate_limiter: Arc<crate::hardening::RateLimiter>,
    /// OAuth profile provider (real GitHub or a test double).
    pub oauth: Arc<dyn GitHubProfileProvider>,
}

impl std::fmt::Debug for AppState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppState")
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}

impl AppState {
    /// Production state: real GitHub OAuth provider, memory stores, memory
    /// quotas (swap via store traits when deploying the SQL/Redis topology).
    ///
    /// # Errors
    /// Propagates registry construction failures (TLS backend).
    pub fn production(config: ServerConfig) -> oghi_core::Result<Self> {
        let cache: Arc<dyn oghi_registry::cache::EtagCache> = match std::env::var("OGHI_CACHE_DIR")
        {
            Ok(dir) => Arc::new(oghi_registry::cache::FileEtagCache::new(dir)),
            Err(_) => Arc::new(oghi_registry::cache::MemoryCache::new()),
        };
        let token = std::env::var("OGHI_GITHUB_TOKEN")
            .ok()
            .filter(|token| !token.is_empty());
        let registry = RegistryGateway::new(
            token,
            cache,
            std::time::Duration::from_secs(300),
            Arc::new(oghi_registry::cache::CacheEntry::now),
        )
        .map_err(|err| oghi_core::CoreError::RenderFailure(err.to_string()))?;
        Ok(Self {
            renderer: Arc::new(boot_renderer()),
            registry: Arc::new(registry),
            quota: Arc::new(MemoryQuotaCounter::new()),
            stores: Arc::new(MemoryStores::new()),
            sessions: Arc::new(crate::session::SessionSigner::new(&config.session_secret)),
            rate_limiter: Arc::new(crate::hardening::RateLimiter::new()),
            oauth: Arc::new(crate::auth::GitHubOAuth),
            config,
        })
    }

    /// Overrides the quota counter (Redis in production builds).
    #[must_use]
    pub fn with_quota(mut self, quota: Arc<dyn QuotaCounter>) -> Self {
        self.quota = quota;
        self
    }

    /// Overrides the OAuth provider (test doubles).
    #[must_use]
    pub fn with_oauth(mut self, oauth: Arc<dyn GitHubProfileProvider>) -> Self {
        self.oauth = oauth;
        self
    }

    /// Fires a server-side analytics event when the deployment configured
    /// analytics; a no-op otherwise (and never on the hot path — the
    /// client sends fire-and-forget).
    pub fn track_analytics(
        &self,
        visitor: crate::analytics::VisitorInfo,
        name: &str,
        data: serde_json::Value,
    ) {
        if let Some(client) = &self.config.analytics {
            client.track(visitor, name, data);
        }
    }
}

/// Loads fonts for the render engine: the compiled-in Geist faces first
/// (byte-identical renders on every host, decision 31), then the host
/// `DejaVu` as symbol fallback, then the `OGHI_FONTS_DIR` override directory
/// last so custom brand faces can shadow both. A renderer without any font
/// still boots — renders fail per-request with a clear error instead of
/// taking the process down.
#[must_use]
pub fn boot_renderer() -> Renderer {
    let mut renderer = Renderer::new();
    oghi_render::fonts::register_all(&mut renderer);
    oghi_render::fonts::register_host_fallback(&mut renderer);
    let candidates: Vec<std::path::PathBuf> = if let Ok(dir) = std::env::var("OGHI_FONTS_DIR") {
        std::fs::read_dir(dir)
            .map(|entries| {
                entries
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| {
                        matches!(
                            p.extension().and_then(|e| e.to_str()),
                            Some("ttf" | "otf" | "woff" | "woff2")
                        )
                    })
                    .collect()
            })
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    for path in candidates {
        if let Ok(bytes) = std::fs::read(&path) {
            let _ = renderer.load_font(bytes);
        }
    }
    if let Some(path) = [
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
    ]
    .into_iter()
    .find(|p| std::path::Path::new(p).exists())
    {
        if let Ok(bytes) = std::fs::read(path) {
            let _ = renderer.load_font(bytes);
        }
    }
    renderer
}

/// Re-exports so route modules see the full store trait set.
pub trait AllStores:
    UserStore + ApiKeyStore + BrandKitStore + RenderLogStore + SubscriptionStore + IdempotencyStore
{
}

impl AllStores for MemoryStores {}
