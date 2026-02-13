# WiFi blob crashes when DRAM headroom drops below ~10KB (blocks TLS/HTTPS on ESP32)

## Summary

On bare-metal ESP32 (Xtensa, `no_std`, `esp-hal` 1.0.0-rc.0 + `esp-wifi` 0.15.0), the WiFi binary blob crashes with `LoadStoreError` in `scan_parse_beacon` whenever heap allocations reduce main DRAM free space below approximately 8-10KB. This makes TLS/HTTPS (via `reqwless` 0.13.0 + `embedded-tls`) impossible, since the TLS handshake buffers require ~18KB of heap allocation that pushes main DRAM below the crash threshold.

The crash is **not** caused by the TLS handshake itself — it occurs before any network I/O, immediately after heap allocation. It also occurs regardless of CPU clock speed (tested at both 240 MHz and 80 MHz).

## Environment

| Component | Version |
|---|---|
| Chip | ESP32 (vanilla, not S2/S3/C3) |
| `esp-hal` | `=1.0.0-rc.0` |
| `esp-wifi` | `0.15.0` |
| `esp-alloc` | `0.8.0` |
| `embassy-executor` | `0.7.0` |
| `embassy-net` | `0.6.0` |
| `smoltcp` | `0.12.0` |
| `reqwless` | `0.13.0` (feature: `embedded-tls`) |
| Target | `xtensa-esp32-none-elf` |
| Runtime | Embassy async, `no_std`, bare-metal (no ESP-IDF) |

### Heap configuration

```rust
// main.rs
esp_alloc::heap_allocator!(size: 72 * 1024);  // Region 0: main DRAM
esp_alloc::heap_allocator!(#[link_section = ".dram2_uninit"] size: 64 * 1024);  // Region 1: dram2_seg
```

### WiFi buffer configuration (`.cargo/config.toml`)

```toml
ESP_WIFI_CONFIG_STATIC_RX_BUF_NUM="3"    # Default: 10
ESP_WIFI_CONFIG_DYNAMIC_RX_BUF_NUM="16"  # Default: 32
ESP_WIFI_CONFIG_DYNAMIC_TX_BUF_NUM="16"  # Default: 32
ESP_WIFI_CONFIG_RX_BA_WIN="3"            # Default: 6
```

## Steps to reproduce

1. Set up an ESP32 project with `esp-hal` 1.0.0-rc.0, `esp-wifi` 0.15.0, `esp-alloc` 0.8.0, and Embassy
2. Configure heap with two regions: 72KB main DRAM + 64KB `dram2_seg`
3. Connect to WiFi in STA mode (WiFi is stable at this point)
4. Heap-allocate ~18KB of buffers for TLS (or any large allocation that reduces main DRAM free space below ~10KB):
   ```rust
   let mut tls_rx = alloc::vec![0u8; 6144].into_boxed_slice();
   let mut tls_tx = alloc::vec![0u8; 4096].into_boxed_slice();
   let tcp_state = Box::new(TcpClientState::<1, 4096, 4096>::new()); // ~8KB
   // Total: ~18KB allocated from region 0 (main DRAM)
   ```
5. WiFi blob crashes in background task (`scan_parse_beacon`) with `LoadStoreError`

The crash happens **without** initiating any TLS handshake or network request. The heap allocation alone is sufficient to trigger it.

## Observed behavior

### Heap state before and after allocation

```
Heap before TLS alloc:
  Region 0 (main DRAM): used=45,236, free=28,532
  Region 1 (dram2_seg): used=0, free=65,536

Heap after TLS alloc:
  Region 0 (main DRAM): used=63,672, free=8,320   ← only 8KB left
  Region 1 (dram2_seg): used=0, free=65,536       ← completely unused!
```

All 18,436 bytes were allocated from Region 0 (main DRAM). `esp_alloc` fills Region 0 completely before falling through to Region 1 (`dram2_seg`), leaving 65KB of `dram2_seg` untouched while starving main DRAM.

### Crash log

```
INFO  HTTP request: https://httpbin.org/get
INFO  Heap before TLS alloc: {"used":45236,"free":92292}
INFO  Heap after TLS alloc: {"used":63672,"free":73592}
ERROR Exception 'LoadStoreError' mepc=0x40143dc0 mtval=0x00000000

  ...

  RA         : 0x40143e78
  SP         : 0x3ffe3dc0
  A0         : 0x840143e7
  A1         : 0x3ffe3dc0
  A2         : 0x40143dc0  ← points into flash instruction memory (should be DRAM)
  ...

0x40143dc0 - scan_parse_beacon
    at ??:??
0x4014e7d4 - ppTask
    at ??:??
0x420200ec - esp_wifi::preempt::preempt_xtensa::task_create::{closure#0}
    at /home/user/.cargo/registry/src/index.crates.io/esp-wifi-0.15.0/src/preempt/preempt_xtensa.rs:19
```

The `EXCVADDR` (A2 register) is `0x40143dc0`, which is in flash/IRAM — not a valid data pointer. The WiFi blob's internal pointer table has been corrupted to point at instruction memory instead of DRAM.

### Test at 80 MHz (APB clock sync hypothesis)

We hypothesized that at 240 MHz, the CPU runs 3x faster than the WiFi blob's APB clock (always 80 MHz), creating race conditions. Setting `CpuClock::_80MHz` to synchronize the clocks produced the **identical crash** — same function, same pattern, same DRAM threshold. CPU clock speed is not a factor.

### Test with reduced TLS buffers

| `tls_rx` size | Total alloc | Region 0 free after | Crash? |
|---|---|---|---|
| 16,384 | ~28KB | 6,276 bytes | Yes — `LoadStoreError` in `scan_parse_beacon` |
| 6,144 | ~18KB | 8,320 bytes | Yes — `LoadStoreError` in `scan_parse_beacon` |

Both crash identically. The threshold appears to be around 8-10KB of free main DRAM — below that, the blob's internal pointers get corrupted.

### WiFi buffer count sensitivity

| DYNAMIC_RX/TX | Behavior |
|---|---|
| 6 / 6 | WiFi stable for basic HTTP, but TLS alloc causes crash |
| 16 / 16 | WiFi stable for basic HTTP, but TLS alloc causes crash |
| 32 / 32 | Crashes during **idle** WiFi operation — `InstrProhibited` at PC=0 in `tx_pwctrl_background` → `lmacProcessTxComplete` → `ppTask`. NULL function pointer in blob's PHY table. |

The 32/32 default is itself unstable on ESP32 with this heap configuration. 16/16 is stable for normal operation but leaves insufficient headroom for TLS buffers.

## Root cause analysis

The WiFi binary blob maintains internal data structures in main DRAM. When application heap allocations consume too much of main DRAM, the blob's pointers get corrupted — likely because the heap allocator and the blob's internal allocator (`malloc`/`free` hooks) end up competing for the same memory region.

Key observations:

1. **The crash is deterministic** — always the same function (`scan_parse_beacon`), always `LoadStoreError`, always a corrupted pointer into flash memory
2. **It's a DRAM headroom issue, not a TLS issue** — any allocation that pushes main DRAM free below ~10KB triggers it
3. **`dram2_seg` is completely unused** — `esp_alloc` fills Region 0 first, so we can't control placement to preserve main DRAM headroom
4. **The blob needs a minimum DRAM reserve** that is not documented and cannot be configured
5. **CPU clock speed is irrelevant** — same crash at 80 MHz and 240 MHz

## Expected behavior

Either:
1. The WiFi blob should gracefully handle reduced DRAM headroom (e.g., fail allocations, return errors), rather than silently corrupting internal pointers
2. There should be a documented minimum DRAM headroom requirement for the WiFi blob
3. There should be a way to reserve DRAM for the blob so application allocations can't encroach on it

Alternatively, `esp_alloc` should provide an API to control which heap region an allocation uses, so applications can direct large allocations to `dram2_seg` and preserve main DRAM headroom for the blob.

## Related issues

- **[drogue-iot/reqwless#99](https://github.com/drogue-iot/reqwless/issues/99)** — `InstrProhibited` during TLS connection initialization on ESP32 with `reqwless` + `embedded-tls`. Another user independently reported the same crash pattern and resorted to an HTTP proxy as workaround.
- **[esp-rs/esp-wifi-sys#412](https://github.com/esp-rs/esp-wifi-sys/issues/412)** — ESP32 crash related to `dram2_segment` placement of wifi heap. Investigation found ~16KB of non-zero bytes at the beginning of `dram2_segment` that shouldn't be there.
- **[esp-rs/esp-wifi-sys#214](https://github.com/esp-rs/esp-wifi-sys/issues/214)** — WiFi init causes memory corruption on ESP32 (UART data corruption after 20-30 minutes).
- **[esp-rs/esp-hal#4573](https://github.com/esp-rs/esp-hal/issues/4573)** — multicore + embassy + wifi `LoadProhibited` crashes (still open, assigned to bugadani).
- **[esp-rs/esp-hal#4194](https://github.com/esp-rs/esp-hal/issues/4194)** — Random `StoreProhibited`/`LoadProhibited`/`InstrProhibited` during WiFi on ESP32-S3 due to memory corruption. Fixed by adjusting heap size.
- **[esp-rs/esp-hal#4684](https://github.com/esp-rs/esp-hal/issues/4684)** — 32KB of internal DRAM disappeared when upgrading to 1.0.0, causing DMA panics and crashes.
- **[esp-rs/esp-hal#4269](https://github.com/esp-rs/esp-hal/issues/4269)** — WiFi blob PHY refcounting is broken (upstream blob bug, workaround applied).
- **[esp-rs/esp-mbedtls#42](https://github.com/esp-rs/esp-mbedtls/issues/42)** — Examples fail due to lack of memory on ESP32.

## Workaround

The only viable workaround is to avoid TLS/HTTPS entirely on bare-metal ESP32 and use a local HTTP data proxy:
- A Python/Node.js service on the LAN handles HTTPS requests to external APIs (e.g., Google OAuth, Calendar, Tasks)
- The ESP32 communicates with the proxy over plain HTTP

This is the same conclusion reached independently by a commenter on [reqwless#99](https://github.com/drogue-iot/reqwless/issues/99).

## Possible fixes

1. **`esp_alloc` region control**: Allow specifying which heap region an allocation targets. This would let applications direct large temporary allocations (TLS buffers) to `dram2_seg` while preserving main DRAM headroom for the blob.
2. **WiFi blob DRAM reservation**: Reserve a fixed DRAM region for the blob that the application heap can't touch.
3. **Upstream blob fix**: The blob should not corrupt its own pointers when DRAM is low. At minimum, it should fail gracefully rather than dereferencing corrupted pointers.
4. **Documentation**: Document the minimum DRAM headroom required by the WiFi blob for each ESP32 variant.
