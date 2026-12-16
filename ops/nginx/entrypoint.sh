#!/bin/sh
# Validates every runtime input, renders the site and starts nginx. Fails closed.
set -eu

fail() { echo "nginx-entrypoint: $1" >&2; exit 1; }

: "${APP_ENV:=}" "${TLS_MODE:=}" "${PUBLIC_BASE_URL:=}" "${NGINX_SERVER_NAME:=}"
: "${NGINX_CANONICAL_AUTHORITY:=}" "${NGINX_CANONICAL_PORT:=}"

case "$APP_ENV" in development|test|production) ;; *) fail "APP_ENV must be development, test or production" ;; esac
case "$TLS_MODE" in local-self-signed|trusted-ca) ;; *) fail "TLS_MODE must be local-self-signed or trusted-ca" ;; esac

# The character-class checks also reject newlines, whitespace, ';' and '$'.
name=$NGINX_SERVER_NAME
case "$name" in
  ''|*[!a-z0-9.-]*|.*|*.|-*|*-|*..*|*.-*|*-.*) fail "NGINX_SERVER_NAME is not a valid lowercase host name" ;;
esac
case "$name" in *[a-z]*) ;; *) fail "NGINX_SERVER_NAME must be a DNS name, not an IP address" ;; esac
[ "${#name}" -le 253 ] || fail "NGINX_SERVER_NAME is too long"

port=$NGINX_CANONICAL_PORT
case "$port" in ''|*[!0-9]*|0*) fail "NGINX_CANONICAL_PORT must be a port number" ;; esac
{ [ "${#port}" -le 5 ] && [ "$port" -le 65535 ]; } || fail "NGINX_CANONICAL_PORT out of range"

if [ "$port" = 443 ]; then authority=$name; else authority="$name:$port"; fi
[ "$NGINX_CANONICAL_AUTHORITY" = "$authority" ] || fail "NGINX_CANONICAL_AUTHORITY does not match server name and port"
[ "$PUBLIC_BASE_URL" = "https://$authority" ] || fail "PUBLIC_BASE_URL must be exactly https://<NGINX_CANONICAL_AUTHORITY> without path"

if [ "$APP_ENV" = production ]; then
  [ "$TLS_MODE" = trusted-ca ] || fail "production requires TLS_MODE=trusted-ca"
fi
if [ "$TLS_MODE" = trusted-ca ]; then
  case "$name" in
    localhost|*.localhost|example.com|*.example.com|example.org|*.example.org|example.net|*.example.net|*.invalid)
      fail "trusted-ca mode requires a real domain, not a local or placeholder name" ;;
  esac
fi

cert=/etc/nginx/tls/fullchain.pem
key=/etc/nginx/tls/privkey.pem
[ -r "$cert" ] || fail "certificate fullchain.pem missing or unreadable"
[ -r "$key" ] || fail "private key privkey.pem missing or unreadable by the nginx user"
openssl x509 -in "$cert" -noout >/dev/null 2>&1 || fail "certificate cannot be parsed"
openssl x509 -in "$cert" -noout -checkend 0 >/dev/null 2>&1 || fail "certificate is expired"
cert_pub=$(openssl x509 -in "$cert" -noout -pubkey 2>/dev/null) || fail "certificate public key unreadable"
key_pub=$(openssl pkey -in "$key" -pubout -passin pass: 2>/dev/null) || fail "private key cannot be parsed"
[ "$cert_pub" = "$key_pub" ] || fail "private key does not match the certificate"
openssl x509 -in "$cert" -noout -ext subjectAltName 2>/dev/null | grep -q 'DNS:' || fail "certificate has no DNS subjectAltName"
openssl x509 -in "$cert" -noout -checkhost "$name" | grep -q ' does match ' || fail "certificate SAN does not cover NGINX_SERVER_NAME"

NGINX_HSTS=
if [ "$TLS_MODE" = trusted-ca ]; then
  # Full chain, validity window, purpose and host name against the system trust store.
  openssl verify -purpose sslserver -verify_hostname "$name" \
    -CAfile /etc/ssl/certs/ca-certificates.crt -untrusted "$cert" "$cert" >/dev/null 2>&1 \
    || fail "certificate is not valid under a trusted CA (self-signed, incomplete chain or not yet valid)"
  NGINX_HSTS="max-age=31536000"
fi

export NGINX_SERVER_NAME PUBLIC_BASE_URL NGINX_CANONICAL_AUTHORITY NGINX_CANONICAL_PORT NGINX_HSTS
envsubst '${NGINX_SERVER_NAME} ${PUBLIC_BASE_URL} ${NGINX_CANONICAL_AUTHORITY} ${NGINX_CANONICAL_PORT} ${NGINX_HSTS}' \
  < /etc/nginx/site.conf.template > /tmp/site.conf
nginx -e stderr -t -q || fail "rendered configuration is invalid"
exec nginx -e stderr -g 'daemon off;'
