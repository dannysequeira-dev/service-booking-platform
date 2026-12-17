//! Read models. The customer shape carries no contact data at all.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{http::error::ApiError, modules::catalog::public::ServiceItem};

#[derive(Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Person {
    pub id: Uuid,
    pub display_name: String,
}

#[derive(Serialize, ToSchema)]
pub struct NotificationState {
    pub channel: String,
    /// `queued`, `sent`, `failed`, `unknown`, `skipped` or `cancelled`.
    pub status: String,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    #[serde(rename = "type")]
    pub event_type: String,
    pub version: i32,
    pub occurred_at: DateTime<Utc>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Appointment {
    pub id: Uuid,
    #[serde(skip)]
    pub client_id: Uuid,
    pub version: i32,
    pub status: String,
    pub items: Vec<ServiceItem>,
    pub professional: Person,
    pub start_at: DateTime<Utc>,
    pub service_end_at: DateTime<Utc>,
    pub blocked_until_at: DateTime<Utc>,
    pub total_service_minutes: i32,
    pub buffer_minutes: i32,
    pub timezone: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_price_minor: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub currency: Option<String>,
    pub notifications: Vec<NotificationState>,
    /// Detail views only.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub events: Vec<Event>,
}

/// Staff view: adds who the appointment is for, without address or contact data.
#[derive(Serialize, ToSchema)]
pub struct AdminAppointment {
    #[serde(flatten)]
    pub appointment: Appointment,
    pub client: Person,
}

#[derive(Default)]
pub struct Filter {
    pub client_id: Option<Uuid>,
    pub professional_id: Option<Uuid>,
    /// Imposed by an `own` permission scope.
    pub scoped_professional_id: Option<Uuid>,
    pub service_id: Option<Uuid>,
    pub status: Option<String>,
    pub from: Option<DateTime<Utc>>,
    pub to: Option<DateTime<Utc>>,
    pub ascending: bool,
    pub limit: u32,
    pub after: Option<Uuid>,
}

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    client_id: Uuid,
    professional_id: Uuid,
    professional_name: String,
    version: i32,
    status: String,
    start_at: DateTime<Utc>,
    end_at: DateTime<Utc>,
    blocked_end_at: DateTime<Utc>,
    total_service_minutes: i32,
    buffer_minutes: i32,
    timezone: String,
    total_price_minor: Option<i64>,
    currency: Option<String>,
}

const COLUMNS: &str = "a.id, a.client_id, a.professional_id, a.professional_name, a.version,
    a.status, a.start_at, a.end_at, a.blocked_end_at, a.total_service_minutes, a.buffer_minutes,
    a.timezone, a.total_price_minor, a.currency::text AS currency";

async fn hydrate(
    conn: &mut PgConnection,
    business_id: Uuid,
    rows: Vec<Row>,
) -> Result<Vec<Appointment>, ApiError> {
    let ids: Vec<Uuid> = rows.iter().map(|r| r.id).collect();
    type ItemRow = (Uuid, Uuid, String, i32, Option<i64>, Option<String>);
    let item_rows: Vec<ItemRow> = sqlx::query_as(
        "SELECT appointment_id, service_id, service_name_snapshot, duration_minutes_snapshot,
                price_minor_snapshot, currency_snapshot::text
         FROM appointment_items WHERE business_id = $1 AND appointment_id = ANY($2)
         ORDER BY appointment_id, position",
    )
    .bind(business_id)
    .bind(&ids)
    .fetch_all(&mut *conn)
    .await?;
    let mut items: HashMap<Uuid, Vec<ServiceItem>> = HashMap::new();
    for (appointment, service_id, service_name, duration_minutes, price_minor, currency) in
        item_rows
    {
        items.entry(appointment).or_default().push(ServiceItem {
            service_id,
            service_name,
            duration_minutes,
            price_minor,
            currency,
        });
    }
    // Delivery state of the message for the current version; reminders are not shown.
    let jobs: Vec<(Uuid, String, String)> = sqlx::query_as(
        "SELECT j.appointment_id, j.channel,
                CASE j.state WHEN 'processing' THEN 'queued' WHEN 'delivered' THEN 'sent'
                             ELSE j.state END
         FROM notification_jobs j
         JOIN appointments a ON a.business_id = j.business_id AND a.id = j.appointment_id
         WHERE j.business_id = $1 AND j.appointment_id = ANY($2)
           AND j.appointment_version = a.version AND j.event_type <> 'appointment.reminder'
         ORDER BY j.channel",
    )
    .bind(business_id)
    .bind(&ids)
    .fetch_all(conn)
    .await?;
    let mut notifications: HashMap<Uuid, Vec<NotificationState>> = HashMap::new();
    for (appointment, channel, status) in jobs {
        notifications
            .entry(appointment)
            .or_default()
            .push(NotificationState { channel, status });
    }
    Ok(rows
        .into_iter()
        .map(|r| Appointment {
            items: items.remove(&r.id).unwrap_or_default(),
            notifications: notifications.remove(&r.id).unwrap_or_default(),
            events: Vec::new(),
            id: r.id,
            client_id: r.client_id,
            version: r.version,
            status: r.status,
            professional: Person {
                id: r.professional_id,
                display_name: r.professional_name,
            },
            start_at: r.start_at,
            service_end_at: r.end_at,
            blocked_until_at: r.blocked_end_at,
            total_service_minutes: r.total_service_minutes,
            buffer_minutes: r.buffer_minutes,
            timezone: r.timezone,
            total_price_minor: r.total_price_minor,
            currency: r.currency,
        })
        .collect())
}

/// Returns up to `limit + 1` rows, keyset-ordered by `(start_at, id)`.
pub async fn list(
    conn: &mut PgConnection,
    business_id: Uuid,
    filter: &Filter,
) -> Result<Vec<Appointment>, ApiError> {
    let (op, dir) = if filter.ascending {
        (">", "ASC")
    } else {
        ("<", "DESC")
    };
    let rows: Vec<Row> = sqlx::query_as(&format!(
        "SELECT {COLUMNS} FROM appointments a
         WHERE a.business_id = $1
           AND ($2::uuid IS NULL OR a.client_id = $2)
           AND ($3::uuid IS NULL OR a.professional_id = $3)
           AND ($4::uuid IS NULL OR a.professional_id = $4)
           AND ($5::uuid IS NULL OR EXISTS (SELECT 1 FROM appointment_items i
                WHERE i.business_id = a.business_id AND i.appointment_id = a.id
                  AND i.service_id = $5))
           AND ($6::text IS NULL OR a.status = $6)
           AND ($7::timestamptz IS NULL OR a.start_at >= $7)
           AND ($8::timestamptz IS NULL OR a.start_at < $8)
           AND ($9::uuid IS NULL OR (a.start_at, a.id) {op}
                (SELECT start_at, id FROM appointments WHERE business_id = $1 AND id = $9))
         ORDER BY a.start_at {dir}, a.id {dir} LIMIT $10"
    ))
    .bind(business_id)
    .bind(filter.client_id)
    .bind(filter.professional_id)
    .bind(filter.scoped_professional_id)
    .bind(filter.service_id)
    .bind(&filter.status)
    .bind(filter.from)
    .bind(filter.to)
    .bind(filter.after)
    .bind(i64::from(filter.limit) + 1)
    .fetch_all(&mut *conn)
    .await?;
    hydrate(conn, business_id, rows).await
}

/// One appointment with its customer-safe history.
pub async fn detail(
    conn: &mut PgConnection,
    business_id: Uuid,
    id: Uuid,
) -> Result<Appointment, ApiError> {
    let row: Row = sqlx::query_as(&format!(
        "SELECT {COLUMNS} FROM appointments a WHERE a.business_id = $1 AND a.id = $2"
    ))
    .bind(business_id)
    .bind(id)
    .fetch_one(&mut *conn)
    .await?;
    let mut appointment = hydrate(conn, business_id, vec![row])
        .await?
        .pop()
        .ok_or(ApiError::NotFound)?;
    appointment.events = sqlx::query_as(
        "SELECT event_type, version, occurred_at, customer_visible_reason AS reason
         FROM appointment_events WHERE business_id = $1 AND appointment_id = $2
         ORDER BY version",
    )
    .bind(business_id)
    .bind(id)
    .fetch_all(conn)
    .await?;
    Ok(appointment)
}

pub async fn with_clients(
    conn: &mut PgConnection,
    business_id: Uuid,
    appointments: Vec<Appointment>,
) -> Result<Vec<AdminAppointment>, ApiError> {
    let ids: Vec<Uuid> = appointments.iter().map(|a| a.client_id).collect();
    let names: HashMap<Uuid, String> = sqlx::query_as::<_, (Uuid, String)>(
        "SELECT id, display_name FROM clients WHERE business_id = $1 AND id = ANY($2)",
    )
    .bind(business_id)
    .bind(&ids)
    .fetch_all(conn)
    .await?
    .into_iter()
    .collect();
    Ok(appointments
        .into_iter()
        .map(|appointment| AdminAppointment {
            client: Person {
                id: appointment.client_id,
                display_name: names
                    .get(&appointment.client_id)
                    .cloned()
                    .unwrap_or_default(),
            },
            appointment,
        })
        .collect())
}
