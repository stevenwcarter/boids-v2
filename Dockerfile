# syntax=docker/dockerfile:1.7
#
# Two stages: build the browser bundle, then serve it from stock nginx.
#
#   docker build -t boids .
#   docker run --rm -p 8080:80 boids
#
# The first build compiles all of Bevy for wasm and takes several minutes.
# BuildKit cache mounts make subsequent source-only rebuilds fast.
FROM rust:1.98.1-slim-trixie AS build

# The slim image ships neither curl nor CA certificates.
RUN apt-get update \
 && apt-get install -y --no-install-recommends curl ca-certificates \
 && rm -rf /var/lib/apt/lists/*

RUN rustup target add wasm32-unknown-unknown

WORKDIR /src

# The wasm-bindgen CLI must match the wasm-bindgen *crate* exactly or the
# generated glue does not match the module. Derive the version from Cargo.lock
# rather than pinning it twice, so the two cannot drift. A version with no musl
# release tarball fails the build loudly instead of silently using a mismatch.
#
# The tarball's hash cannot be pinned here (the version floats with the lock),
# so verification uses the release's own published .sha256sum. Download and
# verify BEFORE extracting — never pipe an unverified tarball into tar.
#
# What this check does NOT cover: both the tarball and its .sha256sum come
# from the same GitHub release, fetched over the same connection. This is
# integrity against corruption or an accidental asset swap, not provenance —
# it does not defend against a bad actor able to publish to that release,
# who could replace both files together in one action.
#
# The release asset is hardcoded to x86_64-unknown-linux-musl. Building this
# image on/for arm64 will need a TARGETARCH branch here to pick the matching
# wasm-bindgen release asset.
COPY Cargo.lock ./
RUN WB="$(grep -A1 'name = "wasm-bindgen"' Cargo.lock | grep '^version' | head -1 | cut -d'"' -f2)" \
 && [ -n "$WB" ] || { echo "could not read wasm-bindgen version from Cargo.lock" >&2; exit 1; } \
 && echo "wasm-bindgen crate version from Cargo.lock: ${WB}" \
 && URL="https://github.com/rustwasm/wasm-bindgen/releases/download/${WB}/wasm-bindgen-${WB}-x86_64-unknown-linux-musl.tar.gz" \
 && curl -fsSL -o /tmp/wb.tar.gz "${URL}" \
 && curl -fsSL -o /tmp/wb.sha256sum "${URL}.sha256sum" \
 && echo "$(awk '{print $1}' /tmp/wb.sha256sum)  /tmp/wb.tar.gz" | sha256sum -c - \
 && tar xzf /tmp/wb.tar.gz --strip-components=1 -C /usr/local/bin \
      "wasm-bindgen-${WB}-x86_64-unknown-linux-musl/wasm-bindgen" \
 && rm /tmp/wb.tar.gz /tmp/wb.sha256sum \
 && wasm-bindgen --version

COPY Cargo.toml ./
COPY src ./src
COPY web ./web

# RUSTFLAGS is mandatory, not tuning: getrandom is in the graph via Bevy's own
# ahash (through winit) and uuid (through bevy_asset), so the wasm build does
# not compile without a backend selected. This is Bevy's dependency, not ours.
#
# --locked: the whole version-lockstep design above rests on Cargo.lock being
# authoritative -- the wasm-bindgen CLI version is read straight out of it.
# Without --locked, cargo is free to re-resolve and silently build against a
# crate version the CLI download above never saw.
RUN --mount=type=cache,id=boids-registry,target=/usr/local/cargo/registry \
    --mount=type=cache,id=boids-git,target=/usr/local/cargo/git \
    --mount=type=cache,id=boids-target,target=/src/target \
    RUSTFLAGS='--cfg getrandom_backend="wasm_js"' \
    cargo build --locked --lib --profile wasm-release --target wasm32-unknown-unknown \
 && wasm-bindgen --target web --no-typescript \
      --remove-name-section --remove-producers-section \
      --out-dir /dist \
      target/wasm32-unknown-unknown/wasm-release/boid_flocking_v2.wasm

# Pre-compress once here rather than per request in nginx. The wasm and js
# are gzip-only (no -k): nginx serves them via `gzip_static always` +
# `gunzip on`, decompressing on the fly for the rare client that cannot
# accept gzip, so shipping the raw originals for those two would just double
# the image size for no benefit. The two HTML pages keep both plain and
# gzipped copies: they are tiny, nginx's `index index.html;` internal redirect
# expects the plain index.html to exist, and builder.html is treated the same
# way for consistency.
RUN cp web/index.html web/builder.html /dist/ \
 && gzip -9 -k /dist/index.html /dist/builder.html \
 && gzip -9 /dist/boid_flocking_v2_bg.wasm /dist/boid_flocking_v2.js \
 && ls -lh /dist


FROM nginx:1.31-alpine-slim

COPY --from=build /dist /usr/share/nginx/html
COPY web/default.conf /etc/nginx/conf.d/default.conf

EXPOSE 80

# wget is present in nginx:alpine-slim (curl is not), so this adds no packages.
HEALTHCHECK --interval=30s --timeout=3s --start-period=5s \
  CMD wget -q --spider http://127.0.0.1/ || exit 1
