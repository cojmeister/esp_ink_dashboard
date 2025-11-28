# Testing in no_std Embedded Projects

This project demonstrates how to enable unit testing in a `no_std` embedded Rust project without requiring the target hardware.

## The Challenge

Traditional embedded Rust projects face a dilemma:
- Setting a default target in `.cargo/config.toml` enables easy builds for hardware
- But `cargo test` tries to use that embedded target, which lacks std and the test framework
- This makes unit testing hardware-independent logic difficult

## Our Solution

We use conditional compilation and feature flags to support both embedded builds and host-based testing:

### 1. Conditional `no_std` in lib.rs

```rust
#![cfg_attr(not(test), no_std)]
#![cfg_attr(all(not(test), target_arch = "xtensa"), no_main)]
```

When running tests, the code compiles with std support on the host system.

### 2. Optional Embedded Dependencies

All ESP32-specific dependencies are marked as `optional` in Cargo.toml:

```toml
[dependencies]
esp-hal = { version = "=1.0.0-rc.0", features = ["..."], optional = true }
# ... other embedded deps

[features]
default = ["embedded"]
embedded = ["esp-hal", "esp-wifi", ...]
```

### 3. Conditional Build Script

The `build.rs` only adds embedded linker scripts when the `embedded` feature is enabled:

```rust
#[cfg(feature = "embedded")]
{
    println!("cargo:rustc-link-arg=-Tdefmt.x");
    println!("cargo:rustc-link-arg=-Tlinkall.x");
}
```

### 4. No Default Target in Config

`.cargo/config.toml` does NOT set a default target:

```toml
# No [build] target = "..." here!
# This allows cargo test to use the host target

[target.xtensa-esp32-none-elf]
runner = "espflash flash ..."
rustflags = ["-C", "link-arg=-nostartfiles"]
```

## Usage

### Running Tests (Host)

```bash
# Run all unit tests on your development machine
cargo test --lib --no-default-features

# Or use the shorthand alias
cargo t
```

**Important:** The standard `cargo test` command does NOT work because:
- Cargo doesn't allow overriding built-in commands with aliases
- You must explicitly use `--lib --no-default-features` or the `cargo t` alias

Tests run using the standard Rust test framework on your host system (x86_64, ARM, etc.).

### Building for ESP32

```bash
# Explicit target and build-std required
cargo build --target xtensa-esp32-none-elf -Zbuild-std=alloc,core

# Or use the convenience script
./build.sh
```

### Flashing to Hardware

```bash
# Build and flash in one command
./flash.sh
```

## What Gets Tested

Currently, we test hardware-independent logic:
- **Text truncation** (display/renderer.rs): Font-aware text fitting
- **DateTime formatting** (layout/mod.rs): Date/time string generation
- **Data structures**: Creation and validation of dashboard data types

Future additions can include:
- Configuration parsing
- OAuth token refresh logic
- Layout calculations
- Mock HTTP responses

## What Doesn't Need Testing on Host

Hardware-specific code (SPI communication, display driver, WiFi) should be tested:
- Manually on hardware
- With integration tests on actual ESP32
- Using defmt-test for on-device testing (future enhancement)

## Benefits

✅ Fast feedback loop - tests run in milliseconds on host  
✅ No hardware required for testing business logic  
✅ Standard Rust test framework with `cargo test`  
✅ CI/CD friendly - runs in any Linux/Mac/Windows environment  
✅ Clean separation between hardware and logic  

## Inspired By

This approach was inspired by a solution shared on the Rust Embedded forum, where conditional compilation allows a single crate to support both embedded builds and host-based testing without requiring separate crates or complex build configurations.
