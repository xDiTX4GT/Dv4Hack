use serde::Deserialize;

#[derive(Debug, Deserialize)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
}

#[derive(Debug, Deserialize)]
pub struct CheatNetworkAccountCreate {
    pub name: String,
    pub cookie_token: String,
    #[serde(default = "default_true")]
    pub active: bool,
}

#[derive(Debug, Deserialize)]
pub struct LicenseCreate {
    pub code: String,
    pub owner: String,
    pub expired: String,
    pub active: bool,
    #[serde(default)]
    pub cheatnetwork_account_id: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub struct SaleCreate {
    pub license_code: String,
    pub owner: String,
    pub amount: i64,
    pub phone: String,
    pub payment_method: String,
    #[serde(default)]
    pub notes: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct PinQuery {
    pub pin: String,
}

#[derive(Debug, Deserialize)]
pub struct LinkQuery {
    pub link: String,
}

#[derive(Debug, Deserialize)]
pub struct UsageQuery {
    pub limit: Option<i64>,
}

fn default_true() -> bool {
    true
}
