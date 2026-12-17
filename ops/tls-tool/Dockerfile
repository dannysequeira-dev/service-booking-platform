# Development-only one-shot generator for a local self-signed certificate.
FROM alpine:3.24.4@sha256:f59abe656b692d901e184be3445e084786602108599d2a51d229c0f5a48c71bf
RUN apk add --no-cache openssl
COPY --chmod=0755 ops/tls-tool/generate.sh /usr/local/bin/generate-cert
USER 101:101
ENTRYPOINT ["/usr/local/bin/generate-cert"]
