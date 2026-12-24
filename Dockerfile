# syntax=docker/dockerfile:1

# Pinned to the toolchain used locally, so a new Rust release can't change a deploy by surprise.
# The runtime stage below uses the same Debian release (bookworm) to match glibc.
FROM rust:1.100-bookworm AS builder
WORKDIR /app

# Use the committed .sqlx query data instead of a live database at compile time.
ENV SQLX_OFFLINE=true

COPY . .

# Cache mounts keep downloaded crates and compiled dependencies between builds,
# so a rebuild after a code change only recompiles this crate.
# The target dir is a cache mount and is not kept in the image, so the binary is copied out.
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,target=/app/target \
    cargo build --release \
    && cp target/release/raindrop_to_kindle /usr/local/bin/raindrop_to_kindle

FROM debian:bookworm-slim

# ca-certificates for HTTPS and SMTP STARTTLS, libssl3 for native-tls.
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates libssl3 \
    && rm -rf /var/lib/apt/lists/*

RUN useradd --system --uid 10001 --no-create-home app \
    && mkdir /data \
    && chown app:app /data

COPY --from=builder /usr/local/bin/raindrop_to_kindle /usr/local/bin/raindrop_to_kindle

USER app
WORKDIR /data

ENTRYPOINT ["/usr/local/bin/raindrop_to_kindle"]
