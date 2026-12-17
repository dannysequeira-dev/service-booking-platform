//! A02 (registration, verification, profile, legal) and A03 (sessions, reset).

mod common;

use axum::http::{Method, StatusCode};
use common::{App, ORIGIN, PASSWORD, SLUG};
use serde_json::{json, Value};

const EMAIL: &str = "ana@example.test";

fn code(body: &Value) -> &str {
    body["error"]["code"].as_str().unwrap_or("")
}

fn fields(body: &Value) -> Vec<&str> {
    body["error"]["fieldErrors"]
        .as_array()
        .map(|list| list.iter().filter_map(|e| e["field"].as_str()).collect())
        .unwrap_or_default()
}

#[tokio::test]
async fn registration_requires_verification_and_welcomes_once() {
    let app = App::new().await;
    let mut ana = app.client();
    ana.preauth().await;
    let (status, _) = ana
        .post(
            "/auth/register",
            app.registration(" Ana@Example.test ").await,
        )
        .await;
    assert_eq!(status, StatusCode::ACCEPTED);

    // Limited session: it can sign in, but not use customer data or staff routes.
    let reply = ana.try_login(EMAIL, PASSWORD).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.body["emailVerified"], false);
    let session_cookie = reply
        .set_cookies
        .iter()
        .find(|c| c.starts_with("__Host-session=") && !c.starts_with("__Host-session=;"))
        .expect("session cookie");
    for attribute in ["Path=/", "Secure", "HttpOnly", "SameSite=Lax"] {
        assert!(session_cookie.contains(attribute), "{attribute}");
    }
    assert!(!session_cookie.contains("Domain"));
    let (status, me) = ana.get("/auth/me").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me["emailVerified"], false);
    assert_eq!(me["onboardingRequired"], true);
    let (status, body) = ana.get(&format!("/b/{SLUG}/me/profile")).await;
    assert_eq!(
        (status, code(&body)),
        (StatusCode::FORBIDDEN, "EMAIL_UNVERIFIED")
    );

    // Token at rest: hash only, ciphertext in the job, nothing readable.
    assert_eq!(
        app.count("SELECT count(*) FROM notification_jobs WHERE secret_ciphertext IS NOT NULL")
            .await,
        1
    );
    let token = app.token("Ana@Example.test", "verify-email").await;
    assert_eq!(
        app.count(
            "SELECT count(*) FROM notification_jobs
             WHERE secret_ciphertext IS NOT NULL OR state <> 'sent'"
        )
        .await,
        0
    );
    let stored: String = sqlx::query_scalar(
        "SELECT (SELECT string_agg(to_jsonb(j)::text, '') FROM notification_jobs j)
             || (SELECT string_agg(to_jsonb(t)::text, '') FROM identity_tokens t)",
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();
    assert!(!stored.contains(&token));

    let (status, _) = ana
        .post("/auth/verify-email", json!({ "token": token }))
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, body) = ana
        .post("/auth/verify-email", json!({ "token": token }))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(fields(&body), ["token"]);

    let welcomes = app
        .mail("Ana@Example.test")
        .await
        .iter()
        .filter(|m| m.subject == "Su cuenta está activa")
        .count();
    assert_eq!(welcomes, 1);

    let (_, me) = ana.get("/auth/me").await;
    assert_eq!(me["emailVerified"], true);
    assert_eq!(me["onboardingRequired"], false);
    assert_eq!(me["memberships"], json!([]));
    let (status, profile) = ana.get(&format!("/b/{SLUG}/me/profile")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(profile["profileComplete"], true);
    assert_eq!(profile["legalCurrent"], true);
    assert_eq!(profile["address"]["countryCode"], "CR");
    // A required phone number is never an opt-in.
    assert_eq!(profile["whatsappConsent"], false);
    assert_eq!(app.count("SELECT count(*) FROM consent_events").await, 0);
    assert_eq!(app.count("SELECT count(*) FROM legal_acceptances").await, 3);
}

#[tokio::test]
async fn registration_validates_fields_and_legal_choices() {
    let app = App::new().await;
    let mut client = app.client();
    client.preauth().await;

    let mut body = app.registration("bad").await;
    body["givenNames"] = json!("  ");
    body["familyNames"] = json!("");
    body["password"] = json!("short");
    body["whatsappPhone"] = json!("8888-7777");
    body["address"] = json!({ "countryCode": "cr", "line": "" });
    let (status, error) = client.post("/auth/register", body).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    for field in [
        "email",
        "givenNames",
        "familyNames",
        "password",
        "whatsappPhone",
        "address.countryCode",
        "address.line",
    ] {
        assert!(fields(&error).contains(&field), "{field}");
    }

    let mut body = app.registration(EMAIL).await;
    body["legal"]["processingConsent"] = json!(false);
    body["legal"]["termsDocumentId"] = json!(uuid::Uuid::new_v4());
    body["whatsappConsent"] = json!({ "granted": true });
    let (status, error) = client.post("/auth/register", body).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    for field in [
        "legal.processingConsent",
        "legal.termsDocumentId",
        "whatsappConsent.noticeDocumentId",
    ] {
        assert!(fields(&error).contains(&field), "{field}");
    }

    let mut body = app.registration(EMAIL).await;
    body["businessSlug"] = json!("other-salon");
    let (status, _) = client.post("/auth/register", body).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let mut body = app.registration(EMAIL).await;
    body["role"] = json!("owner");
    let (status, _) = client.post("/auth/register", body).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(app.count("SELECT count(*) FROM users").await, 0);
}

#[tokio::test]
async fn existing_addresses_are_not_disclosed_or_overwritten() {
    let app = App::new().await;
    app.customer(EMAIL).await;
    let mut other = app.client();
    other.preauth().await;

    let mut body = app.registration(EMAIL).await;
    body["password"] = json!("attacker password value");
    body["givenNames"] = json!("Mallory");
    let (status, response) = other.post("/auth/register", body).await;
    assert_eq!((status, response), (StatusCode::ACCEPTED, Value::Null));
    assert_eq!(app.count("SELECT count(*) FROM users").await, 1);
    assert_eq!(
        app.count("SELECT count(*) FROM clients WHERE given_names = 'Mallory'")
            .await,
        0
    );
    assert!(app
        .mail(EMAIL)
        .await
        .iter()
        .any(|m| m.subject.starts_with("Ya existe")));

    // Same generic answer for unknown and known addresses.
    for path in ["/auth/forgot-password", "/auth/resend-verification"] {
        for email in [EMAIL, "nobody@example.test"] {
            let (status, response) = other.post(path, json!({ "email": email })).await;
            assert_eq!((status, response), (StatusCode::ACCEPTED, Value::Null));
        }
    }
    let wrong = other.try_login(EMAIL, "attacker password value").await;
    let unknown = other.try_login("nobody@example.test", PASSWORD).await;
    assert_eq!(wrong.status, StatusCode::UNAUTHORIZED);
    assert_eq!(unknown.status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        wrong.body["error"]["message"],
        unknown.body["error"]["message"]
    );
    assert_eq!(app.mail("nobody@example.test").await.len(), 0);
}

#[tokio::test]
async fn unverified_registration_is_replaced_and_old_links_die() {
    let app = App::new().await;
    let mut squatter = app.client();
    squatter.preauth().await;
    let mut body = app.registration(EMAIL).await;
    body["password"] = json!("squatter password value");
    squatter.post("/auth/register", body).await;
    let old = app.token(EMAIL, "verify-email").await;
    squatter.login(EMAIL, "squatter password value").await;

    let mut ana = app.client();
    ana.preauth().await;
    ana.post("/auth/register", app.registration(EMAIL).await)
        .await;
    let new = app.token(EMAIL, "verify-email").await;
    assert_ne!(old, new);
    assert_eq!(squatter.get("/auth/me").await.0, StatusCode::UNAUTHORIZED);
    let (status, _) = ana
        .post("/auth/verify-email", json!({ "token": old }))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, _) = ana
        .post(
            "/auth/verify-email",
            json!({ "token": new, "password": PASSWORD }),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let reply = ana.try_login(EMAIL, "squatter password value").await;
    assert_eq!(reply.status, StatusCode::UNAUTHORIZED);
    ana.login(EMAIL, PASSWORD).await;
}

#[tokio::test]
async fn reset_is_one_use_expiring_and_revokes_sessions() {
    let app = App::new().await;
    let mut first = app.customer(EMAIL).await;
    let mut second = app.client();
    second.login(EMAIL, PASSWORD).await;

    let mut anonymous = app.client();
    anonymous.preauth().await;
    let forgot = json!({ "email": EMAIL });
    anonymous
        .post("/auth/forgot-password", forgot.clone())
        .await;
    let replaced = app.token(EMAIL, "reset-password").await;
    anonymous
        .post("/auth/forgot-password", forgot.clone())
        .await;
    let current = app.token(EMAIL, "reset-password").await;

    let reset = |token: &str| json!({ "token": token, "newPassword": "a brand new passphrase" });
    let (status, _) = anonymous
        .post("/auth/reset-password", reset(&replaced))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    app.exec(
        "UPDATE identity_tokens SET created_at = now() - interval '2 hours',
                expires_at = now() - interval '1 hour' WHERE consumed_at IS NULL",
    )
    .await;
    let (status, _) = anonymous
        .post("/auth/reset-password", reset(&current))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    anonymous.post("/auth/forgot-password", forgot).await;
    let token = app.token(EMAIL, "reset-password").await;
    let (status, _) = anonymous.post("/auth/reset-password", reset(&token)).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = anonymous.post("/auth/reset-password", reset(&token)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    for session in [&mut first, &mut second] {
        assert_eq!(session.get("/auth/me").await.0, StatusCode::UNAUTHORIZED);
    }
    let mut again = app.client();
    again.preauth().await;
    let old = again.try_login(EMAIL, PASSWORD).await;
    assert_eq!(old.status, StatusCode::UNAUTHORIZED);
    again.login(EMAIL, "a brand new passphrase").await;
}

#[tokio::test]
async fn sessions_rotate_expire_and_logout_revokes() {
    let app = App::new().await;
    let mut ana = app.customer(EMAIL).await;
    let first = ana.cookies["__Host-session"].clone();
    ana.login(EMAIL, PASSWORD).await;
    assert_ne!(ana.cookies["__Host-session"], first);
    let mut stale = ana.clone();
    stale.cookies.insert("__Host-session".into(), first);
    assert_eq!(stale.get("/auth/me").await.0, StatusCode::UNAUTHORIZED);

    let mut copy = ana.clone();
    let (status, _) = ana.post("/auth/logout", json!({})).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(!ana.cookies.contains_key("__Host-session"));
    assert_eq!(copy.get("/auth/me").await.0, StatusCode::UNAUTHORIZED);

    // A dead session cookie is cleared so a fresh pre-auth token works again.
    copy.preauth().await;
    assert!(!copy.cookies.contains_key("__Host-session"));
    copy.login(EMAIL, PASSWORD).await;

    for expiry in [
        "UPDATE sessions SET idle_expires_at = now() - interval '1 second'",
        "UPDATE sessions SET idle_expires_at = now() - interval '1 second',
                absolute_expires_at = now() - interval '1 second'",
    ] {
        let mut session = app.client();
        session.login(EMAIL, PASSWORD).await;
        assert_eq!(session.get("/auth/me").await.0, StatusCode::OK);
        app.exec(expiry).await;
        assert_eq!(session.get("/auth/me").await.0, StatusCode::UNAUTHORIZED);
    }
}

#[tokio::test]
async fn mutations_need_origin_and_a_token_bound_to_the_cookie() {
    let app = App::new().await;
    let mut ana = app.customer(EMAIL).await;
    let path = "/auth/logout";
    for origin in [None, Some("https://evil.test")] {
        let reply = ana.send(Method::POST, path, None, origin).await;
        assert_eq!(reply.status, StatusCode::FORBIDDEN);
    }
    let token = ana.csrf.take();
    let reply = ana.send(Method::POST, path, None, Some(ORIGIN)).await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN);
    // A token issued for another visitor does not transfer.
    let mut stranger = app.client();
    stranger.preauth().await;
    ana.csrf = stranger.csrf.clone();
    let reply = ana.send(Method::POST, path, None, Some(ORIGIN)).await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN);
    ana.csrf = token;
    let reply = ana.send(Method::POST, path, None, Some(ORIGIN)).await;
    assert_eq!(reply.status, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn login_is_rate_limited_per_source() {
    let app = App::new().await;
    app.customer(EMAIL).await;
    let mut attacker = app.client();
    attacker.ip = "198.51.100.9".into();
    attacker.preauth().await;
    for _ in 0..10 {
        let reply = attacker.try_login(EMAIL, "wrong password value").await;
        assert_eq!(reply.status, StatusCode::UNAUTHORIZED);
    }
    let reply = attacker.try_login(EMAIL, PASSWORD).await;
    assert_eq!(reply.status, StatusCode::TOO_MANY_REQUESTS);
    assert!(reply.retry_after.is_some());
    // The owner of the address is not locked out from elsewhere.
    let mut ana = app.client();
    ana.ip = "192.0.2.7".into();
    ana.login(EMAIL, PASSWORD).await;
    // Only keyed hashes are stored.
    assert_eq!(
        app.count("SELECT count(*) FROM rate_limits WHERE octet_length(key_hash) <> 32")
            .await,
        0
    );
}

#[tokio::test]
async fn profile_changes_revoke_whatsapp_and_new_terms_need_acceptance() {
    let app = App::new().await;
    let mut ana = app.customer(EMAIL).await;
    let profile = format!("/b/{SLUG}/me/profile");
    let preference = format!("/b/{SLUG}/me/preferences/whatsapp");
    let notice = app.document("whatsapp_notice").await;

    let (status, _) = ana
        .request(Method::PUT, &preference, json!({ "granted": true }))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let grant = json!({ "granted": true, "noticeDocumentId": notice });
    let (status, _) = ana.request(Method::PUT, &preference, grant).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, body) = ana.get(&profile).await;
    assert_eq!(body["whatsappConsent"], true);
    assert_eq!(body["whatsappVerification"], "unverified");

    let update = json!({
        "givenNames": "Ana", "familyNames": "Pérez", "whatsappPhone": "+50670001111",
        "address": { "countryCode": "CR", "line": "Casa azul", "province": "Heredia" },
    });
    let mut with_email = update.clone();
    with_email["email"] = json!("other@example.test");
    let (status, _) = ana.request(Method::PATCH, &profile, with_email).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, body) = ana.request(Method::PATCH, &profile, update).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["whatsappPhone"], "+50670001111");
    assert_eq!(body["whatsappConsent"], false);
    assert_eq!(
        app.count("SELECT count(*) FROM consent_events WHERE NOT granted")
            .await,
        1
    );

    // A new terms version blocks nothing but booking until accepted.
    app.exec(
        "INSERT INTO legal_documents (business_id, kind, locale, version, content, content_hash,
             status, effective_at, published_at)
         SELECT business_id, kind, locale, 2, content || ' v2', repeat('a', 64), 'published',
             now(), now() FROM legal_documents WHERE kind = 'terms'",
    )
    .await;
    let (status, body) = ana.get(&profile).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["legalCurrent"], false);
    let (status, documents) = ana
        .get(&format!("/b/{SLUG}/legal/documents?kind=terms"))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(documents[0]["version"], 2);
    let path = format!("/b/{SLUG}/me/legal/acceptances");
    let (status, _) = ana.post(&path, app.legal().await).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(ana.get(&profile).await.1["legalCurrent"], true);

    // Another tenant is invisible.
    app.exec("INSERT INTO businesses (slug, display_name) VALUES ('other-salon', 'Otro')")
        .await;
    let (status, body) = ana.get("/b/other-salon/me/profile").await;
    assert_eq!(
        (status, code(&body)),
        (StatusCode::FORBIDDEN, "PROFILE_INCOMPLETE")
    );
    assert_eq!(
        ana.get("/b/other-salon/admin/members").await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        ana.get("/b/missing/me/profile").await.0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn limited_session_completes_onboarding_for_its_own_address_only() {
    let app = App::new().await;
    // An account without a customer profile, as external sign-in or staff would have.
    let mut ana = app.customer(EMAIL).await;
    app.exec("DELETE FROM legal_acceptances; DELETE FROM clients")
        .await;
    let (_, me) = ana.get("/auth/me").await;
    assert_eq!(me["onboardingRequired"], true);
    let mut body = app.registration("other@example.test").await;
    body.as_object_mut().unwrap().remove("password");
    let (status, error) = ana.post("/auth/complete-onboarding", body.clone()).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(fields(&error), ["email"]);
    body["email"] = json!(EMAIL);
    let (status, _) = ana.post("/auth/complete-onboarding", body).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(ana.get("/auth/me").await.1["onboardingRequired"], false);
}
