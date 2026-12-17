//! Authorization extractors, team and invitations.

mod authz;
pub mod invitations;
pub mod members;
pub mod roles;

use axum::{
    routing::{get, patch, post, put},
    Router,
};
use utoipa::OpenApi;

use crate::app::AppState;

pub use authz::{
    perm, permissions_of, CurrentSession, Customer, OptionalSession, Scope, Staff, VerifiedUser,
};

/// Paths are relative to `/api/v1`.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/b/{slug}/admin/members", get(members::list))
        .route(
            "/b/{slug}/admin/members/{id}/status",
            patch(members::set_status),
        )
        .route(
            "/b/{slug}/admin/members/{id}/roles",
            put(members::set_roles),
        )
        .route(
            "/b/{slug}/admin/roles",
            get(members::roles).post(roles::create),
        )
        .route(
            "/b/{slug}/admin/roles/{id}",
            patch(roles::update).delete(roles::delete),
        )
        .route("/b/{slug}/admin/permissions", get(members::permissions))
        .route(
            "/b/{slug}/admin/invitations",
            get(invitations::list).post(invitations::create),
        )
        .route(
            "/b/{slug}/admin/invitations/{id}/revoke",
            post(invitations::revoke),
        )
}

#[derive(OpenApi)]
#[openapi(paths(
    members::list,
    members::set_status,
    members::set_roles,
    members::roles,
    roles::create,
    roles::update,
    roles::delete,
    members::permissions,
    invitations::list,
    invitations::create,
    invitations::revoke
))]
pub struct Api;
