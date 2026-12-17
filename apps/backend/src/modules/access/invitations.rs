//! Staff invitations: issue (owner), and accept by the invited mailbox.

use axum::{
    extract::State,
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

use super::{perm, OptionalSession, Staff};
use crate::{
    app::AppState,
    config::Config,
    http::{
        csrf,
        error::{ApiError, ErrorBody},
        extract::{ApiJson, ApiPath, ApiQuery},
    },
    modules::{
        audit,
        identity::{accounts, password, sessions},
        notifications::{self, Email},
    },
    shared::{
        crypto,
        pagination::{self, Page, PageQuery},
        rate_limit,
        validate::{normalize_email, Errors},
    },
};

const LIFETIME_HOURS: i64 = 72;

/// Revokes any pending invitation for the address, stores a new hash and its mail job.
pub async fn issue(
    conn: &mut PgConnection,
    config: &Config,
    business_id: Uuid,
    business_name: &str,
    email: &str,
    created_by: Uuid,
    role_ids: &[Uuid],
) -> Result<(Uuid, DateTime<Utc>), ApiError> {
    let normalized = normalize_email(email);
    sqlx::query(
        "UPDATE staff_invitations SET revoked_at = now() WHERE business_id = $1
         AND normalized_email = $2 AND accepted_at IS NULL AND revoked_at IS NULL",
    )
    .bind(business_id)
    .bind(&normalized)
    .execute(&mut *conn)
    .await?;
    let token = crypto::random_token();
    let expires_at = Utc::now() + Duration::hours(LIFETIME_HOURS);
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO staff_invitations
             (business_id, normalized_email, token_hash, created_by_membership_id, expires_at)
         VALUES ($1, $2, $3, $4, $5) RETURNING id",
    )
    .bind(business_id)
    .bind(&normalized)
    .bind(crypto::hash(&token))
    .bind(created_by)
    .bind(expires_at)
    .fetch_one(&mut *conn)
    .await?;
    for role_id in role_ids {
        sqlx::query(
            "INSERT INTO staff_invitation_roles (business_id, invitation_id, role_id)
             VALUES ($1, $2, $3)",
        )
        .bind(business_id)
        .bind(id)
        .bind(role_id)
        .execute(&mut *conn)
        .await?;
    }
    notifications::enqueue_email(
        conn,
        config,
        Email {
            event_type: notifications::STAFF_INVITE,
            business_id: Some(business_id),
            user_id: None,
            recipient: email,
            payload: json!({ "business": business_name }),
            dedupe_key: format!("invite:{id}"),
            secret: Some((&token, expires_at)),
        },
    )
    .await?;
    Ok((id, expires_at))
}

/// Role IDs must all belong to this business and not be protected system roles.
pub async fn check_roles(
    conn: &mut PgConnection,
    business_id: Uuid,
    role_ids: &mut Vec<Uuid>,
) -> Result<(), ApiError> {
    role_ids.sort_unstable();
    role_ids.dedup();
    let found: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM roles WHERE business_id = $1 AND id = ANY($2) AND NOT protected",
    )
    .bind(business_id)
    .bind(&role_ids[..])
    .fetch_one(conn)
    .await?;
    if found != role_ids.len() as i64 {
        return Err(ApiError::field("roleIds", "invalid"));
    }
    Ok(())
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InvitationRequest {
    email: String,
    role_ids: Vec<Uuid>,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Invitation {
    pub id: Uuid,
    pub email: String,
    pub expires_at: DateTime<Utc>,
    /// `pending`, `expired`, `accepted` or `revoked`.
    pub status: String,
    pub role_ids: Vec<Uuid>,
}

#[utoipa::path(post, path = "/api/v1/b/{slug}/admin/invitations", tag = "team",
    params(("slug" = String, Path)), request_body = InvitationRequest,
    responses((status = 201, body = Invitation), (status = 403, body = ErrorBody),
              (status = 422, body = ErrorBody)))]
pub async fn create(
    State(state): State<AppState>,
    staff: Staff,
    ApiJson(body): ApiJson<InvitationRequest>,
) -> Result<(StatusCode, Json<Invitation>), ApiError> {
    staff.require(perm::TEAM_MANAGE)?;
    staff.require_owner()?;
    let subject = staff.user_id.to_string();
    rate_limit::check(&state, "invite", &subject, 30, 3600).await?;
    let mut errors = Errors::default();
    let email = errors.email("email", &body.email);
    errors.finish()?;
    let mut role_ids = body.role_ids;
    let business_id = staff.business.id;
    let mut tx = state.pool.begin().await?;
    check_roles(&mut tx, business_id, &mut role_ids).await?;
    let member: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM memberships m JOIN users u ON u.id = m.user_id
                        WHERE m.business_id = $1 AND u.email_normalized = $2)",
    )
    .bind(business_id)
    .bind(normalize_email(&email))
    .fetch_one(&mut *tx)
    .await?;
    if member {
        return Err(ApiError::field("email", "already_member"));
    }
    let (id, expires_at) = issue(
        &mut tx,
        &state.config,
        business_id,
        &staff.business.display_name,
        &email,
        staff.membership_id,
        &role_ids,
    )
    .await?;
    audit::record(
        &mut tx,
        business_id,
        Some(staff.user_id),
        "invitation.created",
        "invitation",
        id,
        json!({ "roleIds": role_ids }),
    )
    .await?;
    tx.commit().await?;
    let invitation = Invitation {
        id,
        email: normalize_email(&email),
        expires_at,
        status: "pending".to_owned(),
        role_ids,
    };
    Ok((StatusCode::CREATED, Json(invitation)))
}

#[utoipa::path(get, path = "/api/v1/b/{slug}/admin/invitations", tag = "team",
    operation_id = "listInvitations",
    params(("slug" = String, Path), PageQuery),
    responses((status = 200, body = Page<Invitation>), (status = 403, body = ErrorBody)))]
pub async fn list(
    State(state): State<AppState>,
    staff: Staff,
    ApiQuery(query): ApiQuery<PageQuery>,
) -> Result<Json<Page<Invitation>>, ApiError> {
    staff.require(perm::TEAM_MANAGE)?;
    staff.require_owner()?;
    let (limit, after) = query.parts()?;
    let items: Vec<Invitation> = sqlx::query_as(
        "SELECT i.id, i.normalized_email AS email, i.expires_at,
                CASE WHEN i.accepted_at IS NOT NULL THEN 'accepted'
                     WHEN i.revoked_at IS NOT NULL THEN 'revoked'
                     WHEN i.expires_at <= now() THEN 'expired' ELSE 'pending' END AS status,
                ARRAY(SELECT role_id FROM staff_invitation_roles r
                      WHERE r.business_id = i.business_id AND r.invitation_id = i.id) AS role_ids
         FROM staff_invitations i
         WHERE i.business_id = $1 AND ($2::uuid IS NULL OR (i.created_at, i.id) >
               (SELECT created_at, id FROM staff_invitations WHERE business_id = $1 AND id = $2))
         ORDER BY i.created_at, i.id LIMIT $3",
    )
    .bind(staff.business.id)
    .bind(after)
    .bind(i64::from(limit) + 1)
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(pagination::page(items, limit, |i| i.id)))
}

#[utoipa::path(post, path = "/api/v1/b/{slug}/admin/invitations/{id}/revoke", tag = "team",
    params(("slug" = String, Path), ("id" = Uuid, Path)),
    responses((status = 204), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn revoke(
    State(state): State<AppState>,
    staff: Staff,
    ApiPath(path): ApiPath<(String, Uuid)>,
) -> Result<StatusCode, ApiError> {
    let id = path.1;
    staff.require(perm::TEAM_MANAGE)?;
    staff.require_owner()?;
    let mut tx = state.pool.begin().await?;
    let revoked = sqlx::query(
        "UPDATE staff_invitations SET revoked_at = COALESCE(revoked_at, now())
         WHERE business_id = $1 AND id = $2 AND accepted_at IS NULL",
    )
    .bind(staff.business.id)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    if revoked.rows_affected() == 0 {
        return Err(ApiError::NotFound);
    }
    audit::record(
        &mut tx,
        staff.business.id,
        Some(staff.user_id),
        "invitation.revoked",
        "invitation",
        id,
        json!({}),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AcceptRequest {
    token: String,
    /// Names and password are required only when the invited mailbox has no verified account.
    #[serde(default)]
    given_names: Option<String>,
    #[serde(default)]
    family_names: Option<String>,
    #[serde(default)]
    password: Option<String>,
}

/// A verified account must be signed in and match the invited address. Without a
/// verified account the emailed token proves the mailbox, and names plus a
/// password create it (no address: staff onboarding is separate).
#[utoipa::path(post, path = "/api/v1/auth/accept-invite", tag = "auth",
    request_body = AcceptRequest,
    responses((status = 204), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
              (status = 422, body = ErrorBody), (status = 429, body = ErrorBody)))]
pub async fn accept(
    State(state): State<AppState>,
    headers: HeaderMap,
    OptionalSession(session): OptionalSession,
    ApiJson(body): ApiJson<AcceptRequest>,
) -> Result<Response, ApiError> {
    let ip = rate_limit::client_ip(&headers);
    rate_limit::check(&state, "token.ip", &ip, 30, 900).await?;
    let mut tx = state.pool.begin().await?;
    let invite: Option<(Uuid, Uuid, String)> = sqlx::query_as(
        "SELECT id, business_id, normalized_email FROM staff_invitations
         WHERE token_hash = $1 AND accepted_at IS NULL AND revoked_at IS NULL AND expires_at > now()
         FOR UPDATE",
    )
    .bind(crypto::hash(&body.token))
    .fetch_optional(&mut *tx)
    .await?;
    let (invitation_id, business_id, email) =
        invite.ok_or_else(|| ApiError::field("token", "invalid"))?;
    let existing: Option<(Uuid, bool, String)> = sqlx::query_as(
        "SELECT id, email_verified_at IS NOT NULL, status FROM users
         WHERE email_normalized = $1 FOR UPDATE",
    )
    .bind(&email)
    .fetch_optional(&mut *tx)
    .await?;
    if existing.as_ref().is_some_and(|u| u.2 == "suspended") {
        return Err(ApiError::Forbidden);
    }
    let signed_in = existing.as_ref().is_some_and(|u| u.1);
    let user_id = match existing {
        Some((user_id, true, _)) => match session {
            Some(session) if session.user_id == user_id => user_id,
            Some(_) => return Err(ApiError::Forbidden),
            None => return Err(ApiError::Unauthenticated),
        },
        unverified => {
            let mut errors = Errors::default();
            let given = errors.text("givenNames", body.given_names.as_deref().unwrap_or(""), 120);
            let family = errors.text(
                "familyNames",
                body.family_names.as_deref().unwrap_or(""),
                120,
            );
            let secret = body.password.unwrap_or_default();
            errors.new_password("password", &secret);
            errors.finish()?;
            let password_hash = password::hash(secret).await?;
            let user_id =
                match unverified {
                    Some((user_id, _, _)) => user_id,
                    None => sqlx::query_scalar(
                        "INSERT INTO users (email, email_normalized) VALUES ($1, $1) RETURNING id",
                    )
                    .bind(&email)
                    .fetch_one(&mut *tx)
                    .await?,
                };
            sqlx::query("UPDATE users SET display_name = $2, updated_at = now() WHERE id = $1")
                .bind(user_id)
                .bind(format!("{given} {family}"))
                .execute(&mut *tx)
                .await?;
            accounts::set_password(&mut tx, user_id, &password_hash).await?;
            let proof = accounts::Proof::Mailbox;
            accounts::activate(&mut tx, &state.config, user_id, proof).await?;
            sessions::revoke_user(&mut tx, user_id).await?;
            user_id
        }
    };
    // A suspended member stays suspended: an invitation never reactivates it.
    let membership_id: Uuid = sqlx::query_scalar(
        "INSERT INTO memberships (business_id, user_id, status) VALUES ($1, $2, 'active')
         ON CONFLICT (business_id, user_id) DO UPDATE SET status = 'active', updated_at = now()
         WHERE memberships.status <> 'suspended'
         RETURNING id",
    )
    .bind(business_id)
    .bind(user_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(ApiError::Forbidden)?;
    sqlx::query(
        "INSERT INTO member_roles (business_id, membership_id, role_id)
         SELECT business_id, $3, role_id FROM staff_invitation_roles
         WHERE business_id = $1 AND invitation_id = $2
         ON CONFLICT DO NOTHING",
    )
    .bind(business_id)
    .bind(invitation_id)
    .bind(membership_id)
    .execute(&mut *tx)
    .await?;
    sqlx::query("UPDATE staff_invitations SET accepted_at = now() WHERE id = $1")
        .bind(invitation_id)
        .execute(&mut *tx)
        .await?;
    audit::record(
        &mut tx,
        business_id,
        Some(user_id),
        "invitation.accepted",
        "membership",
        membership_id,
        json!({}),
    )
    .await?;
    // Staff access is a privilege change: the signed-in browser gets a new session.
    let rotated = match csrf::cookie(&headers, csrf::SESSION_COOKIE) {
        Some(previous) if signed_in => {
            let session = sessions::create(&mut tx, &state, user_id).await?;
            Some((previous.to_owned(), session))
        }
        _ => None,
    };
    tx.commit().await?;
    let mut response = StatusCode::NO_CONTENT.into_response();
    if let Some((previous, session)) = rotated {
        sessions::revoke_token(&state.pool, &previous).await?;
        let max_age = state.config.session_absolute_hours * 3600;
        let cookie = csrf::set_cookie(csrf::SESSION_COOKIE, &session.token, max_age)?;
        response.headers_mut().append(header::SET_COOKIE, cookie);
    }
    Ok(response)
}
