# Repository working agreements

The design in README.md, CLAUDE.md, docs/, contracts/, legal/ and ops/ is the source of truth. CLAUDE.md is also the implementation task for agents. These are design contracts; implementation can refine mechanical details but must record changes to the behavioral contract.

- Rust owns business rules, SQL migrations, identity/authorization, notifications and persistence. The browser never owns permissions or final availability.
- Use domain terms in English in code and DB; Spanish (es-CR) UI by default, translation-ready English keys. Do not hardcode beauty-specific terminology into reusable code.
- Prefer straightforward code, cohesive modules and explicit transactions. Avoid general-purpose abstractions, interfaces or new services without a demonstrated need.
- Every privileged action checks permission AND server-derived business scope. Every sensitive object query scopes by business; customers additionally scope by linked account/client.
- All changes must preserve the booking exclusion constraint and outbox atomicity.
- No secrets, tokens, production personal data, unchecked migrations or paid provider calls in tests. Never log tokens, authorization headers, cookie contents, notes, phone or raw email.
- Use pinned dependencies, commit lockfiles, review licenses/security findings and run the local gate. GitHub Actions is authorized (owner decision, 2026-12-16) for verification only: standard GitHub-hosted Linux runners, the same scripts as the local gate, least-privilege permissions, actions pinned to commit SHAs, minimal artifact retention; no paid runners, secrets, image publishing or automatic deployment. Docker Compose self-hosting must never depend on GitHub. See docs/ci.md.
- Document assumptions and evidence. Do not claim a feature is complete unless its implementation and tests actually exist and pass.

## Agent and visual rules
- Use named agents per docs/09-agent-workflow.md: Haiku reading, Opus heavy reasoning/review, Sonnet implementation. Resolve overlap before parallel changes. Actual test evidence, not agent assertions.
- Light mode only: follow PRODUCT.md, DESIGN.md and design/theme.tokens.json; Neshel-UI published API is the sole design system. Plugins are advisory and dev-only. Do not bring in another UI kit, remote trackers, dark toggle or OS dark override.
- Graphify local code-only optional; query via scripts/graphify.mjs when fresh and verify source. No hosted/semantic extraction, private data, hooks, or automatic installs. Read docs/11-graphify.md.

## v3 invariants
- Nginx HTTPS for both local deploy and production. Every runtime role image-pinned; cert and domain configured at runtime, no secrets in image, no global trust bypass. See ops/README.md.
- Full customer profile required; WhatsApp phone and opt-in distinct; residential address private. Professional photo, bio and specialties published only with authorization, safe media storage.
- Selection is ordered bundle of one or more services, one professional offering all; each assignment has explicit duration. Sum then add exactly 30 minutes once; protect through blocked_until even after completed/no_show; only cancellation releases. Never split across staff or allow override. Preserve immutable item snapshots, quote recheck and DB exclusion.
