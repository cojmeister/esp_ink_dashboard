// Google Calendar API v3 client
//
// Fetches upcoming events from the user's primary calendar.
// Uses the same simple JSON extraction helpers from oauth.rs
// to avoid pulling in a full JSON parser.

use crate::layout::CalendarEvent;
use crate::services::oauth::extract_json_string;
use heapless::{String, Vec};

/// Google Calendar API base URL
const CALENDAR_EVENTS_URL: &str = "https://www.googleapis.com/calendar/v3/calendars/primary/events";

/// Maximum number of events to fetch per request
pub const MAX_RESULTS: u8 = 5;

/// Build the full URL for fetching upcoming events.
///
/// `time_min` should be an RFC 3339 timestamp (e.g. "2026-02-13T00:00:00Z").
/// If empty, the parameter is omitted (Google defaults to current time).
pub fn build_events_url(time_min: &str, max_results: u8) -> String<512> {
    let mut url = String::new();
    let _ = url.push_str(CALENDAR_EVENTS_URL);
    let _ = url.push_str("?singleEvents=true&orderBy=startTime&maxResults=");

    // Append max_results as digits
    let mut buf = [0u8; 3];
    let s = format_u8(max_results, &mut buf);
    let _ = url.push_str(s);

    // Request only the fields we need — shrinks response from ~5KB to ~500B
    let _ = url.push_str("&fields=items(summary,start,end,location)");

    // Force Jerusalem timezone so times in the response match local wall clock
    let _ = url.push_str("&timeZone=Asia/Jerusalem");

    if !time_min.is_empty() {
        let _ = url.push_str("&timeMin=");
        // URL-encode the timestamp (colons and plus signs)
        for c in time_min.chars() {
            match c {
                ':' => {
                    let _ = url.push_str("%3A");
                }
                '+' => {
                    let _ = url.push_str("%2B");
                }
                _ => {
                    let _ = url.push(c);
                }
            }
        }
    }

    url
}

/// Parse the Google Calendar API JSON response into a Vec of CalendarEvents.
///
/// Expected shape:
/// ```json
/// {
///   "items": [
///     {
///       "summary": "Team Meeting",
///       "start": {"dateTime": "2026-02-13T09:00:00-05:00"},
///       "end": {"dateTime": "2026-02-13T10:00:00-05:00"},
///       "location": "Room 301"
///     }
///   ]
/// }
/// ```
///
/// For all-day events, "start" has "date" instead of "dateTime":
/// ```json
///   "start": {"date": "2026-02-13"}
/// ```
pub fn parse_events_response(json: &str) -> Result<Vec<CalendarEvent, 3>, ()> {
    let mut events: Vec<CalendarEvent, 3> = Vec::new();

    // Find the "items" array
    let items_start = json.find("\"items\"").ok_or(())?;
    let items_json = &json[items_start..];

    // Find opening bracket of items array
    let arr_start = items_json.find('[').ok_or(())?;
    let items_arr = &items_json[arr_start..];

    // Iterate over objects in the array by finding each "summary" key
    // This is a simple approach: find each opening '{' at nesting depth 1
    let mut pos = 1; // skip opening '['
    let bytes = items_arr.as_bytes();

    while pos < bytes.len() && events.len() < 3 {
        // Find next object start
        match find_next_object(bytes, pos) {
            Some((obj_start, obj_end)) => {
                let obj_str = &items_arr[obj_start..=obj_end];
                if let Some(event) = parse_single_event(obj_str) {
                    let _ = events.push(event);
                }
                pos = obj_end + 1;
            }
            None => break,
        }
    }

    Ok(events)
}

/// Find the next top-level JSON object in a byte slice starting from `start`.
/// Returns (start_idx, end_idx) of the '{' ... '}' span.
fn find_next_object(bytes: &[u8], start: usize) -> Option<(usize, usize)> {
    let mut pos = start;

    // Find opening brace
    while pos < bytes.len() && bytes[pos] != b'{' {
        if bytes[pos] == b']' {
            return None; // end of array
        }
        pos += 1;
    }

    if pos >= bytes.len() {
        return None;
    }

    let obj_start = pos;
    let mut depth = 0;

    while pos < bytes.len() {
        match bytes[pos] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some((obj_start, pos));
                }
            }
            b'"' => {
                // Skip string contents (to avoid false braces in strings)
                pos += 1;
                while pos < bytes.len() {
                    if bytes[pos] == b'\\' {
                        pos += 1; // skip escaped char
                    } else if bytes[pos] == b'"' {
                        break;
                    }
                    pos += 1;
                }
            }
            _ => {}
        }
        pos += 1;
    }

    None
}

/// Parse a single event JSON object into a CalendarEvent.
fn parse_single_event(json: &str) -> Option<CalendarEvent> {
    let summary = extract_json_string(json, "summary").unwrap_or("(No title)");
    let title = String::try_from(summary).unwrap_or_else(|_| {
        // Truncate if too long
        let truncated = &summary[..summary.len().min(128)];
        String::try_from(truncated).unwrap_or_default()
    });

    // Extract start time: prefer "dateTime", fall back to "date"
    let start_time = extract_event_time(json, "start");
    let end_time = extract_event_time(json, "end");

    let location = extract_json_string(json, "location").and_then(|loc| String::try_from(loc).ok());

    Some(CalendarEvent {
        title,
        start_time: String::try_from(start_time.as_str()).unwrap_or_default(),
        end_time: String::try_from(end_time.as_str()).unwrap_or_default(),
        location,
    })
}

/// Extract a formatted time from a "start" or "end" block.
/// Returns "HH:MM" for dateTime events, or "All day" for date-only events.
fn extract_event_time(json: &str, block_key: &str) -> String<16> {
    // Find the block: "start": { ... } or "end": { ... }
    let search = {
        let mut s: String<32> = String::new();
        let _ = s.push('"');
        let _ = s.push_str(block_key);
        let _ = s.push_str("\":");
        s
    };

    let block_start = match json.find(search.as_str()) {
        Some(idx) => idx + search.len(),
        None => return String::new(),
    };

    let block_json = &json[block_start..];

    // Try "dateTime" first
    if let Some(dt) = extract_json_string(block_json, "dateTime") {
        return format_time_from_rfc3339(dt);
    }

    // Fall back to "date" (all-day event)
    if extract_json_string(block_json, "date").is_some() {
        return String::try_from("All day").unwrap_or_default();
    }

    String::new()
}

/// Extract HH:MM from an RFC 3339 datetime string like "2026-02-13T09:00:00-05:00"
fn format_time_from_rfc3339(dt: &str) -> String<16> {
    // Find 'T' separator
    if let Some(t_pos) = dt.find('T') {
        let time_part = &dt[t_pos + 1..];
        // Take first 5 chars: "HH:MM"
        if time_part.len() >= 5 {
            return String::try_from(&time_part[..5]).unwrap_or_default();
        }
    }
    String::new()
}

/// Format a u8 into a string slice (returned from the provided buffer).
fn format_u8(n: u8, buf: &mut [u8; 3]) -> &str {
    if n >= 100 {
        buf[0] = b'0' + n / 100;
        buf[1] = b'0' + (n / 10) % 10;
        buf[2] = b'0' + n % 10;
        core::str::from_utf8(&buf[..3]).unwrap()
    } else if n >= 10 {
        buf[0] = b'0' + n / 10;
        buf[1] = b'0' + n % 10;
        core::str::from_utf8(&buf[..2]).unwrap()
    } else {
        buf[0] = b'0' + n;
        core::str::from_utf8(&buf[..1]).unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_build_events_url_basic() {
        let url = build_events_url("", 5);
        assert!(url.starts_with(CALENDAR_EVENTS_URL));
        assert!(url.contains("singleEvents=true"));
        assert!(url.contains("orderBy=startTime"));
        assert!(url.contains("maxResults=5"));
        assert!(!url.contains("timeMin="));
    }

    #[test]
    fn test_build_events_url_with_time_min() {
        let url = build_events_url("2026-02-13T00:00:00Z", 3);
        assert!(url.contains("maxResults=3"));
        assert!(url.contains("timeMin=2026-02-13T00%3A00%3A00Z"));
    }

    #[test]
    fn test_parse_events_single() {
        let json = r#"{
            "items": [
                {
                    "summary": "Team Meeting",
                    "start": {"dateTime": "2026-02-13T09:00:00-05:00"},
                    "end": {"dateTime": "2026-02-13T10:00:00-05:00"},
                    "location": "Room 301"
                }
            ]
        }"#;

        let events = parse_events_response(json).unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].title.as_str(), "Team Meeting");
        assert_eq!(events[0].start_time.as_str(), "09:00");
        assert_eq!(events[0].end_time.as_str(), "10:00");
        assert_eq!(events[0].location.as_ref().unwrap().as_str(), "Room 301");
    }

    #[test]
    fn test_parse_events_multiple() {
        let json = r#"{
            "items": [
                {
                    "summary": "Standup",
                    "start": {"dateTime": "2026-02-13T09:00:00Z"},
                    "end": {"dateTime": "2026-02-13T09:15:00Z"}
                },
                {
                    "summary": "Lunch",
                    "start": {"dateTime": "2026-02-13T12:00:00Z"},
                    "end": {"dateTime": "2026-02-13T13:00:00Z"}
                },
                {
                    "summary": "Review",
                    "start": {"dateTime": "2026-02-13T14:00:00Z"},
                    "end": {"dateTime": "2026-02-13T15:00:00Z"},
                    "location": "Zoom"
                }
            ]
        }"#;

        let events = parse_events_response(json).unwrap();
        assert_eq!(events.len(), 3);
        assert_eq!(events[0].title.as_str(), "Standup");
        assert_eq!(events[1].title.as_str(), "Lunch");
        assert_eq!(events[2].title.as_str(), "Review");
        assert_eq!(events[2].location.as_ref().unwrap().as_str(), "Zoom");
        assert!(events[0].location.is_none());
    }

    #[test]
    fn test_parse_events_all_day() {
        let json = r#"{
            "items": [
                {
                    "summary": "Holiday",
                    "start": {"date": "2026-02-14"},
                    "end": {"date": "2026-02-15"}
                }
            ]
        }"#;

        let events = parse_events_response(json).unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].title.as_str(), "Holiday");
        assert_eq!(events[0].start_time.as_str(), "All day");
    }

    #[test]
    fn test_parse_events_empty() {
        let json = r#"{"items": []}"#;
        let events = parse_events_response(json).unwrap();
        assert_eq!(events.len(), 0);
    }

    #[test]
    fn test_parse_events_no_items() {
        let json = r#"{"error": "not found"}"#;
        assert!(parse_events_response(json).is_err());
    }

    #[test]
    fn test_format_time_from_rfc3339() {
        assert_eq!(
            format_time_from_rfc3339("2026-02-13T09:30:00-05:00").as_str(),
            "09:30"
        );
        assert_eq!(
            format_time_from_rfc3339("2026-02-13T23:59:00Z").as_str(),
            "23:59"
        );
        assert_eq!(format_time_from_rfc3339("no-t-here").as_str(), "");
    }

    #[test]
    fn test_format_u8() {
        let mut buf = [0u8; 3];
        assert_eq!(format_u8(0, &mut buf), "0");
        assert_eq!(format_u8(5, &mut buf), "5");
        assert_eq!(format_u8(10, &mut buf), "10");
        assert_eq!(format_u8(99, &mut buf), "99");
        assert_eq!(format_u8(100, &mut buf), "100");
        assert_eq!(format_u8(255, &mut buf), "255");
    }

    #[test]
    fn test_parse_events_with_escaped_quotes_in_summary() {
        let json = r#"{
            "items": [
                {
                    "summary": "John's \"Special\" Meeting",
                    "start": {"dateTime": "2026-02-13T09:00:00Z"},
                    "end": {"dateTime": "2026-02-13T10:00:00Z"}
                }
            ]
        }"#;

        let events = parse_events_response(json).unwrap();
        assert_eq!(events.len(), 1);
        // The extract_json_string handles escaped quotes
        assert!(events[0].title.as_str().starts_with("John's "));
    }
}
