// Network module - WiFi management and HTTP client
pub mod dhcp_server;
pub mod dns_server;
pub mod http_client;
pub mod mdns_server;
pub mod sntp;
pub mod wifi;

pub use http_client::{HttpClient, Response};
pub use sntp::{LocalDateTime, SntpTime};
pub use wifi::{NetworkError, ScannedNetwork, WiFiManager};
