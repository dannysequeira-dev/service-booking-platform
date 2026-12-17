# Implementation conventions (shared by all agents)

Source of truth stays CLAUDE.md, AGENTS.md, docs/ and contracts/. This file fixes the mechanical choices.

## Layout
- `apps/backend`: single cargo package `booking-api`, binary `booking`, library `booking_api`.
- `apps/backend/migrations/`: SQLx migrations, `0001_identity.sql` … `0006_legal_audit.sql` (order in contracts/data-model.md). Embedded via `sqlx::migrate!()`.
- `apps/web`: Next.js App Router, package name `@booking/web`, `src/` layout, `output: "standalone"`.
- `packages/api-client`: package `@booking/api-client`, generated from `contracts/openapi.json`.
- `ops/nginx`, `ops/tls-tool`, `compose.yaml`, `compose.dev.yaml`, `compose.prod.yaml`, `scripts/*.mjs`, `tests/e2e`.
- pnpm workspace at the repo root; exact versions only (no `^`); lockfiles committed.

## Toolchain
- No host Rust/OpenSSL. All cargo commands run in Docker: image `rust:1.100-slim-bookworm`, repo mounted, named volumes `sbp_cargo_registry` and `sbp_cargo_target`.
- Compose project name `service-booking` (dev) and `service-booking-test` (gate). Never touch other containers or volumes on this machine.
- PostgreSQL image `postgres:17.12-bookworm`.

## Rust dependencies (pinned major lines; the newer majors are deliberately deferred)
axum 0.8, tokio 1, tower 0.5, tower-http 0.6, sqlx 0.8 (postgres, runtime-tokio, tls-rustls, uuid, chrono, json, migrate),
serde 1, serde_json 1, tracing 0.1, tracing-subscriber 0.3, utoipa 5, argon2 0.5, jsonwebtoken 12 (aws-lc) for OIDC, reqwest 0.12 (rustls),
lettre 0.11, chrono 0.4, chrono-tz 0.10, uuid 1, image 0.25, aes-gcm 0.10, hmac 0.12, sha2 0.10, rand 0.8, clap 4,
thiserror 2, anyhow 1, subtle 2, base64 0.22, url 2.
SQL uses runtime `sqlx::query`/`query_as` (no compile-time macros, so no live DB is needed to build); every query path is covered by a real-PostgreSQL integration test.

## Backend CLI
`booking serve | worker | migrate | bootstrap-owner --email <e> --business-slug <s> | seed-demo | healthcheck <url>`
`healthcheck` exists so containers need no curl.

## Backend structure
`src/{main.rs,lib.rs,config.rs,app.rs,http/{error.rs,middleware.rs,extract.rs},db.rs,shared/,modules/{identity,businesses,access,catalog,scheduling,appointments,clients,notifications,legal,audit}/}`.
Each module exposes `pub fn routes() -> axum::Router<AppState>`; `app.rs` nests them under `/api/v1`.
`AppState { pool: PgPool, config: Arc<Config> }`.
Errors: one `ApiError` enum rendering `{"error":{"code","message","requestId","fieldErrors"}}` with the codes in contracts/api.md.
Health: `/api/v1/health/live`, `/api/v1/health/ready` (also `/health/live`, `/health/ready` on the internal port).
OpenAPI: `booking openapi` prints the JSON document; checked in at `contracts/openapi.json`.

## Environment
Names are those in `.env.example`. Add new ones there with a comment. `.env` is generated locally by `scripts/doctor.mjs`; never read or commit it.

## Ingress
Nginx listens internally on 8080 (redirect) and 8443 (TLS) as non-root; publishes `${INGRESS_BIND}:${HTTP_HOST_PORT}:8080` and `${INGRESS_BIND}:${HTTPS_HOST_PORT}:8443`.
`/api/` → `api:8081` (prefix preserved), everything else → `web:3000`. Mailpit UI `127.0.0.1:8025`.

## Cookies and CSRF
Session cookie `__Host-session` (Secure, HttpOnly, SameSite=Lax, Path=/). CSRF token returned by `GET /api/v1/auth/config` and `/auth/me`, sent as `X-CSRF-Token`; mutations also require an `Origin` equal to `PUBLIC_BASE_URL`.
