//! The city query plus an optional `--state` / config `state`.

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

/// A US state: postal code and full English name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UsState {
    pub code: &'static str,
    pub name: &'static str,
}

/// The city and its optional `state`. Each provider turns it into its own query format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaceQuery<'a> {
    /// No `state`: the city goes to the provider as typed.
    City(&'a str),
    /// `state` is a US state code or name.
    Us { city: &'a str, state: UsState },
    /// `state` is any other region, such as `Ontario`.
    Regional { city: &'a str, region: &'a str },
}

impl<'a> PlaceQuery<'a> {
    /// `state` must already be trimmed and non-empty.
    #[must_use]
    pub fn parse(city: &'a str, state: Option<&'a str>) -> Self {
        let city = city.trim();
        // `City, ST, US`, or `City, ST` with `state = "US"`, names the US state outright
        let in_us = match state {
            Some(state) if is_us(state) => Some(city),
            Some(_) => None,
            None => city
                .rsplit_once(',')
                .filter(|(_, country)| is_us(country.trim()))
                .map(|(rest, _)| rest),
        };
        if let Some((name, code)) = in_us.and_then(|rest| rest.rsplit_once(','))
            && let Some(state) = us_state(code.trim())
        {
            return Self::Us {
                city: name.trim(),
                state,
            };
        }
        match state {
            None => Self::City(city),
            Some(region) => match us_state(region) {
                Some(state) => Self::Us { city, state },
                None => Self::Regional { city, region },
            },
        }
    }

    /// The place as one string, such as `Springfield, California, United States`: the query for
    /// providers that take one string, and the label in `City not found` errors.
    #[must_use]
    pub fn free_text(self) -> String {
        match self {
            Self::City(city) => city.to_string(),
            Self::Us { city, state } => format!("{city}, {}, United States", state.name),
            Self::Regional { city, region } => format!("{city}, {region}"),
        }
    }

    /// Geocoding cache key: `--state CA` and `--state California` share an entry, and
    /// `Toronto, Ontario` typed as the city does not share one with `--state Ontario`.
    #[must_use]
    pub fn cache_key(self) -> String {
        match self {
            Self::City(city) => city.to_string(),
            Self::Us { city, state } => format!("{city}|{}|US", state.code),
            Self::Regional { city, region } => format!("{city}|{region}"),
        }
    }
}

pub(crate) fn is_us(value: &str) -> bool {
    ["US", "USA", "United States", "United States of America"]
        .iter()
        .any(|name| name.eq_ignore_ascii_case(value))
}

fn us_state(value: &str) -> Option<UsState> {
    US_STATES
        .iter()
        .find(|(code, name)| code.eq_ignore_ascii_case(value) || name.eq_ignore_ascii_case(value))
        .map(|&(code, name)| UsState { code, name })
}

#[cfg(test)]
mod tests {
    use super::*;
    use test_case::test_case;

    const SPRINGFIELD_CALIFORNIA: PlaceQuery = PlaceQuery::Us {
        city: "Springfield",
        state: UsState {
            code: "CA",
            name: "California",
        },
    };

    #[test_case("CA")]
    #[test_case("ca")]
    #[test_case("California")]
    #[test_case("california")]
    fn us_state_code_or_name(state: &str) {
        let place = PlaceQuery::parse("Springfield", Some(state));
        assert_eq!(place, SPRINGFIELD_CALIFORNIA);
        assert_eq!(place.free_text(), "Springfield, California, United States");
    }

    #[test_case("Springfield, CA, US", None)]
    #[test_case("Springfield, California, USA", None)]
    #[test_case("Springfield, ca, united states", None)]
    #[test_case("Springfield, CA", Some("US"))]
    fn us_marker_makes_the_city_suffix_a_state(city: &str, state: Option<&str>) {
        assert_eq!(PlaceQuery::parse(city, state), SPRINGFIELD_CALIFORNIA);
    }

    #[test_case("Toronto, ON, US")]
    #[test_case("Springfield, CA, Canada")]
    fn suffix_that_is_not_a_us_state_goes_as_typed(city: &str) {
        assert_eq!(PlaceQuery::parse(city, None), PlaceQuery::City(city));
    }

    #[test]
    fn other_state_is_a_region() {
        let place = PlaceQuery::parse("Toronto", Some("Ontario"));
        assert_eq!(
            place,
            PlaceQuery::Regional {
                city: "Toronto",
                region: "Ontario",
            }
        );
        assert_eq!(place.free_text(), "Toronto, Ontario");
    }

    #[test_case("London")]
    #[test_case("Toronto, CA")]
    #[test_case("Springfield, California")]
    #[test_case("Perth, WA")]
    fn city_without_state_goes_as_typed(city: &str) {
        let place = PlaceQuery::parse(city, None);
        assert_eq!(place, PlaceQuery::City(city));
        assert_eq!(place.free_text(), city);
        assert_eq!(place.cache_key(), city);
    }

    #[test]
    fn cache_key_tells_states_apart() {
        let key = |city, state| PlaceQuery::parse(city, state).cache_key();
        assert_eq!(
            key("Springfield", Some("CA")),
            key("Springfield", Some("California"))
        );
        assert_ne!(
            key("Springfield", Some("CA")),
            key("Springfield", Some("IL"))
        );
        assert_ne!(
            key("Toronto, Ontario", None),
            key("Toronto", Some("Ontario"))
        );
    }
}
