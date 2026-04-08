// Display rendering utilities using embedded-graphics

use embedded_graphics::{
    draw_target::DrawTarget,
    mono_font::{ascii::*, MonoTextStyle},
    pixelcolor::PixelColor,
    prelude::*,
    primitives::{Line, PrimitiveStyle, Rectangle},
    text::{Alignment, Baseline, Text, TextStyleBuilder},
    Pixel,
};
use heapless::String;

/// Renderer for drawing to any display buffer that implements DrawTarget
pub struct Renderer<'a, D, C>
where
    D: DrawTarget<Color = C>,
    C: PixelColor,
{
    display: &'a mut D,
    black_color: C,
    white_color: C,
}

impl<'a, D, C> Renderer<'a, D, C>
where
    D: DrawTarget<Color = C>,
    C: PixelColor,
{
    /// Create a new renderer with the given display buffer
    ///
    /// # Arguments
    /// * `display` - Display buffer to draw into
    /// * `black_color` - Color to use for black pixels (text, lines, etc.)
    /// * `white_color` - Color to use for white pixels (background)
    pub fn new(display: &'a mut D, black_color: C, white_color: C) -> Self {
        Self {
            display,
            black_color,
            white_color,
        }
    }

    /// Clear the display buffer (set all pixels to white)
    pub fn clear(&mut self) {
        let _ = self.display.clear(self.white_color);
    }

    /// Draw text at the specified position
    ///
    /// # Arguments
    /// * `text` - Text to draw
    /// * `x` - X coordinate
    /// * `y` - Y coordinate (top of text)
    /// * `font_size` - Font size (Small, Medium, Large)
    pub fn draw_text(&mut self, text: &str, x: i32, y: i32, font_size: FontSize) {
        let style = match font_size {
            FontSize::Small => MonoTextStyle::new(&FONT_6X10, self.black_color),
            FontSize::Medium => MonoTextStyle::new(&FONT_9X15, self.black_color),
            FontSize::Large => MonoTextStyle::new(&FONT_10X20, self.black_color),
        };

        let text_style = TextStyleBuilder::new().baseline(Baseline::Top).build();

        let _ = Text::with_text_style(text, Point::new(x, y), style, text_style).draw(self.display);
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
        let style = match font_size {
            FontSize::Small => MonoTextStyle::new(&FONT_6X10, self.black_color),
            FontSize::Medium => MonoTextStyle::new(&FONT_9X15, self.black_color),
            FontSize::Large => MonoTextStyle::new(&FONT_10X20, self.black_color),
        };

        let text_style = TextStyleBuilder::new()
            .alignment(match alignment {
                TextAlignment::Left => Alignment::Left,
                TextAlignment::Center => Alignment::Center,
                TextAlignment::Right => Alignment::Right,
            })
            .baseline(Baseline::Top)
            .build();

        let _ = Text::with_text_style(text, Point::new(x, y), style, text_style).draw(self.display);
    }

    /// Draw a line
    pub fn draw_line(&mut self, x1: i32, y1: i32, x2: i32, y2: i32) {
        let _ = Line::new(Point::new(x1, y1), Point::new(x2, y2))
            .into_styled(PrimitiveStyle::with_stroke(self.black_color, 1))
            .draw(self.display);
    }

    /// Draw a rectangle outline
    pub fn draw_rect(&mut self, x: i32, y: i32, width: u32, height: u32) {
        let _ = Rectangle::new(Point::new(x, y), Size::new(width, height))
            .into_styled(PrimitiveStyle::with_stroke(self.black_color, 1))
            .draw(self.display);
    }

    /// Draw a 1-bit-per-pixel packed bitmap
    ///
    /// Data format: MSB first, 1 = black pixel, 0 = skip (transparent).
    /// Rows are packed to full bytes (ceil(width/8) bytes per row).
    pub fn draw_bitmap(&mut self, x: i32, y: i32, width: u32, height: u32, data: &[u8]) {
        let bytes_per_row = width.div_ceil(8);
        for row in 0..height {
            for col in 0..width {
                let byte_idx = (row * bytes_per_row + col / 8) as usize;
                let bit_idx = 7 - (col % 8);
                if byte_idx < data.len() && (data[byte_idx] >> bit_idx) & 1 == 1 {
                    let _ = Pixel(
                        Point::new(x + col as i32, y + row as i32),
                        self.black_color,
                    )
                    .draw(self.display);
                }
            }
        }
    }

    /// Draw a filled rectangle
    pub fn draw_rect_filled(&mut self, x: i32, y: i32, width: u32, height: u32) {
        let _ = Rectangle::new(Point::new(x, y), Size::new(width, height))
            .into_styled(PrimitiveStyle::with_fill(self.black_color))
            .draw(self.display);
    }

    /// Get display width
    pub fn width(&self) -> u32
    where
        D: OriginDimensions,
    {
        self.display.size().width
    }

    /// Get display height
    pub fn height(&self) -> u32
    where
        D: OriginDimensions,
    {
        self.display.size().height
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

    #[test]
    fn test_truncate_text_exact_fit() {
        let text = "Exact";
        // "Exact" is 5 chars, at 6px per char = 30px
        let truncated = truncate_text(text, 30, FontSize::Small);
        assert_eq!(truncated.as_str(), text);
    }

    #[test]
    fn test_truncate_text_very_short_width() {
        let text = "Test";
        // Width too small for even "..."
        let truncated = truncate_text(text, 10, FontSize::Small);
        assert_eq!(truncated.as_str(), "");
    }

    // --- draw_bitmap tests ---
    use embedded_graphics::{mock_display::MockDisplay, pixelcolor::BinaryColor};

    fn make_renderer(
        display: &mut MockDisplay<BinaryColor>,
    ) -> Renderer<'_, MockDisplay<BinaryColor>, BinaryColor> {
        Renderer::new(display, BinaryColor::On, BinaryColor::Off)
    }

    #[test]
    fn test_draw_bitmap_8x1_all_black() {
        let mut display = MockDisplay::<BinaryColor>::new();
        let mut r = make_renderer(&mut display);
        // 0xFF = all 8 bits set
        r.draw_bitmap(0, 0, 8, 1, &[0xFF]);
        for x in 0..8 {
            assert_eq!(
                display.get_pixel(Point::new(x, 0)),
                Some(BinaryColor::On),
                "pixel ({}, 0) should be black",
                x
            );
        }
    }

    #[test]
    fn test_draw_bitmap_9x1_padding() {
        let mut display = MockDisplay::<BinaryColor>::new();
        let mut r = make_renderer(&mut display);
        // 9 pixels wide → 2 bytes per row. First byte all black, second byte MSB set.
        r.draw_bitmap(0, 0, 9, 1, &[0xFF, 0x80]);
        for x in 0..9 {
            assert_eq!(
                display.get_pixel(Point::new(x, 0)),
                Some(BinaryColor::On),
                "pixel ({}, 0) should be black",
                x
            );
        }
        // Pixel 9 (index 9) is bit 6 of byte 1, which is 0 → should not be drawn
        assert_ne!(
            display.get_pixel(Point::new(9, 0)),
            Some(BinaryColor::On),
        );
    }

    #[test]
    fn test_draw_bitmap_2x2_checkerboard() {
        let mut display = MockDisplay::<BinaryColor>::new();
        let mut r = make_renderer(&mut display);
        // 2 wide → 1 byte/row. Row 0: 0b10_000000 = 0x80, Row 1: 0b01_000000 = 0x40
        r.draw_bitmap(0, 0, 2, 2, &[0x80, 0x40]);
        assert_eq!(display.get_pixel(Point::new(0, 0)), Some(BinaryColor::On));
        assert_ne!(display.get_pixel(Point::new(1, 0)), Some(BinaryColor::On));
        assert_ne!(display.get_pixel(Point::new(0, 1)), Some(BinaryColor::On));
        assert_eq!(display.get_pixel(Point::new(1, 1)), Some(BinaryColor::On));
    }

    #[test]
    fn test_draw_bitmap_empty_data() {
        let mut display = MockDisplay::<BinaryColor>::new();
        let mut r = make_renderer(&mut display);
        // Empty data should not panic
        r.draw_bitmap(0, 0, 8, 8, &[]);
    }

    #[test]
    fn test_font_size_char_widths() {
        // Verify our font width assumptions
        let text = "1234567890"; // 10 characters

        // Small font: 6px per char, 60px for 10 chars
        let truncated = truncate_text(text, 60, FontSize::Small);
        assert_eq!(truncated.as_str(), text);

        // Medium font: 9px per char, 90px for 10 chars
        let truncated = truncate_text(text, 90, FontSize::Medium);
        assert_eq!(truncated.as_str(), text);

        // Large font: 10px per char, 100px for 10 chars
        let truncated = truncate_text(text, 100, FontSize::Large);
        assert_eq!(truncated.as_str(), text);
    }
}
