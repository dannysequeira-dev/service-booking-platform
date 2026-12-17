# UI decisions (design-director, 2026-12-16)

Based on PRODUCT.md, DESIGN.md, design/theme.tokens.json and docs/06-frontend.md. No third-party plugin critique was available for this pass.

## Tokens → roles (map through Neshel's real theme variables, not the JSON names)
canvas = page and protected-buffer fill; surface = cards/forms/sidebar; surfaceRose = selected service, filter pill, rose appointment block; surfaceBlue = slot buttons, selected date/nav, blue block, info banners; accentRose/Blue = decorative outlines only, never text or sole cue; primary/text navy = body, headings, primary button, selected slot; textSecondary = labels; textMuted = captions, timezone, buffer label; border = dividers; controlBorder = inputs and buffer dashed outline (verify 3:1 on canvas); focus = 2px ring + 2px offset. Status = text label plus success/warning/danger. No gradients, glass, card shadows, dark surfaces. `color-scheme: light`, no `prefers-color-scheme` branch.

## Type and spacing
hero 44 (36 mobile) / page 30 (26) / section 22 / card title 18 / body 16 / supporting 14 / caption 13; tabular-nums for times. Spacing 4/8/12/16/24/32/48. Radii 10 control, 14 panel, 16 overlay. Touch targets ≥44px.

## Routes
Public: `/ /reservar /ingresar /registro /verificar /recuperar /restablecer /invitacion /onboarding /terminos /privacidad /cookies /contacto`.
Customer: `/cuenta/citas[/id] /cuenta/perfil /cuenta/privacidad`.
Admin: `/admin /admin/agenda /admin/clientes[/id] /admin/servicios /admin/profesionales /admin/horarios /admin/equipo /admin/roles /admin/notificaciones /admin/configuracion /admin/legal /admin/privacidad /admin/auditoria`.
Public shell: Navbar + MobileMenu, ≤3 links + "Agendar cita", Container ≤1120. Admin: AppShell sidebar 224px; <1024px becomes a Sheet.

## Booking `/reservar`
Stepper (`ol`, `aria-current="step"`, focus moves to step h1): Servicios → Profesional → Horario → Confirmación. Container ≤860, desktop sticky summary card.
- Servicios: native checkboxes as rows; "Continuar" disabled with a visible reason.
- Profesional: radio cards (photo or initials, bio, specialties, per-service duration, total). Only pros offering all services; empty state "Nadie ofrece esta combinación. Probá quitando un servicio." Changing services clears pro/slot/quote.
- Horario: date navigator + `aria-pressed` slot buttons; only available starts; timezone caption; empty-day action.
- Confirmación: `dl` summary, start–end, total time, "Reservamos 30 min adicionales de preparación después de tu cita", cancellation policy, unchecked WhatsApp consent. Pending button, one Idempotency-Key per intent. Success shows the committed ID and real notification status.
- 409 SLOT_UNAVAILABLE → back to Horario with focused alert and refreshed slots. QUOTE_CHANGED → highlighted new summary, explicit reconfirm. Signed-out draft (ids/time only) kept in sessionStorage.

## Agenda `/admin/agenda`
Toolbar: Hoy, prev/next, date+timezone, Día/Semana/Lista toggle, professional/service/status filters, "Nueva cita".
Día (≥1024): time axis + one column per professional. Appointment block (3px left border) followed by a distinct dashed **buffer block** ("Margen protegido · 30 min · hasta 12:30"), same hit area and accessible name. Semana: one professional, condensed. Lista (default <1024 and keyboard alternative): day sections, one row per appointment.
Detail in a Sheet; terminal actions confirmed by AlertDialog. No customer address here.

## Other admin
Clientes: search + paginated table; tabs Historial / Notas internas ("Uso interno") / Contacto. Profesionales: photo upload preview, bio counter, specialty chips, duration matrix (service × offers + minutes). Horarios: weekday intervals, exceptions, actionable 409 lists. Roles: permission matrix with own/all scope; owner locked.

## Forms, states, a11y, copy
Visible labels; inline errors with `aria-describedby`/`aria-invalid` plus a focused error summary. Skeleton loading, one-sentence empty + action, error + "Reintentar", no optimistic success, `aria-live` results. Separate, unchecked WhatsApp consent after the private address field. WCAG 2.2 AA, full keyboard path, skip link, `lang="es-CR"`, `<time datetime>`, reduced motion. Copy: es-CR with "vos", sentence case, what happened + what to do; strings in an i18n dictionary.

## Visual QA
Widths 360/768/1280/1440 with synthetic data only; dark OS preference still computes canvas #F8FAFD; no horizontal overflow outside the agenda lane; no console/hydration errors or external requests.
