//! A04: provider sign-in against a local mock issuer with keys generated per run.

mod common;

use std::sync::{Arc, Mutex, OnceLock};

use aws_lc_rs::{
    rand::SystemRandom,
    rsa::{KeyPair, KeySize},
    signature::{KeyPair as _, RSA_PKCS1_SHA256},
};
use axum::{
    extract::State,
    http::{Method, StatusCode, Uri},
    Router,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use common::{App, Client, PASSWORD, SLUG};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use url::Url;

const TENANT: &str = "11111111-2222-3333-4444-555555555555";
const CONSUMERS: &str = "9188040d-6c67-4c5b-b112-36a304b66dad";

fn key() -> &'static KeyPair {
    static KEY: OnceLock<KeyPair> = OnceLock::new();
    KEY.get_or_init(|| KeyPair::generate(KeySize::Rsa2048).unwrap())
}

#[derive(Default)]
struct Next {
    claims: Value,
    wrong_key: bool,
    /// Form of the last token request.
    exchanged: String,
}

#[derive(Clone, Default)]
struct Issuer {
    url: String,
    next: Arc<Mutex<Next>>,
}

fn encode(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

fn sign(claims: &Value, wrong_key: bool) -> String {
    let header = json!({ "alg": "RS256", "typ": "JWT", "kid": "k1" });
    let input = format!(
        "{}.{}",
        encode(header.to_string().as_bytes()),
        encode(claims.to_string().as_bytes())
    );
    let other;
    let pair = if wrong_key {
        other = KeyPair::generate(KeySize::Rsa2048).unwrap();
        &other
    } else {
        key()
    };
    let mut signature = vec![0; pair.public_modulus_len()];
    pair.sign(
        &RSA_PKCS1_SHA256,
        &SystemRandom::new(),
        input.as_bytes(),
        &mut signature,
    )
    .unwrap();
    format!("{input}.{}", encode(&signature))
}

async fn serve_issuer(State(issuer): State<Issuer>, uri: Uri, body: String) -> String {
    let base = &issuer.url;
    let path = uri.path();
    if path.ends_with("/.well-known/openid-configuration") {
        let name = if path.starts_with("/common")
            || path.starts_with("/organizations")
            || path.starts_with("/consumers")
        {
            format!("{base}/{{tenantid}}/v2.0")
        } else {
            base.clone()
        };
        return json!({ "issuer": name,
            "authorization_endpoint": format!("{base}/authorize"),
            "token_endpoint": format!("{base}/token"),
            "jwks_uri": format!("{base}/keys") })
        .to_string();
    }
    let mut next = issuer.next.lock().unwrap();
    if path == "/keys" {
        let public = key().public_key();
        return json!({ "keys": [{ "kty": "RSA", "kid": "k1", "use": "sig",
            "n": encode(public.modulus().big_endian_without_leading_zero()),
            "e": encode(public.exponent().big_endian_without_leading_zero()) }] })
        .to_string();
    }
    next.exchanged = body;
    json!({ "id_token": sign(&next.claims, next.wrong_key), "access_token": "unused" }).to_string()
}

async fn issuer() -> Issuer {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let issuer = Issuer {
        url: format!("http://{}", listener.local_addr().unwrap()),
        next: Arc::default(),
    };
    let router = Router::new()
        .fallback(serve_issuer)
        .with_state(issuer.clone());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    issuer
}

async fn app(issuer: &Issuer, tenant_mode: &str) -> App {
    App::configured(&[
        ("GOOGLE_OIDC_ENABLED", "true"),
        ("GOOGLE_CLIENT_ID", "google-client"),
        ("GOOGLE_CLIENT_SECRET", "google-secret"),
        ("GOOGLE_OIDC_ISSUER", &issuer.url),
        ("MICROSOFT_OIDC_ENABLED", "true"),
        ("MICROSOFT_CLIENT_ID", "microsoft-client"),
        ("MICROSOFT_CLIENT_SECRET", "microsoft-secret"),
        ("MICROSOFT_OIDC_ISSUER", &issuer.url),
        ("MICROSOFT_TENANT_MODE", tenant_mode),
    ])
    .await
}

/// State, nonce and PKCE challenge from the authorization URL.
struct Flow {
    state: String,
    nonce: String,
    challenge: String,
}

fn flow(location: &str) -> Flow {
    let url = Url::parse(location).unwrap();
    let get = |name: &str| {
        url.query_pairs()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.into_owned())
            .unwrap_or_else(|| panic!("{name} in {location}"))
    };
    assert_eq!(get("response_type"), "code");
    assert_eq!(get("code_challenge_method"), "S256");
    assert_eq!(get("scope"), "openid email profile");
    assert!(get("redirect_uri").starts_with("https://localhost:8443/api/v1/auth/oidc/"));
    Flow {
        state: get("state"),
        nonce: get("nonce"),
        challenge: get("code_challenge"),
    }
}

async fn start(client: &mut Client<'_>, provider: &str) -> Flow {
    let path = format!("/auth/oidc/{provider}/start?returnTo=booking");
    let reply = client.send(Method::GET, &path, None, None).await;
    assert_eq!(reply.status, StatusCode::SEE_OTHER, "{}", reply.body);
    assert!(reply
        .set_cookies
        .iter()
        .any(|c| c.starts_with("__Host-auth-flow=")
            && c.contains("Secure")
            && c.contains("HttpOnly")
            && c.contains("SameSite=Lax")));
    flow(&reply.location.unwrap())
}

/// The redirect target, without the public origin.
async fn finish(client: &mut Client<'_>, provider: &str, state: &str) -> String {
    let path = format!("/auth/oidc/{provider}/callback?code=abc&state={state}");
    let reply = client.send(Method::GET, &path, None, None).await;
    assert_eq!(reply.status, StatusCode::SEE_OTHER, "{}", reply.body);
    let location = reply.location.unwrap();
    location
        .strip_prefix("https://localhost:8443/")
        .expect("fixed origin")
        .to_owned()
}

fn google(issuer: &Issuer, nonce: &str, subject: &str, email: &str) -> Value {
    let now = chrono::Utc::now().timestamp();
    json!({ "iss": issuer.url, "aud": "google-client", "sub": subject, "nonce": nonce,
        "iat": now, "exp": now + 300, "email": email, "email_verified": true,
        "name": "Ana Proveedor" })
}

fn microsoft(issuer: &Issuer, nonce: &str, tenant: &str, email: &str) -> Value {
    let mut claims = google(issuer, nonce, "ms-subject", email);
    claims["iss"] = json!(format!("{}/{tenant}/v2.0", issuer.url));
    claims["aud"] = json!("microsoft-client");
    claims["tid"] = json!(tenant);
    claims.as_object_mut().unwrap().remove("email_verified");
    claims
}

/// One full sign-in with the given claims; returns the redirect target.
async fn sign_in(
    client: &mut Client<'_>,
    issuer: &Issuer,
    claims: impl Fn(&str) -> Value,
) -> String {
    let provider = if claims("")["tid"].is_null() {
        "google"
    } else {
        "microsoft"
    };
    let flow = start(client, provider).await;
    issuer.next.lock().unwrap().claims = claims(&flow.nonce);
    finish(client, provider, &flow.state).await
}

#[tokio::test]
async fn disabled_providers_are_hidden_and_rejected() {
    let app = App::new().await;
    let mut client = app.client();
    let (_, config) = client.get("/auth/config").await;
    assert_eq!(
        config["providers"],
        json!({ "google": false, "microsoft": false })
    );
    for provider in ["google", "microsoft"] {
        for path in ["start", "callback?code=a&state=b"] {
            let (status, body) = client.get(&format!("/auth/oidc/{provider}/{path}")).await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
            assert_eq!(body["error"]["code"], "PROVIDER_DISABLED");
        }
    }
    let (status, _) = client.get("/auth/oidc/github/start").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn new_person_gets_a_limited_account_that_still_onboards_and_verifies() {
    let issuer = issuer().await;
    let app = app(&issuer, "common").await;
    let email = "nueva@example.test";
    let mut client = app.client();
    client.preauth().await;
    let flow = start(&mut client, "google").await;
    issuer.next.lock().unwrap().claims = google(&issuer, &flow.nonce, "g-1", email);
    assert_eq!(
        finish(&mut client, "google", &flow.state).await,
        "onboarding"
    );

    // PKCE: the verifier sent to the token endpoint matches the challenge.
    let exchanged = issuer.next.lock().unwrap().exchanged.clone();
    let verifier = url::form_urlencoded::parse(exchanged.as_bytes())
        .find(|(k, _)| k == "code_verifier")
        .unwrap()
        .1
        .into_owned();
    assert_eq!(encode(&Sha256::digest(verifier.as_bytes())), flow.challenge);

    let (status, me) = client.get("/auth/me").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me["emailVerified"], false);
    assert_eq!(me["onboardingRequired"], true);
    assert_eq!(me["hasPassword"], false);
    assert_eq!(me["linkedProviders"], json!(["google"]));
    client.csrf = me["csrfToken"].as_str().map(str::to_owned);

    let mut body = app.registration(email).await;
    body.as_object_mut().unwrap().remove("password");
    let (status, reply) = client.post("/auth/complete-onboarding", body).await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{reply}");
    let token = app.token(email, "verify-email").await;
    // Without the session and with no password, the link alone proves nothing.
    let mut stranger = app.client();
    stranger.preauth().await;
    let (status, _) = stranger
        .post(
            "/auth/verify-email",
            json!({ "token": token, "password": PASSWORD }),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, _) = client
        .post("/auth/verify-email", json!({ "token": token }))
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let mut again = app.client();
    let target = sign_in(&mut again, &issuer, |nonce| {
        google(&issuer, nonce, "g-1", email)
    })
    .await;
    assert_eq!(target, "reservar");
    assert_eq!(app.count("SELECT count(*) FROM users").await, 1);
}

#[tokio::test]
async fn bad_state_browser_or_token_is_rejected() {
    let issuer = issuer().await;
    let app = app(&issuer, "common").await;
    let claims = |nonce: &str| google(&issuer, nonce, "g-2", "x@example.test");
    const FAILED: &str = "ingresar?error=oidc_failed";

    let mut client = app.client();
    let flow = start(&mut client, "google").await;
    issuer.next.lock().unwrap().claims = claims(&flow.nonce);
    assert_eq!(finish(&mut client, "google", "forged").await, FAILED);
    let mut other_browser = app.client();
    assert_eq!(
        finish(&mut other_browser, "google", &flow.state).await,
        FAILED
    );
    // Neither attempt spent the transaction of the right browser; using it does.
    let mut replay = client.clone();
    assert_eq!(
        finish(&mut client, "google", &flow.state).await,
        "onboarding"
    );
    assert_eq!(finish(&mut replay, "google", &flow.state).await, FAILED);
    app.exec("DELETE FROM users").await;

    let past = chrono::Utc::now().timestamp() - 3600;
    for (field, value) in [
        ("nonce", json!("another")),
        ("aud", json!("someone-else")),
        ("aud", json!(["google-client", "someone-else"])),
        ("azp", json!("someone-else")),
        ("iss", json!("https://evil.example")),
        ("iss", json!("accounts.google.com")),
        ("exp", json!(past)),
        ("nbf", json!(past + 7200)),
    ] {
        let mut browser = app.client();
        let target = sign_in(&mut browser, &issuer, |nonce| {
            let mut token = claims(nonce);
            token[field] = value.clone();
            token
        })
        .await;
        assert_eq!(target, FAILED, "{field} {value}");
    }
    issuer.next.lock().unwrap().wrong_key = true;
    assert_eq!(sign_in(&mut app.client(), &issuer, claims).await, FAILED);
    issuer.next.lock().unwrap().wrong_key = false;

    let target = sign_in(&mut app.client(), &issuer, |nonce| {
        let mut token = claims(nonce);
        token["email_verified"] = json!(false);
        token
    })
    .await;
    assert_eq!(target, "ingresar?error=oidc_email_required");
    assert_eq!(app.count("SELECT count(*) FROM users").await, 0);
    assert_eq!(app.count("SELECT count(*) FROM sessions").await, 0);
}

#[tokio::test]
async fn matching_email_never_links_and_linking_needs_the_password() {
    let issuer = issuer().await;
    let app = app(&issuer, "common").await;
    let email = "cliente@example.test";
    let mut customer = app.customer(email).await;
    let claims = |nonce: &str| google(&issuer, nonce, "g-3", email);
    assert_eq!(
        sign_in(&mut app.client(), &issuer, claims).await,
        "ingresar?error=oidc_account_exists"
    );
    assert_eq!(
        app.count("SELECT count(*) FROM external_identities").await,
        0
    );

    let link = "/auth/oidc/google/link";
    for body in [json!({}), json!({ "password": "wrong password here" })] {
        let (status, _) = customer.post(link, body).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    }
    let (status, body) = customer.post(link, json!({ "password": PASSWORD })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let flow = flow(body["authorizationUrl"].as_str().unwrap());
    issuer.next.lock().unwrap().claims = claims(&flow.nonce);
    assert_eq!(
        finish(&mut customer, "google", &flow.state).await,
        "cuenta/perfil?linked=google"
    );
    let (_, me) = customer.get("/auth/me").await;
    assert_eq!(me["linkedProviders"], json!(["google"]));
    assert_eq!(
        sign_in(&mut app.client(), &issuer, claims).await,
        "reservar"
    );
    let (_, profile) = customer.get(&format!("/b/{SLUG}/me/profile")).await;
    assert_eq!(profile["email"], email);
}

#[tokio::test]
async fn microsoft_issuer_must_match_the_tenant() {
    let issuer = issuer().await;
    let organizations = app(&issuer, "organizations").await;
    let good = |nonce: &str| microsoft(&issuer, nonce, TENANT, "org@example.test");
    assert_eq!(
        sign_in(&mut organizations.client(), &issuer, good).await,
        "onboarding"
    );
    let personal = |nonce: &str| microsoft(&issuer, nonce, CONSUMERS, "home@example.test");
    assert_eq!(
        sign_in(&mut organizations.client(), &issuer, personal).await,
        "ingresar?error=oidc_failed"
    );
    // Issuer of one tenant with the tenant claim of another.
    let mixed = |nonce: &str| {
        let mut token = good(nonce);
        token["tid"] = json!("99999999-2222-3333-4444-555555555555");
        token
    };
    assert_eq!(
        sign_in(&mut organizations.client(), &issuer, mixed).await,
        "ingresar?error=oidc_failed"
    );
}
