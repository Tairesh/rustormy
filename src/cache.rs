use crate::errors::RustormyError;
use crate::models::{Language, Location};
use directories::ProjectDirs;
use std::fs::File;
use std::path::PathBuf;

/// File cache of city lookups, one JSON file per city and language
pub struct GeocodingCache {
    dir: PathBuf,
}

impl GeocodingCache {
    /// Cache in the platform-specific user cache directory
    pub fn user() -> Result<Self, RustormyError> {
        let proj_dirs = ProjectDirs::from("", "", "rustormy")
            .ok_or_else(|| RustormyError::CacheFindError("Could not determine cache directory"))?;

        Ok(Self {
            dir: proj_dirs.cache_dir().to_path_buf(),
        })
    }

    fn path(&self, city: &str, language: Language) -> PathBuf {
        self.dir.join(format!(
            "geocoding_{}_{}.json",
            city.replace(' ', "_"),
            language.code()
        ))
    }

    /// Returns Ok(Some(Location)) if found, Ok(None) if not found, or Err on error
    pub fn get(&self, city: &str, language: Language) -> Result<Option<Location>, RustormyError> {
        let cache_path = self.path(city, language);

        if cache_path.exists() {
            let location: Location = serde_json::from_reader(File::open(cache_path)?)?;
            crate::info!("cache hit \"{city}\"");
            Ok(Some(location))
        } else {
            crate::info!("cache miss \"{city}\"");
            Ok(None)
        }
    }

    pub fn put(
        &self,
        city: &str,
        language: Language,
        location: &Location,
    ) -> Result<(), RustormyError> {
        std::fs::create_dir_all(&self.dir)?;
        let file = File::create(self.path(city, language))?;
        serde_json::to_writer(file, location)?;
        Ok(())
    }

    pub fn clear(&self) -> Result<(), RustormyError> {
        if self.dir.exists() {
            std::fs::remove_dir_all(&self.dir)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[allow(clippy::float_cmp)]
    fn test_cache_location_and_retrieve() {
        let cache = GeocodingCache {
            dir: std::env::temp_dir().join("rustormy_test_cache"),
        };
        let city = "Test City";
        let location = Location {
            name: city.to_string(),
            latitude: 12.34,
            longitude: 56.78,
        };

        // Cache the location
        cache
            .put(city, Language::English, &location)
            .expect("Failed to cache location");
        // Retrieve the cached location
        let cached_location = cache
            .get(city, Language::English)
            .expect("Failed to get cached location");
        assert!(cached_location.is_some());
        let cached_location = cached_location.unwrap();
        assert_eq!(cached_location.name, location.name);
        assert_eq!(cached_location.latitude, location.latitude);
        assert_eq!(cached_location.longitude, location.longitude);

        // Check for a non-cached city
        let non_cached = cache
            .get("Nonexistent City", Language::English)
            .expect("Failed to get cached location");
        assert!(non_cached.is_none());

        // Check for a different language cache miss
        let lang_miss = cache
            .get(city, Language::Spanish)
            .expect("Failed to get cached location");
        assert!(lang_miss.is_none());

        // Clean up the test cache file
        cache.clear().expect("Failed to clear cached location");
    }
}
