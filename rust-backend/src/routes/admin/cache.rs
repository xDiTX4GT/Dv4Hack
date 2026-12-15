use axum::{Json, extract::State};

use crate::{
    error::{ApiError, ApiResult},
    extractors::{AdminAuth, ApiPath},
    models::CacheSummaryRow,
    schemas::response::{CacheDto, MsgDto},
    state::AppState,
    util::time::iso,
};

pub async fn quizizz_list(
    State(state): State<AppState>,
    _auth: AdminAuth,
) -> ApiResult<Json<Vec<CacheDto>>> {
    list(&state, "dv4.quizizz_cache").await
}

pub async fn kahoot_list(
    State(state): State<AppState>,
    _auth: AdminAuth,
) -> ApiResult<Json<Vec<CacheDto>>> {
    list(&state, "dv4.kahoot_cache").await
}

pub async fn quizizz_delete(
    State(state): State<AppState>,
    _auth: AdminAuth,
    ApiPath(pin): ApiPath<String>,
) -> ApiResult<Json<MsgDto>> {
    delete_one(&state, "dv4.quizizz_cache", &pin).await
}

pub async fn kahoot_delete(
    State(state): State<AppState>,
    _auth: AdminAuth,
    ApiPath(pin): ApiPath<String>,
) -> ApiResult<Json<MsgDto>> {
    delete_one(&state, "dv4.kahoot_cache", &pin).await
}

pub async fn quizizz_clear(
    State(state): State<AppState>,
    _auth: AdminAuth,
) -> ApiResult<Json<MsgDto>> {
    clear(&state, "dv4.quizizz_cache", "Semua cache Quizizz dihapus").await
}

pub async fn kahoot_clear(
    State(state): State<AppState>,
    _auth: AdminAuth,
) -> ApiResult<Json<MsgDto>> {
    clear(&state, "dv4.kahoot_cache", "Semua cache Kahoot dihapus").await
}

async fn list(state: &AppState, table: &'static str) -> ApiResult<Json<Vec<CacheDto>>> {
    let rows = sqlx::query_as::<_, CacheSummaryRow>(sqlx::AssertSqlSafe(format!(
        "SELECT id, pin, updated_at FROM {table} ORDER BY updated_at DESC"
    )))
    .fetch_all(&state.pool)
    .await?;

    Ok(Json(
        rows.into_iter()
            .map(|row| CacheDto {
                id: row.id,
                pin: row.pin,
                updated_at: iso(row.updated_at),
            })
            .collect(),
    ))
}

async fn delete_one(state: &AppState, table: &'static str, pin: &str) -> ApiResult<Json<MsgDto>> {
    let id: Option<i64> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT id FROM {table} WHERE pin = $1 LIMIT 1"
    )))
    .bind(pin)
    .fetch_optional(&state.pool)
    .await?;

    let id = id.ok_or_else(|| ApiError::not_found("Not found"))?;

    sqlx::query(sqlx::AssertSqlSafe(format!(
        "DELETE FROM {table} WHERE id = $1"
    )))
    .bind(id)
    .execute(&state.pool)
    .await?;

    Ok(Json(MsgDto::new("Cache dihapus")))
}

async fn clear(state: &AppState, table: &'static str, message: &str) -> ApiResult<Json<MsgDto>> {
    sqlx::query(sqlx::AssertSqlSafe(format!("DELETE FROM {table}")))
        .execute(&state.pool)
        .await?;
    Ok(Json(MsgDto::new(message)))
}
