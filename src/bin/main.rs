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
use esp_hal::timer::timg::TimerGroup;
use esp_ink_dashboard::network::WiFiManager;
use esp_ink_dashboard::storage::ConfigManager;
use esp_ink_dashboard::web::server::WebServer;
use esp_ink_dashboard::web::ServerMode;
use {esp_backtrace as _, esp_println as _};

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
use esp_ink_dashboard::display::renderer::{FontSize, Renderer, TextAlignment};
use weact_studio_epd::graphics::DisplayRotation;

extern crate alloc;
use alloc::boxed::Box;

// QR code bitmaps (150×150, 1-bit packed, 2850 bytes each)
const AP_WIFI_QR: &[u8] = include_bytes!("../../resources/ap_wifi_qr_150.raw");
const STA_LOCAL_QR: &[u8] = include_bytes!("../../resources/sta_local_qr_150.raw");
const QR_SIZE: u32 = 150;

// This creates a default app-descriptor required by the esp-idf bootloader.
// For more information see: <https://docs.espressif.com/projects/esp-idf/en/stable/esp32/api-reference/system/app_image_format.html#application-description>
esp_bootloader_esp_idf::esp_app_desc!();

#[esp_hal_embassy::main]
async fn main(spawner: Spawner) {
    let config = esp_hal::Config::default().with_cpu_clock(CpuClock::max());
    let peripherals = esp_hal::init(config);

    // Use 72KB in main DRAM + 64KB in dram2_seg for larger heap
    // This avoids linker errors while providing more memory
    esp_alloc::heap_allocator!(size: 72 * 1024);
    // Add dram2 segment (otherwise unused) - this provides ~64KB extra
    esp_alloc::heap_allocator!(#[link_section = ".dram2_uninit"] size: 64 * 1024);

    let timer0 = TimerGroup::new(peripherals.TIMG1);
    let timer1 = TimerGroup::new(peripherals.TIMG0);
    esp_hal_embassy::init(timer0.timer0);

    defmt::debug!("Embassy initialized!");

    // ---- Initialize display (before WiFi to show status early) ----
    info!("Initializing display...");
    let spi = Spi::new(peripherals.SPI2, SpiConfig::default())
        .expect("SPI init failed")
        .with_sck(peripherals.GPIO18)
        .with_mosi(peripherals.GPIO23);

    let cs = Output::new(peripherals.GPIO5, Level::High, OutputConfig::default());
    let dc = Output::new(peripherals.GPIO17, Level::Low, OutputConfig::default());
    let rst = Output::new(peripherals.GPIO16, Level::High, OutputConfig::default());
    let busy = Input::new(peripherals.GPIO4, InputConfig::default());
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

            match wifi_manager.connect(&wifi_config).await {
                Ok(_) => {
                    info!("WiFi connected successfully!");
                }
                Err(e) => {
                    info!("Failed to connect to WiFi: {:?}", e);
                    info!("Continuing with web server for reconfiguration...");
                }
            }

            // Create network stack with DHCP
            let net_config = NetConfig::dhcpv4(Default::default());

            static STA_STACK_RESOURCES: StaticCell<StackResources<4>> = StaticCell::new();
            let stack_resources = STA_STACK_RESOURCES.init(StackResources::<4>::new());

            let (stack, runner) =
                embassy_net::new(interfaces.sta, net_config, stack_resources, seed);

            info!("STA network stack created");

            // Spawn network task
            spawner.spawn(net_task(runner)).unwrap();
            info!("Network task spawned");

            static STA_STACK_CELL: StaticCell<Stack> = StaticCell::new();
            let stack_ref = STA_STACK_CELL.init(stack);

            // Wait for DHCP before rendering (need IP for the display)
            info!("Waiting for DHCP...");
            loop {
                if stack_ref.config_v4().is_some() {
                    break;
                }
                Timer::after(Duration::from_millis(100)).await;
            }
            let ip_config = stack_ref.config_v4().unwrap();
            let ip_addr = ip_config.address.address();
            info!("DHCP assigned IP: {}", ip_addr);

            // Determine boot state: STA complete or STA incomplete
            let setup_complete = config_manager.load_google().is_ok()
                || config_manager.load_weather().is_ok()
                || config_manager.load_commute().is_ok();

            // Render boot screen
            {
                let buf = display.display_buffer_mut();
                let mut renderer = Renderer::new(
                    buf,
                    weact_studio_epd::Color::Black,
                    weact_studio_epd::Color::White,
                );
                renderer.clear();

                if setup_complete {
                    // STA complete: dashboard placeholder
                    renderer.draw_text_aligned(
                        "Dashboard Ready",
                        200,
                        120,
                        FontSize::Large,
                        TextAlignment::Center,
                    );
                    renderer.draw_text_aligned(
                        "Waiting for data...",
                        200,
                        150,
                        FontSize::Medium,
                        TextAlignment::Center,
                    );
                } else {
                    // STA incomplete: show .local QR + IP
                    renderer.draw_bitmap(125, 10, QR_SIZE, QR_SIZE, STA_LOCAL_QR);
                    renderer.draw_text_aligned(
                        "Setup Required",
                        200,
                        170,
                        FontSize::Large,
                        TextAlignment::Center,
                    );
                    renderer.draw_text_aligned(
                        "http://ink-dashboard.local",
                        200,
                        195,
                        FontSize::Medium,
                        TextAlignment::Center,
                    );
                    // Format IP address
                    let octets = ip_addr.octets();
                    let mut ip_str = heapless::String::<32>::new();
                    let _ = core::fmt::Write::write_fmt(
                        &mut ip_str,
                        format_args!(
                            "IP: {}.{}.{}.{}",
                            octets[0], octets[1], octets[2], octets[3]
                        ),
                    );
                    renderer.draw_text_aligned(
                        &ip_str,
                        200,
                        220,
                        FontSize::Small,
                        TextAlignment::Center,
                    );
                }
            }
            display.update().expect("Display update failed");
            info!("Boot screen rendered");

            // Spawn mDNS responder
            spawner.spawn(mdns_server_task(stack_ref)).unwrap();
            info!("mDNS responder task spawned");

            // Spawn web server in Config mode
            spawner
                .spawn(web_server_task_config(stack_ref, config_manager))
                .unwrap();
            info!("Web server task spawned (Config mode)");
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
                renderer.clear();
                renderer.draw_bitmap(125, 10, QR_SIZE, QR_SIZE, AP_WIFI_QR);
                renderer.draw_text_aligned(
                    "Scan to connect",
                    200,
                    170,
                    FontSize::Large,
                    TextAlignment::Center,
                );
                renderer.draw_text_aligned(
                    "Network: ESP32-Dashboard",
                    200,
                    195,
                    FontSize::Medium,
                    TextAlignment::Center,
                );
                renderer.draw_text_aligned(
                    "Then visit: http://192.168.4.1",
                    200,
                    220,
                    FontSize::Small,
                    TextAlignment::Center,
                );
            }
            display.update().expect("Display update failed");
            info!("AP boot screen rendered");

            // Scan for networks first (requires temporary STA mode)
            let scan_results = wifi_manager.scan_networks().unwrap_or_else(|e| {
                defmt::warn!("WiFi scan failed: {:?}, continuing without scan results", e);
                heapless::Vec::new()
            });

            // Now start AP mode
            wifi_manager.start_ap().expect("Failed to start AP mode");

            info!("Scan complete, found {} networks", scan_results.len());

            // Create network stack with static IP for AP mode
            let net_config = NetConfig::ipv4_static(StaticConfigV4 {
                address: Ipv4Cidr::new(Ipv4Address::new(192, 168, 4, 1), 24),
                gateway: None,
                dns_servers: heapless::Vec::new(),
            });

            static AP_STACK_RESOURCES: StaticCell<StackResources<3>> = StaticCell::new();
            let stack_resources = AP_STACK_RESOURCES.init(StackResources::<3>::new());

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

    // Main loop - just keep alive
    loop {
        Timer::after(Duration::from_secs(60)).await;
        info!("Heartbeat - system running");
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
) -> ! {
    let mut web_server = WebServer::new(&mut config_manager, ServerMode::Config);
    web_server.run::<3, 1024, 1024>(stack).await
}

#[embassy_executor::task]
async fn web_server_task_setup(
    stack: &'static Stack<'static>,
    mut config_manager: ConfigManager,
    scan_results: heapless::Vec<esp_ink_dashboard::network::ScannedNetwork, 20>,
) -> ! {
    let mut web_server = WebServer::new(&mut config_manager, ServerMode::Setup { scan_results });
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
