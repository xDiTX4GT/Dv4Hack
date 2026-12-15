# dv4 rust backend

Rust port of the FastAPI service in `../backend`. It serves the same `/api`
contract, uses the new `dv4` PostgreSQL schema, and keeps the legacy `public`
tables untouched so rollback is a redeploy away.

## Status

| Area | Python | Rust |
| --- | --- | --- |
| `GET /api/status` | yes | yes |
| `GET /api/check/{token}` | yes | yes |
| `POST /api/logout` | yes | yes |
| `GET /api/quizizz?pin=` | yes | yes |
| `GET /api/kahoot?link=` | yes | yes |
| `POST /api/admin/auth` | yes | yes |
| `/api/admin/cheatnetwork/*` | 7 handlers | 7 handlers |
| `/api/admin/stats/*` | 4 handlers | 4 handlers |
| `/api/admin/licenses*` | 6 handlers | 6 handlers |
| `/api/admin/cache/*` | 6 handlers | 6 handlers |
| `/api/admin/sales*` | 3 handlers | 3 handlers |
| `/api/admin/usage` | 2 handlers | 2 handlers |

Static assets (`/static`, `/favicon.ico`) stay with the Python app; the Rust
binary only exposes `/api`.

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
2. **Reset device clears `last_seen`** as well, matching `/api/logout`.
3. **Timestamps are ISO-8601 with `Z`** and `null` instead of the string
   `"None"`. The admin frontend already parses this (it replaces the space with
   `T` and adds 8 hours).
4. **Invalid dates return 422** with a JSON `detail` instead of an uncaught
   `ValueError` turning into a 500.
5. **API key and admin credentials use constant-time comparison.**
6. **Bearer parsing only strips a case-insensitive `Bearer ` prefix** once; the
   rest of the header is used as-is.
7. **CheatNetwork account snapshots are fetched in parallel** with a bounded
   concurrency (`CN_USAGE_CONCURRENCY`).
8. **`limit` on `/api/admin/usage` is validated to 1..=5000**, bad values return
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
14. **`/api/status` omits the Authorization header when `TEST_TOKEN` is
    empty**, instead of probing with the literal token `None`.
15. **Blank license code/owner are rejected with 422** instead of being stored
    as empty strings. Blank CheatNetwork account fields keep the old 400.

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

## Deployment

The Rust binary is a traditional TCP-based service (axum `axum::serve`).
It is **not a Vercel serverless function** - it requires a fixed host/port.

### Deploying the Rust binary (recommended)

1. Build: `cargo run --release` (or `cargo build --release`)
2. Run: `dv4hack-backend-rust` (listens on `0.0.0.0:8000` by default)
3. Required env vars: `DATABASE_URL`, `API_KEY`, `ADMIN_USER`, `ADMIN_PASS`,
   `APP_TIMEZONE` (default `Asia/Jakarta`), `CACHE_TTL_SECONDS`, `CN_EMULATION`
   (default `chrome131`), `CN_BASE_URL`, `CN_TIMEOUT_SECONDS`,
   `CN_USER_TIMEOUT_SECONDS`, `CN_USAGE_CONCURRENCY`
4. Example `.env` is at `rust-backend/.env.example`

### Running alongside FastAPI on Vercel

The Python FastAPI app remains on Vercel. The Rust binary can be hosted
externally (e.g., Fly.io, Railway, Render, a VPS, or Docker) and the
`/api/(.*)` route rewrite pointed at it during cutover.

### Vercel FastAPI setup (unchanged)

The Vercel deployment uses the existing `backend/app` FastAPI code with
`APIRouter(prefix="/api")`. Routes are:

| Python Route | Rust Equivalent |
|---|---|
| `GET /api/status` | `GET /api/status` |
| `GET /api/quizizz?pin=` | `GET /api/quizizz?pin=` |
| `GET /api/kahoot?link=` | `GET /api/kahoot?link=` |
| `POST /api/admin/auth` | `POST /api/admin/auth` |
| `GET /api/admin/...` | `GET /api/admin/...` |

The prefix `/api` is applied identically in both runtimes (Python:
`APIRouter(prefix="/api")`; Rust: `.nest("/api", api)` in
`src/routes/mod.rs`). This ensures zero-code-change cutover - the same
`/api/(.*)` rewrite can point at either service.

## Cutover

1. Deploy the Rust binary next to the existing service with `AUTO_MIGRATE=true`
   (creates `dv4` only).
2. Run `scripts/migrate_legacy_to_dv4.sql`.
3. Smoke test through the Rust port (`/api/status`, `/api/check/...`,
   `/api/admin/auth`, dashboard).
4. Point the `/api/(.*)` rewrite (or the host) at the Rust service.
5. Keep the Python deployment warm for at least one release cycle.

## Rollback

Point the rewrite back at the Python service. Because the Rust backend never
writes to `public.*` and the copy script does not delete rows, `public` remains
the source of truth for rollback (writes made after the cutover live only in
`dv4`; re-apply them manually if you need to roll back mid-day).
