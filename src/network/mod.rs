// Network module - WiFi management and HTTP client
pub mod http_client;
pub mod wifi;

pub use http_client::{HttpClient, Response};
pub use wifi::{NetworkError, WiFiManager};
