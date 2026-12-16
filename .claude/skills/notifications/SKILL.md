---
name: notifications
description: "Implement durable PostgreSQL outbox/scheduler, transactional email and official WhatsApp delivery."
---

# notifications

Read docs/05-notifications.md + data model. Insert job with state change, deterministic dedupe, SKIP LOCKED lease/fence, no provider inside transaction, bounded retry only definite failures, mark uncertain, no exactly-once external claim. Check current appointment/contact/consent before send; obsolete cancelled/rescheduled reminders. SMTP Mailpit for dev, approved Meta templates and opted-in verified contact; fake never network; no live send in tests. Validate raw webhook HMAC and dedup monotonically; store sanitized errors/provider IDs only. Test failure, retry, stale, revoke, signature, restart, disabled paths.

V3: one event/job set per appointment bundle, list services and actual expected service end; no residential address or private notes in messages. Mandatory phone entry is separate from optional verified WhatsApp consent.
