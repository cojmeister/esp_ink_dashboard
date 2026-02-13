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
use esp_ink_dashboard::web::server::{DisplayChannel, WebServer};
use esp_ink_dashboard::web::ServerMode;
use {esp_println as _, esp_backtrace as _};

// Channel for web server to signal display updates
static DISPLAY_CHANNEL: DisplayChannel = DisplayChannel::new();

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

    // ESP32-C6 has ~512KB unified HP-SRAM (no split dram2_seg like ESP32)
    // 240KB heap (WiFi ~70KB + TLS ~31KB + display ~15KB + headroom);
    // remaining RAM goes to the main thread stack (~63KB with header_buf on heap),
    // enough for TLS P-256 ECDHE crypto (deeply nested).
    esp_alloc::heap_allocator!(size: 240 * 1024);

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

    // Main loop - heartbeat + listen for display update signals from web server
    loop {
        match embassy_time::with_timeout(Duration::from_secs(60), DISPLAY_CHANNEL.receive()).await {
            Ok(()) => {
                info!("Config saved - updating display to Dashboard Ready");
                {
                    let buf = display.display_buffer_mut();
                    let mut renderer = Renderer::new(
                        buf,
                        weact_studio_epd::Color::Black,
                        weact_studio_epd::Color::White,
                    );
                    screens::render_dashboard_ready(&mut renderer);
                }
                display.update().expect("Display update failed");
                info!("Display updated");
            }
            Err(_) => {
                info!("Heartbeat - system running");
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
