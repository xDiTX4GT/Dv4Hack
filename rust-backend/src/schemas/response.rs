use serde::Serialize;
use serde_json::Value;

use crate::models::{LicenseRow, LicenseWithAccountRow, SaleLogRow, UsageLogRow};
use crate::util::time::iso;

#[derive(Debug, Serialize)]
pub struct StatusDto {
    pub ok: bool,
}

#[derive(Debug, Serialize)]
pub struct CheckDto {
    pub code: String,
    pub owner: String,
    pub expired: String,
    pub active: bool,
    pub status: String,
}

impl CheckDto {
    pub fn from_license(license: &LicenseRow, status: &str) -> Self {
        Self {
            code: license.code.clone(),
            owner: license.owner.clone(),
            expired: format_date(license.expired),
            active: license.active,
            status: status.to_string(),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct LicenseDto {
    pub id: i64,
    pub code: String,
    pub owner: String,
    pub expired: String,
    pub active: bool,
    pub status: String,
    pub device_id: Option<String>,
    pub device_name: Option<String>,
    pub bound_at: Option<String>,
    pub last_seen: Option<String>,
    pub is_bound: bool,
    pub cheatnetwork_account_id: Option<i64>,
    pub cheatnetwork_account_name: Option<String>,
}

impl LicenseDto {
    pub fn from_joined(row: &LicenseWithAccountRow, status: &str) -> Self {
        Self {
            id: row.id,
            code: row.code.clone(),
            owner: row.owner.clone(),
            expired: format_date(row.expired),
            active: row.active,
            status: status.to_string(),
            device_id: row.device_id.clone(),
            device_name: row.device_name.clone(),
            bound_at: row.bound_at.map(iso),
            last_seen: row.last_seen.map(iso),
            is_bound: row
                .device_id
                .as_deref()
                .is_some_and(|value| !value.is_empty()),
            cheatnetwork_account_id: row.cheatnetwork_account_id,
            cheatnetwork_account_name: row.account_name.clone(),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct AccountUsageDto {
    pub uses: i64,
    pub max_uses: i64,
    pub uses_left: i64,
    pub timestamp: Value,
}

#[derive(Debug, Serialize)]
pub struct AccountDto {
    pub id: i64,
    pub name: String,
    pub user_id: Option<String>,
    pub active: bool,
    pub license_count: i64,
    pub usage: AccountUsageDto,
    pub display_name: String,
    pub ok: bool,
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cookie_token: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct AccountOptionDto {
    #[serde(flatten)]
    pub account: AccountDto,
    pub label: String,
}

#[derive(Debug, Serialize)]
pub struct DashboardDto {
    pub total_licenses: i64,
    pub active_licenses: i64,
    pub expired_licenses: i64,
    pub inactive_licenses: i64,
    pub bound_licenses: i64,
    pub total_revenue: i64,
    pub month_revenue: i64,
    pub total_sales: i64,
    pub usage_today: i64,
    pub usage_total: i64,
    pub cache_quizizz: i64,
    pub cache_kahoot: i64,
}

#[derive(Debug, Serialize)]
pub struct RevenuePointDto {
    pub date: String,
    pub total: i64,
    pub count: i64,
}

#[derive(Debug, Serialize)]
pub struct UsagePointDto {
    pub date: String,
    pub endpoint: String,
    pub count: i64,
}

#[derive(Debug, Serialize)]
pub struct TopUserDto {
    pub code: Option<String>,
    pub count: i64,
}

#[derive(Debug, Serialize)]
pub struct CacheDto {
    pub id: i64,
    pub pin: String,
    pub updated_at: String,
}

#[derive(Debug, Serialize)]
pub struct SaleDto {
    pub id: i64,
    pub license_code: String,
    pub owner: String,
    pub amount: i64,
    pub phone: String,
    pub payment_method: String,
    pub notes: Option<String>,
    pub created_at: String,
}

impl From<&SaleLogRow> for SaleDto {
    fn from(row: &SaleLogRow) -> Self {
        Self {
            id: row.id,
            license_code: row.license_code.clone(),
            owner: row.owner.clone(),
            amount: row.amount,
            phone: row.phone.clone(),
            payment_method: row.payment_method.clone(),
            notes: row.notes.clone(),
            created_at: iso(row.created_at),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct UsageLogDto {
    pub id: i64,
    pub license_code: Option<String>,
    pub endpoint: String,
    pub pin: Option<String>,
    pub status_code: i32,
    pub created_at: String,
}

impl From<&UsageLogRow> for UsageLogDto {
    fn from(row: &UsageLogRow) -> Self {
        Self {
            id: row.id,
            license_code: row.license_code.clone(),
            endpoint: row.endpoint.clone(),
            pin: row.pin.clone(),
            status_code: row.status_code,
            created_at: iso(row.created_at),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct DeviceDto {
    pub code: String,
    pub is_bound: bool,
    pub device_id: Option<String>,
    pub device_name: Option<String>,
    pub bound_at: Option<String>,
    pub last_seen: Option<String>,
}

impl From<&LicenseRow> for DeviceDto {
    fn from(row: &LicenseRow) -> Self {
        Self {
            code: row.code.clone(),
            is_bound: row
                .device_id
                .as_deref()
                .is_some_and(|value| !value.is_empty()),
            device_id: row.device_id.clone(),
            device_name: row.device_name.clone(),
            bound_at: row.bound_at.map(iso),
            last_seen: row.last_seen.map(iso),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct AuthDto {
    pub api_key: String,
}

#[derive(Debug, Serialize)]
pub struct MsgDto {
    pub msg: String,
}

impl MsgDto {
    pub fn new(msg: impl Into<String>) -> Self {
        Self { msg: msg.into() }
    }
}

#[derive(Debug, Serialize)]
pub struct CreatedDto {
    pub msg: String,
    pub id: i64,
}

#[derive(Debug, Serialize)]
pub struct UnlinkedDto {
    pub msg: String,
    pub unlinked_licenses: i64,
}

#[derive(Debug, Serialize)]
pub struct ResetDeviceDto {
    pub msg: String,
    pub previous_device: String,
}

pub fn format_date(date: chrono::NaiveDate) -> String {
    date.format("%Y-%m-%d").to_string()
}

#[cfg(test)]
mod tests {
    use chrono::{NaiveDate, TimeZone, Utc};

    use super::format_date;
    use crate::util::time::iso;

    #[test]
    fn formats_dates_like_python() {
        let date = NaiveDate::from_ymd_opt(2026, 3, 7).unwrap();
        assert_eq!(format_date(date), "2026-03-07");
    }

    #[test]
    fn serializes_timestamps_as_utc_iso8601() {
        let timestamp = Utc.with_ymd_and_hms(2026, 3, 7, 8, 9, 10).unwrap();
        assert_eq!(iso(timestamp), "2026-03-07T08:09:10Z");
    }
}
