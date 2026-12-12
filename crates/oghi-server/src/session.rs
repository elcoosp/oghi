//! Stateless HMAC-signed session cookies (SPEC §6.5 dashboard sessions).
//!
//! Cookie payload: `base64url(json{sub, exp}).base64url(hmac-sha256)`. No
//! server-side session table — revocation happens at the user level (ban)
//! or by rotating the secret (deployment concern, documented in the ADR).

use base64::Engine as _;
use hmac::{Hmac, Mac};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::Sha256;

/// Session duration: 7 days (dashboard sessions, SPEC §6.6 DX).
pub const SESSION_TTL_SECS: u64 = 7 * 24 * 3600;

/// Cookie name used by every auth-protected route.
pub const SESSION_COOKIE: &str = "oghi_session";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct SessionClaims {
    /// User id.
    sub: String,
    /// Expiry (unix seconds).
    exp: u64,
}

/// Signs/verifies sessions with a server secret.
pub struct SessionSigner {
    secret: Vec<u8>,
}

impl SessionSigner {
    /// Builds a signer from raw secret bytes (env-provided in production).
    #[must_use]
    pub fn new(secret: &[u8]) -> Self {
        Self {
            secret: secret.to_vec(),
        }
    }

    /// Generates an ephemeral secret (dev fallback — sessions die with the
    /// process instead of failing to boot without configuration).
    #[must_use]
    pub fn generate() -> Self {
        let mut secret = vec![0u8; 32];
        rand::rng().fill_bytes(&mut secret);
        Self { secret }
    }

    /// Signs a user id into a cookie value valid for [`SESSION_TTL_SECS`].
    #[must_use]
    pub fn issue(&self, user_id: &str, now: u64) -> String {
        let claims = SessionClaims {
            sub: user_id.to_owned(),
            exp: now + SESSION_TTL_SECS,
        };
        let body = serde_json::to_vec(&claims).expect("session claims serialize");
        let mut mac = Hmac::<Sha256>::new_from_slice(&self.secret).expect("hmac key");
        mac.update(&body);
        let sig = mac.finalize().into_bytes();
        format!(
            "{}.{}",
            base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(body),
            base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(sig)
        )
    }

    /// Verifies a cookie value; returns the user id when valid and unexpired.
    #[must_use]
    pub fn verify(&self, value: &str, now: u64) -> Option<String> {
        let (body_b64, sig_b64) = value.split_once('.')?;
        let body = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(body_b64)
            .ok()?;
        let sig = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(sig_b64)
            .ok()?;
        let mut mac = Hmac::<Sha256>::new_from_slice(&self.secret).ok()?;
        mac.update(&body);
        // Constant-time verification.
        mac.verify_slice(&sig).ok()?;
        let claims: SessionClaims = serde_json::from_slice(&body).ok()?;
        (claims.exp > now).then_some(claims.sub)
    }
}

/// Extracts a cookie value by name from a `Cookie` header.
#[must_use]
pub fn cookie_value(header: &str, name: &str) -> Option<String> {
    header.split(';').find_map(|pair| {
        let (key, value) = pair.trim().split_once('=')?;
        (key == name).then(|| value.to_owned())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    /// TDD: issued sessions verify and return the user id.
    #[test]
    fn sessions_round_trip() {
        let signer = SessionSigner::new(b"test-secret");
        let cookie = signer.issue("usr_1", 1_000_000);
        assert_eq!(
            signer.verify(&cookie, 1_000_000 + 60).as_deref(),
            Some("usr_1")
        );
    }

    /// TDD: expired sessions are rejected; tampering breaks the signature.
    #[test]
    fn sessions_reject_expiry_and_tampering() {
        let signer = SessionSigner::new(b"test-secret");
        let cookie = signer.issue("usr_1", 1_000_000);
        assert_eq!(
            signer.verify(&cookie, 1_000_000 + SESSION_TTL_SECS + 1),
            None
        );
        let tampered = format!("{}x", cookie.trim_end_matches('x'));
        let mut flipped = cookie.clone();
        flipped.replace_range(0..1, if cookie.starts_with('e') { "a" } else { "e" });
        assert_eq!(
            signer.verify(&flipped, 1_000_001),
            None,
            "signature must break"
        );
        assert_eq!(signer.verify(&tampered, 1_000_001), None);
        assert_eq!(signer.verify("garbage", 1_000_001), None);
    }

    /// TDD: secrets are isolated — a cookie from another signer is rejected.
    #[test]
    fn secrets_are_isolated() {
        let a = SessionSigner::new(b"aaa");
        let b = SessionSigner::new(b"bbb");
        let cookie = a.issue("usr_1", 1_000_000);
        assert_eq!(b.verify(&cookie, 1_000_001), None);
    }

    /// TDD: cookie header parsing finds the session among others.
    #[test]
    fn cookie_header_parsing() {
        let header = "theme=dark; oghi_session=abc.def; other=1";
        assert_eq!(
            cookie_value(header, "oghi_session").as_deref(),
            Some("abc.def")
        );
        assert_eq!(cookie_value(header, "missing"), None);
    }
}
