#!/usr/bin/env bash
# Pre-build entry point for Xcode targets that link DemoFFI.
#
# - SKIP_APPLE_FFI_BUILD=YES|1 skips the rebuild (used by CI after
#   scripts/build-ios-ffi.sh has already run, or for GUI builds with fresh
#   artifacts).
# - Otherwise it points rustup/cargo at the project-local toolchain populated
#   by `nix develop .#mobile`, takes a small mkdir lock, and rebuilds only when
#   build/ios artifacts are missing or older than the Rust inputs. The second
#   target in a parallel Xcode build therefore reuses the first target's output
#   instead of rewriting the XCFramework mid-build.
set -euo pipefail

if [ "${SKIP_APPLE_FFI_BUILD:-NO}" = "YES" ] || [ "${SKIP_APPLE_FFI_BUILD:-NO}" = "1" ]; then
  echo "Skipping Rust core and Swift bindings build (SKIP_APPLE_FFI_BUILD=$SKIP_APPLE_FFI_BUILD)"
  exit 0
fi

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

export RUSTUP_HOME="$root/.rustup"
export CARGO_HOME="$root/.cargo-home"
toolchain_found=0
for bin_dir in "$RUSTUP_HOME"/toolchains/stable-*/bin; do
  if [ -d "$bin_dir" ]; then
    PATH="$bin_dir:$PATH"
    toolchain_found=1
  fi
done
export PATH

if [ "$toolchain_found" -eq 0 ]; then
  echo "error: no project-local Rust toolchain found in $RUSTUP_HOME/toolchains" >&2
  echo "Run 'nix develop .#mobile' and 'scripts/build-ios-ffi.sh' once, or set SKIP_APPLE_FFI_BUILD=YES to reuse an existing build/ios/DemoFFI.xcframework." >&2
  exit 1
fi

lock="$root/build/ios/.ffi-build.lock"
mkdir -p "$(dirname "$lock")"
attempts=0
until mkdir "$lock" 2>/dev/null; do
  attempts=$((attempts + 1))
  if [ "$attempts" -ge 600 ]; then
    echo "error: timed out waiting for $lock" >&2
    exit 1
  fi
  sleep 1
done
trap 'rmdir "$lock" 2>/dev/null || true' EXIT

outputs_ready=0
if [ -f "$root/build/ios/bindings/DemoFFI.swift" ] && [ -d "$root/build/ios/DemoFFI.xcframework" ]; then
  outputs_ready=1
fi

needs_build=0
if [ "$outputs_ready" -eq 0 ]; then
  needs_build=1
elif [ -n "$(find domain ports adapters ffi Cargo.toml Cargo.lock scripts/build-ios-ffi.sh -newer "$root/build/ios/bindings/DemoFFI.swift" -print -quit 2>/dev/null)" ]; then
  needs_build=1
fi

if [ "$needs_build" -eq 0 ]; then
  echo "DemoFFI artifacts are up to date; skipping rebuild."
  exit 0
fi

./scripts/build-ios-ffi.sh "${CONFIGURATION:-debug}"
