use chrono::{DateTime, Utc};
use sqlx::FromRow;

#[derive(Debug, Clone, FromRow)]
pub struct SaleLogRow {
    pub id: i64,
    pub license_code: String,
    pub owner: String,
    pub amount: i64,
    pub phone: String,
    pub payment_method: String,
    pub notes: Option<String>,
    pub created_at: DateTime<Utc>,
}
