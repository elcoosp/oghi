//! `oghi-server` binary — boots the API from the environment (SPEC §6.5).
//!
//! Configuration (all optional; missing pieces disable the related routes):
//! - `OGHI_SESSION_SECRET` — session HMAC secret (ephemeral if unset)
//! - `OGHI_GITHUB_TOKEN` — GitHub token for the registry stack
//! - `OGHI_CACHE_DIR` — persistent `ETag` cache dir (memory if unset)
//! - `OGHI_GITHUB_CLIENT_ID`/`OGHI_GITHUB_CLIENT_SECRET` — OAuth app
//! - `OGHI_GITHUB_WEBHOOK_SECRET` — webhook signature verification
//! - `OGHI_LS_SIGNING_SECRET`, `OGHI_LS_STORE_HOST`, `OGHI_LS_*_VARIANT` — billing
//! - `OGHI_FONTS_DIR` — extra fonts loaded at boot
//! - `OGHI_WEB_DIST` — built platform SPA (`web/dist`) served at `/` (ADR 40)
//! - `OGHI_PUBLIC_URL` — OAuth redirect base
//! - `PORT`/`HOST` — bind address (default `0.0.0.0:8080`)

use oghi_server::{AppState, ServerConfig, app};

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "oghi_server=info".into()),
        )
        .init();

    let config = ServerConfig::from_env();
    let state = AppState::production(config).expect("server state");
    let router = app(state);

    let host = std::env::var("HOST").unwrap_or_else(|_| "0.0.0.0".to_owned());
    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|port| port.parse().ok())
        .unwrap_or(8080);
    let listener = tokio::net::TcpListener::bind((host.as_str(), port))
        .await
        .unwrap_or_else(|err| panic!("bind {host}:{port}: {err}"));
    tracing::info!("oghi-server (M7) listening on {host}:{port}");
    axum::serve(listener, router).await.expect("server");
}
