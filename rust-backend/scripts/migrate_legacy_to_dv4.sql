-- Copies the legacy `public` tables into the new `dv4` schema.
--
-- Safe to run more than once: rows are matched on their primary key and
-- skipped when they already exist in `dv4`. Nothing in `public` is modified,
-- so the FastAPI backend keeps working until the cutover is confirmed.
--
-- Run the DDL first (rust-backend/migrations/0001_init.sql or the binary with
-- AUTO_MIGRATE=true), then:
--
--   psql "$DATABASE_URL" -f rust-backend/scripts/migrate_legacy_to_dv4.sql
--
-- Legacy timestamps are naive `TIMESTAMP` values written with
-- `datetime.utcnow()`, so they are interpreted as UTC here.

BEGIN;

-- Accounts ---------------------------------------------------------------
INSERT INTO dv4.cheatnetwork_accounts
    (id, name, cookie_token, user_id, active, created_at, updated_at)
SELECT id,
       name,
       cookie_token,
       user_id,
       COALESCE(active, TRUE),
       COALESCE(created_at AT TIME ZONE 'UTC', now()),
       COALESCE(updated_at AT TIME ZONE 'UTC', created_at AT TIME ZONE 'UTC', now())
FROM public.cheatnetwork_accounts
WHERE name IS NOT NULL AND cookie_token IS NOT NULL
ON CONFLICT (id) DO NOTHING;

SELECT setval(
    pg_get_serial_sequence('dv4.cheatnetwork_accounts', 'id'),
    COALESCE((SELECT MAX(id) FROM dv4.cheatnetwork_accounts), 1),
    (SELECT COUNT(*) > 0 FROM dv4.cheatnetwork_accounts)
);

-- Licenses ---------------------------------------------------------------
-- Accounts referenced by a license must exist first; the account copy above
-- already covers every row, so a plain FK is safe here.
INSERT INTO dv4.licenses
    (id, code, owner, expired, active, device_id, device_name, bound_at,
     last_seen, cheatnetwork_account_id, created_at, updated_at)
SELECT id,
       code,
       owner,
       expired,
       COALESCE(active, TRUE),
       NULLIF(btrim(device_id), ''),
       device_name,
       bound_at AT TIME ZONE 'UTC',
       last_seen AT TIME ZONE 'UTC',
       cheatnetwork_account_id,
       COALESCE(bound_at AT TIME ZONE 'UTC', now()),
       COALESCE(last_seen AT TIME ZONE 'UTC',
                bound_at AT TIME ZONE 'UTC',
                now())
FROM public.licenses
WHERE code IS NOT NULL AND owner IS NOT NULL AND expired IS NOT NULL
ON CONFLICT (id) DO NOTHING;

SELECT setval(
    pg_get_serial_sequence('dv4.licenses', 'id'),
    COALESCE((SELECT MAX(id) FROM dv4.licenses), 1),
    (SELECT COUNT(*) > 0 FROM dv4.licenses)
);

-- Quizizz cache ----------------------------------------------------------
INSERT INTO dv4.quizizz_cache (id, pin, response_data, created_at, updated_at)
SELECT id,
       pin,
       response_data,
       COALESCE(updated_at AT TIME ZONE 'UTC', now()),
       COALESCE(updated_at AT TIME ZONE 'UTC', now())
FROM public."CacheQuizizz"
WHERE pin IS NOT NULL AND response_data IS NOT NULL
ON CONFLICT DO NOTHING;

SELECT setval(
    pg_get_serial_sequence('dv4.quizizz_cache', 'id'),
    COALESCE((SELECT MAX(id) FROM dv4.quizizz_cache), 1),
    (SELECT COUNT(*) > 0 FROM dv4.quizizz_cache)
);

-- Kahoot cache -----------------------------------------------------------
INSERT INTO dv4.kahoot_cache (id, pin, response_data, created_at, updated_at)
SELECT id,
       pin,
       response_data,
       COALESCE(updated_at AT TIME ZONE 'UTC', now()),
       COALESCE(updated_at AT TIME ZONE 'UTC', now())
FROM public."CacheKahoot"
WHERE pin IS NOT NULL AND response_data IS NOT NULL
ON CONFLICT DO NOTHING;

SELECT setval(
    pg_get_serial_sequence('dv4.kahoot_cache', 'id'),
    COALESCE((SELECT MAX(id) FROM dv4.kahoot_cache), 1),
    (SELECT COUNT(*) > 0 FROM dv4.kahoot_cache)
);

-- Sales ------------------------------------------------------------------
INSERT INTO dv4.sale_logs
    (id, license_code, owner, amount, phone, payment_method, notes, created_at)
SELECT id,
       COALESCE(license_code, ''),
       COALESCE(owner, ''),
       COALESCE(amount, 0),
       COALESCE(phone, ''),
       COALESCE(payment_method, ''),
       notes,
       COALESCE(created_at AT TIME ZONE 'UTC', now())
FROM public.sale_logs
ON CONFLICT (id) DO NOTHING;

SELECT setval(
    pg_get_serial_sequence('dv4.sale_logs', 'id'),
    COALESCE((SELECT MAX(id) FROM dv4.sale_logs), 1),
    (SELECT COUNT(*) > 0 FROM dv4.sale_logs)
);

-- Usage logs -------------------------------------------------------------
-- The new `pin` column is TEXT, so long Kahoot links are no longer truncated
-- to VARCHAR(200).
INSERT INTO dv4.usage_logs
    (id, license_code, endpoint, pin, status_code, created_at)
SELECT id,
       license_code,
       endpoint,
       pin,
       COALESCE(status_code, 200),
       COALESCE(created_at AT TIME ZONE 'UTC', now())
FROM public.usage_logs
WHERE endpoint IS NOT NULL
ON CONFLICT (id) DO NOTHING;

SELECT setval(
    pg_get_serial_sequence('dv4.usage_logs', 'id'),
    COALESCE((SELECT MAX(id) FROM dv4.usage_logs), 1),
    (SELECT COUNT(*) > 0 FROM dv4.usage_logs)
);

COMMIT;
