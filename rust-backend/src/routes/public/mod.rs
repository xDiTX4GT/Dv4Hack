pub mod check;
pub mod logout;
pub mod proxy;
pub mod status;

use axum::{
    Router,
    routing::{get, post},
};

use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/status", get(status::status))
        .route("/check/{token}", get(check::check))
        .route("/logout", post(logout::logout))
        .route("/quizizz", get(proxy::quizizz))
        .route("/kahoot", get(proxy::kahoot))
}
