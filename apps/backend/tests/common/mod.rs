//! Real PostgreSQL harness: one fresh, migrated database per test.
//! `TEST_DATABASE_URL` must point at a disposable server that allows CREATE DATABASE.
#![allow(dead_code)]

use std::{
    collections::{BTreeMap, HashMap},
    sync::{Arc, Mutex},
};

use axum::{
    body::Body,
    http::{header, Method, Request, StatusCode},
    Router,
};
use booking_api::{
    app::{router, AppState},
    bootstrap,
    config::{AppEnv, Config, WhatsAppConfig},
    db,
    modules::notifications::{
        mail::{Mailer, Outgoing},
        whatsapp::WhatsApp,
        worker,
    },
};
use serde_json::{json, Value};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

pub const ORIGIN: &str = "https://localhost:8443";
pub const SLUG: &str = "demo-salon";
pub const PASSWORD: &str = "correct horse battery";

pub struct App {
    pub pool: PgPool,
    pub config: Arc<Config>,
    router: Router,
    sent: Arc<Mutex<Vec<Outgoing>>>,
}

pub fn variables(database_url: &str) -> HashMap<String, String> {
    [
        ("APP_ENV", "test"),
        ("PUBLIC_BASE_URL", ORIGIN),
        ("DATABASE_URL", database_url),
        (
            "SESSION_SIGNING_SECRET",
            "test-session-secret-0123456789abcdef",
        ),
        (
            "JOB_PAYLOAD_ENCRYPTION_KEY",
            "test-job-key-0123456789abcdefghijklm",
        ),
        ("EMAIL_DRIVER", "fake"),
        ("EMAIL_FROM", "appointments@example.test"),
        ("WORKER_MAX_ATTEMPTS", "3"),
        (
            "MEDIA_STORAGE_PATH",
            &format!("/tmp/sbp-media-{}", Uuid::new_v4().simple()),
        ),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v.to_owned()))
    .collect()
}

pub async fn database() -> (PgPool, String) {
    let base = std::env::var("TEST_DATABASE_URL")
        .expect("TEST_DATABASE_URL is required for integration tests");
    let admin = db::connect(&base).await.expect("test server");
    let name = format!("t_{}", Uuid::new_v4().simple());
    sqlx::raw_sql(&format!("CREATE DATABASE {name}"))
        .execute(&admin)
        .await
        .expect("create database");
    admin.close().await;
    let mut url = url::Url::parse(&base).expect("TEST_DATABASE_URL");
    url.set_path(&name);
    let pool = db::connect(url.as_str()).await.expect("connect");
    db::MIGRATOR.run(&pool).await.expect("migrate");
    (pool, url.into())
}

impl App {
    /// Demo data with extra environment variables.
    pub async fn configured(extra: &[(&str, &str)]) -> Self {
        let (pool, url) = database().await;
        let mut vars = variables(&url);
        vars.extend(
            extra
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned())),
        );
        bootstrap::seed_demo(&pool, AppEnv::Test)
            .await
            .expect("seed");
        Self::with(pool, vars)
    }

    /// Migrated database with the demo business and demo legal documents.
    pub async fn new() -> Self {
        let app = Self::empty().await;
        bootstrap::seed_demo(&app.pool, AppEnv::Test)
            .await
            .expect("seed");
        app
    }

    pub async fn empty() -> Self {
        let (pool, url) = database().await;
        Self::with(pool, variables(&url))
    }

    pub fn with(pool: PgPool, vars: HashMap<String, String>) -> Self {
        let config = Arc::new(Config::from_vars(&vars).expect("config"));
        let router = router(AppState {
            pool: pool.clone(),
            config: config.clone(),
        });
        Self {
            pool,
            config,
            router,
            sent: Arc::default(),
        }
    }

    pub fn client(&self) -> Client<'_> {
        Client {
            app: self,
            cookies: BTreeMap::new(),
            csrf: None,
            ip: "203.0.113.1".to_owned(),
        }
    }

    pub async fn run_worker(&self) {
        let mailer = Mailer::Memory(self.sent.clone());
        // Never the live adapter: tests point that one at a local server themselves.
        let whatsapp = match self.config.whatsapp {
            WhatsAppConfig::Meta(_) => WhatsApp::Fake,
            ref other => WhatsApp::from_config(other).expect("whatsapp"),
        };
        worker::process_due(&self.pool, &self.config, &mailer, &whatsapp)
            .await
            .expect("worker");
    }

    /// Delivers due jobs and returns every message sent to `to` so far.
    pub async fn mail(&self, to: &str) -> Vec<Outgoing> {
        self.run_worker().await;
        let sent = self.sent.lock().expect("lock");
        sent.iter().filter(|m| m.to == to).cloned().collect()
    }

    /// Token of the most recent link of that page sent to `to`.
    pub async fn token(&self, to: &str, page: &str) -> String {
        let marker = format!("{ORIGIN}/{page}#token=");
        self.mail(to)
            .await
            .iter()
            .rev()
            .find_map(|m| m.body.split_once(&marker).map(|(_, rest)| rest.to_owned()))
            .and_then(|rest| rest.split_whitespace().next().map(str::to_owned))
            .expect("link in mail")
    }

    pub async fn count(&self, sql: &'static str) -> i64 {
        sqlx::query_scalar(sql)
            .fetch_one(&self.pool)
            .await
            .expect("count")
    }

    pub async fn exec(&self, sql: &'static str) {
        sqlx::raw_sql(sql).execute(&self.pool).await.expect("sql");
    }

    pub async fn document(&self, kind: &'static str) -> Uuid {
        sqlx::query_scalar(
            "SELECT d.id FROM legal_documents d JOIN businesses b ON b.id = d.business_id
             WHERE b.slug = 'demo-salon' AND d.kind = $1 ORDER BY d.version DESC LIMIT 1",
        )
        .bind(kind)
        .fetch_one(&self.pool)
        .await
        .expect("document")
    }

    pub async fn legal(&self) -> Value {
        json!({
            "termsDocumentId": self.document("terms").await,
            "privacyDocumentId": self.document("privacy").await,
            "acceptTerms": true, "acknowledgePrivacy": true, "processingConsent": true,
        })
    }

    pub async fn registration(&self, email: &str) -> Value {
        json!({
            "givenNames": "Ana María", "familyNames": "Pérez Solano", "email": email,
            "password": PASSWORD, "whatsappPhone": "+50688887777",
            "address": { "countryCode": "CR", "line": "200 m norte del parque" },
            "businessSlug": SLUG, "legal": self.legal().await,
        })
    }

    /// Registers, verifies through the mailed link and signs in.
    pub async fn customer(&self, email: &str) -> Client<'_> {
        let mut client = self.client();
        client.preauth().await;
        let body = self.registration(email).await;
        let (status, _) = client.post("/auth/register", body).await;
        assert_eq!(status, StatusCode::ACCEPTED);
        let token = self.token(email, "verify-email").await;
        let (status, _) = client
            .post(
                "/auth/verify-email",
                json!({ "token": token, "password": PASSWORD }),
            )
            .await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        client.login(email, PASSWORD).await;
        client
    }
}

/// Browser stand-in: keeps cookies, sends Origin and the CSRF token.
#[derive(Clone)]
pub struct Client<'a> {
    app: &'a App,
    pub cookies: BTreeMap<String, String>,
    pub csrf: Option<String>,
    pub ip: String,
}

pub struct Reply {
    pub status: StatusCode,
    pub body: Value,
    pub set_cookies: Vec<String>,
    pub retry_after: Option<String>,
    pub content_type: Option<String>,
    pub location: Option<String>,
    pub bytes: Vec<u8>,
}

impl Client<'_> {
    pub async fn send(
        &mut self,
        method: Method,
        path: &str,
        body: Option<Value>,
        origin: Option<&str>,
    ) -> Reply {
        let headers = match body {
            Some(_) => vec![(header::CONTENT_TYPE.as_str(), "application/json")],
            None => Vec::new(),
        };
        let bytes = body.map(|b| b.to_string().into_bytes()).unwrap_or_default();
        self.send_raw(method, path, bytes, &headers, origin).await
    }

    pub async fn send_raw(
        &mut self,
        method: Method,
        path: &str,
        body: Vec<u8>,
        headers: &[(&str, &str)],
        origin: Option<&str>,
    ) -> Reply {
        let mut request = Request::builder()
            .method(method)
            .uri(format!("/api/v1{path}"))
            .header("x-real-ip", &self.ip);
        if !self.cookies.is_empty() {
            let jar: Vec<String> = self
                .cookies
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect();
            request = request.header(header::COOKIE, jar.join("; "));
        }
        if let Some(origin) = origin {
            request = request.header(header::ORIGIN, origin);
        }
        if let Some(csrf) = &self.csrf {
            request = request.header("x-csrf-token", csrf);
        }
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let request = request.body(Body::from(body)).expect("request");
        let response = self
            .app
            .router
            .clone()
            .oneshot(request)
            .await
            .expect("response");
        let status = response.status();
        let set_cookies: Vec<String> = response
            .headers()
            .get_all(header::SET_COOKIE)
            .iter()
            .map(|v| v.to_str().expect("cookie").to_owned())
            .collect();
        for cookie in &set_cookies {
            let pair = cookie.split(';').next().unwrap_or_default();
            let (name, value) = pair.split_once('=').expect("cookie pair");
            if value.is_empty() {
                self.cookies.remove(name);
            } else {
                self.cookies.insert(name.to_owned(), value.to_owned());
            }
        }
        let text = |name: header::HeaderName| {
            response
                .headers()
                .get(name)
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned)
        };
        let retry_after = text(header::RETRY_AFTER);
        let content_type = text(header::CONTENT_TYPE);
        let location = text(header::LOCATION);
        let bytes = axum::body::to_bytes(response.into_body(), 16 << 20)
            .await
            .expect("body");
        Reply {
            status,
            body: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
            set_cookies,
            retry_after,
            content_type,
            location,
            bytes: bytes.to_vec(),
        }
    }

    /// Mutation with an `Idempotency-Key`.
    pub async fn idempotent(&mut self, path: &str, key: &str, body: Value) -> (StatusCode, Value) {
        let headers = [
            (header::CONTENT_TYPE.as_str(), "application/json"),
            ("idempotency-key", key),
        ];
        let bytes = body.to_string().into_bytes();
        let reply = self
            .send_raw(Method::POST, path, bytes, &headers, Some(ORIGIN))
            .await;
        (reply.status, reply.body)
    }

    pub async fn put(&mut self, path: &str, body: Value) -> (StatusCode, Value) {
        self.request(Method::PUT, path, body).await
    }

    pub async fn get(&mut self, path: &str) -> (StatusCode, Value) {
        let reply = self.send(Method::GET, path, None, None).await;
        (reply.status, reply.body)
    }

    pub async fn request(
        &mut self,
        method: Method,
        path: &str,
        body: Value,
    ) -> (StatusCode, Value) {
        let reply = self.send(method, path, Some(body), Some(ORIGIN)).await;
        (reply.status, reply.body)
    }

    pub async fn post(&mut self, path: &str, body: Value) -> (StatusCode, Value) {
        self.request(Method::POST, path, body).await
    }

    pub async fn preauth(&mut self) {
        let (status, body) = self.get("/auth/config").await;
        assert_eq!(status, StatusCode::OK);
        self.csrf = body["csrfToken"].as_str().map(str::to_owned);
    }

    pub async fn try_login(&mut self, email: &str, password: &str) -> Reply {
        let body = json!({ "email": email, "password": password });
        let reply = self
            .send(Method::POST, "/auth/login", Some(body), Some(ORIGIN))
            .await;
        if reply.status == StatusCode::OK {
            self.csrf = reply.body["csrfToken"].as_str().map(str::to_owned);
        }
        reply
    }

    pub async fn login(&mut self, email: &str, password: &str) {
        if self.csrf.is_none() {
            self.preauth().await;
        }
        assert_eq!(
            self.try_login(email, password).await.status,
            StatusCode::OK,
            "login"
        );
    }
}

pub const OWNER: &str = "owner@example.test";

/// Books a 45 minute cut with Ana on a Monday at least a week ahead, `hour` local time.
pub async fn book(client: &mut Client<'_>, hour: u32) -> Value {
    use chrono::{Datelike, Duration, TimeZone, Utc, Weekday};
    use chrono_tz::America::Costa_Rica;
    let mut date = Utc::now().with_timezone(&Costa_Rica).date_naive() + Duration::days(7);
    while date.weekday() != Weekday::Mon {
        date += Duration::days(1);
    }
    let start = Costa_Rica
        .from_local_datetime(&date.and_hms_opt(hour, 0, 0).expect("time"))
        .single()
        .expect("local time")
        .with_timezone(&Utc);
    let service = client.app.service("Corte de pelo").await;
    let professional = client.app.professional("Ana (demo)").await;
    let path = format!(
        "/b/{SLUG}/public/availability?serviceIds={service}&professionalId={professional}\
         &fromLocalDate={date}&toLocalDate={date}"
    );
    let (status, availability) = client.get(&path).await;
    assert_eq!(status, StatusCode::OK, "{availability}");
    let body = json!({ "serviceIds": [service], "professionalId": professional,
        "startAt": start, "quoteFingerprint": availability["quoteFingerprint"] });
    let key = Uuid::new_v4().to_string();
    let (status, body) = client
        .idempotent(&format!("/b/{SLUG}/me/appointments"), &key, body)
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    body
}

pub fn admin(path: &str) -> String {
    format!("/b/{SLUG}/admin/{path}")
}

impl App {
    /// Bootstrapped, invitation accepted and signed in.
    pub async fn owner(&self) -> Client<'_> {
        bootstrap::bootstrap_owner(&self.pool, &self.config, OWNER, SLUG, false)
            .await
            .expect("bootstrap");
        let token = self.token(OWNER, "accept-invite").await;
        let mut client = self.client();
        client.preauth().await;
        let body = json!({ "token": token, "givenNames": "Olga", "familyNames": "Rojas",
                           "password": PASSWORD });
        let (status, _) = client.post("/auth/accept-invite", body).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        client.login(OWNER, PASSWORD).await;
        client
    }

    pub async fn id(&self, table: &str, column: &str, value: &str) -> Uuid {
        sqlx::query_scalar(&format!("SELECT id FROM {table} WHERE {column} = $1"))
            .bind(value)
            .fetch_one(&self.pool)
            .await
            .expect("id")
    }

    pub async fn service(&self, name: &str) -> Uuid {
        self.id("services", "name", name).await
    }

    pub async fn professional(&self, name: &str) -> Uuid {
        self.id("professionals", "public_display_name", name).await
    }

    pub async fn client_id(&self, email: &str) -> Uuid {
        self.id("clients", "email", email).await
    }
}
