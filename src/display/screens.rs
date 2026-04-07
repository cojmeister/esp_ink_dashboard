// Boot screen rendering functions for the e-ink display
//
// Extracted from main.rs to reduce cognitive complexity and allow host testing.

use crate::display::icons;
use crate::display::renderer::{truncate_text, FontSize, Renderer, TextAlignment};
use crate::layout::{CalendarEvent, DashboardData, Task};
use crate::services::weather::Weather;
use crate::storage::WeatherDisplayMode;
use embedded_graphics::{draw_target::DrawTarget, pixelcolor::PixelColor};

const AP_WIFI_QR: &[u8] = include_bytes!("../../resources/ap_wifi_qr_150.raw");
const STA_LOCAL_QR: &[u8] = include_bytes!("../../resources/sta_local_qr_150.raw");
const QR_SIZE: u32 = 150;

// ── Layout constants ───────────────────────────────────────────────────

const DISPLAY_WIDTH: i32 = 400;

// Header
const MARGIN: i32 = 4;
const HEADER_Y: i32 = 4;
const HEADER_LINE_Y: i32 = 22;

// Events section (top 2/3, below header)
const EVENTS_START_Y: i32 = 28;
const EVENT_ROW_HEIGHT: i32 = 18;
const EVENT_COUNT: usize = 5;

// Event columns: TIME | SUMMARY | LOCATION (right-aligned) (Small font = 6px/char)
const SMALL_CHAR_W: u32 = 6;
const TIME_COL_X: i32 = MARGIN;
const TIME_COL_WIDTH: i32 = 36; // "09:00" = 30px + 6px gap
const SUMMARY_COL_X: i32 = TIME_COL_X + TIME_COL_WIDTH;
const PLACE_MAX_CHARS: usize = 15;
const PLACE_COL_WIDTH: i32 = (PLACE_MAX_CHARS as i32) * (SMALL_CHAR_W as i32) + SMALL_CHAR_W as i32;
// Summary width when location present vs absent
const SUMMARY_MAX_WITH_LOC: u32 = (DISPLAY_WIDTH - SUMMARY_COL_X - PLACE_COL_WIDTH - MARGIN) as u32;
const SUMMARY_MAX_NO_LOC: u32 = (DISPLAY_WIDTH - SUMMARY_COL_X - MARGIN) as u32;
// Location right-aligned at display edge
const PLACE_RIGHT_X: i32 = DISPLAY_WIDTH - MARGIN;

// Bottom third
const BOTTOM_Y: i32 = 186;
const BOTTOM_MID_X: i32 = 200;

// Weather sparse (bottom-left, centered)
const WEATHER_ICON_X: i32 = (BOTTOM_MID_X - icons::WEATHER_ICON_SIZE as i32) / 2;
const WEATHER_ICON_Y: i32 = BOTTOM_Y + 8;
const WEATHER_CONDITION_Y: i32 = WEATHER_ICON_Y + icons::WEATHER_ICON_SIZE as i32 + 4;
const WEATHER_TEMP_Y: i32 = WEATHER_CONDITION_Y + 14;

// Weather dense (bottom-left)
const DENSE_X: i32 = MARGIN;
const DENSE_Y: i32 = BOTTOM_Y + 6;
const DENSE_ROW_H: i32 = 22;

// Tasks (bottom-right)
const TASKS_X: i32 = BOTTOM_MID_X + MARGIN;
const TASKS_Y: i32 = BOTTOM_Y + 6;
const TASK_ROW_H: i32 = 16;
const TASK_CB_SIZE: u32 = 8;
const TASK_MAX_COUNT: usize = 5;

// Footer
const FOOTER_LINE_Y: i32 = 286;
const FOOTER_TEXT_Y: i32 = 289;

// ── Boot screens ───────────────────────────────────────────────────────

/// Render the AP mode boot screen: QR code + network name + instructions
pub fn render_ap_screen<D, C>(renderer: &mut Renderer<D, C>, ap_ssid: &str)
where
    D: DrawTarget<Color = C>,
    C: PixelColor,
{
    renderer.clear();
    renderer.draw_bitmap(125, 10, QR_SIZE, QR_SIZE, AP_WIFI_QR);
    renderer.draw_text_aligned(
        "Scan to connect",
        200,
        170,
        FontSize::Large,
        TextAlignment::Center,
    );

    let mut network_line = heapless::String::<64>::new();
    let _ = core::fmt::Write::write_fmt(&mut network_line, format_args!("Network: {}", ap_ssid));
    renderer.draw_text_aligned(
        &network_line,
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

/// Render the STA mode setup screen: QR code + .local URL + IP address
pub fn render_sta_setup_screen<D, C>(renderer: &mut Renderer<D, C>, ip_octets: [u8; 4])
where
    D: DrawTarget<Color = C>,
    C: PixelColor,
{
    renderer.clear();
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

    let mut ip_str = heapless::String::<32>::new();
    let _ = core::fmt::Write::write_fmt(
        &mut ip_str,
        format_args!(
            "IP: {}.{}.{}.{}",
            ip_octets[0], ip_octets[1], ip_octets[2], ip_octets[3]
        ),
    );
    renderer.draw_text_aligned(&ip_str, 200, 220, FontSize::Small, TextAlignment::Center);
}

/// Render the connection-failed screen: SSID that failed + reboot notice
pub fn render_connection_failed_screen<D, C>(renderer: &mut Renderer<D, C>, ssid: &str)
where
    D: DrawTarget<Color = C>,
    C: PixelColor,
{
    renderer.clear();
    renderer.draw_text_aligned(
        "Connection Failed",
        200,
        100,
        FontSize::Large,
        TextAlignment::Center,
    );

    let mut line = heapless::String::<64>::new();
    let _ = core::fmt::Write::write_fmt(&mut line, format_args!("Could not connect to: {}", ssid));
    renderer.draw_text_aligned(&line, 200, 140, FontSize::Medium, TextAlignment::Center);

    renderer.draw_text_aligned(
        "Rebooting to setup...",
        200,
        175,
        FontSize::Small,
        TextAlignment::Center,
    );
}

/// Render the dashboard-ready placeholder screen
pub fn render_dashboard_ready<D, C>(renderer: &mut Renderer<D, C>)
where
    D: DrawTarget<Color = C>,
    C: PixelColor,
{
    renderer.clear();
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
}

// ── Main dashboard ─────────────────────────────────────────────────────

/// Render the main dashboard with events, weather, and tasks.
pub fn render_dashboard<D, C>(
    renderer: &mut Renderer<D, C>,
    data: &DashboardData,
    weather_mode: WeatherDisplayMode,
    in_sleep_window: bool,
) where
    D: DrawTarget<Color = C>,
    C: PixelColor,
{
    renderer.clear();

    // Header: date on left, time on right
    let date_str = data.datetime.format_date();
    let time_str = data.datetime.format_time();
    renderer.draw_text(date_str.as_str(), MARGIN, HEADER_Y, FontSize::Medium);
    renderer.draw_text_aligned(
        time_str.as_str(),
        DISPLAY_WIDTH - MARGIN,
        HEADER_Y,
        FontSize::Medium,
        TextAlignment::Right,
    );
    // Moon icon to the left of time when in sleep window
    if in_sleep_window {
        // "HH:MM" = 5 chars * 9px = 45px, right-aligned at 396px → starts at 351px
        // Place 16x16 icon at 351 - 4(gap) - 16 = 331
        renderer.draw_bitmap(
            DISPLAY_WIDTH - MARGIN - 45 - 4 - icons::MOON_ICON_SIZE as i32,
            HEADER_Y,
            icons::MOON_ICON_SIZE,
            icons::MOON_ICON_SIZE,
            icons::ICON_MOON,
        );
    }
    renderer.draw_line(0, HEADER_LINE_Y, DISPLAY_WIDTH, HEADER_LINE_Y);

    // Events area
    render_events_section(renderer, &data.calendar_events);

    // Horizontal divider
    renderer.draw_line(0, BOTTOM_Y, DISPLAY_WIDTH, BOTTOM_Y);
    // Vertical divider
    renderer.draw_line(BOTTOM_MID_X, BOTTOM_Y, BOTTOM_MID_X, FOOTER_LINE_Y);

    // Bottom-left: weather
    match (&data.weather, weather_mode) {
        (Some(w), WeatherDisplayMode::Sparse) => render_weather_sparse(renderer, w),
        (Some(w), WeatherDisplayMode::Dense) => {
            render_weather_dense(renderer, w, data.datetime.hour)
        }
        (None, _) => {
            renderer.draw_text_aligned(
                "No weather",
                BOTTOM_MID_X / 2,
                BOTTOM_Y + 40,
                FontSize::Small,
                TextAlignment::Center,
            );
        }
    }

    // Bottom-right: tasks
    render_tasks_section(renderer, &data.tasks);

    // Footer: last updated time
    renderer.draw_line(0, FOOTER_LINE_Y, DISPLAY_WIDTH, FOOTER_LINE_Y);
    let update_time = data.last_update.format_time();
    let mut footer_text: heapless::String<32> = heapless::String::new();
    let _ = core::fmt::write(
        &mut footer_text,
        format_args!("Last Updated: {}", update_time.as_str()),
    );
    renderer.draw_text_aligned(
        footer_text.as_str(),
        DISPLAY_WIDTH / 2,
        FOOTER_TEXT_Y,
        FontSize::Small,
        TextAlignment::Center,
    );
}

// ── Section renderers ──────────────────────────────────────────────────

fn render_events_section<D, C>(renderer: &mut Renderer<D, C>, events: &[CalendarEvent])
where
    D: DrawTarget<Color = C>,
    C: PixelColor,
{
    if events.is_empty() {
        renderer.draw_text_aligned(
            "No upcoming events",
            DISPLAY_WIDTH / 2,
            BOTTOM_Y / 2,
            FontSize::Medium,
            TextAlignment::Center,
        );
        return;
    }

    let place_max_px = (PLACE_MAX_CHARS as u32) * SMALL_CHAR_W;

    let mut y = EVENTS_START_Y;
    for event in events.iter().take(EVENT_COUNT) {
        // Check if location has any non-whitespace content
        let has_location = event
            .location
            .as_ref()
            .map(|loc| loc.as_str().bytes().any(|b| b != b' '))
            .unwrap_or(false);

        // Time column
        renderer.draw_text(event.start_time.as_str(), TIME_COL_X, y, FontSize::Small);

        // Summary column — extends further when no location
        let summary_max = if has_location {
            SUMMARY_MAX_WITH_LOC
        } else {
            SUMMARY_MAX_NO_LOC
        };
        let summary = truncate_text(event.title.as_str(), summary_max, FontSize::Small);
        renderer.draw_text(summary.as_str(), SUMMARY_COL_X, y, FontSize::Small);

        // Location right-aligned (only if non-empty)
        if has_location {
            let loc = event.location.as_ref().unwrap();
            let place = truncate_text(loc.as_str(), place_max_px, FontSize::Small);
            renderer.draw_text_aligned(
                place.as_str(),
                PLACE_RIGHT_X,
                y,
                FontSize::Small,
                TextAlignment::Right,
            );
        }

        y += EVENT_ROW_HEIGHT;
    }
}

fn render_weather_sparse<D, C>(renderer: &mut Renderer<D, C>, weather: &Weather)
where
    D: DrawTarget<Color = C>,
    C: PixelColor,
{
    // Icon centered
    if let Some(icon_data) = icons::weather_icon(weather.condition.as_str()) {
        renderer.draw_bitmap(
            WEATHER_ICON_X,
            WEATHER_ICON_Y,
            icons::WEATHER_ICON_SIZE,
            icons::WEATHER_ICON_SIZE,
            icon_data,
        );
    }

    // Condition text centered below icon
    let cond = truncate_text(
        weather.condition.as_str(),
        (BOTTOM_MID_X - 8) as u32,
        FontSize::Small,
    );
    renderer.draw_text_aligned(
        cond.as_str(),
        BOTTOM_MID_X / 2,
        WEATHER_CONDITION_Y,
        FontSize::Small,
        TextAlignment::Center,
    );

    // Temperature centered below condition
    let mut temp_str = heapless::String::<16>::new();
    let _ = core::fmt::Write::write_fmt(&mut temp_str, format_args!("{}C", weather.temperature));
    renderer.draw_text_aligned(
        temp_str.as_str(),
        BOTTOM_MID_X / 2,
        WEATHER_TEMP_Y,
        FontSize::Small,
        TextAlignment::Center,
    );
}

fn render_weather_dense<D, C>(renderer: &mut Renderer<D, C>, weather: &Weather, current_hour: u8)
where
    D: DrawTarget<Color = C>,
    C: PixelColor,
{
    // All text in Small font (6x10) for consistency and alignment.
    // Labels are drawn twice (offset by 1px) for a faux-bold effect.
    let label_x = DENSE_X;
    // Label width: 6 chars * 6px = 36px, plus gap
    let val_x = DENSE_X + 42;
    let val_max_w = (BOTTOM_MID_X - val_x - MARGIN) as u32;
    let mut y = DENSE_Y;

    // Row 1: Temp: 18C (H:22 L:14)
    // Faux-bold label: draw twice offset by 1px
    renderer.draw_text("Temp:", label_x, y, FontSize::Small);
    renderer.draw_text("Temp:", label_x + 1, y, FontSize::Small);
    let mut val = heapless::String::<48>::new();
    let _ = core::fmt::Write::write_fmt(
        &mut val,
        format_args!(
            "{}C (H:{} L:{})",
            weather.temperature, weather.temp_max, weather.temp_min
        ),
    );
    renderer.draw_text(val.as_str(), val_x, y, FontSize::Small);
    y += DENSE_ROW_H;

    // Row 2: Cond: Partly Cloudy
    renderer.draw_text("Cond:", label_x, y, FontSize::Small);
    renderer.draw_text("Cond:", label_x + 1, y, FontSize::Small);
    let cond = truncate_text(weather.condition.as_str(), val_max_w, FontSize::Small);
    renderer.draw_text(cond.as_str(), val_x, y, FontSize::Small);
    y += DENSE_ROW_H;

    // Row 3: Rain: 30%
    renderer.draw_text("Rain:", label_x, y, FontSize::Small);
    renderer.draw_text("Rain:", label_x + 1, y, FontSize::Small);
    let mut pop = heapless::String::<8>::new();
    let _ = core::fmt::Write::write_fmt(&mut pop, format_args!("{}%", weather.pop_percent));
    renderer.draw_text(pop.as_str(), val_x, y, FontSize::Small);
    y += DENSE_ROW_H;

    // Row 4: Sunset/Sunrise with icon
    let is_daytime = current_hour >= weather.sunrise_hour && current_hour < weather.sunset_hour;

    if is_daytime {
        renderer.draw_text("Set:", label_x, y, FontSize::Small);
        renderer.draw_text("Set:", label_x + 1, y, FontSize::Small);
        let mut time_str = heapless::String::<8>::new();
        let _ = core::fmt::Write::write_fmt(
            &mut time_str,
            format_args!("{:02}:{:02}", weather.sunset_hour, weather.sunset_minute),
        );
        renderer.draw_text(time_str.as_str(), val_x, y, FontSize::Small);
        renderer.draw_bitmap(
            val_x + 36,
            y,
            icons::SUN_ICON_SIZE,
            icons::SUN_ICON_SIZE,
            icons::ICON_SUNSET,
        );
    } else {
        renderer.draw_text("Rise:", label_x, y, FontSize::Small);
        renderer.draw_text("Rise:", label_x + 1, y, FontSize::Small);
        let mut time_str = heapless::String::<8>::new();
        let _ = core::fmt::Write::write_fmt(
            &mut time_str,
            format_args!("{:02}:{:02}", weather.sunrise_hour, weather.sunrise_minute),
        );
        renderer.draw_text(time_str.as_str(), val_x, y, FontSize::Small);
        renderer.draw_bitmap(
            val_x + 36,
            y,
            icons::SUN_ICON_SIZE,
            icons::SUN_ICON_SIZE,
            icons::ICON_SUNRISE,
        );
    }
}

fn render_tasks_section<D, C>(renderer: &mut Renderer<D, C>, tasks: &[Task])
where
    D: DrawTarget<Color = C>,
    C: PixelColor,
{
    if tasks.is_empty() {
        renderer.draw_text_aligned(
            "No tasks",
            BOTTOM_MID_X + (DISPLAY_WIDTH - BOTTOM_MID_X) / 2,
            BOTTOM_Y + 40,
            FontSize::Small,
            TextAlignment::Center,
        );
        return;
    }

    let task_text_x = TASKS_X + TASK_CB_SIZE as i32 + 4;
    let task_text_max_w = (DISPLAY_WIDTH - task_text_x - MARGIN) as u32;

    let mut y = TASKS_Y;
    for task in tasks.iter().take(TASK_MAX_COUNT) {
        // Empty checkbox
        renderer.draw_rect(TASKS_X, y + 1, TASK_CB_SIZE, TASK_CB_SIZE);

        // Task title
        let title = truncate_text(task.title.as_str(), task_text_max_w, FontSize::Small);
        renderer.draw_text(title.as_str(), task_text_x, y, FontSize::Small);

        y += TASK_ROW_H;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::display::renderer::Renderer;
    use crate::layout::{CalendarEvent, DateTime, DayOfWeek, Task, TaskPriority};
    use crate::services::weather::Weather;
    use embedded_graphics::{
        draw_target::DrawTarget, geometry::Size, pixelcolor::BinaryColor, prelude::*,
    };

    /// A 400x300 draw target that silently accepts any pixel (MockDisplay is only 64x64)
    struct LargeDisplay;

    impl DrawTarget for LargeDisplay {
        type Color = BinaryColor;
        type Error = core::convert::Infallible;

        fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
        where
            I: IntoIterator<Item = Pixel<Self::Color>>,
        {
            for _ in pixels {}
            Ok(())
        }
    }

    impl OriginDimensions for LargeDisplay {
        fn size(&self) -> Size {
            Size::new(400, 300)
        }
    }

    fn make_weather() -> Weather {
        Weather {
            temperature: 18,
            feels_like: 16,
            condition: heapless::String::try_from("Clear").unwrap(),
            description: heapless::String::try_from("clear sky").unwrap(),
            humidity: 55,
            temp_min: 14,
            temp_max: 22,
            pop_percent: 10,
            sunrise_hour: 6,
            sunrise_minute: 15,
            sunset_hour: 19,
            sunset_minute: 42,
            timezone_offset_secs: 7200,
        }
    }

    fn make_events(count: usize) -> heapless::Vec<CalendarEvent, 5> {
        let mut events = heapless::Vec::new();
        for i in 0..count.min(5) {
            let mut title = heapless::String::<128>::new();
            let _ = core::fmt::Write::write_fmt(&mut title, format_args!("Event {}", i + 1));
            let _ = events.push(CalendarEvent {
                title,
                start_time: heapless::String::try_from("09:00").unwrap(),
                end_time: heapless::String::try_from("10:00").unwrap(),
                location: if i % 2 == 0 {
                    Some(heapless::String::try_from("Room 301").unwrap())
                } else {
                    None
                },
            });
        }
        events
    }

    fn make_tasks(count: usize) -> heapless::Vec<Task, 10> {
        let mut tasks = heapless::Vec::new();
        for i in 0..count.min(10) {
            let mut title = heapless::String::<128>::new();
            let _ = core::fmt::Write::write_fmt(&mut title, format_args!("Task {}", i + 1));
            let _ = tasks.push(Task {
                title,
                due_date: None,
                priority: TaskPriority::Low,
            });
        }
        tasks
    }

    fn make_data(events: usize, weather: bool, tasks: usize) -> DashboardData {
        DashboardData {
            datetime: DateTime {
                year: 2026,
                month: 3,
                day: 21,
                hour: 14,
                minute: 30,
                day_of_week: DayOfWeek::Saturday,
            },
            weather: if weather { Some(make_weather()) } else { None },
            calendar_events: make_events(events),
            tasks: make_tasks(tasks),
            last_update: DateTime::default(),
        }
    }

    #[test]
    fn test_render_ap_screen_does_not_panic() {
        let mut display = LargeDisplay;
        let mut renderer = Renderer::new(&mut display, BinaryColor::On, BinaryColor::Off);
        render_ap_screen(&mut renderer, "Ink-Dashboard");
    }

    #[test]
    fn test_render_sta_setup_screen_does_not_panic() {
        let mut display = LargeDisplay;
        let mut renderer = Renderer::new(&mut display, BinaryColor::On, BinaryColor::Off);
        render_sta_setup_screen(&mut renderer, [192, 168, 1, 100]);
    }

    #[test]
    fn test_render_connection_failed_screen_does_not_panic() {
        let mut display = LargeDisplay;
        let mut renderer = Renderer::new(&mut display, BinaryColor::On, BinaryColor::Off);
        render_connection_failed_screen(&mut renderer, "MyNetwork");
    }

    #[test]
    fn test_render_dashboard_ready_does_not_panic() {
        let mut display = LargeDisplay;
        let mut renderer = Renderer::new(&mut display, BinaryColor::On, BinaryColor::Off);
        render_dashboard_ready(&mut renderer);
    }

    #[test]
    fn test_render_dashboard_full_data_sparse() {
        let mut display = LargeDisplay;
        let mut renderer = Renderer::new(&mut display, BinaryColor::On, BinaryColor::Off);
        let data = make_data(5, true, 5);
        render_dashboard(&mut renderer, &data, WeatherDisplayMode::Sparse, false);
    }

    #[test]
    fn test_render_dashboard_full_data_dense() {
        let mut display = LargeDisplay;
        let mut renderer = Renderer::new(&mut display, BinaryColor::On, BinaryColor::Off);
        let data = make_data(5, true, 5);
        render_dashboard(&mut renderer, &data, WeatherDisplayMode::Dense, false);
    }

    #[test]
    fn test_render_dashboard_no_weather() {
        let mut display = LargeDisplay;
        let mut renderer = Renderer::new(&mut display, BinaryColor::On, BinaryColor::Off);
        let data = make_data(3, false, 2);
        render_dashboard(&mut renderer, &data, WeatherDisplayMode::Sparse, false);
    }

    #[test]
    fn test_render_dashboard_empty() {
        let mut display = LargeDisplay;
        let mut renderer = Renderer::new(&mut display, BinaryColor::On, BinaryColor::Off);
        let data = make_data(0, false, 0);
        render_dashboard(&mut renderer, &data, WeatherDisplayMode::Sparse, false);
    }

    #[test]
    fn test_render_dashboard_long_place_name() {
        let mut display = LargeDisplay;
        let mut renderer = Renderer::new(&mut display, BinaryColor::On, BinaryColor::Off);
        let mut data = make_data(1, true, 0);
        // Replace location with a very long name
        data.calendar_events[0].location = Some(
            heapless::String::try_from("Very Long Conference Room Name That Exceeds Limit")
                .unwrap(),
        );
        render_dashboard(&mut renderer, &data, WeatherDisplayMode::Sparse, false);
    }

    #[test]
    fn test_render_dashboard_dense_nighttime() {
        let mut display = LargeDisplay;
        let mut renderer = Renderer::new(&mut display, BinaryColor::On, BinaryColor::Off);
        let mut data = make_data(2, true, 3);
        data.datetime.hour = 22; // nighttime
        render_dashboard(&mut renderer, &data, WeatherDisplayMode::Dense, false);
    }
}
