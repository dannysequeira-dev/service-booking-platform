//! A14/A15: consent and verification at send time, the fake and Meta adapters (against a
//! local server, never the provider), ambiguous delivery, leases, stale reminders and the
//! signed webhook.

mod common;

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

use axum::{
    extract::State,
    http::{header, HeaderMap, Method, StatusCode},
    Router,
};
use booking_api::{
    config::WhatsAppConfig,
    modules::notifications::{
        mail::Mailer,
        whatsapp::{Meta, WhatsApp},
        worker,
    },
};
use common::{admin, book, App, Client, SLUG};
use hmac::{Hmac, Mac};
use serde_json::{json, Value};
use sha2::Sha256;

const CUSTOMER: &str = "cliente@example.test";
const PHONE: &str = "+50688887777";
const APP_SECRET: &str = "test-app-secret";

const META: &[(&str, &str)] = &[
    ("WHATSAPP_DRIVER", "meta"),
    ("WHATSAPP_GRAPH_API_VERSION", "v99.0"),
    ("WHATSAPP_PHONE_NUMBER_ID", "1000200030"),
    ("WHATSAPP_ACCESS_TOKEN", "test-access-token"),
    ("WHATSAPP_APP_SECRET", APP_SECRET),
    ("WHATSAPP_WEBHOOK_VERIFY_TOKEN", "test-verify-token"),
    ("WHATSAPP_TEMPLATE_LOCALE", "es"),
    ("WHATSAPP_TEMPLATE_CONFIRMATION", "cita_confirmada"),
    ("WHATSAPP_TEMPLATE_RESCHEDULED", "cita_reprogramada"),
    ("WHATSAPP_TEMPLATE_CANCELLED", "cita_cancelada"),
    ("WHATSAPP_TEMPLATE_REMINDER", "cita_recordatorio"),
];
const FAKE: &[(&str, &str)] = &[("WHATSAPP_DRIVER", "fake")];

async fn verification(owner: &mut Client<'_>, app: &App, verified: bool) {
    let id = app.client_id(CUSTOMER).await;
    let path = admin(&format!("clients/{id}/preferences/whatsapp/verification"));
    let body = json!({ "verified": verified, "phone": PHONE, "method": "phone_call" });
    assert_eq!(owner.put(&path, body).await.0, StatusCode::NO_CONTENT);
}

async fn consent(customer: &mut Client<'_>, app: &App, granted: bool) {
    let body = json!({ "granted": granted,
        "noticeDocumentId": app.document("whatsapp_notice").await });
    let path = format!("/b/{SLUG}/me/preferences/whatsapp");
    assert_eq!(customer.put(&path, body).await.0, StatusCode::NO_CONTENT);
}

/// A customer who opted in and whose number the owner confirmed.
async fn opted_in(app: &App) -> (Client<'_>, Client<'_>) {
    let mut owner = app.owner().await;
    let mut customer = app.customer(CUSTOMER).await;
    consent(&mut customer, app, true).await;
    verification(&mut owner, app, true).await;
    (owner, customer)
}

/// State, error code of the WhatsApp job of one event.
async fn job(app: &App, event: &str) -> (String, Option<String>) {
    sqlx::query_as(
        "SELECT state, last_error_code FROM notification_jobs
         WHERE channel = 'whatsapp' AND event_type = $1 ORDER BY created_at DESC LIMIT 1",
    )
    .bind(event)
    .fetch_one(&app.pool)
    .await
    .expect("job")
}

async fn deliver(app: &App, whatsapp: &WhatsApp) {
    app.exec(
        "UPDATE notification_jobs SET available_at = now()
         WHERE state = 'queued' AND event_type <> 'appointment.reminder'",
    )
    .await;
    worker::process_due(&app.pool, &app.config, &Mailer::Fake, whatsapp)
        .await
        .expect("worker");
}

fn state(name: &str, code: &str) -> (String, Option<String>) {
    (name.to_owned(), Some(code.to_owned()))
}

#[tokio::test]
async fn sends_only_with_consent_and_a_verified_number() {
    let app = App::configured(FAKE).await;
    let mut owner = app.owner().await;
    let mut customer = app.customer(CUSTOMER).await;
    let (_, public) = customer.get(&format!("/b/{SLUG}/public/business")).await;
    assert_eq!(public["whatsapp"], "simulated");

    book(&mut customer, 9).await;
    assert_eq!(
        job(&app, "appointment.confirmed").await,
        state("skipped", "not_opted_in")
    );
    consent(&mut customer, &app, true).await;
    book(&mut customer, 11).await;
    assert_eq!(
        job(&app, "appointment.confirmed").await,
        state("skipped", "not_verified")
    );

    verification(&mut owner, &app, true).await;
    book(&mut customer, 14).await;
    deliver(&app, &WhatsApp::Fake).await;
    assert_eq!(
        job(&app, "appointment.confirmed").await,
        ("sent".into(), None)
    );
    assert_eq!(
        app.count(
            "SELECT count(*) FROM notification_jobs WHERE channel = 'whatsapp'
                 AND provider_message_id LIKE 'fake-%'"
        )
        .await,
        1
    );
    // The reminder waits; revoking stops it.
    assert_eq!(job(&app, "appointment.reminder").await.0, "queued");
    consent(&mut customer, &app, false).await;
    assert_eq!(
        job(&app, "appointment.reminder").await,
        state("cancelled", "consent_revoked")
    );

    // Verification survives a re-grant, but never a new number.
    consent(&mut customer, &app, true).await;
    let profile = format!("/b/{SLUG}/me/profile");
    let change = json!({ "givenNames": "Ana", "familyNames": "Pérez",
        "whatsappPhone": "+50670000009",
        "address": { "countryCode": "CR", "line": "Centro" } });
    let (status, body) = customer.request(Method::PATCH, &profile, change).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["whatsappConsent"], false);
    assert_eq!(body["whatsappVerification"], "unverified");
}

#[tokio::test]
async fn consent_and_destination_are_rechecked_at_send_time() {
    let app = App::configured(FAKE).await;
    let (_owner, mut customer) = opted_in(&app).await;
    book(&mut customer, 9).await;
    // Changed behind the job's back: nothing cancelled it.
    app.exec("UPDATE client_contact_preferences SET whatsapp_enabled = false")
        .await;
    deliver(&app, &WhatsApp::Fake).await;
    assert_eq!(
        job(&app, "appointment.confirmed").await,
        state("skipped", "not_opted_in")
    );
}

#[tokio::test]
async fn disabled_provider_never_blocks_booking() {
    let app = App::new().await;
    let (mut owner, mut customer) = opted_in(&app).await;
    let (_, public) = customer.get(&format!("/b/{SLUG}/public/business")).await;
    assert_eq!(public["whatsapp"], "disabled");
    book(&mut customer, 9).await;
    assert_eq!(
        job(&app, "appointment.confirmed").await,
        state("skipped", "provider_disabled")
    );
    let (status, settings) = owner.get(&admin("settings")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(settings["whatsappEnabled"], true);
    let (status, _) = owner.get("/webhooks/whatsapp").await;
    assert_ne!(status, StatusCode::OK);
}

type Replies = Arc<Mutex<VecDeque<(u16, Value)>>>;

#[derive(Clone, Default)]
struct Provider {
    replies: Replies,
    seen: Arc<Mutex<Vec<(String, String, Value)>>>,
}

async fn graph(
    State(provider): State<Provider>,
    uri: axum::http::Uri,
    headers: HeaderMap,
    body: String,
) -> (StatusCode, [(header::HeaderName, &'static str); 1], String) {
    let auth = headers[header::AUTHORIZATION].to_str().unwrap().to_owned();
    let body = serde_json::from_str(&body).unwrap();
    provider
        .seen
        .lock()
        .unwrap()
        .push((uri.path().to_owned(), auth, body));
    let (status, reply) = provider.replies.lock().unwrap().pop_front().unwrap();
    (
        StatusCode::from_u16(status).unwrap(),
        [(header::RETRY_AFTER, "7200")],
        reply.to_string(),
    )
}

async fn serve(provider: Provider) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let router = Router::new().fallback(graph).with_state(provider);
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    url
}

fn meta(app: &App, url: &str) -> WhatsApp {
    let WhatsAppConfig::Meta(config) = &app.config.whatsapp else {
        panic!("meta config");
    };
    WhatsApp::Meta(Box::new(Meta::new((**config).clone(), url).unwrap()))
}

async fn requeue(app: &App) {
    app.exec(
        "UPDATE notification_jobs SET state = 'queued', attempts = 0, provider_message_id = NULL,
             last_error_code = NULL
         WHERE channel = 'whatsapp' AND event_type = 'appointment.confirmed'",
    )
    .await;
    app.exec("DELETE FROM notification_attempts").await;
}

#[tokio::test]
async fn meta_requests_and_failure_classes() {
    let app = App::configured(META).await;
    let (_owner, mut customer) = opted_in(&app).await;
    let appointment = book(&mut customer, 9).await;
    let provider = Provider::default();
    let url = serve(provider.clone()).await;
    let adapter = meta(&app, &url);
    let reply = |status, body| {
        provider.replies.lock().unwrap().push_back((status, body));
    };

    // Throttled: retried later, honouring Retry-After.
    reply(429, json!({ "error": { "code": 130429 } }));
    deliver(&app, &adapter).await;
    assert_eq!(
        job(&app, "appointment.confirmed").await,
        state("queued", "meta_130429")
    );
    assert_eq!(
        app.count(
            "SELECT count(*) FROM notification_jobs WHERE channel = 'whatsapp'
                 AND available_at > now() + interval '1 hour 59 minutes'
                 AND event_type = 'appointment.confirmed'"
        )
        .await,
        1
    );

    reply(200, json!({ "messages": [{ "id": "wamid.ONE" }] }));
    deliver(&app, &adapter).await;
    assert_eq!(
        job(&app, "appointment.confirmed").await,
        ("sent".into(), None)
    );
    let (path, auth, body) = provider.seen.lock().unwrap().last().unwrap().clone();
    assert_eq!(path, "/v99.0/1000200030/messages");
    assert_eq!(auth, "Bearer test-access-token");
    assert_eq!(body["messaging_product"], "whatsapp");
    assert_eq!(body["to"], "50688887777");
    assert_eq!(body["type"], "template");
    assert_eq!(body["template"]["name"], "cita_confirmada");
    assert_eq!(body["template"]["language"]["code"], "es");
    let parameters = body["template"]["components"][0]["parameters"]
        .as_array()
        .unwrap();
    assert_eq!(parameters.len(), 6);
    assert_eq!(parameters[1]["text"], "Corte de pelo (45 min)");
    assert!(parameters[5]["text"]
        .as_str()
        .unwrap()
        .ends_with(appointment["id"].as_str().unwrap()));
    assert!(!body.to_string().contains("parque"), "no address");

    requeue(&app).await;
    reply(400, json!({ "error": { "code": 132001 } }));
    deliver(&app, &adapter).await;
    assert_eq!(
        job(&app, "appointment.confirmed").await,
        state("failed", "meta_132001")
    );

    // Ambiguous answers are recorded once and never replayed.
    for (status, body) in [(500, json!({})), (200, json!({ "unexpected": true }))] {
        requeue(&app).await;
        let before = provider.seen.lock().unwrap().len();
        reply(status, body);
        deliver(&app, &adapter).await;
        deliver(&app, &adapter).await;
        assert_eq!(job(&app, "appointment.confirmed").await.0, "unknown");
        assert_eq!(provider.seen.lock().unwrap().len(), before + 1);
    }

    // Nothing listening: nothing was submitted, so retry, a bounded number of times.
    requeue(&app).await;
    let down = meta(&app, "http://127.0.0.1:1");
    for _ in 0..5 {
        deliver(&app, &down).await;
    }
    assert_eq!(
        job(&app, "appointment.confirmed").await,
        state("failed", "attempts_exhausted")
    );
    assert_eq!(
        app.count("SELECT count(*) FROM notification_attempts")
            .await,
        3
    );
}

#[tokio::test]
async fn expired_leases_and_stale_reminders_are_not_sent() {
    let app = App::configured(FAKE).await;
    let (_owner, mut customer) = opted_in(&app).await;
    let appointment = book(&mut customer, 9).await;

    app.exec(
        "UPDATE notification_jobs SET state = 'processing', attempts = 1,
             lease_token = gen_random_uuid(), lease_until = now() - interval '1 second'
         WHERE channel = 'whatsapp' AND event_type = 'appointment.confirmed'",
    )
    .await;
    deliver(&app, &WhatsApp::Fake).await;
    assert_eq!(
        job(&app, "appointment.confirmed").await,
        state("unknown", "lease_expired")
    );

    // A reminder for a superseded version, even if something re-queued it.
    let id = appointment["id"].as_str().unwrap();
    let cancel = format!("/b/{SLUG}/me/appointments/{id}/cancel");
    let body = json!({ "expectedVersion": appointment["version"] });
    let (status, _) = customer
        .idempotent(&cancel, "3e72b235-83dc-4c51-b52e-085fd18f3d30", body)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        job(&app, "appointment.reminder").await,
        state("cancelled", "obsolete")
    );
    app.exec(
        "UPDATE notification_jobs SET state = 'queued', available_at = now()
         WHERE event_type = 'appointment.reminder'",
    )
    .await;
    worker::process_due(&app.pool, &app.config, &Mailer::Fake, &WhatsApp::Fake)
        .await
        .unwrap();
    assert_eq!(
        job(&app, "appointment.reminder").await,
        state("skipped", "obsolete")
    );
}

async fn callback(app: &App, body: &Value, secret: &str) -> StatusCode {
    let bytes = body.to_string().into_bytes();
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).unwrap();
    mac.update(&bytes);
    let signature: String = mac
        .finalize()
        .into_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let signature = format!("sha256={signature}");
    let headers = [("x-hub-signature-256", signature.as_str())];
    // No cookies, Origin or CSRF token: the signature is the authentication.
    app.client()
        .send_raw(Method::POST, "/webhooks/whatsapp", bytes, &headers, None)
        .await
        .status
}

fn event(value: Value) -> Value {
    let mut value = value;
    value["metadata"] = json!({ "phone_number_id": "1000200030" });
    json!({ "object": "whatsapp_business_account",
        "entry": [{ "changes": [{ "field": "messages", "value": value }] }] })
}

fn status_event(id: &str, status: &str) -> Value {
    event(json!({ "statuses": [{ "id": id, "status": status, "recipient_id": "50688887777" }] }))
}

#[tokio::test]
async fn webhook_is_verified_signed_deduplicated_and_monotonic() {
    let app = App::configured(META).await;
    let (_owner, mut customer) = opted_in(&app).await;
    book(&mut customer, 9).await;
    deliver(&app, &WhatsApp::Fake).await;
    app.exec(
        "UPDATE notification_jobs SET provider_message_id = 'wamid.ONE'
         WHERE channel = 'whatsapp' AND event_type = 'appointment.confirmed'",
    )
    .await;

    let mut anonymous = app.client();
    let challenge = "/webhooks/whatsapp?hub.mode=subscribe&hub.challenge=12345&hub.verify_token=";
    let reply = anonymous
        .send(
            Method::GET,
            &format!("{challenge}test-verify-token"),
            None,
            None,
        )
        .await;
    assert_eq!(
        (reply.status, reply.bytes.as_slice()),
        (StatusCode::OK, b"12345".as_slice())
    );
    let (status, _) = anonymous.get(&format!("{challenge}wrong")).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let delivered = status_event("wamid.ONE", "delivered");
    assert_eq!(
        callback(&app, &delivered, "wrong-secret").await,
        StatusCode::FORBIDDEN
    );
    assert_eq!(job(&app, "appointment.confirmed").await.0, "sent");
    for body in [
        delivered.clone(),
        delivered,
        status_event("wamid.ONE", "sent"),
        status_event("wamid.ONE", "failed"),
        status_event("wamid.ELSE", "delivered"),
    ] {
        assert_eq!(callback(&app, &body, APP_SECRET).await, StatusCode::OK);
    }
    assert_eq!(job(&app, "appointment.confirmed").await.0, "delivered");
    assert_eq!(
        app.count("SELECT count(*) FROM notification_webhook_events")
            .await,
        3
    );

    // An unknown outcome is reconciled through the echoed job ID.
    app.exec("DELETE FROM notification_webhook_events").await;
    app.exec(
        "UPDATE notification_jobs SET state = 'unknown', provider_message_id = NULL
         WHERE channel = 'whatsapp' AND event_type = 'appointment.confirmed'",
    )
    .await;
    let job_id: uuid::Uuid = sqlx::query_scalar(
        "SELECT id FROM notification_jobs
         WHERE channel = 'whatsapp' AND event_type = 'appointment.confirmed'",
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();
    let mut late = status_event("wamid.TWO", "sent");
    late["entry"][0]["changes"][0]["value"]["statuses"][0]["biz_opaque_callback_data"] =
        json!(job_id);
    assert_eq!(callback(&app, &late, APP_SECRET).await, StatusCode::OK);
    assert_eq!(job(&app, "appointment.confirmed").await.0, "sent");

    // STOP from the number withdraws consent and cancels what is pending.
    let stop = event(
        json!({ "messages": [{ "id": "wamid.IN", "from": "50688887777",
        "type": "text", "text": { "body": " Stop " } }] }),
    );
    assert_eq!(callback(&app, &stop, APP_SECRET).await, StatusCode::OK);
    assert_eq!(callback(&app, &stop, APP_SECRET).await, StatusCode::OK);
    assert_eq!(
        app.count("SELECT count(*) FROM consent_events WHERE source = 'whatsapp_opt_out'")
            .await,
        1
    );
    assert_eq!(
        job(&app, "appointment.reminder").await,
        state("cancelled", "consent_revoked")
    );

    let oversized = event(json!({ "padding": "x".repeat(300 * 1024) }));
    assert_eq!(
        callback(&app, &oversized, APP_SECRET).await,
        StatusCode::PAYLOAD_TOO_LARGE
    );
}
