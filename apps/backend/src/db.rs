use std::{collections::HashMap, time::Duration};

use anyhow::Context;
use sqlx::{migrate::Migrator, postgres::PgPoolOptions, PgPool};

pub static MIGRATOR: Migrator = sqlx::migrate!();

fn options() -> PgPoolOptions {
    PgPoolOptions::new()
        .max_connections(10)
        .acquire_timeout(Duration::from_secs(5))
}

pub async fn connect(url: &str) -> anyhow::Result<PgPool> {
    // The URL contains the password: never add it to the error context.
    options()
        .connect(url)
        .await
        .context("database connection failed")
}

/// Pool that connects on first use, so the API can report "not ready" instead of exiting.
pub fn connect_lazy(url: &str) -> anyhow::Result<PgPool> {
    options()
        .connect_lazy(url)
        .context("invalid database configuration")
}

pub async fn ping(pool: &PgPool) -> sqlx::Result<()> {
    sqlx::query("SELECT 1").execute(pool).await.map(|_| ())
}

/// True only when every embedded migration is applied successfully and unchanged.
pub async fn migrations_applied(pool: &PgPool) -> sqlx::Result<bool> {
    let rows: Vec<(i64, Vec<u8>)> =
        sqlx::query_as("SELECT version, checksum FROM _sqlx_migrations WHERE success")
            .fetch_all(pool)
            .await?;
    let applied: HashMap<i64, Vec<u8>> = rows.into_iter().collect();
    Ok(MIGRATOR
        .iter()
        .filter(|m| !m.migration_type.is_down_migration())
        .all(|m| applied.get(&m.version).map(Vec::as_slice) == Some(&*m.checksum)))
}
