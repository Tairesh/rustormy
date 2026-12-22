use crate::config::legacy::LegacyConfig;
use crate::config::{ApiKeys, Cli, Endpoints};
use crate::errors::RustormyError;
use crate::models::{ColorTheme, Language, OutputFormat, Provider, TextMode, Units};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

const CONFIG_FILE_HEADER: &str = "# Rustormy Configuration File
# This file is in TOML format. See https://toml.io/ for details
#
# Check the documentation for configuration options: https://github.com/Tairesh/rustormy/tree/main?tab=readme-ov-file#configuration
";

#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct FormatterConfig {
    #[serde(default)]
    pub output_format: OutputFormat,
    #[serde(default)]
    pub text_mode: TextMode,
    #[serde(default)]
    pub use_colors: bool,
    #[serde(default)]
    pub show_city_name: bool,
    #[serde(default)]
    pub align_right: bool,
    #[serde(default)]
    pub wind_in_degrees: bool,
    #[serde(default)]
    pub units: Units,
    #[serde(default)]
    pub language: Language,
    #[serde(default)]
    pub color_theme: ColorTheme,
}

#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// List of providers to try in order (if the first fails, try the next, etc.)
    /// Example: `["open_meteo", "open_weather_map", "world_weather_online", "weather_api"]`
    #[serde(default)]
    providers: Vec<Provider>,

    /// API keys for various providers
    api_keys: ApiKeys,

    /// City name (required if lat/lon not provided)
    #[serde(default)]
    city: Option<String>,

    /// Latitude (required if city not provided)
    #[serde(default)]
    lat: Option<f64>,

    /// Longitude (required if city not provided)
    #[serde(default)]
    lon: Option<f64>,

    /// Configuration for output formatting
    #[serde(default)]
    format: FormatterConfig,

    /// Live mode - continuously update weather data every `live_mode_interval` seconds (`true` or `false`)
    #[serde(default)]
    live_mode: bool,

    /// Live mode update interval in seconds (default: 300)
    #[serde(default = "default_live_mode_interval")]
    live_mode_interval: u64, // in seconds, default to 300 (5 minutes)

    /// Show key-hint footer in live mode (default: true)
    #[serde(default = "default_live_mode_footer")]
    live_mode_footer: bool,

    /// Use geocoding cache (`true` or `false`)
    /// (if enabled, previously looked up cities will be cached locally to avoid repeated API calls)
    #[serde(default)]
    use_geocoding_cache: bool,

    /// Verbosity level of output (0 = errors, 1 = warnings, 2 = info, 3 = debug)
    #[serde(default)]
    verbose: u8,

    /// API HTTP client timeout in seconds
    #[serde(default = "default_connect_timeout")]
    connect_timeout: u64, // in seconds, default to 10

    #[serde(skip)]
    endpoints: Endpoints,
}

fn default_live_mode_interval() -> u64 {
    300
}
fn default_live_mode_footer() -> bool {
    true
}
fn default_connect_timeout() -> u64 {
    10
}

impl Default for Config {
    fn default() -> Self {
        Self {
            providers: vec![Provider::default()],
            api_keys: ApiKeys::default(),
            city: None,
            lat: None,
            lon: None,
            format: FormatterConfig::default(),
            live_mode: false,
            live_mode_interval: default_live_mode_interval(),
            live_mode_footer: default_live_mode_footer(),
            use_geocoding_cache: false,
            verbose: 0,
            connect_timeout: default_connect_timeout(),
            endpoints: Endpoints::default(),
        }
    }
}

impl Config {
    /// Load the config file (created with defaults if missing) and apply CLI overrides
    pub fn load(config_path: &Path, cli: Cli) -> Result<Self, RustormyError> {
        Self::load_from_file(config_path)?
            .unwrap_or_default()
            .with_cli(cli)
    }

    /// Apply CLI overrides and validate the result
    pub fn with_cli(mut self, cli: Cli) -> Result<Self, RustormyError> {
        self.merge_cli(cli)?;
        self.validate()?;
        Ok(self)
    }

    /// Config file in the platform-specific user config directory
    pub fn user_path() -> Result<PathBuf, RustormyError> {
        let proj_dirs = ProjectDirs::from("", "", "rustormy")
            .ok_or_else(|| RustormyError::ConfigNotFound("Could not determine config directory"))?;

        Ok(proj_dirs.config_dir().join("config.toml"))
    }

    fn load_from_file(config_path: &Path) -> Result<Option<Self>, RustormyError> {
        if !config_path.exists() {
            let default_config = Self::create_default_config_file(config_path)?;
            return Ok(Some(default_config));
        }

        let content = fs::read_to_string(config_path)?;
        let (config, migrated) = Self::parse_config(&content)?;
        if migrated {
            config.write_to_file(config_path)?;
        }
        Ok(Some(config))
    }

    fn parse_config(content: &str) -> Result<(Self, bool), RustormyError> {
        match toml::from_str::<Self>(content) {
            Ok(config) => Ok((config, false)),
            Err(modern_err) => toml::from_str::<LegacyConfig>(content)
                .map(|legacy| (Config::from(legacy), true))
                .map_err(|_| RustormyError::ConfigParseError(modern_err)),
        }
    }

    fn create_default_config_file(config_path: &Path) -> Result<Self, RustormyError> {
        let default_config = Self::default();
        default_config.write_to_file(config_path)?;
        Ok(default_config)
    }

    fn write_to_file(&self, config_path: &Path) -> Result<(), RustormyError> {
        // Create parent directories if they don't exist
        if let Some(parent) = config_path.parent() {
            fs::create_dir_all(parent)?;
        }

        // Serialize and write config
        let content = format!("{CONFIG_FILE_HEADER}\n{}", toml::to_string_pretty(self)?);
        fs::write(config_path, content)?;

        Ok(())
    }

    fn merge_cli(&mut self, cli: Cli) -> Result<(), RustormyError> {
        // Location is one value: any location argument replaces the saved city and coordinates.
        if cli.city.is_some() || cli.lat.is_some() || cli.lon.is_some() {
            (self.city, self.lat, self.lon) = (cli.city, cli.lat, cli.lon);
        }
        if let Some(provider) = cli.provider {
            self.providers = vec![provider];
        }
        if let Some(units) = cli.units {
            self.format.units = units;
        }
        if let Some(output_format) = cli.output_format {
            self.format.output_format = output_format;
        }
        if let Some(language) = cli.language {
            self.format.language = language;
        }
        if let Some(live_mode_interval) = cli.live_mode_interval {
            self.live_mode_interval = live_mode_interval;
        }

        self.format.show_city_name |= cli.show_city_name;
        self.format.use_colors |= cli.use_colors;
        self.format.wind_in_degrees |= cli.use_degrees_for_wind;
        self.format.align_right |= cli.align_right;
        if cli.no_footer {
            self.live_mode_footer = false;
        }
        self.live_mode |= cli.live_mode;
        self.use_geocoding_cache &= !cli.no_cache;
        if cli.verbose > 0 {
            self.verbose = cli.verbose;
        }

        let text_mode_count = [cli.compact_mode, cli.one_line_mode, cli.text_mode.is_some()]
            .iter()
            .filter(|&&f| f)
            .count();
        if text_mode_count > 1 {
            return Err(RustormyError::InvalidConfiguration(
                "Only one of --compact, --one-line, or --text-mode may be specified at a time",
            ));
        }
        if let Some(mode) = cli
            .text_mode
            .or(cli.compact_mode.then_some(TextMode::Compact))
            .or(cli.one_line_mode.then_some(TextMode::OneLine))
        {
            self.format.text_mode = mode;
        }

        Ok(())
    }

    pub fn validate(&self) -> Result<(), RustormyError> {
        if self.lat.is_some() != self.lon.is_some() {
            return Err(RustormyError::InvalidConfiguration(
                "Both lat and lon must be provided",
            ));
        }

        // Check if either city or coordinates are provided
        if self.city.is_none() && (self.lat.is_none() || self.lon.is_none()) {
            return Err(RustormyError::NoLocationProvided);
        }

        // Check if city name is to be shown but no city is provided
        if self.city.is_none() && self.format.show_city_name {
            return Err(RustormyError::InvalidConfiguration(
                "Cannot show city name when no city is provided",
            ));
        }

        // Check if at least one provider is specified
        if self.providers.is_empty() {
            return Err(RustormyError::InvalidConfiguration(
                "At least one provider must be specified",
            ));
        }

        // Check if API key is provided for every provider that requires one
        for provider in &self.providers {
            self.api_keys.validate(*provider)?;
        }

        // Validate coordinates if provided
        if let Some((lat, lon)) = self.coordinates()
            && !((-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon))
        {
            return Err(RustormyError::InvalidCoordinates { lat, lon });
        }

        Ok(())
    }

    pub fn providers(&self) -> &Vec<Provider> {
        &self.providers
    }

    pub fn api_keys(&self) -> &ApiKeys {
        &self.api_keys
    }

    #[cfg(test)]
    pub fn api_keys_mut(&mut self) -> &mut ApiKeys {
        &mut self.api_keys
    }

    pub fn endpoints(&self) -> &Endpoints {
        &self.endpoints
    }

    #[cfg(test)]
    pub fn set_endpoints_base(&mut self, base: &str) {
        self.endpoints = Endpoints::at(base);
    }

    pub fn city(&self) -> Option<&str> {
        self.city.as_deref()
    }

    pub fn coordinates(&self) -> Option<(f64, f64)> {
        match (self.lat, self.lon) {
            (Some(lat), Some(lon)) => Some((lat, lon)),
            _ => None,
        }
    }

    pub fn location_name(&self) -> String {
        self.city.as_ref().map_or_else(
            || {
                self.coordinates().map_or_else(
                    || "Unknown".to_string(),
                    |(lat, lon)| format!("{lat}, {lon}"),
                )
            },
            String::from,
        )
    }

    /// Location as a provider query: coordinates when set (`city` is then only a label), else city.
    pub fn location_query(&self) -> String {
        self.coordinates()
            .map_or_else(|| self.location_name(), |(lat, lon)| format!("{lat},{lon}"))
    }

    pub fn live_mode(&self) -> bool {
        self.live_mode
    }

    pub fn live_mode_interval(&self) -> u64 {
        if self.live_mode_interval == 0 {
            default_live_mode_interval()
        } else {
            self.live_mode_interval
        }
    }
    pub fn live_mode_footer(&self) -> bool {
        self.live_mode_footer
    }
    pub fn format(&self) -> &FormatterConfig {
        &self.format
    }

    #[cfg(test)]
    pub fn set_format(&mut self, format: FormatterConfig) {
        self.format = format;
    }

    #[cfg(test)]
    pub fn set_providers(&mut self, providers: Vec<Provider>) {
        self.providers = providers;
    }

    pub fn language(&self) -> Language {
        self.format.language
    }

    pub fn units(&self) -> Units {
        self.format.units
    }

    pub fn use_geocoding_cache(&self) -> bool {
        self.use_geocoding_cache
    }

    pub fn verbose(&self) -> u8 {
        self.verbose
    }

    pub fn connect_timeout(&self) -> u64 {
        if self.connect_timeout == 0 {
            default_connect_timeout()
        } else {
            self.connect_timeout
        }
    }
}

impl From<LegacyConfig> for Config {
    fn from(value: LegacyConfig) -> Self {
        let mut providers = value.providers;
        if let Some(provider) = value.provider
            && !providers.contains(&provider)
        {
            providers.insert(0, provider);
        }
        let text_mode = if let Some(compact) = value.compact_mode {
            if compact {
                TextMode::Compact
            } else {
                value.text_mode
            }
        } else {
            value.text_mode
        };
        let api_keys = if let Some(api_keys) = value.api_keys {
            api_keys
        } else {
            ApiKeys {
                open_weather_map: if value.api_key_owm.is_empty()
                    && let Some(api_key) = value.api_key
                {
                    api_key
                } else {
                    value.api_key_owm
                },
                world_weather_online: value.api_key_wwo,
                weather_api: value.api_key_wa,
                weather_bit: String::default(),
                tomorrow_io: String::default(),
                open_uv: String::default(),
            }
        };
        let format = if let Some(format) = value.format {
            format
        } else {
            FormatterConfig {
                text_mode,
                units: value.units,
                output_format: value.output_format,
                language: value.language,
                show_city_name: value.show_city_name,
                use_colors: value.use_colors,
                wind_in_degrees: value.wind_in_degrees,
                align_right: value.align_right,
                color_theme: ColorTheme::default(),
            }
        };

        Self {
            providers,
            api_keys,
            city: value.city,
            lat: value.lat,
            lon: value.lon,
            format,
            live_mode: value.live_mode,
            live_mode_interval: value.live_mode_interval,
            live_mode_footer: default_live_mode_footer(),
            use_geocoding_cache: value.use_geocoding_cache,
            verbose: value.verbose,
            connect_timeout: value.connect_timeout,
            endpoints: Endpoints::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoints_are_not_written_to_config_file() {
        let toml = toml::to_string(&Config::default()).unwrap();
        assert!(!toml.contains("endpoints"), "{toml}");
    }

    #[test]
    fn test_validate_no_location() {
        let config = Config::default();
        let result = config.validate();
        assert!(
            matches!(result, Err(RustormyError::NoLocationProvided)),
            "Expected NoLocationProvided error got {result:?}",
        );
    }

    #[test]
    fn test_validate_show_city_name_without_city() {
        let config = Config {
            lat: Some(51.5074),
            lon: Some(-0.1278),
            format: FormatterConfig {
                show_city_name: true,
                ..Default::default()
            },
            ..Default::default()
        };
        let result = config.validate();
        assert!(
            matches!(result, Err(RustormyError::InvalidConfiguration(_))),
            "Expected InvalidConfiguration error got {result:?}",
        );
    }

    #[test]
    fn test_validate_missing_api_key_owm() {
        let config = Config {
            providers: vec![Provider::OpenMeteo, Provider::OpenWeatherMap],
            city: Some("TestCity".to_string()),
            ..Default::default()
        };
        let result = config.validate();
        assert!(
            matches!(
                result,
                Err(RustormyError::MissingApiKey(Provider::OpenWeatherMap))
            ),
            "Expected MissingApiKey error got {result:?}",
        );
    }

    #[test]
    fn test_validate_missing_api_key_wwo() {
        let config = Config {
            providers: vec![Provider::WorldWeatherOnline],
            city: Some("TestCity".to_string()),
            ..Default::default()
        };
        let result = config.validate();
        assert!(
            matches!(
                result,
                Err(RustormyError::MissingApiKey(Provider::WorldWeatherOnline))
            ),
            "Expected MissingApiKey error got {result:?}",
        );
    }

    #[test]
    fn test_validate_missing_api_key_wa() {
        let config = Config {
            providers: vec![Provider::WeatherApi],
            city: Some("TestCity".to_string()),
            ..Default::default()
        };
        let result = config.validate();
        assert!(
            matches!(
                result,
                Err(RustormyError::MissingApiKey(Provider::WeatherApi))
            ),
            "Expected MissingApiKey error got {result:?}",
        );
    }

    #[test]
    fn test_validate_missing_api_key_wb() {
        let config = Config {
            providers: vec![Provider::WeatherBit],
            city: Some("TestCity".to_string()),
            ..Default::default()
        };
        let result = config.validate();
        assert!(
            matches!(
                result,
                Err(RustormyError::MissingApiKey(Provider::WeatherBit))
            ),
            "Expected MissingApiKey error got {result:?}",
        );
    }

    #[test]
    fn test_validate_invalid_coordinates_lat() {
        let config = Config {
            lat: Some(91.0),
            lon: Some(0.0),
            ..Default::default()
        };
        let result = config.validate();
        assert!(
            matches!(result, Err(RustormyError::InvalidCoordinates { .. })),
            "Expected InvalidCoordinates error got {result:?}",
        );
    }

    #[test]
    fn test_validate_invalid_coordinates_lon() {
        let config = Config {
            lat: Some(0.0),
            lon: Some(181.0),
            ..Default::default()
        };
        let result = config.validate();
        assert!(
            matches!(result, Err(RustormyError::InvalidCoordinates { .. })),
            "Expected InvalidCoordinates error got {result:?}",
        );
    }

    #[test]
    fn test_validate_valid_config_om() {
        let config = Config {
            city: Some("TestCity".to_string()),
            providers: vec![Provider::OpenMeteo],
            ..Default::default()
        };
        let result = config.validate();
        assert!(
            result.is_ok(),
            "Expected valid config, got error {result:?}",
        );
    }

    #[test]
    fn test_validate_valid_config_owm() {
        let config = Config {
            city: Some("TestCity".to_string()),
            providers: vec![Provider::OpenWeatherMap],
            api_keys: ApiKeys {
                open_weather_map: "test_key".to_string(),
                ..ApiKeys::default()
            },
            ..Config::default()
        };
        let result = config.validate();
        assert!(
            result.is_ok(),
            "Expected valid config, got error {result:?}",
        );
    }

    #[test]
    fn test_validate_valid_config_wwo() {
        let config = Config {
            city: Some("TestCity".to_string()),
            providers: vec![Provider::WorldWeatherOnline],
            api_keys: ApiKeys {
                world_weather_online: "test_key".to_string(),
                ..ApiKeys::default()
            },
            ..Config::default()
        };
        let result = config.validate();
        assert!(
            result.is_ok(),
            "Expected valid config, got error {result:?}",
        );
    }

    #[test]
    fn test_validate_valid_config_wa() {
        let config = Config {
            city: Some("TestCity".to_string()),
            providers: vec![Provider::WeatherApi],
            api_keys: ApiKeys {
                weather_api: "test_key".to_string(),
                ..ApiKeys::default()
            },
            ..Config::default()
        };
        let result = config.validate();
        assert!(
            result.is_ok(),
            "Expected valid config, got error {result:?}",
        );
    }

    #[test]
    fn test_validate_valid_config_wb() {
        let config = Config {
            city: Some("TestCity".to_string()),
            providers: vec![Provider::WeatherBit],
            api_keys: ApiKeys {
                weather_bit: "test_key".to_string(),
                ..ApiKeys::default()
            },
            ..Config::default()
        };
        let result = config.validate();
        assert!(
            result.is_ok(),
            "Expected valid config, got error {result:?}",
        );
    }

    #[test]
    fn test_validate_valid_config_with_all_providers() {
        let config = Config {
            city: Some("TestCity".to_string()),
            providers: vec![
                Provider::OpenMeteo,
                Provider::OpenWeatherMap,
                Provider::WorldWeatherOnline,
                Provider::WeatherApi,
            ],
            api_keys: ApiKeys {
                open_weather_map: "owm_key".to_string(),
                world_weather_online: "wwo_key".to_string(),
                weather_api: "wa_key".to_string(),
                ..ApiKeys::default()
            },
            ..Config::default()
        };
        let result = config.validate();
        assert!(
            result.is_ok(),
            "Expected valid config, got error {result:?}",
        );
    }

    #[test]
    fn test_config_file_header() {
        let default_config = Config::default();
        let config_file_path = std::env::temp_dir().join("test_config_file_header.toml");
        default_config.write_to_file(&config_file_path).unwrap();
        let content = fs::read_to_string(&config_file_path).unwrap();
        assert!(
            content.starts_with(CONFIG_FILE_HEADER),
            "Expected config file to start with header",
        );

        fs::remove_file(config_file_path).unwrap();
    }

    // This test should be in legacy.rs, but uses too much of Config's private API to be there
    #[test]
    fn test_legacy_config_file_migration() {
        let legacy_config = LegacyConfig {
            api_key: Some("legacy_key".to_string()),
            provider: Some(Provider::OpenWeatherMap),
            ..Default::default()
        };
        let config_file_path = std::env::temp_dir().join("test_legacy_config_file_migration.toml");
        fs::write(
            &config_file_path,
            toml::to_string_pretty(&legacy_config).unwrap(),
        )
        .unwrap();

        // Check that loading the config migrates it correctly
        let config = Config::load_from_file(&config_file_path).unwrap().unwrap();
        assert_eq!(config.api_keys.open_weather_map, "legacy_key");
        assert_eq!(
            config.providers,
            vec![Provider::OpenWeatherMap, Provider::default()]
        );

        // Check that the config file has been updated with the new format and header
        let content = fs::read_to_string(&config_file_path).unwrap();
        assert!(content.starts_with(CONFIG_FILE_HEADER));
        let parsed_config: Config = toml::from_str(&content).unwrap();
        assert_eq!(parsed_config.api_keys.open_weather_map, "legacy_key");
        assert_eq!(
            parsed_config.providers,
            vec![Provider::OpenWeatherMap, Provider::default()]
        );

        fs::remove_file(config_file_path).unwrap();
    }

    #[test]
    fn test_no_footer_cli_overrides_true() {
        let mut config = Config {
            live_mode_footer: true,
            ..Default::default()
        };
        let cli = Cli {
            no_footer: true,
            ..base_cli()
        };
        config.merge_cli(cli).unwrap();
        assert!(!config.live_mode_footer);
    }

    #[test]
    fn test_no_footer_absent_preserves_false() {
        let mut config = Config {
            live_mode_footer: false,
            ..Default::default()
        };
        let cli = Cli {
            no_footer: false,
            ..base_cli()
        };
        config.merge_cli(cli).unwrap();
        assert!(!config.live_mode_footer);
    }

    #[test]
    fn test_live_mode_footer_default_when_missing() {
        let toml = r#"
providers = ["open_meteo"]
city = "Test City"
[api_keys]
"#;
        let (config, migrated) = Config::parse_config(toml).unwrap();
        assert!(!migrated, "expected modern parse path");
        assert!(config.live_mode_footer());
    }

    #[test]
    fn test_live_mode_footer_explicit_false() {
        let toml = r#"
providers = ["open_meteo"]
city = "Test City"
live_mode_footer = false
[api_keys]
"#;
        let (config, migrated) = Config::parse_config(toml).unwrap();
        assert!(!migrated, "expected modern parse path");
        assert!(!config.live_mode_footer());
    }

    #[test]
    fn test_load_incorrect_config_file() {
        let config_file_path = std::env::temp_dir().join("test_load_incorrect_config_file.toml");
        fs::write(&config_file_path, "this is not valid toml").unwrap();

        let result = Config::load_from_file(&config_file_path);
        assert!(matches!(result, Err(RustormyError::ConfigParseError(_))));
    }

    #[test]
    fn test_load_nonexistent_config_file() {
        let config_file_path = std::env::temp_dir().join("nonexistent_config_file.toml");
        if config_file_path.exists() {
            fs::remove_file(&config_file_path).unwrap();
        }

        let result = Config::load_from_file(&config_file_path).unwrap();
        assert!(result.is_some(), "Expected default config to be created");
        assert!(
            config_file_path.exists(),
            "Expected config file to be created"
        );

        fs::remove_file(config_file_path).unwrap();
    }

    #[test]
    fn test_load_applies_cli_over_file() {
        let config_file_path = std::env::temp_dir().join("test_load_applies_cli_over_file.toml");
        let file_config = Config {
            city: Some("File City".to_string()),
            connect_timeout: 42,
            ..Default::default()
        };
        file_config.write_to_file(&config_file_path).unwrap();

        let cli = Cli {
            city: Some("Cli City".to_string()),
            ..base_cli()
        };
        let config = Config::load(&config_file_path, cli).unwrap();
        assert_eq!(config.city(), Some("Cli City"));
        assert_eq!(config.connect_timeout(), 42);

        fs::remove_file(config_file_path).unwrap();
    }

    #[test]
    fn test_load_from_almost_empty_legacy_config_file() {
        let config_file_path =
            std::env::temp_dir().join("test_load_from_almost_empty_legacy_config_file.toml");
        fs::write(
            &config_file_path,
            r#"
                city = "Test City"
                provider = "owm"
                api_key = "legacy_key"
            "#,
        )
        .unwrap();

        let result = Config::load_from_file(&config_file_path).unwrap();
        assert!(result.is_some(), "Expected default config to be created");
        let config = result.unwrap();
        assert_eq!(config.city(), Some("Test City"));
        assert_eq!(config.api_keys().open_weather_map, "legacy_key");
        assert_eq!(config.providers, vec![Provider::OpenWeatherMap]);

        let content = fs::read_to_string(&config_file_path).unwrap();
        assert!(content.starts_with(CONFIG_FILE_HEADER));

        fs::remove_file(config_file_path).unwrap();
    }

    #[test]
    fn test_merge_cli_overrides() {
        let mut config = Config {
            city: Some("File City".to_string()),
            lat: Some(10.0),
            lon: Some(20.0),
            providers: vec![Provider::OpenMeteo],
            live_mode: false,
            live_mode_interval: 300,
            live_mode_footer: true,
            use_geocoding_cache: true,
            verbose: 1,
            format: FormatterConfig {
                output_format: OutputFormat::Text,
                text_mode: TextMode::Full,
                use_colors: false,
                show_city_name: false,
                align_right: false,
                wind_in_degrees: false,
                units: Units::Metric,
                language: Language::English,
                color_theme: ColorTheme::default(),
            },
            ..Default::default()
        };

        let cli = Cli {
            city: Some("CLI City".to_string()),
            lat: Some(30.0),
            lon: Some(40.0),
            provider: Some(Provider::OpenWeatherMap),
            units: Some(Units::Imperial),
            output_format: Some(OutputFormat::Json),
            language: Some(Language::Spanish),
            show_city_name: true,
            use_colors: true,
            use_degrees_for_wind: true,
            compact_mode: true,
            one_line_mode: false,
            text_mode: None,
            align_right: true,
            no_footer: false,
            live_mode: true,
            live_mode_interval: Some(600),
            no_cache: true,
            verbose: 3,
            clear_cache: false,
        };
        config.merge_cli(cli).unwrap();
        assert_eq!(config.city(), Some("CLI City"));
        assert_eq!(config.coordinates(), Some((30.0, 40.0)));
        assert_eq!(config.providers, vec![Provider::OpenWeatherMap]);
        assert_eq!(config.format.units, Units::Imperial);
        assert_eq!(config.format.output_format, OutputFormat::Json);
        assert_eq!(config.format.language, Language::Spanish);
        assert!(config.format.show_city_name);
        assert!(config.format.use_colors);
        assert!(config.format.wind_in_degrees);
        assert_eq!(config.format.text_mode, TextMode::Compact);
        assert!(config.live_mode);
        assert_eq!(config.live_mode_interval, 600);
        assert!(config.format.align_right);
        assert!(!config.use_geocoding_cache);
        assert_eq!(config.verbose, 3);
    }

    fn base_cli() -> Cli {
        Cli {
            city: Some("TestCity".to_string()),
            lat: None,
            lon: None,
            provider: None,
            units: None,
            output_format: None,
            language: None,
            show_city_name: false,
            use_colors: false,
            use_degrees_for_wind: false,
            compact_mode: false,
            one_line_mode: false,
            text_mode: None,
            align_right: false,
            no_footer: false,
            live_mode: false,
            live_mode_interval: None,
            no_cache: false,
            verbose: 0,
            clear_cache: false,
        }
    }

    #[test]
    fn test_text_mode_compact_only() {
        let mut config = Config::default();
        config
            .merge_cli(Cli {
                compact_mode: true,
                ..base_cli()
            })
            .unwrap();
        assert_eq!(config.format.text_mode, TextMode::Compact);
    }

    #[test]
    fn test_text_mode_one_line_only() {
        let mut config = Config::default();
        config
            .merge_cli(Cli {
                one_line_mode: true,
                ..base_cli()
            })
            .unwrap();
        assert_eq!(config.format.text_mode, TextMode::OneLine);
    }

    #[test]
    fn test_text_mode_flag_only() {
        let mut config = Config::default();
        config
            .merge_cli(Cli {
                text_mode: Some(TextMode::Full),
                ..base_cli()
            })
            .unwrap();
        assert_eq!(config.format.text_mode, TextMode::Full);
    }

    #[test]
    fn test_text_mode_compact_and_one_line_conflict() {
        let mut config = Config::default();
        let result = config.merge_cli(Cli {
            compact_mode: true,
            one_line_mode: true,
            ..base_cli()
        });
        assert!(
            matches!(result, Err(RustormyError::InvalidConfiguration(_))),
            "Expected conflict error, got {result:?}",
        );
    }

    #[test]
    fn test_text_mode_compact_and_flag_conflict() {
        let mut config = Config::default();
        let result = config.merge_cli(Cli {
            compact_mode: true,
            text_mode: Some(TextMode::OneLine),
            ..base_cli()
        });
        assert!(
            matches!(result, Err(RustormyError::InvalidConfiguration(_))),
            "Expected conflict error, got {result:?}",
        );
    }

    #[test]
    fn test_text_mode_one_line_and_flag_conflict() {
        let mut config = Config::default();
        let result = config.merge_cli(Cli {
            one_line_mode: true,
            text_mode: Some(TextMode::Compact),
            ..base_cli()
        });
        assert!(
            matches!(result, Err(RustormyError::InvalidConfiguration(_))),
            "Expected conflict error, got {result:?}",
        );
    }

    #[test]
    fn test_text_mode_none_unchanged() {
        let mut config = Config::default();
        config.merge_cli(base_cli()).unwrap();
        assert_eq!(config.format.text_mode, TextMode::default());
    }

    fn saved(city: Option<&str>, coordinates: Option<(f64, f64)>) -> Config {
        Config {
            city: city.map(String::from),
            lat: coordinates.map(|c| c.0),
            lon: coordinates.map(|c| c.1),
            ..Default::default()
        }
    }

    fn with_args(config: Config, args: &[&str]) -> Result<Config, RustormyError> {
        use clap::Parser;
        config.with_cli(Cli::parse_from(["rustormy"].iter().chain(args)))
    }

    #[test]
    fn cli_city_replaces_saved_location() {
        let config =
            with_args(saved(Some("Paris"), Some((48.85, 2.35))), &["-c", "London"]).unwrap();
        assert_eq!(config.city(), Some("London"));
        assert_eq!(config.coordinates(), None);
    }

    #[test]
    fn cli_coordinates_replace_saved_city() {
        let config = with_args(saved(Some("Paris"), None), &["--lat=51.5", "--lon=-0.12"]).unwrap();
        assert_eq!(config.city(), None);
        assert_eq!(config.coordinates(), Some((51.5, -0.12)));
    }

    #[test]
    fn cli_without_location_keeps_saved_location() {
        let config = with_args(saved(Some("Paris"), Some((48.85, 2.35))), &[]).unwrap();
        assert_eq!(config.city(), Some("Paris"));
        assert_eq!(config.coordinates(), Some((48.85, 2.35)));
    }

    #[test]
    fn single_coordinate_fails_validation() {
        for args in [["--lat=51.5"], ["--lon=-0.12"]] {
            let result = with_args(saved(Some("Paris"), None), &args);
            assert!(
                matches!(result, Err(RustormyError::InvalidConfiguration(_))),
                "{args:?}: {result:?}"
            );
        }
        let mut config = saved(Some("Paris"), None);
        config.lat = Some(51.5);
        assert!(matches!(
            config.validate(),
            Err(RustormyError::InvalidConfiguration(_))
        ));
    }

    #[test]
    fn location_query_prefers_coordinates_over_city_label() {
        let config = saved(Some("Home"), Some((51.5, -0.12)));
        assert_eq!(config.location_query(), "51.5,-0.12");
        assert_eq!(config.location_name(), "Home");
        assert_eq!(saved(Some("Paris"), None).location_query(), "Paris");
    }
}
