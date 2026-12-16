use std::{env, path::PathBuf, str::FromStr, time::Duration};

use anyhow::{Context, Result, bail};
use chrono_tz::Tz;

const DEFAULT_BIND_HOST: &str = "0.0.0.0";
const DEFAULT_BIND_PORT: &str = "8000";
const DEFAULT_TIMEZONE: &str = "Asia/Jakarta";
const DEFAULT_CACHE_TTL_SECONDS: u64 = 30 * 24 * 60 * 60; // 30 days
const DEFAULT_DATABASE_MAX_CONNECTIONS: u32 = 15;
const DEFAULT_CN_BASE_URL: &str = "https://api.cheatnetwork.eu";
const DEFAULT_CN_TIMEOUT_SECONDS: u64 = 20;
const DEFAULT_CN_USER_TIMEOUT_SECONDS: u64 = 15;
const DEFAULT_CN_EMULATION: &str = "chrome131";
const DEFAULT_CN_USAGE_CONCURRENCY: usize = 4;
const DEFAULT_STATUS_CHECK_URL: &str = "https://dv4hack.vercel.app/rust-api/quizizz";
const DEFAULT_STATUS_CHECK_PIN: &str = "762095";
const DEFAULT_STATUS_TIMEOUT_SECONDS: u64 = 20;

#[derive(Debug, Clone)]
pub struct Config {
    pub database_url: String,
    pub database_max_connections: u32,
    pub auto_migrate: bool,

    pub api_key: String,
    pub admin_user: String,
    pub admin_pass: String,
    pub test_token: Option<String>,

    pub bind_addr: String,
    pub app_timezone: Tz,
    pub app_timezone_name: String,
    pub cache_ttl: Duration,

    pub cn_base_url: String,
    pub cn_timeout: Duration,
    pub cn_user_timeout: Duration,
    pub cn_emulation: String,
    pub cn_proxy_url: Option<String>,
    pub cn_usage_concurrency: usize,

    pub status_check_url: String,
    pub status_check_pin: String,
    pub status_timeout: Duration,
}

impl Config {
    pub fn from_env() -> Result<Self> {
        let database_url = normalize_database_url(&required("DATABASE_URL")?);
        let api_key = required("API_KEY")?;
        let admin_user = required("ADMIN_USER")?;
        let admin_pass = required("ADMIN_PASS")?;

        let app_timezone_name =
            optional("APP_TIMEZONE").unwrap_or_else(|| DEFAULT_TIMEZONE.to_string());
        let app_timezone = Tz::from_str(&app_timezone_name)
            .with_context(|| format!("APP_TIMEZONE tidak valid: {app_timezone_name}"))?;

        let cache_ttl_seconds: u64 = parse_or("CACHE_TTL_SECONDS", DEFAULT_CACHE_TTL_SECONDS)?;

        let bind_addr = match optional("BIND_ADDR") {
            Some(addr) => addr,
            None => format!(
                "{}:{}",
                optional("HOST").unwrap_or_else(|| DEFAULT_BIND_HOST.to_string()),
                optional("PORT").unwrap_or_else(|| DEFAULT_BIND_PORT.to_string())
            ),
        };

        Ok(Self {
            database_url,
            database_max_connections: parse_or(
                "DATABASE_MAX_CONNECTIONS",
                DEFAULT_DATABASE_MAX_CONNECTIONS,
            )?,
            auto_migrate: parse_bool("AUTO_MIGRATE", true)?,

            api_key,
            admin_user,
            admin_pass,
            test_token: optional("TEST_TOKEN"),

            bind_addr,
            app_timezone,
            app_timezone_name,
            cache_ttl: Duration::from_secs(cache_ttl_seconds),

            cn_base_url: optional("CN_BASE_URL").unwrap_or_else(|| DEFAULT_CN_BASE_URL.to_string()),
            cn_timeout: Duration::from_secs(parse_or(
                "CN_TIMEOUT_SECONDS",
                DEFAULT_CN_TIMEOUT_SECONDS,
            )?),
            cn_user_timeout: Duration::from_secs(parse_or(
                "CN_USER_TIMEOUT_SECONDS",
                DEFAULT_CN_USER_TIMEOUT_SECONDS,
            )?),
            cn_emulation: optional("CN_EMULATION")
                .unwrap_or_else(|| DEFAULT_CN_EMULATION.to_string()),
            cn_proxy_url: optional("CN_PROXY_URL"),
            cn_usage_concurrency: parse_or("CN_USAGE_CONCURRENCY", DEFAULT_CN_USAGE_CONCURRENCY)?,

            status_check_url: optional("STATUS_CHECK_URL")
                .unwrap_or_else(|| DEFAULT_STATUS_CHECK_URL.to_string()),
            status_check_pin: optional("STATUS_CHECK_PIN")
                .unwrap_or_else(|| DEFAULT_STATUS_CHECK_PIN.to_string()),
            status_timeout: Duration::from_secs(parse_or(
                "STATUS_TIMEOUT_SECONDS",
                DEFAULT_STATUS_TIMEOUT_SECONDS,
            )?),
        })
    }

    /// Cache is considered permanent when the configured TTL resolves to zero.
    pub fn cache_is_permanent(&self) -> bool {
        self.cache_ttl.is_zero()
    }
}

/// Loads `.env` files similarly to python-dotenv: process environment always
/// wins, and files are only loaded if they exist. We probe the usual working
/// directories used during development and deployment.
pub fn load_env() {
    let mut candidates = Vec::new();
    if let Ok(cwd) = env::current_dir() {
        candidates.push(cwd.join(".env"));
        candidates.push(cwd.join("..").join(".env"));
        candidates.push(cwd.join("..").join("..").join(".env"));
        candidates.push(cwd.join("backend").join(".env"));
        // Running from `rust-backend/` next to the Python app.
        candidates.push(cwd.join("..").join("backend").join(".env"));
    }
    for path in dedupe(candidates) {
        if path.is_file() {
            let _ = dotenvy::from_path(&path);
        }
    }
}

fn dedupe(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for path in paths {
        if !out.contains(&path) {
            out.push(path);
        }
    }
    out
}

fn optional(key: &str) -> Option<String> {
    env::var(key)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn required(key: &str) -> Result<String> {
    match optional(key) {
        Some(value) => Ok(value),
        None => bail!("{key} belum diset!"),
    }
}

fn parse_or<T>(key: &str, default: T) -> Result<T>
where
    T: FromStr,
    T::Err: std::fmt::Display,
{
    match optional(key) {
        Some(raw) => raw
            .parse::<T>()
            .map_err(|err| anyhow::anyhow!("{key} tidak valid ({raw}): {err}")),
        None => Ok(default),
    }
}

fn parse_bool(key: &str, default: bool) -> Result<bool> {
    match optional(key) {
        Some(raw) => match raw.to_ascii_lowercase().as_str() {
            "1" | "true" | "yes" | "on" => Ok(true),
            "0" | "false" | "no" | "off" => Ok(false),
            _ => bail!("{key} tidak valid ({raw}); gunakan true/false"),
        },
        None => Ok(default),
    }
}

/// SQLAlchemy URLs such as `postgresql+psycopg2://...` are not understood by
/// sqlx. Strip the driver suffix while keeping the rest of the URL untouched.
pub fn normalize_database_url(raw: &str) -> String {
    let raw = raw.trim();
    if let Some(scheme_end) = raw.find("://") {
        let scheme = &raw[..scheme_end];
        if let Some((base, _driver)) = scheme.split_once('+') {
            if base == "postgres" || base == "postgresql" {
                return format!("{base}://{}", &raw[scheme_end + 3..]);
            }
        }
    }
    raw.to_string()
}

#[cfg(test)]
mod tests {
    use super::normalize_database_url;

    #[test]
    fn normalizes_sqlalchemy_url() {
        assert_eq!(
            normalize_database_url("postgresql+psycopg2://u:p@localhost:5432/db?sslmode=require"),
            "postgresql://u:p@localhost:5432/db?sslmode=require"
        );
    }

    #[test]
    fn keeps_plain_url() {
        assert_eq!(
            normalize_database_url("postgres://u:p@localhost/db"),
            "postgres://u:p@localhost/db"
        );
    }
}
