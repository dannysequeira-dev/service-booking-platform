//! A16/A17: legal publication and re-acceptance, privacy queue, identity check, export and
//! anonymization that keeps history and never crosses businesses.

mod common;

use axum::http::{Method, StatusCode};
use common::{admin, book, App, Client, PASSWORD, SLUG};
use serde_json::{json, Value};

const CUSTOMER: &str = "cliente@example.test";

fn requests() -> String {
    format!("/b/{SLUG}/me/privacy-requests")
}

async fn cancel(customer: &mut Client<'_>, appointment: &Value) {
    let id = appointment["id"].as_str().unwrap();
    let path = format!("/b/{SLUG}/me/appointments/{id}/cancel");
    let body = json!({ "expectedVersion": appointment["version"] });
    let key = uuid::Uuid::new_v4().to_string();
    let (status, body) = customer.idempotent(&path, &key, body).await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[tokio::test]
async fn published_terms_are_immutable_and_block_only_new_bookings() {
    let app = App::new().await;
    let mut owner = app.owner().await;
    let mut customer = app.customer(CUSTOMER).await;
    let appointment = book(&mut customer, 9).await;

    let documents = admin("legal/documents");
    let draft = json!({ "kind": "terms", "locale": "es-CR", "content": "# DEMO términos v2" });
    let (status, _) = customer.post(&documents, draft.clone()).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, created) = owner.post(&documents, draft).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["version"], 2);
    assert_eq!(created["status"], "draft");
    let public = format!("/b/{SLUG}/legal/documents?kind=terms");
    assert_eq!(customer.get(&public).await.1[0]["version"], 1);

    let one = format!("{documents}/{}", created["id"].as_str().unwrap());
    let (status, published) = owner.post(&format!("{one}/publish"), json!({})).await;
    assert_eq!(status, StatusCode::OK, "{published}");
    assert_eq!(published["contentHash"].as_str().unwrap().len(), 64);
    assert_eq!(customer.get(&public).await.1[0]["version"], 2);
    let (status, _) = owner.put(&one, json!({ "content": "rewritten" })).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (status, _) = owner.post(&format!("{one}/publish"), json!({})).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (_, list) = owner.get(&documents).await;
    let statuses: Vec<&str> = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|d| d["kind"] == "terms")
        .map(|d| d["status"].as_str().unwrap())
        .collect();
    assert_eq!(statuses, ["published", "superseded"]);

    let profile = format!("/b/{SLUG}/me/profile");
    assert_eq!(customer.get(&profile).await.1["legalCurrent"], false);
    let service = app.service("Corte de pelo").await;
    let professional = app.professional("Ana (demo)").await;
    let body = json!({ "serviceIds": [service], "professionalId": professional,
        "startAt": appointment["startAt"], "quoteFingerprint": "stale" });
    let path = format!("/b/{SLUG}/me/appointments");
    let (status, refused) = customer.idempotent(&path, &"k".repeat(36), body).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(refused["error"]["code"], "LEGAL_REQUIRED");
    // History, privacy and cancellation stay available.
    assert_eq!(customer.get(&path).await.0, StatusCode::OK);
    let (status, _) = customer
        .post(&requests(), json!({ "type": "access" }))
        .await;
    assert_eq!(status, StatusCode::CREATED);
    cancel(&mut customer, &appointment).await;

    let (status, _) = customer
        .post(
            &format!("/b/{SLUG}/me/legal/acceptances"),
            app.legal().await,
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    book(&mut customer, 11).await;
}

#[tokio::test]
async fn access_request_is_scheduled_verified_and_exported() {
    let app = App::new().await;
    let mut owner = app.owner().await;
    let mut customer = app.customer(CUSTOMER).await;
    book(&mut customer, 9).await;
    let client_id = app.client_id(CUSTOMER).await;
    let note = admin(&format!("clients/{client_id}/notes"));
    let (status, _) = owner
        .post(&note, json!({ "body": "Prefiere la mañana" }))
        .await;
    assert_eq!(status, StatusCode::CREATED);

    let (status, _) = customer.post(&requests(), json!({ "type": "other" })).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, request) = customer
        .post(
            &requests(),
            json!({ "type": "access", "details": "Mis datos" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{request}");
    assert_eq!(request["status"], "received");
    let (status, mine) = customer.get(&requests()).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(mine["items"][0]["id"], request["id"]);
    assert!(mine["items"][0]["dueAt"].as_str() > mine["items"][0]["receivedAt"].as_str());

    let queue = admin("privacy-requests");
    assert_eq!(customer.get(&queue).await.0, StatusCode::NOT_FOUND);
    let (_, listed) = owner.get(&queue).await;
    assert_eq!(listed["items"][0]["clientName"], "Ana María Pérez Solano");
    let one = format!("{queue}/{}", request["id"].as_str().unwrap());
    let export = format!("{one}/export");
    // No identity check yet.
    assert_eq!(owner.get(&export).await.0, StatusCode::CONFLICT);
    let review = json!({ "status": "in_review", "identityMethod": "verified_account" });
    let (status, _) = owner.request(Method::PATCH, &one, review).await;
    assert_eq!(status, StatusCode::OK);
    let (status, data) = owner.get(&export).await;
    assert_eq!(status, StatusCode::OK, "{data}");
    assert_eq!(data["profile"]["email"], CUSTOMER);
    assert_eq!(data["account"]["email"], CUSTOMER);
    assert_eq!(data["appointments"].as_array().unwrap().len(), 1);
    assert!(data["legalAcceptances"].as_array().unwrap().len() >= 3);
    assert!(data.get("staffNotes").is_none());
    let (_, with_notes) = owner.get(&format!("{export}?includeNotes=true")).await;
    assert_eq!(with_notes["staffNotes"][0]["body"], "Prefiere la mañana");
    let (status, done) = owner
        .request(Method::PATCH, &one, json!({ "status": "fulfilled" }))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(done["resolvedAt"].is_string());
    let (status, _) = owner
        .request(
            Method::PATCH,
            &one,
            json!({ "status": "rejected", "note": "x" }),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
}

/// Creates a deletion request and takes it to `in_review`; returns its admin path.
async fn deletion(owner: &mut Client<'_>, customer: &mut Client<'_>) -> String {
    let (status, request) = customer
        .post(&requests(), json!({ "type": "deletion" }))
        .await;
    assert_eq!(status, StatusCode::CREATED);
    let one = admin(&format!(
        "privacy-requests/{}",
        request["id"].as_str().unwrap()
    ));
    let review = json!({ "status": "in_review", "identityMethod": "in_person" });
    assert_eq!(
        owner.request(Method::PATCH, &one, review).await.0,
        StatusCode::OK
    );
    one
}

#[tokio::test]
async fn anonymization_keeps_history_and_closes_the_unused_account() {
    let app = App::new().await;
    let mut owner = app.owner().await;
    let mut customer = app.customer(CUSTOMER).await;
    let appointment = book(&mut customer, 9).await;
    let one = deletion(&mut owner, &mut customer).await;
    let anonymize = format!("{one}/anonymize");
    let (status, body) = owner.post(&anonymize, json!({})).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["appointmentIds"][0], appointment["id"]);
    cancel(&mut customer, &appointment).await;
    let (status, done) = owner.post(&anonymize, json!({})).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    assert_eq!(done["status"], "fulfilled");

    assert_eq!(app.count("SELECT count(*) FROM appointments").await, 1);
    assert_eq!(app.count("SELECT count(*) FROM appointment_items").await, 1);
    assert_eq!(
        app.count(
            "SELECT count(*) FROM clients WHERE status = 'anonymized' AND email IS NULL
                 AND given_names IS NULL AND address_line IS NULL
                 AND whatsapp_phone_e164 IS NULL AND linked_user_id IS NULL"
        )
        .await,
        1
    );
    assert_eq!(
        app.count(
            "SELECT count(*) FROM users WHERE anonymized_at IS NOT NULL
                 AND email LIKE '%@anonymized.invalid'"
        )
        .await,
        1
    );
    assert_eq!(
        app.count(
            "SELECT count(*) FROM notification_jobs WHERE recipient = 'cliente@example.test'"
        )
        .await,
        0
    );
    let client: uuid::Uuid = sqlx::query_scalar("SELECT client_id FROM appointments")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    let notes = admin(&format!("clients/{client}/notes"));
    let (status, _) = owner.post(&notes, json!({ "body": "x" })).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(customer.get("/auth/me").await.0, StatusCode::UNAUTHORIZED);
    let mut again = app.client();
    again.preauth().await;
    let reply = again.try_login(CUSTOMER, PASSWORD).await;
    assert_eq!(reply.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn anonymization_never_crosses_businesses() {
    let app = App::new().await;
    let mut owner = app.owner().await;
    let mut customer = app.customer(CUSTOMER).await;
    app.exec(
        "INSERT INTO businesses (slug, display_name) VALUES ('other-salon', 'Otro');
         INSERT INTO clients (business_id, linked_user_id, given_names, email, normalized_email,
                              origin)
         SELECT b.id, u.id, 'Ana', u.email, u.email_normalized, 'staff'
         FROM businesses b, users u
         WHERE b.slug = 'other-salon' AND u.email_normalized = 'cliente@example.test';",
    )
    .await;
    let one = deletion(&mut owner, &mut customer).await;
    let (status, _) = owner.post(&format!("{one}/anonymize"), json!({})).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        app.count(
            "SELECT count(*) FROM clients c JOIN businesses b ON b.id = c.business_id
             WHERE b.slug = 'other-salon' AND c.email = 'cliente@example.test'
                 AND c.status = 'active'"
        )
        .await,
        1
    );
    // The account is still in use elsewhere.
    assert_eq!(customer.get("/auth/me").await.0, StatusCode::OK);
    // The other business's owner queue is not reachable from here.
    let foreign = "/b/other-salon/admin/privacy-requests";
    assert_eq!(owner.get(foreign).await.0, StatusCode::NOT_FOUND);
}
