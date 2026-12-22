use crate::config::Config;
use crate::display::translations::ll;
use crate::errors::RustormyError;
use crate::models::{Language, Location, Provider, Units, Weather, WeatherConditionIcon};
use crate::weather::{GetWeather, LookUpCity, http, tools};
use capitalize::Capitalize;
use reqwest::blocking::Client;

#[derive(Debug, Default)]
pub struct OpenWeatherMap {}

#[derive(Debug, serde::Serialize)]
struct GeocodingApiRequest<'a> {
    q: &'a str,
    limit: u8,
    appid: &'a str,
    lang: &'a str,
}

impl<'a> GeocodingApiRequest<'a> {
    pub fn new(query: &'a str, config: &'a Config) -> Self {
        Self {
            q: query,
            limit: 1,
            appid: &config.api_keys().open_weather_map,
            lang: config.language().code(),
        }
    }
}

#[derive(Debug, serde::Deserialize)]
#[serde(untagged)]
enum GeocodingApiResponse {
    Ok(Vec<GeocodingLocation>),
    Err { message: String },
}

impl GeocodingApiResponse {
    pub fn into_location(self) -> Option<Location> {
        if let GeocodingApiResponse::Ok(mut locations) = self {
            return locations.pop().map(Location::from);
        }

        None
    }
}

#[derive(Debug, serde::Deserialize)]
struct GeocodingLocation {
    lat: f64,
    lon: f64,
    name: String,
}

impl From<GeocodingLocation> for Location {
    fn from(loc: GeocodingLocation) -> Self {
        Location {
            name: loc.name,
            latitude: loc.lat,
            longitude: loc.lon,
        }
    }
}

#[derive(Debug, serde::Deserialize)]
#[serde(untagged)]
enum WeatherApiResponse {
    Ok(WeatherResponseData),
    Err { message: String },
}

#[derive(Debug, serde::Deserialize)]
struct WeatherResponseData {
    weather: Vec<WeatherInfo>,
    main: MainInfo,
    wind: WindInfo,
    rain: Option<PrecipitationInfo>,
    snow: Option<PrecipitationInfo>,
    name: Option<String>,
}

impl WeatherResponseData {
    pub fn precipitation(&self) -> f64 {
        let rain = self.rain.as_ref().map_or(0.0, |r| r.one_hour);
        let snow = self.snow.as_ref().map_or(0.0, |s| s.one_hour);
        rain + snow
    }

    pub fn description(&self) -> Option<String> {
        self.weather.first().map(|w| w.description.capitalize())
    }

    pub fn icon(&self) -> WeatherConditionIcon {
        self.weather
            .first()
            .map_or(WeatherConditionIcon::Unknown, |w| {
                tools::owm_code_to_icon(w.id)
            })
    }

    pub fn is_day(&self) -> Option<bool> {
        self.weather
            .first()
            .and_then(|w| w.icon.chars().last())
            .and_then(|c| match c {
                'd' => Some(true),
                'n' => Some(false),
                _ => None,
            })
    }

    fn dew_point(&self, units: Units) -> f64 {
        let t = self.main.temp;
        let h = self.main.humidity.into();

        tools::dew_point(t, h, units)
    }

    fn pressure(&self, units: Units) -> f64 {
        let hpa = f64::from(self.main.pressure);
        match units {
            Units::Metric => hpa,
            Units::Imperial => tools::hpa_to_inhg(hpa),
        }
    }

    pub fn into_weather(mut self, config: &Config, location: &Location) -> Weather {
        let location = Location::new(
            self.name.take().unwrap_or_else(|| location.name.clone()),
            location.latitude,
            location.longitude,
        );
        Weather {
            temperature: self.main.temp,
            feels_like: self.main.feels_like,
            humidity: self.main.humidity,
            dew_point: self.dew_point(config.units()),
            precipitation: self.precipitation(),
            pressure: self.pressure(config.units()),
            wind_speed: self.wind.speed,
            wind_direction: self.wind.deg,
            uv_index: None,
            is_day: self.is_day(),
            description: self
                .description()
                .unwrap_or_else(|| ll(config.language(), "Unknown").to_string()),
            icon: self.icon(),
            location,
        }
    }
}

#[derive(Debug, serde::Deserialize)]
struct WeatherInfo {
    id: u32,
    description: String,
    icon: String,
}

#[derive(Debug, serde::Deserialize)]
struct MainInfo {
    temp: f64,
    feels_like: f64,
    humidity: u8,
    pressure: u32,
}

#[derive(Debug, serde::Deserialize)]
struct WindInfo {
    speed: f64,
    deg: u16,
}

#[derive(Debug, serde::Deserialize)]
struct PrecipitationInfo {
    #[serde(rename = "1h")]
    one_hour: f64,
}

#[derive(Debug, serde::Serialize)]
struct WeatherAPIRequest<'a> {
    lat: f64,
    lon: f64,
    units: Units,
    lang: Language,
    appid: &'a str,
}

impl<'a> WeatherAPIRequest<'a> {
    pub fn new(location: &Location, config: &'a Config) -> Self {
        Self {
            lat: location.latitude,
            lon: location.longitude,
            units: config.units(),
            lang: config.language(),
            appid: &config.api_keys().open_weather_map,
        }
    }
}

impl LookUpCity for OpenWeatherMap {
    const GEOCODER: Provider = Provider::OpenWeatherMap;

    fn lookup_city(&self, client: &Client, config: &Config) -> Result<Location, RustormyError> {
        config.city().ok_or(RustormyError::NoLocationProvided)?;
        let place = config.place_query();
        let query = place.owm_query();

        let request = GeocodingApiRequest::new(&query, config);
        let data: GeocodingApiResponse = http::get_json(
            client
                .get(&config.endpoints().open_weather_map_geocoding)
                .query(&request),
            http::Op::geocode(Provider::OpenWeatherMap, &query),
        )?;

        if let GeocodingApiResponse::Err { message } = data {
            return Err(RustormyError::ApiReturnedError(message));
        }
        let location = data
            .into_location()
            .ok_or_else(|| RustormyError::CityNotFound(place.label()))?;

        Ok(location)
    }
}

impl GetWeather for OpenWeatherMap {
    fn get_weather(&self, client: &Client, config: &Config) -> Result<Weather, RustormyError> {
        let location = self.get_location(client, config)?;

        let request = WeatherAPIRequest::new(&location, config);
        let response: WeatherApiResponse = http::get_json(
            client
                .get(&config.endpoints().open_weather_map_weather)
                .query(&request),
            http::Op::weather_at(Provider::OpenWeatherMap, &location),
        )?;
        match response {
            WeatherApiResponse::Err { message } => Err(RustormyError::ApiReturnedError(message)),
            WeatherApiResponse::Ok(data) => Ok(data.into_weather(config, &location)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config_for(args: &[&str]) -> Config {
        use crate::config::Cli;
        use clap::Parser;
        let mut config = Config::default()
            .with_cli(Cli::parse_from(["rustormy"].iter().chain(args)))
            .unwrap();
        config.api_keys_mut().open_weather_map = "test_key".to_string();
        config
    }

    #[test]
    fn geocoding_query_uses_us_state_code() {
        let config = config_for(&["-c", "Springfield", "--state", "CA"]);
        let query = config.place_query().owm_query();
        let request = GeocodingApiRequest::new(&query, &config);
        assert_eq!(request.q, "Springfield,CA,US");

        let named = config_for(&["-c", "Springfield, California"]);
        assert_eq!(named.place_query().owm_query(), "Springfield,CA,US");

        let toronto = config_for(&["-c", "Toronto, CA"]);
        assert_eq!(toronto.place_query().owm_query(), "Toronto, CA");
    }

    #[test]
    fn test_owm_is_day_from_icon_d_suffix() {
        let json = r#"{"weather":[{"id":800,"description":"clear","icon":"01d"}],"main":{"temp":20.0,"feels_like":19.0,"humidity":50,"pressure":1013},"wind":{"speed":3.0,"deg":90}}"#;
        let data: WeatherResponseData = serde_json::from_str(json).unwrap();
        assert_eq!(data.is_day(), Some(true));
    }

    #[test]
    fn test_owm_is_day_from_icon_n_suffix() {
        let json = r#"{"weather":[{"id":800,"description":"clear","icon":"01n"}],"main":{"temp":20.0,"feels_like":19.0,"humidity":50,"pressure":1013},"wind":{"speed":3.0,"deg":90}}"#;
        let data: WeatherResponseData = serde_json::from_str(json).unwrap();
        assert_eq!(data.is_day(), Some(false));
    }
}
