# Claude — execution contract

You are the senior full-stack implementer. Build a complete usable MVP in this repository from the supplied blueprint. The owner wants a working local demo today; speed through simplicity, not by bypassing correctness. The repository name is service-booking-platform; the business identity and commercial brand remain configurable placeholders. Do not build a distributed system.

## First action

Read README, AGENTS, every relevant Markdown file in docs/, contracts/, legal/ and ops/, plus .env.example, PRODUCT.md, DESIGN.md, design/theme.tokens.json and .claude/README.md. Read docs/09-agent-workflow.md, docs/10-design-tooling.md and docs/11-graphify.md before dispatching work. Inspect the actual repo and available toolchain. Record the initial working tree and baseline. Read docs/14-github-bootstrap.md and docs/15-claude-kickoff.md; respect the approved local implementation branch and never edit GitHub settings or publish without owner authorization. Briefly state an implementation plan with slices and assumptions; continue autonomously for ordinary technical choices. If an external secret, production legal approval, paid service, destructive migration or unrequested deployment is needed, do not fabricate it and do not perform that action. Continue with safe local adapters. Never push, publish, merge, deploy, buy services or create OAuth apps without explicit authorization. Do not change Neshel-UI upstream.

## Non-negotiables

- Next.js App Router + strict TypeScript + React 19-compatible versions; use published @neshel-ui/config, /layout, /typography, /components with CSS. Pin real versions and commit lockfiles; inspect upstream starter. Use @neshel-ui/cli optionally. No private animations dependency, no competing wholesale UI kit.
- Rust stable, Axum, Tokio, SQLx PostgreSQL (real migrations), Serde, tracing, vetted Argon2/OIDC libraries, HTTP client, SMTP client; REST /api/v1 with generated OpenAPI and typed TS client.
- Modular monolith with one database. Same Rust release binary handles HTTP, worker, migration/bootstrap with separately named/tagged role images. Docker Compose must launch entire local stack via dedicated Nginx TLS image and portable runtime config; Mailpit for local email, explicit WhatsApp fake and OIDC test harness. Production cannot silently use fake transports.
- Authorization in Rust, deny by default; database-enforced collision prevention; timezone-aware schedule; real outbox and auditable events; no secrets or client notes in logs, public data or fixtures.
- Versioned legal handling and opt-in, not just static pages. Serve necessary-only cookies by default. No analytics or marketing scripts in MVP. No claiming production readiness while approvals or integrations are missing.
- GitHub Actions is authorized (owner decision, 2026-12-16) for verification only: standard GitHub-hosted Linux runners, the same scripts as the local gate, least-privilege permissions, actions pinned to commit SHAs, minimal artifact retention; no paid runners, secrets, image publishing or automatic deployment. Docker Compose self-hosting must never depend on GitHub. See docs/ci.md. Support Windows PowerShell 7 + Docker Desktop/WSL and Linux/macOS, with portable Node orchestration or equivalent twin scripts. No environment-specific path assumptions.
- Write readable tests alongside actual code. No weakening tests, bypassing constraints, marking stubs as implemented or using demo authentication on production routes. Keep user edits intact. Do not rewrite history.

## v3 binding requirements (owner approved)
- All deployable roles run as pinned named Docker images. Nginx only ingress; same release images locally/production. Local self-signed HTTPS https://localhost:8443 (changeable host/ports and SAN); production trusted CA cert/domain. Config and read-only runtime mount, never secrets/certs in image. Read ops/README.md and ops/nginx/README.md. Secure cookies and validated canonical origin in both HTTPS profiles.
- Customer onboarding (email or OAuth): full given names/surnames, verified email, WhatsApp-capable phone E.164 and address country + text line required, separate optional WA consent; no address in public/assigned staff DTO, messages or logs. Internal invite separate.
- Owner publishes professional public photo/bio/specialties, dynamic services and explicit duration per professional-service assignment. Safe upload/persistent media storage; no customer photographs.
- Customer selects one or multiple services → one eligible professional offering ALL → available start → confirmation. Calculate sum of THIS professional's item durations, then exactly 30 minutes once after entire appointment; no per-service buffer, no override. Header + N items snapshots, quote validation and PostgreSQL exclusion; existing bookings/buffers and schedule/lunch/closure. Completion/no_show cannot release early. See docs/04-booking.md and contracts/booking-scenarios.json. Use mandatory concurrency, media, profile, TLS and multi-service tests. No actual deployment.

## Required delegation and design tooling

Main: opusplan (Opus planning, Sonnet execution), verify actual alias resolution. Explicitly delegate narrow reading to Haiku repo-reader/dependency-reader/evidence-reader; heavy design/architecture/security/data reasoning to Opus architect/design-director/security-privacy-reviewer/data-integrity-reviewer; implementation and testing to named Sonnet agents. See docs/09-agent-workflow.md for ownership and dispatch. Do not keep doing routine reading on Opus. Do not use unbounded concurrent edits or expensive agents for ordinary tasks. All subagent definitions and skills are under .claude/.

Before web implementation, coordinator reviews the project plugin setup: Frontend Design, UI/UX Pro Max and Playwright. Follow normal trust/install prompts in owner's Claude session, and the design workflow in docs/10-design-tooling.md; if unavailable, continue with local skills. Optional Impeccable only after review. Never replace Neshel or enable dark mode. Light theme only: pastel pinks/sky blues + deep navy text/action, actual palette and screen decisions in DESIGN.md and design/theme.tokens.json. Use real Neshel APIs, responsive and accessible states. Visual QA screenshots and tests must use synthetic data.

Graphify is included as optional local-only navigation with .graphifyignore and scripts/graphify.mjs. Never run semantic extraction, hosted MCP, installers or hooks. Read docs/11-graphify.md; once source exists, fresh graph may help bounded impact analysis, but direct source verification required. Do not treat missing Graphify as app failure.

## Work in vertical slices

Follow docs/07-delivery.md. First prove end-to-end account verification + master setup + real database collision-safe booking + email through Mailpit. Then complete backoffice, CRM, WhatsApp adapter and legal settings. Every slice should leave the application runnable. If time is limited, communicate what is incomplete and distinguish working fake vs live provider tests.

At completion run the local quality gate from a clean working tree (or explicitly report unrelated changes). Provide exact commands, exit statuses, test counts, compose health and evidence of customer and owner flows with sanitized screenshots/logs. Include remaining external launch blockers; do not fabricate them. Update README quick start and docs/implementation-status.md with implemented vs deferred functions and real dependency versions.

No need to ask the owner about naming, color, framework details, sample business or local defaults. Use configurable provisional values. If something is truly contradictory, prefer security and the stated MVP and document the resolution.
