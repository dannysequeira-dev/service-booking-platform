# Nginx TLS reference — design only

Claude implements dedicated Dockerfile, validated templating/entrypoint, Compose service with read-only certificate directory, healthcheck and tests. Reference template is illustrative, not deployed. Pin supported official Nginx, validate with nginx -t and test exact image.

Render only allowlisted NGINX_SERVER_NAME, PUBLIC_BASE_URL, NGINX_CANONICAL_AUTHORITY and NGINX_CANONICAL_PORT using envsubst explicit variable list; preserve native Nginx variables $remote_addr, $request_id and others. Validate each variable against canonical origin; disable stock default config. Ports internal 8080/8443 with Compose mapping. Fixed certificate paths /etc/nginx/tls/fullchain.pem and /etc/nginx/tls/privkey.pem. Reject unknown host/SNI (default TLS handshake reject or 421); validate Host even with valid SNI. Add dynamic DNS handling compatible with chosen Nginx or reload after upstream recreation. Production-only HSTS after validation.

Local certificate generation reference (host OpenSSL equivalent in dedicated tls-tool image; generate only if absent, owner explicitly rotates):
```text
openssl req -x509 -newkey rsa:2048 -sha256 -days 30 -nodes -keyout privkey.pem -out fullchain.pem -subj "/CN=localhost" -addext "subjectAltName=DNS:localhost,IP:127.0.0.1"
```
Protected local directory, private key rights restricted, verify SAN/key pair, never commit. Alternate host gets matching SAN. For local browser testing deliberately trust only generated public cert on owner's machine or explicit test CA; never global bypass. Example curl verification: `curl --cacert ./secrets/tls/local/fullchain.pem https://localhost:8443/` (PowerShell curl.exe). Production standard client TLS verification without insecure flags; production cert/key from valid public CA, no self-signed generator there.

## Implementation notes

- Files: `Dockerfile`, `nginx.conf`, `site.conf.template`, `entrypoint.sh` (validation and rendering), `test.mjs` (`pnpm test:ingress`, standalone image/config tests). The generator is `ops/tls-tool/`.
- Local: `node scripts/doctor.mjs --tls`. Rotate with `docker compose -f compose.yaml -f compose.dev.yaml --profile tls run --rm tls-tool --force`, then restart nginx.
- The local dev key is mode 0644 inside `secrets/` (0700) so the nginx container user (uid 101) can read it. In production keep the directory restricted and give group 101 read access to `privkey.pem` (`chgrp 101`, `chmod 0640`).
- Renewal: after atomically replacing both files, `docker compose ... exec nginx nginx -e stderr -t` then `... exec nginx nginx -s reload`. The entrypoint checks (SAN, key match, expiry, trust) run at container start, so verify the staged pair first or restart the container.
