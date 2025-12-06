// Web module - Configuration web server
//
// This module provides a simple HTTP server for configuring the ESP32 dashboard
// via a web interface. It serves static HTML and handles configuration form submissions.

use crate::storage::{ConfigManager, ScheduleConfig, TempUnit, WeatherConfig, WiFiConfig};

/// Static HTML content for the configuration page
pub const INDEX_HTML: &str = include_str!("static/index.html");

#[cfg(feature = "embedded")]
pub mod server {
    use super::*;
    use defmt::{error, info};
    use embassy_net::{tcp::TcpSocket, Stack};
    use embassy_time::Duration;
    use embedded_io_async::Write;
    use heapless::String;

    const HTTP_BUFFER_SIZE: usize = 2048;
    const MAX_CONNECTIONS: usize = 2;

    pub struct WebServer<'a> {
        config_manager: &'a mut ConfigManager,
    }

    impl<'a> WebServer<'a> {
        pub fn new(config_manager: &'a mut ConfigManager) -> Self {
            info!("WebServer initialized");
            Self { config_manager }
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
                    continue;
                }

                info!("Client connected");

                // Handle the request
                if let Err(e) = self.handle_connection(&mut socket).await {
                    error!("Connection error: {:?}", e);
                }

                socket.close();
                embassy_time::Timer::after(Duration::from_millis(100)).await;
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

            // Parse request and route
            if request.starts_with("GET / ") {
                self.handle_index(socket).await?;
            } else if request.starts_with("POST /config/wifi") {
                self.handle_wifi_config(socket, request).await?;
            } else if request.starts_with("POST /config/weather") {
                self.handle_weather_config(socket, request).await?;
            } else if request.starts_with("POST /config/schedule") {
                self.handle_schedule_config(socket, request).await?;
            } else if request.starts_with("POST /refresh") {
                self.handle_refresh(socket).await?;
            } else {
                self.handle_404(socket).await?;
            }

            Ok(())
        }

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

            // Parse form data from POST body
            if let Some(body) = request.split("\r\n\r\n").nth(1) {
                let mut ssid: Option<String<32>> = None;
                let mut password: Option<String<64>> = None;

                // Parse URL-encoded form data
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
    }

    impl<'a> WebServer<'a> {
        pub fn new(config_manager: &'a mut ConfigManager) -> Self {
            Self {
                _config_manager: config_manager,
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
}
