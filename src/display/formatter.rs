use crate::config::{Config, FormatterConfig};
use crate::display::color::colored_text;
use crate::display::theme::condition_color;
use crate::display::translations::ll;
use crate::errors::RustormyError;
use crate::models::{AnsiColor, Language, OutputFormat, Provider, TextMode, Units, Weather};
use serde::Serialize;
use std::fmt::Display;

/// The document printed with JSON output
#[derive(Serialize)]
struct JsonReport<'a> {
    #[serde(flatten)]
    weather: &'a Weather,
    provider: Provider,
    units: Units,
}

pub struct WeatherFormatter {
    config: FormatterConfig,
}

fn make_line(
    i: &str,
    l: &'static str,
    value: impl Display,
    color: AnsiColor,
    config: &FormatterConfig,
) -> String {
    let value = if config.use_colors {
        colored_text(value, color)
    } else {
        value.to_string()
    };

    if config.text_mode == TextMode::Compact {
        format!("{i} {value}")
    } else {
        format!("{i} {} {value}", label(l, config))
    }
}

fn label(text: &'static str, config: &FormatterConfig) -> String {
    let lang = config.language;
    let width = lang.label_width();
    let translated = ll(lang, text).to_string() + ":";
    let padded = if config.align_right {
        format!("{translated:>width$}")
    } else {
        format!("{translated:<width$}")
    };
    if config.use_colors {
        colored_text(padded, config.color_theme.label)
    } else {
        padded
    }
}

const fn wind_deg_to_symbol(deg: u16) -> &'static str {
    let symbols = ["↓", "↙", "←", "↖", "↑", "↗", "→", "↘"];
    let index = ((deg as f32 + 22.5) / 45.0) as usize % 8;
    symbols[index]
}

fn unit_strings(
    units: Units,
    lang: Language,
) -> (&'static str, &'static str, &'static str, &'static str) {
    match units {
        Units::Metric => ("°C", ll(lang, "m/s"), ll(lang, "mm"), ll(lang, "hPa")),
        Units::Imperial => ("°F", ll(lang, "mph"), ll(lang, "inch"), ll(lang, "inHg")),
    }
}

fn format_wind_value(speed: f64, direction: u16, unit: &str, in_degrees: bool) -> String {
    if in_degrees {
        format!("{speed:.1} {unit} {direction}°")
    } else {
        format!("{speed:.1} {unit} {}", wind_deg_to_symbol(direction))
    }
}

pub fn display_error(output_format: OutputFormat, error: &RustormyError) -> ! {
    if output_format == OutputFormat::Json {
        let error_json = serde_json::json!({ "error": error.to_string() });
        eprintln!("{error_json}");
    } else {
        eprintln!("Error: {error}");
    }
    std::process::exit(1);
}

impl WeatherFormatter {
    pub fn new(config: &Config) -> Self {
        Self {
            config: config.format().clone(),
        }
    }

    pub fn display(&self, provider: Provider, weather: &Weather) {
        let output = match self.config.output_format {
            OutputFormat::Json => self.render_json(provider, weather),
            OutputFormat::Text => self.render_text(weather),
        };
        print!("{output}");
    }

    pub fn display_error(&self, error: &RustormyError) -> ! {
        display_error(self.config.output_format, error)
    }

    pub fn render_text(&self, weather: &Weather) -> String {
        if self.config.text_mode == TextMode::OneLine {
            return format!("{}\n", self.format_one_line(weather));
        }
        let mut s = String::new();
        for line in self.format_text(weather) {
            s.push_str(&line);
            s.push('\n');
        }
        s
    }

    fn format_one_line(&self, weather: &Weather) -> String {
        let color_theme = &self.config.color_theme;
        let (temp_unit, wind_unit, _, _) = unit_strings(self.config.units, self.config.language);
        let emoji = weather.icon.emoji(weather.is_day.unwrap_or(true));
        let mut temperature = format!("{:.1}{}", weather.temperature, temp_unit);
        if self.config.use_colors {
            temperature = colored_text(temperature, color_theme.temperature);
        }
        let wind = format_wind_value(
            weather.wind_speed,
            weather.wind_direction,
            wind_unit,
            self.config.wind_in_degrees,
        );
        let wind = if self.config.use_colors {
            colored_text(wind, color_theme.wind)
        } else {
            wind
        };
        let value = format!("{emoji} {temperature} {wind}");

        if self.config.show_city_name {
            let location = if self.config.use_colors {
                colored_text(&weather.location.name, color_theme.location)
            } else {
                weather.location.name.clone()
            };
            format!("{location}: {value}")
        } else {
            value
        }
    }

    fn format_text(&self, weather: &Weather) -> Vec<String> {
        let (compact, colors, name, lang) = (
            self.config.text_mode == TextMode::Compact,
            self.config.use_colors,
            self.config.show_city_name,
            self.config.language,
        );
        let (temp_unit, wind_unit, precip_unit, pressure_unit) =
            unit_strings(self.config.units, lang);
        let is_day = weather.is_day.unwrap_or(true);
        let icon = if colors {
            weather.icon.colored_icon(is_day)
        } else {
            weather.icon.icon(is_day)
        };
        let color_theme = &self.config.color_theme;

        let mut output = Vec::with_capacity(if compact { 6 } else { 7 });

        if name {
            output.push(make_line(
                icon[0],
                "Location",
                &weather.location.name,
                color_theme.location,
                &self.config,
            ));
        } else if !compact {
            output.push(icon[0].to_string());
        }

        output.push(make_line(
            icon[1],
            "Condition",
            if let Some(uv) = weather.uv_index {
                format!("{} ({} {uv:.1})", weather.description, ll(lang, "UV index"))
            } else {
                weather.description.clone()
            },
            condition_color(weather.icon),
            &self.config,
        ));

        output.push(make_line(
            icon[2],
            "Temperature",
            format!(
                "{:.1}{temp_unit} ({} {:.1}{temp_unit})",
                weather.temperature,
                ll(lang, "feels like"),
                weather.feels_like
            ),
            color_theme.temperature,
            &self.config,
        ));

        output.push(make_line(
            icon[3],
            "Wind",
            format_wind_value(
                weather.wind_speed,
                weather.wind_direction,
                wind_unit,
                self.config.wind_in_degrees,
            ),
            color_theme.wind,
            &self.config,
        ));

        output.push(make_line(
            icon[4],
            "Precipitation",
            format!("{} {precip_unit}", weather.precipitation),
            color_theme.precipitation,
            &self.config,
        ));

        output.push(make_line(
            icon[5],
            "Pressure",
            format!("{} {pressure_unit}", weather.pressure),
            color_theme.pressure,
            &self.config,
        ));

        output.push(make_line(
            icon[6],
            "Humidity",
            format!(
                "{}% ({} {:.1}{temp_unit})",
                weather.humidity,
                ll(lang, "dew point"),
                weather.dew_point,
            ),
            color_theme.humidity,
            &self.config,
        ));

        output
    }

    fn render_json(&self, provider: Provider, weather: &Weather) -> String {
        let report = JsonReport {
            weather,
            provider,
            units: self.config.units,
        };
        let json = serde_json::to_string_pretty(&report).unwrap_or_else(|e| {
            self.display_error(&RustormyError::JsonSerializeError(e));
        });
        format!("{json}\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::models::{Language, Location, TextMode, Units, WeatherConditionIcon};

    fn sample_weather() -> Weather {
        Weather {
            temperature: 22.49,
            feels_like: 21.51,
            humidity: 60,
            dew_point: 14.34,
            precipitation: 0.5,
            pressure: 1013.0,
            wind_speed: 5.0,
            wind_direction: 90,
            uv_index: None,
            is_day: Some(true),
            description: "Partly cloudy".to_string(),
            icon: WeatherConditionIcon::PartlyCloudy,
            location: Location::new("Test City".to_string(), 0.0, 0.0),
        }
    }

    #[test]
    fn test_render_text_full_text_has_seven_lines() {
        let formatter = WeatherFormatter::new(&Config::default());
        let s = formatter.render_text(&sample_weather());
        let line_count = s.lines().count();
        assert_eq!(line_count, 7, "rendered text:\n{s}");
        assert!(
            s.ends_with('\n'),
            "render_text output must end with newline"
        );
    }

    #[test]
    fn json_keeps_weather_fields_and_adds_provider_and_units() {
        for (units, expected) in [(Units::Metric, "metric"), (Units::Imperial, "imperial")] {
            let mut config = Config::default();
            config.set_format(FormatterConfig {
                output_format: OutputFormat::Json,
                units,
                ..Default::default()
            });
            let weather = sample_weather();
            let json = WeatherFormatter::new(&config).render_json(Provider::OpenMeteo, &weather);

            let mut report: serde_json::Value = serde_json::from_str(&json).unwrap();
            let fields = report.as_object_mut().unwrap();
            assert_eq!(fields.remove("provider").unwrap(), "open_meteo");
            assert_eq!(fields.remove("units").unwrap(), expected);
            assert_eq!(report, serde_json::to_value(&weather).unwrap());
        }
    }

    #[test]
    fn test_render_text_one_line() {
        let mut config = Config::default();
        let mut format = config.format().clone();
        format.text_mode = TextMode::OneLine;
        config.set_format(format);
        let formatter = WeatherFormatter::new(&config);
        let s = formatter.render_text(&sample_weather());
        assert_eq!(s.lines().count(), 1, "rendered text:\n{s}");
        assert!(s.ends_with('\n'));
    }

    #[test]
    fn test_format_text_default() {
        let weather = sample_weather();
        let config = Config::default();
        let formatter = WeatherFormatter::new(&config);
        let lines = formatter.format_text(&weather);

        assert_eq!(lines.len(), 7);
        assert_eq!(
            lines[0],
            "             ", // No city name by default);
            "Expected empty line at the top, got '{}'",
            lines[0]
        );
        assert!(
            lines[1].contains("Condition"),
            "Expected 'Condition' in line 1, got '{}'",
            lines[1]
        );
        assert!(
            !lines[1].contains("UV index"),
            "Did not expect 'UV index' in line 1, got '{}'",
            lines[1]
        );
        assert!(
            lines[1].contains("Partly cloudy"),
            "Expected 'Partly cloudy' in line 1, got '{}'",
            lines[1]
        );
        assert!(
            lines[2].contains("Temperature"),
            "Expected 'Temperature' in line 2, got '{}'",
            lines[2]
        );
        assert!(
            lines[2].contains("22.5°C"),
            "Expected '22.5°C' in line 2, got '{}'",
            lines[2]
        );
        assert!(
            lines[3].contains("Wind"),
            "Expected 'Wind' in line 3, got '{}'",
            lines[3]
        );
        assert!(
            lines[3].contains("5.0 m/s"),
            "Expected '5.0 m/s' in line 3, got '{}'",
            lines[3]
        );
        assert!(
            lines[3].contains("←"),
            "Expected wind direction symbol in line 3, got '{}'",
            lines[3]
        );
        assert!(
            lines[4].contains("Precip"),
            "Expected 'Precip' in line 4, got '{}'",
            lines[4]
        );
        assert!(
            lines[4].contains("0.5 mm"),
            "Expected '0.5 mm' in line 4, got '{}'",
            lines[4]
        );
        assert!(
            lines[5].contains("Pressure"),
            "Expected 'Pressure' in line 5, got '{}'",
            lines[5]
        );
        assert!(
            lines[5].contains("1013 hPa"),
            "Expected '1013 hPa' in line 5, got '{}'",
            lines[5]
        );
        assert!(
            lines[6].contains("Humidity"),
            "Expected 'Humidity' in line 6, got '{}'",
            lines[6]
        );
        assert!(
            lines[6].contains("60%"),
            "Expected '60%' in line 6, got '{}'",
            lines[6]
        );
        assert!(
            lines[6].contains("dew point"),
            "Expected 'dew point' in line 6, got '{}'",
            lines[6]
        );
        assert!(
            lines[6].contains("14.3°C"),
            "Expected '14.3°C' in line 6, got '{}'",
            lines[6]
        );
    }

    #[test]
    fn test_format_text_compact() {
        let weather = sample_weather();
        let mut config = Config::default();
        config.set_format(FormatterConfig {
            text_mode: TextMode::Compact,
            ..Default::default()
        });
        let formatter = WeatherFormatter::new(&config);
        let lines = formatter.format_text(&weather);

        assert_eq!(lines.len(), 6);
        assert!(
            !lines[0].contains("Location"),
            "Expected no 'Location' in line 0, got '{}'",
            lines[0]
        );
        assert!(
            !lines[0].contains("Test City"),
            "Expected no 'Test City' in line 0, got '{}'",
            lines[0]
        );
        assert!(
            !lines[0].contains("Condition"),
            "Expected no 'Condition' label in compact mode, got '{}'",
            lines[0]
        );
        assert!(
            lines[0].contains("Partly cloudy"),
            "Expected 'Partly cloudy' in line 0, got '{}'",
            lines[0]
        );
        assert!(
            !lines[1].contains("Temperature"),
            "Expected no 'Temperature' label in compact mode, got '{}'",
            lines[1]
        );
        assert!(
            lines[1].contains("22.5°C"),
            "Expected '22.5°C' in line 1, got '{}'",
            lines[1]
        );
        assert!(
            !lines[2].contains("Wind"),
            "Expected no 'Wind' label in compact mode, got '{}'",
            lines[2]
        );
        assert!(
            lines[2].contains("5.0 m/s"),
            "Expected '5.0 m/s' in line 2, got '{}'",
            lines[2]
        );
        assert!(
            lines[2].contains("←"),
            "Expected wind direction symbol in line 2, got '{}'",
            lines[2]
        );
        assert!(
            !lines[3].contains("Precip"),
            "Expected no 'Precip' label in compact mode, got '{}'",
            lines[3]
        );
        assert!(
            lines[3].contains("0.5 mm"),
            "Expected '0.5 mm' in line 3, got '{}'",
            lines[3]
        );
        assert!(
            !lines[4].contains("Pressure"),
            "Expected no 'Pressure' label in compact mode, got '{}'",
            lines[4]
        );
        assert!(
            lines[4].contains("1013 hPa"),
            "Expected '1013 hPa' in line 4, got '{}'",
            lines[4]
        );
        assert!(
            !lines[5].contains("Humidity"),
            "Expected no 'Humidity' label in compact mode, got '{}'",
            lines[5]
        );
        assert!(
            lines[5].contains("60%"),
            "Expected '60%' in line 5, got '{}'",
            lines[5]
        );
        assert!(
            lines[5].contains("dew point"),
            "Expected 'dew point' in line 5, got '{}'",
            lines[5]
        );
        assert!(
            lines[5].contains("14.3°C"),
            "Expected '14.3°C' in line 5, got '{}'",
            lines[5]
        );
    }

    #[test]
    fn test_uv_index() {
        let mut weather = sample_weather();
        weather.uv_index = Some(7.2);
        let config = Config::default();
        let formatter = WeatherFormatter::new(&config);
        let lines = formatter.format_text(&weather);

        assert_eq!(lines.len(), 7);
        assert!(
            lines[1].contains("UV index 7.2"),
            "Expected 'UV index 7.2' in condition line, got '{}'",
            lines[1]
        );
    }

    #[test]
    fn test_format_text_with_city_name() {
        let weather = sample_weather();
        let mut config = Config::default();
        config.set_format(FormatterConfig {
            show_city_name: true,
            ..Default::default()
        });
        let formatter = WeatherFormatter::new(&config);
        let lines = formatter.format_text(&weather);

        assert_eq!(lines.len(), 7);
        assert!(
            lines[0].contains("Location"),
            "Expected 'Location' in line 0, got '{}'",
            lines[0]
        );
        assert!(
            lines[0].contains("Test City"),
            "Expected 'Test City' in line 0, got '{}'",
            lines[0]
        );
    }

    #[test]
    fn test_format_text_with_color() {
        let weather = sample_weather();
        let mut config = Config::default();
        config.set_format(FormatterConfig {
            use_colors: true,
            ..Default::default()
        });
        let formatter = WeatherFormatter::new(&config);
        let lines = formatter.format_text(&weather);

        assert_eq!(lines.len(), 7);
        // Check colors in every line except the first and the last one
        for line in &lines[1..6] {
            assert!(
                line.contains("\x1b["),
                "Expected ANSI color codes in line, got '{line}'",
            );
        }
    }

    #[test]
    fn test_format_text_imperial_units() {
        let weather = sample_weather();
        let mut config = Config::default();
        config.set_format(FormatterConfig {
            units: Units::Imperial,
            ..Default::default()
        });
        let formatter = WeatherFormatter::new(&config);
        let lines = formatter.format_text(&weather);

        assert_eq!(lines.len(), 7);
        assert!(
            lines[2].contains("°F"),
            "Expected '°F' in temperature line, got '{}'",
            lines[2]
        );
        assert!(
            lines[3].contains("mph"),
            "Expected 'mph' in wind line, got '{}'",
            lines[3]
        );
        assert!(
            lines[4].contains("inch"),
            "Expected 'inch' in precipitation line, got '{}'",
            lines[4]
        );
        assert!(
            lines[5].contains("inHg"),
            "Expected 'inHg' in pressure line, got '{}'",
            lines[5]
        );
    }

    #[test]
    fn test_format_text_wind_degrees() {
        let weather = sample_weather();
        let mut config = Config::default();
        config.set_format(FormatterConfig {
            wind_in_degrees: true,
            ..Default::default()
        });
        let formatter = WeatherFormatter::new(&config);
        let lines = formatter.format_text(&weather);

        assert_eq!(lines.len(), 7);
        assert!(
            lines[3].contains("90°"),
            "Expected '90°' in wind line, got '{}'",
            lines[3]
        );
        assert!(
            !lines[3].contains("→"),
            "Did not expect wind direction symbol in wind line, got '{}'",
            lines[3]
        );
    }

    #[test]
    fn test_format_text_wind_degrees_symbol() {
        let test_cases = [
            (0, '↓'),
            (45, '↙'),
            (90, '←'),
            (135, '↖'),
            (180, '↑'),
            (225, '↗'),
            (270, '→'),
            (315, '↘'),
        ];

        for &(got, want) in &test_cases {
            let mut weather = sample_weather();

            weather.wind_direction = got;

            let mut config = Config::default();
            config.set_format(FormatterConfig {
                wind_in_degrees: false,
                ..Default::default()
            });
            let formatter = WeatherFormatter::new(&config);
            let lines = formatter.format_text(&weather);

            assert_eq!(lines.len(), 7);
            assert!(
                lines[3].contains(want),
                "Expected '{}' in wind line, got '{}'",
                want,
                lines[3]
            );
            assert!(
                !lines[3].contains("°"),
                "Did not expect wind direction symbol in wind line, got '{}'",
                lines[3]
            );
        }
    }

    #[test]
    fn test_format_text_different_language() {
        let weather = sample_weather();
        let mut config = Config::default();
        config.set_format(FormatterConfig {
            language: Language::Russian,
            ..Default::default()
        });
        let formatter = WeatherFormatter::new(&config);
        let lines = formatter.format_text(&weather);

        assert_eq!(lines.len(), 7);
        assert!(
            lines[1].contains("Погода"),
            "Expected 'Погода' in condition line, got '{}'",
            lines[1]
        );
    }

    #[test]
    fn test_one_line_mode_with_city_name() {
        let weather = sample_weather();
        let mut config = Config::default();
        config.set_format(FormatterConfig {
            show_city_name: true,
            text_mode: TextMode::OneLine,
            ..Default::default()
        });
        let formatter = WeatherFormatter::new(&config);
        let line = formatter.format_one_line(&weather);

        assert!(
            line.contains("Test City"),
            "Expected 'Test City' in one-line output, got '{line}'",
        );
        assert!(
            line.contains("⛅"),
            "Expected weather icon in one-line output, got '{line}'",
        );
        assert!(
            line.contains("22.5°C"),
            "Expected temperature in one-line output, got '{line}'",
        );
        assert!(
            line.contains("5.0 m/s ←"),
            "Expected wind info in one-line output, got '{line}'",
        );
    }

    #[test]
    fn test_one_line_mode_without_city_name() {
        let weather = sample_weather();
        let mut config = Config::default();
        config.set_format(FormatterConfig {
            text_mode: TextMode::OneLine,
            ..Default::default()
        });
        let formatter = WeatherFormatter::new(&config);
        let line = formatter.format_one_line(&weather);

        assert!(
            !line.contains("Test City"),
            "Did not expect 'Test City' in one-line output, got '{line}'",
        );
        assert!(
            line.contains("⛅"),
            "Expected weather icon in one-line output, got '{line}'",
        );
        assert!(
            line.contains("22.5°C"),
            "Expected temperature in one-line output, got '{line}'",
        );
    }

    #[test]
    fn test_align_right() {
        let weather = sample_weather();
        let mut config = Config::default();
        config.set_format(FormatterConfig {
            align_right: true,
            ..Default::default()
        });
        let formatter = WeatherFormatter::new(&config);
        let lines = formatter.format_text(&weather);

        // Check if there are no extra spaces between the label and the value
        assert!(
            lines[1].contains("Condition: Partly cloudy"),
            "Expected 'Condition: Partly cloudy' in line 1, got '{}'",
            lines[1]
        );
        assert!(
            lines[2].contains("Temperature: 22.5°C"),
            "Expected 'Temperature: 22.5°C' in line 2, got '{}'",
            lines[2]
        );
        assert!(
            lines[3].contains("Wind: 5.0 m/s ←"),
            "Expected 'Wind: 5.0 m/s ←' in line 3, got '{}'",
            lines[3]
        );
    }

    #[test]
    fn test_uv_index_display() {
        let mut weather = sample_weather();
        weather.uv_index = Some(5.);
        let config = Config::default();
        let formatter = WeatherFormatter::new(&config);
        let lines = formatter.format_text(&weather);

        assert_eq!(lines.len(), 7);
        assert!(
            lines[1].contains("UV index 5.0"),
            "Expected 'UV index 5.0' in condition line, got '{}'",
            lines[1]
        );
    }

    #[test]
    fn test_night_clear_uses_moon_emoji() {
        let mut weather = sample_weather();
        weather.icon = WeatherConditionIcon::Clear;
        weather.is_day = Some(false);
        let mut config = Config::default();
        config.set_format(FormatterConfig {
            text_mode: TextMode::OneLine,
            ..Default::default()
        });
        let formatter = WeatherFormatter::new(&config);
        let line = formatter.format_one_line(&weather);
        assert!(
            line.contains("🌙"),
            "expected moon emoji in night clear output, got '{line}'"
        );
    }

    #[test]
    fn test_day_clear_uses_sun_emoji() {
        let mut weather = sample_weather();
        weather.icon = WeatherConditionIcon::Clear;
        weather.is_day = Some(true);
        let mut config = Config::default();
        config.set_format(FormatterConfig {
            text_mode: TextMode::OneLine,
            ..Default::default()
        });
        let formatter = WeatherFormatter::new(&config);
        let line = formatter.format_one_line(&weather);
        assert!(
            line.contains("☀"),
            "expected sun emoji in day clear output, got '{line}'"
        );
    }
}
