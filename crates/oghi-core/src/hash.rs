//! Content hashing (v0.11, ADR-41): a stable, dependency-free digest for
//! **change detection** — `x-oghi-render` response headers, render-history
//! rows, image `ETag`s and byte-identity checks.
//!
//! This is deliberately NOT a cryptographic hash: the contract is "same
//! bytes → same hash, different bytes → (virtually always) different hash",
//! satisfied by a double-lane FNV-1a over 64 bits each, seeded with the
//! FNV offset basis. This module is the single source of truth — the
//! server's former private etag stub was removed in favor of it (the etag
//! digest changes once, which only costs one re-fetch against a 5-minute
//! `max-age`).

/// 128-bit double-lane FNV-1a state (two independent multiplicative lanes).
#[derive(Default)]
pub struct ContentHasher {
    lo: u64,
    hi: u64,
}

impl ContentHasher {
    /// New hasher in the FNV offset-basis state.
    #[must_use]
    pub fn new() -> Self {
        Self {
            lo: 0xcbf2_9ce4_8422_2325,
            hi: 0x9e37_79b9_7f4a_7c15,
        }
    }

    /// Absorbs one byte slice.
    pub fn update(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.lo = (self.lo ^ u64::from(b)).wrapping_mul(0x100_0000_01b3);
            self.hi = (self.hi.rotate_left(5) ^ u64::from(b)).wrapping_mul(0x100_0000_01b3);
        }
    }

    /// 32 lowercase hex characters (both lanes, most-significant half of
    /// each lane first).
    #[must_use]
    pub fn hex(self) -> String {
        format!("{:016x}{:016x}", self.lo, self.hi)
    }
}

/// One-shot content hash of a byte slice (32 hex characters).
#[must_use]
pub fn content_hash(bytes: &[u8]) -> String {
    let mut hasher = ContentHasher::new();
    hasher.update(bytes);
    hasher.hex()
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    /// TDD: byte-identity — same bytes, same hash.
    #[test]
    fn same_bytes_same_hash() {
        assert_eq!(content_hash(b"oghi"), content_hash(b"oghi"));
        assert_eq!(content_hash(&[0u8; 0]), content_hash(&[]));
    }

    /// TDD: byte sensitivity — one flipped byte flips the digest.
    #[test]
    fn different_bytes_different_hash() {
        assert_ne!(content_hash(b"oghi"), content_hash(b"oghj"));
        // Empty vs non-empty.
        assert_ne!(content_hash(&[]), content_hash(&[0]));
    }

    /// TDD: the digest is 32 hex characters and deterministic across calls.
    #[test]
    fn digest_shape_is_stable() {
        let mut hasher = ContentHasher::new();
        hasher.update(b"payload");
        let full = hasher.hex();
        assert_eq!(full.len(), 32);
        assert!(full.chars().all(|c| c.is_ascii_hexdigit()));
        assert_eq!(content_hash(b"payload"), full);
    }
}
