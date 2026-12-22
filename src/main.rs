mod app;
mod cache;
mod config;
mod display;
mod errors;
mod live;
mod logging;
#[cfg(test)]
mod mock_server;
mod models;
#[cfg(test)]
mod tests;
mod weather;

use app::App;
use errors::RustormyError;
use std::error::Error;
use std::process::ExitCode;

fn main() -> ExitCode {
    match App::new() {
        Ok(app) => {
            app.run();
            ExitCode::SUCCESS
        }
        Err(error) => {
            // Not `Debug`: for a config error it prints the whole file, including API keys
            eprint!("Error: {error}");
            // reqwest's own text is just "builder error"
            if let RustormyError::HttpRequestFailed(error) = &error {
                let mut source = error.source();
                while let Some(cause) = source {
                    eprint!(": {cause}");
                    source = cause.source();
                }
            }
            eprintln!();
            ExitCode::FAILURE
        }
    }
}
