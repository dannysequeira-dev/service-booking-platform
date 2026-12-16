//! Authentication extractors and permission + business scope. Deny by default.
//!
//! Permissions are read fresh from the database on every request, so role and
//! status changes apply to existing sessions.

use std::collections::{BTreeSet, HashMap};

use axum::{
    extract::{FromRequestParts, Path},
    http::request::Parts,
};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    app::AppState,
    http::{csrf, error::ApiError},
    modules::{
        businesses::{self, Business},
        identity::sessions::{self, Session},
        legal,
    },
};

/// Permission keys seeded by migration 0002.
pub mod perm {
    pub const APPOINTMENTS_READ_ALL: &str = "appointments.read.all";
    pub const APPOINTMENTS_READ_OWN: &str = "appointments.read.own";
    pub const APPOINTMENTS_WRITE_ALL: &str = "appointments.write.all";
    pub const APPOINTMENTS_WRITE_OWN: &str = "appointments.write.own";
    pub const APPOINTMENTS_OUTCOME_ALL: &str = "appointments.outcome.all";
    pub const APPOINTMENTS_OUTCOME_OWN: &str = "appointments.outcome.own";
    pub const SCHEDULE_READ_ALL: &str = "schedule.read.all";
    pub const SCHEDULE_READ_OWN: &str = "schedule.read.own";
    pub const SCHEDULE_WRITE_ALL: &str = "schedule.write.all";
    pub const SCHEDULE_WRITE_OWN: &str = "schedule.write.own";
    pub const CATALOG_READ: &str = "catalog.read";
    pub const CATALOG_WRITE: &str = "catalog.write";
    pub const CLIENTS_READ_ALL: &str = "clients.read.all";
    pub const CLIENTS_READ_ASSIGNED: &str = "clients.read.assigned";
    pub const CLIENTS_WRITE_ALL: &str = "clients.write.all";
    pub const CLIENTS_NOTES_READ_ALL: &str = "clients.notes.read.all";
    pub const CLIENTS_NOTES_READ_ASSIGNED: &str = "clients.notes.read.assigned";
    pub const CLIENTS_NOTES_WRITE_ALL: &str = "clients.notes.write.all";
    pub const CLIENTS_NOTES_WRITE_ASSIGNED: &str = "clients.notes.write.assigned";
    pub const TEAM_READ: &str = "team.read";
    pub const TEAM_MANAGE: &str = "team.manage";
    pub const ROLES_MANAGE: &str = "roles.manage";
    pub const SETTINGS_READ: &str = "settings.read";
    pub const SETTINGS_WRITE: &str = "settings.write";
    pub const NOTIFICATIONS_READ: &str = "notifications.read";
    pub const NOTIFICATIONS_RETRY: &str = "notifications.retry";
    pub const PRIVACY_MANAGE: &str = "privacy.manage";
    pub const LEGAL_PUBLISH: &str = "legal.publish";
    pub const AUDIT_READ: &str = "audit.read";
}

/// The system owner holds the whole catalog; others get the union of their roles,
/// never an owner-only key.
pub async fn permissions_of(
    pool: &PgPool,
    membership_id: Uuid,
    owner: bool,
) -> sqlx::Result<BTreeSet<String>> {
    let keys: Vec<String> = sqlx::query_scalar(
        "SELECT key FROM permissions WHERE $2
         UNION
         SELECT rp.permission_key FROM member_roles mr
         JOIN role_permissions rp ON rp.business_id = mr.business_id AND rp.role_id = mr.role_id
         JOIN permissions p ON p.key = rp.permission_key AND NOT p.owner_only
         WHERE mr.membership_id = $1",
    )
    .bind(membership_id)
    .bind(owner)
    .fetch_all(pool)
    .await?;
    Ok(keys.into_iter().collect())
}

async fn session_of(parts: &Parts, state: &AppState) -> Result<Option<Session>, ApiError> {
    match csrf::cookie(&parts.headers, csrf::SESSION_COOKIE) {
        Some(token) => sessions::load(state, token).await,
        None => Ok(None),
    }
}

async fn verified(parts: &Parts, state: &AppState) -> Result<Session, ApiError> {
    let session = session_of(parts, state)
        .await?
        .ok_or(ApiError::Unauthenticated)?;
    if !session.email_verified {
        return Err(ApiError::EmailUnverified);
    }
    Ok(session)
}

/// Business named by the `{slug}` path segment.
async fn business_of(parts: &mut Parts, state: &AppState) -> Result<Business, ApiError> {
    let Path(params) = Path::<HashMap<String, String>>::from_request_parts(parts, state)
        .await
        .map_err(|_| ApiError::NotFound)?;
    let slug = params.get("slug").ok_or(ApiError::NotFound)?;
    let mut conn = state.pool.acquire().await?;
    businesses::by_slug(&mut conn, slug).await
}

/// Any live session, including a limited (unverified) one.
pub struct CurrentSession(pub Session);

impl FromRequestParts<AppState> for CurrentSession {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        session_of(parts, state)
            .await?
            .map(Self)
            .ok_or(ApiError::Unauthenticated)
    }
}

pub struct OptionalSession(pub Option<Session>);

impl FromRequestParts<AppState> for OptionalSession {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        session_of(parts, state).await.map(Self)
    }
}

/// Live session with a verified email.
pub struct VerifiedUser(pub Session);

impl FromRequestParts<AppState> for VerifiedUser {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        verified(parts, state).await.map(Self)
    }
}

/// Which rows an operation may touch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    All,
    /// Only the professional linked to this membership; `None` means no rows.
    Own {
        professional_id: Option<Uuid>,
    },
}

/// Active member of the business named by `{slug}`. Non-members get `NOT_FOUND`.
pub struct Staff {
    pub business: Business,
    pub user_id: Uuid,
    pub membership_id: Uuid,
    pub owner: bool,
    /// Professional linked to this membership, derived from the database.
    pub professional_id: Option<Uuid>,
    permissions: BTreeSet<String>,
}

impl Staff {
    pub fn has(&self, permission: &str) -> bool {
        self.permissions.contains(permission)
    }

    pub fn require(&self, permission: &str) -> Result<(), ApiError> {
        if self.has(permission) {
            Ok(())
        } else {
            Err(ApiError::Forbidden)
        }
    }

    /// `all` supersedes `own`; neither is `FORBIDDEN`.
    pub fn scope(&self, all: &str, own: &str) -> Result<Scope, ApiError> {
        if self.has(all) {
            return Ok(Scope::All);
        }
        self.require(own)?;
        Ok(Scope::Own {
            professional_id: self.professional_id,
        })
    }

    /// For the reserved operations (team, roles, legal, privacy).
    pub fn require_owner(&self) -> Result<(), ApiError> {
        if self.owner {
            Ok(())
        } else {
            Err(ApiError::Forbidden)
        }
    }
}

impl FromRequestParts<AppState> for Staff {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        let session = verified(parts, state).await?;
        let business = business_of(parts, state).await?;
        let row: Option<(Uuid, bool, Option<Uuid>)> = sqlx::query_as(
            "SELECT m.id, m.system_owner, p.id FROM memberships m
             LEFT JOIN professionals p
                  ON p.business_id = m.business_id AND p.membership_id = m.id AND p.active
             WHERE m.business_id = $1 AND m.user_id = $2 AND m.status = 'active'",
        )
        .bind(business.id)
        .bind(session.user_id)
        .fetch_optional(&state.pool)
        .await?;
        let (membership_id, owner, professional_id) = row.ok_or(ApiError::NotFound)?;
        Ok(Self {
            permissions: permissions_of(&state.pool, membership_id, owner).await?,
            business,
            user_id: session.user_id,
            membership_id,
            owner,
            professional_id,
        })
    }
}

/// Verified account with a linked client in the business named by `{slug}`.
/// Booking must additionally call [`Customer::require_bookable`].
pub struct Customer {
    pub session: Session,
    pub business: Business,
    pub client_id: Uuid,
}

impl Customer {
    /// Active client, complete profile and current legal acceptance.
    pub async fn require_bookable(&self, state: &AppState) -> Result<(), ApiError> {
        let mut conn = state.pool.acquire().await?;
        let (status, complete): (String, bool) = sqlx::query_as(
            "SELECT status, profile_completed_at IS NOT NULL
             FROM clients WHERE business_id = $1 AND id = $2",
        )
        .bind(self.business.id)
        .bind(self.client_id)
        .fetch_one(&mut *conn)
        .await?;
        if status != "active" {
            return Err(ApiError::Forbidden);
        }
        if !complete {
            return Err(ApiError::ProfileIncomplete);
        }
        legal::require_current_acceptance(
            &mut conn,
            state.config.app_env,
            &self.business,
            self.session.user_id,
        )
        .await
    }
}

impl FromRequestParts<AppState> for Customer {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        let session = verified(parts, state).await?;
        let business = business_of(parts, state).await?;
        let client: Option<(Uuid, String)> = sqlx::query_as(
            "SELECT id, status FROM clients WHERE business_id = $1 AND linked_user_id = $2",
        )
        .bind(business.id)
        .bind(session.user_id)
        .fetch_optional(&state.pool)
        .await?;
        match client {
            None => Err(ApiError::ProfileIncomplete),
            Some((_, status)) if status == "anonymized" => Err(ApiError::Forbidden),
            Some((client_id, _)) => Ok(Self {
                session,
                business,
                client_id,
            }),
        }
    }
}
