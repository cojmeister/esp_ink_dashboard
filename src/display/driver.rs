/// Display driver abstraction and WeAct EPD implementation
#[cfg(feature = "embedded")]
use defmt::Format;
use embedded_graphics::prelude::OriginDimensions;
use embedded_hal::delay::DelayNs;
use embedded_hal::digital::{InputPin, OutputPin};

use display_interface::WriteOnlyDataCommand;
use weact_studio_epd::{
    graphics::{Display420BlackWhite, DisplayRotation},
    WeActStudio420BlackWhiteDriver,
};

/// Display errors
#[cfg_attr(feature = "embedded", derive(Format))]
#[derive(Debug)]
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
    fn init(&mut self) -> Result<(), DisplayError>;

    /// Clear the display to white
    fn clear(&mut self) -> Result<(), DisplayError>;

    /// Update the display with the internal buffer
    fn update(&mut self) -> Result<(), DisplayError>;

    /// Get a mutable reference to the display buffer for rendering
    fn display_buffer_mut(&mut self) -> &mut Display420BlackWhite;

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
pub struct WeActDisplay<DI, BUSY, RST, DELAY>
where
    DI: WriteOnlyDataCommand,
    BUSY: InputPin,
    RST: OutputPin,
    DELAY: DelayNs,
{
    driver: WeActStudio420BlackWhiteDriver<DI, BUSY, RST, DELAY>,
    display_buffer: Display420BlackWhite,
}

impl<DI, BUSY, RST, DELAY> WeActDisplay<DI, BUSY, RST, DELAY>
where
    DI: WriteOnlyDataCommand,
    BUSY: InputPin,
    RST: OutputPin,
    DELAY: DelayNs,
{
    /// Create a new WeAct display instance
    ///
    /// # Arguments
    /// * `interface` - Display interface (SPI + DC pin)
    /// * `busy` - Busy status GPIO pin
    /// * `reset` - Reset GPIO pin
    /// * `delay` - Delay provider for timing
    pub fn new(interface: DI, busy: BUSY, reset: RST, delay: DELAY) -> Self {
        let driver = WeActStudio420BlackWhiteDriver::new(interface, busy, reset, delay);
        let display_buffer = Display420BlackWhite::new();

        Self {
            driver,
            display_buffer,
        }
    }

    /// Set display rotation
    pub fn set_rotation(&mut self, rotation: DisplayRotation) {
        self.display_buffer.set_rotation(rotation);
    }
}

impl<DI, BUSY, RST, DELAY> Display for WeActDisplay<DI, BUSY, RST, DELAY>
where
    DI: WriteOnlyDataCommand,
    BUSY: InputPin,
    RST: OutputPin,
    DELAY: DelayNs,
{
    fn init(&mut self) -> Result<(), DisplayError> {
        defmt::info!(
            "Initializing WeAct 4.2\" EPD display ({}x{})",
            self.width(),
            self.height()
        );

        self.driver.init().map_err(|_| DisplayError::InitFailed)?;

        defmt::info!("Display initialized successfully");
        Ok(())
    }

    fn clear(&mut self) -> Result<(), DisplayError> {
        defmt::info!("Clearing display");

        // Clear the display buffer
        self.display_buffer.clear(weact_studio_epd::Color::White);

        // Update the display with the cleared buffer using full update
        self.driver
            .full_update(&self.display_buffer)
            .map_err(|_| DisplayError::UpdateFailed)?;

        defmt::info!("Display cleared");
        Ok(())
    }

    fn update(&mut self) -> Result<(), DisplayError> {
        defmt::info!("Updating display");

        // Use fast_update for faster refresh (suitable for subsequent updates)
        // For the first update after init, full_update would be more appropriate
        self.driver
            .fast_update(&self.display_buffer)
            .map_err(|_| DisplayError::UpdateFailed)?;

        defmt::info!("Display updated successfully");
        Ok(())
    }

    fn display_buffer_mut(&mut self) -> &mut Display420BlackWhite {
        &mut self.display_buffer
    }

    fn width(&self) -> u32 {
        self.display_buffer.size().width
    }

    fn height(&self) -> u32 {
        self.display_buffer.size().height
    }
}
