# ESP32 E-Ink Dashboard

A personal dashboard for ESP32 with WeAct Studio 4.2" e-ink display, showing calendar events, tasks, weather, and commute information.

## Features

- Google Calendar integration
- Google Tasks integration
- Weather display (OpenWeatherMap)
- Commute time (Google Maps, optional)
- Web-based configuration interface
- OTA firmware updates
- Deep sleep power management
- User-configurable update schedule

## Hardware Requirements

- ESP32 (vanilla, not S2/S3/C3)
- WeAct Studio 4.2" e-ink display
- USB cable for initial programming
- Optional: Battery for portable operation

## Software Requirements

### Development Tools

1. **Rust Toolchain**:
   ```bash
   curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
   ```

2. **ESP Rust Toolchain** (espup):
   ```bash
   cargo install espup
   espup install --targets esp32
   ```

3. **Flashing Tool** (espflash):
   ```bash
   cargo install espflash
   ```

4. **Monitor Tool** (optional):
   ```bash
   cargo install espmonitor
   ```

### Environment Setup

After installing espup, source the ESP environment:

```bash
source ~/export-esp.sh
```

Add this to your shell profile (`.bashrc`, `.zshrc`, etc.) to automatically load it:

```bash
echo 'source ~/export-esp.sh' >> ~/.zshrc  # or ~/.bashrc
```

## Building

### Standard Build

```bash
cargo build
```

### Release Build

```bash
cargo build --release
```

## Flashing

### Flash and Monitor (Development)

The project is configured to automatically flash and monitor when you run:

```bash
cargo run
```

Or for release builds:

```bash
cargo run --release
```

### Manual Flash

```bash
espflash flash --partition-table partitions.csv target/xtensa-esp32-none-elf/release/esp_ink_dashboard
```

### Monitor Only

```bash
espmonitor /dev/ttyUSB0  # or /dev/tty.usbserial-* on macOS
```

## Initial Setup

1. Flash the firmware to your ESP32
2. The device will create a WiFi access point named "ESP32-Dashboard" (first boot only, if no WiFi configured)
3. Connect to the access point and navigate to `http://192.168.4.1`
4. Configure your WiFi credentials
5. Device will restart and connect to your network
6. Find the device's IP address in your router or via serial monitor
7. Navigate to `http://[device-ip]` to complete configuration:
   - Google OAuth setup
   - Weather API key
   - Update schedule
   - Sleep schedule

## Configuration

### Google API Setup

1. Go to [Google Cloud Console](https://console.cloud.google.com/)
2. Create a new project
3. Enable Google Calendar API and Google Tasks API
4. Create OAuth 2.0 credentials (Web application)
5. Add your ESP32's IP as an authorized redirect URI: `http://[device-ip]/google/callback`
6. Copy the Client ID and Client Secret
7. Enter them in the web interface

### OpenWeather API

1. Sign up at [OpenWeatherMap](https://openweathermap.org/api)
2. Get your free API key
3. Enter it in the web interface

### Google Maps API (Optional)

If you want commute time:
1. Enable Google Maps Distance Matrix API in Google Cloud Console
2. Create an API key
3. Enter it in the web interface

## OTA Updates

### Creating OTA Firmware

```bash
# Build release firmware
cargo build --release

# Create OTA-compatible firmware image
espflash save-image \
    --chip esp32 \
    --merge \
    --partition-table partitions.csv \
    target/xtensa-esp32-none-elf/release/esp_ink_dashboard \
    firmware.bin
```

### Uploading OTA Firmware

1. Navigate to `http://[device-ip]/ota`
2. Select `firmware.bin`
3. Click "Upload Firmware"
4. Wait for upload to complete
5. Device will automatically reboot with new firmware

## Project Structure

```
src/
├── bin/main.rs          # Application entry point
├── display/             # E-ink display driver
├── network/             # WiFi and HTTP client
├── web/                 # Web server for configuration
├── storage/             # NVS storage for settings
├── services/            # API integrations
├── layout/              # Dashboard layout engine
├── power/               # Power management
└── ota/                 # OTA update handler
```

## Development

### Running Tests

```bash
cargo test
```

### Code Formatting

```bash
cargo fmt
```

### Linting

```bash
cargo clippy
```

### Documentation

Generate and view documentation:

```bash
cargo doc --open
```

## Troubleshooting

### Build Errors

**Error**: `linker 'xtensa-esp32-elf-gcc' not found`

**Solution**: Make sure you've sourced the ESP environment:
```bash
source ~/export-esp.sh
```

**Error**: Toolchain not found

**Solution**: Reinstall ESP toolchain:
```bash
espup install --targets esp32
```

### Flashing Issues

**Error**: Permission denied on `/dev/ttyUSB0`

**Solution** (Linux):
```bash
sudo usermod -a -G dialout $USER
# Log out and log back in
```

**Error**: Device not found

**Solution**: Check USB cable and driver installation. On macOS, you may need CP210x or CH340 drivers.

### WiFi Issues

- Ensure you're using a 2.4GHz network (5GHz not supported)
- Check SSID and password are correct
- Verify WPA2 security (WPA3 may not work on all ESP32)

### Display Issues

- Check SPI connections: MOSI, CLK, CS, DC, RST, BUSY
- Verify 3.3V power supply
- Ensure display is properly seated
- Check for bent pins

## Power Consumption

- **Active (WiFi + Update)**: ~200mA for 30 seconds
- **Deep Sleep**: <10μA
- **Estimated Battery Life**: 20+ days on 2000mAh battery (with default schedule)

## License

See LICENSE file for details.

## Contributing

See IMPLEMENTATION_PLAN.md for development roadmap.

## Support

For issues and questions, please check:
- Serial monitor output for error messages
- Troubleshooting section above
- Implementation plan for architecture details
