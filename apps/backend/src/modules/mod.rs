pub mod access;
pub mod appointments;
pub mod audit;
pub mod businesses;
pub mod catalog;
pub mod clients;
pub mod dashboard;
pub mod identity;
pub mod legal;
pub mod notifications;
pub mod privacy;
pub mod scheduling;

use axum::Router;

use crate::app::AppState;

/// Everything here is nested under `/api/v1`.
pub fn routes() -> Router<AppState> {
    Router::new()
        .merge(access::routes())
        .merge(appointments::routes())
        .merge(audit::routes())
        .merge(businesses::routes())
        .merge(catalog::routes())
        .merge(clients::routes())
        .merge(dashboard::routes())
        .merge(identity::routes())
        .merge(legal::routes())
        .merge(notifications::routes())
        .merge(privacy::routes())
        .merge(scheduling::routes())
}
