# Phase 3: Network & Web Server - Implementation Plan

## Status: COMPLETE ✅

**Date Completed**: 2026-02-07

## Overview

This phase implements WiFi management, web configuration interface, AP-mode WiFi provisioning, and a DHCP server for the ESP32 E-Ink Dashboard. The web interface allows users to configure WiFi, Google OAuth, weather settings, schedules, commute, layout, and perform factory reset.

## What Was Implemented

### Phase 3.0: Memory Optimization ✅
- Fixed NVS stack overflow (26.8KB → 572 bytes for reads)
- Reduced task arena 65KB → 32KB
- Stripped unnecessary smoltcp features
- Tuned esp-wifi buffers
- Total savings: ~70KB DRAM

### Phase 3.1: WiFi Management ✅
- STA mode connection with 5-retry exponential backoff
- AP mode ("ESP32-Dashboard", open network, channel 1)
- Network scanning (temporary STA mode, sorted by signal strength)
- Static buffer approach for WiFi credentials (no heap allocation)

### Phase 3.2: Web Server ✅
- Custom TCP-based HTTP server with ServerMode (Setup/Config)
- All 7 POST handlers: wifi, google, weather, schedule, commute, layout, reset
- Setup HTML page with scanned network list (signal bars, lock icons)
- Config HTML page with all forms
- Server-side template injection (`{{NETWORKS}}` placeholder)
- Reboot mechanism via `esp_hal::system::software_reset()`

### Phase 3.3: AP Mode Provisioning ✅
- Boot flow bifurcation: AP if no WiFi config, STA if config exists
- DHCP server for AP mode (hands out 192.168.4.100)
- Complete provisioning flow: AP → scan → select → save → reboot → STA

### Phase 3.4: HTTP Client Wrapper
- Deferred to Phase 4 (OAuth/API integration)
- Mock implementation exists for host testing

## Architecture Overview

```
                         ┌─────────────────┐
                         │   ESP32 Boot    │
                         └────────┬────────┘
                                  │
                           load_wifi()
                         ┌────────┴────────┐
                         │                 │
                    Config found      No config
                         │                 │
                    STA Mode          AP Mode
                         │                 │
              ┌──────────┴──┐    ┌─────────┴──────────┐
              │ DHCP Client │    │ Static IP           │
              │ interfaces  │    │ 192.168.4.1         │
              │ .sta        │    │ interfaces.ap       │
              └──────┬──────┘    │ + DHCP Server       │
                     │           │ (192.168.4.100)     │
                     │           └─────────┬───────────┘
                     │                     │
              ┌──────┴──────┐    ┌─────────┴───────────┐
              │ Web Server  │    │ Web Server           │
              │ Config Mode │    │ Setup Mode           │
              │ (all forms) │    │ (WiFi provisioning)  │
              └──────┬──────┘    └─────────┬───────────┘
                     │                     │
                     │              Save WiFi config
                     │              software_reset()
                     │                     │
                     │              ┌──────┴──────┐
                     │              │ Reboot into │
                     │              │ STA Mode    │
                     └──────────────┴─────────────┘
```

**Config Mode Routes (STA)**:
- `GET /` → Full config page (index.html)
- `POST /config/wifi` → Save WiFi config
- `POST /config/google` → Save Google OAuth config
- `POST /config/weather` → Save weather config
- `POST /config/schedule` → Save schedule config
- `POST /config/commute` → Save commute config
- `POST /config/layout` → Save layout config
- `POST /reset` → Factory reset + reboot

**Setup Mode Routes (AP)**:
- `GET /` → WiFi provisioning page (setup.html with scan results)
- `POST /config/wifi` → Save WiFi config + reboot
- All other paths → Captive portal redirect to `/`

## Implementation Tasks

### 3.1 WiFi Management (`src/network/wifi.rs`) ✅

**Implementation Summary:**

1. **STA Mode Connection** ✅
   - `connect()` with 5-retry exponential backoff (1s → 30s max)
   - Static buffers for SSID/password (avoids heap allocation)
   - `core::mem::forget()` on WiFi config to prevent dropping static-backed Strings

2. **AP Mode** ✅
   - `start_ap()` — open AP "ESP32-Dashboard", channel 1, max 4 connections
   - Same static buffer pattern as STA mode

3. **Network Scanning** ✅
   - `scan_networks()` — temporarily enters STA mode (required by ESP32 WiFi driver)
   - Sets dummy ClientConfiguration, starts, scans with `scan_n(20)`, stops controller
   - Returns `heapless::Vec<ScannedNetwork, 20>` sorted by signal strength
   - Must be called BEFORE `start_ap()` in AP provisioning flow

4. **Connection Management** ✅
   - `disconnect()` for clean shutdown
   - `is_connected()` status check
   - `wait_for_connection()` with 30s timeout

5. **Error Handling** ✅
   - NetworkError enum: ConnectionFailed, DisconnectionFailed, ScanFailed, Timeout, InvalidConfig, OutOfMemory, WifiError
   - defmt logging on all errors

**Code Structure:**
```rust
pub struct WiFiManager<'a> {
    controller: WifiController<'a>,
}

pub struct ScannedNetwork {
    pub ssid: String<32>,
    pub signal_strength: i8,
    pub needs_password: bool,
    pub channel: u8,
}

impl<'a> WiFiManager<'a> {
    pub fn new(controller: WifiController<'a>) -> Self;
    pub async fn connect(&mut self, config: &WiFiConfig) -> Result<(), NetworkError>;
    pub fn start_ap(&mut self) -> Result<(), NetworkError>;
    pub fn scan_networks(&mut self) -> Result<heapless::Vec<ScannedNetwork, 20>, NetworkError>;
    pub async fn disconnect(&mut self) -> Result<(), NetworkError>;
    pub fn is_connected(&self) -> bool;
    pub async fn wait_for_connection(&self) -> Result<(), NetworkError>;
}
```

### 3.2 HTTP Client Wrapper (`src/network/http_client.rs`)

**Status**: Deferred to Phase 4 (OAuth/API integration). Mock implementation exists for host testing.

### 3.3 Web Server (`src/web/mod.rs`) ✅

**Implementation**: Custom TCP-based HTTP server (direct `embassy_net::tcp::TcpSocket`), not picoserve. Smaller footprint, full control over request parsing.

**Key Design Decisions:**
1. **ServerMode enum** — `Setup { scan_results }` vs `Config` controls routing
2. **Single HTML page per mode** — `include_str!()` for zero heap allocation
3. **Template injection** — `{{NETWORKS}}` placeholder in setup.html replaced server-side with scanned network `<li>` elements
4. **URL-encoded form parsing** — custom parser for POST bodies
5. **Reboot after setup** — `esp_hal::system::software_reset()` after saving WiFi config in Setup mode

**Code Structure:**
```rust
pub enum ServerMode {
    Setup { scan_results: heapless::Vec<ScannedNetwork, 20> },
    Config,
}

pub struct WebServer<'a> {
    config_manager: &'a mut ConfigManager,
    mode: ServerMode,
}

impl<'a> WebServer<'a> {
    pub fn new(config_manager: &'a mut ConfigManager, mode: ServerMode) -> Self;
    pub async fn run<const SOCK: usize, const RX: usize, const TX: usize>(
        &mut self, stack: &'static Stack<'static>
    ) -> !;
}
```

**Handlers implemented:**
- `handle_wifi_config` — saves SSID + password to NVS
- `handle_google_config` — saves client_id + client_secret
- `handle_weather_config` — saves api_key, location, units
- `handle_schedule_config` — saves interval, sleep times, commute check time
- `handle_commute_config` — saves enabled (checkbox), origin, destination
- `handle_layout_config` — saves show_calendar/tasks/weather/commute, max counts
- `handle_reset` — factory_reset() + reboot
- `handle_setup_wifi` — saves WiFi config + reboot (Setup mode only)
- `handle_setup_index` — serves setup.html with injected network list

### 3.4 HTML/CSS Interface (`src/web/static/`) ✅

**Files Created:**

1. **`index.html`** ✅ — Main configuration dashboard (Config/STA mode)
   - All 6 config forms (WiFi, Google, Weather, Schedule, Commute, Layout)
   - Factory Reset in danger zone
   - Inline CSS styling
   - Forms POST to `/config/*` endpoints

2. **`setup.html`** ✅ — WiFi provisioning page (Setup/AP mode)
   - Scanned networks as radio buttons with signal strength bars and lock icons
   - `{{NETWORKS}}` placeholder for server-side injection
   - Password field shown/hidden via JavaScript based on network security
   - Hidden `ssid` input populated by JavaScript on network selection
   - POST to `/config/wifi` for saving, POST to `/scan` for rescanning
   - Clean, mobile-friendly design

### 3.5 Request Handlers ✅

All handlers implemented directly in `src/web/mod.rs` (no separate handlers.rs file — kept simple).

**Handlers Implemented:**
1. ✅ `handle_wifi_config` — parses ssid + password, saves WiFiConfig
2. ✅ `handle_google_config` — parses client_id + client_secret, saves GoogleConfig
3. ✅ `handle_weather_config` — parses api_key, location, units, saves WeatherConfig
4. ✅ `handle_schedule_config` — parses interval, sleep/commute times, saves ScheduleConfig
5. ✅ `handle_commute_config` — parses enabled (checkbox), origin, destination, saves CommuteConfig
6. ✅ `handle_layout_config` — parses show_* checkboxes + max counts, saves LayoutConfig
7. ✅ `handle_reset` — calls factory_reset(), sends response, waits 2s, reboots
8. ✅ `handle_setup_wifi` (Setup mode) — saves WiFi config, sends "rebooting" page, waits 2s, reboots
9. ✅ `handle_setup_index` (Setup mode) — serves setup.html with injected scanned network list

**Key Implementation Notes:**
- Checkbox handling: absent = unchecked (false), present with any value = checked (true)
- All handlers return HTML success pages, not redirects (simpler for embedded)
- Setup mode WiFi save triggers `esp_hal::system::software_reset()` after 2s delay
- Factory reset also triggers reboot (device comes back in AP mode)

### 3.6 Main Integration (`src/bin/main.rs`) ✅

**Boot flow bifurcation implemented:**

```rust
match config_manager.load_wifi() {
    Ok(wifi_config) => {
        // STA MODE: connect, DHCP, config web server
        wifi_manager.connect(&wifi_config).await;
        let (stack, runner) = embassy_net::new(interfaces.sta, NetConfig::dhcpv4(...), ...);
        spawner.spawn(net_task(runner));
        spawner.spawn(web_server_task_config(stack, config_manager));
    }
    Err(_) => {
        // AP MODE: scan, start AP, static IP, DHCP server, setup web server
        let scan_results = wifi_manager.scan_networks();
        wifi_manager.start_ap();
        let (stack, runner) = embassy_net::new(interfaces.ap,
            NetConfig::ipv4_static(StaticConfigV4 { address: 192.168.4.1/24, ... }), ...);
        spawner.spawn(net_task(runner));
        spawner.spawn(dhcp_server_task(stack));
        spawner.spawn(web_server_task_setup(stack, config_manager, scan_results));
    }
}
```

**Embassy tasks:**
- `net_task` — runs embassy-net Runner (shared between AP and STA)
- `web_server_task_config` — WebServer in Config mode (STA)
- `web_server_task_setup` — WebServer in Setup mode with scan results (AP)
- `dhcp_server_task` — DHCP server, only spawned in AP mode
- `update_task` — placeholder for future data refresh (Phase 4+)

## Testing Strategy

### Unit Tests (38 total, all passing) ✅

**WiFi Manager Tests:**
- [x] Test NetworkError debug formatting
- [x] Test mock WiFi manager creation and is_connected()

**Web Server Tests:**
- [x] Test setup.html template contains expected markers
- [x] Test ServerMode::Setup construction
- [x] Test ServerMode::Config construction

**Storage Tests:** (from Phase 2, still passing)
- [x] 8 config validation tests
- [x] 5 ConfigManager tests
- [x] Display/layout tests

### Manual Tests ✅

**AP Mode (WiFi Provisioning) Tests:**
- [x] Flash firmware, verify AP mode starts with "ESP32-Dashboard"
- [x] Connect phone to AP, get IP via DHCP (192.168.4.100)
- [x] Navigate to http://192.168.4.1, see setup page with scanned networks
- [x] Select network, enter password, submit
- [x] See "Rebooting..." message, device reboots into STA mode

**STA Mode Tests:**
- [x] After provisioning, device boots into STA mode and connects
- [x] Navigate to http://[device-ip], see full config page
- [x] All POST forms work (verified via serial logs)

**End-to-End Tests:**
- [x] Complete provisioning flow: AP → scan → select → save → reboot → STA
- [x] Factory reset → device reboots into AP mode

## Implementation Order (as executed)

1. ✅ WiFi AP mode + network scanning (`wifi.rs`)
2. ✅ Setup HTML page (`setup.html`)
3. ✅ DHCP server (`dhcp_server.rs`)
4. ✅ Web server ServerMode + all POST handlers (`web/mod.rs`)
5. ✅ Boot flow bifurcation (`main.rs`)
6. ✅ Build, test, debug (scan_n STA-mode fix, UdpMetadata field fix, borrow conflict fix)
7. ✅ Hardware verification — complete provisioning flow working

## Success Criteria

### Functional Requirements
- [x] Web interface accessible at http://192.168.4.1/ (AP mode) and http://[dhcp-ip]/ (STA mode)
- [x] All configuration forms functional (7 POST handlers)
- [ ] WiFi reconnects automatically after disconnect (not yet implemented)
- [x] Configs saved to NVS via web interface
- [x] Factory reset clears all configs and reboots into AP mode
- [ ] Status endpoint returns current system state (deferred)
- [ ] Manual refresh trigger works (deferred to Phase 4+)

### Performance Requirements
- [x] Web page loads in < 2 seconds
- [x] Form submissions respond in < 1 second
- [x] WiFi connection establishes in < 5 seconds (with retry)
- [x] Memory usage acceptable (fits in 32KB task arena)

### Quality Requirements
- [x] No crashes during web interface usage
- [x] Graceful error handling for invalid inputs
- [x] 38 host tests passing
- [x] Code follows Rust best practices (conditional compilation, no_std compatible)

## Memory Considerations

**Current Configuration (after memory optimization, 2026-02-06):**
- Heap: 72KB main DRAM + 64KB dram2_seg = 136KB total
- Task arena: 32KB (reduced from 65KB)
- esp-wifi buffers: STATIC_RX=3, DYNAMIC_RX/TX=6, RX_BA_WIN=3 (configured in `.cargo/config.toml`)
- NVS reads: ~572 bytes stack (find_entry), writes heap-allocate ~26.8KB temporarily via Box

**Static Allocations:**
- Network stack: ~20KB
- HTTP buffers: ~4KB
- Response buffers: ~4KB
- Form data: ~2KB
- **Total: ~30KB**

**Heap Allocations:**
- picoserve state: ~5-10KB
- Active connections: ~2KB per connection
- **Recommended heap size: 72KB main + 64KB dram2** (configured in main.rs)

**Optimization Strategies:**
- Use `heapless` collections where possible
- Limit concurrent connections to 2
- Use static strings for HTML/CSS (no heap allocation)
- Reuse buffers between requests
- Keep form data structures small
- NVS reads use `find_entry()` to avoid 26.8KB stack allocation
- Removed debug test allocations that fragmented heap on boot

## Potential Issues & Mitigations

### Issue 1: picoserve Version Compatibility
**Problem:** picoserve may have breaking changes or incompatibilities with esp-wifi
**Mitigation:** 
- Check picoserve examples for ESP32
- May need to use specific version
- Consider alternative (e.g., edge-http)

### Issue 2: Memory Constraints
**Problem:** Web server + network stack may exceed RAM
**Mitigation:**
- Monitor memory usage with defmt logs
- Reduce buffer sizes if needed
- Limit concurrent connections
- Simplify HTML (avoid large static assets)

### Issue 3: WiFi Stability
**Problem:** WiFi may disconnect unexpectedly
**Mitigation:**
- Implement automatic reconnection
- Add connection monitoring task
- Fallback to AP mode if STA fails (future enhancement)

### Issue 4: HTTPS Not Supported
**Problem:** No TLS support for web interface
**Mitigation:**
- Document that web interface is HTTP only
- Recommend use on trusted networks only
- Consider mDNS for easier access (future enhancement)

## Future Enhancements (Post-Phase 3)

- [ ] HTTPS support for web interface
- [ ] WebSocket for real-time status updates
- [x] ~~AP mode for initial setup (captive portal)~~ — DONE
- [ ] mDNS support (access via esp32-dashboard.local)
- [x] ~~Network scanning in web interface~~ — DONE
- [ ] Password protection for web interface
- [ ] Multiple WiFi network profiles
- [ ] Network diagnostics page (ping, traceroute)
- [ ] OTA update via web interface (Phase 7)
- [ ] Automatic WiFi reconnection on disconnect
- [ ] GET /status JSON endpoint

## Dependencies to Add

Add these to `Cargo.toml`:

```toml
[dependencies]
# Network (already present)
embassy-net = { version = "0.7.0", features = [...], optional = true }
esp-wifi = { version = "0.15.0", features = [...], optional = true }

# HTTP client (for Phase 4, but add now)
reqwless = { version = "0.12", default-features = false, features = ["embedded-tls"], optional = true }
embedded-tls = { version = "0.17", default-features = false, optional = true }

# Web server
picoserve = { version = "0.12", default-features = false, features = ["embassy"], optional = true }

# URL encoding/form parsing
urlencoding = { version = "2.1", default-features = false, optional = true }

# Add to embedded feature list
embedded = [
    # ... existing features ...
    "reqwless",
    "embedded-tls",
    "picoserve",
    "urlencoding",
]
```

## References

- [esp-wifi documentation](https://docs.esp-rs.org/esp-wifi/)
- [embassy-net documentation](https://docs.embassy.dev/embassy-net/)
- [picoserve examples](https://github.com/sammhicks/picoserve/tree/main/examples)
- [reqwless documentation](https://docs.rs/reqwless/)
- [ESP32 WiFi Configuration](https://docs.espressif.com/projects/esp-idf/en/latest/esp32/api-guides/wifi.html)

## Deliverables Checklist

### Code ✅
- [x] `src/network/wifi.rs` — WiFi manager (STA connect, AP mode, scanning)
- [x] `src/network/dhcp_server.rs` — Minimal DHCP server for AP mode
- [x] `src/network/mod.rs` — Network module exports (dhcp_server, ScannedNetwork)
- [x] `src/web/mod.rs` — Web server (ServerMode, all handlers, template injection)
- [x] `src/web/static/index.html` — Full config page
- [x] `src/web/static/setup.html` — WiFi provisioning page
- [x] `src/bin/main.rs` — Boot flow bifurcation (AP vs STA)
- [ ] `src/network/http_client.rs` — Deferred to Phase 4

### Tests ✅
- [x] 38 host tests passing (`cargo test --lib --no-default-features`)
- [x] WiFi manager mock tests
- [x] Web server mode tests
- [x] Manual provisioning flow verified on hardware

### Verification ✅
- [x] `cargo test --lib --no-default-features` passes (38 tests)
- [x] `source ~/export-esp.sh && ./build.sh` succeeds
- [x] Device boots into AP mode (no config) or STA mode (with config)
- [x] Web interface accessible from phone/browser
- [x] WiFi provisioning flow complete (AP → save → reboot → STA)
- [x] All config forms save data correctly
- [x] Factory reset reboots into AP mode

### Lessons Learned
- WiFi scanning requires STA mode — `scan_n()` panics in AP-only mode
- `embassy_net::udp::UdpMetadata` has `endpoint` field (not `remote`); use `IpEndpoint` directly via `From` impl
- Separate rx/tx buffers needed in DHCP server to avoid borrow conflicts
- Must `source ~/export-esp.sh` before building with `./build.sh`
