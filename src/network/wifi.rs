use crate::storage::WiFiConfig;
use heapless::String;

#[cfg(feature = "embedded")]
use defmt::{debug, error, info, Format};

#[cfg(feature = "embedded")]
use embassy_time::{Duration, Timer};

#[cfg(feature = "embedded")]
use esp_wifi::wifi::{
    AccessPointConfiguration, AuthMethod, ClientConfiguration, Configuration, WifiController,
    WifiError,
};

#[cfg(feature = "embedded")]
const MAX_RETRY_ATTEMPTS: u8 = 5;
#[cfg(feature = "embedded")]
const INITIAL_RETRY_DELAY_MS: u64 = 1000;
pub const AP_SSID: &[u8] = b"Ink-Dashboard";

// Static buffers for WiFi credentials - allocated at compile time, not on heap
// These avoid the heap allocation issues with esp-wifi's ClientConfiguration
#[cfg(feature = "embedded")]
static mut SSID_BUFFER: [u8; 64] = [0u8; 64];
#[cfg(feature = "embedded")]
static mut PASSWORD_BUFFER: [u8; 64] = [0u8; 64];

/// Network errors
#[cfg_attr(feature = "embedded", derive(Format))]
#[derive(Debug)]
pub enum NetworkError {
    ConnectionFailed,
    DisconnectionFailed,
    ScanFailed,
    Timeout,
    InvalidConfig,
    OutOfMemory,
    WifiError,
}

/// A scanned WiFi network (lightweight representation of AccessPointInfo)
#[derive(Debug, Clone)]
#[cfg_attr(feature = "embedded", derive(Format))]
pub struct ScannedNetwork {
    pub ssid: String<32>,
    pub signal_strength: i8,
    pub needs_password: bool,
    pub channel: u8,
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

        // Use static buffers and create Strings via from_raw_parts
        // This avoids heap allocation entirely by using compile-time allocated memory
        // Safety:
        // 1. SSID_BUFFER and PASSWORD_BUFFER are static, so they live forever
        // 2. We're the only code accessing these during WiFi setup
        // 3. We use mem::forget on the Strings to prevent deallocation of static memory
        let (ssid, password) = unsafe {
            // Clear and copy SSID
            let ssid_buf = &mut *core::ptr::addr_of_mut!(SSID_BUFFER);
            ssid_buf.fill(0);
            let ssid_bytes = config.ssid.as_bytes();
            let ssid_len = ssid_bytes.len().min(63);
            ssid_buf[..ssid_len].copy_from_slice(&ssid_bytes[..ssid_len]);

            // Clear and copy password
            let pass_buf = &mut *core::ptr::addr_of_mut!(PASSWORD_BUFFER);
            pass_buf.fill(0);
            let pass_bytes = config.password.as_bytes();
            let pass_len = pass_bytes.len().min(63);
            pass_buf[..pass_len].copy_from_slice(&pass_bytes[..pass_len]);

            info!(
                "Using static buffers (SSID len={}, pass len={})",
                ssid_len, pass_len
            );

            // Create Strings from raw parts pointing to static buffers
            // capacity = 64 (buffer size), length = actual string length
            let ssid = alloc::string::String::from_raw_parts(
                ssid_buf.as_mut_ptr(),
                ssid_len,
                64, // capacity matches buffer size
            );

            let password =
                alloc::string::String::from_raw_parts(pass_buf.as_mut_ptr(), pass_len, 64);

            (ssid, password)
        };

        info!("Credentials created from static buffers (no heap allocation)");

        // Build WiFi configuration
        debug!("Generating Configuration");
        let client_config = ClientConfiguration {
            ssid,
            password,
            ..Default::default()
        };
        debug!("Configuration created");

        let wifi_config = Configuration::Client(client_config);

        // Set configuration - this copies the strings internally
        self.controller.set_configuration(&wifi_config)?;

        // CRITICAL: Forget the config to prevent dropping the Strings
        // The Strings point to static memory and must not be deallocated
        core::mem::forget(wifi_config);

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

    /// Start WiFi in Access Point mode for provisioning
    pub fn start_ap(&mut self) -> Result<(), NetworkError> {
        info!("Starting AP mode: ESP32-Dashboard");

        // Use static buffers for AP SSID (same pattern as STA connect)
        let ssid = unsafe {
            let buf = &mut *core::ptr::addr_of_mut!(SSID_BUFFER);
            buf.fill(0);
            buf[..AP_SSID.len()].copy_from_slice(AP_SSID);
            alloc::string::String::from_raw_parts(buf.as_mut_ptr(), AP_SSID.len(), 64)
        };

        // Empty password for open network
        let password = unsafe {
            let buf = &mut *core::ptr::addr_of_mut!(PASSWORD_BUFFER);
            buf.fill(0);
            alloc::string::String::from_raw_parts(buf.as_mut_ptr(), 0, 64)
        };

        let ap_config = AccessPointConfiguration {
            ssid,
            ssid_hidden: false,
            channel: 1,
            secondary_channel: None,
            auth_method: AuthMethod::None,
            password,
            max_connections: 4,
            ..Default::default()
        };

        let wifi_config = Configuration::AccessPoint(ap_config);
        self.controller.set_configuration(&wifi_config)?;

        // CRITICAL: Forget to prevent dropping Strings backed by static buffers
        core::mem::forget(wifi_config);

        self.controller.start()?;
        info!("AP mode started");
        Ok(())
    }

    /// Scan for networks then start AP mode.
    ///
    /// Sequential: STA start_async → scan_n_async → stop_async → AP start.
    /// `stop_async()` waits for `StaStop` event, ensuring clean state before
    /// AP reconfiguration (the sync `stop()` didn't wait, corrupting AP start).
    /// If scanning fails, still starts AP and returns empty vec.
    pub async fn start_ap_and_scan(
        &mut self,
    ) -> Result<heapless::Vec<ScannedNetwork, 20>, NetworkError> {
        // Phase 1: STA scan
        info!("Phase 1: STA scan...");
        let dummy_config = Configuration::Client(ClientConfiguration::default());
        self.controller.set_configuration(&dummy_config)?;
        core::mem::forget(dummy_config);

        self.controller.start_async().await?; // waits for StaStart

        let scan_results = match self.controller.scan_n_async(20).await {
            Ok(results) => Some(results),
            Err(e) => {
                error!("WiFi scan failed: {:?}", e);
                None
            }
        };

        self.controller.stop_async().await?; // waits for StaStop — THE FIX

        // Phase 2: Start AP (same as start_ap)
        info!("Phase 2: Starting AP...");
        let ap_ssid = unsafe {
            let buf = &mut *core::ptr::addr_of_mut!(SSID_BUFFER);
            buf.fill(0);
            buf[..AP_SSID.len()].copy_from_slice(AP_SSID);
            alloc::string::String::from_raw_parts(buf.as_mut_ptr(), AP_SSID.len(), 64)
        };
        let ap_password = unsafe {
            let buf = &mut *core::ptr::addr_of_mut!(PASSWORD_BUFFER);
            buf.fill(0);
            alloc::string::String::from_raw_parts(buf.as_mut_ptr(), 0, 64)
        };

        let ap_config = AccessPointConfiguration {
            ssid: ap_ssid,
            ssid_hidden: false,
            channel: 1,
            secondary_channel: None,
            auth_method: AuthMethod::None,
            password: ap_password,
            max_connections: 4,
            ..Default::default()
        };

        let wifi_config = Configuration::AccessPoint(ap_config);
        self.controller.set_configuration(&wifi_config)?;
        core::mem::forget(wifi_config);

        self.controller.start()?;
        info!("AP mode started");

        // Convert scan results
        let mut networks = heapless::Vec::new();
        if let Some(ref results) = scan_results {
            for ap in results {
                let mut ssid: String<32> = String::new();
                for c in ap.ssid.chars().take(32) {
                    let _ = ssid.push(c);
                }

                if ssid.is_empty() {
                    continue;
                }

                let needs_password = ap.auth_method != Some(AuthMethod::None);

                let _ = networks.push(ScannedNetwork {
                    ssid,
                    signal_strength: ap.signal_strength,
                    needs_password,
                    channel: ap.channel,
                });
            }

            networks.sort_unstable_by(|a, b| b.signal_strength.cmp(&a.signal_strength));
        }

        info!("AP active, found {} networks", networks.len());
        Ok(networks)
    }

    /// Scan for available WiFi networks
    /// Temporarily enters STA mode to scan, then stops the controller.
    /// Call this BEFORE start_ap() — scanning requires STA mode.
    pub fn scan_networks(&mut self) -> Result<heapless::Vec<ScannedNetwork, 20>, NetworkError> {
        info!("Scanning for WiFi networks (temporary STA mode)...");

        // Must be in STA mode to scan - set a dummy STA config
        let dummy_config = Configuration::Client(ClientConfiguration::default());
        self.controller.set_configuration(&dummy_config)?;
        // ClientConfiguration::default() uses empty Strings which are fine to drop
        // (they don't allocate when empty), but forget to be safe
        core::mem::forget(dummy_config);

        self.controller.start()?;

        let scan_results = self.controller.scan_n(20).map_err(|e| {
            error!("WiFi scan failed: {:?}", e);
            NetworkError::ScanFailed
        });

        // Stop controller so start_ap() can reconfigure
        let _ = self.controller.stop();

        let scan_results = scan_results?;

        let mut networks = heapless::Vec::new();
        for ap in &scan_results {
            let mut ssid: String<32> = String::new();
            // Truncate SSID to fit in String<32>
            for c in ap.ssid.chars().take(32) {
                let _ = ssid.push(c);
            }

            // Skip hidden/empty SSIDs
            if ssid.is_empty() {
                continue;
            }

            let needs_password = ap.auth_method != Some(AuthMethod::None);

            let _ = networks.push(ScannedNetwork {
                ssid,
                signal_strength: ap.signal_strength,
                needs_password,
                channel: ap.channel,
            });
        }

        // Sort by signal strength (strongest first)
        networks.sort_unstable_by(|a, b| b.signal_strength.cmp(&a.signal_strength));

        info!("Found {} networks", networks.len());
        Ok(networks)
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
pub struct WifiController;

#[cfg(not(feature = "embedded"))]
impl WiFiManager {
    pub fn new(_controller: &WifiController) -> Self {
        Self
    }

    pub async fn connect(&mut self, _config: &WiFiConfig) -> Result<(), NetworkError> {
        Ok(())
    }

    pub fn start_ap(&mut self) -> Result<(), NetworkError> {
        Ok(())
    }

    pub async fn start_ap_and_scan(
        &mut self,
    ) -> Result<heapless::Vec<ScannedNetwork, 20>, NetworkError> {
        Ok(heapless::Vec::new())
    }

    pub fn scan_networks(&mut self) -> Result<heapless::Vec<ScannedNetwork, 20>, NetworkError> {
        Ok(heapless::Vec::new())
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
        let controller = WifiController;
        let manager = WiFiManager::new(&controller);
        assert!(manager.is_connected());
    }
}
