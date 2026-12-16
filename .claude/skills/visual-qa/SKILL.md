---
name: visual-qa
description: "Verify real UI visually and behaviorally via Playwright and accessibility checks."
---

# visual-qa

Read DESIGN.md and docs/10-design-tooling.md. Coordinator may use approved Microsoft Playwright MCP on localhost synthetic fixture only. Otherwise implement/run deterministic Playwright tests and screenshots. Capture 360, 768, 1280/1440 widths, booking steps and admin day/week/agenda; check long names, Spanish wrap, no accidental overflow, focus, keyboard names/errors, contrast, empty/loading/failure and 409. Check color-scheme stays light under dark OS preference, no external trackers/network, no hydration/console errors. Compare to design tokens, fix in source, render again; screenshot only synthetic records. Report screenshot paths and actual results, not generic critique. Browser MCP is exploratory; tests in repo remain required.

V3: run on trusted local HTTPS https://localhost:8443 (test CA explicit), verify no mixed content, secure sessions, Nginx redirect. Test mobile service multiselect, photo/bio/specialties, all-service filter, individualized durations, slots, unavailable state, confirmation buffer and protected buffer block in owner agenda. Synthetic private fields only.
