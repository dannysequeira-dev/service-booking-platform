//! Availability preview and the appointment lifecycle, for customers and staff.

mod booking;
mod notify;
mod view;

use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    routing::{get, post},
    Json, Router,
};
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::{IntoParams, OpenApi, ToSchema};
use uuid::Uuid;

use self::{
    booking::{Actor, Operation},
    view::{AdminAppointment, Filter},
};
use super::{
    access::{perm, Customer, Scope, Staff},
    businesses::{self, BUFFER_MINUTES},
    catalog::public::{self, ServiceItem},
    scheduling::engine::{self, Slot},
};
use crate::{
    app::AppState,
    http::{
        error::{ApiError, ErrorBody},
        extract::{ApiJson, ApiPath, ApiQuery},
    },
    shared::{
        pagination::{self, Page},
        rate_limit,
    },
};

pub use view::Appointment;

/// A client's visits, newest first, optionally limited to one professional.
pub async fn client_history(
    conn: &mut sqlx::PgConnection,
    business_id: Uuid,
    client_id: Uuid,
    professional_id: Option<Uuid>,
    limit: u32,
    after: Option<Uuid>,
) -> Result<Page<Appointment>, ApiError> {
    let filter = Filter {
        client_id: Some(client_id),
        scoped_professional_id: professional_id,
        limit,
        after,
        ..Filter::default()
    };
    let items = view::list(conn, business_id, &filter).await?;
    Ok(pagination::page(items, limit, |a| a.id))
}

pub use booking::{CancelReason, CancelRequest, CreateRequest, OutcomeRequest, RescheduleRequest};

/// Paths are relative to `/api/v1`.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/b/{slug}/public/availability", get(availability))
        .route("/b/{slug}/admin/availability", get(admin_availability))
        .route("/b/{slug}/me/appointments", get(my_list).post(my_create))
        .route("/b/{slug}/me/appointments/{id}", get(my_detail))
        .route(
            "/b/{slug}/me/appointments/{id}/reschedule",
            post(my_reschedule),
        )
        .route("/b/{slug}/me/appointments/{id}/cancel", post(my_cancel))
        .route(
            "/b/{slug}/admin/appointments",
            get(admin_list).post(admin_create),
        )
        .route("/b/{slug}/admin/appointments/{id}", get(admin_detail))
        .route(
            "/b/{slug}/admin/appointments/{id}/reschedule",
            post(admin_reschedule),
        )
        .route(
            "/b/{slug}/admin/appointments/{id}/cancel",
            post(admin_cancel),
        )
        .route(
            "/b/{slug}/admin/appointments/{id}/outcome",
            post(admin_outcome),
        )
}

#[derive(OpenApi)]
#[openapi(paths(
    availability,
    admin_availability,
    my_list,
    my_create,
    my_detail,
    my_reschedule,
    my_cancel,
    admin_list,
    admin_create,
    admin_detail,
    admin_reschedule,
    admin_cancel,
    admin_outcome
))]
pub struct Api;

/// Availability requests per client address per minute.
const AVAILABILITY_LIMIT: i32 = 120;
/// Appointment mutations per account per minute.
const MUTATION_LIMIT: i32 = 30;
const MAX_RANGE_DAYS: i64 = 31;

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(rename_all = "camelCase")]
pub struct AvailabilityQuery {
    /// Ordered, comma-separated service IDs.
    pub service_ids: String,
    pub professional_id: Uuid,
    pub from_local_date: NaiveDate,
    pub to_local_date: NaiveDate,
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(rename_all = "camelCase")]
pub struct RescheduleQuery {
    /// The appointment being moved, so its own block does not hide nearby times.
    pub exclude_appointment_id: Option<Uuid>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Availability {
    pub quote_fingerprint: String,
    pub items: Vec<ServiceItem>,
    pub total_service_minutes: i32,
    pub buffer_minutes: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_price_minor: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub currency: Option<String>,
    pub timezone: String,
    /// Advisory only: no hold is placed.
    pub slots: Vec<Slot>,
}

#[utoipa::path(get, path = "/api/v1/b/{slug}/public/availability", tag = "public",
    operation_id = "getAvailability",
    params(("slug" = String, Path), AvailabilityQuery),
    responses((status = 200, body = Availability), (status = 404, body = ErrorBody),
              (status = 422, body = ErrorBody), (status = 429, body = ErrorBody)))]
async fn availability(
    State(state): State<AppState>,
    ApiPath(slug): ApiPath<String>,
    headers: HeaderMap,
    ApiQuery(query): ApiQuery<AvailabilityQuery>,
) -> Result<Json<Availability>, ApiError> {
    rate_limit::check(
        &state,
        "availability",
        &rate_limit::client_ip(&headers),
        AVAILABILITY_LIMIT,
        60,
    )
    .await?;
    let mut conn = state.pool.acquire().await?;
    let business = businesses::by_slug(&mut conn, &slug).await?;
    quote_and_slots(&state, &mut conn, business.id, query, true, None).await
}

/// Preview for staff: also covers active professionals whose profile is not published.
#[utoipa::path(get, path = "/api/v1/b/{slug}/admin/availability", tag = "appointments",
    operation_id = "getStaffAvailability",
    params(("slug" = String, Path), AvailabilityQuery, RescheduleQuery),
    responses((status = 200, body = Availability), (status = 403, body = ErrorBody),
              (status = 404, body = ErrorBody), (status = 422, body = ErrorBody)))]
async fn admin_availability(
    State(state): State<AppState>,
    staff: Staff,
    ApiQuery(query): ApiQuery<AvailabilityQuery>,
    ApiQuery(moving): ApiQuery<RescheduleQuery>,
) -> Result<Json<Availability>, ApiError> {
    let scope = staff.scope(WRITE.0, WRITE.1)?;
    if own_filter(scope).is_some_and(|own| own != query.professional_id) {
        return Err(ApiError::Forbidden);
    }
    let mut conn = state.pool.acquire().await?;
    let exclude = moving.exclude_appointment_id;
    if let Some(id) = exclude {
        let professional: Uuid = sqlx::query_scalar(
            "SELECT professional_id FROM appointments WHERE business_id = $1 AND id = $2",
        )
        .bind(staff.business.id)
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or(ApiError::NotFound)?;
        if own_filter(scope).is_some_and(|own| own != professional) {
            return Err(ApiError::NotFound);
        }
    }
    quote_and_slots(&state, &mut conn, staff.business.id, query, false, exclude).await
}

async fn quote_and_slots(
    state: &AppState,
    conn: &mut sqlx::PgConnection,
    business_id: Uuid,
    query: AvailabilityQuery,
    published_only: bool,
    exclude: Option<Uuid>,
) -> Result<Json<Availability>, ApiError> {
    let ids = public::parse_service_ids(&query.service_ids)?;
    let range = (query.from_local_date, query.to_local_date);
    let days = (range.1 - range.0).num_days() + 1;
    if !(1..=MAX_RANGE_DAYS).contains(&days) {
        return Err(ApiError::field("toLocalDate", "out_of_range"));
    }
    let policy = businesses::policy(conn, business_id).await?;
    public::check_services(conn, business_id, &ids).await?;
    let offer = public::offer(conn, &policy, query.professional_id, &ids, published_only)
        .await?
        .ok_or(ApiError::NotFound)?;
    let slots = engine::slots(
        conn,
        &policy,
        offer.professional_id,
        range,
        offer.total_minutes.into(),
        Utc::now(),
        exclude,
    )
    .await?;
    let secret = state.config.session_secret.expose().as_bytes();
    Ok(Json(Availability {
        quote_fingerprint: offer.fingerprint(secret, business_id)?,
        items: offer.service_items(),
        total_service_minutes: offer.total_minutes,
        buffer_minutes: BUFFER_MINUTES as i32,
        total_price_minor: offer.total_price.as_ref().map(|p| p.0),
        currency: offer.total_price.map(|p| p.1),
        timezone: policy.timezone.name().to_owned(),
        slots,
    }))
}

async fn throttle(state: &AppState, user_id: Uuid) -> Result<(), ApiError> {
    rate_limit::check(
        state,
        "appointment",
        &user_id.to_string(),
        MUTATION_LIMIT,
        60,
    )
    .await
}

fn idempotency_key(headers: &HeaderMap) -> Result<String, ApiError> {
    headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .filter(|v| (8..=128).contains(&v.len()) && v.bytes().all(|b| b.is_ascii_graphic()))
        .map(str::to_owned)
        .ok_or_else(|| ApiError::field("Idempotency-Key", "required"))
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ListQuery {
    pub status: Option<String>,
    /// Appointments starting at or after this instant (ascending order).
    pub from: Option<DateTime<Utc>>,
    /// Appointments starting before this instant.
    pub to: Option<DateTime<Utc>>,
    pub limit: Option<u32>,
    pub cursor: Option<String>,
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
#[serde(rename_all = "camelCase")]
pub struct AdminListQuery {
    /// Local date in the business timezone; replaces `from` and `to`.
    pub date: Option<NaiveDate>,
    pub professional_id: Option<Uuid>,
    pub service_id: Option<Uuid>,
    pub status: Option<String>,
    pub from: Option<DateTime<Utc>>,
    pub to: Option<DateTime<Utc>>,
    pub limit: Option<u32>,
    pub cursor: Option<String>,
}

fn filter(
    status: Option<String>,
    from: Option<DateTime<Utc>>,
    to: Option<DateTime<Utc>>,
    limit: Option<u32>,
    cursor: Option<String>,
) -> Result<Filter, ApiError> {
    if status
        .as_deref()
        .is_some_and(|s| !["confirmed", "cancelled", "completed", "no_show"].contains(&s))
    {
        return Err(ApiError::field("status", "invalid"));
    }
    let (limit, after) = pagination::PageQuery { limit, cursor }.parts()?;
    Ok(Filter {
        status,
        from,
        to,
        limit,
        after,
        ascending: from.is_some() || to.is_none(),
        ..Filter::default()
    })
}

#[utoipa::path(get, path = "/api/v1/b/{slug}/me/appointments", tag = "customer",
    operation_id = "listMyAppointments",
    params(("slug" = String, Path), ListQuery),
    responses((status = 200, body = Page<Appointment>), (status = 401, body = ErrorBody)))]
async fn my_list(
    State(state): State<AppState>,
    customer: Customer,
    ApiQuery(q): ApiQuery<ListQuery>,
) -> Result<Json<Page<Appointment>>, ApiError> {
    let mut filter = filter(q.status, q.from, q.to, q.limit, q.cursor)?;
    filter.client_id = Some(customer.client_id);
    let mut conn = state.pool.acquire().await?;
    let items = view::list(&mut conn, customer.business.id, &filter).await?;
    Ok(Json(pagination::page(items, filter.limit, |a| a.id)))
}

#[utoipa::path(get, path = "/api/v1/b/{slug}/me/appointments/{id}", tag = "customer",
    operation_id = "getMyAppointment",
    params(("slug" = String, Path), ("id" = Uuid, Path)),
    responses((status = 200, body = Appointment), (status = 404, body = ErrorBody)))]
async fn my_detail(
    State(state): State<AppState>,
    customer: Customer,
    ApiPath((_, id)): ApiPath<(String, Uuid)>,
) -> Result<Json<Appointment>, ApiError> {
    let mut conn = state.pool.acquire().await?;
    let found = view::detail(&mut conn, customer.business.id, id).await?;
    if found.client_id != customer.client_id {
        return Err(ApiError::NotFound);
    }
    Ok(Json(found))
}

async fn my_actor(state: &AppState, customer: &Customer) -> Result<Actor, ApiError> {
    throttle(state, customer.session.user_id).await?;
    Ok(Actor::Customer {
        user_id: customer.session.user_id,
        client_id: customer.client_id,
    })
}

#[utoipa::path(post, path = "/api/v1/b/{slug}/me/appointments", tag = "customer",
    operation_id = "createMyAppointment",
    params(("slug" = String, Path), ("Idempotency-Key" = String, Header)),
    request_body = CreateRequest,
    responses((status = 201, body = Appointment), (status = 403, body = ErrorBody),
              (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
async fn my_create(
    State(state): State<AppState>,
    customer: Customer,
    headers: HeaderMap,
    ApiJson(body): ApiJson<CreateRequest>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let key = idempotency_key(&headers)?;
    if body.client_id.is_some() {
        return Err(ApiError::field("clientId", "invalid"));
    }
    let actor = my_actor(&state, &customer).await?;
    customer.require_bookable(&state).await?;
    let operation = Operation::Create(body);
    let saved = booking::run(&state, customer.business.id, &actor, operation, &key).await?;
    Ok((StatusCode::CREATED, Json(saved)))
}

#[utoipa::path(post, path = "/api/v1/b/{slug}/me/appointments/{id}/reschedule", tag = "customer",
    operation_id = "rescheduleMyAppointment",
    params(("slug" = String, Path), ("id" = Uuid, Path), ("Idempotency-Key" = String, Header)),
    request_body = RescheduleRequest,
    responses((status = 200, body = Appointment), (status = 404, body = ErrorBody),
              (status = 409, body = ErrorBody)))]
async fn my_reschedule(
    State(state): State<AppState>,
    customer: Customer,
    ApiPath((_, id)): ApiPath<(String, Uuid)>,
    headers: HeaderMap,
    ApiJson(body): ApiJson<RescheduleRequest>,
) -> Result<Json<Value>, ApiError> {
    let key = idempotency_key(&headers)?;
    let actor = my_actor(&state, &customer).await?;
    customer.require_bookable(&state).await?;
    let operation = Operation::Reschedule(id, body);
    Ok(Json(
        booking::run(&state, customer.business.id, &actor, operation, &key).await?,
    ))
}

#[utoipa::path(post, path = "/api/v1/b/{slug}/me/appointments/{id}/cancel", tag = "customer",
    operation_id = "cancelMyAppointment",
    params(("slug" = String, Path), ("id" = Uuid, Path), ("Idempotency-Key" = String, Header)),
    request_body = CancelRequest,
    responses((status = 200, body = Appointment), (status = 404, body = ErrorBody),
              (status = 409, body = ErrorBody)))]
async fn my_cancel(
    State(state): State<AppState>,
    customer: Customer,
    ApiPath((_, id)): ApiPath<(String, Uuid)>,
    headers: HeaderMap,
    ApiJson(body): ApiJson<CancelRequest>,
) -> Result<Json<Value>, ApiError> {
    let key = idempotency_key(&headers)?;
    // Cancelling stays possible while newer policies are pending.
    let actor = my_actor(&state, &customer).await?;
    let operation = Operation::Cancel(id, body);
    Ok(Json(
        booking::run(&state, customer.business.id, &actor, operation, &key).await?,
    ))
}

/// Own scope without a linked professional sees nothing.
fn own_filter(scope: Scope) -> Option<Uuid> {
    match scope {
        Scope::All => None,
        Scope::Own { professional_id } => Some(professional_id.unwrap_or(Uuid::nil())),
    }
}

#[utoipa::path(get, path = "/api/v1/b/{slug}/admin/appointments", tag = "appointments",
    operation_id = "listAppointments",
    params(("slug" = String, Path), AdminListQuery),
    responses((status = 200, body = Page<AdminAppointment>), (status = 403, body = ErrorBody)))]
async fn admin_list(
    State(state): State<AppState>,
    staff: Staff,
    ApiQuery(q): ApiQuery<AdminListQuery>,
) -> Result<Json<Page<AdminAppointment>>, ApiError> {
    let scope = staff.scope(perm::APPOINTMENTS_READ_ALL, perm::APPOINTMENTS_READ_OWN)?;
    let mut filter = filter(q.status, q.from, q.to, q.limit, q.cursor)?;
    let mut conn = state.pool.acquire().await?;
    if let Some(date) = q.date {
        let policy = businesses::policy(&mut conn, staff.business.id).await?;
        let day = engine::window(policy.timezone, date, 0, 24 * 60)
            .ok_or_else(|| ApiError::field("date", "invalid"))?;
        filter.from = Some(day.from);
        filter.to = Some(day.to);
        filter.ascending = true;
    }
    filter.professional_id = q.professional_id;
    filter.scoped_professional_id = own_filter(scope);
    filter.service_id = q.service_id;
    let items = view::list(&mut conn, staff.business.id, &filter).await?;
    let page = pagination::page(items, filter.limit, |a| a.id);
    Ok(Json(Page {
        items: view::with_clients(&mut conn, staff.business.id, page.items).await?,
        next_cursor: page.next_cursor,
    }))
}

#[utoipa::path(get, path = "/api/v1/b/{slug}/admin/appointments/{id}", tag = "appointments",
    operation_id = "getAppointment",
    params(("slug" = String, Path), ("id" = Uuid, Path)),
    responses((status = 200, body = AdminAppointment), (status = 404, body = ErrorBody)))]
async fn admin_detail(
    State(state): State<AppState>,
    staff: Staff,
    ApiPath((_, id)): ApiPath<(String, Uuid)>,
) -> Result<Json<AdminAppointment>, ApiError> {
    let scope = staff.scope(perm::APPOINTMENTS_READ_ALL, perm::APPOINTMENTS_READ_OWN)?;
    let mut conn = state.pool.acquire().await?;
    let found = view::detail(&mut conn, staff.business.id, id).await?;
    if own_filter(scope).is_some_and(|own| own != found.professional.id) {
        return Err(ApiError::NotFound);
    }
    let mut items = view::with_clients(&mut conn, staff.business.id, vec![found]).await?;
    items.pop().map(Json).ok_or(ApiError::NotFound)
}

async fn staff_run(
    state: &AppState,
    staff: &Staff,
    (all, own): (&str, &str),
    operation: Operation,
    headers: &HeaderMap,
) -> Result<Value, ApiError> {
    let scope = staff.scope(all, own)?;
    let key = idempotency_key(headers)?;
    throttle(state, staff.user_id).await?;
    let actor = Actor::Staff {
        user_id: staff.user_id,
        only_professional: own_filter(scope),
    };
    booking::run(state, staff.business.id, &actor, operation, &key).await
}

const WRITE: (&str, &str) = (perm::APPOINTMENTS_WRITE_ALL, perm::APPOINTMENTS_WRITE_OWN);
const OUTCOME: (&str, &str) = (
    perm::APPOINTMENTS_OUTCOME_ALL,
    perm::APPOINTMENTS_OUTCOME_OWN,
);

#[utoipa::path(post, path = "/api/v1/b/{slug}/admin/appointments", tag = "appointments",
    operation_id = "createAppointment",
    params(("slug" = String, Path), ("Idempotency-Key" = String, Header)),
    request_body = CreateRequest,
    responses((status = 201, body = Appointment), (status = 403, body = ErrorBody),
              (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
async fn admin_create(
    State(state): State<AppState>,
    staff: Staff,
    headers: HeaderMap,
    ApiJson(body): ApiJson<CreateRequest>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let saved = staff_run(&state, &staff, WRITE, Operation::Create(body), &headers).await?;
    Ok((StatusCode::CREATED, Json(saved)))
}

#[utoipa::path(post, path = "/api/v1/b/{slug}/admin/appointments/{id}/reschedule",
    tag = "appointments", operation_id = "rescheduleAppointment",
    params(("slug" = String, Path), ("id" = Uuid, Path), ("Idempotency-Key" = String, Header)),
    request_body = RescheduleRequest,
    responses((status = 200, body = Appointment), (status = 409, body = ErrorBody)))]
async fn admin_reschedule(
    State(state): State<AppState>,
    staff: Staff,
    ApiPath((_, id)): ApiPath<(String, Uuid)>,
    headers: HeaderMap,
    ApiJson(body): ApiJson<RescheduleRequest>,
) -> Result<Json<Value>, ApiError> {
    let operation = Operation::Reschedule(id, body);
    Ok(Json(
        staff_run(&state, &staff, WRITE, operation, &headers).await?,
    ))
}

#[utoipa::path(post, path = "/api/v1/b/{slug}/admin/appointments/{id}/cancel",
    tag = "appointments", operation_id = "cancelAppointment",
    params(("slug" = String, Path), ("id" = Uuid, Path), ("Idempotency-Key" = String, Header)),
    request_body = CancelRequest,
    responses((status = 200, body = Appointment), (status = 409, body = ErrorBody)))]
async fn admin_cancel(
    State(state): State<AppState>,
    staff: Staff,
    ApiPath((_, id)): ApiPath<(String, Uuid)>,
    headers: HeaderMap,
    ApiJson(body): ApiJson<CancelRequest>,
) -> Result<Json<Value>, ApiError> {
    let operation = Operation::Cancel(id, body);
    Ok(Json(
        staff_run(&state, &staff, WRITE, operation, &headers).await?,
    ))
}

#[utoipa::path(post, path = "/api/v1/b/{slug}/admin/appointments/{id}/outcome",
    tag = "appointments", operation_id = "recordAppointmentOutcome",
    params(("slug" = String, Path), ("id" = Uuid, Path), ("Idempotency-Key" = String, Header)),
    request_body = OutcomeRequest,
    responses((status = 200, body = Appointment), (status = 409, body = ErrorBody)))]
async fn admin_outcome(
    State(state): State<AppState>,
    staff: Staff,
    ApiPath((_, id)): ApiPath<(String, Uuid)>,
    headers: HeaderMap,
    ApiJson(body): ApiJson<OutcomeRequest>,
) -> Result<Json<Value>, ApiError> {
    let operation = Operation::Outcome(id, body);
    Ok(Json(
        staff_run(&state, &staff, OUTCOME, operation, &headers).await?,
    ))
}
