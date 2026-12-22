mod app;
mod cache;
mod config;
mod display;
mod errors;
mod live;
mod location;
mod logging;
#[cfg(test)]
mod mock_server;
mod models;
#[cfg(test)]
mod tests;
mod weather;

use app::App;

fn main() {
    App::new().run();
}
