use axum::{Json, extract::State};
use chrono::NaiveDate;

use crate::{
    error::{ApiError, ApiResult},
    extractors::{AdminAuth, ApiJson, ApiPath},
    models::{LicenseRow, LicenseWithAccountRow},
    schemas::{
        request::LicenseCreate,
        response::{CreatedDto, DeviceDto, MsgDto, ResetDeviceDto},
    },
    services::{cheatnetwork, license},
    state::AppState,
    util::time::local_today,
};

pub async fn list(
    State(state): State<AppState>,
    _auth: AdminAuth,
) -> ApiResult<Json<Vec<crate::schemas::response::LicenseDto>>> {
    let rows = sqlx::query_as::<_, LicenseWithAccountRow>(
        "SELECT l.id, l.code, l.owner, l.expired, l.active, l.device_id, l.device_name, \
                l.bound_at, l.last_seen, l.cheatnetwork_account_id, a.name AS account_name \
         FROM dv4.licenses l \
         LEFT JOIN dv4.cheatnetwork_accounts a ON a.id = l.cheatnetwork_account_id \
         ORDER BY l.id DESC",
    )
    .fetch_all(&state.pool)
    .await?;

    let today = local_today(state.tz);
    let licenses = rows
        .iter()
        .map(|row| {
            license::serialize_joined(row, license::status_of(row.active, row.expired, today))
        })
        .collect();

    Ok(Json(licenses))
}

pub async fn create(
    State(state): State<AppState>,
    _auth: AdminAuth,
    ApiJson(payload): ApiJson<LicenseCreate>,
) -> ApiResult<Json<CreatedDto>> {
    validate_text(&payload.code, "Kode license")?;
    validate_text(&payload.owner, "Owner")?;

    let existing: Option<i64> =
        sqlx::query_scalar("SELECT id FROM dv4.licenses WHERE code = $1 LIMIT 1")
            .bind(&payload.code)
            .fetch_optional(&state.pool)
            .await?;
    if existing.is_some() {
        return Err(ApiError::bad_request("License sudah ada"));
    }

    let expired = parse_expired(&payload.expired)?;
    let account_id =
        cheatnetwork::resolve_account_id(&state.pool, payload.cheatnetwork_account_id).await?;

    let id: i64 = sqlx::query_scalar(
        "INSERT INTO dv4.licenses (code, owner, expired, active, cheatnetwork_account_id) \
         VALUES ($1, $2, $3, $4, $5) RETURNING id",
    )
    .bind(&payload.code)
    .bind(&payload.owner)
    .bind(expired)
    .bind(payload.active)
    .bind(account_id)
    .fetch_one(&state.pool)
    .await
    .map_err(map_unique_violation)?;

    Ok(Json(CreatedDto {
        msg: "License berhasil ditambahkan".to_string(),
        id,
    }))
}

pub async fn update(
    State(state): State<AppState>,
    _auth: AdminAuth,
    ApiPath(code): ApiPath<String>,
    ApiJson(payload): ApiJson<LicenseCreate>,
) -> ApiResult<Json<MsgDto>> {
    let _license = license::require_license(&state.pool, &code).await?;

    validate_text(&payload.owner, "Owner")?;
    let expired = parse_expired(&payload.expired)?;
    let account_id =
        cheatnetwork::resolve_account_id(&state.pool, payload.cheatnetwork_account_id).await?;

    sqlx::query(
        "UPDATE dv4.licenses \
         SET owner = $1, expired = $2, active = $3, cheatnetwork_account_id = $4, updated_at = now() \
         WHERE code = $5",
    )
    .bind(&payload.owner)
    .bind(expired)
    .bind(payload.active)
    .bind(account_id)
    .bind(&code)
    .execute(&state.pool)
    .await?;

    Ok(Json(MsgDto::new("License diupdate")))
}

pub async fn delete(
    State(state): State<AppState>,
    _auth: AdminAuth,
    ApiPath(code): ApiPath<String>,
) -> ApiResult<Json<MsgDto>> {
    let license = license::require_license(&state.pool, &code).await?;

    sqlx::query("DELETE FROM dv4.licenses WHERE id = $1")
        .bind(license.id)
        .execute(&state.pool)
        .await?;

    Ok(Json(MsgDto::new("License dihapus")))
}

pub async fn reset_device(
    State(state): State<AppState>,
    _auth: AdminAuth,
    ApiPath(code): ApiPath<String>,
) -> ApiResult<Json<ResetDeviceDto>> {
    let license = license::require_license(&state.pool, &code).await?;

    let bound_device = license
        .device_id
        .as_deref()
        .filter(|value| !value.is_empty());
    if bound_device.is_none() {
        return Err(ApiError::bad_request(
            "Token ini belum ter-bind ke device manapun",
        ));
    }

    let previous_device = license
        .device_name
        .clone()
        .filter(|value| !value.is_empty())
        .or_else(|| license.device_id.clone())
        .unwrap_or_default();

    // Planned fix: reset also clears `last_seen`, matching /api/logout.
    sqlx::query(
        "UPDATE dv4.licenses \
         SET device_id = NULL, device_name = NULL, bound_at = NULL, last_seen = NULL, updated_at = now() \
         WHERE id = $1",
    )
    .bind(license.id)
    .execute(&state.pool)
    .await?;

    Ok(Json(ResetDeviceDto {
        msg: format!(
            "Device binding berhasil di-reset. Token '{code}' kini bisa digunakan di perangkat baru."
        ),
        previous_device,
    }))
}

pub async fn device(
    State(state): State<AppState>,
    _auth: AdminAuth,
    ApiPath(code): ApiPath<String>,
) -> ApiResult<Json<DeviceDto>> {
    let license: LicenseRow = license::require_license(&state.pool, &code).await?;
    Ok(Json(DeviceDto::from(&license)))
}

fn parse_expired(raw: &str) -> Result<NaiveDate, ApiError> {
    NaiveDate::parse_from_str(raw, "%Y-%m-%d")
        .map_err(|_| ApiError::validation("Format tanggal expired harus YYYY-MM-DD"))
}

fn validate_text(value: &str, label: &str) -> Result<(), ApiError> {
    if value.trim().is_empty() {
        return Err(ApiError::validation(format!("{label} wajib diisi")));
    }
    Ok(())
}

fn map_unique_violation(error: sqlx::Error) -> ApiError {
    if let sqlx::Error::Database(database_error) = &error {
        if database_error.code().as_deref() == Some("23505") {
            return ApiError::bad_request("License sudah ada");
        }
    }
    error.into()
}
