//! Outbox rows for appointment changes, written on the booking transaction.

use chrono::{DateTime, Duration, Utc};
use serde_json::json;
use sqlx::PgConnection;
use uuid::Uuid;

use crate::{
    config::Config,
    modules::{
        businesses::Policy,
        notifications::{whatsapp, APPOINTMENT_CANCELLED, APPOINTMENT_REMINDER},
    },
};

pub struct Change<'a> {
    pub policy: &'a Policy,
    pub appointment_id: Uuid,
    pub version: i32,
    pub client_id: Uuid,
    pub start_at: DateTime<Utc>,
}

/// Messages not yet sent about an earlier version are now wrong.
pub async fn obsolete(
    conn: &mut PgConnection,
    business_id: Uuid,
    appointment_id: Uuid,
) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE notification_jobs SET state = 'cancelled', last_error_code = 'obsolete',
                updated_at = now()
         WHERE business_id = $1 AND appointment_id = $2 AND state = 'queued'",
    )
    .bind(business_id)
    .bind(appointment_id)
    .execute(conn)
    .await?;
    Ok(())
}

async fn job(
    conn: &mut PgConnection,
    config: &Config,
    change: &Change<'_>,
    (event_type, channel): (&str, &str),
    recipient: Result<&str, &str>,
    at: DateTime<Utc>,
) -> sqlx::Result<()> {
    // No usable destination: record why nothing will be sent.
    let (recipient, state, error) = match recipient {
        Ok(to) => (Some(to), "queued", None),
        Err(reason) => (None, "skipped", Some(reason)),
    };
    sqlx::query(
        "INSERT INTO notification_jobs
             (business_id, client_id, appointment_id, appointment_version, event_type, channel,
              recipient, payload, dedupe_key, state, last_error_code, scheduled_at, available_at,
              max_attempts)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $12, $13)
         ON CONFLICT (dedupe_key) DO NOTHING",
    )
    .bind(change.policy.id)
    .bind(change.client_id)
    .bind(change.appointment_id)
    .bind(change.version)
    .bind(event_type)
    .bind(channel)
    .bind(recipient)
    .bind(json!({ "business": change.policy.display_name }))
    .bind(format!(
        "{event_type}:{}:{}:{channel}",
        change.appointment_id, change.version
    ))
    .bind(state)
    .bind(error)
    .bind(at)
    .bind(config.worker.max_attempts as i32)
    .execute(conn)
    .await?;
    Ok(())
}

/// One message per channel for the change, plus the reminder of a confirmed booking.
pub async fn enqueue(
    conn: &mut PgConnection,
    config: &Config,
    change: &Change<'_>,
    event_type: &str,
) -> sqlx::Result<()> {
    let email: Option<String> =
        sqlx::query_scalar("SELECT email FROM clients WHERE business_id = $1 AND id = $2")
            .bind(change.policy.id)
            .bind(change.client_id)
            .fetch_one(&mut *conn)
            .await?;
    let now = Utc::now();
    let to = email.as_deref().ok_or("no_recipient");
    job(conn, config, change, (event_type, "email"), to, now).await?;
    let phone = whatsapp::destination(conn, config, change.policy.id, change.client_id).await?;
    let phone = phone.as_deref().map_err(|reason| *reason);
    job(conn, config, change, (event_type, "whatsapp"), phone, now).await?;
    let reminders: bool = sqlx::query_scalar(
        "SELECT COALESCE((SELECT reminder_enabled FROM notification_settings
                          WHERE business_id = $1), true)",
    )
    .bind(change.policy.id)
    .fetch_one(&mut *conn)
    .await?;
    let due = change.start_at - Duration::minutes(change.policy.reminder_offset_minutes.into());
    if event_type != APPOINTMENT_CANCELLED && reminders && due > now {
        for (channel, to) in [("email", to), ("whatsapp", phone)] {
            if to.is_ok() {
                let kind = (APPOINTMENT_REMINDER, channel);
                job(conn, config, change, kind, to, due).await?;
            }
        }
    }
    Ok(())
}
