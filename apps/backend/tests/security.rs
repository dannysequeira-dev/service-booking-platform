//! Regressions for the identity security review (F1-F4, F7, F8).

mod common;

use axum::http::{Method, StatusCode};
use booking_api::bootstrap;
use common::{admin, App, ORIGIN, OWNER, PASSWORD, SLUG};
use serde_json::{json, Value};

const VICTIM: &str = "victim@example.test";
const ATTACKER_PASSWORD: &str = "attacker password value";

fn field_error(body: &Value, field: &str) -> Option<String> {
    body["error"]["fieldErrors"]
        .as_array()?
        .iter()
        .find(|e| e["field"] == field)
        .and_then(|e| e["code"].as_str())
        .map(str::to_owned)
}

async fn attacker_registration(app: &App) -> Value {
    let mut body = app.registration(VICTIM).await;
    body["password"] = json!(ATTACKER_PASSWORD);
    body["givenNames"] = json!("Mallory");
    body["whatsappPhone"] = json!("+50660000000");
    body["whatsappConsent"] =
        json!({ "granted": true, "noticeDocumentId": app.document("whatsapp_notice").await });
    body
}

#[tokio::test]
async fn a_clicked_link_never_activates_unproven_credentials() {
    let app = App::new().await;
    let mut attacker = app.client();
    attacker.preauth().await;
    let body = attacker_registration(&app).await;
    attacker.post("/auth/register", body).await;
    let token = app.token(VICTIM, "verify-email").await;

    let mut victim = app.client();
    victim.preauth().await;
    let (status, body) = victim
        .post("/auth/verify-email", json!({ "token": token }))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(field_error(&body, "password").as_deref(), Some("required"));
    let guess = json!({ "token": token, "password": PASSWORD });
    let (status, body) = victim.post("/auth/verify-email", guess).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(field_error(&body, "password").as_deref(), Some("invalid"));
    // A session of a different account is no proof either.
    let mut other = app.customer("other@example.test").await;
    let (status, _) = other
        .post("/auth/verify-email", json!({ "token": token }))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        app.count("SELECT count(*) FROM users WHERE email_normalized = 'victim@example.test' AND email_verified_at IS NULL")
            .await,
        1
    );
}

#[tokio::test]
async fn verifying_with_the_password_drops_every_other_session() {
    let app = App::new().await;
    let mut first = app.client();
    first.preauth().await;
    first
        .post("/auth/register", app.registration(VICTIM).await)
        .await;
    first.login(VICTIM, PASSWORD).await;
    let token = app.token(VICTIM, "verify-email").await;
    let mut second = app.client();
    second.preauth().await;
    let proof = json!({ "token": token, "password": PASSWORD });
    let (status, _) = second.post("/auth/verify-email", proof).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(first.get("/auth/me").await.0, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn reclaiming_an_account_resets_consent_and_acceptances() {
    let app = App::new().await;
    let mut attacker = app.client();
    attacker.preauth().await;
    let body = attacker_registration(&app).await;
    attacker.post("/auth/register", body).await;
    assert_eq!(app.count("SELECT count(*) FROM legal_acceptances").await, 3);
    let before: uuid::Uuid = sqlx::query_scalar("SELECT id FROM legal_acceptances LIMIT 1")
        .fetch_one(&app.pool)
        .await
        .unwrap();

    let mut victim = app.client();
    victim.preauth().await;
    victim
        .post("/auth/register", app.registration(VICTIM).await)
        .await;
    // Only the new owner's own acceptances remain, and the opt-in is revoked.
    assert_eq!(app.count("SELECT count(*) FROM legal_acceptances").await, 3);
    let old: i64 = sqlx::query_scalar("SELECT count(*) FROM legal_acceptances WHERE id = $1")
        .bind(before)
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(old, 0);
    assert_eq!(
        app.count("SELECT count(*) FROM consent_events WHERE NOT granted AND source = 'account_reclaimed'")
            .await,
        1
    );
    assert_eq!(
        app.count("SELECT count(*) FROM client_contact_preferences WHERE whatsapp_enabled")
            .await,
        0
    );
}

#[tokio::test]
async fn a_mailbox_only_proof_discards_what_others_entered() {
    let app = App::new().await;
    let mut attacker = app.client();
    attacker.preauth().await;
    let body = attacker_registration(&app).await;
    attacker.post("/auth/register", body).await;

    let mut victim = app.client();
    victim.preauth().await;
    victim
        .post("/auth/forgot-password", json!({ "email": VICTIM }))
        .await;
    let token = app.token(VICTIM, "reset-password").await;
    let reset = json!({ "token": token, "newPassword": "a brand new passphrase" });
    let (status, _) = victim.post("/auth/reset-password", reset).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(app.count("SELECT count(*) FROM legal_acceptances").await, 0);
    assert_eq!(
        app.count("SELECT count(*) FROM consent_events WHERE NOT granted")
            .await,
        1
    );
    victim.login(VICTIM, "a brand new passphrase").await;
    let (_, me) = victim.get("/auth/me").await;
    assert_eq!(me["onboardingRequired"], true);
    let (_, profile) = victim.get(&format!("/b/{SLUG}/me/profile")).await;
    assert_eq!(profile["profileComplete"], false);
    assert_eq!(profile["whatsappPhone"], "");
    assert_eq!(profile["whatsappConsent"], false);
}

#[tokio::test]
async fn onboarding_does_not_mint_mail_while_a_link_is_live() {
    let app = App::new().await;
    let mut ana = app.client();
    ana.preauth().await;
    let registration = app.registration(VICTIM).await;
    ana.post("/auth/register", registration.clone()).await;
    ana.login(VICTIM, PASSWORD).await;
    let mut body = registration;
    body.as_object_mut().unwrap().remove("password");
    for _ in 0..3 {
        let (status, _) = ana.post("/auth/complete-onboarding", body.clone()).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
    }
    assert_eq!(
        app.count(
            "SELECT count(*) FROM notification_jobs WHERE event_type = 'identity.verify_email'"
        )
        .await,
        1
    );
    for _ in 0..7 {
        ana.post("/auth/complete-onboarding", body.clone()).await;
    }
    let (status, _) = ana.post("/auth/complete-onboarding", body).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn per_address_limits_neither_lock_out_nor_answer_429() {
    let app = App::new().await;
    app.customer(VICTIM).await;
    let mut attacker = app.client();
    attacker.preauth().await;
    for _ in 0..10 {
        let (status, _) = attacker
            .post("/auth/forgot-password", json!({ "email": VICTIM }))
            .await;
        assert_eq!(status, StatusCode::ACCEPTED);
        let (status, _) = attacker
            .post("/auth/register", app.registration(VICTIM).await)
            .await;
        assert_eq!(status, StatusCode::ACCEPTED);
    }
    assert!(
        app.count("SELECT count(*) FROM identity_tokens WHERE purpose = 'reset_password'")
            .await
            <= 6
    );
    // The last mailed reset link survived the throttled requests.
    let token = app.token(VICTIM, "reset-password").await;
    let reset = json!({ "token": token, "newPassword": "a brand new passphrase" });
    let (status, _) = attacker.post("/auth/reset-password", reset).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    // Failures from many sources never block the owner's correct password.
    for source in 0..25 {
        attacker.ip = format!("198.51.100.{source}");
        let reply = attacker.try_login(VICTIM, "wrong password value").await;
        assert_eq!(reply.status, StatusCode::UNAUTHORIZED);
    }
    let mut owner = app.client();
    owner.ip = "192.0.2.50".into();
    owner.login(VICTIM, "a brand new passphrase").await;
}

#[tokio::test]
async fn accepting_an_invitation_rotates_the_session() {
    let app = App::new().await;
    let mut owner = app.owner().await;
    let mut staff = app.customer("staff@example.test").await;
    let body = json!({ "email": "staff@example.test", "roleIds": [] });
    let (status, _) = owner.post(&admin("invitations"), body).await;
    assert_eq!(status, StatusCode::CREATED);
    let token = app.token("staff@example.test", "accept-invite").await;
    let mut stale = staff.clone();
    let (status, _) = staff
        .post("/auth/accept-invite", json!({ "token": token }))
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_ne!(
        stale.cookies["__Host-session"],
        staff.cookies["__Host-session"]
    );
    assert_eq!(stale.get("/auth/me").await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(staff.get("/auth/me").await.0, StatusCode::OK);
    // The old CSRF token died with the old cookie.
    let reply = staff
        .send(Method::POST, "/auth/logout", None, Some(ORIGIN))
        .await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn bootstrap_needs_an_explicit_flag_once_an_owner_exists() {
    let app = App::new().await;
    bootstrap::bootstrap_owner(&app.pool, &app.config, OWNER, SLUG, false)
        .await
        .unwrap();
    let second = "second@example.test";
    assert!(
        bootstrap::bootstrap_owner(&app.pool, &app.config, second, "otro", false)
            .await
            .is_err()
    );
    assert_eq!(app.count("SELECT count(*) FROM businesses").await, 1);
    bootstrap::bootstrap_owner(&app.pool, &app.config, second, "otro", true)
        .await
        .unwrap();
    // The flag never adds a second owner to a business that has one.
    assert!(
        bootstrap::bootstrap_owner(&app.pool, &app.config, second, SLUG, true)
            .await
            .is_err()
    );
}
