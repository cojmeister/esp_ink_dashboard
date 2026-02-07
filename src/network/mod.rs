// Network module - WiFi management and HTTP client
pub mod dhcp_server;
pub mod dns_server;
pub mod http_client;
pub mod mdns_server;
pub mod wifi;

pub use http_client::{HttpClient, Response};
pub use wifi::{NetworkError, ScannedNetwork, WiFiManager};
