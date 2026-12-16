# 10. Claude Code design tooling selection (2026-12-16)

Research scope: Claude Code plugins/skills, not website runtime dependencies or ChatGPT connectors. Selection based on authoritative current docs, purpose, fit with Neshel, install friction, privacy and complementary workflow—not a universal popularity ranking. All are dev-only. Do not install/update silently or authorize broad permissions. Project settings request the three core tools; actual plugin installation and trust are performed on the owner's Claude Code session, not claimed here.

| Tool | Role and recommendation | Source / status |
|---|---|---|
| Anthropic Frontend Design | **Core:** strongest fit for original visual direction and polished composition. Use as design input, overridden by DESIGN.md and Neshel. | Anthropic verified marketplace; https://claude.com/marketplace/plugins/frontend-design and https://github.com/anthropics/claude-plugins-official/tree/main/plugins/frontend-design |
| UI/UX Pro Max (nextlevelbuilder) | **Core:** targeted layout, UX patterns, accessible palette/type and responsive research; useful complement to Frontend Design. Do not let it choose framework or replace Neshel. Python 3 may be required. | Third-party upstream https://github.com/nextlevelbuilder/ui-ux-pro-max-skill, official install instructions. Review version and scripts before trust. |
| Microsoft Playwright | **Core:** actual browser inspection, interactions, screenshots, console/network and accessibility-tree feedback. Complements automated repo tests, not a substitute. | Anthropic-verified plugin https://claude.com/marketplace/plugins/playwright; marketplace manifest https://github.com/anthropics/claude-plugins-official/blob/main/.claude-plugin/marketplace.json |
| Impeccable (Paul Bakaus) | **Optional specialist critique:** useful for polishing after screens exist, not required for first MVP; overlaps Frontend Design/UI/UX Pro Max; avoid its auto hook by default because it can conflict with design contract and needs explicit review. | Third-party https://impeccable.style/docs/ and https://github.com/pbakaus/impeccable |

Figma integration not selected now: no existing Figma design file or credentials required; optional if designer later provides assets. Do not add analytics, component generators that replace Neshel, marketing widgets, design services requiring upload of repository/PII or other duplicate design skills.

## Setup on owner's computer (project scope)

1. In repository root start Claude Code, review `.claude/settings.json` and normal trust/install prompts. Check CLI version, /agents and /plugin; no global preferences modified. If plugin missing, use the commands below (Claude interactive slash commands; choose project scope when UI asks):
   ```
   /plugin install frontend-design@claude-plugins-official
   /plugin marketplace add nextlevelbuilder/ui-ux-pro-max-skill
   /plugin install ui-ux-pro-max@ui-ux-pro-max-skill
   /plugin install playwright@claude-plugins-official
   ```
   Official directory is generally available; if missing, locate the vendor in /plugin Discover and verify origin. Do not accept unidentified similarly named plugins. Third-party source must be reviewed before installation. Record exact plugin ID, installed version/revision, date and trust in implementation-status.md. Auto-updates or hook changes require review, no automatic execution of arbitrary install scripts. Use /reload-plugins or restart if needed per installed version. Do not change global settings.
2. Optional Impeccable: only after operator decides an independent critique is useful; in interactive Claude, `/plugin marketplace add pbakaus/impeccable`, open /plugin Discover and choose Impeccable project scope per upstream. Review all executable hooks and decline/disable automatic hook unless explicitly approved. Use manual critique workflow; do not allow it to overwrite existing PRODUCT.md / DESIGN.md. This intentionally is not auto-enabled in settings.json.
3. If a plugin is unavailable or requires credentials, use built-in local skills `web-design`, `neshel-ui` and `visual-qa` and test in repo. No paid service or account needed for local design. Plugin installs may require internet/normal user approval; never fail the application build because a development plugin is unavailable.

## Exact design workflow

1. Coordinator starts with PRODUCT.md and DESIGN.md. Ask UI/UX Pro Max for targeted recommendations for **mobile service booking and day/week salon administration with React/Next and Neshel constraints**, focusing on task hierarchy, calendar, errors and accessible light palette. No framework migration or component code generation from plugin.
2. Use Anthropic Frontend Design to propose two coherent layouts within the approved palette (public booking and backoffice). Delegate hard UX decisions to Opus design-director, with short plugin outputs. Record approved direction in design/ui-decisions.md, respecting product scope. Use Sonnet frontend-implementer with Neshel skill and actual exports.
3. Start local stack with synthetic fixtures. Coordinator uses Playwright plugin (if approved) against https://localhost:8443 only, checks customer routes and owner calendar on mobile/desktop, takes sanitized screenshots and passes paths or visual observations to design-director. Run repo Playwright tests independently; inspect keyboard, hydration, responsive wrap and actual visual details. Optional Impeccable for a second critique, not a new theme. Fix with Sonnet and render again.
4. Verify no dark mode in code/styles or actual computed presentation even if OS prefers dark; no private animations; no remote trackers/assets; no visual clone of commercial interfaces. Report actual found/installed plugin availability, files and browser evidence. No actual production data, password, cookies, tokens, private repository or provider secrets sent to remote design tools.

The local application and gate remain fully usable without any Claude plugin or Graphify. Product source and acceptance criteria are authority; third-party skills are advisory.
