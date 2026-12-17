//! A06-A11, A21-A23: availability, bundles, the single buffer, the appointment
//! lifecycle, concurrency, idempotency and the outbox, on real PostgreSQL.

mod common;

use axum::http::StatusCode;
use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveTime, Utc, Weekday};
use chrono_tz::America::Costa_Rica;
use common::{admin, App, Client, SLUG};
use serde_json::{json, Value};
use uuid::Uuid;

const ANA: &str = "Ana (demo)";
const LEO: &str = "Leo (demo)";
const SOLE: &str = "Sole (demo)";
const NAILS: &str = "Uñas";
const CUT: &str = "Corte de pelo";
const COLOR: &str = "Tinte";
const CUSTOMER: &str = "cliente@example.test";
const OTHER: &str = "otra@example.test";

/// A Monday at least a week ahead, so demo hours apply and the cutoff is far.
fn monday() -> NaiveDate {
    let mut date = Utc::now().with_timezone(&Costa_Rica).date_naive() + Duration::days(7);
    while date.weekday() != Weekday::Mon {
        date += Duration::days(1);
    }
    date
}

/// Costa Rica wall clock as an instant.
fn at(date: NaiveDate, time: &str) -> DateTime<Utc> {
    let time = NaiveTime::parse_from_str(time, "%H:%M").expect("time");
    date.and_time(time)
        .and_local_timezone(Costa_Rica)
        .single()
        .expect("local time")
        .with_timezone(&Utc)
}

fn instant(value: &Value) -> DateTime<Utc> {
    value.as_str().expect("instant").parse().expect("RFC 3339")
}

async fn services(app: &App, names: &[&str]) -> Vec<Uuid> {
    let mut ids = Vec::new();
    for name in names {
        ids.push(app.service(name).await);
    }
    ids
}

fn availability_path(ids: &[Uuid], professional: Uuid, date: NaiveDate) -> String {
    let ids: Vec<String> = ids.iter().map(Uuid::to_string).collect();
    format!(
        "/b/{SLUG}/public/availability?serviceIds={}&professionalId={professional}\
         &fromLocalDate={date}&toLocalDate={date}",
        ids.join(",")
    )
}

async fn availability(
    client: &mut Client<'_>,
    ids: &[Uuid],
    professional: Uuid,
    date: NaiveDate,
) -> Value {
    let (status, body) = client
        .get(&availability_path(ids, professional, date))
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body
}

fn starts(availability: &Value) -> Vec<DateTime<Utc>> {
    availability["slots"]
        .as_array()
        .expect("slots")
        .iter()
        .map(|s| instant(&s["startAt"]))
        .collect()
}

async fn quote(
    client: &mut Client<'_>,
    ids: &[Uuid],
    professional: Uuid,
    date: NaiveDate,
) -> String {
    availability(client, ids, professional, date).await["quoteFingerprint"]
        .as_str()
        .expect("quote")
        .to_owned()
}

fn mine(path: &str) -> String {
    format!("/b/{SLUG}/me/appointments{path}")
}

fn booking(ids: &[Uuid], professional: Uuid, start: DateTime<Utc>, quote: &str) -> Value {
    json!({ "serviceIds": ids, "professionalId": professional, "startAt": start,
            "quoteFingerprint": quote })
}

fn key() -> String {
    Uuid::new_v4().to_string()
}

async fn book(
    client: &mut Client<'_>,
    ids: &[Uuid],
    professional: Uuid,
    date: NaiveDate,
    time: &str,
) -> (StatusCode, Value) {
    let quote = quote(client, ids, professional, date).await;
    let body = booking(ids, professional, at(date, time), &quote);
    client.idempotent(&mine(""), &key(), body).await
}

async fn booked(
    client: &mut Client<'_>,
    ids: &[Uuid],
    professional: Uuid,
    date: NaiveDate,
    time: &str,
) -> Value {
    let (status, body) = book(client, ids, professional, date, time).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    body
}

/// Appointment rows written around the API, to set up occupancy and history.
async fn insert(
    app: &App,
    professional: Uuid,
    client: Uuid,
    start: DateTime<Utc>,
    blocked_until: DateTime<Utc>,
    status: &str,
) -> sqlx::Result<Uuid> {
    let minutes = (blocked_until - start).num_minutes() - 30;
    // Header and items in one statement: the total is checked at commit.
    sqlx::query_scalar(
        "WITH a AS (INSERT INTO appointments (business_id, client_id, professional_id, status, start_at,
             end_at, blocked_start_at, blocked_end_at, total_service_minutes, timezone,
             professional_name, cancelled_at, outcome_at)
         SELECT business_id, $2, id, $3, $4, $5, $4, $6, $7, 'America/Costa_Rica',
                public_display_name,
                CASE WHEN $3 = 'cancelled' THEN now() END,
                CASE WHEN $3 IN ('completed', 'no_show') THEN now() END
         FROM professionals WHERE id = $1
         RETURNING id, business_id, total_service_minutes)
         INSERT INTO appointment_items (business_id, appointment_id, service_id, position,
             service_name_snapshot, duration_minutes_snapshot, service_version,
             professional_service_version)
         SELECT a.business_id, a.id, s.id, 1, s.name, a.total_service_minutes, 1, 1
         FROM a CROSS JOIN LATERAL
              (SELECT id, name FROM services WHERE business_id = a.business_id LIMIT 1) s
         RETURNING appointment_id",
    )
    .bind(professional)
    .bind(client)
    .bind(status)
    .bind(start)
    .bind(blocked_until - Duration::minutes(30))
    .bind(blocked_until)
    .bind(minutes as i32)
    .fetch_one(&app.pool)
    .await
}

async fn override_day(app: &App, professional: Uuid, date: NaiveDate, intervals: &Value) {
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO schedule_overrides (business_id, professional_id, local_date)
         SELECT business_id, id, $2 FROM professionals WHERE id = $1 RETURNING id",
    )
    .bind(professional)
    .bind(date)
    .fetch_one(&app.pool)
    .await
    .expect("override");
    let minute = |v: &Value| {
        let (h, m) = v.as_str().expect("time").split_once(':').expect("HH:MM");
        h.parse::<i32>().expect("hour") * 60 + m.parse::<i32>().expect("minute")
    };
    for interval in intervals.as_array().expect("working") {
        sqlx::query(
            "INSERT INTO override_intervals (business_id, override_id, from_minute, to_minute)
             SELECT business_id, id, $2, $3 FROM schedule_overrides WHERE id = $1",
        )
        .bind(id)
        .bind(minute(&interval[0]))
        .bind(minute(&interval[1]))
        .execute(&app.pool)
        .await
        .expect("interval");
    }
}

/// Every case of contracts/booking-scenarios.json, previewed and then booked.
#[tokio::test]
async fn contract_scenarios() {
    let fixture: Value =
        serde_json::from_str(include_str!("../../../contracts/booking-scenarios.json"))
            .expect("fixture");
    let app = App::new().await;
    let mut client = app.customer(CUSTOMER).await;
    let client_id = app.client_id(CUSTOMER).await;
    app.exec(
        "WITH p AS (
             INSERT INTO professionals (business_id, public_display_name, active,
                 public_profile_published, publication_authorized_at)
             SELECT id, 'Inactive (demo)', false, true, now() FROM businesses RETURNING id, business_id)
         INSERT INTO professional_services (business_id, professional_id, service_id, duration_minutes)
         SELECT p.business_id, p.id, s.id, 30 FROM p JOIN services s ON s.business_id = p.business_id",
    )
    .await;
    let service_of = |id: &str| match id {
        "nails" => NAILS,
        "haircut" => CUT,
        "color" => COLOR,
        other => panic!("unknown service {other}"),
    };
    let professional_of = |id: &str| match id {
        "ana" => ANA,
        "leo" => LEO,
        "sole" => SOLE,
        "inactive" => "Inactive (demo)",
        other => panic!("unknown professional {other}"),
    };

    // Bundle totals per professional, and who may take the whole bundle.
    let bundle = &fixture["bundle"];
    let mut ids = Vec::new();
    for id in bundle["serviceIds"].as_array().expect("ids") {
        ids.push(app.service(service_of(id.as_str().expect("id"))).await);
    }
    let joined: Vec<String> = ids.iter().map(Uuid::to_string).collect();
    let (status, eligible) = client
        .get(&format!(
            "/b/{SLUG}/public/professionals?serviceIds={}",
            joined.join(",")
        ))
        .await;
    assert_eq!(status, StatusCode::OK);
    let names: Vec<&str> = eligible
        .as_array()
        .expect("list")
        .iter()
        .map(|p| p["displayName"].as_str().expect("name"))
        .collect();
    assert_eq!(names, [ANA, LEO]);
    for (professional, key) in [(0, "ana"), (1, "leo")] {
        let total = eligible[professional]["totalServiceMinutes"]
            .as_i64()
            .expect("total");
        assert_eq!(
            Some(total),
            bundle[format!("{key}TotalServiceMinutes")].as_i64()
        );
        assert_eq!(
            Some(total + 30),
            bundle[format!("{key}TotalBlockedMinutes")].as_i64()
        );
        assert_eq!(eligible[professional]["bufferMinutes"], 30);
    }

    let cases = fixture["caseStarts"].as_array().expect("cases");
    assert_eq!(cases.len(), 16);
    let first = monday();
    for (offset, case) in cases.iter().enumerate() {
        let name = case["case"].as_str().expect("case");
        let date = first + Duration::days(offset as i64);
        let professional = app
            .professional(professional_of(case["professional"].as_str().expect("pro")))
            .await;
        let mut ids = Vec::new();
        for id in case["serviceIds"].as_array().expect("ids") {
            ids.push(app.service(service_of(id.as_str().expect("id"))).await);
        }
        override_day(&app, professional, date, &case["working"]).await;
        for occupied in case["occupied"].as_array().expect("occupied") {
            let time = |field: &str| at(date, occupied[field].as_str().expect("time"));
            insert(
                &app,
                professional,
                client_id,
                time("start"),
                time("blockedUntil"),
                occupied["status"].as_str().expect("status"),
            )
            .await
            .expect("occupied");
        }
        let start = at(date, case["start"].as_str().expect("start"));
        let eligible = case["eligible"].as_bool().expect("eligible");
        let (status, body) = client
            .get(&availability_path(&ids, professional, date))
            .await;
        let offered = status == StatusCode::OK && starts(&body).contains(&start);
        assert_eq!(offered, eligible, "availability: {name}: {status} {body}");
        let fingerprint = body["quoteFingerprint"]
            .as_str()
            .unwrap_or("none")
            .to_owned();
        let request = booking(&ids, professional, start, &fingerprint);
        let (status, saved) = client.idempotent(&mine(""), &key(), request).await;
        if eligible {
            assert_eq!(status, StatusCode::CREATED, "{name}: {saved}");
            let end = |field: &str| at(date, case[field].as_str().expect("time"));
            assert_eq!(instant(&saved["serviceEndAt"]), end("serviceEnd"), "{name}");
            assert_eq!(
                instant(&saved["blockedUntilAt"]),
                end("blockedUntil"),
                "{name}"
            );
        } else {
            assert!(
                status == StatusCode::CONFLICT || status == StatusCode::UNPROCESSABLE_ENTITY,
                "{name}: {status} {saved}"
            );
        }
    }
}

#[tokio::test]
async fn booking_lifecycle_notifications_and_privacy() {
    let app = App::new().await;
    let mut client = app.customer(CUSTOMER).await;
    let ana = app.professional(ANA).await;
    let leo = app.professional(LEO).await;
    let ids = services(&app, &[CUT, NAILS, COLOR]).await;
    let date = monday();

    // 45 + 60 + 75 = 180 service minutes and one buffer; order is preserved.
    let preview = availability(&mut client, &ids, ana, date).await;
    assert_eq!(preview["totalServiceMinutes"], 180);
    assert_eq!(preview["bufferMinutes"], 30);
    assert_eq!(preview["timezone"], "America/Costa_Rica");
    assert_eq!(preview["items"][0]["serviceName"], CUT);
    let request = booking(
        &ids,
        ana,
        at(date, "09:00"),
        preview["quoteFingerprint"].as_str().unwrap(),
    );

    // A client-supplied duration or a missing key is refused.
    let mut tampered = request.clone();
    tampered["durationMinutes"] = json!(5);
    let (status, _) = client.idempotent(&mine(""), &key(), tampered).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, _) = client.post(&mine(""), request.clone()).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let first_key = key();
    let (status, saved) = client
        .idempotent(&mine(""), &first_key, request.clone())
        .await;
    assert_eq!(status, StatusCode::CREATED, "{saved}");
    assert_eq!(instant(&saved["serviceEndAt"]), at(date, "12:00"));
    assert_eq!(instant(&saved["blockedUntilAt"]), at(date, "12:30"));
    assert_eq!(saved["totalPriceMinor"], 3_200_000);
    assert_eq!(saved["currency"], "CRC");
    assert_eq!(saved["professional"]["displayName"], ANA);
    assert_eq!(saved["items"].as_array().unwrap().len(), 3);
    assert_eq!(saved["notifications"][0]["channel"], "email");
    assert_eq!(saved["notifications"][0]["status"], "queued");
    assert_eq!(saved["notifications"][1]["status"], "skipped");

    // Exact retry: same result, nothing new. A different request under the key: conflict.
    let (status, replay) = client
        .idempotent(&mine(""), &first_key, request.clone())
        .await;
    assert_eq!((status, &replay), (StatusCode::CREATED, &saved));
    let mut reordered = request.clone();
    reordered["serviceIds"] = json!([ids[1], ids[0], ids[2]]);
    let (status, body) = client.idempotent(&mine(""), &first_key, reordered).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["error"]["code"], "IDEMPOTENCY_CONFLICT");
    for (table, expected) in [
        ("SELECT count(*) FROM appointments", 1),
        ("SELECT count(*) FROM appointment_items", 3),
        ("SELECT count(*) FROM appointment_events", 1),
        (
            "SELECT count(*) FROM notification_jobs WHERE appointment_id IS NOT NULL",
            3,
        ),
    ] {
        assert_eq!(app.count(table).await, expected, "{table}");
    }

    let mail = app.mail(CUSTOMER).await;
    let confirmation = mail
        .iter()
        .find(|m| m.subject.starts_with("Su cita está confirmada"))
        .expect("confirmation");
    assert!(confirmation.body.contains("09:00 a 12:00"));
    assert!(confirmation.body.contains(ANA));
    for private in ["200 m norte", "88887777"] {
        assert!(!confirmation.body.contains(private));
        assert!(!saved.to_string().contains(private));
    }

    // Catalog edits never rewrite a booked snapshot, but do invalidate quotes.
    let id = saved["id"].as_str().unwrap().to_owned();
    let stale = preview["quoteFingerprint"].as_str().unwrap().to_owned();
    app.exec("UPDATE professional_services SET duration_minutes = duration_minutes + 15, version = version + 1")
        .await;
    let (status, detail) = client.get(&mine(&format!("/{id}"))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail["totalServiceMinutes"], 180);
    assert_eq!(detail["events"][0]["type"], "created");
    let request = booking(&ids, ana, at(date, "14:00"), &stale);
    let (status, body) = client.idempotent(&mine(""), &key(), request).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["error"]["code"], "QUOTE_CHANGED");

    // Reschedule to another professional: their durations, new quote, old range freed.
    let move_to = |quote: &str, version: i64| {
        json!({ "professionalId": leo, "startAt": at(date, "14:00"),
                "quoteFingerprint": quote, "expectedVersion": version })
    };
    let path = mine(&format!("/{id}/reschedule"));
    let fresh = quote(&mut client, &ids, leo, date).await;
    let (status, body) = client.idempotent(&path, &key(), move_to(&fresh, 7)).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["error"]["code"], "VERSION_CONFLICT");
    let retry = key();
    let (status, moved) = client.idempotent(&path, &retry, move_to(&fresh, 1)).await;
    assert_eq!(status, StatusCode::OK, "{moved}");
    assert_eq!(moved["id"], id.as_str());
    assert_eq!(moved["version"], 2);
    // Leo: 30+15, 45+15, 90+15.
    assert_eq!(moved["totalServiceMinutes"], 210);
    let order: Vec<&str> = moved["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["serviceName"].as_str().unwrap())
        .collect();
    assert_eq!(order, [CUT, NAILS, COLOR]);
    let (status, again) = client.idempotent(&path, &retry, move_to(&fresh, 1)).await;
    assert_eq!((status, &again), (StatusCode::OK, &moved));
    let nails = services(&app, &[NAILS]).await;
    let preview = availability(&mut client, &nails, ana, date).await;
    assert!(starts(&preview).contains(&at(date, "14:00")));
    assert!(starts(&preview).contains(&at(date, "09:00")));
    assert_eq!(
        app.count(
            "SELECT count(*) FROM notification_jobs
             WHERE appointment_version = 1 AND state = 'queued'"
        )
        .await,
        0,
        "earlier reminder is obsolete"
    );

    // Cancel releases the range and stops the reminder.
    let path = mine(&format!("/{id}/cancel"));
    let body = json!({ "expectedVersion": 2, "reasonCategory": "schedule_conflict" });
    let (status, cancelled) = client.idempotent(&path, &key(), body.clone()).await;
    assert_eq!(status, StatusCode::OK, "{cancelled}");
    assert_eq!(cancelled["status"], "cancelled");
    let (status, body) = client.idempotent(&path, &key(), body).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["error"]["code"], "VERSION_CONFLICT");
    let (status, body) = client
        .idempotent(&path, &key(), json!({ "expectedVersion": 3 }))
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["error"]["code"], "INVALID_TRANSITION");
    assert_eq!(
        app.count(
            "SELECT count(*) FROM notification_jobs
             WHERE event_type = 'appointment.reminder' AND state = 'queued'"
        )
        .await,
        0
    );
    let preview = availability(&mut client, &ids, leo, date).await;
    assert!(starts(&preview).contains(&at(date, "14:00")));
    let mail = app.mail(CUSTOMER).await;
    assert!(mail
        .iter()
        .any(|m| m.subject.starts_with("Su cita fue cancelada")));
    // The rescheduled message of a since-cancelled appointment was never sent.
    assert!(!mail
        .iter()
        .any(|m| m.subject.starts_with("Su cita fue reprogramada")));

    let (status, list) = client.get(&mine("?limit=10")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list["items"].as_array().unwrap().len(), 1);
    assert_eq!(list["nextCursor"], Value::Null);

    // Another customer cannot see or touch it.
    let mut other = app.customer(OTHER).await;
    let (status, _) = other.get(&mine(&format!("/{id}"))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = other
        .idempotent(
            &mine(&format!("/{id}/cancel")),
            &key(),
            json!({ "expectedVersion": 3 }),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, list) = other.get(&mine("")).await;
    assert_eq!(list["items"], json!([]));
}

#[tokio::test]
async fn concurrent_requests_produce_exactly_one_booking() {
    let app = App::new().await;
    let mut first = app.customer(CUSTOMER).await;
    let mut second = app.customer(OTHER).await;
    let ana = app.professional(ANA).await;
    let ids = services(&app, &[NAILS, CUT]).await;
    let date = monday();
    let fingerprint = quote(&mut first, &ids, ana, date).await;

    // Overlapping, not identical, starts from two accounts.
    let (a, b) = (key(), key());
    let (mine_a, mine_b) = (mine(""), mine(""));
    let (one, two) = tokio::join!(
        first.idempotent(
            &mine_a,
            &a,
            booking(&ids, ana, at(date, "09:00"), &fingerprint)
        ),
        second.idempotent(
            &mine_b,
            &b,
            booking(&ids, ana, at(date, "09:30"), &fingerprint)
        ),
    );
    let mut statuses = [one.0, two.0];
    statuses.sort();
    assert_eq!(statuses, [StatusCode::CREATED, StatusCode::CONFLICT]);
    let loser = if one.0 == StatusCode::CONFLICT {
        one.1
    } else {
        two.1
    };
    assert_eq!(loser["error"]["code"], "SLOT_UNAVAILABLE");
    for (table, expected) in [
        ("SELECT count(*) FROM appointments", 1),
        ("SELECT count(*) FROM appointment_items", 2),
        ("SELECT count(*) FROM appointment_events", 1),
        (
            "SELECT count(*) FROM notification_jobs WHERE appointment_id IS NOT NULL",
            3,
        ),
        (
            "SELECT count(*) FROM idempotency_keys WHERE operation = 'me.appointment.create'",
            1,
        ),
    ] {
        assert_eq!(app.count(table).await, expected, "{table}");
    }

    // The same key sent twice at once: one booking, two identical answers.
    let shared = key();
    let body = booking(&ids, ana, at(date, "14:00"), &fingerprint);
    let mut twin = first.clone();
    let (path_a, path_b) = (mine(""), mine(""));
    let (one, two) = tokio::join!(
        first.idempotent(&path_a, &shared, body.clone()),
        twin.idempotent(&path_b, &shared, body.clone()),
    );
    assert_eq!(one.0, StatusCode::CREATED, "{}", one.1);
    assert_eq!(one, two);
    assert_eq!(app.count("SELECT count(*) FROM appointments").await, 2);

    // Another professional may overlap.
    let leo = app.professional(LEO).await;
    booked(&mut second, &ids, leo, date, "09:00").await;
}

#[tokio::test]
async fn the_database_itself_rejects_overlap() {
    let app = App::new().await;
    let _client = app.customer(CUSTOMER).await;
    let client = app.client_id(CUSTOMER).await;
    let ana = app.professional(ANA).await;
    let date = monday();
    let row = |from: &str, to: &str| (at(date, from), at(date, to));
    let (start, end) = row("09:00", "10:30");
    insert(&app, ana, client, start, end, "completed")
        .await
        .expect("first");
    let (start, end) = row("10:15", "11:45");
    let error = insert(&app, ana, client, start, end, "confirmed")
        .await
        .expect_err("overlap");
    assert_eq!(
        error.as_database_error().and_then(|e| e.code()).as_deref(),
        Some("23P01")
    );
    // Adjacent at the protected end is allowed, and a cancelled range is free.
    let (start, end) = row("10:30", "12:00");
    insert(&app, ana, client, start, end, "no_show")
        .await
        .expect("adjacent");
    let (start, end) = row("09:00", "10:30");
    insert(&app, ana, client, start, end, "cancelled")
        .await
        .expect("cancelled");
}

#[tokio::test]
async fn policy_lead_cutoff_outcome_and_dst() {
    let app = App::new().await;
    let mut client = app.customer(CUSTOMER).await;
    let mut owner = app.owner().await;
    let ana = app.professional(ANA).await;
    let ids = services(&app, &[NAILS]).await;
    let date = monday();

    // Horizon, range limit and closed days give nothing or a field error.
    let far = date + Duration::days(400);
    assert!(starts(&availability(&mut client, &ids, ana, far).await).is_empty());
    let sunday = date - Duration::days(1);
    assert!(starts(&availability(&mut client, &ids, ana, sunday).await).is_empty());
    let too_long = availability_path(&ids, ana, date).replace(
        &format!("toLocalDate={date}"),
        &format!("toLocalDate={}", date + Duration::days(31)),
    );
    let (status, _) = client.get(&too_long).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    // Lunch: a 90-minute block cannot start at 12:00.
    let open = starts(&availability(&mut client, &ids, ana, date).await);
    assert!(open.contains(&at(date, "11:30")));
    assert!(!open.contains(&at(date, "12:00")));
    assert!(open.contains(&at(date, "16:30")));
    assert!(!open.contains(&at(date, "16:45")));

    app.exec("UPDATE businesses SET lead_minutes = 43200").await;
    assert!(starts(&availability(&mut client, &ids, ana, date).await).is_empty());
    app.exec("UPDATE businesses SET lead_minutes = 60").await;

    let saved = booked(&mut client, &ids, ana, date, "09:00").await;
    let id = saved["id"].as_str().unwrap().to_owned();
    // Outcome before the start is impossible.
    let outcome = admin(&format!("appointments/{id}/outcome"));
    let (status, body) = owner
        .idempotent(
            &outcome,
            &key(),
            json!({ "outcome": "completed", "expectedVersion": 1 }),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["error"]["code"], "INVALID_TRANSITION");

    // Inside the cutoff the customer cannot cancel.
    app.exec("UPDATE businesses SET cancellation_cutoff_minutes = 43200")
        .await;
    let (status, body) = client
        .idempotent(
            &mine(&format!("/{id}/cancel")),
            &key(),
            json!({ "expectedVersion": 1 }),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["error"]["code"], "INVALID_TRANSITION");

    // Once started, staff record the outcome; the protected range is not released.
    app.exec(
        "UPDATE appointments SET start_at = start_at - interval '30 days',
             end_at = end_at - interval '30 days',
             blocked_start_at = blocked_start_at - interval '30 days',
             blocked_end_at = blocked_end_at - interval '30 days'",
    )
    .await;
    let (status, done) = owner
        .idempotent(
            &outcome,
            &key(),
            json!({ "outcome": "no_show", "expectedVersion": 1 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{done}");
    assert_eq!(done["status"], "no_show");
    assert!(done["blockedUntilAt"].is_string());
    assert_eq!(
        app.count("SELECT count(*) FROM appointment_events").await,
        2
    );

    // DST through the whole stack: repeated local hour, distinct instants and offsets.
    app.exec(
        "UPDATE businesses SET timezone = 'America/New_York', horizon_days = 730, lead_minutes = 0",
    )
    .await;
    let year = Utc::now().year() + 1;
    let fall_back = NaiveDate::from_weekday_of_month_opt(year, 11, Weekday::Sun, 1).expect("date");
    override_day(&app, ana, fall_back, &json!([["00:00", "04:00"]])).await;
    let preview = availability(&mut client, &ids, ana, fall_back).await;
    let offsets: std::collections::BTreeSet<i64> = preview["slots"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["utcOffsetMinutes"].as_i64().unwrap())
        .collect();
    assert_eq!(offsets.into_iter().collect::<Vec<_>>(), [-300, -240]);
    let found = starts(&preview);
    let mut unique = found.clone();
    unique.dedup();
    assert_eq!(found, unique);
}
