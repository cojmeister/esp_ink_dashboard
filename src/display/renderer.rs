// Display rendering utilities using embedded-graphics

use embedded_graphics::{
    draw_target::DrawTarget,
    geometry::{Point, Size},
    mono_font::{ascii::*, MonoTextStyle},
    pixelcolor::BinaryColor,
    prelude::*,
    primitives::{Line, PrimitiveStyle, Rectangle},
    text::{Alignment, Baseline, Text, TextStyleBuilder},
};
use heapless::String;

/// Renderer for drawing to a framebuffer
pub struct Renderer<'a> {
    framebuffer: &'a mut [u8],
    width: u32,
    height: u32,
}

impl<'a> Renderer<'a> {
    /// Create a new renderer with the given framebuffer
    ///
    /// # Arguments
    /// * `framebuffer` - Buffer to draw into (1 bit per pixel, packed)
    /// * `width` - Display width in pixels
    /// * `height` - Display height in pixels
    pub fn new(framebuffer: &'a mut [u8], width: u32, height: u32) -> Self {
        Self {
            framebuffer,
            width,
            height,
        }
    }

    /// Clear the framebuffer (set all pixels to white)
    pub fn clear(&mut self) {
        self.framebuffer.fill(0xFF);
    }

    /// Draw text at the specified position
    ///
    /// # Arguments
    /// * `text` - Text to draw
    /// * `x` - X coordinate
    /// * `y` - Y coordinate (baseline)
    /// * `font_size` - Font size (Small, Medium, Large)
    pub fn draw_text(&mut self, text: &str, x: i32, y: i32, font_size: FontSize) {
        let mut buffer = BitBuffer::new(self.framebuffer, self.width, self.height);

        let style = match font_size {
            FontSize::Small => MonoTextStyle::new(&FONT_6X10, BinaryColor::Off),
            FontSize::Medium => MonoTextStyle::new(&FONT_9X15, BinaryColor::Off),
            FontSize::Large => MonoTextStyle::new(&FONT_10X20, BinaryColor::Off),
        };

        let _ = Text::new(text, Point::new(x, y), style).draw(&mut buffer);
    }

    /// Draw text with custom alignment
    ///
    /// # Arguments
    /// * `text` - Text to draw
    /// * `x` - X coordinate
    /// * `y` - Y coordinate
    /// * `font_size` - Font size
    /// * `alignment` - Text alignment (Left, Center, Right)
    pub fn draw_text_aligned(
        &mut self,
        text: &str,
        x: i32,
        y: i32,
        font_size: FontSize,
        alignment: TextAlignment,
    ) {
        let mut buffer = BitBuffer::new(self.framebuffer, self.width, self.height);

        let style = match font_size {
            FontSize::Small => MonoTextStyle::new(&FONT_6X10, BinaryColor::Off),
            FontSize::Medium => MonoTextStyle::new(&FONT_9X15, BinaryColor::Off),
            FontSize::Large => MonoTextStyle::new(&FONT_10X20, BinaryColor::Off),
        };

        let text_style = TextStyleBuilder::new()
            .alignment(match alignment {
                TextAlignment::Left => Alignment::Left,
                TextAlignment::Center => Alignment::Center,
                TextAlignment::Right => Alignment::Right,
            })
            .baseline(Baseline::Top)
            .build();

        let _ = Text::with_text_style(text, Point::new(x, y), style, text_style).draw(&mut buffer);
    }

    /// Draw a horizontal line
    pub fn draw_line(&mut self, x1: i32, y1: i32, x2: i32, y2: i32) {
        let mut buffer = BitBuffer::new(self.framebuffer, self.width, self.height);
        let _ = Line::new(Point::new(x1, y1), Point::new(x2, y2))
            .into_styled(PrimitiveStyle::with_stroke(BinaryColor::Off, 1))
            .draw(&mut buffer);
    }

    /// Draw a rectangle outline
    pub fn draw_rect(&mut self, x: i32, y: i32, width: u32, height: u32) {
        let mut buffer = BitBuffer::new(self.framebuffer, self.width, self.height);
        let _ = Rectangle::new(Point::new(x, y), Size::new(width, height))
            .into_styled(PrimitiveStyle::with_stroke(BinaryColor::Off, 1))
            .draw(&mut buffer);
    }

    /// Draw a filled rectangle
    pub fn draw_rect_filled(&mut self, x: i32, y: i32, width: u32, height: u32) {
        let mut buffer = BitBuffer::new(self.framebuffer, self.width, self.height);
        let _ = Rectangle::new(Point::new(x, y), Size::new(width, height))
            .into_styled(PrimitiveStyle::with_fill(BinaryColor::Off))
            .draw(&mut buffer);
    }

    /// Get the framebuffer
    pub fn framebuffer(&self) -> &[u8] {
        self.framebuffer
    }

    /// Get display width
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Get display height
    pub fn height(&self) -> u32 {
        self.height
    }
}

/// Font sizes
#[derive(Debug, Clone, Copy)]
pub enum FontSize {
    Small,  // 6x10
    Medium, // 9x15
    Large,  // 10x20
}

/// Text alignment
#[derive(Debug, Clone, Copy)]
pub enum TextAlignment {
    Left,
    Center,
    Right,
}

/// Bit buffer for embedded-graphics DrawTarget
///
/// This adapter allows embedded-graphics to draw to our 1-bit packed framebuffer
struct BitBuffer<'a> {
    buffer: &'a mut [u8],
    width: u32,
    height: u32,
}

impl<'a> BitBuffer<'a> {
    fn new(buffer: &'a mut [u8], width: u32, height: u32) -> Self {
        Self {
            buffer,
            width,
            height,
        }
    }

    fn set_pixel(&mut self, x: u32, y: u32, color: BinaryColor) {
        if x >= self.width || y >= self.height {
            return;
        }

        let index = (y * self.width + x) as usize;
        let byte_index = index / 8;
        let bit_index = 7 - (index % 8);

        if byte_index >= self.buffer.len() {
            return;
        }

        match color {
            BinaryColor::Off => {
                // Black pixel (clear bit)
                self.buffer[byte_index] &= !(1 << bit_index);
            }
            BinaryColor::On => {
                // White pixel (set bit)
                self.buffer[byte_index] |= 1 << bit_index;
            }
        }
    }
}

impl<'a> DrawTarget for BitBuffer<'a> {
    type Color = BinaryColor;
    type Error = core::convert::Infallible;

    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = Pixel<Self::Color>>,
    {
        for Pixel(coord, color) in pixels.into_iter() {
            if coord.x >= 0 && coord.y >= 0 {
                self.set_pixel(coord.x as u32, coord.y as u32, color);
            }
        }
        Ok(())
    }
}

impl<'a> OriginDimensions for BitBuffer<'a> {
    fn size(&self) -> Size {
        Size::new(self.width, self.height)
    }
}

/// Utility function to truncate text to fit within a given width
///
/// # Arguments
/// * `text` - Text to truncate
/// * `max_width` - Maximum width in pixels
/// * `font_size` - Font size to use for calculation
///
/// # Returns
/// Truncated text with "..." if needed
pub fn truncate_text(text: &str, max_width: u32, font_size: FontSize) -> String<128> {
    let char_width = match font_size {
        FontSize::Small => 6,
        FontSize::Medium => 9,
        FontSize::Large => 10,
    };

    let max_chars = (max_width / char_width) as usize;

    if text.len() <= max_chars {
        String::try_from(text).unwrap_or_else(|_| String::new())
    } else if max_chars < 3 {
        String::new()
    } else {
        let truncated = &text[..(max_chars - 3)];
        let mut result = String::<128>::try_from(truncated).unwrap_or_else(|_| String::new());
        let _ = result.push_str("...");
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_truncate_text() {
        let text = "This is a very long text that should be truncated";
        let truncated = truncate_text(text, 60, FontSize::Small);
        assert!(truncated.ends_with("..."));
        assert!(truncated.len() < text.len());
    }

    #[test]
    fn test_truncate_text_short() {
        let text = "Short";
        let truncated = truncate_text(text, 100, FontSize::Small);
        assert_eq!(truncated.as_str(), text);
    }
}
