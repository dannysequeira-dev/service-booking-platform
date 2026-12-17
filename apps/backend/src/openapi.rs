use utoipa::OpenApi;

use crate::{
    http::error::{ErrorBody, ErrorDetail, FieldError},
    modules::{
        access, appointments, audit, businesses, catalog, clients, dashboard, identity, legal,
        notifications, privacy, scheduling,
    },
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
        clients::admin::Api::openapi(),
        dashboard::Api::openapi(),
        notifications::Api::openapi(),
        audit::Api::openapi(),
        legal::Api::openapi(),
        privacy::Api::openapi(),
        businesses::Api::openapi(),
        catalog::Api::openapi(),
        scheduling::Api::openapi(),
        appointments::Api::openapi(),
    ] {
        document.merge(module);
    }
    document
}

#[cfg(test)]
mod tests {
    #[test]
    fn operation_ids_are_unique() {
        let document = serde_json::to_value(super::document()).unwrap();
        let mut seen = std::collections::BTreeSet::new();
        for item in document["paths"].as_object().unwrap().values() {
            for operation in item.as_object().unwrap().values() {
                if let Some(id) = operation["operationId"].as_str() {
                    assert!(seen.insert(id.to_owned()), "duplicate operationId {id}");
                }
            }
        }
    }
}
