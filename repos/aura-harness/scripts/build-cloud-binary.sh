#!/usr/bin/env bash
# Builds the `aura` binary that cloud machines run and installs it where
# the cloud hub looks for it ($AURA_HOME/cloud/bin/aura, default
# ~/.aura/cloud/bin/aura).
#
# Rebuild it after the node side changes: the hub asks the binary for its
# node protocol (`aura node protocol`) and refuses one older than itself,
# both when building the base image and on machines already placed.
#
# The boxd machines run Ubuntu with glibc 2.39, so the binary must not need
# a newer glibc. The script builds natively first; when the host's toolchain
# produces a binary that needs a newer glibc (e.g. on a rolling-release
# distro), it rebuilds inside a Debian bookworm container (glibc 2.36).
#
# Usage: scripts/build-cloud-binary.sh [--docker] [--release]
#   --docker   skip the native attempt and build in the container.
#   --release  build with the release profile (thin LTO, one codegen unit)
#              for a binary you ship. Without it the cloud-dev profile
#              builds the same optimizations without those two, so a
#              rebuild after a node change takes about 30 s on 8 cores,
#              where the release profile takes about 3 minutes.
#
# Override the install location with AURA_CLOUD_BINARY_OUT=/path/to/aura.
#
# Next to the binary it writes <binary>.source, the commit it built from,
# when the repository had nothing uncommitted before and after the build.
# The hub reads it at startup and does not rebuild a binary made from the
# commit the source tree is still at (snapshots/built_from.rs).
#
# The build takes one of this computer's build slots (scripts/build-slot.sh),
# unless whoever started it holds one already.
set -euo pipefail

MAX_GLIBC_MINOR=39
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
AURA_HOME="${AURA_HOME:-$HOME/.aura}"
OUT="${AURA_CLOUD_BINARY_OUT:-$AURA_HOME/cloud/bin/aura}"
IMAGE="${AURA_CLOUD_BUILD_IMAGE:-rust:1-bookworm}"
# The commit the binary is built from, stamped into it (`aura-app`'s
# build.rs reads AURA_GIT_SHA first) so the node's `/health` names it.
# Passed in rather than read by build.rs: the container mounts only this
# project, without the repository's `.git`.
AURA_GIT_SHA="${AURA_GIT_SHA:-$(git -C "$ROOT" rev-parse --short=12 HEAD 2>/dev/null || true)}"
# An empty value would stop build.rs reading HEAD itself.
if [ -n "$AURA_GIT_SHA" ]; then export AURA_GIT_SHA; else unset AURA_GIT_SHA; fi

if [ "$(uname -s)" != "Linux" ] || [ "$(uname -m)" != "x86_64" ]; then
  FORCE_DOCKER=1
else
  FORCE_DOCKER=0
fi
PROFILE=cloud-dev
for arg in "$@"; do
  case "$arg" in
    --docker) FORCE_DOCKER=1 ;;
    --release) PROFILE=release ;;
    *) echo "usage: $0 [--docker] [--release]" >&2; exit 2 ;;
  esac
done

# The commit the whole repository is clean at; nothing when it has
# uncommitted changes (untracked files included) or is no repository.
clean_head() {
  local top
  top="$(git -C "$ROOT" rev-parse --show-toplevel 2>/dev/null)" || return 0
  [ -z "$(git -C "$top" status --porcelain 2>/dev/null)" ] || return 0
  git -C "$top" rev-parse HEAD 2>/dev/null || true
}

# Highest GLIBC_2.<minor> the binary asks for (0 when none).
glibc_minor() {
  { grep -aoE 'GLIBC_2\.[0-9]+' "$1" || true; } \
    | sed 's/GLIBC_2\.//' | sort -n | tail -n 1 | sed 's/^$/0/'
}

compatible() {
  local minor
  minor="$(glibc_minor "$1")"
  echo "$1 needs glibc 2.${minor} (cloud machines have 2.${MAX_GLIBC_MINOR})" >&2
  [ "$minor" -le "$MAX_GLIBC_MINOR" ]
}

build_native() {
  echo "==> native $PROFILE build (target/cloud)" >&2
  (cd "$ROOT" && cargo build --profile "$PROFILE" --locked --no-default-features --bin aura \
    --target-dir target/cloud)
  echo "$ROOT/target/cloud/$PROFILE/aura"
}

build_docker() {
  command -v docker >/dev/null || {
    echo "docker is needed to build for glibc 2.${MAX_GLIBC_MINOR}" >&2
    exit 1
  }
  echo "==> $PROFILE build in $IMAGE (target/cloud-docker)" >&2
  docker run --rm --platform linux/amd64 \
    -v "$ROOT":/src -w /src \
    -v aura-cloud-cargo-registry:/usr/local/cargo/registry \
    -e CARGO_TARGET_DIR=/src/target/cloud-docker \
    -e AURA_GIT_SHA="${AURA_GIT_SHA:-}" \
    "$IMAGE" bash -c "
      set -e
      apt-get update -qq
      DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends \
        clang libclang-dev llvm-dev cmake pkg-config libdbus-1-dev >/dev/null
      rustup show active-toolchain >/dev/null
      cargo build --profile $PROFILE --locked --no-default-features --bin aura
      strip target/cloud-docker/$PROFILE/aura
      chown -R $(id -u):$(id -g) target/cloud-docker
    " >&2
  echo "$ROOT/target/cloud-docker/$PROFILE/aura"
}

# shellcheck source=scripts/build-slot.sh
. "$ROOT/scripts/build-slot.sh"
take_build_slot
BUILT_FROM="$(clean_head)"

BIN=""
if [ "$FORCE_DOCKER" = 0 ]; then
  BIN="$(build_native)"
  if ! compatible "$BIN"; then
    echo "==> native build needs a newer glibc; rebuilding in a container" >&2
    BIN=""
  fi
fi
if [ -z "$BIN" ]; then
  BIN="$(build_docker)"
  compatible "$BIN" || { echo "container build still needs a newer glibc" >&2; exit 1; }
fi

mkdir -p "$(dirname "$OUT")"
install -m 0755 "$BIN" "$OUT.tmp"
mv -f "$OUT.tmp" "$OUT"
# After the binary, so the stamp is never the older of the two.
if [ -n "$BUILT_FROM" ] && [ "$(clean_head)" = "$BUILT_FROM" ]; then
  printf '%s\n' "$BUILT_FROM" > "$OUT.source"
else
  rm -f "$OUT.source"
fi
echo "installed $OUT"
