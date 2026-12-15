//! Timecode vinyl (DVS): a turntable or CDJ playing a timecode record drives
//! a deck, as Mixxx's vinyl control does.
//!
//! Each deck can have a stereo timecode input ([`crate::InputRole::Vinyl1`]
//! to `Vinyl4`). Its audio is decoded in the audio callback, before the
//! decks play, by [`opendj_timecode`] (a port of xwax's decoder), so the
//! record steers the buffer it was heard in, with no thread in between.
//! The deck then plays as a record does (no key lock, speed ramped across
//! the buffer), at the record's speed. The modes are Mixxx's:
//!
//! - **Absolute:** the deck plays where the needle is, pulled gently onto
//!   the record's position while it plays, with a jump for a needle drop.
//!   A loop, or a jump made on the deck (a hot cue, a seek) while it plays,
//!   switches to relative, as the record can't follow them.
//! - **Relative:** the deck follows the record's speed only. A needle drop
//!   goes to the cue point or the nearest hot cue, with
//!   `vinylcontrol_cueing` 1 or 2, else nowhere.
//! - **Constant:** the deck keeps the speed the record had, with `play`
//!   starting and stopping it. Absolute mode turns to constant near the end
//!   of the record, so the needle can go back to the start, and relative
//!   once it reads a position there again.
//!
//! In either of the first two, the needle in the lead-in (the record's
//! first seconds, [`VinylSetup::lead_in`]) holds the deck at the track's
//! start, ready to play. Lifting the needle stops the deck where it is;
//! `play` follows the record.
//!
//! `[ChannelN],passthrough` plays the input instead, as a normal record
//! on a mixer channel would sound, and the record drives nothing.
//!
//! The controls are Mixxx's: `[ChannelN],vinylcontrol_enabled`,
//! `vinylcontrol_mode` (0 absolute, 1 relative, 2 constant),
//! `vinylcontrol_cueing` (0 off, 1 cue point, 2 hot cue),
//! `vinylcontrol_status` (0 off, 1 timecode read, 2 speed only or record
//! end, 3 no signal) and `passthrough`, with `[VinylControl],gain` boosting
//! quiet inputs.
//!
//! The decoder is GPL-3.0-only, which the app store permission doesn't
//! cover, so openDJ Lite builds the engine with `no-dvs`: there a deck
//! can't be given a decoder ([`build_decoder`] says why) and the controls
//! stay off.

use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};

use opendj_control::{Behavior, ControlHandle, ControlRegistry};

use crate::controls::deck_group;
use crate::inputs::{pull, InputFeed, Queue};
use crate::NUM_DECKS;

#[cfg(all(feature = "dvs", not(feature = "no-dvs")))]
pub(crate) use opendj_timecode::Decoder;

#[cfg(any(feature = "no-dvs", not(feature = "dvs")))]
pub(crate) use stand_in::Decoder;

/// `vinylcontrol_mode`: the deck plays where the record is.
pub const MODE_ABSOLUTE: u8 = 0;
/// The deck follows the record's speed, but not where it is.
pub const MODE_RELATIVE: u8 = 1;
/// The deck keeps the speed the record had when this mode was picked.
pub const MODE_CONSTANT: u8 = 2;

/// `vinylcontrol_status`: off, or no timecode input or decoder.
pub const STATUS_OFF: f64 = 0.0;
/// Position and speed read off the record.
pub const STATUS_OK: f64 = 1.0;
/// Speed only: the position bits don't check out (yet), or the needle is
/// near the record's end (constant mode until it goes back).
pub const STATUS_SPEED: f64 = 2.0;
/// Nothing on the input: the needle is up, or the input is too quiet.
pub const STATUS_NO_SIGNAL: f64 = 3.0;

/// The level under which the decoder stops reading speed (xwax's), and the
/// needle counts as lifted.
const LIFT_DB: f64 = -45.0;
/// A position this far from where the record was heading, or in absolute
/// mode from the deck's, in seconds, is a needle drop.
const JUMP_SECONDS: f64 = 0.5;
/// Seconds over which a playing deck is pulled onto the record's position.
const PULL_SECONDS: f64 = 0.25;
/// The most the pull adds to or takes from the speed.
const MAX_PULL: f64 = 0.1;
/// Speeds at which the record counts as turning, and as stopped again:
/// `play` follows the record.
const MOVING: f64 = 0.05;
const STOPPED: f64 = 0.02;

/// `vinylcontrol_cueing`: a needle drop in relative mode goes nowhere,
pub const CUEING_OFF: u8 = 0;
/// to the cue point,
pub const CUEING_CUE: u8 = 1;
/// or to the hot cue nearest to where the needle landed.
pub const CUEING_HOTCUE: u8 = 2;

/// Frames of each deck's timecode input the scope keeps: about five
/// cycles of the carrier at 48 kHz.
pub const SCOPE_FRAMES: usize = 256;

/// A deck's timecode as last heard, for Settings' signal scope: the newest
/// frames (left against right, which draw a circle when the signal is
/// right), the speed read and the level. Written on the audio thread
/// without waiting, read by the screen.
pub struct VinylScope {
    samples: [AtomicU32; 2 * SCOPE_FRAMES],
    /// Where the next frame goes.
    next: AtomicUsize,
    pitch: AtomicU64,
    level: AtomicU64,
}

impl VinylScope {
    const fn new() -> Self {
        Self {
            samples: [const { AtomicU32::new(0) }; 2 * SCOPE_FRAMES],
            next: AtomicUsize::new(0),
            pitch: AtomicU64::new(0),
            level: AtomicU64::new(0),
        }
    }

    fn push(&self, frames: impl Iterator<Item = [f32; 2]>) {
        let mut at = self.next.load(Ordering::Relaxed);
        for [l, r] in frames {
            self.samples[2 * at].store(l.to_bits(), Ordering::Relaxed);
            self.samples[2 * at + 1].store(r.to_bits(), Ordering::Relaxed);
            at = (at + 1) % SCOPE_FRAMES;
        }
        self.next.store(at, Ordering::Relaxed);
    }

    /// The newest [`SCOPE_FRAMES`] frames, oldest first.
    pub fn frames(&self) -> Vec<[f32; 2]> {
        let at = self.next.load(Ordering::Relaxed);
        (0..SCOPE_FRAMES)
            .map(|k| {
                let i = (at + k) % SCOPE_FRAMES;
                [
                    f32::from_bits(self.samples[2 * i].load(Ordering::Relaxed)),
                    f32::from_bits(self.samples[2 * i + 1].load(Ordering::Relaxed)),
                ]
            })
            .collect()
    }

    /// The record's speed as read, in multiples of normal speed.
    pub fn pitch(&self) -> f64 {
        f64::from_bits(self.pitch.load(Ordering::Relaxed))
    }

    /// The timecode's level in dB full scale, after the input boost.
    pub fn level_db(&self) -> f64 {
        f64::from_bits(self.level.load(Ordering::Relaxed))
    }
}

static SCOPES: [VinylScope; NUM_DECKS] = [const { VinylScope::new() }; NUM_DECKS];

/// Deck `deck`'s (0 to 3) scope.
pub fn scope(deck: usize) -> &'static VinylScope {
    &SCOPES[deck.min(NUM_DECKS - 1)]
}

/// What a deck's timecode is: the record (a name from
/// [`opendj_timecode::Format::from_name`], such as `serato_2a` or
/// `traktor_a`), its speed and the input's level.
#[derive(Clone, Debug, PartialEq)]
pub struct VinylSetup {
    pub timecode: String,
    /// The record turns at 45 rpm rather than 33⅓.
    pub rpm45: bool,
    /// The input is straight from a turntable, at phono level, rather than
    /// a line (a CDJ, or a mixer's phono preamp).
    pub phono: bool,
    /// Seconds of the record before the track starts (Mixxx's lead-in
    /// time): the needle there holds the deck at the track's start.
    pub lead_in: f64,
}

/// The timecode names this build can read, for settings to offer; none in
/// openDJ Lite.
pub fn timecodes() -> Vec<(&'static str, &'static str)> {
    #[cfg(all(feature = "dvs", not(feature = "no-dvs")))]
    {
        opendj_timecode::Format::ALL
            .iter()
            .map(|f| (f.name(), f.description()))
            .collect()
    }
    #[cfg(any(feature = "no-dvs", not(feature = "dvs")))]
    {
        Vec::new()
    }
}

/// Makes a decoder for `setup` at `sample_rate`, off the audio thread: its
/// lookup table is built once per timecode (10 to 100 ms) and shared.
#[cfg(all(feature = "dvs", not(feature = "no-dvs")))]
pub(crate) fn build_decoder(setup: &VinylSetup, sample_rate: f64) -> Result<Box<Decoder>, String> {
    use std::sync::{Arc, Mutex, OnceLock};

    use opendj_timecode::{Format, Lookup, RecordSpeed, Settings};

    static LOOKUPS: OnceLock<Mutex<Vec<Arc<Lookup>>>> = OnceLock::new();
    let format = Format::from_name(&setup.timecode)
        .ok_or_else(|| format!("Unknown timecode {}", setup.timecode))?;
    let lookup = {
        let mut cache = LOOKUPS
            .get_or_init(Default::default)
            .lock()
            .map_err(|_| "Timecode tables unavailable".to_string())?;
        match cache.iter().find(|l| l.format() == format) {
            Some(l) => l.clone(),
            None => {
                let l = Arc::new(Lookup::build(format));
                cache.push(l.clone());
                l
            }
        }
    };
    let mut settings = Settings::new(sample_rate.round() as u32);
    settings.speed = if setup.rpm45 {
        RecordSpeed::Rpm45
    } else {
        RecordSpeed::Rpm33
    };
    settings.phono = setup.phono;
    Ok(Box::new(Decoder::new(lookup, settings)))
}

#[cfg(any(feature = "no-dvs", not(feature = "dvs")))]
pub(crate) fn build_decoder(_: &VinylSetup, _: f64) -> Result<Box<Decoder>, String> {
    Err("Timecode vinyl isn't part of this edition of openDJ".to_string())
}

/// What the deck is doing, for the record to steer it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct DeckState {
    /// Seconds into the track.
    pub(crate) seconds: f64,
    /// The track's length in seconds.
    pub(crate) duration: f64,
    pub(crate) playing: bool,
    pub(crate) looping: bool,
}

/// What the record asks of its deck this buffer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Follow {
    /// Not under the record's control: the deck plays as it would.
    Off,
    /// Play at this speed, in multiples of normal speed.
    Speed(f64),
    /// Jump to this many seconds into the track, then play at this speed.
    Jump(f64, f64),
    /// Relative mode, cueing on: the needle dropped at `record` seconds;
    /// the deck goes to its cue point or nearest hot cue, then plays at
    /// `speed`.
    Cue { record: f64, speed: f64, cueing: u8 },
}

/// One deck's timecode: its controls, decoder and input.
pub(crate) struct Vinyl {
    scope: &'static VinylScope,
    enabled: ControlHandle,
    mode: ControlHandle,
    cueing: ControlHandle,
    status: ControlHandle,
    passthrough: ControlHandle,
    gain: ControlHandle,
    decoder: Option<Box<Decoder>>,
    feed: Option<InputFeed>,
    lead_in: f64,
    /// Passthrough's queue and this buffer's audio from the input.
    queue: Queue,
    pass: Vec<[f32; 2]>,
    /// Where the record was last buffer and the speed it went at, to see
    /// the needle jump.
    last: Option<(f64, f64)>,
    /// The mode last buffer, to see it change.
    last_mode: u8,
    /// Constant mode: the speed the deck keeps.
    constant: f64,
    /// Constant mode because the needle neared the record's end.
    at_end: bool,
    /// The record is turning: `play` is on.
    moving: bool,
}

impl Vinyl {
    pub(crate) fn new(reg: &ControlRegistry, deck: usize, max_frames: usize) -> Self {
        let g = deck_group(deck);
        let g = g.as_str();
        Self {
            scope: scope(deck),
            enabled: reg.create(g, "vinylcontrol_enabled", 0.0, 0.0, 1.0, Behavior::Toggle),
            mode: reg.create(g, "vinylcontrol_mode", 0.0, 0.0, 2.0, Behavior::Free),
            cueing: reg.create(g, "vinylcontrol_cueing", 0.0, 0.0, 2.0, Behavior::Free),
            status: reg.indicator(g, "vinylcontrol_status", 3.0),
            passthrough: reg.create(g, "passthrough", 0.0, 0.0, 1.0, Behavior::Toggle),
            gain: reg.create("[VinylControl]", "gain", 1.0, 1.0, 32.0, Behavior::Linear),
            decoder: None,
            feed: None,
            lead_in: 0.0,
            queue: Queue::default(),
            pass: vec![[0.0; 2]; max_frames],
            last: None,
            last_mode: MODE_ABSOLUTE,
            constant: 0.0,
            at_end: false,
            moving: false,
        }
    }

    /// Reads from `feed` from now on, or from nothing. Returns the old one,
    /// to be dropped off the audio thread.
    pub(crate) fn set_feed(&mut self, feed: Option<InputFeed>) -> Option<InputFeed> {
        self.queue = Queue::default();
        std::mem::replace(&mut self.feed, feed)
    }

    /// Decodes with `decoder` from now on, with `lead_in` seconds of record
    /// before the track, or with nothing. Returns the old one, to be dropped
    /// off the audio thread.
    pub(crate) fn set_decoder(
        &mut self,
        decoder: Option<Box<Decoder>>,
        lead_in: f64,
    ) -> Option<Box<Decoder>> {
        self.last = None;
        self.lead_in = lead_in.max(0.0);
        std::mem::replace(&mut self.decoder, decoder)
    }

    /// Whether the record drives the deck: switched on, with a decoder and
    /// an input, and not passing the input through.
    pub(crate) fn active(&self) -> bool {
        self.enabled.get_bool()
            && self.decoder.is_some()
            && self.feed.is_some()
            && !self.passthrough.get_bool()
    }

    /// The input's audio for this buffer, while the deck plays it through
    /// (`passthrough`): what [`Vinyl::decode`] read.
    pub(crate) fn passing(&self) -> Option<&[[f32; 2]]> {
        (self.passthrough.get_bool() && self.feed.is_some()).then_some(&self.pass[..])
    }

    /// Hands the decoder everything the input sent since the last buffer of
    /// `frames`. Reading it all keeps the delay to the input's own callback:
    /// the decoder needs every sample, not a buffer's worth. Passing the
    /// input through, a buffer's worth is read instead, kept as short as
    /// the other inputs keep theirs, and heard.
    pub(crate) fn decode(&mut self, frames: usize) {
        let Some(feed) = &mut self.feed else {
            return;
        };
        let gain = self.gain.get() as f32;
        if self.passthrough.get_bool() {
            let len = frames.min(self.pass.len());
            let out = &mut self.pass[..len];
            let n = pull(feed, &mut self.queue, out);
            out[n..].fill([0.0; 2]);
            let heard = out[..n].iter().map(|f| [f[0] * gain, f[1] * gain]);
            self.scope.push(heard.clone());
            if let Some(decoder) = &mut self.decoder {
                for [l, r] in heard {
                    decoder.submit_frame(l, r);
                }
            }
            self.publish();
            return;
        }
        self.queue = Queue::default();
        let n = feed.rx.slots() & !1;
        if let Ok(chunk) = feed.rx.read_chunk(n) {
            let (a, b) = chunk.as_slices();
            let heard = a.as_chunks::<2>().0.iter().chain(b.as_chunks::<2>().0);
            let heard = heard.map(|f| [f[0] * gain, f[1] * gain]);
            // The scope only shows the newest frames.
            self.scope
                .push(heard.clone().skip((n / 2).saturating_sub(SCOPE_FRAMES)));
            if let Some(decoder) = &mut self.decoder {
                for [l, r] in heard {
                    decoder.submit_frame(l, r);
                }
            }
            chunk.commit_all();
        }
        feed.queued.store(0, Ordering::Relaxed);
        self.publish();
    }

    /// The speed and level read, for the scope.
    fn publish(&self) {
        if let Some(d) = &self.decoder {
            self.scope
                .pitch
                .store(d.pitch().to_bits(), Ordering::Relaxed);
            self.scope
                .level
                .store(d.level_db().to_bits(), Ordering::Relaxed);
        }
    }

    /// The deck did something the record can't follow (a jump on the
    /// deck while it plays, a loop): absolute mode turns relative, as in
    /// Mixxx. A jump also isn't a needle drop.
    pub(crate) fn deck_moved(&mut self, playing: bool) {
        if self.active() && self.mode() == MODE_ABSOLUTE && playing {
            self.mode.set(MODE_RELATIVE as f64);
        }
    }

    fn mode(&self) -> u8 {
        self.mode.get().round().clamp(0.0, 2.0) as u8
    }

    /// Where the record wants the deck this buffer of `dt` seconds; sets
    /// `vinylcontrol_status`.
    pub(crate) fn follow(&mut self, deck: DeckState, dt: f64) -> Follow {
        if !self.active() {
            self.status.set(STATUS_OFF);
            self.last = None;
            self.moving = false;
            self.at_end = false;
            return Follow::Off;
        }
        let Some(decoder) = &self.decoder else {
            return Follow::Off;
        };
        if deck.looping && self.mode() == MODE_ABSOLUTE {
            self.mode.set(MODE_RELATIVE as f64);
        }
        let mut mode = self.mode();
        let pitch = decoder.pitch();
        let lifted = decoder.level_db() < LIFT_DB;
        let safe = decoder.safe_ms() as f64 / 1000.0;
        // Where the record is at the start of this buffer, in track
        // seconds: the position was read `age` ago, and it has moved on
        // at `pitch` since.
        let record = decoder
            .position()
            .filter(|_| !lifted)
            .map(|p| (p.ms as f64 / 1000.0 + pitch * p.age, p.ms as f64 / 1000.0));
        if mode != self.last_mode {
            self.last_mode = mode;
            self.constant = pitch;
            self.at_end = false;
        }
        // Near the record's end, keep playing at a steady speed so the
        // needle can go back to the start; relative once it reads there.
        if mode == MODE_ABSOLUTE && deck.playing && record.is_some_and(|(_, raw)| raw > safe) {
            mode = MODE_CONSTANT;
            self.mode.set(mode as f64);
            self.last_mode = mode;
            self.constant = pitch;
            self.at_end = true;
        } else if self.at_end && record.is_some_and(|(_, raw)| raw <= safe) {
            mode = MODE_RELATIVE;
            self.mode.set(mode as f64);
            self.last_mode = mode;
            self.at_end = false;
        }
        self.status.set(if lifted {
            STATUS_NO_SIGNAL
        } else if record.is_some() && !self.at_end {
            STATUS_OK
        } else {
            STATUS_SPEED
        });
        if mode == MODE_CONSTANT {
            self.last = None;
            return Follow::Speed(if deck.playing { self.constant } else { 0.0 });
        }
        if lifted {
            self.last = None;
            return Follow::Speed(0.0);
        }
        let Some((at, _)) = record else {
            self.last = None;
            return Follow::Speed(pitch);
        };
        let at = at - self.lead_in;
        // Whether the needle landed somewhere else since last buffer.
        let dropped = self
            .last
            .replace((at, pitch))
            .is_none_or(|(was, speed)| (at - (was + speed * dt)).abs() > JUMP_SECONDS);
        // In the lead-in: wait at the track's start.
        if at < 0.0 {
            return if deck.seconds > 1e-3 {
                Follow::Jump(0.0, 0.0)
            } else {
                Follow::Speed(0.0)
            };
        }
        if mode == MODE_RELATIVE {
            let cueing = self.cueing.get().round() as u8;
            return if dropped && cueing != CUEING_OFF {
                Follow::Cue {
                    record: at,
                    speed: pitch,
                    cueing,
                }
            } else {
                Follow::Speed(pitch)
            };
        }
        // Past the track's end the deck waits there.
        if at >= deck.duration {
            return Follow::Speed(0.0);
        }
        let err = at - deck.seconds;
        if err.abs() > JUMP_SECONDS {
            return Follow::Jump(at, pitch);
        }
        // Scratching, the record's position lags its speed: follow the
        // speed alone and pull back once it settles.
        if decoder.scratching() || dt <= 0.0 {
            return Follow::Speed(pitch);
        }
        Follow::Speed(pitch + (err / PULL_SECONDS).clamp(-MAX_PULL, MAX_PULL))
    }

    /// Whether the record sets `play` this buffer: not in constant mode,
    /// where `play` starts and stops the deck.
    pub(crate) fn drives_play(&self) -> bool {
        self.active() && self.mode() != MODE_CONSTANT
    }

    /// Whether the deck should be playing at `speed`: on once the record
    /// turns, off once it stops, in between as it was.
    pub(crate) fn moving(&mut self, speed: f64) -> bool {
        let s = speed.abs();
        if s > MOVING {
            self.moving = true;
        } else if s < STOPPED {
            self.moving = false;
        }
        self.moving
    }
}

#[cfg(any(feature = "no-dvs", not(feature = "dvs")))]
mod stand_in {
    /// No decoder in this build: never made (see [`super::build_decoder`]).
    pub(crate) enum Decoder {}

    pub(crate) struct Position {
        pub(crate) ms: i32,
        pub(crate) age: f64,
    }

    impl Decoder {
        pub(crate) fn submit_frame(&mut self, _: f32, _: f32) {
            match *self {}
        }
        pub(crate) fn pitch(&self) -> f64 {
            match *self {}
        }
        pub(crate) fn level_db(&self) -> f64 {
            match *self {}
        }
        pub(crate) fn scratching(&self) -> bool {
            match *self {}
        }
        pub(crate) fn safe_ms(&self) -> i32 {
            match *self {}
        }
        pub(crate) fn position(&self) -> Option<Position> {
            match *self {}
        }
    }
}
