use crate::models::Location;
use crate::weather::{LookUpCity, tools};
use crate::{
    config::{Cli, Config},
    errors::RustormyError,
    models::{Provider, Units, Weather, WeatherConditionIcon},
    weather::GetWeather,
};
use clap::Parser;
use reqwest::blocking::Client;

struct TestProvider;

/// Config built from command-line arguments, without a config file.
pub(crate) fn config_for(args: &[&str]) -> Config {
    Config::default()
        .with_cli(Cli::parse_from(["rustormy"].iter().chain(args)))
        .unwrap()
}

pub(crate) fn sample_weather() -> Weather {
    TestProvider::mock_weather(
        &Config::default(),
        Location::new("Test City".to_string(), 51.5074, -0.1278),
    )
}

impl TestProvider {
    pub fn new() -> Self {
        Self
    }

    fn mock_weather(config: &Config, location: Location) -> Weather {
        let temperature = if config.format().units == Units::Metric {
            20.0
        } else {
            68.0
        };
        let humidity = 65;
        Weather {
            temperature,
            feels_like: 19.5,
            humidity,
            dew_point: tools::dew_point(temperature, f64::from(humidity), config.format().units),
            precipitation: 0.0,
            pressure: 1013.0,
            wind_speed: 5.0,
            wind_direction: 180,
            uv_index: None,
            is_day: Some(true),
            description: "Clear sky".to_string(),
            icon: WeatherConditionIcon::Clear,
            location,
        }
    }
}

impl LookUpCity for TestProvider {
    // Any provider: tests never reach the user geocoding cache
    const GEOCODER: Provider = Provider::OpenMeteo;

    fn lookup_city(&self, _client: &Client, config: &Config) -> Result<Location, RustormyError> {
        let city = config.city().ok_or(RustormyError::NoLocationProvided)?;
        if city == "NonexistentCity" {
            return Err(RustormyError::CityNotFound(city.to_string()));
        }
        if city.is_empty() {
            return Err(RustormyError::CityNotFound(city.to_string()));
        }
        Ok(Location {
            name: city.to_string(),
            latitude: 51.5074,
            longitude: -0.1278,
        })
    }
}

impl GetWeather for TestProvider {
    fn get_weather(&self, client: &Client, config: &Config) -> Result<Weather, RustormyError> {
        // Validate input parameters just like real providers
        let location = self.get_location(client, config)?;

        Ok(Self::mock_weather(config, location))
    }
}

#[test]
#[allow(clippy::float_cmp)]
fn test_valid_city_lookup() {
    let client = Client::new();
    let config = Config::default()
        .with_cli(Cli::parse_from(["rustormy", "-c", "Test City"]))
        .unwrap();
    let provider = TestProvider::new();

    let result = provider.get_weather(&client, &config);
    assert!(result.is_ok());

    let weather = result.unwrap();
    assert_eq!(weather.temperature, 20.0);
    assert_eq!(weather.location.name, "Test City".to_string());
}

#[test]
fn test_nonexistent_city() {
    let client = Client::new();
    let config = Config::default()
        .with_cli(Cli::parse_from(["rustormy", "-c", "NonexistentCity"]))
        .unwrap();
    let provider = TestProvider::new();

    let result = provider.get_weather(&client, &config);
    assert!(matches!(
        result,
        Err(RustormyError::CityNotFound(city)) if city == "NonexistentCity"
    ));
}

#[test]
#[allow(clippy::float_cmp)]
fn test_valid_coordinates() {
    let client = Client::new();
    let config = Config::default()
        .with_cli(Cli::parse_from(["rustormy", "-y", "51.5074", "-x=-0.1278"]))
        .unwrap();
    let provider = TestProvider::new();

    let result = provider.get_weather(&client, &config);
    assert!(result.is_ok());

    let weather = result.unwrap();
    assert_eq!(weather.temperature, 20.0);
    assert_eq!(weather.humidity, 65);
}

#[test]
fn test_invalid_coordinates() {
    let config =
        Config::default().with_cli(Cli::parse_from(["rustormy", "-y", "91.0", "-x", "0.0"]));
    assert!(matches!(
        config,
        Err(RustormyError::InvalidCoordinates {
            lat: 91.0,
            lon: 0.0
        })
    ));
}

#[test]
fn test_no_location_provided() {
    let client = Client::new();
    let config = Config::default();
    let provider = TestProvider::new();

    let result = provider.get_weather(&client, &config);
    assert!(
        matches!(result, Err(RustormyError::NoLocationProvided)),
        "No location provided should result in an error, got {result:?}",
    );
}

#[test]
fn test_empty_city() {
    let client = Client::new();
    let config = Config::default()
        .with_cli(Cli::parse_from(["rustormy", "-c", ""]))
        .unwrap();
    let provider = TestProvider::new();

    let result = provider.get_weather(&client, &config);
    assert!(matches!(result, Err(RustormyError::NoLocationProvided)));
}

#[test]
#[allow(clippy::float_cmp)]
fn test_different_units() {
    let client = Client::new();
    let config_metric = Config::default()
        .with_cli(Cli::parse_from(["rustormy", "-c", "Test"]))
        .unwrap();
    let config_imperial = Config::default()
        .with_cli(Cli::parse_from([
            "rustormy", "-c", "London", "-u", "imperial",
        ]))
        .unwrap();
    let provider = TestProvider::new();

    let weather_metric = provider.get_weather(&client, &config_metric).unwrap();
    let weather_imperial = provider.get_weather(&client, &config_imperial).unwrap();

    assert_eq!(weather_metric.temperature, 20.0);
    assert_eq!(weather_imperial.temperature, 68.0);
}
