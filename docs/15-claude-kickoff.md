# 15. Claude Code implementation kickoff

Paste the block into a Claude Code session from the service-booking-platform repo root on feat/mvp. The owner reviews and approves the plan once for bounded local implementation; provider credentials, plugin trust, publishing, production deployment and destructive operations remain separate decisions.

```text
Implement the complete Service Booking Platform MVP in this local repository.

CLAUDE.md and AGENTS.md are binding execution instructions. Read README,
PRODUCT.md, DESIGN.md, docs/, contracts/, legal/, ops/, .env.example,
design/theme.tokens.json, and the project-scoped agents/skills first.
Treat the implementation and acceptance matrix (S0-S5, A01-A26) as the
definition of done, not the existence of files. This is a design-only
baseline. Do not invent evidence or claim pre-existing runtime source.

Use opusplan for initial architecture and coordinated planning. Delegate
bounded reading and evidence extraction to named Haiku agents; heavy
architecture, design, security and integrity to named Opus agents; actual
implementation and testing to named Sonnet agents. Verify the model
aliases, file ownership and plugin availability. Parallelize only disjoint
files and serialize migrations/shared contracts. Review the selected
frontend-design, UI/UX Pro Max and Playwright plugins via normal owner
trust prompts. If optional tooling is unavailable, use project skills.
Graphify is optional local code-only navigation, not a runtime dependency.

Deliver end-to-end slices in the specified order, keeping the app runnable
after each slice. Start with a real local HTTPS Docker stack, identity,
owner setup, appointment booking and email via Mailpit. Then deliver the
complete backoffice, roles, CRM, legal/consent, WhatsApp adapter and optional
Google/Microsoft OIDC. Use safe simulated integrations for local tests;
never fabricate live delivery or OAuth success. Keep production fake
providers impossible. Retain the binding privacy and security rules.

Use Next.js + real published Neshel UI, Rust/Axum + SQLx, PostgreSQL.
No dark mode: light pastel pink/blue and navy. All runtime roles have
named versioned images; Nginx is the single ingress with the same
release-image topology for localhost self-signed HTTPS and production
real domain/CA certificate. Use one business-neutral modular monolith.

Booking: choose one or more dynamic services, then an eligible
professional offering ALL selected services, then only available starts.
Sum the selected durations specific to that professional and add precisely
30 minutes once per entire appointment. Enforce overlap prevention in
PostgreSQL, preserve immutable item snapshots and guard concurrent
booking/reschedule. Test the supplied scenarios. Customer address/phone,
names and verified email are required; WhatsApp opt-in is independent.

Do not introduce microservices, Redis, payments, GitHub Actions or
unapproved scope. No push, merge, deployment, external account creation,
paid service, destructive migration or sensitive-data exposure. Do not
bypass permissions or TLS checks. Use synthetic fixtures only.

Present a brief implementation plan, key dependencies, slice checkpoints
and disjoint agent ownership for approval. Once the owner approves the
local plan, implement autonomously; ordinary technical choices need no
further interruption. If blocked by external secrets or legal approval,
continue through safe local alternatives and report the real blocker.

Before handoff, run actual local quality and image gates including real
PostgreSQL integration, browser tests and compose health. Record exact
commands, exit statuses, test totals, screenshots/evidence, failures and
remaining blockers in docs/implementation-status.md. Update README with
verified PowerShell startup commands and URLs. Do not weaken tests or
claim completion if acceptance failed. Target a usable local demo today,
not a production launch or an unconditional time guarantee.
```
