# Operations and Docker contract (v3: Nginx and portable TLS)

## Same topology everywhere

Docker Compose only runtime deployment mechanism; Linux containers (Docker Desktop on Windows/macOS, Docker Engine on Linux). Every runtime service has a pinned named versioned image. Same immutable application release images run local deployment simulation and production, changing runtime environment, mounted certificates and overlays only. No host runtime PostgreSQL/Rust/Node server/Nginx installation; no domains/certs/keys in image layers. CI (docs/ci.md) only verifies; it never publishes or deploys, and runtime needs nothing from GitHub.

| Service | Image contract |
|---|---|
| nginx | service-booking-nginx:<release>, dedicated Dockerfile based on pinned official nginx; sole ingress, HTTP redirect/HTTPS |
| web | service-booking-web:<release>, Next standalone multi-stage, nonroot, internal 3000 |
| api | service-booking-api:<release>, Rust backend runtime image, internal 8081 |
| worker | service-booking-worker:<release>, same compiled backend binary and explicit worker command, named image target/tag |
| migrate | service-booking-migrate:<release>, same release binary migrate command; one-shot |
| db | pinned validated official postgres:17.x image/digest, postgres_data volume, btree_gist verified |
| mailpit | pinned official Mailpit, dev only SMTP internal 1025 and UI 127.0.0.1:8025 |
| tls-tool | service-booking-tls-tool:<release>, optional dev-only one-shot dedicated pinned OpenSSL container; generates local certificate |

API/worker/migrate may share identical layers/digest; explicit roles/image names. Owner CLI/backup run in appropriate versioned container. Startup db healthy → migrate success → api/worker/web ready → nginx. No seed production. Persistent postgres_data and professional_media volumes; exclude secrets/uploads/graphify/cache from build contexts. Only nginx ports public; Mailpit UI loopback local only. Nonroot where practical (Nginx internal high ports/unprivileged or restricted official master with worker privileges; document rationale). Healthchecks, graceful shutdown, bounded resources, test restart.

## Portable ingress

Canonical external origin PUBLIC_BASE_URL (scheme + host + optional port, no path). Config host and certificate via .env/environment; validate host/port/origin before rendering, reject newlines/semicolons/whitespace/template injection; domain/certificate SAN match. Same-origin /api/v1 and Next pages, preserve prefix/query. Overwrite spoofed forwarded headers with validated canonical host/proto/port and trusted proxy IP, reject unknown Host/SNI. SSR INTERNAL_API_URL and request cookie only. Rust uses PUBLIC_BASE_URL for redirects, CSRF, email links and exact OIDC callbacks; never untrusted Host. **Secure __Host-session and auth-flow cookies in local/prod HTTPS**; no global verification bypass or NODE_TLS_REJECT_UNAUTHORIZED=0. Optional fast HTTP-only dev can be separate explicit nondeploy profile, never default or production.

| Config | Local deployment simulation | Production |
|---|---|---|
| APP_ENV / TLS_MODE | development / local-self-signed | production / trusted-ca |
| PUBLIC_BASE_URL | https://localhost:8443 | https://appointments.example.com |
| NGINX_SERVER_NAME | localhost | appointments.example.com |
| HTTP_HOST_PORT / HTTPS_HOST_PORT | 8080 / 8443 loopback | 80 / 443 |
| TLS_CERT_DIR | ./secrets/tls/local read-only mount | restricted external host directory read-only |
| fullchain.pem / privkey.pem | local self-signed SAN localhost (optional 127.0.0.1) | valid trusted CA chain + matching private key and DNS SAN |
| mail | Mailpit | authenticated real TLS SMTP |
| provider flags | disabled/fake/test harness | actual enabled/configured providers; no fake |

Alternate local custom domain supported with hosts/DNS and matching certificate SAN (e.g. appointments.local.test). HTTP redirect maps exact canonical HTTPS origin incl :8443 locally. Nginx termination only; never direct DB/private media access. Photo endpoint body limit (6 MiB for valid ≤5 MiB file plus multipart) Rust validates tighter. No full URLs/query/cookie/PII in Nginx access/error logs. TLS 1.2/1.3, no HSTS for local; production HSTS only after domain/public TLS verified. Nginx must resolve upstream after recreation (supported dynamic Docker DNS resolver or controlled reload). Test forged headers, unknown host, redirect and HTTPS.

## Certificate/domain lifecycle

1. Local: run tls-tool profile or OpenSSL on trusted workstation to generate short-lived self-signed certificate with SAN DNS:localhost, IP:127.0.0.1 optionally. Generated key never committed/logged, owner explicitly trusts known public cert in local browser/OS if necessary. Automated test use explicit trusted cert/test CA, not insecure global bypass. Local domain can be changed by matching hosts/DNS, origin and SAN. See [TLS runbook](nginx/README.md).
2. Prod: point DNS A/AAAA to server; provision valid public CA cert (ACME/Let's Encrypt or supplied externally; optional future Certbot profile only with approval). Mount chain/key read-only. Validate SAN, key match, dates, trusted CA chain via standard client verification. Reject dev mode/self-signed, missing/mismatched/expired cert, fake providers or placeholders in production. No actual DNS, certificate issuance or deployment by Claude without authorization.
3. Configure exact HTTPS enabled OAuth callbacks; provider local TLS redirect rules may differ, use mock if unavailable. Verify canonical absolute email links, secure cookies, CSRF, professional media and booking.
4. Renewal: stage replacement pair in protected mounted directory, verify pair+domain+expiry, atomically switch files or versioned symlinks (do not replace mounted directory itself), docker compose exec nginx nginx -t then nginx -s reload. Keep previous pair for rollback, monitor expiration. No key in repo/registry/artifacts.

## Target startup Claude implements/tests (PowerShell)

```powershell
Copy-Item .env.example .env
# Fill local random secrets, keep PUBLIC_BASE_URL=https://localhost:8443.
docker compose -f compose.yaml -f compose.dev.yaml --profile tls run --rm tls-tool
# Trust known local public certificate if needed.
docker compose -f compose.yaml -f compose.dev.yaml up -d --build
docker compose -f compose.yaml -f compose.dev.yaml ps
docker compose -f compose.yaml -f compose.dev.yaml run --rm api bootstrap-owner --email owner@example.test --business-slug demo-salon
# Mailpit http://localhost:8025 for invite; app https://localhost:8443.
pnpm quality
```

Production uses same release images/base compose + compose.prod.yaml and explicit prod env/cert mount, ports 80/443; no build needed with prebuilt images. Validate compose config without logging rendered secrets; pull approved release tags/digests, migrate, start, verify TLS and smoke. No actual deploy without authorization. These are target commands not runnable app in blueprint. Bash cp equivalent; Docker Desktop Linux containers. Isolated test Compose project/volumes, no destruction of user DB; down preserves volumes.

## Runtime and release

Production fails closed for missing secrets, HTTPS origin/domain/cert mode, invalid provider config, unapproved legal docs at booking. Bound DB pools/storage; nightly encrypted DB + professional media backup; restore drill on separate test volume, document media consistency/deletion. Graphify/plugins dev only. Structured tracing request IDs/status/latency, no PII/secret/URI query; monitor job lag, worker heartbeat, collision, TLS expiry. Mandatory local quality and image gate, also run by GitHub Actions (docs/ci.md). No production without operator/counsel approval, real provider tests/credentials. See docs/07-delivery.md.
