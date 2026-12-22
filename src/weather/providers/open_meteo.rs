use crate::config::Config;
use crate::display::translations::ll;
use crate::errors::RustormyError;
use crate::models::{Language, Location, Provider, Units, Weather, WeatherConditionIcon};
use crate::weather::{GetWeather, LookUpCity, http, tools};
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};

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
            precipitation: self.current.precipitation,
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

    fn pressure(&self, units: Units) -> f64 {
        match units {
            Units::Metric => self.current.pressure.round(),
            Units::Imperial => tools::hpa_to_inhg(self.current.pressure),
        }
    }
}

#[derive(Debug, Deserialize)]
struct CurrentWeather {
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
    count: u8,
    language: &'a str,
}

impl<'a> GeocodingRequest<'a> {
    pub fn new(name: &'a str, language: Language, count: u8) -> Self {
        Self {
            name,
            count,
            language: language.code(),
        }
    }
}

#[derive(Debug, Deserialize)]
struct GeocodingResponse {
    results: Option<Vec<GeocodingLocation>>,
}

impl GeocodingResponse {
    pub fn into_location(self, place: &crate::location::PlaceQuery) -> Option<Location> {
        let results = self.results?;
        if place.disambiguated() {
            results
                .into_iter()
                .find(|location| {
                    place.matches_hit(
                        location.admin1.as_deref(),
                        location.country.as_deref(),
                        location.country_code.as_deref(),
                    )
                })
                .map(Location::from)
        } else {
            results.into_iter().next().map(Location::from)
        }
    }
}

#[derive(Debug, Deserialize)]
struct GeocodingLocation {
    name: String,
    latitude: f64,
    longitude: f64,
    #[serde(default)]
    admin1: Option<String>,
    #[serde(default)]
    country: Option<String>,
    #[serde(default)]
    country_code: Option<String>,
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

impl LookUpCity for OpenMeteo {
    const GEOCODER: Provider = Provider::OpenMeteo;

    fn lookup_city(&self, client: &Client, config: &Config) -> Result<Location, RustormyError> {
        config.city().ok_or(RustormyError::NoLocationProvided)?;
        let place = config.place_query();
        let name = place.city();

        let request = GeocodingRequest::new(name, config.language(), place.geocode_count());
        let data = http::get_json::<ApiResponse<GeocodingResponse>>(
            client
                .get(&config.endpoints().open_meteo_geocoding)
                .query(&request),
            http::Op::geocode(Provider::OpenMeteo, name),
        )?
        .into_result()?;

        data.into_location(&place)
            .ok_or_else(|| RustormyError::CityNotFound(place.label()))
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
            r#"{{"current":{{"temperature_2m":20.0,"apparent_temperature":18.0,"relative_humidity_2m":50,"precipitation":0.0,"surface_pressure":1013.0,"wind_speed_10m":5.0,"wind_direction_10m":180,"weather_code":{weather_code},"is_day":1}}}}"#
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

    #[test]
    #[allow(clippy::float_cmp)]
    fn test_geocoding_request_count_depends_on_state() {
        let plain = GeocodingRequest::new("Springfield", Language::English, 1);
        assert_eq!(plain.count, 1);
        let filtered = GeocodingRequest::new("Springfield", Language::English, 10);
        assert_eq!(filtered.name, "Springfield");
        assert_eq!(filtered.count, 10);
        assert_eq!(
            crate::location::PlaceQuery::parse("Springfield", Some("CA")).geocode_count(),
            10
        );
        assert_eq!(
            crate::location::PlaceQuery::parse("Toronto, CA", None).geocode_count(),
            1
        );
        assert_eq!(
            crate::location::PlaceQuery::parse("Toronto, CA", None).city(),
            "Toronto, CA"
        );
        assert_eq!(
            crate::location::PlaceQuery::parse("Springfield", Some("CA")).city(),
            "Springfield"
        );
    }

    #[test]
    fn test_geocoding_into_location() {
        let data: GeocodingResponse = serde_json::from_str(GEOCODING_RESPONSE).unwrap();
        let location = data
            .into_location(&crate::location::PlaceQuery::parse("Da Nang", None))
            .unwrap();
        assert_eq!(location.name, "Da Nang");
        assert_eq!(location.latitude, 16.06778);
        assert_eq!(location.longitude, 108.22083);
    }

    #[test]
    fn test_geocoding_empty_results() {
        let data: GeocodingResponse = serde_json::from_str(r#"{"results": []}"#).unwrap();
        assert!(
            data.into_location(&crate::location::PlaceQuery::parse("Nowhere", None))
                .is_none()
        );
    }

    #[test]
    #[allow(clippy::float_cmp)]
    fn test_geocoding_filters_by_state() {
        const RESULTS: &str = r#"{
            "results": [
                {"name":"Springfield","latitude":39.8,"longitude":-89.6,"admin1":"Illinois","country":"United States","country_code":"US"},
                {"name":"Springfield","latitude":37.2,"longitude":-93.3,"admin1":"Missouri","country":"United States","country_code":"US"},
                {"name":"Springfield","latitude":44.0,"longitude":-123.0,"admin1":"Oregon","country":"United States","country_code":"US"}
            ]
        }"#;
        let data: GeocodingResponse = serde_json::from_str(RESULTS).unwrap();
        let place = crate::location::PlaceQuery::parse("Springfield", Some("MO"));
        let location = data.into_location(&place).unwrap();
        assert_eq!(location.latitude, 37.2);
        assert_eq!(location.longitude, -93.3);
    }

    #[test]
    fn test_geocoding_state_miss_is_none() {
        const RESULTS: &str = r#"{
            "results": [
                {"name":"Springfield","latitude":39.8,"longitude":-89.6,"admin1":"Illinois","country":"United States","country_code":"US"}
            ]
        }"#;
        let data: GeocodingResponse = serde_json::from_str(RESULTS).unwrap();
        let place = crate::location::PlaceQuery::parse("Springfield", Some("California"));
        assert!(data.into_location(&place).is_none());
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
    fn test_is_day_zero_means_night() {
        let json = r#"{"current":{"temperature_2m":20.0,"apparent_temperature":18.0,"relative_humidity_2m":50,"precipitation":0.0,"surface_pressure":1013.0,"wind_speed_10m":5.0,"wind_direction_10m":180,"weather_code":0,"is_day":0}}"#;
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
