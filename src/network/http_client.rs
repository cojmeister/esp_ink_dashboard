// HTTP Client module with TLS support via reqwless + embedded-tls
//
// Uses heap-allocated TLS buffers and TcpClientState to keep the async
// future small (important for embassy task arena sizing).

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

#[cfg(feature = "embedded")]
pub struct HttpClient {
    stack: &'static embassy_net::Stack<'static>,
}

#[cfg(feature = "embedded")]
impl HttpClient {
    pub fn new(stack: &'static embassy_net::Stack<'static>) -> Self {
        Self { stack }
    }

    pub async fn get(
        &mut self,
        url: &str,
        headers: &[(&str, &str)],
    ) -> Result<Response, NetworkError> {
        self.do_request(url, reqwless::request::Method::GET, headers, None)
            .await
    }

    pub async fn post(
        &mut self,
        url: &str,
        headers: &[(&str, &str)],
        body: &[u8],
    ) -> Result<Response, NetworkError> {
        self.do_request(url, reqwless::request::Method::POST, headers, Some(body))
            .await
    }

    async fn do_request(
        &mut self,
        url: &str,
        method: reqwless::request::Method,
        headers: &[(&str, &str)],
        body: Option<&[u8]>,
    ) -> Result<Response, NetworkError> {
        use reqwless::client::{HttpClient as ReqwlessClient, TlsConfig, TlsVerify};
        use reqwless::request::RequestBuilder;

        extern crate alloc;
        use alloc::boxed::Box;
        use alloc::vec;

        defmt::info!("HTTP request: {}", url);

        let stats = esp_alloc::HEAP.stats();
        defmt::info!("Heap before TLS alloc: {}", stats);

        // Heap-allocate TLS buffers — 6KB rx is enough for Google's TLS 1.3
        // cert records (~4-5KB). 16KB was eating too much main DRAM, leaving
        // only ~6KB free and crashing the WiFi blob's beacon parser.
        let mut tls_rx = vec![0u8; 6144].into_boxed_slice();
        let mut tls_tx = vec![0u8; 4096].into_boxed_slice();

        // Heap-allocate TcpClientState (~8KB)
        let tcp_state =
            Box::new(embassy_net::tcp::client::TcpClientState::<1, 4096, 4096>::new());

        let stats = esp_alloc::HEAP.stats();
        defmt::info!("Heap after TLS alloc: {}", stats);

        let seed = embassy_time::Instant::now().as_ticks();

        let tls_config =
            TlsConfig::new(seed, &mut *tls_rx, &mut *tls_tx, TlsVerify::None);

        let tcp_client =
            embassy_net::tcp::client::TcpClient::new(*self.stack, &tcp_state);
        let dns = embassy_net::dns::DnsSocket::new(*self.stack);

        let mut client = ReqwlessClient::new_with_tls(&tcp_client, &dns, tls_config);

        let mut header_buf = [0u8; 2048];

        let result = embassy_time::with_timeout(
            embassy_time::Duration::from_secs(15),
            async {
                let req_handle = client.request(method, url).await.map_err(|e| {
                    defmt::error!("Request error: {:?}", defmt::Debug2Format(&e));
                    NetworkError::ConnectionFailed
                })?;

                // Build and send request; body presence changes the return type
                // so we must branch and read body in each arm
                let mut response = Response::new();

                if let Some(body_data) = body {
                    let mut req_with_body = req_handle.headers(headers).body(body_data);
                    let resp = req_with_body
                        .send(&mut header_buf)
                        .await
                        .map_err(|e| {
                            defmt::error!("Send error: {:?}", defmt::Debug2Format(&e));
                            NetworkError::ConnectionFailed
                        })?;

                    response.status = resp.status.0;
                    let body = resp.body().read_to_end().await.map_err(|e| {
                        defmt::error!("Body error: {:?}", defmt::Debug2Format(&e));
                        NetworkError::ConnectionFailed
                    })?;
                    for &byte in body.iter() {
                        if response.body.push(byte).is_err() {
                            break;
                        }
                    }
                } else {
                    let mut req_with_headers = req_handle.headers(headers);
                    let resp = req_with_headers
                        .send(&mut header_buf)
                        .await
                        .map_err(|e| {
                            defmt::error!("Send error: {:?}", defmt::Debug2Format(&e));
                            NetworkError::ConnectionFailed
                        })?;

                    response.status = resp.status.0;
                    let body = resp.body().read_to_end().await.map_err(|e| {
                        defmt::error!("Body error: {:?}", defmt::Debug2Format(&e));
                        NetworkError::ConnectionFailed
                    })?;
                    for &byte in body.iter() {
                        if response.body.push(byte).is_err() {
                            break;
                        }
                    }
                }

                defmt::info!("HTTP {} - body {} bytes", response.status, response.body.len());
                Ok(response)
            },
        )
        .await;

        match result {
            Ok(inner) => inner,
            Err(_) => {
                defmt::error!("HTTP request timed out after 15s");
                Err(NetworkError::Timeout)
            }
        }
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
