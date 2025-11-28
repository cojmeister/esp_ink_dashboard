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

- ESP32 (vanilla, not S2/S3/C3)
- WeAct Studio 4.2" e-ink display
- Power supply (USB or battery)

## Testing Philosophy

This project demonstrates how to unit test `no_std` embedded code:
- **Hardware-independent logic** tested on host (fast feedback)
- **Hardware-specific code** tested on device (manual/integration)
- Clean separation via conditional compilation

See [TESTING.md](TESTING.md) for details.

## License

[Add your license here]
