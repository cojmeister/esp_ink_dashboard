/// Simple Flash Storage for ESP32
///
/// This module provides a simple key-value storage mechanism using esp_storage.
/// Data is stored in a dedicated flash sector and persists across reboots.
///
/// Implementation details:
/// - Uses up to 16KB of the NVS partition starting at offset 0x9000
/// - Simple format: [magic:4][entries_count:2][entries...]
/// - Each entry: [key_len:1][key:15][value_len:2][value:512]
/// - Maximum 50 entries per sector
/// - Not wear-leveled (use sparingly, suitable for infrequent writes)

#[cfg(feature = "embedded")]
use defmt::Format;
use heapless::String;

#[cfg(feature = "embedded")]
use embedded_storage::nor_flash::{NorFlash, ReadNorFlash};

#[cfg(feature = "embedded")]
extern crate alloc;

// Flash layout constants
#[cfg(feature = "embedded")]
const FLASH_SECTOR_SIZE: usize = 4096; // 4KB sector
#[cfg(feature = "embedded")]
const STORAGE_SIZE: usize = FLASH_SECTOR_SIZE * 4; // 16KB — full NVS partition
#[cfg(feature = "embedded")]
const STORAGE_OFFSET: u32 = 0x9000; // NVS partition offset from partitions.csv
#[cfg(feature = "embedded")]
const MAGIC: u32 = 0x4E565332; // "NVS2" magic number
#[cfg(feature = "embedded")]
const MAX_ENTRIES: usize = 50;
#[cfg(feature = "embedded")]
const MAX_KEY_LEN: usize = 16; // Aligned to 4 bytes (was 15)
#[cfg(feature = "embedded")]
const MAX_VALUE_LEN: usize = 512; // Already aligned to 4 bytes

/// Storage errors
#[cfg_attr(feature = "embedded", derive(Format))]
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StorageError {
    /// Initialization failed
    InitFailed,
    /// Key not found
    KeyNotFound,
    /// Value too large for buffer
    ValueTooLarge,
    /// Invalid parameter (key too long, empty, etc.)
    InvalidParameter,
    /// Write operation failed
    WriteFailed,
    /// Read operation failed
    ReadFailed,
    /// Delete operation failed
    DeleteFailed,
    /// Namespace not found (not used in this implementation)
    NamespaceNotFound,
    /// Storage not initialized
    NotInitialized,
    /// Serialization error
    SerializationError,
    /// Flash error
    FlashError,
    /// Storage is full
    StorageFull,
}

/// Simple flash storage implementation
///
/// Provides basic key-value storage backed by ESP32 flash memory.
/// Data persists across power cycles.
#[cfg(feature = "embedded")]
pub struct FlashStorage {
    storage: esp_storage::FlashStorage,
}

#[cfg(feature = "embedded")]
impl FlashStorage {
    // ESP32 flash requires 4-byte alignment for all read/write operations
    const HEADER_SIZE: usize = 8; // magic(4) + count(2) + padding(2) -> aligned to 4 bytes
    const ENTRY_HEADER_SIZE: usize = 4; // key_len(1) + value_len(2) + padding(1) -> aligned to 4 bytes

    /// Create a new flash storage instance
    ///
    /// Initializes the storage and validates the magic number.
    /// If the sector is uninitialized, formats it.
    pub fn new() -> Result<Self, StorageError> {
        let storage = esp_storage::FlashStorage::new();

        let mut instance = Self { storage };

        // Check if storage is initialized
        // Note: ESP32 flash requires 4-byte aligned reads
        let mut header = [0u8; Self::HEADER_SIZE];

        match instance.storage.read(STORAGE_OFFSET, &mut header) {
            Ok(_) => {
                defmt::info!("Read header from flash: {:?}", header);
                let magic = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);

                if magic != MAGIC {
                    defmt::info!(
                        "Flash storage uninitialized (magic=0x{:08x}), formatting...",
                        magic
                    );
                    instance.format()?;
                } else {
                    defmt::info!("Flash storage initialized (magic=0x{:08x})", magic);
                }
            }
            Err(_) => {
                defmt::error!("Failed to read flash header");
                return Err(StorageError::ReadFailed);
            }
        }

        Ok(instance)
    }

    /// Format the storage (erase all data)
    fn format(&mut self) -> Result<(), StorageError> {
        // Erase the full NVS partition (4 sectors)
        self.storage
            .erase(STORAGE_OFFSET, STORAGE_OFFSET + STORAGE_SIZE as u32)
            .map_err(|_| StorageError::FlashError)?;

        // Write magic and zero entry count
        let mut header = [0u8; Self::HEADER_SIZE];
        header[0..4].copy_from_slice(&MAGIC.to_le_bytes());
        header[4..6].copy_from_slice(&0u16.to_le_bytes());

        self.storage
            .write(STORAGE_OFFSET, &header)
            .map_err(|_| StorageError::WriteFailed)?;

        defmt::info!("Flash storage formatted");
        Ok(())
    }

    /// Size of one entry on flash: header + key + value
    const ENTRY_SIZE: usize = Self::ENTRY_HEADER_SIZE + MAX_KEY_LEN + MAX_VALUE_LEN;

    /// Read the entry count from the flash header
    fn read_entry_count(&mut self) -> Result<usize, StorageError> {
        let mut header = [0u8; Self::HEADER_SIZE];
        self.storage
            .read(STORAGE_OFFSET, &mut header)
            .map_err(|_| StorageError::ReadFailed)?;

        let count = u16::from_le_bytes([header[4], header[5]]) as usize;
        if count > MAX_ENTRIES {
            return Err(StorageError::FlashError);
        }
        Ok(count)
    }

    /// Find a single entry by key, copying its value into the provided buffer.
    /// Returns the number of value bytes written, or KeyNotFound.
    /// Only uses ~572 bytes on the stack (16-byte key_buf + 512-byte value_buf + small locals).
    fn find_entry(
        &mut self,
        key: &str,
        value_out: &mut [u8; MAX_VALUE_LEN],
    ) -> Result<usize, StorageError> {
        let count = self.read_entry_count()?;
        let mut offset = Self::HEADER_SIZE;

        for _ in 0..count {
            let mut entry_header = [0u8; Self::ENTRY_HEADER_SIZE];
            self.storage
                .read(STORAGE_OFFSET + offset as u32, &mut entry_header)
                .map_err(|_| StorageError::ReadFailed)?;

            let key_len = entry_header[0] as usize;
            let value_len = u16::from_le_bytes([entry_header[1], entry_header[2]]) as usize;

            if key_len > MAX_KEY_LEN || value_len > MAX_VALUE_LEN {
                return Err(StorageError::FlashError);
            }

            offset += Self::ENTRY_HEADER_SIZE;

            // Read key
            let mut key_buf = [0u8; MAX_KEY_LEN];
            self.storage
                .read(STORAGE_OFFSET + offset as u32, &mut key_buf)
                .map_err(|_| StorageError::ReadFailed)?;

            let entry_key =
                core::str::from_utf8(&key_buf[..key_len]).map_err(|_| StorageError::ReadFailed)?;

            offset += MAX_KEY_LEN;

            if entry_key == key {
                // Found it — read value into caller's buffer
                self.storage
                    .read(STORAGE_OFFSET + offset as u32, value_out)
                    .map_err(|_| StorageError::ReadFailed)?;
                return Ok(value_len);
            }

            // Skip value
            offset += MAX_VALUE_LEN;
        }

        Err(StorageError::KeyNotFound)
    }

    /// Read all entries from flash into a heap-allocated buffer.
    /// Used only by write operations (which are infrequent — only on user config changes).
    fn read_entries_boxed(
        &mut self,
    ) -> Result<
        alloc::boxed::Box<heapless::Vec<(String<16>, heapless::Vec<u8, 512>), 50>>,
        StorageError,
    > {
        let mut entries = unsafe {
            let layout = alloc::alloc::Layout::new::<
                heapless::Vec<(String<16>, heapless::Vec<u8, 512>), 50>,
            >();
            let ptr = alloc::alloc::alloc_zeroed(layout);
            if ptr.is_null() {
                return Err(StorageError::FlashError);
            }
            // SAFETY (verified against heapless 0.8.0 Vec layout: { len: usize, buffer: [MaybeUninit<T>; N] }):
            // - len = 0 (zeroed) → empty vec, no elements accessed
            // - buffer = zeroed MaybeUninit → any bit pattern is valid
            alloc::boxed::Box::from_raw(
                ptr as *mut heapless::Vec<(String<16>, heapless::Vec<u8, 512>), 50>,
            )
        };

        let count = self.read_entry_count()?;
        let mut offset = Self::HEADER_SIZE;

        for _ in 0..count {
            let mut entry_header = [0u8; Self::ENTRY_HEADER_SIZE];
            self.storage
                .read(STORAGE_OFFSET + offset as u32, &mut entry_header)
                .map_err(|_| StorageError::ReadFailed)?;

            let key_len = entry_header[0] as usize;
            let value_len = u16::from_le_bytes([entry_header[1], entry_header[2]]) as usize;

            if key_len > MAX_KEY_LEN || value_len > MAX_VALUE_LEN {
                return Err(StorageError::FlashError);
            }

            offset += Self::ENTRY_HEADER_SIZE;

            let mut key_buf = [0u8; MAX_KEY_LEN];
            self.storage
                .read(STORAGE_OFFSET + offset as u32, &mut key_buf)
                .map_err(|_| StorageError::ReadFailed)?;

            let key =
                core::str::from_utf8(&key_buf[..key_len]).map_err(|_| StorageError::ReadFailed)?;
            let key_string: String<16> =
                String::try_from(key).map_err(|_| StorageError::ReadFailed)?;

            offset += MAX_KEY_LEN;

            let mut value: heapless::Vec<u8, 512> = heapless::Vec::new();
            let mut value_buf = [0u8; MAX_VALUE_LEN];
            self.storage
                .read(STORAGE_OFFSET + offset as u32, &mut value_buf)
                .map_err(|_| StorageError::ReadFailed)?;

            value
                .extend_from_slice(&value_buf[..value_len])
                .map_err(|_| StorageError::FlashError)?;

            offset += MAX_VALUE_LEN;

            entries
                .push((key_string, value))
                .map_err(|_| StorageError::FlashError)?;
        }

        Ok(entries)
    }

    /// Write all entries to flash
    fn write_entries(
        &mut self,
        entries: &[(String<16>, heapless::Vec<u8, 512>)],
    ) -> Result<(), StorageError> {
        if entries.len() > MAX_ENTRIES {
            return Err(StorageError::StorageFull);
        }

        // Guard against writing past the partition boundary
        let total_size = Self::HEADER_SIZE + entries.len() * Self::ENTRY_SIZE;
        if total_size > STORAGE_SIZE {
            return Err(StorageError::StorageFull);
        }

        // Erase the full NVS partition (4 sectors)
        self.storage
            .erase(STORAGE_OFFSET, STORAGE_OFFSET + STORAGE_SIZE as u32)
            .map_err(|_| StorageError::FlashError)?;

        // Write header
        let mut header = [0u8; Self::HEADER_SIZE];
        header[0..4].copy_from_slice(&MAGIC.to_le_bytes());
        header[4..6].copy_from_slice(&(entries.len() as u16).to_le_bytes());

        self.storage
            .write(STORAGE_OFFSET, &header)
            .map_err(|_| StorageError::WriteFailed)?;

        let mut offset = Self::HEADER_SIZE;

        for (key, value) in entries {
            // Write entry header
            let mut entry_header = [0u8; Self::ENTRY_HEADER_SIZE];
            entry_header[0] = key.len() as u8;
            entry_header[1..3].copy_from_slice(&(value.len() as u16).to_le_bytes());

            self.storage
                .write(STORAGE_OFFSET + offset as u32, &entry_header)
                .map_err(|_| StorageError::WriteFailed)?;

            offset += Self::ENTRY_HEADER_SIZE;

            // Write key (padded to MAX_KEY_LEN)
            let mut key_buf = [0u8; MAX_KEY_LEN];
            key_buf[..key.len()].copy_from_slice(key.as_bytes());

            self.storage
                .write(STORAGE_OFFSET + offset as u32, &key_buf)
                .map_err(|_| StorageError::WriteFailed)?;

            offset += MAX_KEY_LEN;

            // Write value (padded to MAX_VALUE_LEN)
            let mut value_buf = [0u8; MAX_VALUE_LEN];
            value_buf[..value.len()].copy_from_slice(value);

            self.storage
                .write(STORAGE_OFFSET + offset as u32, &value_buf)
                .map_err(|_| StorageError::WriteFailed)?;

            offset += MAX_VALUE_LEN;
        }

        Ok(())
    }

    /// Write a string value
    pub fn write_string(&mut self, key: &str, value: &str) -> Result<(), StorageError> {
        if key.is_empty() || key.len() > MAX_KEY_LEN {
            return Err(StorageError::InvalidParameter);
        }

        let value_bytes = value.as_bytes();
        if value_bytes.len() > MAX_VALUE_LEN {
            return Err(StorageError::ValueTooLarge);
        }

        defmt::info!("Writing string key '{}'", key);
        let mut entries = self.read_entries_boxed()?;

        // Find existing entry or add new one
        let key_string: String<16> =
            String::try_from(key).map_err(|_| StorageError::InvalidParameter)?;
        let mut value_vec: heapless::Vec<u8, 512> = heapless::Vec::new();
        value_vec
            .extend_from_slice(value_bytes)
            .map_err(|_| StorageError::ValueTooLarge)?;

        if let Some(entry) = entries.iter_mut().find(|(k, _)| k == &key_string) {
            entry.1 = value_vec;
        } else {
            entries
                .push((key_string, value_vec))
                .map_err(|_| StorageError::StorageFull)?;
        }

        self.write_entries(&entries)?;
        defmt::debug!("Wrote string key '{}'", key);
        Ok(())
    }

    /// Read a string value
    pub fn read_string<const N: usize>(&mut self, key: &str) -> Result<String<N>, StorageError> {
        if key.is_empty() || key.len() > MAX_KEY_LEN {
            return Err(StorageError::InvalidParameter);
        }

        let mut value_buf = [0u8; MAX_VALUE_LEN];
        let value_len = self.find_entry(key, &mut value_buf)?;

        let value_str =
            core::str::from_utf8(&value_buf[..value_len]).map_err(|_| StorageError::ReadFailed)?;
        String::try_from(value_str).map_err(|_| StorageError::ValueTooLarge)
    }

    /// Write a u8 value
    pub fn write_u8(&mut self, key: &str, value: u8) -> Result<(), StorageError> {
        let mut buf: heapless::Vec<u8, 1> = heapless::Vec::new();
        buf.push(value).map_err(|_| StorageError::FlashError)?;
        self.write_blob(key, &buf)
    }

    /// Read a u8 value
    pub fn read_u8(&mut self, key: &str) -> Result<u8, StorageError> {
        let mut buf = [0u8; 1];
        let len = self.read_blob(key, &mut buf)?;
        if len != 1 {
            return Err(StorageError::ReadFailed);
        }
        Ok(buf[0])
    }

    /// Write a u16 value
    pub fn write_u16(&mut self, key: &str, value: u16) -> Result<(), StorageError> {
        self.write_blob(key, &value.to_le_bytes())
    }

    /// Read a u16 value
    pub fn read_u16(&mut self, key: &str) -> Result<u16, StorageError> {
        let mut buf = [0u8; 2];
        let len = self.read_blob(key, &mut buf)?;
        if len != 2 {
            return Err(StorageError::ReadFailed);
        }
        Ok(u16::from_le_bytes(buf))
    }

    /// Write a u32 value
    pub fn write_u32(&mut self, key: &str, value: u32) -> Result<(), StorageError> {
        self.write_blob(key, &value.to_le_bytes())
    }

    /// Read a u32 value
    pub fn read_u32(&mut self, key: &str) -> Result<u32, StorageError> {
        let mut buf = [0u8; 4];
        let len = self.read_blob(key, &mut buf)?;
        if len != 4 {
            return Err(StorageError::ReadFailed);
        }
        Ok(u32::from_le_bytes(buf))
    }

    /// Write a u64 value
    pub fn write_u64(&mut self, key: &str, value: u64) -> Result<(), StorageError> {
        self.write_blob(key, &value.to_le_bytes())
    }

    /// Read a u64 value
    pub fn read_u64(&mut self, key: &str) -> Result<u64, StorageError> {
        let mut buf = [0u8; 8];
        let len = self.read_blob(key, &mut buf)?;
        if len != 8 {
            return Err(StorageError::ReadFailed);
        }
        Ok(u64::from_le_bytes(buf))
    }

    /// Write a blob (binary data)
    pub fn write_blob(&mut self, key: &str, data: &[u8]) -> Result<(), StorageError> {
        if key.is_empty() || key.len() > MAX_KEY_LEN {
            return Err(StorageError::InvalidParameter);
        }

        if data.len() > MAX_VALUE_LEN {
            return Err(StorageError::ValueTooLarge);
        }

        let mut entries = self.read_entries_boxed()?;

        let key_string: String<16> =
            String::try_from(key).map_err(|_| StorageError::InvalidParameter)?;
        let mut value_vec: heapless::Vec<u8, 512> = heapless::Vec::new();
        value_vec
            .extend_from_slice(data)
            .map_err(|_| StorageError::ValueTooLarge)?;

        if let Some(entry) = entries.iter_mut().find(|(k, _)| k == &key_string) {
            entry.1 = value_vec;
        } else {
            entries
                .push((key_string, value_vec))
                .map_err(|_| StorageError::StorageFull)?;
        }

        self.write_entries(&entries)?;
        defmt::debug!("Wrote blob key '{}' ({} bytes)", key, data.len());
        Ok(())
    }

    /// Read a blob (binary data)
    pub fn read_blob(&mut self, key: &str, buffer: &mut [u8]) -> Result<usize, StorageError> {
        if key.is_empty() || key.len() > MAX_KEY_LEN {
            return Err(StorageError::InvalidParameter);
        }

        let mut value_buf = [0u8; MAX_VALUE_LEN];
        let value_len = self.find_entry(key, &mut value_buf)?;

        if value_len > buffer.len() {
            return Err(StorageError::ValueTooLarge);
        }
        buffer[..value_len].copy_from_slice(&value_buf[..value_len]);
        Ok(value_len)
    }

    /// Delete a key
    pub fn delete(&mut self, key: &str) -> Result<(), StorageError> {
        if key.is_empty() || key.len() > MAX_KEY_LEN {
            return Err(StorageError::InvalidParameter);
        }

        let mut entries = self.read_entries_boxed()?;
        let key_string: String<16> =
            String::try_from(key).map_err(|_| StorageError::InvalidParameter)?;

        let original_len = entries.len();
        entries.retain(|(k, _)| k != &key_string);

        if entries.len() == original_len {
            return Err(StorageError::KeyNotFound);
        }

        self.write_entries(&entries)?;
        defmt::debug!("Deleted key '{}'", key);
        Ok(())
    }

    /// Clear all keys
    pub fn clear(&mut self) -> Result<(), StorageError> {
        self.format()?;
        defmt::info!("Storage cleared");
        Ok(())
    }

    /// Commit changes (no-op for this implementation as writes are immediate)
    pub fn commit(&mut self) -> Result<(), StorageError> {
        Ok(())
    }
}

// Mock implementation for testing on host
#[cfg(not(feature = "embedded"))]
#[derive(Debug)]
pub struct FlashStorage {
    _phantom: core::marker::PhantomData<()>,
}

#[cfg(not(feature = "embedded"))]
impl FlashStorage {
    pub fn new() -> Result<Self, StorageError> {
        Ok(Self {
            _phantom: core::marker::PhantomData,
        })
    }

    pub fn read_string<const N: usize>(&mut self, key: &str) -> Result<String<N>, StorageError> {
        if key.is_empty() || key.len() > 16 {
            return Err(StorageError::InvalidParameter);
        }
        Err(StorageError::KeyNotFound)
    }

    pub fn write_string(&mut self, key: &str, _value: &str) -> Result<(), StorageError> {
        if key.is_empty() || key.len() > 16 {
            return Err(StorageError::InvalidParameter);
        }
        Ok(())
    }

    pub fn read_u8(&mut self, key: &str) -> Result<u8, StorageError> {
        if key.is_empty() || key.len() > 16 {
            return Err(StorageError::InvalidParameter);
        }
        Err(StorageError::KeyNotFound)
    }

    pub fn write_u8(&mut self, key: &str, _value: u8) -> Result<(), StorageError> {
        if key.is_empty() || key.len() > 16 {
            return Err(StorageError::InvalidParameter);
        }
        Ok(())
    }

    pub fn read_u16(&mut self, key: &str) -> Result<u16, StorageError> {
        if key.is_empty() || key.len() > 16 {
            return Err(StorageError::InvalidParameter);
        }
        Err(StorageError::KeyNotFound)
    }

    pub fn write_u16(&mut self, key: &str, _value: u16) -> Result<(), StorageError> {
        if key.is_empty() || key.len() > 16 {
            return Err(StorageError::InvalidParameter);
        }
        Ok(())
    }

    pub fn read_u32(&mut self, key: &str) -> Result<u32, StorageError> {
        if key.is_empty() || key.len() > 16 {
            return Err(StorageError::InvalidParameter);
        }
        Err(StorageError::KeyNotFound)
    }

    pub fn write_u32(&mut self, key: &str, _value: u32) -> Result<(), StorageError> {
        if key.is_empty() || key.len() > 16 {
            return Err(StorageError::InvalidParameter);
        }
        Ok(())
    }

    pub fn read_u64(&mut self, key: &str) -> Result<u64, StorageError> {
        if key.is_empty() || key.len() > 16 {
            return Err(StorageError::InvalidParameter);
        }
        Err(StorageError::KeyNotFound)
    }

    pub fn write_u64(&mut self, key: &str, _value: u64) -> Result<(), StorageError> {
        if key.is_empty() || key.len() > 16 {
            return Err(StorageError::InvalidParameter);
        }
        Ok(())
    }

    pub fn read_blob(&mut self, key: &str, _buffer: &mut [u8]) -> Result<usize, StorageError> {
        if key.is_empty() || key.len() > 16 {
            return Err(StorageError::InvalidParameter);
        }
        Err(StorageError::KeyNotFound)
    }

    pub fn write_blob(&mut self, key: &str, _data: &[u8]) -> Result<(), StorageError> {
        if key.is_empty() || key.len() > 16 {
            return Err(StorageError::InvalidParameter);
        }
        Ok(())
    }

    pub fn delete(&mut self, key: &str) -> Result<(), StorageError> {
        if key.is_empty() || key.len() > 16 {
            return Err(StorageError::InvalidParameter);
        }
        Ok(())
    }

    pub fn clear(&mut self) -> Result<(), StorageError> {
        Ok(())
    }

    pub fn commit(&mut self) -> Result<(), StorageError> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_key_validation() {
        let mut storage = FlashStorage::new().unwrap();

        assert_eq!(
            storage.write_string("", "value").unwrap_err(),
            StorageError::InvalidParameter
        );

        assert_eq!(
            storage
                .write_string("this_is_a_very_long_key", "value")
                .unwrap_err(),
            StorageError::InvalidParameter
        );
    }

    #[test]
    fn test_write_operations() {
        let mut storage = FlashStorage::new().unwrap();

        assert!(storage.write_string("key1", "value1").is_ok());
        assert!(storage.write_u8("key2", 42).is_ok());
        assert!(storage.write_u16("key3", 1234).is_ok());
        assert!(storage.write_u32("key4", 123456).is_ok());
        assert!(storage.write_u64("key5", 1234567890).is_ok());
        assert!(storage.write_blob("key6", b"binary data").is_ok());
    }

    #[test]
    fn test_read_operations() {
        let mut storage = FlashStorage::new().unwrap();

        assert_eq!(
            storage.read_string::<32>("key1").unwrap_err(),
            StorageError::KeyNotFound
        );
        assert_eq!(
            storage.read_u8("key2").unwrap_err(),
            StorageError::KeyNotFound
        );
        assert_eq!(
            storage.read_u16("key3").unwrap_err(),
            StorageError::KeyNotFound
        );
        assert_eq!(
            storage.read_u32("key4").unwrap_err(),
            StorageError::KeyNotFound
        );
        assert_eq!(
            storage.read_u64("key5").unwrap_err(),
            StorageError::KeyNotFound
        );

        let mut buffer = [0u8; 32];
        assert_eq!(
            storage.read_blob("key6", &mut buffer).unwrap_err(),
            StorageError::KeyNotFound
        );
    }

    #[test]
    fn test_delete_and_clear() {
        let mut storage = FlashStorage::new().unwrap();

        assert!(storage.delete("key1").is_ok());
        assert!(storage.clear().is_ok());
    }

    #[test]
    fn test_commit() {
        let mut storage = FlashStorage::new().unwrap();
        assert!(storage.commit().is_ok());
    }

    #[test]
    #[cfg(feature = "embedded")]
    fn test_string_round_trip() {
        let mut storage = FlashStorage::new().unwrap();

        // Write a string value
        let test_key = "test_str";
        let test_value = "Hello, Flash!";
        storage.write_string(test_key, test_value).unwrap();

        // Read it back
        let read_value: String<32> = storage.read_string(test_key).unwrap();
        assert_eq!(read_value.as_str(), test_value);
    }

    #[test]
    #[cfg(feature = "embedded")]
    fn test_numeric_round_trips() {
        let mut storage = FlashStorage::new().unwrap();

        // Test u8
        storage.write_u8("u8_key", 42).unwrap();
        assert_eq!(storage.read_u8("u8_key").unwrap(), 42);

        // Test u16
        storage.write_u16("u16_key", 1234).unwrap();
        assert_eq!(storage.read_u16("u16_key").unwrap(), 1234);

        // Test u32
        storage.write_u32("u32_key", 123456).unwrap();
        assert_eq!(storage.read_u32("u32_key").unwrap(), 123456);

        // Test u64
        storage.write_u64("u64_key", 9876543210).unwrap();
        assert_eq!(storage.read_u64("u64_key").unwrap(), 9876543210);
    }

    #[test]
    #[cfg(feature = "embedded")]
    fn test_blob_round_trip() {
        let mut storage = FlashStorage::new().unwrap();

        let test_data = b"binary data with \x00 null bytes";
        storage.write_blob("blob_key", test_data).unwrap();

        let mut buffer = [0u8; 64];
        let len = storage.read_blob("blob_key", &mut buffer).unwrap();

        assert_eq!(len, test_data.len());
        assert_eq!(&buffer[..len], test_data);
    }

    #[test]
    #[cfg(feature = "embedded")]
    fn test_multiple_entries() {
        let mut storage = FlashStorage::new().unwrap();

        // Write multiple entries
        storage.write_string("key1", "value1").unwrap();
        storage.write_string("key2", "value2").unwrap();
        storage.write_string("key3", "value3").unwrap();
        storage.write_u32("key4", 12345).unwrap();
        storage.write_u64("key5", 67890).unwrap();

        // Verify all can be read back
        assert_eq!(
            storage.read_string::<16>("key1").unwrap().as_str(),
            "value1"
        );
        assert_eq!(
            storage.read_string::<16>("key2").unwrap().as_str(),
            "value2"
        );
        assert_eq!(
            storage.read_string::<16>("key3").unwrap().as_str(),
            "value3"
        );
        assert_eq!(storage.read_u32("key4").unwrap(), 12345);
        assert_eq!(storage.read_u64("key5").unwrap(), 67890);
    }

    #[test]
    #[cfg(feature = "embedded")]
    fn test_key_update() {
        let mut storage = FlashStorage::new().unwrap();

        // Write initial value
        storage.write_string("update_key", "original").unwrap();
        assert_eq!(
            storage.read_string::<16>("update_key").unwrap().as_str(),
            "original"
        );

        // Update the value
        storage.write_string("update_key", "updated").unwrap();
        assert_eq!(
            storage.read_string::<16>("update_key").unwrap().as_str(),
            "updated"
        );
    }

    #[test]
    #[cfg(feature = "embedded")]
    fn test_delete_key() {
        let mut storage = FlashStorage::new().unwrap();

        // Write and verify
        storage.write_string("del_key", "to_delete").unwrap();
        assert!(storage.read_string::<16>("del_key").is_ok());

        // Delete and verify
        storage.delete("del_key").unwrap();
        assert_eq!(
            storage.read_string::<16>("del_key").unwrap_err(),
            StorageError::KeyNotFound
        );
    }

    #[test]
    #[cfg(feature = "embedded")]
    fn test_storage_capacity() {
        let mut storage = FlashStorage::new().unwrap();

        // Write up to MAX_ENTRIES (50)
        for i in 0..50 {
            let key = heapless::String::<16>::try_from(format!("key{}", i).as_str()).unwrap();
            storage.write_u32(&key, i as u32).unwrap();
        }

        // 51st entry should fail
        assert_eq!(
            storage.write_u32("key50", 50).unwrap_err(),
            StorageError::StorageFull
        );
    }

    #[test]
    #[cfg(feature = "embedded")]
    fn test_buffer_alignment() {
        // Verify all buffer sizes are 4-byte aligned
        assert_eq!(FlashStorage::HEADER_SIZE % 4, 0);
        assert_eq!(FlashStorage::ENTRY_HEADER_SIZE % 4, 0);
        assert_eq!(MAX_KEY_LEN % 4, 0);
        assert_eq!(MAX_VALUE_LEN % 4, 0);
    }

    #[test]
    fn test_clear_storage() {
        let mut storage = FlashStorage::new().unwrap();

        // Write some data
        storage.write_string("key1", "value1").unwrap();
        storage.write_u32("key2", 123).unwrap();

        // Clear storage
        storage.clear().unwrap();

        // Verify data is gone
        assert_eq!(
            storage.read_string::<16>("key1").unwrap_err(),
            StorageError::KeyNotFound
        );
        assert_eq!(
            storage.read_u32("key2").unwrap_err(),
            StorageError::KeyNotFound
        );
    }

    #[test]
    #[cfg(feature = "embedded")]
    fn test_value_too_large() {
        let mut storage = FlashStorage::new().unwrap();

        // Try to write a value larger than MAX_VALUE_LEN (512 bytes)
        let large_data = [0u8; 513];
        assert_eq!(
            storage.write_blob("large", &large_data).unwrap_err(),
            StorageError::ValueTooLarge
        );
    }
}
