//! Authentication: Bearer API keys, session cookies and the GitHub OAuth
//! profile provider (SPEC §6.5 auth column).

use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use hmac::{Hmac, Mac};
use rand::RngCore;
use sha2::{Digest, Sha256};

use crate::error::{ApiError, ApiResult};
use crate::state::AppState;
use crate::store::{ApiKeyRecord, User};
use crate::store::{ApiKeyStore, UserStore};

/// Generates a new API key: `oghi_<32 hex>`. Returns the plaintext (shown
/// once) and its SHA-256 hash (stored).
#[must_use]
pub fn generate_api_key() -> (String, String, String) {
    let mut bytes = [0u8; 16];
    rand::rng().fill_bytes(&mut bytes);
    let key = format!("oghi_{}", hex::encode(bytes));
    let hash = sha256_hex(key.as_bytes());
    let prefix = key[..10].to_owned();
    (key, hash, prefix)
}

/// SHA-256 hex digest of a key (the only stored form).
#[must_use]
pub fn sha256_hex(input: &[u8]) -> String {
    let digest = Sha256::digest(input);
    hex::encode(digest)
}

/// `Authorization: Bearer <key>` → `(key record, user)`. Also stamps
/// `last_used_at` (best-effort; a failed touch never blocks a request).
///
/// # Errors
/// `401` when the header is missing/unknown/revoked.
pub async fn authenticate_key(
    state: &AppState,
    headers: &axum::http::HeaderMap,
) -> ApiResult<(ApiKeyRecord, User)> {
    let supplied = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .ok_or_else(|| {
            ApiError::unauthorized("pass `Authorization: Bearer <api key>` — create keys in the dashboard or via POST /v1/keys")
        })?;
    let hash = sha256_hex(supplied.as_bytes());
    let record = state
        .stores
        .find_live_by_hash(&hash)
        .await
        .map_err(|err| ApiError::internal(err.to_string()))?
        .ok_or_else(|| ApiError::unauthorized("unknown or revoked API key"))?;
    let user = state
        .stores
        .get(&record.user_id)
        .await
        .map_err(|err| ApiError::internal(err.to_string()))?
        .ok_or_else(|| ApiError::unauthorized("key owner no longer exists"))?;
    let _ = state
        .stores
        .touch(&record.id, oghi_billing::now_unix())
        .await;
    Ok((record, user))
}

/// Session-cookie authentication → user.
///
/// # Errors
/// `401` when the cookie is missing/expired/invalid.
pub async fn authenticate_session(state: &AppState, parts: &Parts) -> ApiResult<User> {
    let cookie_header = parts
        .headers
        .get(axum::http::header::COOKIE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    let value = crate::session::cookie_value(cookie_header, crate::session::SESSION_COOKIE)
        .ok_or_else(|| {
            ApiError::unauthorized("log in via GET /auth/github to get a session cookie")
        })?;
    let user_id = state
        .sessions
        .verify(&value, oghi_billing::now_unix())
        .ok_or_else(|| ApiError::unauthorized("session expired — log in again"))?;
    state
        .stores
        .get(&user_id)
        .await
        .map_err(|err| ApiError::internal(err.to_string()))?
        .ok_or_else(|| ApiError::unauthorized("user no longer exists"))
}

/// CSRF-safe OAuth state: random nonce HMAC'd with the session secret so the
/// callback can verify it without server-side storage.
#[must_use]
pub fn oauth_state_nonce(secret: &[u8]) -> String {
    let mut bytes = [0u8; 16];
    rand::rng().fill_bytes(&mut bytes);
    let nonce = hex::encode(bytes);
    let mut mac = Hmac::<Sha256>::new_from_slice(secret).expect("hmac key");
    mac.update(nonce.as_bytes());
    format!("{nonce}-{}", hex::encode(mac.finalize().into_bytes()))
}

/// Verifies an OAuth `state` callback parameter against the signed form.
#[must_use]
pub fn oauth_state_valid(secret: &[u8], value: &str) -> bool {
    let Some((payload, sig_hex)) = value.split_once('-') else {
        return false;
    };
    let Ok(mut mac) = Hmac::<Sha256>::new_from_slice(secret) else {
        return false;
    };
    mac.update(payload.as_bytes());
    hex::encode(mac.finalize().into_bytes()) == sig_hex
}

/// Issues an OAuth state that ALSO carries a post-login redirect target.
///
/// Payload is `hex(json{nonce, next})`, signed like the plain nonce — the
/// callback resolves the redirect without server-side storage while the HMAC
/// still proves the value was minted by this deployment. Hex (not base64url)
/// so the `-` separator stays unambiguous inside the payload.
#[must_use]
pub fn oauth_state_with_next(secret: &[u8], next: &str) -> String {
    let mut bytes = [0u8; 16];
    rand::rng().fill_bytes(&mut bytes);
    let body = serde_json::json!({ "nonce": hex::encode(bytes), "next": next });
    let payload = hex::encode(body.to_string());
    let mut mac = Hmac::<Sha256>::new_from_slice(secret).expect("hmac key");
    mac.update(payload.as_bytes());
    format!("{payload}-{}", hex::encode(mac.finalize().into_bytes()))
}

/// Validates ANY OAuth state form (plain nonce or with-next) and resolves the
/// post-login redirect: the signed `next` when present and a **local** path,
/// otherwise the default `/dashboard`. `None` = the state is invalid.
///
/// Open-redirect guard: only paths starting with a single `/` are honored —
/// `//evil.com` and absolute URLs fall back to the default.
#[must_use]
pub fn oauth_state_resolve_next(secret: &[u8], value: &str) -> Option<String> {
    if !oauth_state_valid(secret, value) {
        return None;
    }
    let (payload, _) = value.split_once('-')?;
    // Plain nonce form (legacy): hex of 16 random bytes, not JSON — the
    // default redirect. With-next form: hex of a JSON body.
    let Ok(decoded) = hex::decode(payload) else {
        return Some("/dashboard".to_owned());
    };
    let Ok(parsed) = serde_json::from_slice::<serde_json::Value>(&decoded) else {
        return Some("/dashboard".to_owned());
    };
    let next = parsed.get("next").and_then(serde_json::Value::as_str);
    match next {
        // With-next form: only local paths survive the guard.
        Some(path) if path.starts_with('/') && !path.starts_with("//") => Some(path.to_owned()),
        _ => Some("/dashboard".to_owned()),
    }
}

/// Translates a resolved `next` target into the space the running product
/// speaks. When the platform SPA is deployed (`OGHI_WEB_DIST` set) the SPA
/// is the origin and hash-routed: URL-space targets (`/app/keys`, the
/// legacy SSR `/dashboard` default) must become hash-space (`/#/app/keys`,
/// `/#/app`) so deep links survive the OAuth round-trip instead of landing
/// on the SPA home. Without the SPA the SSR surfaces keep their paths.
#[must_use]
pub fn spa_redirect_target(spa_deployed: bool, next: &str) -> String {
    if !spa_deployed {
        return next.to_owned();
    }
    match next {
        "/dashboard" => "/#/app".to_owned(),
        p if p.starts_with("/app") && !p.starts_with("/#/") => format!("/#{p}"),
        p => p.to_owned(),
    }
}

/// The GitHub profile an OAuth exchange returns (normalized for JIT users).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OAuthProfile {
    /// GitHub numeric id.
    pub github_id: u64,
    /// Login.
    pub login: String,
    /// Email (often private → `None`).
    pub email: Option<String>,
    /// Avatar URL.
    pub avatar_url: Option<String>,
}

/// Pluggable OAuth backend: real GitHub in production, deterministic double
/// in tests.
#[async_trait::async_trait]
pub trait GitHubProfileProvider: Send + Sync {
    /// Builds the authorize URL the browser is redirected to.
    fn authorize_url(&self, client_id: &str, redirect_uri: &str, oauth_state: &str) -> String;

    /// Exchanges an authorization code for the user profile.
    ///
    /// # Errors
    /// Provider/network failure → 502.
    async fn exchange(
        &self,
        client_id: &str,
        client_secret: &str,
        redirect_uri: &str,
        code: &str,
    ) -> ApiResult<OAuthProfile>;
}

/// Real GitHub OAuth app flow (`/login/oauth/authorize` + `/login/oauth/access_token`).
pub struct GitHubOAuth;

/// Test double: any code exchanges to a fixed profile (route tests).
pub struct StaticOAuth {
    /// The profile every exchange returns.
    pub profile: OAuthProfile,
}

#[async_trait::async_trait]
impl GitHubProfileProvider for GitHubOAuth {
    fn authorize_url(&self, client_id: &str, redirect_uri: &str, oauth_state: &str) -> String {
        format!(
            "https://github.com/login/oauth/authorize?client_id={client_id}\
             &redirect_uri={redirect_uri}&scope=read:user&state={oauth_state}"
        )
    }

    async fn exchange(
        &self,
        client_id: &str,
        client_secret: &str,
        _redirect_uri: &str,
        code: &str,
    ) -> ApiResult<OAuthProfile> {
        let client = reqwest::Client::new();
        let token: serde_json::Value = client
            .post("https://github.com/login/oauth/access_token")
            .header("Accept", "application/json")
            .json(&serde_json::json!({
                "client_id": client_id,
                "client_secret": client_secret,
                "code": code,
            }))
            .send()
            .await
            .map_err(|err| ApiError::upstream(format!("github oauth: {err}")))?
            .json()
            .await
            .map_err(|err| ApiError::upstream(format!("github oauth payload: {err}")))?;
        let access_token = token["access_token"]
            .as_str()
            .ok_or_else(|| ApiError::upstream("github oauth returned no access_token"))?;
        let profile: serde_json::Value = client
            .get("https://api.github.com/user")
            .header("Authorization", format!("Bearer {access_token}"))
            .header("User-Agent", "oghi-server")
            .send()
            .await
            .map_err(|err| ApiError::upstream(format!("github user fetch: {err}")))?
            .json()
            .await
            .map_err(|err| ApiError::upstream(format!("github user payload: {err}")))?;
        Ok(OAuthProfile {
            github_id: profile["id"].as_u64().unwrap_or(0),
            login: profile["login"].as_str().unwrap_or_default().to_owned(),
            email: profile["email"].as_str().map(str::to_owned),
            avatar_url: profile["avatar_url"].as_str().map(str::to_owned),
        })
    }
}

#[async_trait::async_trait]
impl GitHubProfileProvider for StaticOAuth {
    fn authorize_url(&self, _client_id: &str, _redirect_uri: &str, _oauth_state: &str) -> String {
        "https://github.test/login/oauth/authorize".to_owned()
    }

    async fn exchange(
        &self,
        _client_id: &str,
        _client_secret: &str,
        _redirect_uri: &str,
        _code: &str,
    ) -> ApiResult<OAuthProfile> {
        Ok(self.profile.clone())
    }
}

/// Extractor: authenticated API-key caller.
pub struct BearerKey {
    /// The key record (id visible to dashboards).
    pub record: ApiKeyRecord,
    /// The owning user (tier drives gating).
    pub user: User,
}

impl FromRequestParts<AppState> for BearerKey {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let (record, user) = authenticate_key(state, &parts.headers).await?;
        Ok(Self { record, user })
    }
}

/// Extractor: authenticated session caller.
pub struct SessionUser {
    /// The logged-in user.
    pub user: User,
}

impl FromRequestParts<AppState> for SessionUser {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let user = authenticate_session(state, parts).await?;
        Ok(Self { user })
    }
}

/// Extractor: Bearer key **or** session cookie — the dashboard and the CLI
/// share the account routes, so both credentials are accepted.
pub struct AuthCaller {
    /// The authenticated user (either path).
    pub user: User,
    /// Present when the caller used an API key (key-scoped resources).
    pub key: Option<ApiKeyRecord>,
}

impl FromRequestParts<AppState> for AuthCaller {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let has_bearer = parts
            .headers
            .get(axum::http::header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .is_some_and(|value| value.starts_with("Bearer "));
        if has_bearer {
            let (record, user) = authenticate_key(state, &parts.headers).await?;
            return Ok(Self {
                user,
                key: Some(record),
            });
        }
        let user = authenticate_session(state, parts).await?;
        Ok(Self { user, key: None })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    /// TDD: keys are prefixed, hash-addressable and never recoverable.
    #[test]
    fn api_key_generation_shape() {
        let (key, hash, prefix) = generate_api_key();
        assert!(key.starts_with("oghi_"), "{key}");
        assert_eq!(key.len(), 5 + 32, "16 random bytes hex-encoded");
        assert_eq!(hash, sha256_hex(key.as_bytes()));
        assert_eq!(prefix, key[..10]);
        let (other, _, _) = generate_api_key();
        assert_ne!(key, other, "keys are unique");
    }

    /// TDD: the OAuth state nonce is HMAC-signed and verified; tampering or
    /// foreign secrets fail closed.
    #[test]
    fn oauth_state_round_trip() {
        let nonce = oauth_state_nonce(b"s3cret");
        assert!(oauth_state_valid(b"s3cret", &nonce));
        assert!(!oauth_state_valid(b"other", &nonce), "secret isolation");
        assert!(
            !oauth_state_valid(b"s3cret", "deadbeef-nope"),
            "unknown nonce"
        );
        assert!(!oauth_state_valid(b"s3cret", "garbage"), "malformed state");
    }

    /// TDD (ADR-40): the with-next state round-trips the redirect target;
    /// tampered, foreign or malformed states resolve to nothing.
    #[test]
    fn oauth_state_next_round_trip() {
        let state = oauth_state_with_next(b"s3cret", "/app/");
        assert!(oauth_state_valid(b"s3cret", &state), "signature verifies");
        assert_eq!(
            oauth_state_resolve_next(b"s3cret", &state).as_deref(),
            Some("/app/")
        );
        assert_eq!(oauth_state_resolve_next(b"other", &state), None);
        // Base64url-style payloads could carry `-`; the payload is hex, so a
        // forged extra dash breaks the signature instead of splitting early.
        let spliced = format!("{}x-{state}", "ab");
        assert_eq!(oauth_state_resolve_next(b"s3cret", &spliced), None);
    }

    /// TDD (ADR-40): with the SPA deployed, OAuth `next` targets translate
    /// from URL-space to hash-space so deep links survive the round-trip.
    #[test]
    fn spa_redirect_target_translates_for_hash_router() {
        // Without the SPA the SSR paths pass through untouched.
        assert_eq!(spa_redirect_target(false, "/dashboard"), "/dashboard");
        assert_eq!(spa_redirect_target(false, "/app/keys"), "/app/keys");
        // With the SPA, URL-space targets translate to hash-space.
        assert_eq!(spa_redirect_target(true, "/dashboard"), "/#/app");
        assert_eq!(spa_redirect_target(true, "/app"), "/#/app");
        assert_eq!(spa_redirect_target(true, "/app/keys"), "/#/app/keys");
        assert_eq!(spa_redirect_target(true, "/app/studio"), "/#/app/studio");
        // Already-hash targets and unrelated paths pass through.
        assert_eq!(spa_redirect_target(true, "/#/app/brand"), "/#/app/brand");
        assert_eq!(spa_redirect_target(true, "/"), "/");
    }

    /// TDD (ADR-40): the open-redirect guard — only local paths survive;
    /// plain nonce states resolve to the default dashboard.
    #[test]
    fn oauth_state_next_open_redirect_guard() {
        let absolute = oauth_state_with_next(b"s3cret", "https://evil.example");
        let protocol = oauth_state_with_next(b"s3cret", "//evil.example");
        let local = oauth_state_with_next(b"s3cret", "/app/keys");
        assert_eq!(
            oauth_state_resolve_next(b"s3cret", &absolute).as_deref(),
            Some("/dashboard"),
            "absolute URLs fall back"
        );
        assert_eq!(
            oauth_state_resolve_next(b"s3cret", &protocol).as_deref(),
            Some("/dashboard"),
            "protocol-relative URLs fall back"
        );
        assert_eq!(
            oauth_state_resolve_next(b"s3cret", &local).as_deref(),
            Some("/app/keys")
        );
        // Plain nonce form (no next field at all): default dashboard.
        let plain = oauth_state_nonce(b"s3cret");
        assert_eq!(
            oauth_state_resolve_next(b"s3cret", &plain).as_deref(),
            Some("/dashboard")
        );
        assert_eq!(oauth_state_resolve_next(b"s3cret", "garbage"), None);
    }
}
