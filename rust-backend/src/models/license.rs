use chrono::{DateTime, NaiveDate, Utc};
use sqlx::FromRow;

#[derive(Debug, Clone, FromRow)]
pub struct LicenseRow {
    pub id: i64,
    pub code: String,
    pub owner: String,
    pub expired: NaiveDate,
    pub active: bool,
    pub device_id: Option<String>,
    pub device_name: Option<String>,
    pub bound_at: Option<DateTime<Utc>>,
    pub last_seen: Option<DateTime<Utc>>,
    pub cheatnetwork_account_id: Option<i64>,
}

/// Same shape as [`LicenseRow`] plus the joined account name, so the admin list
/// does not need one follow-up query per license.
#[derive(Debug, Clone, FromRow)]
pub struct LicenseWithAccountRow {
    pub id: i64,
    pub code: String,
    pub owner: String,
    pub expired: NaiveDate,
    pub active: bool,
    pub device_id: Option<String>,
    pub device_name: Option<String>,
    pub bound_at: Option<DateTime<Utc>>,
    pub last_seen: Option<DateTime<Utc>>,
    pub cheatnetwork_account_id: Option<i64>,
    pub account_name: Option<String>,
}
