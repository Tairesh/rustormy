use crate::config::Config;
use crate::errors::RustormyError;
use crate::location::{PlaceQuery, is_us};
use crate::models::{Location, Provider, Units, Weather, WeatherConditionIcon};
use crate::weather::{GetWeather, LookUpCity, http, tools};
use reqwest::blocking::Client;

#[derive(Debug, Default)]
pub struct WeatherBit {}

#[derive(Debug, serde::Serialize)]
struct GeocodingApiRequest<'a> {
    city: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    state: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    country: Option<&'a str>,
    key: &'a str,
}

impl<'a> GeocodingApiRequest<'a> {
    pub fn new(place: PlaceQuery<'a>, key: &'a str) -> Self {
        let (city, state, country) = match place {
            PlaceQuery::City(city) => (city, None, None),
            PlaceQuery::Us { city, state } => (city, Some(state.code), Some("US")),
            PlaceQuery::Regional { city, region } if is_us(region) => (city, None, Some("US")),
            PlaceQuery::Regional { city, region } => (city, Some(region), None),
        };
        Self {
            city,
            state,
            country,
            key,
        }
    }
}

#[derive(Debug, serde::Deserialize)]
#[serde(untagged)]
enum GeocodingApiResponse {
    Ok(GeocodingApiResponseData),
    Err { error: String },
}

#[derive(Debug, serde::Deserialize)]
struct GeocodingApiResponseData {
    name: String,
    lat: f64,
    lon: f64,
    // timezone: String,
}

impl GeocodingApiResponseData {
    pub fn into_location(self) -> Location {
        Location {
            name: self.name,
            latitude: self.lat,
            longitude: self.lon,
        }
    }
}

impl LookUpCity for WeatherBit {
    const GEOCODER: Provider = Provider::WeatherBit;

    fn lookup_city(
        &self,
        client: &reqwest::blocking::Client,
        config: &Config,
    ) -> Result<Location, RustormyError> {
        let place = config
            .place_query()
            .ok_or(RustormyError::NoLocationProvided)?;
        let request = GeocodingApiRequest::new(place, &config.api_keys().weather_bit);
        let data: GeocodingApiResponse = http::get_json(
            client
                .get(&config.endpoints().weather_bit_geocoding)
                .query(&request),
            http::Op::geocode(Provider::WeatherBit, &place.free_text()),
        )?;
        match data {
            GeocodingApiResponse::Err { error } => Err(RustormyError::ApiReturnedError(error)),
            GeocodingApiResponse::Ok(data) => Ok(data.into_location()),
        }
    }
}

#[derive(Debug, serde::Serialize)]
struct WeatherAPIRequest<'a> {
    lat: f64,
    lon: f64,
    key: &'a str,
    lang: &'a str,
    units: &'a str,
}

impl<'a> WeatherAPIRequest<'a> {
    pub fn new(location: &Location, config: &'a Config) -> Self {
        let units = match config.units() {
            Units::Metric => "M",
            Units::Imperial => "I",
        };
        Self {
            lat: location.latitude,
            lon: location.longitude,
            key: &config.api_keys().weather_bit,
            lang: config.language().code(),
            units,
        }
    }
}

#[derive(Debug, serde::Deserialize)]
#[serde(untagged)]
enum WeatherApiResponse {
    Ok { count: u8, data: Vec<WeatherData> },
    Err { error: String },
}

#[derive(Debug, serde::Deserialize)]
struct WeatherData {
    /// Apparent Temperature
    app_temp: f64,
    // TODO: Air Quality Index
    // aqi: u32,
    city_name: String,
    // clouds: u8,
    // country_code: String,
    // datetime: String,
    dewpt: f64,
    // dhi: f64,
    // dni: f64,
    // elev_angle: f64,
    // ghi: f64,
    // gust: f64,
    // h_angle: f64,
    lat: f64,
    lon: f64,
    // ob_time: String,
    pod: String,
    precip: f64,
    pres: f64,
    rh: u8,
    // slp: f64,
    // snow: f64,
    // solar_rad: f64,
    // sources: Vec<String>,
    // state_code: String,
    // station: String,
    // sunrise: String,
    // sunset: String,
    temp: f64,
    // timezone: String,
    // ts: u64,
    uv: f64,
    // vis: f64,
    weather: WeatherDescription,
    // wind_cdir: String,
    // wind_cdir_full: String,
    wind_dir: u16,
    wind_spd: f64,
}

impl WeatherData {
    fn uv_index(&self) -> f64 {
        (self.uv * 10.).round() / 10.
    }

    fn pressure(&self, units: Units) -> f64 {
        match units {
            Units::Metric => self.pres.round(),
            Units::Imperial => tools::hpa_to_inhg(self.pres),
        }
    }

    pub fn into_weather(self, units: Units) -> Weather {
        let is_day = Some(self.pod == "d");
        Weather {
            temperature: self.temp,
            feels_like: self.app_temp,
            humidity: self.rh,
            dew_point: self.dewpt,
            precipitation: self.precip,
            pressure: self.pressure(units),
            wind_speed: self.wind_spd,
            wind_direction: self.wind_dir,
            uv_index: Some(self.uv_index()),
            is_day,
            icon: self.weather.icon(),
            description: self.weather.description,
            location: Location::new(self.city_name, self.lat, self.lon),
        }
    }
}

#[derive(Debug, serde::Deserialize)]
struct WeatherDescription {
    description: String,
    // icon: String,
    code: u32,
}

impl WeatherDescription {
    fn icon(&self) -> WeatherConditionIcon {
        tools::owm_code_to_icon(self.code)
    }
}

impl GetWeather for WeatherBit {
    fn get_weather(&self, client: &Client, config: &Config) -> Result<Weather, RustormyError> {
        let location = self.get_location(client, config)?;
        let request = WeatherAPIRequest::new(&location, config);
        let data: WeatherApiResponse = http::get_json(
            client
                .get(&config.endpoints().weather_bit_weather)
                .query(&request),
            http::Op::weather_at(Provider::WeatherBit, &location),
        )?;
        match data {
            WeatherApiResponse::Err { error } => Err(RustormyError::ApiReturnedError(error)),
            WeatherApiResponse::Ok { count, data } => {
                if count == 0 || data.is_empty() {
                    return Err(RustormyError::CityNotFound(location.name));
                }
                Ok(data
                    .into_iter()
                    .next()
                    .unwrap()
                    .into_weather(config.units()))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::config_for;
    use test_case::test_case;

    #[test_case(&["-c", "Springfield", "--state", "CA"], "Springfield", Some("CA"), Some("US"))]
    #[test_case(&["-c", "Toronto", "--state", "Ontario"], "Toronto", Some("Ontario"), None)]
    #[test_case(&["-c", "Paris", "--state", "US"], "Paris", None, Some("US"))]
    #[test_case(&["-c", "Toronto, CA"], "Toronto, CA", None, None)]
    fn geocoding_request_sends_state_and_country(
        args: &[&str],
        city: &str,
        state: Option<&str>,
        country: Option<&str>,
    ) {
        let config = config_for(args);
        let request = GeocodingApiRequest::new(config.place_query().unwrap(), "");
        assert_eq!(
            (request.city, request.state, request.country),
            (city, state, country)
        );
    }

    #[test]
    #[allow(clippy::float_cmp)]
    fn test_parse_city_lookup_response() {
        let json_data = include_str!("../../../tests/data/weather_bit_geocoding_response.json");

        let response: GeocodingApiResponseData = serde_json::from_str(json_data).unwrap();
        let location = response.into_location();

        assert_eq!(location.name, "London");
        assert_eq!(location.latitude, 51.5074);
        assert_eq!(location.longitude, -0.1278);
    }

    #[test]
    #[allow(clippy::float_cmp)]
    fn test_parse_weather_api_response() {
        let json_data = include_str!("../../../tests/data/weather_bit_weather_response.json");

        let response: WeatherApiResponse = serde_json::from_str(json_data).unwrap();
        match response {
            WeatherApiResponse::Ok { count, data } => {
                assert_eq!(count, 1);
                let weather = data.into_iter().next().unwrap().into_weather(Units::Metric);
                assert_eq!(weather.temperature, 16.0);
                assert_eq!(weather.feels_like, 15.0);
                assert_eq!(weather.humidity, 70);
                assert_eq!(weather.dew_point, 10.0);
                assert_eq!(weather.precipitation, 0.0);
                assert_eq!(weather.pressure, 1015.0);
                assert_eq!(weather.wind_speed, 3.5);
                assert_eq!(weather.wind_direction, 180);
                assert_eq!(weather.uv_index, Some(5.0));
                assert_eq!(weather.icon, WeatherConditionIcon::PartlyCloudy);
                assert_eq!(weather.description, "Partly cloudy");
                assert_eq!(weather.location.name, "London");
                assert_eq!(weather.is_day, Some(true));
            }
            WeatherApiResponse::Err { error } => panic!("Unexpected error: {error:?}"),
        }
    }

    #[test]
    fn test_weather_bit_is_day_from_pod_n() {
        let json_data = r#"
        {
            "count": 1,
            "data": [
                {
                    "app_temp": 15.0,
                    "aqi": 42,
                    "city_name": "London",
                    "dewpt": 10.0,
                    "lat": 51.5,
                    "lon": -0.13,
                    "pod": "n",
                    "precip": 0.0,
                    "pres": 1015.0,
                    "rh": 70,
                    "temp": 16.0,
                    "uv": 5.0,
                    "weather": {
                        "description": "Clear",
                        "icon": "c01n",
                        "code": 800
                    },
                    "wind_dir": 180,
                    "wind_spd": 3.5
                }
            ]
        }
        "#;
        let response: WeatherApiResponse = serde_json::from_str(json_data).unwrap();
        match response {
            WeatherApiResponse::Ok { data, .. } => {
                let weather = data.into_iter().next().unwrap().into_weather(Units::Metric);
                assert_eq!(weather.is_day, Some(false));
            }
            WeatherApiResponse::Err { .. } => panic!("expected Ok"),
        }
    }

    #[test]
    fn test_parse_geocoding_api_error_response() {
        let json_data = r#"
        {
            "error": "Invalid API key"
        }
        "#;

        let response: GeocodingApiResponse = serde_json::from_str(json_data).unwrap();
        match response {
            GeocodingApiResponse::Err { error } => {
                assert_eq!(error, "Invalid API key");
            }
            GeocodingApiResponse::Ok(_) => panic!("Expected error response"),
        }
    }

    #[test]
    fn test_parse_weather_api_error_response() {
        let json_data = r#"
        {
            "error": "Invalid API key"
        }
        "#;

        let response: WeatherApiResponse = serde_json::from_str(json_data).unwrap();
        match response {
            WeatherApiResponse::Err { error } => {
                assert_eq!(error, "Invalid API key");
            }
            WeatherApiResponse::Ok { .. } => panic!("Expected error response"),
        }
    }
}
