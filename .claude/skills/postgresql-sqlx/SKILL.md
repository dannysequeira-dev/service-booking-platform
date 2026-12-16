---
name: postgresql-sqlx
description: "Design and implement PostgreSQL migrations, typed SQLx queries, integrity constraints and transactions."
---

# postgresql-sqlx

Read contracts/data-model.md, docs/04-booking.md and SQLx version docs. UUIDs, timestamptz and PostgreSQL range [start,end); business_id composite FK, scoped unique constraints, NOT NULL and check constraints. Use btree_gist EXCLUDE for confirmed appointments; lock business then sorted professional then appointment; same transaction for event/jobs/idempotency. Review indexes for calendar, clients, worker claims; parameterize every query. Migration numbering append-only; never edit deployed migration or reset volume. Compile/test against isolated real PostgreSQL, concurrency test separate connections, inspect EXPLAIN where justified, test up from empty and synthetic backup restore. No live DB/MCP, no credentials.

V3: appointment header without service_id, ordered appointment_items snapshots, mandatory positive per-professional assignment duration, aggregate sum plus 30 fixed once; exclusion WHERE status IN ('confirmed','completed','no_show') with half-open blocked range. Test direct constraint, snapshots, quote races and all-items-or-nothing transaction.
