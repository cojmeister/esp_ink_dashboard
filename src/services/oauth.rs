// OAuth 2.0 Device Code flow for Google APIs
//
// Implements the "device code" flow where the user authorizes on a separate
// device (phone/laptop) by visiting a URL and entering a code.
// See: https://developers.google.com/identity/protocols/oauth2/limited-input-device

use heapless::String;

/// Google's OAuth 2.0 device/token endpoints (used via HTTP proxy or direct HTTPS)
pub const DEVICE_CODE_URL: &str = "https://oauth2.googleapis.com/device/code";
pub const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";

/// Compile-time OAuth credentials loaded from .env
#[cfg(feature = "embedded")]
pub const GOOGLE_CLIENT_ID: &str = env!("GOOGLE_CLIENT_ID");
#[cfg(feature = "embedded")]
pub const GOOGLE_CLIENT_SECRET: &str = env!("GOOGLE_CLIENT_SECRET");

/// Scopes needed for Calendar read access
/// Note: tasks.readonly is not supported in the OAuth device flow
pub const SCOPES: &str = "https://www.googleapis.com/auth/calendar.readonly";

/// Response from the device code request
#[derive(Debug, Clone)]
pub struct DeviceCodeResponse {
    pub device_code: String<256>,
    pub user_code: String<16>,
    pub verification_url: String<64>,
    pub expires_in: u32,
    pub interval: u32,
}

/// Result of polling the token endpoint
#[derive(Debug)]
pub enum TokenPollResult {
    /// Tokens received successfully
    Success {
        access_token: String<512>,
        refresh_token: String<512>,
        expires_in: u64,
    },
    /// User hasn't authorized yet, keep polling
    Pending,
    /// Polling too fast, slow down
    SlowDown,
    /// User denied access
    AccessDenied,
    /// Device code expired
    Expired,
    /// Parse or other error
    Error,
}

/// Build the POST body for the device code request
pub fn build_device_code_body(client_id: &str) -> String<512> {
    let mut body = String::new();
    let _ = write_urlencoded(&mut body, "client_id", client_id);
    let _ = body.push('&');
    let _ = write_urlencoded(&mut body, "scope", SCOPES);
    body
}

/// Build the POST body for refreshing an access token
pub fn build_refresh_body(
    client_id: &str,
    client_secret: &str,
    refresh_token: &str,
) -> String<512> {
    let mut body = String::new();
    let _ = write_urlencoded(&mut body, "client_id", client_id);
    let _ = body.push('&');
    let _ = write_urlencoded(&mut body, "client_secret", client_secret);
    let _ = body.push('&');
    let _ = write_urlencoded(&mut body, "refresh_token", refresh_token);
    let _ = body.push('&');
    let _ = write_urlencoded(&mut body, "grant_type", "refresh_token");
    body
}

/// Build the POST body for token polling
pub fn build_token_poll_body(
    client_id: &str,
    client_secret: &str,
    device_code: &str,
) -> String<512> {
    let mut body = String::new();
    let _ = write_urlencoded(&mut body, "client_id", client_id);
    let _ = body.push('&');
    let _ = write_urlencoded(&mut body, "client_secret", client_secret);
    let _ = body.push('&');
    let _ = write_urlencoded(&mut body, "device_code", device_code);
    let _ = body.push('&');
    let _ = write_urlencoded(
        &mut body,
        "grant_type",
        "urn:ietf:params:oauth:grant-type:device_code",
    );
    body
}

/// Parse the JSON response from the device code endpoint
///
/// Expected JSON:
/// ```json
/// {
///   "device_code": "...",
///   "user_code": "ABCD-EFGH",
///   "verification_url": "https://www.google.com/device",
///   "expires_in": 1800,
///   "interval": 5
/// }
/// ```
pub fn parse_device_code_response(json: &str) -> Result<DeviceCodeResponse, ()> {
    // Parse individual fields from JSON using simple extraction
    let device_code = extract_json_string(json, "device_code").ok_or(())?;
    let user_code = extract_json_string(json, "user_code").ok_or(())?;
    // Google may return either "verification_url" or "verification_uri" (RFC 8628).
    // Default to Google's well-known URL as safety net if body was truncated.
    let verification_url = extract_json_string(json, "verification_url")
        .or_else(|| extract_json_string(json, "verification_uri"))
        .unwrap_or("https://www.google.com/device");
    let expires_in = extract_json_number(json, "expires_in").unwrap_or(1800);
    let interval = extract_json_number(json, "interval").unwrap_or(5);

    Ok(DeviceCodeResponse {
        device_code: String::try_from(device_code).map_err(|_| ())?,
        user_code: String::try_from(user_code).map_err(|_| ())?,
        verification_url: String::try_from(verification_url).map_err(|_| ())?,
        expires_in,
        interval,
    })
}

/// Parse the JSON response from the token endpoint
///
/// Success:
/// ```json
/// { "access_token": "...", "refresh_token": "...", "expires_in": 3600, "token_type": "Bearer" }
/// ```
///
/// Pending:
/// ```json
/// { "error": "authorization_pending" }
/// ```
pub fn parse_token_response(json: &str) -> Result<TokenPollResult, ()> {
    // Check for error responses first
    if let Some(error) = extract_json_string(json, "error") {
        return Ok(match error {
            "authorization_pending" => TokenPollResult::Pending,
            "slow_down" => TokenPollResult::SlowDown,
            "access_denied" => TokenPollResult::AccessDenied,
            "expired_token" => TokenPollResult::Expired,
            _ => TokenPollResult::Error,
        });
    }

    // Try to parse success response
    let access_token = extract_json_string(json, "access_token").ok_or(())?;
    let refresh_token = extract_json_string(json, "refresh_token").unwrap_or("");
    let expires_in = extract_json_number(json, "expires_in").unwrap_or(3600) as u64;

    Ok(TokenPollResult::Success {
        access_token: String::try_from(access_token).map_err(|_| ())?,
        refresh_token: String::try_from(refresh_token).map_err(|_| ())?,
        expires_in,
    })
}

/// Simple JSON string field extractor (avoids pulling in full serde for these small responses)
pub fn extract_json_string<'a>(json: &'a str, key: &str) -> Option<&'a str> {
    // Look for "key": "value" pattern
    let search = {
        let mut s: String<128> = String::new();
        let _ = s.push('"');
        let _ = s.push_str(key);
        let _ = s.push_str("\":");
        s
    };

    let idx = json.find(search.as_str())?;
    let after_key = &json[idx + search.len()..];
    let trimmed = after_key.trim_start();

    if !trimmed.starts_with('"') {
        return None;
    }

    let value_start = 1; // skip opening quote
    let value_str = &trimmed[value_start..];

    // Find closing quote (handle escaped quotes)
    let mut end = 0;
    let mut chars = value_str.chars();
    loop {
        match chars.next() {
            Some('\\') => {
                // Skip escaped character
                end += 1;
                if chars.next().is_some() {
                    end += 1;
                }
            }
            Some('"') => break,
            Some(c) => {
                end += c.len_utf8();
            }
            None => return None,
        }
    }

    Some(&value_str[..end])
}

/// Simple JSON number field extractor
pub fn extract_json_number(json: &str, key: &str) -> Option<u32> {
    let search = {
        let mut s: String<128> = String::new();
        let _ = s.push('"');
        let _ = s.push_str(key);
        let _ = s.push_str("\":");
        s
    };

    let idx = json.find(search.as_str())?;
    let after_key = &json[idx + search.len()..];
    let trimmed = after_key.trim_start();

    // Extract digits
    let num_str: &str = {
        let end = trimmed
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(trimmed.len());
        &trimmed[..end]
    };

    num_str.parse().ok()
}

// URL-encode a key=value pair into the target string
fn write_urlencoded(target: &mut String<512>, key: &str, value: &str) -> Result<(), ()> {
    let _ = target.push_str(key);
    let _ = target.push('=');
    // Simple URL encoding: only encode characters that need it
    for c in value.chars() {
        match c {
            'A'..='Z' | 'a'..='z' | '0'..='9' | '-' | '_' | '.' | '~' => {
                let _ = target.push(c);
            }
            ' ' => {
                let _ = target.push('+');
            }
            ':' => {
                let _ = target.push_str("%3A");
            }
            '/' => {
                let _ = target.push_str("%2F");
            }
            '@' => {
                let _ = target.push_str("%40");
            }
            _ => {
                // Percent-encode other characters
                let byte = c as u8;
                let _ = target.push('%');
                let hex_chars = b"0123456789ABCDEF";
                let _ = target.push(hex_chars[(byte >> 4) as usize] as char);
                let _ = target.push(hex_chars[(byte & 0xF) as usize] as char);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_build_device_code_body() {
        let body = build_device_code_body("my-client-id.apps.googleusercontent.com");
        let s = body.as_str();
        assert!(s.contains("client_id=my-client-id.apps.googleusercontent.com"));
        assert!(s.contains("scope="));
        assert!(s.contains("calendar.readonly"));
        assert!(!s.contains("tasks.readonly"));
    }

    #[test]
    fn test_build_refresh_body() {
        let body = build_refresh_body("client-id", "client-secret", "1//0abcdef");
        let s = body.as_str();
        assert!(s.contains("client_id=client-id"));
        assert!(s.contains("client_secret=client-secret"));
        assert!(s.contains("refresh_token=1%2F%2F0abcdef"));
        assert!(s.contains("grant_type=refresh_token"));
    }

    #[test]
    fn test_build_token_poll_body() {
        let body = build_token_poll_body("client-id", "client-secret", "device-code-123");
        let s = body.as_str();
        assert!(s.contains("client_id=client-id"));
        assert!(s.contains("client_secret=client-secret"));
        assert!(s.contains("device_code=device-code-123"));
        assert!(s.contains("grant_type=urn"));
    }

    #[test]
    fn test_parse_device_code_response() {
        let json = r#"{
            "device_code": "AH-1Ng1234567890",
            "user_code": "ABCD-EFGH",
            "verification_url": "https://www.google.com/device",
            "expires_in": 1800,
            "interval": 5
        }"#;

        let resp = parse_device_code_response(json).unwrap();
        assert_eq!(resp.device_code.as_str(), "AH-1Ng1234567890");
        assert_eq!(resp.user_code.as_str(), "ABCD-EFGH");
        assert_eq!(resp.verification_url.as_str(), "https://www.google.com/device");
        assert_eq!(resp.expires_in, 1800);
        assert_eq!(resp.interval, 5);
    }

    #[test]
    fn test_parse_token_response_success() {
        let json = r#"{
            "access_token": "ya29.a0Af1234567890",
            "refresh_token": "1//0abcdef",
            "expires_in": 3600,
            "token_type": "Bearer",
            "scope": "https://www.googleapis.com/auth/calendar.readonly"
        }"#;

        let result = parse_token_response(json).unwrap();
        match result {
            TokenPollResult::Success {
                access_token,
                refresh_token,
                expires_in,
            } => {
                assert_eq!(access_token.as_str(), "ya29.a0Af1234567890");
                assert_eq!(refresh_token.as_str(), "1//0abcdef");
                assert_eq!(expires_in, 3600);
            }
            _ => panic!("Expected Success"),
        }
    }

    #[test]
    fn test_parse_token_response_pending() {
        let json = r#"{"error": "authorization_pending"}"#;
        let result = parse_token_response(json).unwrap();
        assert!(matches!(result, TokenPollResult::Pending));
    }

    #[test]
    fn test_parse_token_response_slow_down() {
        let json = r#"{"error": "slow_down"}"#;
        let result = parse_token_response(json).unwrap();
        assert!(matches!(result, TokenPollResult::SlowDown));
    }

    #[test]
    fn test_parse_token_response_access_denied() {
        let json = r#"{"error": "access_denied"}"#;
        let result = parse_token_response(json).unwrap();
        assert!(matches!(result, TokenPollResult::AccessDenied));
    }

    #[test]
    fn test_parse_token_response_expired() {
        let json = r#"{"error": "expired_token"}"#;
        let result = parse_token_response(json).unwrap();
        assert!(matches!(result, TokenPollResult::Expired));
    }

    #[test]
    fn test_extract_json_string() {
        let json = r#"{"foo": "bar", "baz": "qux"}"#;
        assert_eq!(extract_json_string(json, "foo"), Some("bar"));
        assert_eq!(extract_json_string(json, "baz"), Some("qux"));
        assert_eq!(extract_json_string(json, "missing"), None);
    }

    #[test]
    fn test_extract_json_number() {
        let json = r#"{"count": 42, "name": "test"}"#;
        assert_eq!(extract_json_number(json, "count"), Some(42));
        assert_eq!(extract_json_number(json, "missing"), None);
    }

    #[test]
    fn test_url_encoding() {
        let mut s: String<512> = String::new();
        write_urlencoded(&mut s, "scope", "https://www.googleapis.com/auth/calendar.readonly").unwrap();
        assert_eq!(
            s.as_str(),
            "scope=https%3A%2F%2Fwww.googleapis.com%2Fauth%2Fcalendar.readonly"
        );
    }

    #[test]
    fn test_parse_device_code_missing_fields() {
        let json = r#"{"user_code": "ABCD"}"#;
        assert!(parse_device_code_response(json).is_err());
    }
}
