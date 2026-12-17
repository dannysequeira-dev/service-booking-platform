# Residual security risks (backend)

Status after the S0-S5 security and data-integrity reviews. Review before any public deployment.

| Risk | Current behaviour | Possible follow-up |
|---|---|---|
| Client address trust | `X-Real-IP` is believed only when the TCP peer is private or loopback; any container on the ingress network could still forge it. IPv6 clients are limited per /64. | Restrict to the proxy address (`TRUSTED_PROXY_CIDRS`) once the topology pins it. |
| Distributed password guessing | Hard limits are per source (50) and per source plus address (10) each 15 minutes. Across sources an address is only delayed (up to 2 s per attempt), so it cannot be locked out. | Owner MFA before production; alerting on high failure counts. |
| Pending registration replacement | Anyone can re-register a never-verified address and replace its credentials. They cannot activate it: verification needs the password or a session. The owner of the mailbox recovers with a password reset. | None planned. |
| Mail throttling | At most 3 register, resend or forgot mails per address per 15 minutes; excess requests return 202 and do nothing, so someone flooding an address can delay a legitimate request by up to 15 minutes. | None planned. |
| Data discarded on mailbox-only proof | Password reset or invitation acceptance on a never-verified account deletes its customer profile and legal acceptances and revokes WhatsApp opt-in, even if the same person entered them. They onboard again. | None planned. |
| Owner MFA | Not implemented. | Required or formally waived before production. |
| OIDC unasserted email | Microsoft does not assert address ownership. If the address already belongs to a proven account, the visitor gets an unverifiable shadow account, so the outcome matches a new sign-up; the owner is mailed. No verification mail is sent for a shadow, and its client record is archived. Shadow rows remain until removed by an operator. | Purge stale shadow accounts. |
| Microsoft tenant default | `MICROSOFT_TENANT_MODE` defaults to `common`: any organization or personal account can sign up. | Set `organizations`, `consumers` or a tenant ID to match the app registration. |
| WhatsApp consent by staff | One member holding `clients.write.all` can both record a client's consent and mark the number verified; there is no second-person check. Both actions are audited. | Separate permissions or client-side confirmation of the number. |
| Stored mail destinations | Identity and appointment email jobs keep the recipient address after delivery; they are not purged. | Retention purge for `notification_jobs.recipient` once a period is approved. |
| Production legal gate | Any published non-DEMO text with operator details set is accepted; there is no counsel approval flag. | Owner and counsel approval before publishing. Software checks are not legal certification. |
| Unmaintained crates | `chrono` and `chrono-tz` are reported unmaintained (RUSTSEC-2026-0543, -0555); no fixed release. | Decide before launch. |
| Audit exceptions | RUSTSEC-2023-0071 (rsa) and RUSTSEC-2026-0459 (libsqlite3-sys) are ignored in `apps/backend/.cargo/audit.toml`: they exist only in the lockfile, via database drivers that are not compiled. | Re-check with `cargo tree -i` on dependency updates. |
| Browser test certificate | Chromium cannot load a test CA, so the end-to-end suite pins the public key of the generated local certificate. Only that key is exempted, only in tests. | Owner to accept or reject. |
