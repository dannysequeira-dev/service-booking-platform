//! WhatsApp Business Cloud API adapter, send eligibility and provider status updates.

use std::time::Duration;

use serde_json::{json, Value};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::mail::SendError;
use crate::config::{Config, MetaWhatsAppConfig, WhatsAppConfig};

const GRAPH_URL: &str = "https://graph.facebook.com";
/// Below the job lease, so a slow provider cannot outlive the claim.
const TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, Copy)]
pub enum Template {
    Confirmation,
    Rescheduled,
    Cancelled,
    Reminder,
}

#[derive(Debug)]
pub struct Message {
    /// Echoed back by status callbacks, so an unknown outcome can be reconciled.
    pub job_id: Uuid,
    /// E.164.
    pub to: String,
    pub template: Template,
    pub parameters: Vec<String>,
}

#[derive(Debug)]
pub struct Failure {
    pub kind: SendError,
    pub code: Option<String>,
    pub retry_after: u64,
}

impl From<SendError> for Failure {
    fn from(kind: SendError) -> Self {
        Self {
            kind,
            code: None,
            retry_after: 0,
        }
    }
}

pub enum WhatsApp {
    Disabled,
    /// Development/test only (rejected by config in production): no network.
    Fake,
    Meta(Box<Meta>),
}

pub struct Meta {
    http: reqwest::Client,
    config: MetaWhatsAppConfig,
    base_url: String,
}

impl Meta {
    /// `base_url` is fixed in production; only test code passes anything else.
    pub fn new(config: MetaWhatsAppConfig, base_url: &str) -> anyhow::Result<Self> {
        Ok(Self {
            http: reqwest::Client::builder()
                .timeout(TIMEOUT)
                .redirect(reqwest::redirect::Policy::none())
                .build()?,
            config,
            base_url: base_url.to_owned(),
        })
    }

    fn payload(&self, message: &Message) -> Value {
        let name = match message.template {
            Template::Confirmation => &self.config.template_confirmation,
            Template::Rescheduled => &self.config.template_rescheduled,
            Template::Cancelled => &self.config.template_cancelled,
            Template::Reminder => &self.config.template_reminder,
        };
        // Template variables may not contain line breaks or tabs.
        let parameters: Vec<Value> = message
            .parameters
            .iter()
            .map(|p| json!({ "type": "text", "text": p.replace(char::is_control, " ") }))
            .collect();
        json!({
            "messaging_product": "whatsapp",
            "recipient_type": "individual",
            "to": message.to.trim_start_matches('+'),
            "type": "template",
            "biz_opaque_callback_data": message.job_id,
            "template": {
                "name": name,
                "language": { "code": self.config.template_locale },
                "components": [{ "type": "body", "parameters": parameters }],
            },
        })
    }

    async fn send(&self, message: &Message) -> Result<String, Failure> {
        let url = format!(
            "{}/{}/{}/messages",
            self.base_url, self.config.graph_api_version, self.config.phone_number_id
        );
        let response = self
            .http
            .post(url)
            .bearer_auth(self.config.access_token.expose())
            .json(&self.payload(message))
            .send()
            .await
            // A failed connection submitted nothing; anything later is ambiguous.
            .map_err(|error| {
                Failure::from(if error.is_connect() {
                    SendError::Retry
                } else {
                    SendError::Unknown
                })
            })?;
        let status = response.status();
        let retry_after = response
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|v| v.to_str().ok()?.parse().ok())
            .unwrap_or(0);
        let body: Value = response.json().await.unwrap_or_default();
        if status.is_success() {
            return body["messages"][0]["id"]
                .as_str()
                .filter(|id| id.len() <= 250)
                .map(str::to_owned)
                .ok_or_else(|| SendError::Unknown.into());
        }
        // Only the numeric code is kept: provider messages may echo the destination.
        let code = body["error"]["code"].as_i64();
        let throttled = status == reqwest::StatusCode::TOO_MANY_REQUESTS
            || matches!(code, Some(130_429 | 131_056));
        let kind = if throttled {
            SendError::Retry
        } else if status.is_client_error() && status != reqwest::StatusCode::REQUEST_TIMEOUT {
            SendError::Permanent
        } else {
            SendError::Unknown
        };
        Err(Failure {
            kind,
            code: Some(code.map_or_else(
                || format!("http_{}", status.as_u16()),
                |code| format!("meta_{code}"),
            )),
            retry_after,
        })
    }
}

impl WhatsApp {
    pub fn from_config(config: &WhatsAppConfig) -> anyhow::Result<Self> {
        Ok(match config {
            WhatsAppConfig::Disabled => Self::Disabled,
            WhatsAppConfig::Fake => Self::Fake,
            WhatsAppConfig::Meta(meta) => {
                Self::Meta(Box::new(Meta::new((**meta).clone(), GRAPH_URL)?))
            }
        })
    }

    /// The provider message ID.
    pub async fn send(&self, message: &Message) -> Result<String, Failure> {
        match self {
            Self::Disabled => Err(SendError::Permanent.into()),
            Self::Fake => Ok(format!("fake-{}", Uuid::new_v4())),
            Self::Meta(meta) => meta.send(message).await,
        }
    }
}

/// `disabled`, `simulated` or `live`, for one business.
pub async fn mode(
    conn: &mut PgConnection,
    config: &Config,
    business_id: Uuid,
) -> sqlx::Result<&'static str> {
    let enabled: bool = sqlx::query_scalar(
        "SELECT COALESCE((SELECT whatsapp_enabled FROM notification_settings
                          WHERE business_id = $1), false)",
    )
    .bind(business_id)
    .fetch_one(conn)
    .await?;
    Ok(match config.whatsapp {
        _ if !enabled => "disabled",
        WhatsAppConfig::Disabled => "disabled",
        WhatsAppConfig::Fake => "simulated",
        WhatsAppConfig::Meta(_) => "live",
    })
}

/// The number a message may go to right now, or why none may be sent: feature on,
/// active client, consent given for this very number and ownership verified.
pub async fn destination(
    conn: &mut PgConnection,
    config: &Config,
    business_id: Uuid,
    client_id: Uuid,
) -> sqlx::Result<Result<String, &'static str>> {
    if matches!(config.whatsapp, WhatsAppConfig::Disabled) {
        return Ok(Err("provider_disabled"));
    }
    if mode(conn, config, business_id).await? == "disabled" {
        return Ok(Err("business_disabled"));
    }
    let row: Option<(String, Option<String>, bool, bool)> = sqlx::query_as(
        "SELECT c.status, c.whatsapp_phone_e164,
                COALESCE(p.whatsapp_enabled, false) AND COALESCE((
                    SELECT e.granted AND e.phone_e164 = c.whatsapp_phone_e164
                    FROM consent_events e
                    WHERE e.business_id = c.business_id AND e.client_id = c.id
                      AND e.purpose = 'whatsapp_transactional'
                    ORDER BY e.captured_at DESC LIMIT 1), false),
                COALESCE(p.verification_state = 'verified'
                         AND p.verified_phone_e164 = c.whatsapp_phone_e164, false)
         FROM clients c LEFT JOIN client_contact_preferences p
              ON p.business_id = c.business_id AND p.client_id = c.id
         WHERE c.business_id = $1 AND c.id = $2",
    )
    .bind(business_id)
    .bind(client_id)
    .fetch_optional(conn)
    .await?;
    Ok(match row {
        Some((status, _, _, _)) if status != "active" => Err("client_inactive"),
        Some((_, Some(_), false, _)) => Err("not_opted_in"),
        Some((_, Some(_), true, false)) => Err("not_verified"),
        Some((_, Some(phone), true, true)) => Ok(phone),
        _ => Err("no_recipient"),
    })
}

/// Moves a job forward from the status callbacks recorded for its message. Never
/// backwards: delivery evidence beats a failure, and `queued`/`processing` jobs are
/// left to the worker.
pub async fn apply_recorded_statuses(
    pool: &PgPool,
    job_id: Uuid,
    message_id: &str,
) -> sqlx::Result<()> {
    sqlx::query(
        "WITH seen AS (
             SELECT bool_or(metadata->>'status' IN ('delivered', 'read')) AS delivered,
                    bool_or(metadata->>'status' = 'sent') AS sent,
                    bool_or(metadata->>'status' = 'failed') AS failed,
                    max(metadata->>'code') FILTER (WHERE metadata->>'status' = 'failed') AS code
             FROM notification_webhook_events
             WHERE job_id = $1 AND metadata->>'messageId' = $2),
         target AS (
             SELECT CASE
                 WHEN seen.delivered AND j.state IN ('sent', 'unknown', 'failed') THEN 'delivered'
                 WHEN seen.failed AND j.state IN ('sent', 'unknown') THEN 'failed'
                 WHEN seen.sent AND j.state = 'unknown' THEN 'sent'
             END AS state, seen.code
             FROM notification_jobs j, seen WHERE j.id = $1)
         UPDATE notification_jobs j SET state = target.state,
                last_error_code = CASE WHEN target.state = 'failed'
                                       THEN COALESCE('meta_' || target.code, 'rejected') END,
                updated_at = now()
         FROM target WHERE j.id = $1 AND target.state IS NOT NULL",
    )
    .bind(job_id)
    .bind(message_id)
    .execute(pool)
    .await?;
    Ok(())
}
