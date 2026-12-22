use crate::config::Config;
use crate::errors::RustormyError;
use crate::models::{Location, Provider, Weather};
use enum_dispatch::enum_dispatch;
use reqwest::blocking::Client;

#[enum_dispatch]
pub trait GetWeather {
    fn get_weather(&self, client: &Client, config: &Config) -> Result<Weather, RustormyError>;
}

pub trait LookUpCity {
    /// Provider whose geocoding API `lookup_city` calls; part of the cache key
    const GEOCODER: Provider;

    fn lookup_city(&self, client: &Client, config: &Config) -> Result<Location, RustormyError>;

    fn get_location(&self, client: &Client, config: &Config) -> Result<Location, RustormyError> {
        match (config.coordinates(), config.city()) {
            (Some((lat, lon)), _) => Ok(Location {
                name: config.location_name(),
                latitude: lat,
                longitude: lon,
            }),
            (None, Some(city)) if !city.is_empty() => self.lookup_city_cached(client, config),
            _ => Err(RustormyError::NoLocationProvided),
        }
    }

    fn lookup_city_cached(
        &self,
        client: &Client,
        config: &Config,
    ) -> Result<Location, RustormyError> {
        config.city().ok_or(RustormyError::NoLocationProvided)?;
        let cache_key = config.geocode_cache_key();
        // The cache is an optimization: any failure in it must not fail the lookup
        let cache = if config.use_geocoding_cache() {
            crate::cache::GeocodingCache::user()
                .inspect_err(|e| crate::warn!("geocoding cache unavailable: {e}"))
                .ok()
        } else {
            None
        };
        if let Some(location) = cache
            .as_ref()
            .and_then(|cache| cache.get(Self::GEOCODER, &cache_key, config.language()))
        {
            return Ok(location);
        }
        let location = self.lookup_city(client, config)?;
        if let Some(cache) = &cache {
            cache.put(Self::GEOCODER, &cache_key, config.language(), &location);
        }
        Ok(location)
    }
}

mod enrich;
pub(crate) mod http;
mod openuv;
mod providers;
mod sun;
pub mod tools;

pub use enrich::enrich;
pub use providers::GetWeatherProvider;
