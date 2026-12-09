#!/bin/bash
# The Xcode project's "Build Rust" phase: the phone app's static library
# (`aura-ios`, platforms/ios/bridge) for the platform being built, copied
# where the app target links it from. Plain bash 3, as macOS ships it.
set -euo pipefail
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
cargo build --locked --profile "$profile" --target "$target" -p aura-ios
mkdir -p "$BUILT_PRODUCTS_DIR"
cp "$CARGO_TARGET_DIR/$target/$output_dir/libaura_ios.a" "$BUILT_PRODUCTS_DIR/libaura_ios.a"
