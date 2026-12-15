-- dv4 schema: clean replacement for the legacy `public` tables.
-- The old tables are left untouched so the FastAPI backend can still be used
-- for rollback until the cutover is confirmed.

CREATE SCHEMA IF NOT EXISTS dv4;

CREATE TABLE IF NOT EXISTS dv4.cheatnetwork_accounts (
    id              BIGSERIAL PRIMARY KEY,
    name            TEXT        NOT NULL,
    cookie_token    TEXT        NOT NULL,
    user_id         TEXT,
    active          BOOLEAN     NOT NULL DEFAULT TRUE,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS dv4.licenses (
    id                        BIGSERIAL PRIMARY KEY,
    code                      TEXT        NOT NULL,
    owner                     TEXT        NOT NULL,
    expired                   DATE        NOT NULL,
    active                    BOOLEAN     NOT NULL DEFAULT TRUE,
    device_id                 TEXT,
    device_name               TEXT,
    bound_at                  TIMESTAMPTZ,
    last_seen                 TIMESTAMPTZ,
    cheatnetwork_account_id   BIGINT
        REFERENCES dv4.cheatnetwork_accounts (id) ON DELETE SET NULL,
    created_at                TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at                TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT licenses_code_key UNIQUE (code),
    CONSTRAINT licenses_device_id_not_blank
        CHECK (device_id IS NULL OR length(btrim(device_id)) > 0)
);

CREATE INDEX IF NOT EXISTS licenses_account_idx
    ON dv4.licenses (cheatnetwork_account_id);
CREATE INDEX IF NOT EXISTS licenses_expired_idx
    ON dv4.licenses (expired);
CREATE INDEX IF NOT EXISTS licenses_device_idx
    ON dv4.licenses (device_id);

CREATE TABLE IF NOT EXISTS dv4.quizizz_cache (
    id              BIGSERIAL PRIMARY KEY,
    pin             TEXT        NOT NULL,
    response_data   TEXT        NOT NULL,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT quizizz_cache_pin_key UNIQUE (pin)
);

CREATE INDEX IF NOT EXISTS quizizz_cache_updated_idx
    ON dv4.quizizz_cache (updated_at DESC);

CREATE TABLE IF NOT EXISTS dv4.kahoot_cache (
    id              BIGSERIAL PRIMARY KEY,
    pin             TEXT        NOT NULL,
    response_data   TEXT        NOT NULL,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT kahoot_cache_pin_key UNIQUE (pin)
);

CREATE INDEX IF NOT EXISTS kahoot_cache_updated_idx
    ON dv4.kahoot_cache (updated_at DESC);

CREATE TABLE IF NOT EXISTS dv4.sale_logs (
    id              BIGSERIAL PRIMARY KEY,
    license_code    TEXT        NOT NULL,
    owner           TEXT        NOT NULL,
    amount          BIGINT      NOT NULL DEFAULT 0,
    phone           TEXT        NOT NULL DEFAULT '',
    payment_method  TEXT        NOT NULL DEFAULT '',
    notes           TEXT,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS sale_logs_created_idx
    ON dv4.sale_logs (created_at DESC);

CREATE TABLE IF NOT EXISTS dv4.usage_logs (
    id              BIGSERIAL PRIMARY KEY,
    license_code    TEXT,
    endpoint        TEXT        NOT NULL,
    pin             TEXT,
    status_code     INTEGER     NOT NULL,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS usage_logs_created_idx
    ON dv4.usage_logs (created_at DESC);
CREATE INDEX IF NOT EXISTS usage_logs_endpoint_created_idx
    ON dv4.usage_logs (endpoint, created_at DESC);
CREATE INDEX IF NOT EXISTS usage_logs_license_idx
    ON dv4.usage_logs (license_code);
