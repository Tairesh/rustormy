use crate::models::{Units, WeatherConditionIcon};

/// Convert Celsius to Fahrenheit
pub fn c_to_f(c: f64) -> f64 {
    (c * 9.0 / 5.0) + 32.0
}

/// Convert Fahrenheit to Celsius
pub fn f_to_c(f: f64) -> f64 {
    (f - 32.0) * 5.0 / 9.0
}

/// Calculate dew point using the Magnus formula.
/// Humidity is limited to 1–100 %: the formula has no value at zero.
pub fn dew_point(mut t: f64, h: f64, units: Units) -> f64 {
    const B: f64 = 17.625;
    const C: f64 = 243.04;
    if units == Units::Imperial {
        t = f_to_c(t);
    }
    let gamma = (B * t) / (C + t) + (h.clamp(1.0, 100.0) / 100.0).ln();
    let mut result = (C * gamma) / (B - gamma);
    if units == Units::Imperial {
        result = c_to_f(result);
    }

    (result * 10.0).round() / 10.0 // Round to one decimal place
}

/// Calculate apparent temperature (feels like) using the formula
/// AT = T + 0.33e - 0.70v - 4.00
/// where e is the vapor pressure in hPa and v is the wind speed in m/s
/// T is the air temperature in °C
/// w is the wind speed in m/s
/// e = (h / 100) * 6.105 * exp(17.27 * T / (237.7 + T))
/// h is the relative humidity in %
/// This formula is valid for temperatures between 10°C and 40°C
/// and wind speeds up to 10 m/s
pub fn apparent_temperature(t: f64, w: f64, h: f64) -> f64 {
    let e = (h / 100.0) * 6.105 * (17.27 * t / (237.7 + t)).exp();
    let at = t + 0.33 * e - 0.70 * w - 4.00;
    (at * 10.0).round() / 10.0 // Round to one decimal place
}

/// Convert km/h to m/s, rounded to 1 decimal place
pub fn kph_to_ms(kph: f64) -> f64 {
    (kph / 3.6 * 10.0).round() / 10.0
}

/// Convert m/s to mph, rounded to 1 decimal place
pub fn ms_to_mph(ms: f64) -> f64 {
    (ms * 2.236_936 * 10.0).round() / 10.0
}

/// Convert hPa to inches of mercury, rounded to 2 decimal places
pub fn hpa_to_inhg(hpa: f64) -> f64 {
    (hpa / 33.863_9 * 100.0).round() / 100.0
}

/// Pressure at `elevation` meters from the sea level pressure and the air temperature there (°C),
/// by the barometric formula with the standard lapse rate of 6.5 °C/km
pub fn ground_pressure(sea_level_hpa: f64, elevation: f64, temperature: f64) -> f64 {
    let drop = 0.0065 * elevation;
    sea_level_hpa * (1.0 - drop / (temperature + 273.15 + drop)).powf(5.257)
}

/// Convert mm to inches, rounded to 2 decimal places
pub fn mm_to_inch(mm: f64) -> f64 {
    (mm / 25.4 * 100.0).round() / 100.0
}

/// Map OpenWeatherMap-style weather codes to icons.
/// Used by `OpenWeatherMap` and `WeatherBit` (same code scheme).
pub fn owm_code_to_icon(code: u32) -> WeatherConditionIcon {
    match code {
        200..=233 => WeatherConditionIcon::Thunderstorm,
        300..=321 | 500 | 520 => WeatherConditionIcon::LightShowers,
        500..=531 => WeatherConditionIcon::HeavyShowers,
        600 | 612 | 615 | 620 | 623 => WeatherConditionIcon::LightSnow,
        601..=622 => WeatherConditionIcon::HeavySnow,
        700..=781 => WeatherConditionIcon::Fog,
        800 => WeatherConditionIcon::Clear,
        801 | 802 => WeatherConditionIcon::PartlyCloudy,
        803 | 804 => WeatherConditionIcon::Cloudy,
        _ => WeatherConditionIcon::Unknown,
    }
}

/// Shorten a comma-separated location name to "city, country" form.
/// If the city portion is longer than 20 chars, returns just the city.
/// If there are fewer than 2 comma-separated parts, returns the input
/// unchanged.
pub fn shorten_location_name(name: String) -> String {
    let parts: Vec<&str> = name.split(',').map(str::trim).collect();
    if parts.len() >= 2 {
        let city = parts[0];
        let country = parts.last().unwrap_or(&"");
        if city.len() <= 20 {
            format!("{city}, {country}")
        } else {
            city.to_string()
        }
    } else {
        name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Open-Meteo reported both pressures for Tbilisi (445 m) at 0.8 °C; the Dead Sea is below 0.
    #[test]
    fn ground_pressure_follows_the_elevation() {
        assert!((ground_pressure(1033.7, 445.0, 0.8) - 978.2).abs() < 0.5);
        assert!((ground_pressure(1013.0, 0.0, 15.0) - 1013.0).abs() < 1e-9);
        assert!(ground_pressure(1013.0, -427.0, 25.0) > 1060.0);
    }

    #[test]
    #[allow(clippy::float_cmp)]
    fn conversions_round_their_result() {
        assert_eq!(hpa_to_inhg(950.2), 28.06);
        assert_eq!(mm_to_inch(1.2), 0.05);
        assert_eq!(ms_to_mph(7.3), 16.3);
    }

    #[test]
    fn dew_point_is_finite_for_out_of_range_humidity() {
        for (units, temperature) in [(Units::Metric, 20.0), (Units::Imperial, 68.0)] {
            let at = |humidity| dew_point(temperature, humidity, units);
            for humidity in [0.0, -1.0] {
                assert!(at(humidity).is_finite(), "{humidity}%: {}", at(humidity));
                assert_eq!(at(humidity), at(1.0));
            }
            assert_eq!(at(255.0), temperature);
        }
    }

    #[test]
    fn shorten_passthrough_for_single_segment() {
        assert_eq!(shorten_location_name("London".to_string()), "London");
    }

    #[test]
    fn shorten_two_segments_returns_city_country() {
        assert_eq!(
            shorten_location_name("London, United Kingdom".to_string()),
            "London, United Kingdom"
        );
    }

    #[test]
    fn shorten_many_segments_returns_first_and_last() {
        assert_eq!(
            shorten_location_name("ბათუმი, აჭარის ავტონომიური რესპუბლიკა, საქართველო".to_string()),
            "ბათუმი, საქართველო"
        );
    }

    #[test]
    fn shorten_long_city_returns_just_city() {
        let long_city = "VeryLongCityNameThatExceedsTwentyChars";
        assert!(long_city.len() > 20);
        assert_eq!(
            shorten_location_name(format!("{long_city}, Country")),
            long_city
        );
    }

    #[test]
    fn shorten_empty_string() {
        assert_eq!(shorten_location_name(String::new()), "");
    }
}
