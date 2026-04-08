# ESP32 E-Ink Dashboard

Personal dashboard on a WeAct Studio 4.2" e-ink display, powered by ESP32-C6 with embedded Rust.

## Quick Start

### Testing (No Hardware Required)

```bash
# Run unit tests on your development machine
cargo t

# Or explicitly
cargo test --lib --no-default-features
```

**146 tests** covering rendering, date formatting, DNS/mDNS, OAuth, calendar/tasks/weather parsing, NVS storage, and more.

### Building for ESP32-C6

```bash
# Using convenience script
./build.sh

# Or manually
cargo build --target riscv32imac-unknown-none-elf -Zbuild-std=alloc,core
```

### Flashing to Device

```bash
# Build and flash
./flash.sh

# Or manually
cargo build --release --target riscv32imac-unknown-none-elf -Zbuild-std=alloc,core
espflash flash --monitor --chip esp32c6 --log-format defmt \
  --partition-table partitions.csv \
  target/riscv32imac-unknown-none-elf/release/esp_ink_dashboard
```

### Creating an OTA Update Image

To build a firmware binary suitable for uploading via the web interface OTA update:

```bash
# 1. Build a release binary
cargo build --release --target riscv32imac-unknown-none-elf -Zbuild-std=alloc,core

# 2. Convert the ELF to a raw app image
espflash save-image --chip esp32c6 \
  target/riscv32imac-unknown-none-elf/release/esp_ink_dashboard \
  ota_update.bin
```

Then upload `ota_update.bin` through the web interface at `http://<device-ip>/` (the OTA section of the config page). Do **not** use the `--merge` flag — the OTA handler expects a raw app image, not a full flash image with bootloader and partition table.

## Features

- **Display**: WeAct Studio 4.2" e-ink (400x300px)
- **Connectivity**: WiFi for data fetching
- **Data Sources**: Google Calendar, Google Tasks, Weather
- **Updates**: Configurable refresh intervals with deep sleep
- **Web Config**: Browser-based setup and OAuth flow
- **OTA**: Over-the-air firmware updates

## Project Structure

```
src/
├── bin/main.rs          - Entry point
├── display/             - E-ink driver and rendering
├── layout/              - Dashboard templates
├── network/             - WiFi and HTTP
├── services/            - Google APIs, weather
├── storage/             - NVS configuration
├── web/                 - Config web server
├── power/               - Sleep management
└── ota/                 - Firmware updates
```

## Documentation

- **[CLAUDE.md](CLAUDE.md)** - Full project specification and architecture

## Hardware Requirements

- QSZNTEC ESP32-C6 Super Mini (ESP32-DevKit-C6)
- WeAct Studio 4.2" e-ink display
- Power supply (USB or battery)

### Wiring (ESP32-C6 Super Mini)

Connect the WeAct Studio 4.2" E-Paper display to the QSZNTEC ESP32-C6 Super Mini as follows:

| E-Paper Pin | Function     | ESP32-C6 Super Mini Pin | GPIO Number |
| ----------- | ------------ | ----------------------- | ----------- |
| VCC         | Power        | 3V3                     | -           |
| GND         | Ground       | GND                     | -           |
| SDA (MOSI)  | SPI MOSI     | 23                      | GPIO23      |
| SCL (SCLK)  | SPI Clock    | 22                      | GPIO22      |
| CS          | Chip Select  | 20                      | GPIO20      |
| D/C         | Data/Command | 21                      | GPIO21      |
| RES (RST)   | Reset        | 3                       | GPIO3       |
| BUSY        | Busy Status  | 2                       | GPIO2       |

**Important Notes:**

- Use **3.3V** for VCC, NOT 5V
- Only safe GPIOs are used, avoiding strapping (4,5,8,9,15), USB (12,13), flash (18,19), and JTAG (6,7) pins
- Pin configuration is defined in `src/bin/main.rs:96-106`

## Testing Philosophy

This project demonstrates how to unit test `no_std` embedded code:

- **Hardware-independent logic** tested on host (fast feedback)
- **Hardware-specific code** tested on device (manual/integration)
- Clean separation via conditional compilation

See [CLAUDE.md](CLAUDE.md) for details.

## License

[Add your license here]
