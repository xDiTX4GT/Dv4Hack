# dv4 rust backend

Rust port of the FastAPI service in `../backend`. It serves the same contract
under `/rust-api` so it can run alongside FastAPI at `/api`, uses the new `dv4`
PostgreSQL schema, and keeps the legacy `public` tables untouched so rollback is
a redeploy away.

## Status

| Area | Python | Rust |
| --- | --- | --- |
| `GET /rust-api/status` | yes | yes |
| `GET /rust-api/check/{token}` | yes | yes |
| `POST /rust-api/logout` | yes | yes |
| `GET /rust-api/quizizz?pin=` | yes | yes |
| `GET /rust-api/kahoot?link=` | yes | yes |
| `POST /rust-api/admin/auth` | yes | yes |
| `/rust-api/admin/cheatnetwork/*` | 7 handlers | 7 handlers |
| `/rust-api/admin/stats/*` | 4 handlers | 4 handlers |
| `/rust-api/admin/licenses*` | 6 handlers | 6 handlers |
| `/rust-api/admin/cache/*` | 6 handlers | 6 handlers |
| `/rust-api/admin/sales*` | 3 handlers | 3 handlers |
| `/rust-api/admin/usage` | 2 handlers | 2 handlers |

Static assets (`/static`, `/favicon.ico`) stay with the Python app; the Rust
binary only exposes `/rust-api`.

## Deploying to Vercel

The binary depends on `vercel_runtime`. When `VERCEL=1` (or
`VERCEL_IPC_PATH` is set) it starts through the Vercel runtime on
`VERCEL_DEV_PORT`; local `cargo run` keeps binding `BIND_ADDR`.

`build.sh` runs automatically before Vercel's `cargo build` and installs the
native build tools required by `btls-sys`/BoringSSL (`cmake`, `clang`/libclang,
`gcc-c++`, `make`) on Amazon Linux 2023.

`vercel.json` routes `/api/(.*)` to FastAPI and `/rust-api` plus
`/rust-api/(.*)` to this service. Because the `/rust-api` prefix is nested in
the Rust router, no path stripping is needed. The service-level `routes` entry
forwards every service request to the `/index` function (where Vercel places the
classic Rust executable inside a service build) and restores the original
request path with a `request.path` transform.

## Build requirements (Windows)

`wreq` links BoringSSL, so the toolchain needs:

- MSVC build tools (VS 2022 C++ workload) with `cmake` available.
- [NASM](https://www.nasm.us/) for the BoringSSL assembly sources. Set
  `CMAKE_ASM_NASM_COMPILER` (or put `nasm.exe` on `PATH`).
- `libclang.dll` for `bindgen`. The quickest route without a full LLVM install:
  `python -m pip install --user libclang` and point `LIBCLANG_PATH` at
  `.../site-packages/clang/native`.

Example (PowerShell):

```powershell
$env:PATH = "$env:TEMP\nasm\nasm-2.16.03;$env:PATH"
$env:CMAKE_ASM_NASM_COMPILER = "$env:TEMP\nasm\nasm-2.16.03\nasm.exe"
$env:LIBCLANG_PATH = "$env:APPDATA\Python\Python311\site-packages\clang\native"
cargo run --release
```

Linux CI images only need `nasm`, `clang`/`libclang` and `cmake`.

To avoid exporting these every session on Windows, set them once at user level
and put `nasm.exe` somewhere that is already on `PATH` (for example
`~/.cargo/bin`):

```powershell
Copy-Item "$env:TEMP\nasm\nasm-2.16.03\nasm.exe" "$env:USERPROFILE\.cargo\bin\nasm.exe"
[Environment]::SetEnvironmentVariable('CMAKE_ASM_NASM_COMPILER', "$env:USERPROFILE\.cargo\bin\nasm.exe", 'User')
[Environment]::SetEnvironmentVariable('LIBCLANG_PATH', "$env:APPDATA\Python\Python311\site-packages\clang\native", 'User')
```

Open a new terminal (or restart the editor) afterwards so the variables are
inherited. `rust-analyzer` also needs them, so restart it too.

To verify the toolchain without a database, build the bundled probe:

```powershell
cargo run --example wreq_probe
```

## Configuration

See `.env.example`. The loader reads the process environment first and then
tries `.env` in the working directory, one and two levels up, `backend/.env`,
and `../backend/.env` (so `cargo run` inside `rust-backend/` picks up the
existing FastAPI `.env`).

### CheatNetwork / Cloudflare

`api.cheatnetwork.eu` is behind Cloudflare Bot Management. `wreq` already
reproduces Chrome's TLS and HTTP/2 fingerprints, but the emulation profile does
not add every header a real Chrome navigation sends. The client therefore sets
`Accept-Encoding: gzip, deflate, br, zstd`, `Upgrade-Insecure-Requests: 1`,
`Sec-Fetch-User: ?1`, and replays the same header order as `curl_cffi`'s
`chrome131` impersonation (the client the Python backend uses). Without those,
Cloudflare answers with a `403` challenge page instead of JSON even though the
TLS fingerprint matches.

`wreq-util` also declares `priority: u=0, i` while sending the HEADERS frame
priority of `u=1` (`weight=220`). Chrome sends `weight=256` for `u=0`, so the
client overrides the frame priority to keep the header and the frame consistent.

Every upstream `4xx/5xx` is logged with the status, `content-type`,
`cf-mitigated`, `cf-ray`, and a body snippet, and challenge responses are
returned as JSON errors that include the `cf-ray`.

If Cloudflare still challenges the deployment's egress IPs, set `CN_PROXY_URL`
to an HTTP(S) proxy with a better reputation; the rest of the client
configuration is unchanged.

## Database

`migrations/0001_init.sql` creates schema `dv4`:

- `dv4.cheatnetwork_accounts`, `dv4.licenses`, `dv4.quizizz_cache`,
  `dv4.kahoot_cache`, `dv4.sale_logs`, `dv4.usage_logs`
- `TIMESTAMPTZ` everywhere, `DATE` for `expired`
- unique constraints on `licenses.code` and the two cache `pin` columns
- foreign key `licenses.cheatnetwork_account_id -> dv4.cheatnetwork_accounts`
  with `ON DELETE SET NULL`
- indexes for account lookups, expiry, device binding, recent usage, and
  cache recency

With `AUTO_MIGRATE=true` the binary applies the schema on startup (DDL only,
no data). sqlx keeps its own bookkeeping table in `public._sqlx_migrations`;
no legacy table is touched.

To carry data over:

```bash
psql "$DATABASE_URL" -f scripts/migrate_legacy_to_dv4.sql
```

The copy is idempotent, preserves primary keys and fixes the sequences. Legacy
naive timestamps are stored as UTC. Rows that cannot satisfy the new NOT NULL
columns (for example a license without `expired`) are skipped instead of
aborting the whole copy; fix or inspect those rows separately.

## Intentional fixes vs. the Python backend

These are deliberate behavior changes, documented per the migration plan:

1. **Cache TTL is configurable** (`CACHE_TTL_SECONDS`, default 30 days, `0` =
   permanent). Writes use `INSERT ... ON CONFLICT (pin) DO UPDATE` so a stale
   row can never break the proxy with a duplicate key error.
2. **Reset device clears `last_seen`** as well, matching `/rust-api/logout`.
3. **Timestamps are ISO-8601 with `Z`** and `null` instead of the string
   `"None"`. The admin frontend parses them in `Asia/Jakarta` to match
   `APP_TIMEZONE`.
4. **Invalid dates return 422** with a JSON `detail` instead of an uncaught
   `ValueError` turning into a 500.
5. **API key and admin credentials use constant-time comparison.**
6. **Bearer parsing only strips a case-insensitive `Bearer ` prefix** once; the
   rest of the header is used as-is.
7. **CheatNetwork account snapshots are fetched in parallel** with a bounded
   concurrency (`CN_USAGE_CONCURRENCY`).
8. **`limit` on `/rust-api/admin/usage` is validated to 1..=5000**, bad values return
   422.
9. **`usage_logs.pin` is `TEXT`**, so Kahoot links are no longer truncated at
   200 characters.
10. **All errors, including 404/422/500, use `{"detail": ...}`** instead of
    Starlette's plain-text responses.
11. **Wildcard CORS with credentials** is replaced by
    `mirror_request()` for origin, methods, and headers together with
    `allow_credentials(true)` (tower-http rejects `*` in that combination).
12. **Account binding is race-safe**: the first binding is a conditional
    `UPDATE ... WHERE device_id IS NULL OR device_id = ''`.
13. **License expiry and stats day/month boundaries use `APP_TIMEZONE`**
    instead of naive `date.today()`/`datetime.combine(...)`, so "today" and
    "this month" match the business timezone.
14. **`/rust-api/status` omits the Authorization header when `TEST_TOKEN` is
    empty**, instead of probing with the literal token `None`.
15. **Blank license code/owner are rejected with 422** instead of being stored
    as empty strings. Blank CheatNetwork account fields keep the old 400.
16. **CheatNetwork requests send the full Chrome header set and order** used by
    `curl_cffi`'s `chrome131` impersonation. `wreq`'s emulation matches the TLS
    and HTTP/2 fingerprints but omits `Upgrade-Insecure-Requests`,
    `Sec-Fetch-User`, and uses its own `Accept-Encoding`; Cloudflare scored that
    combination as automated and answered with a challenge page.

## Testing

```powershell
cargo fmt --check
cargo check --all-targets
cargo test --all-targets
```

The unit tests cover the pure logic that must match Python (status
calculation, device identity, Bearer parsing, URL normalization, timestamp
serialization). Running the server itself needs `DATABASE_URL`, `API_KEY`,
`ADMIN_USER` and `ADMIN_PASS`.

## Cutover

1. Deploy the Rust binary next to the existing service with `AUTO_MIGRATE=true`
   (creates `dv4` only).
2. Run `scripts/migrate_legacy_to_dv4.sql`.
3. Smoke test through the Rust port (`/rust-api/status`, `/rust-api/check/...`,
   `/rust-api/admin/auth`, dashboard).
4. Point the `/rust-api/(.*)` rewrite (or the host) at the Rust service.
5. Keep the Python deployment warm for at least one release cycle.

## Rollback

Point the rewrite back at the Python service. Because the Rust backend never
writes to `public.*` and the copy script does not delete rows, `public` remains
the source of truth for rollback (writes made after the cutover live only in
`dv4`; re-apply them manually if you need to roll back mid-day).
