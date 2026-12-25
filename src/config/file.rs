use crate::config::legacy::LegacyConfig;
use crate::config::{ApiKeys, Cli, Endpoints};
use crate::errors::RustormyError;
use crate::location::PlaceQuery;
use crate::models::{ColorTheme, Language, OutputFormat, Provider, TextMode, Units};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};

const CONFIG_FILE_HEADER: &str = "# Rustormy Configuration File
# This file is in TOML format. See https://toml.io/ for details
#
# Check the documentation for configuration options: https://github.com/Tairesh/rustormy/tree/main?tab=readme-ov-file#configuration
";

/// One year, in seconds
const MAX_LIVE_MODE_INTERVAL: u64 = 31_536_000;

#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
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
    #[serde(default = "default_providers")]
    providers: Vec<Provider>,

    /// API keys for various providers
    #[serde(default)]
    api_keys: ApiKeys,

    /// City name (required if lat/lon not provided)
    #[serde(default)]
    city: Option<String>,

    /// State or region of the city, such as `California` or `CA`
    #[serde(default)]
    state: Option<String>,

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

fn default_providers() -> Vec<Provider> {
    vec![Provider::default()]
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
            providers: default_providers(),
            api_keys: ApiKeys::default(),
            city: None,
            state: None,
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
    /// Load the config file (created with defaults if missing), without validation
    pub fn load(config_path: &Path) -> Result<Self, RustormyError> {
        Ok(Self::load_from_file(config_path)?.unwrap_or_default())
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
            // The settings are already in memory, so a file that cannot be replaced is not fatal.
            // The logger is not initialized yet: its level comes from this config
            if let Err(error) = config.replace_legacy_file(config_path, &content) {
                eprintln!(
                    "Warning: could not convert the old config file {}: {error}",
                    config_path.display()
                );
            }
        }
        Ok(Some(config))
    }

    /// Both formats reject unknown options, so a file that only parses as legacy is a genuine legacy config
    fn parse_config(content: &str) -> Result<(Self, bool), RustormyError> {
        match toml::from_str::<Self>(content) {
            Ok(config) => Ok((config, false)),
            Err(modern_err) => toml::from_str::<LegacyConfig>(content)
                .map(|legacy| (Config::from(legacy), true))
                .map_err(|legacy_err| Self::explain_parse_error(content, modern_err, legacy_err)),
        }
    }

    /// Pick the error that helps the user when a file is valid in neither format
    fn explain_parse_error(
        content: &str,
        modern_err: toml::de::Error,
        legacy_err: toml::de::Error,
    ) -> RustormyError {
        let Ok(mut table) = toml::from_str::<toml::Table>(content) else {
            return modern_err.into();
        };
        let format = table.remove("format");
        let api_keys = table.remove("api_keys");
        if format.is_none() && api_keys.is_none() {
            // A legacy parser that stops elsewhere got past the old options, so its error is the real one
            return if legacy_err.span() == modern_err.span() {
                modern_err.into()
            } else {
                legacy_err.into()
            };
        }
        if table.clone().try_into::<Self>().is_err() && table.try_into::<LegacyConfig>().is_ok() {
            return RustormyError::InvalidConfiguration(
                "the config file mixes options from v0.3.4 or older with the `[format]` or `[api_keys]` section. \
                 Move display options such as `units` to `[format]`, keys such as `api_key_owm` to `[api_keys]`, \
                 and `provider` to the `providers` list",
            );
        }
        modern_err.into()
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

        fs::write(config_path, self.to_file_content()?)?;

        Ok(())
    }

    fn to_file_content(&self) -> Result<String, RustormyError> {
        Ok(format!(
            "{CONFIG_FILE_HEADER}\n{}",
            toml::to_string_pretty(self)?
        ))
    }

    /// Atomically replace a legacy config file, keeping the original as `config.toml.bak`.
    /// On any error the original file stays as it was.
    fn replace_legacy_file(&self, config_path: &Path, original: &str) -> io::Result<()> {
        let content = self.to_file_content().map_err(io::Error::other)?;
        toml::from_str::<Self>(&content).map_err(io::Error::other)?;

        // Renaming over a symlink would replace the link, not the file it points to
        let path = fs::canonicalize(config_path)?;
        let backup = path.with_extension("toml.bak");
        match fs::read(&backup) {
            // Left by an interrupted migration or by another instance migrating right now
            Ok(existing) if existing == original.as_bytes() => {}
            Ok(_) => {
                return Err(io::Error::new(
                    ErrorKind::AlreadyExists,
                    format!("rename or remove the existing backup {}", backup.display()),
                ));
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {
                write_atomically(&backup, original, &path)?;
            }
            Err(error) => return Err(error),
        }
        write_atomically(&path, &content, &path)
    }

    fn merge_cli(&mut self, cli: Cli) -> Result<(), RustormyError> {
        // Location is one value: any location argument replaces the saved city, state and
        // coordinates; `--state` alone narrows the saved city.
        if cli.city.is_some() || cli.lat.is_some() || cli.lon.is_some() {
            (self.city, self.state, self.lat, self.lon) = (cli.city, cli.state, cli.lat, cli.lon);
        } else if cli.state.is_some() {
            self.state = cli.state;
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
        self.live_mode = (self.live_mode || cli.live_mode) && !cli.no_live;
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
        if self.live_mode && self.format.output_format == OutputFormat::Json {
            return Err(RustormyError::InvalidConfiguration(
                "JSON output is not available in live mode: add --no-live, or use -o text",
            ));
        }

        if self.lat.is_some() != self.lon.is_some() {
            return Err(RustormyError::InvalidConfiguration(
                "Both lat and lon must be provided",
            ));
        }

        // Providers query the coordinates when set, so a state would be silently ignored
        let city_is_blank = self
            .city
            .as_deref()
            .is_none_or(|city| city.trim().is_empty());
        if self.state().is_some() && (city_is_blank || self.coordinates().is_some()) {
            return Err(RustormyError::InvalidConfiguration(
                "state needs a city and cannot be used with lat/lon",
            ));
        }

        // Check if either city or coordinates are provided
        if city_is_blank && self.coordinates().is_none() {
            return Err(RustormyError::NoLocationProvided);
        }

        // A huge interval would overflow `Instant` in live mode
        if self.live_mode_interval > MAX_LIVE_MODE_INTERVAL {
            return Err(RustormyError::InvalidConfiguration(
                "live_mode_interval (--interval) must be at most 31536000 seconds (one year)",
            ));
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

        // Providers without an API key are skipped at fetch time, but at least one must be usable
        let missing_keys: Vec<_> = self
            .providers
            .iter()
            .filter_map(|&p| self.api_keys.validate(p).err().map(|error| (p, error)))
            .collect();
        if missing_keys.len() == self.providers.len() {
            return Err(RustormyError::AllProvidersFailed(missing_keys));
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

    pub fn state(&self) -> Option<&str> {
        self.state
            .as_deref()
            .map(str::trim)
            .filter(|state| !state.is_empty())
    }

    /// The city with its `state`, or `None` without a city.
    pub fn place_query(&self) -> Option<PlaceQuery<'_>> {
        Some(PlaceQuery::parse(self.city()?, self.state()))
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
        match (self.coordinates(), self.place_query()) {
            (Some((lat, lon)), _) => format!("{lat},{lon}"),
            (None, Some(place)) => place.free_text(),
            (None, None) => self.location_name(),
        }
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

/// Write `path` through a temporary file with the permissions and owner of `like`: config files hold API keys
fn write_atomically(path: &Path, content: &str, like: &Path) -> io::Result<()> {
    let mut temp = path.as_os_str().to_owned();
    temp.push(format!(".{}.tmp", std::process::id()));
    let temp = PathBuf::from(temp);
    let result = (|| {
        fs::copy(like, &temp)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::{MetadataExt, chown};
            // Matters when root migrates a user's file. Others may not change the owner, which is fine
            let owner = fs::metadata(like)?;
            let _ = chown(&temp, Some(owner.uid()), Some(owner.gid()));
        }
        let mut file = File::create(&temp)?;
        file.write_all(content.as_bytes())?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

impl From<LegacyConfig> for Config {
    fn from(value: LegacyConfig) -> Self {
        let mut providers = value.providers;
        if let Some(provider) = value.provider
            && !providers.contains(&provider)
        {
            providers.insert(0, provider);
        }
        if providers.is_empty() {
            providers = default_providers();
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
        let api_keys = ApiKeys {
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
        };
        let format = FormatterConfig {
            text_mode,
            units: value.units,
            output_format: value.output_format,
            language: value.language,
            show_city_name: value.show_city_name,
            use_colors: value.use_colors,
            wind_in_degrees: value.wind_in_degrees,
            align_right: value.align_right,
            color_theme: ColorTheme::default(),
        };

        Self {
            providers,
            api_keys,
            city: value.city,
            state: None,
            lat: value.lat,
            lon: value.lon,
            format,
            live_mode: value.live_mode,
            live_mode_interval: value.live_mode_interval,
            live_mode_footer: value.live_mode_footer,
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
    use clap::Parser;
    use test_case::test_case;

    #[test]
    fn traditional_chinese_is_accepted_in_every_spelling() {
        use clap::ValueEnum;
        for code in ["zh-tw", "zh_tw", "zh-TW"] {
            let format: FormatterConfig =
                toml::from_str(&format!("language = \"{code}\"")).unwrap();
            assert_eq!(format.language, Language::TraditionalChinese);
            assert_eq!(
                Language::from_str(code, false),
                Ok(Language::TraditionalChinese)
            );
        }
    }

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

    #[test_case(""; "empty")]
    #[test_case(" \t "; "whitespace")]
    fn blank_city_is_no_location(city: &str) {
        let mut config = Config {
            city: Some(city.to_string()),
            ..Default::default()
        };
        let result = config.validate();
        assert!(
            matches!(result, Err(RustormyError::NoLocationProvided)),
            "Expected NoLocationProvided error got {result:?}",
        );

        config.lat = Some(51.5074);
        config.lon = Some(-0.1278);
        config.validate().unwrap();
    }

    #[test_case("", &["--live", "-o", "json"], false; "both from cli")]
    #[test_case("live_mode = true\n[format]\noutput_format = \"json\"", &[], false; "both from file")]
    #[test_case("live_mode = true", &["-o", "json"], false; "live from file")]
    #[test_case("[format]\noutput_format = \"json\"", &["--live"], false; "json from file")]
    #[test_case("live_mode = true", &["-o", "json", "--no-live"], true; "live from file turned off")]
    #[test_case("[format]\noutput_format = \"json\"", &["--live", "-o", "text"], true; "json from file overridden")]
    #[test_case("live_mode = true", &[], true; "live text")]
    #[test_case("", &["-o", "json"], true; "one-shot json")]
    fn json_and_live_mode_are_exclusive(file: &str, args: &[&str], valid: bool) {
        let (config, migrated) = Config::parse_config(file).unwrap();
        assert!(!migrated);
        let cli = Cli::parse_from(["rustormy", "-c", "London"].iter().chain(args));
        match config.with_cli(cli) {
            Ok(config) => {
                assert!(valid);
                let json = config.format().output_format == OutputFormat::Json;
                assert!(!(json && config.live_mode()));
            }
            Err(error) => {
                assert!(!valid, "{error}");
                assert!(error.to_string().contains("--no-live"), "{error}");
            }
        }
    }

    #[test]
    fn no_live_conflicts_with_live() {
        let error = Cli::try_parse_from(["rustormy", "--live", "--no-live"]).unwrap_err();
        assert_eq!(error.kind(), clap::error::ErrorKind::ArgumentConflict);
    }

    #[test]
    fn live_mode_interval_is_limited_to_a_year() {
        let mut config = Config {
            city: Some("TestCity".to_string()),
            live_mode_interval: 31_536_000,
            ..Default::default()
        };
        config.validate().unwrap();

        for interval in [31_536_001, u64::MAX] {
            config.live_mode_interval = interval;
            let error = config.validate().unwrap_err().to_string();
            assert!(error.contains("31536000"), "{error}");
        }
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
    fn missing_api_keys_fail_validation_only_without_a_usable_provider() {
        let keyed = [
            Provider::OpenWeatherMap,
            Provider::WorldWeatherOnline,
            Provider::WeatherApi,
            Provider::WeatherBit,
            Provider::TomorrowIo,
        ];
        let mut config = Config {
            providers: keyed.to_vec(),
            city: Some("TestCity".to_string()),
            ..Default::default()
        };
        assert_eq!(
            config.validate().unwrap_err().to_string(),
            "All weather providers failed:\
             \n  OpenWeatherMap: Missing API key\
             \n  WorldWeatherOnline: Missing API key\
             \n  WeatherApi: Missing API key\
             \n  WeatherBit: Missing API key\
             \n  TomorrowIo: Missing API key"
        );

        config.providers.push(Provider::OpenMeteo);
        config.validate().unwrap();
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
        let dir = config_dir("test_legacy_config_file_migration");
        let config_file_path = dir.join("config.toml");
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

        fs::remove_dir_all(dir).unwrap();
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
        let config = Config::load(&config_file_path)
            .unwrap()
            .with_cli(cli)
            .unwrap();
        assert_eq!(config.city(), Some("Cli City"));
        assert_eq!(config.connect_timeout(), 42);

        fs::remove_file(config_file_path).unwrap();
    }

    #[test]
    fn test_load_from_almost_empty_legacy_config_file() {
        let dir = config_dir("test_load_from_almost_empty_legacy_config_file");
        let config_file_path = dir.join("config.toml");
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

        fs::remove_dir_all(dir).unwrap();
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
            state: None,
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
            no_live: false,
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
            state: None,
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
            no_live: false,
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

    /// Empty temp directory for a test that checks which files appear next to the config
    fn config_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("rustormy_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn file_names(dir: &Path) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    const LEGACY_CONFIG: &str =
        "city = \"Paris\"\nprovider = \"owm\"\napi_key = \"secret\"\nunits = \"imperial\"\n";

    #[test]
    fn unknown_option_fails_and_leaves_the_file_untouched() {
        let dir = config_dir("unknown_option");
        let path = dir.join("config.toml");
        for content in [
            "# comment\ncity = \"Paris\"\nmisspelled = true\n\n[api_keys]\n",
            "city = \"Paris\"\n[format]\nmisspelled = true\n[api_keys]\n",
            "[format.color_theme]\nlabel = \"Red\"\nlocation = \"Red\"\ntemperature = \"Red\"\nwind = \"Red\"\n\
             precipitation = \"Red\"\npressure = \"Red\"\nhumidity = \"Red\"\nmisspelled = \"Red\"\n",
            "city = \"Paris\"\n[api_keys]\nmisspelled = \"key\"\n",
            // Legacy: the typo is named, not the old options around it
            "api_key = \"secret\"\nmisspelled = true\nprovider = \"owm\"\n",
            "provider = \"owm\"\nunits = \"metric\"\nmisspelled = true\n",
        ] {
            fs::write(&path, content).unwrap();
            let error = Config::load_from_file(&path).expect_err(content);
            assert!(
                matches!(error, RustormyError::ConfigParseError(_)),
                "{content}: {error}"
            );
            assert!(
                error.to_string().contains("unknown field `misspelled`"),
                "{content}: {error}"
            );
            assert_eq!(fs::read_to_string(&path).unwrap(), content);
            assert_eq!(file_names(&dir), ["config.toml"], "{content}");
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn missing_providers_default_to_open_meteo() {
        let dir = config_dir("default_provider");
        let path = dir.join("config.toml");
        // Modern and legacy
        for content in [
            "city = \"Paris\"\n",
            "city = \"Paris\"\nunits = \"metric\"\n",
        ] {
            fs::write(&path, content).unwrap();
            let config = Config::load_from_file(&path).unwrap().unwrap();
            assert_eq!(config.providers, [Provider::OpenMeteo], "{content}");
            config.validate().unwrap();
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn config_without_api_keys_is_not_rewritten() {
        let dir = config_dir("without_api_keys");
        let path = dir.join("config.toml");
        let content = "city = \"Paris\"\n";
        fs::write(&path, content).unwrap();
        let config = Config::load_from_file(&path).unwrap().unwrap();
        assert_eq!(config.city(), Some("Paris"));
        assert_eq!(fs::read_to_string(&path).unwrap(), content);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn migration_keeps_settings_and_a_backup() {
        let dir = config_dir("migration_backup");
        let path = dir.join("config.toml");
        fs::write(&path, LEGACY_CONFIG).unwrap();
        Config::load_from_file(&path).unwrap();

        let migrated: Config = toml::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(migrated.city(), Some("Paris"));
        assert_eq!(migrated.providers, [Provider::OpenWeatherMap]);
        assert_eq!(migrated.api_keys.open_weather_map, "secret");
        assert_eq!(migrated.units(), Units::Imperial);
        assert_eq!(file_names(&dir), ["config.toml", "config.toml.bak"]);
        assert_eq!(
            fs::read_to_string(dir.join("config.toml.bak")).unwrap(),
            LEGACY_CONFIG
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn existing_backup_prevents_migration_but_not_startup() {
        let dir = config_dir("existing_backup");
        let path = dir.join("config.toml");
        let backup = dir.join("config.toml.bak");
        fs::write(&path, LEGACY_CONFIG).unwrap();
        fs::write(&backup, "older backup").unwrap();
        let config = Config::load_from_file(&path).unwrap().unwrap();
        assert_eq!(config.units(), Units::Imperial);
        assert_eq!(fs::read_to_string(&path).unwrap(), LEGACY_CONFIG);
        assert_eq!(fs::read_to_string(&backup).unwrap(), "older backup");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn old_options_next_to_modern_sections_are_explained() {
        let dir = config_dir("mixed");
        let path = dir.join("config.toml");
        let content = "units = \"imperial\"\n[api_keys]\nopen_uv = \"secret\"\n";
        fs::write(&path, content).unwrap();
        let error = Config::load_from_file(&path).unwrap_err();
        assert!(error.to_string().contains("`[format]`"), "{error}");
        assert_eq!(fs::read_to_string(&path).unwrap(), content);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn migration_reads_documented_verbosity_and_footer_options() {
        let dir = config_dir("verbosity");
        let path = dir.join("config.toml");
        fs::write(
            &path,
            "units = \"metric\"\nverbosity = 2\nlive_mode_footer = false\n",
        )
        .unwrap();
        let config = Config::load_from_file(&path).unwrap().unwrap();
        assert_eq!(config.verbose(), 2);
        assert!(!config.live_mode_footer());
        fs::remove_dir_all(dir).unwrap();
    }

    /// Left by a migration that was interrupted, or by another instance migrating at the same time
    #[test]
    fn migration_reuses_an_identical_backup() {
        let dir = config_dir("identical_backup");
        let path = dir.join("config.toml");
        fs::write(&path, LEGACY_CONFIG).unwrap();
        fs::write(dir.join("config.toml.bak"), LEGACY_CONFIG).unwrap();
        Config::load_from_file(&path).unwrap();
        assert!(toml::from_str::<Config>(&fs::read_to_string(&path).unwrap()).is_ok());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn failed_migration_keeps_settings_and_is_retried() {
        let dir = config_dir("failed_migration");
        let path = dir.join("config.toml");
        fs::write(&path, LEGACY_CONFIG).unwrap();
        // A directory in place of the temporary file makes writing it fail
        let blocker = dir.join(format!("config.toml.{}.tmp", std::process::id()));
        fs::create_dir(&blocker).unwrap();
        let config = Config::load_from_file(&path).unwrap().unwrap();
        assert_eq!(config.units(), Units::Imperial);
        assert_eq!(fs::read_to_string(&path).unwrap(), LEGACY_CONFIG);

        fs::remove_dir(&blocker).unwrap();
        Config::load_from_file(&path).unwrap();
        assert_eq!(file_names(&dir), ["config.toml", "config.toml.bak"]);
        assert_eq!(
            fs::read_to_string(dir.join("config.toml.bak")).unwrap(),
            LEGACY_CONFIG
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn migration_keeps_symlink_and_permissions() {
        use std::os::unix::fs::{PermissionsExt, symlink};

        let dir = config_dir("symlink");
        let target_dir = dir.join("dotfiles");
        fs::create_dir(&target_dir).unwrap();
        let target = target_dir.join("config.toml");
        fs::write(&target, LEGACY_CONFIG).unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o600)).unwrap();
        let link = dir.join("config.toml");
        symlink(&target, &link).unwrap();

        Config::load_from_file(&link).unwrap();
        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        assert_eq!(file_names(&target_dir), ["config.toml", "config.toml.bak"]);
        for name in ["config.toml", "config.toml.bak"] {
            let mode = fs::metadata(target_dir.join(name))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600, "{name}");
        }
        fs::remove_dir_all(dir).unwrap();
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

    #[test_case(&["-c", "Springfield", "--state", "California"]; "long flag")]
    #[test_case(&["-c", "Springfield", "-s", "California"]; "short flag")]
    fn cli_state_is_parsed_and_merged(args: &[&str]) {
        let config = with_args(saved(Some("Paris"), None), args).unwrap();
        assert_eq!(config.city(), Some("Springfield"));
        assert_eq!(config.state(), Some("California"));
    }

    #[test]
    fn cli_state_applies_to_saved_city() {
        let config = with_args(saved(Some("Springfield"), None), &["--state", "IL"]).unwrap();
        assert_eq!(config.city(), Some("Springfield"));
        assert_eq!(config.state(), Some("IL"));
    }

    #[test]
    fn cli_location_clears_saved_state() {
        for args in [&["-c", "London"][..], &["--lat", "51.5", "--lon", "-0.12"]] {
            let mut config = saved(Some("Springfield"), None);
            config.state = Some("California".to_string());
            let config = with_args(config, args).unwrap();
            assert_eq!(config.state(), None, "{args:?}");
        }
    }

    #[test]
    fn blank_state_is_no_state() {
        let mut config = saved(Some("London"), None);
        config.state = Some("  ".to_string());
        assert_eq!(config.state(), None);
        assert!(config.validate().is_ok());
    }

    #[test_case(saved(Some("  "), None); "blank city")]
    #[test_case(saved(Some("Home"), Some((51.5, -0.12))); "coordinates with a label")]
    #[test_case(saved(None, Some((51.5, -0.12))); "coordinates only")]
    fn state_without_a_city_lookup_is_rejected(mut config: Config) {
        config.state = Some("CA".to_string());
        assert!(matches!(
            config.validate(),
            Err(RustormyError::InvalidConfiguration(message)) if message.contains("state")
        ));
    }

    #[test]
    fn cli_state_over_saved_coordinates_is_rejected() {
        assert!(with_args(saved(None, Some((51.5, -0.12))), &["--state", "CA"]).is_err());
    }

    #[test]
    fn config_file_reads_state() {
        let toml = r#"
providers = ["open_meteo"]
city = "Springfield"
state = "Missouri"
[api_keys]
"#;
        let (config, migrated) = Config::parse_config(toml).unwrap();
        assert!(!migrated);
        assert_eq!(config.state(), Some("Missouri"));
    }
}
