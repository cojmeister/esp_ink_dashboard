#![no_std]
#![no_main]
#![deny(
    clippy::mem_forget,
    reason = "mem::forget is generally not safe to do with esp_hal types, especially those \
    holding buffers for the duration of a data transfer."
)]

use defmt::info;
use embassy_executor::Spawner;
use embassy_time::{Duration, Timer};
use esp_hal::clock::CpuClock;
use esp_hal::delay::Delay;
use esp_hal::gpio::{Input, InputConfig, Level, Output, OutputConfig, Pull};
use esp_hal::spi::master::{Config as SpiConfig, Spi};
use esp_hal::timer::timg::TimerGroup;
use esp_ink_dashboard::display::driver::{Display, WeActDisplay};
use esp_ink_dashboard::display::renderer::Renderer;
use esp_ink_dashboard::layout::templates::DefaultLayout;
use esp_ink_dashboard::layout::{
    CalendarEvent, Commute, DashboardData, DateTime, DayOfWeek, LayoutTemplate, Task, TaskPriority,
};
use esp_ink_dashboard::services::weather::Weather;
use esp_ink_dashboard::storage::{ConfigManager, ScheduleConfig, WiFiConfig};
use heapless::{String, Vec};
use {esp_backtrace as _, esp_println as _};

extern crate alloc;

// This creates a default app-descriptor required by the esp-idf bootloader.
// For more information see: <https://docs.espressif.com/projects/esp-idf/en/stable/esp32/api-reference/system/app_image_format.html#application-description>
esp_bootloader_esp_idf::esp_app_desc!();

#[esp_hal_embassy::main]
async fn main(spawner: Spawner) {
    let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
    let peripherals = esp_hal::init(config);

    esp_alloc::heap_allocator!(size: 64 * 1024);

    let timer0 = TimerGroup::new(peripherals.TIMG1);
    esp_hal_embassy::init(timer0.timer0);

    info!("Embassy initialized!");

    // === CONFIG PERSISTENCE TEST ===
    // This test verifies that configuration persists across reboots
    info!("=== CONFIG PERSISTENCE TEST ===");

    match ConfigManager::new() {
        Ok(mut config_manager) => {
            info!("ConfigManager initialized");

            // Try to load WiFi config
            match config_manager.load_wifi() {
                Ok(wifi_config) => {
                    // Config exists! This means we've rebooted and the config persisted
                    info!("✓ PERSISTENCE TEST PASSED!");
                    info!("  WiFi config found after reboot:");
                    info!("  SSID: '{}'", wifi_config.ssid.as_str());
                    info!("  Password: '{}'", wifi_config.password.as_str());
                    info!("");
                    info!("  This proves configuration persists across reboots!");

                    // Also check schedule config
                    match config_manager.load_schedule() {
                        Ok(schedule) => {
                            info!("  Schedule config also persisted:");
                            info!(
                                "  Update interval: {} minutes",
                                schedule.update_interval_minutes
                            );
                            info!(
                                "  Sleep: {}:{:02} - {}:{:02}",
                                schedule.sleep_start_hour,
                                schedule.sleep_start_minute,
                                schedule.sleep_end_hour,
                                schedule.sleep_end_minute
                            );
                        }
                        Err(_) => {
                            info!("  Schedule config uses defaults (expected on first boot)");
                        }
                    }
                }
                Err(_) => {
                    // Config doesn't exist - this is the first boot
                    info!("✓ First boot detected - writing test configuration");

                    // Write WiFi config
                    match WiFiConfig::new("TestNetwork", "TestPassword123") {
                        Ok(wifi_config) => match config_manager.save_wifi(&wifi_config) {
                            Ok(_) => {
                                info!("  ✓ WiFi config saved to flash:");
                                info!("    SSID: '{}'", wifi_config.ssid.as_str());
                                info!("    Password: '{}'", wifi_config.password.as_str());
                            }
                            Err(e) => info!("  ✗ Failed to save WiFi config: {:?}", e),
                        },
                        Err(_) => info!("  ✗ Failed to create WiFi config"),
                    }

                    // Write custom schedule config
                    let schedule = ScheduleConfig {
                        update_interval_minutes: 15,
                        sleep_start_hour: 22,
                        sleep_start_minute: 30,
                        sleep_end_hour: 7,
                        sleep_end_minute: 0,
                        commute_check_hour: 17,
                        commute_check_minute: 0,
                    };

                    match config_manager.save_schedule(&schedule) {
                        Ok(_) => {
                            info!("  ✓ Schedule config saved to flash:");
                            info!(
                                "    Update interval: {} minutes",
                                schedule.update_interval_minutes
                            );
                            info!(
                                "    Sleep: {}:{:02} - {}:{:02}",
                                schedule.sleep_start_hour,
                                schedule.sleep_start_minute,
                                schedule.sleep_end_hour,
                                schedule.sleep_end_minute
                            );
                        }
                        Err(e) => info!("  ✗ Failed to save schedule: {:?}", e),
                    }

                    info!("");
                    info!("Configuration written to flash storage.");
                    info!("Please REBOOT the device now to verify persistence!");
                    info!("After reboot, you should see the config loaded successfully.");
                }
            }

            // Test cache by loading WiFi config twice
            info!("");
            info!("=== CACHE TEST ===");
            match config_manager.load_wifi() {
                Ok(_) => {
                    info!("  First load: ✓ (from flash or cache)");
                    match config_manager.load_wifi() {
                        Ok(_) => info!("  Second load: ✓ (from cache - much faster!)"),
                        Err(e) => info!("  Second load: ✗ {:?}", e),
                    }
                }
                Err(_) => info!("  No WiFi config to cache test"),
            }
        }
        Err(e) => info!("Failed to initialize ConfigManager: {:?}", e),
    }

    info!("=== CONFIG TEST COMPLETE ===");
    info!("");

    // Initialize WiFi (for future use)
    let rng = esp_hal::rng::Rng::new(peripherals.RNG);
    let timer1 = TimerGroup::new(peripherals.TIMG0);
    let wifi_init =
        esp_wifi::init(timer1.timer0, rng).expect("Failed to initialize WIFI/BLE controller");
    let (mut _wifi_controller, _interfaces) = esp_wifi::wifi::new(&wifi_init, peripherals.WIFI)
        .expect("Failed to initialize WIFI controller");

    info!("Initializing display...");

    // Initialize SPI for the e-ink display
    // Pin configuration for WeAct Studio 4.2" display:
    // SCK = GPIO18, MISO = GPIO19, MOSI = GPIO23
    // CS = GPIO5, DC = GPIO17, RST = GPIO16, BUSY = GPIO4
    let sclk = peripherals.GPIO18;
    let miso = peripherals.GPIO19;
    let mosi = peripherals.GPIO23;
    let cs = peripherals.GPIO5;
    let dc = peripherals.GPIO17;
    let rst = peripherals.GPIO16;
    let busy = peripherals.GPIO4;

    // Create SPI bus (using default config with 1MHz frequency)
    // The e-ink display can typically handle up to 4MHz but we start conservative
    let spi = Spi::new(peripherals.SPI2, SpiConfig::default())
        .expect("Failed to create SPI")
        .with_sck(sclk)
        .with_miso(miso)
        .with_mosi(mosi);

    // Create GPIO pins for display control
    let cs_pin = Output::new(cs, Level::High, OutputConfig::default());
    let dc_pin = Output::new(dc, Level::Low, OutputConfig::default());
    let rst_pin = Output::new(rst, Level::High, OutputConfig::default());
    let busy_pin = Input::new(busy, InputConfig::default().with_pull(Pull::None));

    // Wrap SPI in a SpiDevice with CS pin management
    let spi_device = embedded_hal_bus::spi::ExclusiveDevice::new_no_delay(spi, cs_pin).unwrap();

    // Create display interface using display_interface_spi
    let di = display_interface_spi::SPIInterface::new(spi_device, dc_pin);

    // Create delay provider
    let delay = Delay::new();

    // Create display instance
    let mut display = WeActDisplay::new(di, busy_pin, rst_pin, delay);

    // Initialize the display
    match display.init() {
        Ok(_) => info!("Display initialized successfully!"),
        Err(e) => {
            info!("Failed to initialize display: {:?}", e);
            loop {
                Timer::after(Duration::from_secs(1)).await;
            }
        }
    }

    // Clear the display
    match display.clear() {
        Ok(_) => info!("Display cleared"),
        Err(e) => info!("Failed to clear display: {:?}", e),
    }

    // Create mock dashboard data
    let mock_data = create_mock_data();

    // Render dashboard to display buffer
    info!("Rendering dashboard...");
    {
        let display_buffer = display.display_buffer_mut();
        // Create renderer with EPD colors (Black for ink, White for background)
        let mut renderer = Renderer::new(
            display_buffer,
            weact_studio_epd::Color::Black,
            weact_studio_epd::Color::White,
        );
        let layout = DefaultLayout;
        layout.render(&mock_data, &mut renderer);
    }

    // Update display with rendered content
    info!("Updating display...");
    match display.update() {
        Ok(_) => info!("Display updated successfully!"),
        Err(e) => info!("Failed to update display: {:?}", e),
    }

    info!("Dashboard rendered! Entering main loop...");

    // Spawn update task
    let _ = spawner.spawn(update_task());

    // Main loop - just keep alive for now
    loop {
        Timer::after(Duration::from_secs(60)).await;
        info!("Heartbeat - system running");
    }
}

#[embassy_executor::task]
async fn update_task() {
    // TODO: In future phases, this will:
    // 1. Connect to WiFi
    // 2. Fetch data from APIs (Calendar, Tasks, Weather)
    // 3. Update display
    // 4. Enter deep sleep between updates

    loop {
        Timer::after(Duration::from_secs(600)).await; // 10 minutes
        info!("Update task would refresh data here");
    }
}

fn create_mock_data() -> DashboardData {
    let mut data = DashboardData::default();

    // Set current date/time
    data.datetime = DateTime {
        year: 2024,
        month: 1,
        day: 15,
        hour: 15,
        minute: 30,
        day_of_week: DayOfWeek::Monday,
    };

    // Set weather
    data.weather = Some(Weather {
        temperature: 18,
        feels_like: 16,
        condition: String::try_from("Partly Cloudy").unwrap(),
        humidity: 65,
    });

    // Add calendar events
    let mut events = Vec::new();
    let _ = events.push(CalendarEvent {
        title: String::try_from("Team Meeting").unwrap(),
        start_time: String::try_from("09:00").unwrap(),
        end_time: String::try_from("10:00").unwrap(),
        location: Some(String::try_from("Conference Room A").unwrap()),
    });
    let _ = events.push(CalendarEvent {
        title: String::try_from("Code Review").unwrap(),
        start_time: String::try_from("14:00").unwrap(),
        end_time: String::try_from("14:30").unwrap(),
        location: None,
    });
    let _ = events.push(CalendarEvent {
        title: String::try_from("Project Planning Session").unwrap(),
        start_time: String::try_from("16:00").unwrap(),
        end_time: String::try_from("17:00").unwrap(),
        location: Some(String::try_from("Zoom").unwrap()),
    });
    data.calendar_events = events;

    // Add tasks
    let mut tasks = Vec::new();
    let _ = tasks.push(Task {
        title: String::try_from("Complete Phase 1 implementation").unwrap(),
        due_date: Some(String::try_from("Today").unwrap()),
        priority: TaskPriority::High,
    });
    let _ = tasks.push(Task {
        title: String::try_from("Review pull requests").unwrap(),
        due_date: Some(String::try_from("Tomorrow").unwrap()),
        priority: TaskPriority::Medium,
    });
    let _ = tasks.push(Task {
        title: String::try_from("Update documentation").unwrap(),
        due_date: None,
        priority: TaskPriority::Low,
    });
    let _ = tasks.push(Task {
        title: String::try_from("Fix display rendering bug").unwrap(),
        due_date: Some(String::try_from("Wed, Jan 17").unwrap()),
        priority: TaskPriority::High,
    });
    let _ = tasks.push(Task {
        title: String::try_from("Test OTA updates").unwrap(),
        due_date: Some(String::try_from("Fri, Jan 19").unwrap()),
        priority: TaskPriority::Medium,
    });
    data.tasks = tasks;

    // Add commute info
    data.commute = Some(Commute {
        duration_minutes: 25,
        with_traffic_minutes: 35,
        route_name: String::try_from("Home via Main St").unwrap(),
    });

    // Set last update time (clone because DateTime doesn't implement Copy)
    data.last_update = data.datetime.clone();

    data
}
