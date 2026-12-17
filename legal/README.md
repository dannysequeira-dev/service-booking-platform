# Legal and privacy foundation — engineering requirements

Launch jurisdiction assumed Costa Rica, first salon as operator. The applicable law and legal identity are not fully known. This is a technical/privacy design and drafting aid, not legal advice or approved documents. Costa Rica Law 8968 Article 5 addresses advance information and express consent; Article 7 addresses rights. See docs/08-sources.md. Confirm with local counsel scope, implementing regulation, PRODHAB obligations/registration if applicable, consumer protection for appointment and cancellation terms, retention, security/incident procedures and international transfer disclosures. Do not infer automatic exemption or mandatory DB registration for every CRM. GDPR/ePrivacy and US state laws require an applicability assessment if expanding; no claim of automatic worldwide compliance.

## Publishable legal surface

Implement public Terms and Conditions, Privacy Notice, Cookie Notice, contact/privacy requests and optional WhatsApp notice. Supplied drafts are placeholders; legal name, address, contact, actual provider/hosting, data processing roles, retention, transfers and appointment policies must be filled and approved by owner/counsel. Draft pages in development clearly banner draft; production must refuse public signup/booking if required docs not approved and published or operator fields missing. Legal/legal privacy pages available even when booking disabled. No auto-publishing boilerplate by Claude.

Store versioned immutable documents (kind, locale, effective date, version, hash, content, publisher); admin creates drafts and explicitly publishes. Render effective version from DB, previous versions retained for acceptance evidence. No silently overwriting accepted text. Store version+hash and date of terms acceptance, privacy acknowledgement and required informed-consent action separately; obtain purpose-specific consent before processing where applicable. Show both required and optional purposes clearly, with no prechecked boxes. Re-accept material changes before future booking, never prevent account access/withdrawal/privacy requests. OAuth registration and staff-created clients need equivalent notice; invite and external identities do not bypass notice. Staff contact collection consent evidence and notice given; do not presume a booking grants marketing.

## Purpose and data inventory (review before launch)

| Data | Purpose | Access | Retention treatment |
|---|---|---|---|
| account email/name/password hash or provider subject | identity, account recovery | customer; minimal authorized admin | while active; delete/anonymize on approved request/retention policy |
| session/token/state/CSRF hashes | authentication/security | backend only | expire promptly, purge expired; raw delivery secrets encrypted then erased |
| CRM full given names/surnames, verified email, WhatsApp phone, residential address | appointment administration, opted-in communication; justify necessity of required address before production | customer own and full CRM staff; assigned staff operational contact only, no residential address | only necessary, correctable and deletable |
| professional public profile photos, bio, specialties | publish approved professional profile | public only authorized active published profile, admin writes | withdraw/replace, review retention and media backup |
| booking snapshots, dates, outcomes | schedule, history, dispute handling | customer own, scoped staff | approved operational and applicable legal retention; anonymize unnecessary history |
| client notes | essential service-related operational preferences | explicitly authorized staff | short owner-approved retention; avoid sensitive info |
| consent/version evidence | accountability and preference management | privacy owner and subject as appropriate | approved minimal proof, after withdrawal no continued sends |
| notifications | delivery and troubleshooting | authorized staff, worker | minimal provider IDs/status; purge payloads early |
| security/audit | accountability / fraud prevention | owner/system | minimized, role-restricted, bounded retention |
| privacy requests | access/correction/deletion/withdrawal response | owner | necessary proof and record of resolution |
| backups | recovery | restricted operator | encrypted, rotate according to policy; reapply deletions on restore |

No payment details, health records, identity documents, customer photos (only authorized professional profile photos allowed), biometrics, advertising profiles or minors-specific collection. If later handling allergies/medical/scalp data, special legal and security review before collection. Notes do not become public and should be operational (preferred cut, service preference); warn staff not to include sensitive personal content. Staff note access/audit limited. No third-party analytics, ads, pixels, embedded maps or chat widgets in MVP. Google/Microsoft login and WhatsApp involve external providers, disclose actual recipient/transfer details; no unnecessary scopes. Use local/self-hosted assets/fonts where possible. Inventory actual network requests/SDKs before publication.

## Cookie inventory baseline

Names are design intent; Claude must inspect actual Set-Cookie/storage/network and update before publish.

| Cookie | Purpose | Category | Intended lifetime |
|---|---|---|---|
| __Host-session (local/prod HTTPS; optional HTTP-only dev separate name) | opaque auth session | essential | idle 8h; absolute 7d, server managed, revoke on logout |
| __Host-auth-flow (local/prod HTTPS; optional HTTP-only dev separate name) | pre-auth CSRF/OIDC browser binding | essential | max 10min |
| __Host-preauth (HTTPS) | CSRF binding before sign-in | essential | 10min |
| cookie_preferences | remember optional choices/notice version | essential preference | suggested 180d, review |
| optional theme preference (only if introduced) | UI preference | functional | disclose actual lifetime |
| analytics/marketing | none in MVP | optional | not set, no trackers |

Necessary session/security cookies active by default. No need to invent a large cookie banner when nothing nonessential is present; show concise explanation and footer preference link, with clear "Solo necesarias" and configurable optional categories disabled/absent. If optional integrations added later, block their scripts/storage before explicit category choice, make reject as easy as accept, allow revocation, delete affected browser cookies when possible; backend revocation persists for authenticated users. Do not equate cookie choice with WhatsApp opt-in. Audit OAuth redirects, browser storage, CDN and Next cookies; note external-provider cookies on their domains. No unnecessary PII in browser state.

## Rights and retention workflow

Authenticated customer or verified non-account requester submits requests through app/contact. Owner receives queue and deadline; verify identity proportionately (do not collect IDs by default), scope to business. Support data access/export in a machine-readable form delivered securely, correction, consent withdrawal, deletion/anonymization after assessment of any lawful retention. Avoid exposing third-party data or notes of others; review export. Law 8968 Art. 7 establishes a five-business-day resolution period for requests in its scope; configure reviewed CR business calendar/SLA and track due date; suggested internal target 2 business days, manual owner-adjustable deadline with audit (do not assume weekend-only handles holidays). Show request state, record outcome, avoid promising immediate unconditional deletion. Revocation of WhatsApp immediate in app/worker. Account deletion can affect multiple business relationships later; for MVP one business, revoke sessions and remove/anonymize eligible CRM/account fields; handle backups/restores and outstanding future appointments explicitly. No hard-deleting foreign customer data or destroying needed audit evidence without policy.

Define retention config (example development: expired auth/flow records purge daily, notification payload 7d or earlier, jobs metadata 90d, audit 180d, backups 30d; not legal prescriptions). Actual production durations for CRM, bookings, notes, consent and audit must be set/approved against purposes and legal duties. Document retention job in worker and verify safe dry-run before destructive production cleanup. No silent indefinite retention. Backups encrypt, restrict access and test erasure reapplication after restore. Document operator incident response and how to revoke compromised credentials.

## Production release gate

- Owner/operator and counsel fill and review all bracketed fields + actual cancellations and complaint handling.
- Review Law 8968 + implementing regulation, PRODHAB scope/register where relevant, consumer obligations, provider contracts/data transfers and other markets only if applicable.
- Publish approved versions and enable correct processing choices through UI.
- Verify exact cookie/local storage list and no third-party calls before optional consent.
- Verify rights queue, export/correction, withdrawal, deletion/anonymization test on synthetic record, retention and backups.
- Confirm SMTP domain and OAuth apps, official WhatsApp templates/number and provider policy; no live WhatsApp until opted-in contact verification and approved templates.
- No statement that design alone makes production compliant.

V3 launch review: ordinary customer address/phone required by product owner; responsible operator must document necessity, purpose, disclosure and proportionate access before production. If address requirement not justified, owner/counsel must revise it before release. Never geocode or distribute it, no address in reminders, calendar cards, public DTO or assigned-staff views. Separate optional WhatsApp consent with verified destination despite mandatory phone. Authorized professional photo, name, bio and specialties publication: review worker authorization/rights, safe file handling, withdrawal and retention; do not infer consent from employment.
