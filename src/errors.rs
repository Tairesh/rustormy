use crate::models::Provider;
use std::fmt::Write;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum RustormyError {
    #[error("Failed to parse command line arguments: {0}")]
    CliError(#[from] clap::Error),
    #[error("Failed to find config file: {0}")]
    ConfigNotFound(&'static str),
    #[error("Failed to read file: {0}")]
    ReadError(#[from] std::io::Error),
    #[error("Failed to parse config file: {0}")]
    ConfigParseError(#[from] toml::de::Error),
    #[error("Failed to save config file: {0}")]
    ConfigSaveError(#[from] toml::ser::Error),
    #[error("Invalid coordinates: latitude {lat}, longitude {lon}")]
    InvalidCoordinates { lat: f64, lon: f64 },
    #[error("No location provided. Please specify a city or coordinates.")]
    NoLocationProvided,
    #[error("Missing API key")]
    MissingApiKey,
    #[error("All weather providers failed:{}", format_attempts(.0))]
    AllProvidersFailed(Vec<(Provider, RustormyError)>),
    #[error("Invalid configuration: {0}")]
    InvalidConfiguration(&'static str),
    #[error("HTTP request failed: {0}")]
    HttpRequestFailed(reqwest::Error),
    #[error("HTTP {status}{}{detail}", if detail.is_empty() { "" } else { ": " })]
    HttpStatus {
        status: reqwest::StatusCode,
        detail: String,
    },
    #[error("Failed to decode API response: {0}")]
    ResponseDecodeFailed(serde_json::Error),
    #[error("City not found: {0}")]
    CityNotFound(String),
    #[error("API returned an error: {0}")]
    ApiReturnedError(String),
    #[error("Failed to encode JSON output: {0}")]
    JsonSerializeError(#[from] serde_json::Error),
    #[error("Failed to locate cache file: {0}")]
    CacheFindError(&'static str),
}

fn format_attempts(attempts: &[(Provider, RustormyError)]) -> String {
    let mut text = String::new();
    for (provider, error) in attempts {
        // Writing to a String never fails.
        let _ = write!(text, "\n  {provider:?}: {error}");
    }
    text
}

impl From<reqwest::Error> for RustormyError {
    fn from(mut error: reqwest::Error) -> Self {
        if let Some(url) = error.url_mut() {
            crate::weather::http::redact_url(url);
        }
        Self::HttpRequestFailed(error)
    }
}
