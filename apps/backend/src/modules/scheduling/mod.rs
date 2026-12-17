//! Weekly hours, date overrides and business closures.

pub mod engine;

use axum::{
    extract::State,
    http::StatusCode,
    routing::{get, put},
    Json, Router,
};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use utoipa::{OpenApi, ToSchema};
use uuid::Uuid;

use super::{
    access::{perm, Scope, Staff},
    audit,
    businesses::{self, Policy},
};
use crate::{
    app::AppState,
    http::{
        error::{ApiError, ErrorBody},
        extract::{ApiJson, ApiPath, ApiQuery},
    },
    shared::{
        pagination::{self, Page, PageQuery},
        validate::Errors,
    },
};

/// Paths are relative to `/api/v1`.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/b/{slug}/admin/professionals/{id}/schedule", get(schedule))
        .route(
            "/b/{slug}/admin/professionals/{id}/weekly-hours",
            put(set_weekly),
        )
        .route(
            "/b/{slug}/admin/professionals/{id}/overrides/{localDate}",
            put(set_override).delete(delete_override),
        )
        .route("/b/{slug}/admin/closures", get(closures))
        .route(
            "/b/{slug}/admin/closures/{localDate}",
            put(set_closure).delete(delete_closure),
        )
}

#[derive(OpenApi)]
#[openapi(paths(
    schedule,
    set_weekly,
    set_override,
    delete_override,
    closures,
    set_closure,
    delete_closure
))]
pub struct Api;

/// Local wall-clock `HH:MM`, half-open; `24:00` is the end of the day.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct Interval {
    pub from: String,
    pub to: String,
}

fn minute(value: &str) -> Option<i32> {
    let (h, m) = value.split_once(':')?;
    if h.len() != 2 || m.len() != 2 || !value.bytes().all(|b| b.is_ascii_digit() || b == b':') {
        return None;
    }
    let (h, m): (i32, i32) = (h.parse().ok()?, m.parse().ok()?);
    ((h < 24 && m < 60) || (h == 24 && m == 0)).then_some(h * 60 + m)
}

fn clock(minute: i32) -> String {
    format!("{:02}:{:02}", minute / 60, minute % 60)
}

fn interval((from, to): (i32, i32)) -> Interval {
    Interval {
        from: clock(from),
        to: clock(to),
    }
}

/// Sorted minute pairs; rejects malformed, empty and overlapping intervals.
fn parse(errors: &mut Errors, field: &str, intervals: &[Interval]) -> Vec<(i32, i32)> {
    let mut parsed = Vec::with_capacity(intervals.len());
    if intervals.len() > 12 {
        errors.add(field, "too_many");
        return parsed;
    }
    for item in intervals {
        match (minute(&item.from), minute(&item.to)) {
            (Some(from), Some(to)) if from < to => parsed.push((from, to)),
            _ => errors.add(field, "invalid"),
        }
    }
    parsed.sort_unstable();
    if parsed.windows(2).any(|w| w[0].1 > w[1].0) {
        errors.add(field, "overlap");
    }
    parsed
}

const READ: (&str, &str) = (perm::SCHEDULE_READ_ALL, perm::SCHEDULE_READ_OWN);
const WRITE: (&str, &str) = (perm::SCHEDULE_WRITE_ALL, perm::SCHEDULE_WRITE_OWN);
const LOCK: &str = "FOR NO KEY UPDATE";

/// 404 for a foreign or unknown professional, 403 for one outside the caller's scope.
async fn lock_professional(
    conn: &mut PgConnection,
    staff: &Staff,
    id: Uuid,
    (all, own): (&str, &str),
    lock: &'static str,
) -> Result<i32, ApiError> {
    let scope = staff.scope(all, own)?;
    let version: Option<i32> = sqlx::query_scalar(&format!(
        "SELECT schedule_version FROM professionals WHERE business_id = $1 AND id = $2 {lock}"
    ))
    .bind(staff.business.id)
    .bind(id)
    .fetch_optional(conn)
    .await?;
    let version = version.ok_or(ApiError::NotFound)?;
    match scope {
        Scope::Own { professional_id } if professional_id != Some(id) => Err(ApiError::Forbidden),
        _ => Ok(version),
    }
}

/// Affected IDs are only disclosed to staff who may read appointments.
pub fn conflict(staff: &Staff, professional_id: Option<Uuid>, ids: Vec<Uuid>) -> ApiError {
    let allowed = staff.has(perm::APPOINTMENTS_READ_ALL)
        || (staff.has(perm::APPOINTMENTS_READ_OWN)
            && professional_id.is_some()
            && staff.professional_id == professional_id);
    ApiError::ScheduleConflict(if allowed { ids } else { Vec::new() })
}

async fn reject_stranded(
    conn: &mut PgConnection,
    staff: &Staff,
    policy: &Policy,
    professional_id: Option<Uuid>,
    on: Option<NaiveDate>,
) -> Result<(), ApiError> {
    let ids = engine::stranded(conn, policy, professional_id, on).await?;
    if ids.is_empty() {
        Ok(())
    } else {
        Err(conflict(staff, professional_id, ids))
    }
}

#[derive(Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct Day {
    /// ISO weekday, 1 = Monday.
    pub weekday: i16,
    pub intervals: Vec<Interval>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Override {
    pub local_date: NaiveDate,
    pub closed: bool,
    pub intervals: Vec<Interval>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Schedule {
    pub professional_id: Uuid,
    /// Send back as `expectedVersion` when replacing weekly hours.
    pub version: i32,
    pub timezone: String,
    pub weekly: Vec<Day>,
    /// Exceptions from today on.
    pub overrides: Vec<Override>,
}

#[utoipa::path(get, path = "/api/v1/b/{slug}/admin/professionals/{id}/schedule", tag = "schedule",
    operation_id = "getSchedule",
    params(("slug" = String, Path), ("id" = Uuid, Path)),
    responses((status = 200, body = Schedule), (status = 403, body = ErrorBody),
              (status = 404, body = ErrorBody)))]
async fn schedule(
    State(state): State<AppState>,
    staff: Staff,
    ApiPath((_, id)): ApiPath<(String, Uuid)>,
) -> Result<Json<Schedule>, ApiError> {
    let mut conn = state.pool.acquire().await?;
    let version = lock_professional(&mut conn, &staff, id, READ, "").await?;
    let policy = businesses::policy(&mut conn, staff.business.id).await?;
    let hours: Vec<(i16, i32, i32)> = sqlx::query_as(
        "SELECT weekday, opens_minute, closes_minute FROM weekly_hours
         WHERE business_id = $1 AND professional_id = $2 ORDER BY weekday, opens_minute",
    )
    .bind(staff.business.id)
    .bind(id)
    .fetch_all(&mut *conn)
    .await?;
    let mut weekly: Vec<Day> = Vec::new();
    for (weekday, from, to) in hours {
        match weekly.last_mut().filter(|d| d.weekday == weekday) {
            Some(day) => day.intervals.push(interval((from, to))),
            None => weekly.push(Day {
                weekday,
                intervals: vec![interval((from, to))],
            }),
        }
    }
    let today = chrono::Utc::now()
        .with_timezone(&policy.timezone)
        .date_naive();
    let rows: Vec<(NaiveDate, bool, Option<i32>, Option<i32>)> = sqlx::query_as(
        "SELECT o.local_date, o.closed, i.from_minute, i.to_minute FROM schedule_overrides o
         LEFT JOIN override_intervals i ON i.business_id = o.business_id AND i.override_id = o.id
         WHERE o.business_id = $1 AND o.professional_id = $2 AND o.local_date >= $3
         ORDER BY o.local_date, i.from_minute",
    )
    .bind(staff.business.id)
    .bind(id)
    .bind(today)
    .fetch_all(&mut *conn)
    .await?;
    let mut overrides: Vec<Override> = Vec::new();
    for (local_date, closed, from, to) in rows {
        if overrides.last().is_none_or(|o| o.local_date != local_date) {
            overrides.push(Override {
                local_date,
                closed,
                intervals: Vec::new(),
            });
        }
        if let (Some(last), Some(from), Some(to)) = (overrides.last_mut(), from, to) {
            last.intervals.push(interval((from, to)));
        }
    }
    Ok(Json(Schedule {
        professional_id: id,
        version,
        timezone: policy.timezone.name().to_owned(),
        weekly,
        overrides,
    }))
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WeeklyRequest {
    pub expected_version: i32,
    /// Replaces the whole week; an omitted day is closed.
    pub days: Vec<Day>,
}

async fn bump_schedule(
    conn: &mut PgConnection,
    staff: &Staff,
    professional_id: Uuid,
    action: &str,
) -> Result<(), ApiError> {
    sqlx::query(
        "UPDATE professionals SET schedule_version = schedule_version + 1, updated_at = now()
         WHERE business_id = $1 AND id = $2",
    )
    .bind(staff.business.id)
    .bind(professional_id)
    .execute(&mut *conn)
    .await?;
    audit::record(
        conn,
        staff.business.id,
        Some(staff.user_id),
        action,
        "professional",
        professional_id,
        json!({}),
    )
    .await?;
    Ok(())
}

#[utoipa::path(put, path = "/api/v1/b/{slug}/admin/professionals/{id}/weekly-hours",
    tag = "schedule", operation_id = "setWeeklyHours",
    params(("slug" = String, Path), ("id" = Uuid, Path)), request_body = WeeklyRequest,
    responses((status = 204), (status = 403, body = ErrorBody), (status = 409, body = ErrorBody),
              (status = 422, body = ErrorBody)))]
async fn set_weekly(
    State(state): State<AppState>,
    staff: Staff,
    ApiPath((_, id)): ApiPath<(String, Uuid)>,
    ApiJson(body): ApiJson<WeeklyRequest>,
) -> Result<StatusCode, ApiError> {
    let mut errors = Errors::default();
    let mut days: Vec<(i16, Vec<(i32, i32)>)> = Vec::new();
    for day in &body.days {
        if !(1..=7).contains(&day.weekday) || days.iter().any(|(d, _)| *d == day.weekday) {
            errors.add("days.weekday", "invalid");
        }
        let intervals = parse(&mut errors, "days.intervals", &day.intervals);
        days.push((day.weekday, intervals));
    }
    errors.finish()?;
    let mut tx = state.pool.begin().await?;
    let policy = businesses::lock_shared(&mut tx, staff.business.id).await?;
    let version = lock_professional(&mut tx, &staff, id, WRITE, LOCK).await?;
    if version != body.expected_version {
        return Err(ApiError::VersionConflict);
    }
    sqlx::query("DELETE FROM weekly_hours WHERE business_id = $1 AND professional_id = $2")
        .bind(staff.business.id)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    for (weekday, intervals) in days {
        for (from, to) in intervals {
            sqlx::query(
                "INSERT INTO weekly_hours
                     (business_id, professional_id, weekday, opens_minute, closes_minute)
                 VALUES ($1, $2, $3, $4, $5)",
            )
            .bind(staff.business.id)
            .bind(id)
            .bind(weekday)
            .bind(from)
            .bind(to)
            .execute(&mut *tx)
            .await?;
        }
    }
    reject_stranded(&mut tx, &staff, &policy, Some(id), None).await?;
    bump_schedule(&mut tx, &staff, id, "schedule.weekly_replaced").await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct OverrideRequest {
    pub closed: bool,
    #[serde(default)]
    pub intervals: Vec<Interval>,
}

#[utoipa::path(put, path = "/api/v1/b/{slug}/admin/professionals/{id}/overrides/{localDate}",
    tag = "schedule", operation_id = "setScheduleOverride",
    params(("slug" = String, Path), ("id" = Uuid, Path), ("localDate" = NaiveDate, Path)),
    request_body = OverrideRequest,
    responses((status = 204), (status = 403, body = ErrorBody), (status = 409, body = ErrorBody),
              (status = 422, body = ErrorBody)))]
async fn set_override(
    State(state): State<AppState>,
    staff: Staff,
    ApiPath((_, id, date)): ApiPath<(String, Uuid, NaiveDate)>,
    ApiJson(body): ApiJson<OverrideRequest>,
) -> Result<StatusCode, ApiError> {
    let mut errors = Errors::default();
    let intervals = parse(&mut errors, "intervals", &body.intervals);
    if body.closed != body.intervals.is_empty() {
        errors.add("intervals", "invalid");
    }
    errors.finish()?;
    let mut tx = state.pool.begin().await?;
    let policy = businesses::lock_shared(&mut tx, staff.business.id).await?;
    lock_professional(&mut tx, &staff, id, WRITE, LOCK).await?;
    remove_override(&mut tx, staff.business.id, id, date).await?;
    let override_id: Uuid = sqlx::query_scalar(
        "INSERT INTO schedule_overrides (business_id, professional_id, local_date, closed)
         VALUES ($1, $2, $3, $4) RETURNING id",
    )
    .bind(staff.business.id)
    .bind(id)
    .bind(date)
    .bind(body.closed)
    .fetch_one(&mut *tx)
    .await?;
    for (from, to) in intervals {
        sqlx::query(
            "INSERT INTO override_intervals (business_id, override_id, from_minute, to_minute)
             VALUES ($1, $2, $3, $4)",
        )
        .bind(staff.business.id)
        .bind(override_id)
        .bind(from)
        .bind(to)
        .execute(&mut *tx)
        .await?;
    }
    reject_stranded(&mut tx, &staff, &policy, Some(id), Some(date)).await?;
    bump_schedule(&mut tx, &staff, id, "schedule.override_set").await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn remove_override(
    conn: &mut PgConnection,
    business_id: Uuid,
    professional_id: Uuid,
    date: NaiveDate,
) -> sqlx::Result<u64> {
    Ok(sqlx::query(
        "DELETE FROM schedule_overrides
         WHERE business_id = $1 AND professional_id = $2 AND local_date = $3",
    )
    .bind(business_id)
    .bind(professional_id)
    .bind(date)
    .execute(conn)
    .await?
    .rows_affected())
}

#[utoipa::path(delete, path = "/api/v1/b/{slug}/admin/professionals/{id}/overrides/{localDate}",
    tag = "schedule", operation_id = "deleteScheduleOverride",
    params(("slug" = String, Path), ("id" = Uuid, Path), ("localDate" = NaiveDate, Path)),
    responses((status = 204), (status = 404, body = ErrorBody), (status = 409, body = ErrorBody)))]
async fn delete_override(
    State(state): State<AppState>,
    staff: Staff,
    ApiPath((_, id, date)): ApiPath<(String, Uuid, NaiveDate)>,
) -> Result<StatusCode, ApiError> {
    let mut tx = state.pool.begin().await?;
    let policy = businesses::lock_shared(&mut tx, staff.business.id).await?;
    lock_professional(&mut tx, &staff, id, WRITE, LOCK).await?;
    if remove_override(&mut tx, staff.business.id, id, date).await? == 0 {
        return Err(ApiError::NotFound);
    }
    reject_stranded(&mut tx, &staff, &policy, Some(id), Some(date)).await?;
    bump_schedule(&mut tx, &staff, id, "schedule.override_removed").await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Closure {
    pub id: Uuid,
    pub local_date: NaiveDate,
    pub reason: String,
}

#[utoipa::path(get, path = "/api/v1/b/{slug}/admin/closures", tag = "schedule",
    operation_id = "listClosures",
    params(("slug" = String, Path), PageQuery),
    responses((status = 200, body = Page<Closure>), (status = 403, body = ErrorBody)))]
async fn closures(
    State(state): State<AppState>,
    staff: Staff,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> Result<Json<Page<Closure>>, ApiError> {
    staff.require(perm::SCHEDULE_READ_ALL)?;
    let (limit, after) = query.parts()?;
    let items: Vec<Closure> = sqlx::query_as(
        "SELECT id, local_date, reason FROM business_closures
         WHERE business_id = $1 AND ($2::uuid IS NULL OR local_date >
               (SELECT local_date FROM business_closures WHERE business_id = $1 AND id = $2))
         ORDER BY local_date LIMIT $3",
    )
    .bind(staff.business.id)
    .bind(after)
    .bind(i64::from(limit) + 1)
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(pagination::page(items, limit, |c| c.id)))
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ClosureRequest {
    #[serde(default)]
    pub reason: String,
}

#[utoipa::path(put, path = "/api/v1/b/{slug}/admin/closures/{localDate}", tag = "schedule",
    operation_id = "setClosure",
    params(("slug" = String, Path), ("localDate" = NaiveDate, Path)),
    request_body = ClosureRequest,
    responses((status = 204), (status = 403, body = ErrorBody), (status = 409, body = ErrorBody)))]
async fn set_closure(
    State(state): State<AppState>,
    staff: Staff,
    ApiPath((_, date)): ApiPath<(String, NaiveDate)>,
    ApiJson(body): ApiJson<ClosureRequest>,
) -> Result<StatusCode, ApiError> {
    staff.require(perm::SCHEDULE_WRITE_ALL)?;
    let reason = body.reason.trim();
    if reason.chars().count() > 500 || reason.chars().any(char::is_control) {
        return Err(ApiError::field("reason", "invalid"));
    }
    let mut tx = state.pool.begin().await?;
    let policy = businesses::lock_exclusive(&mut tx, staff.business.id).await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO business_closures (business_id, local_date, reason) VALUES ($1, $2, $3)
         ON CONFLICT (business_id, local_date) DO UPDATE SET reason = $3 RETURNING id",
    )
    .bind(staff.business.id)
    .bind(date)
    .bind(reason)
    .fetch_one(&mut *tx)
    .await?;
    reject_stranded(&mut tx, &staff, &policy, None, Some(date)).await?;
    audit::record(
        &mut tx,
        staff.business.id,
        Some(staff.user_id),
        "schedule.closure_set",
        "business_closure",
        id,
        json!({ "localDate": date }),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(delete, path = "/api/v1/b/{slug}/admin/closures/{localDate}", tag = "schedule",
    operation_id = "deleteClosure",
    params(("slug" = String, Path), ("localDate" = NaiveDate, Path)),
    responses((status = 204), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
async fn delete_closure(
    State(state): State<AppState>,
    staff: Staff,
    ApiPath((_, date)): ApiPath<(String, NaiveDate)>,
) -> Result<StatusCode, ApiError> {
    staff.require(perm::SCHEDULE_WRITE_ALL)?;
    let mut tx = state.pool.begin().await?;
    businesses::lock_exclusive(&mut tx, staff.business.id).await?;
    let id: Uuid = sqlx::query_scalar(
        "DELETE FROM business_closures WHERE business_id = $1 AND local_date = $2 RETURNING id",
    )
    .bind(staff.business.id)
    .bind(date)
    .fetch_one(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        staff.business.id,
        Some(staff.user_id),
        "schedule.closure_removed",
        "business_closure",
        id,
        json!({ "localDate": date }),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
