use axum::{Json, extract::State, http::HeaderMap};

use crate::{
    error::{ApiError, ApiResult},
    extractors::{ApiPath, bearer},
    schemas::response::CheckDto,
    services::{
        device_binding,
        license::{self},
    },
    state::AppState,
    util::time::local_today,
};

pub async fn check(
    State(state): State<AppState>,
    ApiPath(token): ApiPath<String>,
    headers: HeaderMap,
) -> ApiResult<Json<CheckDto>> {
    let license = license::get_license(&state.pool, &token)
        .await?
        .ok_or_else(|| ApiError::not_found("Token tidak valid"))?;

    let today = local_today(state.tz);
    let status = license::status(&license, today);

    if status == "AKTIF" {
        let device = device_binding::extract(
            &format!("Bearer {token}"),
            bearer::header_str(&headers, "x-device-id"),
            bearer::header_str(&headers, "user-agent"),
        );
        device_binding::validate_and_bind(&state.pool, &license, &device).await?;
    }

    Ok(Json(CheckDto::from_license(&license, status)))
}
