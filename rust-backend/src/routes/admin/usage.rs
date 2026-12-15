use axum::{Json, extract::State};

use crate::{
    error::{ApiError, ApiResult},
    extractors::{AdminAuth, ApiQuery},
    models::UsageLogRow,
    schemas::{
        request::UsageQuery,
        response::{MsgDto, UsageLogDto},
    },
    state::AppState,
};

const DEFAULT_LIMIT: i64 = 200;
const MAX_LIMIT: i64 = 5000;

pub async fn list(
    State(state): State<AppState>,
    _auth: AdminAuth,
    ApiQuery(query): ApiQuery<UsageQuery>,
) -> ApiResult<Json<Vec<UsageLogDto>>> {
    let limit = query.limit.unwrap_or(DEFAULT_LIMIT);
    if !(1..=MAX_LIMIT).contains(&limit) {
        return Err(ApiError::validation(format!(
            "limit harus antara 1 dan {MAX_LIMIT}"
        )));
    }

    let rows = sqlx::query_as::<_, UsageLogRow>(
        "SELECT id, license_code, endpoint, pin, status_code, created_at \
         FROM dv4.usage_logs ORDER BY created_at DESC LIMIT $1",
    )
    .bind(limit)
    .fetch_all(&state.pool)
    .await?;

    Ok(Json(rows.iter().map(UsageLogDto::from).collect()))
}

pub async fn clear(State(state): State<AppState>, _auth: AdminAuth) -> ApiResult<Json<MsgDto>> {
    sqlx::query("DELETE FROM dv4.usage_logs")
        .execute(&state.pool)
        .await?;
    Ok(Json(MsgDto::new("Usage log dibersihkan")))
}
