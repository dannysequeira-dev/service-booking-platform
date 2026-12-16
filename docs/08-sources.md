# 8. Selected upstream sources (checked 2026-12-16)

Design choices are recommendations, not claims of deployed integration. Claude verifies exact dependency and provider details when implementing.

- Neshel-UI owner repository README: https://github.com/dannysequeira-dev/neshel-ui/blob/main/README.md (README reports published 0.1.0 packages, React 19, CSS imports, Next starter, animations private). Source README blob c85be97e0e96f692f4d9fa07d35164eeee895cd5. Official docs: https://neshel-ui.vercel.app/en/docs/examples/starters/
- PostgreSQL range types and exclusion constraints: https://www.postgresql.org/docs/current/rangetypes.html (range constraints section; implement and integration test on chosen PostgreSQL version). Rationale for non-overlapping appointment intervals and btree_gist.
- Google OpenID Connect: https://developers.google.com/identity/openid-connect/openid-connect (server validation, discovery and token claims).
- Microsoft identity platform OIDC: https://learn.microsoft.com/en-us/entra/identity-platform/v2-protocols-oidc and https://learn.microsoft.com/en-us/entra/identity-platform/id-tokens (validation, nonce and identity platform account types; verify issuer/tenant configuration before enabling).
- WhatsApp Business Policy: https://business.whatsapp.com/policy and template fundamentals https://developers.facebook.com/documentation/business-messaging/whatsapp/templates/overview (check current official docs for template approval, opt-in, messaging policy and API version before live integration).
- Costa Rica Ley 8968, official judiciary text: https://cij.poder-judicial.go.cr/index.php/component/phocadownload/category/5-proteccion-de-datos?download=21%3Aley-8968-proteccin-de-la-persona-frente-al-tratamiento-de-sus-datos-personales (Art. 5 information and consent; Art. 6 minimization/quality; Art. 7 rights and response period; Art. 21 registration scope). Supplement with current implementing regulation and qualified local review before production.

No source establishes that the planned implementation is already production-ready or legally compliant.

## Claude Code and web design sources (v2)
- Claude subagent frontmatter/model/skills: https://code.claude.com/docs/en/sub-agents and https://code.claude.com/docs/en/skills
- Project plugin settings, scopes and trust: https://code.claude.com/docs/en/settings and https://github.com/anthropics/claude-plugins-official
- Local Graphify code-only and GRAPHIFY_BACKEND=none: https://github.com/Graphify-Labs/graphify ; prior owner EBENYRA local tooling (not a runtime dependency). Avoid hosted plugin https://github.com/Graphify-Labs/graphify-claude-plugin in this project.
- Design plugin assessment, official links and installation process: docs/10-design-tooling.md.
- Claude model configuration / opusplan: https://code.claude.com/docs/en/model-config ; canonical settings reference: https://code.claude.com/docs/en/settings-reference .

## v3 deployment sources
- Nginx official HTTPS configuration https://nginx.org/en/docs/http/configuring_https_servers.html and reverse proxy https://nginx.org/en/docs/http/ngx_http_proxy_module.html .
- Docker Compose secrets and Linux-container file mounts https://docs.docker.com/compose/how-tos/use-secrets/ (external host certificate directory mount read-only; no image secrets).
