// OpenWeatherMap API client
//
// Fetches current weather and 24h forecast from the free tier.
// Two sequential HTTP calls (current + forecast) to avoid concurrent TLS.

use crate::services::oauth::{extract_json_number, extract_json_string};
use heapless::String;

/// Weather information assembled from current + forecast API responses
#[derive(Debug, Clone)]
pub struct Weather {
    pub temperature: i16,      // current temp (whole degrees, metric)
    pub feels_like: i16,
    pub condition: String<32>, // "Clear", "Clouds", "Rain" (weather[0].main)
    pub description: String<64>, // "broken clouds" (weather[0].description)
    pub humidity: u8,
    pub temp_min: i16,         // daily low (from forecast scan)
    pub temp_max: i16,         // daily high (from forecast scan)
    pub pop_percent: u8,       // max precipitation probability 0-100 (from forecast)
    pub sunrise_hour: u8,      // local time
    pub sunrise_minute: u8,
    pub sunset_hour: u8,
    pub sunset_minute: u8,
    pub timezone_offset_secs: i32, // UTC offset from OpenWeatherMap (DST-aware)
}

// Use HTTP (not HTTPS) — embedded-tls cipher suites are rejected by
// OpenWeatherMap's server, and the API key is not sensitive enough to
// warrant TLS. Also saves ~29KB heap per request.
const CURRENT_URL: &str = "http://api.openweathermap.org/data/2.5/weather";
const FORECAST_URL: &str = "http://api.openweathermap.org/data/2.5/forecast";

/// Build URL for current weather endpoint.
/// `location` should be "lat,lon" (e.g. "32.07,34.77").
pub fn build_current_url(location: &str, api_key: &str) -> String<256> {
    let mut url = String::new();
    let _ = url.push_str(CURRENT_URL);
    let _ = url.push_str("?");
    append_location_params(&mut url, location);
    let _ = url.push_str("&units=metric&appid=");
    let _ = url.push_str(api_key);
    url
}

/// Build URL for 5-day forecast endpoint (limited to 8 entries = ~24h).
pub fn build_forecast_url(location: &str, api_key: &str) -> String<256> {
    let mut url = String::new();
    let _ = url.push_str(FORECAST_URL);
    let _ = url.push_str("?");
    append_location_params(&mut url, location);
    let _ = url.push_str("&units=metric&cnt=3&appid=");
    let _ = url.push_str(api_key);
    url
}

/// Append lat=...&lon=... from a "lat,lon" string.
fn append_location_params(url: &mut String<256>, location: &str) {
    if let Some(comma) = location.find(',') {
        let lat = location[..comma].trim();
        let lon = location[comma + 1..].trim();
        let _ = url.push_str("lat=");
        let _ = url.push_str(lat);
        let _ = url.push_str("&lon=");
        let _ = url.push_str(lon);
    }
    // No city fallback — UI ensures lat,lon format
}

/// Parse the current weather JSON response into a Weather struct.
///
/// The temp_min/temp_max/pop_percent fields are set to defaults here
/// and should be updated by `update_weather_from_forecast()`.
pub fn parse_current_response(json: &str) -> Result<Weather, ()> {
    // Find "main" block for temperature data
    let main_block = find_block(json, "main").ok_or(())?;
    let temperature = extract_json_float_as_i16(main_block, "temp").ok_or(())?;
    let feels_like = extract_json_float_as_i16(main_block, "feels_like").unwrap_or(temperature);
    let humidity = extract_json_number(main_block, "humidity").unwrap_or(0) as u8;

    // Find "sys" block for sunrise/sunset
    let sys_block = find_block(json, "sys").unwrap_or("");
    let sunrise = extract_json_number(sys_block, "sunrise").unwrap_or(0);
    let sunset = extract_json_number(sys_block, "sunset").unwrap_or(0);

    // Timezone offset (seconds from UTC) at root level
    let tz_offset = extract_json_signed_number(json, "timezone").unwrap_or(0);

    let (sunrise_hour, sunrise_minute) = unix_to_local_hhmm(sunrise, tz_offset);
    let (sunset_hour, sunset_minute) = unix_to_local_hhmm(sunset, tz_offset);

    // Find weather[0] for condition/description
    let (condition, description) = parse_weather_condition(json);

    Ok(Weather {
        temperature,
        feels_like,
        condition,
        description,
        humidity,
        temp_min: temperature, // default until forecast updates
        temp_max: temperature,
        pop_percent: 0,
        sunrise_hour,
        sunrise_minute,
        sunset_hour,
        sunset_minute,
        timezone_offset_secs: tz_offset as i32,
    })
}

/// Update a Weather struct with min/max temps and precipitation probability
/// from the forecast response.
pub fn update_weather_from_forecast(weather: &mut Weather, json: &str) {
    // Find "list" array
    let list_start = match json.find("\"list\"") {
        Some(idx) => idx,
        None => return,
    };
    let list_json = &json[list_start..];
    let arr_start = match list_json.find('[') {
        Some(idx) => idx,
        None => return,
    };
    let list_arr = &list_json[arr_start..];

    let bytes = list_arr.as_bytes();
    let mut pos = 1; // skip '['
    let mut global_min = i16::MAX;
    let mut global_max = i16::MIN;
    let mut max_pop: u8 = 0;
    let mut count = 0;

    while pos < bytes.len() && count < 3 {
        match find_next_object(bytes, pos) {
            Some((obj_start, obj_end)) => {
                let obj_str = &list_arr[obj_start..=obj_end];

                // Extract temps from "main" sub-object
                if let Some(main_block) = find_block(obj_str, "main") {
                    if let Some(t_min) = extract_json_float_as_i16(main_block, "temp_min") {
                        if t_min < global_min {
                            global_min = t_min;
                        }
                    }
                    if let Some(t_max) = extract_json_float_as_i16(main_block, "temp_max") {
                        if t_max > global_max {
                            global_max = t_max;
                        }
                    }
                }

                // Extract pop (precipitation probability 0.0-1.0)
                if let Some(pop) = extract_json_float_as_percent(obj_str, "pop") {
                    if pop > max_pop {
                        max_pop = pop;
                    }
                }

                pos = obj_end + 1;
                count += 1;
            }
            None => break,
        }
    }

    if global_min != i16::MAX {
        weather.temp_min = global_min;
    }
    if global_max != i16::MIN {
        weather.temp_max = global_max;
    }
    weather.pop_percent = max_pop;
}

// ---- Private helpers ----

/// Extract the weather condition and description from the first object in
/// the "weather" array.
fn parse_weather_condition(json: &str) -> (String<32>, String<64>) {
    let mut condition = String::new();
    let mut description = String::new();

    // Find "weather" array
    if let Some(idx) = json.find("\"weather\"") {
        let after = &json[idx..];
        if let Some(arr_start) = after.find('[') {
            let arr_json = &after[arr_start..];
            let bytes = arr_json.as_bytes();
            if let Some((obj_start, obj_end)) = find_next_object(bytes, 1) {
                let obj_str = &arr_json[obj_start..=obj_end];
                if let Some(main_val) = extract_json_string(obj_str, "main") {
                    let _ = condition.push_str(&main_val[..main_val.len().min(32)]);
                }
                if let Some(desc_val) = extract_json_string(obj_str, "description") {
                    let _ = description.push_str(&desc_val[..desc_val.len().min(64)]);
                }
            }
        }
    }

    if condition.is_empty() {
        let _ = condition.push_str("Unknown");
    }

    (condition, description)
}

/// Find a JSON block: `"key": { ... }` and return the `{ ... }` substring.
/// Skips occurrences where the value is not an object (e.g. `"main": "Clear"`).
fn find_block<'a>(json: &'a str, key: &str) -> Option<&'a str> {
    let search = {
        let mut s: String<128> = String::new();
        let _ = s.push('"');
        let _ = s.push_str(key);
        let _ = s.push_str("\":");
        s
    };

    let mut search_from = 0;
    loop {
        let idx = json[search_from..].find(search.as_str())?;
        let abs_idx = search_from + idx;
        let after = &json[abs_idx + search.len()..];
        let trimmed = after.trim_start();

        if trimmed.starts_with('{') {
            // Found an object value — parse it below
            let json_remaining = trimmed;
            return find_block_inner(json_remaining);
        }

        // Not an object value, skip past this match and keep looking
        search_from = abs_idx + search.len();
    }
}

/// Given a string starting with '{', find the matching '}' and return the substring.
fn find_block_inner(trimmed: &str) -> Option<&str> {
    let bytes = trimmed.as_bytes();
    let mut depth = 0;
    let mut pos = 0;
    while pos < bytes.len() {
        match bytes[pos] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&trimmed[..=pos]);
                }
            }
            b'"' => {
                // Skip string contents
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

/// Parse a JSON float value for a given key and round to i16.
/// Handles: `17.5`, `-3.2`, `20`, `-5`.
fn extract_json_float_as_i16(json: &str, key: &str) -> Option<i16> {
    let search = {
        let mut s: String<128> = String::new();
        let _ = s.push('"');
        let _ = s.push_str(key);
        let _ = s.push_str("\":");
        s
    };

    let idx = json.find(search.as_str())?;
    let after = &json[idx + search.len()..];
    let trimmed = after.trim_start();

    // Parse sign + digits + optional decimal
    let mut chars = trimmed.chars();
    let mut negative = false;
    let mut integer_part: i32 = 0;
    let mut frac_part: i32 = 0;
    let mut frac_divisor: i32 = 1;
    let mut in_frac = false;
    let mut started = false;

    // Check for negative sign
    if let Some(&c) = trimmed.as_bytes().first() {
        if c == b'-' {
            negative = true;
            chars.next();
        }
    }

    for c in chars {
        match c {
            '0'..='9' => {
                started = true;
                let d = (c as i32) - ('0' as i32);
                if in_frac {
                    frac_part = frac_part * 10 + d;
                    frac_divisor *= 10;
                } else {
                    integer_part = integer_part * 10 + d;
                }
            }
            '.' => {
                if !started {
                    return None;
                }
                in_frac = true;
            }
            _ => break, // comma, space, }, etc.
        }
    }

    if !started {
        return None;
    }

    // Round: if first fractional digit >= 5, round away from zero
    let round_up = if frac_divisor > 1 {
        frac_part * 10 / frac_divisor >= 5
    } else {
        false
    };

    let mut result = integer_part;
    if round_up {
        result += 1;
    }
    if negative {
        result = -result;
    }

    Some(result as i16)
}

/// Parse a JSON float (0.0..1.0) for a given key and convert to 0-100 percentage.
fn extract_json_float_as_percent(json: &str, key: &str) -> Option<u8> {
    let search = {
        let mut s: String<128> = String::new();
        let _ = s.push('"');
        let _ = s.push_str(key);
        let _ = s.push_str("\":");
        s
    };

    let idx = json.find(search.as_str())?;
    let after = &json[idx + search.len()..];
    let trimmed = after.trim_start();

    // Parse digits and decimal
    let mut integer_part: u32 = 0;
    let mut frac_part: u32 = 0;
    let mut frac_digits: u32 = 0;
    let mut in_frac = false;
    let mut started = false;

    for c in trimmed.chars() {
        match c {
            '0'..='9' => {
                started = true;
                let d = (c as u32) - ('0' as u32);
                if in_frac {
                    frac_part = frac_part * 10 + d;
                    frac_digits += 1;
                } else {
                    integer_part = integer_part * 10 + d;
                }
            }
            '.' => {
                in_frac = true;
            }
            _ => break,
        }
    }

    if !started {
        return None;
    }

    // Convert to percentage: integer_part * 100 + frac_part adjusted
    let mut percent = integer_part * 100;
    if frac_digits > 0 {
        // e.g. 0.45 -> frac_part=45, frac_digits=2 -> 45 * 100 / 100 = 45
        // e.g. 0.5 -> frac_part=5, frac_digits=1 -> 5 * 100 / 10 = 50
        let divisor = 10u32.pow(frac_digits);
        percent += frac_part * 100 / divisor;
    }

    Some(percent.min(100) as u8)
}

/// Extract a potentially negative JSON number for a given key.
fn extract_json_signed_number(json: &str, key: &str) -> Option<i32> {
    let search = {
        let mut s: String<128> = String::new();
        let _ = s.push('"');
        let _ = s.push_str(key);
        let _ = s.push_str("\":");
        s
    };

    let idx = json.find(search.as_str())?;
    let after = &json[idx + search.len()..];
    let trimmed = after.trim_start();

    let mut negative = false;
    let mut num: i32 = 0;
    let mut started = false;
    let mut chars = trimmed.chars();

    if let Some(first) = chars.next() {
        if first == '-' {
            negative = true;
        } else if first.is_ascii_digit() {
            started = true;
            num = (first as i32) - ('0' as i32);
        } else {
            return None;
        }
    }

    for c in chars {
        if c.is_ascii_digit() {
            started = true;
            num = num * 10 + (c as i32) - ('0' as i32);
        } else {
            break;
        }
    }

    if !started {
        return None;
    }

    Some(if negative { -num } else { num })
}

/// Convert a Unix timestamp + timezone offset (seconds) to local (hour, minute).
fn unix_to_local_hhmm(unix_secs: u32, tz_offset: i32) -> (u8, u8) {
    if unix_secs == 0 {
        return (0, 0);
    }
    let local_secs = unix_secs as i64 + tz_offset as i64;
    let day_secs = ((local_secs % 86400) + 86400) % 86400; // handle negative mod
    let hour = (day_secs / 3600) as u8;
    let minute = ((day_secs % 3600) / 60) as u8;
    (hour, minute)
}

#[cfg(test)]
mod tests {
    use super::*;

    // ---- Float parser tests ----

    #[test]
    fn test_float_positive() {
        let json = r#"{"temp": 17.5}"#;
        assert_eq!(extract_json_float_as_i16(json, "temp"), Some(18));
    }

    #[test]
    fn test_float_negative() {
        let json = r#"{"temp": -3.2}"#;
        assert_eq!(extract_json_float_as_i16(json, "temp"), Some(-3));
    }

    #[test]
    fn test_float_zero() {
        let json = r#"{"temp": 0.0}"#;
        assert_eq!(extract_json_float_as_i16(json, "temp"), Some(0));
    }

    #[test]
    fn test_float_integer() {
        let json = r#"{"temp": 20}"#;
        assert_eq!(extract_json_float_as_i16(json, "temp"), Some(20));
    }

    #[test]
    fn test_float_rounds_up() {
        let json = r#"{"temp": 5.5}"#;
        assert_eq!(extract_json_float_as_i16(json, "temp"), Some(6));
    }

    #[test]
    fn test_float_negative_rounds() {
        // -3.7 -> integer_part=3, frac >= 5 -> round up -> 4 -> negative -> -4
        let json = r#"{"temp": -3.7}"#;
        assert_eq!(extract_json_float_as_i16(json, "temp"), Some(-4));
    }

    // ---- Percent parser tests ----

    #[test]
    fn test_percent_zero() {
        let json = r#"{"pop": 0}"#;
        assert_eq!(extract_json_float_as_percent(json, "pop"), Some(0));
    }

    #[test]
    fn test_percent_45() {
        let json = r#"{"pop": 0.45}"#;
        assert_eq!(extract_json_float_as_percent(json, "pop"), Some(45));
    }

    #[test]
    fn test_percent_100() {
        let json = r#"{"pop": 1.0}"#;
        assert_eq!(extract_json_float_as_percent(json, "pop"), Some(100));
    }

    #[test]
    fn test_percent_50() {
        let json = r#"{"pop": 0.5}"#;
        assert_eq!(extract_json_float_as_percent(json, "pop"), Some(50));
    }

    // ---- URL builder tests ----

    #[test]
    fn test_build_current_url() {
        let url = build_current_url("32.07,34.77", "abc123");
        assert!(url.contains("lat=32.07"));
        assert!(url.contains("lon=34.77"));
        assert!(url.contains("units=metric"));
        assert!(url.contains("appid=abc123"));
        assert!(url.starts_with(CURRENT_URL));
    }

    #[test]
    fn test_build_forecast_url() {
        let url = build_forecast_url("32.07,34.77", "abc123");
        assert!(url.contains("lat=32.07"));
        assert!(url.contains("lon=34.77"));
        assert!(url.contains("cnt=3"));
        assert!(url.contains("appid=abc123"));
        assert!(url.starts_with(FORECAST_URL));
    }

    #[test]
    fn test_build_url_no_comma_no_location_params() {
        let url = build_current_url("London", "key");
        // Without a comma, no location params are appended
        assert!(!url.contains("lat="));
        assert!(!url.contains("q="));
    }

    // ---- Timezone conversion tests ----

    #[test]
    fn test_unix_to_local_hhmm() {
        // 1700000000 = 2023-11-14 22:13:20 UTC
        // UTC+2 (7200s) -> 00:13 next day
        let (h, m) = unix_to_local_hhmm(1700000000, 7200);
        assert_eq!(h, 0);
        assert_eq!(m, 13);
    }

    #[test]
    fn test_unix_to_local_negative_offset() {
        // 1700000000 = 2023-11-14 22:13:20 UTC
        // UTC-5 (-18000s) -> 17:13
        let (h, m) = unix_to_local_hhmm(1700000000, -18000);
        assert_eq!(h, 17);
        assert_eq!(m, 13);
    }

    #[test]
    fn test_unix_to_local_zero() {
        let (h, m) = unix_to_local_hhmm(0, 0);
        assert_eq!(h, 0);
        assert_eq!(m, 0);
    }

    // ---- Current weather parser tests ----

    #[test]
    fn test_parse_current_response() {
        let json = r#"{
            "coord": {"lon": 34.77, "lat": 32.07},
            "weather": [{"id": 800, "main": "Clear", "description": "clear sky", "icon": "01d"}],
            "main": {"temp": 22.5, "feels_like": 21.3, "temp_min": 20.0, "temp_max": 25.0, "humidity": 65},
            "sys": {"sunrise": 1700024400, "sunset": 1700062800},
            "timezone": 7200,
            "name": "Tel Aviv"
        }"#;

        let w = parse_current_response(json).unwrap();
        assert_eq!(w.temperature, 23); // 22.5 rounds up
        assert_eq!(w.feels_like, 21); // 21.3 rounds down
        assert_eq!(w.humidity, 65);
        assert_eq!(w.condition.as_str(), "Clear");
        assert_eq!(w.description.as_str(), "clear sky");
        // sunrise/sunset converted from unix+tz
        assert!(w.sunrise_hour < 24);
        assert!(w.sunset_hour < 24);
    }

    #[test]
    fn test_parse_current_response_missing_weather_array() {
        let json = r#"{
            "main": {"temp": 15.0, "humidity": 50},
            "timezone": 0
        }"#;
        let w = parse_current_response(json).unwrap();
        assert_eq!(w.temperature, 15);
        assert_eq!(w.condition.as_str(), "Unknown");
    }

    // ---- Forecast parser tests ----

    #[test]
    fn test_update_weather_from_forecast() {
        let json = r#"{
            "list": [
                {"main": {"temp_min": 15.2, "temp_max": 22.8}, "pop": 0.1},
                {"main": {"temp_min": 14.0, "temp_max": 25.5}, "pop": 0.45},
                {"main": {"temp_min": 13.8, "temp_max": 24.0}, "pop": 0.7}
            ]
        }"#;

        let mut w = Weather {
            temperature: 20,
            feels_like: 19,
            condition: String::new(),
            description: String::new(),
            humidity: 50,
            temp_min: 20,
            temp_max: 20,
            pop_percent: 0,
            sunrise_hour: 6,
            sunrise_minute: 30,
            sunset_hour: 17,
            sunset_minute: 45,
            timezone_offset_secs: 7200,
        };

        update_weather_from_forecast(&mut w, json);
        assert_eq!(w.temp_min, 14); // 13.8 rounds up to 14
        assert_eq!(w.temp_max, 26); // 25.5 rounds up to 26
        assert_eq!(w.pop_percent, 70);
    }

    #[test]
    fn test_update_weather_empty_list() {
        let json = r#"{"list": []}"#;
        let mut w = Weather {
            temperature: 20,
            feels_like: 19,
            condition: String::new(),
            description: String::new(),
            humidity: 50,
            temp_min: 20,
            temp_max: 20,
            pop_percent: 0,
            sunrise_hour: 6,
            sunrise_minute: 30,
            sunset_hour: 17,
            sunset_minute: 45,
            timezone_offset_secs: 7200,
        };
        update_weather_from_forecast(&mut w, json);
        // Should keep defaults when no data
        assert_eq!(w.temp_min, 20);
        assert_eq!(w.temp_max, 20);
        assert_eq!(w.pop_percent, 0);
    }

    #[test]
    fn test_update_weather_no_list() {
        let json = r#"{"error": "not found"}"#;
        let mut w = Weather {
            temperature: 20,
            feels_like: 19,
            condition: String::new(),
            description: String::new(),
            humidity: 50,
            temp_min: 20,
            temp_max: 20,
            pop_percent: 0,
            sunrise_hour: 6,
            sunrise_minute: 30,
            sunset_hour: 17,
            sunset_minute: 45,
            timezone_offset_secs: 7200,
        };
        update_weather_from_forecast(&mut w, json);
        assert_eq!(w.temp_min, 20); // unchanged
    }

    // ---- find_block tests ----

    #[test]
    fn test_find_block() {
        let json = r#"{"main": {"temp": 20}, "sys": {"sunrise": 100}}"#;
        let block = find_block(json, "main").unwrap();
        assert!(block.contains("\"temp\""));
        let sys = find_block(json, "sys").unwrap();
        assert!(sys.contains("\"sunrise\""));
    }

    #[test]
    fn test_find_block_missing() {
        let json = r#"{"foo": "bar"}"#;
        assert!(find_block(json, "main").is_none());
    }

    // ---- Signed number tests ----

    #[test]
    fn test_signed_number_positive() {
        let json = r#"{"timezone": 7200}"#;
        assert_eq!(extract_json_signed_number(json, "timezone"), Some(7200));
    }

    #[test]
    fn test_signed_number_negative() {
        let json = r#"{"timezone": -18000}"#;
        assert_eq!(extract_json_signed_number(json, "timezone"), Some(-18000));
    }

    #[test]
    fn test_signed_number_zero() {
        let json = r#"{"timezone": 0}"#;
        assert_eq!(extract_json_signed_number(json, "timezone"), Some(0));
    }

    // ---- Edge cases ----

    #[test]
    fn test_parse_current_truncated() {
        // Missing main block entirely
        let json = r#"{"weather": []}"#;
        assert!(parse_current_response(json).is_err());
    }

    #[test]
    fn test_forecast_3_entries() {
        // Only first 3 entries are processed (cnt=3)
        let json = r#"{"list": [
            {"main": {"temp_min": 10.0, "temp_max": 20.0}, "pop": 0.1},
            {"main": {"temp_min": 8.0, "temp_max": 24.0}, "pop": 0.5},
            {"main": {"temp_min": 12.0, "temp_max": 22.0}, "pop": 0.3},
            {"main": {"temp_min": 5.0, "temp_max": 30.0}, "pop": 0.9}
        ]}"#;

        let mut w = Weather {
            temperature: 20,
            feels_like: 19,
            condition: String::new(),
            description: String::new(),
            humidity: 50,
            temp_min: 20,
            temp_max: 20,
            pop_percent: 0,
            sunrise_hour: 6,
            sunrise_minute: 30,
            sunset_hour: 17,
            sunset_minute: 45,
            timezone_offset_secs: 7200,
        };

        update_weather_from_forecast(&mut w, json);
        // 4th entry (5/30/90%) should be ignored
        assert_eq!(w.temp_min, 8);
        assert_eq!(w.temp_max, 24);
        assert_eq!(w.pop_percent, 50);
    }
}
