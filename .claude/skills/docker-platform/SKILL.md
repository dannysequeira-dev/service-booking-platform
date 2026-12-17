---
name: docker-platform
description: "Implement portable Docker Compose and secure operational startup; Windows PowerShell and Bash."
---

# docker-platform

Read ops/README.md. Nginx sole public service prod, internal API/web/DB, same Rust image for API/worker/migrate/bootstrap; Mailpit local, named volumes, health and graceful shutdown. Pin compatible images, nonroot, runtime config and no secret in layers. Dev/prod overrides; production fails closed for fake/placeholder. Compose config/build/up test, isolate test project and never down -v on actual data. Portable Node scripts with Windows paths and Docker Desktop/WSL; CI only verifies (docs/ci.md), never deploys. Backup restoration only synthetic.

V3: every deployment role explicit image, Nginx dedicated Dockerfile (sole public gateway), same release images local/prod, runtime env and read-only cert mounts; HTTPS localhost:8443 using self-signed SAN certificate, port 80/443 and trusted CA production. tls-tool one-shot only local. Verify exact canonical redirect and host/forwarded header rejection, certificate matching/renewal, secure cookies even locally; never disable verification globally or bake credentials. Private persistent media volume DB+photo backup. See ops/nginx/README.md and ops/README.md.
