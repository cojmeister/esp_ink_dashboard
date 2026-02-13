#!/bin/bash
# Build script for ESP32-C6 embedded target

set -e

echo "Building for ESP32-C6 target..."
cargo build --target riscv32imac-unknown-none-elf -Zbuild-std=alloc,core "$@"
echo "Build complete!"
