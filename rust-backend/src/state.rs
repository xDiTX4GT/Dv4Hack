use std::sync::Arc;

use anyhow::Result;
use chrono_tz::Tz;
use sqlx::PgPool;

use crate::{clients::cheatnetwork::CheatNetworkClient, config::Config};

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub cfg: Arc<Config>,
    pub cn: CheatNetworkClient,
    pub http: reqwest::Client,
    pub tz: Tz,
}

impl AppState {
    pub fn new(pool: PgPool, cfg: Arc<Config>) -> Result<Self> {
        let cn = CheatNetworkClient::new(&cfg)?;
        let http = reqwest::Client::builder()
            .timeout(cfg.status_timeout)
            .build()?;

        Ok(Self {
            pool,
            tz: cfg.app_timezone,
            cfg,
            cn,
            http,
        })
    }
}
