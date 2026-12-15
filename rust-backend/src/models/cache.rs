use chrono::{DateTime, Utc};
use sqlx::FromRow;

#[derive(Debug, Clone, FromRow)]
pub struct CacheRow {
    pub response_data: String,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
pub struct CacheSummaryRow {
    pub id: i64,
    pub pin: String,
    pub updated_at: DateTime<Utc>,
}
