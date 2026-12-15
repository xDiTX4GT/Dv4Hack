use axum::{Json, extract::State, http::HeaderMap};

use crate::{
    error::{ApiError, ApiResult},
    extractors::bearer,
    schemas::response::MsgDto,
    services::license,
    state::AppState,
};

pub async fn logout(State(state): State<AppState>, headers: HeaderMap) -> ApiResult<Json<MsgDto>> {
    let authorization = bearer::require_authorization(&headers)?;
    let token = bearer::token_from(&authorization);

    let license = license::get_license(&state.pool, &token)
        .await?
        .ok_or_else(|| ApiError::not_found("Token tidak valid"))?;

    let x_device_id = bearer::header_str(&headers, "x-device-id")
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| ApiError::bad_request("Device ID diperlukan"))?;

    let bound_device = license
        .device_id
        .as_deref()
        .filter(|value| !value.is_empty());

    if bound_device != Some(x_device_id) {
        return Err(ApiError::forbidden("Device tidak cocok"));
    }

    sqlx::query(
        "UPDATE dv4.licenses \
         SET device_id = NULL, device_name = NULL, bound_at = NULL, last_seen = NULL, updated_at = now() \
         WHERE id = $1",
    )
    .bind(license.id)
    .execute(&state.pool)
    .await?;

    Ok(Json(MsgDto::new("Logout berhasil")))
}
