use crate::config::{Cli, Config};
use crate::display::formatter::{WeatherFormatter, display_error};
use crate::errors::RustormyError;
use crate::live::run as run_live;
use crate::models::{OutputFormat, Provider, Weather};
use crate::weather::{GetWeather, GetWeatherProvider, enrich};
use reqwest::blocking::Client;
use std::sync::Arc;
use std::time::Duration;

pub struct App {
    client: Client,
    config: Config,
    formatter: WeatherFormatter,
}

impl App {
    /// Exits the process with an error message if the app can't start
    pub fn new() -> Self {
        let cli = Cli::new();
        let mut output_format = cli.output_format.unwrap_or_default();
        Self::from_cli(cli, &mut output_format)
            .unwrap_or_else(|error| display_error(output_format, &error))
    }

    /// Sets `output_format` as soon as the config file is read, so that later errors use it.
    fn from_cli(cli: Cli, output_format: &mut OutputFormat) -> Result<Self, RustormyError> {
        let config = Config::load(&Config::user_path()?)?;
        if cli.output_format.is_none() {
            *output_format = config.format().output_format;
        }
        let config = config.with_cli(cli)?;
        if !config.live_mode() {
            crate::logging::init(config.verbose(), config.format().use_colors);
        }
        let client = Client::builder()
            .user_agent(concat!("rustormy/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(config.connect_timeout()))
            .build()?;
        let formatter = WeatherFormatter::new(&config);
        Ok(Self {
            client,
            config,
            formatter,
        })
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    pub fn formatter(&self) -> &WeatherFormatter {
        &self.formatter
    }

    pub fn fetch_with_fallback(&self) -> Result<Weather, RustormyError> {
        self.fetch_with(|p| GetWeatherProvider::new(p).get_weather(&self.client, &self.config))
    }

    // Keep provider selection independent of transport so retries can be tested offline.
    fn fetch_with(
        &self,
        mut fetch: impl FnMut(Provider) -> Result<Weather, RustormyError>,
    ) -> Result<Weather, RustormyError> {
        let mut attempts = Vec::new();
        for &p in self.config.providers() {
            match self.config.api_keys().validate(p).and_then(|()| fetch(p)) {
                Ok(mut weather) => {
                    enrich(&mut weather, &self.client, &self.config);
                    return Ok(weather);
                }
                Err(
                    error @ (RustormyError::ApiReturnedError(_)
                    | RustormyError::HttpRequestFailed(_)
                    | RustormyError::HttpStatus { .. }
                    | RustormyError::ResponseDecodeFailed(_)
                    | RustormyError::CityNotFound(_)
                    | RustormyError::MissingApiKey),
                ) => {
                    crate::warn!("Provider {p:?} failed: {error}");
                    attempts.push((p, error));
                }
                Err(error) => return Err(error),
            }
        }
        if attempts.is_empty() {
            return Err(RustormyError::InvalidConfiguration(
                "No weather providers configured",
            ));
        }
        Err(RustormyError::AllProvidersFailed(attempts))
    }

    pub fn run(self) {
        if self.config.live_mode() {
            let app = Arc::new(self);
            if let Err(error) = run_live(&app) {
                app.formatter.display_error(&error);
            }
            return;
        }

        match self.fetch_with_fallback() {
            Ok(weather) => self.formatter.display(&weather),
            Err(error) => self.formatter.display_error(&error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mock_server::{MockServer, local_client};
    use crate::tests::{config_for, sample_weather};
    use std::collections::VecDeque;
    use test_case::test_case;

    fn app(providers: &[Provider]) -> App {
        let mut config = Config::default();
        config.set_providers(providers.to_vec());
        App {
            client: local_client(),
            formatter: WeatherFormatter::new(&config),
            config,
        }
    }

    fn reading(description: &str) -> Weather {
        let mut weather = sample_weather();
        weather.description = description.to_string();
        weather
    }

    #[test]
    fn retries_primary_after_fallback_and_total_outage() {
        use Provider::{OpenMeteo, Yr};

        let app = app(&[OpenMeteo, Yr]);
        let mut responses = VecDeque::from([
            (OpenMeteo, Ok(reading("primary"))),
            (
                OpenMeteo,
                Err(RustormyError::ApiReturnedError("primary down".to_string())),
            ),
            (Yr, Ok(reading("fallback"))),
            (OpenMeteo, Ok(reading("primary recovered"))),
            (
                OpenMeteo,
                Err(RustormyError::ApiReturnedError("primary down".to_string())),
            ),
            (
                Yr,
                Err(RustormyError::ApiReturnedError("fallback down".to_string())),
            ),
            (OpenMeteo, Ok(reading("primary recovered again"))),
        ]);
        let mut fetch = |provider| {
            let (expected_provider, response) = responses.pop_front().expect("unexpected attempt");
            assert_eq!(provider, expected_provider);
            response
        };

        for expected in ["primary", "fallback", "primary recovered"] {
            assert_eq!(app.fetch_with(&mut fetch).unwrap().description, expected);
        }
        assert_eq!(
            app.fetch_with(&mut fetch).unwrap_err().to_string(),
            "All weather providers failed:\
             \n  OpenMeteo: API returned an error: primary down\
             \n  Yr: API returned an error: fallback down"
        );
        assert_eq!(
            app.fetch_with(&mut fetch).unwrap().description,
            "primary recovered again"
        );
        assert!(responses.is_empty());
        assert_eq!(app.config.providers(), &[OpenMeteo, Yr]);
    }

    #[test]
    fn http_error_falls_back_in_configured_order_and_stops_on_success() {
        let providers = [Provider::Yr, Provider::OpenMeteo, Provider::WeatherApi];
        let app = app(&providers);
        let mut attempts = Vec::new();
        let weather = app
            .fetch_with(|provider| {
                attempts.push(provider);
                if provider == Provider::Yr {
                    // Building an invalid request produces an HTTP error without sending it.
                    Err(Client::new().get("://invalid").build().unwrap_err().into())
                } else {
                    let mut weather = reading("fallback");
                    weather.is_day = None;
                    Ok(weather)
                }
            })
            .unwrap();
        assert_eq!(attempts, providers[..2]);
        assert_eq!(weather.description, "fallback");
        assert!(
            weather.is_day.is_some(),
            "enrich must run on the fallback reading"
        );
    }

    #[test]
    fn non_retryable_error_does_not_try_fallback() {
        let app = app(&[Provider::OpenMeteo, Provider::Yr]);
        let mut attempts = Vec::new();
        let result = app.fetch_with(|provider| {
            attempts.push(provider);
            Err(RustormyError::NoLocationProvided)
        });
        assert!(matches!(result, Err(RustormyError::NoLocationProvided)));
        assert_eq!(attempts, [Provider::OpenMeteo]);
    }

    #[test]
    fn bad_provider_response_falls_back() {
        let json_error = || serde_json::from_str::<u8>("<html>").unwrap_err();
        for error in [
            RustormyError::HttpStatus {
                status: reqwest::StatusCode::UNAUTHORIZED,
                detail: "Invalid API key".to_string(),
            },
            RustormyError::ResponseDecodeFailed(json_error()),
        ] {
            let app = app(&[Provider::OpenMeteo, Provider::Yr]);
            let mut error = Some(error);
            let weather = app
                .fetch_with(|_| error.take().map_or_else(|| Ok(reading("fallback")), Err))
                .unwrap();
            assert_eq!(weather.description, "fallback");
        }
    }

    #[test]
    fn local_json_error_does_not_try_fallback() {
        let app = app(&[Provider::OpenMeteo, Provider::Yr]);
        let mut attempts = 0;
        let result = app.fetch_with(|_| {
            attempts += 1;
            Err(serde_json::from_str::<u8>("<html>").unwrap_err().into())
        });
        assert!(matches!(result, Err(RustormyError::JsonSerializeError(_))));
        assert_eq!(attempts, 1);
    }

    #[test]
    fn empty_provider_list_returns_configuration_error() {
        let app = app(&[]);
        let result = app.fetch_with(|_| panic!("no provider should be called"));
        assert!(matches!(
            result,
            Err(RustormyError::InvalidConfiguration(
                "No weather providers configured"
            ))
        ));
    }

    const OK: &str = "200 OK";
    const PROVIDERS: [Provider; 7] = [
        Provider::OpenMeteo,
        Provider::OpenWeatherMap,
        Provider::WorldWeatherOnline,
        Provider::WeatherApi,
        Provider::WeatherBit,
        Provider::TomorrowIo,
        Provider::Yr,
    ];

    macro_rules! fixture {
        ($name:literal) => {
            include_str!(concat!("../tests/data/", $name, ".json"))
        };
    }

    /// App whose providers and `OpenUV` all live on `server`.
    fn mock_app(server: &MockServer, providers: &[Provider], location: &[&str]) -> App {
        let mut config = config_for(location);
        config.set_providers(providers.to_vec());
        let keys = config.api_keys_mut();
        for key in [
            &mut keys.open_weather_map,
            &mut keys.world_weather_online,
            &mut keys.weather_api,
            &mut keys.weather_bit,
            &mut keys.tomorrow_io,
        ] {
            *key = "fake-key".to_string();
        }
        config.set_endpoints_base(server.url());
        App {
            client: local_client(),
            formatter: WeatherFormatter::new(&config),
            config,
        }
    }

    /// Asked after the weather for providers that know only the sea level pressure.
    const ELEVATION: (&str, &str) = ("open_meteo_elevation", r#"{"elevation":[433.0]}"#);

    /// Endpoint path and fixture of the weather request itself.
    fn weather_exchange(provider: Provider) -> (&'static str, &'static str) {
        let (mut exchange, _) = city_exchange(provider);
        exchange.retain(|&entry| entry != ELEVATION);
        exchange.pop().unwrap()
    }

    /// Endpoint paths and fixtures of a lookup by city, and the resulting temperature.
    fn city_exchange(provider: Provider) -> (Vec<(&'static str, &'static str)>, f64) {
        let open_meteo_geocoding = (
            "open_meteo_geocoding",
            fixture!("open_meteo_geocoding_response"),
        );
        match provider {
            Provider::OpenMeteo => (
                vec![
                    open_meteo_geocoding,
                    (
                        "open_meteo_weather",
                        fixture!("open_meteo_weather_response"),
                    ),
                ],
                24.2,
            ),
            Provider::OpenWeatherMap => (
                vec![
                    (
                        "open_weather_map_geocoding",
                        fixture!("open_weather_map_geocoding_response"),
                    ),
                    (
                        "open_weather_map_weather",
                        fixture!("open_weather_map_weather_response"),
                    ),
                ],
                22.99,
            ),
            Provider::WorldWeatherOnline => (
                vec![
                    ("world_weather_online", fixture!("wwo_response")),
                    ELEVATION,
                ],
                14.0,
            ),
            Provider::WeatherApi => (
                vec![("weather_api", fixture!("weather_api_response")), ELEVATION],
                15.2,
            ),
            Provider::WeatherBit => (
                vec![
                    (
                        "weather_bit_geocoding",
                        fixture!("weather_bit_geocoding_response"),
                    ),
                    (
                        "weather_bit_weather",
                        fixture!("weather_bit_weather_response"),
                    ),
                ],
                16.0,
            ),
            Provider::TomorrowIo => (
                vec![("tomorrow_io", fixture!("tomorrow_io_response"))],
                21.99,
            ),
            // Yr has no geocoding of its own.
            Provider::Yr => (vec![open_meteo_geocoding, ("yr", fixture!("yr"))], 6.4),
        }
    }

    fn assert_paths(server: &MockServer, expected: &[&str]) {
        let requests = server.requests();
        let paths: Vec<_> = requests
            .iter()
            .map(|r| r.split(['/', '?']).nth(1).unwrap())
            .collect();
        assert_eq!(paths, expected);
    }

    /// Lets `provider` answer with `response`, alone and with a healthy fallback.
    /// Returns the error of the lone provider.
    fn assert_falls_back(provider: Provider, response: (&str, &str)) -> RustormyError {
        const COORDINATES: &[&str] = &["--lat=16.07", "--lon=108.22"];
        let path = weather_exchange(provider).0;
        let fallback = if provider == Provider::OpenMeteo {
            Provider::Yr
        } else {
            Provider::OpenMeteo
        };
        let (mut exchange, temperature) = city_exchange(fallback);
        let (fallback_path, fallback_body) = exchange.pop().unwrap();

        let server = MockServer::start(&[response, (OK, fallback_body)]);
        let weather = mock_app(&server, &[provider, fallback], COORDINATES)
            .fetch_with_fallback()
            .unwrap();
        assert!((weather.temperature - temperature).abs() < 1e-9);
        assert_paths(&server, &[path, fallback_path]);

        let server = MockServer::start(&[response]);
        let error = mock_app(&server, &[provider], COORDINATES)
            .fetch_with_fallback()
            .unwrap_err();
        let RustormyError::AllProvidersFailed(mut attempts) = error else {
            panic!("{provider:?}: {error:?}");
        };
        assert_eq!(attempts.len(), 1);
        let (failed, error) = attempts.remove(0);
        assert_eq!(failed, provider);
        error
    }

    #[test]
    fn city_unknown_to_one_geocoder_is_found_by_the_next() {
        let (exchange, temperature) = city_exchange(Provider::OpenWeatherMap);
        let server = MockServer::start(&[(OK, "{}"), (OK, exchange[0].1), (OK, exchange[1].1)]);
        let weather = mock_app(
            &server,
            &[Provider::OpenMeteo, Provider::OpenWeatherMap],
            &["-c", "Da Nang"],
        )
        .fetch_with_fallback()
        .unwrap();
        assert!((weather.temperature - temperature).abs() < 1e-9);
        assert_paths(
            &server,
            &["open_meteo_geocoding", exchange[0].0, exchange[1].0],
        );
    }

    #[test]
    fn total_outage_reports_every_provider_and_skips_requests_without_api_key() {
        let server = MockServer::start(&[
            (OK, "{}"),
            ("503 Service Unavailable", r#"{"message":"Try later"}"#),
        ]);
        let mut app = mock_app(
            &server,
            &[
                Provider::WeatherApi,
                Provider::OpenMeteo,
                Provider::OpenWeatherMap,
            ],
            &["-c", "Nowhere"],
        );
        app.config.api_keys_mut().weather_api.clear();
        assert_eq!(
            app.fetch_with_fallback().unwrap_err().to_string(),
            "All weather providers failed:\
             \n  WeatherApi: Missing API key\
             \n  OpenMeteo: City not found: Nowhere\
             \n  OpenWeatherMap: HTTP 503 Service Unavailable: Try later"
        );
        assert_paths(
            &server,
            &["open_meteo_geocoding", "open_weather_map_geocoding"],
        );
    }

    #[test]
    fn every_provider_decodes_its_response_over_http() {
        for provider in PROVIDERS {
            let (exchange, temperature) = city_exchange(provider);
            let (paths, bodies): (Vec<_>, Vec<_>) = exchange.into_iter().unzip();
            let responses: Vec<_> = bodies.into_iter().map(|body| (OK, body)).collect();
            let server = MockServer::start(&responses);
            let weather = mock_app(&server, &[provider], &["-c", "Da Nang"])
                .fetch_with_fallback()
                .unwrap_or_else(|error| panic!("{provider:?}: {error}"));
            assert!(
                (weather.temperature - temperature).abs() < 1e-9,
                "{provider:?}: {}",
                weather.temperature
            );
            assert_paths(&server, &paths);
        }
    }

    /// Metric pressure is whole hPa, imperial is inHg. Only Tomorrow.io changes its pressure field
    /// with the requested units. The other providers answer with the same pressure field in both
    /// unit systems (`WeatherApi` and WWO carry both units in one response, Yr is metric-only), so
    /// their metric fixture serves both.
    #[test]
    fn every_provider_reports_pressure_in_hpa_or_inhg() {
        for provider in PROVIDERS {
            let (exchange, _) = city_exchange(provider);
            let pressures = ["metric", "imperial"].map(|units| {
                let responses: Vec<_> = exchange
                    .iter()
                    .map(|&(path, body)| match (path, units) {
                        ("tomorrow_io", "imperial") => {
                            (OK, fixture!("tomorrow_io_imperial_response"))
                        }
                        _ => (OK, body),
                    })
                    .collect();
                let server = MockServer::start(&responses);
                mock_app(&server, &[provider], &["-c", "Da Nang", "-u", units])
                    .fetch_with_fallback()
                    .unwrap_or_else(|error| panic!("{provider:?} {units}: {error}"))
                    .pressure
            });
            let [hpa, inhg] = pressures;
            assert!(
                (950.0..=1050.0).contains(&hpa) && hpa.fract() == 0.0,
                "{provider:?}: {hpa} hPa"
            );
            // Rounding to whole hPa and to 0.01 inHg drifts by at most 0.5 / 33.86 + 0.005 inHg.
            assert!(
                (inhg - hpa / 33.863_9).abs() < 0.025,
                "{provider:?}: {hpa} hPa vs {inhg} inHg"
            );
        }
    }

    /// The sea level pressure in these fixtures: OWM 1018, WWO 1011, `WeatherApi` 1019, Tomorrow.io
    /// 1017.83, Yr 984.9 (at 4 m).
    #[test_case(Provider::OpenMeteo, 1004.0)]
    #[test_case(Provider::OpenWeatherMap, 1013.0)]
    #[test_case(Provider::WorldWeatherOnline, 960.0)]
    #[test_case(Provider::WeatherApi, 968.0)]
    #[test_case(Provider::WeatherBit, 1015.0)]
    #[test_case(Provider::TomorrowIo, 1015.0)]
    #[test_case(Provider::Yr, 984.0)]
    #[allow(clippy::float_cmp)]
    fn pressure_is_at_ground_level(provider: Provider, expected: f64) {
        let (exchange, _) = city_exchange(provider);
        let responses: Vec<_> = exchange.iter().map(|&(_, body)| (OK, body)).collect();
        let server = MockServer::start(&responses);
        let weather = mock_app(&server, &[provider], &["-c", "Da Nang"])
            .fetch_with_fallback()
            .unwrap();
        assert_eq!(weather.pressure, expected);
    }

    #[test_case(Provider::WorldWeatherOnline, 1011.0)]
    #[test_case(Provider::WeatherApi, 1019.0)]
    #[allow(clippy::float_cmp)]
    fn unknown_elevation_leaves_the_sea_level_pressure(provider: Provider, expected: f64) {
        for elevation in [
            ("503 Service Unavailable", "{}"),
            (OK, r#"{"elevation":[]}"#),
        ] {
            let (path, body) = weather_exchange(provider);
            let server = MockServer::start(&[(OK, body), elevation]);
            let weather = mock_app(&server, &[provider], &["-c", "Da Nang"])
                .fetch_with_fallback()
                .unwrap();
            assert_eq!(weather.pressure, expected);
            assert_paths(&server, &[path, ELEVATION.0]);
        }
    }

    #[test]
    fn http_error_status_falls_back_for_every_provider() {
        for provider in PROVIDERS {
            for (status, code) in [
                ("429 Too Many Requests", 429),
                ("500 Internal Server Error", 500),
                ("503 Service Unavailable", 503),
            ] {
                let error = assert_falls_back(provider, (status, r#"{"message":"Try later"}"#));
                assert!(
                    matches!(&error, RustormyError::HttpStatus { status, detail }
                        if status.as_u16() == code && detail == "Try later"),
                    "{provider:?} {code}: {error:?}"
                );
            }
        }
    }

    /// Open-Meteo, and Yr through it, take the state in `name` and the US in `countryCode`.
    #[test]
    fn open_meteo_geocoding_sends_the_state() {
        for provider in [Provider::OpenMeteo, Provider::Yr] {
            for (args, expected) in [
                (
                    &["-c", "Springfield", "--state", "MO"][..],
                    "name=Springfield%2CMissouri&countryCode=US&count=1&",
                ),
                (
                    &["-c", "Toronto", "--state", "Ontario"],
                    "name=Toronto%2COntario&count=1&",
                ),
            ] {
                let (exchange, _) = city_exchange(provider);
                let responses: Vec<_> = exchange.iter().map(|&(_, body)| (OK, body)).collect();
                let server = MockServer::start(&responses);
                mock_app(&server, &[provider], args)
                    .fetch_with_fallback()
                    .unwrap_or_else(|error| panic!("{provider:?} {args:?}: {error}"));
                let request = server.requests().remove(0);
                assert!(request.contains(expected), "{provider:?}: {request}");
            }
        }
    }

    /// Providers answer in English to a language code they don't know, and each has its own codes.
    #[test_case(Provider::OpenWeatherMap, "ko", "lang=kr")]
    #[test_case(Provider::OpenWeatherMap, "zh-tw", "lang=zh_tw")]
    #[test_case(Provider::WeatherApi, "zh-tw", "lang=zh_tw")]
    #[test_case(Provider::WorldWeatherOnline, "zh-tw", "lang=zh_tw")]
    #[test_case(Provider::WeatherBit, "zh-tw", "lang=zh-tw")]
    fn weather_is_requested_by_the_language_code_of_the_provider(
        provider: Provider,
        lang: &str,
        expected: &str,
    ) {
        let server = MockServer::start(&[(OK, "{}")]);
        let location = ["--lat", "25.04", "--lon", "121.56", "-g", lang];
        let _ = mock_app(&server, &[provider], &location).fetch_with_fallback();
        let request = server.requests().remove(0);
        let query = request.split([' ', '?', '&']).any(|part| part == expected);
        assert!(query, "{request}");
    }

    /// The Open-Meteo geocoder knows Traditional Chinese only as `zh-TW`, in this very case.
    #[test]
    fn open_meteo_geocodes_in_traditional_chinese() {
        let server = MockServer::start(&[(OK, "{}")]);
        let location = ["-c", "Taipei", "-g", "zh-tw"];
        let _ = mock_app(&server, &[Provider::OpenMeteo], &location).fetch_with_fallback();
        let request = server.requests().remove(0);
        assert!(request.contains("language=zh-TW"), "{request}");
    }

    #[test]
    fn open_weather_map_keeps_the_local_name_when_zh_is_simplified() {
        let server = MockServer::start(&[
            (OK, fixture!("open_weather_map_geocoding_response")),
            (OK, fixture!("open_weather_map_weather_response")),
        ]);
        let weather = mock_app(
            &server,
            &[Provider::OpenWeatherMap],
            &["-c", "Da Nang", "-g", "zh-tw"],
        )
        .fetch_with_fallback()
        .unwrap();
        assert_eq!(weather.location.name, "Đà Nẵng");
    }

    /// `OpenWeatherMap` asks for five results for a region outside the US and takes the one in it.
    #[test]
    #[allow(clippy::float_cmp)]
    fn open_weather_map_picks_the_city_in_the_region() {
        const LONDONS: &str = r#"[
            {"name": "London", "lat": 51.5, "lon": -0.13, "country": "GB", "state": "England"},
            {"name": "London", "lat": 42.98, "lon": -81.25, "country": "CA", "state": "Ontario"}
        ]"#;
        let server = MockServer::start(&[
            (OK, LONDONS),
            (OK, fixture!("open_weather_map_weather_response")),
        ]);
        let weather = mock_app(
            &server,
            &[Provider::OpenWeatherMap],
            &["-c", "London", "--state", "Ontario"],
        )
        .fetch_with_fallback()
        .unwrap();
        let request = server.requests().remove(0);
        assert!(request.contains("q=London&limit=5&"), "{request}");
        assert_eq!(weather.location.latitude, 42.98);
    }

    #[test]
    fn city_not_found_names_the_state() {
        let server = MockServer::start(&[(OK, r#"{"results": []}"#)]);
        let error = mock_app(
            &server,
            &[Provider::OpenMeteo],
            &["-c", "Springfield", "--state", "CA"],
        )
        .fetch_with_fallback()
        .unwrap_err();
        assert!(
            matches!(&error, RustormyError::AllProvidersFailed(failures)
                if matches!(&failures[0].1, RustormyError::CityNotFound(city)
                    if city == "Springfield, California, United States")),
            "{error:?}"
        );
    }

    /// With a city label next to the coordinates every provider queries the coordinates.
    #[test]
    fn every_provider_queries_coordinates_when_city_is_a_label() {
        for provider in PROVIDERS {
            let (path, body) = weather_exchange(provider);
            let server = MockServer::start(&[(OK, body)]);
            mock_app(
                &server,
                &[provider],
                &["-c", "Home", "--lat=16.07", "--lon=108.22"],
            )
            .fetch_with_fallback()
            .unwrap_or_else(|error| panic!("{provider:?}: {error}"));
            let requests = server.requests();
            assert_eq!(requests.len(), 1, "{provider:?}: {requests:?}");
            let request_line = requests[0].lines().next().unwrap();
            assert!(request_line.contains(path), "{provider:?}: {request_line}");
            assert!(
                request_line.contains("16.07") && !request_line.contains("Home"),
                "{provider:?}: {request_line}"
            );
        }
    }

    /// The log level is global and set once per process, so each level gets its own:
    /// the test starts itself again with `LEVEL_VAR` set.
    #[test]
    fn malformed_payload_falls_back_at_any_verbosity() {
        const NAME: &str = "app::tests::malformed_payload_falls_back_at_any_verbosity";
        const LEVEL_VAR: &str = "RUSTORMY_TEST_LOG_LEVEL";

        if let Ok(level) = std::env::var(LEVEL_VAR) {
            crate::logging::init(level.parse().unwrap(), false);
            for provider in PROVIDERS {
                for body in ["", "<html>", r#"{"data":"#, r#"{"unexpected":1}"#] {
                    let error = assert_falls_back(provider, (OK, body));
                    assert!(
                        matches!(error, RustormyError::ResponseDecodeFailed(_)),
                        "{provider:?} {body:?}: {error:?}"
                    );
                }
            }
            return;
        }

        for (level, logs_body) in [("0", false), ("3", true)] {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", NAME, "--nocapture"])
                .env(LEVEL_VAR, level)
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(output.status.success(), "level {level}: {stdout}{stderr}");
            assert!(stdout.contains("1 passed"), "level {level}: {stdout}");
            assert_eq!(
                stderr.contains("[DEBUG] response body: <html>"),
                logs_body,
                "level {level}: {stderr}"
            );
        }
    }

    #[test]
    fn openuv_failure_keeps_weather_output() {
        for response in [
            (
                "429 Too Many Requests",
                r#"{"error":"Daily API quota exceeded."}"#,
            ),
            ("500 Internal Server Error", ""),
            (OK, "<html>"),
        ] {
            let server = MockServer::start(&[
                (OK, fixture!("open_meteo_geocoding_response")),
                (OK, fixture!("open_meteo_weather_response")),
                response,
            ]);
            let mut app = mock_app(&server, &[Provider::OpenMeteo], &["-c", "Da Nang"]);
            app.config.api_keys_mut().open_uv = "fake-key".to_string();

            let weather = app.fetch_with_fallback().unwrap();

            assert_paths(
                &server,
                &["open_meteo_geocoding", "open_meteo_weather", "open_uv"],
            );
            assert_eq!(weather.uv_index, None);
            let output = app.formatter.render_to_string(&weather);
            for expected in ["Mostly clear", "24.2", "67%"] {
                assert!(output.contains(expected), "{response:?}: {output}");
            }
        }
    }
}
