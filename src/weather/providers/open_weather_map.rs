use crate::config::Config;
use crate::display::translations::ll;
use crate::errors::RustormyError;
use crate::location::PlaceQuery;
use crate::models::{Language, Location, Provider, Units, Weather, WeatherConditionIcon};
use crate::weather::{GetWeather, LookUpCity, http, tools};
use capitalize::Capitalize;
use reqwest::blocking::Client;
use std::collections::HashMap;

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
    pub fn new(query: &'a str, limit: u8, config: &'a Config) -> Self {
        Self {
            q: query,
            limit,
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
    /// The first location in `region` (a state, or a country code) when given, named in `lang`
    /// when the geocoder knows it.
    pub fn into_location(self, region: Option<&str>, lang: &str) -> Option<Location> {
        let GeocodingApiResponse::Ok(locations) = self else {
            return None;
        };
        locations
            .into_iter()
            .find(|location| {
                region.is_none_or(|region| {
                    [location.state.as_deref(), location.country.as_deref()]
                        .into_iter()
                        .flatten()
                        .any(|name| name.eq_ignore_ascii_case(region))
                })
            })
            .map(|mut location| Location {
                name: location.local_names.remove(lang).unwrap_or(location.name),
                latitude: location.lat,
                longitude: location.lon,
            })
    }
}

#[derive(Debug, serde::Deserialize)]
struct GeocodingLocation {
    lat: f64,
    lon: f64,
    name: String,
    #[serde(default)]
    local_names: HashMap<String, String>,
    #[serde(default)]
    state: Option<String>,
    #[serde(default)]
    country: Option<String>,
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
    /// The API reports precipitation in mm whatever the requested units.
    pub fn precipitation(&self, units: Units) -> f64 {
        let rain = self.rain.as_ref().map_or(0.0, |r| r.one_hour);
        let snow = self.snow.as_ref().map_or(0.0, |s| s.one_hour);
        match units {
            Units::Metric => rain + snow,
            Units::Imperial => tools::mm_to_inch(rain + snow),
        }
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
        let hpa = f64::from(self.main.grnd_level.unwrap_or(self.main.pressure));
        match units {
            Units::Metric => hpa,
            Units::Imperial => tools::hpa_to_inhg(hpa),
        }
    }

    pub fn into_weather(mut self, config: &Config, location: &Location) -> Weather {
        // A city lookup keeps the geocoded name; for coordinates, the weather response names the
        // nearest place it knows
        let name = match self.name.take() {
            Some(name) if config.coordinates().is_some() => name,
            _ => location.name.clone(),
        };
        let location = Location::new(name, location.latitude, location.longitude);
        Weather {
            temperature: self.main.temp,
            feels_like: self.main.feels_like,
            humidity: self.main.humidity,
            dew_point: self.dew_point(config.units()),
            precipitation: self.precipitation(config.units()),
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
    /// At sea level
    pressure: u32,
    grnd_level: Option<u32>,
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
    lang: &'static str,
    appid: &'a str,
}

impl<'a> WeatherAPIRequest<'a> {
    pub fn new(location: &Location, config: &'a Config) -> Self {
        Self {
            lat: location.latitude,
            lon: location.longitude,
            units: config.units(),
            // Korean is `kr` here, but `ko` in the geocoder's `local_names`
            lang: match config.language() {
                Language::Korean => "kr",
                Language::TraditionalChinese => "zh_tw",
                language => language.code(),
            },
            appid: &config.api_keys().open_weather_map,
        }
    }
}

/// `q` value and the region to pick among the results. `OpenWeatherMap` takes a state in `q` only
/// for the US, so for another region it gets the bare city and each result's `state` is matched.
fn geocoding_query(place: PlaceQuery<'_>) -> (String, Option<&str>) {
    match place {
        PlaceQuery::City(city) => (city.to_string(), None),
        PlaceQuery::Us { city, state } => (format!("{city},{},US", state.code), None),
        PlaceQuery::Regional { city, region } => (city.to_string(), Some(region)),
    }
}

impl LookUpCity for OpenWeatherMap {
    const GEOCODER: Provider = Provider::OpenWeatherMap;

    fn lookup_city(&self, client: &Client, config: &Config) -> Result<Location, RustormyError> {
        let place = config
            .place_query()
            .ok_or(RustormyError::NoLocationProvided)?;
        let (query, region) = geocoding_query(place);

        // The API returns at most five results
        let limit = if region.is_some() { 5 } else { 1 };
        let request = GeocodingApiRequest::new(&query, limit, config);
        let data: GeocodingApiResponse = http::get_json(
            client
                .get(&config.endpoints().open_weather_map_geocoding)
                .query(&request),
            http::Op::geocode(Provider::OpenWeatherMap, &query),
        )?;

        if let GeocodingApiResponse::Err { message } = data {
            return Err(RustormyError::ApiReturnedError(message));
        }
        // Keep the exact locale: `local_names.zh` can contain Simplified Chinese.
        data.into_location(region, config.language().code())
            .ok_or_else(|| RustormyError::CityNotFound(place.free_text()))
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
    use crate::display::formatter::WeatherFormatter;
    use crate::tests::config_for;
    use test_case::test_case;

    #[test_case(&["-c", "Springfield", "--state", "CA"], "Springfield,CA,US", None)]
    #[test_case(&["-c", "Springfield", "--state", "California"], "Springfield,CA,US", None)]
    #[test_case(&["-c", "London", "--state", "Ontario"], "London", Some("Ontario"))]
    #[test_case(&["-c", "Toronto, CA"], "Toronto, CA", None)]
    fn geocoding_query_puts_only_a_us_state_in_q(args: &[&str], q: &str, region: Option<&str>) {
        let config = config_for(args);
        assert_eq!(
            geocoding_query(config.place_query().unwrap()),
            (q.to_string(), region)
        );
    }

    #[test]
    #[allow(clippy::float_cmp)]
    fn geocoding_picks_the_result_in_the_region() {
        const LONDONS: &str = r#"[
            {"name": "London", "lat": 51.5, "lon": -0.13, "country": "GB", "state": "England"},
            {"name": "London", "lat": 42.98, "lon": -81.25, "country": "CA", "state": "Ontario"}
        ]"#;
        let parse = || serde_json::from_str::<GeocodingApiResponse>(LONDONS).unwrap();
        assert_eq!(parse().into_location(None, "en").unwrap().latitude, 51.5);
        assert_eq!(
            parse()
                .into_location(Some("ontario"), "en")
                .unwrap()
                .latitude,
            42.98
        );
        assert_eq!(
            parse().into_location(Some("ca"), "en").unwrap().latitude,
            42.98
        );
        assert!(parse().into_location(Some("Texas"), "en").is_none());
    }

    #[test_case("ru", "Москва")]
    #[test_case("es", "Moscow")]
    #[test_case("zh-TW", "莫斯科")]
    fn geocoding_names_the_city_in_the_language(lang: &str, expected: &str) {
        const MOSCOW: &str = r#"[{"name": "Moscow", "local_names": {"ru": "Москва", "en": "Moscow", "zh-TW": "莫斯科"},
            "lat": 55.75, "lon": 37.62, "country": "RU"}]"#;
        let data: GeocodingApiResponse = serde_json::from_str(MOSCOW).unwrap();
        assert_eq!(data.into_location(None, lang).unwrap().name, expected);
    }

    #[test]
    fn weather_name_labels_only_a_coordinates_lookup() {
        let json = r#"{"name":"Columbia","weather":[{"id":800,"description":"clear","icon":"01d"}],"main":{"temp":20.0,"feels_like":19.0,"humidity":50,"pressure":1013},"wind":{"speed":3.0,"deg":90}}"#;
        let geocoded = Location::new("Springfield".to_string(), 38.02, -120.41);
        for (args, expected) in [
            (&["-c", "Springfield", "--state", "CA"][..], "Springfield"),
            (&["--lat", "38.02", "--lon", "-120.41"], "Columbia"),
        ] {
            let data: WeatherResponseData = serde_json::from_str(json).unwrap();
            let weather = data.into_weather(&config_for(args), &geocoded);
            assert_eq!(weather.location.name, expected, "{args:?}");
        }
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

    #[test_case(r#","rain":{"1h":25.4}"#, 25.4, 1.0; "rain")]
    #[test_case(r#","snow":{"1h":25.4}"#, 25.4, 1.0; "snow")]
    #[test_case(r#","rain":{"1h":12.7},"snow":{"1h":12.7}"#, 25.4, 1.0; "rain and snow")]
    #[test_case("", 0.0, 0.0; "absent")]
    #[allow(clippy::float_cmp)]
    fn precipitation_is_converted_from_mm(fields: &str, mm: f64, inches: f64) {
        let json = format!(
            r#"{{"weather":[{{"id":500,"description":"rain","icon":"10d"}}],"main":{{"temp":20.0,"feels_like":19.0,"humidity":50,"pressure":1013}},"wind":{{"speed":3.0,"deg":90}}{fields}}}"#
        );
        let location = Location::new("Test City".to_string(), 0.0, 0.0);
        for (units, value, label) in [("metric", mm, "mm"), ("imperial", inches, "inch")] {
            let render = |format| {
                let config = config_for(&["-c", "Test City", "-u", units, "-o", format]);
                let data: WeatherResponseData = serde_json::from_str(&json).unwrap();
                WeatherFormatter::new(&config)
                    .render_to_string(&data.into_weather(&config, &location))
            };

            let text = render("text");
            assert!(text.contains(&format!(" {value} {label}")), "{text}");
            let output: serde_json::Value = serde_json::from_str(&render("json")).unwrap();
            assert_eq!(output["precipitation"], value, "{units}");
        }
    }
}
