use std::time::Duration;

use anyhow::{Context, Result};
use sqlx::{
    PgPool,
    postgres::{PgConnectOptions, PgPoolOptions},
};

use crate::config::Config;

pub async fn connect(cfg: &Config) -> Result<PgPool> {
    let options: PgConnectOptions = cfg
        .database_url
        .parse()
        .context("DATABASE_URL tidak valid untuk PostgreSQL")?;

    let pool = PgPoolOptions::new()
        .max_connections(cfg.database_max_connections)
        .acquire_timeout(Duration::from_secs(10))
        .idle_timeout(Duration::from_secs(600))
        .test_before_acquire(true)
        .connect_with(options)
        .await
        .context("gagal konek ke PostgreSQL")?;

    if cfg.auto_migrate {
        sqlx::migrate!("./migrations")
            .run(&pool)
            .await
            .context("gagal menjalankan migrasi dv4")?;
    }

    Ok(pool)
}
