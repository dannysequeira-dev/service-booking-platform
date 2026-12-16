# 1. Product and MVP scope

## People

| Actor | Primary needs |
|---|---|
| Visitor | View business, active services, bookable professionals and available times; legal and contact pages |
| Customer | Register/sign in, verify account, book/reschedule/cancel within policy, see own history, manage contact and WhatsApp preferences, request access/correction/deletion |
| Professional | See assigned appointments, operational client details if permitted, mark outcome, optionally maintain own schedule and add notes |
| Reception | Book for existing/new client, maintain client directory, manage agenda and cancellations, limited settings |
| Master/owner | See every appointment across professionals in business, manage staff/invitations/roles, availability, services, client history, notices and settings |

Owner is an operational business administrator, not a platform-wide superuser with access to other tenants. A person may have a customer profile and a staff membership. Professional resources can exist without a login (optional member link).

## Core journeys

1. Public landing: choose one or several services → professional eligible for ALL → available date/time → if not signed in, register/email confirmation or optional OAuth → return to selection, recheck availability → explicit final confirm → success showing appointment details + email status. Login/signup never reserves a time; do not restore PII from URLs or browser storage.
2. Registration: email/password (or OIDC), full given names and surnames, verified email, WhatsApp-capable phone, country/address line, mandatory policy acceptances and separate unchecked optional WhatsApp opt-in; verification email. Required contact fields for regular self-service customers; invited internal staff do not provide residential address unless booking as customer. Require verified contact before self-service booking. OAuth begins with disclosure/onboarding, then same legal and contact completion.
3. Customer area: upcoming bookings, detail, cancel/rebook within configured policy, past visits, contact, notification preferences, account recovery and privacy request.
4. Owner creates business settings, services and professional schedules, configures professional public profile (photo, bio, specialties), links services to professionals with individually editable durations, and invites staff; staff joins via verified-email invite.
5. Owner calendar by day/week + agenda list filtered by professional/date/status/service; create for existing or new client, edit slot, cancel, mark completed/no-show; clear policy and conflict feedback.
6. CRM: searchable/paginated clients, contact fields, past and upcoming appointments, private notes with author/timestamps, consent/preferences, archived state. Address private, full CRM scope only. No arbitrary sensitive data fields or customer uploads; professional profile photos exclusively authorized via catalog management.
7. Notification center: recent jobs/status, failure reason sanitized, manual retry only where safe, WhatsApp setup state and opt-in count. Configurable reminder offsets (default 24h). Account confirmation and booking confirmation emails always included for verified destinations; staff booking offline contact may have no email, display this explicitly.

## Business rules/defaults

- Initial rollout: 1 configured business, 1 location. Dynamic service catalog, optional default duration/price suggestion; every professional assignment has its own explicit duration and optional price override. Appointment comprises one or more sequential distinct services with one professional; sum all durations then add exactly 30 minutes once after the entire appointment. No per-service buffer, no override. No checkout/payments.
- Business timezone IANA, default America/Costa_Rica; locale es-CR; no time or currency assumptions in data model.
- Professional must offer every selected service and be active/published. Public profile shows authorized picture, bio and dynamic specialties; private staff information not exposed. Capacity 1 per professional per overlapping blocking range. No group bookings, simultaneous resources, waiting list or cross-location booking.
- Customer prebooking lead 60 minutes, horizon 60 days, cancellation/reschedule cutoff 12 hours, slot grid 15 minutes, reminder 24 hours: configurable suggested defaults, NOT asserted business policy. Staff with permission can override lead/cutoff but never collision, closed schedule or cross-business constraints. Owner can edit schedule to accommodate an exception explicitly.
- No guest public booking in MVP; staff can book offline clients, with verified origin of contact preferences.
- Confirmation immediate after commit; no approval queue. Status confirmed/completed/cancelled/no_show. Reschedule updates the appointment with version and history, not a cancellation plus hidden new booking.
- No appointment self-edit after start or terminal status. Professional marks completed/no-show after service end; the 30-minute occupied buffer remains reserved; staff/owner can correct terminal status via separately audited future extension, not destructive edits in MVP.

## Non-goals today

Payments/deposits/refunds, subscriptions/billing, shifts/payroll, inventory, POS, multi-location UI, self-service signup of new businesses, native apps, bot chat/marketing campaigns, AI, analytics/tracking, photos of clients, advanced resource/capacity planning, calendar integrations, marketplace. The architecture must not block these later but do not build them now.

## Definition of usable

Local demo from a clean checkout: bootstrap an owner through a CLI/invite, configure professional profiles, specialties, services and per-person durations/hours, sign up a customer with full required profile, open verification email in Mailpit, book a multi-service bundle with one 30-minute buffer and collision prevention, see confirmation in Mailpit, find booking in owner calendar, edit/cancel, show history and notes, demonstrate permissions and WhatsApp consent/fake delivery status. Real providers are enabled only after operator credentials and approval.
