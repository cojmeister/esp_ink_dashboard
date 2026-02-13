// Storage module - Flash storage for configuration and tokens

pub mod config;
pub mod nvs;

use core::str::FromStr;

pub use config::*;
pub use nvs::{FlashStorage, StorageError};

use heapless::String;

/// Configuration Manager
///
/// Provides high-level API for loading and saving all configuration types.
/// Implements caching to reduce flash reads.
pub struct ConfigManager {
    storage: FlashStorage,
    // Cache for frequently accessed configs
    wifi_cache: Option<WiFiConfig>,
    google_cache: Option<GoogleConfig>,
    weather_cache: Option<WeatherConfig>,
    schedule_cache: Option<ScheduleConfig>,
    commute_cache: Option<CommuteConfig>,
    layout_cache: Option<LayoutConfig>,
}

impl ConfigManager {
    /// Create a new configuration manager
    pub fn new() -> Result<Self, StorageError> {
        Ok(Self {
            storage: FlashStorage::new()?,
            wifi_cache: None,
            google_cache: None,
            weather_cache: None,
            schedule_cache: None,
            commute_cache: None,
            layout_cache: None,
        })
    }

    /// Load WiFi configuration
    pub fn load_wifi(&mut self) -> Result<WiFiConfig, StorageError> {
        // Check cache first
        if let Some(ref config) = self.wifi_cache {
            return Ok(config.clone());
        }

        // Load from storage
        let ssid = self.storage.read_string::<32>("wifi_ssid")?;
        let password = self.storage.read_string::<64>("wifi_pass")?;

        let config = WiFiConfig { ssid, password };

        // Update cache
        self.wifi_cache = Some(config.clone());

        Ok(config)
    }

    /// Save WiFi configuration
    pub fn save_wifi(&mut self, config: &WiFiConfig) -> Result<(), StorageError> {
        if !config.is_valid() {
            return Err(StorageError::InvalidParameter);
        }

        self.storage.write_string("wifi_ssid", &config.ssid)?;
        self.storage.write_string("wifi_pass", &config.password)?;

        // Update cache
        self.wifi_cache = Some(config.clone());

        Ok(())
    }

    /// Load Google configuration
    pub fn load_google(&mut self) -> Result<GoogleConfig, StorageError> {
        // Check cache first
        if let Some(ref config) = self.google_cache {
            return Ok(config.clone());
        }

        // Load from storage
        let client_id = self.storage.read_string::<256>("google_cid")?;
        let client_secret = self.storage.read_string::<128>("google_cs")?;

        // Optional tokens
        let access_token = self.storage.read_string::<512>("google_at").ok();
        let refresh_token = self.storage.read_string::<512>("google_rt").ok();
        let token_expiry = self.storage.read_u64("google_exp").unwrap_or(0);

        let config = GoogleConfig {
            client_id,
            client_secret,
            access_token,
            refresh_token,
            token_expiry,
        };

        // Update cache
        self.google_cache = Some(config.clone());

        Ok(config)
    }

    /// Save Google configuration
    pub fn save_google(&mut self, config: &GoogleConfig) -> Result<(), StorageError> {
        if !config.has_credentials() {
            return Err(StorageError::InvalidParameter);
        }

        self.storage.write_string("google_cid", &config.client_id)?;
        self.storage
            .write_string("google_cs", &config.client_secret)?;

        // Save tokens if present
        if let Some(ref token) = config.access_token {
            self.storage.write_string("google_at", token)?;
        }

        if let Some(ref token) = config.refresh_token {
            self.storage.write_string("google_rt", token)?;
        }

        self.storage.write_u64("google_exp", config.token_expiry)?;

        // Update cache
        self.google_cache = Some(config.clone());

        Ok(())
    }

    /// Load Weather configuration
    pub fn load_weather(&mut self) -> Result<WeatherConfig, StorageError> {
        // Check cache first
        if let Some(ref config) = self.weather_cache {
            return Ok(config.clone());
        }

        // Load from storage
        let api_key = self.storage.read_string::<64>("weather_key")?;
        let location = self.storage.read_string::<64>("weather_loc")?;
        let units_byte = self.storage.read_u8("weather_unit")?;

        let units = match units_byte {
            0 => TempUnit::Celsius,
            1 => TempUnit::Fahrenheit,
            _ => TempUnit::Celsius,
        };

        let config = WeatherConfig {
            api_key,
            location,
            units,
        };

        // Update cache
        self.weather_cache = Some(config.clone());

        Ok(config)
    }

    /// Save Weather configuration
    pub fn save_weather(&mut self, config: &WeatherConfig) -> Result<(), StorageError> {
        if !config.is_valid() {
            return Err(StorageError::InvalidParameter);
        }

        self.storage.write_string("weather_key", &config.api_key)?;
        self.storage.write_string("weather_loc", &config.location)?;

        let units_byte = match config.units {
            TempUnit::Celsius => 0u8,
            TempUnit::Fahrenheit => 1u8,
        };
        self.storage.write_u8("weather_unit", units_byte)?;

        // Update cache
        self.weather_cache = Some(config.clone());

        Ok(())
    }

    /// Load Schedule configuration
    pub fn load_schedule(&mut self) -> Result<ScheduleConfig, StorageError> {
        // Check cache first
        if let Some(ref config) = self.schedule_cache {
            return Ok(*config);
        }

        // Load from storage (with defaults as fallback)
        let update_interval_minutes = self.storage.read_u16("sched_interval").unwrap_or(10);
        let sleep_start_hour = self.storage.read_u8("sched_slp_sh").unwrap_or(19);
        let sleep_start_minute = self.storage.read_u8("sched_slp_sm").unwrap_or(0);
        let sleep_end_hour = self.storage.read_u8("sched_slp_eh").unwrap_or(8);
        let sleep_end_minute = self.storage.read_u8("sched_slp_em").unwrap_or(0);
        let commute_check_hour = self.storage.read_u8("sched_com_h").unwrap_or(16);
        let commute_check_minute = self.storage.read_u8("sched_com_m").unwrap_or(30);

        let config = ScheduleConfig {
            update_interval_minutes,
            sleep_start_hour,
            sleep_start_minute,
            sleep_end_hour,
            sleep_end_minute,
            commute_check_hour,
            commute_check_minute,
        };

        // Update cache
        self.schedule_cache = Some(config);

        Ok(config)
    }

    /// Save Schedule configuration
    pub fn save_schedule(&mut self, config: &ScheduleConfig) -> Result<(), StorageError> {
        if !config.is_valid() {
            return Err(StorageError::InvalidParameter);
        }

        self.storage
            .write_u16("sched_interval", config.update_interval_minutes)?;
        self.storage
            .write_u8("sched_slp_sh", config.sleep_start_hour)?;
        self.storage
            .write_u8("sched_slp_sm", config.sleep_start_minute)?;
        self.storage
            .write_u8("sched_slp_eh", config.sleep_end_hour)?;
        self.storage
            .write_u8("sched_slp_em", config.sleep_end_minute)?;
        self.storage
            .write_u8("sched_com_h", config.commute_check_hour)?;
        self.storage
            .write_u8("sched_com_m", config.commute_check_minute)?;

        // Update cache
        self.schedule_cache = Some(*config);

        Ok(())
    }

    /// Load Commute configuration
    pub fn load_commute(&mut self) -> Result<CommuteConfig, StorageError> {
        // Check cache first
        if let Some(ref config) = self.commute_cache {
            return Ok(config.clone());
        }

        // Load from storage (with defaults as fallback)
        let enabled = self.storage.read_u8("commute_en").unwrap_or(0) != 0;
        let origin = self
            .storage
            .read_string::<128>("commute_orig")
            .unwrap_or(String::new());
        let destination = self
            .storage
            .read_string::<128>("commute_dest")
            .unwrap_or(String::new());

        let config = CommuteConfig {
            enabled,
            origin,
            destination,
        };

        // Update cache
        self.commute_cache = Some(config.clone());

        Ok(config)
    }

    /// Save Commute configuration
    pub fn save_commute(&mut self, config: &CommuteConfig) -> Result<(), StorageError> {
        if !config.is_valid() {
            return Err(StorageError::InvalidParameter);
        }

        self.storage
            .write_u8("commute_en", if config.enabled { 1 } else { 0 })?;
        self.storage.write_string("commute_orig", &config.origin)?;
        self.storage
            .write_string("commute_dest", &config.destination)?;

        // Update cache
        self.commute_cache = Some(config.clone());

        Ok(())
    }

    /// Load Layout configuration
    pub fn load_layout(&mut self) -> Result<LayoutConfig, StorageError> {
        // Check cache first
        if let Some(ref config) = self.layout_cache {
            return Ok(*config);
        }

        // Load from storage (with defaults as fallback)
        let show_calendar = self.storage.read_u8("layout_cal").unwrap_or(1) != 0;
        let show_tasks = self.storage.read_u8("layout_task").unwrap_or(1) != 0;
        let show_weather = self.storage.read_u8("layout_wea").unwrap_or(1) != 0;
        let show_commute = self.storage.read_u8("layout_com").unwrap_or(1) != 0;
        let max_calendar_events = self.storage.read_u8("layout_maxcal").unwrap_or(5);
        let max_tasks = self.storage.read_u8("layout_maxtsk").unwrap_or(7);

        let config = LayoutConfig {
            show_calendar,
            show_tasks,
            show_weather,
            show_commute,
            max_calendar_events,
            max_tasks,
        };

        // Update cache
        self.layout_cache = Some(config);

        Ok(config)
    }

    /// Save Layout configuration
    pub fn save_layout(&mut self, config: &LayoutConfig) -> Result<(), StorageError> {
        if !config.is_valid() {
            return Err(StorageError::InvalidParameter);
        }

        self.storage
            .write_u8("layout_cal", if config.show_calendar { 1 } else { 0 })?;
        self.storage
            .write_u8("layout_task", if config.show_tasks { 1 } else { 0 })?;
        self.storage
            .write_u8("layout_wea", if config.show_weather { 1 } else { 0 })?;
        self.storage
            .write_u8("layout_com", if config.show_commute { 1 } else { 0 })?;
        self.storage
            .write_u8("layout_maxcal", config.max_calendar_events)?;
        self.storage.write_u8("layout_maxtsk", config.max_tasks)?;

        // Update cache
        self.layout_cache = Some(*config);

        Ok(())
    }

    /// Get mutable reference to the underlying storage (for direct key access)
    pub fn storage_mut(&mut self) -> &mut FlashStorage {
        &mut self.storage
    }

    /// Check if initial setup has been completed (user clicked save on any config)
    pub fn is_setup_complete(&mut self) -> bool {
        self.storage.read_u8("setup_done").unwrap_or(0) != 0
    }

    /// Mark initial setup as complete
    pub fn mark_setup_complete(&mut self) -> Result<(), StorageError> {
        self.storage.write_u8("setup_done", 1)
    }

    /// Clear WiFi credentials from storage (for bad-password fallback)
    pub fn clear_wifi(&mut self) -> Result<(), StorageError> {
        let _ = self.storage.delete("wifi_ssid");
        let _ = self.storage.delete("wifi_pass");
        self.wifi_cache = None;
        Ok(())
    }

    /// Factory reset - clear all configuration
    pub fn factory_reset(&mut self) -> Result<(), StorageError> {
        #[cfg(feature = "embedded")]
        defmt::warn!("Performing factory reset - all configuration will be lost");

        // Clear all data from flash
        self.storage.clear()?;

        // Clear all caches
        self.wifi_cache = None;
        self.google_cache = None;
        self.weather_cache = None;
        self.schedule_cache = None;
        self.commute_cache = None;
        self.layout_cache = None;

        #[cfg(feature = "embedded")]
        defmt::info!("Factory reset complete");

        Ok(())
    }

    /// Clear all caches (force reload from flash on next access)
    pub fn clear_cache(&mut self) {
        self.wifi_cache = None;
        self.google_cache = None;
        self.weather_cache = None;
        self.schedule_cache = None;
        self.commute_cache = None;
        self.layout_cache = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_config_manager_creation() {
        let manager = ConfigManager::new();
        assert!(manager.is_ok());
    }

    #[test]
    fn test_wifi_config_not_found() {
        let mut manager = ConfigManager::new().unwrap();
        // Should fail since no config is saved yet
        assert!(manager.load_wifi().is_err());
    }

    #[test]
    fn test_schedule_config_defaults() {
        let mut manager = ConfigManager::new().unwrap();
        // Schedule should return defaults when not found (unwrap_or pattern)
        let schedule = manager.load_schedule().unwrap();
        assert_eq!(schedule.update_interval_minutes, 10);
        assert_eq!(schedule.sleep_start_hour, 19);
        assert_eq!(schedule.sleep_end_hour, 8);
    }

    #[test]
    fn test_factory_reset() {
        let mut manager = ConfigManager::new().unwrap();
        assert!(manager.factory_reset().is_ok());
    }

    #[test]
    fn test_clear_cache() {
        let mut manager = ConfigManager::new().unwrap();
        manager.clear_cache();
        // Should not panic
    }

    // Integration tests that would work on embedded hardware
    #[cfg(feature = "embedded")]
    #[test]
    fn test_wifi_save_and_load() {
        let mut manager = ConfigManager::new().unwrap();

        // Clear any existing data
        manager.factory_reset().unwrap();

        // Save WiFi config
        let wifi = WiFiConfig::new("TestSSID", "TestPassword").unwrap();
        assert!(manager.save_wifi(&wifi).is_ok());

        // Clear cache to force reload
        manager.clear_cache();

        // Load and verify
        let loaded = manager.load_wifi().unwrap();
        assert_eq!(loaded.ssid.as_str(), "TestSSID");
        assert_eq!(loaded.password.as_str(), "TestPassword");
    }

    #[cfg(feature = "embedded")]
    #[test]
    fn test_wifi_cache() {
        let mut manager = ConfigManager::new().unwrap();

        // Save config
        let wifi = WiFiConfig::new("TestSSID", "TestPassword").unwrap();
        manager.save_wifi(&wifi).unwrap();

        // First load
        let loaded1 = manager.load_wifi().unwrap();

        // Second load should come from cache
        let loaded2 = manager.load_wifi().unwrap();

        assert_eq!(loaded1.ssid, loaded2.ssid);
    }

    #[cfg(feature = "embedded")]
    #[test]
    fn test_google_config_save_and_load() {
        let mut manager = ConfigManager::new().unwrap();
        manager.factory_reset().unwrap();

        // Save Google config
        let mut google = GoogleConfig::new("client_id_123", "client_secret_456").unwrap();
        google
            .set_tokens("access_token_abc", Some("refresh_token_def"), 3600, 1000)
            .unwrap();

        manager.save_google(&google).unwrap();

        // Clear cache and reload
        manager.clear_cache();
        let loaded = manager.load_google().unwrap();

        assert_eq!(loaded.client_id.as_str(), "client_id_123");
        assert_eq!(loaded.client_secret.as_str(), "client_secret_456");
        assert_eq!(loaded.access_token.unwrap().as_str(), "access_token_abc");
        assert_eq!(loaded.refresh_token.unwrap().as_str(), "refresh_token_def");
        assert_eq!(loaded.token_expiry, 4600);
    }

    #[cfg(feature = "embedded")]
    #[test]
    fn test_weather_config_save_and_load() {
        let mut manager = ConfigManager::new().unwrap();
        manager.factory_reset().unwrap();

        // Save weather config
        let weather = WeatherConfig::new("api_key_123", "New York", TempUnit::Fahrenheit).unwrap();
        manager.save_weather(&weather).unwrap();

        // Clear cache and reload
        manager.clear_cache();
        let loaded = manager.load_weather().unwrap();

        assert_eq!(loaded.api_key.as_str(), "api_key_123");
        assert_eq!(loaded.location.as_str(), "New York");
        assert_eq!(loaded.units, TempUnit::Fahrenheit);
    }

    #[cfg(feature = "embedded")]
    #[test]
    fn test_schedule_config_save_and_load() {
        let mut manager = ConfigManager::new().unwrap();
        manager.factory_reset().unwrap();

        // Save custom schedule
        let schedule = ScheduleConfig {
            update_interval_minutes: 15,
            sleep_start_hour: 22,
            sleep_start_minute: 30,
            sleep_end_hour: 7,
            sleep_end_minute: 15,
            commute_check_hour: 17,
            commute_check_minute: 45,
        };
        manager.save_schedule(&schedule).unwrap();

        // Clear cache and reload
        manager.clear_cache();
        let loaded = manager.load_schedule().unwrap();

        assert_eq!(loaded.update_interval_minutes, 15);
        assert_eq!(loaded.sleep_start_hour, 22);
        assert_eq!(loaded.sleep_start_minute, 30);
        assert_eq!(loaded.sleep_end_hour, 7);
        assert_eq!(loaded.sleep_end_minute, 15);
        assert_eq!(loaded.commute_check_hour, 17);
        assert_eq!(loaded.commute_check_minute, 45);
    }

    #[cfg(feature = "embedded")]
    #[test]
    fn test_commute_config_save_and_load() {
        let mut manager = ConfigManager::new().unwrap();
        manager.factory_reset().unwrap();

        // Save commute config
        let commute = CommuteConfig::new("Work Office", "Home").unwrap();
        manager.save_commute(&commute).unwrap();

        // Clear cache and reload
        manager.clear_cache();
        let loaded = manager.load_commute().unwrap();

        assert!(loaded.enabled);
        assert_eq!(loaded.origin.as_str(), "Work Office");
        assert_eq!(loaded.destination.as_str(), "Home");
    }

    #[cfg(feature = "embedded")]
    #[test]
    fn test_layout_config_save_and_load() {
        let mut manager = ConfigManager::new().unwrap();
        manager.factory_reset().unwrap();

        // Save custom layout
        let layout = LayoutConfig {
            show_calendar: true,
            show_tasks: false,
            show_weather: true,
            show_commute: false,
            max_calendar_events: 10,
            max_tasks: 5,
        };
        manager.save_layout(&layout).unwrap();

        // Clear cache and reload
        manager.clear_cache();
        let loaded = manager.load_layout().unwrap();

        assert!(loaded.show_calendar);
        assert!(!loaded.show_tasks);
        assert!(loaded.show_weather);
        assert!(!loaded.show_commute);
        assert_eq!(loaded.max_calendar_events, 10);
        assert_eq!(loaded.max_tasks, 5);
    }

    #[cfg(feature = "embedded")]
    #[test]
    fn test_invalid_wifi_config() {
        let mut manager = ConfigManager::new().unwrap();

        // Try to save invalid config (empty SSID)
        let invalid_wifi = WiFiConfig::default();
        assert!(manager.save_wifi(&invalid_wifi).is_err());
    }

    #[cfg(feature = "embedded")]
    #[test]
    fn test_invalid_weather_config() {
        let mut manager = ConfigManager::new().unwrap();

        // Try to save invalid config (empty API key)
        let invalid_weather = WeatherConfig::default();
        assert!(manager.save_weather(&invalid_weather).is_err());
    }

    #[cfg(feature = "embedded")]
    #[test]
    fn test_multiple_config_persistence() {
        let mut manager = ConfigManager::new().unwrap();
        manager.factory_reset().unwrap();

        // Save multiple configs
        let wifi = WiFiConfig::new("MyWiFi", "MyPass").unwrap();
        let weather = WeatherConfig::new("weather_key", "London", TempUnit::Celsius).unwrap();
        let mut schedule = ScheduleConfig::default();
        schedule.update_interval_minutes = 20;

        manager.save_wifi(&wifi).unwrap();
        manager.save_weather(&weather).unwrap();
        manager.save_schedule(&schedule).unwrap();

        // Clear cache
        manager.clear_cache();

        // Verify all configs are still there
        let loaded_wifi = manager.load_wifi().unwrap();
        let loaded_weather = manager.load_weather().unwrap();
        let loaded_schedule = manager.load_schedule().unwrap();

        assert_eq!(loaded_wifi.ssid.as_str(), "MyWiFi");
        assert_eq!(loaded_weather.location.as_str(), "London");
        assert_eq!(loaded_schedule.update_interval_minutes, 20);
    }

    #[cfg(feature = "embedded")]
    #[test]
    fn test_factory_reset_clears_all() {
        let mut manager = ConfigManager::new().unwrap();

        // Save some configs
        let wifi = WiFiConfig::new("TestSSID", "TestPass").unwrap();
        manager.save_wifi(&wifi).unwrap();

        // Factory reset
        manager.factory_reset().unwrap();

        // Verify configs are gone
        assert!(manager.load_wifi().is_err());
    }

    #[cfg(feature = "embedded")]
    #[test]
    fn test_config_update() {
        let mut manager = ConfigManager::new().unwrap();
        manager.factory_reset().unwrap();

        // Save initial config
        let wifi1 = WiFiConfig::new("Network1", "Pass1").unwrap();
        manager.save_wifi(&wifi1).unwrap();

        // Update config
        let wifi2 = WiFiConfig::new("Network2", "Pass2").unwrap();
        manager.save_wifi(&wifi2).unwrap();

        // Clear cache and verify latest config
        manager.clear_cache();
        let loaded = manager.load_wifi().unwrap();
        assert_eq!(loaded.ssid.as_str(), "Network2");
        assert_eq!(loaded.password.as_str(), "Pass2");
    }
}
