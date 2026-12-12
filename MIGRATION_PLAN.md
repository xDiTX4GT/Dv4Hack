# MIGRATION_PLAN.md — Migrasi Backend FastAPI → Rust

> Status: **analisis statis selesai** (belum ada implementasi Rust).
> Sumber yang dianalisis: `D:\ProjectHytam\dv4hack-backend-rust\OldFastAPIBackend` (seluruh file Python dibaca baris per baris).
> Target: crate Rust `dv4hack-backend-rust` (saat ini hanya `src/main.rs` berisi `Hello, world!`).
> Catatan: tidak ada file di `OldFastAPIBackend` yang diubah. Tidak ada dependency Rust yang ditambahkan.

---

## 0. Ringkasan Eksekutif

Backend lama adalah aplikasi FastAPI kecil-menengah (16 file, ±1.500 baris) dengan 34 endpoint:

- **5 endpoint publik** di prefix `/api` (status, cek lisensi, logout device, proxy Quizizz, proxy Kahoot).
- **29 endpoint admin** di prefix `/api/admin` (login, manajemen akun CheatNetwork, statistik dashboard, CRUD lisensi, cache, penjualan, usage log).

Karakteristik utama yang menentukan strategi migrasi:

1. **Bukan API CRUD biasa.** Endpoint publik melakukan *device binding* (mutasi DB saat GET), caching di PostgreSQL, dan proxy ke `api.cheatnetwork.eu` yang dilindungi Cloudflare dengan **TLS/HTTP fingerprint impersonation** (`curl_cffi`, `chrome131`). Ini bagian paling berisiko.
2. **Autentikasi sangat sederhana**: lisensi memakai token di header `Authorization: Bearer <code>`; admin memakai kredensial env lalu memakai `API_KEY` sebagai header `x-api-key`. Tidak ada JWT/session/refresh token.
3. **Error contract tidak seragam**: sebagian error memakai format FastAPI `{"detail": ...}`, sebagian error tak tertangani menjadi 500 polos, dan ada perbedaan detail error tergantung ada/tidaknya `curl_cffi`.
4. **Model data memakai PostgreSQL** via SQLAlchemy, termasuk **nama tabel mixed-case ber-quote** (`"CacheQuizizz"`, `"CacheKahoot"`) — detail yang mudah merusak migrasi.
5. **Banyak perilaku "aneh" yang harus diputuskan**: cache praktis abadi (31,7 tahun), N+1 remote call pada list akun, timezone campur (`utcnow()` vs `server_default now()`), reset device tidak membersihkan `last_seen`, dan lain-lain. Dokumentasi ini menandainya sebagai **parity vs improvement decision**, bukan diasumsikan.

---

## 1. Struktur Backend Saat Ini

### 1.1 Pohon direktori

```text
OldFastAPIBackend/
├── .env                     # DATABASE_URL, API_KEY, ADMIN_USER, ADMIN_PASS, TEST_TOKEN
├── main.py                  # bootstrap FastAPI, middleware, create_all, include routers
├── requirements.txt         # fastapi, uvicorn, pydantic, python-dotenv, Requests,
│                            # SQLAlchemy, starlette, psycopg2-binary, itsdangerous,
│                            # curl_cffi>=0.17
└── app/
    ├── config.py            # load_dotenv + env vars + konstanta CACHE_DURATION
    ├── database.py          # SQLAlchemy engine, SessionLocal, Base
    ├── dependencies.py      # get_db, verify_api_key, log_usage, number_or_zero
    ├── models.py            # 6 model ORM
    ├── schemas.py           # Pydantic request/response + ProxyHeadersMiddleware
    ├── routers/
    │   ├── admin_router.py  # 29 endpoint admin
    │   └── api_router.py    # 5 endpoint publik
    └── services/
        ├── cheatnetwork_service.py   # pemilihan akun CN, fetch /auth/me, serialisasi
        ├── device_binding_service.py # derivasi device id + bind/validasi
        ├── http_client.py            # curl_cffi/requests wrapper + normalisasi error
        └── license_service.py        # lookup, status, serialisasi lisensi
```

Catatan struktur:

- **Tidak ada `__init__.py`** di `app/`, `app/routers/`, `app/services/`. Ini tetap jalan sebagai *implicit namespace package* (Python 3). Tidak memengaruhi migrasi, tetapi menandakan proyek tidak memakai packaging ketat.
- **Tidak ada** `Dockerfile`, `docker-compose`, `Procfile`, `alembic.ini`, folder `migrations/`, test, atau CI di dalam repo. Deployment/entrypoint aktual **belum diketahui** (lihat Unresolved U-01).
- **Tidak ada** route root (`/`), `/health`, `/docs`, `/redoc`, `/openapi.json` — dokumentasi sengaja dimatikan di `main.py`.

### 1.2 Urutan bootstrap (`main.py`)

```text
1. import engine + Base + routers + config
2. validasi startup:
   - API_KEY kosong        -> raise ValueError("API_KEY belum diset!")
   - ADMIN_USER/PASS kosong -> raise ValueError("ADMIN_USER / ADMIN_PASS belum diset!")
3. Base.metadata.create_all(bind=engine)   # CREATE TABLE IF NOT EXISTS saat import
4. app = FastAPI(docs_url=None, redoc_url=None, openapi_url=None)
5. add_middleware(ProxyHeadersMiddleware)
6. add_middleware(TrustedHostMiddleware, allowed_hosts=["*"])
7. add_middleware(CORSMiddleware, allow_origins=["*"], allow_credentials=True,
                  allow_methods=["*"], allow_headers=["*"])
8. include_router(admin_router)   # /api/admin
9. include_router(api_router)     # /api
```

Urutan eksekusi middleware (Starlette membalik urutan penambahan, yang terakhir = paling luar):

```text
Request  -> CORS -> TrustedHost -> ProxyHeaders(custom) -> router/handler
Response <- CORS <- TrustedHost <- ProxyHeaders(custom) <- router/handler
```

Implikasi:

- Preflight `OPTIONS` dijawab CORS sebelum middleware lain.
- `TrustedHostMiddleware(allowed_hosts=["*"])` praktis **no-op**.
- `ProxyHeadersMiddleware` kustom **hanya** mengubah `request.scope["scheme"]` menjadi `https` jika header `x-forwarded-proto: https`. Middleware ini **tidak** menangani `x-forwarded-for`, jadi IP client asli tidak pernah dipakai aplikasi.
- `Base.metadata.create_all` hanya membuat tabel yang belum ada; **tidak** menjalankan ALTER/migrasi. Skema DB existing adalah sumber kebenaran (lihat §6 dan U-04).
- `FileResponse` dan `StaticFiles` di-import di `main.py` tetapi **tidak digunakan** (dead import; kemungkinan sisa fitur static/dashboard — U-03).

### 1.3 Konfigurasi database (`app/database.py`)

```python
engine = create_engine(
    DATABASE_URL,          # postgresql+psycopg2://...
    pool_pre_ping=True,
    pool_size=5,
    max_overflow=10,       # total maksimum 15 koneksi
)
SessionLocal = sessionmaker(autocommit=False, autoflush=False, bind=engine)
Base = declarative_base()
```

- Satu session per request lewat dependency `get_db()`; ditutup di `finally`.
- **Tidak ada** transaction manager eksplisit; setiap handler memanggil `db.commit()` sendiri.
- `log_usage()` melakukan commit terpisah (transaksi kedua) di dalam request.

### 1.4 Konfigurasi (`app/config.py`)

```python
load_dotenv()                       # mencari .env (python-dotenv find_dotenv)
BASE_DIR = os.path.dirname(os.path.abspath(__file__))
BASE_DIR = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))  # ditimpa, tidak dipakai
DATABASE_URL = os.getenv("DATABASE_URL")
API_KEY      = os.getenv("API_KEY")
ADMIN_USER   = os.getenv("ADMIN_USER")
ADMIN_PASS   = os.getenv("ADMIN_PASS")
TEST_TOKEN   = os.getenv("TEST_TOKEN")
CACHE_DURATION = 999999999          # hardcoded, BUKAN env var
```

- `BASE_DIR` di-assign dua kali dan tidak pernah dipakai → dead code.
- `CACHE_DURATION` = 999.999.999 detik ≈ **31,7 tahun** → cache efektif **permanen** (U-06).
- `load_dotenv()` tanpa argumen membuat python-dotenv mencari `.env` dari direktori file pemanggil ke atas, sehingga aman dijalankan dari cwd mana pun selama `app` di-import. Rust `dotenvy` default hanya membaca cwd → perbedaan perilaku (lihat §13).

---

## 2. Daftar Seluruh Endpoint

Total **34 endpoint**. Tidak ada API versioning. Semua path diawali `/api`.

### 2.1 Endpoint publik — prefix `/api`

Auth publik: token lisensi dikirim sebagai `Authorization: Bearer <code>` (kecuali `/status` dan `/check/{token}`).
`/check` memakai token di **path**, bukan header.

| # | Method | Path | Auth | Input | Sukses | Error yang mungkin |
|---|--------|------|------|-------|--------|--------------------|
| 1 | GET | `/api/status` | tidak ada | – | `{"ok": true/false}` (selalu 200) | tidak pernah melempar error (semua exception ditelan) |
| 2 | GET | `/api/check/{token}` | token di path | header opsional `x-device-id`, `user-agent` | `{code, owner, expired, active, status}` (response_model `LicenseResponse`) | 404 token invalid; 409 device beda; 422 jika `expired` null; 500 error DB/lain |
| 3 | POST | `/api/logout` | `Authorization` wajib | header `x-device-id` wajib | `{"msg":"Logout berhasil"}` | 401 tanpa header; 404 token invalid; 400 tanpa device id; 403 device mismatch |
| 4 | GET | `/api/quizizz?pin=` | Bearer | query `pin` wajib | JSON apa pun dari upstream (cache/response CN) | 401 tanpa header; 404 token invalid; 403 lisensi nonaktif/expired; 409 device beda; 500 akun CN tidak ada / upstream gagal; 502 upstream bukan JSON |
| 5 | GET | `/api/kahoot?link=` | Bearer | query `link` wajib | JSON apa pun dari upstream | sama seperti Quizizz |

Catatan penting endpoint publik:

- **`/api/status`** memanggil `requests.get("https://dv4hack.vercel.app/api/quizizz?pin=762095", headers={"Authorization": f"Bearer {TEST_TOKEN}"}, timeout=20)` dan hanya mengembalikan `res.status_code == 200`. Body tidak divalidasi. Tidak memakai `curl_cffi`, tidak menulis usage log, tidak butuh auth. Jika `TEST_TOKEN` kosong, header menjadi `Bearer None` (string).
- **`/api/check/{token}`** mencari lisensi `WHERE code = token`. Status dihitung (lihat §12.1). **Hanya jika status `AKTIF`** ia mengekstrak & mem-bind device (mutasi DB pada GET). Jika status `TIDAK AKTIF`/`EXPIRED`, device **tidak** dicek/di-bind dan tetap balas 200 berisi status. Response difilter oleh `LicenseResponse` (hanya 5 field; field device tidak ikut). Format `expired` = `YYYY-MM-DD`.
- **`/api/logout`**:
  - `authorization.replace("Bearer ", "").strip()` — replace **di mana pun**, tidak memvalidasi prefix; `Bearer Bearer X` menjadi `X`.
  - Tidak memeriksa status/expiry lisensi.
  - Wajib `x-device-id` (400 jika kosong) dan harus sama persis dengan `lic.device_id` (403).
  - Mengosongkan `device_id`, `device_name`, `bound_at`, **dan** `last_seen`.
- **`/api/quizizz` & `/api/kahoot`** memiliki alur identik; hanya nama field cache (`pin` vs `link`) dan path upstream berbeda. Urutan: auth → lookup lisensi → cek status → device binding → cache → upstream → upsert cache → log usage → return.
  - Cache lookup dilakukan **setelah** binding, jadi cache hit tetap memperbarui `last_seen`/binding.
  - `pin`/`link` **tidak di-URL-encode** saat ditempel ke URL upstream (potensi path injection; lihat §13).
  - Cache hit mengembalikan `json.loads(cached.response_data)`.
  - Cache miss: pilih akun CN (akun ter-link & active, fallback akun active pertama; 500 jika tidak ada), lalu:
    - Quizizz: `GET https://api.cheatnetwork.eu/quizizz/{pin}/answers`
    - Kahoot: `GET https://api.cheatnetwork.eu/kahoot/{link}/answers`
    - Header `Cookie: token=<cookie_token>`, timeout 20 detik, memakai `cn_get` (curl_cffi impersonate).
  - Upsert cache: jika baris ada → update `response_data` + `updated_at`; jika tidak → insert. Lalu commit. Lalu `log_usage(..., 200)` (commit kedua).
  - `HTTPException` (404/403/409/500/502) di-log dengan status aslinya lalu di-raise ulang.
  - `requests.RequestException` dari upstream → `log_usage(..., 500)` → `HTTPException(500, "Gagal ambil data: {str(e)}")`. **Artinya HTTP 4xx/5xx dari upstream juga menjadi 500**, karena `cn_raise_for_status` melempar `RequestException`.
  - Jika `cached.updated_at` NULL → `datetime.utcnow() - None` → `TypeError` → 500 (kolom memang nullable; lihat §6).

### 2.2 Endpoint admin — prefix `/api/admin`

Semua endpoint **kecuali `POST /auth`** memakai dependency `verify_api_key`: header `x-api-key` harus **sama persis** dengan env `API_KEY`.

- Header tidak dikirim → FastAPI `APIKeyHeader(auto_error=True)` → **403** `{"detail":"Not authenticated"}`.
- Header salah → **403** `{"detail":"Unauthorized"}`.
- Perbandingan string biasa (bukan constant-time).

| # | Method | Path | Input | Sukses | Error yang mungkin |
|---|--------|------|-------|--------|--------------------|
| 6 | POST | `/api/admin/auth` | body `{username, password}` | `{"api_key": "<API_KEY>"}` | 401 kredensial salah; 422 body invalid |
| 7 | GET | `/api/admin/cheatnetwork/me` | – | JSON mentah dari CN `/auth/me` | 404 tidak ada akun active; 502 network/non-JSON; status upstream ≥400 diteruskan |
| 8 | GET | `/api/admin/cheatnetwork/accounts` | – | array hasil `serialize_cheatnetwork_account` (tanpa token) | 200 (remote error per akun ditangkap menjadi `ok:false`) |
| 9 | GET | `/api/admin/cheatnetwork/accounts/options` | – | array sama + `label` `"{name} ({uses}/{max_uses})"`, hanya akun active | sama |
| 10 | GET | `/api/admin/cheatnetwork/accounts/{account_id}` | path int | hasil serialisasi **termasuk `cookie_token`** | 404; 422 path bukan int |
| 11 | POST | `/api/admin/cheatnetwork/accounts` | body `{name, cookie_token, active}` | `{"msg":"Akun CheatNetwork ditambahkan","id":N}` | 400 name/token kosong setelah strip; 422 body invalid |
| 12 | PUT | `/api/admin/cheatnetwork/accounts/{account_id}` | path int + body sama | `{"msg":"Akun CheatNetwork diupdate"}` | 404; 400 kosong; 422 |
| 13 | DELETE | `/api/admin/cheatnetwork/accounts/{account_id}` | path int | `{"msg":"Akun CheatNetwork dihapus","unlinked_licenses":N}` | 404; 422 |
| 14 | GET | `/api/admin/stats/dashboard` | – | 12 field agregat (lihat §2.3) | 500 DB |
| 15 | GET | `/api/admin/stats/revenue` | – | array `{date,total,count}` 30 hari | 500 |
| 16 | GET | `/api/admin/stats/usage` | – | array `{date,endpoint,count}` 14 hari | 500 |
| 17 | GET | `/api/admin/stats/top-users` | – | array `{code,count}` max 10, bulan berjalan | 500 |
| 18 | GET | `/api/admin/licenses` | – | array hasil `serialize_license` (10 field) | 500 |
| 19 | POST | `/api/admin/licenses` | body `LicenseCreate` | `{"msg":"License berhasil ditambahkan","id":N}` | 400 duplikat; 400 akun CN tidak ada; 422; **500** tanggal invalid / DB |
| 20 | PUT | `/api/admin/licenses/{code}` | path code + body `LicenseCreate` | `{"msg":"License diupdate"}` | 404; 400 akun tidak ada; 422; **500** tanggal invalid |
| 21 | DELETE | `/api/admin/licenses/{code}` | path | `{"msg":"License dihapus"}` | 404 |
| 22 | POST | `/api/admin/licenses/{code}/reset-device` | path | `{"msg":"...","previous_device":...}` | 404; 400 belum ter-bind |
| 23 | GET | `/api/admin/licenses/{code}/device` | path | `{code,is_bound,device_id,device_name,bound_at,last_seen}` | 404 |
| 24 | GET | `/api/admin/cache/quizizz` | – | array `{id,pin,updated_at}` | 500 |
| 25 | DELETE | `/api/admin/cache/quizizz/{pin}` | path | `{"msg":"Cache dihapus"}` | 404 |
| 26 | DELETE | `/api/admin/cache/quizizz` | – | `{"msg":"Semua cache Quizizz dihapus"}` | 500 |
| 27 | GET | `/api/admin/cache/kahoot` | – | array `{id,pin,updated_at}` | 500 |
| 28 | DELETE | `/api/admin/cache/kahoot/{pin}` | path | `{"msg":"Cache dihapus"}` | 404 |
| 29 | DELETE | `/api/admin/cache/kahoot` | – | `{"msg":"Semua cache Kahoot dihapus"}` | 500 |
| 30 | GET | `/api/admin/sales` | – | array 8 field penjualan | 500 |
| 31 | POST | `/api/admin/sales` | body `SaleCreate` | `{"msg":"Penjualan dicatat","id":N}` | 422 |
| 32 | DELETE | `/api/admin/sales/{sale_id}` | path int | `{"msg":"Dihapus"}` | 404; 422 |
| 33 | GET | `/api/admin/usage?limit=` | query int (default 200) | array 6 field usage log | 500 (mis. limit negatif di PostgreSQL) |
| 34 | DELETE | `/api/admin/usage` | – | `{"msg":"Usage log dibersihkan"}` | 500 |

**Route order yang kritis:** `/cheatnetwork/accounts/options` (static) dideklarasikan **sebelum** `/cheatnetwork/accounts/{account_id}` (dynamic) di `admin_router.py`, sehingga `GET .../options` tidak dianggap `account_id="options"`. Di Rust (axum) static segment juga diprioritaskan, tetapi kedua route tetap harus dideklarasikan dan path param `int` harus tetap menolak `"options"` secara konsisten.

### 2.3 Bentuk response agregat & serialisasi

**Dashboard** (`GET /stats/dashboard`):

```json
{
  "total_licenses": 0, "active_licenses": 0, "expired_licenses": 0,
  "inactive_licenses": 0, "bound_licenses": 0,
  "total_revenue": 0, "month_revenue": 0, "total_sales": 0,
  "usage_today": 0, "usage_total": 0,
  "cache_quizizz": 0, "cache_kahoot": 0
}
```

**`serialize_license`** (dipakai `GET /licenses`; **bukan** response model, jadi semua field selalu ada):

```json
{
  "id": 1, "code": "...", "owner": "...",
  "expired": "2026-01-01",          // str(date), "None" jika NULL
  "active": true, "status": "AKTIF", // TIDAK AKTIF | EXPIRED | AKTIF
  "device_id": null, "device_name": null,
  "bound_at": null,                  // str(datetime) atau null (cek eksplisit)
  "last_seen": null,
  "is_bound": false,
  "cheatnetwork_account_id": 1,
  "cheatnetwork_account_name": "..." // relasi lazy-load; null jika tidak ada
}
```

Format `str(datetime)` Python = `"YYYY-MM-DD HH:MM:SS[.ffffff]"` (**spasi**, bukan `T`, tanpa timezone). Microsecond hanya muncul jika ≠ 0.

**`serialize_cheatnetwork_account`**:

```json
{
  "id": 1, "name": "...", "user_id": "..." atau null,
  "active": true, "license_count": 0,
  "usage": {"uses": 0, "max_uses": 0, "uses_left": 0, "timestamp": null},
  "display_name": "...", "ok": true, "error": null,
  "cookie_token": "..."   // hanya jika include_token=true
}
```

- `include_usage=true` default → **setiap akun memicu HTTP call ke CN** (timeout 15 detik). List 10 akun bisa memakan 150 detik. `include_token=true` hanya untuk `GET /accounts/{id}`.
- Side effect: jika `user_id` dari CN berbeda, `account.user_id` di-update dan `db.commit()` **saat GET**.
- `ok:false` + `error` diisi jika `fetch_cheatnetwork_me` melempar `HTTPException`; endpoint list tetap 200.

**Cache list**: `{"id": N, "pin": "...", "updated_at": str(i.updated_at)}` → jika NULL menjadi **string `"None"`** (perilaku Python), bukan `null`.

**Sales list**: 8 field; `created_at` = `str(datetime)`.

**Usage list**: 6 field; `created_at` = `str(datetime)`.

**`/api/check`** (response model): `expired` diserialisasi Pydantic sebagai `YYYY-MM-DD`; field lain persis tipe. Response model memfilter field ekstra dan memvalidasi; jika `expired` NULL → `ResponseValidationError` → 500.

---

## 3. Request/Response Schema (Pydantic)

Semua di `app/schemas.py` (kecuali catatan). Proyek memakai Pydantic v2 (indikasi `class Config: from_attributes = True`).

| Schema | Field | Tipe | Catatan |
|--------|-------|------|---------|
| `LicenseBase` | `code` | str | required |
| | `owner` | str | required |
| | `expired` | `date` | required |
| | `active` | bool | required |
| `LicenseResponse(LicenseBase)` | `status` | str | + `from_attributes=True`; dipakai `GET /api/check/{token}` |
| `LicenseCreate` | `code` | str | required (juga pada update; tidak dipakai untuk rename) |
| | `owner` | str | required |
| | `expired` | **str** | required; di-parse manual `%Y-%m-%d` |
| | `active` | bool | required |
| | `cheatnetwork_account_id` | `Optional[int]` = None | None → auto-pilih akun active pertama |
| `LoginRequest` | `username`, `password` | str | required |
| `CheatNetworkAccountCreate` | `name`, `cookie_token` | str | required; di-strip; token `removeprefix("token=")` lalu strip |
| | `active` | bool = True | default true |
| `SaleCreate` | `license_code`, `owner` | str | required |
| | `amount` | int | required |
| | `phone`, `payment_method` | str | required |
| | `notes` | `Optional[str]` = None | |

Tidak ada schema untuk:
- Response `serialize_license`, `serialize_cheatnetwork_account`, stats, cache, sales, usage, dan seluruh response publik selain `/check` → **bentuknya literal dict** (tidak divalidasi/filter). Untuk migrasi, kontrak harus diambil dari implementasi, bukan diasumsikan dari nama.
- Body `SaleLog`: dibuat via `SaleLog(**data.dict())`; nama field Pydantic harus sama dengan kolom model.

Schema response upstream CheatNetwork **tidak didefinisikan** (U-08). Field yang dibaca: `usage.maxUses`, `usage.uses`, `usage.usesLeft`, `usage.timestamp`, `userId`, `_displayName`, `username`, `detail`, `message`.

---

## 4. Pemetaan Modul Python → Modul Rust

### 4.1 Pemetaan per modul

| Python | Isi / tanggung jawab | Usulan modul Rust |
|--------|----------------------|--------------------|
| `main.py` | bootstrap, startup validation, create_all, middleware, router mounting | `src/main.rs` |
| `app/config.py` | env loading, konstanta | `src/config.rs` |
| `app/database.py` | engine/pool/session/Base | `src/db.rs` (+ `src/state.rs` untuk `PgPool` + config di `AppState`) |
| `app/models.py` | 6 ORM model | `src/models/{license,cheatnetwork_account,cache,sale,usage}.rs`, `src/models/mod.rs` |
| `app/schemas.py` (Pydantic) | request/response DTO | `src/schemas/{auth,license,cheatnetwork,sale}.rs`, `src/schemas/mod.rs` |
| `app/schemas.py` (`ProxyHeadersMiddleware`) | override scheme dari `x-forwarded-proto` | `src/middleware/proxy_headers.rs` |
| `app/dependencies.py::get_db` | session per request | pool via `State<AppState>` (sqlx tidak butuh session object); transaksi eksplisit per handler |
| `app/dependencies.py::verify_api_key` | validasi `x-api-key` | extractor `src/extractors/api_key.rs` (impl `FromRequestParts`) |
| `app/dependencies.py::log_usage` | insert usage log, swallow error | `src/services/usage_log.rs` |
| `app/dependencies.py::number_or_zero` | konversi int toleran | `src/util/number.rs` |
| `app/routers/api_router.py` | 5 endpoint publik | `src/routes/public/{status,check,logout,quizizz,kahoot}.rs` + `mod.rs` |
| `app/routers/admin_router.py` | 29 endpoint admin | `src/routes/admin/{auth,cheatnetwork,stats,licenses,cache,sales,usage}.rs` + `mod.rs` |
| `app/services/license_service.py` | lookup, status, serialize | `src/services/license.rs` |
| `app/services/device_binding_service.py` | derivasi device id, bind/validasi | `src/services/device_binding.rs` |
| `app/services/cheatnetwork_service.py` | pilih akun, `/auth/me`, snapshot, serialize, resolve account id | `src/services/cheatnetwork.rs` |
| `app/services/http_client.py` | HTTP client CN + error normalization | `src/clients/cheatnetwork.rs` (rquest/impersonate) + `src/clients/error.rs` |
| `requirements.txt` | dependency Python | `Cargo.toml` |
| `.env` | secret/config | `.env` (key sama) + dokumentasi |
| `Base.metadata.create_all` | auto-create tabel | **tidak** diporting otomatis; pakai DB existing atau `sqlx::migrate!` (keputusan U-04) |

### 4.2 Usulan struktur crate

```text
src/
├── main.rs                 # tokio::main, config load, pool, middleware, router
├── config.rs               # struct Config + validasi startup
├── state.rs                # AppState { pool, config }
├── db.rs                   # koneksi, pool options
├── error.rs                # ApiError enum -> Response {"detail": ...} / status mapping
├── extractors/
│   ├── api_key.rs          # x-api-key (admin)
│   └── bearer.rs           # parsing Authorization untuk endpoint publik (perilaku parity)
├── middleware/
│   └── proxy_headers.rs    # set scheme https dari x-forwarded-proto
├── models/                 # struct FromRow (bukan ORM)
├── schemas/                # struct Deserialize/Serialize
├── routes/
│   ├── mod.rs              # Router::new().nest("/api", public).nest("/api/admin", admin)
│   ├── public/...
│   └── admin/...
├── services/
│   ├── license.rs
│   ├── device_binding.rs
│   ├── cheatnetwork.rs
│   └── usage_log.rs
├── clients/
│   ├── cheatnetwork.rs     # rquest Client + impersonate chrome131
│   └── http_error.rs       # challenge detection, snippet, non-JSON -> 502
└── util/
    ├── number.rs
    └── text.rs             # truncate by chars, whitespace join, strip
```

### 4.3 Keputusan ORM/query layer

Dua opsi:

| Opsi | Kelebihan | Kekurangan | Rekomendasi |
|------|-----------|------------|-------------|
| **sqlx** (query string + `FromRow`) | Cocok dengan query agregat/`GROUP BY` yang sudah ada; kontrol SQL penuh; compile-time check opsional; ringan | Tidak ada relationship lazy-load otomatis; semua JOIN ditulis manual; query dinamis (ORDER BY, LIMIT) perlu `QueryBuilder` | **Direkomendasikan** karena mayoritas endpoint adalah query eksplisit dan agregat |
| **SeaORM** | Mirip SQLAlchemy (entity/relation, lazy/eager load); identifier ber-quote otomatis (membantu `"CacheQuizizz"`) | Abstraksi lebih berat; agregat tetap perlu raw SQL; versi/API berubah | Alternatif jika ingin model relation seperti Python |

Apa pun pilihannya, **DTO response harus eksplisit** agar bentuk JSON identik (termasuk field `null` yang selalu ada dan `str(None)` → `"None"` jika memilih parity penuh).

---

## 5. Dependency Rust yang Dibutuhkan

Versi di bawah adalah *starting point*; **wajib dicek versi terbaru/compatibel saat implementasi** (U-09).

| Crate | Versi indikatif | Fungsi | Catatan migrasi |
|-------|-----------------|--------|-----------------|
| `axum` | 0.8.x | HTTP framework, routing, extractor | Padanan FastAPI; static route prioritas di atas dynamic |
| `tokio` | 1.x (`full`) | async runtime | FastAPI sync handler berjalan di threadpool; Rust sepenuhnya async |
| `tower` | 0.5.x | middleware/service | Untuk layer CORS/timeout |
| `tower-http` | 0.6.x (`cors`, `trace`, `timeout`, `limit`) | CORS, tracing, body limit | `CorsLayer` + `AllowOrigin::mirror_request()` untuk meniru Starlette |
| `serde` | 1.x (`derive`) | serialisasi/deserialisasi | — |
| `serde_json` | 1.x | JSON upstream/downstream | Aktifkan feature **`preserve_order`** jika urutan key upstream harus dipertahankan (Python dict insertion-order) |
| `sqlx` | 0.8.x (`runtime-tokio`, `tls-rustls`, `postgres`, `chrono`, `macros`, `migrate` opsional) | PostgreSQL driver + pool | Normalisasi URL `postgresql+psycopg2://` → `postgres://` (U-05) |
| `chrono` | 0.4.x (`serde`) | `NaiveDate`, `NaiveDateTime`, `Utc` | Semua timestamp Python **naive**; jangan langsung ganti ke `DateTime<Utc>` |
| `dotenvy` | 0.15.x | load `.env` | Default cwd; python-dotenv mencari dari file (lihat §13) |
| `thiserror` | 2.x | error domain | Untuk mapping `ApiError` |
| `anyhow` | 1.x | error internal startup | — |
| `tracing` + `tracing-subscriber` | 0.1 / 0.3 (`env-filter`) | logging | Uvicorn punya access log; axum perlu `TraceLayer` |
| `rquest` **atau** `wreq` | cek versi terbaru | HTTP client dengan **TLS/HTTP2 impersonation** | Pengganti `curl_cffi` (`impersonate=chrome131`). Ini dependency paling kritis; alternatif: binding `curl-impersonate` via crate `curl` (fitur impersonate) |
| `reqwest` | 0.12.x (`json`, `rustls-tls`) | HTTP client biasa | Untuk `/api/status` (mirip `requests`) dan/atau fallback tanpa impersonation |
| `sha2` | 0.10.x | SHA-256 device id | Output hex, ambil 32 karakter pertama |
| `hex` | 0.4.x | encoding hex | — |
| `subtle` | 2.x | perbandingan API key constant-time | Opsional; perilaku response tetap sama |
| `serde_with` | 3.x | format datetime custom | Jika perlu meniru `str(datetime)` Python persis |
| `chrono-tz` | 0.10.x | timezone lokal | Hanya jika memutuskan mempertahankan `date.today()` berbasis TZ server |
| `tower-governor` | cek versi | rate limiting | Tidak ada di Python; **jangan** tambahkan saat parity (bisa mengubah status 429) |
| `mimalloc` | 0.1.x | allocator | Opsional, performa |
| `secrecy` | 0.10.x | secret wrapper | Opsional |
| `uuid` | 1.x | — | Tidak dibutuhkan; tidak ada kolom UUID |
| `wiremock` / `mockito` (dev) | — | mock upstream CN | Untuk integration test |
| `insta` (dev) | — | snapshot response parity | Berguna untuk membandingkan JSON |

**Tidak diperlukan**: ORM wajib, Redis, message queue, auth JWT crate, multipart, websocket, static file serving.

---

## 6. Database Schema & Query

### 6.1 Asumsi & DDL

- Database: **PostgreSQL** (`DATABASE_URL` berprefix `postgresql+psycopg2://`).
- Skema dibuat otomatis oleh `Base.metadata.create_all` (bukan migrasi). DDL di bawah adalah aproksimasi; **nama index/constraint aktual harus diintrospeksi dari DB** (U-04).
- Semua `DateTime` adalah **TIMESTAMP WITHOUT TIME ZONE** (naive). `Date` = DATE. `String(n)` = VARCHAR(n). `Text` = TEXT.
- Kolom tanpa `nullable=False` **nullable** di DDL, walaupun secara bisnis wajib. Ini penting: `licenses.code/owner/expired/active`, `Cache*.pin/updated_at`, `sale_logs.*`, `usage_logs.*` semuanya nullable di level DB.
- Tidak ada `ON DELETE CASCADE` pada FK lisensi → akun CN.

```sql
CREATE TABLE licenses (
    id                       SERIAL NOT NULL,
    code                     VARCHAR(100),
    owner                    VARCHAR(100),
    expired                  DATE,
    active                   BOOLEAN,
    device_id                VARCHAR(200),
    device_name              VARCHAR(200),
    bound_at                 TIMESTAMP WITHOUT TIME ZONE,
    last_seen                TIMESTAMP WITHOUT TIME ZONE,
    cheatnetwork_account_id  INTEGER REFERENCES cheatnetwork_accounts(id),
    PRIMARY KEY (id)
);
CREATE UNIQUE INDEX ix_licenses_code ON licenses (code);

CREATE TABLE cheatnetwork_accounts (
    id           SERIAL NOT NULL,
    name         VARCHAR(100) NOT NULL,
    cookie_token TEXT NOT NULL,
    user_id      VARCHAR(100),
    active       BOOLEAN DEFAULT TRUE,
    created_at   TIMESTAMP WITHOUT TIME ZONE DEFAULT now(),
    updated_at   TIMESTAMP WITHOUT TIME ZONE DEFAULT now(),
    PRIMARY KEY (id)
);

-- NAMA TABEL MIXED-CASE: WAJIB DI-QUOTE DI SQL
CREATE TABLE "CacheQuizizz" (
    id            SERIAL NOT NULL,
    pin           VARCHAR,
    response_data TEXT,
    updated_at    TIMESTAMP WITHOUT TIME ZONE,
    PRIMARY KEY (id)
);
CREATE UNIQUE INDEX "ix_CacheQuizizz_pin" ON "CacheQuizizz" (pin);

CREATE TABLE "CacheKahoot" (
    id            SERIAL NOT NULL,
    pin           VARCHAR,
    response_data TEXT,
    updated_at    TIMESTAMP WITHOUT TIME ZONE,
    PRIMARY KEY (id)
);
CREATE UNIQUE INDEX "ix_CacheKahoot_pin" ON "CacheKahoot" (pin);

CREATE TABLE sale_logs (
    id             SERIAL NOT NULL,
    license_code   VARCHAR(100),
    owner          VARCHAR(100),
    amount         INTEGER DEFAULT 0,
    phone          VARCHAR(20),
    payment_method VARCHAR(50),
    notes          TEXT,
    created_at     TIMESTAMP WITHOUT TIME ZONE DEFAULT now(),
    PRIMARY KEY (id)
);
CREATE INDEX ix_sale_logs_license_code ON sale_logs (license_code);

CREATE TABLE usage_logs (
    id           SERIAL NOT NULL,
    license_code VARCHAR(100),
    endpoint     VARCHAR(50),
    pin          VARCHAR(200),
    status_code  INTEGER DEFAULT 200,
    created_at   TIMESTAMP WITHOUT TIME ZONE DEFAULT now(),
    PRIMARY KEY (id)
);
CREATE INDEX ix_usage_logs_license_code ON usage_logs (license_code);
```

Catatan DDL:

- `id` juga mendapat index redundan karena `index=True` + primary key (nama `ix_*_id`), tidak fungsional.
- `active` pada ORM `Boolean` tanpa `nullable=False`; default `True` hanya **Python-side** (`CheatNetworkAccount.active`), tidak ada `DEFAULT` DB. Insert via SQL mentah tanpa `active` akan menghasilkan NULL.
- `amount` default 0 dan `status_code` default 200 juga **Python-side** (tidak ada DB default).
- `created_at`/`updated_at` memakai `server_default=now()` (waktu **timezone session DB**), sedangkan `log_usage()` mengirim `datetime.utcnow()` eksplisit (UTC). Jadi:
  - `usage_logs.created_at` = UTC dari aplikasi.
  - `sale_logs.created_at`, `cheatnetwork_accounts.created_at/updated_at` = `now()` PostgreSQL.
  - Filter chart memakai `datetime.utcnow()`.
  - **Jika timezone server DB bukan UTC, data antar tabel dan filter tidak konsisten.** (U-07)
- `licenses.expired` DATE; bisnis memakai `date.today()` (tz server aplikasi) untuk status; query dashboard memakai `date.today()` Python lalu membandingkan di SQL.
- Tabel cache tidak memiliki FK/relasi.

### 6.2 Katalog query per operasi

**Lisensi**

```sql
-- GET /api/check/{token}, /api/logout, /api/quizizz, /api/kahoot
SELECT * FROM licenses WHERE code = $1 LIMIT 1;

-- GET /admin/licenses
SELECT * FROM licenses ORDER BY id DESC;
-- + lazy-load nama akun untuk tiap lisensi:
SELECT * FROM cheatnetwork_accounts WHERE id = $1;   -- N+1

-- POST /admin/licenses
SELECT id FROM licenses WHERE code = $1 LIMIT 1;      -- cek duplikat
INSERT INTO licenses (code, owner, expired, active, cheatnetwork_account_id)
VALUES ($1, $2, $3, $4, $5) RETURNING id;

-- PUT /admin/licenses/{code}
SELECT * FROM licenses WHERE code = $1 LIMIT 1;
UPDATE licenses SET owner=$1, expired=$2, active=$3, cheatnetwork_account_id=$4
WHERE code=$5;

-- DELETE /admin/licenses/{code}
SELECT * FROM licenses WHERE code = $1 LIMIT 1;
DELETE FROM licenses WHERE id = $1;

-- POST /admin/licenses/{code}/reset-device
SELECT * FROM licenses WHERE code = $1 LIMIT 1;
UPDATE licenses SET device_id=NULL, device_name=NULL, bound_at=NULL WHERE id=$1;
-- CATATAN: last_seen TIDAK direset (berbeda dari /api/logout)

-- GET /admin/licenses/{code}/device
SELECT * FROM licenses WHERE code = $1 LIMIT 1;

-- Device binding (check/quizizz/kahoot)
UPDATE licenses SET device_id=$1, device_name=$2, bound_at=$3, last_seen=$3 WHERE id=$4;
-- atau hanya:
UPDATE licenses SET last_seen=$1 WHERE id=$2;
```

**CheatNetwork account**

```sql
-- Pilih akun untuk lisensi:
SELECT * FROM cheatnetwork_accounts
WHERE id = $license_account_id AND active = TRUE LIMIT 1;
-- fallback:
SELECT * FROM cheatnetwork_accounts WHERE active = TRUE ORDER BY id LIMIT 1;

-- GET /admin/cheatnetwork/me
SELECT * FROM cheatnetwork_accounts WHERE active = TRUE ORDER BY id LIMIT 1;

-- GET /admin/cheatnetwork/accounts
SELECT * FROM cheatnetwork_accounts ORDER BY id;

-- GET /admin/cheatnetwork/accounts/options
SELECT * FROM cheatnetwork_accounts WHERE active = TRUE ORDER BY id;

-- GET /admin/cheatnetwork/accounts/{id}
SELECT * FROM cheatnetwork_accounts WHERE id = $1 LIMIT 1;

-- POST
INSERT INTO cheatnetwork_accounts (name, cookie_token, active, user_id)
VALUES ($1, $2, $3, NULL) RETURNING id;

-- PUT
UPDATE cheatnetwork_accounts SET name=$1, cookie_token=$2, active=$3, updated_at=$4
WHERE id=$5;

-- DELETE (dalam satu transaksi/commit)
SELECT COUNT(*) FROM licenses WHERE cheatnetwork_account_id = $1;
UPDATE licenses SET cheatnetwork_account_id = NULL WHERE cheatnetwork_account_id = $1;
DELETE FROM cheatnetwork_accounts WHERE id = $1;

-- Jumlah lisensi per akun (serialisasi)
SELECT COUNT(*) FROM licenses WHERE cheatnetwork_account_id = $1;

-- Side effect serialize: jika userId CN berbeda
UPDATE cheatnetwork_accounts SET user_id=$1 WHERE id=$2;

-- resolve_cheatnetwork_account_id(None)
SELECT * FROM cheatnetwork_accounts WHERE active = TRUE ORDER BY id LIMIT 1;
-- resolve dengan ID eksplisit
SELECT * FROM cheatnetwork_accounts WHERE id = $1 LIMIT 1;
```

**Cache**

```sql
-- GET /api/quizizz
SELECT * FROM "CacheQuizizz" WHERE pin = $1 LIMIT 1;
INSERT INTO "CacheQuizizz" (pin, response_data, updated_at) VALUES ($1,$2,$3);
UPDATE "CacheQuizizz" SET response_data=$1, updated_at=$2 WHERE id=$3;

-- GET /api/kahoot
SELECT * FROM "CacheKahoot" WHERE pin = $1 LIMIT 1;
INSERT INTO "CacheKahoot" (pin, response_data, updated_at) VALUES ($1,$2,$3);
UPDATE "CacheKahoot" SET response_data=$1, updated_at=$2 WHERE id=$3;

-- GET /admin/cache/{quizizz|kahoot}
SELECT * FROM "CacheQuizizz" ORDER BY updated_at DESC;
SELECT * FROM "CacheKahoot" ORDER BY updated_at DESC;

-- DELETE per pin
SELECT * FROM "CacheQuizizz" WHERE pin=$1 LIMIT 1;
DELETE FROM "CacheQuizizz" WHERE id=$1;

-- DELETE all
DELETE FROM "CacheQuizizz";
```

**Sales**

```sql
SELECT * FROM sale_logs ORDER BY created_at DESC;

INSERT INTO sale_logs (license_code, owner, amount, phone, payment_method, notes)
VALUES ($1,$2,$3,$4,$5,$6) RETURNING id;

SELECT * FROM sale_logs WHERE id=$1 LIMIT 1;
DELETE FROM sale_logs WHERE id=$1;
```

**Usage**

```sql
-- log_usage
INSERT INTO usage_logs (license_code, endpoint, pin, status_code, created_at)
VALUES ($1,$2,$3,$4,$5);

-- GET /admin/usage?limit=N
SELECT * FROM usage_logs ORDER BY created_at DESC LIMIT $1;

-- DELETE /admin/usage
DELETE FROM usage_logs;
```

**Statistik**

```sql
-- Dashboard (masing-masing query terpisah)
SELECT COUNT(*) FROM licenses;
SELECT COUNT(*) FROM licenses WHERE active = TRUE AND expired > $today;
SELECT COUNT(*) FROM licenses WHERE expired <= $today;
SELECT COUNT(*) FROM licenses WHERE active = FALSE;
SELECT COUNT(*) FROM licenses WHERE device_id IS NOT NULL;
SELECT COALESCE(SUM(amount), 0) FROM sale_logs;
SELECT COALESCE(SUM(amount), 0) FROM sale_logs WHERE created_at >= $first_day_midnight;
SELECT COUNT(*) FROM sale_logs;
SELECT COUNT(*) FROM usage_logs WHERE created_at >= $today_midnight;
SELECT COUNT(*) FROM usage_logs;
SELECT COUNT(*) FROM "CacheQuizizz";
SELECT COUNT(*) FROM "CacheKahoot";

-- Revenue chart (30 hari terakhir dari utcnow)
SELECT DATE(created_at) AS day, SUM(amount) AS total, COUNT(id) AS count
FROM sale_logs WHERE created_at >= $since
GROUP BY DATE(created_at) ORDER BY day;

-- Usage chart (14 hari terakhir)
SELECT DATE(created_at) AS day, endpoint, COUNT(id) AS count
FROM usage_logs WHERE created_at >= $since
GROUP BY DATE(created_at), endpoint ORDER BY day;

-- Top users (bulan berjalan)
SELECT license_code, COUNT(id) AS count
FROM usage_logs WHERE created_at >= $first_day_midnight
GROUP BY license_code ORDER BY count DESC LIMIT 10;
```

### 6.3 Transaksi, konsistensi, dan pool

- **Tidak ada** `BEGIN/COMMIT` lintas operasi; handler melakukan commit per langkah:
  - Quizizz/Kahoot: `UPDATE/INSERT cache` commit → `log_usage` commit. Jika log gagal, data cache tetap tersimpan (log menelan error).
  - Delete akun CN: count → update lisensi → delete akun → satu commit.
  - List akun: remote call + potensi `UPDATE user_id` + commit (write saat GET).
- Pool Python: 5 + overflow 10 = **15 koneksi**. `pool_pre_ping=True` → di sqlx gunakan opsi test koneksi (mis. `test_before_acquire(true)`) atau `before_acquire` ping.
- `autocommit=False`, `autoflush=False`: SQLAlchemy menunda flush; perilaku ini tidak perlu ditiru persis, tetapi urutan query harus dijaga (mis. `resolve_account` sebelum insert lisensi).
- Semua query memakai parameter binding (aman dari SQL injection) kecuali interpolasi `pin`/`link` ke **URL upstream** (bukan SQL).
- `ORDER BY "day"` pada chart memakai alias string; di Rust tulis eksplisit `ORDER BY DATE(created_at)`.

---

## 7. Authentication & Authorization

### 7.1 Publik (lisensi)

Alur efektif:

```text
if Authorization header absent:
    -> 401 {"detail":"Unauthorized"}          # logout, quizizz, kahoot
token = authorization.replace("Bearer ", "").strip()
lic = SELECT * FROM licenses WHERE code = token
if not lic: -> 404 {"detail":"Token tidak valid"}
status = license_status(lic)
if status != "AKTIF": -> 403 {"detail":"Token tidak aktif / expired"}   # quizizz/kahoot
```

`/api/check/{token}` tidak memakai header Authorization; token di path. `/api/status` sama sekali tanpa auth.

**Tidak ada**:
- validasi format token (bisa string apa pun),
- masa berlaku sesi/token (token = kode lisensi permanen),
- rate limiting / brute-force protection,
- pencatatan IP,
- otorisasi berbasis peran (semua pemegang lisensi setara).

**Device binding** (`app/services/device_binding_service.py`):

```python
def extract_device_info(authorization, x_device_id, user_agent):
    if x_device_id and x_device_id.strip():
        did = x_device_id.strip()
    else:
        did = sha256(f"{authorization}||{user_agent or ''}".encode()).hexdigest()[:32]
    dname = (user_agent or "Unknown")[:120]
    return did, dname

def validate_and_bind_device(lic, device_id, device_name, db):
    now = utcnow()
    if not lic.device_id:
        lic.device_id = device_id; lic.device_name = device_name
        lic.bound_at = now; lic.last_seen = now; commit(); return
    if lic.device_id == device_id:
        lic.last_seen = now; commit(); return
    raise HTTPException(409, "Token sudah digunakan di perangkat lain. Hubungi admin untuk reset.")
```

Implikasi:

- Device ID adalah **identitas client yang dikirim sendiri** (`x-device-id`) atau hash dari `Authorization + User-Agent`. Client bisa mengganti `x-device-id` untuk menghindari 409, tetapi binding pertama menang sampai di-reset admin.
- `authorization` yang di-hash adalah nilai mentah header (termasuk prefix `Bearer `); untuk `/api/check`, yang dipakai adalah string `f"Bearer {token}"`.
- Binding terjadi pada `GET /api/check` dan proxy, bukan pada login.
- `last_seen` di-update pada setiap request sukses (termasuk cache hit).
- Reset admin mengosongkan `device_id/device_name/bound_at`, **tetapi tidak** `last_seen` (inkonsisten dengan logout — U-10).
- Tidak ada TTL binding.

### 7.2 Admin

```text
POST /api/admin/auth {username,password}
  == ADMIN_USER && == ADMIN_PASS -> 200 {"api_key": API_KEY}
  else -> 401 {"detail":"Username atau password salah"}

Semua endpoint admin lain:
  header x-api-key == API_KEY -> lanjut
  header ada tapi salah       -> 403 {"detail":"Unauthorized"}
  header tidak ada            -> 403 {"detail":"Not authenticated"}   # APIKeyHeader auto_error
```

- `API_KEY` yang sama dikembalikan ke client dan dipakai sebagai kredensial admin. Tidak ada expiry, rotasi, session, atau logout admin.
- `LoginRequest` tidak memiliki rate limit/lockout.
- `admin_router.py` juga mendefinisikan `api_key_header = APIKeyHeader(name="x-api-key", auto_error=False)` yang **tidak dipakai** (dead code) — dependency aktif ada di `dependencies.py` (`auto_error=True`).
- **Tidak ada authorization granular**; semua admin bisa melakukan semua operasi, termasuk membaca `cookie_token` akun CN (`GET /accounts/{id}`).
- Perbandingan API key non-constant-time (potensi timing attack, risiko rendah).
- Admin login menerima kredensial mentah dari env; tidak ada hashing password.

---

## 8. Middleware & Startup Behavior

| Middleware | Implementasi | Perilaku | Padanan Rust |
|------------|--------------|----------|--------------|
| CORS | `CORSMiddleware(allow_origins=["*"], allow_credentials=True, allow_methods=["*"], allow_headers=["*"])` | Semua origin diizinkan; karena credentials=true, Starlette **memantulkan origin** (bukan `*`) dan mengirim `Access-Control-Allow-Credentials: true`; preflight menjawab method/header yang diminta | `tower_http::cors::CorsLayer` dengan `AllowOrigin::mirror_request()`, `allow_credentials(true)`, `allow_methods(Any)`, `allow_headers(Any)` |
| TrustedHost | `allowed_hosts=["*"]` | Tidak membatasi host | Tidak perlu; atau `tower_http` tidak punya padanan langsung |
| ProxyHeaders (custom) | `schemas.py` | Hanya set `scope["scheme"]="https"` jika `x-forwarded-proto: https`; tidak memproses `x-forwarded-for`/`host` | Middleware kustom yang mengubah `Uri` scheme (atau cukup diabaikan karena aplikasi tidak memakai scheme) |
| Uvicorn access log | default | Log request standar | `tower_http::trace::TraceLayer` |
| Docs | `docs_url=None, redoc_url=None, openapi_url=None` | `/docs`, `/redoc`, `/openapi.json` → 404 | Jangan mount Swagger/OpenAPI, atau mount di path terpisah (keputusan) |
| Redirect slash | default `redirect_slashes=True` | `/api/status/` → 307 ke `/api/status` | Axum tidak redirect; perlu route/ middleware jika parity dibutuhkan |
| HEAD | FastAPI route GET **tidak** otomatis HEAD | `HEAD /api/status` → 405 | Axum `get()` otomatis melayani HEAD → perbedaan status |
| 405 | FastAPI | `{"detail":"Method Not Allowed"}` | Axum default body kosong; perlu custom fallback untuk parity |
| Body limit | Starlette tidak membatasi body secara default | Body besar diterima | Axum default limit 2 MB (`DefaultBodyLimit`); sesuaikan/nonaktifkan |

Startup:

- Jika `API_KEY`/`ADMIN_USER`/`ADMIN_PASS` kosong → proses **gagal start** (`ValueError`). Di Rust lakukan validasi di `main` dan exit non-zero.
- `DATABASE_URL` kosong → `create_engine(None)` error saat startup.
- `Base.metadata.create_all` berjalan saat import; di Rust sebaiknya **tidak** melakukan DDL otomatis kecuali diputuskan (U-04).

---

## 9. External API Integrations

### 9.1 Ringkasan

| # | Pemakai | Method & URL | Header | Client | Timeout | Error mapping |
|---|---------|--------------|--------|--------|---------|---------------|
| E1 | `GET /api/status` | `GET https://dv4hack.vercel.app/api/quizizz?pin=762095` | `Authorization: Bearer <TEST_TOKEN>` | `requests` | 20 s | semua exception → `{"ok": false}` (HTTP 200) |
| E2 | `fetch_cheatnetwork_me` (`/admin/cheatnetwork/me`, serialisasi akun) | `GET https://api.cheatnetwork.eu/auth/me` | `Cookie: token=<cookie_token>` | `cn_get` (curl_cffi/requests) | 15 s | network → 502; non-JSON → 502; status ≥400 → status upstream diteruskan dengan `detail`/`message` |
| E3 | `GET /api/quizizz` | `GET https://api.cheatnetwork.eu/quizizz/{pin}/answers` | `Cookie: token=<cookie_token>` | `cn_get` | 20 s | HTTP error/non-2xx/network → 500 `"Gagal ambil data: ..."`; non-JSON → 502 |
| E4 | `GET /api/kahoot` | `GET https://api.cheatnetwork.eu/kahoot/{link}/answers` | `Cookie: token=<cookie_token>` | `cn_get` | 20 s | sama seperti E3 |

### 9.2 Detail `http_client.py` (paling kritis)

```python
IMPERSONATE = "chrome131"

_BROWSER_HEADERS = {
  "User-Agent": "Mozilla/5.0 ... Chrome/131.0.0.0 Safari/537.36",
  "Accept": "application/json, text/plain, */*",
  "Accept-Language": "en-US,en;q=0.9",
  "Accept-Encoding": "gzip, deflate",
}

def cn_get(url, headers=None, timeout=15):
    try:
        if curl_cffi available:
            return curl_cffi.requests.get(url, headers=headers, timeout=timeout,
                                          impersonate="chrome131")
        merged = {**_BROWSER_HEADERS, **(headers or {})}
        return requests.get(url, headers=merged, timeout=timeout)
    except curl_cffi.RequestException as e:
        raise requests.RequestException(str(e)) from e
```

Poin yang harus dipahami:

1. **Jika `curl_cffi` terpasang** (kasus produksi sesuai requirements), `_BROWSER_HEADERS` **tidak** dipakai. Hanya `Cookie` yang dikirim eksplisit; UA/Accept/Accept-Language/Accept-Encoding berasal dari profil impersonation `chrome131` milik curl_cffi. Padanan Rust harus memakai impersonation profile yang setara, bukan sekadar set header manual.
2. `curl_cffi` melakukan impersonation **TLS + HTTP/2 fingerprint**, yang diperlukan untuk melewati Cloudflare. `reqwest` biasa kemungkinan mendapat challenge halaman HTML.
3. Redirect: `requests`/`curl_cffi` mengikuti redirect secara default (maks. 10). Pastikan client Rust juga follow redirect.
4. Proxy environment (`HTTP_PROXY`/`HTTPS_PROXY`) otomatis dihormati `requests`; perilaku client Rust perlu diverifikasi.
5. Tidak ada connection reuse (tidak ada `Session`); setiap request membuat koneksi baru.
6. `cn_raise_for_status(res)`:
   - Dengan `curl_cffi`: `res.raise_for_status()` melempar `curl_cffi.HTTPError`, yang **bukan** `requests.RequestException`; kemudian dibungkus menjadi `requests.HTTPError` dengan pesan kustom `_describe_error` (mendeteksi Cloudflare challenge: `"just a moment"`, `"cf-chl"`, `"cf_chl"`, `"challenge-platform"`, `"enable javascript and cookies"`; snippet maks. 200 karakter hasil normalisasi whitespace).
   - Fallback `requests`: `HTTPError` adalah `requests.RequestException` → langsung di-re-raise dengan pesan standar requests (mis. `"500 Server Error: ..."`), **tanpa** deteksi challenge.
   - Artinya **detail error berbeda tergantung library yang aktif**. Saat migrasi pilih satu perilaku dan dokumentasikan.
7. `cn_json(res)`:
   - `res.json()`; jika `ValueError` → `HTTPException(502, detail=_not_json_detail(...))`.
   - Detail menyertakan status, content-type, snippet; jika challenge terdeteksi → pesan khusus "CheatNetwork menolak request dari server (Cloudflare challenge, HTTP ...)".
8. `fetch_cheatnetwork_me` **mem-parse JSON sebelum** memeriksa status:
   - JSON valid + status ≥400 → `detail = data.get("detail") or data.get("message") or fallback`; `HTTPException(status_code=res.status_code, detail=detail)`. `detail` bisa berupa objek/array (tidak dipaksa string).
   - JSON tidak valid → 502, bukan status upstream.
   - JSON berupa list (bukan dict) → `data.get` → `AttributeError` → 500 tak tertangani.
9. `timeout` hanya total request timeout, bukan connect/read terpisah.
10. `pin`/`link` ditempel langsung ke URL tanpa encoding.

### 9.3 Cloudflare & pilihan client Rust

- Rekomendasi utama: **`rquest`** (fork reqwest dengan impersonation) atau **`wreq`** dengan profile Chrome 131. API/versi berubah antar rilis → verifikasi saat implementasi (U-09).
- Alternatif: crate `curl` yang menautkan `curl-impersonate` (mendekati perilaku curl_cffi, tetapi butuh build native library di Windows/Linux).
- Wajib ada **fallback `reqwest`** untuk E1 (status), dan mungkin untuk lingkungan tanpa dukungan impersonation.
- Uji empiris wajib: panggil `/auth/me` dan endpoint answers dari IP/server target; cek bukan halaman challenge. Jika gagal, alternatifnya mempertahankan sidecar Python `curl_cffi` (arsitektur hybrid) — keputusan bisnis (U-11).

---

## 10. Environment Variables

File `.env` aktual berisi 5 key. Semua dibaca lewat `os.getenv`.

| Variable | Wajib | Dipakai di | Fungsi | Catatan |
|----------|-------|------------|--------|---------|
| `DATABASE_URL` | Ya (effectively) | `app/config.py` → `database.py` | Koneksi PostgreSQL | Format `postgresql+psycopg2://user:pass@host:port/db` — **tidak kompatibel langsung dengan sqlx/SeaORM** (harus `postgres://`), U-05 |
| `API_KEY` | Ya (divalidasi startup) | `config.py`, `dependencies.verify_api_key`, `admin_router.admin_login` | Kunci admin (`x-api-key`) dan nilai yang dikembalikan saat login | Secret; dibocorkan ke client admin |
| `ADMIN_USER` | Ya (divalidasi startup) | `admin_router.admin_login` | Username admin | Plaintext |
| `ADMIN_PASS` | Ya (divalidasi startup) | `admin_router.admin_login` | Password admin | Plaintext |
| `TEST_TOKEN` | Tidak divalidasi | `api_router.status` | Bearer token untuk health check eksternal | Jika kosong → header `Bearer None` |
| `CACHE_DURATION` | **Bukan env** | `config.py` | 999.999.999 detik (hardcoded) | Cache efektif permanen |
| `PORT`/`HOST` | Tidak dibaca aplikasi | – | – | Konfigurasi uvicorn di luar repo |
| `BASE_DIR` | Bukan env | `config.py` | Dead code | – |

Catatan operasional:

- `.env` berada di `OldFastAPIBackend/.env` dan seluruh folder di-`.gitignore`. File tetap ada di disk; jangan commit nilainya.
- `python-dotenv` `load_dotenv()` mencari `.env` relatif terhadap file pemanggil (`app/config.py`) ke atas, sehingga tidak bergantung cwd. `dotenvy::dotenv()` default **hanya cwd** → jalankan binary dari root proyek atau pakai path eksplisit.
- Environment variable proses tetap menang atas `.env`? `load_dotenv()` default `override=False` → env proses yang sudah ada **tidak ditimpa**. `dotenvy::dotenv()` juga tidak override. Konsisten.
- Untuk Rust, tambahkan env opsional: `RUST_LOG`, `HOST`/`PORT` (atau `BIND_ADDR`), `DATABASE_MAX_CONNECTIONS`, `HTTP_TIMEOUT_*`, `CHEATNETWORK_IMPERSONATE`. Ini **baru**, bukan perilaku lama.

---

## 11. Error Handling & HTTP Status Codes

### 11.1 Status code yang benar-benar dipakai

| Status | Kondisi (contoh) | Body |
|--------|------------------|------|
| 200 | semua sukses; `/api/status` selalu 200 | JSON |
| 400 | `logout` tanpa `x-device-id`; nama/token akun CN kosong; license duplikat; reset device saat belum bound; `cheatnetwork_account_id` eksplisit tidak ada | `{"detail": "..."}` |
| 401 | login admin salah; endpoint publik tanpa `Authorization`; upstream mengembalikan 401 (passthrough dari `/auth/me`) | `{"detail": "..."}` |
| 403 | API key salah (`"Unauthorized"`); API key tidak ada (`"Not authenticated"`); lisensi nonaktif/expired; logout device mismatch; upstream 403 (passthrough `/auth/me`) | `{"detail": "..."}` |
| 404 | token/lisensi tidak ditemukan; akun CN tidak ada; cache/sale tidak ada; tidak ada akun CN active (`/me`) | `{"detail": "..."}` |
| 405 | method salah pada path yang ada | `{"detail": "Method Not Allowed"}` (Starlette) |
| 409 | device sudah terikat ke perangkat lain | `{"detail": "Token sudah digunakan di perangkat lain. Hubungi admin untuk reset."}` |
| 422 | body/query/path gagal validasi Pydantic/FastAPI | `{"detail": [{type, loc, msg, input, ...}]}` — **bentuk detail bergantung versi Pydantic/FastAPI (U-02)** |
| 500 | tidak ada akun CN aktif (dipakai proxy); tanggal `expired` tidak valid (`ValueError`); `cached.updated_at` NULL (`TypeError`); error DB tak tertangani; upstream error di proxy (HTTP/non-2xx) | 500 tak tertangani → **plain text `Internal Server Error`** (Starlette), bukan JSON; 500 eksplisit → `{"detail": "..."}` |
| 502 | CN membalas non-JSON; network error di `/auth/me` | `{"detail": "..."}` |

### 11.2 Detail mapping per kasus

```text
/api/quizizz & /api/kahoot:
  missing Authorization        -> 401 "Unauthorized"
  license not found            -> 404 "Token tidak valid"        + usage log 404
  status != AKTIF              -> 403 "Token tidak aktif / expired" + usage log 403
  device mismatch              -> 409 (pesan device)             + usage log 409
  no active CN account         -> 500 "Belum ada akun cookie CheatNetwork aktif" + usage log 500
  upstream non-2xx / network   -> 500 "Gagal ambil data: {e}"     + usage log 500
  upstream non-JSON            -> 502 detail challenge/snippet    + usage log 502
  success                      -> 200 upstream JSON               + usage log 200

/api/check/{token}:
  not found -> 404 "Token tidak valid"
  AKTIF + device mismatch -> 409 (pesan device)
  sukses -> 200 (5 field)

/api/logout:
  no Authorization -> 401 "Unauthorized"
  not found -> 404 "Token tidak valid"
  no x-device-id -> 400 "Device ID diperlukan"
  mismatch -> 403 "Device tidak cocok"
  sukses -> 200 {"msg":"Logout berhasil"}

/api/admin/*:
  missing x-api-key -> 403 "Not authenticated"
  wrong x-api-key   -> 403 "Unauthorized"
```

### 11.3 Nuansa error penting

1. **`HTTPException` di proxy di-log dulu**, lalu di-raise. `log_usage` membuka dan commit transaksi sendiri; jika DB error, exception ditelan dan response tetap error asli.
2. **Upstream 4xx/5xx pada proxy bukan passthrough**: `raise_for_status` → `requests.RequestException` → 500. Hanya `/auth/me` yang meneruskan status upstream (karena tidak memanggil `raise_for_status`).
3. **`500` tak tertangani tidak berformat JSON** di FastAPI/Starlette (plain `Internal Server Error`). Jika migrasi memakai `ApiError` JSON untuk semua 500, kontrak berubah.
4. **`422` body sangat bergantung versi** Pydantic/FastAPI; requirements tidak di-pin. Untuk parity, freeze versi Python dulu dan snapshot response (U-02).
5. **Validasi tanggal**: `datetime.strptime(data.expired, "%Y-%m-%d")` melempar `ValueError` → 500 (bukan 400/422). Rust harus memutuskan apakah mempertahankan 500 atau memperbaiki menjadi 422/400.
6. `UsageLog` insert `pin` VARCHAR(200): pin/link lebih dari 200 karakter → DB error ditelan `log_usage` (tidak memengaruhi response).
7. Cache row dengan `updated_at = NULL` menyebabkan 500 saat dibaca (bukan cache miss).
8. `serialize_license` pada lisensi dengan `active=true`, `expired=NULL` → `TypeError` di `license_status` → 500 pada `GET /admin/licenses`. (Jika `active=false`, tidak menyentuh `expired` dan mengembalikan `"TIDAK AKTIF"`.)
9. `LicenseResponse` pada `/api/check` memvalidasi `expired` sebagai `date`; NULL → 500 non-JSON.
10. `str(None)` pada list cache menghasilkan `"None"`; perhatikan field `updated_at` yang tipenya "string atau null" di kontrak frontend.
11. Tidak ada global exception handler; error DB (unique violation, connection error) menjadi 500 non-JSON.
12. `GET /admin/usage?limit=-1` → PostgreSQL menolak `LIMIT -1` → 500. Tidak ada clamp validasi.

---

## 12. Aturan Bisnis yang Harus Direplikasi

### 12.1 Status lisensi

```python
if not lic.active:      return "TIDAK AKTIF"
elif lic.expired <= date.today(): return "EXPIRED"
else:                   return "AKTIF"
```

- `active` NULL dianggap falsy → `"TIDAK AKTIF"`.
- `expired` NULL + `active=true` → `TypeError` → 500.
- Perbandingan DATE dengan `date.today()` (timezone lokal server aplikasi).
- Dua implementasi identik ada di `license_service.py`: `get_license_status` (dipakai router) dan `license_status` (dipakai serializer). Keduanya duplikat; `get_all_licenses` dan `create_license` di service **tidak dipakai** (dead code).

### 12.2 Pemilihan akun CheatNetwork

```text
1. Jika license.cheatnetwork_account_id di-set:
     ambil akun dengan id itu DAN active=true
2. Jika tidak ketemu (atau tidak di-set):
     ambil akun active pertama ORDER BY id
3. Jika tetap tidak ada -> 500 "Belum ada akun cookie CheatNetwork aktif"
```

- Akun yang di-link tetapi nonaktif → fallback ke akun aktif pertama.
- `resolve_cheatnetwork_account_id(db, None)` → id akun aktif pertama (auto-assign saat create license), atau `None` jika tidak ada (tidak error).
- `resolve_cheatnetwork_account_id(db, id)` dengan id tidak ada → 400.
- Update lisensi tidak memvalidasi bahwa akun baru active; hanya keberadaan.

### 12.3 Caching

- Key: `pin` untuk Quizizz, `link` untuk Kahoot, unik per tabel.
- TTL: `CACHE_DURATION` = 999.999.999 detik, dibandingkan dengan `datetime.utcnow() - updated_at`.
- Cache **tidak** mempertimbangkan akun CN, status lisensi, atau parameter lain.
- Cache hit tidak memanggil upstream.
- Cache miss selalu menimpa/menyisipkan data upstream.
- Tidak ada mekanisme invalidasi otomatis selain endpoint admin delete.
- `updated_at` disimpan `datetime.utcnow()`.

### 12.4 Logging usage

```text
endpoint: "quizizz" | "kahoot"
pin: nilai pin/link mentah
status_code: 200/403/404/409/500/502 sesuai hasil
created_at: datetime.utcnow()
```

- Ditulis pada sukses dan gagal (kecuali beberapa kegagalan awal: `/api/check`, `/api/status`, dan auth header absent **tidak** di-log).
- Kegagalan insert ditelan (`rollback`, lanjut).
- Tidak ada log untuk endpoint admin.

### 12.5 Dashboard statistics (definisi tepat)

| Field | Query | Catatan |
|-------|-------|---------|
| `total_licenses` | `COUNT(*) licenses` | semua |
| `active_licenses` | `active=true AND expired > today` | hanya yang benar-benar aktif |
| `expired_licenses` | `expired <= today` | **tidak** memperhatikan `active` |
| `inactive_licenses` | `active=false` | bisa tumpang tindih dengan expired |
| `bound_licenses` | `device_id IS NOT NULL` | termasuk nonaktif/expired |
| `total_revenue` | `COALESCE(SUM(amount),0)` | semua sale |
| `month_revenue` | `SUM(amount) WHERE created_at >= awal bulan` | awal bulan waktu lokal (`datetime.combine`) dibandingkan dengan timestamp DB |
| `total_sales` | `COUNT(sale_logs)` | — |
| `usage_today` | `COUNT(usage_logs) WHERE created_at >= today 00:00` | `today_start` waktu lokal; usage timestamp UTC → **potensi bias TZ** |
| `usage_total` | `COUNT(usage_logs)` | — |
| `cache_quizizz` | `COUNT("CacheQuizizz")` | — |
| `cache_kahoot` | `COUNT("CacheKahoot")` | — |

`active + expired + inactive` **tidak** sama dengan total karena tumpang tindih dan lisensi tanpa status.

Chart:

- Revenue: 30 hari terakhir (`utcnow - 30 days`), hanya hari yang punya penjualan.
- Usage: 14 hari terakhir, per `(tanggal, endpoint)`.
- Top users: bulan berjalan, 10 teratas, urut count desc; lisensi dengan `license_code` NULL akan menjadi grup `null`.

### 12.6 Sales

- `POST /sales` hanya mencatat log; **tidak** membuat/memperpanjang lisensi secara otomatis.
- `amount` int (bisa negatif; tidak ada validasi).
- `license_code` tidak divalidasi terhadap tabel lisensi.
- `DELETE /sales/{id}` permanen.

### 12.7 Cache admin

- List tidak mengembalikan isi `response_data` (hanya id, pin, updated_at).
- Delete per pin menghapus baris pertama yang cocok (pin unik).
- Delete all memakai bulk delete tanpa filter.

---

## 13. Potensi Masalah Selama Migrasi

Diurutkan berdasarkan risiko.

### Tinggi

1. **Cloudflare / TLS fingerprint (E2–E4).** `curl_cffi` dengan `impersonate="chrome131"` bukan sekadar header. `reqwest` biasa hampir pasti mendapat challenge. Harus memakai `rquest`/`wreq`/`curl-impersonate`, dan diverifikasi dari server produksi. Kegagalan di sini mematikan fitur inti (Quizizz/Kahoot) dan seluruh halaman akun admin.
2. **Ketidakcocokan URL database.** `DATABASE_URL` berprefix `postgresql+psycopg2://` tidak diterima sqlx/SeaORM. Perlu normalisasi ke `postgres://` atau env terpisah. Salah handling → gagal konek saat deploy.
3. **Nama tabel mixed-case ber-quote.** `"CacheQuizizz"`/`"CacheKahoot"`; query tanpa quote akan mencari `cachequizizz` dan gagal. ORM/query builder harus mengutip identifier. Jangan "merapikan" nama tabel tanpa migrasi DB.
4. **Parity error contract.** Klien (frontend admin yang tidak ada di repo) mungkin bergantung pada `{"detail": ...}`, status 500 plain text, `"None"` string, format tanggal `"YYYY-MM-DD HH:MM:SS"`, dan 422 shape. Tanpa characterization test, regresi tidak terlihat.
5. **Timezone campur.** `created_at` sales/akun dari `now()` DB, usage dari `utcnow()`, filter chart dari `utcnow()`, status lisensi dari `date.today()` lokal. Migrasi ke `DateTime<Utc>`/`timestamptz` akan mengubah hasil statistik dan status. Harus diputuskan: pertahankan naive + TZ server yang sama, atau perbaiki dengan migrasi data.
6. **Write-on-GET & N+1 remote call.** `/api/check` mem-bind device; list akun melakukan HTTP per akun (hingga 15 detik × N) dan kadang `UPDATE user_id`. Implementasi async Rust yang "lebih rapi" bisa mengubah semantik/urutan/commit. Jika di-parallelkan, hasil dan beban upstream berubah.

### Sedang

7. **Perbedaan semantik HTTP framework.** Trailing slash 307 vs 404, HEAD otomatis di axum, body 405 kosong, 405/404 body, body size limit 2 MB, CORS mirror-origin vs `*`. Semua bisa terlihat oleh client.
8. **Parsing header Authorization longgar.** `replace("Bearer ", "")` mengganti di mana pun dan tidak case-insensitive. Jika Rust memakai parser ketat (`strip_prefix("Bearer ")`), token yang sebelumnya valid bisa gagal. Sebaliknya, parser longgar mempertahankan kelemahan.
9. **Device ID hashing detail.** SHA-256 dari `f"{authorization}||{user_agent}"`, hex, **32 karakter pertama**; truncation UA 120 **code point** (Python), bukan byte. Rust `[..32]` pada hex aman, tetapi `[..120]` pada UA non-ASCII bisa panic (harus `chars().take(120)`).
10. **`str()` Python vs `chrono` Display.** Microsecond dihilangkan jika 0 di keduanya, tetapi perlu test; `str(None)` → `"None"` tidak otomatis. Gunakan formatter eksplisit untuk field admin.
11. **Urutan key JSON.** `json.loads` + FastAPI mempertahankan insertion order. `serde_json::Value` default memakai `BTreeMap` (sorted). Jika frontend/consumer sensitif, aktifkan `preserve_order`.
12. **Cache upsert race.** Python select-then-insert; dua request bersamaan untuk pin baru → unique violation → 500. Jika Rust memakai `ON CONFLICT`, perilaku berubah (lebih baik, tetapi bukan parity). Putuskan.
13. **`updated_at` cache NULL.** Data lama bisa memicu 500. Perlu audit data sebelum migrasi; atau perbaiki dengan `COALESCE`/treat as expired.
14. **`expired`/`code` NULL.** Model mengizinkan NULL; `LicenseResponse` dan serializer bisa 500/`"None"`. Perlu audit constraint data dan keputusan validasi.
15. **`usage_logs.pin` VARCHAR(200).** Pin/link panjang → insert gagal (ditelan). Rust harus memotong atau membiarkan error; jangan sampai menggagalkan request utama.
16. **Jumlah koneksi & pool.** Python 5+10; sqlx default 10. Set `max_connections(15)` dan `acquire_timeout`, `idle_timeout` agar tidak mengubah perilaku kehabisan koneksi.
17. **Blocking vs async.** Python sync handler di threadpool; jika DB/HTTP lambat, request lain tetap jalan sampai batas threadpool. Rust async + pool bisa memblokir task berbeda. Gunakan timeout dan hindari holding transaction saat HTTP call.
18. **Ordering route `options` vs `{account_id}`.** Pastikan static menang; jangan sampai `options` masuk ke handler `i32` (400/422) seperti yang bisa terjadi jika urutan salah di framework tertentu.
19. **`resolve_cheatnetwork_account_id` auto-assign.** Create license tanpa `cheatnetwork_account_id` **tidak** menghasilkan NULL; ia memilih akun aktif pertama. Migrasi yang lupa ini akan mengubah perilaku.
20. **Delete akun CN.** Harus unlink lisensi dulu (update NULL) lalu delete, dalam satu commit; jika hanya `DELETE`, FK `NO ACTION` akan gagal. Hitung `unlinked_licenses` **sebelum** update (count lisensi yang ter-link).
21. **Reset device vs logout.** `reset-device` tidak menghapus `last_seen`; logout menghapus. Perbedaan ini kemungkinan bug lama. Putuskan parity atau perbaikan (dan komunikasikan).
22. **`PUT /licenses/{code}` tidak bisa rename.** Body `code` diabaikan. Jangan implementasikan rename tanpa keputusan produk.
23. **Login admin mengembalikan API_KEY.** Jangan "memperbaiki" menjadi JWT tanpa menyesuaikan frontend; kontrak ini dipakai client.
24. **Tidak ada pagination.** `GET /licenses`, `/sales`, `/cache`, `/usage` (limit default 200 tanpa max). Migrasi dengan pagination default akan mengubah response.
25. **`limit` tanpa validasi.** Nilai negatif/0/string: FastAPI memvalidasi tipe (422 untuk string), tetapi tidak rentang. PostgreSQL menolak negatif → 500. Rust `i64` akan menerima negatif; perlu keputusan.
26. **CORS credentials + wildcard.** Jika memakai `AllowOrigin::any()` dengan credentials, browser akan menolak (`*` + credentials). Gunakan mirror request.
27. **`x-forwarded-proto` custom middleware.** Aplikasi hampir tidak memakai `scheme`, jadi bisa dihilangkan; tetapi jika ada redirect/URL generation, hilangnya middleware mengubah skema. Dokumentasikan.
28. **`FileResponse`/`StaticFiles` dead import.** Mungkin dulu ada dashboard statis. Jika ada client yang mengharapkan file statis dari backend, migrasi akan menghilangkannya (U-03).
29. **`itsdangerous` di requirements tidak dipakai.** Tidak perlu diporting; jangan bingung mencari signed cookie/session.
30. **`requests` vs `curl_cffi` perbedaan pesan error.** Detail 500/502 bisa berubah; frontend mungkin menampilkannya. Pilih satu dan snapshot.
31. **Non-ASCII/encoding snippet.** `_snippet` memotong 200 **karakter** setelah normalisasi whitespace; implementasi byte akan panic atau memotong berbeda. Gunakan operasi char.
32. **URL tidak di-encode.** `pin`/`link` mentah di path; karakter `?`, `#`, `/`, spasi dapat mengubah request. Pertahankan atau validasi (keputusan keamanan).
33. **Status endpoint memakai pin hardcoded 762095 dan `TEST_TOKEN`.** Jika layanan eksternal mati, selalu `{"ok":false}`; tidak ada timeout lebih pendek. Jangan menganggap ini health check internal.
34. **Tidak ada test/CI.** Tidak ada baseline otomatis. Sangat disarankan membuat characterization test terhadap Python sebelum implementasi (lihat §15).

### Rendah

35. `BASE_DIR` dead code, service function duplikat/dead (`get_all_licenses`, `create_license`, `license_status`), import tak terpakai — tidak perlu diporting.
36. `APIKeyHeader` duplikat di admin_router (`auto_error=False`) tidak dipakai; hanya membingungkan.
37. `License.code` unik tetapi nullable → banyak NULL diperbolehkan; bukan masalah jika aplikasi selalu mengisi.
38. `amount`/`status_code`/`active` default hanya Python-side; insert via Rust harus eksplisit agar tidak NULL.
39. `load_dotenv` vs `dotenvy` path resolution.
40. `docs_url=None` → jangan mengaktifkan OpenAPI publik tanpa keputusan.

---

## 14. Unresolved Items

Item yang **belum dapat dipastikan dari source code** dan harus dikonfirmasi sebelum/saat implementasi.

| ID | Item | Mengapa unresolved | Cara menyelesaikan |
|----|------|--------------------|--------------------|
| U-01 | Entrypoint & deployment aktual (uvicorn command, reverse proxy, host/port, TLS, proses manager) | Tidak ada Dockerfile/Procfile/systemd/CI di repo; hanya `main.py` | Tanyakan ke pemilik deploy / cek server |
| U-02 | Versi Python, FastAPI, Pydantic, Starlette, SQLAlchemy, curl_cffi yang terpasang | `requirements.txt` tanpa pin | Jalankan `pip freeze` di environment produksi; snapshot 422/error shape |
| U-03 | Apakah ada frontend/dashboard yang dilayani backend (indikasi import `FileResponse`/`StaticFiles`) atau client eksternal | Import tidak dipakai; tidak ada folder statis/template | Cari repo frontend; tanyakan pemilik |
| U-04 | Skema DB aktual (nama index/constraint, nullability, tipe persis, apakah ada drift dari model) dan apakah tabel sudah berisi data produksi | `create_all` tidak memberi migrasi; tidak ada akses DB | `pg_dump --schema-only`, `\d+` tiap tabel; bandingkan dengan §6 |
| U-05 | Format final `DATABASE_URL` untuk Rust (normalisasi prefix, sslmode, connection limit) | Hanya melihat prefix `postgresql+psycopg2://`; detail host/ssl tidak dibuka | Konfirmasi dengan DBA; uji koneksi sqlx |
| U-06 | Apakah `CACHE_DURATION = 999999999` memang disengaja (cache permanen) | Tidak ada dokumentasi/komentar | Tanyakan product owner; tentukan TTL sebenarnya |
| U-07 | Timezone server aplikasi & database (apakah UTC), dan apakah data historis konsisten | Kode mencampur `utcnow()` dan `now()`; tidak ada konfigurasi TZ | Cek `SHOW timezone`, `SELECT now()`, sampel data; bandingkan created_at |
| U-08 | Skema lengkap response CheatNetwork (`/auth/me`, `/quizizz/.../answers`, `/kahoot/.../answers`) | Hanya field yang dikonsumsi yang terlihat; tidak ada dokumentasi API CN | Tangkap response nyata (redact token) |
| U-09 | Crate & versi impersonation yang benar-benar lolos Cloudflare (rquest/wreq/curl-impersonate) pada Desember 2026 | Ekosistem berubah cepat; tidak bisa diverifikasi tanpa uji jaringan | Spike teknis: panggil `/auth/me` dari server target; uji beberapa crate |
| U-10 | Apakah `reset-device` sengaja tidak menghapus `last_seen` | Kemungkinan bug; tidak ada komentar | Konfirmasi; putuskan parity vs fix |
| U-11 | Apakah diperbolehkan mempertahankan sidecar Python untuk CN jika impersonation Rust gagal | Keputusan arsitektur, bukan teknis murni | Diskusi dengan stakeholder |
| U-12 | Perilaku yang diinginkan untuk bug/keanehan lain (cache selamanya, 500 untuk tanggal invalid, `"None"` string, N+1 remote call, write-on-GET) | Instruksi hanya "migrasi", bukan "perbaiki" | Buat daftar keputusan parity vs improvement dan setujui |
| U-13 | Apakah client memakai `/docs`/OpenAPI, trailing slash, HEAD, atau 422 detail | Tidak ada client di repo | Log akses produksi / tanya frontend |
| U-14 | Apakah API key admin pernah dirotasi / apakah ada mekanisme lain di reverse proxy | Tidak terlihat di kode | Tanya ops |
| U-15 | Apakah `TEST_TOKEN` masih valid dan endpoint `dv4hack.vercel.app` masih menjadi dependensi yang diinginkan | Tidak dapat diuji dari sini tanpa memanggil layanan eksternal | Cek manual / log |
| U-16 | Apakah response upstream cache perlu dipertahankan byte-per-byte atau cukup semantically equal | Cache menyimpan JSON string hasil `json.dumps`; consumer mungkin membandingkan | Tentukan kontrak; uji snapshot |
| U-17 | Apakah ada kebutuhan multi-instance / horizontal scaling (mempengaruhi cache & device binding) | Kode tidak menyimpan state di memori, tetapi DB adalah satu-satunya koordinasi | Tanyakan target deployment |
| U-18 | Apakah ada endpoint/route lain yang dilayani reverse proxy (mis. rewrite `/api/*`) | Tidak ada konfigurasi proxy di repo | Cek konfigurasi nginx/Caddy/Vercel |

---

## 15. Rekomendasi Fase Implementasi & Strategi Parity

### Fase 0 — Baseline (sebelum menulis Rust)

1. Freeze environment Python (`pip freeze`) dan simpan output.
2. Jalankan backend lama terhadap **database uji** (salinan skema + data anonim).
3. Buat **characterization test** (pytest/httpx) yang merekam untuk setiap endpoint:
   - status code, header penting (`content-type`, CORS), body JSON/teks,
   - variasi: tanpa header, token invalid, expired, inactive, device mismatch, cache hit/miss, akun CN kosong, upstream mock error/non-JSON,
   - bentuk 422, 500 plain text, dan `"None"` string.
4. Mock upstream CN (mis. `responses`/`respx`) agar tidak bergantung jaringan.
5. Simpan snapshot sebagai golden file.

### Fase 1 — Fondasi Rust

1. `Cargo.toml` + config loader + validasi startup (setara `ValueError`).
2. Pool sqlx + normalisasi URL + opsi pool 15 koneksi.
3. `ApiError` + response `{"detail": ...}` + fallback 500/405/404 yang meniru Starlette (kecuali diputuskan berbeda).
4. Middleware CORS (mirror origin), proxy headers, trace.
5. Model/FromRow + query helper (quote `"CacheQuizizz"`).

### Fase 2 — Auth & service inti

1. Extractor `x-api-key` (403 untuk missing/wrong).
2. Parser bearer longgar (parity) + hashing device SHA-256 32 hex.
3. `license_status`, `serialize_license`, pemilihan akun CN, `log_usage`.
4. Client CN (rquest/wreq) + deteksi challenge/non-JSON/snippet + mapping error.

### Fase 3 — Endpoint publik

1. `/api/status`, `/api/check/{token}`, `/api/logout`.
2. `/api/quizizz`, `/api/kahoot` (cache + binding + logging).
3. Uji golden file terhadap Python.

### Fase 4 — Endpoint admin

1. Auth, CheatNetwork accounts (+ opsi/usage remote), stats.
2. Licenses (+ device/reset), cache, sales, usage.
3. Uji N+1 remote call, commit order, bentuk tanggal.

### Fase 5 — Validasi & cutover

1. Jalankan Rust terhadap **salinan DB** dan bandingkan snapshot.
2. Load test ringan (koneksi pool, timeout upstream, konkurensi cache upsert).
3. Uji Cloudflare dari server target.
4. Cutover via reverse proxy (mis. route `/api` ke Rust, sisakan Python sebagai fallback).
5. Monitoring: status 5xx, latency CN, usage log, mismatch response.
6. Rollback plan: kembalikan route ke Python; jangan mengubah skema DB selama periode ini.

### Prinsip parity

- **Jangan refactor sambil migrasi.** Simpan bug/keanehan yang sudah dikonfirmasi sampai ada keputusan eksplisit (U-12).
- **Response harus identik secara semantik**, termasuk field null, string `"None"`, format tanggal, dan pesan error berbahasa Indonesia.
- **Urutan operasi DB harus dijaga** (binding → cache → upstream → cache commit → usage commit).
- **Secret jangan bocor** ke log Rust; `cookie_token` dan `API_KEY` hanya di response yang memang sudah mengeksposnya.

---

## 16. Keputusan yang Perlu Diambil Sebelum Implementasi

1. **Query layer:** sqlx (rekomendasi) vs SeaORM.
2. **Cloudflare client:** rquest vs wreq vs curl-impersonate; apakah boleh sidecar Python (U-11).
3. **Skema DB:** pakai DB existing apa adanya vs buat migrasi baru (U-04). Jika migrasi baru, siapa yang memiliki data lama?
4. **Parity level:** ketat (termasuk bug & `"None"`) vs perbaikan terencana (daftar U-12 disetujui).
5. **Timezone:** pertahankan naive + TZ server vs normalisasi UTC/timestamptz (butuh migrasi data).
6. **Error contract:** pertahankan 500 plain text & 422 shape lama, atau standardisasi JSON (butuh update frontend).
7. **Cache TTL:** tetap permanen atau tetapkan TTL realistis.
8. **N+1 remote call:** pertahankan (lambat) atau tambah cache/parallelisasi (perubahan perilaku).
9. **OpenAPI/docs:** tetap mati atau aktifkan untuk tim internal.
10. **Rate limiting & keamanan:** tetap tanpa proteksi (parity) atau tambahkan (perubahan perilaku/status 429).

---

## Appendix A — Matriks Endpoint → Service → Tabel

| Endpoint | Service yang dipakai | Tabel yang disentuh | External |
|----------|----------------------|---------------------|----------|
| GET `/api/status` | – | – | E1 |
| GET `/api/check/{token}` | `license_service`, `device_binding_service` | `licenses` (read + update) | – |
| POST `/api/logout` | `license_service` | `licenses` (read + update) | – |
| GET `/api/quizizz` | license, device, cheatnetwork, http_client, `log_usage` | `licenses`, `"CacheQuizizz"`, `usage_logs` | E3 |
| GET `/api/kahoot` | license, device, cheatnetwork, http_client, `log_usage` | `licenses`, `"CacheKahoot"`, `usage_logs` | E4 |
| POST `/api/admin/auth` | – | – | – |
| GET `/api/admin/cheatnetwork/me` | cheatnetwork, http_client | `cheatnetwork_accounts` | E2 |
| GET `/api/admin/cheatnetwork/accounts` | cheatnetwork, http_client | `cheatnetwork_accounts`, `licenses` | E2 (per akun) |
| GET `/api/admin/cheatnetwork/accounts/options` | sama | sama | E2 (per akun) |
| GET `/api/admin/cheatnetwork/accounts/{id}` | sama | sama | E2 |
| POST/PUT/DELETE akun CN | cheatnetwork | `cheatnetwork_accounts`, `licenses` | – |
| GET stats | – | `licenses`, `sale_logs`, `usage_logs`, cache | – |
| GET/POST/PUT/DELETE lisensi | license, cheatnetwork | `licenses`, `cheatnetwork_accounts` | – |
| reset/device | license | `licenses` | – |
| cache admin | – | `"CacheQuizizz"`/`"CacheKahoot"` | – |
| sales | – | `sale_logs` | – |
| usage | – | `usage_logs` | – |

## Appendix B — Perilaku `log_usage` (pseudo-code Rust)

```text
async fn log_usage(pool, license_code, endpoint, pin, status_code) {
    let result = sqlx::query(
        r#"INSERT INTO usage_logs (license_code, endpoint, pin, status_code, created_at)
           VALUES ($1,$2,$3,$4,$5)"#)
        .bind(license_code).bind(endpoint).bind(pin)
        .bind(status_code).bind(Utc::now().naive_utc())
        .execute(pool).await;
    // Jika error: abaikan (setara try/except + rollback). Jangan mengembalikan error ke client.
    let _ = result;
}
```

## Appendix C — Checklist Parity per Endpoint

Untuk setiap endpoint, verifikasi minimal:

- [ ] Method & path (termasuk trailing slash/HEAD).
- [ ] Auth: header absent / wrong / valid.
- [ ] Path/query/body tipe salah → status & body.
- [ ] Business error: 400/403/404/409/500/502 dengan pesan persis.
- [ ] Bentuk response: field wajib, field null, tipe tanggal, urutan/keberadaan key.
- [ ] Efek DB: row yang dibuat/diubah/dihapus, urutan commit, rollback.
- [ ] Efek eksternal: URL, header, timeout, jumlah panggilan (termasuk N+1).
- [ ] Efek log: usage_logs ditulis/tidak, status_code yang dicatat.
- [ ] CORS header untuk request dengan `Origin`.
- [ ] Perilaku konkuren (dua request pin sama, dua device sama).

---

*Dokumen ini dibuat dari pembacaan statis seluruh source Python. Tidak ada klaim perilaku runtime di luar yang tertulis di kode. Item yang tidak dapat dipastikan ditandai di §14.*
