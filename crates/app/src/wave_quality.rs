//! Settings › Appearance › Waveforms › Quality: Auto, High or Low.
//!
//! Low draws less for slow graphics: the summary only (no close-up wave,
//! no white attacks on RGB), the large waveforms at one pixel per point,
//! and at most about 60 frames a second (see `frame_pace`). Auto starts at High, or at Low on a
//! computer without a GPU or one it chose Low on before, and times the
//! window's frames over the first seconds a deck plays: when too many miss
//! 16.7 ms it switches to Low and remembers that for the graphics adapter.
//!
//! Kept in atomics so the renderer can read it every frame.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use opendj_waveform::Quality;
use serde_json::json;

use crate::settings;

pub const KEY: &str = "waveform_quality";
pub const LABELS: [&str; 3] = ["Auto", "High", "Low"];
const AUTO: usize = 0;
const HIGH: usize = 1;
const LOW: usize = 2;
/// The graphics adapter Auto chose Low on, by name.
const AUTO_LOW_KEY: &str = "waveform_quality_auto_low";

/// The frame-time target: a 60 Hz frame (CONTRIBUTING.md, "Frame time").
const TARGET: Duration = Duration::from_micros(16_700);
/// Auto steps down when more than this share of frames miss the target.
const MISS_SHARE: f64 = 0.05;
/// Frames while a deck moves that Auto leaves out first (loading, the
/// shader's first use), then how long it times.
const SETTLE: Duration = Duration::from_secs(1);
const TEST_FOR: Duration = Duration::from_secs(10);

static CHOICE: AtomicUsize = AtomicUsize::new(AUTO);
/// Auto's pick for this session: Low.
static AUTO_LOW: AtomicBool = AtomicBool::new(false);
/// Auto has decided for this session (no more timing).
static DECIDED: AtomicBool = AtomicBool::new(false);
static ADAPTER: Mutex<String> = Mutex::new(String::new());

/// Reads the saved choice; once at start.
pub fn load() {
    let i = settings::number(KEY, AUTO as f64).max(0.0) as usize;
    CHOICE.store(i.min(LABELS.len() - 1), Ordering::Relaxed);
}

/// Which of [`LABELS`] is picked.
pub fn choice() -> usize {
    CHOICE.load(Ordering::Relaxed)
}

/// Picks one of [`LABELS`] and saves it. Picking Auto forgets what it
/// chose before and times the frames again.
pub fn choose(index: usize) {
    let index = index.min(LABELS.len() - 1);
    CHOICE.store(index, Ordering::Relaxed);
    settings::set(KEY, json!(index));
    if index == AUTO {
        settings::set(AUTO_LOW_KEY, json!(""));
        AUTO_LOW.store(false, Ordering::Relaxed);
        DECIDED.store(false, Ordering::Relaxed);
        PROBE.with_borrow_mut(|p| *p = Probe::default());
    }
}

/// The graphics the window draws with, once it is set up: Auto starts at
/// Low on a CPU adapter or one it chose Low on before.
pub fn set_adapter(name: &str, cpu: bool) {
    *ADAPTER.lock().unwrap_or_else(|e| e.into_inner()) = name.to_string();
    let remembered = settings::string(AUTO_LOW_KEY) == name;
    let low = cpu || remembered;
    AUTO_LOW.store(low, Ordering::Relaxed);
    DECIDED.store(low, Ordering::Relaxed);
    if choice() == AUTO && low {
        eprintln!(
            "waveform quality: Auto starts at Low ({})",
            if cpu {
                "no GPU"
            } else {
                "chosen before on this adapter"
            }
        );
    }
}

/// The quality the waveforms draw at now.
pub fn quality() -> Quality {
    match choice() {
        HIGH => Quality::High,
        LOW => Quality::Low,
        _ if AUTO_LOW.load(Ordering::Relaxed) => Quality::Low,
        _ => Quality::High,
    }
}

/// What Auto chose, for the Quality row's info.
pub fn auto_note() -> &'static str {
    if AUTO_LOW.load(Ordering::Relaxed) {
        "Auto chose Low on this computer."
    } else if DECIDED.load(Ordering::Relaxed) {
        "Auto chose High on this computer."
    } else {
        "Auto hasn't timed this computer yet: it does while a deck first plays."
    }
}

/// Auto's timing: the window's drawing times while a deck moves.
#[derive(Default)]
struct Probe {
    since: Option<Instant>,
    frames: u32,
    missed: u32,
}

thread_local! {
    static PROBE: RefCell<Probe> = RefCell::new(Probe::default());
}

/// The window drew a frame in `took`, while a deck moved or not. On Auto,
/// until it has decided: returns true when it switched to Low.
pub fn frame_drawn(took: Duration, moving: bool, now: Instant) -> bool {
    if choice() != AUTO || DECIDED.load(Ordering::Relaxed) || !moving {
        return false;
    }
    PROBE.with_borrow_mut(|p| {
        let since = *p.since.get_or_insert(now);
        let elapsed = now.saturating_duration_since(since);
        if elapsed < SETTLE {
            return false;
        }
        p.frames += 1;
        if took > TARGET {
            p.missed += 1;
        }
        if elapsed < SETTLE + TEST_FOR {
            return false;
        }
        let low = too_slow(p.missed, p.frames);
        DECIDED.store(true, Ordering::Relaxed);
        eprintln!(
            "waveform quality: Auto chose {} ({} of {} frames over {:.1} ms)",
            if low { "Low" } else { "High" },
            p.missed,
            p.frames,
            TARGET.as_secs_f64() * 1e3,
        );
        if low {
            AUTO_LOW.store(true, Ordering::Relaxed);
            let adapter = ADAPTER.lock().unwrap_or_else(|e| e.into_inner()).clone();
            settings::set(AUTO_LOW_KEY, json!(adapter));
        }
        low
    })
}

fn too_slow(missed: u32, frames: u32) -> bool {
    frames > 0 && missed as f64 > MISS_SHARE * frames as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_down_past_five_percent() {
        assert!(!too_slow(0, 600));
        assert!(!too_slow(30, 600));
        assert!(too_slow(31, 600));
        assert!(!too_slow(0, 0));
    }
}
