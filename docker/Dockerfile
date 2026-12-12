# Two-stage build (v0.11 self-host story): node compiles the platform SPA,
# cargo compiles the server; the runtime image carries only the binary and
# the static assets. See docs/SELF-HOSTING.md for the full environment
# reference.

# --- 1. The platform SPA ---------------------------------------------------
FROM node:22-alpine AS web
WORKDIR /build
COPY web/package.json web/package-lock.json ./
RUN npm ci
COPY web/ ./
RUN npm run build

# --- 2. The server binary --------------------------------------------------
FROM rust:1.85-slim AS server
WORKDIR /build
RUN apt-get update \
    && apt-get install -y --no-install-recommends pkg-config libssl-dev \
    && rm -rf /var/lib/apt/lists/*
COPY Cargo.toml Cargo.lock* ./
COPY crates ./crates
COPY assets ./assets
RUN cargo build --release -p oghi-server

# --- 3. Runtime ------------------------------------------------------------
FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*
COPY --from=server /build/target/release/oghi-server /usr/local/bin/oghi-server
COPY --from=web /build/dist /app/web/dist

ENV OGHI_WEB_DIST=/app/web/dist \
    OGHI_PUBLIC_URL=http://localhost:8080
EXPOSE 8080
USER 1000
VOLUME ["/data"]
ENTRYPOINT ["/usr/local/bin/oghi-server"]
