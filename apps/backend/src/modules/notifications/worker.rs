//! Job claiming and delivery. Claims use `SKIP LOCKED` plus a lease token; no
//! transaction is held during provider calls and every completion is fenced.
//!
//! New job types (appointments): add an arm to [`render`].

use anyhow::Context;
use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

use super::{
    mail::{Mailer, Outgoing, SendError},
    whatsapp::{self, Failure, Template, WhatsApp},
    ACCOUNT_EXISTS, APPOINTMENT_CANCELLED, APPOINTMENT_CONFIRMED, APPOINTMENT_REMINDER,
    APPOINTMENT_RESCHEDULED, RESET_PASSWORD, STAFF_INVITE, VERIFY_EMAIL, WELCOME,
};
use crate::{config::Config, shared::crypto};

const LEASE_SECONDS: i32 = 60;
const BATCH: usize = 20;

#[derive(sqlx::FromRow)]
struct Job {
    id: Uuid,
    business_id: Option<Uuid>,
    client_id: Option<Uuid>,
    channel: String,
    appointment_id: Option<Uuid>,
    appointment_version: Option<i32>,
    event_type: String,
    recipient: Option<String>,
    payload: Value,
    dedupe_key: String,
    secret_ciphertext: Option<Vec<u8>>,
    secret_nonce: Option<Vec<u8>>,
    lease_token: Uuid,
    attempts: i32,
    max_attempts: i32,
}

/// Releases stale work and sends what is due. Returns the number of jobs handled.
pub async fn process_due(
    pool: &PgPool,
    config: &Config,
    mailer: &Mailer,
    whatsapp: &WhatsApp,
) -> anyhow::Result<usize> {
    recover(pool).await?;
    let mut handled = 0;
    while handled < BATCH {
        let Some(job) = claim(pool).await? else {
            break;
        };
        deliver(pool, config, mailer, whatsapp, job).await?;
        handled += 1;
    }
    Ok(handled)
}

async fn recover(pool: &PgPool) -> sqlx::Result<()> {
    // A crashed lease may have reached the provider: mark unknown, do not replay.
    sqlx::query(
        "WITH stale AS (
             UPDATE notification_jobs SET state = 'unknown', lease_token = NULL, lease_until = NULL,
                    secret_ciphertext = NULL, secret_nonce = NULL,
                    last_error_code = 'lease_expired', updated_at = now()
             WHERE state = 'processing' AND lease_until < now() RETURNING id)
         UPDATE notification_attempts SET finished_at = now(), result = 'unknown'
         WHERE finished_at IS NULL AND job_id IN (SELECT id FROM stale)",
    )
    .execute(pool)
    .await?;
    sqlx::query(
        "UPDATE notification_jobs SET state = 'skipped', secret_ciphertext = NULL,
                secret_nonce = NULL, last_error_code = 'expired', updated_at = now()
         WHERE state = 'queued' AND secret_expires_at <= now()",
    )
    .execute(pool)
    .await?;
    Ok(())
}

async fn claim(pool: &PgPool) -> sqlx::Result<Option<Job>> {
    let mut tx = pool.begin().await?;
    let job: Option<Job> = sqlx::query_as(
        "UPDATE notification_jobs SET state = 'processing', lease_token = gen_random_uuid(),
                lease_until = now() + make_interval(secs => $1), attempts = attempts + 1,
                updated_at = now()
         WHERE id = (SELECT id FROM notification_jobs
                     WHERE state = 'queued' AND available_at <= now()
                     ORDER BY available_at, id LIMIT 1 FOR UPDATE SKIP LOCKED)
         RETURNING id, business_id, client_id, channel, appointment_id, appointment_version,
                   event_type, recipient, payload, dedupe_key, secret_ciphertext, secret_nonce,
                   lease_token, attempts, max_attempts",
    )
    .bind(f64::from(LEASE_SECONDS))
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(job) = &job {
        sqlx::query(
            "INSERT INTO notification_attempts (job_id, attempt_number) VALUES ($1, $2)
             ON CONFLICT (job_id, attempt_number) DO NOTHING",
        )
        .bind(job.id)
        .bind(job.attempts)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(job)
}

/// What one attempt led to.
struct Outcome {
    state: &'static str,
    result: &'static str,
    /// Sanitized: fixed words or a provider's numeric code.
    error: Option<String>,
    message_id: Option<String>,
    retry_after: u64,
}

impl Outcome {
    fn skipped(reason: &str) -> Self {
        Self {
            state: "skipped",
            result: "skipped",
            error: Some(reason.to_owned()),
            message_id: None,
            retry_after: 0,
        }
    }

    fn of(job: &Job, sent: Result<Option<String>, Failure>) -> Self {
        let (state, result, error, message_id, retry_after) = match sent {
            Ok(id) => ("sent", "sent", None, id, 0),
            Err(failure) => {
                let (state, result, fallback) = match failure.kind {
                    SendError::Retry if job.attempts < job.max_attempts => {
                        ("queued", "retry", "transient")
                    }
                    SendError::Retry => ("failed", "failed", "attempts_exhausted"),
                    SendError::Permanent => ("failed", "failed", "rejected"),
                    SendError::Unknown => ("unknown", "unknown", "delivery_unknown"),
                };
                let code = failure.code.unwrap_or_else(|| fallback.to_owned());
                (state, result, Some(code), None, failure.retry_after)
            }
        };
        Self {
            state,
            result,
            error,
            message_id,
            retry_after,
        }
    }
}

async fn attempt(
    pool: &PgPool,
    config: &Config,
    mailer: &Mailer,
    whatsapp: &WhatsApp,
    job: &Job,
) -> anyhow::Result<Outcome> {
    if job.channel == "whatsapp" {
        return Ok(match render_whatsapp(pool, config, job).await? {
            Ok(message) => Outcome::of(job, whatsapp.send(&message).await.map(Some)),
            Err(reason) => Outcome::skipped(reason),
        });
    }
    Ok(match render(pool, config, job).await? {
        Ok(mail) => {
            let sent = mailer.send(&mail).await.map(|()| None);
            Outcome::of(job, sent.map_err(Failure::from))
        }
        Err(reason) => Outcome::skipped(reason),
    })
}

async fn deliver(
    pool: &PgPool,
    config: &Config,
    mailer: &Mailer,
    whatsapp: &WhatsApp,
    job: Job,
) -> anyhow::Result<()> {
    let outcome = attempt(pool, config, mailer, whatsapp, &job).await?;
    // Exponential backoff with jitter (or the provider's longer wait), used on requeue.
    let backoff =
        f64::from(30_u32 << job.attempts.clamp(0, 10)) + f64::from(rand::random::<u8>() % 30);
    let delay = backoff.max(outcome.retry_after.min(86_400) as f64);
    // Fenced by the lease token. The ciphertext survives only while a retry is possible.
    let updated = sqlx::query(
        "UPDATE notification_jobs SET state = $3, lease_token = NULL, lease_until = NULL,
                available_at = CASE WHEN $3 = 'queued'
                                    THEN now() + make_interval(secs => $5) ELSE available_at END,
                secret_ciphertext = CASE WHEN $3 = 'queued' THEN secret_ciphertext END,
                secret_nonce = CASE WHEN $3 = 'queued' THEN secret_nonce END,
                last_error_code = $4, provider_message_id = $6, updated_at = now()
         WHERE id = $1 AND lease_token = $2",
    )
    .bind(job.id)
    .bind(job.lease_token)
    .bind(outcome.state)
    .bind(&outcome.error)
    .bind(delay)
    .bind(&outcome.message_id)
    .execute(pool)
    .await?;
    if updated.rows_affected() == 1 {
        sqlx::query(
            "UPDATE notification_attempts SET finished_at = now(), result = $3, provider_code = $4
             WHERE job_id = $1 AND attempt_number = $2",
        )
        .bind(job.id)
        .bind(job.attempts)
        .bind(outcome.result)
        .bind(&outcome.error)
        .execute(pool)
        .await?;
        if let Some(message_id) = &outcome.message_id {
            // A status callback may have overtaken this completion.
            whatsapp::apply_recorded_statuses(pool, job.id, message_id).await?;
        }
    }
    tracing::info!(
        job_id = %job.id, event = %job.event_type, channel = %job.channel,
        state = outcome.state, "notification processed"
    );
    Ok(())
}

/// The message to send, or the reason the job is obsolete.
async fn render(
    pool: &PgPool,
    config: &Config,
    job: &Job,
) -> anyhow::Result<Result<Outgoing, &'static str>> {
    let Some(to) = job.recipient.clone() else {
        return Ok(Err("no_recipient"));
    };
    let token = match (&job.secret_ciphertext, &job.secret_nonce) {
        (Some(sealed), Some(nonce)) => {
            crypto::open(&config.job_encryption_key(), &job.dedupe_key, sealed, nonce)
        }
        _ => None,
    };
    // Tokens travel in the fragment, which browsers never send to servers or referrers.
    let link = |page: &str, token: &str| format!("{}{page}#token={token}", config.public_base_url);
    let business = job.payload["business"].as_str().unwrap_or("Reservas");
    let (subject, body) = match job.event_type.as_str() {
        VERIFY_EMAIL | RESET_PASSWORD | STAFF_INVITE => {
            let Some(token) = token else {
                return Ok(Err("secret_unavailable"));
            };
            if !token_usable(pool, &job.event_type, &token).await? {
                return Ok(Err("token_obsolete"));
            }
            match job.event_type.as_str() {
                VERIFY_EMAIL => (
                    "Confirme su correo".to_owned(),
                    format!(
                        "Para confirmar su correo abra este enlace (vence en 24 horas):\n\n{}\n\n\
                         Si usted no creó una cuenta, ignore este mensaje.\n",
                        link("verify-email", &token)
                    ),
                ),
                RESET_PASSWORD => (
                    "Restablezca su contraseña".to_owned(),
                    format!(
                        "Para elegir una contraseña nueva abra este enlace (vence en 30 minutos):\
                         \n\n{}\n\nSi usted no lo solicitó, ignore este mensaje.\n",
                        link("reset-password", &token)
                    ),
                ),
                _ => (
                    format!("Invitación al equipo de {business}"),
                    format!(
                        "Fue invitado al equipo de {business}. Acepte la invitación aquí \
                         (vence en 72 horas):\n\n{}\n",
                        link("accept-invite", &token)
                    ),
                ),
            }
        }
        WELCOME => (
            "Su cuenta está activa".to_owned(),
            format!(
                "Su correo quedó confirmado. Puede ingresar en:\n\n{}\n",
                config.public_base_url
            ),
        ),
        ACCOUNT_EXISTS => (
            "Ya existe una cuenta con este correo".to_owned(),
            format!(
                "Alguien intentó registrar este correo. Si fue usted, ingrese o restablezca su \
                 contraseña en:\n\n{}forgot-password\n\nSi no fue usted, ignore este mensaje.\n",
                config.public_base_url
            ),
        ),
        APPOINTMENT_CONFIRMED
        | APPOINTMENT_RESCHEDULED
        | APPOINTMENT_CANCELLED
        | APPOINTMENT_REMINDER => match appointment_mail(pool, config, job, business).await? {
            Ok(mail) => mail,
            Err(reason) => return Ok(Err(reason)),
        },
        _ => return Ok(Err("unknown_event")),
    };
    Ok(Ok(Outgoing { to, subject, body }))
}

async fn token_usable(pool: &PgPool, event_type: &str, token: &str) -> anyhow::Result<bool> {
    let query = if event_type == STAFF_INVITE {
        "SELECT EXISTS (SELECT 1 FROM staff_invitations WHERE token_hash = $1
             AND accepted_at IS NULL AND revoked_at IS NULL AND expires_at > now())"
    } else {
        "SELECT EXISTS (SELECT 1 FROM identity_tokens WHERE token_hash = $1
             AND consumed_at IS NULL AND revoked_at IS NULL AND expires_at > now())"
    };
    sqlx::query_scalar(query)
        .bind(crypto::hash(token))
        .fetch_one(pool)
        .await
        .context("token check failed")
}

struct Visit {
    local_date: String,
    local_start: String,
    local_end: String,
    timezone: String,
    professional: String,
    services: String,
    minutes: i32,
    link: String,
}

/// Built from the current appointment; a message about a superseded version or a
/// started visit is dropped. Never contains addresses, phone numbers or notes.
async fn current_visit(
    pool: &PgPool,
    config: &Config,
    job: &Job,
) -> anyhow::Result<Result<Visit, &'static str>> {
    let Some((business_id, id)) = job.business_id.zip(job.appointment_id) else {
        return Ok(Err("no_appointment"));
    };
    type Row = (
        i32,
        String,
        DateTime<Utc>,
        DateTime<Utc>,
        String,
        String,
        Vec<String>,
        i32,
    );
    let row: Option<Row> = sqlx::query_as(
        "SELECT a.version, a.status, a.start_at, a.end_at, a.timezone, a.professional_name,
                ARRAY(SELECT service_name_snapshot FROM appointment_items i
                      WHERE i.business_id = a.business_id AND i.appointment_id = a.id
                      ORDER BY position),
                a.total_service_minutes
         FROM appointments a WHERE a.business_id = $1 AND a.id = $2",
    )
    .bind(business_id)
    .bind(id)
    .fetch_optional(pool)
    .await
    .context("appointment lookup failed")?;
    let Some((version, status, start, end, timezone, professional, services, minutes)) = row else {
        return Ok(Err("no_appointment"));
    };
    let expected = if job.event_type == APPOINTMENT_CANCELLED {
        "cancelled"
    } else {
        "confirmed"
    };
    if Some(version) != job.appointment_version || status != expected {
        return Ok(Err("obsolete"));
    }
    if job.event_type == APPOINTMENT_REMINDER && start <= Utc::now() {
        return Ok(Err("expired"));
    }
    let tz: chrono_tz::Tz = timezone
        .parse()
        .map_err(|_| anyhow::anyhow!("invalid appointment timezone"))?;
    Ok(Ok(Visit {
        local_date: start.with_timezone(&tz).format("%d/%m/%Y").to_string(),
        local_start: start.with_timezone(&tz).format("%H:%M").to_string(),
        local_end: end.with_timezone(&tz).format("%H:%M").to_string(),
        services: services.join(", "),
        link: format!("{}cuenta/citas/{id}", config.public_base_url),
        timezone,
        professional,
        minutes,
    }))
}

async fn appointment_mail(
    pool: &PgPool,
    config: &Config,
    job: &Job,
    business: &str,
) -> anyhow::Result<Result<(String, String), &'static str>> {
    let visit = match current_visit(pool, config, job).await? {
        Ok(visit) => visit,
        Err(reason) => return Ok(Err(reason)),
    };
    // The address may have changed since the job was written.
    let current: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM clients WHERE business_id = $1 AND id = $2
             AND status <> 'anonymized' AND email = $3)",
    )
    .bind(job.business_id)
    .bind(job.client_id)
    .bind(&job.recipient)
    .fetch_one(pool)
    .await
    .context("recipient check failed")?;
    if !current {
        return Ok(Err("recipient_changed"));
    }
    let (subject, lead) = match job.event_type.as_str() {
        APPOINTMENT_CONFIRMED => ("Su cita está confirmada", "Su cita quedó confirmada."),
        APPOINTMENT_RESCHEDULED => (
            "Su cita fue reprogramada",
            "Su cita tiene un horario nuevo.",
        ),
        APPOINTMENT_CANCELLED => ("Su cita fue cancelada", "Su cita fue cancelada."),
        _ => ("Recordatorio de su cita", "Le recordamos su próxima cita."),
    };
    let body = format!(
        "{lead}\n\n{business}\nFecha: {}\nHora: {} a {} ({})\nServicios: {} ({} min)\n\
         Profesional: {}\n\nDetalle:\n{}\n",
        visit.local_date,
        visit.local_start,
        visit.local_end,
        visit.timezone,
        visit.services,
        visit.minutes,
        visit.professional,
        visit.link,
    );
    Ok(Ok((format!("{subject} - {business}"), body)))
}

/// Consent, verification and destination are rechecked right before the provider call.
async fn render_whatsapp(
    pool: &PgPool,
    config: &Config,
    job: &Job,
) -> anyhow::Result<Result<whatsapp::Message, &'static str>> {
    let Some((business_id, client_id)) = job.business_id.zip(job.client_id) else {
        return Ok(Err("no_recipient"));
    };
    let template = match job.event_type.as_str() {
        APPOINTMENT_CONFIRMED => Template::Confirmation,
        APPOINTMENT_RESCHEDULED => Template::Rescheduled,
        APPOINTMENT_CANCELLED => Template::Cancelled,
        APPOINTMENT_REMINDER => Template::Reminder,
        _ => return Ok(Err("unknown_event")),
    };
    let mut conn = pool.acquire().await?;
    let to = match whatsapp::destination(&mut conn, config, business_id, client_id).await? {
        Ok(to) => to,
        Err(reason) => return Ok(Err(reason)),
    };
    drop(conn);
    if job.recipient.as_deref() != Some(to.as_str()) {
        return Ok(Err("recipient_changed"));
    }
    let visit = match current_visit(pool, config, job).await? {
        Ok(visit) => visit,
        Err(reason) => return Ok(Err(reason)),
    };
    let business = job.payload["business"].as_str().unwrap_or("Reservas");
    Ok(Ok(whatsapp::Message {
        job_id: job.id,
        to,
        template,
        // Positional template variables {{1}} to {{6}}.
        parameters: vec![
            business.to_owned(),
            format!("{} ({} min)", visit.services, visit.minutes),
            visit.local_date,
            format!("{} a {}", visit.local_start, visit.local_end),
            visit.professional,
            visit.link,
        ],
    }))
}
