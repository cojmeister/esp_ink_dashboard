# ESP32 E-Ink Dashboard

Personal dashboard on a WeAct Studio 4.2" e-ink display, powered by ESP32 with embedded Rust.

## Quick Start

### Testing (No Hardware Required)

```bash
# Run unit tests on your development machine
cargo t

# Or explicitly
cargo test --lib --no-default-features
```

**11 tests** covering text rendering, date formatting, and data structures.

### Building for ESP32

```bash
# Using convenience script
./build.sh

# Or manually
cargo build --target xtensa-esp32-none-elf -Zbuild-std=alloc,core
```

### Flashing to Device

```bash
# Build and flash
./flash.sh

# Or manually
cargo build --release --target xtensa-esp32-none-elf -Zbuild-std=alloc,core
espflash flash --monitor --chip esp32 --log-format defmt \
  --partition-table partitions.csv \
  target/xtensa-esp32-none-elf/release/esp_ink_dashboard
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
- **Data Sources**: Google Calendar, Google Tasks, Weather, Commute info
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
- **[TESTING.md](TESTING.md)** - Testing approach and rationale
- **[TESTING_IMPLEMENTATION.md](TESTING_IMPLEMENTATION.md)** - Technical implementation details

## Development Status

**Phase 1: Display & Layout** ✅ Complete

- Display driver integration
- Rendering engine
- Layout system with default template
- Unit tests for core logic

**Phase 2: Network & Services** 🔄 Planned

- WiFi management
- HTTP client
- Google Calendar/Tasks API
- Weather API integration

**Phase 3: Configuration & OTA** 🔄 Planned

- Web configuration interface
- OAuth2 flow
- OTA update system
- NVS storage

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

<details>
<summary>Old wiring (ESP32 DevKit V1 - deprecated)</summary>

| E-Paper Pin | Function     | ESP32 DevKit V1 Pin | GPIO Number |
| ----------- | ------------ | ------------------- | ----------- |
| VCC         | Power        | 3.3V                | -           |
| GND         | Ground       | GND                 | -           |
| SDA (MOSI)  | SPI MOSI     | D23                 | GPIO23      |
| SCL (SCLK)  | SPI Clock    | D18                 | GPIO18      |
| CS          | Chip Select  | D5                  | GPIO5       |
| D/C         | Data/Command | TX2                 | GPIO17      |
| RES (RST)   | Reset        | RX2                 | GPIO16      |
| BUSY        | Busy Status  | D4                  | GPIO4       |

</details>

## Testing Philosophy

This project demonstrates how to unit test `no_std` embedded code:

- **Hardware-independent logic** tested on host (fast feedback)
- **Hardware-specific code** tested on device (manual/integration)
- Clean separation via conditional compilation

See [TESTING.md](TESTING.md) for details.

## License

[Add your license here]
