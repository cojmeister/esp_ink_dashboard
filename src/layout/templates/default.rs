// Default dashboard layout template
//
// Layout structure (400x300 display):
// ┌────────────────────────────────────────────┐
// │ HH:MM | Place (15ch) | Summary...         │
// │ HH:MM | Place...     | Summary extends... │  top 2/3
// │ HH:MM | Place...     | Summary extends... │
// │ HH:MM |              | Summary extends... │
// │ HH:MM | Place...     | Summary extends... │
// ├────────────────────┬───────────────────────┤
// │  Weather (sparse   │  ☐ Task 1            │  bottom 1/3
// │   or dense)        │  ☐ Task 2            │
// └────────────────────┴───────────────────────┘

use crate::display::renderer::Renderer;
use crate::display::screens;
use crate::layout::{DashboardData, LayoutTemplate};
use crate::storage::WeatherDisplayMode;
use embedded_graphics::draw_target::DrawTarget;
use embedded_graphics::pixelcolor::PixelColor;

/// Default dashboard layout — delegates to screens::render_dashboard
pub struct DefaultLayout {
    pub weather_display_mode: WeatherDisplayMode,
}

impl DefaultLayout {
    pub fn new(weather_display_mode: WeatherDisplayMode) -> Self {
        Self {
            weather_display_mode,
        }
    }
}

impl LayoutTemplate for DefaultLayout {
    fn render<D, C>(&self, data: &DashboardData, renderer: &mut Renderer<D, C>)
    where
        D: DrawTarget<Color = C>,
        C: PixelColor,
    {
        screens::render_dashboard(renderer, data, self.weather_display_mode, false);
    }
}
