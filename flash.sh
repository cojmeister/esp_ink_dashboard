#!/bin/bash
# Flash and run on ESP32 device

set -e

echo "Building for ESP32 target..."
cargo build --release --target xtensa-esp32-none-elf -Zbuild-std=alloc,core

echo "Flashing to ESP32..."
espflash flash --monitor --chip esp32 --log-format defmt --partition-table partitions.csv target/xtensa-esp32-none-elf/release/esp_ink_dashboard
