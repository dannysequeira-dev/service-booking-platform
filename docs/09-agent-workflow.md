# 9. Agent orchestration and model routing

This repository uses Claude Code project agents, following the same model split used in EBENYRA without copying its enterprise architecture. Current project default model alias `opusplan` starts in plan mode. Use Opus for heavy reasoning, Sonnet for implementation, Haiku for reading. Verify actual loaded models in /agents and session UI; model access/organization policy may override aliases. Never silently replace an expensive or unavailable model; record fallback and get approval if materially different.

## Agent roster (15)

| Model | Named agent | Ownership |
|---|---|---|
| Haiku | repo-reader | inventory, code search, impact paths |
| Haiku | dependency-reader | upstream docs, dependency/export facts |
| Haiku | evidence-reader | read test outputs, evidence summary |
| Opus | architect | solution design, boundaries, implementation plan |
| Opus | data-integrity-reviewer | database correctness, concurrency and migrations |
| Opus | security-privacy-reviewer | identity, authorization, privacy and integration review |
| Opus | design-director | UX, UI and accessibility direction/critique |
| Sonnet | backend-implementer | Rust API/application modules |
| Sonnet | database-implementer | PostgreSQL migrations, SQLx and DB tests |
| Sonnet | frontend-implementer | Next/Neshel screens and typed client |
| Sonnet | identity-implementer | sessions/OIDC/RBAC/invites |
| Sonnet | notification-implementer | worker, SMTP and WhatsApp |
| Sonnet | devops-implementer | Docker, local gate, operational scripts |
| Sonnet | qa-implementer | automated tests and visual QA |
| Sonnet | legal-implementer | consent, notices and rights workflows |

## Required execution loop

1. Main orchestrator starts with `repo-reader` (Haiku); ask narrowly for relevant files. `dependency-reader` verifies versions/exports without broad reading. If there is a fresh graph, main provides a bounded excerpt and source pointers.
2. Main stays in Opus plan mode; `architect` resolves nontrivial dependencies only; for security and DB-heavy changes call corresponding Opus reviewer for the plan. Frontend S0/S2/S3 uses `design-director` after plugin UX research and before implementation.
3. Plan lists explicit file boundaries, dependency order, acceptance tests, rollback, and tasks. One short local plan approval (standard Claude plan-mode approval), not repeated approvals for ordinary implementation within the product scope. Do not ask for preferences already specified. Switch to Sonnet execution.
4. Dispatch named Sonnet agents only for the affected vertical slice. Parallelize disjoint files (e.g., web + backend after API agreed; database first when migration is prerequisite). Avoid shared migration numbering, compose edits or simultaneous schema changes. If ownership overlaps, serialize. Do not create a worktree unless necessary and approved; coordinator integrates and resolves conflicts. Each implementer reports changed files, evidence and blockers.
5. `qa-implementer` tests against actual local stack. `evidence-reader` reads precise gate logs, no expensive Opus context for routine extraction. `data-integrity-reviewer` / `security-privacy-reviewer` review critical changes independently; `design-director` evaluates screenshots and workflow. Provide actual paths and sanitized evidence.
6. Return findings to responsible Sonnet implementer. Repeat tests and review. Coordinator runs the full local gate, checks status/diff and records evidence. No push/deploy/merge unless authorized.

## Slice dispatch

| Slice | Plan/reader | Implementers | Review |
|---|---|---|---|
| S0 | architect, repo-reader, dependency-reader, design-director | devops, frontend, backend, database | QA, architect |
| S1 | architect, security-privacy-reviewer | identity, database, frontend, legal | security + QA |
| S2 | architect, data-integrity-reviewer, design-director | backend, database, frontend, notification | data integrity + QA + design |
| S3 | repo-reader, architect, design-director | backend, frontend, identity, database | security + design + QA |
| S4 | dependency-reader, security-privacy-reviewer | notification, identity, frontend, devops | security + QA |
| S5 | design-director, security-privacy-reviewer | legal, frontend, QA, devops | security + design + evidence |

Abbreviated implementer names above correspond to `*-implementer` agents. Use the minimum needed for each task, not all 15 every phase.

## Skills

Skills are concrete operating procedures at `.claude/skills/<name>/SKILL.md`. Agent frontmatter preloads only relevant skills. Load additional skills explicitly when the task touches that area. Local guidelines override third-party plugin aesthetic suggestions; release and security gates always override speed.

| Skill | Purpose |
|---|---|
| repo-navigation | bounded reading, graph verification |
| modular-monolith | module boundaries and contract changes |
| rust-axum | service and handler patterns, Rust checks |
| postgresql-sqlx | schema/transactions/migrations/query verification |
| booking-integrity | business time, exclusion and race tests |
| identity-rbac | session/oauth/authz controls |
| notifications | atomic worker and delivery semantics |
| neshel-ui | actual published component/tokens usage |
| nextjs-frontend | SSR/typed API and client boundaries |
| web-design | light-only visual decisions/plugins |
| visual-qa | screenshot and accessibility verification |
| privacy-legal | version/consent/rights gate |
| docker-platform | cross-platform Compose |
| quality-gates | local evidence and test integrity |
| graphify-local | code-only bounded graph |

## Handoff format

Task ID, model and agent, approved scope, exact touched paths, decisions and tests; output PASS/FAIL/NOT RUN with actual reason; risk/remaining blockers. No invented test counts or fake readiness. Read-only findings are not proof until verified in source. No raw customer/credential data shared with models, tools, or screenshots.

V3 assignments: devops-implementer owns Nginx dedicated image, local TLS generation/prod cert mount and exact runtime origin tests; identity-implementer + legal-implementer own complete customer profile/consent and privacy; database-implementer + backend-implementer own professional catalog and appointment item snapshots with summed durations and fixed 30-minute post-buffer; frontend-implementer owns multiselect/eligible professional/availability workflow, media editor and protected buffer calendar. Opus data-integrity-reviewer and security-privacy-reviewer review quote/future ranges/media/TLS plus private address exposure. QA verifies A21–A26 and contracts/booking-scenarios.json in actual application later.
