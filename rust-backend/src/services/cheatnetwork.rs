use std::collections::HashMap;

use futures::StreamExt;
use serde_json::Value;
use sqlx::PgPool;

use crate::{
    clients::cheatnetwork::CheatNetworkClient,
    error::ApiError,
    models::{CheatNetworkAccountRow, LicenseRow},
    schemas::response::{AccountDto, AccountUsageDto},
    util::number::{number_or_zero, value_to_string},
};

#[derive(Debug, Clone)]
pub struct UsageSnapshot {
    pub ok: bool,
    pub display_name: String,
    pub user_id: Option<String>,
    pub uses: i64,
    pub max_uses: i64,
    pub uses_left: i64,
    pub timestamp: Value,
    pub error: Option<String>,
}

pub async fn account_for_license(
    pool: &PgPool,
    license: &LicenseRow,
) -> Result<CheatNetworkAccountRow, ApiError> {
    if let Some(account_id) = license.cheatnetwork_account_id {
        if let Some(account) = find_active_by_id(pool, account_id).await? {
            return Ok(account);
        }
    }

    first_active(pool)
        .await?
        .ok_or_else(|| ApiError::server("Belum ada akun cookie CheatNetwork aktif"))
}

pub async fn find_by_id(
    pool: &PgPool,
    account_id: i64,
) -> Result<Option<CheatNetworkAccountRow>, sqlx::Error> {
    sqlx::query_as::<_, CheatNetworkAccountRow>(
        "SELECT id, name, cookie_token, user_id, active \
         FROM dv4.cheatnetwork_accounts WHERE id = $1 LIMIT 1",
    )
    .bind(account_id)
    .fetch_optional(pool)
    .await
}

async fn find_active_by_id(
    pool: &PgPool,
    account_id: i64,
) -> Result<Option<CheatNetworkAccountRow>, sqlx::Error> {
    sqlx::query_as::<_, CheatNetworkAccountRow>(
        "SELECT id, name, cookie_token, user_id, active \
         FROM dv4.cheatnetwork_accounts WHERE id = $1 AND active = TRUE LIMIT 1",
    )
    .bind(account_id)
    .fetch_optional(pool)
    .await
}

pub async fn first_active(pool: &PgPool) -> Result<Option<CheatNetworkAccountRow>, sqlx::Error> {
    sqlx::query_as::<_, CheatNetworkAccountRow>(
        "SELECT id, name, cookie_token, user_id, active \
         FROM dv4.cheatnetwork_accounts WHERE active = TRUE ORDER BY id LIMIT 1",
    )
    .fetch_optional(pool)
    .await
}

pub async fn list_accounts(
    pool: &PgPool,
    only_active: bool,
) -> Result<Vec<CheatNetworkAccountRow>, sqlx::Error> {
    let sql = if only_active {
        "SELECT id, name, cookie_token, user_id, active \
         FROM dv4.cheatnetwork_accounts WHERE active = TRUE ORDER BY id"
    } else {
        "SELECT id, name, cookie_token, user_id, active \
         FROM dv4.cheatnetwork_accounts ORDER BY id"
    };
    sqlx::query_as::<_, CheatNetworkAccountRow>(sql)
        .fetch_all(pool)
        .await
}

pub async fn resolve_account_id(
    pool: &PgPool,
    account_id: Option<i64>,
) -> Result<Option<i64>, ApiError> {
    match account_id {
        None => Ok(first_active(pool).await?.map(|account| account.id)),
        Some(id) => {
            let found: Option<i64> = sqlx::query_scalar(
                "SELECT id FROM dv4.cheatnetwork_accounts WHERE id = $1 LIMIT 1",
            )
            .bind(id)
            .fetch_optional(pool)
            .await?;
            match found {
                Some(id) => Ok(Some(id)),
                None => Err(ApiError::bad_request("Akun CheatNetwork tidak ditemukan")),
            }
        }
    }
}

pub fn snapshot_from(
    account: &CheatNetworkAccountRow,
    result: Result<Value, ApiError>,
) -> UsageSnapshot {
    match result {
        Ok(data) => {
            let usage = data.get("usage").cloned().unwrap_or(Value::Null);
            let display_name = data
                .get("_displayName")
                .filter(|value| truthy(value))
                .or_else(|| data.get("username").filter(|value| truthy(value)))
                .and_then(value_to_string)
                .unwrap_or_else(|| account.name.clone());

            let user_id = data
                .get("userId")
                .filter(|value| truthy(value))
                .and_then(value_to_string)
                .or_else(|| account.user_id.clone());

            UsageSnapshot {
                ok: true,
                display_name,
                user_id,
                uses: number_or_zero(usage.get("uses").unwrap_or(&Value::Null)),
                max_uses: number_or_zero(usage.get("maxUses").unwrap_or(&Value::Null)),
                uses_left: number_or_zero(usage.get("usesLeft").unwrap_or(&Value::Null)),
                timestamp: usage.get("timestamp").cloned().unwrap_or(Value::Null),
                error: None,
            }
        }
        Err(error) => UsageSnapshot {
            ok: false,
            display_name: account.name.clone(),
            user_id: account.user_id.clone(),
            uses: 0,
            max_uses: 0,
            uses_left: 0,
            timestamp: Value::Null,
            error: Some(error.detail()),
        },
    }
}

/// Fetches `/auth/me` for every account concurrently (bounded), then builds the
/// DTO list. This replaces the old sequential N+1 remote calls while preserving
/// the per-account `ok/error` contract.
pub async fn build_account_dtos(
    pool: &PgPool,
    cn: &CheatNetworkClient,
    accounts: Vec<CheatNetworkAccountRow>,
    include_token: bool,
    concurrency: usize,
) -> Result<Vec<AccountDto>, ApiError> {
    if accounts.is_empty() {
        return Ok(Vec::new());
    }

    let results: Vec<Result<Value, ApiError>> = futures::stream::iter(accounts.iter().cloned())
        .map(|account| {
            let cn = cn.clone();
            async move { cn.fetch_me(&account).await }
        })
        .buffered(concurrency.max(1))
        .collect()
        .await;

    let counts = license_counts(pool).await?;

    let mut dtos = Vec::with_capacity(accounts.len());
    let mut user_updates = Vec::new();

    for (account, result) in accounts.iter().zip(results) {
        let snapshot = snapshot_from(account, result);
        if let Some(user_id) = &snapshot.user_id {
            if account.user_id.as_deref() != Some(user_id.as_str()) {
                user_updates.push((account.id, user_id.clone()));
            }
        }

        dtos.push(AccountDto {
            id: account.id,
            name: account.name.clone(),
            user_id: snapshot.user_id,
            active: account.active,
            license_count: counts.get(&account.id).copied().unwrap_or(0),
            usage: AccountUsageDto {
                uses: snapshot.uses,
                max_uses: snapshot.max_uses,
                uses_left: snapshot.uses_left,
                timestamp: snapshot.timestamp,
            },
            display_name: snapshot.display_name,
            ok: snapshot.ok,
            error: snapshot.error,
            cookie_token: include_token.then(|| account.cookie_token.clone()),
        });
    }

    for (account_id, user_id) in user_updates {
        sqlx::query(
            "UPDATE dv4.cheatnetwork_accounts SET user_id = $1, updated_at = now() \
             WHERE id = $2 AND user_id IS DISTINCT FROM $1",
        )
        .bind(user_id)
        .bind(account_id)
        .execute(pool)
        .await?;
    }

    Ok(dtos)
}

async fn license_counts(pool: &PgPool) -> Result<HashMap<i64, i64>, sqlx::Error> {
    let rows: Vec<(Option<i64>, i64)> = sqlx::query_as(
        "SELECT cheatnetwork_account_id, COUNT(*)::BIGINT \
         FROM dv4.licenses GROUP BY cheatnetwork_account_id",
    )
    .fetch_all(pool)
    .await?;

    Ok(rows
        .into_iter()
        .filter_map(|(account_id, count)| account_id.map(|id| (id, count)))
        .collect())
}

fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64().is_some_and(|number| number != 0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(items) => !items.is_empty(),
        Value::Object(map) => !map.is_empty(),
    }
}
