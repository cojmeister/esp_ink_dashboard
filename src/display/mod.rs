// Display module - E-ink display driver abstraction and rendering

#[cfg(feature = "embedded")]
pub mod driver;
pub mod icons;
pub mod renderer;
pub mod screens;
