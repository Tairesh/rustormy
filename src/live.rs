use crate::app::App;
use crate::display::footer::format_footer;
use crate::display::formatter::WeatherFormatter;
use crate::errors::RustormyError;
use crate::models::Weather;
use chrono::{DateTime, Local};
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use crossterm::{cursor, execute, terminal};
use std::io::{self, Write};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// How often to check whether the refresh in flight has finished.
const REFRESH_POLL: Duration = Duration::from_millis(100);

fn write_payload<W: Write>(writer: &mut W, text: &str) -> io::Result<()> {
    for line in text.split_inclusive('\n') {
        if let Some(stripped) = line.strip_suffix('\n') {
            writer.write_all(stripped.as_bytes())?;
            writer.write_all(b"\r\n")?;
        } else {
            writer.write_all(line.as_bytes())?;
        }
    }
    Ok(())
}

pub struct TerminalGuard;

impl TerminalGuard {
    pub fn enter() -> io::Result<Self> {
        terminal::enable_raw_mode()?;
        if let Err(e) = execute!(io::stdout(), terminal::EnterAlternateScreen, cursor::Hide) {
            let _ = terminal::disable_raw_mode();
            return Err(e);
        }
        Ok(Self)
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = execute!(io::stdout(), cursor::Show, terminal::LeaveAlternateScreen);
        let _ = terminal::disable_raw_mode();
    }
}

pub fn render(
    stdout: &mut io::Stdout,
    formatter: &WeatherFormatter,
    weather: &Weather,
    timestamp: DateTime<Local>,
    show_footer: bool,
    use_colors: bool,
    stale: bool,
) -> io::Result<()> {
    execute!(
        stdout,
        terminal::Clear(terminal::ClearType::All),
        cursor::MoveTo(0, 0),
    )?;
    let body = formatter.render_to_string(weather);
    write_payload(stdout, &body)?;
    if show_footer {
        let footer = format_footer(timestamp, use_colors, stale);
        stdout.write_all(footer.as_bytes())?;
        stdout.write_all(b"\r\n")?;
    }
    stdout.flush()?;
    Ok(())
}

struct LiveState {
    weather: Weather,
    updated_at: DateTime<Local>,
    stale: bool,
}

impl LiveState {
    fn new(weather: Weather, updated_at: DateTime<Local>) -> Self {
        Self {
            weather,
            updated_at,
            stale: false,
        }
    }

    fn refresh(&mut self, result: Result<Weather, RustormyError>, now: DateTime<Local>) {
        match result {
            Ok(weather) => {
                self.weather = weather;
                self.updated_at = now;
                self.stale = false;
            }
            Err(e) => {
                crate::warn!("Refresh failed: {e}");
                self.stale = true;
            }
        }
    }
}

pub fn run(app: &Arc<App>) -> Result<(), RustormyError> {
    let level = app.config().verbose();
    let use_colors = app.config().format().use_colors;
    let _capture = crate::logging::init_with_capture(level, use_colors);

    // First fetch runs before entering the alt screen so the user's
    // existing terminal contents stay visible during the initial API call.
    let mut state = LiveState::new(app.fetch_with_fallback()?, Local::now());

    // Drain any logs produced during the first fetch directly to stderr
    // so they remain in the user's scrollback after the alt-screen exits.
    crate::logging::flush_capture();

    let _terminal = TerminalGuard::enter()?;
    let mut stdout = io::stdout();
    let show_footer = app.config().live_mode_footer();
    let fetcher = Arc::clone(app);

    event_loop(
        &mut state,
        Duration::from_secs(app.config().live_mode_interval()),
        |timeout| {
            if event::poll(timeout)? {
                event::read().map(Some)
            } else {
                Ok(None)
            }
        },
        |state| {
            render(
                &mut stdout,
                app.formatter(),
                &state.weather,
                state.updated_at,
                show_footer,
                use_colors,
                state.stale,
            )
        },
        move || fetcher.fetch_with_fallback(),
    )
}

/// Refreshes run on a detached thread, at most one at a time, so quitting never waits for one.
/// `next_event` waits for a terminal event for at most the given time.
fn event_loop(
    state: &mut LiveState,
    interval: Duration,
    mut next_event: impl FnMut(Duration) -> io::Result<Option<Event>>,
    mut draw: impl FnMut(&LiveState) -> io::Result<()>,
    fetch: impl Fn() -> Result<Weather, RustormyError> + Clone + Send + 'static,
) -> Result<(), RustormyError> {
    draw(state)?;
    let mut deadline = Instant::now() + interval;
    let mut in_flight: Option<JoinHandle<_>> = None;

    loop {
        if let Some(refresh) = in_flight.take_if(|refresh| refresh.is_finished()) {
            let result = refresh
                .join()
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
            state.refresh(result, Local::now());
            draw(state)?;
            // Also discards `r` presses made during the refresh.
            deadline = Instant::now() + interval;
        }
        if in_flight.is_none() && Instant::now() >= deadline {
            in_flight = Some(thread::spawn(fetch.clone()));
        }

        let wait = if in_flight.is_some() {
            REFRESH_POLL
        } else {
            deadline.saturating_duration_since(Instant::now())
        };
        match next_event(wait)? {
            Some(Event::Key(KeyEvent {
                code,
                modifiers,
                kind: KeyEventKind::Press,
                ..
            })) => match (code, modifiers) {
                (KeyCode::Char('q') | KeyCode::Esc, _)
                | (KeyCode::Char('c'), KeyModifiers::CONTROL) => return Ok(()),
                (KeyCode::Char('r'), _) => deadline = Instant::now(),
                _ => {}
            },
            Some(Event::Resize(_, _)) => draw(state)?,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::sample_weather;
    use chrono::TimeZone;
    use std::cell::RefCell;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc::{self, Receiver, Sender};

    const HOUR: Duration = Duration::from_secs(3600);

    /// A fetch that reports its start and then blocks until released.
    /// The timeout only keeps a broken event loop from hanging the test.
    struct BlockedFetch {
        started: Receiver<()>,
        release: Sender<()>,
        finished: Arc<AtomicUsize>,
    }

    impl BlockedFetch {
        fn new() -> (
            Self,
            impl Fn() -> Result<Weather, RustormyError> + Clone + Send + 'static,
        ) {
            let (started_tx, started) = mpsc::channel();
            let (release, release_rx) = mpsc::channel();
            let release_rx = Arc::new(Mutex::new(release_rx));
            let finished = Arc::new(AtomicUsize::new(0));
            let counter = Arc::clone(&finished);
            let fetch = move || {
                let _ = started_tx.send(());
                let _ = release_rx
                    .lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(5));
                counter.fetch_add(1, Ordering::SeqCst);
                let mut weather = sample_weather();
                weather.description = "refreshed".to_string();
                Ok(weather)
            };
            (
                Self {
                    started,
                    release,
                    finished,
                },
                fetch,
            )
        }

        fn wait_started(&self) {
            self.started.recv_timeout(Duration::from_secs(5)).unwrap();
        }
    }

    fn key(code: KeyCode, modifiers: KeyModifiers) -> Event {
        Event::Key(KeyEvent::new(code, modifiers))
    }

    #[test]
    fn quit_keys_do_not_wait_for_refresh() {
        for (code, modifiers) in [
            (KeyCode::Char('q'), KeyModifiers::NONE),
            (KeyCode::Esc, KeyModifiers::NONE),
            (KeyCode::Char('c'), KeyModifiers::CONTROL),
        ] {
            let (blocked, fetch) = BlockedFetch::new();
            let mut state = LiveState::new(sample_weather(), Local::now());
            event_loop(
                &mut state,
                Duration::ZERO,
                |_| {
                    blocked.wait_started();
                    Ok(Some(key(code, modifiers)))
                },
                |_| Ok(()),
                fetch,
            )
            .unwrap();
            assert_eq!(blocked.finished.load(Ordering::SeqCst), 0, "{code:?}");
        }
    }

    #[test]
    fn refresh_keys_are_ignored_while_refresh_is_in_flight() {
        let (blocked, fetch) = BlockedFetch::new();
        let mut state = LiveState::new(sample_weather(), Local::now());
        let initial = state.weather.description.clone();
        let draws = RefCell::new(Vec::new());
        let mut step = 0;
        event_loop(
            &mut state,
            HOUR,
            |wait| {
                step += 1;
                let refresh = Some(key(KeyCode::Char('r'), KeyModifiers::NONE));
                Ok(match step {
                    1 | 3 => refresh,
                    2 => {
                        blocked.wait_started();
                        refresh
                    }
                    4 => Some(Event::Resize(80, 24)),
                    5 => {
                        blocked.release.send(()).unwrap();
                        None
                    }
                    _ if draws.borrow().last().unwrap() == "refreshed" => {
                        // A queued second refresh would shorten the wait.
                        assert!(wait > HOUR / 2, "{wait:?}");
                        Some(key(KeyCode::Char('q'), KeyModifiers::NONE))
                    }
                    _ => {
                        assert!(step < 5000, "refresh result was never shown");
                        thread::sleep(Duration::from_millis(1));
                        None
                    }
                })
            },
            |state| {
                draws.borrow_mut().push(state.weather.description.clone());
                Ok(())
            },
            fetch,
        )
        .unwrap();
        assert_eq!(*draws.borrow(), [&initial, &initial, "refreshed"]);
        assert_eq!(blocked.finished.load(Ordering::SeqCst), 1);
        assert!(blocked.started.try_recv().is_err());
    }

    #[test]
    fn refresh_retains_last_success_through_failures_and_recovers() {
        let initial = Local.timestamp_opt(1_800_000_000, 0).unwrap();
        let updated = initial + chrono::Duration::seconds(300);
        let recovered = updated + chrono::Duration::seconds(900);
        let mut state = LiveState::new(sample_weather(), initial);
        assert!(!state.stale);

        let mut next_weather = sample_weather();
        next_weather.description = "Latest successful reading".to_string();
        next_weather.humidity = 80;
        let expected = serde_json::to_value(&next_weather).unwrap();
        state.refresh(Ok(next_weather), updated);
        assert_eq!(serde_json::to_value(&state.weather).unwrap(), expected);
        assert_eq!(state.updated_at, updated);
        assert!(!state.stale);
        assert!(!format_footer(state.updated_at, false, state.stale).contains("(stale)"));

        // Both transient and other refresh errors must leave live mode usable.
        let http_error = reqwest::blocking::Client::new()
            .get("://invalid")
            .build()
            .unwrap_err();
        for error in [
            RustormyError::ApiReturnedError("provider unavailable".to_string()),
            RustormyError::HttpRequestFailed(http_error),
            RustormyError::NoLocationProvided,
        ] {
            state.refresh(Err(error), recovered);
            assert_eq!(serde_json::to_value(&state.weather).unwrap(), expected);
            assert_eq!(state.updated_at, updated);
            assert!(state.stale);
            assert_eq!(
                format_footer(state.updated_at, false, state.stale),
                format!(
                    "[q] quit  [r] refresh  •  last update: {} (stale)",
                    updated.format("%H:%M:%S")
                )
            );
        }

        let mut recovered_weather = sample_weather();
        recovered_weather.description = "Recovered reading".to_string();
        let expected = serde_json::to_value(&recovered_weather).unwrap();
        state.refresh(Ok(recovered_weather), recovered);
        assert_eq!(serde_json::to_value(&state.weather).unwrap(), expected);
        assert_eq!(state.updated_at, recovered);
        assert!(!state.stale);
        assert_eq!(
            format_footer(state.updated_at, false, state.stale),
            format!(
                "[q] quit  [r] refresh  •  last update: {}",
                recovered.format("%H:%M:%S")
            )
        );
    }

    fn capture(text: &str) -> Vec<u8> {
        let mut buf = Vec::new();
        write_payload(&mut buf, text).unwrap();
        buf
    }

    #[test]
    fn test_write_payload_empty() {
        assert_eq!(capture(""), b"");
    }

    #[test]
    fn test_write_payload_single_line_no_newline() {
        assert_eq!(capture("hello"), b"hello");
    }

    #[test]
    fn test_write_payload_single_line_with_newline() {
        assert_eq!(capture("hello\n"), b"hello\r\n");
    }

    #[test]
    fn test_write_payload_multi_line() {
        assert_eq!(capture("a\nb\nc\n"), b"a\r\nb\r\nc\r\n");
    }

    #[test]
    fn test_write_payload_no_trailing_newline_in_multiline() {
        assert_eq!(capture("a\nb\nc"), b"a\r\nb\r\nc");
    }
}
