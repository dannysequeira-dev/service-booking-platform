//! S3: CRM scopes and notes (A12), custom roles (A13), dashboard, settings,
//! notification retry and audit (A26).

mod common;

use axum::http::{Method, StatusCode};
use common::{admin, App, Client, PASSWORD, SLUG};
use serde_json::{json, Value};

const STAFF: &str = "staff@example.test";
const CUSTOMER: &str = "carla@example.test";

async fn member<'a>(app: &'a App, owner: &mut Client<'_>, email: &str, role: &str) -> Client<'a> {
    let role: uuid::Uuid = app.id("roles", "name", role).await;
    let body = json!({ "email": email, "roleIds": [role] });
    let (status, _) = owner.post(&admin("invitations"), body).await;
    assert_eq!(status, StatusCode::CREATED);
    let token = app.token(email, "accept-invite").await;
    let mut client = app.client();
    client.preauth().await;
    let body = json!({ "token": token, "givenNames": "Sara", "familyNames": "Mora",
                       "password": PASSWORD });
    let (status, _) = client.post("/auth/accept-invite", body).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    client.login(email, PASSWORD).await;
    client
}

async fn membership(app: &App, email: &str) -> uuid::Uuid {
    sqlx::query_scalar(
        "SELECT m.id FROM memberships m JOIN users u ON u.id = m.user_id
         WHERE u.email_normalized = $1",
    )
    .bind(email)
    .fetch_one(&app.pool)
    .await
    .unwrap()
}

/// A confirmed appointment tomorrow-ish, inserted directly to stay clock independent.
async fn book(app: &App, client: uuid::Uuid, professional: uuid::Uuid, day: i32) {
    sqlx::query(
        "WITH a AS (INSERT INTO appointments (business_id, client_id, professional_id, start_at, end_at,
             blocked_start_at, blocked_end_at, total_service_minutes, timezone, professional_name)
         SELECT c.business_id, c.id, $2, t, t + interval '60 minutes', t,
                t + interval '90 minutes', 60, 'America/Costa_Rica', 'Profesional'
         FROM clients c, LATERAL (SELECT date_trunc('hour', now()) + make_interval(days => $3) AS t) x
         WHERE c.id = $1
         RETURNING id, business_id, total_service_minutes)
         INSERT INTO appointment_items (business_id, appointment_id, service_id, position,
             service_name_snapshot, duration_minutes_snapshot, service_version,
             professional_service_version)
         SELECT a.business_id, a.id, s.id, 1, s.name, a.total_service_minutes, 1, 1
         FROM a CROSS JOIN LATERAL
              (SELECT id, name FROM services WHERE business_id = a.business_id LIMIT 1) s
         RETURNING appointment_id",
    )
    .bind(client)
    .bind(professional)
    .bind(day)
    .execute(&app.pool)
    .await
    .unwrap();
}

async fn create_client(owner: &mut Client<'_>, body: Value) -> Value {
    let (status, created) = owner.post(&admin("clients"), body).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    created
}

#[tokio::test]
async fn crm_keeps_addresses_and_unassigned_clients_private() {
    let app = App::new().await;
    let mut owner = app.owner().await;
    app.customer(CUSTOMER).await;
    let linked = app.client_id(CUSTOMER).await;

    // Offline records may be incomplete and are never linked by email.
    let offline = create_client(&mut owner, json!({ "givenNames": "Berta" })).await;
    assert_eq!(offline["profileComplete"], false);
    let twin = create_client(
        &mut owner,
        json!({ "givenNames": "Carla", "email": CUSTOMER,
                "address": { "countryCode": "CR", "line": "Casa roja" } }),
    )
    .await;
    assert_eq!(twin["linked"], false);
    assert_eq!(app.count("SELECT count(*) FROM clients").await, 3);

    let (status, list) = owner.get(&admin("clients?q=carla")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list["items"].as_array().unwrap().len(), 2);
    assert!(!list.to_string().contains("Casa roja"));
    assert_eq!(
        owner.get(&admin("clients?q=%25")).await.1["items"],
        json!([])
    );

    // A linked account keeps its email; staff edits still work.
    let path = admin(&format!("clients/{linked}"));
    let (status, _) = owner
        .request(Method::PATCH, &path, json!({ "email": "x@example.test" }))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, _) = owner
        .request(Method::PATCH, &path, json!({ "whatsappPhone": "" }))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (_, detail) = owner.get(&path).await;
    assert_eq!(detail["address"]["countryCode"], "CR");

    let mut staff = member(&app, &mut owner, STAFF, "Profesional").await;
    assert_eq!(staff.get(&admin("clients")).await.1["items"], json!([]));
    assert_eq!(staff.get(&path).await.0, StatusCode::NOT_FOUND);
    let professional = app.professional("Ana (demo)").await;
    let link = json!({ "membershipId": membership(&app, STAFF).await });
    let (status, _) = owner
        .request(
            Method::PATCH,
            &admin(&format!("professionals/{professional}")),
            link,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    book(&app, linked, professional, 2).await;
    book(&app, linked, app.professional("Leo (demo)").await, 3).await;

    let (status, seen) = staff.get(&path).await;
    assert_eq!(status, StatusCode::OK);
    assert!(seen.get("address").is_none());
    assert_eq!(
        staff.get(&admin("clients")).await.1["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let history = staff.get(&format!("{path}/appointments")).await.1;
    assert_eq!(history["items"].as_array().unwrap().len(), 1);
    let history = owner.get(&format!("{path}/appointments")).await.1;
    assert_eq!(history["items"].as_array().unwrap().len(), 2);
    for (status, _) in [
        staff
            .post(&admin("clients"), json!({ "givenNames": "Z" }))
            .await,
        staff
            .request(Method::PATCH, &path, json!({ "givenNames": "Z" }))
            .await,
        staff.post(&format!("{path}/archive"), json!({})).await,
    ] {
        assert_eq!(status, StatusCode::FORBIDDEN);
    }
    // Unlinking with an explicit null removes the assigned view.
    let (status, _) = owner
        .request(
            Method::PATCH,
            &admin(&format!("professionals/{professional}")),
            json!({ "membershipId": null }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(staff.get(&path).await.0, StatusCode::NOT_FOUND);

    let (status, error) = owner.post(&format!("{path}/archive"), json!({})).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(error["error"]["code"], "SCHEDULE_CONFLICT");
    let other = admin(&format!(
        "clients/{}/archive",
        offline["id"].as_str().unwrap()
    ));
    assert_eq!(
        owner.post(&other, json!({})).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        owner.get(&admin("clients?q=Berta")).await.1["items"],
        json!([])
    );

    // Another business's client is invisible.
    app.exec(
        "INSERT INTO businesses (slug, display_name) VALUES ('other-salon', 'Otro');
         INSERT INTO clients (business_id, given_names, origin)
         SELECT id, 'Ajena', 'staff' FROM businesses WHERE slug = 'other-salon'",
    )
    .await;
    let foreign = app.id("clients", "given_names", "Ajena").await;
    assert_eq!(
        owner.get(&admin(&format!("clients/{foreign}"))).await.0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn notes_are_scoped_and_never_audited_with_their_text() {
    let app = App::new().await;
    let mut owner = app.owner().await;
    let client = create_client(&mut owner, json!({ "givenNames": "Berta" })).await;
    let id = client["id"].as_str().unwrap();
    let notes = admin(&format!("clients/{id}/notes"));
    let (status, note) = owner
        .post(
            &notes,
            json!({ "body": "Prefiere la tarde\nconfidencial-x" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    let note_path = format!("{notes}/{}", note["id"].as_str().unwrap());

    let mut staff = member(&app, &mut owner, STAFF, "Profesional").await;
    assert_eq!(staff.get(&notes).await.0, StatusCode::FORBIDDEN);
    let role = app.id("roles", "name", "Profesional").await;
    let grant = json!({ "permissions": ["clients.read.assigned",
        "clients.notes.read.assigned", "clients.notes.write.assigned"] });
    let (status, _) = owner
        .request(Method::PATCH, &admin(&format!("roles/{role}")), grant)
        .await;
    assert_eq!(status, StatusCode::OK);
    // Granted, but not assigned to this client.
    assert_eq!(staff.get(&notes).await.0, StatusCode::NOT_FOUND);
    let professional = app.professional("Ana (demo)").await;
    let link = json!({ "membershipId": membership(&app, STAFF).await });
    owner
        .request(
            Method::PATCH,
            &admin(&format!("professionals/{professional}")),
            link,
        )
        .await;
    book(&app, id.parse().unwrap(), professional, 2).await;
    let (status, list) = staff.get(&notes).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list["items"].as_array().unwrap().len(), 1);
    // Someone else's note cannot be changed by an assigned-scope writer.
    let (status, _) = staff
        .request(Method::PATCH, &note_path, json!({ "body": "cambiada" }))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, own) = staff.post(&notes, json!({ "body": "mía" })).await;
    assert_eq!(status, StatusCode::CREATED);
    let own_path = format!("{notes}/{}", own["id"].as_str().unwrap());
    let (status, _) = staff
        .request(Method::PATCH, &own_path, json!({ "body": "mía, editada" }))
        .await;
    assert_eq!(status, StatusCode::OK);
    let reply = owner
        .send(Method::DELETE, &note_path, None, Some(common::ORIGIN))
        .await;
    assert_eq!(reply.status, StatusCode::NO_CONTENT);
    assert_eq!(
        app.count("SELECT count(*) FROM client_notes WHERE body LIKE '%confidencial-x%'")
            .await,
        0
    );
    assert_eq!(
        app.count("SELECT count(*) FROM audit_events WHERE metadata::text LIKE '%confidencial%' OR metadata::text LIKE '%editada%'")
            .await,
        0
    );
    // Customers have no route to notes.
    let mut customer = app.customer(CUSTOMER).await;
    assert_eq!(customer.get(&notes).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn staff_whatsapp_consent_needs_evidence_and_the_shown_number() {
    let app = App::new().await;
    let mut owner = app.owner().await;
    let client = create_client(
        &mut owner,
        json!({ "givenNames": "Berta", "whatsappPhone": "+50670000001" }),
    )
    .await;
    let id = client["id"].as_str().unwrap();
    let path = admin(&format!("clients/{id}/preferences/whatsapp"));
    let notice = app.document("whatsapp_notice").await;
    let (status, _) = owner.put(&path, json!({ "granted": true })).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let grant = json!({ "granted": true, "noticeDocumentId": notice,
        "phone": "+50670000001", "evidenceMethod": "in_person" });
    assert_eq!(owner.put(&path, grant).await.0, StatusCode::NO_CONTENT);
    let detail = admin(&format!("clients/{id}"));
    assert_eq!(owner.get(&detail).await.1["whatsappConsent"], true);
    let (status, changed) = owner
        .request(
            Method::PATCH,
            &detail,
            json!({ "whatsappPhone": "+50670000002" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(changed["whatsappConsent"], false);
    let (status, _) = owner.put(&path, json!({ "granted": false })).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(
        app.count("SELECT count(*) FROM consent_events WHERE granted AND evidence->>'method' = 'in_person' AND user_id IS NULL AND actor_user_id IS NOT NULL")
            .await,
        1
    );
}

#[tokio::test]
async fn custom_roles_are_owner_only_and_apply_to_live_sessions() {
    let app = App::new().await;
    let mut owner = app.owner().await;
    let mut staff = member(&app, &mut owner, STAFF, "Profesional").await;
    let roles = admin("roles");
    let body = json!({ "name": "Auditoría", "permissions": ["audit.read"] });
    assert_eq!(
        staff.post(&roles, body.clone()).await.0,
        StatusCode::FORBIDDEN
    );
    let reserved = json!({ "name": "Mala", "permissions": ["team.manage"] });
    assert_eq!(
        owner.post(&roles, reserved).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let (status, role) = owner.post(&roles, body.clone()).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(
        owner.post(&roles, body).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let role_path = format!("{roles}/{}", role["id"].as_str().unwrap());

    assert_eq!(staff.get(&admin("audit")).await.0, StatusCode::FORBIDDEN);
    let member_id = membership(&app, STAFF).await;
    let assign = admin(&format!("members/{member_id}/roles"));
    let (status, _) = owner.put(&assign, json!({ "roleIds": [role["id"]] })).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, audit) = staff.get(&admin("audit?limit=2")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(audit["items"].as_array().unwrap().len(), 2);
    assert_eq!(audit["items"][0]["action"], "member.roles_changed");
    let cursor = audit["nextCursor"].as_str().unwrap();
    let next = staff
        .get(&admin(&format!("audit?limit=2&cursor={cursor}")))
        .await
        .1;
    assert_ne!(next["items"][0]["id"], audit["items"][0]["id"]);

    // Assigned roles cannot be deleted; removing the grant takes effect at once.
    let delete = |path: &str| (Method::DELETE, path.to_owned());
    let (method, path) = delete(&role_path);
    let reply = owner.send(method, &path, None, Some(common::ORIGIN)).await;
    assert_eq!(reply.status, StatusCode::CONFLICT);
    let (status, _) = owner
        .request(Method::PATCH, &role_path, json!({ "permissions": [] }))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(staff.get(&admin("audit")).await.0, StatusCode::FORBIDDEN);
    owner.put(&assign, json!({ "roleIds": [] })).await;
    let (method, path) = delete(&role_path);
    let reply = owner.send(method, &path, None, Some(common::ORIGIN)).await;
    assert_eq!(reply.status, StatusCode::NO_CONTENT);
    // A role named only by spent invitations can go too.
    let spent = app.id("roles", "name", "Profesional").await;
    let (method, path) = delete(&format!("{roles}/{spent}"));
    let reply = owner.send(method, &path, None, Some(common::ORIGIN)).await;
    assert_eq!(reply.status, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn settings_and_dashboard_follow_permissions_and_versions() {
    let app = App::new().await;
    let mut owner = app.owner().await;
    let settings = admin("settings");
    let (status, current) = owner.get(&settings).await;
    assert_eq!(status, StatusCode::OK);
    let version = current["version"].as_i64().unwrap();
    let update = json!({ "version": version, "displayName": "Salón Uno",
        "legalName": "Uno S.A.", "leadMinutes": 120, "reminderEnabled": false });
    let (status, saved) = owner
        .request(Method::PATCH, &settings, update.clone())
        .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["version"], version + 1);
    assert_eq!(saved["leadMinutes"], 120);
    assert_eq!(saved["reminderEnabled"], false);
    let (status, error) = owner.request(Method::PATCH, &settings, update).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(error["error"]["code"], "VERSION_CONFLICT");
    for bad in [
        json!({ "version": version + 1, "timezone": "Mars/Base" }),
        json!({ "version": version + 1, "slotStepMinutes": 1 }),
        json!({ "version": version + 1, "slug": "nuevo" }),
    ] {
        let (status, _) = owner.request(Method::PATCH, &settings, bad).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    }

    let client = create_client(&mut owner, json!({ "givenNames": "Berta" })).await;
    let client = client["id"].as_str().unwrap().parse().unwrap();
    let ana = app.professional("Ana (demo)").await;
    book(&app, client, ana, 2).await;
    book(&app, client, app.professional("Leo (demo)").await, 3).await;
    let timezone = json!({ "version": version + 1, "timezone": "America/Panama" });
    let (status, error) = owner
        .request(Method::PATCH, &settings, timezone.clone())
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(
        error["error"]["appointmentIds"].as_array().unwrap().len(),
        2
    );

    let (status, all) = owner.get(&admin("dashboard")).await;
    assert_eq!(status, StatusCode::OK, "{all}");
    assert_eq!(all["appointments"]["confirmed"], 2);
    assert_eq!(all["appointments"]["bookedMinutes"], 120);
    assert_eq!(all["activeClients"], 1);
    let mut staff = member(&app, &mut owner, STAFF, "Profesional").await;
    let link = json!({ "membershipId": membership(&app, STAFF).await });
    owner
        .request(Method::PATCH, &admin(&format!("professionals/{ana}")), link)
        .await;
    let (_, own) = staff.get(&admin("dashboard")).await;
    assert_eq!(own["appointments"]["confirmed"], 1);
    assert!(own.get("activeClients").is_none());
    assert!(own.get("failedNotifications").is_none());
    assert_eq!(staff.get(&settings).await.0, StatusCode::FORBIDDEN);
    let (status, _) = staff.request(Method::PATCH, &settings, timezone).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = owner
        .get(&admin("dashboard?from=2026-01-01&to=2027-01-01"))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn only_definite_failures_can_be_retried() {
    let app = App::new().await;
    let mut owner = app.owner().await;
    app.exec(
        "INSERT INTO notification_jobs (business_id, event_type, channel, recipient, dedupe_key,
             state, attempts, max_attempts)
         SELECT b.id, v.event, 'email', 'x@example.test', v.key, v.state, 3, 3
         FROM businesses b, (VALUES ('appointment.confirmed', 'k-failed', 'failed'),
                                    ('appointment.confirmed', 'k-unknown', 'unknown'),
                                    ('identity.staff_invite', 'k-invite', 'failed'))
              AS v(event, key, state)
         WHERE b.slug = 'demo-salon'",
    )
    .await;
    let (status, list) = owner.get(&admin("notifications?status=failed")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list["items"].as_array().unwrap().len(), 2);
    assert!(!list.to_string().contains("x@example.test"));
    for (key, expected) in [
        ("k-unknown", StatusCode::CONFLICT),
        ("k-invite", StatusCode::CONFLICT),
        ("k-failed", StatusCode::ACCEPTED),
    ] {
        let id = app.id("notification_jobs", "dedupe_key", key).await;
        let path = admin(&format!("notifications/{id}/retry"));
        assert_eq!(owner.post(&path, json!({})).await.0, expected, "{key}");
    }
    assert_eq!(
        app.count("SELECT count(*) FROM notification_jobs WHERE state = 'queued' AND dedupe_key = 'k-failed' AND max_attempts > attempts")
            .await,
        1
    );
    let mut staff = member(&app, &mut owner, STAFF, "Profesional").await;
    assert_eq!(
        staff.get(&admin("notifications")).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        staff.get(&format!("/b/{SLUG}/admin/audit")).await.0,
        StatusCode::FORBIDDEN
    );
}
