# Changelog

All notable changes to this project will be documented in this file.
See [Keep a Changelog](https://keepachangelog.com/) for details.
This project adheres to [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- Add `provider` and `units` fields to JSON output.
- Add `--no-live` option to turn off live mode set in the config file.

### Changed

- rustormy no longer starts in live mode with JSON output. It used to mix the JSON with terminal control sequences. If
  your config file has `live_mode = true`, run `rustormy -o json --no-live` to get JSON.

### Fixed

- With `--units imperial`, OpenWeatherMap precipitation is converted to inches. rustormy used to show the value in
  millimeters with an `inch` label.
- Open-Meteo precipitation is shown per hour. rustormy used to show the 15-minute amount.
- Zero humidity no longer makes the dew point `NaN` with Open-Meteo, OpenWeatherMap, World Weather Online and Yr.
- With an empty or whitespace-only city and no coordinates, rustormy stops with `No location provided`. It used to send
  the blank name to the provider.
- `--interval` and `live_mode_interval` accept at most a year (31536000 seconds). A huge value used to crash live mode.

## [0.6.0] - 2026-12-23

### Added

- `--state` / `-s` and the config option `state` say which state or region a city is in, as in
  `rustormy -c Springfield --state CA`. A US state code or name means that state; any other value, such as `Ontario`,
  is a region. `-c "Springfield, CA, US"` and `-c "Springfield, CA" --state US` name the US state too.
- Traditional Chinese: `--lang zh-tw` or `language = "zh-tw"` in the config.

### Changed

- **Breaking:** rustormy no longer starts if `[format]`, `[format.color_theme]` or `[api_keys]` in the config file
  contains an unknown option. It used to ignore such options, so a typo went unnoticed. The error names the option and
  lists the valid ones.
- **Breaking:** rustormy no longer starts if the config file mixes top-level options from v0.3.4 or older, such as
  `units`, with a `[format]` or `[api_keys]` section. It used to drop some of those options without a warning. The
  error says where to move them.
- The `[api_keys]` section of the config file is optional.
- If a provider can't find the city, rustormy asks the next one. It used to stop with `City not found`.
- A provider without an API key is skipped with a warning (`-v`). Startup fails only if every configured provider lacks
  its key; one missing key used to be enough.
- When all providers fail, the error lists each of them with its reason. It used to show only the last one.

### Fixed

- Fixed missing and incorrect translations of weather conditions, mostly Korean.
- OpenWeatherMap, Yr, WeatherAPI and World Weather Online show the pressure at ground level, like the other providers,
  instead of sea level. For the last two, rustormy requests the elevation from Open-Meteo.
- Tomorrow.io finds two-part city queries such as `Paris, France` instead of failing with HTTP 400.
- OpenWeatherMap labels a city lookup with the city it found, translated when its geocoder has the output language,
  not the nearest place in its weather data (`Columbia` for Springfield, California).
- A config file without `providers` uses `open_meteo`, as the README says. rustormy used to stop with
  `At least one provider must be specified`.
- A misspelled top-level option in the config file could make rustormy rewrite the file without it. rustormy now
  reports the error and leaves the file unchanged.
- When rustormy migrates a config file from v0.3.4 or older, it saves the original as `config.toml.bak` and replaces
  the file atomically. If it cannot replace the file, it prints a warning, leaves the original in place and still uses
  its settings.
- A config file error shows the line number and the option with the problem. It used to print the whole file, including
  API keys.
- Startup errors, such as an invalid configuration, are printed as readable text instead of Rust debug output,
  or as `{"error": "..."}` with JSON output.
- With `--units imperial`, pressure is shown in inches of mercury (`29.92 inHg`). WeatherAPI and Tomorrow.io used to
  show the inHg value with an `hPa` label (`30 hPa`); the other providers showed hPa. In JSON output, `pressure` is
  now a decimal number in the selected unit system: hPa (`1013.0`) or inHg (`29.92`).
- `--city` replaces the whole saved location. With coordinates in the config file, rustormy kept querying them and
  labeled the result with the new city name. `--lat`/`--lon` replace a saved city the same way, so with
  `show_city_name = true` they need `-c <label>` too.
- With both `city` and coordinates in the config file, WeatherAPI, WorldWeatherOnline and Tomorrow.io query the
  coordinates, like the other providers. They used to query the city name.
- A `lat` without `lon`, or a `lon` without `lat`, is a configuration error. It used to be ignored when `city` was set.
- The geocoding cache can no longer fail the weather request. With a corrupted cache entry or an unwritable cache
  directory, rustormy logs a warning and asks the geocoder instead. A city name containing `/` used to fail the
  request and is now cached like any other. Two rustormy processes writing the same entry at once can't leave it
  half-written. Entries are also keyed by the geocoding provider, so cities cached by older versions are looked up
  once more.

## [0.5.4] - 2026-12-22

### Fixed

- Verbosity no longer affects provider fallback. With `-vvv`, an unreadable provider response used to stop rustormy
  instead of moving on to the next provider.
- An HTTP error status now always counts as a provider failure and triggers fallback. The error message shows the
  status together with the provider's explanation, e.g. `HTTP 401 Unauthorized: Invalid API key`.
- Live mode responds to keys and terminal resizing during a refresh, so you can quit without waiting for slow
  providers. Pressing `r` while a refresh is running does nothing.

### Security

- rustormy masks API keys as `***` in `-vvv` request URLs and in HTTP error messages. Before this fix, a timeout or
  connection error printed your key to stderr even without `-v`.

### Changed

- Updated dependencies to their latest versions.

## [0.5.3] - 2026-10-26

### Fixed

- Live mode keeps running when a refresh fails. You keep the last reading on screen, the footer shows `(stale)`, and
  rustormy tries again after the regular interval.
- Every fetch starts from the first configured provider, so rustormy goes back to your primary provider once it
  recovers.

### Changed

- Updated dependencies to their latest versions.

## [0.5.2] - 2026-06-19

### Fixed

- Fixed a bug [#36 Yr/met.no provider doesn't convert units to imperial](https://github.com/Tairesh/rustormy/issues/36).

## [0.5.1] - 2026-06-10

### Added

- Tiered diagnostic logging via `-v` / `-vv` / `-vvv` (or `verbose = 0..=3` in the config file). All logs go to stderr,
  so they don't pollute `--format=json` output piped through `jq` or similar tools.
    - `-v` shows warnings: when a provider fails and we fall back to the next one, when OpenUV is unavailable, or when
      a translation key is missing.
    - `-vv` adds one-line summaries of every HTTP request (provider, operation, status, latency) and geocoding cache
      hits/misses. URLs and API keys are not shown at this level.
    - `-vvv` adds full request URLs and truncated response bodies for debugging. URLs at this level include API keys —
      don't share captured output verbatim.
- In live mode, log lines produced inside the alternate screen are buffered and flushed to stderr after you exit, so
  the UI stays clean during the session and you still see what happened on quit.
- Distinct night-time icons and ASCII art for Light Showers and Heavy Showers, completing the day/night icon set
  started in 0.5.0.

### Fixed

- A transient OpenUV failure no longer aborts the weather fetch. UV index is silently omitted (with a `-v` warning if
  enabled) and the rest of the data still displays normally.

## [0.5.0] - 2026-05-06

### Added

- Live mode key bindings: `q` / `Esc` / `Ctrl+C` quit immediately, `r` forces an immediate refresh.
- Optional one-line footer in live mode showing key hints and the last-update timestamp.
  Toggle via `live_mode_footer = true|false` in the config file or `--no-footer` on the CLI.
- Distinct night-time icons and ASCII art for Clear and Partly Cloudy conditions. The moon (🌙) replaces the sun
  (☀️) at night, and Partly Cloudy switches to a moon-and-cloud combination. Day/night is detected automatically
  per location and updates live as the sun crosses the horizon
  ([#29](https://github.com/Tairesh/rustormy/pull/29)).
- `is_day`, `latitude`, and `longitude` fields in JSON output.

### Changed

- JSON output: `location_name` is now nested as `location.name`, alongside `location.latitude` and
  `location.longitude`. Scripts parsing JSON output should switch from `location_name` to `location.name`.

### Fixed

- Live mode now uses the terminal's alternate screen buffer, so your existing terminal contents are preserved on exit
  ([#28](https://github.com/Tairesh/rustormy/pull/28)).
- World Weather Online: trailing whitespace in weather descriptions (e.g. `"Cloudy "`) is now trimmed.

## [0.4.4] - 2026-04-07

### Fixed

- Fixed a crash that could occur when all providers had been exhausted.
- OpenUV rate limit and quota errors no longer cause a failure — UV index is simply omitted when the API quota is
  exceeded.

## [0.4.3] - 2026-04-01

### Changed

- UV index is now displayed with one decimal place of precision.

### Fixed

- Improve code quality and maintainability by refactoring and adding prehooks with correct clippy --all-targets check.
- Fixed Yr.no provider showing "Unknown" for many valid weather conditions (sleet, thunderstorms, showers, fair weather,
  etc.).

## [0.4.2] - 2026-02-18

### Added

- Added Yr.no as a new weather data provider option (`yr` in config/CLI, no API key required).
- Added naive Korean translations (mostly machine-generated, so may contain errors)

### Changed

- Updated dependencies to their latest versions.

## [0.4.1] - 2025-09-15

### Fixed

- Fixed incorrect wind direction arrows [#8](https://github.com/Tairesh/rustormy/issues/8).
  Now these arrows are pointed in the direction the wind blows to, not where it comes from.
  Thanks to [@necromeo](https://github.com/necromeo) for the issue and this fix!
- Fixed incorrect path to config file on Windows in README.
  Thanks to [@showhwa](https://github.com/showhwa) for this fix!

## [0.4.0] - 2025-09-10

### Added

- Added [Weatherbit.io](https://www.weatherbit.io/) as a new weather data provider option
  (`weather_bit` or `wb` in config/CLI, `api_keys.weather_bit` for API key in config file).
- Added [Tomorrow.io](https://www.tomorrow.io/) as a new weather data provider option
  (`tomorrow_io` or `ti` in config/CLI, `api_keys.tomorrow_io` for API key in config file).
- Added [OpenUV](https://www.openuv.io/) as a new UV index data provider option
  (`api_keys.open_uv` for API key in config file). If API key is provided, UV index will be fetched
  and displayed along with other weather data even if the main weather provider does not provide UV index.

### Changed

- Changed config file structure to use sections for better organization.
  API keys and text formatting are now grouped under their respective sections.
  Old config file structure is still supported for backward compatibility.
  If you encounter any migration issues (from config file v0.3.4 or older),
  please [report](https://github.com/Tairesh/rustormy/issues/new?template=bug_report.md) them.

### Fixed

- Refactored config file handling to support backward compatibility and easier future changes.
- Added more unit tests for checking config file parsing and migration.
- Improved code quality and maintainability.

## [0.3.4] - 2025-09-08

### Added

- Added new weather data provider: [WeatherAPI.com](https://weatherapi.com/) (`weather_api` or `wa` in config/CLI).
- Added `api_key_wa` option to config file for WeatherAPI.com API key.

### Fixed

- Fixed incorrect icon detection for weather conditions provided by World Weather Online provider.
- Improved code quality and maintainability.

## [0.3.3] - 2025-09-07

### Added

- Added option `connect_timeout` to config file to set providers' APIs connection timeout in seconds (default is 10
  seconds).

### Changed

- Slightly changed default colors for better readability.
- Improved code quality and maintainability.

## [0.3.2] - 2025-09-04

### Added

- Added wind info in one-line mode.

### Fixed

- Fixed minor bugs and improved code quality.

## [0.3.1] - 2025-09-01

### Added

- Added UV index to weather information display (only supported by World Weather Online provider for now).
- Added dew point to weather information (calculated from temperature and humidity by Magnus formula).
- Added `--align-right` CLI option to align labels to the right in text output (as `align_right` config option).

### Changed

- Changed default layout, now precipitation is shown in separate line, humidity and dew point are shown together.

### Fixed

- Fixed bug with World Weather Online not working in different languages.
- Minor code improvements and optimizations.

## [0.3.0] - 2025-08-31

### Added

- Now `rustormy` will try to get data from other providers if the first one fails.
- Added `providers` option to config file to specify a list of providers in order of preference.
- Added `-v/--verbose` option to show error details when a provider fails.
- Implemented simple file cache for getting coordinates from city names to reduce API calls.
- Added `use_geocoding_cache` option to config file to enable/disable caching (disabled for default).
- Added `--no-cache` CLI option to disable caching for current run (overrides config file).
- Added `--clear-cache` CLI option to clear cache directory and exit.

### Changed

- Deprecated config file option `provider` in favor of `providers` which accepts a list of providers in order of
  preference. Old name is still supported for backward compatibility. Also `--provider` CLI option is still supported
  and will override config file providers list with a single provider.

### Fixed

- Improved code quality and maintainability.

## [0.2.2] - 2025-08-30

### Added

- Add World Weather Online as a new weather data provider option (`--provider wwo` or `provider = "wwo"` in config).
- Support for multiple API keys via config file (`api_key_owm` for OpenWeatherMap and `api_key_wwo` for World Weather
  Online).
- More unit tests for better coverage.

### Changed

- Config file option `use_degrees_for_wind` renamed to `wind_in_degrees` for clarity. Old name is still supported for
  backward compatibility.
- Removed some dependencies to reduce binary size.
- Improved error handling and messages.

### Fixed

- Wind speed now displays one decimal place.

### Removed

- Config file option `api_key` removed due to introduction of multiple providers. Use `api_key_owm` for OpenWeatherMap
  and `api_key_wwo` for World Weather Online instead. Old name is still supported for backward compatibility. Each
  provider will check for its own API key first, then fallback to `api_key` if not found.

## [0.2.1] - 2025-08-29

### Added

- Add option `align_right` to config file for aligning labels to the right in text output. By default,
  labels are left-aligned.

### Changed

- Improved code quality and maintainability by using `enum_dispatch` for weather providers.

### Fixed

- Fix negative coordinates being parsed as unexpected arguments.

## [0.2.0] - 2025-08-28

### Added

- Add `--one-line` option to display weather information in a single line.
- Add `--text-mode` option to CLI and `text_mode` option to config file to choose between `full` (default), `compact`
  and `one_line` modes.
- Implement automatic config file migration for `compact_mode` to `text_mode`.

### Changed

- Temperature now shows only one decimal place for better readability.

### Removed

- :boom: Config file option `compact_mode` removed due to introduction of multiple text modes. Use
  `text_mode = "compact"`
  instead. `--compact` CLI option is still supported though.

## [0.1.5] - 2025-08-27

### Added

- Compact mode (`--compact` in cli or `compact_mode = true` in config) to use only 5 lines of output and less width
  without labels.
- Option to show wind direction in degrees instead of arrows (`--degrees` in cli or `use_degrees_for_wind = true` in
  config).
- Unit tests for verifying correct formatting in different modes and configurations.

### Changed

- The following CLI options have been renamed. Old names are still supported for backward compatibility:
    - `--show-city-name` to `--name`
    - `--use-colors` to `--colors`
    - `--live-mode` to `--live`
    - `--live-mode-interval` to `--interval`
    - `--output-format` to `--format`
    - `--language` to `--lang`

## [0.1.4] - 2025-08-27

### Added

- 🎌 Multilanguage support. Added translations for Russian and Spanish languages. More languages to come, contributions
  welcome!

### Changed

- Use arrow icons for wind direction instead of degrees.
- Improved code quality.

## [0.1.3] - 2025-08-26

### Added

- Live mode (periodically fetch and display updated weather data).

### Fixed

- Minor refinements and optimizations.

## [0.1.2] - 2025-08-26

### Added

- Added this changelog file.
- Added automatic cargo publish on new git tag via GitHub Actions.

### Fixed

- Fixed build issue on Windows.
- Refactored codebase for better maintainability and readability.
- Improved error handling.
- Updated dependencies to their latest versions.

## [0.1.1] - 2025-08-25

### Added

- Support for [OpenWeatherMap](https://openweathermap.org/) as an alternative weather data provider.
- Ability to choose weather data provider via configuration file or command-line argument.

## [0.1.0] - 2025-08-25

Initial release.

### Added

- Fetch and display weather data from [OpenMeteo](https://open-meteo.com/)
- Basic configuration options via XDG config file and command-line arguments.
- Support for city name or latitude/longitude input.
- ANSI color support.
- JSON output support.
- Metric and imperial units support.
