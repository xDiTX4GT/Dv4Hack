use axum::{
    Json,
    extract::State,
    http::HeaderMap,
    response::{IntoResponse, Response},
};
use chrono::{TimeDelta, Utc};
use serde_json::Value;

use crate::{
    clients::cheatnetwork::{describe_http_error, not_json_detail},
    error::{ApiError, ApiResult},
    extractors::{ApiQuery, bearer, bearer::header_str},
    models::CacheRow,
    schemas::request::{LinkQuery, PinQuery},
    services::{cheatnetwork, device_binding, license, usage_log},
    state::AppState,
    util::time::local_today,
};

#[derive(Debug, Clone, Copy)]
enum Provider {
    Quizizz,
    Kahoot,
}

impl Provider {
    fn endpoint(self) -> &'static str {
        match self {
            Provider::Quizizz => "quizizz",
            Provider::Kahoot => "kahoot",
        }
    }

    fn path(self) -> &'static str {
        match self {
            Provider::Quizizz => "quizizz",
            Provider::Kahoot => "kahoot",
        }
    }

    fn table(self) -> &'static str {
        match self {
            Provider::Quizizz => "dv4.quizizz_cache",
            Provider::Kahoot => "dv4.kahoot_cache",
        }
    }
}

pub async fn quizizz(
    State(state): State<AppState>,
    ApiQuery(query): ApiQuery<PinQuery>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    proxy(state, Provider::Quizizz, query.pin, headers).await
}

pub async fn kahoot(
    State(state): State<AppState>,
    ApiQuery(query): ApiQuery<LinkQuery>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    proxy(state, Provider::Kahoot, query.link, headers).await
}

async fn proxy(
    state: AppState,
    provider: Provider,
    pin: String,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let authorization = bearer::require_authorization(&headers)?;
    let token = bearer::token_from(&authorization);
    let endpoint = provider.endpoint();

    let license = match license::get_license(&state.pool, &token).await {
        Ok(license) => license,
        Err(error) => {
            usage_log::log_usage(&state.pool, &token, endpoint, &pin, 500).await;
            return Err(error.into());
        }
    };
    let Some(license) = license else {
        usage_log::log_usage(&state.pool, &token, endpoint, &pin, 404).await;
        return Err(ApiError::not_found("Token tidak valid"));
    };

    let today = local_today(state.tz);
    let status = license::status(&license, today);
    if status != "AKTIF" {
        usage_log::log_usage(&state.pool, &token, endpoint, &pin, 403).await;
        return Err(ApiError::new(
            axum::http::StatusCode::FORBIDDEN,
            "Token tidak aktif / expired",
        ));
    }

    let device = device_binding::extract(
        &authorization,
        header_str(&headers, "x-device-id"),
        header_str(&headers, "user-agent"),
    );
    if let Err(error) = device_binding::validate_and_bind(&state.pool, &license, &device).await {
        usage_log::log_usage(&state.pool, &token, endpoint, &pin, error.status_code()).await;
        return Err(error);
    }

    let cached = sqlx::query_as::<_, CacheRow>(sqlx::AssertSqlSafe(format!(
        "SELECT response_data, updated_at FROM {} WHERE pin = $1 LIMIT 1",
        provider.table()
    )))
    .bind(&pin)
    .fetch_optional(&state.pool)
    .await?;

    if let Some(cached) = &cached {
        let fresh = state.cfg.cache_is_permanent()
            || Utc::now().signed_duration_since(cached.updated_at)
                < TimeDelta::from_std(state.cfg.cache_ttl).unwrap_or_else(|_| TimeDelta::zero());
        if fresh {
            usage_log::log_usage(&state.pool, &token, endpoint, &pin, 200).await;
            let data: Value = serde_json::from_str(&cached.response_data)?;
            return Ok(Json(data).into_response());
        }
    }

    let account = match cheatnetwork::account_for_license(&state.pool, &license).await {
        Ok(account) => account,
        Err(error) => {
            usage_log::log_usage(&state.pool, &token, endpoint, &pin, error.status_code()).await;
            return Err(error);
        }
    };

    let response = match state
        .cn
        .get_answers(provider.path(), &pin, &account.cookie_token)
        .await
    {
        Ok(response) => response,
        Err(error) => {
            usage_log::log_usage(&state.pool, &token, endpoint, &pin, 500).await;
            return Err(ApiError::server(format!("Gagal ambil data: {error}")));
        }
    };

    if !(200..300).contains(&response.status) {
        usage_log::log_usage(&state.pool, &token, endpoint, &pin, 500).await;
        return Err(ApiError::server(format!(
            "Gagal ambil data: {}",
            describe_http_error(&response)
        )));
    }

    let data: Value = match serde_json::from_str(&response.text) {
        Ok(data) => data,
        Err(_) => {
            usage_log::log_usage(&state.pool, &token, endpoint, &pin, 502).await;
            return Err(ApiError::bad_gateway(not_json_detail(
                &response,
                "Response CheatNetwork",
            )));
        }
    };

    sqlx::query(sqlx::AssertSqlSafe(format!(
        "INSERT INTO {} (pin, response_data, created_at, updated_at) \
         VALUES ($1, $2, now(), now()) \
         ON CONFLICT (pin) DO UPDATE \
         SET response_data = EXCLUDED.response_data, updated_at = now()",
        provider.table()
    )))
    .bind(&pin)
    .bind(data.to_string())
    .execute(&state.pool)
    .await?;

    usage_log::log_usage(&state.pool, &token, endpoint, &pin, 200).await;

    Ok(Json(data).into_response())
}
