#![cfg_attr(not(test), no_std)]
#![cfg_attr(all(not(test), target_arch = "xtensa"), no_main)]

pub mod display;
pub mod layout;
pub mod network;
pub mod ota;
pub mod power;
pub mod services;
pub mod storage;
pub mod web;
