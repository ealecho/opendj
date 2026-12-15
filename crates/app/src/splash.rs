//! The splash screen (ui/splash.slint): the openDJ logo on a wave-contour
//! background, shown from the moment the graphics are picked until the
//! main window is up. Its status line names the step openDJ is on
//! (audio, library, window, plugins, controllers) and a line along its
//! bottom edge fills as they go by. Settings › Appearance › Theme turns it
//! off; it is on by default. About openDJ opens the same card, with the
//! credits in place of the step ([`show_about`]).
//!
//! Startup runs on the main thread before Slint's event loop, so nothing
//! would draw between steps. [`Splash::step`] runs the event loop just
//! long enough for the splash to draw the new step (one frame, at most
//! [`PAINT_WAIT`]), then hands back to startup.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use slint::winit_030::winit::dpi::PhysicalPosition;
use slint::winit_030::WinitWindowAccessor;
use slint::{ComponentHandle, Timer, TimerMode};

use crate::settings;
use crate::SplashWindow;

/// The setting: show the splash screen at start (default on).
pub const KEY: &str = "splash_screen";

/// The longest one step waits for the splash to draw, so a window that
/// never draws (hidden, or on a screen that's off) can't hold startup up.
const PAINT_WAIT: Duration = Duration::from_millis(150);

/// The shortest time the splash stays up, so a quick start still shows it
/// long enough to read rather than as a flash.
const MIN_SHOWN: Duration = Duration::from_millis(3500);

/// How long the splash waits to close after the main window's event loop
/// starts: `delay` for the main window to draw, longer if the splash has
/// been up less than [`MIN_SHOWN`] by then.
fn close_delay(shown_for: Duration, delay: Duration) -> Duration {
    delay.max(MIN_SHOWN.saturating_sub(shown_for))
}

/// Whether the splash screen shows at start.
pub fn enabled() -> bool {
    settings::flag(KEY, true)
}

/// The version shown and its badge, from the Cargo version and the build:
/// "0.9.8-dev" from a nightly is "0.9.8" with Nightly, from a plain build
/// with Dev; a release shows its number alone, or with Lite in openDJ Lite.
fn version_and_badge(version: &str, nightly: bool, lite: bool) -> (String, &'static str) {
    let (number, pre) = version.split_once('-').unwrap_or((version, ""));
    let badge = if nightly {
        "Nightly"
    } else if !pre.is_empty() {
        "Dev"
    } else if lite {
        "Lite"
    } else {
        ""
    };
    (number.to_string(), badge)
}

/// Bottom left of About openDJ.
const CREDITS: &str = "Designed by DJ Nahuel in Oakland, CA · GPL-2.0-or-later";

thread_local! {
    /// About openDJ while it is open.
    static ABOUT: RefCell<Option<SplashWindow>> = const { RefCell::new(None) };
}

/// The version and badge on a new splash window.
fn new_window() -> Result<SplashWindow, slint::PlatformError> {
    let window = SplashWindow::new()?;
    let (version, badge) = version_and_badge(
        env!("CARGO_PKG_VERSION"),
        option_env!("OPENDJ_NIGHTLY") == Some("true"),
        crate::edition::LITE,
    );
    window.set_version(version.into());
    window.set_badge(badge.into());
    Ok(window)
}

/// Opens About openDJ (the splash card with the credits), or brings it to
/// the front if it is open.
pub fn show_about() {
    ABOUT.with(|about| {
        let mut about = about.borrow_mut();
        if about.is_none() {
            let window = match new_window() {
                Ok(w) => w,
                Err(e) => {
                    eprintln!("about: {e}");
                    return;
                }
            };
            window.set_about(true);
            window.set_status(CREDITS.into());
            window.on_dismiss(|| {
                // Dropped after this callback returns, not inside it.
                slint::Timer::single_shot(Duration::ZERO, || {
                    ABOUT.with(|a| {
                        if let Some(w) = a.borrow_mut().take() {
                            let _ = w.hide();
                        }
                    })
                });
            });
            *about = Some(window);
        }
        if let Some(w) = about.as_ref() {
            if let Err(e) = w.show() {
                eprintln!("about: {e}");
            }
            center(w);
            w.window().with_winit_window(|w| w.focus_window());
        }
    });
}

/// The splash window while it shows.
pub struct Splash {
    window: SplashWindow,
    /// Set while [`Splash::step`] waits for a frame: the first of the frame
    /// and the timeout to see it ends the wait, and only that one, so no
    /// stray quit is left for the main window's event loop.
    waiting: Rc<Cell<bool>>,
    timeout: Timer,
    /// When it opened, for [`MIN_SHOWN`].
    opened: Instant,
}

impl Splash {
    /// Opens the splash screen, unless it is turned off or can't open.
    ///
    /// Not on Wayland (`wayland`): there its first frames can wait forever
    /// for the compositor (wgpu's present blocks in `wl_display_dispatch`
    /// while startup holds the event loop), so openDJ never got past it
    /// (#1688).
    pub fn open(wayland: bool) -> Option<Self> {
        if !enabled() {
            return None;
        }
        if wayland {
            eprintln!("splash screen: off on Wayland");
            return None;
        }
        let window = new_window()
            .map_err(|e| eprintln!("splash screen: {e}"))
            .ok()?;
        let waiting = Rc::new(Cell::new(false));
        {
            let waiting = waiting.clone();
            let notifier = window.window().set_rendering_notifier(move |state, _| {
                if matches!(state, slint::RenderingState::AfterRendering) && waiting.replace(false)
                {
                    let _ = slint::quit_event_loop();
                }
            });
            if let Err(e) = notifier {
                eprintln!("splash screen: {e:?}");
            }
        }
        window
            .show()
            .map_err(|e| eprintln!("splash screen: {e}"))
            .ok()?;
        center(&window);
        Some(Splash {
            window,
            waiting,
            timeout: Timer::default(),
            opened: Instant::now(),
        })
    }

    /// Shows the step openDJ is starting on, with `detail` (what it found,
    /// or "" for none) after it, and the bottom line filled to `progress`
    /// (0 to 1); returns once the splash has drawn it.
    pub fn step(&self, status: &str, detail: &str, progress: f32) {
        self.window.set_status(status.into());
        self.window.set_detail(detail.into());
        self.window.set_progress(progress);
        self.window.window().request_redraw();
        self.waiting.set(true);
        let waiting = self.waiting.clone();
        self.timeout
            .start(TimerMode::SingleShot, PAINT_WAIT, move || {
                if waiting.replace(false) {
                    let _ = slint::quit_event_loop();
                }
            });
        if let Err(e) = slint::run_event_loop() {
            eprintln!("splash screen: {e}");
        }
        self.waiting.set(false);
        self.timeout.stop();
    }

    /// Closes the splash `delay` after the main window's event loop starts,
    /// so the main window has drawn by then, and not before it has been up
    /// for [`MIN_SHOWN`]. Keep the timer returned until it has fired.
    pub fn close_after(self, delay: Duration) -> Timer {
        self.window.set_progress(1.0);
        self.window.set_status("Ready".into());
        self.window.set_detail("".into());
        let delay = close_delay(self.opened.elapsed(), delay);
        let timer = Timer::default();
        let mut splash = Some(self);
        timer.start(TimerMode::SingleShot, delay, move || {
            if let Some(s) = splash.take() {
                let _ = s.window.hide();
            }
        });
        timer
    }
}

/// [`Splash::step`] on the splash, if it shows.
pub fn step(splash: &Option<Splash>, status: &str, detail: &str, progress: f32) {
    if let Some(s) = splash {
        s.step(status, detail, progress);
    }
}

/// "12,431 tracks", "1 track".
pub fn tracks(n: usize) -> String {
    let digits = n.to_string();
    let mut grouped = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(c);
    }
    format!("{grouped} {}", if n == 1 { "track" } else { "tracks" })
}

/// Puts the splash in the middle of the screen it opened on.
fn center(window: &SplashWindow) {
    window.window().with_winit_window(|w| {
        let Some(screen) = w.current_monitor().or_else(|| w.primary_monitor()) else {
            return;
        };
        let (at, size, own) = (screen.position(), screen.size(), w.outer_size());
        w.set_outer_position(PhysicalPosition::new(
            at.x + (size.width as i32 - own.width as i32) / 2,
            at.y + (size.height as i32 - own.height as i32) / 2,
        ));
    });
}

#[cfg(test)]
mod tests {
    use super::{close_delay, tracks, version_and_badge, MIN_SHOWN};
    use std::time::Duration;

    #[test]
    fn a_quick_start_keeps_the_splash_up_for_the_minimum() {
        let draw = Duration::from_millis(400);
        assert_eq!(
            close_delay(Duration::from_millis(300), draw),
            MIN_SHOWN - Duration::from_millis(300)
        );
        assert_eq!(close_delay(Duration::from_secs(5), draw), draw);
        assert_eq!(
            close_delay(MIN_SHOWN - Duration::from_millis(100), draw),
            draw
        );
    }

    #[test]
    fn track_counts_read_like_numbers() {
        assert_eq!(tracks(1), "1 track");
        assert_eq!(tracks(950), "950 tracks");
        assert_eq!(tracks(12431), "12,431 tracks");
        assert_eq!(tracks(1_000_000), "1,000,000 tracks");
    }

    #[test]
    fn nightly_shows_the_release_it_leads_to() {
        assert_eq!(
            version_and_badge("0.9.8-dev", true, false),
            ("0.9.8".into(), "Nightly")
        );
    }

    #[test]
    fn local_builds_of_main_say_dev() {
        assert_eq!(
            version_and_badge("0.9.8-dev", false, false),
            ("0.9.8".into(), "Dev")
        );
    }

    #[test]
    fn a_release_shows_its_number_alone() {
        assert_eq!(
            version_and_badge("0.9.8", false, false),
            ("0.9.8".into(), "")
        );
        assert_eq!(
            version_and_badge("0.9.8", false, true),
            ("0.9.8".into(), "Lite")
        );
    }
}
