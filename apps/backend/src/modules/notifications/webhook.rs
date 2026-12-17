//! Meta WhatsApp webhook. Authenticated by the signature over the raw body, never by
//! cookies. Payloads and message content are neither logged nor stored.

use axum::{
    body::Bytes,
    extract::State,
    http::{HeaderMap, StatusCode},
};
use hmac::{Hmac, Mac};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::Sha256;
use subtle::ConstantTimeEq;
use utoipa::IntoParams;
use uuid::Uuid;

use super::whatsapp;
use crate::{
    app::AppState,
    config::{MetaWhatsAppConfig, WhatsAppConfig},
    http::{
        error::{ApiError, ErrorBody},
        extract::ApiQuery,
    },
    modules::clients,
    shared::rate_limit,
};

pub const BODY_LIMIT: usize = 256 * 1024;
const SIGNATURE: &str = "x-hub-signature-256";
/// Whole-message opt-out keywords. "Cancelar" is left out: it may mean an appointment.
const OPT_OUT: &[&str] = &["stop", "baja", "alto", "detener"];

/// The webhook exists only while the live provider is configured.
fn provider(state: &AppState) -> Result<&MetaWhatsAppConfig, ApiError> {
    match &state.config.whatsapp {
        WhatsAppConfig::Meta(meta) => Ok(meta),
        _ => Err(ApiError::NotFound),
    }
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct Subscription {
    #[serde(rename = "hub.mode")]
    mode: String,
    #[serde(rename = "hub.verify_token")]
    verify_token: String,
    #[serde(rename = "hub.challenge")]
    challenge: String,
}

#[utoipa::path(get, path = "/api/v1/webhooks/whatsapp", tag = "webhooks",
    operation_id = "verifyWhatsappWebhook", params(Subscription),
    responses((status = 200, body = String), (status = 403, body = ErrorBody),
              (status = 404, body = ErrorBody)))]
pub async fn verify(
    State(state): State<AppState>,
    ApiQuery(query): ApiQuery<Subscription>,
) -> Result<String, ApiError> {
    let expected = provider(&state)?.webhook_verify_token.expose().as_bytes();
    let matches: bool = query.verify_token.as_bytes().ct_eq(expected).into();
    if query.mode != "subscribe" || !matches || query.challenge.len() > 200 {
        return Err(ApiError::Forbidden);
    }
    Ok(query.challenge)
}

fn signed(secret: &str, headers: &HeaderMap, body: &[u8]) -> bool {
    let Some(given) = headers
        .get(SIGNATURE)
        .and_then(|v| v.to_str().ok()?.strip_prefix("sha256="))
        .and_then(decode_hex)
    else {
        return false;
    };
    let Ok(mut mac) = Hmac::<Sha256>::new_from_slice(secret.as_bytes()) else {
        return false;
    };
    mac.update(body);
    mac.verify_slice(&given).is_ok()
}

fn decode_hex(value: &str) -> Option<Vec<u8>> {
    if value.len() != 64 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    (0..value.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&value[i..i + 2], 16).ok())
        .collect()
}

#[utoipa::path(post, path = "/api/v1/webhooks/whatsapp", tag = "webhooks",
    operation_id = "receiveWhatsappWebhook", request_body = Object,
    responses((status = 200), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody),
              (status = 413, body = ErrorBody)))]
pub async fn receive(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<StatusCode, ApiError> {
    let meta = provider(&state)?;
    if !signed(meta.app_secret.expose(), &headers, &body) {
        let ip = rate_limit::client_ip(&headers);
        rate_limit::check(&state, "webhook.rejected", &ip, 30, 900).await?;
        return Err(ApiError::Forbidden);
    }
    let payload: Value = serde_json::from_slice(&body).map_err(|_| ApiError::BadRequest)?;
    let list = |value: &Value| value.as_array().cloned().unwrap_or_default();
    for entry in list(&payload["entry"]) {
        for change in list(&entry["changes"]) {
            let value = &change["value"];
            // Another number of the same app is none of our business.
            if value["metadata"]["phone_number_id"].as_str() != Some(&meta.phone_number_id) {
                continue;
            }
            for status in list(&value["statuses"]) {
                record_status(&state, &status).await?;
            }
            for message in list(&value["messages"]) {
                record_opt_out(&state, &message).await?;
            }
        }
    }
    Ok(StatusCode::OK)
}

async fn record_status(state: &AppState, status: &Value) -> Result<(), ApiError> {
    let (Some(message_id), Some(kind)) = (status["id"].as_str(), status["status"].as_str()) else {
        return Ok(());
    };
    if message_id.len() > 250 || !["sent", "delivered", "read", "failed"].contains(&kind) {
        return Ok(());
    }
    let callback = status["biz_opaque_callback_data"]
        .as_str()
        .and_then(|v| Uuid::parse_str(v).ok());
    // Matched by message ID, or by our own job ID while the message ID is not recorded.
    // The destination must agree while it is still stored.
    let job: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM notification_jobs
         WHERE channel = 'whatsapp'
           AND (provider_message_id = $1 OR (id = $2 AND provider_message_id IS NULL))
           AND (recipient IS NULL OR ltrim(recipient, '+') = $3)",
    )
    .bind(message_id)
    .bind(callback)
    .bind(status["recipient_id"].as_str().unwrap_or_default())
    .fetch_optional(&state.pool)
    .await?;
    let Some(job) = job else {
        return Ok(());
    };
    let code = status["errors"][0]["code"].as_i64().map(|c| c.to_string());
    sqlx::query(
        "INSERT INTO notification_webhook_events
             (provider, event_key, job_id, processed_at, metadata)
         VALUES ('meta', $1, $2, now(), $3) ON CONFLICT (provider, event_key) DO NOTHING",
    )
    .bind(format!("{message_id}:{kind}"))
    .bind(job)
    .bind(json!({ "messageId": message_id, "status": kind, "code": code }))
    .execute(&state.pool)
    .await?;
    sqlx::query(
        "UPDATE notification_jobs SET provider_message_id = $2
         WHERE id = $1 AND provider_message_id IS NULL AND state = 'unknown'",
    )
    .bind(job)
    .bind(message_id)
    .execute(&state.pool)
    .await?;
    // Idempotent, so a redelivery after a partial failure still converges.
    whatsapp::apply_recorded_statuses(&state.pool, job, message_id).await?;
    Ok(())
}

/// What the person wrote or pressed: typed text, template quick reply or
/// interactive button/list title.
fn inbound_text(message: &Value) -> Option<&str> {
    [
        "/text/body",
        "/button/text",
        "/interactive/button_reply/title",
        "/interactive/list_reply/title",
    ]
    .iter()
    .find_map(|path| message.pointer(path).and_then(Value::as_str))
}

/// A STOP from a number withdraws consent for every client stored with it: withdrawing
/// too much is the safe error. Other inbound text is ignored.
async fn record_opt_out(state: &AppState, message: &Value) -> Result<(), ApiError> {
    let (Some(id), Some(from), Some(text)) = (
        message["id"].as_str(),
        message["from"].as_str(),
        inbound_text(message),
    ) else {
        return Ok(());
    };
    if id.len() > 250 || !OPT_OUT.contains(&text.trim().to_lowercase().as_str()) {
        return Ok(());
    }
    let mut tx = state.pool.begin().await?;
    let fresh = sqlx::query(
        "INSERT INTO notification_webhook_events (provider, event_key, processed_at, metadata)
         VALUES ('meta', $1, now(), '{\"kind\":\"opt_out\"}')
         ON CONFLICT (provider, event_key) DO NOTHING",
    )
    .bind(format!("inbound:{id}"))
    .execute(&mut *tx)
    .await?;
    if fresh.rows_affected() == 1 {
        clients::opt_out_phone(&mut tx, &format!("+{}", from.trim_start_matches('+'))).await?;
    }
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{inbound_text, OPT_OUT};

    #[test]
    fn opt_out_is_read_from_text_buttons_and_interactive_titles() {
        for message in [
            json!({ "text": { "body": "STOP" } }),
            json!({ "button": { "text": "Baja", "payload": "x" } }),
            json!({ "interactive": { "button_reply": { "id": "1", "title": "Detener" } } }),
            json!({ "interactive": { "list_reply": { "id": "1", "title": "Alto" } } }),
        ] {
            let text = inbound_text(&message).map(str::to_lowercase);
            assert!(
                text.is_some_and(|t| OPT_OUT.contains(&t.as_str())),
                "{message}"
            );
        }
        assert_eq!(inbound_text(&json!({ "image": {} })), None);
    }
}
