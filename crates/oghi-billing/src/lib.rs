//! Tiers, quotas and gating for oghi (SPEC §6.8).
//!
//! This crate is **pure logic**: no Redis, no HTTP. The M4 server plugs a
//! `QuotaStore` implementation behind these functions, keeping every rule
//! here unit-testable offline.

pub mod lemon;
pub mod quota;

pub use lemon::{
    BillingEvent, BillingEventPayload, CheckoutConfig, CustomData, classify_event,
    tier_after_event, tier_for_variant, verify_webhook_signature,
};
pub use quota::{
    CounterKind, MemoryQuotaCounter, QuotaCounter, current_window, now_unix, window_reset_secs,
};

use serde::{Deserialize, Serialize};

/// Subscription tiers (v2 ladder — Team was retired: seats and pooled
/// quotas added friction nobody asked for; one account, one price).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    /// Free — watermark, 30 dynamic renders/month, live URLs via CDN.
    #[default]
    Free,
    /// Maker ($3/mo) — no watermark, CLI + Action, 1 000 dynamic renders.
    Maker,
    /// Pro ($7/mo) — full animations, brand kit, 25 000 dynamic renders.
    Pro,
    /// Enterprise — self-hosted, unlimited.
    Enterprise,
}

impl Tier {
    /// Monthly dynamic-render allowance (`None` = unlimited).
    #[must_use]
    pub fn dynamic_renders(self) -> Option<u32> {
        match self {
            Self::Free => Some(30),
            Self::Maker => Some(1000),
            Self::Pro => Some(25_000),
            Self::Enterprise => None,
        }
    }

    /// Monthly Audit scan allowance (`None` = unlimited).
    #[must_use]
    pub fn audit_scans(self) -> Option<u32> {
        match self {
            Self::Free => Some(3),
            Self::Maker => Some(30),
            Self::Pro | Self::Enterprise => None,
        }
    }

    /// Maximum API keys an account may hold.
    #[must_use]
    pub fn max_api_keys(self) -> u8 {
        match self {
            Self::Free => 0,
            Self::Maker | Self::Pro | Self::Enterprise => 3,
        }
    }

    /// Whether renders carry the free-tier watermark.
    #[must_use]
    pub fn watermark(self) -> bool {
        matches!(self, Self::Free)
    }

    /// Animation presets unlocked on this tier (SPEC §6.8: 2 teaser / 3 / 6).
    #[must_use]
    pub fn animation_presets(self) -> &'static [oghi_core::AnimationPreset] {
        const ENTRANCE: [oghi_core::AnimationPreset; 2] = [
            oghi_core::AnimationPreset::EntranceRise,
            oghi_core::AnimationPreset::CountUp,
        ];
        const MAKER: [oghi_core::AnimationPreset; 3] = [
            oghi_core::AnimationPreset::EntranceRise,
            oghi_core::AnimationPreset::CountUp,
            oghi_core::AnimationPreset::Shimmer,
        ];
        const ALL: [oghi_core::AnimationPreset; 6] = [
            oghi_core::AnimationPreset::EntranceRise,
            oghi_core::AnimationPreset::CountUp,
            oghi_core::AnimationPreset::Shimmer,
            oghi_core::AnimationPreset::GradientSpin,
            oghi_core::AnimationPreset::Carousel,
            oghi_core::AnimationPreset::TerminalType,
        ];
        match self {
            Self::Free => &ENTRANCE,
            Self::Maker => &MAKER,
            Self::Pro | Self::Enterprise => &ALL,
        }
    }

    /// Whether an animation preset is unlocked on this tier.
    #[must_use]
    pub fn allows_preset(self, preset: oghi_core::AnimationPreset) -> bool {
        self.animation_presets().contains(&preset)
    }

    /// Whether this tier may use the CLI and the GitHub Action.
    #[must_use]
    pub fn cli_and_action(self) -> bool {
        !matches!(self, Self::Free)
    }

    /// Monthly price in USD cents (0 for Free; Enterprise is quoted).
    /// Priced like a tool, not a platform: OG images are a commodity —
    /// the ladder must never be the reason someone ships their own.
    #[must_use]
    pub fn monthly_price_cents(self) -> u32 {
        match self {
            Self::Free | Self::Enterprise => 0,
            Self::Maker => 300,
            Self::Pro => 700,
        }
    }
}

/// Outcome of a quota check against current usage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuotaDecision {
    /// Request allowed; `remaining` counts down (capped tiers only).
    Allowed {
        /// Units left in the current window (`None` = unlimited tier).
        remaining: Option<u32>,
    },
    /// Quota exhausted for the window; upgrade hint included.
    Exceeded {
        /// The tier limit, echoed in the `429` response body.
        limit: u32,
    },
}

impl QuotaDecision {
    /// Convenience for tests and logs.
    #[must_use]
    pub fn is_allowed(self) -> bool {
        matches!(self, Self::Allowed { .. })
    }
}

/// Checks a dynamic-render request against a tier and current usage.
///
/// Pure function — the caller (server middleware, M4) supplies usage from the
/// `QuotaStore`. `304 Not Modified` responses must **never** reach this check
/// (they do not consume quota, SPEC §6.8).
#[must_use]
pub fn check_dynamic_render(tier: Tier, used: u32) -> QuotaDecision {
    match tier.dynamic_renders() {
        None => QuotaDecision::Allowed { remaining: None },
        Some(limit) if used < limit => QuotaDecision::Allowed {
            remaining: Some(limit - used),
        },
        Some(limit) => QuotaDecision::Exceeded { limit },
    }
}

/// Checks an Audit scan request the same way.
#[must_use]
pub fn check_audit_scan(tier: Tier, used: u32) -> QuotaDecision {
    match tier.audit_scans() {
        None => QuotaDecision::Allowed { remaining: None },
        Some(limit) if used < limit => QuotaDecision::Allowed {
            remaining: Some(limit - used),
        },
        Some(limit) => QuotaDecision::Exceeded { limit },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oghi_core::AnimationPreset;
    use pretty_assertions::assert_eq;

    /// TDD: quotas mirror the v2 ladder exactly.
    #[test]
    fn tier_limits_match_ladder() {
        assert_eq!(Tier::Free.dynamic_renders(), Some(30));
        assert_eq!(Tier::Maker.dynamic_renders(), Some(1000));
        assert_eq!(Tier::Pro.dynamic_renders(), Some(25_000));
        assert_eq!(Tier::Enterprise.dynamic_renders(), None);

        assert_eq!(Tier::Free.audit_scans(), Some(3));
        assert_eq!(Tier::Maker.audit_scans(), Some(30));
        assert_eq!(Tier::Pro.audit_scans(), None);

        assert_eq!(Tier::Free.max_api_keys(), 0);
        assert_eq!(Tier::Maker.max_api_keys(), 3);
    }

    /// TDD: watermark and CLI/Action gating follow the ladder.
    #[test]
    fn gating_flags_follow_ladder() {
        assert!(Tier::Free.watermark());
        assert!(!Tier::Maker.watermark());
        assert!(!Tier::Free.cli_and_action());
        assert!(Tier::Maker.cli_and_action());
        assert!(Tier::Pro.cli_and_action());
    }

    /// TDD: animation presets unlock progressively (2 / 3 / 6).
    #[test]
    fn animation_presets_unlock_progressively() {
        assert_eq!(Tier::Free.animation_presets().len(), 2);
        assert_eq!(Tier::Maker.animation_presets().len(), 3);
        assert_eq!(Tier::Pro.animation_presets().len(), 6);
        assert_eq!(Tier::Enterprise.animation_presets().len(), 6);

        // Free gets the teaser pair; carousel stays Pro-only.
        assert!(Tier::Free.allows_preset(AnimationPreset::EntranceRise));
        assert!(!Tier::Free.allows_preset(AnimationPreset::Carousel));
        assert!(Tier::Maker.allows_preset(AnimationPreset::Shimmer));
        assert!(!Tier::Maker.allows_preset(AnimationPreset::GradientSpin));
        assert!(Tier::Pro.allows_preset(AnimationPreset::TerminalType));
    }

    /// TDD: quota decisions at the exact boundary (used == limit-1 allowed).
    #[test]
    fn dynamic_quota_boundary_semantics() {
        // Last available unit is still granted.
        assert_eq!(
            check_dynamic_render(Tier::Free, 29),
            QuotaDecision::Allowed { remaining: Some(1) }
        );
        // The one past the limit is refused, with the limit for the 429 body.
        assert_eq!(
            check_dynamic_render(Tier::Free, 30),
            QuotaDecision::Exceeded { limit: 30 }
        );
        // Unlimited tiers never exceed.
        assert_eq!(
            check_dynamic_render(Tier::Enterprise, u32::MAX - 1),
            QuotaDecision::Allowed { remaining: None }
        );
    }

    /// TDD: audit quota mirrors dynamic-render semantics.
    #[test]
    fn audit_quota_boundary_semantics() {
        assert!(check_audit_scan(Tier::Free, 2).is_allowed());
        assert!(!check_audit_scan(Tier::Free, 3).is_allowed());
        assert!(check_audit_scan(Tier::Pro, 999_999).is_allowed());
    }

    /// TDD: prices are in cents and stable (Lemon Squeezy variant mapping).
    #[test]
    fn prices_are_stable() {
        assert_eq!(Tier::Free.monthly_price_cents(), 0);
        assert_eq!(Tier::Maker.monthly_price_cents(), 300);
        assert_eq!(Tier::Pro.monthly_price_cents(), 700);
    }
}
