# Data model / migration contract

This is a logical schema specification, not an executable migration. Use UUID PKs, explicit foreign keys, timestamptz UTC instants, checks, natural uniqueness where needed, created_at/updated_at where mutable. Use text with CHECK or documented enums. No floating-point money. Every business-scoped relationship must use composite FK (business_id, referenced_id) to a UNIQUE (business_id,id) parent where applicable. All tenant queries require business_id. Soft-deactivate catalog/staff/client where history references it; privacy deletion is separate.

## Identity (global)

| Table | Fields and constraints |
|---|---|
| users | id; email display + normalized unique key; display_name; email_verified_at; status pending/active/suspended; timestamps; deleted/anonymized handling |
| password_credentials | user_id PK/FK; password_hash; updated_at (absent for OAuth-only until explicitly set) |
| external_identities | id; user_id; provider, issuer, subject UNIQUE together; linked_at; no access/refresh tokens |
| sessions | id; user_id; token_hash UNIQUE; last_seen_at; idle_expires_at, absolute_expires_at, revoked_at; CSRF secret/hash |
| identity_tokens | id; user_id; purpose verify_email/reset_password; token_hash UNIQUE; expires_at, consumed_at, revoked_at; target email binding |
| oidc_transactions | id; state_hash UNIQUE; nonce; encrypted pkce_verifier; provider; browser binding; allowlisted return key; linking user optional; expiry/consumption |
| rate_limits | key_hash, window_start composite PK, count, expiry; no raw IP/email storage; atomic increments |

## Business, access and catalog

| Table | Fields and constraints |
|---|---|
| businesses | id; slug UNIQUE; display_name; legal_name; contact_email, contact_phone/address; locale, timezone; status; theme JSON validated tokens; policy (lead_minutes, horizon_days, cancellation_cutoff_minutes, slot_step_minutes, reminder_offset_minutes); currency; version |
| memberships | id; business_id, user_id UNIQUE; status invited/active/suspended; system_owner bool; timestamps; owner protected at service+transaction level |
| permissions | key PK, description, owner_only bool; seeded catalog (docs/03-security.md), never editable by end user |
| roles | id; business_id; name UNIQUE per business, description, protected flag |
| role_permissions | business_id, role_id, permission_key composite PK |
| member_roles | business_id, membership_id, role_id composite PK |
| staff_invitations | id; business_id; normalized_email; token_hash UNIQUE; intended role IDs via separate rows/staged validated data; created_by membership; expires_at, accepted_at, revoked_at |
| professionals | id; business_id; optional membership_id UNIQUE per business; public_display_name, bio (plain text, bounded), public_profile_published bool, photo_asset_id optional, active, schedule_version, timestamps; public profile publish authorized and photo consent recorded |
| specialties | id; business_id; name, active; unique normalized name per business |
| professional_specialties | business_id, professional_id, specialty_id composite PK; active |
| professional_media_assets | id; business_id, professional_id; generated immutable storage_key; verified MIME, bytes, dimension, digest; processing state; uploaded_by; created_at; retired_at; no original filename/public file path; composite scoped FKs |
| services | id; business_id; name, description; optional default_duration_minutes >0 (editor suggestion only); optional default_price_minor >=0 and currency (both or neither); active; timestamps; version; dynamic catalog, no per-service buffer |
| professional_services | business_id, professional_id, service_id composite PK; active; duration_minutes >0 REQUIRED per professional/service; optional price_minor override and currency (both or neither); version; price fallback catalog default if no override; no buffer or duration fallback |

One location implicit in businesses. Default business currency validates all item price snapshots; aggregate price provided only if all items priced consistently. later add locations and assignments through migration, do not prematurely create empty location hierarchy. Owner CLI seed permissions and owner membership/role without default password; sample data separate development command.

## Schedules and appointments

| Table | Fields and constraints |
|---|---|
| weekly_hours | id; business_id, professional_id, weekday (ISO 1–7), opens_at time, closes_at time/end-of-day representation, version; 0+ disjoint intervals per day; explicit midnight handling; no overnight row |
| schedule_overrides | id; business_id, professional_id, local_date UNIQUE per business/professional; closed bool; timestamps |
| override_intervals | id; business_id, override_id; from_local, to_local; closed override has none |
| business_closures | id; business_id, local_date UNIQUE, reason; entire day |
| appointments | id; business_id, client_id, professional_id; status; start_at/end_at (end_at = service end), blocked_start_at/blocked_end_at; total_service_minutes >0; buffer_minutes =30 CHECK; timezone/professional_name snapshot; optional aggregate price/currency (only if all items priced in same currency); version >=1; created_by_user_id optional/system context; customer_visible_reason bounded; timestamps/cancellation/outcome metadata |
| appointment_items | id; business_id, appointment_id, service_id; position >=1; service_name_snapshot, duration_minutes_snapshot >0, price_minor_snapshot/currency optional; professional_service_version and service_version snapshots; UNIQUE (business_id,appointment_id,position), UNIQUE (business_id,appointment_id,service_id); ordered immutable until explicit reschedule recalculates current snapshots, old/new summary retained in appointment_events |
| appointment_events | id; business_id, appointment_id, version; event_type created/rescheduled/cancelled/completed/no_show; actor user optional; occurred_at; structured safe before/after schedule/status; internal reason category vs customer-safe reason; UNIQUE appointment+version |
| idempotency_keys | business_id, actor_user_id, operation, key UNIQUE; request_hash; safe result reference/status; created_at, expires_at |

Appointment exclusion constraint described in docs/04-booking.md uses btree_gist. Index appointments (business_id,start_at), (business_id,professional_id,start_at), (business_id,client_id,start_at DESC), (business_id,status,start_at); filters bounded. Enforce legal status transitions and exact interval geometry per docs/04-booking.md; exclusion covers confirmed/completed/no_show, cancellation releases. Index appointment_items (business_id,service_id,appointment_id) for calendar filters. Sum of item duration snapshots equals header total, atomic insert/update and integration tests; no one-service FK on appointment header. Version on schedule settings is separate from appointment version.

## CRM

| Table | Fields and constraints |
|---|---|
| clients | id; business_id; optional linked_user_id UNIQUE per business (partial non-null); given_names, family_names, display_name derived; email, normalized_email searchable; whatsapp_phone_e164; address_country_code, address_line, optional province/locality/district (locale-neutral); origin self-service/staff, status active/archived/anonymized; profile_completed_at; timestamps. Self-service required fields cannot be null/blank to book; offline staff-created records may be incomplete with explicit state, no consent inferred. Privacy erasure allowed according to approved policy. |
| client_notes | id; business_id, client_id, author_membership_id; body plain text length-limited; created_at, updated_at, deleted_at; audit only metadata; no health/financial/ID or sensitive categories |
| client_contact_preferences | business_id, client_id PK, phone ownership/verification state (where applicable), whatsapp_enabled derived from latest valid purpose-specific consent, revised_at; no marketing by default |

A customer profile is one per business. For ordinary self-service customers, registration/onboarding (email or OIDC) requires full given names and family names, verified email, WhatsApp-capable phone normalized E.164, and address (country + free-text address line; optional regional fields). Link in transaction to user; verified account email is canonical, synchronize linked CRM contact on verified email change; never rely on display email from OIDC. Phone requirement is not WhatsApp opt-in; obtain separate voluntary consent and ownership/authority verification before sending. Address private and only visible/editable to customer and staff with full CRM authority; assigned staff receive operational contact subset, no residential address. Internal staff invitations do not require customer address unless separately onboarding as customer.  Account sign-up never automatically claims an offline CRM record by matching email or phone. Safe manual reconciliation requires verified contact, staff permission and customer confirmation; MVP may keep potential duplicate flagged but not merged. Offline clients may lack verified account, but staff must record consent source and permission to contact before WhatsApp; no automatic consent from phone existence. Confirm displayed destination before enrollment, verify locally where possible; changing phone revokes existing opt-in and pending sends until new valid opt-in. Email recipient from verified self-service account or explicitly supplied staff contact with documented authority; if absent no send and UI status.

## Notifications

| Table | Fields and constraints |
|---|---|
| notification_jobs | id; business_id nullable only global identity mail; user_id/client_id/appointment_id as applicable; appointment_version nullable; event_type, channel, recipient reference/snapshot (encrypted if sensitive); payload minimal; unique dedupe_key; state queued/processing/sent/delivered/failed/unknown/skipped/cancelled; scheduled_at/available_at; lease_token/lease_until; attempts,max_attempts; provider_message_id nullable; last_error_code sanitized; created_at/updated_at |
| notification_attempts | id; job_id; attempt_number UNIQUE per job; started/finished, result, provider_code sanitized; no raw message/token |
| notification_webhook_events | provider; event_key UNIQUE (stable provider status identity); received_at; matched job FK nullable; processed_at; minimal status metadata; no raw payload storage |
| notification_settings | business_id PK; whatsapp_enabled, template mappings/locale, reminder enabled/offset; secrets not stored here in MVP |

Identity email enqueue and token insert must be atomic. Store hash in token table and encrypt short-lived raw delivery secret in job payload with authenticated encryption; never persist clear token, erase ciphertext after delivery/expiry. Worker resolves recipient safely, not from mutable user request. Job lease fencing prevents stale commits. Index jobs on (state,available_at), scheduled/lease times, provider message ID; prune according to retention.

## Legal and audit

| Table | Fields and constraints |
|---|---|
| legal_documents | id; business_id (configure business before publishing); kind terms/privacy/cookies/whatsapp_notice; locale; version, content_hash, text; status draft/published/superseded, effective_at; UNIQUE business+kind+locale+version; published version immutable |
| legal_acceptances | id; business_id, user_id; document_id, document_hash, accepted_at; action acceptance/acknowledgement/required_processing_consent; source; unique enough to dedupe retries; no consent inferred from browsing |
| consent_events | id; business_id, client_id optional/user_id optional, purpose whatsapp_transactional/cookie_analytics/cookie_marketing/processing_necessary as configured; granted bool; document reference/version, captured_at, source, actor; evidence minimal; append regrant/revoke; never store full IP by default |
| privacy_requests | id; business_id, requester_user_id/client_id or verified contact; type access/correction/deletion/withdrawal; status received/in_review/fulfilled/rejected; received_at, due_at, resolved_at; assigned_member; safe outcome metadata |
| audit_events | id; business_id, actor_user_id nullable, action, entity_type, entity_id, request_id, occurred_at, redacted metadata; append-only through app; no token, contact snapshot or note body |

Public cookie choice can be held in a necessary preference cookie with version and timestamp, or explicit necessary-only defaults; there are no optional trackers in MVP. Authenticated choices can sync to consent_events subject to scope; no forced optional consent. Terms acceptance, privacy acknowledgement and purpose-specific consent are distinct. Audit/retention must minimize personal data and respect approved erasure policy; anonymize only after assessing justified retained obligations.

## Migration order

1 identity + rate limit; 2 businesses, access, roles/invites; 3 catalog, professional media/specialties/assignments and scheduling; 4 CRM, appointment header/items + exclusion; 5 notifications; 6 legal/audit. Seed only catalog permission keys; use explicit demo command for dev data. Test up migrations from empty DB and backup restore. Never edit already-applied migration. Review data model against endpoint payloads and generate OpenAPI with actual implementation.

## Public professional media storage

One profile photo per published professional initially. Store binary in persistent professional_media volume via Storage adapter; DB stores generated key and validated metadata. One deployed API instance and volume initially; object storage adapter later for horizontal scale. POST multipart image JPEG/PNG/WebP only; max 5 MiB, dimension/pixel limit, validate magic bytes and decode/re-encode to safe JPEG/WebP with stripped EXIF; reject SVG, animated/invalid/polyglot or oversized input, no remote URL ingestion. Random immutable key, no client filename/path traversal, stage then publish after successful DB update; orphan cleanup safe, no broken photo on failure. Serve only public photo for active published professional through tenant-scoped Rust DTO/API, safe Content-Type, nosniff, cache versioned media where appropriate; depublication removes access and purge/caching policy documented. Admin photo upload/remove requires catalog.write and authorized publication; employee consent/authorization and fallback initials for unavailable image. No client photo upload. Backup/restore DB + media consistency, delete/replace old photos per reviewed policy.
