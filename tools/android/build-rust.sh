#!/usr/bin/env bash
# Builds omatodo's core for the phone (arm64) into the app's jniLibs, and writes its Kotlin bindings.
# Gradle runs this before every build. `debug` as the first argument skips optimizing.
set -euo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
. "$root/tools/android/env.sh"
cd "$root"
# Separate from the computer's builds (another toolchain would rebuild everything each time).
export CARGO_TARGET_DIR="$root/target/android"
release=(--release)
[[ "${1:-}" == debug ]] && release=()
cargo +"$OMATODO_RUST_TOOLCHAIN" ndk -t arm64-v8a -P 29 -o android/app/src/main/jniLibs build -p omatodo-ffi "${release[@]}"
cargo +"$OMATODO_RUST_TOOLCHAIN" build -q -p omatodo-ffi --lib
cargo +"$OMATODO_RUST_TOOLCHAIN" run -q -p omatodo-ffi --bin uniffi-bindgen -- generate \
  --library "$CARGO_TARGET_DIR/debug/libomatodo_ffi.dylib" --language kotlin --no-format \
  --out-dir android/app/src/main/java
