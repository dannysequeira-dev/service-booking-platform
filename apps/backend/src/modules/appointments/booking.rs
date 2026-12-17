//! The only writer of appointments. One transaction per operation, in this order:
//! idempotency claim, then locks in the order business -> professionals (sorted by
//! ID) -> client -> appointment; then header, items, event and outbox. The database
//! exclusion constraint is the final collision guard (`23P01` -> `SLOT_UNAVAILABLE`).

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

use super::{notify, view};
use crate::{
    app::AppState,
    http::error::ApiError,
    modules::{
        audit,
        businesses::{self, Policy, BUFFER_MINUTES},
        catalog::public::{self, Offer},
        notifications::{APPOINTMENT_CANCELLED, APPOINTMENT_CONFIRMED, APPOINTMENT_RESCHEDULED},
        scheduling::engine,
    },
};

/// Unknown fields (duration, price, end, buffer) are rejected.
#[derive(Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreateRequest {
    /// Staff bookings only; customers always book for themselves.
    pub client_id: Option<Uuid>,
    pub service_ids: Vec<Uuid>,
    pub professional_id: Uuid,
    pub start_at: DateTime<Utc>,
    pub quote_fingerprint: String,
}

#[derive(Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RescheduleRequest {
    pub professional_id: Uuid,
    pub start_at: DateTime<Utc>,
    pub quote_fingerprint: String,
    pub expected_version: i32,
}

#[derive(Clone, Copy, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum CancelReason {
    ScheduleConflict,
    NoLongerNeeded,
    Other,
}

impl CancelReason {
    fn code(self) -> &'static str {
        match self {
            Self::ScheduleConflict => "schedule_conflict",
            Self::NoLongerNeeded => "no_longer_needed",
            Self::Other => "other",
        }
    }
}

#[derive(Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CancelRequest {
    pub expected_version: i32,
    pub reason_category: Option<CancelReason>,
    /// Shown to the customer; staff only.
    pub customer_visible_reason: Option<String>,
}

#[derive(Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OutcomeRequest {
    /// `completed` or `no_show`.
    pub outcome: String,
    pub expected_version: i32,
}

#[derive(Serialize)]
pub enum Operation {
    Create(CreateRequest),
    Reschedule(Uuid, RescheduleRequest),
    Cancel(Uuid, CancelRequest),
    Outcome(Uuid, OutcomeRequest),
}

pub enum Actor {
    Customer {
        user_id: Uuid,
        client_id: Uuid,
    },
    Staff {
        user_id: Uuid,
        /// Set for `own` permission scope (nil when no professional is linked).
        only_professional: Option<Uuid>,
    },
}

impl Actor {
    fn user_id(&self) -> Uuid {
        match self {
            Self::Customer { user_id, .. } | Self::Staff { user_id, .. } => *user_id,
        }
    }

    fn allows(&self, client_id: Uuid, professional_id: Uuid) -> bool {
        match self {
            Self::Customer { client_id: own, .. } => *own == client_id,
            Self::Staff {
                only_professional, ..
            } => only_professional.is_none_or(|p| p == professional_id),
        }
    }

    fn operation_name(&self, operation: &Operation) -> String {
        let who = match self {
            Self::Customer { .. } => "me",
            Self::Staff { .. } => "admin",
        };
        let what = match operation {
            Operation::Create(_) => "create",
            Operation::Reschedule(..) => "reschedule",
            Operation::Cancel(..) => "cancel",
            Operation::Outcome(..) => "outcome",
        };
        format!("{who}.appointment.{what}")
    }
}

struct Current {
    client_id: Uuid,
    professional_id: Uuid,
    status: String,
    version: i32,
    start_at: DateTime<Utc>,
}

async fn current(
    conn: &mut PgConnection,
    business_id: Uuid,
    id: Uuid,
    lock: &'static str,
) -> Result<Current, ApiError> {
    let row: Option<(Uuid, Uuid, String, i32, DateTime<Utc>)> = sqlx::query_as(&format!(
        "SELECT client_id, professional_id, status, version, start_at
         FROM appointments WHERE business_id = $1 AND id = $2 {lock}"
    ))
    .bind(business_id)
    .bind(id)
    .fetch_optional(conn)
    .await?;
    let (client_id, professional_id, status, version, start_at) = row.ok_or(ApiError::NotFound)?;
    Ok(Current {
        client_id,
        professional_id,
        status,
        version,
        start_at,
    })
}

async fn lock_professionals(
    conn: &mut PgConnection,
    business_id: Uuid,
    ids: &[Uuid],
) -> sqlx::Result<()> {
    sqlx::query(
        "SELECT id FROM professionals WHERE business_id = $1 AND id = ANY($2)
         ORDER BY id FOR NO KEY UPDATE",
    )
    .bind(business_id)
    .bind(ids)
    .fetch_all(conn)
    .await?;
    Ok(())
}

/// Share lock on the client, after the professionals and before the appointment:
/// archiving or anonymizing (row update) cannot interleave with this transaction.
async fn lock_client(
    conn: &mut PgConnection,
    business_id: Uuid,
    client_id: Uuid,
) -> sqlx::Result<Option<String>> {
    sqlx::query_scalar("SELECT status FROM clients WHERE business_id = $1 AND id = $2 FOR SHARE")
        .bind(business_id)
        .bind(client_id)
        .fetch_optional(conn)
        .await
}

/// New or moved visits need an active client.
async fn require_active_client(
    conn: &mut PgConnection,
    business_id: Uuid,
    client_id: Uuid,
) -> Result<(), ApiError> {
    match lock_client(conn, business_id, client_id).await?.as_deref() {
        Some("active") => Ok(()),
        _ => Err(ApiError::field("clientId", "invalid")),
    }
}

/// Locks in order and returns the appointment this actor may change.
async fn lock_appointment(
    conn: &mut PgConnection,
    business_id: Uuid,
    actor: &Actor,
    id: Uuid,
    target_professional: Option<Uuid>,
    expected_version: i32,
) -> Result<Current, ApiError> {
    let seen = current(conn, business_id, id, "").await?;
    if !actor.allows(seen.client_id, seen.professional_id) {
        return Err(ApiError::NotFound);
    }
    let mut professionals = vec![seen.professional_id];
    professionals.extend(target_professional);
    lock_professionals(conn, business_id, &professionals).await?;
    lock_client(conn, business_id, seen.client_id).await?;
    let locked = current(conn, business_id, id, "FOR UPDATE").await?;
    if locked.version != expected_version || locked.professional_id != seen.professional_id {
        return Err(ApiError::VersionConflict);
    }
    if locked.status != "confirmed" {
        return Err(ApiError::InvalidTransition);
    }
    Ok(locked)
}

/// Customers may change a booking only before the cancellation cutoff.
fn check_cutoff(policy: &Policy, actor: &Actor, start_at: DateTime<Utc>) -> Result<(), ApiError> {
    let cutoff = Duration::minutes(policy.cancellation_cutoff_minutes.into());
    if matches!(actor, Actor::Customer { .. }) && Utc::now() > start_at - cutoff {
        return Err(ApiError::InvalidTransition);
    }
    Ok(())
}

/// Revalidates the offer, the quote and the requested start under the locks.
async fn accept_offer(
    conn: &mut PgConnection,
    state: &AppState,
    policy: &Policy,
    actor: &Actor,
    (professional_id, service_ids): (Uuid, &[Uuid]),
    (start_at, quote): (DateTime<Utc>, &str),
    exclude: Option<Uuid>,
) -> Result<Offer, ApiError> {
    public::check_services(conn, policy.id, service_ids).await?;
    // Staff may also book an active professional whose profile is not published.
    let published_only = matches!(actor, Actor::Customer { .. });
    let offer = public::offer(conn, policy, professional_id, service_ids, published_only)
        .await?
        .ok_or_else(|| ApiError::field("professionalId", "ineligible"))?;
    let secret = state.config.session_secret.expose().as_bytes();
    if offer.fingerprint(secret, policy.id)? != quote {
        return Err(ApiError::QuoteChanged);
    }
    let date = start_at.with_timezone(&policy.timezone).date_naive();
    let open = engine::slots(
        conn,
        policy,
        professional_id,
        (date, date),
        offer.total_minutes.into(),
        Utc::now(),
        exclude,
    )
    .await?;
    if !open.iter().any(|slot| slot.start_at == start_at) {
        return Err(ApiError::SlotUnavailable);
    }
    Ok(offer)
}

struct Times {
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    blocked_end: DateTime<Utc>,
}

fn times(start: DateTime<Utc>, offer: &Offer) -> Times {
    let end = start + Duration::minutes(offer.total_minutes.into());
    Times {
        start,
        end,
        blocked_end: end + Duration::minutes(BUFFER_MINUTES),
    }
}

async fn insert_items(
    conn: &mut PgConnection,
    business_id: Uuid,
    appointment_id: Uuid,
    offer: &Offer,
) -> sqlx::Result<()> {
    for (position, item) in (1_i32..).zip(&offer.items) {
        sqlx::query(
            "INSERT INTO appointment_items (business_id, appointment_id, service_id, position,
                 service_name_snapshot, duration_minutes_snapshot, price_minor_snapshot,
                 currency_snapshot, service_version, professional_service_version)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
        )
        .bind(business_id)
        .bind(appointment_id)
        .bind(item.item.service_id)
        .bind(position)
        .bind(&item.item.service_name)
        .bind(item.item.duration_minutes)
        .bind(item.item.price_minor)
        .bind(&item.item.currency)
        .bind(item.service_version)
        .bind(item.assignment_version)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// Safe schedule/status summary for history: IDs and times only.
async fn summary(conn: &mut PgConnection, business_id: Uuid, id: Uuid) -> sqlx::Result<Value> {
    sqlx::query_scalar(
        "SELECT jsonb_build_object('status', a.status, 'professionalId', a.professional_id,
             'startAt', a.start_at, 'serviceEndAt', a.end_at,
             'items', (SELECT jsonb_agg(jsonb_build_object('serviceId', i.service_id,
                           'durationMinutes', i.duration_minutes_snapshot) ORDER BY i.position)
                       FROM appointment_items i
                       WHERE i.business_id = a.business_id AND i.appointment_id = a.id))
         FROM appointments a WHERE a.business_id = $1 AND a.id = $2",
    )
    .bind(business_id)
    .bind(id)
    .fetch_one(conn)
    .await
}

struct Recorded<'a> {
    event_type: &'a str,
    before: Option<Value>,
    reason_category: Option<&'a str>,
    visible_reason: Option<&'a str>,
}

impl<'a> Recorded<'a> {
    fn new(event_type: &'a str, before: Option<Value>) -> Self {
        Self {
            event_type,
            before,
            reason_category: None,
            visible_reason: None,
        }
    }
}

async fn record_event(
    conn: &mut PgConnection,
    business_id: Uuid,
    actor: &Actor,
    id: Uuid,
    version: i32,
    event: Recorded<'_>,
) -> sqlx::Result<()> {
    let after = summary(conn, business_id, id).await?;
    sqlx::query(
        "INSERT INTO appointment_events (business_id, appointment_id, version, event_type,
             actor_user_id, before_data, after_data, internal_reason_category,
             customer_visible_reason)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
    )
    .bind(business_id)
    .bind(id)
    .bind(version)
    .bind(event.event_type)
    .bind(actor.user_id())
    .bind(event.before)
    .bind(after)
    .bind(event.reason_category)
    .bind(event.visible_reason)
    .execute(&mut *conn)
    .await?;
    audit::record(
        conn,
        business_id,
        Some(actor.user_id()),
        &format!("appointment.{}", event.event_type),
        "appointment",
        id,
        json!({ "version": version }),
    )
    .await
}

async fn create(
    conn: &mut PgConnection,
    state: &AppState,
    policy: &Policy,
    actor: &Actor,
    request: &CreateRequest,
) -> Result<Uuid, ApiError> {
    let client_id = match actor {
        Actor::Customer { client_id, .. } => *client_id,
        Actor::Staff { .. } => request
            .client_id
            .ok_or_else(|| ApiError::field("clientId", "required"))?,
    };
    if !actor.allows(client_id, request.professional_id) {
        return Err(ApiError::Forbidden);
    }
    lock_professionals(conn, policy.id, &[request.professional_id]).await?;
    require_active_client(conn, policy.id, client_id).await?;
    // Own-scope staff may only book clients already assigned to them.
    if let Actor::Staff {
        only_professional: Some(professional),
        ..
    } = actor
    {
        let assigned: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM appointments WHERE business_id = $1 AND client_id = $2
                 AND professional_id = $3 AND status <> 'cancelled')",
        )
        .bind(policy.id)
        .bind(client_id)
        .bind(professional)
        .fetch_one(&mut *conn)
        .await?;
        if !assigned {
            return Err(ApiError::field("clientId", "invalid"));
        }
    }
    let offer = accept_offer(
        conn,
        state,
        policy,
        actor,
        (request.professional_id, &request.service_ids),
        (request.start_at, &request.quote_fingerprint),
        None,
    )
    .await?;
    let at = times(request.start_at, &offer);
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO appointments (business_id, client_id, professional_id, start_at, end_at,
             blocked_start_at, blocked_end_at, total_service_minutes, buffer_minutes, timezone,
             professional_name, total_price_minor, currency, created_by_user_id)
         VALUES ($1, $2, $3, $4, $5, $4, $6, $7, $8, $9, $10, $11, $12, $13) RETURNING id",
    )
    .bind(policy.id)
    .bind(client_id)
    .bind(offer.professional_id)
    .bind(at.start)
    .bind(at.end)
    .bind(at.blocked_end)
    .bind(offer.total_minutes)
    .bind(BUFFER_MINUTES as i32)
    .bind(policy.timezone.name())
    .bind(&offer.professional_name)
    .bind(offer.total_price.as_ref().map(|p| p.0))
    .bind(offer.total_price.as_ref().map(|p| &p.1))
    .bind(actor.user_id())
    .fetch_one(&mut *conn)
    .await?;
    insert_items(conn, policy.id, id, &offer).await?;
    let event = Recorded::new("created", None);
    record_event(conn, policy.id, actor, id, 1, event).await?;
    let change = notify::Change {
        policy,
        appointment_id: id,
        version: 1,
        client_id,
        start_at: at.start,
    };
    notify::enqueue(conn, &state.config, &change, APPOINTMENT_CONFIRMED).await?;
    Ok(id)
}

async fn reschedule(
    conn: &mut PgConnection,
    state: &AppState,
    policy: &Policy,
    actor: &Actor,
    id: Uuid,
    request: &RescheduleRequest,
) -> Result<(), ApiError> {
    let target = request.professional_id;
    let version = request.expected_version;
    let found = lock_appointment(conn, policy.id, actor, id, Some(target), version).await?;
    if !actor.allows(found.client_id, target) {
        return Err(ApiError::Forbidden);
    }
    check_cutoff(policy, actor, found.start_at)?;
    require_active_client(conn, policy.id, found.client_id).await?;
    // The bundle and its order never change here.
    let service_ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT service_id FROM appointment_items WHERE business_id = $1 AND appointment_id = $2
         ORDER BY position",
    )
    .bind(policy.id)
    .bind(id)
    .fetch_all(&mut *conn)
    .await?;
    let offer = accept_offer(
        conn,
        state,
        policy,
        actor,
        (target, &service_ids),
        (request.start_at, &request.quote_fingerprint),
        Some(id),
    )
    .await?;
    let before = summary(conn, policy.id, id).await?;
    let at = times(request.start_at, &offer);
    let version = found.version + 1;
    sqlx::query(
        "UPDATE appointments SET professional_id = $3, start_at = $4, end_at = $5,
             blocked_start_at = $4, blocked_end_at = $6, total_service_minutes = $7,
             timezone = $8, professional_name = $9, total_price_minor = $10, currency = $11,
             version = $12, updated_at = now()
         WHERE business_id = $1 AND id = $2",
    )
    .bind(policy.id)
    .bind(id)
    .bind(target)
    .bind(at.start)
    .bind(at.end)
    .bind(at.blocked_end)
    .bind(offer.total_minutes)
    .bind(policy.timezone.name())
    .bind(&offer.professional_name)
    .bind(offer.total_price.as_ref().map(|p| p.0))
    .bind(offer.total_price.as_ref().map(|p| &p.1))
    .bind(version)
    .execute(&mut *conn)
    .await?;
    sqlx::query("DELETE FROM appointment_items WHERE business_id = $1 AND appointment_id = $2")
        .bind(policy.id)
        .bind(id)
        .execute(&mut *conn)
        .await?;
    insert_items(conn, policy.id, id, &offer).await?;
    let event = Recorded::new("rescheduled", Some(before));
    record_event(conn, policy.id, actor, id, version, event).await?;
    notify::obsolete(conn, policy.id, id).await?;
    let change = notify::Change {
        policy,
        appointment_id: id,
        version,
        client_id: found.client_id,
        start_at: at.start,
    };
    notify::enqueue(conn, &state.config, &change, APPOINTMENT_RESCHEDULED).await?;
    Ok(())
}

async fn cancel(
    conn: &mut PgConnection,
    state: &AppState,
    policy: &Policy,
    actor: &Actor,
    id: Uuid,
    request: &CancelRequest,
) -> Result<(), ApiError> {
    let category = request.reason_category.map(CancelReason::code);
    let visible = request
        .customer_visible_reason
        .as_deref()
        .map(str::trim)
        .filter(|r| !r.is_empty());
    if visible.is_some_and(|r| {
        matches!(actor, Actor::Customer { .. })
            || r.chars().count() > 500
            || r.chars().any(char::is_control)
    }) {
        return Err(ApiError::field("customerVisibleReason", "invalid"));
    }
    let version = request.expected_version;
    let found = lock_appointment(conn, policy.id, actor, id, None, version).await?;
    check_cutoff(policy, actor, found.start_at)?;
    let before = summary(conn, policy.id, id).await?;
    let version = found.version + 1;
    sqlx::query(
        "UPDATE appointments SET status = 'cancelled', cancelled_at = now(),
             cancelled_by_user_id = $3, cancellation_category = $4, customer_visible_reason = $5,
             version = $6, updated_at = now()
         WHERE business_id = $1 AND id = $2",
    )
    .bind(policy.id)
    .bind(id)
    .bind(actor.user_id())
    .bind(category)
    .bind(visible)
    .bind(version)
    .execute(&mut *conn)
    .await?;
    let event = Recorded {
        event_type: "cancelled",
        before: Some(before),
        reason_category: category,
        visible_reason: visible,
    };
    record_event(conn, policy.id, actor, id, version, event).await?;
    notify::obsolete(conn, policy.id, id).await?;
    let change = notify::Change {
        policy,
        appointment_id: id,
        version,
        client_id: found.client_id,
        start_at: found.start_at,
    };
    notify::enqueue(conn, &state.config, &change, APPOINTMENT_CANCELLED).await?;
    Ok(())
}

/// Recording an outcome never moves or shortens the protected interval.
async fn outcome(
    conn: &mut PgConnection,
    policy: &Policy,
    actor: &Actor,
    id: Uuid,
    request: &OutcomeRequest,
) -> Result<(), ApiError> {
    let status = match request.outcome.as_str() {
        "completed" => "completed",
        "no_show" => "no_show",
        _ => return Err(ApiError::field("outcome", "invalid")),
    };
    let version = request.expected_version;
    let found = lock_appointment(conn, policy.id, actor, id, None, version).await?;
    if found.start_at > Utc::now() {
        return Err(ApiError::InvalidTransition);
    }
    let before = summary(conn, policy.id, id).await?;
    let version = found.version + 1;
    sqlx::query(
        "UPDATE appointments SET status = $3, outcome_at = now(), outcome_by_user_id = $4,
             version = $5, updated_at = now()
         WHERE business_id = $1 AND id = $2",
    )
    .bind(policy.id)
    .bind(id)
    .bind(status)
    .bind(actor.user_id())
    .bind(version)
    .execute(&mut *conn)
    .await?;
    let event = Recorded::new(status, Some(before));
    record_event(conn, policy.id, actor, id, version, event).await?;
    notify::obsolete(conn, policy.id, id).await?;
    Ok(())
}

struct Claim<'a> {
    business_id: Uuid,
    user_id: Uuid,
    operation: &'a str,
    key: &'a str,
}

/// Claims the key. `Some` is the stored response of an earlier identical request.
/// A concurrent holder of the same key makes the insert wait until it finishes.
async fn claim(
    conn: &mut PgConnection,
    claim: &Claim<'_>,
    hash: &[u8],
) -> Result<Option<Value>, ApiError> {
    sqlx::query(
        "DELETE FROM idempotency_keys WHERE business_id = $1 AND actor_user_id = $2
             AND operation = $3 AND key = $4 AND expires_at <= now()",
    )
    .bind(claim.business_id)
    .bind(claim.user_id)
    .bind(claim.operation)
    .bind(claim.key)
    .execute(&mut *conn)
    .await?;
    let claimed = sqlx::query(
        "INSERT INTO idempotency_keys
             (business_id, actor_user_id, operation, key, request_hash, expires_at)
         VALUES ($1, $2, $3, $4, $5, now() + interval '48 hours')
         ON CONFLICT (business_id, actor_user_id, operation, key) DO NOTHING",
    )
    .bind(claim.business_id)
    .bind(claim.user_id)
    .bind(claim.operation)
    .bind(claim.key)
    .bind(hash)
    .execute(&mut *conn)
    .await?
    .rows_affected();
    if claimed == 1 {
        return Ok(None);
    }
    let (stored, body): (Vec<u8>, Option<Value>) = sqlx::query_as(
        "SELECT request_hash, result_body FROM idempotency_keys
         WHERE business_id = $1 AND actor_user_id = $2 AND operation = $3 AND key = $4",
    )
    .bind(claim.business_id)
    .bind(claim.user_id)
    .bind(claim.operation)
    .bind(claim.key)
    .fetch_one(conn)
    .await?;
    match body {
        Some(body) if stored == hash => Ok(Some(body)),
        _ => Err(ApiError::IdempotencyConflict),
    }
}

/// A replay is only returned while the caller may still see that appointment.
async fn authorize_replay(
    conn: &mut PgConnection,
    business_id: Uuid,
    actor: &Actor,
    body: &Value,
) -> Result<(), ApiError> {
    let id = body["id"]
        .as_str()
        .and_then(|id| Uuid::parse_str(id).ok())
        .ok_or(ApiError::NotFound)?;
    let found = current(conn, business_id, id, "").await?;
    if actor.allows(found.client_id, found.professional_id) {
        Ok(())
    } else {
        Err(ApiError::NotFound)
    }
}

pub async fn run(
    state: &AppState,
    business_id: Uuid,
    actor: &Actor,
    operation: Operation,
    key: &str,
) -> Result<Value, ApiError> {
    let name = actor.operation_name(&operation);
    let canonical = serde_json::to_vec(&operation)
        .map_err(|_| ApiError::Internal(anyhow::anyhow!("request not serializable")))?;
    let hash = Sha256::digest(canonical).to_vec();
    let claimed = Claim {
        business_id,
        user_id: actor.user_id(),
        operation: &name,
        key,
    };
    let mut tx = state.pool.begin().await?;
    if let Some(body) = claim(&mut tx, &claimed, &hash).await? {
        authorize_replay(&mut tx, business_id, actor, &body).await?;
        return Ok(body);
    }
    let policy = businesses::lock_shared(&mut tx, business_id).await?;
    let (id, status) = match &operation {
        Operation::Create(request) => (
            create(&mut tx, state, &policy, actor, request).await?,
            201_i16,
        ),
        Operation::Reschedule(id, request) => {
            reschedule(&mut tx, state, &policy, actor, *id, request).await?;
            (*id, 200)
        }
        Operation::Cancel(id, request) => {
            cancel(&mut tx, state, &policy, actor, *id, request).await?;
            (*id, 200)
        }
        Operation::Outcome(id, request) => {
            outcome(&mut tx, &policy, actor, *id, request).await?;
            (*id, 200)
        }
    };
    let saved = serde_json::to_value(view::detail(&mut tx, business_id, id).await?)
        .map_err(|_| ApiError::Internal(anyhow::anyhow!("response not serializable")))?;
    sqlx::query(
        "UPDATE idempotency_keys SET result_reference = $5, result_status = $6, result_body = $7
         WHERE business_id = $1 AND actor_user_id = $2 AND operation = $3 AND key = $4",
    )
    .bind(business_id)
    .bind(actor.user_id())
    .bind(&name)
    .bind(key)
    .bind(id)
    .bind(status)
    .bind(&saved)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(saved)
}
