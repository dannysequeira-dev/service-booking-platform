# One release binary, three role images: api, worker, migrate. Build context: repository root.
FROM rust:1.100-slim-bookworm@sha256:e7e97f5b70b6b2ddad4aa07a235d2cf56863618ea254483aebf9e93fbac6f3bc AS build
WORKDIR /src/apps/backend
COPY apps/backend ./
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/apps/backend/target \
    cargo build --release --locked --bin booking && cp target/release/booking /usr/local/bin/booking

FROM debian:bookworm-20261123-slim@sha256:e67eeead736ff7bbe258ef088bff683635c561b1fcfefad0806c1df4ab49ce0e AS runtime
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --system --uid 10001 --user-group --no-create-home --shell /usr/sbin/nologin booking \
 && install -d -o booking -g booking -m 0750 /var/lib/appointments /var/lib/appointments/media
COPY --from=build /usr/local/bin/booking /usr/local/bin/booking
USER 10001:10001
ENTRYPOINT ["/usr/local/bin/booking"]

FROM runtime AS api
EXPOSE 8081
HEALTHCHECK --interval=10s --timeout=5s --start-period=10s --retries=6 CMD ["/usr/local/bin/booking", "healthcheck", "http://127.0.0.1:8081/health/ready"]
CMD ["serve"]

# No HTTP endpoint: health is the freshness of the heartbeat file the worker writes.
FROM runtime AS worker
HEALTHCHECK --interval=30s --timeout=5s --start-period=15s --retries=3 CMD ["/usr/local/bin/booking", "healthcheck", "/tmp/booking-worker.heartbeat"]
CMD ["worker"]

FROM runtime AS migrate
CMD ["migrate"]
