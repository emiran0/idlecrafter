# syntax=docker/dockerfile:1
# API image (INFRA §2): cargo-chef caches the dependency build; the runtime is distroless,
# non-root, with the content directory baked in. Build from the repo root:
#   docker build -f backend/Dockerfile -t idlecrafter-api .
# The image also carries `admin-cli` (run it with `docker compose exec api /app/admin-cli …`).

ARG RUST_VERSION=1.100.1

FROM rust:${RUST_VERSION}-slim-bookworm AS chef
# The pinned toolchain from rust-toolchain.toml is the image's own; skip extra components.
ENV RUSTUP_TOOLCHAIN=${RUST_VERSION} CARGO_TERM_COLOR=never
RUN cargo install cargo-chef --locked --version 0.1.73
WORKDIR /src

FROM chef AS planner
COPY . .
RUN cargo chef prepare --recipe-path recipe.json

FROM chef AS builder
COPY --from=planner /src/recipe.json recipe.json
RUN cargo chef cook --release --recipe-path recipe.json --package api --package admin-cli
COPY . .
# Queries are checked against the committed `.sqlx/` metadata; no database at build time.
ENV SQLX_OFFLINE=true
RUN cargo build --release --locked --package api --package admin-cli

FROM gcr.io/distroless/cc-debian12:nonroot
WORKDIR /app
COPY --from=builder /src/target/release/api /app/api
COPY --from=builder /src/target/release/admin-cli /app/admin-cli
COPY content /app/content
ENV CONTENT_DIR=/app/content \
    BIND_ADDR=0.0.0.0:8080 \
    RUST_LOG=info
USER nonroot
EXPOSE 8080
HEALTHCHECK --interval=10s --timeout=3s --start-period=20s --retries=3 \
    CMD ["/app/api", "healthcheck"]
ENTRYPOINT ["/app/api"]
CMD ["serve"]
