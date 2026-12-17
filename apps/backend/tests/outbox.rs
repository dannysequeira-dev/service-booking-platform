//! Delivery lifecycle against a scripted SMTP server: retries, failures, fencing.

mod common;

use axum::http::StatusCode;
use booking_api::{
    config::Config,
    modules::notifications::{mail::Mailer, whatsapp::WhatsApp, worker},
};
use common::App;
use serde_json::json;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
};

/// Minimal SMTP server answering `RCPT TO` with the given line.
async fn smtp(rcpt_reply: &'static str) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            tokio::spawn(async move {
                let (read, mut write) = stream.into_split();
                let mut lines = BufReader::new(read).lines();
                write.write_all(b"220 stub\r\n").await.ok()?;
                let mut data = false;
                while let Ok(Some(line)) = lines.next_line().await {
                    let verb = line.to_ascii_uppercase();
                    let reply = if data {
                        if line != "." {
                            continue;
                        }
                        data = false;
                        "250 queued"
                    } else if verb.starts_with("RCPT") {
                        rcpt_reply
                    } else if verb.starts_with("DATA") {
                        data = true;
                        "354 go"
                    } else if verb.starts_with("QUIT") {
                        "221 bye"
                    } else {
                        "250 ok"
                    };
                    write
                        .write_all(format!("{reply}\r\n").as_bytes())
                        .await
                        .ok()?;
                }
                Some(())
            });
        }
    });
    port
}

fn mailer(port: u16) -> Mailer {
    let mut vars = common::variables("postgresql://unused:unused@localhost/unused");
    vars.insert("EMAIL_DRIVER".into(), "smtp".into());
    vars.insert("SMTP_HOST".into(), "127.0.0.1".into());
    vars.insert("SMTP_PORT".into(), port.to_string());
    vars.insert("SMTP_TLS".into(), "none".into());
    Mailer::from_config(&Config::from_vars(&vars).unwrap().email).unwrap()
}

async fn pending_verification(app: &App) {
    let mut client = app.client();
    client.preauth().await;
    let body = app.registration("ana@example.test").await;
    let (status, _) = client.post("/auth/register", body).await;
    assert_eq!(status, StatusCode::ACCEPTED);
}

async fn job(app: &App) -> (String, i32, bool) {
    sqlx::query_as("SELECT state, attempts, secret_ciphertext IS NOT NULL FROM notification_jobs")
        .fetch_one(&app.pool)
        .await
        .unwrap()
}

async fn deliver(app: &App, mailer: &Mailer) {
    app.exec("UPDATE notification_jobs SET available_at = now() WHERE state = 'queued'")
        .await;
    worker::process_due(&app.pool, &app.config, mailer, &WhatsApp::Disabled)
        .await
        .unwrap();
}

#[tokio::test]
async fn accepted_mail_is_sent_and_secret_erased() {
    let app = App::new().await;
    pending_verification(&app).await;
    deliver(&app, &mailer(smtp("250 ok").await)).await;
    assert_eq!(job(&app).await, ("sent".into(), 1, false));
}

#[tokio::test]
async fn rejected_mail_fails_without_retrying() {
    let app = App::new().await;
    pending_verification(&app).await;
    deliver(&app, &mailer(smtp("550 no such user").await)).await;
    assert_eq!(job(&app).await, ("failed".into(), 1, false));
}

#[tokio::test]
async fn temporary_failures_and_outages_retry_a_bounded_number_of_times() {
    let app = App::new().await;
    pending_verification(&app).await;
    let busy = mailer(smtp("451 later").await);
    deliver(&app, &busy).await;
    assert_eq!(job(&app).await, ("queued".into(), 1, true));
    // Backoff: not due again immediately.
    worker::process_due(&app.pool, &app.config, &busy, &WhatsApp::Disabled)
        .await
        .unwrap();
    assert_eq!(job(&app).await.1, 1);
    // Nothing listening on port 1: a provider outage.
    let down = mailer(1);
    deliver(&app, &down).await;
    deliver(&app, &down).await;
    assert_eq!(job(&app).await, ("failed".into(), 3, false));
    deliver(&app, &down).await;
    assert_eq!(job(&app).await.1, 3);
    assert_eq!(
        app.count("SELECT count(*) FROM notification_attempts WHERE finished_at IS NOT NULL")
            .await,
        3
    );
}

#[tokio::test]
async fn crashed_leases_become_unknown_and_stale_secrets_are_skipped() {
    let app = App::new().await;
    pending_verification(&app).await;
    app.exec(
        "UPDATE notification_jobs SET state = 'processing', attempts = 1,
             lease_token = gen_random_uuid(), lease_until = now() - interval '1 second'",
    )
    .await;
    deliver(&app, &Mailer::Fake).await;
    assert_eq!(job(&app).await, ("unknown".into(), 1, false));

    app.exec("DELETE FROM notification_jobs").await;
    let mut client = app.client();
    client.preauth().await;
    let resend = json!({ "email": "ana@example.test" });
    client.post("/auth/resend-verification", resend).await;
    app.exec("UPDATE notification_jobs SET secret_expires_at = now() - interval '1 second'")
        .await;
    deliver(&app, &Mailer::Fake).await;
    assert_eq!(job(&app).await, ("skipped".into(), 0, false));
}

#[tokio::test]
async fn concurrent_workers_send_each_job_once() {
    let app = App::new().await;
    pending_verification(&app).await;
    let sent = std::sync::Arc::default();
    let memory = Mailer::Memory(std::sync::Arc::clone(&sent));
    let (first, second) = tokio::join!(
        worker::process_due(&app.pool, &app.config, &memory, &WhatsApp::Disabled),
        worker::process_due(&app.pool, &app.config, &memory, &WhatsApp::Disabled),
    );
    assert_eq!(first.unwrap() + second.unwrap(), 1);
    assert_eq!(sent.lock().unwrap().len(), 1);
}
