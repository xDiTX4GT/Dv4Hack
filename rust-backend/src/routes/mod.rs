pub mod admin;
pub mod public;

use axum::Router;
use tower_http::{
    cors::{AllowHeaders, AllowMethods, AllowOrigin, CorsLayer},
    trace::TraceLayer,
};

use crate::{error::ApiError, state::AppState};

pub fn router(state: AppState) -> Router {
    let api = Router::new()
        .merge(public::router())
        .merge(admin::router())
        .with_state(state);

    Router::new()
        .nest("/rust-api", api)
        .fallback(fallback)
        .layer(cors())
        .layer(TraceLayer::new_for_http())
}

async fn fallback() -> ApiError {
    ApiError::not_found("Not Found")
}

fn cors() -> CorsLayer {
    // `mirror_request` keeps the permissive behavior of the old setup without
    // emitting `*`, which browsers forbid together with credentials.
    CorsLayer::new()
        .allow_origin(AllowOrigin::mirror_request())
        .allow_credentials(true)
        .allow_methods(AllowMethods::mirror_request())
        .allow_headers(AllowHeaders::mirror_request())
}
