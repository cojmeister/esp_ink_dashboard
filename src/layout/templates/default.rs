// Default dashboard layout template
//
// Layout structure (400x300 display):
// ┌─────────────────────────────────────────┐
// │ Mon, Jan 1 2024        15:30   18°C ☀  │ Header (30px)
// ├─────────────────────────────────────────┤
// │                 │                       │
// │  Calendar       │      Tasks            │
// │  Events         │                       │
// │  (Left)         │      (Right)          │
// │                 │                       │
// │  3-5 events     │      5-7 tasks        │
// │                 │                       │
// │                 │                       │
// ├─────────────────────────────────────────┤
// │ Commute: 25min  │  Updated: 15:30      │ Footer (20px)
// └─────────────────────────────────────────┘

use crate::display::renderer::{truncate_text, FontSize, Renderer, TextAlignment};
use crate::layout::{DashboardData, LayoutTemplate};
use embedded_graphics::draw_target::DrawTarget;
use embedded_graphics::pixelcolor::PixelColor;
use heapless::String;

/// Default dashboard layout
pub struct DefaultLayout;

impl DefaultLayout {
    // Layout constants
    const DISPLAY_WIDTH: u32 = 400;
    const DISPLAY_HEIGHT: u32 = 300;

    // Header
    const HEADER_HEIGHT: i32 = 30;

    // Content area
    const CONTENT_Y: i32 = Self::HEADER_HEIGHT + 2;
    const COLUMN_DIVIDER_X: i32 = (Self::DISPLAY_WIDTH / 2) as i32;

    // Footer
    const FOOTER_HEIGHT: i32 = 20;
    const FOOTER_Y: i32 = Self::DISPLAY_HEIGHT as i32 - Self::FOOTER_HEIGHT;

    // Padding
    const PADDING: i32 = 4;
    const LINE_SPACING: i32 = 18;

    fn render_header<D, C>(&self, data: &DashboardData, renderer: &mut Renderer<D, C>)
    where
        D: DrawTarget<Color = C>,
        C: PixelColor,
    {
        // Draw date on the left
        let date_str = data.datetime.format_date();
        renderer.draw_text(date_str.as_str(), Self::PADDING, 5, FontSize::Medium);

        // Draw time in the middle-right area
        let time_str = data.datetime.format_time();
        renderer.draw_text(time_str.as_str(), 240, 5, FontSize::Large);

        // Draw weather on the right if available
        if let Some(ref weather) = data.weather {
            let mut temp_str = String::<16>::new();
            let _ = core::fmt::write(&mut temp_str, format_args!("{}C", weather.temperature));
            renderer.draw_text(temp_str.as_str(), 340, 5, FontSize::Medium);

            // Draw condition (truncated)
            let condition = truncate_text(weather.condition.as_str(), 60, FontSize::Small);
            renderer.draw_text(condition.as_str(), 340, 20, FontSize::Small);
        }

        // Draw horizontal line below header
        renderer.draw_line(
            0,
            Self::HEADER_HEIGHT,
            Self::DISPLAY_WIDTH as i32,
            Self::HEADER_HEIGHT,
        );
    }

    fn render_calendar_events<D, C>(&self, data: &DashboardData, renderer: &mut Renderer<D, C>)
    where
        D: DrawTarget<Color = C>,
        C: PixelColor,
    {
        let x = Self::PADDING;
        let mut y = Self::CONTENT_Y + 8;

        // Title
        renderer.draw_text("Calendar", x, y, FontSize::Medium);
        y += Self::LINE_SPACING + 2;

        // Render up to 5 events
        let max_width = (Self::COLUMN_DIVIDER_X - Self::PADDING * 2) as u32;

        if data.calendar_events.is_empty() {
            renderer.draw_text("No upcoming events", x, y, FontSize::Small);
        } else {
            for (i, event) in data.calendar_events.iter().enumerate() {
                if i >= 5 {
                    break;
                }

                // Time
                let mut time_str = String::<32>::new();
                let _ = core::fmt::write(
                    &mut time_str,
                    format_args!("{}-{}", event.start_time.as_str(), event.end_time.as_str()),
                );
                renderer.draw_text(time_str.as_str(), x, y, FontSize::Small);
                y += Self::LINE_SPACING - 2;

                // Title (truncated)
                let title = truncate_text(event.title.as_str(), max_width, FontSize::Small);
                renderer.draw_text(title.as_str(), x + 8, y, FontSize::Small);
                y += Self::LINE_SPACING;

                // Location if available
                if let Some(ref location) = event.location {
                    let loc = truncate_text(location.as_str(), max_width - 20, FontSize::Small);
                    let mut loc_str = String::<80>::new();
                    let _ = core::fmt::write(&mut loc_str, format_args!("@ {}", loc.as_str()));
                    renderer.draw_text(loc_str.as_str(), x + 8, y, FontSize::Small);
                    y += Self::LINE_SPACING - 2;
                }

                y += 4; // Extra spacing between events
            }
        }
    }

    fn render_tasks<D, C>(&self, data: &DashboardData, renderer: &mut Renderer<D, C>)
    where
        D: DrawTarget<Color = C>,
        C: PixelColor,
    {
        let x = Self::COLUMN_DIVIDER_X + Self::PADDING;
        let mut y = Self::CONTENT_Y + 8;

        // Title
        renderer.draw_text("Tasks", x, y, FontSize::Medium);
        y += Self::LINE_SPACING + 2;

        // Render up to 7 tasks
        let max_width =
            (Self::DISPLAY_WIDTH as i32 - Self::COLUMN_DIVIDER_X - Self::PADDING * 2) as u32;

        if data.tasks.is_empty() {
            renderer.draw_text("No tasks", x, y, FontSize::Small);
        } else {
            for (i, task) in data.tasks.iter().enumerate() {
                if i >= 7 {
                    break;
                }

                // Checkbox
                renderer.draw_rect(x, y, 8, 8);

                // Priority indicator
                let prefix = match task.priority {
                    crate::layout::TaskPriority::High => "! ",
                    crate::layout::TaskPriority::Medium => "- ",
                    crate::layout::TaskPriority::Low => "  ",
                };

                // Title (truncated)
                let title = truncate_text(task.title.as_str(), max_width - 30, FontSize::Small);
                let mut task_str = String::<128>::new();
                let _ =
                    core::fmt::write(&mut task_str, format_args!("{}{}", prefix, title.as_str()));
                renderer.draw_text(task_str.as_str(), x + 12, y, FontSize::Small);
                y += Self::LINE_SPACING - 2;

                // Due date if available
                if let Some(ref due) = task.due_date {
                    let mut due_str = String::<32>::new();
                    let _ = core::fmt::write(&mut due_str, format_args!("Due: {}", due.as_str()));
                    renderer.draw_text(due_str.as_str(), x + 12, y, FontSize::Small);
                    y += Self::LINE_SPACING - 2;
                }

                y += 4; // Extra spacing between tasks
            }
        }
    }

    fn render_footer<D, C>(&self, data: &DashboardData, renderer: &mut Renderer<D, C>)
    where
        D: DrawTarget<Color = C>,
        C: PixelColor,
    {
        // Draw horizontal line above footer
        renderer.draw_line(
            0,
            Self::FOOTER_Y - 2,
            Self::DISPLAY_WIDTH as i32,
            Self::FOOTER_Y - 2,
        );

        let y = Self::FOOTER_Y + 4;

        // Commute info on the left
        if let Some(ref commute) = data.commute {
            let mut commute_str = String::<64>::new();
            if commute.with_traffic_minutes > commute.duration_minutes {
                let _ = core::fmt::write(
                    &mut commute_str,
                    format_args!(
                        "Commute: {}min ({}min)",
                        commute.duration_minutes, commute.with_traffic_minutes
                    ),
                );
            } else {
                let _ = core::fmt::write(
                    &mut commute_str,
                    format_args!("Commute: {}min", commute.duration_minutes),
                );
            }
            renderer.draw_text(commute_str.as_str(), Self::PADDING, y, FontSize::Small);
        }

        // Last update time on the right
        let update_time = data.last_update.format_time();
        let mut update_str = String::<32>::new();
        let _ = core::fmt::write(
            &mut update_str,
            format_args!("Updated: {}", update_time.as_str()),
        );
        renderer.draw_text_aligned(
            update_str.as_str(),
            Self::DISPLAY_WIDTH as i32 - Self::PADDING,
            y,
            FontSize::Small,
            TextAlignment::Right,
        );
    }

    fn render_column_divider<D, C>(&self, renderer: &mut Renderer<D, C>)
    where
        D: DrawTarget<Color = C>,
        C: PixelColor,
    {
        renderer.draw_line(
            Self::COLUMN_DIVIDER_X,
            Self::CONTENT_Y,
            Self::COLUMN_DIVIDER_X,
            Self::FOOTER_Y - 2,
        );
    }
}

impl LayoutTemplate for DefaultLayout {
    fn render<D, C>(&self, data: &DashboardData, renderer: &mut Renderer<D, C>)
    where
        D: DrawTarget<Color = C>,
        C: PixelColor,
    {
        // Clear the display
        renderer.clear();

        // Render each section
        self.render_header(data, renderer);
        self.render_column_divider(renderer);
        self.render_calendar_events(data, renderer);
        self.render_tasks(data, renderer);
        self.render_footer(data, renderer);
    }
}
