//! `oghi login` / `oghi whoami` (M7, SPEC §6.6): API-key based account
//! binding for CLI users.
//!
//! The full OAuth device flow is a hosted-deployment feature (the key is
//! obtained once in the dashboard and pasted here — documented trade-off,
//! ADR 30). Credentials live in `$HOME/.oghi/credentials.json` with
//! `0600` permissions; `whoami` validates them against the deployment's
//! `/v1/me` and prints the profile.

use oghi_core::{CoreError, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Default API base (the hosted deployment).
pub const DEFAULT_API_URL: &str = "https://api.oghi.dev";

/// Stored credential file shape (one active key).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Credentials {
    /// Deployment the key belongs to.
    pub api_url: String,
    /// The plaintext API key (`oghi_…`).
    pub api_key: String,
}

/// Where credentials live: `$HOME/.oghi/credentials.json`.
///
/// # Errors
/// When `$HOME` is not set (containers without a user).
pub fn credentials_path() -> Result<PathBuf> {
    let home = std::env::var("HOME")
        .ok()
        .filter(|home| !home.is_empty())
        .ok_or_else(|| CoreError::Io("HOME is not set — cannot locate credentials".to_owned()))?;
    Ok(PathBuf::from(home).join(".oghi/credentials.json"))
}

/// Persists credentials with user-only permissions (best-effort on error).
///
/// # Errors
/// Filesystem errors surface with their canonical codes.
pub fn store_credentials(path: &std::path::Path, credentials: &Credentials) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(
        path,
        serde_json::to_vec_pretty(credentials)
            .map_err(|err| CoreError::Io(format!("credentials serialize: {err}")))?,
    )?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

/// Loads stored credentials (`None` before the first `oghi login`).
#[must_use]
pub fn load_credentials(path: &std::path::Path) -> Option<Credentials> {
    let raw = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

/// Validates a key against `{api_url}/v1/me`; returns the login + tier.
///
/// # Errors
/// Network/API failures carry actionable hints ([`CoreError::Io`]).
pub async fn whoami(api_url: &str, api_key: &str) -> Result<(String, String)> {
    #[derive(Deserialize)]
    struct Me {
        login: String,
        tier: String,
    }
    let url = format!("{}/v1/me", api_url.trim_end_matches('/'));
    let response = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .map_err(|err| CoreError::Io(format!("http client: {err}")))?
        .get(&url)
        .bearer_auth(api_key)
        .send()
        .await
        .map_err(|err| CoreError::Io(format!("{url}: {err}")))?;
    if !response.status().is_success() {
        return Err(CoreError::Io(format!(
            "{} answered {} — is the key valid? create one at the dashboard (/dashboard)",
            url,
            response.status()
        )));
    }
    let me: Me = response
        .json()
        .await
        .map_err(|err| CoreError::Io(format!("{url}: payload {err}")))?;
    Ok((me.login, me.tier))
}

/// Key shape guard: real keys look like `oghi_<32 hex>`.
#[must_use]
pub fn plausible_key(key: &str) -> bool {
    let Some(rest) = key.strip_prefix("oghi_") else {
        return false;
    };
    !rest.is_empty() && rest.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    /// TDD: credentials round-trip through the store.
    #[test]
    fn credentials_round_trip() {
        let dir = std::env::temp_dir().join(format!("oghi-creds-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("credentials.json");
        let credentials = Credentials {
            api_url: DEFAULT_API_URL.to_owned(),
            api_key: "oghi_abcdef".to_owned(),
        };
        store_credentials(&path, &credentials).expect("store");
        assert_eq!(load_credentials(&path), Some(credentials));
        // User-only permissions (unix).
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).expect("meta").permissions().mode();
            assert_eq!(mode & 0o777, 0o600, "credentials must be 0600");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// TDD: missing credentials are a clean `None` (first-run UX).
    #[test]
    fn missing_credentials_are_none() {
        assert_eq!(
            load_credentials(std::path::Path::new("/nonexistent/oghi/creds.json")),
            None
        );
    }

    /// TDD: the key shape guard rejects obvious garbage without a network
    /// round-trip.
    #[test]
    fn key_shape_guard() {
        assert!(plausible_key("oghi_abc123"));
        assert!(plausible_key("oghi_ABC_def"));
        assert!(!plausible_key("sk-live-123"));
        assert!(!plausible_key(""));
        assert!(!plausible_key("oghi_"));
    }
}
