#!/bin/sh
# Writes /certs/fullchain.pem and /certs/privkey.pem. A valid pair is kept unless --force.
set -eu

fail() { echo "tls-tool: $1" >&2; exit 1; }

force=0
case "${1:-}" in '') ;; --force) force=1 ;; *) fail "only --force is accepted" ;; esac
[ "${APP_ENV:-development}" != production ] || fail "self-signed certificates are not allowed in production"

name=${TLS_SERVER_NAME:-localhost}
case "$name" in ''|*[!a-z0-9.-]*) fail "TLS_SERVER_NAME is not a valid host name" ;; esac
san="DNS:localhost,IP:127.0.0.1"
[ "$name" = localhost ] || san="DNS:$name,$san"

cert=/certs/fullchain.pem
key=/certs/privkey.pem

valid_pair() {
  [ -r "$cert" ] && [ -r "$key" ] || return 1
  openssl x509 -in "$cert" -noout -checkend 86400 >/dev/null 2>&1 || return 1
  openssl x509 -in "$cert" -noout -checkhost "$name" | grep -q ' does match ' || return 1
  [ "$(openssl x509 -in "$cert" -noout -pubkey 2>/dev/null)" = "$(openssl pkey -in "$key" -pubout -passin pass: 2>/dev/null)" ]
}

if [ "$force" = 0 ] && { [ -e "$cert" ] || [ -e "$key" ]; }; then
  if valid_pair; then echo "tls-tool: existing certificate is valid; kept (use --force to rotate)"; exit 0; fi
  fail "existing files are invalid, expiring or for another name; rerun with --force to replace them"
fi

[ -w /certs ] || fail "certificate directory is not writable by this user (set TLS_TOOL_UID/TLS_TOOL_GID)"
tmp=$(mktemp -d /certs/.new.XXXXXX)
trap 'rm -rf "$tmp"' EXIT
openssl req -x509 -newkey rsa:2048 -sha256 -days 30 -nodes \
  -keyout "$tmp/privkey.pem" -out "$tmp/fullchain.pem" -subj "/CN=$name" \
  -addext "subjectAltName=$san" \
  -addext "basicConstraints=critical,CA:FALSE" \
  -addext "keyUsage=critical,digitalSignature,keyEncipherment" \
  -addext "extendedKeyUsage=serverAuth" >/dev/null 2>&1 || fail "certificate generation failed"
# Local development key: readable by the nginx container user; host access is restricted
# by the 0700 secrets/ parent directory.
chmod 0644 "$tmp/fullchain.pem" "$tmp/privkey.pem"
mv -f "$tmp/privkey.pem" "$key"
mv -f "$tmp/fullchain.pem" "$cert"
echo "tls-tool: generated a 30 day self-signed certificate for $san"
