use sqlx::PgPool;

/// Usage logging must never break the request. Failures are logged and
/// swallowed, mirroring the old `log_usage` behavior.
pub async fn log_usage(
    pool: &PgPool,
    license_code: &str,
    endpoint: &str,
    pin: &str,
    status_code: u16,
) {
    let result = sqlx::query(
        "INSERT INTO dv4.usage_logs (license_code, endpoint, pin, status_code, created_at) \
         VALUES ($1, $2, $3, $4, now())",
    )
    .bind(license_code)
    .bind(endpoint)
    .bind(pin)
    .bind(i32::from(status_code))
    .execute(pool)
    .await;

    if let Err(error) = result {
        tracing::warn!(%error, endpoint, "gagal menulis usage log (diabaikan)");
    }
}
