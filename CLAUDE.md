# ESP32 E-Ink Dashboard Project

## Overview
An embedded Rust application for ESP32 that displays a personal dashboard on a WeAct Studio 4.2" e-ink display. The system fetches data from Google Calendar, Google Tasks, weather services, and provides commute information, with a web-based configuration interface and OTA update capability.

## Target Hardware
- **Microcontroller**: ESP32 (vanilla ESP32, not S2/S3/C3)
- **Display**: WeAct Studio 4.2" e-ink display (monochrome)
- **Connectivity**: WiFi (802.11 b/g/n)
- **Storage**: Flash with partitions for OTA, NVS for configuration/tokens

## Architecture

### Core Technology Stack
- **Runtime**: `no_std` embedded Rust with Embassy async executor
- **HAL**: `esp-hal` v1.0.0-rc.0 (bare-metal, no ESP-IDF)
- **Network**: `esp-wifi` with `embassy-net` and `smoltcp`
- **Sync**: `embassy-sync` (MPSC channel for inter-task signaling)
- **Display**: `weact-studio-epd` crate with `embedded-graphics`
- **Web Server**: Custom TCP-based (direct `embassy_net::tcp::TcpSocket`)
- **OTA**: `esp-ota` or `esp-hal-ota` for firmware updates
- **HTTP Client**: `reqwless` (no_std async HTTP)
- **JSON**: `serde-json-core` (no_std JSON parsing)
- **Storage**: Custom flash key-value store via `esp-storage`

### Module Structure
```
src/
├── bin/
│   └── main.rs              # Entry point, task spawning
├── display/
│   ├── mod.rs               # Display abstraction layer
│   ├── driver.rs            # WeAct EPD driver wrapper
│   ├── renderer.rs          # Drawing utilities
│   └── screens.rs           # Boot screen rendering (AP, STA setup, Dashboard Ready)
├── network/
│   ├── mod.rs               # Network initialization
│   ├── wifi.rs              # WiFi management
│   ├── http_client.rs       # HTTP client wrapper
│   ├── dhcp_server.rs       # DHCP server for AP mode
│   ├── dns_server.rs        # Captive portal DNS responder
│   └── mdns_server.rs       # mDNS responder (ink-dashboard.local)
├── web/
│   ├── mod.rs               # Web server module
│   ├── handlers.rs          # HTTP request handlers
│   └── static/              # HTML/CSS/JS files
├── storage/
│   ├── mod.rs               # Storage abstraction
│   ├── nvs.rs               # NVS wrapper
│   └── config.rs            # Configuration structures
├── services/
│   ├── mod.rs               # API service traits
│   ├── google_calendar.rs   # Google Calendar API
│   ├── google_tasks.rs      # Google Tasks API
│   ├── weather.rs           # OpenWeather API
│   ├── commute.rs           # Google Maps API (optional)
│   └── oauth.rs             # OAuth2 implementation
├── layout/
│   ├── mod.rs               # Layout engine
│   └── templates/           # Dashboard templates
│       └── default.rs       # Default template
├── power/
│   ├── mod.rs               # Power management
│   └── scheduler.rs         # Sleep/wake scheduling
├── ota/
│   ├── mod.rs               # OTA update handler
│   └── partition.rs         # Partition management
└── lib.rs                   # Library root
```

## Key Features

### 1. Display Management (WeAct Studio 4.2")
- **Driver**: Uses `weact-studio-epd` crate (async or blocking mode)
- **Abstraction**: Display trait to allow future driver changes
- **Rendering**: `embedded-graphics` for drawing primitives, text, icons
- **Boot Screens**: `screens.rs` provides 3 render functions (AP mode, STA setup, Dashboard Ready)
- **Display Update Channel**: `embassy_sync::channel::Channel<CriticalSectionRawMutex, (), 1>` (type alias: `DisplayChannel`) signals the main loop from the web server task after config saves, triggering an immediate display update to "Dashboard Ready"
- **Partial Updates**: Support for partial refresh where possible
- **Buffer Management**: Double buffering for smooth transitions

### 2. Web Configuration Interface
- **Server**: Custom TCP-based web server (direct `embassy_net::tcp::TcpSocket`)
- **Captive Portal**: In AP mode, a DNS server on port 53 resolves all domains to `192.168.4.1`, and the web server responds to OS connectivity-check probes (iOS, Android, Windows, Firefox), causing the setup page to appear automatically when a device connects to the AP
- **mDNS**: In STA mode, responds to `ink-dashboard.local` queries on port 5353
- **Interface**: Plain HTML/CSS (no JavaScript frameworks)
- **Features**:
  - WiFi credentials setup
  - OAuth2 authorization flow for Google APIs
  - OpenWeather API key configuration
  - Update schedule settings (default: 10 minutes)
  - Deep sleep hours (default: 19:00-08:00)
  - Commute settings (departure location, time threshold)
  - Layout/widget visibility toggles
  - Manual refresh trigger
  - OTA firmware upload

### 3. OAuth2 Implementation
- **Flow**: OAuth2 Authorization Code flow
- **Process**:
  1. User initiates auth from web interface
  2. ESP32 provides Google auth URL with redirect to ESP32
  3. User authorizes in browser (redirected to Google)
  4. Google redirects back to ESP32 with auth code
  5. ESP32 exchanges code for access/refresh tokens
  6. Tokens stored in NVS
- **Token Refresh**: Automatic refresh using refresh tokens
- **Scopes**:
  - `https://www.googleapis.com/auth/calendar.readonly`
  - `https://www.googleapis.com/auth/tasks.readonly`

### 4. OTA Updates
- **Mechanism**: HTTP-based OTA using `esp-ota`
- **Partitions**:
  - `otadata` (OTA data subtype)
  - `app0` (OTA_0 subtype)
  - `app1` (OTA_1 subtype)
  - `nvs` (NVS subtype)
- **Upload**: Via web interface (chunked streaming)
- **Format**: ESP32 app image (converted from ELF)
- **Rollback**: Automatic rollback on boot failure
- **Security**: Consider adding signature verification

### 5. Google Calendar Integration
- **API**: Google Calendar API v3
- **Endpoint**: `https://www.googleapis.com/calendar/v3/calendars/primary/events`
- **Data Fetched**: Upcoming events (next 7 days)
- **Display**: Event title, time, location
- **Caching**: Store events in RAM between updates

### 6. Google Tasks Integration
- **API**: Google Tasks API v1
- **Endpoint**: `https://www.googleapis.com/tasks/v1/lists/@default/tasks`
- **Data Fetched**: Active tasks from default list
- **Display**: Task title, due date, priority
- **Filtering**: Show incomplete tasks only

### 7. Weather Display
- **Provider**: OpenWeatherMap
- **API**: Current Weather Data API (free tier)
- **Endpoint**: `https://api.openweathermap.org/data/2.5/weather`
- **Data**: Temperature, conditions, icon
- **Location**: Configured by user (lat/lon or city)

### 8. Commute Time (Optional)
- **Provider**: Google Maps Distance Matrix API
- **Condition**: Only if free tier permits
- **Trigger**: After user-defined hour (default 16:30)
- **Route**: From current location to home
- **Display**: Estimated travel time, traffic conditions

### 9. Update Scheduling
- **Frequency**: User-configurable (default: 10 minutes)
- **Implementation**: Embassy timer tasks
- **Wake from Sleep**: RTC alarm triggers update
- **Update Sequence**:
  1. Wake from deep sleep
  2. Connect to WiFi
  3. Fetch all data sources in parallel
  4. Render to display
  5. Check if sleep window, else schedule next update

### 10. Deep Sleep Management
- **Schedule**: User-defined hours (default: 19:00-08:00)
- **Implementation**: ESP32 deep sleep mode with RTC timer
- **Wake Sources**:
  - RTC timer (for scheduled updates)
  - GPIO (optional button for manual wake)
- **State Preservation**: NVS persists configuration
- **Power Consumption**: Target <10μA in deep sleep

### 11. Storage (NVS)
- **Tokens**: OAuth2 access/refresh tokens (encrypted if possible)
- **Settings**:
  - WiFi credentials
  - API keys (OpenWeather, Google OAuth client ID/secret)
  - Update frequency
  - Sleep schedule
  - Commute settings
  - Layout preferences
  - `setup_done` flag (u8: 0=incomplete, 1=complete — set when any config is saved via web)
- **Namespaces**: Separate namespaces for tokens vs settings
- **Wear Leveling**: Built-in NVS wear leveling

### 12. Layout System
- **Initial Template**: Single predefined template
- **Design**: 4.2" display (400x300 pixels typical)
  - Header: Date, time, weather icon, temperature
  - Left Column: Calendar events (3-5 upcoming)
  - Right Column: Tasks (top 5-7)
  - Footer: Commute time (if applicable), last update time
- **Future**: Template selection, widget show/hide

## Configuration Requirements

### WiFi Configuration
```rust
struct WiFiConfig {
    ssid: String<32>,
    password: String<64>,
}
```

### Google API Configuration
```rust
struct GoogleConfig {
    client_id: String<256>,
    client_secret: String<128>,
    access_token: String<512>,
    refresh_token: String<512>,
    token_expiry: u64,
}
```

### Weather Configuration
```rust
struct WeatherConfig {
    api_key: String<64>,
    location: String<64>, // "lat,lon" or city name
    units: TempUnit,      // Celsius/Fahrenheit
}
```

### Schedule Configuration
```rust
struct ScheduleConfig {
    update_interval_minutes: u16,  // Default: 10
    sleep_start_hour: u8,          // Default: 19
    sleep_start_minute: u8,        // Default: 0
    sleep_end_hour: u8,            // Default: 8
    sleep_end_minute: u8,          // Default: 0
    commute_check_hour: u8,        // Default: 16
    commute_check_minute: u8,      // Default: 30
}
```

## Development Workflow

### Testing
The project uses conditional compilation to support both embedded builds and host-based unit tests.

```bash
# Run unit tests on host (no embedded hardware required)
cargo test --lib --no-default-features

# Or use the shorthand alias
cargo t
```

**Note:** You must use the explicit `cargo test --lib --no-default-features` or the alias `cargo t`. 
Running just `cargo test` will not work because Cargo doesn't allow overriding built-in commands with aliases.

**How it works:**
- The `embedded` feature flag controls ESP32-specific dependencies
- When testing, embedded dependencies are disabled (via `--no-default-features`)
- The build.rs script conditionally adds linker scripts only for embedded builds
- lib.rs uses `#![cfg_attr(not(test), no_std)]` to enable std during tests
- Tests are located in `#[cfg(test)]` modules within the source files

**Current test coverage (55 tests):**
- Text truncation + bitmap drawing (renderer.rs) - 10 tests
- Boot screen rendering (screens.rs) - 3 tests
- DateTime formatting + layout data (layout/mod.rs) - 6 tests
- DNS response building (dns_server.rs) - 5 tests
- mDNS response building (mdns_server.rs) - 5 tests
- HTTP client mock (http_client.rs) - 3 tests
- WiFi manager mock (wifi.rs) - 2 tests
- NVS storage (nvs.rs) - 6 tests
- Config structures (config.rs) - 6 tests
- ConfigManager (storage/mod.rs) - 5 tests
- Web server (web/mod.rs) - 4 tests
- All tests run on host without requiring ESP32 hardware

### Building for ESP32

The project requires explicit target specification since `.cargo/config.toml` doesn't set a default target (to enable testing).

```bash
# Build for ESP32 (development)
cargo build --target xtensa-esp32-none-elf -Zbuild-std=alloc,core

# Build for ESP32 (release)
cargo build --release --target xtensa-esp32-none-elf -Zbuild-std=alloc,core

# Or use the convenience script
./build.sh           # development build
./build.sh --release # release build
```

### Flashing
```bash
# Manual flash
espflash flash --monitor --chip esp32 --log-format defmt \
  --partition-table partitions.csv \
  target/xtensa-esp32-none-elf/release/esp_ink_dashboard

# Or use the convenience script (builds and flashes)
./flash.sh
```

### Creating OTA Image
```bash
espflash save-image --chip esp32 \
  target/xtensa-esp32-none-elf/release/esp_ink_dashboard \
  ota_update.bin
```

### Partition Table
```csv
# Name,   Type, SubType, Offset,  Size, Flags
nvs,      data, nvs,     0x9000,  16K,
otadata,  data, ota,     0xd000,  8K,
phy_init, data, phy,     0xf000,  4K,
app0,     app,  ota_0,   0x10000, 1984K,
app1,     app,  ota_1,   0x200000,1984K,
```

## Testing Strategy

### Unit Tests
- Configuration parsing/serialization
- OAuth2 token refresh logic
- Date/time calculations for scheduling
- Layout calculations (widget positioning)
- JSON parsing for API responses (with mock data)
- Storage operations (mocked NVS)

### Integration Tests
- HTTP client with mock responses
- Display rendering (mock framebuffer)
- End-to-end API flows with test data

### Manual Testing Checklist
- [ ] Display initialization and rendering
- [ ] WiFi connection and reconnection
- [ ] Web interface accessibility
- [ ] OAuth2 authorization flow
- [ ] Calendar event fetching and display
- [ ] Tasks fetching and display
- [ ] Weather data fetching and display
- [ ] Commute time calculation
- [ ] Update scheduling
- [ ] Deep sleep entry and wake
- [ ] OTA update upload and reboot
- [ ] NVS persistence across reboots
- [ ] Error handling and recovery

## Error Handling

### Network Errors
- Retry with exponential backoff (max 3 retries)
- Display last known data with staleness indicator
- Log errors to serial output

### API Errors
- Handle rate limiting (respect Retry-After headers)
- Token refresh on 401 Unauthorized
- Display error status on screen

### Display Errors
- Log initialization failures
- Retry display initialization on boot
- Graceful degradation if display unavailable

### Storage Errors
- Handle NVS namespace/key not found
- Validate data after reading
- Factory reset option if NVS corrupted

## Power Budget

Target battery life with 2000mAh battery:
- Deep sleep: 10μA × 15 hours = 0.15mAh
- Active (WiFi + display update): 200mA × 30s × 6 updates/day = 100mAh
- Daily consumption: ~100mAh
- Estimated battery life: ~20 days

## Future Enhancements
- Multiple dashboard templates
- Widget customization (show/hide, reorder)
- Multiple calendar support
- Multiple task lists
- Cryptocurrency prices
- Stock ticker
- News headlines
- QR code display for WiFi sharing
- Touch input (if display supports)
- Battery voltage monitoring
- Historical weather graphs
- Reminders/notifications

## Dependencies

See `Cargo.toml` for complete dependency list. Key additions:
- `weact-studio-epd`: E-ink display driver
- `embedded-graphics`: Drawing primitives
- `embassy-sync`: Inter-task signaling (DisplayChannel for web→display updates)
- `esp-ota`: OTA updates
- `reqwless`: HTTP client (no_std)
- `serde`, `serde-json-core`: JSON parsing
- `heapless`: Fixed-capacity collections
- `embedded-hal`: Hardware abstraction traits

## Security Considerations

1. **Token Storage**: Tokens stored in NVS (consider encryption)
2. **Web Interface**: No HTTPS (local network only)
3. **OTA Updates**: Consider signature verification
4. **WiFi Credentials**: Stored in NVS (consider encryption)
5. **API Keys**: Never commit to version control
6. **OAuth Secrets**: User provides their own client ID/secret

## Troubleshooting

### Display not updating
- Check SPI connections
- Verify display power
- Check for SPI bus conflicts

### WiFi connection fails
- Verify credentials
- Check 2.4GHz network availability
- Monitor serial output for error codes

### OAuth fails
- Verify client ID/secret
- Check redirect URI matches ESP32 IP
- Ensure correct scopes requested

### OTA update fails
- Verify partition table
- Check available flash space
- Validate firmware image format

## References
- [esp-hal documentation](https://docs.esp-rs.org/esp-hal/)
- [WeAct EPD driver](https://github.com/avsaase/weact-studio-epd)
- [Google Calendar API](https://developers.google.com/calendar/api/v3/reference)
- [Google Tasks API](https://developers.google.com/tasks/reference/rest)
- [OpenWeatherMap API](https://openweathermap.org/current)
- [ESP32 OTA documentation](https://docs.espressif.com/projects/esp-idf/en/latest/esp32/api-reference/system/ota.html)
