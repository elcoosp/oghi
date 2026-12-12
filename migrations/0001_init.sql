-- oghi durable store schema (SPEC §7; ADR-20 seam — the memory
-- implementations in oghi-server::store mirror these tables exactly).
-- File naming: 0001_init.sql is the contract referenced by
-- docs/SELF-HOSTING.md and docs/ARCHITECTURE.md (ADR-20/41).

CREATE TABLE IF NOT EXISTS users (
    id                 TEXT PRIMARY KEY,            -- usr_…
    github_id          BIGINT NOT NULL UNIQUE,
    login              TEXT NOT NULL,
    email              TEXT,
    avatar_url         TEXT,
    tier               TEXT NOT NULL DEFAULT 'free', -- free|maker|pro|team|enterprise
    lemon_customer_id  BIGINT,
    -- v0.11 (B11): 48 h premium-taste window start (unix seconds).
    trial_started_at   BIGINT,
    created_at         BIGINT NOT NULL              -- unix seconds
);

CREATE TABLE IF NOT EXISTS api_keys (
    id            TEXT PRIMARY KEY,                 -- key_…
    user_id       TEXT NOT NULL REFERENCES users(id),
    name          TEXT NOT NULL,
    key_hash      TEXT NOT NULL UNIQUE,             -- sha-256 hex; plaintext never stored
    prefix        TEXT NOT NULL,                    -- dashboard display (oghi_ab12…)
    last_used_at  BIGINT,
    revoked_at    BIGINT,
    created_at    BIGINT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_api_keys_user ON api_keys(user_id);

CREATE TABLE IF NOT EXISTS brand_kits (
    user_id     TEXT PRIMARY KEY REFERENCES users(id),
    primary     TEXT,
    accent      TEXT,
    background  TEXT,
    text        TEXT,
    logo_url    TEXT,
    footer_text TEXT,
    corner_style TEXT,
    style       TEXT,                               -- ADR-35 chrome preset
    font        TEXT,                               -- ADR-36 font pack / stack
    updated_at  BIGINT NOT NULL
);

-- Render history (90-day retention policy lives with the operator, SPEC §7).
CREATE TABLE IF NOT EXISTS renders (
    id            TEXT PRIMARY KEY,                 -- r_…
    user_id       TEXT REFERENCES users(id),        -- NULL = anonymous live URL
    source        TEXT NOT NULL,                    -- gh/acme/cli | inline | …
    template_id   TEXT NOT NULL,
    theme         TEXT NOT NULL,
    format        TEXT NOT NULL,
    animated      BOOLEAN NOT NULL DEFAULT FALSE,
    width         INTEGER NOT NULL,
    height        INTEGER NOT NULL,
    duration_ms   BIGINT NOT NULL,
    -- v0.11 (B9): content hash of the served bytes (x-oghi-render header).
    content_hash  TEXT,
    created_at    BIGINT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_renders_user_created ON renders(user_id, created_at DESC);

CREATE TABLE IF NOT EXISTS subscriptions (
    user_id               TEXT PRIMARY KEY REFERENCES users(id),
    lemon_subscription_id BIGINT NOT NULL,
    variant_id            BIGINT NOT NULL,
    status                TEXT NOT NULL,
    updated_at            BIGINT NOT NULL
);

-- Idempotency-Key cache for POST /v1/render (SPEC §6.5).
CREATE TABLE IF NOT EXISTS idempotency (
    key           TEXT NOT NULL,
    scope         TEXT NOT NULL,                    -- render:<key_id>
    status        INTEGER NOT NULL,
    content_type  TEXT NOT NULL,
    body          BYTEA NOT NULL,
    expires_at    BIGINT NOT NULL,
    PRIMARY KEY (key, scope)
);
