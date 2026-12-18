#!/bin/bash
# Builds spikes/appkit/build/spike-appkit: the Rust core as a static library, then the
# Swift app with swiftc (no Xcode project).
set -euo pipefail
cd "$(dirname "$0")"

export MACOSX_DEPLOYMENT_TARGET=14.0
cargo build --release --manifest-path ffi/Cargo.toml

mkdir -p build
swiftc -O -wmo -swift-version 6 \
  -target arm64-apple-macos14.0 \
  -import-objc-header ffi/dv.h \
  App/*.swift \
  ffi/target/release/libdv_ffi.a \
  -liconv \
  -framework AppKit -framework CoreText -framework QuartzCore \
  -o build/spike-appkit
echo "built $(pwd)/build/spike-appkit"
