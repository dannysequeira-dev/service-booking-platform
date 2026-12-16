use std::{process::ExitCode, sync::Arc, time::Duration};

use anyhow::{bail, Context};
use booking_api::{app, bootstrap, config::Config, db, openapi, telemetry, worker};
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "booking", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Run the HTTP API.
    Serve,
    /// Run the background worker.
    Worker,
    /// Apply database migrations (needs only DATABASE_URL).
    Migrate,
    /// Create the business and email the first owner invitation.
    BootstrapOwner {
        #[arg(long)]
        email: String,
        #[arg(long)]
        business_slug: String,
        /// Allow a further business when an owner already exists.
        #[arg(long)]
        new_business: bool,
    },
    /// Load demo data (refused in production).
    SeedDemo,
    /// Exit 0 if an http(s) URL answers 2xx, or if a heartbeat file is fresh.
    Healthcheck { target: String },
    /// Print the OpenAPI document.
    Openapi,
}

#[tokio::main]
async fn main() -> ExitCode {
    match run(Cli::parse().command).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

async fn run(command: Command) -> anyhow::Result<()> {
    match command {
        Command::Serve => {
            let config = Arc::new(Config::from_env()?);
            telemetry::init(&config.log_level);
            app::serve(config).await
        }
        Command::Worker => {
            let config = Arc::new(Config::from_env()?);
            telemetry::init(&config.log_level);
            worker::run(config).await
        }
        Command::Migrate => {
            telemetry::init("info");
            let url = std::env::var("DATABASE_URL").context("DATABASE_URL is required")?;
            let pool = db::connect(&url).await?;
            db::MIGRATOR.run(&pool).await.context("migration failed")?;
            tracing::info!("migrations applied");
            Ok(())
        }
        Command::BootstrapOwner {
            email,
            business_slug,
            new_business,
        } => {
            let config = Config::from_env()?;
            telemetry::init(&config.log_level);
            let pool = db::connect(config.database_url.expose()).await?;
            bootstrap::bootstrap_owner(&pool, &config, &email, &business_slug, new_business)
                .await?;
            tracing::info!("owner invitation queued; the worker emails it");
            Ok(())
        }
        Command::SeedDemo => {
            let config = Config::from_env()?;
            telemetry::init(&config.log_level);
            let pool = db::connect(config.database_url.expose()).await?;
            bootstrap::seed_demo(&pool, config.app_env).await?;
            tracing::info!("demo data ready");
            Ok(())
        }
        Command::Healthcheck { target } => healthcheck(&target).await,
        Command::Openapi => {
            println!("{}", openapi::document().to_pretty_json()?);
            Ok(())
        }
    }
}

async fn healthcheck(target: &str) -> anyhow::Result<()> {
    if target.starts_with("http://") || target.starts_with("https://") {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .build()?;
        let status = client.get(target).send().await?.status();
        if !status.is_success() {
            bail!("unhealthy: status {status}");
        }
        return Ok(());
    }
    let age = std::fs::metadata(target)
        .context("heartbeat file missing")?
        .modified()?
        .elapsed()
        .unwrap_or_default();
    if age > worker::HEARTBEAT_MAX_AGE {
        bail!("unhealthy: heartbeat is stale");
    }
    Ok(())
}
