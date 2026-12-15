pub mod auth;
pub mod cache;
pub mod cheatnetwork;
pub mod licenses;
pub mod sales;
pub mod stats;
pub mod usage;

use axum::{
    Router,
    routing::{delete, get, post, put},
};

use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/admin/auth", post(auth::login))
        .route("/admin/cheatnetwork/me", get(cheatnetwork::me))
        .route(
            "/admin/cheatnetwork/accounts",
            get(cheatnetwork::list).post(cheatnetwork::create),
        )
        // Static segment must stay before the dynamic one.
        .route(
            "/admin/cheatnetwork/accounts/options",
            get(cheatnetwork::options),
        )
        .route(
            "/admin/cheatnetwork/accounts/{account_id}",
            get(cheatnetwork::get_one)
                .put(cheatnetwork::update)
                .delete(cheatnetwork::delete),
        )
        .route("/admin/stats/dashboard", get(stats::dashboard))
        .route("/admin/stats/revenue", get(stats::revenue))
        .route("/admin/stats/usage", get(stats::usage))
        .route("/admin/stats/top-users", get(stats::top_users))
        .route(
            "/admin/licenses",
            get(licenses::list).post(licenses::create),
        )
        .route(
            "/admin/licenses/{code}",
            put(licenses::update).delete(licenses::delete),
        )
        .route(
            "/admin/licenses/{code}/reset-device",
            post(licenses::reset_device),
        )
        .route("/admin/licenses/{code}/device", get(licenses::device))
        .route(
            "/admin/cache/quizizz",
            get(cache::quizizz_list).delete(cache::quizizz_clear),
        )
        .route("/admin/cache/quizizz/{pin}", delete(cache::quizizz_delete))
        .route(
            "/admin/cache/kahoot",
            get(cache::kahoot_list).delete(cache::kahoot_clear),
        )
        .route("/admin/cache/kahoot/{pin}", delete(cache::kahoot_delete))
        .route("/admin/sales", get(sales::list).post(sales::create))
        .route("/admin/sales/{sale_id}", delete(sales::delete))
        .route("/admin/usage", get(usage::list).delete(usage::clear))
}
