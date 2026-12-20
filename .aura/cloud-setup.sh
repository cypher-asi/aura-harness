#!/usr/bin/env bash
# cloud-setup.sh: what a cloud machine needs before it can build this repo.
#
# A managed cloud machine starts from an image without a Rust toolchain
# and without some of the system libraries the projects under `repos/`
# link against. Its node runs this script once, right after the hub
# seeded its workspace and before its agent starts
# (repos/aura-harness/docs/managed-member-slots.md, "Build tools"), as
# the machine's user, from the top of the checkout, with the variables an
# agent's commands get. The placement waits up to ten minutes for it. A
# failure here never fails a placement: the machine then starts without
# the tools, and the placement's console says why.
#
# It installs:
#
# - the system packages a build needs that the image lacks (the list
#   below; CI installs the same ones, .github/workflows/);
# - rustup, from a pinned `rustup-init` checked against its SHA-256;
# - the toolchain `rust-toolchain.toml` names, with its components and
#   targets, and nothing else: no default toolchain;
# - links to cargo and its tools in /usr/local/bin. The node was started
#   before `~/.cargo/bin` existed, and its children get its PATH;
# - the harness's crates (`cargo fetch`), so a first build compiles
#   instead of downloading. Failing this is a warning only.
#
# Safe to run again: every step checks what is there first. To change
# what a machine gets, change this file; machines seeded from the commit
# that has the change run it.
#
# Usage: bash .aura/cloud-setup.sh

set -euo pipefail

RUSTUP_VERSION="1.29.3"
# SHA-256 of https://static.rust-lang.org/rustup/archive/<version>/<arch>-unknown-linux-gnu/rustup-init
RUSTUP_SHA256_x86_64="b1c8cb14e30889e7e2999e6b69e62d9e9b9ffc0f4df8180564d306d9680e6c55"
RUSTUP_SHA256_aarch64="9f608c142e0e38a78957d0661ba1dfaf0b6fb37184cfaa4b9a0aa57af6184282"

# What the image lacked when a slot was probed (2026-12-20): cmake, clang
# and libclang (bindgen and the C/C++ dependencies), OpenSSL and D-Bus
# headers. ripgrep is what .aura/queue-check.sh picks crates with. The
# rest the image has; listed so a leaner image still builds.
PACKAGES=(
    build-essential pkg-config curl ca-certificates git
    cmake clang libclang-dev libssl-dev libdbus-1-dev ripgrep
)
# The proxies rustup installs, linked where the node's PATH finds them.
TOOLS=(cargo rustc rustup rustdoc rustfmt cargo-fmt cargo-clippy clippy-driver)
LINK_DIR="/usr/local/bin"

# The PATH the node gave: what an agent's commands will search.
NODE_PATH="$PATH"
CARGO_BIN="${CARGO_HOME:-$HOME/.cargo}/bin"

say() { echo "cloud-setup: $*"; }

as_root() {
    if [ "$(id -u)" -eq 0 ]; then
        "$@"
    else
        sudo -n "$@"
    fi
}

install_packages() {
    if ! command -v apt-get >/dev/null 2>&1; then
        say "no apt-get here; not installing system packages"
        return 0
    fi
    local missing=() package
    for package in "${PACKAGES[@]}"; do
        dpkg -s "$package" >/dev/null 2>&1 || missing+=("$package")
    done
    if [ "${#missing[@]}" -eq 0 ]; then
        say "system packages are installed"
        return 0
    fi
    say "installing ${missing[*]}"
    local apt=(env DEBIAN_FRONTEND=noninteractive apt-get -q -o DPkg::Lock::Timeout=120)
    as_root "${apt[@]}" update
    as_root "${apt[@]}" install -y --no-install-recommends "${missing[@]}"
}

install_rustup() {
    if [ -x "$CARGO_BIN/rustup" ]; then
        say "rustup is installed"
        return 0
    fi
    local arch sums sum url dir file
    arch="$(uname -m)"
    sums="RUSTUP_SHA256_${arch}"
    sum="${!sums:-}"
    if [ -z "$sum" ]; then
        say "no pinned rustup-init for $arch"
        return 1
    fi
    url="https://static.rust-lang.org/rustup/archive/${RUSTUP_VERSION}/${arch}-unknown-linux-gnu/rustup-init"
    # rustup reads what to do from its own file name: it must be rustup-init.
    dir="$(mktemp -d)"
    file="$dir/rustup-init"
    say "installing rustup $RUSTUP_VERSION"
    curl --proto '=https' --tlsv1.2 -fsSL --retry 3 -o "$file" "$url"
    if ! echo "$sum  $file" | sha256sum -c - >/dev/null; then
        rm -rf "$dir"
        say "rustup-init does not match its pinned SHA-256; not running it"
        return 1
    fi
    chmod +x "$file"
    "$file" -y --no-modify-path --default-toolchain none --profile minimal
    rm -rf "$dir"
}

# The toolchain rust-toolchain.toml names: read here, at the repo's top.
install_toolchain() {
    say "installing the toolchain rust-toolchain.toml names"
    rustup toolchain install
    rustup show active-toolchain
}

link_tools() {
    local tool linked=0
    for tool in "${TOOLS[@]}"; do
        [ -e "$CARGO_BIN/$tool" ] || continue
        if [ "$(readlink "$LINK_DIR/$tool" 2>/dev/null)" = "$CARGO_BIN/$tool" ]; then
            continue
        fi
        as_root ln -sfn "$CARGO_BIN/$tool" "$LINK_DIR/$tool"
        linked=$((linked + 1))
    done
    say "linked $linked tools into $LINK_DIR"
}

# Only this machine's target: the lock file also names what Windows and
# macOS builds need, which is most of a full download.
fetch_crates() {
    local host
    host="$(rustc -vV | sed -n 's/^host: //p')"
    say "downloading the harness's crates for $host"
    if ! (cd repos/aura-harness && cargo fetch --locked --target "$host"); then
        say "warning: could not download the crates; a first build downloads them"
    fi
}

main() {
    cd "$(dirname "${BASH_SOURCE[0]}")/.."
    install_packages
    install_rustup
    export PATH="$CARGO_BIN:$PATH"
    install_toolchain
    link_tools
    fetch_crates
    # What an agent's command finds, on the PATH the node gave.
    if ! PATH="$NODE_PATH" cargo --version; then
        say "cargo is not on the node's PATH ($NODE_PATH)"
        return 1
    fi
    say "done"
}

main "$@"
