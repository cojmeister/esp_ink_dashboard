#![cfg_attr(not(test), no_std)]
#![cfg_attr(all(not(test), target_arch = "riscv32"), no_main)]

#[cfg(all(not(test), feature = "embedded"))]
extern crate alloc;

pub mod display;
pub mod layout;
pub mod network;
pub mod ota;
pub mod power;
pub mod services;
pub mod storage;
pub mod web;
