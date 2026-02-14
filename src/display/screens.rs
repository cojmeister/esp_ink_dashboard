// Boot screen rendering functions for the e-ink display
//
// Extracted from main.rs to reduce cognitive complexity and allow host testing.

use crate::display::renderer::{FontSize, Renderer, TextAlignment};
use embedded_graphics::{draw_target::DrawTarget, pixelcolor::PixelColor};

const AP_WIFI_QR: &[u8] = include_bytes!("../../resources/ap_wifi_qr_150.raw");
const STA_LOCAL_QR: &[u8] = include_bytes!("../../resources/sta_local_qr_150.raw");
const QR_SIZE: u32 = 150;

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
    renderer.draw_text_aligned(&network_line, 200, 195, FontSize::Medium, TextAlignment::Center);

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

/// Render the main dashboard with calendar events.
///
/// Layout (400x300):
/// - Header: date string + time (y=5..25)
/// - Separator line (y=28)
/// - "Upcoming Events" heading (y=32)
/// - Event rows: time + title, up to 5 events (y=50..)
/// - Footer: "Updated HH:MM" (y=280)
pub fn render_dashboard<D, C>(
    renderer: &mut Renderer<D, C>,
    date_str: &str,
    time_str: &str,
    events: &[crate::layout::CalendarEvent],
    update_time: &str,
) where
    D: DrawTarget<Color = C>,
    C: PixelColor,
{
    use crate::display::renderer::truncate_text;

    renderer.clear();

    // Header: date on left, time on right
    renderer.draw_text(date_str, 5, 5, FontSize::Medium);
    renderer.draw_text_aligned(time_str, 395, 5, FontSize::Medium, TextAlignment::Right);

    // Separator line
    renderer.draw_line(5, 28, 395, 28);

    // Section heading
    renderer.draw_text("Upcoming Events", 5, 33, FontSize::Medium);

    if events.is_empty() {
        renderer.draw_text("No upcoming events", 15, 55, FontSize::Small);
    } else {
        let mut y = 55i32;
        for event in events.iter().take(5) {
            // Time column (left, ~60px wide)
            let time_label = if event.start_time.as_str() == "All day" {
                heapless::String::<16>::try_from("All day").unwrap_or_default()
            } else {
                let mut t = heapless::String::<16>::new();
                let _ = t.push_str(event.start_time.as_str());
                t
            };
            renderer.draw_text(time_label.as_str(), 5, y, FontSize::Small);

            // Title (truncated to fit remaining width: 400 - 70 - 5 = 325px)
            let title = truncate_text(event.title.as_str(), 325, FontSize::Small);
            renderer.draw_text(title.as_str(), 70, y, FontSize::Small);

            // Location on next line if present
            if let Some(ref loc) = event.location {
                y += 13;
                let loc_text = truncate_text(loc.as_str(), 310, FontSize::Small);
                let mut loc_line = heapless::String::<128>::new();
                let _ = loc_line.push_str("  @ ");
                let _ = loc_line.push_str(loc_text.as_str());
                renderer.draw_text(loc_line.as_str(), 70, y, FontSize::Small);
            }

            y += 18;
        }
    }

    // Footer: last updated
    let mut footer = heapless::String::<32>::new();
    let _ = footer.push_str("Updated ");
    let _ = footer.push_str(update_time);
    renderer.draw_text_aligned(footer.as_str(), 395, 282, FontSize::Small, TextAlignment::Right);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::display::renderer::Renderer;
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
    fn test_render_dashboard_with_events() {
        use crate::layout::CalendarEvent;
        use heapless::String;

        let mut display = LargeDisplay;
        let mut renderer = Renderer::new(&mut display, BinaryColor::On, BinaryColor::Off);

        let events = [
            CalendarEvent {
                title: String::try_from("Team Meeting").unwrap(),
                start_time: String::try_from("09:00").unwrap(),
                end_time: String::try_from("10:00").unwrap(),
                location: Some(String::try_from("Room 301").unwrap()),
            },
            CalendarEvent {
                title: String::try_from("Lunch").unwrap(),
                start_time: String::try_from("12:00").unwrap(),
                end_time: String::try_from("13:00").unwrap(),
                location: None,
            },
        ];

        render_dashboard(&mut renderer, "Thu, Feb 13 2026", "14:30", &events, "14:30");
    }

    #[test]
    fn test_render_dashboard_empty_events() {
        let mut display = LargeDisplay;
        let mut renderer = Renderer::new(&mut display, BinaryColor::On, BinaryColor::Off);
        render_dashboard(&mut renderer, "Thu, Feb 13 2026", "14:30", &[], "14:30");
    }
}
