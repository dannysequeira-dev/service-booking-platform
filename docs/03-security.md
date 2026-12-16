# 3. Identity, authorization and security

## Authentication

- Email/password: normalize email carefully (trim and case-insensitive key, no plus/dot rewriting); unique account email. Argon2id via audited library, parameters calibrated, random salt. Accept long passphrases, no arbitrary composition rules; rate-limit before expensive hashing. Generic recovery/resend and registration responses prevent enumeration. Password reset invalidates other sessions.
- Email confirmation: random high-entropy single-use expiring tokens (hash in DB, purpose, user, expiry and consumed_at); consume transactionally through POST after user action on landing page, so email scanners do not verify or reset accidentally. No token in logs, analytics, referrers or URLs after completion. If verification token is in link, use URL fragment into client form and clear immediately; no third-party assets on these pages. Resend revokes previous tokens. Default verify 24h, reset 30min, invite 72h. Verification actions send a generic confirmation/welcome after first completion if needed; distinguish verification from activation.
- OAuth is actually OIDC. Independently configurable Google/Microsoft providers; hide disabled buttons and return stable error if direct call. Auth code with PKCE S256, state and nonce, short-lived one-use DB transaction bound to browser session/cookie, exact registered callback URL. Validate issuer, audience, signature via discovery/JWKS, timestamps, nonce; Microsoft issuer/tenant validation per supported account type, no treating common as literal issuer. Support personal and organizational Microsoft accounts only if real registration and tested validation permit; otherwise report disabled. Persist unique provider/issuer/subject link, never use a display email or provider access token as app identity. No Graph/Gmail permission scopes; only OIDC login. Do not store provider access/refresh tokens unless future feature explicitly needs them.
- No auto-link based only on matched email. Existing account must sign in and reauthenticate to link; first-time provider user can onboard with unique locally verified email. Require local email verification for OAuth account/contact even if provider proves it for simple consistent CRM delivery; callback may create a limited session for onboarding only. Collect legal acceptances before booking. No staff access based on an OAuth domain/claim; use invitation and DB membership.
- Opaque server session random token in HttpOnly cookie (__Host-session in both local HTTPS and production, Path=/, Secure, SameSite=Lax, no Domain; different dev-only name only in separate optional HTTP-only quick profile). Hash token in DB, idle/absolute expiry, rotate on login and privilege/elevation/re-auth, revoke on logout, password reset, suspension. No JWT in localStorage. Auth cookie essential, not optional analytics. Cookie names and lifetimes in legal inventory. Secure origin protections for all unsafe requests: check Origin against configured origin and CSRF token bound to session/pre-auth cookie; reject missing/mismatch on browser mutations, with narrowly separate authenticated webhook verification. Never rely solely on SameSite.
- /auth/me returns status and effective staff permissions (for UX only). Rust computes fresh permissions and business scope for every request; deactivation/role changes apply to existing sessions.
- Bootstrap one owner CLI: transactional, one-time/idempotent guard; create business and pending owner/invite to controlled email; no default password or public bootstrap endpoint. Invite acceptance requires login matching verified email; never arbitrary user ID. Owner account recovery via verified email and documented offline assisted recovery, no backdoor. Strong MFA recommended before public production, defer UI enrollment if necessary but mark as risk/gate for owner deployment.

## RBAC and resource scope

Fixed developer-owned permission catalog. Business owner can create/edit custom roles, assign permitted catalog entries and membership roles; union of grants, default deny; no runtime arbitrary policy code. System owner role immutable and reserved; exactly one initial owner; cannot remove, downgrade or suspend last owner. Owner transfer not in MVP. Owner only manages role definitions, assignments, invite/admin privileges and legal publication. Customers never receive implicit staff permissions. Staff can have multiple roles. Permissions indicate scope explicitly; all checks additionally validate active membership and business. A member may hold both own/all; all supersedes own. For own, derive linked professional ID from DB, not request. Customers have a separate self-service policy and only linked client/appointment ownership.

| Permission key | Owner | Reception | Professional |
|---|---|---|---|
| appointments.read.all / appointments.write.all | yes | yes | no |
| appointments.read.own / appointments.write.own | yes | optional | yes |
| appointments.outcome.all / appointments.outcome.own | both | all | own |
| schedule.read.all / schedule.write.all | both | read | no |
| schedule.read.own / schedule.write.own | both | read | read (write optional) |
| catalog.read / catalog.write | both | read | read |
| clients.read.all / clients.write.all | both | both | no |
| clients.read.assigned | yes | yes | yes |
| clients.notes.read.all / clients.notes.write.all | both | optional | no |
| clients.notes.read.assigned / clients.notes.write.assigned | both | optional | optional |
| team.read | yes | optional | no |
| team.manage / roles.manage | yes | no | no |
| settings.read / settings.write | both | read | no |
| notifications.read / notifications.retry | both | read | no |
| privacy.manage / legal.publish / audit.read | yes | no | no |

Only owner allowed team.manage/roles.manage/legal.publish/privacy.manage (reserved, not grantable); never grant protected operations via custom role. Other permissions assignable by owner. Assigned client scope: a client with non-cancelled appointment assigned to professional, contacts limited to operational need; past visits only if policy allows (default own appointments only), notes with corresponding explicit permission, no unrelated bookings or directory export. Use UI nav conditional on permissions but API authoritative. Customer see only client-facing appointment events, never internal notes or staff audit.

## Security expectations

- Every table access by tenant+ID, repository methods require BusinessScope; APIs derive scope from configured slug and memberships; customer cannot query arbitrary client ID. Composite FK and scoped uniqueness where possible. Cross-tenant guessed IDs yield 404; denied operations on known resource 403. Use parameterized queries.
- Validate input sizes, formats, dates and enums; phone E.164 and verified destination for preference changes; phone not unique identity. Never trust duration, price, role, status, email or staff ID beyond validated catalog/ownership.
- Rate limit auth, login, verify, booking, enumeration and webhook via shared counters/DB or gateway for single instance; use configured proxy trust, no brute-force or lockout DoS. Avoid caching PII. Content Security Policy, security headers, HTTPS, body/timeouts, same-origin, no wildcard CORS. Plain-text notes with escaped rendering; sanitize versioned legal Markdown into safe HTML, no raw HTML.
- Minimize logs: request ID, action, result, actor/tenant internal IDs only; mask provider errors; no raw payloads/credentials/PII. Audit: membership/role changes, appointment transitions, schedule changes, note edits, exports, privacy decisions and legal publish. Audit stores IDs, metadata, redacted change summaries, not private note bodies.
- No default dev fixtures in production; secrets from environment/secret files, encryption key for sensitive delayed verification payload, rotate keys with documented process. Container least privilege and DB credentials separated for migrations/runtime when deploy. No public SQL or Mailpit in prod.

## Customer profile and professional publication (v3)
Require ordinary customer given names, surnames, verified email, WhatsApp-capable phone E.164 and country/free-text address line; validate lengths and locale-friendly names, no ID document or geocoding. Staff invitations separate. Required phone is not consent to send WhatsApp: check optional opt-in and ownership verification. Email canonical verified account; do not expose address in calendar, assigned staff DTO, availability, notifications or logs; customer own and authorized full CRM scope only. Restrict address accesses and exports to necessary use, records subject to reviewed retention and legal disclosures.

Public professional photo, public name, bio and dynamic specialties only with recorded authorization/consent and active published state. catalog.write can upload/remove/publish, not anonymous. Validate size/type/decoded pixel count, reject SVG/remote URL/path traversal, decode/re-encode and strip EXIF; safe random immutable storage key persisted privately. Only serve validated published photo by scoped IDs, no raw files/other staff PII. Photo and contact data backup/retention/deletion apply. TLS local and prod through Nginx; reject spoofed Host/forwarded origin; secure cookies in HTTPS profiles.
