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
        let place = config
            .place_query()
            .ok_or(RustormyError::NoLocationProvided)?;
        // The cache is an optimization: any failure in it must not fail the lookup
        let cache_slot = if config.use_geocoding_cache() {
            crate::cache::GeocodingCache::user()
                .inspect_err(|e| crate::warn!("geocoding cache unavailable: {e}"))
                .ok()
                .map(|cache| (cache, place.cache_key()))
        } else {
            None
        };
        if let Some((cache, key)) = &cache_slot
            && let Some(location) = cache.get(Self::GEOCODER, key, config.language())
        {
            return Ok(location);
        }
        let location = self.lookup_city(client, config)?;
        if let Some((cache, key)) = &cache_slot {
            cache.put(Self::GEOCODER, key, config.language(), &location);
        }
        Ok(location)
    }
}

mod elevation;
mod enrich;
pub(crate) mod http;
mod openuv;
mod providers;
mod sun;
pub mod tools;

pub use enrich::enrich;
pub use providers::GetWeatherProvider;
