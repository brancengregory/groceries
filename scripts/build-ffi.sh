#!/usr/bin/env bash
# Build the host UniFFI library and generate Swift bindings. When run from the
# mobile devShell (Gradle + JDK available), also generate the Kotlin
# Multiplatform bindings through OxiKT; override with SKIP_KOTLIN=1.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

cargo build -p ffi

case "$(uname -s)" in
  Linux) host_lib="$root/target/debug/libdemo_ffi.so" ;;
  Darwin) host_lib="$root/target/debug/libdemo_ffi.dylib" ;;
  MINGW*|MSYS*|CYGWIN*) host_lib="$root/target/debug/demo_ffi.dll" ;;
  *)
    echo "unsupported host platform: $(uname -s)" >&2
    exit 1
    ;;
esac

swift_out="$root/build/bindings/swift"
mkdir -p "$swift_out"
cargo run --quiet -p ffi --features cli --bin uniffi-bindgen -- \
  generate --library "$host_lib" --language swift --out-dir "$swift_out"
echo "Swift bindings: $swift_out"

if [ "${SKIP_KOTLIN:-0}" != "1" ] && [ -x "$root/mobile/gradlew" ] && command -v java >/dev/null 2>&1; then
  (cd "$root/mobile" && ./gradlew --no-daemon :bindings:buildBindings)
  echo "Kotlin bindings: $root/mobile/bindings/build/uniffi/bindings"
else
  echo "Kotlin bindings: run 'cd mobile && ./gradlew :bindings:buildBindings' from 'nix develop .#mobile'"
fi
