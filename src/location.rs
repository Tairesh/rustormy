//! City, state/region and country parsing for geocoding.
//!
//! Two-letter US state codes overlap ISO 3166-1 alpha-2 country codes (`CA`, `DE`,
//! `IN`, …). A query such as `Toronto, CA` therefore stays a country lookup, while
//! `--state CA`, a full state name, a unique state code (`TX`), or `City, ST, US`
//! is treated as a US state.

/// US states and the District of Columbia.
const US_STATES: &[(&str, &str)] = &[
    ("AL", "Alabama"),
    ("AK", "Alaska"),
    ("AZ", "Arizona"),
    ("AR", "Arkansas"),
    ("CA", "California"),
    ("CO", "Colorado"),
    ("CT", "Connecticut"),
    ("DE", "Delaware"),
    ("DC", "District of Columbia"),
    ("FL", "Florida"),
    ("GA", "Georgia"),
    ("HI", "Hawaii"),
    ("ID", "Idaho"),
    ("IL", "Illinois"),
    ("IN", "Indiana"),
    ("IA", "Iowa"),
    ("KS", "Kansas"),
    ("KY", "Kentucky"),
    ("LA", "Louisiana"),
    ("ME", "Maine"),
    ("MD", "Maryland"),
    ("MA", "Massachusetts"),
    ("MI", "Michigan"),
    ("MN", "Minnesota"),
    ("MS", "Mississippi"),
    ("MO", "Missouri"),
    ("MT", "Montana"),
    ("NE", "Nebraska"),
    ("NV", "Nevada"),
    ("NH", "New Hampshire"),
    ("NJ", "New Jersey"),
    ("NM", "New Mexico"),
    ("NY", "New York"),
    ("NC", "North Carolina"),
    ("ND", "North Dakota"),
    ("OH", "Ohio"),
    ("OK", "Oklahoma"),
    ("OR", "Oregon"),
    ("PA", "Pennsylvania"),
    ("RI", "Rhode Island"),
    ("SC", "South Carolina"),
    ("SD", "South Dakota"),
    ("TN", "Tennessee"),
    ("TX", "Texas"),
    ("UT", "Utah"),
    ("VT", "Vermont"),
    ("VA", "Virginia"),
    ("WA", "Washington"),
    ("WV", "West Virginia"),
    ("WI", "Wisconsin"),
    ("WY", "Wyoming"),
];

/// US state codes that are also ISO 3166-1 alpha-2 country codes.
const AMBIGUOUS_STATE_CODES: &[&str] = &[
    "CA", "DE", "ID", "IN", "LA", "MA", "MD", "ME", "MO", "MS", "MT", "NC", "NE", "PA", "SC", "SD",
    "TN", "VA",
];

/// Resolved city lookup: original text plus optional region and country.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaceQuery {
    raw: String,
    city: String,
    region: Option<String>,
    region_code: Option<String>,
    country: Option<String>,
    disambiguated: bool,
}

impl PlaceQuery {
    /// Parse `city` and an optional `--state` / config `state` value.
    #[must_use]
    pub fn parse(city: &str, state: Option<&str>) -> Self {
        let raw = city.trim().to_string();
        let parts = split_parts(&raw);
        let explicit_state = state.map(str::trim).filter(|value| !value.is_empty());

        if let Some(state) = explicit_state {
            return Self::from_explicit_state(&raw, &parts, state);
        }
        Self::from_city_parts(&raw, &parts)
    }

    fn from_explicit_state(raw: &str, parts: &[&str], state: &str) -> Self {
        let city = parts
            .first()
            .copied()
            .filter(|part| !part.is_empty())
            .unwrap_or(raw)
            .to_string();
        if let Some((code, name)) = us_state(state) {
            return Self {
                raw: raw.to_string(),
                city,
                region: Some(name.to_string()),
                region_code: Some(code.to_string()),
                country: Some("US".to_string()),
                disambiguated: true,
            };
        }
        let country = country_from_parts(parts);
        Self {
            raw: raw.to_string(),
            city,
            region: Some(state.to_string()),
            region_code: None,
            country,
            disambiguated: true,
        }
    }

    fn from_city_parts(raw: &str, parts: &[&str]) -> Self {
        match parts {
            [city, region, country, ..] if is_us_country(country) => {
                Self::us_or_region(raw, city, region, true)
            }
            [city, second] => {
                if unique_us_state_code(second).is_some()
                    || (us_state_name(second).is_some() && !is_ambiguous_region_name(second))
                {
                    Self::us_or_region(raw, city, second, true)
                } else {
                    Self::passthrough(raw)
                }
            }
            _ => Self::passthrough(raw),
        }
    }

    fn us_or_region(raw: &str, city: &str, region: &str, disambiguated: bool) -> Self {
        if let Some((code, name)) = us_state(region) {
            return Self {
                raw: raw.to_string(),
                city: city.to_string(),
                region: Some(name.to_string()),
                region_code: Some(code.to_string()),
                country: Some("US".to_string()),
                disambiguated,
            };
        }
        Self {
            raw: raw.to_string(),
            city: city.to_string(),
            region: Some(region.to_string()),
            region_code: None,
            country: Some("US".to_string()),
            disambiguated,
        }
    }

    fn passthrough(raw: &str) -> Self {
        Self {
            raw: raw.to_string(),
            city: raw.to_string(),
            region: None,
            region_code: None,
            country: None,
            disambiguated: false,
        }
    }

    /// City name sent to geocoders that search by place name.
    #[must_use]
    pub fn city(&self) -> &str {
        if self.disambiguated {
            &self.city
        } else {
            &self.raw
        }
    }

    /// Whether rustormy resolved a state/region instead of forwarding the raw query.
    #[must_use]
    pub fn disambiguated(&self) -> bool {
        self.disambiguated
    }

    /// Free-text query for `WeatherAPI`, World Weather Online and Tomorrow.io.
    #[must_use]
    pub fn free_text(&self) -> String {
        if !self.disambiguated {
            return self.raw.clone();
        }
        match (&self.region, self.country.as_deref()) {
            (Some(region), Some("US")) => format!("{}, {region}, United States", self.city),
            (Some(region), Some(country)) => format!("{}, {region}, {country}", self.city),
            (Some(region), None) => format!("{}, {region}", self.city),
            (None, Some(country)) => format!("{}, {country}", self.city),
            (None, None) => self.city.clone(),
        }
    }

    /// `OpenWeatherMap` `q` value: `city,state,country` when a US state is known.
    #[must_use]
    pub fn owm_query(&self) -> String {
        if !self.disambiguated {
            return self.raw.clone();
        }
        match (
            self.region_code.as_deref(),
            self.region.as_deref(),
            self.country.as_deref(),
        ) {
            (Some(code), _, Some(country)) => format!("{},{code},{country}", self.city),
            (_, Some(region), Some(country)) => format!("{},{region},{country}", self.city),
            (_, Some(region), None) => format!("{},{region}", self.city),
            (_, None, Some(country)) => format!("{},{country}", self.city),
            _ => self.city.clone(),
        }
    }

    /// `Weatherbit` `city` parameter.
    #[must_use]
    pub fn weatherbit_city(&self) -> &str {
        self.city()
    }

    /// `Weatherbit` `state` parameter: US postal code when known, otherwise the region name.
    #[must_use]
    pub fn weatherbit_state(&self) -> Option<&str> {
        if !self.disambiguated {
            return None;
        }
        self.region_code.as_deref().or(self.region.as_deref())
    }

    /// `Weatherbit` `country` parameter.
    #[must_use]
    pub fn weatherbit_country(&self) -> Option<&str> {
        if self.disambiguated {
            self.country.as_deref()
        } else {
            None
        }
    }

    /// Cache key: distinct cities that share a name must not share a cache entry.
    #[must_use]
    pub fn cache_key(&self) -> String {
        if self.disambiguated {
            self.free_text()
        } else {
            self.raw.clone()
        }
    }

    /// Label used in `City not found` errors.
    #[must_use]
    pub fn label(&self) -> String {
        self.cache_key()
    }

    /// How many `Open-Meteo` geocoding hits to request.
    #[must_use]
    pub fn geocode_count(&self) -> u8 {
        if self.disambiguated { 10 } else { 1 }
    }

    /// Whether a geocoder hit matches the requested region and country.
    #[must_use]
    pub fn matches_hit(
        &self,
        admin1: Option<&str>,
        country: Option<&str>,
        country_code: Option<&str>,
    ) -> bool {
        if !self.disambiguated {
            return true;
        }
        if let Some(wanted_country) = self.country.as_deref()
            && !country_matches(wanted_country, country, country_code)
        {
            return false;
        }
        if let Some(wanted_region) = self.region.as_deref() {
            return admin1.is_some_and(|value| {
                region_matches(wanted_region, self.region_code.as_deref(), value)
            });
        }
        true
    }
}

fn split_parts(value: &str) -> Vec<&str> {
    value
        .split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect()
}

fn country_from_parts(parts: &[&str]) -> Option<String> {
    match parts {
        [_, _, country, ..] => Some(normalize_country(country)),
        [_, second] if looks_like_country_code(second) && us_state(second).is_none() => {
            Some(second.to_ascii_uppercase())
        }
        [_, second] if is_us_country(second) => Some("US".to_string()),
        _ => None,
    }
}

fn normalize_country(country: &str) -> String {
    if is_us_country(country) {
        "US".to_string()
    } else if looks_like_country_code(country) {
        country.to_ascii_uppercase()
    } else {
        country.to_string()
    }
}

fn us_state(value: &str) -> Option<(&'static str, &'static str)> {
    us_state_code(value).or_else(|| us_state_name(value))
}

fn us_state_code(value: &str) -> Option<(&'static str, &'static str)> {
    let code = value.trim();
    if code.len() != 2 {
        return None;
    }
    US_STATES
        .iter()
        .copied()
        .find(|(state_code, _)| state_code.eq_ignore_ascii_case(code))
}

fn us_state_name(value: &str) -> Option<(&'static str, &'static str)> {
    let name = value.trim();
    US_STATES
        .iter()
        .copied()
        .find(|(_, state_name)| state_name.eq_ignore_ascii_case(name))
}

/// US state names that are also country names.
fn is_ambiguous_region_name(value: &str) -> bool {
    value.trim().eq_ignore_ascii_case("Georgia")
}

fn unique_us_state_code(value: &str) -> Option<(&'static str, &'static str)> {
    let (code, name) = us_state_code(value)?;
    (!AMBIGUOUS_STATE_CODES
        .iter()
        .any(|ambiguous| ambiguous.eq_ignore_ascii_case(code)))
    .then_some((code, name))
}

fn is_us_country(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "us" | "usa" | "u.s." | "u.s.a." | "united states" | "united states of america"
    )
}

fn looks_like_country_code(value: &str) -> bool {
    value.len() == 2 && value.chars().all(|c| c.is_ascii_alphabetic())
}

fn country_matches(wanted: &str, country: Option<&str>, country_code: Option<&str>) -> bool {
    if is_us_country(wanted) {
        return country_code.is_some_and(|code| code.eq_ignore_ascii_case("US"))
            || country.is_some_and(is_us_country);
    }
    country_code.is_some_and(|code| code.eq_ignore_ascii_case(wanted))
        || country.is_some_and(|name| name.eq_ignore_ascii_case(wanted))
}

fn region_matches(wanted: &str, wanted_code: Option<&str>, admin1: &str) -> bool {
    admin1.eq_ignore_ascii_case(wanted)
        || wanted_code.is_some_and(|code| admin1.eq_ignore_ascii_case(code))
}

#[cfg(test)]
mod tests {
    use super::*;
    use test_case::test_case;

    #[test]
    fn explicit_state_code_is_california_not_canada() {
        let place = PlaceQuery::parse("Springfield", Some("CA"));
        assert!(place.disambiguated());
        assert_eq!(place.city(), "Springfield");
        assert_eq!(place.free_text(), "Springfield, California, United States");
        assert_eq!(place.owm_query(), "Springfield,CA,US");
        assert_eq!(place.weatherbit_city(), "Springfield");
        assert_eq!(place.weatherbit_state(), Some("CA"));
        assert_eq!(place.weatherbit_country(), Some("US"));
    }

    #[test]
    fn explicit_full_state_name() {
        let place = PlaceQuery::parse("Springfield", Some("California"));
        assert_eq!(place.free_text(), "Springfield, California, United States");
        assert_eq!(place.owm_query(), "Springfield,CA,US");
    }

    #[test]
    fn city_with_full_state_name_is_disambiguated() {
        let place = PlaceQuery::parse("Springfield, California", None);
        assert_eq!(place.city(), "Springfield");
        assert_eq!(place.free_text(), "Springfield, California, United States");
    }

    #[test]
    fn unique_state_code_in_city_is_expanded() {
        let place = PlaceQuery::parse("Austin, TX", None);
        assert_eq!(place.free_text(), "Austin, Texas, United States");
        assert_eq!(place.owm_query(), "Austin,TX,US");
    }

    #[test_case("Springfield, CA, US")]
    #[test_case("Springfield, CA, USA")]
    #[test_case("Springfield, California, United States")]
    #[test_case("Springfield, ca, usa")]
    fn city_state_us_forms(query: &str) {
        let place = PlaceQuery::parse(query, None);
        assert!(place.disambiguated(), "{query}");
        assert_eq!(place.city(), "Springfield");
        assert_eq!(place.free_text(), "Springfield, California, United States");
        assert_eq!(place.owm_query(), "Springfield,CA,US");
    }

    #[test_case("Toronto, CA")]
    #[test_case("Berlin, DE")]
    #[test_case("Hyderabad, IN")]
    #[test_case("Jakarta, ID")]
    #[test_case("Vientiane, LA")]
    #[test_case("Casablanca, MA")]
    #[test_case("Chisinau, MD")]
    #[test_case("Podgorica, ME")]
    #[test_case("Macau, MO")]
    #[test_case("Plymouth, MS")]
    #[test_case("Valletta, MT")]
    #[test_case("Noumea, NC")]
    #[test_case("Niamey, NE")]
    #[test_case("Panama City, PA")]
    #[test_case("Victoria, SC")]
    #[test_case("Khartoum, SD")]
    #[test_case("Tunis, TN")]
    #[test_case("Vatican City, VA")]
    fn ambiguous_code_without_us_country_is_left_unchanged(query: &str) {
        let place = PlaceQuery::parse(query, None);
        assert!(!place.disambiguated(), "{query}");
        assert_eq!(place.free_text(), query);
        assert_eq!(place.owm_query(), query);
        assert_eq!(place.city(), query);
        assert_eq!(place.weatherbit_state(), None);
        assert_eq!(place.weatherbit_country(), None);
        assert_eq!(place.geocode_count(), 1);
    }

    #[test]
    fn springfield_ca_without_state_flag_stays_raw() {
        let place = PlaceQuery::parse("Springfield, CA", None);
        assert!(!place.disambiguated());
        assert_eq!(place.free_text(), "Springfield, CA");
    }

    #[test]
    fn explicit_state_overrides_ambiguous_city_suffix() {
        let place = PlaceQuery::parse("Springfield, CA", Some("Illinois"));
        assert_eq!(place.city(), "Springfield");
        assert_eq!(place.free_text(), "Springfield, Illinois, United States");
    }

    #[test]
    fn international_city_country_name_is_unchanged() {
        for query in ["Paris, France", "London", "Da Nang", "Tbilisi, Georgia"] {
            let place = PlaceQuery::parse(query, None);
            assert!(!place.disambiguated(), "{query}");
            assert_eq!(place.free_text(), query);
        }
    }

    #[test]
    fn georgia_with_us_country_is_the_state() {
        let place = PlaceQuery::parse("Atlanta, Georgia, US", None);
        assert_eq!(place.free_text(), "Atlanta, Georgia, United States");
        assert_eq!(place.owm_query(), "Atlanta,GA,US");
    }

    #[test]
    fn explicit_georgia_state_is_the_us_state() {
        let place = PlaceQuery::parse("Atlanta", Some("Georgia"));
        assert_eq!(place.free_text(), "Atlanta, Georgia, United States");
    }

    #[test]
    fn non_us_region_from_state_flag() {
        let place = PlaceQuery::parse("Toronto", Some("Ontario"));
        assert!(place.disambiguated());
        assert_eq!(place.free_text(), "Toronto, Ontario");
        assert_eq!(place.owm_query(), "Toronto,Ontario");
        assert_eq!(place.weatherbit_state(), Some("Ontario"));
        assert_eq!(place.weatherbit_country(), None);
    }

    #[test]
    fn cache_key_distinguishes_states() {
        let california = PlaceQuery::parse("Springfield", Some("CA"));
        let illinois = PlaceQuery::parse("Springfield", Some("IL"));
        assert_ne!(california.cache_key(), illinois.cache_key());
        assert_eq!(
            PlaceQuery::parse("Springfield", None).cache_key(),
            "Springfield"
        );
    }

    #[test]
    fn matches_open_meteo_admin1() {
        let place = PlaceQuery::parse("Springfield", Some("CA"));
        assert!(place.matches_hit(Some("California"), Some("United States"), Some("US")));
        assert!(!place.matches_hit(Some("Illinois"), Some("United States"), Some("US")));
        assert!(!place.matches_hit(Some("California"), Some("Canada"), Some("CA")));
        assert!(place.matches_hit(Some("CA"), Some("United States"), Some("US")));
    }

    #[test]
    fn undisambiguated_query_matches_any_hit() {
        let place = PlaceQuery::parse("Toronto, CA", None);
        assert!(place.matches_hit(Some("Nova Scotia"), Some("Canada"), Some("CA")));
    }

    #[test]
    fn empty_state_is_ignored() {
        let place = PlaceQuery::parse("London", Some("  "));
        assert!(!place.disambiguated());
        assert_eq!(place.free_text(), "London");
    }

    #[test]
    fn every_ambiguous_code_is_a_real_us_state() {
        for code in AMBIGUOUS_STATE_CODES {
            assert!(
                us_state_code(code).is_some(),
                "{code} is not a US state code"
            );
            assert!(unique_us_state_code(code).is_none(), "{code}");
        }
    }

    #[test]
    fn unique_codes_are_not_in_the_ambiguous_list() {
        assert!(unique_us_state_code("TX").is_some());
        assert!(unique_us_state_code("NY").is_some());
        assert!(unique_us_state_code("IL").is_some());
        assert!(unique_us_state_code("WA").is_some());
    }
}
