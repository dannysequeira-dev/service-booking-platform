# Quality-gate toolchain only; never a runtime image.
FROM rust:1.100-slim-bookworm@sha256:e7e97f5b70b6b2ddad4aa07a235d2cf56863618ea254483aebf9e93fbac6f3bc
RUN rustup component add rustfmt clippy && cargo install cargo-audit --version 0.23.0 --locked
