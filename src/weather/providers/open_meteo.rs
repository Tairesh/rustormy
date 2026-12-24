use crate::config::Config;
use crate::display::translations::ll;
use crate::errors::RustormyError;
use crate::location::PlaceQuery;
use crate::models::{Language, Location, Provider, Units, Weather, WeatherConditionIcon};
use crate::weather::{GetWeather, LookUpCity, http, tools};
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use std::num::NonZeroU32;

#[derive(Debug, Default)]
pub struct OpenMeteo {}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum ApiResponse<T> {
    // First: untagged picks the first match, and `T` may accept an error payload too.
    Err {
        #[serde(rename = "error")]
        _error: bool,
        reason: Option<String>,
    },
    Ok(T),
}

impl<T> ApiResponse<T> {
    fn into_result(self) -> Result<T, RustormyError> {
        match self {
            Self::Ok(data) => Ok(data),
            Self::Err { reason, .. } => Err(RustormyError::ApiReturnedError(
                reason.unwrap_or_else(|| "Unknown error".to_string()),
            )),
        }
    }
}

#[derive(Debug, Deserialize)]
struct OpenMeteoResponse {
    current: CurrentWeather,
}

impl OpenMeteoResponse {
    pub fn into_weather(self, config: &Config, location: &Location) -> Weather {
        Weather {
            temperature: self.current.temperature,
            feels_like: self.current.apparent_temperature,
            humidity: self.current.humidity,
            dew_point: self.dew_point(config.units()),
            precipitation: self.precipitation(),
            pressure: self.pressure(config.units()),
            wind_speed: self.current.wind_speed,
            wind_direction: self.current.wind_direction,
            uv_index: None,
            is_day: Some(self.current.is_day == 1),
            description: self.description(config.language()).to_string(),
            icon: self.icon(),
            location: location.clone(),
        }
    }

    fn description(&self, lang: Language) -> &'static str {
        ll(
            lang,
            match self.current.weather_code {
                0 => "Clear",
                1 => "Mostly clear",
                2 => "Partly cloudy",
                3 => "Overcast",
                45 => "Fog",
                48 => "Depositing rime fog",
                51 => "Light drizzle",
                53 => "Moderate drizzle",
                55 => "Dense drizzle",
                56 => "Light freezing drizzle",
                57 => "Dense freezing drizzle",
                61 => "Light rain",
                63 => "Moderate rain",
                65 => "Heavy rain",
                66 => "Light freezing rain",
                67 => "Heavy freezing rain",
                71 => "Slight snow fall",
                73 => "Moderate snow fall",
                75 => "Heavy snow fall",
                77 => "Snow grains",
                80 => "Slight rain showers",
                81 => "Moderate rain showers",
                82 => "Violent rain showers",
                85 => "Slight snow showers",
                86 => "Heavy snow showers",
                95 => "Thunderstorm",
                96 => "Thunderstorm with slight hail",
                99 => "Thunderstorm with heavy hail",
                _ => "Unknown",
            },
        )
    }

    fn icon(&self) -> WeatherConditionIcon {
        match self.current.weather_code {
            0 => WeatherConditionIcon::Clear,
            1..=2 => WeatherConditionIcon::PartlyCloudy,
            3 => WeatherConditionIcon::Cloudy,
            45 | 48 => WeatherConditionIcon::Fog,
            51..=57 | 80 => WeatherConditionIcon::LightShowers,
            61..=67 | 81 | 82 => WeatherConditionIcon::HeavyShowers,
            71..=73 => WeatherConditionIcon::LightSnow,
            75 | 77 | 85 | 86 => WeatherConditionIcon::HeavySnow,
            95 | 96 | 99 => WeatherConditionIcon::Thunderstorm,
            _ => WeatherConditionIcon::Unknown,
        }
    }

    fn dew_point(&self, units: Units) -> f64 {
        let t = self.current.temperature;
        let h = self.current.humidity.into();

        tools::dew_point(t, h, units)
    }

    /// Per hour. The API reports the sum over the preceding `interval` seconds, in the requested unit.
    fn precipitation(&self) -> f64 {
        let hourly = self.current.precipitation * 3600.0 / f64::from(self.current.interval.get());
        (hourly * 100.0).round() / 100.0
    }

    fn pressure(&self, units: Units) -> f64 {
        match units {
            Units::Metric => self.current.pressure.round(),
            Units::Imperial => tools::hpa_to_inhg(self.current.pressure),
        }
    }
}

#[derive(Debug, Deserialize)]
struct CurrentWeather {
    interval: NonZeroU32,
    #[serde(rename = "temperature_2m")]
    temperature: f64,
    apparent_temperature: f64,
    #[serde(rename = "relative_humidity_2m")]
    humidity: u8,
    precipitation: f64,
    #[serde(rename = "surface_pressure")]
    pressure: f64,
    #[serde(rename = "wind_speed_10m")]
    wind_speed: f64,
    #[serde(rename = "wind_direction_10m")]
    wind_direction: u16,
    weather_code: u8,
    is_day: u8,
}

#[derive(Debug, Serialize)]
struct GeocodingRequest<'a> {
    name: &'a str,
    #[serde(rename = "countryCode", skip_serializing_if = "Option::is_none")]
    country_code: Option<&'a str>,
    count: u8,
    language: &'a str,
}

impl<'a> GeocodingRequest<'a> {
    pub fn new(name: &'a str, country_code: Option<&'a str>, language: Language) -> Self {
        Self {
            name,
            country_code,
            count: 1,
            language: language.code(),
        }
    }
}

#[derive(Debug, Deserialize)]
struct GeocodingResponse {
    results: Option<Vec<GeocodingLocation>>,
}

impl GeocodingResponse {
    pub fn into_location(self) -> Option<Location> {
        self.results
            .and_then(|mut results| results.pop())
            .map(Location::from)
    }
}

#[derive(Debug, Deserialize)]
struct GeocodingLocation {
    name: String,
    latitude: f64,
    longitude: f64,
    // elevation: f64,
    // timezone: String,
}

impl From<GeocodingLocation> for Location {
    fn from(loc: GeocodingLocation) -> Self {
        Location {
            name: loc.name,
            latitude: loc.latitude,
            longitude: loc.longitude,
        }
    }
}

#[derive(Debug, serde::Serialize)]
struct WeatherAPIRequest<'a> {
    latitude: f64,
    longitude: f64,
    current: &'a str,
    temperature_unit: &'a str,
    wind_speed_unit: &'a str,
    precipitation_unit: &'a str,
}

impl<'a> WeatherAPIRequest<'a> {
    pub fn new(location: &Location, config: &'a Config) -> Self {
        const CURRENT: &str = "temperature_2m,apparent_temperature,relative_humidity_2m,precipitation,surface_pressure,wind_speed_10m,wind_direction_10m,weather_code,is_day";
        let (temperature_unit, wind_speed_unit, precipitation_unit) = match config.units() {
            Units::Metric => ("celsius", "ms", "mm"),
            Units::Imperial => ("fahrenheit", "mph", "inch"),
        };

        Self {
            latitude: location.latitude,
            longitude: location.longitude,
            current: CURRENT,
            temperature_unit,
            wind_speed_unit,
            precipitation_unit,
        }
    }
}

/// `name` and `countryCode`. Open-Meteo filters on the region in `name` before applying `count`,
/// whatever the response language.
fn geocoding_query(place: PlaceQuery<'_>) -> (String, Option<&'static str>) {
    match place {
        PlaceQuery::City(city) => (city.to_string(), None),
        PlaceQuery::Us { city, state } => (format!("{city},{}", state.name), Some("US")),
        PlaceQuery::Regional { city, region } => (format!("{city},{region}"), None),
    }
}

impl LookUpCity for OpenMeteo {
    const GEOCODER: Provider = Provider::OpenMeteo;

    fn lookup_city(&self, client: &Client, config: &Config) -> Result<Location, RustormyError> {
        let place = config
            .place_query()
            .ok_or(RustormyError::NoLocationProvided)?;
        let (name, country_code) = geocoding_query(place);

        let request = GeocodingRequest::new(&name, country_code, config.language());
        let data = http::get_json::<ApiResponse<GeocodingResponse>>(
            client
                .get(&config.endpoints().open_meteo_geocoding)
                .query(&request),
            http::Op::geocode(Provider::OpenMeteo, &name),
        )?
        .into_result()?;

        data.into_location()
            .ok_or_else(|| RustormyError::CityNotFound(place.free_text()))
    }
}

impl GetWeather for OpenMeteo {
    fn get_weather(&self, client: &Client, config: &Config) -> Result<Weather, RustormyError> {
        let location = self.get_location(client, config)?;
        let request = WeatherAPIRequest::new(&location, config);
        let data = http::get_json::<ApiResponse<OpenMeteoResponse>>(
            client
                .get(&config.endpoints().open_meteo_weather)
                .query(&request),
            http::Op::weather_at(Provider::OpenMeteo, &location),
        )?
        .into_result()?;

        Ok(data.into_weather(config, &location))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::models::WeatherConditionIcon;
    use test_case::test_case;

    const GEOCODING_RESPONSE: &str =
        include_str!("../../../tests/data/open_meteo_geocoding_response.json");
    const WEATHER_RESPONSE: &str =
        include_str!("../../../tests/data/open_meteo_weather_response.json");

    fn make_weather_response(weather_code: u8) -> OpenMeteoResponse {
        let json = format!(
            r#"{{"current":{{"interval":900,"temperature_2m":20.0,"apparent_temperature":18.0,"relative_humidity_2m":50,"precipitation":0.0,"surface_pressure":1013.0,"wind_speed_10m":5.0,"wind_direction_10m":180,"weather_code":{weather_code},"is_day":1}}}}"#
        );
        serde_json::from_str(&json).unwrap()
    }

    #[test]
    fn test_error_payload_keeps_reason() {
        const ERROR: &str = r#"{"error":true,"reason":"Bad latitude"}"#;
        let geocoding = serde_json::from_str::<ApiResponse<GeocodingResponse>>(ERROR)
            .unwrap()
            .into_result()
            .map(|_| ());
        let weather = serde_json::from_str::<ApiResponse<OpenMeteoResponse>>(ERROR)
            .unwrap()
            .into_result()
            .map(|_| ());
        for result in [geocoding, weather] {
            assert!(
                matches!(&result, Err(RustormyError::ApiReturnedError(reason)) if reason == "Bad latitude"),
                "{result:?}"
            );
        }
    }

    #[test]
    fn test_success_payload_is_not_an_error() {
        serde_json::from_str::<ApiResponse<GeocodingResponse>>(GEOCODING_RESPONSE)
            .unwrap()
            .into_result()
            .unwrap();
        serde_json::from_str::<ApiResponse<OpenMeteoResponse>>(WEATHER_RESPONSE)
            .unwrap()
            .into_result()
            .unwrap();
    }

    #[test_case("Springfield", Some("CA"), "Springfield,California", Some("US"))]
    #[test_case("Toronto", Some("Ontario"), "Toronto,Ontario", None)]
    #[test_case("Paris, France", None, "Paris, France", None)]
    fn test_geocoding_query(city: &str, state: Option<&str>, name: &str, code: Option<&str>) {
        assert_eq!(
            geocoding_query(PlaceQuery::parse(city, state)),
            (name.to_string(), code)
        );
    }

    #[test]
    fn test_geocoding_request_sends_country_code_only_when_known() {
        let plain = serde_json::to_value(GeocodingRequest::new(
            "Toronto, CA",
            None,
            Language::English,
        ))
        .unwrap();
        assert_eq!(plain.get("countryCode"), None);
        assert_eq!(plain["count"], 1);
        let filtered = serde_json::to_value(GeocodingRequest::new(
            "Springfield,California",
            Some("US"),
            Language::English,
        ))
        .unwrap();
        assert_eq!(filtered["name"], "Springfield,California");
        assert_eq!(filtered["countryCode"], "US");
        assert_eq!(filtered["count"], 1);
    }

    #[test]
    #[allow(clippy::float_cmp)]
    fn test_geocoding_into_location() {
        let data: GeocodingResponse = serde_json::from_str(GEOCODING_RESPONSE).unwrap();
        let location = data.into_location().unwrap();
        assert_eq!(location.name, "Da Nang");
        assert_eq!(location.latitude, 16.06778);
        assert_eq!(location.longitude, 108.22083);
    }

    #[test]
    #[allow(clippy::float_cmp)]
    fn test_parse_weather_response() {
        let data: ApiResponse<OpenMeteoResponse> = serde_json::from_str(WEATHER_RESPONSE).unwrap();
        let response = data.into_result().unwrap();
        assert_eq!(response.current.temperature, 24.2);
        assert_eq!(response.current.humidity, 67);
        assert_eq!(response.current.wind_direction, 258);
        assert_eq!(response.current.weather_code, 1);
        assert_eq!(response.current.is_day, 1);
    }

    #[test]
    #[allow(clippy::float_cmp)]
    fn hourly_precipitation_is_only_rounded() {
        let mut response = make_weather_response(61);
        response.current.interval = NonZeroU32::new(3600).unwrap();
        response.current.precipitation = 3.184;
        assert_eq!(response.precipitation(), 3.18);
    }

    #[test]
    fn test_is_day_zero_means_night() {
        let json = r#"{"current":{"interval":900,"temperature_2m":20.0,"apparent_temperature":18.0,"relative_humidity_2m":50,"precipitation":0.0,"surface_pressure":1013.0,"wind_speed_10m":5.0,"wind_direction_10m":180,"weather_code":0,"is_day":0}}"#;
        let response: OpenMeteoResponse = serde_json::from_str(json).unwrap();
        assert_eq!(response.current.is_day, 0);
    }

    #[test_case(0, "Clear")]
    #[test_case(1, "Mostly clear")]
    #[test_case(95, "Thunderstorm")]
    fn test_description(weather_code: u8, expected: &str) {
        assert_eq!(
            make_weather_response(weather_code).description(Config::default().language()),
            expected
        );
    }

    #[test_case(0, WeatherConditionIcon::Clear)]
    #[test_case(1, WeatherConditionIcon::PartlyCloudy)]
    #[test_case(95, WeatherConditionIcon::Thunderstorm)]
    #[test_case(100, WeatherConditionIcon::Unknown)]
    fn test_icon(weather_code: u8, expected: WeatherConditionIcon) {
        assert_eq!(make_weather_response(weather_code).icon(), expected);
    }

    #[test_case(
        r#"{"error": true, "reason": "Parameter out of range"}"#,
        "Parameter out of range"
    )]
    #[test_case(r#"{"error": true}"#, "Unknown error")]
    fn test_api_response_error(json: &str, expected_msg: &str) {
        let data: ApiResponse<OpenMeteoResponse> = serde_json::from_str(json).unwrap();
        match data.into_result() {
            Err(RustormyError::ApiReturnedError(msg)) => assert_eq!(msg, expected_msg),
            _ => panic!("Expected ApiReturnedError"),
        }
    }
}
