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
use tower::ServiceBuilder;
use tracing_subscriber::{EnvFilter, fmt, prelude::*};
use vercel_runtime::axum::VercelLayer;

#[tokio::main]
async fn main() -> Result<()> {
    config::load_env();
    init_tracing();

    let cfg = Arc::new(config::Config::from_env()?);
    let pool = db::connect(&cfg).await?;
    let state = state::AppState::new(pool, Arc::clone(&cfg))?;

    let app = routes::router(state);

    if is_vercel_runtime() {
        tracing::info!(
            timezone = %cfg.app_timezone_name,
            auto_migrate = cfg.auto_migrate,
            "dv4 rust backend siap menerima request (vercel runtime)"
        );

        let service = ServiceBuilder::new().layer(VercelLayer::new()).service(app);
        vercel_runtime::run(service)
            .await
            .map_err(|err| anyhow::anyhow!("vercel runtime berhenti dengan error: {err}"))?;
        return Ok(());
    }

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

fn is_vercel_runtime() -> bool {
    if std::env::var("VERCEL")
        .map(|value| !value.is_empty() && value != "0")
        .unwrap_or(false)
    {
        return true;
    }

    [
        "VERCEL_ENV",
        "VERCEL_URL",
        "VERCEL_IPC_PATH",
        "VERCEL_DEV_PORT",
    ]
    .iter()
    .any(|key| std::env::var_os(key).is_some_and(|value| !value.is_empty()))
}

fn init_tracing() {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info,tower_http=info,sqlx=warn,wreq=warn"));

    tracing_subscriber::registry()
        .with(filter)
        .with(fmt::layer().with_target(true))
        .init();
}
