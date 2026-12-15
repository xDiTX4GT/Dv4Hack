use axum::{extract::FromRequestParts, http::request::Parts};

use crate::{error::ApiError, state::AppState, util::text::ct_eq};

/// Admin authentication. Keeps the old status contract:
/// missing header -> 403 "Not authenticated"; wrong header -> 403 "Unauthorized".
pub struct AdminAuth;

impl FromRequestParts<AppState> for AdminAuth {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let provided = parts
            .headers
            .get("x-api-key")
            .and_then(|value| value.to_str().ok());

        match provided {
            None => Err(ApiError::forbidden("Not authenticated")),
            Some(value) if ct_eq(value, &state.cfg.api_key) => Ok(AdminAuth),
            Some(_) => Err(ApiError::forbidden("Unauthorized")),
        }
    }
}
