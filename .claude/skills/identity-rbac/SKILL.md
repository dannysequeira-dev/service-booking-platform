---
name: identity-rbac
description: "Implement secure email identity, session, optional Google/Microsoft OIDC and dynamic scoped authorization."
---

# identity-rbac

Read docs/03-security.md, API/model. Argon2id, one-use expiring hashed token, generic responses, DB sessions with HttpOnly secure SameSite cookies, POST CSRF + Origin, rate limits. OIDC state/nonce/PKCE and issuer/audience/signature/expiry; no email-only linking, locally verify contact, owner invite matched verified email. Enforce permissions and business/own scope in Rust each request, protected last owner and no escalation. Test unauthenticated, revoked permissions on existing session, guessed tenant IDs, forged provider token, replay, CSRF and invite misuse. Never log raw tokens or secrets.

V3: customer email/OIDC onboarding requires full given names, family names, verified email, E.164 WhatsApp phone and address country/line; no automatic WhatsApp consent. Internal invite separate. Address full CRM/self only, not assigned staff or calendar, no logs. Secure cookies/canonical origin for local self-signed HTTPS and prod Nginx.
