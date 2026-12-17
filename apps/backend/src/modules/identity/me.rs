//! `/auth/me`: own account state and effective permissions (UX only; the server
//! recomputes permissions on every request).

use serde::Serialize;
use utoipa::ToSchema;
use uuid::Uuid;

use super::sessions::Session;
use crate::{app::AppState, http::error::ApiError, modules::access};

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Me {
    pub id: Uuid,
    pub email: String,
    pub display_name: String,
    pub email_verified: bool,
    /// True when a customer still has to verify or complete a profile.
    pub onboarding_required: bool,
    /// Without a password, provider sign-in is the only way in.
    pub has_password: bool,
    /// `google` and/or `microsoft`.
    pub linked_providers: Vec<String>,
    pub customer_profiles: Vec<CustomerProfileRef>,
    pub memberships: Vec<MembershipInfo>,
    pub csrf_token: String,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct CustomerProfileRef {
    pub business_slug: String,
    pub complete: bool,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct MembershipInfo {
    pub business_slug: String,
    pub business_name: String,
    pub membership_id: Uuid,
    pub owner: bool,
    pub permissions: Vec<String>,
}

pub async fn load(state: &AppState, session: Session, csrf_token: String) -> Result<Me, ApiError> {
    let (email, display_name): (String, String) =
        sqlx::query_as("SELECT email, display_name FROM users WHERE id = $1")
            .bind(session.user_id)
            .fetch_one(&state.pool)
            .await?;
    let (has_password, linked_providers): (bool, Vec<String>) = sqlx::query_as(
        "SELECT EXISTS (SELECT 1 FROM password_credentials WHERE user_id = $1),
                ARRAY(SELECT DISTINCT provider FROM external_identities
                      WHERE user_id = $1 ORDER BY provider)",
    )
    .bind(session.user_id)
    .fetch_one(&state.pool)
    .await?;
    let customer_profiles: Vec<CustomerProfileRef> = sqlx::query_as(
        "SELECT b.slug AS business_slug, c.profile_completed_at IS NOT NULL AS complete
         FROM clients c JOIN businesses b ON b.id = c.business_id
         WHERE c.linked_user_id = $1 AND b.status = 'active' ORDER BY b.slug",
    )
    .bind(session.user_id)
    .fetch_all(&state.pool)
    .await?;
    let rows: Vec<(String, String, Uuid, bool)> = sqlx::query_as(
        "SELECT b.slug, b.display_name, m.id, m.system_owner
         FROM memberships m JOIN businesses b ON b.id = m.business_id
         WHERE m.user_id = $1 AND m.status = 'active' AND b.status = 'active' ORDER BY b.slug",
    )
    .bind(session.user_id)
    .fetch_all(&state.pool)
    .await?;
    let mut memberships = Vec::new();
    // Staff access is only disclosed once the account is verified.
    if session.email_verified {
        for (business_slug, business_name, membership_id, owner) in rows {
            let permissions = access::permissions_of(&state.pool, membership_id, owner)
                .await?
                .into_iter()
                .collect();
            memberships.push(MembershipInfo {
                business_slug,
                business_name,
                membership_id,
                owner,
                permissions,
            });
        }
    }
    let onboarding_required = !session.email_verified
        || (memberships.is_empty() && !customer_profiles.iter().any(|p| p.complete));
    Ok(Me {
        id: session.user_id,
        email,
        display_name,
        email_verified: session.email_verified,
        onboarding_required,
        has_password,
        linked_providers,
        customer_profiles,
        memberships,
        csrf_token,
    })
}
