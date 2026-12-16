# 4. Booking and availability — critical correctness contract (v3)

## Product invariant: service bundle, one professional, one buffer

Customer selects one or several dynamic services, then a professional who can perform **all** selected services, then one available start time. One appointment contains ordered, distinct service items (1–10 initially, configurable upper bound). Services execute sequentially with the same professional, not simultaneously or split among staff. No per-service buffers or pre-buffer. Every appointment, customer- or staff-created, has exactly **one mandatory 30-minute post-service buffer**; fixed in MVP, not editable per service, professional or user.

Every active professional-service assignment explicitly stores that professional's positive service duration in whole minutes, even if a catalog default is provided as an editor suggestion. No fallback to another professional's duration. Total service duration = sum of selected assignments. Service end = start + service duration; blocked start = start; blocked end = service end + 30 minutes. Never accept client-provided duration, buffer, end or price. Store independent snapshots of all line items and aggregate; later catalog edits do not retroactively shift existing reservations. Client-facing duration is service duration; confirmed schedule clearly shows expected end and explains additional internal buffer. Owner calendar shows service block and visually distinct 30-minute protected buffer.

Example: manicure 60 min + haircut 45 min + color 75 min = 180 min. Start 09:00, service ends 12:00, protected through 12:30. Next booking for same professional can start 12:30 if within their working interval. A different professional's durations may differ; calculate independently. A professional with any missing/inactive assignment is not selectable.

## Time

Store actual appointment and event instants in timestamptz. Weekly hours are weekday + local wall-clock opening/closing in configured IANA timezone; exceptions are local dates/time intervals. Initial CR has no DST, but handle DST: resolve local time to zero/one/two instants, skip nonexistent, distinguish repeated times with offset. Overnight hours split into two local-day intervals; merge contiguous intervals after converting to UTC if overnight availability configured. Use half-open [start,end) ranges and elapsed-minute arithmetic. Convert local day boundaries independently, not by adding 24h. Display timezone/offset. Slot query max 31 days.

## Availability

1. Load validated distinct service IDs and active assignments. Filter active professionals by intersection: every selected service must be active and assigned to professional; return public photo, bio, specialties, per-service duration, summed service minutes and fixed buffer. Changing selection/professional invalidates chosen time and quote.
2. Date override fully replaces weekly hours; empty list means closed. Business closure overrides all staff. Schedule writes replace entire day atomically. Do not bridge lunch break, blocked exception or closure.
3. Generate candidate starts on local grid within lead/horizon. Entire [start, service_end + 30 minutes) must fit one contiguous effective opening interval and not overlap any occupied appointment of that professional. Occupancy includes confirmed/completed/no_show (historic intervals stop blocking once blocked_end passes); cancelled releases. Even marking completed/no_show at service end must retain protected buffer. No client data in availability. Return UTC startAt, serviceEndAt, blockedUntilAt, timezone, totalServiceMinutes, bufferMinutes=30 and opaque quote/version fingerprint for exact server-derived catalog/assignment snapshot. No holds. Distinguish repeated DST times.
4. Return valid empty slots when closed, combination cannot fit or occupied gaps too short. Slot preview advisory only, not reservation.

Example: professional working 09:00–13:00 and 14:00–18:00, 15-minute grid, existing occupied blocks 09:00–10:30 and 15:00–16:30. A 60-minute service + 30 minutes needs 90 continuous minutes. Starts 10:30, 11:30, 16:30 fit; 12:00 crosses lunch, 14:00 overlaps, 17:00 exceeds shift and are rejected.

## Mutation transaction

Create/reschedule/cancel/availability-affecting writes: consistent lock order business row (FOR SHARE booking, FOR UPDATE business settings/closures/catalog), sorted affected professional rows, appointment row if relevant; reload/validate current state. Every change to assignments, duration, schedule, catalog/closure follows lock order. No admin bypass. Resolve required customer profile and verified account or staff-authorized CRM client. Verify distinct ordered serviceIds, active professional offers every service, current duration/price, time, working windows, policy and ownership. If quote fingerprint differs return 409 QUOTE_CHANGED with fresh safe preview; customer reconfirms. Collision returns 409 SLOT_UNAVAILABLE with no partial items, event or job. Reschedule preserves service IDs/order and appointment ID; target professional must offer all, recalculate current duration/price preview, require new quote confirmation. Changing bundle requires cancel/rebook in MVP or later explicitly audited operation; no accidental separate appointments.

PostgreSQL final race-safe exclusion:
```sql
CREATE EXTENSION IF NOT EXISTS btree_gist;
-- Illustrative migration fragment, not executable standalone.
ALTER TABLE appointments ADD CONSTRAINT no_occupied_overlap
EXCLUDE USING gist (
  business_id WITH =,
  professional_id WITH =,
  tstzrange(blocked_start_at, blocked_end_at, '[)') WITH &&
) WHERE (status IN ('confirmed','completed','no_show'));
```
NOT NULL keys/timestamps; CHECK total_service_minutes > 0, buffer_minutes = 30, start_at < end_at, blocked_start_at = start_at, end_at = start_at + total_service_minutes * interval '1 minute', blocked_end_at = end_at + buffer_minutes * interval '1 minute'. Cross-row sum of item durations enforced by transactional service and tested (no unsupported SQL CHECK subquery). Unique ordered appointment items with original service UUID/snapshot. Exclusion violation 23P01 → API 409 SLOT_UNAVAILABLE; adjacency at blocked end allowed, not at service end. Only cancellation releases interval; outcomes cannot shorten it. Do not edit historic visits retroactively.

Create uses Idempotency-Key per account+business+operation, canonical ordered request hash and safe result ref in same transaction. Exact retry returns prior result even if quote later changed; differing request → 409 IDEMPOTENCY_CONFLICT. Concurrent same keys protected by unique DB constraint/atomic claim; rollback if booking fails, expiry suggested 48h. Reschedule/cancel require key + expected version, repeated success returns prior result even when version changed. Revalidate auth on replay.

Appointment header and ordered items, snapshots of each name/duration/price, total, professional name/timezone, event with safe old/new bundle summary/version and eligible email/WhatsApp/reminder jobs in same transaction. Never call provider inside transaction. One appointment, one confirmation per channel, not one per service. Return committed booking even if provider failure; no address or private notes in messages. Reschedule obsoletes old unsent jobs; cancel releases range/obsoletes pending reminders. Schedule edits invalidating still-occupied future ranges reject (409 affected IDs for authorized staff); deactivation/removal of assignment with future confirmed bookings rejects. Duration edits affect new/explicitly rescheduled bookings only, never existing snapshots.

## Required tests (real DB + deterministic availability)

- 60-min service = 90 blocked. 60+45+75 = 180 service, 210 blocked (NOT 270). Different professionals' assignment durations differ; inactive/missing service excludes professional. Empty, duplicate, foreign or unknown IDs rejected.
- Service ends 12:00, blocked 12:30: 12:00/12:15 rejected; 12:30 accepted where schedule allows. Completed/no_show retains buffer; cancelled releases. Gap 209 min rejects 210; exact 210 fits. Buffer cannot cross closing/lunch/override/closure. No splitting across professionals or breaks.
- Concurrent overlapping bundles same professional → one confirmed and other 409; separate professional can overlap. Race schedule/duration update, stale quote returns QUOTE_CHANGED. Direct real DB exclusion test. Reschedule recalculates for new professional with all assignments and accepted quote; old interval freed atomically and reminders obsolete.
- Exact idempotent replay one header, N items, one event and one job set. Changed ordered selection under same key rejected. Snapshots survive catalog changes. Test terminal transitions and future schedule conflicts.
- Unauthorized staff/customer, foreign business, DST, adjacency, midnight, lead/cutoff, overrides, empty slots; public responses no client PII.
