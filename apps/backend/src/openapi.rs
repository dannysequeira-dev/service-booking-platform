use utoipa::OpenApi;

use crate::{
    http::error::{ErrorBody, ErrorDetail, FieldError},
    modules::{access, appointments, businesses, catalog, clients, identity, legal, scheduling},
};

#[derive(OpenApi)]
#[openapi(
    info(title = "Service Booking API", version = "1.0.0"),
    components(schemas(ErrorBody, ErrorDetail, FieldError))
)]
struct Base;

/// Modules with endpoints merge their own `#[derive(OpenApi)]` document here.
pub fn document() -> utoipa::openapi::OpenApi {
    let mut document = Base::openapi();
    for module in [
        identity::Api::openapi(),
        access::Api::openapi(),
        clients::Api::openapi(),
        legal::Api::openapi(),
        businesses::Api::openapi(),
        catalog::Api::openapi(),
        scheduling::Api::openapi(),
        appointments::Api::openapi(),
    ] {
        document.merge(module);
    }
    document
}
