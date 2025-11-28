#!/bin/bash
# Build script for ESP32 embedded target

set -e

echo "Building for ESP32 target..."
cargo build --target xtensa-esp32-none-elf -Zbuild-std=alloc,core "$@"
echo "Build complete!"
