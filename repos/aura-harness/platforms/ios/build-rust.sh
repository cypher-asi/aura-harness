#!/bin/bash
# The Xcode project's "Build Rust" phases: a static library of the
# harness's Cargo workspace for the platform being built, copied where
# the target links it from. The app builds `aura-ios` (platforms/ios/bridge),
# the default; the UI tests build `aura-ios-stubs` (platforms/ios/stubs).
# Plain bash 3, as macOS ships it.
#
# Usage: build-rust.sh [package]
set -euo pipefail
package="${1:-aura-ios}"
library="lib${package//-/_}.a"
export PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH"
case "${PLATFORM_NAME}:${CURRENT_ARCH:-arm64}" in
  iphoneos:*) target=aarch64-apple-ios ;;
  iphonesimulator:x86_64) target=x86_64-apple-ios ;;
  iphonesimulator:*) target=aarch64-apple-ios-sim ;;
  *) echo "Unsupported Xcode platform: ${PLATFORM_NAME}" >&2; exit 1 ;;
esac
# The harness's Cargo workspace.
cd "$SRCROOT/../.."
profile=dev
output_dir=debug
if [ "${CONFIGURATION}" = "Release" ]; then
  profile=release
  output_dir=release
fi
export CARGO_TARGET_DIR="${AURA_CARGO_TARGET_DIR:-$SRCROOT/../../target}"
rustup target add "$target" >/dev/null
cargo build --locked --profile "$profile" --target "$target" -p "$package"
mkdir -p "$BUILT_PRODUCTS_DIR"
cp "$CARGO_TARGET_DIR/$target/$output_dir/$library" "$BUILT_PRODUCTS_DIR/$library"
