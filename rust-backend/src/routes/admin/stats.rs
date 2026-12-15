use axum::{Json, extract::State};
use chrono::TimeDelta;
use sqlx::{FromRow, PgPool};

use crate::{
    error::ApiResult,
    extractors::AdminAuth,
    schemas::response::{DashboardDto, RevenuePointDto, TopUserDto, UsagePointDto},
    state::AppState,
    util::time::{local_midnight_utc, local_today, month_start},
};

pub async fn dashboard(
    State(state): State<AppState>,
    _auth: AdminAuth,
) -> ApiResult<Json<DashboardDto>> {
    let pool = &state.pool;
    let today = local_today(state.tz);
    let first_day = month_start(today);
    let today_start = local_midnight_utc(state.tz, today);
    let month_start_utc = local_midnight_utc(state.tz, first_day);

    let total_licenses = count(pool, "SELECT COUNT(*)::BIGINT FROM dv4.licenses").await?;
    let active_licenses = count_args(
        pool,
        "SELECT COUNT(*)::BIGINT FROM dv4.licenses WHERE active = TRUE AND expired > $1",
        today,
    )
    .await?;
    let expired_licenses = count_args(
        pool,
        "SELECT COUNT(*)::BIGINT FROM dv4.licenses WHERE expired <= $1",
        today,
    )
    .await?;
    let inactive_licenses = count(
        pool,
        "SELECT COUNT(*)::BIGINT FROM dv4.licenses WHERE active = FALSE",
    )
    .await?;
    let bound_licenses = count(
        pool,
        "SELECT COUNT(*)::BIGINT FROM dv4.licenses WHERE device_id IS NOT NULL",
    )
    .await?;

    let total_revenue = sum(
        pool,
        "SELECT COALESCE(SUM(amount), 0)::BIGINT FROM dv4.sale_logs",
    )
    .await?;
    let month_revenue = sum_args(
        pool,
        "SELECT COALESCE(SUM(amount), 0)::BIGINT FROM dv4.sale_logs WHERE created_at >= $1",
        month_start_utc,
    )
    .await?;
    let total_sales = count(pool, "SELECT COUNT(*)::BIGINT FROM dv4.sale_logs").await?;
    let usage_today = count_args(
        pool,
        "SELECT COUNT(*)::BIGINT FROM dv4.usage_logs WHERE created_at >= $1",
        today_start,
    )
    .await?;
    let usage_total = count(pool, "SELECT COUNT(*)::BIGINT FROM dv4.usage_logs").await?;
    let cache_quizizz = count(pool, "SELECT COUNT(*)::BIGINT FROM dv4.quizizz_cache").await?;
    let cache_kahoot = count(pool, "SELECT COUNT(*)::BIGINT FROM dv4.kahoot_cache").await?;

    Ok(Json(DashboardDto {
        total_licenses,
        active_licenses,
        expired_licenses,
        inactive_licenses,
        bound_licenses,
        total_revenue,
        month_revenue,
        total_sales,
        usage_today,
        usage_total,
        cache_quizizz,
        cache_kahoot,
    }))
}

pub async fn revenue(
    State(state): State<AppState>,
    _auth: AdminAuth,
) -> ApiResult<Json<Vec<RevenuePointDto>>> {
    let since = chrono::Utc::now() - TimeDelta::days(30);

    let rows = sqlx::query_as::<_, RevenueRow>(
        "SELECT to_char(created_at AT TIME ZONE $2, 'YYYY-MM-DD') AS date, \
                COALESCE(SUM(amount), 0)::BIGINT AS total, \
                COUNT(*)::BIGINT AS count \
         FROM dv4.sale_logs \
         WHERE created_at >= $1 \
         GROUP BY 1 ORDER BY 1",
    )
    .bind(since)
    .bind(&state.cfg.app_timezone_name)
    .fetch_all(&state.pool)
    .await?;

    Ok(Json(
        rows.into_iter()
            .map(|row| RevenuePointDto {
                date: row.date,
                total: row.total,
                count: row.count,
            })
            .collect(),
    ))
}

pub async fn usage(
    State(state): State<AppState>,
    _auth: AdminAuth,
) -> ApiResult<Json<Vec<UsagePointDto>>> {
    let since = chrono::Utc::now() - TimeDelta::days(14);

    let rows = sqlx::query_as::<_, UsageChartRow>(
        "SELECT to_char(created_at AT TIME ZONE $2, 'YYYY-MM-DD') AS date, \
                endpoint, \
                COUNT(*)::BIGINT AS count \
         FROM dv4.usage_logs \
         WHERE created_at >= $1 \
         GROUP BY 1, endpoint ORDER BY 1",
    )
    .bind(since)
    .bind(&state.cfg.app_timezone_name)
    .fetch_all(&state.pool)
    .await?;

    Ok(Json(
        rows.into_iter()
            .map(|row| UsagePointDto {
                date: row.date,
                endpoint: row.endpoint,
                count: row.count,
            })
            .collect(),
    ))
}

pub async fn top_users(
    State(state): State<AppState>,
    _auth: AdminAuth,
) -> ApiResult<Json<Vec<TopUserDto>>> {
    let today = local_today(state.tz);
    let first_day = local_midnight_utc(state.tz, month_start(today));

    let rows = sqlx::query_as::<_, TopUserRow>(
        "SELECT license_code AS code, COUNT(*)::BIGINT AS count \
         FROM dv4.usage_logs \
         WHERE created_at >= $1 \
         GROUP BY license_code \
         ORDER BY count DESC \
         LIMIT 10",
    )
    .bind(first_day)
    .fetch_all(&state.pool)
    .await?;

    Ok(Json(
        rows.into_iter()
            .map(|row| TopUserDto {
                code: row.code,
                count: row.count,
            })
            .collect(),
    ))
}

#[derive(Debug, FromRow)]
struct RevenueRow {
    date: String,
    total: i64,
    count: i64,
}

#[derive(Debug, FromRow)]
struct UsageChartRow {
    date: String,
    endpoint: String,
    count: i64,
}

#[derive(Debug, FromRow)]
struct TopUserRow {
    code: Option<String>,
    count: i64,
}

async fn count(pool: &PgPool, sql: &'static str) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar::<_, i64>(sql).fetch_one(pool).await
}

async fn count_args<T>(pool: &PgPool, sql: &'static str, value: T) -> Result<i64, sqlx::Error>
where
    T: for<'q> sqlx::Encode<'q, sqlx::Postgres> + for<'q> sqlx::Type<sqlx::Postgres> + Send,
{
    sqlx::query_scalar::<_, i64>(sql)
        .bind(value)
        .fetch_one(pool)
        .await
}

async fn sum(pool: &PgPool, sql: &'static str) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar::<_, i64>(sql).fetch_one(pool).await
}

async fn sum_args<T>(pool: &PgPool, sql: &'static str, value: T) -> Result<i64, sqlx::Error>
where
    T: for<'q> sqlx::Encode<'q, sqlx::Postgres> + for<'q> sqlx::Type<sqlx::Postgres> + Send,
{
    sqlx::query_scalar::<_, i64>(sql)
        .bind(value)
        .fetch_one(pool)
        .await
}
