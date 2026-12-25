# rustormy

Minimal and neofetch-like weather CLI with multiple data providers support, ASCII icons, ANSI colors, localization and
various output modes.

[![Tests](https://github.com/Tairesh/rustormy/actions/workflows/tests.yml/badge.svg)](https://github.com/Tairesh/rustormy/actions/workflows/tests.yml)
[![Crates.io](https://img.shields.io/crates/v/rustormy.svg)](https://crates.io/crates/rustormy)
[![AUR package](https://repology.org/badge/version-for-repo/aur/rustormy.svg?minversion=0.6.0)](https://repology.org/project/rustormy/versions)
[![Commit activity](https://img.shields.io/github/commit-activity/m/tairesh/rustormy)](https://github.com/Tairesh/rustormy/commits/main)

[// Tokei.rs is gone for a long time but I hope we will have this badge back some day]: # ([![Lines of code]&#40;https://tokei.rs/b1/github/Tairesh/rustormy?category=code&#41;]&#40;https://github.com/Tairesh/rustormy/tree/main&#41;)

![Screenshot](.github/assets/live.png)

---

## Current features

- Fetch weather data from multiple providers:
    - [OpenMeteo](https://open-meteo.com/) (default, no API key required)
    - [Yr.no](https://www.yr.no/) (no API key required)
    - [OpenWeatherMap](https://openweathermap.org/)
    - [World Weather Online](https://www.worldweatheronline.com/)
    - [WeatherAPI.com](https://www.weatherapi.com/)
    - [Weatherbit.io](https://www.weatherbit.io/)
    - [Tomorrow.io](https://www.tomorrow.io/weather-api/)
    - [OpenUV](https://www.openuv.io/) (for UV index data, can be used alongside any main weather provider)
- Automatically fall back to the next provider if the primary one is unavailable (e.g., due to API limits)
- Display current temperature, "feels like" temperature, weather conditions, wind speed and direction,
  humidity, precipitation, atmospheric pressure, dew point, and UV index (if supported by the provider)
- Render ASCII art icons for weather conditions
- Support ANSI colors in terminal output
- Provide geocoding by city name or latitude/longitude input
- Cache geocoding results to reduce API calls (optional)
- Support multiple languages (English, Russian and some auto-generated translations to other languages)
- Support automatic conversion between imperial and metric units
- Provide various text output modes (full, compact, one-line) and JSON output
- Support live mode for periodically updating weather data
- Cross-platform (Linux, macOS, Windows)

## Planned features

- More weather-related information (e.g. sunrise/sunset times, moon phase, etc.)
- More ASCII art icons for different weather conditions (also different for day and night)
- More weather data providers
- More customization options (e.g. colors, layout, etc.)
- More languages
- Improved test coverage
- Homebrew, nix, rpm, deb packages
- Docker image (just for fun)

## Installation

You can install `rustormy` using `cargo`:

```sh
cargo install rustormy
```

Or download a precompiled binary from the [releases page](https://github.com/Tairesh/rustormy/releases).

## Configuration

`rustormy` can be configured using a configuration file in TOML format.
It will be created automatically on first run if it does not exist.
To select a location of this file, `rustormy` uses the standard platform-specific directories:

On Linux, it uses
the [XDG base directory](https://standards.freedesktop.org/basedir-spec/basedir-spec-latest.html)
and the [XDG user directory](https://www.freedesktop.org/wiki/Software/xdg-user-dirs/) specifications.
By default, the configuration file will be located at `~/.config/rustormy/config.toml`.

On macOS, it uses
the [Standard Directories](https://developer.apple.com/library/content/documentation/FileManagement/Conceptual/FileSystemProgrammingGuide/FileSystemOverview/FileSystemOverview.html#//apple_ref/doc/uid/TP40010672-CH2-SW6).
The configuration file will be located at `$HOME/Library/Application Support/rustormy/config.toml`.

On Windows, it uses
the [Known Folder](https://msdn.microsoft.com/en-us/library/windows/desktop/bb776911(v=vs.85).aspx) system.
The configuration file will be located at `%APPDATA%\rustormy\config\config.toml`.

If the configuration file contains an unknown option, `rustormy` reports an error and leaves the file unchanged.
On first run, it converts a configuration file from v0.3.4 or older to the current format and saves the original
next to it as `config.toml.bak`. If the file cannot be replaced, `rustormy` prints a warning, uses the old settings and
tries again on the next run.

### Configuration file options

#### Providers

Default provider is `open_meteo`.

```toml
providers = ["open_meteo"]
```

Possible values: `open_meteo`, `open_weather_map`, `world_weather_online`, `weather_api`, `weather_bit`, `tomorrow_io`,
`yr`.
You can also use short names: `om`, `owm`, `wwo`, `wa`, `wb`, `ti`, `yr`, respectively.
Note that all providers except `open_meteo` and `yr` require an API key.
You can specify multiple providers in the `providers` array to try them in order. If a provider fails, can't find the
city or has no API key, `rustormy` moves on to the next one (run with `-v` to see why). If all of them fail, the error
lists every provider with its reason.

Example:

```toml
providers = ["tomorrow_io", "weather_api", "world_weather_online", "open_weather_map", "weather_bit", "yr", "open_meteo"]
```

---

#### Location

You can specify location either by `city` name or by `lat` and `lon` coordinates.
If both are provided, providers query the coordinates and `city` only labels the output (OpenWeatherMap, WeatherAPI,
WorldWeatherOnline and Tomorrow.io show the place name they return instead).
You can skip this section and pass the location on the command line: `--city`, or `--lat` with `--lon`, replaces the
whole saved location. Showing the city name needs a city, so with `show_city_name = true` pass a label along with the
coordinates: `rustormy -c Home --lat 51.5 --lon -0.12`.

Example:

```toml
city = "London"
lat = 51.5074
lon = -0.1278
```

`state` (`--state` / `-s`) picks the right city when several share a name. A US state code or name means that state
(`--state CA`, `--state California`); any other value is a region, such as `--state Ontario`. `City, ST, US`, or
`City, ST` with `--state US`, names the US state too. `state` needs `city` and cannot be used with `lat`/`lon`.

---

#### Live mode

Live mode can be enabled with `live_mode = true` to update weather data every `live_mode_interval` seconds
(default is 300 seconds, i.e., 5 minutes). It uses the terminal's alternate screen buffer, so the original
screen is restored on exit. While in live mode, press `q`, `Esc`, or `Ctrl+C` to quit, or `r` to force an
immediate refresh. The keys keep working during a refresh. Only one refresh runs at a time, so pressing `r`
while one is running does nothing.

A footer with key hints and the last-update timestamp is shown by default. If a refresh fails, the last reading
stays on screen and the footer adds `(stale)`. Set `live_mode_footer = false` (or pass `--no-footer` on the
command line) to hide the footer. This also hides the `(stale)` marker, so an outdated reading looks the same as
a fresh one.

Live mode can't print JSON, so rustormy stops with an error if you combine it with `output_format = "json"` or
`-o json`. If the config file has `live_mode = true`, add `--no-live` to get JSON.

```toml
live_mode = false
live_mode_interval = 300
live_mode_footer = true
```

---

#### Geocoding cache

We recommend turning this on: rustormy then remembers the coordinates or elevation of each city you look up and makes
fewer API requests next time. It is off by default. Weather data is never cached.

```toml
use_geocoding_cache = true
```

---

#### Verbosity level

`rustormy` writes diagnostic logs to stderr. The level is set via `verbose` in the config file or by repeating `-v`
on the command line:

| Level | Flag   | What you'll see                                                                            |
|-------|--------|--------------------------------------------------------------------------------------------|
| 0     | (none) | Silent (only fatal errors).                                                                |
| 1     | `-v`   | Warnings: provider fallback, OpenUV failures, missing translations.                        |
| 2     | `-vv`  | + Per-request summaries (provider, operation, HTTP status, latency) and cache hits/misses. |
| 3     | `-vvv` | + Full request URLs (API keys redacted) and truncated response bodies.                     |

Logs always go to stderr, so `2>/dev/null` keeps stdout clean for piping. In live mode, logs produced inside the
alternate screen are buffered and flushed to stderr after you exit, so the UI stays clean during the session.

```toml
verbose = 0
```

---

#### Connect timeout

Timeout for each HTTP request in seconds, from connecting to reading the full response (default is 10 seconds).
One weather update can make several requests in a row (geocoding and weather for each provider it tries, then
OpenUV), so it can take several times longer than this value.

```toml
connect_timeout = 10
```

---

#### API keys

Some weather data providers require an API key to access their services.
You can obtain free API keys by signing up on their websites:

- [OpenWeatherMap](https://home.openweathermap.org/users/sign_up)
- [World Weather Online](https://www.worldweatheronline.com/developer/)
- [WeatherAPI.com](https://www.weatherapi.com/signup.aspx)
- [Weatherbit.io](https://www.weatherbit.io/account/create)
- [Tomorrow.io](https://www.tomorrow.io/weather-api/)
- [OpenUV](https://www.openuv.io/) *

```toml
[api_keys]
open_weather_map = ""
world_weather_online = ""
weather_api = ""
weather_bit = ""
tomorrow_io = ""
open_uv = ""
```

(*) OpenUV only provides UV index data, so you can't use it as the main weather provider. If you provide an API key for
OpenUV, `rustormy` will show the UV index alongside other weather data even if the main weather provider does not
provide it.

---

#### Formatting options

```toml
[format]
# Output format can be `text` or `json`
output_format = "text"
# Text mode can be `full`, `compact`, or `one_line`
# `compact` mode shows same info as `full` but without labels and trailing empty lines
# `one_line` mode shows only temperature and weather condition in a single line
text_mode = "full"
# If `use_colors` is set to true, ANSI colors will be used in text output
use_colors = false
# If `show_city_name` is set to true, city name will be shown in output (if available)
show_city_name = false
# If `align_right` is set to true, labels will be aligned to the right in text output
align_right = false
# If `wind_in_degrees` is set to true, wind direction will be shown in degrees (e.g., 270°) instead of arrows
wind_in_degrees = false
# Units can be `metric` (Celsius, m/s, mm, hPa) or `imperial` (Fahrenheit, mph, inches, inHg)
units = "metric"
# Language codes: see `rustormy --help` for available codes
language = "en"
```

---

#### Color theme

You can customize colors for output elements using ANSI colors.
Supported colors are: `Black`, `Red`, `Green`, `Yellow`, `Blue`, `Magenta`, `Cyan`, `White`,
`BrightBlack`, `BrightRed`, `BrightGreen`, `BrightYellow`, `BrightBlue`, `BrightMagenta`, `BrightCyan`, `BrightWhite`.

```toml
[format.color_theme]
label = "BrightBlue"
location = "BrightWhite"
temperature = "BrightYellow"
wind = "BrightRed"
precipitation = "BrightCyan"
pressure = "BrightGreen"
humidity = "Blue"
```

## Usage

```
rustormy [OPTIONS]

Options:
  -c, --city <CITY>
          City name (required if lat/lon not provided)
  -s, --state <STATE>
          State or region of the city, such as California or CA
  -y, --lat <LAT>
          Latitude (required if city not provided)
  -x, --lon <LON>
          Longitude (required if city not provided)
  -p, --provider <PROVIDER>
          Weather data provider [possible values: om, owm, wwo, wa, wb, ti, yr]
  -u, --units <UNITS>
          Units for temperature, wind speed, precipitation and pressure [possible values: metric, imperial]
  -o, --format <OUTPUT_FORMAT>
          Output format [possible values: text, json]
  -g, --lang <LANGUAGE>
          Language for weather output [possible values: en, ru, es, ko, zh-tw]
      --name
          Show city name in output
      --colors
          Use colors in output
      --degrees
          Use degrees for wind direction in output
      --compact
          Compact mode for text output (short for `--text-mode compact`)
      --one-line
          One-line mode for text output (short for `--text-mode one_line`)
  -m, --text-mode <TEXT_MODE>
          Text output mode [possible values: full, compact, one_line]
      --align-right
          Align labels to the right in text output
  -l, --live
          Live mode - continuously update weather data every 5 minutes (or specified interval)
      --no-live
          Turn off live mode set in the config file
  -i, --interval <LIVE_MODE_INTERVAL>
          Live mode update interval in seconds (default: 300)
      --no-footer
          Hide the live-mode footer (key hints + last-update time)
      --no-cache
          Disable caching of geocoding results
      --clear-cache
          Clear cached geocoding results and exit
  -v, --verbose...
          Increase verbosity level (can be used multiple times)
  -h, --help
          Print help
  -V, --version
          Print version
```

## Examples

![Basic usage: `rustormy -c London`](.github/assets/basic.png)
![Colors: `rustormy -c Rome --colors`](.github/assets/colors.png)
![Imperial units: `rustormy -c Austin --colors -u imperial`](.github/assets/imperial.png)
![Spanish translation: `rustormy -c Valparaiso -g es --name --colors`](.github/assets/spanish.png)
![Compact and one-line modes](.github/assets/compact.png)
![Night mode icons](.github/assets/night.png)
![JSON output: `rustormy -c Ajax -o json`](.github/assets/json.png)

### JSON output

With `-o json`, rustormy prints one JSON document to stdout. Logs go to stderr. If rustormy can't get the
weather, it prints `{"error": "..."}` to stderr and exits with code 1.

The `provider` field is the provider that returned the weather, which can be a fallback. The `units` field is `metric`
(°C, m/s, mm, hPa) or `imperial` (°F, mph, inches, inHg).

```sh
rustormy -c London -o json | jq '{temperature, provider, units}'
```

### Diagnostic output

```sh
rustormy -c London -v          # warnings only (e.g. when a provider fails and we fall back)
rustormy -c London -vv         # one-line per-request summaries and cache hits/misses
rustormy -c London -vvv        # full request URLs and response bodies (for debugging only)
rustormy -c London -o json -vv 2>/dev/null | jq .   # logs go to stderr; stdout stays pure JSON
```

## License

This project is licensed under the MIT License. See the [LICENSE](LICENSE) file for details.

## Contributing

Contributions are welcome! Please open an issue or submit a pull request on GitHub.

This project uses [just](https://github.com/casey/just) for basic scripting. You can install it from cargo:

```sh
cargo install just
```

Use the following commands to run tests and lint the code before committing:

```sh
just fix    # Run cargo fix and cargo fmt to automatically fix code style issues
just check  # Run tests and clippy
```

To install git hooks that run these checks automatically before each commit:

```sh
just install-hooks
```

To run the application in development mode with specific options, use:

```sh
cargo run -- -c London --colors
```

## Acknowledgements

This project was originally heavily inspired by [stormy](https://github.com/ashish0kumar/stormy). Actually, it started
as a full clone
of `stormy`, just in Rust. Then I added more features, but kept the name similar to honor the original project.

Also, [wttr.in](https://wttr.in) was a big inspiration for this project.

## Disclaimer

This project is not affiliated with or endorsed by any of the weather data providers mentioned above.
It's a personal project developed for learning and experimentation purposes.

