/// Display driver abstraction and WeAct EPD implementation
use defmt::Format;
use embedded_hal::digital::OutputPin;
use embedded_hal::spi::SpiDevice;

/// Display errors
#[derive(Debug, Format)]
pub enum DisplayError {
    /// SPI communication error
    SpiError,
    /// GPIO error
    GpioError,
    /// Initialization failed
    InitFailed,
    /// Update failed
    UpdateFailed,
    /// Invalid buffer size
    InvalidBuffer,
}

/// Display trait for future-proofing
///
/// This trait abstracts the e-ink display driver to allow for
/// potential driver changes or alternative displays in the future.
pub trait Display {
    /// Initialize the display
    async fn init(&mut self) -> Result<(), DisplayError>;

    /// Clear the display to white
    async fn clear(&mut self) -> Result<(), DisplayError>;

    /// Update the display with the provided buffer
    ///
    /// Buffer format: 1 bit per pixel, packed bytes
    /// Buffer size must match (width * height) / 8
    async fn update(&mut self, buffer: &[u8]) -> Result<(), DisplayError>;

    /// Get display width in pixels
    fn width(&self) -> u32;

    /// Get display height in pixels
    fn height(&self) -> u32;

    /// Get buffer size in bytes
    fn buffer_size(&self) -> usize {
        (self.width() * self.height() / 8) as usize
    }
}

/// WeAct Studio 4.2" EPD display implementation
///
/// This is a placeholder structure until we integrate the actual weact-studio-epd crate.
/// For now, we'll implement a mock version that can be used for testing the rest of the system.
pub struct WeActDisplay<SPI, DC, RST, BUSY>
where
    SPI: SpiDevice,
    DC: OutputPin,
    RST: OutputPin,
    BUSY: embedded_hal::digital::InputPin,
{
    _spi: SPI,
    _dc: DC,
    _rst: RST,
    _busy: BUSY,
    width: u32,
    height: u32,
}

impl<SPI, DC, RST, BUSY> WeActDisplay<SPI, DC, RST, BUSY>
where
    SPI: SpiDevice,
    DC: OutputPin,
    RST: OutputPin,
    BUSY: embedded_hal::digital::InputPin,
{
    /// Create a new WeAct display instance
    ///
    /// # Arguments
    /// * `spi` - SPI device for communication
    /// * `dc` - Data/Command GPIO pin
    /// * `rst` - Reset GPIO pin
    /// * `busy` - Busy status GPIO pin
    pub fn new(spi: SPI, dc: DC, rst: RST, busy: BUSY) -> Self {
        Self {
            _spi: spi,
            _dc: dc,
            _rst: rst,
            _busy: busy,
            width: 400,  // WeAct 4.2" display width
            height: 300, // WeAct 4.2" display height
        }
    }
}

impl<SPI, DC, RST, BUSY> Display for WeActDisplay<SPI, DC, RST, BUSY>
where
    SPI: SpiDevice,
    DC: OutputPin,
    RST: OutputPin,
    BUSY: embedded_hal::digital::InputPin,
{
    async fn init(&mut self) -> Result<(), DisplayError> {
        // TODO: Implement actual EPD initialization sequence
        // For now, this is a placeholder
        defmt::info!(
            "Initializing WeAct 4.2\" EPD display ({}x{})",
            self.width,
            self.height
        );
        Ok(())
    }

    async fn clear(&mut self) -> Result<(), DisplayError> {
        // TODO: Implement actual clear sequence
        defmt::info!("Clearing display");
        Ok(())
    }

    async fn update(&mut self, buffer: &[u8]) -> Result<(), DisplayError> {
        // Validate buffer size
        if buffer.len() != self.buffer_size() {
            defmt::error!(
                "Invalid buffer size: expected {}, got {}",
                self.buffer_size(),
                buffer.len()
            );
            return Err(DisplayError::InvalidBuffer);
        }

        // TODO: Implement actual display update sequence
        defmt::info!("Updating display with {} byte buffer", buffer.len());
        Ok(())
    }

    fn width(&self) -> u32 {
        self.width
    }

    fn height(&self) -> u32 {
        self.height
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_buffer_size() {
        // For a 400x300 display, buffer should be (400 * 300) / 8 = 15000 bytes
        struct MockDisplay;
        impl Display for MockDisplay {
            async fn init(&mut self) -> Result<(), DisplayError> {
                Ok(())
            }
            async fn clear(&mut self) -> Result<(), DisplayError> {
                Ok(())
            }
            async fn update(&mut self, _buffer: &[u8]) -> Result<(), DisplayError> {
                Ok(())
            }
            fn width(&self) -> u32 {
                400
            }
            fn height(&self) -> u32 {
                300
            }
        }

        let display = MockDisplay;
        assert_eq!(display.buffer_size(), 15000);
    }
}
