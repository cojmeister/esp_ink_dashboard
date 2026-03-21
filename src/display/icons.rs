// Weather icon data - 1-bit MSB-first bitmaps for draw_bitmap()

/// Size of weather condition icons (32x32 pixels)
pub const WEATHER_ICON_SIZE: u32 = 32;

/// Size of sunrise/sunset icons (16x16 pixels)
pub const SUN_ICON_SIZE: u32 = 16;

// 32x32 weather condition icons (128 bytes each)
const ICON_CLEAR: &[u8] = include_bytes!("../../resources/weather_icon_clear.raw");
const ICON_CLOUDS: &[u8] = include_bytes!("../../resources/weather_icon_clouds.raw");
const ICON_RAIN: &[u8] = include_bytes!("../../resources/weather_icon_rain.raw");
const ICON_SNOW: &[u8] = include_bytes!("../../resources/weather_icon_snow.raw");
const ICON_THUNDERSTORM: &[u8] = include_bytes!("../../resources/weather_icon_thunderstorm.raw");
const ICON_DRIZZLE: &[u8] = include_bytes!("../../resources/weather_icon_drizzle.raw");
const ICON_MIST: &[u8] = include_bytes!("../../resources/weather_icon_mist.raw");

// 16x16 sunrise/sunset icons (32 bytes each)
pub const ICON_SUNRISE: &[u8] = include_bytes!("../../resources/weather_icon_sunrise.raw");
pub const ICON_SUNSET: &[u8] = include_bytes!("../../resources/weather_icon_sunset.raw");

// 16x16 moon icon for sleep window indicator
pub const ICON_MOON: &[u8] = include_bytes!("../../resources/moon_icon.raw");
pub const MOON_ICON_SIZE: u32 = 16;

/// Map an OpenWeatherMap condition string to its icon bitmap data.
pub fn weather_icon(condition: &str) -> Option<&'static [u8]> {
    match condition {
        "Clear" => Some(ICON_CLEAR),
        "Clouds" => Some(ICON_CLOUDS),
        "Rain" => Some(ICON_RAIN),
        "Snow" => Some(ICON_SNOW),
        "Thunderstorm" => Some(ICON_THUNDERSTORM),
        "Drizzle" => Some(ICON_DRIZZLE),
        "Mist" | "Fog" | "Haze" | "Smoke" | "Dust" | "Sand" | "Ash" | "Squall" | "Tornado" => {
            Some(ICON_MIST)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_weather_icon_known_conditions() {
        assert!(weather_icon("Clear").is_some());
        assert!(weather_icon("Clouds").is_some());
        assert!(weather_icon("Rain").is_some());
        assert!(weather_icon("Snow").is_some());
        assert!(weather_icon("Thunderstorm").is_some());
        assert!(weather_icon("Drizzle").is_some());
        assert!(weather_icon("Mist").is_some());
    }

    #[test]
    fn test_weather_icon_mist_variants() {
        let mist_data = weather_icon("Mist").unwrap();
        assert_eq!(weather_icon("Fog").unwrap() as *const _, mist_data as *const _);
        assert_eq!(weather_icon("Haze").unwrap() as *const _, mist_data as *const _);
        assert_eq!(weather_icon("Smoke").unwrap() as *const _, mist_data as *const _);
    }

    #[test]
    fn test_weather_icon_unknown_returns_none() {
        assert!(weather_icon("Volcanic").is_none());
        assert!(weather_icon("Blizzard").is_none());
        assert!(weather_icon("").is_none());
    }

    #[test]
    fn test_icon_data_sizes() {
        // 32x32 / 8 = 128 bytes
        assert_eq!(ICON_CLEAR.len(), 128);
        assert_eq!(ICON_CLOUDS.len(), 128);
        assert_eq!(ICON_RAIN.len(), 128);
        assert_eq!(ICON_SNOW.len(), 128);
        assert_eq!(ICON_THUNDERSTORM.len(), 128);
        assert_eq!(ICON_DRIZZLE.len(), 128);
        assert_eq!(ICON_MIST.len(), 128);
        // 16x16 / 8 = 32 bytes
        assert_eq!(ICON_SUNRISE.len(), 32);
        assert_eq!(ICON_SUNSET.len(), 32);
    }
}
