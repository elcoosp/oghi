-- oghi schema v2 (v0.12, parking-lot item): the free-tier "premium taste".
-- Every new account gets a 48-hour Maker-grade render window from signup;
-- `users.tier` stays the BILLING truth (webhooks flip it), the trial is a
-- render-experience layer resolved by oghi_billing::effective_tier.

ALTER TABLE users ADD COLUMN trial_ends_at timestamptz;

COMMENT ON COLUMN users.trial_ends_at IS
    'Free-tier 48h premium taste boundary (set once at signup); NULL = no trial';
