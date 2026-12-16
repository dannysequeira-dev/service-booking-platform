# Visual implementation input

The approved direction lives in ../DESIGN.md and the palette in theme.tokens.json. This JSON is a product-level token plan and not the exact Neshel schema; use the published library's compatible configuration and verify generated values.

Claude should produce synthetic screenshot evidence for these compositions:
- public landing (desktop + mobile)
- booking: slot selection, confirmation and conflict (desktop + mobile)
- customer upcoming/past appointments
- owner day/week calendar and mobile agenda list
- client record and roles matrix

Design director reviews these before full signoff. An attractive mockup or a plugin's critique is not evidence of a working implementation. The explicit light theme stays active even when OS changes to dark; user settings cannot enable dark mode. All runtime design work is performed in apps/web using released Neshel-UI, not in this design directory.
