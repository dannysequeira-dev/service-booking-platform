---
name: neshel-ui
description: "Use actual stable Neshel-UI packages, CSS tokens and components with Next App Router."
---

# neshel-ui

Read docs/06-frontend.md, DESIGN.md, design/theme.tokens.json; upstream https://github.com/dannysequeira-dev/neshel-ui and docs https://neshel-ui.vercel.app/en/docs/examples/starters/. README reports 0.1.0 published, React 19; verify registry/peer deps and exact package exports, install only released compatible packages, pin and lock. Use @neshel-ui/config/tokens.css, @neshel-ui/layout/styles.css, @neshel-ui/typography/styles.css, @neshel-ui/components/styles.css or actual starter CSS order. Map design semantic roles to verified token names through neshel.config.ts / supported theme generation; JSON design roles are not asserted API names. Use Stack/Grid/Container; Heading/Text; published buttons/forms/shell/cards where available. Small client islands only for interactive components; check import/SSR/hydration/portals/a11y. If calendar is absent compose accessible primitives, native semantics. Never import @neshel-ui/animations or wholesale MUI/shadcn/Tailwind component replacement. Light only: set color-scheme: light, explicit light theme, no dark toggle/media auto switch; verify computed styles with dark OS preference. See DESIGN.md for palette. No upstream edits.

V3 reservation screens: multi-select services; only professionals who offer all with photo/bio/specialties, per-item durations and total; then available slots; review sum + one 30-min buffer; stale quote/slot handled. Staff duration matrix, public-profile media editor, calendar distinct protected buffer. Full customer profile form with private address and separate WhatsApp consent. Light-only still.
