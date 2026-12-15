use chrono::Utc;
use sha2::{Digest, Sha256};
use sqlx::PgPool;

use crate::{error::ApiError, models::LicenseRow, util::text::truncate_chars};

#[derive(Debug, Clone)]
pub struct DeviceInfo {
    pub device_id: String,
    pub device_name: String,
}

const DEVICE_MISMATCH: &str = "Token sudah digunakan di perangkat lain. Hubungi admin untuk reset.";

/// Derives the device identity exactly like the Python implementation:
/// explicit `x-device-id` wins, otherwise SHA-256 of
/// `"{authorization}||{user-agent}"` truncated to 32 hex characters.
pub fn extract(
    authorization: &str,
    x_device_id: Option<&str>,
    user_agent: Option<&str>,
) -> DeviceInfo {
    let user_agent = user_agent.unwrap_or("");
    let explicit = x_device_id.map(str::trim).filter(|value| !value.is_empty());

    let device_id = match explicit {
        Some(value) => value.to_string(),
        None => {
            let raw = format!("{authorization}||{user_agent}");
            let digest = Sha256::digest(raw.as_bytes());
            hex::encode(digest).chars().take(32).collect()
        }
    };

    let device_name = if user_agent.is_empty() {
        "Unknown".to_string()
    } else {
        truncate_chars(user_agent, 120)
    };

    DeviceInfo {
        device_id,
        device_name,
    }
}

/// Binds the first device or refreshes `last_seen` for the matching device.
/// The conditional update avoids double-binding on concurrent first requests.
pub async fn validate_and_bind(
    pool: &PgPool,
    license: &LicenseRow,
    info: &DeviceInfo,
) -> Result<(), ApiError> {
    let now = Utc::now();
    let bound_device = license
        .device_id
        .as_deref()
        .filter(|value| !value.is_empty());

    match bound_device {
        None => {
            let result = sqlx::query(
                "UPDATE dv4.licenses \
                 SET device_id = $1, device_name = $2, bound_at = $3, last_seen = $3, updated_at = now() \
                 WHERE id = $4 AND (device_id IS NULL OR device_id = '')",
            )
            .bind(&info.device_id)
            .bind(&info.device_name)
            .bind(now)
            .bind(license.id)
            .execute(pool)
            .await?;

            if result.rows_affected() == 1 {
                return Ok(());
            }

            // Another request may have bound the license between the read and
            // the update. Accept it only if it bound the same device.
            let current: Option<String> =
                sqlx::query_scalar("SELECT device_id FROM dv4.licenses WHERE id = $1 LIMIT 1")
                    .bind(license.id)
                    .fetch_optional(pool)
                    .await?
                    .flatten();

            if current.as_deref() == Some(info.device_id.as_str()) {
                touch(pool, license.id, now).await?;
                Ok(())
            } else {
                Err(ApiError::conflict(DEVICE_MISMATCH))
            }
        }
        Some(current) if current == info.device_id => {
            touch(pool, license.id, now).await?;
            Ok(())
        }
        Some(_) => Err(ApiError::conflict(DEVICE_MISMATCH)),
    }
}

async fn touch(pool: &PgPool, license_id: i64, now: chrono::DateTime<Utc>) -> Result<(), ApiError> {
    sqlx::query("UPDATE dv4.licenses SET last_seen = $1, updated_at = now() WHERE id = $2")
        .bind(now)
        .bind(license_id)
        .execute(pool)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::extract;

    #[test]
    fn prefers_explicit_device_id_and_trims_it() {
        let info = extract("Bearer abc", Some("  device-1  "), Some("Test UA"));

        assert_eq!(info.device_id, "device-1");
        assert_eq!(info.device_name, "Test UA");
    }

    #[test]
    fn falls_back_to_first_32_hex_chars_of_sha256() {
        let info = extract("Bearer abc", None, Some("UA"));
        let expected = {
            use sha2::{Digest, Sha256};
            let raw = "Bearer abc||UA";
            hex::encode(Sha256::digest(raw.as_bytes()))
                .chars()
                .take(32)
                .collect::<String>()
        };

        assert_eq!(info.device_id, expected);
        assert_eq!(info.device_id.len(), 32);
    }

    #[test]
    fn ignores_blank_device_id_and_names_unknown_agents() {
        let info = extract("Bearer abc", Some("   "), None);

        assert_eq!(info.device_name, "Unknown");
        assert_eq!(info.device_id.len(), 32);
    }

    #[test]
    fn truncates_device_name_to_120_chars() {
        let user_agent = "a".repeat(200);
        let info = extract("Bearer abc", Some("id"), Some(&user_agent));

        assert_eq!(info.device_name.chars().count(), 120);
    }
}
