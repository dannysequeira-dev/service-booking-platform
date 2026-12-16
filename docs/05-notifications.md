# 5. Notifications: email and WhatsApp

Transactional communication, not marketing. Standardize a single notification_jobs table (durable PostgreSQL outbox/scheduler). Account creation, recovery, invite, booking and changes enqueue in same DB transaction as corresponding state. Avoid separate broker. Worker executes with independently configured feature flags and drivers.

| Event | Email | WhatsApp |
|---|---|---|
| account verification | required for local onboarding, including federated contact | no |
| account activated / welcome | once after verified (desired confirmation) | no |
| password reset / team invite | required when requested | no |
| appointment confirmed | yes, if valid authorized email | optional opted-in |
| rescheduled / cancelled | yes, if valid authorized email | optional opted-in |
| reminder | configured (default 24h) | configured + opted-in |

No duplicate welcome on verification retries. Multi-service appointment emits one confirmation per channel, not per service; show start and service end, no address/private notes, optionally explain reserved buffer. Phone is required in customer profile but WhatsApp opt-in/verified number remain independent. Templates include business, ordered service names and summed service duration, professional, date/time in business timezone and safe link to authenticated detail (no private notes or sensitive metadata). Do not attach contact records or use tracking pixels. If booking is too near for reminder offset, skip it; don't send outdated reminder immediately. Reminder offsets configurable; by default one.

## Delivery lifecycle

- Unique deterministic dedupe key per event/channel/recipient/appointment version (reminder includes offset), define scope for identity token/invite to permit resend. Commit state and job together. Recheck appointment version/current status, account/contact and opt-in before claim/send; mark stale/revoked/invalid/disabled jobs skipped/cancelled with reason. Recheck as near provider call as feasible and acknowledge a message already submitted cannot be recalled.
- Worker polls due jobs and claims with short transaction SELECT … FOR UPDATE SKIP LOCKED; set processing lease token, deadline, attempts, commit. Do not hold DB transaction during provider calls. Fenced update by lease token; timeouts below lease and heartbeat if needed. Obsolete pending jobs on cancel/reschedule in same transaction; do not overwrite a submitted message status with cancelled.
- Retry only definite transient failures (429 with Retry-After or provider-confirmed not accepted; exponential backoff + jitter, bounded attempts). Permanent invalid destination/template/permission fails visibly without retry storm. If timeout/crash means provider may have accepted but local receipt unknown, mark unknown (including crashed lease after attempted provider send) and reconcile manually/provider webhook; do not blindly replay. Distinguish provider accepted/sent vs delivered vs read; SMTP acceptance is not proof of inbox delivery. No claim of exactly-once external messaging; dedupe internal enqueue and fenced claims. Use stable provider idempotency key if supported; still respect ambiguous failures. On restart safe claim of unsent jobs, reconcile uncertain.
- Manual retry only definite failures after correction, same logical key with audited attempt; never re-enqueue an obsolete reminder or circumvent consent. Expose counts, sanitized errors, last attempt and status; never expose secrets or OTP/token contents.
- Minimize stored destination and template variables; encrypt sensitive tokens as in data model. Strip sensitive payload after expiry/success; retention configurable. No PII logs. Worker health and queue lag visible via structured logs/metrics.

## Email

Use SMTP adapter; Mailpit in development. Production use authenticated TLS SMTP or provider-approved relay, verified sender domain and DNS SPF/DKIM/DMARC (operator task), clear sender/reply-to. Do not invent credentials. Template escaping, no raw user HTML; plain text alternative. Links use fixed base URL. Real delivery test with authorized test recipient before production; no live mail in automated tests. Default dev mailpit only.

## WhatsApp

Use official Meta WhatsApp Business Platform / Cloud API, no WhatsApp Web automation or personal-number session hacks. Operator must configure business account, phone number ID, secure token, Graph API version, webhook app secret & verification secret and approved transactional/utility templates per locale where required. Use approved templates for proactive appointment confirmations/reminders/changes/cancellations. Explicit opt-in before proactive WhatsApp; separate from terms and marketing; record source, notice/version, time and phone. Provide easy preference withdrawal in app and route through webhook for supported opt-outs; no marketing campaigns. Do not permit sending on unverified/unconsented destination; staff captures evidence of legitimate consent and confirms destination, customer self-service confirms number ownership via approved verification process/provider or owner-assisted verification; until verified, disabled. For demo seed an explicit fake-verified contact only in test/dev.

Driver values disabled/fake/meta. Fake records local masked results and no network, clearly labeled in UI; meta validates config and fails closed for incomplete approved templates. Disabled does not break booking/email; show unavailable or skipped. Feature toggle per business, single deployment credentials only; later per-tenant secure secret storage. No API key exposed in Next.
- Outbound: send only configured template ID/name and allowed positional variables, capture provider message ID.
- Inbound webhook: verify subscription challenge, HMAC signature raw body, dedup status event, match message ID and correct phone/business, persist minimal status data, monotonic updates and safe opt-out handling.
- Provider costs/limits/templates are external; no guarantees of approval or delivery. Real Meta verification is a launch dependency; do not fake production evidence.
