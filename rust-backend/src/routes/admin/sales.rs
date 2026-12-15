use axum::{Json, extract::State};

use crate::{
    error::{ApiError, ApiResult},
    extractors::{AdminAuth, ApiJson, ApiPath},
    models::SaleLogRow,
    schemas::{
        request::SaleCreate,
        response::{CreatedDto, MsgDto, SaleDto},
    },
    state::AppState,
};

pub async fn list(
    State(state): State<AppState>,
    _auth: AdminAuth,
) -> ApiResult<Json<Vec<SaleDto>>> {
    let rows = sqlx::query_as::<_, SaleLogRow>(
        "SELECT id, license_code, owner, amount, phone, payment_method, notes, created_at \
         FROM dv4.sale_logs ORDER BY created_at DESC",
    )
    .fetch_all(&state.pool)
    .await?;

    Ok(Json(rows.iter().map(SaleDto::from).collect()))
}

pub async fn create(
    State(state): State<AppState>,
    _auth: AdminAuth,
    ApiJson(payload): ApiJson<SaleCreate>,
) -> ApiResult<Json<CreatedDto>> {
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO dv4.sale_logs \
         (license_code, owner, amount, phone, payment_method, notes, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6, now()) RETURNING id",
    )
    .bind(&payload.license_code)
    .bind(&payload.owner)
    .bind(payload.amount)
    .bind(&payload.phone)
    .bind(&payload.payment_method)
    .bind(&payload.notes)
    .fetch_one(&state.pool)
    .await?;

    Ok(Json(CreatedDto {
        msg: "Penjualan dicatat".to_string(),
        id,
    }))
}

pub async fn delete(
    State(state): State<AppState>,
    _auth: AdminAuth,
    ApiPath(sale_id): ApiPath<i64>,
) -> ApiResult<Json<MsgDto>> {
    let exists: Option<i64> =
        sqlx::query_scalar("SELECT id FROM dv4.sale_logs WHERE id = $1 LIMIT 1")
            .bind(sale_id)
            .fetch_optional(&state.pool)
            .await?;

    if exists.is_none() {
        return Err(ApiError::not_found("Not found"));
    }

    sqlx::query("DELETE FROM dv4.sale_logs WHERE id = $1")
        .bind(sale_id)
        .execute(&state.pool)
        .await?;

    Ok(Json(MsgDto::new("Dihapus")))
}
