// Google Tasks API v1 client
//
// Fetches incomplete tasks from the user's default task list.
// Uses the same manual JSON extraction helpers from oauth.rs
// to avoid pulling in a full JSON parser.

use crate::layout::{Task, TaskPriority};
use crate::services::oauth::extract_json_string;
use heapless::{String, Vec};

/// Google Tasks API base URL
const TASKS_URL: &str = "https://www.googleapis.com/tasks/v1/lists/@default/tasks";

/// Maximum number of tasks to fetch per request
pub const MAX_RESULTS: u8 = 5;

/// Build the full URL for fetching incomplete tasks.
pub fn build_tasks_url(max_results: u8) -> String<256> {
    let mut url = String::new();
    let _ = url.push_str(TASKS_URL);
    let _ = url.push_str("?showCompleted=false&maxResults=");

    let mut buf = [0u8; 3];
    let s = format_u8(max_results, &mut buf);
    let _ = url.push_str(s);

    let _ = url.push_str("&fields=items(title,due,status)");
    url
}

/// Parse the Tasks API JSON response into a Vec of Task structs.
pub fn parse_tasks_response(json: &str) -> Result<Vec<Task, 10>, ()> {
    // Find "items" key
    let items_key = json.find("\"items\"").ok_or(())?;
    let after_key = &json[items_key + 7..]; // skip "items"

    // Find opening bracket
    let bracket_pos = after_key.find('[').ok_or(())?;
    let items_content = &after_key[bracket_pos..];

    let bytes = items_content.as_bytes();
    let mut pos = 1; // skip '['
    let mut tasks = Vec::new();

    loop {
        if tasks.len() >= 10 {
            break;
        }
        match find_next_object(bytes, pos) {
            Some((obj_start, obj_end)) => {
                let obj_str = &items_content[obj_start..=obj_end];
                if let Some(task) = parse_single_task(obj_str) {
                    let _ = tasks.push(task);
                }
                pos = obj_end + 1;
            }
            None => break,
        }
    }

    Ok(tasks)
}

/// Parse a single task JSON object into a Task.
fn parse_single_task(json: &str) -> Option<Task> {
    let title_str = extract_json_string(json, "title").unwrap_or("(Untitled)");
    let title = String::try_from(title_str).unwrap_or_else(|_| {
        let truncated = &title_str[..title_str.len().min(128)];
        String::try_from(truncated).unwrap_or_default()
    });

    let due_date = extract_json_string(json, "due").and_then(format_due_date);

    // Google Tasks v1 API has no priority field
    Some(Task {
        title,
        due_date,
        priority: TaskPriority::Low,
    })
}

/// Format an RFC 3339 date string into a short display format.
/// "2026-03-15T00:00:00.000Z" → "Mar 15"
fn format_due_date(dt: &str) -> Option<String<16>> {
    if dt.len() < 10 {
        return None;
    }
    let month_num: u8 = dt[5..7].parse().ok()?;
    let day = &dt[8..10];
    let day_trimmed = day.trim_start_matches('0');
    let month_name = month_short_name(month_num)?;

    let mut s = String::new();
    let _ = s.push_str(month_name);
    let _ = s.push(' ');
    let _ = s.push_str(day_trimmed);
    Some(s)
}

fn month_short_name(m: u8) -> Option<&'static str> {
    match m {
        1 => Some("Jan"),
        2 => Some("Feb"),
        3 => Some("Mar"),
        4 => Some("Apr"),
        5 => Some("May"),
        6 => Some("Jun"),
        7 => Some("Jul"),
        8 => Some("Aug"),
        9 => Some("Sep"),
        10 => Some("Oct"),
        11 => Some("Nov"),
        12 => Some("Dec"),
        _ => None,
    }
}

// --- Helpers copied from google_calendar.rs (private there) ---

/// Find the next top-level JSON object in a byte slice starting from `start`.
/// Returns (start_idx, end_idx) of the '{' ... '}' span.
fn find_next_object(bytes: &[u8], start: usize) -> Option<(usize, usize)> {
    let mut pos = start;

    while pos < bytes.len() && bytes[pos] != b'{' {
        if bytes[pos] == b']' {
            return None;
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
                pos += 1;
                while pos < bytes.len() {
                    if bytes[pos] == b'\\' {
                        pos += 1;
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

/// Format a u8 as a decimal string without allocation.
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
    fn test_build_tasks_url() {
        let url = build_tasks_url(5);
        assert!(url.contains("lists/@default/tasks"));
        assert!(url.contains("showCompleted=false"));
        assert!(url.contains("maxResults=5"));
        assert!(url.contains("fields=items(title,due,status)"));
    }

    #[test]
    fn test_parse_tasks_single() {
        let json = r#"{"items": [{"title": "Buy groceries", "due": "2026-03-15T00:00:00.000Z", "status": "needsAction"}]}"#;
        let tasks = parse_tasks_response(json).unwrap();
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].title.as_str(), "Buy groceries");
        assert_eq!(tasks[0].due_date.as_ref().unwrap().as_str(), "Mar 15");
        assert_eq!(tasks[0].priority, TaskPriority::Low);
    }

    #[test]
    fn test_parse_tasks_multiple() {
        let json = r#"{"items": [
            {"title": "Task A", "due": "2026-01-10T00:00:00.000Z", "status": "needsAction"},
            {"title": "Task B", "due": "2026-06-22T00:00:00.000Z", "status": "needsAction"},
            {"title": "Task C", "status": "needsAction"}
        ]}"#;
        let tasks = parse_tasks_response(json).unwrap();
        assert_eq!(tasks.len(), 3);
        assert_eq!(tasks[0].title.as_str(), "Task A");
        assert_eq!(tasks[0].due_date.as_ref().unwrap().as_str(), "Jan 10");
        assert_eq!(tasks[1].title.as_str(), "Task B");
        assert_eq!(tasks[1].due_date.as_ref().unwrap().as_str(), "Jun 22");
        assert_eq!(tasks[2].title.as_str(), "Task C");
        assert!(tasks[2].due_date.is_none());
    }

    #[test]
    fn test_parse_tasks_no_due_date() {
        let json = r#"{"items": [{"title": "No deadline task", "status": "needsAction"}]}"#;
        let tasks = parse_tasks_response(json).unwrap();
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].title.as_str(), "No deadline task");
        assert!(tasks[0].due_date.is_none());
    }

    #[test]
    fn test_parse_tasks_empty() {
        let json = r#"{"items": []}"#;
        let tasks = parse_tasks_response(json).unwrap();
        assert_eq!(tasks.len(), 0);
    }

    #[test]
    fn test_parse_tasks_no_items() {
        let json = r#"{"error": "not found"}"#;
        assert!(parse_tasks_response(json).is_err());
    }

    #[test]
    fn test_format_due_date() {
        let result = format_due_date("2026-03-15T00:00:00.000Z");
        assert_eq!(result.unwrap().as_str(), "Mar 15");
    }

    #[test]
    fn test_format_due_date_single_digit_day() {
        let result = format_due_date("2026-01-05T00:00:00.000Z");
        assert_eq!(result.unwrap().as_str(), "Jan 5");
    }
}
