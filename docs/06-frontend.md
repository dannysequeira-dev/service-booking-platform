# 6. Frontend / design system

## Actual Neshel-UI integration

Owner's repo: https://github.com/dannysequeira-dev/neshel-ui (README verified 2026-12-16). It reports 0.1.0 of five packages on npm, React 19, ESM and RSC-friendly CSS-first tokens, and a published Next.js starter. Install released compatible versions and lock them after inspecting actual package metadata and upstream starter. Do not assume unreleased animations work: private/unpublished. No upstream modifications. Use:
- @neshel-ui/config (theme tokens), @neshel-ui/layout (Box, Flex, Stack, Inline, Grid, Center, Container), @neshel-ui/typography (Heading, Text, Paragraph, Caption), @neshel-ui/components (buttons, cards, forms, overlays, navigation/application shell).
- @neshel-ui/cli optional for generate/validate custom theme. Plain CSS preferred for simplicity; use starter-specific setup if it differs.
- CSS imports verified in upstream README:
```css
@import "@neshel-ui/config/tokens.css";
@import "@neshel-ui/layout/styles.css";
@import "@neshel-ui/typography/styles.css";
@import "@neshel-ui/components/styles.css";
```
Inspect exact exports, accessibility and client boundary for interactive components. Use "use client" at smallest interactive islands, SSR/hydration checked. Do not invent calendar/date picker APIs if absent: implement a small accessible calendar/slot selector using Neshel primitives + native semantics; no replacement component system. External calendar library only if needed and styled using tokens, pinned and justified. Accessible native fallback agenda view.

## Style

White-label: business name/logo/contact/colors configured, no Neshel logo branding by default. **Light mode only:** pastel rose / sky-blue surfaces, clean white canvas and deep navy ink, restrained accents and accessible contrast. No dark toggle, dark shell, dark OS preference switching or dark-theme implementation. Use PRODUCT.md, DESIGN.md, design/theme.tokens.json as mandatory design direction; map semantic roles through verified Neshel theme API. Default locale es-CR, translation dictionary with English-ready strings; dates/time locale-aware, timezone prominent. Use the project design plugins as design/critique input and Playwright for actual browser validation per docs/10-design-tooling.md; never replace Neshel. Honest status labels, no fake statistics or marketing copy.

## Routes and layout

| Route | Content and actions |
|---|---|
| / | business landing, dynamic services, published professional photos/bios/specialties, hours/contact and CTA “Agendar cita” |
| /reservar | 4-step multi-service selection → eligible professional → available slot → review (mobile-first) |
| /ingresar, /registro | auth controls; full given names/surnames, verified email, WhatsApp-capable phone and address at customer onboarding; separate opt-in, enabled provider buttons |
| /verificar, /recuperar, /restablecer, /invitacion, /onboarding | focused forms, token cleanup, generic safe responses |
| /cuenta/citas, /cuenta/citas/[id] | upcoming/past tabs, detail, reschedule/cancel |
| /cuenta/perfil, /cuenta/privacidad | profile, WhatsApp opt-in, cookie settings, privacy request |
| /admin | scoped day snapshot, upcoming agenda, queue problems if permitted |
| /admin/agenda | day/week calendar + keyboard-accessible agenda view, filters, create/manage drawer |
| /admin/clientes, /admin/clientes/[id] | search, contact/history/notes tabs subject to permission |
| /admin/servicios, /admin/profesionales | dynamic list + forms, per-professional service durations, profile photo/bio/specialties and associations |
| /admin/horarios | weekly schedule editor, date exceptions, closures |
| /admin/equipo, /admin/roles | invitations, roles checkbox matrix, clear protected owner |
| /admin/notificaciones | provider state, job list and safe retry |
| /admin/configuracion, /admin/legal, /admin/privacidad, /admin/auditoria | business config, published/draft documents, privacy requests/audit |
| /terminos, /privacidad, /cookies, /contacto | accessible public notices and cookie preferences footer link |

One configured business slug initial (server config resolves it); do not hardcode business id in browser. Future route prefix can be added. Admin desktop sidebar or responsive drawer, page actions clear, no decorative dashboard metrics. Public booking flow persistent draft in component state or safe sessionStorage (service/professional/time only; no secrets/contact); recheck after sign-in and final submission. Error response SLOT_UNAVAILABLE refresh and preserve selections, focus on message. Button pending prevents double-click but server idempotency is authority. Generate key once per intent, reuse retries; new intent new key. Calendar display DST offset if ambiguous. No optimism on committed success.

## Required screens acceptance

Mobile 360px and desktop 1280px: no horizontal scrolling except deliberate calendar lane, accessible agenda alternative. Keyboard navigation, visible focus, labels and error messages, contrast, reduced motion, screen-reader announcements of status. Empty/loading/error states with retry; unauthorized UI hidden but server checked. Owner calendar filters and client history connected to real data. No irrelevant filler metrics. Use actual Neshel components in screenshot/demo and test build/hydration. No consent pre-checked; easy revoke. Test actual light rendering when OS prefers dark. Check 360px, 768px and 1280px+ viewports and fix screenshot/keyboard/contrast issues before signoff.

## Multi-service UX and profile details (v3)
Checkbox/multi-select dynamic services with names, optional default duration/price as estimate until professional selection. Explicit "Continuar" after at least one. Second screen shows only professionals offering ALL selected services; photo (fallback initials), professional presentation/bio, specialties and per-service actual durations, total. Change services or professional invalidates selected date/time and quote. Third screen loads available starts only using all selected IDs and professional, displays empty state and day navigator; summary service time and 30-minute single post buffer. Distinguish expected end vs blocked-until for owner, customer show duration and scheduling note. Confirm screen ordered bundle, professional, date, start/end, service total, one-time buffer, policy and current quote fingerprint; stale duration quote or occupied slot refresh and reconfirm. Staff agenda shows visible protected buffer, list grouping by appointment (not one row per service); filter via item membership. Full name/contact/address UI private; address never in public DTO/calendar card. Staff profile editor photo upload validation/fallback, bio and specialties, service duration matrix per professional. Use Neshel components and existing light design; no new UI kit.
