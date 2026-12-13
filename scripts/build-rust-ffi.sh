#!/usr/bin/env bash
# Build the FFI staticlib (engine + session + C ABI, no GUI) for the macOS
# SwiftUI + Metal app. Usage: scripts/build-rust-ffi.sh [debug|release]
# Prints the resulting libnlp_studio.a path.
set -euo pipefail
cd "$(dirname "$0")/.."

profile="${1:-release}"
case "$profile" in
  release)
    cargo build --no-default-features --features ffi --release
    echo "$PWD/target/release/libnlp_studio.a"
    ;;
  debug)
    cargo build --no-default-features --features ffi
    echo "$PWD/target/debug/libnlp_studio.a"
    ;;
  *)
    echo "usage: $0 [debug|release]" >&2
    exit 2
    ;;
esac
