/// Configuration structures for the ESP32 E-Ink Dashboard
///
/// All configuration data that needs to persist across reboots is defined here.
/// These structures are stored in NVS (Non-Volatile Storage).
use heapless::String;

/// Weather display mode
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "embedded", derive(defmt::Format))]
pub enum WeatherDisplayMode {
    /// Icon + condition + temperature
    Sparse,
    /// Detailed: temp (H/L), condition, rain %, sunrise/sunset
    Dense,
}

impl Default for WeatherDisplayMode {
    fn default() -> Self {
        WeatherDisplayMode::Sparse
    }
}

/// Temperature unit for weather display
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "embedded", derive(defmt::Format))]
pub enum TempUnit {
    Celsius,
    Fahrenheit,
}

impl Default for TempUnit {
    fn default() -> Self {
        TempUnit::Celsius
    }
}

/// WiFi configuration
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "embedded", derive(defmt::Format))]
pub struct WiFiConfig {
    pub ssid: String<32>,
    pub password: String<64>,
}

impl Default for WiFiConfig {
    fn default() -> Self {
        Self {
            ssid: String::new(),
            password: String::new(),
        }
    }
}

impl WiFiConfig {
    /// Create a new WiFi configuration
    pub fn new(ssid: &str, password: &str) -> Result<Self, ()> {
        Ok(Self {
            ssid: String::try_from(ssid).map_err(|_| ())?,
            password: String::try_from(password).map_err(|_| ())?,
        })
    }

    /// Check if configuration is valid (non-empty SSID)
    pub fn is_valid(&self) -> bool {
        !self.ssid.is_empty()
    }
}

/// Google API configuration
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "embedded", derive(defmt::Format))]
pub struct GoogleConfig {
    pub client_id: String<256>,
    pub client_secret: String<128>,
    pub access_token: Option<String<512>>,
    pub refresh_token: Option<String<512>>,
    pub token_expiry: u64, // Unix timestamp
}

impl Default for GoogleConfig {
    fn default() -> Self {
        Self {
            client_id: String::new(),
            client_secret: String::new(),
            access_token: None,
            refresh_token: None,
            token_expiry: 0,
        }
    }
}

impl GoogleConfig {
    /// Create a new Google configuration with client credentials
    pub fn new(client_id: &str, client_secret: &str) -> Result<Self, ()> {
        Ok(Self {
            client_id: String::try_from(client_id).map_err(|_| ())?,
            client_secret: String::try_from(client_secret).map_err(|_| ())?,
            access_token: None,
            refresh_token: None,
            token_expiry: 0,
        })
    }

    /// Check if client credentials are configured
    pub fn has_credentials(&self) -> bool {
        !self.client_id.is_empty() && !self.client_secret.is_empty()
    }

    /// Check if access token is available and not expired
    pub fn has_valid_access_token(&self, current_time: u64) -> bool {
        self.access_token.is_some() && self.token_expiry > current_time
    }

    /// Check if refresh token is available
    pub fn has_refresh_token(&self) -> bool {
        self.refresh_token.is_some()
    }

    /// Set OAuth tokens
    pub fn set_tokens(
        &mut self,
        access_token: &str,
        refresh_token: Option<&str>,
        expires_in: u64,
        current_time: u64,
    ) -> Result<(), ()> {
        self.access_token = Some(String::try_from(access_token).map_err(|_| ())?);

        if let Some(refresh) = refresh_token {
            self.refresh_token = Some(String::try_from(refresh).map_err(|_| ())?);
        }

        self.token_expiry = current_time + expires_in;
        Ok(())
    }
}

/// Weather service configuration
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "embedded", derive(defmt::Format))]
pub struct WeatherConfig {
    pub api_key: String<64>,
    pub location: String<64>, // "lat,lon" or city name
    pub units: TempUnit,
    pub display_mode: WeatherDisplayMode,
}

impl Default for WeatherConfig {
    fn default() -> Self {
        Self {
            api_key: String::new(),
            location: String::new(),
            units: TempUnit::Celsius,
            display_mode: WeatherDisplayMode::Sparse,
        }
    }
}

impl WeatherConfig {
    /// Create a new weather configuration
    pub fn new(api_key: &str, location: &str, units: TempUnit) -> Result<Self, ()> {
        Ok(Self {
            api_key: String::try_from(api_key).map_err(|_| ())?,
            location: String::try_from(location).map_err(|_| ())?,
            units,
            display_mode: WeatherDisplayMode::Sparse,
        })
    }

    /// Check if configuration is valid
    pub fn is_valid(&self) -> bool {
        !self.api_key.is_empty() && !self.location.is_empty()
    }
}

/// Update and sleep schedule configuration
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "embedded", derive(defmt::Format))]
pub struct ScheduleConfig {
    pub update_interval_minutes: u16,
    pub sleep_start_hour: u8,
    pub sleep_start_minute: u8,
    pub sleep_end_hour: u8,
    pub sleep_end_minute: u8,
}

impl Default for ScheduleConfig {
    fn default() -> Self {
        Self {
            update_interval_minutes: 10,
            sleep_start_hour: 19,
            sleep_start_minute: 0,
            sleep_end_hour: 8,
            sleep_end_minute: 0,
        }
    }
}

impl ScheduleConfig {
    /// Validate the schedule configuration
    pub fn is_valid(&self) -> bool {
        self.update_interval_minutes > 0
            && self.sleep_start_hour < 24
            && self.sleep_start_minute < 60
            && self.sleep_end_hour < 24
            && self.sleep_end_minute < 60
    }

    /// Get sleep start time in minutes since midnight
    pub fn sleep_start_minutes(&self) -> u16 {
        (self.sleep_start_hour as u16) * 60 + (self.sleep_start_minute as u16)
    }

    /// Get sleep end time in minutes since midnight
    pub fn sleep_end_minutes(&self) -> u16 {
        (self.sleep_end_hour as u16) * 60 + (self.sleep_end_minute as u16)
    }

    /// Check if given time (in minutes since midnight) is within sleep window
    pub fn is_sleep_time(&self, minutes_since_midnight: u16) -> bool {
        let start = self.sleep_start_minutes();
        let end = self.sleep_end_minutes();

        if start < end {
            // Normal case: sleep window doesn't cross midnight
            minutes_since_midnight >= start && minutes_since_midnight < end
        } else {
            // Sleep window crosses midnight
            minutes_since_midnight >= start || minutes_since_midnight < end
        }
    }
}

/// Display layout configuration
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "embedded", derive(defmt::Format))]
pub struct LayoutConfig {
    pub show_calendar: bool,
    pub show_tasks: bool,
    pub show_weather: bool,
    pub max_calendar_events: u8,
    pub max_tasks: u8,
}

impl Default for LayoutConfig {
    fn default() -> Self {
        Self {
            show_calendar: true,
            show_tasks: true,
            show_weather: true,
            max_calendar_events: 5,
            max_tasks: 7,
        }
    }
}

impl LayoutConfig {
    /// Check if configuration is valid
    pub fn is_valid(&self) -> bool {
        self.max_calendar_events > 0 && self.max_tasks > 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_wifi_config() {
        let config = WiFiConfig::new("MyNetwork", "password123").unwrap();
        assert_eq!(config.ssid.as_str(), "MyNetwork");
        assert_eq!(config.password.as_str(), "password123");
        assert!(config.is_valid());

        let empty_config = WiFiConfig::default();
        assert!(!empty_config.is_valid());
    }

    #[test]
    fn test_google_config() {
        let mut config = GoogleConfig::new("client_id", "client_secret").unwrap();
        assert!(config.has_credentials());
        assert!(!config.has_valid_access_token(0));
        assert!(!config.has_refresh_token());

        // Set tokens
        config
            .set_tokens("access_token", Some("refresh_token"), 3600, 1000)
            .unwrap();
        assert!(config.has_valid_access_token(1000));
        assert!(config.has_valid_access_token(2000));
        assert!(!config.has_valid_access_token(5000)); // After expiry
        assert!(config.has_refresh_token());
    }

    #[test]
    fn test_weather_config() {
        let config = WeatherConfig::new("api_key", "New York", TempUnit::Fahrenheit).unwrap();
        assert!(config.is_valid());
        assert_eq!(config.units, TempUnit::Fahrenheit);

        let empty_config = WeatherConfig::default();
        assert!(!empty_config.is_valid());
    }

    #[test]
    fn test_schedule_config() {
        let config = ScheduleConfig::default();
        assert!(config.is_valid());
        assert_eq!(config.update_interval_minutes, 10);
        assert_eq!(config.sleep_start_hour, 19);
        assert_eq!(config.sleep_end_hour, 8);

        // Test sleep time calculations
        assert_eq!(config.sleep_start_minutes(), 19 * 60); // 19:00 = 1140 minutes
        assert_eq!(config.sleep_end_minutes(), 8 * 60); // 08:00 = 480 minutes
    }

    #[test]
    fn test_sleep_time_check() {
        let config = ScheduleConfig::default(); // 19:00 - 08:00

        // Should be sleep time
        assert!(config.is_sleep_time(19 * 60)); // 19:00
        assert!(config.is_sleep_time(23 * 60)); // 23:00
        assert!(config.is_sleep_time(0)); // 00:00
        assert!(config.is_sleep_time(7 * 60)); // 07:00

        // Should NOT be sleep time
        assert!(!config.is_sleep_time(8 * 60)); // 08:00
        assert!(!config.is_sleep_time(12 * 60)); // 12:00
        assert!(!config.is_sleep_time(18 * 60 + 59)); // 18:59
    }

    #[test]
    fn test_layout_config() {
        let config = LayoutConfig::default();
        assert!(config.is_valid());
        assert!(config.show_calendar);
        assert!(config.show_tasks);
        assert_eq!(config.max_calendar_events, 5);
        assert_eq!(config.max_tasks, 7);
    }
}
