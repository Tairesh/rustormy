use crate::config::Config;
use crate::errors::RustormyError;
use crate::models::{Language, Location, Provider, Units, Weather, WeatherConditionIcon};
use crate::weather::{GetWeather, elevation, http, tools};
use reqwest::blocking::Client;

/// Module for interacting with the <https://www.weatherapi.com/> service.
/// Requires an API key, which can be obtained for free by signing up on their website.
/// API documentation: <https://www.weatherapi.com/docs>
#[derive(Debug, Default)]
pub struct WeatherApi {}

#[derive(Debug, serde::Serialize)]
struct WeatherApiRequest<'a> {
    q: String,
    key: &'a str,
    lang: &'a str,
    aqi: &'a str,
}

impl<'a> WeatherApiRequest<'a> {
    pub fn new(config: &'a Config) -> Self {
        let q = config.location_query();
        let lang = match config.language() {
            Language::TraditionalChinese => "zh_tw",
            language => language.code(),
        };

        Self {
            key: &config.api_keys().weather_api,
            q,
            lang,
            // TODO: air quality would be nice to have
            aqi: "no",
        }
    }
}

#[derive(Debug, serde::Deserialize)]
#[serde(untagged)]
enum WeatherApiResponse {
    Ok(WeatherApiData),
    Err { error: WeatherApiError },
}

#[derive(Debug, serde::Deserialize)]
struct WeatherApiError {
    code: i32,
    message: String,
}

#[derive(Debug, serde::Deserialize)]
struct WeatherApiData {
    location: WeatherApiLocation,
    current: WeatherApiCurrent,
}

#[derive(Debug, serde::Deserialize)]
struct WeatherApiLocation {
    name: String,
    region: String,
    country: String,
    lat: f64,
    lon: f64,
    // tz_id: String,
    // localtime_epoch: i64,
    // localtime: String,
}

impl WeatherApiLocation {
    fn location_name(self) -> String {
        match (self.name, self.region, self.country) {
            (name, _, _) if name.is_empty() => format!("{}, {}", self.lat, self.lon),
            (name, region, country) if !region.is_empty() && !country.is_empty() => {
                format!("{name}, {region}, {country}")
            }
            (name, _, country) if !country.is_empty() => format!("{name}, {country}"),
            (name, _, _) => name,
        }
    }
}

impl From<WeatherApiLocation> for Location {
    fn from(location: WeatherApiLocation) -> Self {
        let lat = location.lat;
        let lon = location.lon;
        Self::new(location.location_name(), lat, lon)
    }
}

#[derive(Debug, serde::Deserialize)]
struct WeatherApiCurrent {
    temp_c: f64,
    temp_f: f64,
    is_day: u8,
    condition: WeatherApiCondition,
    wind_mph: f64,
    wind_kph: f64,
    wind_degree: u16,
    // wind_dir: String,
    /// At sea level
    pressure_mb: f64,
    // pressure_in: f64,
    precip_mm: f64,
    precip_in: f64,
    humidity: u8,
    // cloud: u8,
    feelslike_c: f64,
    feelslike_f: f64,
    dewpoint_c: f64,
    dewpoint_f: f64,
    // vis_km: f64,
    // vis_miles: f64,
    uv: f64,
}

impl WeatherApiCurrent {
    /// Without `elevation` (meters) the pressure stays at sea level.
    fn into_weather(self, location: Location, elevation: Option<f64>, config: &Config) -> Weather {
        let is_day = Some(self.is_day == 1);

        Weather {
            temperature: self.temperature(config.units()),
            feels_like: self.feels_like(config.units()),
            humidity: self.humidity,
            precipitation: self.precipitation(config.units()),
            pressure: self.pressure(config.units(), elevation),
            wind_speed: self.wind_speed(config.units()),
            wind_direction: self.wind_degree,
            uv_index: Some(self.uv_index()),
            is_day,
            dew_point: self.dew_point(config.units()),
            description: self.description().to_string(),
            icon: self.icon(),
            location,
        }
    }

    fn temperature(&self, units: Units) -> f64 {
        match units {
            Units::Metric => self.temp_c,
            Units::Imperial => self.temp_f,
        }
    }

    fn feels_like(&self, units: Units) -> f64 {
        match units {
            Units::Metric => self.feelslike_c,
            Units::Imperial => self.feelslike_f,
        }
    }

    fn precipitation(&self, units: Units) -> f64 {
        match units {
            Units::Metric => self.precip_mm,
            Units::Imperial => self.precip_in,
        }
    }

    fn pressure(&self, units: Units, elevation: Option<f64>) -> f64 {
        let hpa = elevation.map_or(self.pressure_mb, |elevation| {
            tools::ground_pressure(self.pressure_mb, elevation, self.temp_c)
        });
        match units {
            Units::Metric => hpa.round(),
            Units::Imperial => tools::hpa_to_inhg(hpa),
        }
    }

    fn wind_speed(&self, units: Units) -> f64 {
        match units {
            Units::Metric => tools::kph_to_ms(self.wind_kph),
            Units::Imperial => (self.wind_mph * 10.0).round() / 10.0,
        }
    }

    fn uv_index(&self) -> f64 {
        (self.uv * 10.).round() / 10.
    }

    fn dew_point(&self, units: Units) -> f64 {
        match units {
            Units::Metric => self.dewpoint_c,
            Units::Imperial => self.dewpoint_f,
        }
    }

    fn description(&self) -> &str {
        &self.condition.text
    }

    fn icon(&self) -> WeatherConditionIcon {
        // Condition codes: https://www.weatherapi.com/docs/conditions.json
        match self.condition.code {
            // Clear/Sunny
            1000 => WeatherConditionIcon::Clear,
            // Partly cloudy
            1003 => WeatherConditionIcon::PartlyCloudy,
            // Cloudy/Overcast
            1006 | 1009 => WeatherConditionIcon::Cloudy,
            // Mist/Fog
            1030 | 1135 | 1147 => WeatherConditionIcon::Fog,
            // Patchy rain, drizzle, light rain, light sleet
            1063 | 1150 | 1153 | 1180 | 1183 | 1240 | 1249 | 1252 => {
                WeatherConditionIcon::LightShowers
            }
            // Moderate/heavy rain, heavy sleet, heavy snow showers
            1186 | 1189 | 1192 | 1195 | 1243 | 1246 => WeatherConditionIcon::HeavyShowers,
            // Patchy/light snow, ice pellets
            1066 | 1069 | 1072 | 1210 | 1213 | 1216 | 1219 | 1222 | 1225 | 1237 | 1255 => {
                WeatherConditionIcon::LightSnow
            }
            // Blowing/heavy snow, heavy ice pellets
            1114 | 1117 | 1228 | 1231 | 1258 => WeatherConditionIcon::HeavySnow,
            // Thundery outbreaks, thunderstorms
            1087 | 1273 | 1276 | 1279 | 1282 => WeatherConditionIcon::Thunderstorm,
            _ => WeatherConditionIcon::Unknown,
        }
    }
}

#[derive(Debug, serde::Deserialize)]
struct WeatherApiCondition {
    text: String,
    // icon: String,
    code: i32,
}

impl GetWeather for WeatherApi {
    fn get_weather(&self, client: &Client, config: &Config) -> Result<Weather, RustormyError> {
        let request = WeatherApiRequest::new(config);
        let data: WeatherApiResponse = http::get_json(
            client.get(&config.endpoints().weather_api).query(&request),
            http::Op::weather_for(Provider::WeatherApi, config),
        )?;
        match data {
            WeatherApiResponse::Ok(data) => {
                let location = data.location.into();
                let elevation = elevation::get_elevation(client, config, &location);
                Ok(data.current.into_weather(location, elevation, config))
            }
            WeatherApiResponse::Err { error } => Err(RustormyError::ApiReturnedError(format!(
                "{} {}",
                error.code, error.message
            ))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::config_for;
    use test_case::test_case;

    #[test]
    #[allow(clippy::float_cmp)]
    fn test_parse_weather() {
        const DATA: &str = r#"
{
  "location": {
    "name": "Batumi",
    "region": "Ajaria",
    "country": "Georgia",
    "lat": 41.6386,
    "lon": 41.6372,
    "tz_id": "Asia/Tbilisi",
    "localtime_epoch": 1757329198,
    "localtime": "2025-09-08 14:59"
  },
  "current": {
    "last_updated_epoch": 1757328300,
    "last_updated": "2025-09-08 14:45",
    "temp_c": 25.3,
    "temp_f": 77.5,
    "is_day": 1,
    "condition": {
      "text": "Переменная облачность",
      "icon": "//cdn.weatherapi.com/weather/64x64/day/116.png",
      "code": 1003
    },
    "wind_mph": 6.5,
    "wind_kph": 10.4,
    "wind_degree": 257,
    "wind_dir": "WSW",
    "pressure_mb": 1011,
    "pressure_in": 29.85,
    "precip_mm": 0.04,
    "precip_in": 0,
    "humidity": 74,
    "cloud": 50,
    "feelslike_c": 27.4,
    "feelslike_f": 81.2,
    "windchill_c": 23.9,
    "windchill_f": 75.1,
    "heatindex_c": 25.8,
    "heatindex_f": 78.4,
    "dewpoint_c": 19.8,
    "dewpoint_f": 67.7,
    "vis_km": 10,
    "vis_miles": 6,
    "uv": 5.3,
    "gust_mph": 7.5,
    "gust_kph": 12,
    "short_rad": 695.06,
    "diff_rad": 110.35,
    "dni": 1037.04,
    "gti": 294.19
  }
}
        "#;
        let data: WeatherApiResponse = serde_json::from_str(DATA).unwrap();
        let weather = match data {
            WeatherApiResponse::Ok(data) => {
                data.current
                    .into_weather(data.location.into(), None, &Config::default())
            }
            WeatherApiResponse::Err { .. } => panic!("Expected Ok variant"),
        };
        assert_eq!(weather.location.name, "Batumi, Ajaria, Georgia");
        assert_eq!(weather.temperature, 25.3);
        assert_eq!(weather.feels_like, 27.4);
        assert_eq!(weather.humidity, 74);
        assert_eq!(weather.dew_point, 19.8);
        assert_eq!(weather.precipitation, 0.04);
        assert_eq!(weather.pressure, 1011.0);
        assert_eq!(weather.wind_speed, 2.9); // 10.4 kph to m/s rounded to 1 decimal place
        assert_eq!(weather.wind_direction, 257);
        assert_eq!(weather.uv_index, Some(5.3));
        assert_eq!(weather.description, "Переменная облачность");
        assert_eq!(weather.icon, WeatherConditionIcon::PartlyCloudy);
        assert_eq!(weather.is_day, Some(true));
    }

    #[test]
    fn test_weather_api_is_day_zero_means_night() {
        let json = r#"{"is_day":0,"temp_c":10.0,"temp_f":50.0,"condition":{"text":"Clear","code":1000},"wind_mph":5.0,"wind_kph":8.0,"wind_degree":180,"pressure_mb":1013.0,"pressure_in":29.9,"precip_mm":0.0,"precip_in":0.0,"humidity":50,"feelslike_c":9.0,"feelslike_f":48.0,"dewpoint_c":4.0,"dewpoint_f":39.0,"uv":3.0}"#;
        let current: WeatherApiCurrent = serde_json::from_str(json).unwrap();
        assert_eq!(current.is_day, 0);
    }

    #[test_case(&["-c", "Springfield", "--state", "CA"], "Springfield, California, United States")]
    #[test_case(&["-c", "Toronto", "--state", "Ontario"], "Toronto, Ontario")]
    fn query_adds_the_state_and_keeps_the_city_as_typed(args: &[&str], expected: &str) {
        let config = config_for(args);
        assert_eq!(WeatherApiRequest::new(&config).q, expected);
    }

    #[test]
    fn test_parse_error() {
        const DATA: &str = r#"{"error":{"code":1006,"message":"No matching location found."}}"#;
        let data: WeatherApiResponse = serde_json::from_str(DATA).unwrap();
        match data {
            WeatherApiResponse::Err { error } => {
                assert_eq!(error.code, 1006);
                assert_eq!(error.message, "No matching location found.");
            }
            WeatherApiResponse::Ok(_) => panic!("Expected Err variant"),
        }
    }
}
