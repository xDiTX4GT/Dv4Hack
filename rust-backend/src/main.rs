mod clients;
mod config;
mod db;
mod error;
mod extractors;
mod models;
mod routes;
mod schemas;
mod services;
mod state;
mod util;

use std::sync::Arc;

use anyhow::{Context, Result};
use tracing_subscriber::{EnvFilter, fmt, prelude::*};

#[tokio::main]
async fn main() -> Result<()> {
    config::load_env();
    init_tracing();

    let cfg = Arc::new(config::Config::from_env()?);
    let pool = db::connect(&cfg).await?;
    let state = state::AppState::new(pool, Arc::clone(&cfg))?;

    let app = routes::router(state);

    let listener = tokio::net::TcpListener::bind(&cfg.bind_addr)
        .await
        .with_context(|| format!("gagal bind ke {}", cfg.bind_addr))?;
    let addr = listener.local_addr()?;

    tracing::info!(
        %addr,
        timezone = %cfg.app_timezone_name,
        auto_migrate = cfg.auto_migrate,
        "dv4 rust backend siap menerima request"
    );

    axum::serve(listener, app)
        .await
        .context("server axum berhenti dengan error")?;

    Ok(())
}

fn init_tracing() {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info,tower_http=info,sqlx=warn,wreq=warn"));

    tracing_subscriber::registry()
        .with(filter)
        .with(fmt::layer().with_target(true))
        .init();
}
