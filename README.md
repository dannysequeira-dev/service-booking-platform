# Service Booking Platform

**Status:** local MVP, not approved for production. What is verified and what is not: [implementation status](docs/implementation-status.md). Commercial brand TBD.

A white-label appointment and client-management platform. First use: a beauty/hair salon in Costa Rica. The domain is business-neutral: businesses, professionals, services, availability, appointments and clients; no salon-specific table names or fixed branding.

## Quick start (local, synthetic data only)

Needs Docker (Linux containers), Node 24+ and pnpm. No host Rust, PostgreSQL, Nginx or OpenSSL. The same commands work in PowerShell 7 and bash.

```
node scripts/doctor.mjs --tls
docker compose -f compose.yaml -f compose.dev.yaml up -d --build --wait
docker compose -f compose.yaml -f compose.dev.yaml run --rm api seed-demo
docker compose -f compose.yaml -f compose.dev.yaml run --rm api bootstrap-owner --email owner@example.test --business-slug demo-salon
node scripts/smoke.mjs
```

- App: https://localhost:8443 (self-signed certificate; your browser warns until you trust it)
- Local mail (verification links, owner invitation): http://localhost:8025
- Stop, keeping data: `docker compose -f compose.yaml -f compose.dev.yaml down`. Never add `-v` unless you mean to delete the database and photos.
- Backup with restore drill: `node scripts/backup.mjs` ([runbook](ops/runbooks/backup-restore.md))
- Full gate: `node scripts/ci-setup.mjs` once, then `node scripts/quality.mjs` ([CI](docs/ci.md))

## Design documents

Repository: [dannysequeira-dev/service-booking-platform](https://github.com/dannysequeira-dev/service-booking-platform). For first setup, follow [GitHub bootstrap](docs/14-github-bootstrap.md), then [Claude kickoff](docs/15-claude-kickoff.md).

1. Read [CLAUDE.md](CLAUDE.md), the execution brief.
2. Read [product scope](docs/01-product.md), [architecture and repository tree](docs/02-architecture.md), [data model](contracts/data-model.md), [API contract](contracts/api.md) and [security / authorization](docs/03-security.md).
3. Read [booking rules](docs/04-booking.md), [notifications](docs/05-notifications.md), [frontend and Neshel-UI](docs/06-frontend.md), [legal/privacy](legal/README.md) and [operations](ops/README.md).
4. Implement the ordered slices in [implementation and acceptance](docs/07-delivery.md). Read [sources](docs/08-sources.md) for verified upstream references.
5. Read [agent workflow](docs/09-agent-workflow.md), [design tooling](docs/10-design-tooling.md), [Graphify](docs/11-graphify.md), [PRODUCT.md](PRODUCT.md), [DESIGN.md](DESIGN.md) and [theme tokens](design/theme.tokens.json). Project-scoped .claude/ declares 15 agents, 15 skills and three selected design plugins.
6. See [v2 blueprint validation](docs/12-blueprint-validation.md) and [v3 design validation](docs/13-v3-validation.md).
7. Use [.env.example](.env.example) as an interface specification; do not copy placeholders into production.

## MVP

- Customer account: full given names/surnames, verified email, WhatsApp-capable phone and address; email/password, optional Google/Microsoft OIDC, recovery/sign-out. Phone required, WhatsApp consent separate.
- Book one or more sequential services with one eligible professional, actual individual service durations, exactly one fixed 30-minute post-appointment buffer; view, reschedule and cancel own appointments.
- Owner dashboard: all appointments, dynamic service catalog, published professional profiles/photos/bios/specialties and duration per collaborator, working hours, exceptions, clients, history, staff, granular roles, notification status.
- Staff calendar; scope permissions by business and professional.
- Email confirmation of account and appointment, changes and cancellations; configurable reminders and official WhatsApp Business integration with opt-in.
- CRM (business-scoped): contact info, visit history, internal notes and privacy requests.
- Terms, privacy notice, cookie notice and preferences; versioned legal records.
- Next.js + React + Neshel-UI, Rust/Axum + SQLx, PostgreSQL, Docker Compose + Nginx HTTPS with separate versioned images and mounted local/prod certificates. Light-only theme: pastel roses/sky blues and deep navy ink.

## Explicit simplifications

One business and one location exposed in initial deployment; business scope is present throughout the schema from day one. Modular monolith, REST, no message broker, no Redis, no microservices, no payments, no native app, no public SaaS self-provisioning. No legal compliance or production launch claim. Final legal identity, retention, business cancellation policy and provider configuration require operator review.

The documents below remain the behavioral contract for the implementation in `apps/`, `packages/`, `ops/` and `scripts/`.

## v3 binding product additions

See [booking contract](docs/04-booking.md), [acceptance fixtures](contracts/booking-scenarios.json), [portable Nginx ingress](ops/README.md) and [Nginx template reference](ops/nginx/README.md). One booking includes all selected services with one qualified collaborator; total service duration plus one mandatory 30-minute buffer. Profile fields and media are explicitly scoped/private. The same Docker images support local self-signed HTTPS at https://localhost:8443 and production trusted TLS on the configured domain. Nginx is the only ingress.
