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

const OTADATA_ENTRY_SIZE: usize = 32;

#[derive(Debug, Clone)]
pub struct OtaSelectEntry {
    pub ota_seq: u32,
    pub ota_state: u32,
    pub crc: u32,
    pub valid: bool,
}

impl OtaSelectEntry {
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
    use embedded_storage::nor_flash::NorFlash;
    use embedded_storage::ReadStorage;
    use esp_storage::FlashStorage;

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

    pub fn erase_partition(offset: u32, size: u32) {
        let mut flash = FlashStorage::new();
        let sectors = (size + SECTOR_SIZE - 1) / SECTOR_SIZE;
        for i in 0..sectors {
            let addr = offset + i * SECTOR_SIZE;
            let _ = flash.erase(addr, addr + SECTOR_SIZE);
        }
    }

    pub fn write_chunk(offset: u32, data: &[u8]) {
        let mut flash = FlashStorage::new();
        let _ = flash.write(offset, data);
    }

    pub fn write_otadata_entry(entry_index: u8, seq: u32) {
        let mut flash = FlashStorage::new();
        let entry_offset = if entry_index == 0 {
            OTADATA_OFFSET
        } else {
            OTADATA_OFFSET + 0x1000
        };

        // Build the 32-byte entry
        let mut entry = [0xFFu8; OTADATA_ENTRY_SIZE];
        // ota_seq at offset 0
        entry[0..4].copy_from_slice(&seq.to_le_bytes());
        // bytes 4..24 are padding (leave as 0xFF)
        // ota_state at offset 24 = 0xFFFFFFFF (ESP_OTA_IMG_NEW)
        entry[24..28].copy_from_slice(&0xFFFFFFFFu32.to_le_bytes());
        // CRC32 at offset 28 over first 28 bytes
        let crc = crc32(&entry[..28]);
        entry[28..32].copy_from_slice(&crc.to_le_bytes());

        // Erase the 4KB sector for this entry
        let _ = flash.erase(entry_offset, entry_offset + SECTOR_SIZE);
        // Write the entry
        let _ = flash.write(entry_offset, &entry);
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
}
