use chrono::NaiveDate;
use sqlx::PgPool;

use crate::{
    error::ApiError,
    models::{LicenseRow, LicenseWithAccountRow},
    schemas::response::LicenseDto,
};

pub async fn get_license(pool: &PgPool, code: &str) -> Result<Option<LicenseRow>, sqlx::Error> {
    sqlx::query_as::<_, LicenseRow>(
        "SELECT id, code, owner, expired, active, device_id, device_name, \
                bound_at, last_seen, cheatnetwork_account_id \
         FROM dv4.licenses WHERE code = $1 LIMIT 1",
    )
    .bind(code)
    .fetch_optional(pool)
    .await
}

pub fn status(license: &LicenseRow, today: NaiveDate) -> &'static str {
    status_of(license.active, license.expired, today)
}

pub fn status_of(active: bool, expired: NaiveDate, today: NaiveDate) -> &'static str {
    if !active {
        "TIDAK AKTIF"
    } else if expired <= today {
        "EXPIRED"
    } else {
        "AKTIF"
    }
}

pub fn serialize_joined(row: &LicenseWithAccountRow, status: &str) -> LicenseDto {
    LicenseDto::from_joined(row, status)
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use super::status_of;

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).expect("tanggal valid")
    }

    #[test]
    fn computes_status_like_python() {
        let today = date(2026, 12, 15);

        assert_eq!(status_of(false, date(2030, 1, 1), today), "TIDAK AKTIF");
        assert_eq!(status_of(true, today, today), "EXPIRED");
        assert_eq!(status_of(true, date(2020, 1, 1), today), "EXPIRED");
        assert_eq!(status_of(true, date(2026, 12, 16), today), "AKTIF");
    }
}

pub async fn require_license(pool: &PgPool, code: &str) -> Result<LicenseRow, ApiError> {
    get_license(pool, code)
        .await?
        .ok_or_else(|| ApiError::not_found("License tidak ditemukan"))
}
