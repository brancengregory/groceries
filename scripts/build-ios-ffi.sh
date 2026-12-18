#!/usr/bin/env bash
# Build DemoFFI.xcframework for the native Apple targets (watchOS WatchApp and
# iOS AppIntents). Run on macOS with Xcode and the Apple Rust targets installed
# (`nix develop .#mobile` provides them via rustup).
#
# Usage: scripts/build-ios-ffi.sh [debug|release]
# Non-macOS hosts can set SKIP_XCFRAMEWORK=1 to build and check every Rust slice
# and the generated Swift bindings without running lipo/xcodebuild.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

case "${1:-debug}" in
  debug|Debug) profile=debug; profile_dir=debug ;;
  release|Release) profile=release; profile_dir=release ;;
  *)
    echo "usage: $0 [debug|release]" >&2
    exit 1
    ;;
esac

if [ "${SKIP_XCFRAMEWORK:-0}" != "1" ] && [ "$(uname -s)" != "Darwin" ]; then
  echo "build-ios-ffi.sh needs macOS with Xcode to create the XCFramework" >&2
  echo "set SKIP_XCFRAMEWORK=1 to only build Rust slices and Swift bindings" >&2
  exit 1
fi

# `nix develop` puts xcbuild's xcrun (which knows no iOS/watchOS SDKs) on PATH.
# cc-rs build scripts such as ring call `xcrun --show-sdk-path --sdk iphoneos`,
# so prefer the real Xcode toolchain for Apple-target builds. The mobile
# devShell also unsets DEVELOPER_DIR/SDKROOT (the apple-sdk setup hook points
# them at the Nix macOS-only SDK); per-target SDKROOT/CC_* below cover the case
# where this script runs outside that shell.
is_darwin=0
if [ "$(uname -s)" = "Darwin" ]; then
  is_darwin=1
  export PATH="/usr/bin:$PATH"
  unset NIX_CFLAGS_COMPILE NIX_LDFLAGS
fi

ios_targets=(aarch64-apple-ios aarch64-apple-ios-sim)
# Stable Rust ships prebuilt std for arm64 watchOS devices and the arm64
# simulator; arm64_32 (Series 4-8) would need a nightly build-std toolchain.
watch_targets=(aarch64-apple-watchos aarch64-apple-watchos-sim)

out="$root/build/ios"
target_dir="$out/target"
mkdir -p "$out"
cd "$root"

# Emit only the staticlib for Apple targets: `cargo build` would also try to
# link the cdylib, which needs Apple's linker even when only the .a is used.
cargo_args=(rustc --manifest-path "$root/Cargo.toml" -p ffi --lib --crate-type staticlib)
if [ "$profile" = "release" ]; then
  cargo_args+=(--release)
fi

for target in "${ios_targets[@]}" "${watch_targets[@]}"; do
  case "$target" in
    aarch64-apple-ios) sdk=iphoneos; deployment_target="IPHONEOS_DEPLOYMENT_TARGET=16.0" ;;
    aarch64-apple-ios-sim) sdk=iphonesimulator; deployment_target="IPHONEOS_DEPLOYMENT_TARGET=16.0" ;;
    aarch64-apple-watchos) sdk=watchos; deployment_target="WATCHOS_DEPLOYMENT_TARGET=10.0" ;;
    aarch64-apple-watchos-sim) sdk=watchsimulator; deployment_target="WATCHOS_DEPLOYMENT_TARGET=10.0" ;;
  esac
  # iroh's netdev/netwatch stack has no watchOS support, so watch slices build
  # without the `p2p` feature (local-only CRDT store); iOS slices keep it.
  target_features=()
  case "$target" in
    *watchos*) target_features=(--no-default-features) ;;
  esac
  # Pin cc-rs to Xcode's clang and the matching SDK, so crates with C sources
  # (ring) do not resolve the Nix macOS toolchain while cross-compiling.
  target_env=()
  if [ "$is_darwin" -eq 1 ]; then
    if ! sdk_path="$(/usr/bin/xcrun --sdk "$sdk" --show-sdk-path 2>&1)"; then
      echo "error: xcrun --sdk $sdk --show-sdk-path failed (xcode-select -p: $(xcode-select -p 2>&1)): $sdk_path" >&2
      exit 1
    fi
    if ! clang_path="$(/usr/bin/xcrun --sdk "$sdk" --find clang 2>&1)"; then
      echo "error: xcrun --sdk $sdk --find clang failed: $clang_path" >&2
      exit 1
    fi
    if ! clangxx_path="$(/usr/bin/xcrun --sdk "$sdk" --find clang++ 2>&1)"; then
      echo "error: xcrun --sdk $sdk --find clang++ failed: $clangxx_path" >&2
      exit 1
    fi
    echo "$target: SDK=$sdk_path CC=$clang_path"
    target_env=(
      SDKROOT="$sdk_path"
      "CC_${target//-/_}=$clang_path"
      "CXX_${target//-/_}=$clangxx_path"
    )
  fi
  # Preserve RUSTUP_HOME/CARGO_HOME so the project-local mobile toolchain is used.
  env -u IPHONEOS_DEPLOYMENT_TARGET -u WATCHOS_DEPLOYMENT_TARGET -u SDKROOT \
    "$deployment_target" "${target_env[@]}" \
    cargo "${cargo_args[@]}" "${target_features[@]}" \
    --target "$target" --target-dir "$target_dir"
done

bindings="$out/bindings"
rm -rf "$out/headers" "$out/DemoFFI.xcframework"
mkdir -p "$bindings" "$out/headers"
cargo run --quiet -p ffi --features cli --bin uniffi-bindgen -- \
  generate --library "$target_dir/aarch64-apple-ios/$profile_dir/libdemo_ffi.a" \
  --language swift --out-dir "$bindings"

# XCFramework requires the C module map to be named module.modulemap.
cp "$bindings/DemoFFIFFI.h" "$out/headers/DemoFFIFFI.h"
cp "$bindings/DemoFFIFFI.modulemap" "$out/headers/module.modulemap"

if [ "${SKIP_XCFRAMEWORK:-0}" = "1" ]; then
  echo "Rust slices and Swift bindings built; XCFramework skipped (SKIP_XCFRAMEWORK=1)"
  echo "Swift bindings: $bindings"
  exit 0
fi

xcodebuild -create-xcframework \
  -library "$target_dir/aarch64-apple-ios/$profile_dir/libdemo_ffi.a" -headers "$out/headers" \
  -library "$target_dir/aarch64-apple-ios-sim/$profile_dir/libdemo_ffi.a" -headers "$out/headers" \
  -library "$target_dir/aarch64-apple-watchos/$profile_dir/libdemo_ffi.a" -headers "$out/headers" \
  -library "$target_dir/aarch64-apple-watchos-sim/$profile_dir/libdemo_ffi.a" -headers "$out/headers" \
  -output "$out/DemoFFI.xcframework"

echo "XCFramework: $out/DemoFFI.xcframework"
echo "Swift bindings: $bindings"
