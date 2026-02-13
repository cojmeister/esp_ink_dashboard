#!/bin/bash
# Build and flash on ESP32-C6 via espflash (USB-serial)

set -e

echo "Building for ESP32-C6 target..."
cargo build --release --target riscv32imac-unknown-none-elf -Zbuild-std=alloc,core

echo "Flashing to ESP32-C6 via espflash..."
espflash flash --monitor --log-format defmt --partition-table partitions.csv \
  target/riscv32imac-unknown-none-elf/release/esp_ink_dashboard
