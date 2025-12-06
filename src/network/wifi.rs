// use crate::storage::WiFiConfig;
// use esp_wifi::{init, EspWifiController};
// use heapless::Vec;

// #[cfg(feature = "embedded")]
// use defmt::Format;

// const MAX_NETWORKS: usize = 10;

// /// Display errors
// #[cfg_attr(feature = "embedded", derive(Format))]
// #[derive(Debug)]
// pub enum NetworkError {
//     ConnectionFailed,
//     DisconnectionFailed,
//     ScanFailed,
// }

// #[cfg_attr(feature = "embedded", derive(Format))]
// #[derive(Debug)]
// pub struct WiFiManager {
//     controller: EspWifiController<'static>,
// }

// #[cfg_attr(feature = "embedded", derive(Format))]
// #[derive(Debug)]
// pub struct AccessPoint {}

// impl WiFiManager {
//     pub async fn new() -> Result<Self, NetworkError> {
//         let controller = todo!("Init the controller");
//         Ok(Self { controller })
//     }

//     pub async fn connect(&mut self, _config: &WiFiConfig) -> Result<(), NetworkError> {
//         todo!("Implement")
//     }
//     pub async fn disconnect(&mut self) -> Result<(), NetworkError> {
//         todo!("Implement me!");
//     }
//     pub fn is_connected(&self) -> bool {
//         todo!("Implement me!");
//     }
//     pub async fn scan_networks(&mut self) -> Result<Vec<AccessPoint, MAX_NETWORKS>, NetworkError> {
//         todo!("Implement me!");
//     }
// }
