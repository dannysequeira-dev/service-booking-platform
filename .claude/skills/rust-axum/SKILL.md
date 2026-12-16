---
name: rust-axum
description: "Implement idiomatic Rust with Axum, Tokio, SQLx, typed errors, configuration and safe checks."
---

# rust-axum

Read architecture and API, inspect Cargo.lock/actual crate versions. Prefer typed structs, explicit Result and error mapping, no unwrap/panic on request paths. Use Axum typed extractors, validated input, shared application state, timeouts, graceful shutdown, tracing fields without payloads. Async I/O via Tokio; password hashing blocking pool with bound; SQLx pool and transactions. Parameterized SQL; never hold database transaction over network calls. Map 23P01 to SLOT_UNAVAILABLE and preserve error/privacy model. Generate OpenAPI from actual route/payload; run cargo fmt --check, clippy, test and build --locked; real DB integration. Do not invent crate APIs or version pins: verify crate docs and lockfiles first.
