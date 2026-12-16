# Sole public gateway. Runs entirely as the unprivileged "nginx" user on 8080/8443.
# No certificate, key, domain or secret is baked in; all are runtime inputs.
FROM nginx:1.30.9-alpine3.24@sha256:83cc137be6094da4a311e2882a048eb15d463ff06250f4c05dd611d27468bdce
RUN apk add --no-cache openssl ca-certificates \
 && rm -rf /etc/nginx/conf.d /etc/nginx/templates
COPY ops/nginx/nginx.conf /etc/nginx/nginx.conf
COPY ops/nginx/site.conf.template /etc/nginx/site.conf.template
COPY --chmod=0755 ops/nginx/entrypoint.sh /usr/local/bin/booking-entrypoint
USER nginx
EXPOSE 8080 8443
HEALTHCHECK --interval=10s --timeout=3s --retries=5 CMD wget -q -O /dev/null http://127.0.0.1:8090/ || exit 1
ENTRYPOINT ["/usr/local/bin/booking-entrypoint"]
CMD []
