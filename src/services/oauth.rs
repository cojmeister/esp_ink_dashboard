// OAuth 2.0 Authorization Code flow for Google APIs
//
// Implements the "authorization code" flow where the user authorizes via a
// browser link and pastes the resulting code back into the ESP32 web UI.
// See: https://developers.google.com/identity/protocols/oauth2/native-app

use heapless::String;

/// Google's OAuth 2.0 endpoints
pub const AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
pub const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";

/// Redirect URI for Desktop OAuth clients (loopback — allowed by default, no registration needed)
pub const REDIRECT_URI: &str = "http://localhost";

/// Compile-time OAuth credentials loaded from .env
#[cfg(feature = "embedded")]
pub const GOOGLE_CLIENT_ID: &str = env!("GOOGLE_CLIENT_ID");
#[cfg(feature = "embedded")]
pub const GOOGLE_CLIENT_SECRET: &str = env!("GOOGLE_CLIENT_SECRET");

/// Scopes needed for Calendar and Tasks read access
pub const SCOPES: &str = "https://www.googleapis.com/auth/calendar.readonly https://www.googleapis.com/auth/tasks.readonly";

/// Result of a token exchange or refresh request
#[derive(Debug)]
pub enum TokenResult {
    /// Tokens received successfully
    Success {
        access_token: String<512>,
        refresh_token: String<512>,
        expires_in: u64,
    },
    /// User denied access
    AccessDenied,
    /// Parse or other error
    Error,
}

/// Build the full authorization URL the user should visit in their browser.
///
/// Returns a URL like:
/// `https://accounts.google.com/o/oauth2/v2/auth?client_id=...&redirect_uri=http://localhost&response_type=code&scope=...&access_type=offline&prompt=consent`
pub fn build_auth_url(client_id: &str) -> String<768> {
    let mut url: String<768> = String::new();
    let _ = url.push_str(AUTH_URL);
    let _ = url.push_str("?client_id=");
    let _ = url.push_str(client_id);
    let _ = url.push_str("&redirect_uri=");
    let _ = url.push_str("http%3A%2F%2Flocalhost");
    let _ = url.push_str("&response_type=code");
    let _ = url.push_str("&scope=");
    // URL-encode the scopes (space -> +)
    for c in SCOPES.chars() {
        match c {
            ' ' => { let _ = url.push('+'); }
            ':' => { let _ = url.push_str("%3A"); }
            '/' => { let _ = url.push_str("%2F"); }
            _ => { let _ = url.push(c); }
        }
    }
    let _ = url.push_str("&access_type=offline");
    let _ = url.push_str("&prompt=consent");
    url
}

/// Build the POST body to exchange an authorization code for tokens
pub fn build_token_exchange_body(
    client_id: &str,
    client_secret: &str,
    code: &str,
) -> String<512> {
    let mut body = String::new();
    let _ = write_urlencoded(&mut body, "grant_type", "authorization_code");
    let _ = body.push('&');
    let _ = write_urlencoded(&mut body, "code", code);
    let _ = body.push('&');
    let _ = write_urlencoded(&mut body, "redirect_uri", REDIRECT_URI);
    let _ = body.push('&');
    let _ = write_urlencoded(&mut body, "client_id", client_id);
    let _ = body.push('&');
    let _ = write_urlencoded(&mut body, "client_secret", client_secret);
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

/// Parse the JSON response from the token endpoint
///
/// Success:
/// ```json
/// { "access_token": "...", "refresh_token": "...", "expires_in": 3600, "token_type": "Bearer" }
/// ```
///
/// Error:
/// ```json
/// { "error": "access_denied" }
/// ```
pub fn parse_token_response(json: &str) -> Result<TokenResult, ()> {
    // Check for error responses first
    if let Some(error) = extract_json_string(json, "error") {
        return Ok(match error {
            "access_denied" => TokenResult::AccessDenied,
            _ => TokenResult::Error,
        });
    }

    // Try to parse success response
    let access_token = extract_json_string(json, "access_token").ok_or(())?;
    let refresh_token = extract_json_string(json, "refresh_token").unwrap_or("");
    let expires_in = extract_json_number(json, "expires_in").unwrap_or(3600) as u64;

    Ok(TokenResult::Success {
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

/// Unescape a JSON string value into a heapless String.
///
/// Handles: `\"` `\\` `\/` `\n` `\r` `\t` and `\uXXXX` (BMP codepoints).
/// Characters beyond the capacity are silently dropped.
pub fn json_unescape<const N: usize>(raw: &str) -> String<N> {
    let mut out = String::<N>::new();
    let bytes = raw.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            match bytes[i + 1] {
                b'"' => { let _ = out.push('"'); i += 2; }
                b'\\' => { let _ = out.push('\\'); i += 2; }
                b'/' => { let _ = out.push('/'); i += 2; }
                b'n' => { let _ = out.push('\n'); i += 2; }
                b'r' => { let _ = out.push('\r'); i += 2; }
                b't' => { let _ = out.push('\t'); i += 2; }
                b'u' if i + 5 < bytes.len() => {
                    // \uXXXX — parse 4 hex digits
                    if let Ok(hex_str) = core::str::from_utf8(&bytes[i + 2..i + 6]) {
                        if let Ok(cp) = u32::from_str_radix(hex_str, 16) {
                            if let Some(ch) = char::from_u32(cp) {
                                let _ = out.push(ch);
                            }
                        }
                    }
                    i += 6;
                }
                _ => {
                    // Unknown escape, keep as-is
                    let _ = out.push('\\');
                    i += 1;
                }
            }
        } else {
            // Regular byte — could be multi-byte UTF-8
            if let Some(ch) = raw[i..].chars().next() {
                let _ = out.push(ch);
                i += ch.len_utf8();
            } else {
                i += 1;
            }
        }
    }
    out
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
    fn test_build_auth_url() {
        let url = build_auth_url("my-client-id.apps.googleusercontent.com");
        let s = url.as_str();
        assert!(s.starts_with("https://accounts.google.com/o/oauth2/v2/auth?"));
        assert!(s.contains("client_id=my-client-id.apps.googleusercontent.com"));
        assert!(s.contains("redirect_uri=http%3A%2F%2Flocalhost"));
        assert!(s.contains("response_type=code"));
        assert!(s.contains("scope="));
        assert!(s.contains("calendar.readonly"));
        assert!(s.contains("tasks.readonly"));
        assert!(s.contains("access_type=offline"));
        assert!(s.contains("prompt=consent"));
    }

    #[test]
    fn test_build_token_exchange_body() {
        let body = build_token_exchange_body("client-id", "client-secret", "4/0abc123");
        let s = body.as_str();
        assert!(s.contains("grant_type=authorization_code"));
        assert!(s.contains("code=4%2F0abc123"));
        assert!(s.contains("redirect_uri=http%3A%2F%2Flocalhost"));
        assert!(s.contains("client_id=client-id"));
        assert!(s.contains("client_secret=client-secret"));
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
            TokenResult::Success {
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
    fn test_parse_token_response_access_denied() {
        let json = r#"{"error": "access_denied"}"#;
        let result = parse_token_response(json).unwrap();
        assert!(matches!(result, TokenResult::AccessDenied));
    }

    #[test]
    fn test_parse_token_response_other_error() {
        let json = r#"{"error": "invalid_grant"}"#;
        let result = parse_token_response(json).unwrap();
        assert!(matches!(result, TokenResult::Error));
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
    fn test_json_unescape_plain() {
        let result: String<64> = json_unescape("hello world");
        assert_eq!(result.as_str(), "hello world");
    }

    #[test]
    fn test_json_unescape_unicode() {
        // \u003e is >, \u003c is <
        let result: String<64> = json_unescape(r"A-EBC-\u003eG-EBC");
        assert_eq!(result.as_str(), "A-EBC->G-EBC");
    }

    #[test]
    fn test_json_unescape_escaped_quotes() {
        let result: String<64> = json_unescape(r#"say \"hello\""#);
        assert_eq!(result.as_str(), "say \"hello\"");
    }

    #[test]
    fn test_json_unescape_backslash_and_newline() {
        let result: String<64> = json_unescape(r"line1\nline2\\end");
        assert_eq!(result.as_str(), "line1\nline2\\end");
    }

    #[test]
    fn test_json_unescape_unicode_lt_gt() {
        let result: String<128> = json_unescape(r"Do PCAP of A-EBC-\u003eG-EBC for Kosta");
        assert_eq!(result.as_str(), "Do PCAP of A-EBC->G-EBC for Kosta");
    }
}
