use std::time::Duration;

use anyhow::{Context, Result};
use axum::http::StatusCode;
use serde_json::Value;
use wreq_util::{Emulation, Profile};

use crate::{config::Config, error::ApiError, models::CheatNetworkAccountRow, util::text::snippet};

const CHALLENGE_MARKERS: [&str; 5] = [
    "just a moment",
    "cf-chl",
    "cf_chl",
    "challenge-platform",
    "enable javascript and cookies",
];

#[derive(Debug, Clone)]
pub struct CnResponse {
    pub status: u16,
    pub content_type: String,
    pub text: String,
}

#[derive(Clone)]
pub struct CheatNetworkClient {
    client: wreq::Client,
    base_url: String,
    default_timeout: Duration,
    user_timeout: Duration,
}

impl CheatNetworkClient {
    pub fn new(cfg: &Config) -> Result<Self> {
        let emulation = parse_emulation(&cfg.cn_emulation);
        let client = wreq::Client::builder()
            .emulation(emulation)
            .timeout(cfg.cn_timeout)
            .redirect(wreq::redirect::Policy::limited(10))
            .build()
            .context("gagal membuat client CheatNetwork (wreq)")?;

        Ok(Self {
            client,
            base_url: cfg.cn_base_url.trim_end_matches('/').to_string(),
            default_timeout: cfg.cn_timeout,
            user_timeout: cfg.cn_user_timeout,
        })
    }

    pub fn answers_url(&self, provider: &str, id: &str) -> String {
        format!("{}/{}/{}/answers", self.base_url, provider, id)
    }

    pub fn me_url(&self) -> String {
        format!("{}/auth/me", self.base_url)
    }

    pub async fn get_answers(
        &self,
        provider: &str,
        id: &str,
        cookie_token: &str,
    ) -> Result<CnResponse, wreq::Error> {
        self.get(
            &self.answers_url(provider, id),
            cookie_token,
            self.default_timeout,
        )
        .await
    }

    pub async fn get_me(&self, cookie_token: &str) -> Result<CnResponse, wreq::Error> {
        self.get(&self.me_url(), cookie_token, self.user_timeout)
            .await
    }

    async fn get(
        &self,
        url: &str,
        cookie_token: &str,
        timeout: Duration,
    ) -> Result<CnResponse, wreq::Error> {
        let response = self
            .client
            .get(url)
            .header("Cookie", format!("token={cookie_token}"))
            .timeout(timeout)
            .send()
            .await?;

        let status = response.status().as_u16();
        let content_type = response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let text = response.text().await?;

        Ok(CnResponse {
            status,
            content_type,
            text,
        })
    }

    /// `/auth/me` response handling. JSON is parsed before the status is
    /// checked, matching the old backend, but the exhausted upstream status is
    /// preserved as the response status.
    pub async fn fetch_me(&self, account: &CheatNetworkAccountRow) -> Result<Value, ApiError> {
        let response = self.get_me(&account.cookie_token).await.map_err(|err| {
            ApiError::bad_gateway(format!("Gagal ambil data CheatNetwork: {err}"))
        })?;

        let data: Value = serde_json::from_str(&response.text).map_err(|_| {
            ApiError::bad_gateway(not_json_detail(&response, "Response CheatNetwork"))
        })?;

        if response.status >= 400 {
            if !data.is_object() {
                return Err(ApiError::bad_gateway(
                    "Response CheatNetwork bukan objek JSON",
                ));
            }
            let detail = data
                .get("detail")
                .filter(|value| truthy(value))
                .or_else(|| data.get("message").filter(|value| truthy(value)))
                .cloned()
                .unwrap_or_else(|| Value::String("Gagal ambil data CheatNetwork".to_string()));
            let detail = match detail {
                Value::String(text) => text,
                other => other.to_string(),
            };
            let status = StatusCode::from_u16(response.status).unwrap_or(StatusCode::BAD_GATEWAY);
            return Err(ApiError::new(status, detail));
        }

        Ok(data)
    }
}

fn parse_emulation(profile: &str) -> Emulation {
    let normalized = profile.to_ascii_lowercase().replace(['_', '-', ' '], "");
    let profile = match normalized.as_str() {
        "chrome129" => Profile::Chrome129,
        "chrome130" => Profile::Chrome130,
        "chrome131" => Profile::Chrome131,
        "chrome132" => Profile::Chrome132,
        "chrome133" => Profile::Chrome133,
        "chrome134" => Profile::Chrome134,
        "chrome135" => Profile::Chrome135,
        "chrome136" => Profile::Chrome136,
        "chrome137" => Profile::Chrome137,
        other => {
            tracing::warn!(
                profile = other,
                "CN_EMULATION tidak dikenal, memakai chrome131"
            );
            Profile::Chrome131
        }
    };

    Emulation::builder().profile(profile).build()
}

pub fn is_challenge(response: &CnResponse) -> bool {
    let text = snippet(&response.text).to_lowercase();
    CHALLENGE_MARKERS.iter().any(|marker| text.contains(marker))
}

/// Human readable upstream error used for proxy failures (HTTP 500 in the old
/// implementation, with the same description the Python client produced).
pub fn describe_http_error(response: &CnResponse) -> String {
    if is_challenge(response) {
        return format!(
            "CheatNetwork menolak request dari server (Cloudflare challenge, HTTP {})",
            response.status
        );
    }
    let snippet = snippet(&response.text);
    if !snippet.is_empty() {
        format!("HTTP {}: {snippet}", response.status)
    } else {
        format!("HTTP {}", response.status)
    }
}

pub fn not_json_detail(response: &CnResponse, context: &str) -> String {
    if is_challenge(response) {
        return format!(
            "{context} bukan JSON: CheatNetwork menolak request dari server (Cloudflare challenge, HTTP {})",
            response.status
        );
    }
    let snippet = snippet(&response.text);
    if !snippet.is_empty() {
        format!(
            "{context} bukan JSON (HTTP {}, {}): {snippet}",
            response.status, response.content_type
        )
    } else {
        format!(
            "{context} bukan JSON (HTTP {}, {})",
            response.status, response.content_type
        )
    }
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
