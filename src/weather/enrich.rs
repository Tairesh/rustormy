use crate::config::Config;
use crate::models::Weather;
use crate::weather::openuv::get_uv_index;
use crate::weather::sun;
use chrono::Utc;
use reqwest::blocking::Client;

pub fn enrich(weather: &mut Weather, client: &Client, config: &Config) {
    if weather.is_day.is_none() {
        weather.is_day = Some(sun::is_daytime(&weather.location, Utc::now()));
        crate::info!("enrich: filled is_day from solar altitude");
    }
    if weather.uv_index.is_none() {
        if config.api_keys().open_uv.is_empty() {
            crate::info!("enrich: OpenUV skipped (no api key)");
        } else {
            match get_uv_index(client, config, &weather.location) {
                Ok(Some(uv)) => {
                    weather.uv_index = Some(uv);
                    crate::info!("enrich: fetched UV index from OpenUV");
                }
                Ok(None) => {
                    crate::info!("enrich: OpenUV returned no UV value");
                }
                Err(error) => {
                    crate::warn!("Failed to fetch UV index: {error}");
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mock_server::{MockServer, local_client};
    use crate::models::{Location, WeatherConditionIcon};

    fn make_weather() -> Weather {
        Weather {
            temperature: 0.0,
            feels_like: 0.0,
            humidity: 0,
            dew_point: 0.0,
            precipitation: 0.0,
            pressure: 0.0,
            wind_speed: 0.0,
            wind_direction: 0,
            uv_index: None,
            is_day: None,
            description: String::new(),
            icon: WeatherConditionIcon::Clear,
            location: Location {
                name: String::new(),
                latitude: 0.0,
                longitude: 0.0,
            },
        }
    }

    #[test]
    fn fills_is_day_when_none() {
        let mut weather = make_weather();
        assert!(weather.is_day.is_none());
        let client = Client::new();
        let config = Config::default();
        enrich(&mut weather, &client, &config);
        assert!(weather.is_day.is_some(), "is_day should be populated");
    }

    #[test]
    fn does_not_overwrite_false_is_day_when_set() {
        let mut weather = make_weather();
        weather.is_day = Some(false);
        let client = Client::new();
        let config = Config::default();
        enrich(&mut weather, &client, &config);
        assert_eq!(
            weather.is_day,
            Some(false),
            "is_day should not be overwritten"
        );
    }

    #[test]
    fn does_not_overwrite_true_is_day_when_set() {
        let mut weather = make_weather();
        weather.is_day = Some(true);
        let client = Client::new();
        let config = Config::default();
        enrich(&mut weather, &client, &config);
        assert_eq!(
            weather.is_day,
            Some(true),
            "is_day should not be overwritten"
        );
    }

    #[test]
    fn skips_uv_when_openuv_key_empty() {
        let mut weather = make_weather();
        let client = Client::new();
        let config = Config::default();
        enrich(&mut weather, &client, &config);
        assert_eq!(weather.uv_index, None, "no UV when key is empty");
    }

    fn openuv_config(server: &MockServer) -> Config {
        let mut config = Config::default();
        config.api_keys_mut().open_uv = "fake-key".to_string();
        config.set_endpoints_base(server.url());
        config
    }

    #[test]
    fn fills_uv_from_openuv() {
        let server = MockServer::start(&[(
            "200 OK",
            include_str!("../../tests/data/openuv_response.json"),
        )]);
        let mut weather = make_weather();
        enrich(&mut weather, &local_client(), &openuv_config(&server));
        assert_eq!(weather.uv_index, Some(4.4));
        let requests = server.requests();
        assert_eq!(requests.len(), 1);
        assert!(requests[0].starts_with("GET /open_uv?"), "{requests:?}");
        assert!(
            requests[0].contains("x-access-token: fake-key"),
            "{requests:?}"
        );
    }

    #[test]
    fn does_not_overwrite_uv_when_set() {
        let server = MockServer::start(&[(
            "200 OK",
            include_str!("../../tests/data/openuv_response.json"),
        )]);
        let mut weather = make_weather();
        weather.uv_index = Some(4.2);
        enrich(&mut weather, &local_client(), &openuv_config(&server));
        assert_eq!(weather.uv_index, Some(4.2));
        assert!(server.requests().is_empty(), "OpenUV must not be called");
    }
}
