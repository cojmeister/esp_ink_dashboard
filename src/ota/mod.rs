// OTA module - Over-the-air firmware updates
//
// Implements direct flash read/write for OTA using esp-storage.
// Reads/writes ESP-IDF otadata partition to select boot slot.

// Partition table offsets (from partitions.csv)
pub const OTADATA_OFFSET: u32 = 0xd000;
pub const APP0_OFFSET: u32 = 0x10000;
pub const APP1_OFFSET: u32 = 0x200000;
pub const MAX_APP_SIZE: u32 = 1984 * 1024;
pub const SECTOR_SIZE: u32 = 4096;

#[cfg(any(feature = "embedded", test))]
const OTADATA_ENTRY_SIZE: usize = 32;

#[derive(Debug)]
#[cfg_attr(feature = "embedded", derive(defmt::Format))]
pub enum OtaError {
    EraseError,
    WriteError,
}

#[derive(Debug, Clone)]
pub struct OtaSelectEntry {
    pub ota_seq: u32,
    pub ota_state: u32,
    pub crc: u32,
    pub valid: bool,
}

impl OtaSelectEntry {
    #[cfg(any(feature = "embedded", test))]
    fn from_bytes(data: &[u8; OTADATA_ENTRY_SIZE]) -> Self {
        let ota_seq = u32::from_le_bytes([data[0], data[1], data[2], data[3]]);
        let ota_state = u32::from_le_bytes([data[24], data[25], data[26], data[27]]);
        let crc = u32::from_le_bytes([data[28], data[29], data[30], data[31]]);

        // Validate CRC over first 28 bytes
        let computed_crc = crc32(&data[..28]);
        let valid = crc == computed_crc && ota_seq != 0 && ota_seq != 0xFFFFFFFF;

        Self {
            ota_seq,
            ota_state,
            crc,
            valid,
        }
    }
}

/// Compute the smallest ota_seq > min_seq that maps to target_slot.
/// Bootloader mapping: slot = (seq - 1) % 2
pub fn seq_for_slot(target_slot: u8, min_seq: u32) -> u32 {
    let mut seq = min_seq + 1;
    if ((seq - 1) % 2) as u8 != target_slot {
        seq += 1;
    }
    seq
}

/// Compute CRC32 (same algorithm as ESP-IDF uses for otadata)
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFFFFFF;
    for &byte in data {
        crc ^= byte as u32;
        for _ in 0..8 {
            if crc & 1 != 0 {
                crc = (crc >> 1) ^ 0xEDB88320;
            } else {
                crc >>= 1;
            }
        }
    }
    crc ^ 0xFFFFFFFF
}

#[cfg(feature = "embedded")]
pub mod flash_ops {
    use super::*;
    use core::arch::asm;
    use embedded_storage::ReadStorage;
    use esp_storage::FlashStorage;

    // ROM functions (symbols from esp-rom-sys linker scripts).
    // Cache_Disable/Enable fully shuts down and restarts the cache,
    // unlike Suspend/Resume which only pauses fills (leaving stale
    // pipeline state that causes the CPU to fetch wrong flash data).
    extern "C" {
        fn Cache_Disable_ICache();
        fn Cache_Enable_ICache();
        fn Cache_Invalidate_ICache_All();
        fn esp_rom_spiflash_erase_sector(sector: u32) -> i32;
        fn esp_rom_spiflash_write(dest: u32, src: *const u32, len: u32) -> i32;
        fn esp_rom_spiflash_unlock() -> i32;
    }

    /// Erase one sector with interrupts disabled and ICache fully disabled.
    /// Entire function in IRAM — no flash access while cache is off.
    #[inline(never)]
    #[link_section = ".rwtext"]
    unsafe fn iram_erase_sector(sector: u32) -> i32 {
        // Disable interrupts (clear MIE bit in mstatus)
        let prev_mstatus: u32;
        asm!("csrrci {}, mstatus, 0x8", out(reg) prev_mstatus);

        Cache_Disable_ICache();
        esp_rom_spiflash_unlock();
        let rc = esp_rom_spiflash_erase_sector(sector);
        Cache_Invalidate_ICache_All();
        Cache_Enable_ICache();
        // Sync RISC-V instruction pipeline with fresh cache state
        asm!("fence.i");

        // Restore interrupts
        if prev_mstatus & 0x8 != 0 {
            asm!("csrsi mstatus, 0x8");
        }
        rc
    }

    /// Write to flash with interrupts disabled and ICache fully disabled.
    #[inline(never)]
    #[link_section = ".rwtext"]
    unsafe fn iram_write(offset: u32, data: *const u32, len: u32) -> i32 {
        let prev_mstatus: u32;
        asm!("csrrci {}, mstatus, 0x8", out(reg) prev_mstatus);

        Cache_Disable_ICache();
        esp_rom_spiflash_unlock();
        let rc = esp_rom_spiflash_write(offset, data, len);
        Cache_Invalidate_ICache_All();
        Cache_Enable_ICache();
        asm!("fence.i");

        if prev_mstatus & 0x8 != 0 {
            asm!("csrsi mstatus, 0x8");
        }
        rc
    }

    fn safe_erase_sector(offset: u32) -> Result<(), OtaError> {
        let sector = offset / SECTOR_SIZE;
        let rc = unsafe { iram_erase_sector(sector) };
        if rc == 0 {
            Ok(())
        } else {
            Err(OtaError::EraseError)
        }
    }

    fn safe_write(offset: u32, data: &[u8]) -> Result<(), OtaError> {
        let rc = unsafe {
            iram_write(offset, data.as_ptr() as *const u32, data.len() as u32)
        };
        if rc == 0 {
            Ok(())
        } else {
            Err(OtaError::WriteError)
        }
    }

    pub fn read_otadata() -> (OtaSelectEntry, OtaSelectEntry) {
        let mut flash = FlashStorage::new();

        let mut buf0 = [0u8; OTADATA_ENTRY_SIZE];
        let mut buf1 = [0u8; OTADATA_ENTRY_SIZE];

        let _ = flash.read(OTADATA_OFFSET, &mut buf0);
        let _ = flash.read(OTADATA_OFFSET + 0x1000, &mut buf1);

        (
            OtaSelectEntry::from_bytes(&buf0),
            OtaSelectEntry::from_bytes(&buf1),
        )
    }

    /// Returns (active_slot_index, max_seq)
    /// active_slot_index: 0 = app0, 1 = app1
    pub fn active_slot(entry0: &OtaSelectEntry, entry1: &OtaSelectEntry) -> (u8, u32) {
        match (entry0.valid, entry1.valid) {
            (true, true) => {
                if entry0.ota_seq >= entry1.ota_seq {
                    (((entry0.ota_seq - 1) % 2) as u8, entry0.ota_seq)
                } else {
                    (((entry1.ota_seq - 1) % 2) as u8, entry1.ota_seq)
                }
            }
            (true, false) => (((entry0.ota_seq - 1) % 2) as u8, entry0.ota_seq),
            (false, true) => (((entry1.ota_seq - 1) % 2) as u8, entry1.ota_seq),
            // No valid entries: assume app0 is active (factory default)
            (false, false) => (0, 0),
        }
    }

    pub fn inactive_partition_offset(active: u8) -> u32 {
        if active == 0 {
            APP1_OFFSET
        } else {
            APP0_OFFSET
        }
    }

    /// Erase only the sectors needed for this chunk, then write.
    /// `erased_up_to` tracks how far we've erased (exclusive byte offset).
    /// Caller initializes to `partition_offset` (nothing erased yet).
    /// Data pointer must be 4-byte aligned and length a multiple of 4.
    pub fn erase_and_write_chunk(
        offset: u32,
        data: &[u8],
        erased_up_to: &mut u32,
    ) -> Result<(), OtaError> {
        let write_end = offset + data.len() as u32;
        while *erased_up_to < write_end {
            safe_erase_sector(*erased_up_to)?;
            *erased_up_to += SECTOR_SIZE;
        }
        safe_write(offset, data)?;
        Ok(())
    }

    pub fn write_otadata_entry(entry_index: u8, seq: u32) -> Result<(), OtaError> {
        let entry_offset = if entry_index == 0 {
            OTADATA_OFFSET
        } else {
            OTADATA_OFFSET + 0x1000
        };

        // Build the 32-byte entry (4-byte aligned)
        #[repr(C, align(4))]
        struct AlignedEntry([u8; OTADATA_ENTRY_SIZE]);
        let mut buf = AlignedEntry([0xFFu8; OTADATA_ENTRY_SIZE]);
        let entry = &mut buf.0;
        // ota_seq at offset 0
        entry[0..4].copy_from_slice(&seq.to_le_bytes());
        // bytes 4..24 are padding (leave as 0xFF)
        // ota_state at offset 24 = 0xFFFFFFFF (ESP_OTA_IMG_NEW)
        entry[24..28].copy_from_slice(&0xFFFFFFFFu32.to_le_bytes());
        // CRC32 at offset 28 over first 28 bytes
        let crc = crc32(&entry[..28]);
        entry[28..32].copy_from_slice(&crc.to_le_bytes());

        safe_erase_sector(entry_offset)?;
        safe_write(entry_offset, entry)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_crc32_known_value() {
        // CRC32 of empty data
        assert_eq!(crc32(b""), 0x00000000);
        // CRC32 of "123456789"
        assert_eq!(crc32(b"123456789"), 0xCBF43926);
    }

    #[test]
    fn test_ota_select_entry_invalid_empty() {
        let data = [0xFF; 32];
        let entry = OtaSelectEntry::from_bytes(&data);
        assert!(!entry.valid); // seq=0xFFFFFFFF is invalid
    }

    #[test]
    fn test_ota_select_entry_invalid_zero() {
        let data = [0x00; 32];
        let entry = OtaSelectEntry::from_bytes(&data);
        assert!(!entry.valid); // seq=0 is invalid
    }

    #[test]
    fn test_ota_select_entry_valid() {
        // Build a valid entry with seq=1, state=0xFFFFFFFF
        let mut data = [0xFFu8; 32];
        data[0..4].copy_from_slice(&1u32.to_le_bytes());
        // state at 24..28 = 0xFFFFFFFF (already 0xFF)
        let crc = crc32(&data[..28]);
        data[28..32].copy_from_slice(&crc.to_le_bytes());

        let entry = OtaSelectEntry::from_bytes(&data);
        assert!(entry.valid);
        assert_eq!(entry.ota_seq, 1);
    }

    #[test]
    fn test_ota_select_entry_bad_crc() {
        let mut data = [0xFFu8; 32];
        data[0..4].copy_from_slice(&1u32.to_le_bytes());
        // Wrong CRC
        data[28..32].copy_from_slice(&0xDEADBEEFu32.to_le_bytes());

        let entry = OtaSelectEntry::from_bytes(&data);
        assert!(!entry.valid);
    }

    #[test]
    fn test_crc32_of_entry_bytes() {
        // Verify CRC32 round-trip
        let mut data = [0xFFu8; 28];
        data[0..4].copy_from_slice(&3u32.to_le_bytes());
        let crc = crc32(&data);
        assert_ne!(crc, 0);
        // Computing again should give same result
        assert_eq!(crc32(&data), crc);
    }

    #[test]
    fn test_seq_for_slot_fresh_device_to_app1() {
        // Fresh: active=0, max_seq=0, want app1
        assert_eq!(seq_for_slot(1, 0), 2); // (2-1)%2=1
    }

    #[test]
    fn test_seq_for_slot_back_to_app0() {
        // After 1st OTA: active=1 (seq=2), want app0
        assert_eq!(seq_for_slot(0, 2), 3); // (3-1)%2=0
    }

    #[test]
    fn test_seq_for_slot_back_to_app1() {
        // After 2nd OTA: active=0 (seq=3), want app1
        assert_eq!(seq_for_slot(1, 3), 4); // (4-1)%2=1
    }

    #[test]
    fn test_seq_for_slot_to_app0_from_zero() {
        assert_eq!(seq_for_slot(0, 0), 1); // (1-1)%2=0
    }
}
