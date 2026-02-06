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
use esp_ink_dashboard::storage::ConfigManager;
use esp_ink_dashboard::web::server::WebServer;
use esp_ink_dashboard::{network::WiFiManager, storage::WiFiConfig};
use {esp_backtrace as _, esp_println as _};

// Network stack imports
use embassy_net::{Config as NetConfig, Stack, StackResources};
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

    // Initialize WiFi manager and attempt to connect BEFORE creating network stack
    // This reduces heap fragmentation since network stack allocates buffers
    let mut wifi_manager = WiFiManager::new(wifi_controller);

    // Log heap stats before WiFi connect
    let stats = esp_alloc::HEAP.stats();
    info!("Heap before WiFi connect: {}", stats);

    // Check internal memory specifically (what esp-wifi uses)
    let internal_free = esp_alloc::HEAP.free_caps(esp_alloc::MemoryCapability::Internal.into());
    info!("Internal memory free: {} bytes", internal_free);

    // Try to load WiFi config and connect
    match config_manager.load_wifi() {
        Ok(wifi_config) => {
            info!("Found saved WiFi config, attempting to connect...");
            match wifi_manager.connect(&wifi_config).await {
                Ok(_) => {
                    info!("WiFi connected successfully!");
                }
                Err(e) => {
                    info!("Failed to connect to WiFi: {:?}", e);
                    info!("Please configure WiFi via web interface");
                }
            }
        }
        Err(_) => {
            info!("No WiFi config found - please configure via web interface");
        }
    }

    // Create network stack configuration (DHCP)
    let net_config = NetConfig::dhcpv4(Default::default());

    // Create network stack resources
    static STACK_RESOURCES: StaticCell<StackResources<3>> = StaticCell::new();
    let stack_resources = STACK_RESOURCES.init(StackResources::<3>::new());

    let (stack, runner) = embassy_net::new(interfaces.sta, net_config, stack_resources, seed);

    info!("Network stack created");

    // Spawn network task
    spawner.spawn(net_task(runner)).unwrap();
    info!("Network task spawned");

    // Spawn web server task (convert stack to static reference)
    static STACK_CELL: StaticCell<Stack> = StaticCell::new();
    let stack_ref = STACK_CELL.init(stack);
    spawner
        .spawn(web_server_task(stack_ref, config_manager))
        .unwrap();
    info!("Web server task spawned");

    // Main loop - just keep alive for now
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
async fn web_server_task(stack: &'static Stack<'static>, mut config_manager: ConfigManager) -> ! {
    let mut web_server = WebServer::new(&mut config_manager);
    web_server.run::<3, 1024, 1024>(stack).await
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
