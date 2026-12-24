//! Shared checks of every provider's readings; HTTP errors and malformed bodies are in `app::tests`.
//! A new provider adds its fixtures to `tests/data/conformance` and its arm to each `match` here.

use super::tests::{COORDINATES, ELEVATION, OK, PROVIDERS, mock_app};
use crate::errors::RustormyError;
use crate::mock_server::MockServer;
use crate::models::{Provider, Units, Weather};
use crate::weather::{GetWeather, GetWeatherProvider};
use serde_json::{Value, json};

const UNITS: [Units; 2] = [Units::Metric, Units::Imperial];

/// Field name, its value in a reading, and `(expected, tolerance)` in metric and imperial.
type Field = (&'static str, fn(&Weather) -> f64, (f64, f64), (f64, f64));

#[rustfmt::skip]
const REFERENCE: [Field; 7] = [
    ("temperature", |w| w.temperature, (20.0, 0.01), (68.0, 0.01)),
    ("feels_like", |w| w.feels_like, (12.8, 0.5), (55.04, 0.5)),
    ("dew_point", |w| w.dew_point, (9.3, 0.1), (48.7, 0.1)),
    ("wind_speed", |w| w.wind_speed, (10.0, 0.01), (22.4, 0.5)),
    ("pressure", |w| w.pressure, (950.0, 0.01), (28.05, 0.015)),
    ("precipitation", |w| w.precipitation, (12.7, 0.05), (0.5, 0.005)),
    ("humidity", |w| f64::from(w.humidity), (50.0, 0.0), (50.0, 0.0)),
];

macro_rules! fixture {
    ($name:literal) => {
        include_str!(concat!("../../tests/data/conformance/", $name, ".json"))
    };
}

/// Weather response of `provider`. Only the APIs asked for units in the request have two.
fn weather_body(provider: Provider, units: Units) -> &'static str {
    let by_units = |metric, imperial| match units {
        Units::Metric => metric,
        Units::Imperial => imperial,
    };
    match provider {
        Provider::OpenMeteo => by_units(
            fixture!("open_meteo_weather"),
            fixture!("open_meteo_weather_imperial"),
        ),
        Provider::OpenWeatherMap => by_units(
            fixture!("open_weather_map_weather"),
            fixture!("open_weather_map_weather_imperial"),
        ),
        Provider::WeatherBit => by_units(
            fixture!("weather_bit_weather"),
            fixture!("weather_bit_weather_imperial"),
        ),
        Provider::TomorrowIo => by_units(fixture!("tomorrow_io"), fixture!("tomorrow_io_imperial")),
        Provider::WeatherApi => fixture!("weather_api"),
        Provider::WorldWeatherOnline => fixture!("world_weather_online"),
        Provider::Yr => fixture!("yr"),
    }
}

/// Query parameters of the weather request that select the units.
fn unit_params(provider: Provider, units: Units) -> &'static [&'static str] {
    match (provider, units) {
        (Provider::OpenMeteo, Units::Metric) => &[
            "temperature_unit=celsius",
            "wind_speed_unit=ms",
            "precipitation_unit=mm",
        ],
        (Provider::OpenMeteo, Units::Imperial) => &[
            "temperature_unit=fahrenheit",
            "wind_speed_unit=mph",
            "precipitation_unit=inch",
        ],
        (Provider::OpenWeatherMap | Provider::TomorrowIo, Units::Metric) => &["units=metric"],
        (Provider::OpenWeatherMap | Provider::TomorrowIo, Units::Imperial) => &["units=imperial"],
        (Provider::WeatherBit, Units::Metric) => &["units=M"],
        (Provider::WeatherBit, Units::Imperial) => &["units=I"],
        (Provider::WeatherApi | Provider::WorldWeatherOnline | Provider::Yr, _) => &[],
    }
}

fn humidity_field(provider: Provider) -> &'static str {
    match provider {
        Provider::OpenMeteo => "/current/relative_humidity_2m",
        Provider::OpenWeatherMap => "/main/humidity",
        Provider::WorldWeatherOnline => "/data/current_condition/0/humidity",
        Provider::WeatherApi => "/current/humidity",
        Provider::WeatherBit => "/data/0/rh",
        Provider::TomorrowIo => "/data/values/humidity",
        Provider::Yr => "/properties/timeseries/0/data/instant/details/relative_humidity",
    }
}

/// Temperature, wind, pressure and precipitation fields the provider can't do without.
/// `OpenWeatherMap` and Yr treat precipitation as optional.
fn required_fields(provider: Provider) -> &'static [&'static str] {
    match provider {
        Provider::OpenMeteo => &[
            "/current/temperature_2m",
            "/current/wind_speed_10m",
            "/current/surface_pressure",
            "/current/precipitation",
            "/current/interval",
        ],
        Provider::OpenWeatherMap => &["/main/temp", "/wind/speed", "/main/pressure"],
        Provider::WorldWeatherOnline => &[
            "/data/current_condition/0/temp_C",
            "/data/current_condition/0/windspeedKmph",
            "/data/current_condition/0/pressure",
            "/data/current_condition/0/precipMM",
        ],
        Provider::WeatherApi => &[
            "/current/temp_c",
            "/current/wind_kph",
            "/current/pressure_mb",
            "/current/precip_mm",
        ],
        Provider::WeatherBit => &[
            "/data/0/temp",
            "/data/0/wind_spd",
            "/data/0/pres",
            "/data/0/precip",
        ],
        Provider::TomorrowIo => &[
            "/data/values/temperature",
            "/data/values/windSpeed",
            "/data/values/pressureSurfaceLevel",
            "/data/values/rainIntensity",
            "/data/values/sleetIntensity",
            "/data/values/snowIntensity",
            "/data/values/freezingRainIntensity",
        ],
        Provider::Yr => &[
            "/properties/timeseries/0/data/instant/details/air_temperature",
            "/properties/timeseries/0/data/instant/details/wind_speed",
            "/properties/timeseries/0/data/instant/details/air_pressure_at_sea_level",
        ],
    }
}

/// `body` with the field at `pointer` replaced by `value`, or removed without one.
fn edit(body: &str, pointer: &str, value: Option<&Value>) -> String {
    let mut json: Value = serde_json::from_str(body).unwrap();
    let (parent, key) = pointer.rsplit_once('/').unwrap();
    let object = json
        .pointer_mut(parent)
        .and_then(Value::as_object_mut)
        .unwrap_or_else(|| panic!("no object at {parent}"));
    let old = match value {
        Some(value) => object.insert(key.to_string(), value.clone()),
        None => object.remove(key),
    };
    assert!(old.is_some(), "no field at {pointer}");
    json.to_string()
}

/// Reading of `provider` answered with `body`, and the head of its first request.
fn fetch(
    provider: Provider,
    units: Units,
    location: &[&str],
    body: &str,
) -> (Result<Weather, RustormyError>, String) {
    let units = match units {
        Units::Metric => "metric",
        Units::Imperial => "imperial",
    };
    let mut responses = vec![(OK, body)];
    // Asked for after the weather, to bring the pressure to the ground
    if matches!(
        provider,
        Provider::WorldWeatherOnline | Provider::WeatherApi
    ) {
        responses.push((OK, ELEVATION.1));
    }
    let server = MockServer::start(&responses);
    let app = mock_app(&server, &[provider], &[location, &["-u", units]].concat());
    let result = GetWeatherProvider::new(provider).get_weather(&app.client, &app.config);
    (result, server.requests().remove(0))
}

/// Metric reading by coordinates.
fn read(provider: Provider, body: &str) -> Result<Weather, RustormyError> {
    fetch(provider, Units::Metric, COORDINATES, body).0
}

#[test]
fn every_provider_reports_the_reference_weather() {
    for provider in PROVIDERS {
        for units in UNITS {
            let body = weather_body(provider, units);
            let (result, request) = fetch(provider, units, COORDINATES, body);
            let weather = result.unwrap_or_else(|error| panic!("{provider:?} {units:?}: {error}"));
            for (field, value, metric, imperial) in REFERENCE {
                let (expected, tolerance) = match units {
                    Units::Metric => metric,
                    Units::Imperial => imperial,
                };
                let actual = value(&weather);
                assert!(
                    (actual - expected).abs() <= tolerance,
                    "{provider:?} {units:?} {field}: {actual}, expected {expected}"
                );
            }
            for &param in unit_params(provider, units) {
                assert!(
                    request.split([' ', '?', '&']).any(|part| part == param),
                    "{provider:?} {units:?} {param}: {request}"
                );
            }
        }
    }
}

#[test]
fn every_provider_reports_boundary_humidity() {
    for provider in PROVIDERS {
        for units in UNITS {
            for humidity in [0_u8, 100] {
                // WWO sends its numbers as strings
                let value = if provider == Provider::WorldWeatherOnline {
                    json!(humidity.to_string())
                } else {
                    json!(humidity)
                };
                let body = edit(
                    weather_body(provider, units),
                    humidity_field(provider),
                    Some(&value),
                );
                let weather =
                    fetch(provider, units, COORDINATES, &body)
                        .0
                        .unwrap_or_else(|error| {
                            panic!("{provider:?} {units:?} humidity {humidity}: {error}")
                        });
                assert_eq!(
                    weather.humidity, humidity,
                    "{provider:?} {units:?} humidity"
                );
                assert!(
                    weather.dew_point.is_finite(),
                    "{provider:?} {units:?} dew_point at humidity {humidity}: {}",
                    weather.dew_point
                );
            }
        }
    }
}

#[test]
fn missing_required_field_is_a_decode_error() {
    for provider in PROVIDERS {
        let fields = required_fields(provider).iter().copied();
        for field in fields.chain([humidity_field(provider)]) {
            for value in [None, Some(&Value::Null)] {
                let body = edit(weather_body(provider, Units::Metric), field, value);
                let result = read(provider, &body);
                assert!(
                    matches!(result, Err(RustormyError::ResponseDecodeFailed(_))),
                    "{provider:?} {field} {value:?}: {result:?}"
                );
            }
        }
    }
}

#[test]
fn open_meteo_zero_interval_is_a_decode_error() {
    let provider = Provider::OpenMeteo;
    let field = "/current/interval";
    let body = edit(
        weather_body(provider, Units::Metric),
        field,
        Some(&json!(0)),
    );
    let result = read(provider, &body);
    assert!(
        matches!(result, Err(RustormyError::ResponseDecodeFailed(_))),
        "{provider:?} {field} 0: {result:?}"
    );
}

#[test]
fn open_weather_map_optional_fields_have_fallbacks() {
    let provider = Provider::OpenWeatherMap;
    let cases: [(&[&str], f64, f64); 4] = [
        (&["/rain"], 2.7, 950.0),
        (&["/snow"], 10.0, 950.0),
        (&["/rain", "/snow"], 0.0, 950.0),
        (&["/main/grnd_level"], 12.7, 999.0),
    ];
    for (fields, precipitation, pressure) in cases {
        for value in [None, Some(&Value::Null)] {
            let body = fields.iter().fold(
                weather_body(provider, Units::Metric).to_string(),
                |body, field| edit(&body, field, value),
            );
            let context = format!("{provider:?} {fields:?} {value:?}");
            let weather =
                read(provider, &body).unwrap_or_else(|error| panic!("{context}: {error}"));
            assert!(
                (weather.precipitation - precipitation).abs() < 1e-9,
                "{context} precipitation: {}",
                weather.precipitation
            );
            assert!(
                (weather.pressure - pressure).abs() < 1e-9,
                "{context} pressure: {}",
                weather.pressure
            );
        }
    }
}

#[test]
fn yr_optional_fields() {
    const DATA: &str = "/properties/timeseries/0/data";
    let provider = Provider::Yr;
    let body = weather_body(provider, Units::Metric);
    for value in [None, Some(&Value::Null)] {
        let field = format!("{DATA}/next_1_hours/details/precipitation_amount");
        let context = format!("{provider:?} {field} {value:?}");
        let weather = read(provider, &edit(body, &field, value))
            .unwrap_or_else(|error| panic!("{context}: {error}"));
        assert!(
            weather.precipitation.abs() < 1e-9,
            "{context} precipitation: {}",
            weather.precipitation
        );

        for field in ["next_1_hours", "instant/details/wind_from_direction"] {
            let result = read(provider, &edit(body, &format!("{DATA}/{field}"), value));
            assert!(
                matches!(result, Err(RustormyError::ApiReturnedError(_))),
                "{provider:?} {field} {value:?}: {result:?}"
            );
        }
    }
}

#[test]
fn world_weather_online_without_nearest_area_is_an_error() {
    let provider = Provider::WorldWeatherOnline;
    let body = weather_body(provider, Units::Metric);

    let removed = read(provider, &edit(body, "/data/nearest_area", None));
    assert!(
        matches!(removed, Err(RustormyError::ApiReturnedError(_))),
        "{provider:?} nearest_area removed: {removed:?}"
    );

    let null = read(
        provider,
        &edit(body, "/data/nearest_area", Some(&Value::Null)),
    );
    assert!(
        matches!(null, Err(RustormyError::ResponseDecodeFailed(_))),
        "{provider:?} nearest_area null: {null:?}"
    );
}

#[test]
fn unknown_city_is_not_found() {
    let geocoder: &[&str] = &["-c", "Nowhere"];
    for (provider, location, body) in [
        (Provider::Yr, geocoder, r#"{"results":[]}"#),
        (Provider::OpenWeatherMap, geocoder, "[]"),
        (
            Provider::WeatherBit,
            COORDINATES,
            r#"{"count":0,"data":[]}"#,
        ),
    ] {
        let result = fetch(provider, Units::Metric, location, body).0;
        assert!(
            matches!(result, Err(RustormyError::CityNotFound(_))),
            "{provider:?}: {result:?}"
        );
    }
}

#[test]
fn empty_list_is_an_error() {
    for (provider, field) in [
        (Provider::WorldWeatherOnline, "/data/current_condition"),
        (Provider::WorldWeatherOnline, "/data/nearest_area"),
        (Provider::Yr, "/properties/timeseries"),
    ] {
        let body = edit(
            weather_body(provider, Units::Metric),
            field,
            Some(&json!([])),
        );
        let result = read(provider, &body);
        assert!(
            matches!(result, Err(RustormyError::ApiReturnedError(_))),
            "{provider:?} {field}: {result:?}"
        );
    }
}
