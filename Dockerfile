# Multi-stage build: Rust workspace → static server binary; Vite SPA →
# static bundle; both land in a distroless runtime. Fonts are compiled into
# the binary (ADR-31), so the runtime image carries no font files.
#
#   docker build -t ghcr.io/oghi-dev/oghi:local .
#   docker run -p 8080:8080 -e OGHI_PUBLIC_URL=http://127.0.0.1:8080 ghcr.io/oghi-dev/oghi:local

# syntax=docker/dockerfile:1

FROM rust:1 AS rust-build
WORKDIR /build
# Manifest first: dependencies layer-cache independently of source edits.
COPY Cargo.toml Cargo.lock rust-toolchain.toml ./
COPY crates ./crates
COPY assets ./assets
RUN cargo build --release --locked -p oghi-server -p oghi-cli

FROM node:24-alpine AS web-build
WORKDIR /web
COPY web/package.json web/package-lock.json ./
RUN npm ci
COPY web ./
RUN npm run build

FROM gcr.io/distroless/cc-debian12:nonroot
COPY --from=rust-build /build/target/release/oghi-server /oghi-server
COPY --from=rust-build /build/target/release/oghi-cli /oghi-cli
COPY --from=web-build /web/dist /opt/oghi/web
ENV OGHI_WEB_DIST=/opt/oghi/web \
    PORT=8080
EXPOSE 8080
ENTRYPOINT ["/oghi-server"]
