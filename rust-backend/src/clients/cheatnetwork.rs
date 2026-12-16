use std::time::Duration;

use anyhow::{Context, Result};
use axum::http::StatusCode;
use serde_json::Value;
use wreq::IntoEmulation;
use wreq::header::{ACCEPT_ENCODING, HeaderMap, HeaderValue, OrigHeaderMap};
use wreq::http2::{StreamDependency, StreamId};
use wreq_util::{Emulation, Profile};

use crate::{config::Config, error::ApiError, models::CheatNetworkAccountRow, util::text::snippet};

const CHALLENGE_MARKERS: [&str; 5] = [
    "just a moment",
    "cf-chl",
    "cf_chl",
    "challenge-platform",
    "enable javascript and cookies",
];

/// Chrome 131 sends exactly this value. `wreq` would otherwise inject its own
/// `zstd,gzip,deflate,br`, which is a well-known non-browser signature that
/// Cloudflare Bot Management scores as automated.
const CHROME_ACCEPT_ENCODING: &str = "gzip, deflate, br, zstd";

/// Headers Chrome navigations send that `wreq-util`'s Chrome profile does not
/// add. Omitting them leaves an otherwise browser-shaped request with a
/// telltale automated header set, which is enough for the Cloudflare challenge
/// used by `api.cheatnetwork.eu`.
const CHROME_EXTRA_HEADERS: [(&str, &str); 2] =
    [("upgrade-insecure-requests", "1"), ("sec-fetch-user", "?1")];

/// Header order used by `curl_cffi`'s `chrome131` impersonation (the client the
/// Python backend uses in production). Cloudflare fingerprints header order, so
/// keep this list in sync with what the emulation profile sends.
const CHROME_HEADER_ORDER: [&str; 14] = [
    "sec-ch-ua",
    "sec-ch-ua-mobile",
    "sec-ch-ua-platform",
    "upgrade-insecure-requests",
    "user-agent",
    "accept",
    "sec-fetch-site",
    "sec-fetch-mode",
    "sec-fetch-user",
    "sec-fetch-dest",
    "accept-encoding",
    "accept-language",
    "priority",
    "cookie",
];

/// Chrome pairs the `priority: u=0, i` request header with a HEADERS-frame
/// priority of `weight=256, exclusive, dependency=0`. `wreq-util` declares the
/// same header but emits the weight of `u=1` (220); Cloudflare can tell the
/// header and the frame apart, so we override the frame to match Chrome.
const CHROME_PRIORITY_WEIGHT: u8 = 255;

#[derive(Debug, Clone)]
pub struct CnResponse {
    pub status: u16,
    pub content_type: String,
    pub cf_mitigated: Option<String>,
    pub cf_ray: Option<String>,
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
        let mut builder = wreq::Client::builder()
            .emulation(emulation)
            .default_headers(browser_headers())
            .orig_headers(browser_header_order())
            .timeout(cfg.cn_timeout)
            .redirect(wreq::redirect::Policy::limited(10));

        if let Some(proxy_url) = &cfg.cn_proxy_url {
            let proxy = wreq::Proxy::all(proxy_url)
                .with_context(|| format!("CN_PROXY_URL tidak valid: {proxy_url}"))?;
            builder = builder.proxy(proxy);
            tracing::info!("CheatNetwork memakai proxy CN_PROXY_URL");
        }

        let client = builder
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
        let content_type = header_value(&response, "content-type").unwrap_or_default();
        let cf_mitigated = header_value(&response, "cf-mitigated");
        let cf_ray = header_value(&response, "cf-ray");
        let text = response.text().await?;

        if status >= 400 {
            tracing::warn!(
                url,
                status,
                content_type,
                cf_mitigated = cf_mitigated.as_deref().unwrap_or("-"),
                cf_ray = cf_ray.as_deref().unwrap_or("-"),
                body = %snippet(&text),
                "CheatNetwork menolak request"
            );
        }

        Ok(CnResponse {
            status,
            content_type,
            cf_mitigated,
            cf_ray,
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

fn parse_emulation(profile: &str) -> wreq::Emulation {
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

    let mut emulation = Emulation::builder()
        .profile(profile)
        .build()
        .into_emulation();
    if let Some(http2) = emulation.http2_options.as_mut() {
        http2.headers_stream_dependency = Some(StreamDependency::new(
            StreamId::zero(),
            CHROME_PRIORITY_WEIGHT,
            true,
        ));
    }
    emulation
}

/// Headers that must be present on every CheatNetwork request so the request
/// matches a real Chrome navigation instead of a generic HTTP client.
fn browser_headers() -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(
        ACCEPT_ENCODING,
        HeaderValue::from_static(CHROME_ACCEPT_ENCODING),
    );
    for (name, value) in CHROME_EXTRA_HEADERS {
        headers.insert(name, HeaderValue::from_static(value));
    }
    headers
}

/// Header order applied after the emulation and per-request headers are merged.
fn browser_header_order() -> OrigHeaderMap {
    let mut order = OrigHeaderMap::new();
    for name in CHROME_HEADER_ORDER {
        order.insert(name);
    }
    order
}

fn header_value(response: &wreq::Response, name: &str) -> Option<String> {
    response
        .headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string)
}

pub fn is_challenge(response: &CnResponse) -> bool {
    if response
        .cf_mitigated
        .as_deref()
        .is_some_and(|value| value.eq_ignore_ascii_case("challenge"))
    {
        return true;
    }
    let text = snippet(&response.text).to_lowercase();
    CHALLENGE_MARKERS.iter().any(|marker| text.contains(marker))
}

fn challenge_detail(response: &CnResponse) -> String {
    let mut detail = format!(
        "CheatNetwork menolak request dari server (Cloudflare challenge, HTTP {})",
        response.status
    );
    if let Some(ray) = &response.cf_ray {
        detail.push_str(&format!(" [cf-ray {ray}]"));
    }
    detail
}

/// Human readable upstream error used for proxy failures (HTTP 500 in the old
/// implementation, with the same description the Python client produced).
pub fn describe_http_error(response: &CnResponse) -> String {
    if is_challenge(response) {
        return challenge_detail(response);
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
        return format!("{context} bukan JSON: {}", challenge_detail(response));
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

#[cfg(test)]
mod tests {
    use super::*;

    fn response(cf_mitigated: Option<&str>, text: &str) -> CnResponse {
        CnResponse {
            status: 403,
            content_type: "text/html".to_string(),
            cf_mitigated: cf_mitigated.map(str::to_string),
            cf_ray: Some("8d0f00d0d9d1a2b3".to_string()),
            text: text.to_string(),
        }
    }

    #[test]
    fn browser_headers_match_chrome_navigation() {
        let headers = browser_headers();

        assert_eq!(
            headers.get(ACCEPT_ENCODING).unwrap(),
            CHROME_ACCEPT_ENCODING
        );
        assert_eq!(headers.get("upgrade-insecure-requests").unwrap(), "1");
        assert_eq!(headers.get("sec-fetch-user").unwrap(), "?1");
    }

    #[test]
    fn browser_header_order_lists_every_emulated_header() {
        let order: Vec<String> = browser_header_order()
            .iter()
            .map(|(name, _)| name.as_str().to_string())
            .collect();

        assert_eq!(order, CHROME_HEADER_ORDER);
        for expected in [
            "sec-ch-ua",
            "upgrade-insecure-requests",
            "user-agent",
            "accept",
            "accept-encoding",
            "cookie",
        ] {
            assert!(order.iter().any(|name| name == expected), "{expected}");
        }
    }

    #[test]
    fn challenge_detection_accepts_cf_mitigated_and_body_markers() {
        assert!(is_challenge(&response(Some("challenge"), "{}")));
        assert!(is_challenge(&response(
            None,
            "<html><title>Just a moment...</title></html>"
        )));
        assert!(!is_challenge(&response(
            None,
            r#"{"success":false,"message":"Access denied"}"#
        )));
    }

    #[test]
    fn challenge_detail_includes_cf_ray() {
        let detail = not_json_detail(&response(Some("challenge"), "{}"), "Response CheatNetwork");

        assert!(detail.contains("HTTP 403"));
        assert!(detail.contains("cf-ray 8d0f00d0d9d1a2b3"));
    }
}
