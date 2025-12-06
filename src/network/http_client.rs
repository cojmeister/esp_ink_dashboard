// HTTP Client module - simplified for Phase 3
// Full implementation will be completed in Phase 4 when we need to call external APIs

use super::NetworkError;
use heapless::Vec;

const MAX_RESPONSE_SIZE: usize = 4096;

/// HTTP Response
#[derive(Debug)]
pub struct Response {
    pub status: u16,
    pub body: Vec<u8, MAX_RESPONSE_SIZE>,
}

impl Response {
    pub fn new() -> Self {
        Self {
            status: 0,
            body: Vec::new(),
        }
    }

    pub fn body_as_str(&self) -> Result<&str, core::str::Utf8Error> {
        core::str::from_utf8(&self.body)
    }
}

impl Default for Response {
    fn default() -> Self {
        Self::new()
    }
}

// Simplified HTTP client - full implementation deferred to Phase 4
// For Phase 3, we only need the web server (incoming HTTP), not outgoing HTTP requests
#[cfg(feature = "embedded")]
pub struct HttpClient {
    // Will be implemented when we need to call external APIs in Phase 4
}

#[cfg(feature = "embedded")]
impl HttpClient {
    pub fn new() -> Self {
        Self {}
    }

    // Placeholder - will be implemented in Phase 4
    pub async fn get(
        &mut self,
        _url: &str,
        _headers: &[(&str, &str)],
    ) -> Result<Response, NetworkError> {
        // TODO: Implement in Phase 4 when we need to fetch from Google Calendar, etc.
        Err(NetworkError::ConnectionFailed)
    }

    pub async fn post(
        &mut self,
        _url: &str,
        _headers: &[(&str, &str)],
        _body: &[u8],
    ) -> Result<Response, NetworkError> {
        // TODO: Implement in Phase 4 when we need to call APIs
        Err(NetworkError::ConnectionFailed)
    }
}

// Mock implementation for testing
#[cfg(not(feature = "embedded"))]
pub struct HttpClient;

#[cfg(not(feature = "embedded"))]
impl HttpClient {
    pub fn new() -> Self {
        Self
    }

    pub async fn get(
        &mut self,
        _url: &str,
        _headers: &[(&str, &str)],
    ) -> Result<Response, NetworkError> {
        Ok(Response::default())
    }

    pub async fn post(
        &mut self,
        _url: &str,
        _headers: &[(&str, &str)],
        _body: &[u8],
    ) -> Result<Response, NetworkError> {
        Ok(Response::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_response_creation() {
        let response = Response::new();
        assert_eq!(response.status, 0);
        assert_eq!(response.body.len(), 0);
    }

    #[test]
    fn test_response_body_as_str() {
        let mut response = Response::new();
        response.body.push(b'h').unwrap();
        response.body.push(b'i').unwrap();
        assert_eq!(response.body_as_str().unwrap(), "hi");
    }

    #[test]
    fn test_mock_client() {
        let _client = HttpClient::new();
    }
}
