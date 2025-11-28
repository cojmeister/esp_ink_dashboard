// Layout engine and dashboard templates

pub mod templates;

use crate::display::renderer::Renderer;
use heapless::{String, Vec};

/// Dashboard data to be displayed
#[derive(Debug, Clone)]
pub struct DashboardData {
    /// Current date and time
    pub datetime: DateTime,
    /// Weather information
    pub weather: Option<Weather>,
    /// Calendar events
    pub calendar_events: Vec<CalendarEvent, 10>,
    /// Tasks
    pub tasks: Vec<Task, 10>,
    /// Commute information
    pub commute: Option<Commute>,
    /// Last update timestamp
    pub last_update: DateTime,
}

impl Default for DashboardData {
    fn default() -> Self {
        Self {
            datetime: DateTime::default(),
            weather: None,
            calendar_events: Vec::new(),
            tasks: Vec::new(),
            commute: None,
            last_update: DateTime::default(),
        }
    }
}

/// Date and time information
#[derive(Debug, Clone, Default)]
pub struct DateTime {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub day_of_week: DayOfWeek,
}

impl DateTime {
    pub fn format_date(&self) -> String<32> {
        let mut s = String::new();
        let _ = core::fmt::write(
            &mut s,
            format_args!(
                "{}, {} {} {}",
                self.day_of_week.as_str(),
                self.month_name(),
                self.day,
                self.year
            ),
        );
        s
    }

    pub fn format_time(&self) -> String<16> {
        let mut s = String::new();
        let _ = core::fmt::write(&mut s, format_args!("{:02}:{:02}", self.hour, self.minute));
        s
    }

    fn month_name(&self) -> &'static str {
        match self.month {
            1 => "Jan",
            2 => "Feb",
            3 => "Mar",
            4 => "Apr",
            5 => "May",
            6 => "Jun",
            7 => "Jul",
            8 => "Aug",
            9 => "Sep",
            10 => "Oct",
            11 => "Nov",
            12 => "Dec",
            _ => "???",
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub enum DayOfWeek {
    #[default]
    Monday,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
    Sunday,
}

impl DayOfWeek {
    pub fn as_str(&self) -> &'static str {
        match self {
            DayOfWeek::Monday => "Mon",
            DayOfWeek::Tuesday => "Tue",
            DayOfWeek::Wednesday => "Wed",
            DayOfWeek::Thursday => "Thu",
            DayOfWeek::Friday => "Fri",
            DayOfWeek::Saturday => "Sat",
            DayOfWeek::Sunday => "Sun",
        }
    }
}

/// Weather information
#[derive(Debug, Clone)]
pub struct Weather {
    pub temperature: i16, // in degrees Celsius
    pub feels_like: i16,
    pub condition: String<64>,
    pub humidity: u8,
}

/// Calendar event
#[derive(Debug, Clone)]
pub struct CalendarEvent {
    pub title: String<128>,
    pub start_time: String<16>, // HH:MM format
    pub end_time: String<16>,
    pub location: Option<String<64>>,
}

/// Task item
#[derive(Debug, Clone)]
pub struct Task {
    pub title: String<128>,
    pub due_date: Option<String<16>>, // "Mon, Jan 1" format
    pub priority: TaskPriority,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskPriority {
    Low,
    Medium,
    High,
}

/// Commute information
#[derive(Debug, Clone)]
pub struct Commute {
    pub duration_minutes: u32,
    pub with_traffic_minutes: u32,
    pub route_name: String<64>,
}

/// Layout template trait
pub trait LayoutTemplate {
    /// Render the dashboard data to the display
    fn render<D, C>(&self, data: &DashboardData, renderer: &mut Renderer<D, C>)
    where
        D: embedded_graphics::draw_target::DrawTarget<Color = C>,
        C: embedded_graphics::pixelcolor::PixelColor;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_datetime_format_date() {
        let dt = DateTime {
            year: 2024,
            month: 11,
            day: 28,
            hour: 15,
            minute: 30,
            day_of_week: DayOfWeek::Thursday,
        };
        let formatted = dt.format_date();
        assert_eq!(formatted.as_str(), "Thu, Nov 28 2024");
    }

    #[test]
    fn test_datetime_format_time() {
        let dt = DateTime {
            year: 2024,
            month: 11,
            day: 28,
            hour: 9,
            minute: 5,
            day_of_week: DayOfWeek::Thursday,
        };
        let formatted = dt.format_time();
        assert_eq!(formatted.as_str(), "09:05");
    }

    #[test]
    fn test_day_of_week_strings() {
        assert_eq!(DayOfWeek::Monday.as_str(), "Mon");
        assert_eq!(DayOfWeek::Tuesday.as_str(), "Tue");
        assert_eq!(DayOfWeek::Wednesday.as_str(), "Wed");
        assert_eq!(DayOfWeek::Thursday.as_str(), "Thu");
        assert_eq!(DayOfWeek::Friday.as_str(), "Fri");
        assert_eq!(DayOfWeek::Saturday.as_str(), "Sat");
        assert_eq!(DayOfWeek::Sunday.as_str(), "Sun");
    }

    #[test]
    fn test_dashboard_data_default() {
        let data = DashboardData::default();
        assert!(data.weather.is_none());
        assert!(data.commute.is_none());
        assert_eq!(data.calendar_events.len(), 0);
        assert_eq!(data.tasks.len(), 0);
    }

    #[test]
    fn test_calendar_event_creation() {
        let event = CalendarEvent {
            title: String::try_from("Team Meeting").unwrap(),
            start_time: String::try_from("09:00").unwrap(),
            end_time: String::try_from("10:00").unwrap(),
            location: Some(String::try_from("Conference Room").unwrap()),
        };
        assert_eq!(event.title.as_str(), "Team Meeting");
        assert!(event.location.is_some());
    }

    #[test]
    fn test_task_priorities() {
        let high = TaskPriority::High;
        let medium = TaskPriority::Medium;
        let low = TaskPriority::Low;

        assert_ne!(high, medium);
        assert_ne!(medium, low);
        assert_ne!(high, low);
    }
}
