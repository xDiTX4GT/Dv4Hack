use axum::{Json, extract::State};

use crate::{
    error::{ApiError, ApiResult},
    extractors::ApiJson,
    schemas::{request::LoginRequest, response::AuthDto},
    state::AppState,
    util::text::ct_eq,
};

pub async fn login(
    State(state): State<AppState>,
    ApiJson(payload): ApiJson<LoginRequest>,
) -> ApiResult<Json<AuthDto>> {
    let username_ok = ct_eq(&payload.username, &state.cfg.admin_user);
    let password_ok = ct_eq(&payload.password, &state.cfg.admin_pass);

    if username_ok && password_ok {
        Ok(Json(AuthDto {
            api_key: state.cfg.api_key.clone(),
        }))
    } else {
        Err(ApiError::unauthorized("Username atau password salah"))
    }
}
