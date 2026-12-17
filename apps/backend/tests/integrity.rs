//! Regressions of the data-integrity review: locking against client archiving,
//! database backstops, staff booking of unpublished professionals and the booking
//! races and time edges.

mod common;

use axum::http::{Method, StatusCode};
use booking_api::modules::scheduling::engine::OCCUPIED_SQL;
use chrono::{DateTime, Datelike, Duration, NaiveDate, TimeZone, Utc, Weekday};
use chrono_tz::{America::Costa_Rica, Tz};
use common::{admin, App, Client, PASSWORD, SLUG};
use serde_json::{json, Value};
use uuid::Uuid;

const CUSTOMER: &str = "cliente@example.test";
const ANA: &str = "Ana (demo)";
const LEO: &str = "Leo (demo)";
const CUT: &str = "Corte de pelo";
const NAILS: &str = "Uñas";

fn monday() -> NaiveDate {
    let mut date = Utc::now().with_timezone(&Costa_Rica).date_naive() + Duration::days(7);
    while date.weekday() != Weekday::Mon {
        date += Duration::days(1);
    }
    date
}

fn local(zone: Tz, date: NaiveDate, hour: u32, minute: u32) -> DateTime<Utc> {
    zone.from_local_datetime(&date.and_hms_opt(hour, minute, 0).expect("time"))
        .earliest()
        .expect("local time")
        .with_timezone(&Utc)
}

fn at(date: NaiveDate, hour: u32, minute: u32) -> DateTime<Utc> {
    local(Costa_Rica, date, hour, minute)
}

fn key() -> String {
    Uuid::new_v4().to_string()
}

fn query(ids: &[Uuid], professional: Uuid, date: NaiveDate) -> String {
    let ids: Vec<String> = ids.iter().map(Uuid::to_string).collect();
    format!(
        "serviceIds={}&professionalId={professional}&fromLocalDate={date}&toLocalDate={date}",
        ids.join(",")
    )
}

async fn quote(
    client: &mut Client<'_>,
    ids: &[Uuid],
    professional: Uuid,
    date: NaiveDate,
) -> Value {
    let path = format!(
        "/b/{SLUG}/public/availability?{}",
        query(ids, professional, date)
    );
    let (status, body) = client.get(&path).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["quoteFingerprint"].clone()
}

fn booking(ids: &[Uuid], professional: Uuid, start: DateTime<Utc>, quote: &Value) -> Value {
    json!({ "serviceIds": ids, "professionalId": professional, "startAt": start,
            "quoteFingerprint": quote })
}

fn moving(professional: Uuid, start: DateTime<Utc>, quote: &Value, version: i64) -> Value {
    json!({ "professionalId": professional, "startAt": start, "quoteFingerprint": quote,
            "expectedVersion": version })
}

fn mine(path: &str) -> String {
    format!("/b/{SLUG}/me/appointments{path}")
}

async fn booked(
    client: &mut Client<'_>,
    ids: &[Uuid],
    professional: Uuid,
    date: NaiveDate,
    start: DateTime<Utc>,
) -> Value {
    let fingerprint = quote(client, ids, professional, date).await;
    let body = booking(ids, professional, start, &fingerprint);
    let (status, body) = client.idempotent(&mine(""), &key(), body).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    body
}

/// Every header total equals the sum of its items.
async fn assert_sums(app: &App) {
    let wrong = app
        .count(
            "SELECT count(*) FROM appointments a WHERE a.total_service_minutes IS DISTINCT FROM
                 (SELECT sum(duration_minutes_snapshot) FROM appointment_items i
                  WHERE i.appointment_id = a.id)",
        )
        .await;
    assert_eq!(wrong, 0);
}

/// Waits until `count` backends of this test database are blocked on a lock.
async fn blocked(app: &App, count: i64) {
    for _ in 0..500 {
        let waiting = app
            .count(
                "SELECT count(*) FROM pg_stat_activity
                 WHERE datname = current_database() AND wait_event_type = 'Lock'",
            )
            .await;
        if waiting >= count {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    panic!("no backend waiting");
}

async fn offline_client(owner: &mut Client<'_>) -> Uuid {
    let (status, body) = owner
        .post(&admin("clients"), json!({ "givenNames": "Marta" }))
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    body["client"]["id"]
        .as_str()
        .or_else(|| body["id"].as_str())
        .expect("client id")
        .parse()
        .expect("uuid")
}

#[tokio::test]
async fn archiving_first_refuses_the_booking_that_was_waiting() {
    let app = App::new().await;
    let mut owner = app.owner().await;
    let client = offline_client(&mut owner).await;
    let ana = app.professional(ANA).await;
    let ids = vec![app.service(CUT).await];
    let date = monday();
    let fingerprint = quote(&mut owner, &ids, ana, date).await;
    let mut body = booking(&ids, ana, at(date, 9, 0), &fingerprint);
    body["clientId"] = json!(client);

    let mut archive = app.pool.begin().await.unwrap();
    sqlx::query("UPDATE clients SET status = 'archived' WHERE id = $1")
        .bind(client)
        .execute(&mut *archive)
        .await
        .unwrap();
    let (path, idempotency) = (admin("appointments"), key());
    let (reply, ()) = tokio::join!(owner.idempotent(&path, &idempotency, body), async {
        blocked(&app, 1).await;
        archive.commit().await.unwrap();
    });
    assert_eq!(reply.0, StatusCode::UNPROCESSABLE_ENTITY, "{}", reply.1);
    assert_eq!(app.count("SELECT count(*) FROM appointments").await, 0);
}

#[tokio::test]
async fn booking_first_makes_the_waiting_archive_see_it() {
    let app = App::new().await;
    let mut owner = app.owner().await;
    let client = offline_client(&mut owner).await;
    let ana = app.professional(ANA).await;
    let ids = vec![app.service(CUT).await];
    let date = monday();
    let fingerprint = quote(&mut owner, &ids, ana, date).await;
    let mut body = booking(&ids, ana, at(date, 9, 0), &fingerprint);
    body["clientId"] = json!(client);

    // Holds the booking at its last step, after it locked the client.
    let mut gate = app.pool.begin().await.unwrap();
    sqlx::query("LOCK TABLE notification_jobs IN EXCLUSIVE MODE")
        .execute(&mut *gate)
        .await
        .unwrap();
    let mut second = owner.clone();
    let (path, idempotency) = (admin("appointments"), key());
    let archive = admin(&format!("clients/{client}/archive"));
    let (created, archived, ()) = tokio::join!(
        owner.idempotent(&path, &idempotency, body),
        async {
            blocked(&app, 1).await;
            second.post(&archive, json!({})).await
        },
        async {
            blocked(&app, 2).await;
            gate.commit().await.unwrap();
        }
    );
    assert_eq!(created.0, StatusCode::CREATED, "{}", created.1);
    assert_eq!(archived.0, StatusCode::CONFLICT, "{}", archived.1);

    // A still confirmed visit of an archived client cannot be moved.
    app.exec("UPDATE clients SET status = 'archived'").await;
    let id = created.1["id"].as_str().unwrap();
    let later = moving(ana, at(date, 11, 0), &fingerprint, 1);
    let path = admin(&format!("appointments/{id}/reschedule"));
    let (status, body) = owner.idempotent(&path, &key(), later).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
}

async fn refused(app: &App, sql: &str, name: &str) {
    let error = sqlx::raw_sql(sql).execute(&app.pool).await.expect_err(sql);
    let constraint = error.as_database_error().and_then(|e| e.constraint());
    assert_eq!(constraint, Some(name), "{sql}: {error}");
}

#[tokio::test]
async fn the_database_keeps_items_total_and_client_consistent() {
    let app = App::new().await;
    let mut client = app.customer(CUSTOMER).await;
    let ids = vec![app.service(CUT).await, app.service(NAILS).await];
    let ana = app.professional(ANA).await;
    let date = monday();
    let saved = booked(&mut client, &ids, ana, date, at(date, 9, 0)).await;

    // Deferred to commit, so each statement alone is rejected there.
    for sql in [
        "INSERT INTO appointments (business_id, client_id, professional_id, start_at, end_at,
             blocked_start_at, blocked_end_at, total_service_minutes, timezone, professional_name)
         SELECT business_id, client_id, professional_id, t, t + interval '1 hour', t,
                t + interval '90 minutes', 60, timezone, professional_name
         FROM appointments, LATERAL (SELECT start_at + interval '3 days' AS t) x",
        "UPDATE appointment_items SET duration_minutes_snapshot = duration_minutes_snapshot + 1",
        "DELETE FROM appointment_items WHERE position = 2",
        "DELETE FROM appointment_items",
    ] {
        refused(&app, sql, "appointments_items_total").await;
    }
    refused(
        &app,
        "WITH other AS (INSERT INTO clients (business_id, given_names, origin)
             SELECT id, 'Otra', 'staff' FROM businesses RETURNING id)
         UPDATE appointments SET client_id = other.id FROM other",
        "appointments_client_immutable",
    )
    .await;

    let id = saved["id"].as_str().unwrap();
    let cancel = mine(&format!("/{id}/cancel"));
    let (status, body) = client
        .idempotent(&cancel, &key(), json!({ "expectedVersion": 1 }))
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    for sql in [
        "UPDATE appointment_items SET service_name_snapshot = 'Otro'",
        "DELETE FROM appointment_items",
    ] {
        refused(&app, sql, "appointment_items_immutable").await;
    }
}

#[tokio::test]
async fn occupied_ranges_are_served_by_the_exclusion_index() {
    let app = App::new().await;
    let mut tx = app.pool.begin().await.unwrap();
    sqlx::query("SET LOCAL enable_seqscan = off")
        .execute(&mut *tx)
        .await
        .unwrap();
    let explain = format!("EXPLAIN {OCCUPIED_SQL}");
    let plan: Vec<String> = sqlx::query_scalar(&explain)
        .bind(Uuid::nil())
        .bind(Uuid::nil())
        .bind(Utc::now())
        .bind(Utc::now() + Duration::days(1))
        .bind(None::<Uuid>)
        .fetch_all(&mut *tx)
        .await
        .unwrap();
    let plan = plan.join("\n");
    assert!(plan.contains("no_occupied_overlap"), "{plan}");
    assert!(plan.contains("&&"), "{plan}");
}

#[tokio::test]
async fn staff_book_unpublished_professionals_and_customers_cannot() {
    let app = App::new().await;
    let mut owner = app.owner().await;
    let mut customer = app.customer(CUSTOMER).await;
    let client = app.client_id(CUSTOMER).await;
    let ana = app.professional(ANA).await;
    let ids = vec![app.service(CUT).await];
    let date = monday();
    let fingerprint = quote(&mut customer, &ids, ana, date).await;
    app.exec("UPDATE professionals SET public_profile_published = false")
        .await;

    let public = format!("/b/{SLUG}/public/availability?{}", query(&ids, ana, date));
    assert_eq!(customer.get(&public).await.0, StatusCode::NOT_FOUND);
    let own = booking(&ids, ana, at(date, 9, 0), &fingerprint);
    let (status, _) = customer.idempotent(&mine(""), &key(), own).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let staff = admin(&format!("availability?{}", query(&ids, ana, date)));
    assert_eq!(customer.get(&staff).await.0, StatusCode::NOT_FOUND);
    let (status, preview) = owner.get(&staff).await;
    assert_eq!(status, StatusCode::OK, "{preview}");

    let mut body = booking(&ids, ana, at(date, 9, 0), &preview["quoteFingerprint"]);
    body["clientId"] = json!(client);
    let (status, saved) = owner.idempotent(&admin("appointments"), &key(), body).await;
    assert_eq!(status, StatusCode::CREATED, "{saved}");
    let id = saved["id"].as_str().unwrap();
    let later = moving(ana, at(date, 14, 0), &preview["quoteFingerprint"], 1);
    let path = admin(&format!("appointments/{id}/reschedule"));
    let (status, body) = owner.idempotent(&path, &key(), later).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let again = moving(ana, at(date, 16, 0), &preview["quoteFingerprint"], 2);
    let path = mine(&format!("/{id}/reschedule"));
    let (status, body) = customer.idempotent(&path, &key(), again).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");

    // Inactive stays closed to everyone.
    app.exec("UPDATE professionals SET active = false").await;
    assert_eq!(owner.get(&staff).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn schedule_edits_racing_a_booking_never_strand_it() {
    let app = App::new().await;
    let mut owner = app.owner().await;
    let mut customer = app.customer(CUSTOMER).await;
    let ana = app.professional(ANA).await;
    let ids = vec![app.service(CUT).await];
    let base = format!("professionals/{ana}");
    // Round 0 closes the date with an override; round 1 empties the weekly hours.
    for round in 0..2 {
        let date = monday() + Duration::days(7 * round);
        let fingerprint = quote(&mut customer, &ids, ana, date).await;
        let (path, edit) = if round == 0 {
            let path = admin(&format!("{base}/overrides/{date}"));
            (path, json!({ "closed": true }))
        } else {
            // The first round's booking would block emptying the week by itself.
            app.exec("UPDATE appointments SET status = 'cancelled', cancelled_at = now()")
                .await;
            let version: i32 =
                sqlx::query_scalar("SELECT schedule_version FROM professionals WHERE id = $1")
                    .bind(ana)
                    .fetch_one(&app.pool)
                    .await
                    .unwrap();
            let path = admin(&format!("{base}/weekly-hours"));
            (path, json!({ "expectedVersion": version, "days": [] }))
        };
        let body = booking(&ids, ana, at(date, 9, 0), &fingerprint);
        let (bookings, idempotency) = (mine(""), key());
        let (created, edited) = tokio::join!(
            customer.idempotent(&bookings, &idempotency, body),
            owner.put(&path, edit),
        );
        match (created.0, edited.0) {
            (StatusCode::CREATED, StatusCode::CONFLICT) => {}
            (StatusCode::CONFLICT, StatusCode::NO_CONTENT) => {
                assert_eq!(created.1["error"]["code"], "SLOT_UNAVAILABLE");
            }
            other => panic!("round {round}: {other:?} {} {}", created.1, edited.1),
        }
    }
}

#[tokio::test]
async fn changing_an_assignment_duration_invalidates_the_quote() {
    let app = App::new().await;
    let mut owner = app.owner().await;
    let mut customer = app.customer(CUSTOMER).await;
    let ana = app.professional(ANA).await;
    let ids = vec![app.service(CUT).await];
    let date = monday();
    let fingerprint = quote(&mut customer, &ids, ana, date).await;
    let path = admin(&format!("professionals/{ana}/services"));
    let assignments = json!([{ "serviceId": ids[0], "durationMinutes": 50 }]);
    let (status, body) = owner.put(&path, assignments).await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    let stale = booking(&ids, ana, at(date, 9, 0), &fingerprint);
    let (status, body) = customer.idempotent(&mine(""), &key(), stale).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["error"]["code"], "QUOTE_CHANGED");
}

#[tokio::test]
async fn reschedule_over_itself_and_against_a_concurrent_cancel() {
    let app = App::new().await;
    let mut customer = app.customer(CUSTOMER).await;
    let ana = app.professional(ANA).await;
    let ids = vec![app.service(CUT).await, app.service(NAILS).await];
    let date = monday();
    let saved = booked(&mut customer, &ids, ana, date, at(date, 9, 0)).await;
    assert_sums(&app).await;
    let id = saved["id"].as_str().unwrap().to_owned();
    let fingerprint = quote(&mut customer, &ids, ana, date).await;
    let path = mine(&format!("/{id}/reschedule"));

    // The new interval overlaps the old one of the same appointment.
    let shifted = moving(ana, at(date, 9, 30), &fingerprint, 1);
    let (status, moved) = customer.idempotent(&path, &key(), shifted).await;
    assert_eq!(status, StatusCode::OK, "{moved}");
    assert_sums(&app).await;

    let mut twin = customer.clone();
    let cancel = mine(&format!("/{id}/cancel"));
    let (first, second) = (key(), key());
    let (rescheduled, cancelled) = tokio::join!(
        customer.idempotent(&path, &first, moving(ana, at(date, 14, 0), &fingerprint, 2)),
        twin.idempotent(&cancel, &second, json!({ "expectedVersion": 2 })),
    );
    let mut statuses = [rescheduled.0, cancelled.0];
    statuses.sort();
    assert_eq!(statuses, [StatusCode::OK, StatusCode::CONFLICT]);
    assert_eq!(
        app.count("SELECT version::bigint FROM appointments").await,
        3
    );
    assert_eq!(
        app.count("SELECT count(*) FROM appointment_events").await,
        3
    );
}

async fn open_day(owner: &mut Client<'_>, professional: Uuid, date: NaiveDate, hours: Value) {
    let path = admin(&format!("professionals/{professional}/overrides/{date}"));
    let (status, body) = owner
        .put(&path, json!({ "closed": false, "intervals": hours }))
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
}

#[tokio::test]
async fn a_visit_may_cross_midnight_between_two_open_days() {
    let app = App::new().await;
    let mut owner = app.owner().await;
    let mut customer = app.customer(CUSTOMER).await;
    let ana = app.professional(ANA).await;
    let ids = vec![app.service(NAILS).await];
    let date = monday();
    let next = date + Duration::days(1);
    let late = json!([{ "from": "22:00", "to": "24:00" }]);
    open_day(&mut owner, ana, date, late).await;
    let early = json!([{ "from": "00:00", "to": "02:00" }]);
    open_day(&mut owner, ana, next, early).await;
    let saved = booked(&mut customer, &ids, ana, date, at(date, 23, 0)).await;
    let end: DateTime<Utc> = saved["blockedUntilAt"].as_str().unwrap().parse().unwrap();
    assert_eq!(end, at(next, 0, 30));
}

#[tokio::test]
async fn creation_across_spring_forward_and_in_the_repeated_hour() {
    let app = App::new().await;
    let mut owner = app.owner().await;
    let mut customer = app.customer(CUSTOMER).await;
    app.exec(
        "UPDATE businesses SET timezone = 'America/New_York', horizon_days = 730, lead_minutes = 0",
    )
    .await;
    let zone = chrono_tz::America::New_York;
    let ana = app.professional(ANA).await;
    let ids = vec![app.service(NAILS).await];
    let year = Utc::now().year() + 1;
    let sunday = |month, nth| {
        NaiveDate::from_weekday_of_month_opt(year, month, Weekday::Sun, nth).expect("date")
    };
    let hours = json!([{ "from": "00:00", "to": "05:00" }]);

    let spring = sunday(3, 2);
    open_day(&mut owner, ana, spring, hours.clone()).await;
    let start = local(zone, spring, 1, 30);
    let saved = booked(&mut customer, &ids, ana, spring, start).await;
    // 60 elapsed minutes later the wall clock reads 03:30.
    let end: DateTime<Utc> = saved["serviceEndAt"].as_str().unwrap().parse().unwrap();
    assert_eq!(end, local(zone, spring, 3, 30));

    let fall = sunday(11, 1);
    open_day(&mut owner, ana, fall, hours).await;
    // The second 01:30 is an hour after the first.
    let second = local(zone, fall, 1, 30) + Duration::hours(1);
    let saved = booked(&mut customer, &ids, ana, fall, second).await;
    let start: DateTime<Utc> = saved["startAt"].as_str().unwrap().parse().unwrap();
    assert_eq!(start, second);
}

#[tokio::test]
async fn own_scope_staff_cannot_hand_a_visit_to_another_professional() {
    let app = App::new().await;
    let mut owner = app.owner().await;
    let mut customer = app.customer(CUSTOMER).await;
    let (ana, leo) = (app.professional(ANA).await, app.professional(LEO).await);
    let ids = vec![app.service(CUT).await];
    let date = monday();
    let saved = booked(&mut customer, &ids, ana, date, at(date, 9, 0)).await;

    let role = app.id("roles", "name", "Profesional").await;
    let email = "staff@example.test";
    let invitation = json!({ "email": email, "roleIds": [role] });
    let (status, _) = owner.post(&admin("invitations"), invitation).await;
    assert_eq!(status, StatusCode::CREATED);
    let token = app.token(email, "accept-invite").await;
    let mut staff = app.client();
    staff.preauth().await;
    let accept = json!({ "token": token, "givenNames": "Sara", "familyNames": "Mora",
                         "password": PASSWORD });
    let (status, _) = staff.post("/auth/accept-invite", accept).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    staff.login(email, PASSWORD).await;
    sqlx::query(
        "UPDATE professionals SET membership_id = (SELECT m.id FROM memberships m
             JOIN users u ON u.id = m.user_id WHERE u.email_normalized = $2) WHERE id = $1",
    )
    .bind(ana)
    .bind(email)
    .execute(&app.pool)
    .await
    .unwrap();

    let id = saved["id"].as_str().unwrap();
    let fingerprint = quote(&mut customer, &ids, leo, date).await;
    let path = admin(&format!("appointments/{id}/reschedule"));
    let handover = moving(leo, at(date, 11, 0), &fingerprint, 1);
    let (status, body) = staff.idempotent(&path, &key(), handover).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let preview = admin(&format!("availability?{}", query(&ids, leo, date)));
    let reply = staff.send(Method::GET, &preview, None, None).await;
    assert_eq!(reply.status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn foreign_business_ids_are_not_bookable() {
    let app = App::new().await;
    let mut customer = app.customer(CUSTOMER).await;
    app.exec(
        "WITH b AS (INSERT INTO businesses (slug, display_name) VALUES ('other-salon', 'Otro')
                    RETURNING id),
              s AS (INSERT INTO services (business_id, name) SELECT id, 'Ajeno' FROM b
                    RETURNING id, business_id),
              p AS (INSERT INTO professionals (business_id, public_display_name,
                        public_profile_published, publication_authorized_at)
                    SELECT id, 'Ajena', true, now() FROM b RETURNING id, business_id)
         INSERT INTO professional_services (business_id, professional_id, service_id,
             duration_minutes)
         SELECT p.business_id, p.id, s.id, 30 FROM p, s",
    )
    .await;
    let ana = app.professional(ANA).await;
    let cut = app.service(CUT).await;
    let date = monday();
    let fingerprint = quote(&mut customer, &[cut], ana, date).await;
    let foreign_professional = app.professional("Ajena").await;
    let foreign_service = app.service("Ajeno").await;
    for (ids, professional) in [
        (vec![foreign_service], ana),
        (vec![cut, foreign_service], ana),
        (vec![cut], foreign_professional),
        (vec![foreign_service], foreign_professional),
    ] {
        let body = booking(&ids, professional, at(date, 9, 0), &fingerprint);
        let (status, reply) = customer.idempotent(&mine(""), &key(), body).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{reply}");
    }
    assert_eq!(app.count("SELECT count(*) FROM appointments").await, 0);
}
