# Multi-stage build for travel: Angular frontend + Rust backend, served from one
# image (the backend serves the bundle + API). Mirrors the fleet's image
# convention (xinutec/<app>:latest).

# --- frontend: build the Angular bundle ---
FROM node:24-alpine AS frontend
WORKDIR /fe
# pnpm-workspace.yaml belongs in this layer, not with the sources: it carries the
# install-script allowlist, and without it neither esbuild nor the ui-harness
# unpacks — the build then fails on dependencies that look installed.
COPY frontend/package.json frontend/pnpm-lock.yaml frontend/pnpm-workspace.yaml ./
# git: the shared layout harness is a git dependency (github:xinutec/ui-harness),
# so the install clones it — node:alpine ships no git.
#
# pnpm is taken unpinned. The host gets its copy from the flake, and pinning a
# second version here would be two numbers held level by hand; the lockfile is
# what has to match, and --frozen-lockfile fails rather than drift.
RUN apk add --no-cache git ca-certificates \
    && npm install -g pnpm \
    && pnpm install --frozen-lockfile
COPY frontend/ .
# Stamp the build version into the bundle (see scripts/stamp-version.mjs). The
# build context has no .git, so the commit comes from GIT_SHA (passed by CI —
# .github/workflows/build.yml); it defaults to 'dev' for a plain local build.
ARG GIT_SHA=dev
RUN GIT_SHA="$GIT_SHA" node scripts/stamp-version.mjs
RUN pnpm exec ng build --configuration production

# --- backend: build the Rust binary (deps cached in their own layer) ---
FROM rust:1.98-bookworm AS backend
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
# Prime the dependency cache with a stub crate, then build for real.
RUN mkdir src && echo 'fn main() {}' > src/main.rs && echo '' > src/lib.rs \
    && cargo build --release && rm -rf src
COPY src/ src/
COPY migrations/ migrations/
RUN touch src/main.rs src/lib.rs && cargo build --release

# --- runtime ---
# trixie, not bookworm: its libkitinerary-bin is the extractor the app runs
# (src/extract.rs), at /usr/lib/x86_64-linux-gnu/libexec/kf6/. The binary built
# on bookworm runs here; glibc only moves forward.
FROM debian:trixie-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates libkitinerary-bin \
    && rm -rf /var/lib/apt/lists/* \
    && /usr/lib/x86_64-linux-gnu/libexec/kf6/kitinerary-extractor --version
# The app only reads (binary, bundle) and never writes to disk, so everything
# stays root-owned; the process just must not run as root. uid/gid 65532 is the
# conventional "nonroot" id, matched by kubes' dhall/apps/travel.dhall.
RUN groupadd --gid 65532 travel \
    && useradd --uid 65532 --gid travel --no-create-home --shell /usr/sbin/nologin travel
WORKDIR /app
COPY --from=backend /app/target/release/travel /usr/local/bin/travel
COPY --from=frontend /fe/dist/travel-web/browser ./public
ENV STATIC_DIR=/app/public \
    BIND_ADDR=0.0.0.0:8080
EXPOSE 8080
USER travel
CMD ["travel"]
