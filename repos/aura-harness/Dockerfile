# Build it from the repo's top:
#   docker build -f repos/aura-harness/Dockerfile -t aura .

# ── Builder ──────────────────────────────────────────────────────────────────
FROM rust:1.86-bookworm AS builder

RUN apt-get update && apt-get install -y --no-install-recommends \
        libclang-dev llvm-dev cmake pkg-config libdbus-1-dev protobuf-compiler \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /build

# The build context is the repo's top, not this folder (docs/monorepo.md,
# section 10.10): the toolchain pin sits there, and the harness uses
# `repos/aura-db` by path. The copies keep the repo's layout, so the
# path dependency resolves and rustup finds `rust-toolchain.toml` in a
# parent folder. `Dockerfile.dockerignore` keeps the context
# to these files.
COPY rust-toolchain.toml ./
COPY repos/aura-db/Cargo.toml       repos/aura-db/
COPY repos/aura-db/crates/          repos/aura-db/crates/
COPY repos/aura-harness/Cargo.toml repos/aura-harness/Cargo.lock repos/aura-harness/
COPY repos/aura-harness/src/        repos/aura-harness/src/
COPY repos/aura-harness/crates/     repos/aura-harness/crates/
COPY repos/aura-harness/platforms/ios/bridge/ repos/aura-harness/platforms/ios/bridge/
COPY repos/zui/Cargo.toml repos/zui/
COPY repos/zui/crates/ repos/zui/crates/
COPY repos/aura-harness/workspace-hack/ repos/aura-harness/workspace-hack/

WORKDIR /build/repos/aura-harness

RUN cargo build --release --bin aura --no-default-features \
    && strip target/release/aura

# Optional target for one ZOS account's always-on coordinator.
FROM builder AS account-builder
RUN cargo build --locked --release -p aura-account && strip target/release/aura-account

FROM debian:bookworm-slim AS account
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl git libdbus-1-3 \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --uid 1000 --create-home aura \
    && install -d -o aura -g aura -m 700 /data /data/workspace /data/home /data/records
COPY --from=account-builder /build/repos/aura-harness/target/release/aura-account /usr/local/bin/aura-account
ENV AURA_HOME=/data/home AURA_DATA_DIR=/data/records AURA_STATE_KEY_FILE=/data/store.key AURA_ACCOUNT_LISTEN=0.0.0.0:8787
WORKDIR /data/workspace
USER aura
EXPOSE 8787
HEALTHCHECK --interval=20s --timeout=4s --start-period=30s CMD curl -fsS http://127.0.0.1:8787/health || exit 1
ENTRYPOINT ["aura-account"]

# ── Runtime ─────────────────────────────────────────────────────────────────
FROM debian:bookworm-slim

# Git commit the image was built from, surfaced by the harness /health
# endpoint so operators can trace a running pod back to its source.
ARG GIT_SHA=""
ENV AURA_HARNESS_GIT_SHA=${GIT_SHA}

# Runtime libs + a baseline development toolchain. Agents run as a
# root-capable dev environment inside a Firecracker microVM and are
# expected to install software and modify the OS, so ship sudo and the
# common package/build toolchains; `apt` remains available for anything
# else. (Privilege escalation is gated by the K8s securityContext, not
# the image: runc-isolated agents run non-root with escalation denied,
# so the bundled sudo is inert there.)
RUN apt-get update && apt-get install -y --no-install-recommends \
        ca-certificates curl libdbus-1-3 \
        sudo git build-essential python3 python3-pip nodejs npm \
    && rm -rf /var/lib/apt/lists/*

RUN groupadd -g 1000 aura \
    && useradd -u 1000 -g aura -m aura \
    && mkdir -p /data && chown aura:aura /data \
    && echo 'aura ALL=(ALL) NOPASSWD:ALL' > /etc/sudoers.d/aura \
    && chmod 0440 /etc/sudoers.d/aura

COPY --from=builder /build/repos/aura-harness/target/release/aura /usr/local/bin/aura

ENV AURA_LISTEN_ADDR=0.0.0.0:8080 \
    AURA_DATA_DIR=/data \
    RUST_LOG=info

EXPOSE 8080

HEALTHCHECK --interval=10s --timeout=3s --start-period=5s --retries=3 \
    CMD curl -f http://localhost:8080/health || exit 1

USER aura

ENTRYPOINT ["aura", "run", "--ui", "none"]
