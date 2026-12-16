---
name: booking-integrity
description: "Protect appointment availability, timezone, overlap, schedule locking, idempotency and status transitions."
---

# booking-integrity

Read docs/04-booking.md and contracts. Slot list is advisory. Apply lead/horizon, overrides/closures, service/professional active association; compute bundle duration + one 30-minute post-buffer range server-side. UTC instants plus local timezone; DST/overnight boundaries. Transactional exclusion + locks and version, idempotency same key/same hash returns same result, mismatch 409. On cancel release slot, invalidate reminders; no force collision override. Required tests: simultaneous overlap -> one success, adjacency, stale version, reschedule and schedule race, incompatible tenant/customer IDs, DST, cancel and retry.

V3: ordered distinct serviceIds (one or several), one professional offering ALL. Explicit professional_services.duration_minutes, sum each then exactly 30 minutes once after bundle. Never compute per service buffer. Header + ordered appointment_items snapshots, quote revalidation, blocked_end through completed/no_show; cancelled releases. Test fixtures in contracts/booking-scenarios.json; no split professional/lunch gap, exact fit, one concurrent winner. See docs/04-booking.md.
