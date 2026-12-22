use crate::config::Config;
use crate::errors::RustormyError;
use crate::logging::{Level, level_passes, state};
use crate::models::{Location, Provider};
use reqwest::blocking::RequestBuilder;
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::fmt;
use std::time::Instant;

const BODY_LOG_LIMIT: usize = 1024;
const ERROR_DETAIL_LIMIT: usize = 256;
const TRUNCATED_MARKER: &str = "…[truncated]";
/// Query parameters that carry provider API keys.
const SECRET_QUERY_PARAMS: &[&str] = &["appid", "key", "apikey"];

/// Describes the HTTP call for logging purposes.
///
/// Built once per call via the `geocode` / `weather_at` / `weather_for` / `uv_at`
/// constructors and passed to [`get_json`]. `Display` is only invoked when an
/// info-level log actually fires, so providers don't allocate label strings at
/// default verbosity.
#[derive(Debug, Clone, Copy)]
pub enum Op<'a> {
    Geocode {
        provider: Provider,
        city: &'a str,
    },
    WeatherAtCity {
        provider: Provider,
        city: &'a str,
    },
    WeatherAtCoords {
        provider: Provider,
        lat: f64,
        lon: f64,
    },
    Uv {
        lat: f64,
        lon: f64,
    },
}

impl<'a> Op<'a> {
    pub const fn geocode(provider: Provider, city: &'a str) -> Self {
        Self::Geocode { provider, city }
    }

    pub fn weather_for(provider: Provider, config: &'a Config) -> Self {
        debug_assert!(
            config.coordinates().is_some() || config.city().is_some(),
            "Op::weather_for called with neither coordinates nor city in config",
        );
        if let Some((lat, lon)) = config.coordinates() {
            Self::WeatherAtCoords { provider, lat, lon }
        } else {
            Self::WeatherAtCity {
                provider,
                city: config.city().unwrap_or(""),
            }
        }
    }
}

impl Op<'static> {
    pub fn weather_at(provider: Provider, location: &Location) -> Self {
        Self::WeatherAtCoords {
            provider,
            lat: location.latitude,
            lon: location.longitude,
        }
    }

    pub fn uv_at(location: &Location) -> Self {
        Self::Uv {
            lat: location.latitude,
            lon: location.longitude,
        }
    }
}

impl fmt::Display for Op<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Geocode { provider, city } => {
                write!(f, "provider:{provider:?} geocode \"{city}\"")
            }
            Self::WeatherAtCity { provider, city } => {
                write!(f, "provider:{provider:?} weather \"{city}\"")
            }
            Self::WeatherAtCoords { provider, lat, lon } => {
                write!(f, "provider:{provider:?} weather {lat:.2},{lon:.2}")
            }
            Self::Uv { lat, lon } => {
                write!(f, "provider:OpenUV uv {lat:.2},{lon:.2}")
            }
        }
    }
}

/// Sends `request` and decodes the JSON body of a successful response.
///
/// Errors: `HttpRequestFailed` if the exchange itself failed, `HttpStatus` for any
/// non-2xx status (whatever the body), `ResponseDecodeFailed` for a 2xx body that is
/// not a valid `T`.
pub fn get_json<T>(request: RequestBuilder, op: Op<'_>) -> Result<T, RustormyError>
where
    T: DeserializeOwned,
{
    let level = state().map_or(0, |s| s.level);

    if level_passes(level, Level::Debug)
        && let Some(url) = extract_url_for_log(&request)
    {
        crate::debug!("GET {url}");
    }

    let start = level_passes(level, Level::Info).then(Instant::now);
    let response = request.send()?;
    let status = response.status();
    let body = response.bytes()?;

    if let Some(s) = start {
        let ms = s.elapsed().as_millis();
        crate::info!("{op} → {} in {}ms", status.as_u16(), ms);
    }
    crate::debug!(
        "response body: {}",
        truncate_for_log(&String::from_utf8_lossy(&body), BODY_LOG_LIMIT)
    );

    if !status.is_success() {
        return Err(RustormyError::HttpStatus {
            status,
            detail: error_detail(&body),
        });
    }
    // Not `?`: `From<serde_json::Error>` is for local JSON, which must not trigger fallback.
    serde_json::from_slice(&body).map_err(RustormyError::ResponseDecodeFailed)
}

fn extract_url_for_log(request: &RequestBuilder) -> Option<String> {
    request
        .try_clone()
        .and_then(|c| c.build().ok())
        .map(|mut r| {
            redact_url(r.url_mut());
            r.url().to_string()
        })
}

/// Replaces the values of [`SECRET_QUERY_PARAMS`] in `url` with `***`.
pub(crate) fn redact_url(url: &mut reqwest::Url) {
    let is_secret = |name: &str| SECRET_QUERY_PARAMS.contains(&name);
    if !url.query_pairs().any(|(name, _)| is_secret(&name)) {
        return;
    }
    let pairs: Vec<(String, String)> = url
        .query_pairs()
        .map(|(name, value)| {
            let value = if is_secret(&name) {
                "***".to_string()
            } else {
                value.into_owned()
            };
            (name.into_owned(), value)
        })
        .collect();
    url.query_pairs_mut().clear().extend_pairs(pairs);
}

/// Extracts the provider's explanation from an error response body, falling back to
/// the (shortened) body itself when the format is unknown.
fn error_detail(body: &[u8]) -> String {
    serde_json::from_slice(body)
        .ok()
        .and_then(|json| provider_message(&json))
        .unwrap_or_else(|| {
            let text = String::from_utf8_lossy(body);
            let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
            truncate_for_log(&text, ERROR_DETAIL_LIMIT)
        })
}

/// Understands the error formats of all supported providers and `OpenUV`.
fn provider_message(json: &Value) -> Option<String> {
    if let Some(errors) = json["data"]["error"].as_array() {
        let messages: Vec<_> = errors.iter().filter_map(|e| e["msg"].as_str()).collect();
        return (!messages.is_empty()).then(|| messages.join(", "));
    }
    let error = &json["error"];
    if let Some(message) = error.as_str() {
        return Some(message.to_string());
    }
    let source = if error.is_object() { error } else { json };
    let message = source["message"].as_str().or(source["reason"].as_str())?;
    let kind = source["type"].as_str();
    Some(match (source["code"].as_i64(), kind) {
        (Some(code), Some(kind)) => format!("#{code} {kind}: {message}"),
        (Some(code), None) => format!("#{code}: {message}"),
        _ => message.to_string(),
    })
}

fn truncate_for_log(s: &str, byte_limit: usize) -> String {
    if s.len() <= byte_limit {
        return s.to_string();
    }
    let mut cut = byte_limit;
    while cut > 0 && !s.is_char_boundary(cut) {
        cut -= 1;
    }
    let mut out = String::with_capacity(cut + TRUNCATED_MARKER.len());
    out.push_str(&s[..cut]);
    out.push_str(TRUNCATED_MARKER);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncate_short_string_is_unchanged() {
        assert_eq!(truncate_for_log("hello", 1024), "hello");
    }

    #[test]
    fn truncate_long_string_marks_truncation() {
        let s = "x".repeat(2048);
        let out = truncate_for_log(&s, 1024);
        assert!(out.starts_with(&"x".repeat(1024)));
        assert!(out.ends_with("…[truncated]"));
        assert_eq!(out.len(), 1024 + "…[truncated]".len());
    }

    #[test]
    fn truncate_handles_utf8_boundaries() {
        let s = "абв";
        let out = truncate_for_log(s, 3);
        assert!(out.starts_with('а'));
        assert!(out.ends_with("…[truncated]"));
    }

    #[test]
    fn op_display_geocode() {
        let op = Op::geocode(Provider::OpenMeteo, "Lisbon");
        assert_eq!(op.to_string(), "provider:OpenMeteo geocode \"Lisbon\"");
    }

    #[test]
    fn op_display_weather_at() {
        let location = Location {
            name: "Lisbon".to_string(),
            latitude: 38.7223,
            longitude: -9.1393,
        };
        let op = Op::weather_at(Provider::OpenMeteo, &location);
        assert_eq!(op.to_string(), "provider:OpenMeteo weather 38.72,-9.14");
    }

    #[test]
    fn op_display_uv_at() {
        let location = Location {
            name: "Lisbon".to_string(),
            latitude: 38.7223,
            longitude: -9.1393,
        };
        let op = Op::uv_at(&location);
        assert_eq!(op.to_string(), "provider:OpenUV uv 38.72,-9.14");
    }

    fn redacted(url: &str) -> String {
        let mut url = reqwest::Url::parse(url).unwrap();
        redact_url(&mut url);
        url.to_string()
    }

    #[test]
    fn redact_url_masks_each_secret_param() {
        for param in ["appid", "key", "apikey"] {
            let out = redacted(&format!(
                "https://api.example.com/v1?q=London&{param}=SECRET"
            ));
            assert_eq!(
                out,
                format!("https://api.example.com/v1?q=London&{param}=***")
            );
        }
    }

    #[test]
    fn redact_url_leaves_url_without_secrets_unchanged() {
        let url = "https://api.example.com/v1?q=New%20York&units=metric";
        assert_eq!(redacted(url), url);
    }

    #[test]
    fn redact_url_leaves_url_without_query_unchanged() {
        let url = "https://api.example.com/v1/current";
        assert_eq!(redacted(url), url);
    }

    #[test]
    fn extract_url_for_log_redacts_key() {
        let request = reqwest::blocking::Client::new()
            .get("https://api.example.com/v1")
            .query(&[("q", "London"), ("key", "SECRET")]);
        let url = extract_url_for_log(&request).unwrap();
        assert!(url.contains("q=London"), "{url}");
        assert!(url.contains("key=***"), "{url}");
        assert!(!url.contains("SECRET"), "{url}");
    }

    #[test]
    fn http_error_does_not_leak_key() {
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(2))
            .build()
            .unwrap();
        let request = client.get("http://127.0.0.1:1/?q=London&key=SECRET");
        let err =
            get_json::<serde_json::Value>(request, Op::geocode(Provider::OpenMeteo, "London"))
                .unwrap_err();
        assert!(
            matches!(err, RustormyError::HttpRequestFailed(_)),
            "{err:?}"
        );
        let message = err.to_string();
        assert!(message.contains("key=***"), "{message}");
        assert!(!message.contains("SECRET"), "{message}");
    }

    /// Serves one raw HTTP response on localhost and runs `get_json` against it.
    fn get_from_server(
        status_line: &str,
        content_length: usize,
        body: &str,
    ) -> Result<serde_json::Map<String, serde_json::Value>, RustormyError> {
        use std::io::{Read, Write};

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let response = format!(
            "HTTP/1.1 {status_line}\r\nContent-Length: {content_length}\r\nConnection: close\r\n\r\n{body}"
        );
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.read(&mut [0; 4096]).unwrap();
            stream.write_all(response.as_bytes()).unwrap();
        });
        let client = reqwest::blocking::Client::builder()
            .no_proxy()
            .timeout(std::time::Duration::from_secs(5))
            .build()
            .unwrap();
        let result = get_json(client.get(url), Op::geocode(Provider::OpenMeteo, "London"));
        server.join().unwrap();
        result
    }

    #[test]
    fn success_status_with_valid_json_is_parsed() {
        let body = r#"{"a":1}"#;
        let parsed = get_from_server("200 OK", body.len(), body).unwrap();
        assert_eq!(parsed["a"], 1);
    }

    #[test]
    fn success_status_with_undecodable_body_is_decode_error() {
        for body in ["<html>", "[1]", ""] {
            let err = get_from_server("200 OK", body.len(), body).unwrap_err();
            assert!(
                matches!(err, RustormyError::ResponseDecodeFailed(_)),
                "{body:?}: {err:?}"
            );
        }
    }

    #[test]
    fn error_status_wins_over_decodable_body() {
        let body = r#"{"message":"Invalid API key"}"#;
        let err = get_from_server("401 Unauthorized", body.len(), body).unwrap_err();
        assert!(matches!(err, RustormyError::HttpStatus { .. }), "{err:?}");
        assert_eq!(err.to_string(), "HTTP 401 Unauthorized: Invalid API key");
    }

    #[test]
    fn error_status_wins_over_undecodable_body() {
        let err = get_from_server("502 Bad Gateway", 0, "").unwrap_err();
        assert!(matches!(err, RustormyError::HttpStatus { .. }), "{err:?}");
        assert_eq!(err.to_string(), "HTTP 502 Bad Gateway");
    }

    #[test]
    fn interrupted_body_is_transport_error() {
        let err = get_from_server("200 OK", 100, r#"{"a":1}"#).unwrap_err();
        assert!(
            matches!(err, RustormyError::HttpRequestFailed(_)),
            "{err:?}"
        );
    }

    #[test]
    fn error_detail_keeps_each_provider_format() {
        for (body, expected) in [
            // Open-Meteo
            (r#"{"error":true,"reason":"Bad latitude"}"#, "Bad latitude"),
            // OpenWeatherMap
            (
                r#"{"cod":401,"message":"Invalid API key"}"#,
                "Invalid API key",
            ),
            // WeatherAPI
            (
                r#"{"error":{"code":1006,"message":"No matching location found."}}"#,
                "#1006: No matching location found.",
            ),
            // Tomorrow.io
            (
                r#"{"code":401001,"type":"Invalid Auth","message":"Bad key"}"#,
                "#401001 Invalid Auth: Bad key",
            ),
            // Weatherbit, OpenUV
            (r#"{"error":"Quota exceeded"}"#, "Quota exceeded"),
            // World Weather Online
            (
                r#"{"data":{"error":[{"msg":"First"},{"msg":"Second"}]}}"#,
                "First, Second",
            ),
            // Unknown JSON and plain text
            (r#"{"oops":1}"#, r#"{"oops":1}"#),
            ("Too many\n  requests\n", "Too many requests"),
            ("", ""),
        ] {
            assert_eq!(error_detail(body.as_bytes()), expected, "{body}");
        }
    }

    #[test]
    fn error_detail_truncates_long_unknown_body() {
        let detail = error_detail("x".repeat(5000).as_bytes());
        assert_eq!(detail.len(), ERROR_DETAIL_LIMIT + TRUNCATED_MARKER.len());
    }
}
