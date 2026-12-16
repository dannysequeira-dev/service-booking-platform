//! A05: guarded bootstrap, recipient-matched invitations, protected owner, scope.

mod common;

use axum::http::{Method, StatusCode};
use booking_api::{bootstrap, config::AppEnv};
use common::{App, Client, ORIGIN, PASSWORD, SLUG};
use serde_json::{json, Value};

const OWNER: &str = "owner@example.test";
const STAFF: &str = "staff@example.test";

fn accept(token: &str) -> Value {
    json!({ "token": token, "givenNames": "Olga", "familyNames": "Rojas", "password": PASSWORD })
}

fn admin(path: &str) -> String {
    format!("/b/{SLUG}/admin/{path}")
}

async fn owner(app: &App) -> Client<'_> {
    bootstrap::bootstrap_owner(&app.pool, &app.config, OWNER, SLUG, false)
        .await
        .expect("bootstrap");
    let token = app.token(OWNER, "accept-invite").await;
    let mut client = app.client();
    client.preauth().await;
    let (status, _) = client.post("/auth/accept-invite", accept(&token)).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    client.login(OWNER, PASSWORD).await;
    client
}

async fn role(owner: &mut Client<'_>, name: &str) -> String {
    let (status, roles) = owner.get(&admin("roles")).await;
    assert_eq!(status, StatusCode::OK);
    roles
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == name)
        .and_then(|r| r["id"].as_str())
        .unwrap()
        .to_owned()
}

async fn invite(owner: &mut Client<'_>, email: &str, role_id: &str) -> Value {
    let body = json!({ "email": email, "roleIds": [role_id] });
    let (status, body) = owner.post(&admin("invitations"), body).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    body
}

#[tokio::test]
async fn bootstrap_is_guarded_and_sets_no_password() {
    let app = App::new().await;
    bootstrap::bootstrap_owner(&app.pool, &app.config, OWNER, SLUG, false)
        .await
        .unwrap();
    assert_eq!(
        app.count("SELECT count(*) FROM password_credentials").await,
        0
    );
    let first = app.token(OWNER, "accept-invite").await;
    // Same pending address: only the invitation is replaced.
    bootstrap::bootstrap_owner(&app.pool, &app.config, OWNER, SLUG, false)
        .await
        .unwrap();
    let second = app.token(OWNER, "accept-invite").await;
    let other = bootstrap::bootstrap_owner(&app.pool, &app.config, STAFF, SLUG, false).await;
    assert!(other.is_err());

    let mut client = app.client();
    client.preauth().await;
    let (status, _) = client.post("/auth/accept-invite", accept(&first)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, _) = client
        .post("/auth/accept-invite", json!({ "token": second }))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, _) = client.post("/auth/accept-invite", accept(&second)).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = client.post("/auth/accept-invite", accept(&second)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        bootstrap::bootstrap_owner(&app.pool, &app.config, OWNER, SLUG, false)
            .await
            .is_err()
    );

    client.login(OWNER, PASSWORD).await;
    let (_, me) = client.get("/auth/me").await;
    assert_eq!(me["memberships"][0]["owner"], true);
    assert_eq!(
        me["memberships"][0]["permissions"]
            .as_array()
            .unwrap()
            .len(),
        29
    );
    assert_eq!(app.count("SELECT count(*) FROM clients").await, 0);
}

#[tokio::test]
async fn invitations_match_the_recipient() {
    let app = App::new().await;
    let mut owner = owner(&app).await;
    let reception = role(&mut owner, "Recepción").await;

    // The invited address already has a verified account: it must be signed in.
    let mut staff = app.customer(STAFF).await;
    invite(&mut owner, STAFF, &reception).await;
    let token = app.token(STAFF, "accept-invite").await;
    let mut anonymous = app.client();
    anonymous.preauth().await;
    let (status, _) = anonymous.post("/auth/accept-invite", accept(&token)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let mut intruder = app.customer("intruder@example.test").await;
    let body = json!({ "token": token });
    let (status, _) = intruder.post("/auth/accept-invite", body.clone()).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = staff.post("/auth/accept-invite", body).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, me) = staff.get("/auth/me").await;
    let permissions = me["memberships"][0]["permissions"].as_array().unwrap();
    assert!(permissions.contains(&json!("appointments.read.all")));
    assert!(!permissions.contains(&json!("team.manage")));

    let again = json!({ "email": STAFF, "roleIds": [reception] });
    let (status, _) = owner.post(&admin("invitations"), again).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    // Revoked and expired invitations are dead.
    let pending = invite(&mut owner, "new@example.test", &reception).await;
    let token = app.token("new@example.test", "accept-invite").await;
    let path = admin(&format!(
        "invitations/{}/revoke",
        pending["id"].as_str().unwrap()
    ));
    assert_eq!(owner.post(&path, json!({})).await.0, StatusCode::NO_CONTENT);
    let (status, _) = anonymous.post("/auth/accept-invite", accept(&token)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    invite(&mut owner, "new@example.test", &reception).await;
    let token = app.token("new@example.test", "accept-invite").await;
    app.exec(
        "UPDATE staff_invitations SET created_at = now() - interval '80 hours',
                expires_at = now() - interval '8 hours'
         WHERE accepted_at IS NULL AND revoked_at IS NULL",
    )
    .await;
    let (status, _) = anonymous.post("/auth/accept-invite", accept(&token)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, list) = owner.get(&admin("invitations?limit=2")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list["items"].as_array().unwrap().len(), 2);
    let cursor = list["nextCursor"].as_str().unwrap();
    let (_, next) = owner
        .get(&admin(&format!("invitations?limit=2&cursor={cursor}")))
        .await;
    assert_ne!(next["items"][0]["id"], list["items"][0]["id"]);
}

#[tokio::test]
async fn owner_is_protected_and_permissions_apply_to_live_sessions() {
    let app = App::new().await;
    let mut owner = owner(&app).await;
    let reception = role(&mut owner, "Recepción").await;
    let professional = role(&mut owner, "Profesional").await;
    invite(&mut owner, STAFF, &professional).await;
    let token = app.token(STAFF, "accept-invite").await;
    let mut staff = app.client();
    staff.preauth().await;
    staff.post("/auth/accept-invite", accept(&token)).await;
    staff.login(STAFF, PASSWORD).await;

    // Professional role: no team directory, no management, nothing by default.
    for path in ["members", "roles", "invitations", "permissions"] {
        assert_eq!(
            staff.get(&admin(path)).await.0,
            StatusCode::FORBIDDEN,
            "{path}"
        );
    }
    let body = json!({ "email": "x@example.test", "roleIds": [] });
    let (status, _) = staff.post(&admin("invitations"), body).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (_, members) = owner.get(&admin("members")).await;
    let find = |is_owner: bool| {
        members["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["owner"] == is_owner)
            .and_then(|m| m["id"].as_str())
            .unwrap()
            .to_owned()
    };
    let (owner_id, staff_id) = (find(true), find(false));

    // A grant added now is visible on the existing session.
    app.exec(
        "INSERT INTO role_permissions (business_id, role_id, permission_key)
         SELECT business_id, id, 'team.read' FROM roles WHERE name = 'Profesional'",
    )
    .await;
    let (status, directory) = staff.get(&admin("members")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(directory["items"][0].get("email").is_none());
    let path = admin(&format!("members/{staff_id}/roles"));
    let (status, _) = owner
        .request(Method::PUT, &path, json!({ "roleIds": [reception] }))
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(staff.get(&admin("members")).await.0, StatusCode::FORBIDDEN);

    // Reserved permissions cannot reach a custom role, even by direct SQL.
    let reserved = sqlx::query(
        "INSERT INTO role_permissions (business_id, role_id, permission_key)
         SELECT business_id, id, 'team.manage' FROM roles WHERE name = 'Profesional'",
    )
    .execute(&app.pool)
    .await;
    assert!(reserved.is_err());

    // Nobody removes, downgrades or suspends the owner.
    let status_path = admin(&format!("members/{owner_id}/status"));
    let roles_path = admin(&format!("members/{owner_id}/roles"));
    let (status, _) = owner
        .request(
            Method::PATCH,
            &status_path,
            json!({ "status": "suspended" }),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = owner
        .request(Method::PUT, &roles_path, json!({ "roleIds": [] }))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let reply = owner
        .send(Method::DELETE, &status_path, None, Some(ORIGIN))
        .await;
    assert_eq!(reply.status, StatusCode::METHOD_NOT_ALLOWED);

    // Guessed IDs from another business are not found; nor is that business.
    app.exec(
        "INSERT INTO businesses (slug, display_name) VALUES ('other-salon', 'Otro');
         INSERT INTO users (email, email_normalized) VALUES ('o@other.test', 'o@other.test');
         INSERT INTO memberships (business_id, user_id, status)
         SELECT b.id, u.id, 'active' FROM businesses b, users u
         WHERE b.slug = 'other-salon' AND u.email_normalized = 'o@other.test';
         INSERT INTO roles (business_id, name)
         SELECT id, 'Ajeno' FROM businesses WHERE slug = 'other-salon'",
    )
    .await;
    let foreign: uuid::Uuid = sqlx::query_scalar(
        "SELECT m.id FROM memberships m JOIN businesses b ON b.id = m.business_id
         WHERE b.slug = 'other-salon'",
    )
    .fetch_one(&app.pool)
    .await
    .unwrap();
    let path = admin(&format!("members/{foreign}/status"));
    let (status, _) = owner
        .request(Method::PATCH, &path, json!({ "status": "suspended" }))
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(
        owner.get("/b/other-salon/admin/members").await.0,
        StatusCode::NOT_FOUND
    );
    let foreign_role: uuid::Uuid = sqlx::query_scalar("SELECT id FROM roles WHERE name = 'Ajeno'")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    let body = json!({ "email": "y@example.test", "roleIds": [foreign_role] });
    let (status, _) = owner.post(&admin("invitations"), body).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    // Suspension ends the session, and a new invitation cannot undo it.
    let path = admin(&format!("members/{staff_id}/status"));
    let (status, _) = owner
        .request(Method::PATCH, &path, json!({ "status": "suspended" }))
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(staff.get("/auth/me").await.0, StatusCode::UNAUTHORIZED);
    staff.login(STAFF, PASSWORD).await;
    assert_eq!(staff.get(&admin("members")).await.0, StatusCode::NOT_FOUND);
    assert!(app.count("SELECT count(*) FROM audit_events").await >= 5);
}

#[tokio::test]
async fn demo_data_is_idempotent_and_never_production() {
    let app = App::new().await;
    bootstrap::seed_demo(&app.pool, AppEnv::Test).await.unwrap();
    assert_eq!(app.count("SELECT count(*) FROM businesses").await, 1);
    assert_eq!(app.count("SELECT count(*) FROM legal_documents").await, 4);
    assert_eq!(app.count("SELECT count(*) FROM roles").await, 2);
    assert!(bootstrap::seed_demo(&app.pool, AppEnv::Production)
        .await
        .is_err());

    // Production refuses registration on demo documents, or with none at all.
    let body = app.registration("ana@example.test").await;
    let mut vars = common::variables("postgresql://unused:unused@localhost/unused");
    vars.insert("APP_ENV".into(), "production".into());
    vars.insert("EMAIL_DRIVER".into(), "smtp".into());
    vars.insert("SMTP_HOST".into(), "smtp.example.com".into());
    let production = App::with(app.pool.clone(), vars);
    for _ in 0..2 {
        let mut client = production.client();
        client.preauth().await;
        let (status, error) = client.post("/auth/register", body.clone()).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(error["error"]["code"], "LEGAL_REQUIRED");
        app.exec("UPDATE businesses SET legal_name = 'Operador', contact_email = 'o@example.test'")
            .await;
    }
    assert_eq!(app.count("SELECT count(*) FROM users").await, 0);
}
