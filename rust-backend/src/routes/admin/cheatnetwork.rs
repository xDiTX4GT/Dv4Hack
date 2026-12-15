use axum::{Json, extract::State};
use serde_json::Value;

use crate::{
    error::{ApiError, ApiResult},
    extractors::{AdminAuth, ApiJson, ApiPath},
    schemas::{
        request::CheatNetworkAccountCreate,
        response::{AccountDto, AccountOptionDto, CreatedDto, MsgDto, UnlinkedDto},
    },
    services::cheatnetwork,
    state::AppState,
};

pub async fn me(State(state): State<AppState>, _auth: AdminAuth) -> ApiResult<Json<Value>> {
    let account = cheatnetwork::first_active(&state.pool)
        .await?
        .ok_or_else(|| ApiError::not_found("Belum ada akun CheatNetwork"))?;
    let data = state.cn.fetch_me(&account).await?;
    Ok(Json(data))
}

pub async fn list(
    State(state): State<AppState>,
    _auth: AdminAuth,
) -> ApiResult<Json<Vec<AccountDto>>> {
    let accounts = cheatnetwork::list_accounts(&state.pool, false).await?;
    let dtos = cheatnetwork::build_account_dtos(
        &state.pool,
        &state.cn,
        accounts,
        false,
        state.cfg.cn_usage_concurrency,
    )
    .await?;
    Ok(Json(dtos))
}

pub async fn options(
    State(state): State<AppState>,
    _auth: AdminAuth,
) -> ApiResult<Json<Vec<AccountOptionDto>>> {
    let accounts = cheatnetwork::list_accounts(&state.pool, true).await?;
    let dtos = cheatnetwork::build_account_dtos(
        &state.pool,
        &state.cn,
        accounts,
        false,
        state.cfg.cn_usage_concurrency,
    )
    .await?;

    let options = dtos
        .into_iter()
        .map(|account| AccountOptionDto {
            label: format!(
                "{} ({}/{})",
                account.name, account.usage.uses, account.usage.max_uses
            ),
            account,
        })
        .collect();

    Ok(Json(options))
}

pub async fn get_one(
    State(state): State<AppState>,
    _auth: AdminAuth,
    ApiPath(account_id): ApiPath<i64>,
) -> ApiResult<Json<AccountDto>> {
    let account = cheatnetwork::find_by_id(&state.pool, account_id)
        .await?
        .ok_or_else(|| ApiError::not_found("Akun CheatNetwork tidak ditemukan"))?;

    let mut dtos = cheatnetwork::build_account_dtos(
        &state.pool,
        &state.cn,
        vec![account],
        true,
        state.cfg.cn_usage_concurrency,
    )
    .await?;

    dtos.pop()
        .map(Json)
        .ok_or_else(|| ApiError::not_found("Akun CheatNetwork tidak ditemukan"))
}

pub async fn create(
    State(state): State<AppState>,
    _auth: AdminAuth,
    ApiJson(payload): ApiJson<CheatNetworkAccountCreate>,
) -> ApiResult<Json<CreatedDto>> {
    let name = payload.name.trim().to_string();
    let token = normalize_token(&payload.cookie_token);

    if name.is_empty() || token.is_empty() {
        return Err(ApiError::bad_request(
            "Nama akun dan token cookie wajib diisi",
        ));
    }

    let id: i64 = sqlx::query_scalar(
        "INSERT INTO dv4.cheatnetwork_accounts (name, cookie_token, active) \
         VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(&name)
    .bind(&token)
    .bind(payload.active)
    .fetch_one(&state.pool)
    .await?;

    Ok(Json(CreatedDto {
        msg: "Akun CheatNetwork ditambahkan".to_string(),
        id,
    }))
}

pub async fn update(
    State(state): State<AppState>,
    _auth: AdminAuth,
    ApiPath(account_id): ApiPath<i64>,
    ApiJson(payload): ApiJson<CheatNetworkAccountCreate>,
) -> ApiResult<Json<MsgDto>> {
    let _account = cheatnetwork::find_by_id(&state.pool, account_id)
        .await?
        .ok_or_else(|| ApiError::not_found("Akun CheatNetwork tidak ditemukan"))?;

    let name = payload.name.trim().to_string();
    let token = normalize_token(&payload.cookie_token);

    if name.is_empty() || token.is_empty() {
        return Err(ApiError::bad_request(
            "Nama akun dan token cookie wajib diisi",
        ));
    }

    sqlx::query(
        "UPDATE dv4.cheatnetwork_accounts \
         SET name = $1, cookie_token = $2, active = $3, updated_at = now() \
         WHERE id = $4",
    )
    .bind(&name)
    .bind(&token)
    .bind(payload.active)
    .bind(account_id)
    .execute(&state.pool)
    .await?;

    Ok(Json(MsgDto::new("Akun CheatNetwork diupdate")))
}

pub async fn delete(
    State(state): State<AppState>,
    _auth: AdminAuth,
    ApiPath(account_id): ApiPath<i64>,
) -> ApiResult<Json<UnlinkedDto>> {
    let _account = cheatnetwork::find_by_id(&state.pool, account_id)
        .await?
        .ok_or_else(|| ApiError::not_found("Akun CheatNetwork tidak ditemukan"))?;

    let mut tx = state.pool.begin().await?;

    let linked: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)::BIGINT FROM dv4.licenses WHERE cheatnetwork_account_id = $1",
    )
    .bind(account_id)
    .fetch_one(&mut *tx)
    .await?;

    sqlx::query(
        "UPDATE dv4.licenses SET cheatnetwork_account_id = NULL, updated_at = now() \
         WHERE cheatnetwork_account_id = $1",
    )
    .bind(account_id)
    .execute(&mut *tx)
    .await?;

    sqlx::query("DELETE FROM dv4.cheatnetwork_accounts WHERE id = $1")
        .bind(account_id)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;

    Ok(Json(UnlinkedDto {
        msg: "Akun CheatNetwork dihapus".to_string(),
        unlinked_licenses: linked,
    }))
}

fn normalize_token(raw: &str) -> String {
    let trimmed = raw.trim();
    trimmed
        .strip_prefix("token=")
        .unwrap_or(trimmed)
        .trim()
        .to_string()
}
