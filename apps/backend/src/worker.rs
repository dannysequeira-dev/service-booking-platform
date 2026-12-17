use std::{path::PathBuf, sync::Arc, time::Duration};

use crate::{
    app::shutdown_signal,
    config::Config,
    db,
    modules::notifications::{mail::Mailer, whatsapp::WhatsApp, worker as notifications},
};

pub const HEARTBEAT_MAX_AGE: Duration = Duration::from_secs(180);

pub fn heartbeat_path() -> PathBuf {
    std::env::temp_dir().join("booking-worker.heartbeat")
}

/// Polling loop. Each tick delivers due jobs and purges expired security records.
pub async fn run(config: Arc<Config>) -> anyhow::Result<()> {
    let pool = db::connect(config.database_url.expose()).await?;
    let mailer = Mailer::from_config(&config.email)?;
    let whatsapp = WhatsApp::from_config(&config.whatsapp)?;
    let mut ticker = tokio::time::interval(Duration::from_secs(config.worker.poll_seconds));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let shutdown = shutdown_signal();
    tokio::pin!(shutdown);
    tracing::info!("worker started");
    loop {
        tokio::select! {
            () = &mut shutdown => break,
            _ = ticker.tick() => {
                if db::ping(&pool).await.is_err() {
                    tracing::warn!("worker heartbeat: database unreachable");
                    continue;
                }
                if tokio::fs::write(heartbeat_path(), b"ok").await.is_err() {
                    tracing::warn!("worker heartbeat: cannot write heartbeat file");
                }
                // Error text may carry row data: log the fact only.
                if notifications::process_due(&pool, &config, &mailer, &whatsapp)
                    .await
                    .is_err() {
                    tracing::warn!("notification processing failed");
                }
                if purge(&pool).await.is_err() {
                    tracing::warn!("expired record purge failed");
                }
            }
        }
    }
    pool.close().await;
    tracing::info!("worker stopped");
    Ok(())
}

/// Removes expired security records and personal data kept past its use.
pub async fn purge(pool: &sqlx::PgPool) -> sqlx::Result<()> {
    for statement in [
        "DELETE FROM rate_limits WHERE expires_at < now()",
        "DELETE FROM identity_tokens WHERE expires_at < now() - interval '1 day'",
        "DELETE FROM sessions WHERE absolute_expires_at < now() - interval '1 day'",
        // Stored responses name the client.
        "DELETE FROM idempotency_keys WHERE expires_at < now()",
        "DELETE FROM oidc_transactions WHERE expires_at < now() - interval '1 day'",
        // Destinations are kept only as long as delivery can still be reconciled.
        "UPDATE notification_jobs SET recipient = NULL
         WHERE recipient IS NOT NULL AND state NOT IN ('queued', 'processing')
           AND updated_at < now() - interval '7 days'",
        "DELETE FROM notification_webhook_events WHERE received_at < now() - interval '90 days'",
    ] {
        sqlx::query(statement).execute(pool).await?;
    }
    Ok(())
}
