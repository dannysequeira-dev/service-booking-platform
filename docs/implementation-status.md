# Implementation status (2026-12-16)

A working local MVP with synthetic data. **Not approved for production**: no real provider has been contacted, and no legal text is approved.

## Gate evidence

`node scripts/quality.mjs` on Windows 11 + Docker Desktop 29.9.2, clean tree at `70c415d`: **exit 0, 23 of 23 steps PASS**.

| Check | Result |
|---|---|
| `cargo fmt`, `clippy -D warnings`, `build --locked` | pass |
| Rust unit + real PostgreSQL tests | 98 passed, 0 failed |
| `cargo audit` | pass with 2 ignored lockfile-only advisories and 2 "unmaintained" warnings |
| Web lint, typecheck, unit tests, build | pass; 33 unit tests |
| `pnpm audit --prod` (high+) | no known vulnerabilities |
| OpenAPI and TypeScript client drift | none |
| Nginx/TLS configuration tests | 30 passed |
| Release images built, all nonroot | pass |
| Gateway smoke, before and after restart | 8 passed both times |
| Playwright (Chromium 360 px and 1280 px) | 37 passed, 3 skipped (desktop- or wide-only cases on mobile) |

GitHub Actions ran the same gate on `ubuntu-24.04` for `0714f10` (documentation-only changes after `70c415d`): **success**, [run 49965259682](https://github.com/dannysequeira-dev/service-booking-platform/actions/runs/49965259682).

Also run outside the gate: `node scripts/backup.mjs` restore drill (42 tables, 1 synthetic media file) and `node scripts/smoke.mjs` from PowerShell (8 passed).

The first full gate run failed at "restart recovers": Nginx kept stale container addresses for up to 10 s. Fixed by a 2 s DNS cache and a restart check that fails if the gateway takes more than 15 s.

## Acceptance criteria

PASS means automated evidence exists locally. PARTIAL names what is missing.

| ID | Status | Notes |
|---|---|---|
| A01 Clean clone | PARTIAL | The gate builds and starts an isolated stack with generated settings; a literal fresh clone was not tried. |
| A02, A03 Registration, reset, logout | PASS | Real mail through Mailpit. |
| A04 OIDC | PASS (mocked) | Mock issuer in Rust tests; no browser journey; no real Google or Microsoft. |
| A05 Owner and invitations | PASS | |
| A06–A11 Catalog, booking, race, idempotency, changes, time | PASS | |
| A12, A13 CRM and roles | PASS | |
| A14, A15 WhatsApp and delivery failures | PASS (fake/mocked) | Meta never contacted. |
| A16, A17 Legal and privacy rights | PASS | Demo legal texts; synthetic data. |
| A18 UI | PARTIAL | Mobile and desktop journeys, axe checks and light-under-dark-preference pass. No manual keyboard-only or screen-reader audit; 768/1440 only spot-checked. |
| A19 Operations | PASS (local) | Named images, one ingress, restore drill. Backups are unencrypted and unscheduled. |
| A20 Handoff | PASS | This file. |
| A21–A23 Bundle math, availability, quotes | PASS | |
| A24 Media | PASS | Includes persistence across API container re-creation (desktop run). |
| A25 TLS portability | PARTIAL | Local TLS verified; production mode only exercised with a throwaway CA, never a public certificate or real domain. |
| A26 Profile and privacy | PASS | OIDC part mocked. |

## Features by state

| Feature | State |
|---|---|
| Accounts, booking, backoffice, CRM, roles, legal publishing, privacy requests | Complete locally |
| Email | Working against Mailpit; real SMTP untested |
| WhatsApp | Fake driver verified; Meta adapter untested live; disabled by default outside the gate's `.env` |
| Google / Microsoft sign-in | Implemented, disabled by default, mocked tests only |
| CI (`.github/workflows/ci.yml`) | Passing on pull request #1; not yet a required check |

## Reviews

Independent read-only reviews covered identity, booking data integrity, OIDC/webhook/privacy, and the resulting fixes. All high, medium and listed low findings were fixed with tests, except the items in [security-residual-risks.md](security-residual-risks.md). The final three fixes (shadow-account mail, shadow client records, staff reschedule slots) passed tests but were not re-reviewed.

## Before any public deployment

1. Operator identity, approved terms/privacy/cookie/WhatsApp texts, retention and rights process (counsel).
2. Domain, DNS and a public CA certificate.
3. Authenticated SMTP and a delivery test.
4. Meta business account, credentials and approved templates, if WhatsApp is wanted.
5. Google/Microsoft app registrations, if wanted; set `MICROSOFT_TENANT_MODE` deliberately.
6. Owner MFA, or a documented waiver.
7. Encrypted, scheduled, off-site backups and a restore test on realistic data.
8. Decisions on the open residual risks.

## Decisions and deviations

- Previous major lines of sqlx (0.8), utoipa (5) and argon2 (0.5) rather than brand-new releases. OIDC uses `jsonwebtoken` because `openidconnect` pulled a vulnerable `rsa`.
- Rust and OpenSSL run only in containers; the host needs Docker, Node and pnpm.
- Changes to the behavioral contract are recorded in `contracts/api.md`.
- UI is functional on Neshel 0.1.0; a visual redesign is a separate later phase.

## Tooling

Project agents did the implementation (Sonnet) and the design and review passes (Opus), per their definitions; the Haiku reader agents were not needed. The Frontend Design and Playwright plugins were not available in the session, UI/UX Pro Max and Graphify were not used; repository Playwright tests replaced plugin browsing. Screenshots are written to `.artifacts/e2e/screens/` (not committed).
