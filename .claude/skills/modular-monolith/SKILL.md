---
name: modular-monolith
description: "Maintain simple module boundaries and contracts without unnecessary infrastructure."
---

# modular-monolith

Read docs/02-architecture.md and contracts/api.md. Keep Axum route/extractor → application service → repo/SQLx with cohesive per-domain modules. Business transactions in app services; avoid framework duplication, cross-handler calls and generic architecture ceremony. One DB, one backend image, independent worker process. Update contract/OpenAPI and data model with changes; no Kafka/Redis/microservices. Test dependency boundaries and scope.
