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

extern crate alloc;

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

            static STA_STACK_RESOURCES: StaticCell<StackResources<3>> = StaticCell::new();
            let stack_resources = STA_STACK_RESOURCES.init(StackResources::<3>::new());

            let (stack, runner) =
                embassy_net::new(interfaces.sta, net_config, stack_resources, seed);

            info!("STA network stack created");

            // Spawn network task
            spawner.spawn(net_task(runner)).unwrap();
            info!("Network task spawned");

            // Spawn web server in Config mode
            static STA_STACK_CELL: StaticCell<Stack> = StaticCell::new();
            let stack_ref = STA_STACK_CELL.init(stack);
            spawner
                .spawn(web_server_task_config(stack_ref, config_manager))
                .unwrap();
            info!("Web server task spawned (Config mode)");
        }
        Err(_) => {
            // ---- AP MODE: No WiFi config, start provisioning ----
            info!("No WiFi config found - starting AP mode for provisioning");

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
                "Connect to WiFi: {:?}",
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
