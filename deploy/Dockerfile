# ogi-server production image (multi-stage).
#
# 1. web:      node:24-alpine builds the Vite SPA (`web/dist`, base `/app/`).
# 2. build:    rust:1 (latest stable — `rust-toolchain.toml` pins only
#              `channel = "stable"`, no date pin) compiles the release
#              binary. The dependency layer is cache-friendly: manifests +
#              lockfile first, stub sources so `cargo build` only compiles
#              external crates, real sources restored afterwards.
# 3. runtime:  gcr.io/distroless/cc-debian12.
#
# Runtime image choice — documented decision: the render engine (takumi →
# tiny-skia / harfrust / rustybuzz, SPEC §14) is **pure Rust** with no C++
# renderer and no fontconfig/system-font requirement (all Geist/Inter/IBM
# Plex/... faces are `include_bytes!`-compiled into the binary, see
# `oghi-render/src/fonts.rs`; the optional DejaVu host fallback is absent in
# the container and simply unused). `distroless/cc` is kept over plain
# `distroless/static` because ring's build artifacts expect libgcc, and the
# `cc` variant is the small, standard safe choice — no apt-get surface, no
# shell, runs as nonroot. A `debian:bookworm-slim` fallback is only needed
# if a future renderer gains fontconfig/system-lib requirements.

# ── Stage 1: platform SPA ────────────────────────────────────────────────
FROM node:25-alpine AS web
WORKDIR /build/web
# Lockfile first: `npm ci` caches independently of SPA source edits.
COPY web/package.json web/package-lock.json ./
RUN npm ci
COPY web/ ./
RUN npm run build   # tsc --noEmit && vite build → /build/web/dist

# ── Stage 2: server binary ───────────────────────────────────────────────
FROM rust:1 AS build
WORKDIR /build
COPY Cargo.toml Cargo.lock ./
COPY crates/oghi-core/Cargo.toml      crates/oghi-core/Cargo.toml
COPY crates/oghi-registry/Cargo.toml  crates/oghi-registry/Cargo.toml
COPY crates/oghi-render/Cargo.toml    crates/oghi-render/Cargo.toml
COPY crates/oghi-templates/Cargo.toml crates/oghi-templates/Cargo.toml
COPY crates/oghi-billing/Cargo.toml   crates/oghi-billing/Cargo.toml
COPY crates/oghi-cli/Cargo.toml       crates/oghi-cli/Cargo.toml
COPY crates/oghi-server/Cargo.toml    crates/oghi-server/Cargo.toml
# Stub sources: this build compiles ONLY external dependencies (workspace
# path-deps compile as empty libs) so the layer is reused across edits.
RUN mkdir -p crates/oghi-core/src crates/oghi-registry/src \
             crates/oghi-render/src crates/oghi-templates/src \
             crates/oghi-billing/src crates/oghi-server/src crates/oghi-cli/src \
 && for c in core registry render templates billing; do \
      echo "" > "crates/oghi-$c/src/lib.rs"; \
    done \
 && echo "" > crates/oghi-server/src/lib.rs \
 && echo "fn main() {}" > crates/oghi-server/src/main.rs \
 && echo "fn main() {}" > crates/oghi-cli/src/main.rs \
 && cargo build --release --locked -p ogi-server
# Real sources (this layer changes often; deps stay cached from above).
# rust-toolchain.toml is deliberately NOT copied: it only pins `stable`,
# which the rust:1 image already provides, and copying it would make
# rustup download the rustfmt/clippy components into the build.
COPY crates/ crates/
RUN touch crates/oghi-server/src/main.rs crates/oghi-server/src/lib.rs \
 && cargo build --release --locked -p ogi-server

# ── Stage 3: runtime ─────────────────────────────────────────────────────
FROM gcr.io/distroless/cc-debian12 AS runtime
# Server binary + the built SPA (`OGHI_WEB_DIST`). Fonts are compiled in;
# no `assets/fonts` copy is needed at runtime.
COPY --from=build /build/target/release/oghi-server /oghi-server
COPY --from=web /build/web/dist /app/web-dist
ENV OGHI_WEB_DIST=/app/web-dist
EXPOSE 8080
USER nonroot
ENTRYPOINT ["/oghi-server"]
