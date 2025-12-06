use crate::storage::WiFiConfig;

#[cfg(feature = "embedded")]
use defmt::{debug, error, info, Format};

#[cfg(feature = "embedded")]
use embassy_time::{Duration, Timer};

#[cfg(feature = "embedded")]
use esp_wifi::wifi::{ClientConfiguration, Configuration, WifiController, WifiError};

const MAX_RETRY_ATTEMPTS: u8 = 5;
const INITIAL_RETRY_DELAY_MS: u64 = 1000;

/// Network errors
#[cfg_attr(feature = "embedded", derive(Format))]
#[derive(Debug)]
pub enum NetworkError {
    ConnectionFailed,
    DisconnectionFailed,
    ScanFailed,
    Timeout,
    InvalidConfig,
    WifiError,
}

#[cfg(feature = "embedded")]
impl From<WifiError> for NetworkError {
    fn from(_: WifiError) -> Self {
        NetworkError::WifiError
    }
}

/// WiFi Manager for handling WiFi connections
#[cfg(feature = "embedded")]
pub struct WiFiManager<'a> {
    controller: WifiController<'a>,
}

#[cfg(feature = "embedded")]
impl<'a> WiFiManager<'a> {
    /// Create a new WiFi manager from a WiFi controller
    pub fn new(controller: WifiController<'a>) -> Self {
        Self { controller }
    }

    /// Connect to a WiFi network with retry logic
    pub async fn connect(&mut self, config: &WiFiConfig) -> Result<(), NetworkError> {
        info!("Connecting to WiFi SSID: {}", config.ssid.as_str());

        // Validate config
        if config.ssid.is_empty() {
            error!("WiFi SSID is empty");
            return Err(NetworkError::InvalidConfig);
        }

        // Build WiFi configuration
        // Note: ClientConfiguration uses alloc::String, so we convert from our heapless::String
        let client_config = ClientConfiguration {
            ssid: alloc::string::String::from(config.ssid.as_str()),
            password: alloc::string::String::from(config.password.as_str()),
            ..Default::default()
        };

        let wifi_config = Configuration::Client(client_config);

        // Set configuration
        self.controller.set_configuration(&wifi_config)?;

        // Start the controller
        debug!("Starting WiFi controller");
        self.controller.start()?;

        // Connect with retry logic
        let mut retry_count = 0;
        let mut retry_delay = INITIAL_RETRY_DELAY_MS;

        loop {
            debug!(
                "Connection attempt {} of {}",
                retry_count + 1,
                MAX_RETRY_ATTEMPTS
            );

            // connect() is not async in esp-wifi 0.15.0
            match self.controller.connect_async().await {
                Ok(_) => {
                    info!("WiFi connected successfully!");
                    // Wait a bit for the connection to stabilize
                    Timer::after(Duration::from_millis(500)).await;
                    return Ok(());
                }
                Err(e) => {
                    retry_count += 1;
                    error!("Connection attempt failed: {:?}", e);

                    if retry_count >= MAX_RETRY_ATTEMPTS {
                        error!("Max retry attempts reached, giving up");
                        return Err(NetworkError::ConnectionFailed);
                    }

                    info!("Retrying in {}ms...", retry_delay);
                    Timer::after(Duration::from_millis(retry_delay)).await;

                    // Exponential backoff (double the delay each time, max 30s)
                    retry_delay = (retry_delay * 2).min(30000);
                }
            }
        }
    }

    /// Disconnect from WiFi network
    pub async fn disconnect(&mut self) -> Result<(), NetworkError> {
        info!("Disconnecting from WiFi");

        self.controller.disconnect_async().await.map_err(|e| {
            error!("Failed to disconnect: {:?}", e);
            NetworkError::DisconnectionFailed
        })?;

        info!("WiFi disconnected");
        Ok(())
    }

    /// Check if WiFi is connected
    pub fn is_connected(&self) -> bool {
        self.controller.is_connected().unwrap_or(false)
    }

    /// Wait for WiFi to be connected
    pub async fn wait_for_connection(&self) -> Result<(), NetworkError> {
        info!("Waiting for WiFi connection...");

        // Wait up to 30 seconds for connection
        for _ in 0..30 {
            if self.is_connected() {
                info!("WiFi is connected!");
                return Ok(());
            }
            Timer::after(Duration::from_secs(1)).await;
        }

        error!("Timeout waiting for WiFi connection");
        Err(NetworkError::Timeout)
    }
}

// Mock implementation for testing
#[cfg(not(feature = "embedded"))]
pub struct WiFiManager;

#[cfg(not(feature = "embedded"))]
impl WiFiManager {
    pub fn new() -> Self {
        Self
    }

    pub async fn connect(&mut self, _config: &WiFiConfig) -> Result<(), NetworkError> {
        Ok(())
    }

    pub fn disconnect(&mut self) -> Result<(), NetworkError> {
        Ok(())
    }

    pub fn is_connected(&self) -> bool {
        true
    }

    pub async fn wait_for_connection(&self) -> Result<(), NetworkError> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_network_error_debug() {
        let err = NetworkError::ConnectionFailed;
        assert!(format!("{:?}", err).contains("ConnectionFailed"));
    }

    #[test]
    fn test_mock_wifi_manager() {
        let manager = WiFiManager::new();
        assert!(manager.is_connected());
    }
}
