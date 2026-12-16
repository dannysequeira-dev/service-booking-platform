//! A06, A13, A24: catalog and schedule administration, scope, and photo handling.

mod common;

use std::io::Cursor;

use axum::http::{Method, StatusCode};
use chrono::{Datelike, Duration, NaiveDate, Utc, Weekday};
use chrono_tz::America::Costa_Rica;
use common::{admin, App, Client, Reply, ORIGIN, PASSWORD, SLUG};
use image::{DynamicImage, ImageFormat, RgbImage};
use serde_json::{json, Value};
use uuid::Uuid;

const CUSTOMER: &str = "cliente@example.test";
const STAFF: &str = "staff@example.test";

fn monday() -> NaiveDate {
    let mut date = Utc::now().with_timezone(&Costa_Rica).date_naive() + Duration::days(7);
    while date.weekday() != Weekday::Mon {
        date += Duration::days(1);
    }
    date
}

fn key() -> String {
    Uuid::new_v4().to_string()
}

/// Books `services` with the professional through the public quote.
async fn book(client: &mut Client<'_>, services: &[Uuid], professional: Uuid, time: &str) -> Value {
    let date = monday();
    let ids: Vec<String> = services.iter().map(Uuid::to_string).collect();
    let (status, preview) = client
        .get(&format!(
            "/b/{SLUG}/public/availability?serviceIds={}&professionalId={professional}\
             &fromLocalDate={date}&toLocalDate={date}",
            ids.join(",")
        ))
        .await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    let body = json!({
        "serviceIds": services, "professionalId": professional,
        "startAt": format!("{date}T{time}:00-06:00"),
        "quoteFingerprint": preview["quoteFingerprint"],
    });
    let (status, saved) = client
        .idempotent(&format!("/b/{SLUG}/me/appointments"), &key(), body)
        .await;
    assert_eq!(status, StatusCode::CREATED, "{saved}");
    saved
}

fn assert_conflict(reply: (StatusCode, Value), appointment: &Value) {
    assert_eq!(reply.0, StatusCode::CONFLICT, "{}", reply.1);
    assert_eq!(reply.1["error"]["code"], "SCHEDULE_CONFLICT");
    assert_eq!(
        reply.1["error"]["appointmentIds"],
        json!([appointment["id"]])
    );
}

#[tokio::test]
async fn owner_builds_a_catalog() {
    let app = App::new().await;
    let mut owner = app.owner().await;

    let (status, service) = owner
        .post(
            &admin("services"),
            json!({ "name": "Cejas", "defaultDurationMinutes": 20, "priceMinor": 500000 }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{service}");
    assert_eq!(service["currency"], "CRC");
    let service_id = service["id"].as_str().unwrap().to_owned();
    let (status, _) = owner
        .post(
            &admin("services"),
            json!({ "name": "  ", "priceMinor": -1 }),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, updated) = owner
        .request(
            Method::PATCH,
            &admin(&format!("services/{service_id}")),
            json!({ "priceMinor": null }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(updated["currency"], Value::Null);
    assert_eq!(updated["defaultDurationMinutes"], 20);
    assert_eq!(updated["version"], 2);

    // Publication needs recorded authorization.
    let profile = json!({ "publicDisplayName": "Rita", "publicProfilePublished": true });
    let (status, body) = owner.post(&admin("professionals"), profile.clone()).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        body["error"]["fieldErrors"][0]["field"],
        "publicationAuthorized"
    );
    let mut authorized = profile;
    authorized["publicationAuthorized"] = json!(true);
    let (status, rita) = owner.post(&admin("professionals"), authorized).await;
    assert_eq!(status, StatusCode::CREATED, "{rita}");
    let rita_id = rita["id"].as_str().unwrap().to_owned();

    let (status, specialty) = owner
        .post(&admin("specialties"), json!({ "name": "Diseño" }))
        .await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, _) = owner
        .put(
            &admin(&format!("professionals/{rita_id}/specialties")),
            json!({ "specialtyIds": [specialty["id"]] }),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let assignments = admin(&format!("professionals/{rita_id}/services"));
    let (status, _) = owner
        .put(&assignments, json!([{ "serviceId": service_id }]))
        .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "duration is required"
    );
    let (status, _) = owner
        .put(
            &assignments,
            json!([{ "serviceId": Uuid::new_v4(), "durationMinutes": 20 }]),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, _) = owner
        .put(
            &assignments,
            json!([{ "serviceId": service_id, "durationMinutes": 25 }]),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let schedule = admin(&format!("professionals/{rita_id}/schedule"));
    let (_, before) = owner.get(&schedule).await;
    let week = |version: &Value| {
        json!({ "expectedVersion": version,
                "days": [{ "weekday": 1, "intervals": [{ "from": "09:00", "to": "12:00" }] }] })
    };
    let hours = admin(&format!("professionals/{rita_id}/weekly-hours"));
    let (status, _) = owner.put(&hours, week(&before["version"])).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, body) = owner.put(&hours, week(&before["version"])).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["error"]["code"], "VERSION_CONFLICT");
    let (status, _) = owner
        .put(
            &hours,
            json!({ "expectedVersion": 2, "days": [{ "weekday": 1, "intervals": [
                { "from": "09:00", "to": "12:00" }, { "from": "11:00", "to": "13:00" }] }] }),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (_, after) = owner.get(&schedule).await;
    assert_eq!(after["weekly"][0]["intervals"][0]["from"], "09:00");

    let mut visitor = app.client();
    let (status, found) = visitor
        .get(&format!(
            "/b/{SLUG}/public/professionals?serviceIds={service_id}"
        ))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(found[0]["displayName"], "Rita");
    assert_eq!(found[0]["specialties"], json!(["Diseño"]));
    assert_eq!(found[0]["totalServiceMinutes"], 25);
    let (status, business) = visitor.get(&format!("/b/{SLUG}/public/business")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(business["name"], "Salón Demo");
    let (status, listed) = visitor.get(&format!("/b/{SLUG}/public/services")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(listed.as_array().unwrap().len(), 4);
    let (status, _) = visitor
        .get(&format!(
            "/b/{SLUG}/public/professionals?serviceIds={}",
            Uuid::new_v4()
        ))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let (status, _) = owner
        .post(
            &admin(&format!("services/{service_id}/deactivate")),
            json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, page) = owner.get(&admin("professionals?limit=2")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(page["items"].as_array().unwrap().len(), 2);
    let cursor = page["nextCursor"].as_str().unwrap().to_owned();
    let (_, rest) = owner
        .get(&admin(&format!("professionals?limit=2&cursor={cursor}")))
        .await;
    assert_eq!(rest["items"].as_array().unwrap().len(), 2);

    // Seeding again changes nothing.
    booking_api::bootstrap::seed_demo(&app.pool, booking_api::config::AppEnv::Test)
        .await
        .unwrap();
    assert_eq!(app.count("SELECT count(*) FROM professionals").await, 4);
    assert_eq!(app.count("SELECT count(*) FROM services").await, 4);
    assert!(
        booking_api::bootstrap::seed_demo(&app.pool, booking_api::config::AppEnv::Production)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn changes_that_would_strand_bookings_are_rejected() {
    let app = App::new().await;
    let mut client = app.customer(CUSTOMER).await;
    let mut owner = app.owner().await;
    let ana = app.professional("Ana (demo)").await;
    let nails = app.service("Uñas").await;
    let saved = book(&mut client, &[nails], ana, "09:00").await;
    let date = monday();

    let base = format!("professionals/{ana}");
    assert_conflict(
        owner
            .put(&admin(&format!("{base}/services")), json!([]))
            .await,
        &saved,
    );
    let inactive = json!([{ "serviceId": nails, "durationMinutes": 60, "active": false }]);
    assert_conflict(
        owner
            .put(&admin(&format!("{base}/services")), inactive)
            .await,
        &saved,
    );
    for path in [
        format!("{base}/deactivate"),
        format!("services/{nails}/deactivate"),
    ] {
        assert_conflict(owner.post(&admin(&path), json!({})).await, &saved);
    }
    assert_conflict(
        owner
            .put(
                &admin(&format!("{base}/weekly-hours")),
                json!({ "expectedVersion": 1, "days": [] }),
            )
            .await,
        &saved,
    );
    assert_conflict(
        owner
            .put(
                &admin(&format!("{base}/overrides/{date}")),
                json!({ "closed": true }),
            )
            .await,
        &saved,
    );
    // The buffer must still fit: the block ends 10:30.
    assert_conflict(
        owner
            .put(
                &admin(&format!("{base}/overrides/{date}")),
                json!({ "closed": false, "intervals": [{ "from": "09:00", "to": "10:00" }] }),
            )
            .await,
        &saved,
    );
    assert_conflict(
        owner
            .put(
                &admin(&format!("closures/{date}")),
                json!({ "reason": "Feriado" }),
            )
            .await,
        &saved,
    );
    assert_eq!(app.count("SELECT count(*) FROM weekly_hours").await, 36);
    assert_eq!(app.count("SELECT count(*) FROM business_closures").await, 0);

    // Changes that keep the booking valid pass; a closure empties an open day.
    let (status, _) = owner
        .put(
            &admin(&format!("{base}/overrides/{date}")),
            json!({ "closed": false, "intervals": [{ "from": "09:00", "to": "10:30" }] }),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let next = date + Duration::days(1);
    let (status, _) = owner
        .put(&admin(&format!("closures/{next}")), json!({}))
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let preview = |day: NaiveDate| {
        format!(
            "/b/{SLUG}/public/availability?serviceIds={nails}&professionalId={ana}\
             &fromLocalDate={day}&toLocalDate={day}"
        )
    };
    let (_, body) = client.get(&preview(next)).await;
    assert_eq!(body["slots"], json!([]));
    let (status, list) = owner.get(&admin("closures")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list["items"].as_array().unwrap().len(), 1);
    let (status, _) = owner
        .send(
            Method::DELETE,
            &admin(&format!("closures/{next}")),
            None,
            Some(ORIGIN),
        )
        .await
        .pipe();
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = owner
        .send(
            Method::DELETE,
            &admin(&format!("{base}/overrides/{date}")),
            None,
            Some(ORIGIN),
        )
        .await
        .pipe();
    assert_eq!(status, StatusCode::NO_CONTENT);
}

trait Pipe {
    fn pipe(self) -> (StatusCode, Value);
}

impl Pipe for Reply {
    fn pipe(self) -> (StatusCode, Value) {
        (self.status, self.body)
    }
}

/// Invites a member with the role and signs them in.
async fn member<'a>(app: &'a App, owner: &mut Client<'a>, email: &str, role: &str) -> Client<'a> {
    let (_, roles) = owner.get(&admin("roles")).await;
    let role = roles
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == role)
        .unwrap()["id"]
        .clone();
    let (status, body) = owner
        .post(
            &admin("invitations"),
            json!({ "email": email, "roleIds": [role] }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let token = app.token(email, "accept-invite").await;
    let mut client = app.client();
    client.preauth().await;
    let accept = json!({ "token": token, "givenNames": "Sara", "familyNames": "Mora",
                         "password": PASSWORD });
    let (status, _) = client.post("/auth/accept-invite", accept).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    client.login(email, PASSWORD).await;
    client
}

#[tokio::test]
async fn own_scope_and_foreign_access() {
    let app = App::new().await;
    let mut client = app.customer(CUSTOMER).await;
    let mut owner = app.owner().await;
    let ana = app.professional("Ana (demo)").await;
    let leo = app.professional("Leo (demo)").await;
    let nails = app.service("Uñas").await;
    let with_ana = book(&mut client, &[nails], ana, "09:00").await;
    let with_leo = book(&mut client, &[nails], leo, "14:00").await;

    let mut staff = member(&app, &mut owner, STAFF, "Profesional").await;
    let (status, list) = staff.get(&admin("appointments")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list["items"], json!([]), "no linked professional yet");
    sqlx::query(
        "UPDATE professionals SET membership_id =
             (SELECT m.id FROM memberships m JOIN users u ON u.id = m.user_id
              WHERE u.email_normalized = $2) WHERE id = $1",
    )
    .bind(ana)
    .bind(STAFF)
    .execute(&app.pool)
    .await
    .unwrap();

    let (_, list) = staff.get(&admin("appointments")).await;
    assert_eq!(list["items"].as_array().unwrap().len(), 1);
    assert_eq!(list["items"][0]["id"], with_ana["id"]);
    assert_eq!(
        list["items"][0]["client"]["displayName"],
        "Ana María Pérez Solano"
    );
    let text = list.to_string();
    for private in ["200 m norte", "88887777", CUSTOMER] {
        assert!(!text.contains(private), "staff list leaks {private}");
    }
    let other = with_leo["id"].as_str().unwrap();
    let (status, _) = staff.get(&admin(&format!("appointments/{other}"))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let cancel = json!({ "expectedVersion": 1 });
    let (status, _) = staff
        .idempotent(
            &admin(&format!("appointments/{other}/cancel")),
            &key(),
            cancel,
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = staff
        .get(&admin(&format!("professionals/{leo}/schedule")))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = staff
        .get(&admin(&format!("professionals/{ana}/schedule")))
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = staff
        .post(&admin("services"), json!({ "name": "No permitido" }))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = staff
        .put(&admin(&format!("closures/{}", monday())), json!({}))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Customers and anonymous visitors have no staff access.
    let (status, _) = client.get(&admin("appointments")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = app.client().get(&admin("services")).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = app
        .client()
        .get(&format!("/b/{SLUG}/me/appointments"))
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // Staff book a known client through the same rules.
    let date = monday();
    let (_, preview) = owner
        .get(&format!(
            "/b/{SLUG}/public/availability?serviceIds={nails}&professionalId={ana}\
             &fromLocalDate={date}&toLocalDate={date}"
        ))
        .await;
    let request = json!({
        "clientId": app.client_id(CUSTOMER).await, "serviceIds": [nails], "professionalId": ana,
        "startAt": format!("{date}T15:00:00-06:00"),
        "quoteFingerprint": preview["quoteFingerprint"],
    });
    let (status, made) = staff
        .idempotent(&admin("appointments"), &key(), request.clone())
        .await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    let mut foreign = request.clone();
    foreign["clientId"] = json!(Uuid::new_v4());
    foreign["startAt"] = json!(format!("{date}T16:30:00-06:00"));
    let (status, _) = owner
        .idempotent(&admin("appointments"), &key(), foreign)
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    // A second business cannot reach these rows.
    app.exec("INSERT INTO businesses (slug, display_name) VALUES ('otro', 'Otro')")
        .await;
    let (status, _) = owner.get("/b/otro/admin/appointments").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, body) = app
        .client()
        .get(&format!("/b/otro/public/professionals?serviceIds={nails}"))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    let (status, _) = app
        .client()
        .get(&format!(
            "/b/otro/public/availability?serviceIds={nails}&professionalId={ana}\
             &fromLocalDate={date}&toLocalDate={date}"
        ))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

fn picture(format: ImageFormat) -> Vec<u8> {
    let mut bytes = Cursor::new(Vec::new());
    DynamicImage::ImageRgb8(RgbImage::from_pixel(40, 30, image::Rgb([200, 120, 160])))
        .write_to(&mut bytes, format)
        .unwrap();
    bytes.into_inner()
}

async fn upload(owner: &mut Client<'_>, professional: Uuid, file: &[u8], consent: &str) -> Reply {
    let mut body = format!(
        "--XX\r\nContent-Disposition: form-data; name=\"photoConsent\"\r\n\r\n{consent}\r\n\
         --XX\r\nContent-Disposition: form-data; name=\"file\"; filename=\"../../x.svg\"\r\n\
         Content-Type: image/svg+xml\r\n\r\n"
    )
    .into_bytes();
    body.extend_from_slice(file);
    body.extend_from_slice(b"\r\n--XX--\r\n");
    owner
        .send_raw(
            Method::POST,
            &admin(&format!("professionals/{professional}/photo")),
            body,
            &[("content-type", "multipart/form-data; boundary=XX")],
            Some(ORIGIN),
        )
        .await
}

#[tokio::test]
async fn photos_are_validated_reencoded_and_scoped() {
    let app = App::new().await;
    let mut owner = app.owner().await;
    let ana = app.professional("Ana (demo)").await;

    let png = picture(ImageFormat::Png);
    let reply = upload(&mut owner, ana, &png, "false").await;
    assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY);
    let svg = b"<svg xmlns=\"http://www.w3.org/2000/svg\"><script/></svg>";
    for bad in [svg.as_slice(), b"GIF89a-not-allowed", &png[..20]] {
        let reply = upload(&mut owner, ana, bad, "true").await;
        assert_eq!(
            reply.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{}",
            reply.body
        );
    }
    // An animated WebP header is refused.
    let animated = b"RIFF\x1e\0\0\0WEBPVP8X\x0a\0\0\0\x02\0\0\0\x01\0\0\x01\0\0ANIM\0\0\0\0";
    let reply = upload(&mut owner, ana, animated, "true").await;
    assert_eq!(
        reply.status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{}",
        reply.body
    );
    let reply = upload(&mut owner, ana, &vec![0xff; 5 * 1024 * 1024 + 1], "true").await;
    assert_eq!(reply.status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(
        app.count("SELECT count(*) FROM professional_media_assets")
            .await,
        0
    );

    // JPEG carrying an EXIF block and trailing bytes: both are gone afterwards.
    let plain = picture(ImageFormat::Jpeg);
    let exif = b"Exif\0\0MM\0*\0\0\0\x08\0\0\0\0\0\0SECRET-GPS";
    let mut jpeg = vec![0xff, 0xd8, 0xff, 0xe1];
    jpeg.extend_from_slice(&((exif.len() + 2) as u16).to_be_bytes());
    jpeg.extend_from_slice(exif);
    jpeg.extend_from_slice(&plain[2..]);
    jpeg.extend_from_slice(b"TRAILING-PAYLOAD");
    let mut first_url = String::new();
    for file in [jpeg, picture(ImageFormat::WebP), png] {
        let reply = upload(&mut owner, ana, &file, "true").await;
        assert_eq!(reply.status, StatusCode::CREATED, "{}", reply.body);
        let url = format!(
            "/b/{SLUG}/public/professionals/{ana}/photo/{}",
            reply.body["assetId"].as_str().unwrap()
        );
        let served = app.client().send(Method::GET, &url, None, None).await;
        assert_eq!(served.status, StatusCode::OK);
        assert_eq!(served.content_type.as_deref(), Some("image/jpeg"));
        assert!(served.bytes.starts_with(&[0xff, 0xd8]));
        let text = String::from_utf8_lossy(&served.bytes);
        assert!(!text.contains("SECRET-GPS") && !text.contains("TRAILING-PAYLOAD"));
        if first_url.is_empty() {
            first_url = url;
        }
    }
    // Replaced photos are retired, their files removed.
    let (status, _) = app.client().get(&first_url).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(
        app.count("SELECT count(*) FROM professional_media_assets WHERE state = 'ready'")
            .await,
        1
    );
    let stored = std::fs::read_dir(&app.config.media_path).unwrap().count();
    assert_eq!(stored, 1);

    let nails = app.service("Uñas").await;
    let (_, found) = app
        .client()
        .get(&format!(
            "/b/{SLUG}/public/professionals?serviceIds={nails}"
        ))
        .await;
    let url = found[0]["photoUrl"].as_str().unwrap().to_owned();
    let url = url.strip_prefix("/api/v1").unwrap().to_owned();
    let (status, _) = app
        .client()
        .get(&url.replace(&ana.to_string(), &Uuid::new_v4().to_string()))
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    // Depublication removes access.
    let (status, _) = owner
        .request(
            Method::PATCH,
            &admin(&format!("professionals/{ana}")),
            json!({ "publicProfilePublished": false }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = app.client().get(&url).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let reply = owner
        .send(
            Method::DELETE,
            &admin(&format!("professionals/{ana}/photo")),
            None,
            Some(ORIGIN),
        )
        .await;
    assert_eq!(reply.status, StatusCode::NO_CONTENT);
    assert_eq!(
        std::fs::read_dir(&app.config.media_path).unwrap().count(),
        0
    );
}

/// Whichever commits first wins; a closed day never ends up holding a booking.
#[tokio::test]
async fn closure_and_booking_race_stays_consistent() {
    let app = App::new().await;
    let mut client = app.customer(CUSTOMER).await;
    let mut owner = app.owner().await;
    let ana = app.professional("Ana (demo)").await;
    let nails = app.service("Uñas").await;
    let date = monday();
    let (_, preview) = client
        .get(&format!(
            "/b/{SLUG}/public/availability?serviceIds={nails}&professionalId={ana}\
             &fromLocalDate={date}&toLocalDate={date}"
        ))
        .await;
    let request = json!({
        "serviceIds": [nails], "professionalId": ana,
        "startAt": format!("{date}T09:00:00-06:00"),
        "quoteFingerprint": preview["quoteFingerprint"],
    });
    let (path, closure, idempotency) = (
        format!("/b/{SLUG}/me/appointments"),
        admin(&format!("closures/{date}")),
        key(),
    );
    let (booking, closing) = tokio::join!(
        client.idempotent(&path, &idempotency, request),
        owner.put(&closure, json!({})),
    );
    let booked = app.count("SELECT count(*) FROM appointments").await;
    let closed = app.count("SELECT count(*) FROM business_closures").await;
    assert_eq!(booked + closed, 1, "{booking:?} {closing:?}");
    if booked == 1 {
        assert_eq!(closing.1["error"]["code"], "SCHEDULE_CONFLICT");
    } else {
        assert_eq!(booking.1["error"]["code"], "SLOT_UNAVAILABLE");
    }
}
