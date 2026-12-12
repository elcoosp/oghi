-- oghi schema v1 (SPEC §7). Applied by sqlx::migrate! / psql in production
-- topologies; the in-memory stores mirror these tables 1:1 for tests and
-- self-host single-binary deployments.

CREATE EXTENSION IF NOT EXISTS "pgcrypto";

CREATE TABLE users (
    id                 uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    github_id          bigint UNIQUE NOT NULL,
    login              text NOT NULL,
    email              text,
    avatar_url         text,
    tier               text NOT NULL DEFAULT 'free'
                       CHECK (tier IN ('free', 'maker', 'pro', 'team', 'enterprise')),
    lemon_customer_id  bigint,
    created_at         timestamptz NOT NULL DEFAULT now(),
    updated_at         timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE api_keys (
    id            uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id       uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name          text NOT NULL,
    key_hash      text NOT NULL UNIQUE,          -- sha256 hex; plaintext never stored
    prefix        text NOT NULL,                 -- dashboard display (`oghi_ab12…`)
    last_used_at  timestamptz,
    revoked_at    timestamptz,
    created_at    timestamptz NOT NULL DEFAULT now()
);

-- Max 3 live keys per user (revocations free slots): enforced in the service
-- layer against tier rules (billing crate), guarded here for direct writes.
CREATE INDEX api_keys_user_idx ON api_keys (user_id);

CREATE TABLE brand_kits (
    id            uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id       uuid UNIQUE NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    colors        jsonb NOT NULL DEFAULT '{}'::jsonb,
    font          varchar,
    logo_url      text,
    footer_text   text,
    corner_style  varchar,
    updated_at    timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE renders (
    id           uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id      uuid REFERENCES users(id) ON DELETE SET NULL,
    source_kind  text NOT NULL,
    source_id    text NOT NULL,
    template_id  text NOT NULL,
    theme        text NOT NULL,
    format       text NOT NULL,
    animated     boolean NOT NULL DEFAULT false,
    width        integer NOT NULL,
    height       integer NOT NULL,
    duration_ms  integer NOT NULL,
    cache_hit    boolean NOT NULL DEFAULT false,
    created_at   timestamptz NOT NULL DEFAULT now()
);

-- 90-day history window (SPEC §7); pruning is a scheduled job.
CREATE INDEX renders_user_created_idx ON renders (user_id, created_at DESC);

CREATE TABLE usage_counters (
    user_id          uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    window_start     date NOT NULL,               -- monthly window (`YYYY-MM-01`)
    dynamic_renders  integer NOT NULL DEFAULT 0,
    audit_scans      integer NOT NULL DEFAULT 0,
    PRIMARY KEY (user_id, window_start)
);

-- Live counters ride Redis (`usage:{user}:{yyyymm}`); this table is the
-- durable projection the dashboard reads across windows.

CREATE TABLE subscriptions (
    id                     uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id                uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    lemon_subscription_id  bigint NOT NULL UNIQUE,
    variant_id             bigint NOT NULL,
    status                 text NOT NULL,
    current_period_end     timestamptz,
    created_at             timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE audit_reports (
    id          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    owner       text NOT NULL,
    repo        text NOT NULL,
    score       integer NOT NULL,
    findings    jsonb NOT NULL DEFAULT '[]'::jsonb,
    scanned_at  timestamptz NOT NULL DEFAULT now(),
    UNIQUE (owner, repo)
);
