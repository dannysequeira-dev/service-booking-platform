# 7. Implementation sequence, acceptance and handoff

Goal: usable local MVP today; not an unconditional delivery-time promise. Use the agent/model dispatch matrix in docs/09-agent-workflow.md, the plugin/design sequence in docs/10-design-tooling.md and light-only DESIGN.md. Work in small slices. Avoid speculative architecture and excessive ceremony. The core end-to-end slice is higher priority than decorative UI.

## Delivery slices

| Slice | Implement | Evidence / exit |
|---|---|---|
| S0 foundation | monorepo, Next starter, Neshel, Axum CLI, Compose with individually named images/Nginx, local certificate generation and TLS, DB migrations skeleton, config/health, logs, lockfiles, OpenAPI export and portable scripts | clean startup; health; web uses actual Neshel; compose no private services published; local trust and redirect tested |
| S1 identity & owner | user/password/session/CSRF/verification/reset, invite/bootstrap, protected legal draft & dev demo seed, required given names/surnames/email/WhatsApp phone/address, account settings | Mailpit actual verification, owner invite, password recovery, logout and unauthorized tests |
| S2 catalog + booking | dynamic services, public professional media/bio/specialties, per-professional duration map, hours/overrides/closures, bundled UTC availability + once-only buffer, transactional appointment header/items, idempotency/outbox, customer book/list/change/cancel | concurrent overlapping-bundle integration test and 30-minute buffer boundaries; customer confirms, email job delivered in Mailpit; calendar data |
| S3 backoffice CRM/RBAC | owner agenda/day/week/list, staff assigned views, permission matrix/custom roles, team, clients/search/history/notes, staff booking & outcome | owner sees all; professional sees assigned; direct-API unauthorized and foreign-business cases rejected |
| S4 messaging + federated login | worker retries/leases/status, Meta adapter + signed webhook, opt-in & preferences, independently optional Google/Microsoft OIDC | fake WA E2E, signature/dedup/unknown handling; mocked OIDC state/nonce/issuer/aud/linking/failure tests; disabled provider behavior; no live assertion |
| S5 legal + polish | actual published policy version enforcement, customer preferences, privacy queue and synthetic data export/correction/deletion handling, cookie audit, responsive/errors/accessibility, docs/backup smoke | rights flow, no optional tracker, legal version/revocation tests, screenshots and full gate |

Implement real vertical functionality; freely adjust sequence if a dependency requires movement. Keep first runnable path available after each slice. Do not skip legal onboarding in local demo: use explicitly DEMO-only legal fixtures and acceptance flow; fail closed in production. If user needs demo sooner, report S0–S2 as core demo, not complete requested MVP. S3–S5 must still be completed to meet scope.

## Local quality gate target

- Rust fmt --check, clippy all targets/features where supported (warnings denied), cargo test unit, real PostgreSQL integration, cargo build --locked; migration up from empty DB; security/dependency audit with findings.
- Web pnpm install --frozen-lockfile, lint, strict typecheck, unit tests, production next build. OpenAPI regenerated; fail checked contract drift and regenerate typed TS client. Verify no secret in client bundle.
- docker compose config + build and up test stack health; smoke checks from gateway; local Mailpit integration; provider flags disabled and fake only in dev; test actual pinned image startup/nonroot; named images, Nginx local HTTPS via trusted cert, canonical redirect, unknown host, forged headers, cert mismatch/expiry/production fake rejection, secure cookies; media persistence/restart/backup.
- Playwright Chromium mobile and desktop for customer and owner journeys, permission and cookie/network checks, keyboard and accessibility smoke. Use deterministic clock/fixtures where dates matter.
- Production configuration negative tests (placeholder secret, insecure URL, fake providers, missing required legal publish, invalid webhook signature).
- Gate fails on real failure; no masking errors. Log exit codes/test totals in docs/implementation-status.md; check git diff and status. Running docker must not destroy user DB.

## Acceptance matrix

| ID | Scenario | Pass condition |
|---|---|---|
| A01 | Clean clone | Compose brings up whole dev stack after documented env setup; no host database |
| A02 | Email register | pending or incomplete account cannot book; all regular customer fields validated; Mailpit link; explicit one-use confirm; welcome once; login verified |
| A03 | Reset/logout | generic response, expiring/one-use token, revoked sessions; cookie+CSRF protections |
| A04 | OIDC optional | each disabled hidden/rejected; enabled mocked valid/invalid code/state/nonce/issuer/audience; no unsafe auto-link; verified contact and legal onboarding required |
| A05 | Setup owner/invite | CLI bootstrap guarded; recipient-matched invitation; no public escalation; owner cannot be removed |
| A06 | Setup catalog/hours | dynamic services, professional photos/bio/specialties, explicit durations for each assignment; eligible intersection, overrides and closures |
| A07 | Booking happy path | actual multi-service header+items persisted with sum+30 once, own view and all-owner calendar, email accepted by Mailpit; no false success |
| A08 | Race | 2 simultaneous overlapping requests exactly one booking; other 409; no duplicate jobs |
| A09 | Idempotency | exact retry same result; mismatched payload 409; concurrent retry no duplicate |
| A10 | Changes | cancel/reschedule quote/version and history; obsolete reminders suppressed; adjacency only after protected buffer; completed/no_show retain buffer |
| A11 | Policy/time | lead/cutoff/horizon, cross-midnight and DST; invalidated future schedules rejected |
| A12 | CRM | staff offline profile, full required self-service names/email/phone/address, private address scoped, search, private notes and history; customer cannot read internal notes; offline duplicate not auto-linked |
| A13 | RBAC | dynamic custom grant changes apply on existing session; own vs all, route and guessed object blocked, tenant composite references tested |
| A14 | WhatsApp | verified opt-in required, explicit revoke stops future send; fake confirmation/reminder, valid template request shape, disabled provider does not break booking |
| A15 | Delivery failure | provider outage not appointment rollback; retry bounded; unknown not blindly retried; signed duplicate/out-of-order webhook safe |
| A16 | Legal | published/versioned acceptance record; updated required terms block new booking but not history/revocation; optional unchecked, no optional tracker |
| A17 | Rights | request queue + deadline, verified data export/correction/anonymization on synthetic fixture; no accidental cross-tenant erasure |
| A18 | UI | mobile+desktop, real Neshel components, accessible calendar/agenda, correct Spanish text/time, loading/error/conflict feedback; no dark mode including OS dark preference |
| A19 | Ops | every service named image; Nginx portable cert/domain; HTTPS cookies and redirect local/prod, no exposed DB/fake prod/secrets; DB+media restore |
| A20 | Handoff | exact test counts/evidence, known gaps and real-provider setup instructions; no unverified feature claims |
| A21 | Bundle math | 60+45+75 = 180 min + one 30 min = 210 blocked; each professional duration independently; 1 service gets same 30 once |
| A22 | Availability | intersection of eligible collaborators, no gap < total+30, lunch/closing/exception/overlap respected; exact fit accepted; select start 12:00 rejected if buffer ends 12:30 |
| A23 | Quote and history | duration/assignment change 409 QUOTE_CHANGED, explicit confirmation; prior snapshots remain; reschedule preserves service items and recalculates new professional |
| A24 | Media | upload valid bounded PNG/JPEG/WebP, safe re-encode/EXIF removal, invalid/SVG/foreign access rejected; public only authorized active profiles; persistence restart/restore |
| A25 | TLS portability | local SAN-matched self-signed HTTPS (explicit cert trust), HTTP canonical redirect incl port; prod profile domain/valid trusted CA required; cert/key runtime mount, no secrets baked; same release image IDs, forced forged Host/proto tested; no bypass |
| A26 | Profile/privacy | OAuth/email ordinary complete required names/verified email/phone/address; staff invite no address; WhatsApp opt-in independent; no address public, assigned staff, messages or logs |

## Production launch separate from MVP

Before expose publicly: operator details + reviewed terms/privacy/cookies/WhatsApp notice, retention and rights process, business policies; TLS/domain, secret management, verified SMTP and test delivery; Google/Microsoft registrations only if desired; Meta credentials and approved templates only if enabled; owner MFA or documented approved alternative security arrangement; backup/restore and dependency/security review; confirm privacy law scope and no optional scripts without consent. External integration status must say disabled, simulated, sandbox or live-tested accurately.

## Suggested initial demo data (synthetic)

Negocio "Salón Demo", es-CR, CRC; two fictional professionals Ana and Leo, dynamic services Uñas, Corte, Tinte; Ana durations 60/45/75, Leo 45/30/90 (sum 165), third synthetic professional offers only Corte and must not appear for bundle. One 30 minute buffer after every appointment. Sample hours Monday–Saturday 09:00–18:00 with lunch gap 13:00–14:00; demo schedule/date controlled relative to test clock. Synthetic approved public profiles/images and customer address/phone (fake provider, never live send). Owner/reception/staff/customer email addresses under example.test. No real data. Optional local seed command prepares sample catalog/working hours and DEMO notice drafts or explicitly approved demo versions. Never seed live users/default passwords in production.

## Handoff report template

Include named agents/model routing and actual plugin setup status (configured/installed/used/unavailable), Graphify status, visual evidence and source verification.

- Branch / commit / clean state, scope and decisions
- Start instructions for PowerShell/Docker Desktop and Bash, exact verified ports and bootstrap flow
- Feature status table (complete / partial / disabled / fake / live verified)
- Gate commands, exit codes, counts, actual screenshots or sanitized evidence
- Known limitations and external release blockers; privacy/legal approvals required
- Next actions; no automatic push/deploy or false certification
