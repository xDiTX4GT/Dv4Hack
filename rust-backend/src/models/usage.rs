use chrono::{DateTime, Utc};
use sqlx::FromRow;

#[derive(Debug, Clone, FromRow)]
pub struct UsageLogRow {
    pub id: i64,
    pub license_code: Option<String>,
    pub endpoint: String,
    pub pin: Option<String>,
    pub status_code: i32,
    pub created_at: DateTime<Utc>,
}
