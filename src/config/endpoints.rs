/// URLs of all remote APIs. Not user-configurable: each URL is tied to the parser of its response.
#[derive(Debug)]
pub struct Endpoints {
    pub open_meteo_geocoding: String,
    pub open_meteo_weather: String,
    pub open_meteo_elevation: String,
    pub open_weather_map_geocoding: String,
    pub open_weather_map_weather: String,
    pub world_weather_online: String,
    pub weather_api: String,
    pub weather_bit_geocoding: String,
    pub weather_bit_weather: String,
    pub tomorrow_io: String,
    pub yr: String,
    pub open_uv: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            open_meteo_geocoding: "https://geocoding-api.open-meteo.com/v1/search".to_string(),
            open_meteo_weather: "https://api.open-meteo.com/v1/forecast".to_string(),
            open_meteo_elevation: "https://api.open-meteo.com/v1/elevation".to_string(),
            open_weather_map_geocoding: "https://api.openweathermap.org/geo/1.0/direct".to_string(),
            open_weather_map_weather: "https://api.openweathermap.org/data/2.5/weather".to_string(),
            world_weather_online: "https://api.worldweatheronline.com/premium/v1/weather.ashx"
                .to_string(),
            weather_api: "https://api.weatherapi.com/v1/current.json".to_string(),
            weather_bit_geocoding: "https://api.weatherbit.io/v2.0/geocode".to_string(),
            weather_bit_weather: "https://api.weatherbit.io/v2.0/current".to_string(),
            tomorrow_io: "https://api.tomorrow.io/v4/weather/realtime".to_string(),
            yr: "https://api.met.no/weatherapi/locationforecast/2.0/compact".to_string(),
            open_uv: "https://api.openuv.io/api/v1/uv".to_string(),
        }
    }
}

#[cfg(test)]
impl Endpoints {
    /// Puts every endpoint on one server, at a path equal to the field name.
    pub fn at(base: &str) -> Self {
        Self {
            open_meteo_geocoding: format!("{base}/open_meteo_geocoding"),
            open_meteo_weather: format!("{base}/open_meteo_weather"),
            open_meteo_elevation: format!("{base}/open_meteo_elevation"),
            open_weather_map_geocoding: format!("{base}/open_weather_map_geocoding"),
            open_weather_map_weather: format!("{base}/open_weather_map_weather"),
            world_weather_online: format!("{base}/world_weather_online"),
            weather_api: format!("{base}/weather_api"),
            weather_bit_geocoding: format!("{base}/weather_bit_geocoding"),
            weather_bit_weather: format!("{base}/weather_bit_weather"),
            tomorrow_io: format!("{base}/tomorrow_io"),
            yr: format!("{base}/yr"),
            open_uv: format!("{base}/open_uv"),
        }
    }
}
