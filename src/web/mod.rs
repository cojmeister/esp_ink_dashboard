// Web module - Configuration web server
//
// This module provides a simple HTTP server for configuring the ESP32 dashboard
// via a web interface. It serves static HTML and handles configuration form submissions.
// Supports two modes: Setup (AP provisioning) and Config (full configuration).

use crate::network::ScannedNetwork;
use crate::storage::{
    ConfigManager, GoogleConfig, LayoutConfig, ScheduleConfig, TempUnit,
    WeatherConfig, WeatherDisplayMode, WiFiConfig,
};

/// Static HTML content for the configuration page
pub const INDEX_HTML: &str = include_str!("static/index.html");

/// Static HTML content for the WiFi setup page (AP provisioning)
pub const SETUP_HTML: &str = include_str!("static/setup.html");

/// Web server operating mode
pub enum ServerMode {
    /// AP provisioning mode - only serves WiFi setup page
    Setup {
        scan_results: heapless::Vec<ScannedNetwork, 20>,
    },
    /// Full configuration mode - serves all config pages
    Config,
}

#[cfg(feature = "embedded")]
pub mod server {
    use super::*;
    use defmt::{error, info, warn};
    use embassy_net::{tcp::TcpSocket, Stack};
    use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
    use embassy_sync::channel::Channel;
    use embassy_time::Duration;
    use embedded_io_async::Write;
    use heapless::String;

    /// Channel type used to signal display updates from web handlers
    pub type DisplayChannel = Channel<CriticalSectionRawMutex, (), 1>;

    const HTTP_BUFFER_SIZE: usize = 2048;

    pub struct WebServer<'a> {
        config_manager: &'a mut ConfigManager,
        mode: ServerMode,
        display_channel: &'static DisplayChannel,
        stack: &'static Stack<'static>,
    }

    impl<'a> WebServer<'a> {
        pub fn new(
            config_manager: &'a mut ConfigManager,
            mode: ServerMode,
            display_channel: &'static DisplayChannel,
            stack: &'static Stack<'static>,
        ) -> Self {
            info!("WebServer initialized");
            Self {
                config_manager,
                mode,
                display_channel,
                stack,
            }
        }

        /// Run the web server
        pub async fn run<const SOCK: usize, const RX: usize, const TX: usize>(
            &mut self,
            stack: &'static Stack<'static>,
        ) -> ! {
            // Wait for network to be ready
            info!("Waiting for network link up...");
            loop {
                if stack.is_link_up() {
                    break;
                }
                embassy_time::Timer::after(Duration::from_millis(500)).await;
            }
            info!("Network link is up!");

            info!("Waiting for IP configuration...");
            loop {
                if stack.is_config_up() {
                    break;
                }
                embassy_time::Timer::after(Duration::from_millis(500)).await;
            }

            if let Some(config) = stack.config_v4() {
                info!("Network configured!");
                info!("IP Address: {}", config.address);
                info!("Gateway: {:?}", config.gateway);
            }

            // Create socket buffers
            let mut rx_buffer = [0; RX];
            let mut tx_buffer = [0; TX];

            let mut socket = TcpSocket::new(*stack, &mut rx_buffer, &mut tx_buffer);
            socket.set_timeout(Some(Duration::from_secs(10)));

            info!("Web server listening on port 80");

            loop {
                // Listen on port 80
                if let Err(e) = socket.accept(80).await {
                    error!("Accept error: {:?}", e);
                    socket.abort();
                    embassy_time::Timer::after(Duration::from_millis(200)).await;
                    continue;
                }

                info!("Client connected");

                // Handle the request
                if let Err(e) = self.handle_connection(&mut socket).await {
                    error!("Connection error: {:?}", e);
                }

                socket.close();
                embassy_time::Timer::after(Duration::from_millis(100)).await;
                socket.abort();
            }
        }

        async fn handle_connection<'b>(
            &mut self,
            socket: &mut TcpSocket<'b>,
        ) -> Result<(), embassy_net::tcp::Error> {
            let mut buffer = [0u8; HTTP_BUFFER_SIZE];
            let mut total_read = 0;

            // Read until we have full HTTP headers (search raw bytes for \r\n\r\n)
            let mut header_end_pos: Option<usize> = None;
            loop {
                let n = socket.read(&mut buffer[total_read..]).await?;
                if n == 0 {
                    break;
                }
                total_read += n;

                // Search raw bytes for header terminator (works even with binary body data)
                if total_read >= 4 {
                    let search_start = if total_read > n + 3 { total_read - n - 3 } else { 0 };
                    if let Some(pos) = find_bytes(&buffer[search_start..total_read], b"\r\n\r\n") {
                        header_end_pos = Some(search_start + pos);
                        break;
                    }
                }

                if total_read >= buffer.len() {
                    break;
                }
            }

            // Bail early on empty connections
            if total_read == 0 {
                return Ok(());
            }

            // Determine where headers end and body begins
            let header_end = header_end_pos.unwrap_or(total_read);
            let body_start = header_end_pos.map(|p| p + 4).unwrap_or(total_read);

            // Parse only the header portion as UTF-8 (body may be binary)
            let headers_str = core::str::from_utf8(&buffer[..header_end]).unwrap_or("");
            info!("Request: {}", headers_str.lines().next().unwrap_or("(empty)"));

            // Early dispatch for OTA upload (before reading full body into buffer)
            if headers_str.starts_with("POST /ota/upload") {
                if let ServerMode::Config = &self.mode {
                    let content_length = parse_content_length(&buffer[..header_end]).unwrap_or(0);
                    let expected_crc = parse_header_value(headers_str, "x-firmware-crc32")
                        .and_then(|v| u32::from_str_radix(v.trim(), 16).ok());
                    let initial_body = &buffer[body_start..total_read];
                    return self.handle_ota_upload(socket, initial_body, content_length, expected_crc).await;
                }
            }

            // For non-OTA routes: if there's a Content-Length, read the rest of the body into buffer
            if total_read < buffer.len() {
                if let Some(content_length) = parse_content_length(&buffer[..header_end]) {
                    let body_received = total_read - body_start;
                    let body_remaining = content_length.saturating_sub(body_received);
                    let can_read = (buffer.len() - total_read).min(body_remaining);

                    let mut remaining = can_read;
                    while remaining > 0 {
                        let n = socket.read(&mut buffer[total_read..total_read + remaining]).await?;
                        if n == 0 {
                            break;
                        }
                        total_read += n;
                        remaining -= n;
                    }
                }
            }

            let request = core::str::from_utf8(&buffer[..total_read]).unwrap_or("");

            match &self.mode {
                ServerMode::Setup { .. } => {
                    // Setup mode routing
                    if request.starts_with("GET / ")
                        || request.starts_with("GET /generate_204")
                        || request.starts_with("GET /hotspot-detect")
                        || request.starts_with("GET /connecttest.txt")
                        || request.starts_with("GET /success.txt")
                        || request.starts_with("GET /ncsi.txt")
                    {
                        self.handle_setup_index(socket).await?;
                    } else if request.starts_with("POST /config/wifi") {
                        self.handle_setup_wifi(socket, request).await?;
                    } else if request.starts_with("POST /scan") {
                        // Rescan not possible without restarting controller - redirect back
                        self.send_success_response(
                            socket,
                            "Please reboot device to rescan networks.",
                        )
                        .await?;
                    } else {
                        // Redirect everything else to setup page (captive portal behavior)
                        self.handle_redirect(socket).await?;
                    }
                }
                ServerMode::Config => {
                    // Full config mode routing
                    if request.starts_with("GET / ") {
                        self.handle_index(socket).await?;
                    } else if request.starts_with("POST /config/wifi") {
                        self.handle_wifi_config(socket, request).await?;
                    } else if request.starts_with("POST /config/weather_display") {
                        self.handle_weather_display_config(socket, request).await?;
                    } else if request.starts_with("POST /config/weather") {
                        self.handle_weather_config(socket, request).await?;
                    } else if request.starts_with("POST /config/schedule") {
                        self.handle_schedule_config(socket, request).await?;
                    } else if request.starts_with("POST /config/layout") {
                        self.handle_layout_config(socket, request).await?;
                    } else if request.starts_with("POST /oauth/start") {
                        self.handle_oauth_start(socket).await?;
                    } else if request.starts_with("POST /oauth/complete") {
                        self.handle_oauth_complete(socket, request).await?;
                    } else if request.starts_with("GET /test/heap") {
                        self.handle_test_heap(socket).await?;
                    } else if request.starts_with("GET /test/https") {
                        self.handle_test_https(socket).await?;
                    } else if request.starts_with("POST /reset") {
                        self.handle_reset(socket).await?;
                    } else if request.starts_with("POST /refresh") {
                        self.handle_refresh(socket).await?;
                    } else {
                        self.handle_404(socket).await?;
                    }
                }
            }

            Ok(())
        }

        // ---- Setup mode handlers ----

        async fn handle_setup_index(
            &self,
            socket: &mut TcpSocket<'_>,
        ) -> Result<(), embassy_net::tcp::Error> {
            info!("Serving setup page");

            let response = "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n\r\n";
            socket.write_all(response.as_bytes()).await?;

            // Send the HTML in parts, replacing {{NETWORKS}} placeholder
            // Split setup HTML at the placeholder and inject network list
            let html = SETUP_HTML;
            if let Some(before) = html.split("{{NETWORKS}}").next() {
                socket.write_all(before.as_bytes()).await?;

                // Generate network list items from scan results
                if let ServerMode::Setup { scan_results } = &self.mode {
                    for network in scan_results.iter() {
                        // Signal strength indicator
                        let bars = if network.signal_strength > -50 {
                            "&#9608;&#9608;&#9608;&#9608;" // 4 bars
                        } else if network.signal_strength > -60 {
                            "&#9608;&#9608;&#9608;&#9601;" // 3 bars
                        } else if network.signal_strength > -70 {
                            "&#9608;&#9608;&#9601;&#9601;" // 2 bars
                        } else {
                            "&#9608;&#9601;&#9601;&#9601;" // 1 bar
                        };

                        let lock = if network.needs_password {
                            "&#128274;"
                        } else {
                            ""
                        };
                        let secure = if network.needs_password { "1" } else { "0" };

                        // Write each network as a list item
                        let mut item: String<256> = String::new();
                        use core::fmt::Write;
                        let _ = write!(
                            &mut item,
                            "<li><input type=\"radio\" name=\"network\" value=\"{}\" data-secure=\"{}\"><span>{}</span><span class=\"signal\">{} {}</span></li>",
                            network.ssid.as_str(),
                            secure,
                            network.ssid.as_str(),
                            bars,
                            lock,
                        );
                        socket.write_all(item.as_bytes()).await?;
                    }

                    if scan_results.is_empty() {
                        socket
                            .write_all(b"<li>No networks found. Enter your network name below.</li>")
                            .await?;
                    }
                }

                // Send the rest of the HTML after the placeholder
                if let Some(after) = html.split("{{NETWORKS}}").nth(1) {
                    socket.write_all(after.as_bytes()).await?;
                }
            } else {
                // No placeholder found, send as-is
                socket.write_all(html.as_bytes()).await?;
            }

            socket.flush().await?;
            Ok(())
        }

        async fn handle_setup_wifi(
            &mut self,
            socket: &mut TcpSocket<'_>,
            request: &str,
        ) -> Result<(), embassy_net::tcp::Error> {
            info!("Handling setup WiFi config (will reboot)");

            if let Some(body) = request.split("\r\n\r\n").nth(1) {
                let mut ssid: Option<String<32>> = None;
                let mut password: Option<String<64>> = None;

                for pair in body.split('&') {
                    if let Some((key, value)) = pair.split_once('=') {
                        let decoded = urlencoding_decode(value);
                        if key == "ssid" {
                            ssid = String::try_from(decoded.as_str()).ok();
                        } else if key == "password" {
                            password = String::try_from(decoded.as_str()).ok();
                        }
                    }
                }

                if let Some(ssid) = ssid {
                    let password = password.unwrap_or_default();
                    match WiFiConfig::new(ssid.as_str(), password.as_str()) {
                        Ok(config) => match self.config_manager.save_wifi(&config) {
                            Ok(_) => {
                                info!("WiFi config saved: {}", ssid.as_str());

                                // Send reboot page
                                let html = format_no_std!(
                                    "<html><body style='font-family:Arial;text-align:center;padding:50px'>\
                                    <h1>WiFi Configured!</h1>\
                                    <p>Saved network: <b>{}</b></p>\
                                    <p>The device will reboot in 2 seconds.</p>\
                                    <p>Disconnect from ESP32-Dashboard and connect to your WiFi network, then visit the device's new IP address.</p>\
                                    </body></html>",
                                    ssid.as_str()
                                );
                                let response = format_no_std!(
                                    "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                                    html.len(),
                                    html
                                );
                                socket.write_all(response.as_bytes()).await?;
                                socket.flush().await?;

                                // Wait for response to be sent, then reboot
                                embassy_time::Timer::after(Duration::from_secs(2)).await;
                                info!("Rebooting into STA mode...");
                                esp_hal::system::software_reset();
                            }
                            Err(_) => {
                                error!("Failed to save WiFi config");
                                self.send_error_response(socket, "Failed to save configuration")
                                    .await?;
                            }
                        },
                        Err(_) => {
                            error!("Invalid WiFi config");
                            self.send_error_response(socket, "Invalid WiFi configuration")
                                .await?;
                        }
                    }
                } else {
                    self.send_error_response(socket, "Missing SSID").await?;
                }
            } else {
                self.send_error_response(socket, "Invalid request").await?;
            }

            Ok(())
        }

        async fn handle_redirect(
            &self,
            socket: &mut TcpSocket<'_>,
        ) -> Result<(), embassy_net::tcp::Error> {
            let response =
                "HTTP/1.1 302 Found\r\nLocation: http://192.168.4.1/\r\nContent-Length: 0\r\n\r\n";
            socket.write_all(response.as_bytes()).await?;
            socket.flush().await?;
            Ok(())
        }

        // ---- Config mode handlers ----

        async fn handle_index(
            &self,
            socket: &mut TcpSocket<'_>,
        ) -> Result<(), embassy_net::tcp::Error> {
            info!("Serving index page");

            let response = "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n\r\n";
            socket.write_all(response.as_bytes()).await?;
            socket.write_all(INDEX_HTML.as_bytes()).await?;
            socket.flush().await?;

            Ok(())
        }

        async fn handle_wifi_config(
            &mut self,
            socket: &mut TcpSocket<'_>,
            request: &str,
        ) -> Result<(), embassy_net::tcp::Error> {
            info!("Handling WiFi config");

            if let Some(body) = request.split("\r\n\r\n").nth(1) {
                let mut ssid: Option<String<32>> = None;
                let mut password: Option<String<64>> = None;

                for pair in body.split('&') {
                    if let Some((key, value)) = pair.split_once('=') {
                        let decoded = urlencoding_decode(value);
                        if key == "ssid" {
                            ssid = String::try_from(decoded.as_str()).ok();
                        } else if key == "password" {
                            password = String::try_from(decoded.as_str()).ok();
                        }
                    }
                }

                if let (Some(ssid), Some(password)) = (ssid, password) {
                    match WiFiConfig::new(ssid.as_str(), password.as_str()) {
                        Ok(config) => match self.config_manager.save_wifi(&config) {
                            Ok(_) => {
                                info!("WiFi config saved: {}", ssid.as_str());
                                let _ = self.config_manager.mark_setup_complete();
                                self.display_channel.try_send(()).ok();
                                self.send_success_response(
                                    socket,
                                    "WiFi configuration saved! Please reboot to apply.",
                                )
                                .await?;
                            }
                            Err(_) => {
                                error!("Failed to save WiFi config");
                                self.send_error_response(socket, "Failed to save configuration")
                                    .await?;
                            }
                        },
                        Err(_) => {
                            error!("Invalid WiFi config");
                            self.send_error_response(socket, "Invalid WiFi configuration")
                                .await?;
                        }
                    }
                } else {
                    self.send_error_response(socket, "Missing SSID or password")
                        .await?;
                }
            } else {
                self.send_error_response(socket, "Invalid request").await?;
            }

            Ok(())
        }

        async fn handle_weather_config(
            &mut self,
            socket: &mut TcpSocket<'_>,
            request: &str,
        ) -> Result<(), embassy_net::tcp::Error> {
            info!("Handling weather config");

            if let Some(body) = request.split("\r\n\r\n").nth(1) {
                let mut api_key: Option<String<64>> = None;
                let mut lat: Option<String<16>> = None;
                let mut lon: Option<String<16>> = None;
                let mut units = TempUnit::Celsius;

                for pair in body.split('&') {
                    if let Some((key, value)) = pair.split_once('=') {
                        let decoded = urlencoding_decode(value);
                        if key == "api_key" {
                            api_key = String::try_from(decoded.as_str()).ok();
                        } else if key == "lat" {
                            lat = String::try_from(decoded.as_str()).ok();
                        } else if key == "lon" {
                            lon = String::try_from(decoded.as_str()).ok();
                        } else if key == "units" {
                            units = if decoded == "imperial" {
                                TempUnit::Fahrenheit
                            } else {
                                TempUnit::Celsius
                            };
                        }
                    }
                }

                let location: Option<String<64>> = if let (Some(lat), Some(lon)) = (lat, lon) {
                    let mut loc = String::<64>::new();
                    let _ = loc.push_str(lat.as_str());
                    let _ = loc.push(',');
                    let _ = loc.push_str(lon.as_str());
                    Some(loc)
                } else {
                    None
                };

                if let (Some(api_key), Some(location)) = (api_key, location) {
                    // Preserve existing display_mode when saving API settings
                    let existing_mode = self
                        .config_manager
                        .load_weather()
                        .map(|c| c.display_mode)
                        .unwrap_or(WeatherDisplayMode::Sparse);
                    let config = WeatherConfig {
                        api_key,
                        location,
                        units,
                        display_mode: existing_mode,
                    };

                    match self.config_manager.save_weather(&config) {
                        Ok(_) => {
                            info!("Weather config saved");
                            let _ = self.config_manager.mark_setup_complete();
                            self.display_channel.try_send(()).ok();
                            self.send_success_response(socket, "Weather configuration saved!")
                                .await?;
                        }
                        Err(_) => {
                            error!("Failed to save weather config");
                            self.send_error_response(socket, "Failed to save configuration")
                                .await?;
                        }
                    }
                } else {
                    self.send_error_response(socket, "Missing API key or location")
                        .await?;
                }
            } else {
                self.send_error_response(socket, "Invalid request").await?;
            }

            Ok(())
        }

        async fn handle_weather_display_config(
            &mut self,
            socket: &mut TcpSocket<'_>,
            request: &str,
        ) -> Result<(), embassy_net::tcp::Error> {
            info!("Handling weather display config");

            if let Some(body) = request.split("\r\n\r\n").nth(1) {
                let mut display_mode = WeatherDisplayMode::Sparse;

                for pair in body.split('&') {
                    if let Some((key, value)) = pair.split_once('=') {
                        let decoded = urlencoding_decode(value);
                        if key == "display_mode" {
                            display_mode = if decoded == "dense" {
                                WeatherDisplayMode::Dense
                            } else {
                                WeatherDisplayMode::Sparse
                            };
                        }
                    }
                }

                // Load existing weather config and only update display_mode
                match self.config_manager.load_weather() {
                    Ok(mut config) => {
                        config.display_mode = display_mode;
                        match self.config_manager.save_weather(&config) {
                            Ok(_) => {
                                info!("Weather display mode saved");
                                self.display_channel.try_send(()).ok();
                                self.send_success_response(
                                    socket,
                                    "Weather display style saved!",
                                )
                                .await?;
                            }
                            Err(_) => {
                                error!("Failed to save weather display mode");
                                self.send_error_response(
                                    socket,
                                    "Failed to save configuration",
                                )
                                .await?;
                            }
                        }
                    }
                    Err(_) => {
                        self.send_error_response(
                            socket,
                            "Save weather API settings first",
                        )
                        .await?;
                    }
                }
            } else {
                self.send_error_response(socket, "Invalid request").await?;
            }

            Ok(())
        }

        async fn handle_schedule_config(
            &mut self,
            socket: &mut TcpSocket<'_>,
            request: &str,
        ) -> Result<(), embassy_net::tcp::Error> {
            info!("Handling schedule config");

            if let Some(body) = request.split("\r\n\r\n").nth(1) {
                let mut config = ScheduleConfig::default();

                for pair in body.split('&') {
                    if let Some((key, value)) = pair.split_once('=') {
                        let decoded = urlencoding_decode(value);
                        match key {
                            "interval" => {
                                if let Ok(val) = decoded.parse::<u16>() {
                                    config.update_interval_minutes = val;
                                }
                            }
                            "sleep_start" => {
                                if let Some((h, m)) = parse_time(&decoded) {
                                    config.sleep_start_hour = h;
                                    config.sleep_start_minute = m;
                                }
                            }
                            "sleep_end" => {
                                if let Some((h, m)) = parse_time(&decoded) {
                                    config.sleep_end_hour = h;
                                    config.sleep_end_minute = m;
                                }
                            }
                            _ => {}
                        }
                    }
                }

                match self.config_manager.save_schedule(&config) {
                    Ok(_) => {
                        info!("Schedule config saved");
                        let _ = self.config_manager.mark_setup_complete();
                        self.display_channel.try_send(()).ok();
                        self.send_success_response(socket, "Schedule configuration saved!")
                            .await?;
                    }
                    Err(_) => {
                        error!("Failed to save schedule config");
                        self.send_error_response(socket, "Failed to save configuration")
                            .await?;
                    }
                }
            } else {
                self.send_error_response(socket, "Invalid request").await?;
            }

            Ok(())
        }

        async fn handle_layout_config(
            &mut self,
            socket: &mut TcpSocket<'_>,
            request: &str,
        ) -> Result<(), embassy_net::tcp::Error> {
            info!("Handling layout config");

            if let Some(body) = request.split("\r\n\r\n").nth(1) {
                // Checkboxes: absent = unchecked (false)
                let mut show_calendar = false;
                let mut show_tasks = false;
                let mut show_weather = false;
                let mut max_calendar_events: u8 = 5;
                let mut max_tasks: u8 = 7;

                for pair in body.split('&') {
                    if let Some((key, value)) = pair.split_once('=') {
                        let decoded = urlencoding_decode(value);
                        match key {
                            "show_calendar" => {
                                show_calendar = decoded == "1" || decoded == "on";
                            }
                            "show_tasks" => {
                                show_tasks = decoded == "1" || decoded == "on";
                            }
                            "show_weather" => {
                                show_weather = decoded == "1" || decoded == "on";
                            }
                            "max_calendar" => {
                                if let Ok(val) = decoded.parse::<u8>() {
                                    max_calendar_events = val;
                                }
                            }
                            "max_tasks" => {
                                if let Ok(val) = decoded.parse::<u8>() {
                                    max_tasks = val;
                                }
                            }
                            _ => {}
                        }
                    }
                }

                let config = LayoutConfig {
                    show_calendar,
                    show_tasks,
                    show_weather,
                    max_calendar_events,
                    max_tasks,
                };

                match self.config_manager.save_layout(&config) {
                    Ok(_) => {
                        info!("Layout config saved");
                        let _ = self.config_manager.mark_setup_complete();
                        self.display_channel.try_send(()).ok();
                        self.send_success_response(socket, "Layout configuration saved!")
                            .await?;
                    }
                    Err(_) => {
                        error!("Failed to save layout config");
                        self.send_error_response(socket, "Failed to save configuration")
                            .await?;
                    }
                }
            } else {
                self.send_error_response(socket, "Invalid request").await?;
            }

            Ok(())
        }

        // ---- OAuth handlers ----

        async fn handle_oauth_start(
            &mut self,
            socket: &mut TcpSocket<'_>,
        ) -> Result<(), embassy_net::tcp::Error> {
            info!("OAuth: generating auth URL");

            // Build the authorization URL — no network call needed
            let auth_url = crate::services::oauth::build_auth_url(
                crate::services::oauth::GOOGLE_CLIENT_ID,
            );

            let mut json: String<1024> = String::new();
            use core::fmt::Write;
            let _ = write!(
                &mut json,
                r#"{{"auth_url":"{}"}}"#,
                auth_url.as_str()
            );
            self.send_json_response(socket, 200, json.as_str()).await?;

            Ok(())
        }

        async fn handle_oauth_complete(
            &mut self,
            socket: &mut TcpSocket<'_>,
            request: &str,
        ) -> Result<(), embassy_net::tcp::Error> {
            info!("OAuth: exchanging authorization code for tokens");

            // Parse the authorization code from the POST body (code=...)
            let code = if let Some(body) = request.split("\r\n\r\n").nth(1) {
                let mut found_code: Option<String<256>> = None;
                for pair in body.split('&') {
                    if let Some((key, value)) = pair.split_once('=') {
                        if key == "code" {
                            let decoded = urlencoding_decode(value.trim());
                            found_code = Some(decoded);
                        }
                    }
                }
                match found_code {
                    Some(c) if !c.is_empty() => c,
                    _ => {
                        return self
                            .send_json_response(
                                socket,
                                400,
                                r#"{"error":"Missing authorization code"}"#,
                            )
                            .await;
                    }
                }
            } else {
                return self
                    .send_json_response(
                        socket,
                        400,
                        r#"{"error":"Invalid request body"}"#,
                    )
                    .await;
            };

            // Build token exchange request
            let body = crate::services::oauth::build_token_exchange_body(
                crate::services::oauth::GOOGLE_CLIENT_ID,
                crate::services::oauth::GOOGLE_CLIENT_SECRET,
                code.as_str(),
            );

            // Make HTTPS POST to Google's token endpoint
            let mut http_client = crate::network::HttpClient::new(self.stack);
            let result = http_client
                .post(
                    crate::services::oauth::TOKEN_URL,
                    &[("Content-Type", "application/x-www-form-urlencoded")],
                    body.as_bytes(),
                )
                .await;

            match result {
                Ok(resp) => {
                    let body_str = resp.body_as_str().unwrap_or("{}");
                    info!("Token response status: {}", resp.status);
                    match crate::services::oauth::parse_token_response(body_str) {
                        Ok(crate::services::oauth::TokenResult::Success {
                            access_token,
                            refresh_token,
                            expires_in,
                        }) => {
                            info!("OAuth: tokens received!");

                            // Save tokens to Google config (use compile-time credentials)
                            let mut config = GoogleConfig::new(
                                crate::services::oauth::GOOGLE_CLIENT_ID,
                                crate::services::oauth::GOOGLE_CLIENT_SECRET,
                            )
                            .unwrap();
                            if config
                                .set_tokens(
                                    access_token.as_str(),
                                    Some(refresh_token.as_str()),
                                    expires_in,
                                    0, // TODO: use real time
                                )
                                .is_ok()
                            {
                                match self.config_manager.save_google(&config) {
                                    Ok(_) => {
                                        info!("OAuth tokens saved to NVS");
                                        let _ = self.config_manager.mark_setup_complete();
                                        self.display_channel.try_send(()).ok();
                                        self.send_json_response(
                                            socket,
                                            200,
                                            r#"{"status":"success","message":"Authorized!"}"#,
                                        )
                                        .await?;
                                    }
                                    Err(_) => {
                                        self.send_json_response(
                                            socket,
                                            500,
                                            r#"{"error":"Failed to save tokens"}"#,
                                        )
                                        .await?;
                                    }
                                }
                            }
                        }
                        Ok(crate::services::oauth::TokenResult::AccessDenied) => {
                            self.send_json_response(
                                socket,
                                200,
                                r#"{"error":"Access was denied"}"#,
                            )
                            .await?;
                        }
                        Ok(crate::services::oauth::TokenResult::Error) | Err(_) => {
                            error!("Token exchange error: {}", body_str);
                            self.send_json_response(
                                socket,
                                500,
                                r#"{"error":"Failed to exchange code for tokens"}"#,
                            )
                            .await?;
                        }
                    }
                }
                Err(e) => {
                    error!("OAuth token request failed: {:?}", e);
                    self.send_json_response(
                        socket,
                        500,
                        r#"{"error":"HTTPS request failed"}"#,
                    )
                    .await?;
                }
            }

            Ok(())
        }

        // ---- OTA handler ----

        async fn handle_ota_upload(
            &mut self,
            socket: &mut TcpSocket<'_>,
            initial_body: &[u8],
            content_length: usize,
            expected_crc: Option<u32>,
        ) -> Result<(), embassy_net::tcp::Error> {
            use crate::ota::{self, MAX_APP_SIZE, SECTOR_SIZE};

            info!("OTA: upload started, content_length={}", content_length);

            // Validate size
            if content_length == 0 || content_length > MAX_APP_SIZE as usize {
                let msg = "HTTP/1.1 400 Bad Request\r\nContent-Type: text/plain\r\nContent-Length: 22\r\n\r\nInvalid firmware size.";
                socket.write_all(msg.as_bytes()).await?;
                socket.flush().await?;
                return Ok(());
            }

            // Increase timeout for large uploads
            socket.set_timeout(Some(Duration::from_secs(120)));

            // Determine target partition
            let (entry0, entry1) = ota::flash_ops::read_otadata();
            let (active, max_seq) = ota::flash_ops::active_slot(&entry0, &entry1);
            let target_offset = ota::flash_ops::inactive_partition_offset(active);
            info!(
                "OTA: active slot={}, writing to offset=0x{:X}, next_seq={}",
                active,
                target_offset,
                max_seq + 1
            );

            // Erase the target partition
            info!("OTA: erasing partition...");
            let erase_size = ((content_length as u32 + SECTOR_SIZE - 1) / SECTOR_SIZE) * SECTOR_SIZE;
            ota::flash_ops::erase_partition(target_offset, erase_size);
            info!("OTA: erase complete");

            // Write initial body bytes that were already buffered
            let mut total_written: u32 = 0;
            let mut running_crc: u32 = 0xFFFFFFFF;

            if !initial_body.is_empty() {
                ota::flash_ops::write_chunk(target_offset + total_written, initial_body);
                // Update running CRC
                for &byte in initial_body {
                    running_crc ^= byte as u32;
                    for _ in 0..8 {
                        if running_crc & 1 != 0 {
                            running_crc = (running_crc >> 1) ^ 0xEDB88320;
                        } else {
                            running_crc >>= 1;
                        }
                    }
                }
                total_written += initial_body.len() as u32;
            }

            // Stream remaining data from socket in 4KB chunks
            let mut chunk_buf = [0u8; 4096];
            while (total_written as usize) < content_length {
                let remaining = content_length - total_written as usize;
                let to_read = remaining.min(chunk_buf.len());
                let mut chunk_filled = 0;

                while chunk_filled < to_read {
                    let n = socket.read(&mut chunk_buf[chunk_filled..to_read]).await?;
                    if n == 0 {
                        error!("OTA: connection closed early at {} of {} bytes", total_written as usize + chunk_filled, content_length);
                        let msg = "HTTP/1.1 500 Internal Server Error\r\nContent-Type: text/plain\r\nContent-Length: 23\r\n\r\nUpload incomplete error";
                        socket.write_all(msg.as_bytes()).await?;
                        socket.flush().await?;
                        return Ok(());
                    }
                    chunk_filled += n;
                }

                // Write chunk to flash
                ota::flash_ops::write_chunk(target_offset + total_written, &chunk_buf[..chunk_filled]);

                // Update running CRC
                for &byte in &chunk_buf[..chunk_filled] {
                    running_crc ^= byte as u32;
                    for _ in 0..8 {
                        if running_crc & 1 != 0 {
                            running_crc = (running_crc >> 1) ^ 0xEDB88320;
                        } else {
                            running_crc >>= 1;
                        }
                    }
                }

                total_written += chunk_filled as u32;

                if total_written % (64 * 1024) < SECTOR_SIZE {
                    info!("OTA: written {}KB / {}KB", total_written / 1024, content_length / 1024);
                }
            }

            let final_crc = running_crc ^ 0xFFFFFFFF;
            info!("OTA: write complete, {} bytes, CRC32=0x{:08X}", total_written, final_crc);

            // Verify CRC if client sent one
            if let Some(expected) = expected_crc {
                if final_crc != expected {
                    error!("OTA: CRC mismatch! expected=0x{:08X} got=0x{:08X}", expected, final_crc);
                    let msg = "HTTP/1.1 400 Bad Request\r\nContent-Type: text/plain\r\nContent-Length: 32\r\n\r\nCRC32 mismatch, OTA aborted.    ";
                    socket.write_all(msg.as_bytes()).await?;
                    socket.flush().await?;
                    return Ok(());
                }
                info!("OTA: CRC32 verified OK");
            }

            // Update otadata to boot from new partition
            let new_seq = max_seq + 1;
            let entry_index = if new_seq % 2 == 1 { 0u8 } else { 1u8 };
            ota::flash_ops::write_otadata_entry(entry_index, new_seq);
            info!("OTA: otadata updated, entry={}, seq={}", entry_index, new_seq);

            // Send success response
            let html = "<html><body style='font-family:Arial;text-align:center;padding:50px'>\
                <h1>OTA Update Complete!</h1>\
                <p>Firmware written successfully. Rebooting...</p>\
                </body></html>";
            let response = format_no_std!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                html.len(),
                html
            );
            socket.write_all(response.as_bytes()).await?;
            socket.flush().await?;

            // Reboot
            embassy_time::Timer::after(Duration::from_secs(1)).await;
            info!("OTA: rebooting...");
            esp_hal::system::software_reset();
        }

        // ---- Diagnostic test handlers ----

        async fn handle_test_heap(
            &self,
            socket: &mut TcpSocket<'_>,
        ) -> Result<(), embassy_net::tcp::Error> {
            info!("Test: heap stats");
            let used = esp_alloc::HEAP.used();
            let free = esp_alloc::HEAP.free();
            let internal_free =
                esp_alloc::HEAP.free_caps(esp_alloc::MemoryCapability::Internal.into());

            let mut json: String<256> = String::new();
            use core::fmt::Write;
            let _ = write!(
                &mut json,
                r#"{{"used":{},"free":{},"internal_free":{}}}"#,
                used, free, internal_free
            );
            self.send_json_response(socket, 200, json.as_str()).await
        }

        async fn handle_test_https(
            &mut self,
            socket: &mut TcpSocket<'_>,
        ) -> Result<(), embassy_net::tcp::Error> {
            info!("Test: HTTPS GET to httpbin.org");

            let mut http_client = crate::network::HttpClient::new(self.stack);
            let result = http_client
                .get("https://httpbin.org/get", &[])
                .await;

            match result {
                Ok(resp) => {
                    let mut json: String<512> = String::new();
                    use core::fmt::Write;
                    let _ = write!(
                        &mut json,
                        r#"{{"status":{},"body_len":{},"ok":true}}"#,
                        resp.status,
                        resp.body.len()
                    );
                    self.send_json_response(socket, 200, json.as_str()).await
                }
                Err(e) => {
                    error!("HTTPS test failed: {:?}", e);
                    self.send_json_response(
                        socket,
                        500,
                        r#"{"ok":false,"error":"HTTPS request failed - check serial log"}"#,
                    )
                    .await
                }
            }
        }

        // ---- System handlers ----

        async fn handle_reset(
            &mut self,
            socket: &mut TcpSocket<'_>,
        ) -> Result<(), embassy_net::tcp::Error> {
            warn!("Factory reset requested!");

            match self.config_manager.factory_reset() {
                Ok(_) => {
                    let html =
                        "<html><body style='font-family:Arial;text-align:center;padding:50px'>\
                        <h1>Factory Reset Complete</h1>\
                        <p>All configuration has been erased.</p>\
                        <p>The device will reboot in 2 seconds into AP setup mode.</p>\
                        </body></html>";
                    let response = format_no_std!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        html.len(),
                        html
                    );
                    socket.write_all(response.as_bytes()).await?;
                    socket.flush().await?;

                    embassy_time::Timer::after(Duration::from_secs(2)).await;
                    info!("Rebooting after factory reset...");
                    esp_hal::system::software_reset();
                }
                Err(_) => {
                    error!("Factory reset failed");
                    self.send_error_response(socket, "Factory reset failed")
                        .await?;
                }
            }

            Ok(())
        }

        async fn handle_refresh(
            &self,
            socket: &mut TcpSocket<'_>,
        ) -> Result<(), embassy_net::tcp::Error> {
            info!("Manual refresh triggered");
            self.send_success_response(socket, "Manual refresh triggered!")
                .await
        }

        async fn handle_404(
            &self,
            socket: &mut TcpSocket<'_>,
        ) -> Result<(), embassy_net::tcp::Error> {
            let response = "HTTP/1.1 404 Not Found\r\nContent-Type: text/html\r\n\r\n<html><body><h1>404 Not Found</h1></body></html>";
            socket.write_all(response.as_bytes()).await?;
            socket.flush().await?;
            Ok(())
        }

        async fn send_success_response(
            &self,
            socket: &mut TcpSocket<'_>,
            message: &str,
        ) -> Result<(), embassy_net::tcp::Error> {
            let html = format_no_std!(
                "<html><body><h1>Success</h1><p>{}</p><a href='/'>Back to configuration</a></body></html>",
                message
            );
            let response = format_no_std!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\n\r\n{}",
                html.len(),
                html
            );
            socket.write_all(response.as_bytes()).await?;
            socket.flush().await?;
            Ok(())
        }

        async fn send_error_response(
            &self,
            socket: &mut TcpSocket<'_>,
            message: &str,
        ) -> Result<(), embassy_net::tcp::Error> {
            let html = format_no_std!(
                "<html><body><h1>Error</h1><p>{}</p><a href='/'>Back to configuration</a></body></html>",
                message
            );
            let response = format_no_std!(
                "HTTP/1.1 400 Bad Request\r\nContent-Type: text/html\r\nContent-Length: {}\r\n\r\n{}",
                html.len(),
                html
            );
            socket.write_all(response.as_bytes()).await?;
            socket.flush().await?;
            Ok(())
        }

        async fn send_json_response(
            &self,
            socket: &mut TcpSocket<'_>,
            status_code: u16,
            json: &str,
        ) -> Result<(), embassy_net::tcp::Error> {
            let status_text = match status_code {
                200 => "OK",
                400 => "Bad Request",
                502 => "Bad Gateway",
                _ => "Internal Server Error",
            };
            let response = format_no_std!(
                "HTTP/1.1 {} {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: *\r\n\r\n{}",
                status_code,
                status_text,
                json.len(),
                json
            );
            socket.write_all(response.as_bytes()).await?;
            socket.flush().await?;
            Ok(())
        }
    }

    // Find a byte pattern in a haystack (for locating \r\n\r\n in raw bytes)
    fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
        haystack.windows(needle.len()).position(|w| w == needle)
    }

    // Parse Content-Length header value from raw HTTP request bytes
    fn parse_content_length(buf: &[u8]) -> Option<usize> {
        let request = core::str::from_utf8(buf).ok()?;
        for line in request.lines() {
            if line.len() > 16 && line[..16].eq_ignore_ascii_case("content-length: ") {
                return line[16..].trim().parse().ok();
            }
        }
        None
    }

    // Parse arbitrary header value by name (case-insensitive)
    fn parse_header_value<'a>(request: &'a str, header_name: &str) -> Option<&'a str> {
        let prefix_len = header_name.len() + 2; // "name: "
        for line in request.lines() {
            if line.len() > prefix_len
                && line[..header_name.len()].eq_ignore_ascii_case(header_name)
                && line.as_bytes()[header_name.len()] == b':'
            {
                return Some(line[header_name.len() + 1..].trim());
            }
        }
        None
    }

    // Helper function to decode URL-encoded strings
    fn urlencoding_decode(s: &str) -> String<256> {
        let mut result = String::new();
        let mut chars = s.chars();

        while let Some(c) = chars.next() {
            match c {
                '%' => {
                    // Try to decode hex
                    let hex: String<2> = chars.by_ref().take(2).collect();
                    if hex.len() == 2 {
                        if let Ok(byte) = u8::from_str_radix(&hex, 16) {
                            let _ = result.push(byte as char);
                            continue;
                        }
                    }
                    let _ = result.push('%');
                }
                '+' => {
                    let _ = result.push(' ');
                }
                _ => {
                    let _ = result.push(c);
                }
            }
        }

        result
    }

    // Helper function to parse time in HH:MM format
    fn parse_time(s: &str) -> Option<(u8, u8)> {
        let parts: heapless::Vec<&str, 2> = s.split(':').collect();
        if parts.len() == 2 {
            let hour = parts[0].parse::<u8>().ok()?;
            let minute = parts[1].parse::<u8>().ok()?;
            if hour < 24 && minute < 60 {
                return Some((hour, minute));
            }
        }
        None
    }

    // Simple format macro for no_std
    macro_rules! format_no_std {
        ($fmt:expr) => {{
            heapless::String::<512>::from($fmt)
        }};
        ($fmt:expr, $($arg:expr),*) => {{
            use core::fmt::Write;
            let mut s = heapless::String::<512>::new();
            let _ = write!(&mut s, $fmt, $($arg),*);
            s
        }};
    }

    pub(crate) use format_no_std;
}

#[cfg(not(feature = "embedded"))]
pub mod server {
    use super::*;

    pub struct WebServer<'a> {
        _config_manager: &'a mut ConfigManager,
        _mode: ServerMode,
    }

    impl<'a> WebServer<'a> {
        pub fn new(config_manager: &'a mut ConfigManager, mode: ServerMode) -> Self {
            Self {
                _config_manager: config_manager,
                _mode: mode,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_index_html_exists() {
        assert!(!INDEX_HTML.is_empty());
        assert!(INDEX_HTML.contains("ESP32 E-Ink Dashboard"));
    }

    #[test]
    fn test_setup_html_exists() {
        assert!(!SETUP_HTML.is_empty());
        assert!(SETUP_HTML.contains("ESP32 Dashboard Setup"));
        assert!(SETUP_HTML.contains("{{NETWORKS}}"));
    }

    #[test]
    fn test_server_mode_setup() {
        let mode = ServerMode::Setup {
            scan_results: heapless::Vec::new(),
        };
        matches!(mode, ServerMode::Setup { .. });
    }

    #[test]
    fn test_server_mode_config() {
        let mode = ServerMode::Config;
        matches!(mode, ServerMode::Config);
    }
}
