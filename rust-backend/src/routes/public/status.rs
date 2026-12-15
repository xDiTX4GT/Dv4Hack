use axum::{Json, extract::State};

use crate::{schemas::response::StatusDto, state::AppState};

pub async fn status(State(state): State<AppState>) -> Json<StatusDto> {
    let mut request = state
        .http
        .get(&state.cfg.status_check_url)
        .query(&[("pin", state.cfg.status_check_pin.as_str())])
        .timeout(state.cfg.status_timeout);

    if let Some(token) = &state.cfg.test_token {
        request = request.header(reqwest::header::AUTHORIZATION, format!("Bearer {token}"));
    }

    let ok = match request.send().await {
        Ok(response) => response.status() == reqwest::StatusCode::OK,
        Err(error) => {
            tracing::warn!(%error, "status check eksternal gagal");
            false
        }
    };

    Json(StatusDto { ok })
}
