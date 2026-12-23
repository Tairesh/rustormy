use super::http;
use crate::cache::GeocodingCache;
use crate::config::Config;
use crate::errors::RustormyError;
use crate::models::Location;
use reqwest::blocking::Client;

#[derive(Debug, serde::Serialize)]
struct ElevationRequest {
    latitude: f64,
    longitude: f64,
}

#[derive(Debug, serde::Deserialize)]
struct ElevationResponse {
    elevation: Vec<f64>,
}

/// Elevation of `location` in meters from the Open-Meteo Elevation API (no API key needed).
/// It only corrects the pressure, so a failure is a warning, not an error.
/// Cached together with the geocoding, under the same `use_geocoding_cache` option.
pub fn get_elevation(client: &Client, config: &Config, location: &Location) -> Option<f64> {
    let cache = config
        .use_geocoding_cache()
        .then(GeocodingCache::user)
        .and_then(|cache| {
            cache
                .inspect_err(|e| crate::warn!("elevation cache unavailable: {e}"))
                .ok()
        });
    get_elevation_with(cache.as_ref(), client, config, location)
}

fn get_elevation_with(
    cache: Option<&GeocodingCache>,
    client: &Client,
    config: &Config,
    location: &Location,
) -> Option<f64> {
    if let Some(elevation) = cache.and_then(|cache| cache.get_elevation(location)) {
        return Some(elevation);
    }
    let response: Result<ElevationResponse, RustormyError> = http::get_json(
        client
            .get(&config.endpoints().open_meteo_elevation)
            .query(&ElevationRequest {
                latitude: location.latitude,
                longitude: location.longitude,
            }),
        http::Op::elevation_at(location),
    );
    let elevation = match response {
        Ok(response) => response.elevation.first().copied(),
        Err(error) => {
            crate::warn!("Failed to fetch elevation: {error}");
            None
        }
    };
    match (elevation, cache) {
        (Some(elevation), Some(cache)) => cache.put_elevation(location, elevation),
        (None, _) => crate::warn!("Elevation is unknown, showing the sea level pressure"),
        _ => {}
    }
    elevation
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::tests::temp_cache;
    use crate::mock_server::{MockServer, local_client};

    #[test]
    fn elevation_is_requested_once_per_place_and_failures_are_not_cached() {
        let cache = temp_cache("rustormy_test_cache_elevation");
        let server = MockServer::start(&[
            ("503 Service Unavailable", "{}"),
            ("200 OK", r#"{"elevation":[433.0]}"#),
            ("200 OK", r#"{"elevation":[-427.0]}"#),
        ]);
        let mut config = Config::default();
        config.set_endpoints_base(server.url());
        let get = |lat, lon| {
            let location = Location::new("Test".to_string(), lat, lon);
            get_elevation_with(Some(&cache), &local_client(), &config, &location)
        };

        assert_eq!(get(41.725, 44.791), None);
        assert_eq!(get(41.725, 44.791), Some(433.0));
        assert_eq!(get(41.725, 44.791), Some(433.0));
        assert_eq!(get(31.5, 35.5), Some(-427.0));
        assert_eq!(server.requests().len(), 3);
        cache.clear().unwrap();
    }
}
