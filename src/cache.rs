use crate::errors::RustormyError;
use crate::models::{Language, Location, Provider};
use directories::ProjectDirs;
use serde::{Serialize, de::DeserializeOwned};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// File cache of city lookups, one JSON file per geocoder, city and language, and of elevations,
/// one JSON file per coordinates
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

    /// The city goes into the name only as a hash, so any city string maps to a plain file name.
    /// FNV-1a, not `DefaultHasher`, whose output may change between Rust releases.
    fn path(&self, geocoder: Provider, city: &str, language: Language) -> PathBuf {
        let hash = city.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        });
        self.dir.join(format!(
            "geocoding_{geocoder:?}_{}_{hash:016x}.json",
            language.code()
        ))
    }

    /// Cached location, or `None` on a miss; an unreadable entry counts as a miss
    pub fn get(&self, geocoder: Provider, city: &str, language: Language) -> Option<Location> {
        Self::read(&self.path(geocoder, city, language), city)
    }

    /// Cached elevation in meters, or `None` on a miss
    pub fn get_elevation(&self, location: &Location) -> Option<f64> {
        Self::read(&self.elevation_path(location), "elevation")
    }

    fn elevation_path(&self, location: &Location) -> PathBuf {
        self.dir.join(format!(
            "elevation_{}_{}.json",
            location.latitude, location.longitude
        ))
    }

    fn read<T: DeserializeOwned>(cache_path: &Path, label: &str) -> Option<T> {
        let bytes = match std::fs::read(cache_path) {
            Ok(bytes) => bytes,
            Err(e) => {
                if e.kind() != ErrorKind::NotFound {
                    crate::warn!("cache read {} failed: {e}", cache_path.display());
                }
                crate::info!("cache miss \"{label}\"");
                return None;
            }
        };
        match serde_json::from_slice(&bytes) {
            Ok(value) => {
                crate::info!("cache hit \"{label}\"");
                Some(value)
            }
            Err(e) => {
                crate::warn!("cache entry {} is corrupted: {e}", cache_path.display());
                None
            }
        }
    }

    /// Stores the location; failures are logged and otherwise ignored
    pub fn put(&self, geocoder: Provider, city: &str, language: Language, location: &Location) {
        self.write(&self.path(geocoder, city, language), location);
    }

    /// Stores the elevation; failures are logged and otherwise ignored
    pub fn put_elevation(&self, location: &Location, elevation: f64) {
        self.write(&self.elevation_path(location), &elevation);
    }

    fn write<T: Serialize>(&self, cache_path: &Path, value: &T) {
        if let Err(e) = self.write_atomically(cache_path, value) {
            crate::warn!("cache write {} failed: {e}", cache_path.display());
        }
    }

    /// Writes to a unique temp file and renames it over the entry, so readers never see a
    /// partial file
    fn write_atomically<T: Serialize>(&self, cache_path: &Path, value: &T) -> std::io::Result<()> {
        static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

        std::fs::create_dir_all(&self.dir)?;
        let tmp_path = cache_path.with_extension(format!(
            "{}.{}.tmp",
            std::process::id(),
            TMP_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let result = serde_json::to_vec(value)
            .map_err(std::io::Error::other)
            .and_then(|bytes| std::fs::write(&tmp_path, bytes))
            .and_then(|()| std::fs::rename(&tmp_path, cache_path));
        if result.is_err() {
            let _ = std::fs::remove_file(&tmp_path);
        }
        result
    }

    pub fn clear(&self) -> Result<(), RustormyError> {
        if self.dir.exists() {
            std::fs::remove_dir_all(&self.dir)?;
        }
        Ok(())
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn temp_cache(name: &str) -> GeocodingCache {
        let dir = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&dir);
        GeocodingCache { dir }
    }

    fn location(name: &str) -> Location {
        Location {
            name: name.to_string(),
            latitude: 12.34,
            longitude: 56.78,
        }
    }

    #[test]
    #[allow(clippy::float_cmp)]
    fn test_cache_location_and_retrieve() {
        let cache = temp_cache("rustormy_test_cache");
        let city = "Test City";

        cache.put(
            Provider::OpenMeteo,
            city,
            Language::English,
            &location(city),
        );
        let cached = cache
            .get(Provider::OpenMeteo, city, Language::English)
            .expect("cache hit");
        assert_eq!(cached.name, city);
        assert_eq!(cached.latitude, 12.34);
        assert_eq!(cached.longitude, 56.78);

        assert!(
            cache
                .get(Provider::OpenMeteo, "Nonexistent City", Language::English)
                .is_none()
        );
        assert!(
            cache
                .get(Provider::OpenMeteo, city, Language::Spanish)
                .is_none()
        );
        assert!(
            cache
                .get(Provider::OpenWeatherMap, city, Language::English)
                .is_none()
        );

        cache.clear().expect("Failed to clear cache");
    }

    #[test]
    fn file_name_is_stable_across_toolchains() {
        let cache = GeocodingCache {
            dir: PathBuf::from("cache"),
        };
        assert_eq!(
            cache.path(Provider::OpenMeteo, "Paris", Language::English),
            Path::new("cache").join("geocoding_OpenMeteo_en_cbb57d0e13c03ee0.json")
        );
    }

    #[test]
    fn corrupted_entry_is_a_miss_and_gets_overwritten() {
        let cache = temp_cache("rustormy_test_cache_corrupted");
        let city = "Corrupted";
        cache.put(
            Provider::OpenMeteo,
            city,
            Language::English,
            &location(city),
        );
        std::fs::write(
            cache.path(Provider::OpenMeteo, city, Language::English),
            "{not json",
        )
        .unwrap();

        assert!(
            cache
                .get(Provider::OpenMeteo, city, Language::English)
                .is_none()
        );

        cache.put(
            Provider::OpenMeteo,
            city,
            Language::English,
            &location(city),
        );
        assert!(
            cache
                .get(Provider::OpenMeteo, city, Language::English)
                .is_some()
        );
        cache.clear().unwrap();
    }

    #[test]
    fn unwritable_cache_dir_is_ignored() {
        // A regular file where the cache directory should be makes every write fail
        let blocker = std::env::temp_dir().join("rustormy_test_cache_blocker");
        std::fs::write(&blocker, "").unwrap();
        let cache = GeocodingCache {
            dir: blocker.join("cache"),
        };

        cache.put(
            Provider::OpenMeteo,
            "Paris",
            Language::English,
            &location("Paris"),
        );
        assert!(
            cache
                .get(Provider::OpenMeteo, "Paris", Language::English)
                .is_none()
        );
        std::fs::remove_file(blocker).unwrap();
    }

    #[test]
    fn city_with_path_separators_stays_inside_cache_dir() {
        let cache = temp_cache("rustormy_test_cache_separators");
        let city = "../a/b\\c";

        cache.put(
            Provider::OpenMeteo,
            city,
            Language::English,
            &location(city),
        );

        assert_eq!(
            cache
                .get(Provider::OpenMeteo, city, Language::English)
                .map(|l| l.name),
            Some(city.to_string())
        );
        let entries: Vec<_> = std::fs::read_dir(&cache.dir).unwrap().collect();
        assert_eq!(entries.len(), 1);
        assert!(entries[0].as_ref().unwrap().file_type().unwrap().is_file());
        cache.clear().unwrap();
    }

    #[test]
    fn concurrent_writes_never_expose_a_partial_entry() {
        let cache = std::sync::Arc::new(temp_cache("rustormy_test_cache_concurrent"));
        let city = "Concurrent";
        cache.put(
            Provider::OpenMeteo,
            city,
            Language::English,
            &location(city),
        );

        let writers: Vec<_> = (0..4)
            .map(|_| {
                let cache = cache.clone();
                std::thread::spawn(move || {
                    for _ in 0..200 {
                        cache.put(
                            Provider::OpenMeteo,
                            city,
                            Language::English,
                            &location(city),
                        );
                    }
                })
            })
            .collect();
        for _ in 0..800 {
            assert!(
                cache
                    .get(Provider::OpenMeteo, city, Language::English)
                    .is_some()
            );
        }
        for writer in writers {
            writer.join().unwrap();
        }

        assert_eq!(std::fs::read_dir(&cache.dir).unwrap().count(), 1);
        cache.clear().unwrap();
    }
}
