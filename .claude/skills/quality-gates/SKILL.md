---
name: quality-gates
description: "Run actual local quality checks, coverage, negative tests and evidence without fabricated status."
---

# quality-gates

Read docs/07-delivery.md. One quality gate (scripts/quality.mjs), run locally and by CI (docs/ci.md); lint, fmt, clippy, TS typecheck, unit/integration real Postgres, OpenAPI drift, build images, health, Playwright. Prove negative scenarios incl concurrency, RBAC, consent, webhook and production config. Archive sanitized evidence by exact revision and exit code, test counts; NOT RUN when blocked. Never weaken tests, bypass scanner or delete user DB. Report dependency findings; no push/deploy without authorization.

V3: acceptance A21–A26 mandatory, fixtures contracts/booking-scenarios.json. Verify 30 once, DB concurrency/all items, existing protected intervals and completion retention; safe media persistence and privacy. Image gate all named role images, Nginx local and prod configuration/cert/redirect tests, no trust bypass and secure cookies. Record production TLS actual test separately from local self-signed simulation.
