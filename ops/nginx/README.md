# Nginx TLS reference — design only

Claude implements dedicated Dockerfile, validated templating/entrypoint, Compose service with read-only certificate directory, healthcheck and tests. Reference template is illustrative, not deployed. Pin supported official Nginx, validate with nginx -t and test exact image.

Render only allowlisted NGINX_SERVER_NAME, PUBLIC_BASE_URL, NGINX_CANONICAL_AUTHORITY and NGINX_CANONICAL_PORT using envsubst explicit variable list; preserve native Nginx variables $remote_addr, $request_id and others. Validate each variable against canonical origin; disable stock default config. Ports internal 8080/8443 with Compose mapping. Fixed certificate paths /etc/nginx/tls/fullchain.pem and /etc/nginx/tls/privkey.pem. Reject unknown host/SNI (default TLS handshake reject or 421); validate Host even with valid SNI. Add dynamic DNS handling compatible with chosen Nginx or reload after upstream recreation. Production-only HSTS after validation.

Local certificate generation reference (host OpenSSL equivalent in dedicated tls-tool image; generate only if absent, owner explicitly rotates):
```text
openssl req -x509 -newkey rsa:2048 -sha256 -days 30 -nodes -keyout privkey.pem -out fullchain.pem -subj "/CN=localhost" -addext "subjectAltName=DNS:localhost,IP:127.0.0.1"
```
Protected local directory, private key rights restricted, verify SAN/key pair, never commit. Alternate host gets matching SAN. For local browser testing deliberately trust only generated public cert on owner's machine or explicit test CA; never global bypass. Example curl verification: `curl --cacert ./secrets/tls/local/fullchain.pem https://localhost:8443/` (PowerShell curl.exe). Production standard client TLS verification without insecure flags; production cert/key from valid public CA, no self-signed generator there.
