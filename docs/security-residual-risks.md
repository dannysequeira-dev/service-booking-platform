# Residual security risks (backend)

Status after the S0-S2 identity review fixes. Review before any public deployment.

| Risk | Current behaviour | Possible follow-up |
|---|---|---|
| Client address trust | `X-Real-IP` is believed only when the TCP peer is private or loopback; any container on the ingress network could still forge it. IPv6 clients are limited per /64. | Restrict to the proxy address (`TRUSTED_PROXY_CIDRS`) once the topology pins it. |
| Distributed password guessing | Hard limits are per source (50) and per source plus address (10) each 15 minutes. Across sources an address is only delayed (up to 2 s per attempt), so it cannot be locked out. | Owner MFA before production; alerting on high failure counts. |
| Pending registration replacement | Anyone can re-register a never-verified address and replace its credentials. They cannot activate it: verification needs the password or a session. The owner of the mailbox recovers with a password reset. | None planned. |
| Mail throttling | At most 3 register, resend or forgot mails per address per 15 minutes; excess requests return 202 and do nothing, so someone flooding an address can delay a legitimate request by up to 15 minutes. | None planned. |
| Data discarded on mailbox-only proof | Password reset or invitation acceptance on a never-verified account deletes its customer profile and legal acceptances and revokes WhatsApp opt-in, even if the same person entered them. They onboard again. | None planned. |
| Owner MFA | Not implemented. | Required or formally waived before production. |
| OIDC | Not implemented (S4); providers are reported disabled. Linking must apply the same proof rules. | S4. |

The review's finding F9 was not described to the implementer; it is not addressed here unless it is
one of the client address items above.
