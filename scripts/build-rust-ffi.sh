#!/usr/bin/env bash
# Build the FFI staticlib (engine + session + C ABI, no GUI) for the macOS
# SwiftUI + Metal app. Usage: scripts/build-rust-ffi.sh [debug|fast|release]
# Prints the resulting libnlp_studio.a path.
#   fast    optimized, incremental, no LTO (Xcode Debug default)
#   release optimized with thin LTO (current release/DMG profile)
#   debug   unoptimized dev profile
set -euo pipefail
cd "$(dirname "$0")/.."

profile="${1:-release}"
case "$profile" in
  release)
    cargo build --no-default-features --features ffi --release
    echo "$PWD/target/release/libnlp_studio.a"
    ;;
  fast)
    cargo build --no-default-features --features ffi --profile fast
    echo "$PWD/target/fast/libnlp_studio.a"
    ;;
  debug)
    cargo build --no-default-features --features ffi
    echo "$PWD/target/debug/libnlp_studio.a"
    ;;
  *)
    echo "usage: $0 [debug|fast|release]" >&2
    exit 2
    ;;
esac
