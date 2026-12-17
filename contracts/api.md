# REST contract /api/v1

All paths below relative to /api/v1 unless noted. JSON camelCase, UTF-8; uuid strings; UTC instants ISO 8601 with offset (canonical Z) and localDate yyyy-mm-dd; pagination limit default 25 max 100, cursor stable by sort+ID (opaque). API generates OpenAPI and TS client. This is the binding design; Claude should implement schemas and examples, validate generated contract in gate.

Business route /b/{slug} (B below) resolves server-side and checks membership or customer scope; no tenant IDs supplied in request bodies. Account endpoints global except explicit business needed for legal onboarding. Auth routes same origin. Every non-public read/no-store. Public only sanitized active catalog and free slots, never client/staff contacts. Server authorization in docs/03-security.md. POST/PATCH/PUT mutations require CSRF except verified provider webhook callback; OIDC GET callback state/nonce protections. Rate limits return 429 + Retry-After.

Errors:
```json
{"error":{"code":"SLOT_UNAVAILABLE","message":"Selected time is no longer available.","requestId":"uuid","fieldErrors":[]}}
```
Stable codes: VALIDATION_ERROR 400/422, UNAUTHENTICATED 401, EMAIL_UNVERIFIED/PROFILE_INCOMPLETE/LEGAL_REQUIRED/FORBIDDEN 403, NOT_FOUND 404 (includes foreign scope), SLOT_UNAVAILABLE/QUOTE_CHANGED/VERSION_CONFLICT/IDEMPOTENCY_CONFLICT/SCHEDULE_CONFLICT/INVALID_TRANSITION 409, RATE_LIMITED 429, PROVIDER_DISABLED 503 (or feature status). Frontend localizes by code, never displays secret/raw errors. Known conflict response may expose affected booking IDs only for authorized staff.

## Auth and public

| Verb & path | Payload/query | Behavior |
|---|---|---|
| GET /auth/config | business slug optional | enabled providers, CSRF bootstrap as applicable; no secrets |
| GET /auth/me | session | id, own account data, verify/onboarding state, memberships & permissions |
| POST /auth/register | givenNames,familyNames,email,password,whatsappPhone,address,businessSlug,legal versions and separate choices | generic 202, pending user + verification job |
| POST /auth/verify-email | token, password? | 204 consume one time; password required unless a session of that account is sent |
| POST /auth/resend-verification | email | generic 202 |
| POST /auth/login | email,password | Set-Cookie, 200 minimal session (limited if unverified) |
| POST /auth/logout | — | revoke, clear cookie, 204 |
| POST /auth/forgot-password | email | generic 202 |
| POST /auth/reset-password | token,newPassword | 204, revoke sessions |
| GET /auth/oidc/{provider}/start | route key allowlist | redirect OIDC (login); state bound to browser |
| GET /auth/oidc/{provider}/callback | code,state | verify and redirect fixed app route; error sanitized |
| POST /auth/oidc/{provider}/link | reauth proof | begin authenticated link with separate state |
| POST /auth/complete-onboarding | givenNames,familyNames,email,whatsappPhone,address,businessSlug,legal versions and choices | limited session → verification/onboarding completion as appropriate |
| POST /auth/accept-invite | token | active verified matching account + pending invite; 204 |
| GET B/public/business | — | display config, timezone, public policies |
| GET B/public/services | — | active service DTOs |
| GET B/public/professionals?serviceIds=uuid1,uuid2 | ordered distinct IDs (1–10 initially) | active published professionals offering ALL selected services; photo URL, bio, specialties, selected service durations/prices, totalServiceMinutes, bufferMinutes=30 |
| GET B/public/professionals/{id}/photo/{assetId} | — | only active published profile/current authorized media; safe image content type and no private files |
| GET B/public/availability | ordered serviceIds (comma-separated UUIDs),professionalId,fromLocalDate,toLocalDate | combination quote fingerprint, service item summaries, totalServiceMinutes, bufferMinutes=30, slots[{startAt,serviceEndAt,blockedUntilAt}], timezone; max 31 days |
| GET B/legal/documents | kind,locale optional | current effective published versions and text; no drafts |

Auth link routes use safe redirect allowlisting and explicit user action. Onboarding cannot accept nonexistent/stale policy versions; require latest mandatory policy before booking, not optional consents. Public availability is rate-limited.

Identity refinements (implemented): `accept-invite` also takes givenNames, familyNames and password when the invited address has no verified account (the emailed token proves the mailbox); a verified account must be signed in and match. `legal` in register/onboarding/acceptances is {termsDocumentId, privacyDocumentId, acceptTerms, acknowledgePrivacy, processingConsent}; `whatsappConsent` is {granted, noticeDocumentId}. Mail links are /verify-email, /reset-password and /accept-invite with `#token=`.

## Customer

Requires verified email, active account and complete self-service CRM profile (names, email, WhatsApp-capable phone, country/address line) for booking; legal onboarding required for mutations that need it, but permit account/history, consent withdrawal and privacy requests even when new terms pending.

| Verb & path | Payload/query | Behavior |
|---|---|---|
| GET B/me/profile | — | linked profile, account status, consent preferences |
| PATCH B/me/profile | givenNames,familyNames,whatsappPhone,address | update own profile; email change separate verified flow; phone change revokes WhatsApp consent/verification |
| GET B/me/appointments | status,from,to,cursor,limit | own appointments only |
| GET B/me/appointments/{id} | — | own detail incl. public events |
| POST B/me/appointments | serviceIds[],professionalId,startAt,quoteFingerprint | Idempotency-Key required; 201 committed, server calculates total + 30 minutes once |
| POST B/me/appointments/{id}/reschedule | professionalId,startAt,quoteFingerprint,expectedVersion | Idempotency-Key; preserve order/service bundle and ID; recalc durations for professional, reconfirm quote |
| POST B/me/appointments/{id}/cancel | expectedVersion,reasonCategory | Idempotency-Key |
| POST B/me/legal/acceptances | documentIds, purpose-specific required consents | versioned record, 204 |
| PUT B/me/preferences/whatsapp | granted,noticeDocumentId | explicit opt-in/revoke; validate phone and captured version; revocation never blocked by doc |
| POST B/me/privacy-requests | type, bounded requested correction/details | verified requester; 201 |
| GET B/me/privacy-requests | cursor | own request status |

Self-service client created/linked transactionally at registration/onboarding; require complete profile and verified email before booking. Address object: {countryCode, line, province?, locality?, district?}; first two required, bound length, no geocoding. Phone E.164 WhatsApp-capable entered separately from optional consent; verified destination required for sends. Internal invite does not require residential address. No clientId accepted in self booking. Professional list shows only published, active, all services. Preserve serviceIds order; changing selection invalidates quote and time. Quote fingerprint is opaque server-derived canonical hash/HMAC of business, professional, ordered item IDs/versions, durations/prices and buffer, not a hold or authorization. Compare under lock; stale -> 409 QUOTE_CHANGED and show fresh preview; slot conflict -> SLOT_UNAVAILABLE. Reschedule preview uses existing serviceIds and target professional current assignments; do not charge, accept no price/end/duration from customer. Response always distinguish serviceEndAt vs blockedUntilAt.

Booking refinements (implemented): `GET B/admin/availability` takes the public availability query and needs appointments write (own scope: own professional); it also covers active unpublished professionals, which staff may book and reschedule while public and customer paths require a published profile. appointment, catalog and schedule admin lists are {items, nextCursor}; public services/professionals are arrays. cancel `reasonCategory` is schedule_conflict | no_longer_needed | other (optional); `customerVisibleReason` is staff only. Slots also carry `utcOffsetMinutes`. QUOTE_CHANGED carries no preview: refetch availability. Outcome needs a started appointment; customer changes after the cancellation cutoff return INVALID_TRANSITION. Appointments list ascending when `from` is set (or neither bound), otherwise descending; staff also filter by local `date`. Photo upload is multipart `file` + `photoConsent=true` on B/admin/professionals/{id}/photo. Schedule times are local `HH:MM` strings (`24:00` = end of day).

## Staff / owner

Prefix B/admin. Permission catalog in security doc; each route must be scoped to explicit permission and own/all scope. Pagination for every list; staff booking filters date, professional, status and service.

| Method and suffix | Permission/notes |
|---|---|
| GET /dashboard | aggregates only from allowed scope; date range |
| GET /appointments; GET /appointments/{id} | appointments.read.all/own scope |
| POST /appointments | appointments.write.all/own plus accessible client; clientId, serviceIds[], professionalId, startAt, quoteFingerprint; idempotency |
| POST /appointments/{id}/reschedule; POST /appointments/{id}/cancel | appointments.write.all/own; idempotency + expectedVersion; both original/target in allowed scope |
| POST /appointments/{id}/outcome | appointments.outcome.all/own; outcome completed/no_show, expectedVersion; idempotency |
| GET /services; GET /professionals | catalog.read |
| POST /services; PATCH /services/{id}; POST /services/{id}/deactivate | catalog.write; validation/snapshot rules; no hard delete |
| POST /professionals; PATCH /professionals/{id}; POST /professionals/{id}/deactivate | catalog.write; publicDisplayName,bio,publicProfilePublished, membership association; publication requires authorization |
| GET /specialties; POST /specialties; PATCH /specialties/{id}; PUT /professionals/{id}/specialties | catalog.read/write respectively; dynamic specialties, scoped links |
| POST /professionals/{id}/photo; DELETE /professionals/{id}/photo | catalog.write; multipart verified JPEG/PNG/WebP ≤5 MiB, safe persistence, replacement/remove, record publication permission |
| PUT /professionals/{id}/services | catalog.write; [{serviceId,durationMinutes,priceMinor?,currency?,active}], set required durations per professional atomically; reject removing assignments with future confirmed bookings; duration changes preserve existing snapshots |
| GET /professionals/{id}/schedule | schedule.read.all/own |
| PUT /professionals/{id}/weekly-hours | schedule.write.all/own; days+intervals, expectedVersion |
| PUT /professionals/{id}/overrides/{localDate}; DELETE … | schedule.write.all/own; explicit closed or replacement intervals |
| GET /closures; PUT /closures/{localDate}; DELETE … | read/write schedule.all; future conflicts reject |
| GET /clients; GET /clients/{id}; GET /clients/{id}/appointments | clients.read.all/assigned; scoped history; residential address only full CRM permission and necessary use, never assigned staff DTO |
| POST /clients; PATCH /clients/{id}; POST /clients/{id}/archive | clients.write.all; no auto-link based on email |
| GET /clients/{id}/notes; POST /clients/{id}/notes; PATCH /clients/{id}/notes/{noteId}; DELETE … | matching notes.read/write scopes; audit changes, no body in audit |
| PUT /clients/{id}/preferences/whatsapp | clients.write.all and recorded consent evidence (not arbitrary toggle) |
| GET /members | team.read (minimal DTO) or owner |
| POST /invitations; GET /invitations; POST /invitations/{id}/revoke | team.manage owner only; invite token email |
| PATCH /members/{id}/status; PUT /members/{id}/roles | owner-only team/roles.manage; protect owner |
| GET /permissions; GET /roles; POST /roles; PATCH /roles/{id}; DELETE … | owner-only roles.manage; reject reserved grants or deletion of assigned/protected role |
| GET /settings; PATCH /settings | settings.read/write; version, safe whitelisted fields; timezone changes blocked with future appointments unless migration policy designed |
| GET /notifications; POST /notifications/{id}/retry | notifications.read/retry; safe sanitized states and only retry definite failures |
| GET /legal/documents; POST /legal/documents; POST /legal/documents/{id}/publish | owner-only legal.publish; immutable published version; validity checks |
| GET /privacy-requests; PATCH /privacy-requests/{id} | owner-only privacy.manage; documented response/identity check |
| GET /audit | owner audit.read; sanitized, paginated |

Identity and backoffice refinements (implemented): per-address limits on register, resend and forgot are silent (202, nothing minted or revoked); login never blocks an address across sources. A mailbox-only proof (reset or invite on a never-verified account) discards the unproven profile, acceptances and WhatsApp opt-in. Accepting an invitation while signed in rotates the session cookie. `bootstrap-owner` needs `--new-business` once any owner exists. Professional `membershipId` changes are owner only; explicit `null` unlinks. Client writes are one `ClientInput` shape (create needs givenNames; on PATCH an empty string clears an optional field). Client notes assigned-scope writers change only their own notes. Staff WhatsApp grant needs noticeDocumentId, the stored phone and evidenceMethod. A role held by a member or pending invitation cannot be deleted. Only failed appointment notifications can be retried. Clients with future confirmed appointments cannot be archived.

Messaging, federated login, legal and privacy (implemented):

- `GET B/public/business` adds `whatsapp`: `disabled` | `simulated` | `live`. Settings add `whatsappEnabled` (business switch, default off). `GET /auth/me` adds `hasPassword` and `linkedProviders`.
- WhatsApp is sent only with: provider and business switch on, active client, latest consent granted for the stored number, and that number verified. Verification is staff assisted: `PUT B/admin/clients/{id}/preferences/whatsapp/verification` {verified, phone, method: in_person|phone_call|written_form|message} (clients.write.all, audited). A new number drops consent and verification.
- Notification states add delivery evidence from the webhook. `unknown` is never retried automatically or manually.
- `GET /auth/oidc/{provider}/start?returnTo=booking|profile|admin|appointments` answers 303. The callback redirects to the return page, `/onboarding`, `/cuenta/perfil?linked={provider}` or `?error=` `oidc_failed` | `oidc_account_exists` (only when the provider asserts the address; otherwise the outcome matches a new sign-up and the owner is mailed) | `oidc_email_required` (on `/ingresar`; linking failures on `/cuenta/perfil`). `POST /auth/oidc/{provider}/link` {password?} returns {authorizationUrl}; accounts without a password need a sign-in within the last 5 minutes. Cookie `__Host-auth-flow` (10 minutes). Accounts created this way have no password: the verification link must be opened with the signed-in session.
- Legal: `GET/POST B/admin/legal/documents`, `PUT .../{id}` (drafts only), `POST .../{id}/publish` {effectiveAt?}. Publishing a version lower than one already published answers 409 INVALID_TRANSITION; only already effective versions become superseded. Production refuses demo or `[bracketed]` text and a business without legal name and contact email.
- Privacy: `GET/POST B/me/privacy-requests` (body {type, details?}; list is {items, nextCursor}). `GET B/admin/privacy-requests?status=`, `PATCH .../{id}` {status?, dueAt?, dueReason?, identityMethod?: verified_account|in_person|phone_call|written_form, note?} (`dueAt` is extension only, later than the current date, at most 30 days after reception, and needs `dueReason`, max 500, no personal data; old and new dates are audited), `GET .../{id}/export?includeNotes=` (needs a recorded identity check), `POST .../{id}/anonymize` (deletion request in_review; 409 SCHEDULE_CONFLICT while future appointments exist). Due date: 5 weekdays, holidays not considered. Correction uses the existing client editing endpoints.

## Webhook and health

GET /webhooks/whatsapp validates configured verification token and challenge only when provider enabled; POST verifies HMAC signature over raw body using configured app secret, size limit, durable dedup, returns quickly. Not cookie-authenticated. Ignore inbound marketing/chat content in MVP; process outbound status and opt-out keyword handling if safely matched to opted-in client/contact, otherwise route for owner review. Do not echo or log arbitrary content. Status updates monotonic; duplicate/out-of-order safe.
GET /health/live (process); GET /health/ready (DB + migrations; report provider degraded separately). Internal health endpoints no secret configuration.

## Example booking

```http
POST /api/v1/b/demo-salon/me/appointments
Idempotency-Key: 3e72b235-83dc-4c51-b52e-085fd18f3d30
Content-Type: application/json

{"serviceIds":["<haircut-uuid>","<nails-uuid>","<color-uuid>"],"professionalId":"<uuid>","startAt":"2026-12-18T15:00:00Z","quoteFingerprint":"<current-quote>"}
```
201 includes id, version, status, ordered items[{serviceId,serviceName,durationMinutes,priceMinor?,currency?}], professional summary, startAt, serviceEndAt, blockedUntilAt, totalServiceMinutes, bufferMinutes=30, timezone, optional totalPriceMinor/currency, notification statuses queued/skipped; no internal job payload. IDs are placeholders, not valid fixture. If ambiguous/expired availability, 409 and UI refreshes slots. Frontend must retain draft and never show success until HTTP commit result.
