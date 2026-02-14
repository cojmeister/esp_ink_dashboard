//! Allocation shim: provides the 3 extern "C" symbols that esp-wifi expects
//! when its `esp-alloc` cargo feature is disabled.
//!
//! By disabling esp-wifi's `esp-alloc` feature and providing these ourselves,
//! we ensure all heap allocations (both from the WiFi blob and from app code)
//! go through esp-alloc 0.9.0's interrupt-safe `NonReentrantMutex`, preventing
//! re-entrant allocation panics.

use core::alloc::{GlobalAlloc, Layout};

/// Report free internal heap bytes. Called by esp-wifi's `get_free_heap_size`.
#[unsafe(no_mangle)]
pub extern "C" fn esp_wifi_free_internal_heap() -> usize {
    esp_alloc::HEAP.free_caps(esp_alloc::MemoryCapability::Internal.into())
}

/// Allocate `size` bytes from internal RAM with a 4-byte size prefix.
/// Returns a pointer past the prefix (or null on failure).
#[unsafe(no_mangle)]
pub extern "C" fn esp_wifi_allocate_from_internal_ram(size: usize) -> *mut u8 {
    let total_size = size + 4;
    unsafe {
        let ptr = esp_alloc::HEAP.alloc_caps(
            esp_alloc::MemoryCapability::Internal.into(),
            Layout::from_size_align_unchecked(total_size, 4),
        );

        if ptr.is_null() {
            return ptr;
        }

        *(ptr as *mut usize) = total_size;
        ptr.offset(4)
    }
}

/// Deallocate a pointer previously returned by `esp_wifi_allocate_from_internal_ram`.
/// Reads the 4-byte size prefix to reconstruct the layout.
#[unsafe(no_mangle)]
pub extern "C" fn esp_wifi_deallocate_internal_ram(ptr: *mut u8) {
    unsafe {
        let ptr = ptr.offset(-4);
        let total_size = *(ptr as *const usize);

        esp_alloc::HEAP.dealloc(ptr, Layout::from_size_align_unchecked(total_size, 4));
    }
}
