#![no_std]
#![no_main]
#![deny(
    clippy::mem_forget,
    reason = "mem::forget is generally not safe to do with esp_hal types, especially those \
    holding buffers for the duration of a data transfer."
)]

use core::cell::RefCell;
use defmt::{error, info};
use embassy_executor::Spawner;
use embassy_sync::blocking_mutex::CriticalSectionMutex;
use embassy_time::{Duration, Timer};
use esp_hal::clock::CpuClock;
#[cfg(feature = "deep-sleep")]
use esp_hal::rtc_cntl::Rtc;
use esp_hal::timer::timg::TimerGroup;
use esp_ink_dashboard::network::WiFiManager;
#[cfg(feature = "deep-sleep")]
use esp_ink_dashboard::power;
use esp_ink_dashboard::storage::ConfigManager;
use esp_ink_dashboard::web::server::{DisplayChannel, WebServer};
use esp_ink_dashboard::web::ServerMode;
use {esp_backtrace as _, esp_println as _};

// Channel for web server / fetch tasks to signal display updates
static DISPLAY_CHANNEL: DisplayChannel = DisplayChannel::new();

// Shared calendar event data (written by fetch task, read by main loop)
type CalendarEvents = heapless::Vec<esp_ink_dashboard::layout::CalendarEvent, 5>;
static CALENDAR_DATA: CriticalSectionMutex<RefCell<Option<CalendarEvents>>> =
    CriticalSectionMutex::new(RefCell::new(None));

// Shared weather data (written by weather fetch task, read by main loop)
static WEATHER_DATA: CriticalSectionMutex<
    RefCell<Option<esp_ink_dashboard::services::weather::Weather>>,
> = CriticalSectionMutex::new(RefCell::new(None));

// Shared tasks data (written by tasks fetch task, read by main loop)
type TaskList = heapless::Vec<esp_ink_dashboard::layout::Task, 10>;
static TASKS_DATA: CriticalSectionMutex<RefCell<Option<TaskList>>> =
    CriticalSectionMutex::new(RefCell::new(None));

// Synced time from SNTP (set once after DHCP, read by main loop for display)
static SNTP_TIME: CriticalSectionMutex<RefCell<Option<esp_ink_dashboard::network::SntpTime>>> =
    CriticalSectionMutex::new(RefCell::new(None));

// UTC offset in seconds, updated from OpenWeatherMap's timezone field (DST-aware).
// Default 7200 = UTC+2 (Israel Standard Time), updated to 10800 = UTC+3 in summer.
static TZ_OFFSET_SECS: CriticalSectionMutex<RefCell<i32>> =
    CriticalSectionMutex::new(RefCell::new(2 * 3600));

// Instant when SNTP was synced, used to compute current time via elapsed duration
static SNTP_SYNC_INSTANT: CriticalSectionMutex<RefCell<Option<embassy_time::Instant>>> =
    CriticalSectionMutex::new(RefCell::new(None));

// Timestamp of the last successful data fetch (for "Last Updated" footer)
static LAST_FETCH_TIME: CriticalSectionMutex<RefCell<Option<esp_ink_dashboard::network::SntpTime>>> =
    CriticalSectionMutex::new(RefCell::new(None));

// Provide timestamps for defmt log output (microseconds since boot)
defmt::timestamp!("{=u64:us}", embassy_time::Instant::now().as_micros());

// Network stack imports
use embassy_net::{
    Config as NetConfig, Ipv4Address, Ipv4Cidr, Stack, StackResources, StaticConfigV4,
};
use esp_wifi::wifi::WifiDevice;
use static_cell::StaticCell;

// Display imports
use display_interface_spi::SPIInterface;
use embedded_hal_bus::spi::ExclusiveDevice;
use esp_hal::delay::Delay;
use esp_hal::gpio::{Input, InputConfig, Level, Output, OutputConfig};
use esp_hal::spi::master::{Config as SpiConfig, Spi};
use esp_ink_dashboard::display::driver::{Display, WeActDisplay};
use esp_ink_dashboard::display::renderer::Renderer;
use esp_ink_dashboard::display::screens;
use weact_studio_epd::graphics::DisplayRotation;

extern crate alloc;
use alloc::boxed::Box;

// This creates a default app-descriptor required by the esp-idf bootloader.
// For more information see: <https://docs.espressif.com/projects/esp-idf/en/stable/esp32/api-reference/system/app_image_format.html#application-description>
esp_bootloader_esp_idf::esp_app_desc!();

#[esp_hal_embassy::main]
async fn main(spawner: Spawner) {
    let config = esp_hal::Config::default().with_cpu_clock(CpuClock::_160MHz);
    let peripherals = esp_hal::init(config);

    // Create Rtc for deep sleep support
    #[cfg(feature = "deep-sleep")]
    let mut rtc = Rtc::new(peripherals.LPWR);
    #[cfg(feature = "deep-sleep")]
    if power::woke_from_deep_sleep() {
        info!("Woke from deep sleep");
    }

    // ESP32-C6 has ~512KB unified HP-SRAM (no split dram2_seg like ESP32)
    // 208KB heap (WiFi ~70KB + TLS ~31KB + display ~15KB + headroom ~72KB);
    // 96KB task arena; remaining ~208KB for stack + static data.
    // Keep arena at 96KB (not 128KB) — 128KB leaves only 70KB free, causing
    // WiFi blob crash during TLS crypto stack spikes.
    esp_alloc::heap_allocator!(size: 208 * 1024);

    let timer0 = TimerGroup::new(peripherals.TIMG1);
    let timer1 = TimerGroup::new(peripherals.TIMG0);
    esp_hal_embassy::init(timer0.timer0);

    defmt::debug!("Embassy initialized!");

    // ---- Initialize display (before WiFi to show status early) ----
    info!("Initializing display...");
    // ESP32-C6 Super Mini (QSZNTEC) pin assignments for e-ink display
    // Using safe GPIOs that avoid strapping (4,5,8,9,15), USB (12,13), flash (18,19), JTAG (6,7)
    let spi = Spi::new(peripherals.SPI2, SpiConfig::default())
        .expect("SPI init failed")
        .with_sck(peripherals.GPIO22)
        .with_mosi(peripherals.GPIO23);

    let cs = Output::new(peripherals.GPIO20, Level::High, OutputConfig::default());
    let dc = Output::new(peripherals.GPIO21, Level::Low, OutputConfig::default());
    let rst = Output::new(peripherals.GPIO3, Level::High, OutputConfig::default());
    let busy = Input::new(peripherals.GPIO2, InputConfig::default());
    let delay = Delay::new();

    let spi_device =
        ExclusiveDevice::new_no_delay(spi, cs).expect("SPI ExclusiveDevice init failed");
    let spi_interface = SPIInterface::new(spi_device, dc);

    // Heap-allocate the display (~15KB buffer) to avoid stack overflow
    let mut display = Box::new(WeActDisplay::new(spi_interface, busy, rst, delay));
    display.set_rotation(DisplayRotation::Rotate0);
    display.init().expect("Display init failed");
    info!("Display initialized (400x300)");

    // Initialize WiFi and network stack
    info!("Initializing WiFi...");
    let mut rng = esp_hal::rng::Rng::new(peripherals.RNG);
    let seed = rng.random() as u64;

    static WIFI_INIT: StaticCell<esp_wifi::EspWifiController> = StaticCell::new();
    let wifi_init =
        WIFI_INIT.init(esp_wifi::init(timer1.timer0, rng).expect("Failed to initialize WiFi"));

    let (wifi_controller, interfaces) =
        esp_wifi::wifi::new(wifi_init, peripherals.WIFI).expect("Failed to create WiFi interface");

    // Log heap stats after WiFi init (before network stack)
    let stats = esp_alloc::HEAP.stats();
    info!("Heap after WiFi init: {}", stats);

    // Initialize ConfigManager early (before network stack to reduce fragmentation)
    let mut config_manager = ConfigManager::new().expect("Failed to initialize ConfigManager");

    // Initialize WiFi manager
    let mut wifi_manager = WiFiManager::new(wifi_controller);

    // Log heap stats before WiFi connect
    let stats = esp_alloc::HEAP.stats();
    info!("Heap before WiFi connect: {}", stats);

    // Check internal memory specifically (what esp-wifi uses)
    let internal_free = esp_alloc::HEAP.free_caps(esp_alloc::MemoryCapability::Internal.into());
    info!("Internal memory free: {} bytes", internal_free);

    // Bifurcate boot flow: check for saved WiFi config
    match config_manager.load_wifi() {
        Ok(wifi_config) => {
            // ---- STA MODE: WiFi config found ----
            info!("Found saved WiFi config, entering STA mode...");

            if let Err(e) = wifi_manager.connect(&wifi_config).await {
                info!("Failed to connect to WiFi: {:?}", e);

                // Show connection failed screen
                {
                    let buf = display.display_buffer_mut();
                    let mut renderer = Renderer::new(
                        buf,
                        weact_studio_epd::Color::Black,
                        weact_studio_epd::Color::White,
                    );
                    screens::render_connection_failed_screen(
                        &mut renderer,
                        wifi_config.ssid.as_str(),
                    );
                }
                display.update().expect("Display update failed");

                // Clear WiFi config so next boot enters AP mode
                let _ = config_manager.clear_wifi();

                // Give user time to read the screen, then reboot
                Timer::after(Duration::from_secs(3)).await;
                info!("Rebooting into AP mode after connection failure...");
                esp_hal::system::software_reset();
            }
            info!("WiFi connected successfully!");

            // Create network stack with DHCP
            let net_config = NetConfig::dhcpv4(Default::default());

            static STA_STACK_RESOURCES: StaticCell<StackResources<8>> = StaticCell::new();
            let stack_resources = STA_STACK_RESOURCES.init(StackResources::<8>::new());

            let (stack, runner) =
                embassy_net::new(interfaces.sta, net_config, stack_resources, seed);

            info!("STA network stack created");

            // Spawn network task
            spawner.spawn(net_task(runner)).unwrap();
            info!("Network task spawned");

            static STA_STACK_CELL: StaticCell<Stack> = StaticCell::new();
            let stack_ref = STA_STACK_CELL.init(stack);

            // Wait for DHCP with 30-second timeout as safety net
            info!("Waiting for DHCP...");
            let dhcp_result = embassy_time::with_timeout(Duration::from_secs(30), async {
                loop {
                    if stack_ref.config_v4().is_some() {
                        return;
                    }
                    Timer::after(Duration::from_millis(100)).await;
                }
            })
            .await;

            if dhcp_result.is_err() {
                info!("DHCP timeout - clearing WiFi config and rebooting...");
                {
                    let buf = display.display_buffer_mut();
                    let mut renderer = Renderer::new(
                        buf,
                        weact_studio_epd::Color::Black,
                        weact_studio_epd::Color::White,
                    );
                    screens::render_connection_failed_screen(
                        &mut renderer,
                        wifi_config.ssid.as_str(),
                    );
                }
                display.update().expect("Display update failed");
                let _ = config_manager.clear_wifi();
                Timer::after(Duration::from_secs(3)).await;
                esp_hal::system::software_reset();
            }

            let ip_config = stack_ref.config_v4().unwrap();
            let ip_addr = ip_config.address.address();
            info!("DHCP assigned IP: {}", ip_addr);

            // Sync time via SNTP
            match esp_ink_dashboard::network::sntp::sync_time(*stack_ref).await {
                Ok(time) => {
                    let tz = TZ_OFFSET_SECS.lock(|cell| *cell.borrow());
                    let local = time.to_local(tz);
                    info!(
                        "SNTP synced: {}-{:02}-{:02} {:02}:{:02} (UTC+{})",
                        local.year, local.month, local.day, local.hour, local.minute, tz / 3600
                    );
                    SNTP_TIME.lock(|cell| {
                        *cell.borrow_mut() = Some(time);
                    });
                    SNTP_SYNC_INSTANT.lock(|cell| {
                        *cell.borrow_mut() = Some(embassy_time::Instant::now());
                    });
                }
                Err(e) => {
                    info!("SNTP sync failed: {}, continuing without clock", e);
                }
            }

            // Determine boot state: STA complete or STA incomplete
            let setup_complete = config_manager.is_setup_complete();

            // Render boot screen
            {
                let buf = display.display_buffer_mut();
                let mut renderer = Renderer::new(
                    buf,
                    weact_studio_epd::Color::Black,
                    weact_studio_epd::Color::White,
                );
                if setup_complete {
                    screens::render_dashboard_ready(&mut renderer);
                } else {
                    screens::render_sta_setup_screen(&mut renderer, ip_addr.octets());
                }
            }
            display.update().expect("Display update failed");
            info!("Boot screen rendered");

            // Spawn mDNS responder
            spawner.spawn(mdns_server_task(stack_ref)).unwrap();
            info!("mDNS responder task spawned");

            // Spawn web server in Config mode
            spawner
                .spawn(web_server_task_config(
                    stack_ref,
                    config_manager,
                    &DISPLAY_CHANNEL,
                ))
                .unwrap();
            info!("Web server task spawned (Config mode)");

            // Spawn calendar fetch task
            spawner
                .spawn(calendar_fetch_task(stack_ref, &DISPLAY_CHANNEL))
                .unwrap();
            info!("Calendar fetch task spawned");

            // Spawn tasks fetch task (staggered to avoid concurrent TLS)
            spawner
                .spawn(tasks_fetch_task(stack_ref, &DISPLAY_CHANNEL))
                .unwrap();
            info!("Tasks fetch task spawned");

            // Spawn weather fetch task (staggered further to avoid concurrent TLS)
            spawner
                .spawn(weather_fetch_task(stack_ref, &DISPLAY_CHANNEL))
                .unwrap();
            info!("Weather fetch task spawned");

            // Spawn clock update task (signals display every 60s for live time)
            #[cfg(feature = "live-clock")]
            {
                spawner
                    .spawn(clock_update_task(&DISPLAY_CHANNEL))
                    .unwrap();
                info!("Clock update task spawned (1-min interval)");
            }

            spawner
                .spawn(system_stats_task(stack_ref))
                .unwrap();
            info!("System stats task spawned (5-min interval)");
        }
        Err(_) => {
            // ---- AP MODE: No WiFi config, start provisioning ----
            info!("No WiFi config found - starting AP mode for provisioning");

            // Render AP mode boot screen immediately (before scanning)
            {
                let buf = display.display_buffer_mut();
                let mut renderer = Renderer::new(
                    buf,
                    weact_studio_epd::Color::Black,
                    weact_studio_epd::Color::White,
                );
                screens::render_ap_screen(
                    &mut renderer,
                    core::str::from_utf8(esp_ink_dashboard::network::wifi::AP_SSID)
                        .unwrap_or("Ink-Dashboard"),
                );
            }
            display.update().expect("Display update failed");
            info!("AP boot screen rendered");

            // Use Mixed AP+STA mode: AP beacons transmit while STA scans
            let scan_results = wifi_manager
                .start_ap_and_scan()
                .await
                .expect("Failed to start AP mode");

            // Create network stack with static IP for AP mode
            let net_config = NetConfig::ipv4_static(StaticConfigV4 {
                address: Ipv4Cidr::new(Ipv4Address::new(192, 168, 4, 1), 24),
                gateway: None,
                dns_servers: heapless::Vec::new(),
            });

            static AP_STACK_RESOURCES: StaticCell<StackResources<8>> = StaticCell::new();
            let stack_resources = AP_STACK_RESOURCES.init(StackResources::<8>::new());

            let (stack, runner) =
                embassy_net::new(interfaces.ap, net_config, stack_resources, seed);

            info!("AP network stack created (192.168.4.1)");

            // Spawn network task
            spawner.spawn(net_task(runner)).unwrap();
            info!("Network task spawned");

            // Spawn DHCP server for AP clients
            static AP_STACK_CELL: StaticCell<Stack> = StaticCell::new();
            let stack_ref = AP_STACK_CELL.init(stack);
            spawner.spawn(dhcp_server_task(stack_ref)).unwrap();
            info!("DHCP server task spawned");

            // Spawn DNS server for captive portal
            spawner.spawn(dns_server_task(stack_ref)).unwrap();
            info!("DNS server task spawned");

            // Spawn web server in Setup mode
            spawner
                .spawn(web_server_task_setup(
                    stack_ref,
                    config_manager,
                    scan_results,
                    &DISPLAY_CHANNEL,
                ))
                .unwrap();
            info!("Web server task spawned (Setup mode)");

            info!("=== AP Mode Active ===");
            info!(
                "Connect to WiFi: {}",
                esp_ink_dashboard::network::wifi::AP_SSID
            );
            info!("Then visit: http://192.168.4.1");
        }
    }

    // Main loop - render on fetch signal OR periodic fallback timeout
    loop {
        // Use configured update interval + 30s grace as timeout so the display
        // always re-renders cached data even when all fetch tasks fail.
        let timeout_secs = ConfigManager::new()
            .ok()
            .and_then(|mut cm| cm.load_schedule().ok())
            .map(|s| s.update_interval_minutes as u64 * 60)
            .unwrap_or(600)
            + 30;

        let got_signal = embassy_time::with_timeout(
            Duration::from_secs(timeout_secs),
            DISPLAY_CHANNEL.receive(),
        )
        .await
        .is_ok();

        if got_signal {
            info!("Display update signal received");
        } else {
            info!("Periodic fallback render (no signal in {}s)", timeout_secs);
        }

        // Always render regardless of signal or timeout
        let events: Option<CalendarEvents> =
            CALENDAR_DATA.lock(|cell| cell.borrow().clone());
        let weather = WEATHER_DATA.lock(|cell| cell.borrow().clone());
        let tasks: Option<TaskList> =
            TASKS_DATA.lock(|cell| cell.borrow().clone());
        let sntp = SNTP_TIME.lock(|cell| *cell.borrow());
        let sync_instant = SNTP_SYNC_INSTANT.lock(|cell| *cell.borrow());

        // Compute current time by adding elapsed seconds since SNTP sync
        let current_sntp = match (sntp, sync_instant) {
            (Some(t), Some(inst)) => {
                let elapsed = (embassy_time::Instant::now() - inst).as_secs();
                Some(esp_ink_dashboard::network::SntpTime {
                    unix_secs: t.unix_secs + elapsed,
                })
            }
            (Some(t), None) => Some(t),
            _ => None,
        };

        // Load weather display mode from config
        let weather_mode = ConfigManager::new()
            .ok()
            .and_then(|mut cm| cm.load_weather().ok())
            .map(|c| c.display_mode)
            .unwrap_or(esp_ink_dashboard::storage::WeatherDisplayMode::Sparse);

        // Build DateTime from current time
        let tz = TZ_OFFSET_SECS.lock(|cell| *cell.borrow());
        let datetime = if let Some(t) = current_sntp {
            let local = t.to_local(tz);
            use esp_ink_dashboard::layout::{DateTime, DayOfWeek};
            DateTime {
                year: local.year,
                month: local.month,
                day: local.day,
                hour: local.hour,
                minute: local.minute,
                day_of_week: match local.weekday {
                    0 => DayOfWeek::Sunday,
                    1 => DayOfWeek::Monday,
                    2 => DayOfWeek::Tuesday,
                    3 => DayOfWeek::Wednesday,
                    4 => DayOfWeek::Thursday,
                    5 => DayOfWeek::Friday,
                    _ => DayOfWeek::Saturday,
                },
            }
        } else {
            esp_ink_dashboard::layout::DateTime::default()
        };

        // Build last_update from the last successful fetch time (not current time)
        let last_fetch_sntp = LAST_FETCH_TIME.lock(|cell| *cell.borrow());
        let last_update_dt = if let Some(ft) = last_fetch_sntp {
            let local = ft.to_local(tz);
            use esp_ink_dashboard::layout::{DateTime as DT, DayOfWeek as DOW};
            DT {
                year: local.year,
                month: local.month,
                day: local.day,
                hour: local.hour,
                minute: local.minute,
                day_of_week: match local.weekday {
                    0 => DOW::Sunday,
                    1 => DOW::Monday,
                    2 => DOW::Tuesday,
                    3 => DOW::Wednesday,
                    4 => DOW::Thursday,
                    5 => DOW::Friday,
                    _ => DOW::Saturday,
                },
            }
        } else {
            datetime.clone()
        };

        // Build DashboardData
        let data = esp_ink_dashboard::layout::DashboardData {
            datetime: datetime.clone(),
            weather,
            calendar_events: events.unwrap_or_default(),
            tasks: tasks.unwrap_or_default(),
            last_update: last_update_dt,
        };

        // Check if we have any data at all to render
        let has_data = !data.calendar_events.is_empty()
            || data.weather.is_some()
            || !data.tasks.is_empty();

        // Determine if current time is in the configured sleep window
        let in_sleep_window = current_sntp
            .map(|t| {
                let local = t.to_local(tz);
                let mins = (local.hour as u16) * 60 + (local.minute as u16);
                ConfigManager::new()
                    .ok()
                    .and_then(|mut cm| cm.load_schedule().ok())
                    .map(|s| s.is_sleep_time(mins))
                    .unwrap_or(false)
            })
            .unwrap_or(false);

        {
            let buf = display.display_buffer_mut();
            let mut renderer = Renderer::new(
                buf,
                weact_studio_epd::Color::Black,
                weact_studio_epd::Color::White,
            );
            if has_data {
                screens::render_dashboard(&mut renderer, &data, weather_mode, in_sleep_window);
            } else {
                screens::render_dashboard_ready(&mut renderer);
            }
        }
        display.update().expect("Display update failed");
        info!("Display updated");

        // Check if we should enter deep sleep
        #[cfg(feature = "deep-sleep")]
        {
            if let Some(t) = current_sntp {
                let local = t.to_local(tz);
                let mut cm = ConfigManager::new().ok();
                let schedule = cm
                    .as_mut()
                    .and_then(|m| m.load_schedule().ok())
                    .unwrap_or_default();
                let minutes_since_midnight =
                    (local.hour as u16) * 60 + (local.minute as u16);
                if schedule.is_sleep_time(minutes_since_midnight) {
                    let secs = power::seconds_until_wake(
                        local.hour,
                        local.minute,
                        schedule.sleep_end_hour,
                        schedule.sleep_end_minute,
                    );
                    if secs > 0 {
                        info!(
                            "Entering deep sleep for {} hours {} min",
                            secs / 3600,
                            (secs % 3600) / 60
                        );
                        power::enter_deep_sleep(&mut rtc, secs);
                    }
                }
            }
        }
    }
}

#[embassy_executor::task]
async fn net_task(mut runner: embassy_net::Runner<'static, WifiDevice<'static>>) -> ! {
    runner.run().await
}

#[embassy_executor::task]
async fn web_server_task_config(
    stack: &'static Stack<'static>,
    mut config_manager: ConfigManager,
    display_channel: &'static DisplayChannel,
) -> ! {
    let mut web_server = WebServer::new(
        &mut config_manager,
        ServerMode::Config,
        display_channel,
        stack,
    );
    web_server.run::<3, 1024, 1024>(stack).await
}

#[embassy_executor::task]
async fn web_server_task_setup(
    stack: &'static Stack<'static>,
    mut config_manager: ConfigManager,
    scan_results: heapless::Vec<esp_ink_dashboard::network::ScannedNetwork, 20>,
    display_channel: &'static DisplayChannel,
) -> ! {
    let mut web_server = WebServer::new(
        &mut config_manager,
        ServerMode::Setup { scan_results },
        display_channel,
        stack,
    );
    web_server.run::<3, 1024, 1024>(stack).await
}

#[embassy_executor::task]
async fn dhcp_server_task(stack: &'static Stack<'static>) -> ! {
    esp_ink_dashboard::network::dhcp_server::dhcp_server_task(stack).await
}

#[embassy_executor::task]
async fn dns_server_task(stack: &'static Stack<'static>) -> ! {
    esp_ink_dashboard::network::dns_server::dns_server_task(stack).await
}

#[embassy_executor::task]
async fn mdns_server_task(stack: &'static Stack<'static>) -> ! {
    esp_ink_dashboard::network::mdns_server::mdns_server_task(stack).await
}

#[embassy_executor::task]
async fn calendar_fetch_task(
    stack: &'static Stack<'static>,
    display_channel: &'static DisplayChannel,
) {
    use esp_ink_dashboard::network::HttpClient;
    use esp_ink_dashboard::services::{google_calendar, oauth};

    // Wait for network to settle before first fetch
    Timer::after(Duration::from_secs(10)).await;

    loop {
        // Create a fresh ConfigManager each iteration to read latest tokens
        let mut config_manager = match ConfigManager::new() {
            Ok(cm) => cm,
            Err(_) => {
                info!("Calendar: failed to init ConfigManager, retrying...");
                Timer::after(Duration::from_secs(60)).await;
                continue;
            }
        };

        let google_config = match config_manager.load_google() {
            Ok(c) if c.access_token.is_some() => c,
            _ => {
                info!("Calendar: no access token yet, waiting...");
                Timer::after(Duration::from_secs(60)).await;
                continue;
            }
        };

        let access_token = google_config.access_token.as_ref().unwrap();

        // Log full token so user can copy it for test_credentials.sh
        info!("Calendar: access_token={}", access_token.as_str());

        // Build timeMin from current clock so we only get future events
        let time_min = {
            let sntp = SNTP_TIME.lock(|cell| *cell.borrow());
            let sync_inst = SNTP_SYNC_INSTANT.lock(|cell| *cell.borrow());
            let current = match (sntp, sync_inst) {
                (Some(t), Some(inst)) => {
                    let elapsed = (embassy_time::Instant::now() - inst).as_secs();
                    Some(esp_ink_dashboard::network::SntpTime {
                        unix_secs: t.unix_secs + elapsed,
                    })
                }
                (Some(t), None) => Some(t),
                _ => None,
            };
            if let Some(t) = current {
                let tz = TZ_OFFSET_SECS.lock(|cell| *cell.borrow());
                let local = t.to_local(tz);
                let tz_hours = tz / 3600;
                let tz_mins = ((tz % 3600) / 60).unsigned_abs();
                let mut s = heapless::String::<32>::new();
                let _ = core::fmt::Write::write_fmt(
                    &mut s,
                    format_args!(
                        "{}-{:02}-{:02}T{:02}:{:02}:00{:+03}:{:02}",
                        local.year, local.month, local.day, local.hour, local.minute,
                        tz_hours, tz_mins
                    ),
                );
                s
            } else {
                heapless::String::new()
            }
        };
        let url =
            google_calendar::build_events_url(time_min.as_str(), google_calendar::MAX_RESULTS);

        let mut auth_value: heapless::String<600> = heapless::String::new();
        let _ = auth_value.push_str("Bearer ");
        let _ = auth_value.push_str(access_token.as_str());

        info!(
            "Calendar: fetching events, heap free={}",
            esp_alloc::HEAP.free()
        );

        let mut http_client = HttpClient::new(stack);
        let result = http_client
            .get(url.as_str(), &[("Authorization", auth_value.as_str())])
            .await;

        match result {
            Ok(resp) if resp.status == 200 => {
                let body_str = resp.body_as_str().unwrap_or("{}");
                match google_calendar::parse_events_response(body_str) {
                    Ok(events) => {
                        info!("Calendar: fetched {} events", events.len());
                        for (i, ev) in events.iter().enumerate() {
                            defmt::debug!(
                                "  event[{}]: title={} start={} end={} location={}",
                                i,
                                ev.title.as_str(),
                                ev.start_time.as_str(),
                                ev.end_time.as_str(),
                                ev.location.as_ref().map(|l| l.as_str()).unwrap_or("(none)")
                            );
                        }
                        CALENDAR_DATA.lock(|cell| {
                            *cell.borrow_mut() = Some(events);
                        });
                        // Record fetch time for "Last Updated" footer
                        let sntp = SNTP_TIME.lock(|cell| *cell.borrow());
                        let inst = SNTP_SYNC_INSTANT.lock(|cell| *cell.borrow());
                        if let (Some(t), Some(i)) = (sntp, inst) {
                            let elapsed = (embassy_time::Instant::now() - i).as_secs();
                            LAST_FETCH_TIME.lock(|cell| {
                                *cell.borrow_mut() = Some(esp_ink_dashboard::network::SntpTime {
                                    unix_secs: t.unix_secs + elapsed,
                                });
                            });
                        }
                        display_channel.try_send(()).ok();
                    }
                    Err(_) => {
                        let snippet_len = body_str.len().min(200);
                        error!(
                            "Calendar: parse failed, body[..{}]: {}",
                            snippet_len,
                            &body_str[..snippet_len]
                        );
                    }
                }
            }
            Ok(resp) if resp.status == 401 => {
                info!("Calendar: 401, refreshing access token...");
                if let Some(ref refresh_token) = google_config.refresh_token {
                    let refresh_body = oauth::build_refresh_body(
                        oauth::GOOGLE_CLIENT_ID,
                        oauth::GOOGLE_CLIENT_SECRET,
                        refresh_token.as_str(),
                    );

                    let mut http_client2 = HttpClient::new(stack);
                    let refresh_result = http_client2
                        .post(
                            oauth::TOKEN_URL,
                            &[("Content-Type", "application/x-www-form-urlencoded")],
                            refresh_body.as_bytes(),
                        )
                        .await;

                    match refresh_result {
                        Ok(rr) if rr.status == 200 => {
                            let body = rr.body_as_str().unwrap_or("{}");
                            match oauth::parse_token_response(body) {
                                Ok(oauth::TokenResult::Success {
                                    access_token: new_at,
                                    refresh_token: new_rt,
                                    expires_in,
                                }) => {
                                    let mut config = google_config.clone();
                                    let rt = if new_rt.is_empty() {
                                        None
                                    } else {
                                        Some(new_rt.as_str())
                                    };
                                    if config
                                        .set_tokens(new_at.as_str(), rt, expires_in, 0)
                                        .is_ok()
                                    {
                                        let _ = config_manager.save_google(&config);
                                        info!("Calendar: tokens refreshed, retrying fetch now");
                                        continue; // retry immediately with new tokens
                                    }
                                }
                                Ok(oauth::TokenResult::AccessDenied) => {
                                    error!("Calendar: token refresh access denied");
                                }
                                Ok(oauth::TokenResult::Error) => {
                                    error!("Calendar: token refresh returned error");
                                }
                                Err(_) => {
                                    error!("Calendar: failed to parse token refresh response");
                                }
                            }
                        }
                        _ => {
                            error!("Calendar: token refresh failed");
                        }
                    }
                } else {
                    error!("Calendar: no refresh token available");
                }
            }
            Ok(resp) => {
                let body_str = resp.body_as_str().unwrap_or("");
                let snippet_len = body_str.len().min(200);
                error!(
                    "Calendar: HTTP {}, body[..{}]: {}",
                    resp.status,
                    snippet_len,
                    &body_str[..snippet_len]
                );
            }
            Err(e) => {
                error!("Calendar: network error: {:?}", e);
                Timer::after(Duration::from_secs(15)).await;
                continue;
            }
        }

        // Sleep for the configured update interval
        let interval_mins = config_manager
            .load_schedule()
            .map(|s| s.update_interval_minutes)
            .unwrap_or(10);
        Timer::after(Duration::from_secs(interval_mins as u64 * 60)).await;
    }
}

#[embassy_executor::task]
async fn tasks_fetch_task(
    stack: &'static Stack<'static>,
    display_channel: &'static DisplayChannel,
) {
    use esp_ink_dashboard::network::HttpClient;
    use esp_ink_dashboard::services::google_tasks;

    // Stagger behind calendar fetch to avoid concurrent TLS handshakes
    Timer::after(Duration::from_secs(20)).await;

    loop {
        let mut config_manager = match ConfigManager::new() {
            Ok(cm) => cm,
            Err(_) => {
                info!("Tasks: failed to init ConfigManager, retrying...");
                Timer::after(Duration::from_secs(60)).await;
                continue;
            }
        };

        let google_config = match config_manager.load_google() {
            Ok(c) if c.access_token.is_some() => c,
            _ => {
                info!("Tasks: no access token yet, waiting...");
                Timer::after(Duration::from_secs(60)).await;
                continue;
            }
        };

        let access_token = google_config.access_token.as_ref().unwrap();
        let url = google_tasks::build_tasks_url(google_tasks::MAX_RESULTS);

        let mut auth_value: heapless::String<600> = heapless::String::new();
        let _ = auth_value.push_str("Bearer ");
        let _ = auth_value.push_str(access_token.as_str());

        info!(
            "Tasks: fetching, heap free={}",
            esp_alloc::HEAP.free()
        );

        let mut http_client = HttpClient::new(stack);
        let result = http_client
            .get(url.as_str(), &[("Authorization", auth_value.as_str())])
            .await;

        match result {
            Ok(resp) if resp.status == 200 => {
                let body_str = resp.body_as_str().unwrap_or("{}");
                match google_tasks::parse_tasks_response(body_str) {
                    Ok(tasks) => {
                        info!("Tasks: fetched {} tasks", tasks.len());
                        for (i, task) in tasks.iter().enumerate() {
                            info!(
                                "  task[{}]: title={} due={}",
                                i,
                                task.title.as_str(),
                                task.due_date.as_ref().map(|d| d.as_str()).unwrap_or("(none)")
                            );
                        }
                        TASKS_DATA.lock(|cell| {
                            *cell.borrow_mut() = Some(tasks);
                        });
                        let sntp = SNTP_TIME.lock(|cell| *cell.borrow());
                        let inst = SNTP_SYNC_INSTANT.lock(|cell| *cell.borrow());
                        if let (Some(t), Some(i)) = (sntp, inst) {
                            let elapsed = (embassy_time::Instant::now() - i).as_secs();
                            LAST_FETCH_TIME.lock(|cell| {
                                *cell.borrow_mut() = Some(esp_ink_dashboard::network::SntpTime {
                                    unix_secs: t.unix_secs + elapsed,
                                });
                            });
                        }
                        display_channel.try_send(()).ok();
                    }
                    Err(_) => {
                        let snippet_len = body_str.len().min(200);
                        error!(
                            "Tasks: parse failed, body[..{}]: {}",
                            snippet_len,
                            &body_str[..snippet_len]
                        );
                    }
                }
            }
            Ok(resp) if resp.status == 401 => {
                info!("Tasks: 401 unauthorized (token may need tasks.readonly scope)");
            }
            Ok(resp) => {
                let body_str = resp.body_as_str().unwrap_or("");
                let snippet_len = body_str.len().min(200);
                error!(
                    "Tasks: HTTP {}, body[..{}]: {}",
                    resp.status,
                    snippet_len,
                    &body_str[..snippet_len]
                );
            }
            Err(e) => {
                error!("Tasks: network error: {:?}", e);
                Timer::after(Duration::from_secs(15)).await;
                continue;
            }
        }

        let interval_mins = config_manager
            .load_schedule()
            .map(|s| s.update_interval_minutes)
            .unwrap_or(10);
        Timer::after(Duration::from_secs(interval_mins as u64 * 60)).await;
    }
}

#[embassy_executor::task]
async fn weather_fetch_task(
    stack: &'static Stack<'static>,
    display_channel: &'static DisplayChannel,
) {
    use esp_ink_dashboard::network::HttpClient;
    use esp_ink_dashboard::services::weather;

    // Stagger: 30s after boot (calendar=10s, tasks=20s)
    Timer::after(Duration::from_secs(30)).await;

    loop {
        let mut config_manager = match ConfigManager::new() {
            Ok(cm) => cm,
            Err(_) => {
                info!("Weather: failed to init ConfigManager, retrying...");
                Timer::after(Duration::from_secs(60)).await;
                continue;
            }
        };

        let weather_config = match config_manager.load_weather() {
            Ok(c) if c.is_valid() => c,
            _ => {
                info!("Weather: no API key/location configured, waiting...");
                Timer::after(Duration::from_secs(60)).await;
                continue;
            }
        };

        let api_key = weather_config.api_key.as_str();
        let location = weather_config.location.as_str();

        info!(
            "Weather: fetching, heap free={}",
            esp_alloc::HEAP.free()
        );

        // 1. Fetch current weather
        let current_url = weather::build_current_url(location, api_key);
        let mut http_client = HttpClient::new(stack);
        let current_result = http_client.get(current_url.as_str(), &[]).await;

        let mut weather_data = match current_result {
            Ok(resp) if resp.status == 200 => {
                let body = resp.body_as_str().unwrap_or("{}");
                match weather::parse_current_response(body) {
                    Ok(w) => {
                        info!(
                            "Weather: {}C, {}, humidity {}%",
                            w.temperature,
                            w.condition.as_str(),
                            w.humidity
                        );
                        w
                    }
                    Err(_) => {
                        let snippet_len = body.len().min(200);
                        error!(
                            "Weather: current parse failed, body[..{}]: {}",
                            snippet_len,
                            &body[..snippet_len]
                        );
                        Timer::after(Duration::from_secs(60)).await;
                        continue;
                    }
                }
            }
            Ok(resp) => {
                error!("Weather: current HTTP {}", resp.status);
                Timer::after(Duration::from_secs(60)).await;
                continue;
            }
            Err(e) => {
                error!("Weather: current network error: {:?}", e);
                Timer::after(Duration::from_secs(15)).await;
                continue;
            }
        };

        // 2. Fetch forecast (sequential to avoid concurrent TLS)
        let forecast_url = weather::build_forecast_url(location, api_key);
        let mut http_client2 = HttpClient::new(stack);
        let forecast_result = http_client2.get(forecast_url.as_str(), &[]).await;

        match forecast_result {
            Ok(resp) if resp.status == 200 => {
                let body = resp.body_as_str().unwrap_or("{}");
                weather::update_weather_from_forecast(&mut weather_data, body);
                info!(
                    "Weather: forecast min={}C max={}C pop={}%",
                    weather_data.temp_min, weather_data.temp_max, weather_data.pop_percent
                );
            }
            Ok(resp) => {
                error!("Weather: forecast HTTP {}", resp.status);
            }
            Err(e) => {
                error!("Weather: forecast network error: {:?}", e);
            }
        }

        // 3. Store and signal display (non-blocking)
        TZ_OFFSET_SECS.lock(|cell| {
            *cell.borrow_mut() = weather_data.timezone_offset_secs;
        });
        WEATHER_DATA.lock(|cell| {
            *cell.borrow_mut() = Some(weather_data);
        });
        let sntp = SNTP_TIME.lock(|cell| *cell.borrow());
        let inst = SNTP_SYNC_INSTANT.lock(|cell| *cell.borrow());
        if let (Some(t), Some(i)) = (sntp, inst) {
            let elapsed = (embassy_time::Instant::now() - i).as_secs();
            LAST_FETCH_TIME.lock(|cell| {
                *cell.borrow_mut() = Some(esp_ink_dashboard::network::SntpTime {
                    unix_secs: t.unix_secs + elapsed,
                });
            });
        }
        display_channel.try_send(()).ok();

        // 4. Sleep for configured interval
        let interval_mins = config_manager
            .load_schedule()
            .map(|s| s.update_interval_minutes)
            .unwrap_or(10);
        Timer::after(Duration::from_secs(interval_mins as u64 * 60)).await;
    }
}

#[cfg(feature = "live-clock")]
#[embassy_executor::task]
async fn clock_update_task(display_channel: &'static DisplayChannel) {
    // Wait 60s initially (let boot + first data fetch complete)
    Timer::after(Duration::from_secs(60)).await;
    loop {
        Timer::after(Duration::from_secs(60)).await;
        display_channel.try_send(()).ok();
    }
}

#[embassy_executor::task]
async fn system_stats_task(stack: &'static Stack<'static>) -> ! {
    let boot = embassy_time::Instant::now();
    // Let boot + first fetch cycle complete before first log
    Timer::after(Duration::from_secs(120)).await;
    loop {
        let up = boot.elapsed().as_secs();
        let heap_free = esp_alloc::HEAP.free();
        let heap_used = esp_alloc::HEAP.used();
        let link_up = stack.is_link_up();
        let has_ip = stack.config_v4().is_some();
        info!(
            "[STATS] up={}h{}m heap_used={} heap_free={} link={} ip={}",
            up / 3600,
            (up % 3600) / 60,
            heap_used,
            heap_free,
            link_up,
            has_ip,
        );
        Timer::after(Duration::from_secs(300)).await;
    }
}
