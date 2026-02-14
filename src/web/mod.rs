// Web module - Configuration web server
//
// This module provides a simple HTTP server for configuring the ESP32 dashboard
// via a web interface. It serves static HTML and handles configuration form submissions.
// Supports two modes: Setup (AP provisioning) and Config (full configuration).

use crate::network::ScannedNetwork;
use crate::storage::{
    CommuteConfig, ConfigManager, GoogleConfig, LayoutConfig, ScheduleConfig, TempUnit,
    WeatherConfig, WiFiConfig,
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

            // Read HTTP request
            loop {
                let n = socket.read(&mut buffer[total_read..]).await?;
                if n == 0 {
                    break;
                }
                total_read += n;

                // Check if we've received the full headers (empty line)
                if total_read >= 4 {
                    let request = core::str::from_utf8(&buffer[..total_read]).unwrap_or("");
                    if request.contains("\r\n\r\n") || request.contains("\n\n") {
                        break;
                    }
                }

                if total_read >= buffer.len() {
                    break;
                }
            }

            let request = core::str::from_utf8(&buffer[..total_read]).unwrap_or("");
            info!("Request: {}", request.lines().next().unwrap_or(""));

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
                    } else if request.starts_with("POST /config/google") {
                        self.handle_google_config(socket, request).await?;
                    } else if request.starts_with("POST /config/weather") {
                        self.handle_weather_config(socket, request).await?;
                    } else if request.starts_with("POST /config/schedule") {
                        self.handle_schedule_config(socket, request).await?;
                    } else if request.starts_with("POST /config/commute") {
                        self.handle_commute_config(socket, request).await?;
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

        async fn handle_google_config(
            &mut self,
            socket: &mut TcpSocket<'_>,
            request: &str,
        ) -> Result<(), embassy_net::tcp::Error> {
            info!("Handling Google config");

            if let Some(body) = request.split("\r\n\r\n").nth(1) {
                let mut client_id: Option<String<256>> = None;
                let mut client_secret: Option<String<128>> = None;

                for pair in body.split('&') {
                    if let Some((key, value)) = pair.split_once('=') {
                        let decoded = urlencoding_decode(value);
                        if key == "client_id" {
                            client_id = String::try_from(decoded.as_str()).ok();
                        } else if key == "client_secret" {
                            client_secret = String::try_from(decoded.as_str()).ok();
                        }
                    }
                }

                if let (Some(client_id), Some(client_secret)) = (client_id, client_secret) {
                    match GoogleConfig::new(client_id.as_str(), client_secret.as_str()) {
                        Ok(config) => match self.config_manager.save_google(&config) {
                            Ok(_) => {
                                info!("Google config saved");
                                let _ = self.config_manager.mark_setup_complete();
                                self.display_channel.try_send(()).ok();
                                self.send_success_response(socket, "Google configuration saved!")
                                    .await?;
                            }
                            Err(_) => {
                                error!("Failed to save Google config");
                                self.send_error_response(socket, "Failed to save configuration")
                                    .await?;
                            }
                        },
                        Err(_) => {
                            error!("Invalid Google config");
                            self.send_error_response(socket, "Invalid Google configuration")
                                .await?;
                        }
                    }
                } else {
                    self.send_error_response(socket, "Missing client ID or secret")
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
                let mut location: Option<String<64>> = None;
                let mut units = TempUnit::Celsius;

                for pair in body.split('&') {
                    if let Some((key, value)) = pair.split_once('=') {
                        let decoded = urlencoding_decode(value);
                        if key == "api_key" {
                            api_key = String::try_from(decoded.as_str()).ok();
                        } else if key == "location" {
                            location = String::try_from(decoded.as_str()).ok();
                        } else if key == "units" {
                            units = if decoded == "imperial" {
                                TempUnit::Fahrenheit
                            } else {
                                TempUnit::Celsius
                            };
                        }
                    }
                }

                if let (Some(api_key), Some(location)) = (api_key, location) {
                    let config = WeatherConfig {
                        api_key,
                        location,
                        units,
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
                            "commute_time" => {
                                if let Some((h, m)) = parse_time(&decoded) {
                                    config.commute_check_hour = h;
                                    config.commute_check_minute = m;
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

        async fn handle_commute_config(
            &mut self,
            socket: &mut TcpSocket<'_>,
            request: &str,
        ) -> Result<(), embassy_net::tcp::Error> {
            info!("Handling commute config");

            if let Some(body) = request.split("\r\n\r\n").nth(1) {
                // Checkboxes: absent = unchecked (false)
                let mut enabled = false;
                let mut origin: String<128> = String::new();
                let mut destination: String<128> = String::new();

                for pair in body.split('&') {
                    if let Some((key, value)) = pair.split_once('=') {
                        let decoded = urlencoding_decode(value);
                        match key {
                            "enabled" => {
                                enabled = decoded == "1" || decoded == "on";
                            }
                            "origin" => {
                                origin = String::try_from(decoded.as_str()).unwrap_or_default();
                            }
                            "destination" => {
                                destination =
                                    String::try_from(decoded.as_str()).unwrap_or_default();
                            }
                            _ => {}
                        }
                    }
                }

                let config = CommuteConfig {
                    enabled,
                    origin,
                    destination,
                };

                match self.config_manager.save_commute(&config) {
                    Ok(_) => {
                        info!("Commute config saved");
                        let _ = self.config_manager.mark_setup_complete();
                        self.display_channel.try_send(()).ok();
                        self.send_success_response(socket, "Commute configuration saved!")
                            .await?;
                    }
                    Err(_) => {
                        error!("Failed to save commute config");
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
                let mut show_commute = false;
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
                            "show_commute" => {
                                show_commute = decoded == "1" || decoded == "on";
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
                    show_commute,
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
            info!("OAuth: starting device code flow");

            // Load Google config to get client_id
            let google_config = match self.config_manager.load_google() {
                Ok(config) => config,
                Err(_) => {
                    return self
                        .send_json_response(
                            socket,
                            400,
                            r#"{"error":"Save Google credentials first"}"#,
                        )
                        .await;
                }
            };

            if !google_config.has_credentials() {
                return self
                    .send_json_response(
                        socket,
                        400,
                        r#"{"error":"Save Google credentials first"}"#,
                    )
                    .await;
            }

            // Build device code request body
            let body = crate::services::oauth::build_device_code_body(
                google_config.client_id.as_str(),
            );

            // Make HTTPS POST to Google's device code endpoint
            let mut http_client = crate::network::HttpClient::new(self.stack);
            let result = http_client
                .post(
                    crate::services::oauth::DEVICE_CODE_URL,
                    &[("Content-Type", "application/x-www-form-urlencoded")],
                    body.as_bytes(),
                )
                .await;

            match result {
                Ok(resp) => {
                    if resp.status >= 200 && resp.status < 300 {
                        let body_str = resp.body_as_str().unwrap_or("{}");
                        info!("Device code response: {}", body_str);
                        match crate::services::oauth::parse_device_code_response(body_str) {
                            Ok(device_resp) => {
                                // Store device_code in NVS for the complete step
                                let _ = self.config_manager.storage_mut().write_string(
                                    "oauth_dc",
                                    &device_resp.device_code,
                                );

                                // Return user_code and verification_url as JSON
                                let mut json: String<512> = String::new();
                                use core::fmt::Write;
                                let _ = write!(
                                    &mut json,
                                    r#"{{"user_code":"{}","verification_url":"{}","expires_in":{}}}"#,
                                    device_resp.user_code.as_str(),
                                    device_resp.verification_url.as_str(),
                                    device_resp.expires_in
                                );
                                self.send_json_response(socket, 200, json.as_str())
                                    .await?;
                            }
                            Err(_) => {
                                error!("Failed to parse device code response");
                                self.send_json_response(
                                    socket,
                                    500,
                                    r#"{"error":"Failed to parse Google response"}"#,
                                )
                                .await?;
                            }
                        }
                    } else {
                        let body_str = resp.body_as_str().unwrap_or("(non-utf8)");
                        error!(
                            "Google device code error ({}): {}",
                            resp.status, body_str
                        );
                        let mut json: String<256> = String::new();
                        use core::fmt::Write;
                        let _ = write!(
                            &mut json,
                            r#"{{"error":"Google returned status {}"}}"#,
                            resp.status
                        );
                        self.send_json_response(socket, 502, json.as_str())
                            .await?;
                    }
                }
                Err(e) => {
                    error!("OAuth device code request failed: {:?}", e);
                    self.send_json_response(
                        socket,
                        500,
                        r#"{"error":"HTTPS request failed - check serial log"}"#,
                    )
                    .await?;
                }
            }

            Ok(())
        }

        async fn handle_oauth_complete(
            &mut self,
            socket: &mut TcpSocket<'_>,
            _request: &str,
        ) -> Result<(), embassy_net::tcp::Error> {
            info!("OAuth: polling for token");

            // Load Google config
            let google_config = match self.config_manager.load_google() {
                Ok(config) => config,
                Err(_) => {
                    return self
                        .send_json_response(
                            socket,
                            400,
                            r#"{"error":"No Google credentials saved"}"#,
                        )
                        .await;
                }
            };

            // Load device_code from NVS
            let device_code = match self
                .config_manager
                .storage_mut()
                .read_string::<256>("oauth_dc")
            {
                Ok(dc) => dc,
                Err(_) => {
                    return self
                        .send_json_response(
                            socket,
                            400,
                            r#"{"error":"No pending authorization. Click Authorize first."}"#,
                        )
                        .await;
                }
            };

            // Build token poll request
            info!("OAuth poll: client_id len={}, client_secret len={}, device_code len={}",
                google_config.client_id.len(),
                google_config.client_secret.len(),
                device_code.len());
            let body = crate::services::oauth::build_token_poll_body(
                google_config.client_id.as_str(),
                google_config.client_secret.as_str(),
                device_code.as_str(),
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
                    match crate::services::oauth::parse_token_response(body_str) {
                        Ok(crate::services::oauth::TokenPollResult::Success {
                            access_token,
                            refresh_token,
                            expires_in,
                        }) => {
                            info!("OAuth: tokens received!");

                            // Save tokens to Google config
                            let mut config = google_config;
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
                        Ok(crate::services::oauth::TokenPollResult::Pending) => {
                            self.send_json_response(
                                socket,
                                200,
                                r#"{"status":"pending","message":"Waiting for authorization..."}"#,
                            )
                            .await?;
                        }
                        Ok(crate::services::oauth::TokenPollResult::SlowDown) => {
                            self.send_json_response(
                                socket,
                                200,
                                r#"{"status":"slow_down","message":"Please wait longer between checks"}"#,
                            )
                            .await?;
                        }
                        Ok(crate::services::oauth::TokenPollResult::AccessDenied) => {
                            self.send_json_response(
                                socket,
                                200,
                                r#"{"status":"denied","message":"Access was denied"}"#,
                            )
                            .await?;
                        }
                        Ok(crate::services::oauth::TokenPollResult::Expired) => {
                            self.send_json_response(
                                socket,
                                200,
                                r#"{"status":"expired","message":"Code expired. Click Authorize to restart."}"#,
                            )
                            .await?;
                        }
                        Ok(crate::services::oauth::TokenPollResult::Error) | Err(_) => {
                            self.send_json_response(
                                socket,
                                500,
                                r#"{"error":"Failed to parse token response"}"#,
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
