# Phase 3: Network & Web Server - Implementation Plan

## Overview

This phase implements WiFi management, HTTP client capabilities, and a web-based configuration interface for the ESP32 E-Ink Dashboard. The web interface will allow users to configure WiFi, Google OAuth, weather settings, schedules, and perform OTA updates.

## Current State Analysis

### What's Already Done
- ✅ Storage layer (ConfigManager) with WiFi, Google, Weather, Schedule, Commute, Layout configs
- ✅ Display system with rendering capabilities
- ✅ Basic ESP32 initialization with Embassy async runtime
- ✅ WiFi controller initialized in main.rs but not configured
- ✅ Cargo.toml has esp-wifi and embassy-net dependencies

### What's Needed
- WiFi connection management with retry logic
- HTTP client wrapper for API calls
- Web server for configuration interface
- Static HTML/CSS pages for user interface
- Request handlers for all configuration endpoints
- Integration with ConfigManager for persistence

## Architecture Overview

```
┌─────────────────────────────────────────────────────────┐
│                    Web Browser (User)                    │
└───────────────┬─────────────────────────────────────────┘
                │ HTTP Requests
                ▼
┌───────────────────────────────────────────────────────────┐
│              ESP32 Web Server (picoserve)                 │
│  ┌─────────────────────────────────────────────────────┐ │
│  │ Routes:                                             │ │
│  │ GET  /          → Main dashboard                   │ │
│  │ GET  /status    → System status JSON               │ │
│  │ POST /wifi      → Save WiFi config                 │ │
│  │ POST /google    → Save Google OAuth config         │ │
│  │ POST /weather   → Save weather config              │ │
│  │ POST /schedule  → Save schedule config             │ │
│  │ POST /commute   → Save commute config              │ │
│  │ POST /layout    → Save layout config               │ │
│  │ POST /refresh   → Trigger manual update            │ │
│  │ POST /reset     → Factory reset                    │ │
│  └─────────────────────────────────────────────────────┘ │
└───────────────┬───────────────────────────────────────────┘
                │
                ▼
┌───────────────────────────────────────────────────────────┐
│              ConfigManager (Storage Layer)                │
│  Persists all configurations to flash storage             │
└───────────────────────────────────────────────────────────┘

┌───────────────────────────────────────────────────────────┐
│                   WiFi Manager                            │
│  - Connection with retry logic                            │
│  - Automatic reconnection                                 │
│  - Network scanning                                       │
│  - DHCP IP assignment                                     │
└───────────────────────────────────────────────────────────┘
```

## Implementation Tasks

### 3.1 WiFi Management (`src/network/wifi.rs`)

**Dependencies to add:**
```toml
# Already in Cargo.toml:
esp-wifi = { version = "0.15.0", features = [...], optional = true }
embassy-net = { version = "0.7.0", features = [...], optional = true }
```

**Implementation Steps:**

1. **Basic WiFi Connection**
   - Uncomment and implement WiFiManager struct
   - Implement `new()` to initialize WiFi controller
   - Implement `connect()` with retry logic (max 5 retries, exponential backoff)
   - Return proper error types

2. **Connection Management**
   - Implement `disconnect()` for clean shutdown
   - Implement `is_connected()` status check
   - Add connection state tracking

3. **Network Scanning** (Optional - can defer)
   - Implement `scan_networks()` to find available networks
   - Return list of SSIDs and signal strengths
   - Useful for web interface to show available networks

4. **Error Handling**
   - Define NetworkError enum (ConnectionFailed, DisconnectionFailed, ScanFailed, Timeout)
   - Add proper error propagation
   - Log errors with defmt

**Testing Strategy:**
- Unit tests: Mock WiFi controller responses
- Manual test: Connect to actual WiFi network
- Manual test: Verify automatic reconnection on disconnect
- Manual test: Test with invalid credentials (should fail gracefully)

**Code Structure:**
```rust
pub struct WiFiManager<'a> {
    controller: WifiController<'a>,
    device: WifiDevice<'a, WifiStaDevice>,
}

impl<'a> WiFiManager<'a> {
    pub async fn new(
        init: &'a EspWifiController<'a>,
        wifi: impl Peripheral<P = esp_hal::peripherals::WIFI> + 'a,
    ) -> Result<Self, NetworkError>;
    
    pub async fn connect(&mut self, config: &WiFiConfig) -> Result<(), NetworkError>;
    pub async fn disconnect(&mut self) -> Result<(), NetworkError>;
    pub fn is_connected(&self) -> bool;
    pub async fn scan_networks(&mut self) -> Result<Vec<AccessPoint, 10>, NetworkError>;
}
```

### 3.2 HTTP Client Wrapper (`src/network/http_client.rs`)

**Dependencies to add:**
```toml
reqwless = { version = "0.12", default-features = false, features = ["embedded-tls"], optional = true }
embedded-tls = { version = "0.17", default-features = false, optional = true }
```

**Implementation Steps:**

1. **Create HTTP Client Struct**
   - Wrap reqwless HTTP client
   - Store reference to embassy-net Stack
   - Create connection pool (1-2 connections max for memory constraints)

2. **Implement GET Method**
   - Build HTTP GET requests with headers
   - Handle chunked responses
   - Parse status codes
   - Support timeout (30s default)

3. **Implement POST Method**
   - Build HTTP POST requests with body
   - Support JSON content-type
   - Handle chunked requests for large bodies
   - Support timeout

4. **Response Handling**
   - Create Response struct with status, headers, body
   - Use heapless::Vec for response body (4KB max)
   - Handle partial reads
   - Implement error handling for network failures

**Testing Strategy:**
- Unit tests: Request building logic
- Integration tests: Mock HTTP server responses
- Manual test: Fetch from real HTTP endpoint

**Code Structure:**
```rust
pub struct HttpClient<'a> {
    stack: &'a Stack<WifiDevice<'a, WifiStaDevice>>,
}

pub struct Response {
    pub status: u16,
    pub body: Vec<u8, 4096>,
}

impl<'a> HttpClient<'a> {
    pub fn new(stack: &'a Stack<WifiDevice<'a, WifiStaDevice>>) -> Self;
    
    pub async fn get(
        &self,
        url: &str,
        headers: &[(&str, &str)]
    ) -> Result<Response, NetworkError>;
    
    pub async fn post(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        body: &[u8]
    ) -> Result<Response, NetworkError>;
}
```

### 3.3 Web Server (`src/web/mod.rs`)

**Dependencies to add:**
```toml
picoserve = { version = "0.12", default-features = false, features = ["embassy"], optional = true }
```

**Implementation Steps:**

1. **Server Setup**
   - Create WebServer struct
   - Initialize picoserve with embassy-net
   - Bind to port 80
   - Create router with all routes

2. **Static Content Handler**
   - Serve HTML pages from embedded strings (use `include_str!()`)
   - Serve CSS stylesheet
   - Set proper Content-Type headers
   - Implement caching headers (optional)

3. **Route Handlers** (see detailed breakdown below)
   - GET / - Main dashboard page
   - GET /status - JSON status endpoint
   - POST endpoints for each config type
   - POST /refresh - Manual update trigger
   - POST /reset - Factory reset

4. **Request Parsing**
   - Parse URL-encoded form data
   - Parse JSON request bodies (for API-style requests)
   - Extract form fields
   - Validate input data

5. **Response Building**
   - HTML responses with proper headers
   - JSON responses for API endpoints
   - Redirect responses after POST
   - Error responses (400, 404, 500)

**Testing Strategy:**
- Unit tests: Route handler logic with mock requests
- Manual test: Access web interface from browser
- Manual test: Submit all forms and verify data persistence
- Manual test: Test with multiple concurrent connections

**Code Structure:**
```rust
pub struct WebServer<'a> {
    config_manager: &'a mut ConfigManager,
    update_trigger: &'a Signal<CriticalSectionRawMutex, bool>,
}

impl<'a> WebServer<'a> {
    pub fn new(
        config_manager: &'a mut ConfigManager,
        update_trigger: &'a Signal<CriticalSectionRawMutex, bool>,
    ) -> Self;
    
    pub async fn run(
        &mut self,
        stack: &'a Stack<WifiDevice<'a, WifiStaDevice>>,
    ) -> Result<(), WebError>;
}

// Route handlers
async fn handle_index() -> Result<HtmlResponse, WebError>;
async fn handle_status(config_manager: &ConfigManager) -> Result<JsonResponse, WebError>;
async fn handle_wifi_post(form: WiFiForm, config_manager: &mut ConfigManager) -> Result<RedirectResponse, WebError>;
// ... more handlers
```

### 3.4 HTML/CSS Interface (`src/web/static/`)

**Files to Create:**

1. **`index.html`** - Main configuration dashboard
   - Form sections for each config type
   - Current status display
   - Navigation between sections
   - Responsive design (works on mobile)

2. **`style.css`** - Stylesheet
   - Clean, minimal design
   - Form styling
   - Button styles
   - Mobile-friendly layout

**Features:**
- All-in-one page with sections (no JavaScript framework needed)
- HTML forms for each configuration type
- POST to corresponding endpoints
- Success/error messages using URL parameters
- Simple, accessible design

**Example Structure:**
```html
<!DOCTYPE html>
<html>
<head>
    <title>ESP32 Dashboard Config</title>
    <link rel="stylesheet" href="/style.css">
</head>
<body>
    <header>
        <h1>ESP32 E-Ink Dashboard</h1>
        <p>Configuration Interface</p>
    </header>
    
    <main>
        <!-- System Status -->
        <section class="status">
            <h2>System Status</h2>
            <div id="status-display">
                <p>WiFi: <span id="wifi-status">Not Connected</span></p>
                <p>Last Update: <span id="last-update">Never</span></p>
                <p>Free Memory: <span id="memory">Unknown</span></p>
            </div>
            <button onclick="location.reload()">Refresh Status</button>
            <form action="/refresh" method="post" style="display: inline;">
                <button type="submit">Trigger Update</button>
            </form>
        </section>

        <!-- WiFi Configuration -->
        <section class="config">
            <h2>WiFi Configuration</h2>
            <form action="/wifi" method="post">
                <label>SSID: <input type="text" name="ssid" required maxlength="32"></label>
                <label>Password: <input type="password" name="password" required maxlength="64"></label>
                <button type="submit">Save WiFi Settings</button>
            </form>
        </section>

        <!-- Google OAuth -->
        <section class="config">
            <h2>Google Calendar & Tasks</h2>
            <form action="/google" method="post">
                <label>Client ID: <input type="text" name="client_id" required maxlength="256"></label>
                <label>Client Secret: <input type="password" name="client_secret" required maxlength="128"></label>
                <button type="submit">Save Google Settings</button>
            </form>
            <p><small>Get credentials from <a href="https://console.cloud.google.com" target="_blank">Google Cloud Console</a></small></p>
        </section>

        <!-- Weather Configuration -->
        <section class="config">
            <h2>Weather</h2>
            <form action="/weather" method="post">
                <label>API Key: <input type="text" name="api_key" required maxlength="64"></label>
                <label>Location: <input type="text" name="location" required maxlength="64" placeholder="City name or lat,lon"></label>
                <label>Units: 
                    <select name="units">
                        <option value="metric">Celsius</option>
                        <option value="imperial">Fahrenheit</option>
                    </select>
                </label>
                <button type="submit">Save Weather Settings</button>
            </form>
            <p><small>Get API key from <a href="https://openweathermap.org/api" target="_blank">OpenWeatherMap</a></small></p>
        </section>

        <!-- Schedule Configuration -->
        <section class="config">
            <h2>Update Schedule</h2>
            <form action="/schedule" method="post">
                <label>Update Interval (minutes): <input type="number" name="interval" min="5" max="1440" value="10"></label>
                
                <fieldset>
                    <legend>Sleep Schedule</legend>
                    <label>Sleep Start: <input type="time" name="sleep_start" value="19:00"></label>
                    <label>Sleep End: <input type="time" name="sleep_end" value="08:00"></label>
                </fieldset>
                
                <fieldset>
                    <legend>Commute Check Time</legend>
                    <label>Check Time: <input type="time" name="commute_time" value="16:30"></label>
                </fieldset>
                
                <button type="submit">Save Schedule</button>
            </form>
        </section>

        <!-- Commute Configuration -->
        <section class="config">
            <h2>Commute</h2>
            <form action="/commute" method="post">
                <label><input type="checkbox" name="enabled" value="1"> Enable Commute Display</label>
                <label>Origin: <input type="text" name="origin" maxlength="128" placeholder="1600 Amphitheatre Parkway, Mountain View"></label>
                <label>Destination: <input type="text" name="destination" maxlength="128" placeholder="Home"></label>
                <button type="submit">Save Commute Settings</button>
            </form>
        </section>

        <!-- Layout Configuration -->
        <section class="config">
            <h2>Display Layout</h2>
            <form action="/layout" method="post">
                <label><input type="checkbox" name="show_calendar" value="1" checked> Show Calendar</label>
                <label><input type="checkbox" name="show_tasks" value="1" checked> Show Tasks</label>
                <label><input type="checkbox" name="show_weather" value="1" checked> Show Weather</label>
                <label><input type="checkbox" name="show_commute" value="1" checked> Show Commute</label>
                <label>Max Calendar Events: <input type="number" name="max_calendar" min="1" max="10" value="5"></label>
                <label>Max Tasks: <input type="number" name="max_tasks" min="1" max="10" value="7"></label>
                <button type="submit">Save Layout Settings</button>
            </form>
        </section>

        <!-- Factory Reset -->
        <section class="danger">
            <h2>Danger Zone</h2>
            <form action="/reset" method="post" onsubmit="return confirm('Are you sure? This will erase all settings.');">
                <button type="submit" class="danger-button">Factory Reset</button>
            </form>
        </section>
    </main>

    <footer>
        <p>ESP32 E-Ink Dashboard v0.1.0</p>
    </footer>
</body>
</html>
```

### 3.5 Request Handlers (`src/web/handlers.rs`)

**Handler Implementation Details:**

1. **GET /** - Main Page
   ```rust
   async fn handle_index() -> &'static str {
       include_str!("static/index.html")
   }
   ```

2. **GET /status** - System Status JSON
   ```rust
   async fn handle_status(
       state: &AppState
   ) -> Result<Json<StatusResponse>, WebError> {
       let wifi_connected = state.wifi_manager.is_connected();
       let memory_free = esp_alloc::HEAP.free();
       
       Ok(Json(StatusResponse {
           wifi_connected,
           memory_free,
           last_update: state.last_update_time,
           uptime_seconds: state.uptime(),
       }))
   }
   ```

3. **POST /wifi** - Save WiFi Config
   ```rust
   async fn handle_wifi_post(
       Form(form): Form<WiFiForm>,
       state: &mut AppState,
   ) -> Result<Redirect, WebError> {
       let config = WiFiConfig::new(&form.ssid, &form.password)
           .map_err(|_| WebError::InvalidInput)?;
       
       state.config_manager.save_wifi(&config)
           .map_err(|_| WebError::StorageError)?;
       
       // Trigger WiFi reconnect
       state.wifi_reconnect_needed = true;
       
       Ok(Redirect::to("/?success=wifi"))
   }
   ```

4. **POST /google** - Save Google Config
   ```rust
   async fn handle_google_post(
       Form(form): Form<GoogleForm>,
       state: &mut AppState,
   ) -> Result<Redirect, WebError> {
       let mut config = state.config_manager.load_google()
           .unwrap_or_default();
       
       config.client_id = String::try_from(form.client_id.as_str())
           .map_err(|_| WebError::InvalidInput)?;
       config.client_secret = String::try_from(form.client_secret.as_str())
           .map_err(|_| WebError::InvalidInput)?;
       
       state.config_manager.save_google(&config)
           .map_err(|_| WebError::StorageError)?;
       
       Ok(Redirect::to("/?success=google"))
   }
   ```

5. **POST /weather** - Save Weather Config
   ```rust
   async fn handle_weather_post(
       Form(form): Form<WeatherForm>,
       state: &mut AppState,
   ) -> Result<Redirect, WebError> {
       let units = if form.units == "imperial" {
           TempUnit::Fahrenheit
       } else {
           TempUnit::Celsius
       };
       
       let config = WeatherConfig {
           api_key: String::try_from(form.api_key.as_str())
               .map_err(|_| WebError::InvalidInput)?,
           location: String::try_from(form.location.as_str())
               .map_err(|_| WebError::InvalidInput)?,
           units,
       };
       
       state.config_manager.save_weather(&config)
           .map_err(|_| WebError::StorageError)?;
       
       Ok(Redirect::to("/?success=weather"))
   }
   ```

6. **POST /schedule** - Save Schedule Config
   ```rust
   async fn handle_schedule_post(
       Form(form): Form<ScheduleForm>,
       state: &mut AppState,
   ) -> Result<Redirect, WebError> {
       // Parse time inputs (HH:MM format)
       let (sleep_sh, sleep_sm) = parse_time(&form.sleep_start)?;
       let (sleep_eh, sleep_em) = parse_time(&form.sleep_end)?;
       let (comm_h, comm_m) = parse_time(&form.commute_time)?;
       
       let config = ScheduleConfig {
           update_interval_minutes: form.interval,
           sleep_start_hour: sleep_sh,
           sleep_start_minute: sleep_sm,
           sleep_end_hour: sleep_eh,
           sleep_end_minute: sleep_em,
           commute_check_hour: comm_h,
           commute_check_minute: comm_m,
       };
       
       state.config_manager.save_schedule(&config)
           .map_err(|_| WebError::StorageError)?;
       
       Ok(Redirect::to("/?success=schedule"))
   }
   ```

7. **POST /commute** - Save Commute Config
   ```rust
   async fn handle_commute_post(
       Form(form): Form<CommuteForm>,
       state: &mut AppState,
   ) -> Result<Redirect, WebError> {
       let config = CommuteConfig {
           enabled: form.enabled.is_some(),
           origin: String::try_from(form.origin.as_str())
               .map_err(|_| WebError::InvalidInput)?,
           destination: String::try_from(form.destination.as_str())
               .map_err(|_| WebError::InvalidInput)?,
       };
       
       state.config_manager.save_commute(&config)
           .map_err(|_| WebError::StorageError)?;
       
       Ok(Redirect::to("/?success=commute"))
   }
   ```

8. **POST /layout** - Save Layout Config
   ```rust
   async fn handle_layout_post(
       Form(form): Form<LayoutForm>,
       state: &mut AppState,
   ) -> Result<Redirect, WebError> {
       let config = LayoutConfig {
           show_calendar: form.show_calendar.is_some(),
           show_tasks: form.show_tasks.is_some(),
           show_weather: form.show_weather.is_some(),
           show_commute: form.show_commute.is_some(),
           max_calendar_events: form.max_calendar,
           max_tasks: form.max_tasks,
       };
       
       state.config_manager.save_layout(&config)
           .map_err(|_| WebError::StorageError)?;
       
       Ok(Redirect::to("/?success=layout"))
   }
   ```

9. **POST /refresh** - Trigger Manual Update
   ```rust
   async fn handle_refresh(
       state: &AppState,
   ) -> Result<Redirect, WebError> {
       state.update_trigger.signal(true);
       Ok(Redirect::to("/?success=refresh"))
   }
   ```

10. **POST /reset** - Factory Reset
    ```rust
    async fn handle_reset(
        state: &mut AppState,
    ) -> Result<Redirect, WebError> {
        state.config_manager.factory_reset()
            .map_err(|_| WebError::StorageError)?;
        
        Ok(Redirect::to("/?success=reset"))
    }
    ```

### 3.6 Main Integration (`src/bin/main.rs`)

**Changes Needed:**

1. **Initialize Network Stack**
   ```rust
   // Create network stack
   let (stack, runner) = embassy_net::new(
       wifi_device,
       embassy_net::Config::dhcpv4(Default::default()),
       make_static!(StackResources::<3>::new()),
       seed,
   );
   
   spawner.spawn(net_task(runner)).unwrap();
   ```

2. **Initialize WiFi Manager**
   ```rust
   let mut wifi_manager = WiFiManager::new(&wifi_init, peripherals.WIFI)
       .await
       .expect("Failed to create WiFi manager");
   
   // Load WiFi config and connect
   if let Ok(wifi_config) = config_manager.load_wifi() {
       match wifi_manager.connect(&wifi_config).await {
           Ok(_) => info!("Connected to WiFi!"),
           Err(e) => info!("Failed to connect: {:?}", e),
       }
   }
   ```

3. **Spawn Web Server Task**
   ```rust
   spawner.spawn(web_server_task(
       stack,
       config_manager,
       update_trigger,
   )).unwrap();
   ```

4. **Create Embassy Tasks**
   ```rust
   #[embassy_executor::task]
   async fn net_task(mut runner: embassy_net::Runner<'static, WifiDevice<'static, WifiStaDevice>>) -> ! {
       runner.run().await
   }
   
   #[embassy_executor::task]
   async fn web_server_task(
       stack: &'static Stack<WifiDevice<'static, WifiStaDevice>>,
       config_manager: &'static mut ConfigManager,
       update_trigger: &'static Signal<CriticalSectionRawMutex, bool>,
   ) {
       // Wait for network to be ready
       stack.wait_config_up().await;
       
       info!("Network is up!");
       info!("IP address: {:?}", stack.config_v4());
       
       let mut web_server = WebServer::new(config_manager, update_trigger);
       web_server.run(stack).await.expect("Web server failed");
   }
   ```

## Testing Strategy

### Unit Tests

**WiFi Manager Tests:**
- [ ] Test connection retry logic with mock controller
- [ ] Test disconnection handling
- [ ] Test network scanning (if implemented)

**HTTP Client Tests:**
- [ ] Test GET request building
- [ ] Test POST request building
- [ ] Test response parsing
- [ ] Test timeout handling

**Web Server Tests:**
- [ ] Test route matching
- [ ] Test form parsing
- [ ] Test JSON response generation
- [ ] Test error handling (400, 404, 500)

### Integration Tests

**Network Flow Tests:**
- [ ] Mock WiFi connection sequence
- [ ] Mock HTTP request/response cycle
- [ ] Mock web server request handling

### Manual Tests

**WiFi Tests:**
- [ ] Connect to real WiFi network
- [ ] Verify DHCP IP assignment
- [ ] Test reconnection after WiFi drop
- [ ] Test with invalid credentials (should fail gracefully)

**Web Interface Tests:**
- [ ] Access web interface from browser
- [ ] Submit WiFi configuration form
- [ ] Submit Google configuration form
- [ ] Submit weather configuration form
- [ ] Submit schedule configuration form
- [ ] Submit commute configuration form
- [ ] Submit layout configuration form
- [ ] Trigger manual refresh
- [ ] Perform factory reset
- [ ] Verify all configs persist across reboot
- [ ] Test with multiple browsers simultaneously
- [ ] Test on mobile device

**End-to-End Tests:**
- [ ] Configure device from scratch via web interface
- [ ] Verify WiFi reconnects automatically
- [ ] Verify configs are saved to flash
- [ ] Reboot and verify configs are loaded
- [ ] Test factory reset clears all configs

## Implementation Order

### Week 1: WiFi & Network Stack

**Day 1-2: WiFi Manager**
- [ ] Implement WiFiManager struct
- [ ] Implement connect() with retry logic
- [ ] Implement disconnect() and is_connected()
- [ ] Test WiFi connection on hardware

**Day 3-4: Network Stack Integration**
- [ ] Set up embassy-net Stack
- [ ] Create network runner task
- [ ] Test DHCP IP assignment
- [ ] Verify network connectivity

**Day 5: HTTP Client (Basic)**
- [ ] Create HttpClient struct
- [ ] Implement basic GET request
- [ ] Test with simple HTTP endpoint
- [ ] Defer POST and advanced features to Phase 4

### Week 2: Web Server

**Day 1-2: Server Setup**
- [ ] Add picoserve dependency
- [ ] Create WebServer struct
- [ ] Set up basic routing
- [ ] Serve static HTML page (hello world)
- [ ] Test from browser

**Day 3-4: HTML/CSS Interface**
- [ ] Create complete index.html with all forms
- [ ] Create style.css for clean UI
- [ ] Embed static files with include_str!()
- [ ] Test UI in browser (static only)

**Day 5: Request Handlers - Part 1**
- [ ] Implement GET / handler
- [ ] Implement GET /status handler
- [ ] Implement POST /wifi handler
- [ ] Implement POST /weather handler
- [ ] Test these endpoints

### Week 3: Completion & Testing

**Day 1-2: Request Handlers - Part 2**
- [ ] Implement POST /google handler
- [ ] Implement POST /schedule handler
- [ ] Implement POST /commute handler
- [ ] Implement POST /layout handler
- [ ] Implement POST /refresh handler
- [ ] Implement POST /reset handler

**Day 3: Integration**
- [ ] Update main.rs with all tasks
- [ ] Wire up ConfigManager to web server
- [ ] Test complete configuration flow
- [ ] Fix any integration issues

**Day 4-5: Testing & Refinement**
- [ ] Run all manual tests
- [ ] Fix bugs found during testing
- [ ] Test persistence across reboots
- [ ] Test error handling
- [ ] Verify memory usage is acceptable
- [ ] Document any limitations

## Success Criteria

### Functional Requirements
- [ ] Web interface accessible at http://[esp32-ip]/
- [ ] All configuration forms functional
- [ ] WiFi reconnects automatically after disconnect
- [ ] Configs saved to NVS via web interface
- [ ] Factory reset clears all configs
- [ ] Status endpoint returns current system state
- [ ] Manual refresh trigger works

### Performance Requirements
- [ ] Web page loads in < 2 seconds
- [ ] Form submissions respond in < 1 second
- [ ] WiFi connection establishes in < 5 seconds
- [ ] Memory usage stays under 40KB for web server

### Quality Requirements
- [ ] No crashes during web interface usage
- [ ] Graceful error handling for invalid inputs
- [ ] Clear error messages in web interface
- [ ] Code follows Rust best practices
- [ ] All public APIs documented

## Memory Considerations

**Static Allocations:**
- Network stack: ~20KB
- HTTP buffers: ~4KB
- Response buffers: ~4KB
- Form data: ~2KB
- **Total: ~30KB**

**Heap Allocations:**
- picoserve state: ~5-10KB
- Active connections: ~2KB per connection
- **Recommended heap size: 64KB** (already configured in main.rs)

**Optimization Strategies:**
- Use `heapless` collections where possible
- Limit concurrent connections to 2
- Use static strings for HTML/CSS (no heap allocation)
- Reuse buffers between requests
- Keep form data structures small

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
- [ ] AP mode for initial setup (captive portal)
- [ ] mDNS support (access via esp32-dashboard.local)
- [ ] Network scanning in web interface
- [ ] Password protection for web interface
- [ ] Multiple WiFi network profiles
- [ ] Network diagnostics page (ping, traceroute)
- [ ] OTA update via web interface (Phase 7)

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

At the end of Phase 3, the following should be complete:

### Code
- [ ] `src/network/wifi.rs` - WiFi manager implementation
- [ ] `src/network/http_client.rs` - HTTP client wrapper
- [ ] `src/network/mod.rs` - Network module exports
- [ ] `src/web/mod.rs` - Web server implementation
- [ ] `src/web/handlers.rs` - Request handlers
- [ ] `src/web/static/index.html` - Web interface
- [ ] `src/web/static/style.css` - Stylesheet
- [ ] `src/bin/main.rs` - Updated with network tasks

### Tests
- [ ] WiFi manager tests
- [ ] HTTP client tests
- [ ] Web server route tests
- [ ] Manual test checklist completed

### Documentation
- [ ] WiFi manager API docs
- [ ] HTTP client API docs
- [ ] Web server API docs
- [ ] User guide for web interface
- [ ] Updated README with web interface instructions

### Verification
- [ ] cargo test passes
- [ ] cargo build succeeds for ESP32
- [ ] Device boots and shows IP address
- [ ] Web interface accessible from browser
- [ ] All forms save data correctly
- [ ] Configs persist across reboot
- [ ] No memory leaks or crashes in 1-hour test
