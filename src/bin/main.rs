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
use esp_ink_dashboard::network::WiFiManager;
use esp_ink_dashboard::services::weather::Weather;
use esp_ink_dashboard::storage::{ConfigManager, ScheduleConfig, WiFiConfig};
use esp_ink_dashboard::web::server::WebServer;
use heapless::{String, Vec};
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

    esp_alloc::heap_allocator!(size: 64 * 1024);

    let timer0 = TimerGroup::new(peripherals.TIMG1);
    let timer1 = TimerGroup::new(peripherals.TIMG0);
    esp_hal_embassy::init(timer0.timer0);

    info!("Embassy initialized!");

    // Initialize WiFi early (before other peripherals)
    let mut rng = esp_hal::rng::Rng::new(peripherals.RNG);
    let seed = rng.random() as u64;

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
async fn web_server_task(
    stack: &'static Stack<'static>,
    config_manager: &'static mut ConfigManager,
) -> ! {
    let mut web_server = WebServer::new(config_manager);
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
