# Design system direction — light only

## Concept: soft editorial salon + orderly operational workspace

Fresh, approachable and polished without stereotypical beauty flourishes. The public booking journey is calm and inviting. The admin workspace favors information density and scanning speed. Both use the same Neshel-UI theme, visual components and semantic palette. Light theme only: no dark-mode media fallback, no dark toggle, no dark admin shell; deep navy is ink and a small primary-action accent, not a dark theme.

Use real published Neshel primitives and controls, CSS custom properties, semantic roles mapped through supported API. Source palette: design/theme.tokens.json. A plugin suggestion cannot change this direction or introduce a competing design system.

## Palette

| Role | Hex | Use |
|---|---|---|
| canvas | #F8FAFD | app canvas light blue-white |
| surface | #FFFFFF | cards, forms, panels |
| pink surface | #FBEAF1 | selected/filter tint, gentle service accents |
| blue surface | #E8F2FC | calendar slots, selected date, calm information |
| pink accent | #E9B8CF | decoration/tint border only; never small text on white |
| blue accent | #B9D6F2 | decorative highlight, never low-contrast small text |
| navy | #142740 | primary text, primary action background |
| ink-secondary | #40536B | labels/descriptions |
| muted | #56677D | muted text, accessible labels |
| rose ink | #8A3E61 | rose text on pink/white |
| blue ink | #235A85 | blue text on blue/white |
| border | #DCE3EC | decorative divider; stronger #8195AC for input outlines/focus as needed |
| success | #22654B / #E9F6EE | completed/confirmed when appropriate |
| warning | #835413 / #FFF3DB | pending/attention |
| danger | #A1354A / #FCE9ED | cancellation/error |

Never rely on color alone; combine label/icon/outline. Test actual contrast AA ≥4.5:1 normal text, ≥3:1 large text and interactive boundaries where required; pastel fills need dark ink. Use light color-scheme and explicit theme. Focus ring navy/blue; visible keyboard focus, high contrast boundaries. Use self-hosted/font packages only after license check; no unnecessary third-party web requests.

## Typography and spacing

Use Neshel metrics-aware typography. Choose one readable sans-family with Spanish support, e.g. locally hosted Inter or system sans as fallback; optional restrained editorial serif for ONE landing hero heading only if licensed and not at expense of readability. Do not add decorative font pairing to admin. Page title 28–32px, public hero 36–48px responsive, section title 20–24px, normal body 14–16px, supporting text 13–14px, tabular time numerals. 4px grid (4/8/12/16/24/32/48), 12–16px panel radii, 8–12px controls, subtle single-outline cards; minimal shadows only overlay. Touch targets at least 44px recommended. Desktop max content width public 1120px; booking centered <=860px. Admin sidebar 216–232px desktop, responsive drawer at narrow widths. Whitespace intentional; no unnecessary card nested inside card.

## Public booking flow

- Landing: simple top bar with configurable business wordmark, three useful nav links max (Servicios, Mis citas, Reservar), visible primary CTA; optional salon-owned real photography only if provided/approved, otherwise intentional clean text-first hero. Grid of real service names/duration/optional price and direct booking CTA. No invented reviews, percentages or promotions.
- Reservation: desktop main form 2/3 + narrow live summary 1/3; mobile single column with summary at confirm. Step labels Servicios → Profesional → Horario → Confirmación; only actionable details. Show selected services and estimated duration/price until professional is selected, eligible professional selection with authorized portrait/fallback, bio, specialties and exact per-service durations; then available dates, keyboard accessible date and times, clear normal/selected/disabled states.
- Confirm: explicit date/time/timezone, ordered service bundle, professional, summed service duration, expected service end and one 30-minute scheduling cushion, policy, necessary contact/consent. Primary “Confirmar cita.” Result reflects committed ID and notification statuses; no false email claims. On conflict preserve selection and display available alternatives. Authentication return resumes selection, not reservation.
- Account: upcoming/past tabs, compact rows/cards, view/change/cancel, legal and WhatsApp preferences. Never show staff notes.

## Admin composition

- Clean white/navy-text navigation sidebar, subtle blue selected nav. Header title with date/timezone, search or action only when relevant, profile menu. No full dark nav.
- Agenda main page: top toolbar date navigation, “Hoy”, day/week segmented control, filters professional/service/status, “Nueva cita” navy action. Left time axis + professional columns on desktop, role-scoped appointment blocks in pastel blue/pink with dark text and a visually lighter/hatch/label 30-minute protected buffer zone, readable start & service bundle/client (staff authorized). Avoid decorative metrics; compact today totals only if actually useful, not fake. Accessible equivalent list for mobile/keyboard with chronological grouping.
- Appointment detail drawer: title, client, service, professional, date/time, status, change/cancel/complete actions with confirmation; no clutter or overlaid content.
- Clients: search, paginated table with name, contact masked/minimal as permission allows, next/last visit; detail follows history/notes/contact tabs. Avoid redundant cards. Notes plainly labeled internal and author/date; dangerous actions explicit.
- Schedule: weekly editable grid + overrides/closures; display conflicts as actionable list. Role permissions checkbox grouped by module and own/all scopes. Settings and notifications: simple tables + form sections, visible honest integration status.
- Mobile: drawer menu, sticky useful header only, agenda list instead of horizontal calendar by default, tap-sized controls and forms, no hidden primary action behind horizontal overflow.

## State library / quality

All screens: loading (layout-preserving skeleton), empty (short meaningful CTA), validation (field+summary), error (retry where appropriate), 409 (explain selection no longer available, refresh), disabled (reason text), success (status from API). No forced optional consent. Status colors accompanied by text. Motion minimal and reduced-motion compatible; no cinematic decoration. Verify 360/768/1280+ and keyboard from start to finish; no dark mode under OS dark setting. Screenshots and tests use synthetic data only. Plugin and browser workflow in docs/10-design-tooling.md.
