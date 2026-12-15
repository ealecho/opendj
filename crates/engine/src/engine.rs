//! The real-time part: runs inside the audio callback, reads controls, plays
//! the decks through the EQ, filter and effect units, mixes them with the
//! microphone and auxiliary inputs and updates the meters.
//!
//! Nothing here allocates or locks. Tracks arrive over a wait-free queue and
//! replaced or ejected tracks go back over another, so they are freed off this
//! thread.

use std::sync::Arc;
use std::time::{Duration, Instant};

use opendj_control::{ControlHandle, ControlRegistry};

use crate::auto_trim::AutoTrim;
use crate::beats::GridEdit;
use crate::controls::{
    create_global_controls, Action, DeckControls, Edge, MasterControls, HOTCUE_CUE, HOTCUE_LOOP,
    HOTCUE_MODE_HOLD, SCULPT_DEFAULTS,
};
use crate::dsp::{soft_clip, Isolator, Limiter, Sculpt};
use crate::effects::remix::{self, RemixControls, RemixDeck, Source};
use crate::effects::{
    fade, fade_step, input_target, ColorFx, EffectRack, StemFx, BLOCK, COLOR_FX, MAIN, TARGETS,
};
use crate::gridfit::GridMode;
use crate::groove::{pick_source, GrooveBox};
use crate::inputs::{
    Ducker, Input, InputFeed, Routing, AUXILIARIES, INSTRUMENT, INSTRUMENTS, MICROPHONE, MIXER,
    NUM_INPUTS, SESSION, SESSION_LIVE, SESSION_TRACK_LIVE,
};
use crate::key::{self, Key};
use crate::keyshift::{transpose_factor, KeyShifter, MAX_RATE};
use crate::link::{phase_error, Link, Moment};
use crate::looper::{Heard, LooperIntake, Loopers};
use crate::midi_clock::LeaderSource;
use crate::preview::{Preview, PreviewInput};
use crate::recorder::{self, Feed, RecordTap};
use crate::room_eq::{RoomEq, RoomEqControls};
use crate::sampler::{SamplerInput, Samplers};
use crate::stems::{Stems, HIHAT_STEM, MAX_STEMS};
use crate::tap_tempo::{tap_time, TapTempo};
use crate::track::{Audio, MarkerKind, Track};
use crate::vinyl::{DeckState, Decoder, Follow, Vinyl, CUEING_CUE};
use crate::visual::VisualPositions;
use crate::{NUM_DECKS, NUM_HOTCUES};

pub enum Command {
    /// Puts a track on a deck. Its audio may still be decoding, and its tempo
    /// and first beat may be unknown until [`Command::Analysed`] follows.
    Load { deck: usize, track: Arc<Track> },
    /// The same track (same audio) with its analysis done: tempo, first beat
    /// and exact length. Ignored if the deck has moved on to another track.
    Analysed { deck: usize, track: Arc<Track> },
    /// The same track with an edited beat grid. Nothing else changes.
    Regrid { deck: usize, track: Arc<Track> },
}

/// What the engine hands back to the loader thread.
pub enum Returned {
    /// A track the engine has finished with, to be freed off the audio thread.
    Done(Arc<Track>),
    /// A track ejected from `deck` (`[ChannelN],eject`).
    Ejected { deck: usize, track: Arc<Track> },
    /// A beat grid change asked for on `deck`, at `seconds` into `track`.
    GridEdit {
        deck: usize,
        track: Arc<Track>,
        edit: GridEdit,
        seconds: f64,
    },
}

/// Room for commands and for tracks waiting to be freed.
const QUEUE: usize = 16;

/// The non-real-time side of the engine's queues.
pub struct EngineInput {
    commands: rtrb::Producer<Command>,
    returned: rtrb::Consumer<Returned>,
}

impl EngineInput {
    pub fn send(&mut self, command: Command) -> Result<(), Command> {
        self.commands
            .push(command)
            .map_err(|rtrb::PushError::Full(c)| c)
    }

    /// Frees tracks the engine has finished with, and hands back ejected
    /// tracks and beat grid edits.
    pub fn collect_garbage(&mut self) -> Vec<Returned> {
        let mut out = Vec::new();
        while let Ok(r) = self.returned.pop() {
            if !matches!(r, Returned::Done(_)) {
                out.push(r);
            }
        }
        out
    }
}

/// Track seconds one unit of `jog_search` moves the play position by.
const JOG_SECONDS: f64 = 0.01;

/// How far the KEY button shifts a deck's key, in semitones either way.
const KEY_MATCH_RANGE: i32 = 2;
/// `jog` works as in Mixxx (RateControl::getJogFactor): each unit adds a
/// tenth of itself to the speed for one engine block, averaged over the
/// last 25 blocks. Counted in 10 ms blocks, as `jog_bend` is, that is this
/// many times normal speed for each unit a second: a unit moves a playing
/// deck 1 ms further, and can play it backwards.
const JOG_RATE: f64 = 0.001;
/// A paused deck moves this many times further per `jog` unit (Mixxx's
/// kPausedJogMultiplier): 18 ms a unit.
const JOG_PAUSED: f64 = 18.0;
/// Seconds `jog` is averaged over, like Mixxx's 25-block moving average
/// (an exponential average this long lags the same).
const JOG_SMOOTH: f64 = 0.125;
/// Seconds over which a jog movement is spread, so a turning wheel bends smoothly.
const JOG_SPREAD: f64 = 0.05;
/// The SLICER's pads: the section is cut into this many slices.
const SLICER_PADS: f64 = 8.0;
/// FREEZE cuts the beat into this many slices, one on each pad.
const FREEZE_SLICES: f64 = 8.0;
/// Jog speeds above this many times normal speed are a fast search (SHIFT +
/// jog on Pioneer controllers): the deck goes quiet, as in rekordbox.
const JOG_SEARCH_SPEED: f64 = 8.0;
/// How long a deck stays quiet after its last fast-search jog, in seconds,
/// so it doesn't flutter between wheel steps.
const JOG_SEARCH_HOLD: f64 = 0.15;
/// Track seconds one degree of `jog_scratch` moves: a turn is 1.8 s, as a
/// 33 rpm record under the hand.
const SCRATCH_SECONDS_PER_DEGREE: f64 = 1.8 / 360.0;
/// Seconds an on-screen scratch movement is spread over: short enough to
/// follow the hand, long enough to smooth the pointer's frame-by-frame steps.
const SCRATCH_GLIDE: f64 = 0.035;
/// `jog_bend` comes in ticks of a jog's rim, 720 to a turn as on Pioneer
/// controllers: each tick a second the rim turns adds 0.014% of normal speed
/// (a quarter turn a second is about +2.5%, a turn a second +10%), gentle
/// enough to beatmatch by hand. (It was 0.08%, Mixxx's, which overshoots.)
const BEND_PER_TICK_PER_SECOND: f64 = 0.00014;
/// Seconds the rim's speed is averaged over, like Mixxx's jog filter: the
/// bend follows the hand smoothly and springs back once the rim stops.
const BEND_SMOOTH: f64 = 0.15;
/// Rim ticks to a full turn of a jog (Pioneer's 720).
const RIM_TICKS_PER_TURN: f64 = 720.0;
/// A full turn of the rim moves a paused deck by one bar of the track, as
/// in other DJ software; a track without a tempo moves as a 33⅓ rpm record
/// does, 1.8 s a turn.
const BEND_PAUSED_BEATS_PER_TURN: f64 = 4.0;
const BEND_PAUSED_SECONDS_PER_TURN: f64 = 1.8;
/// How long a clip lights a PeakIndicator, in seconds.
const PEAK_HOLD: f32 = 0.5;
/// A control set to a value that is used once, put back to 0.
fn take_value(c: &ControlHandle) -> f64 {
    let v = c.get();
    if v != 0.0 {
        c.set(0.0);
    }
    v
}

/// Rate offsets of rate_temp_up, _down, _up_small and _down_small while held
/// (Mixxx's default temporary pitch bends: 4% coarse, 2% fine).
const RATE_TEMP: [f64; 4] = [0.04, -0.04, 0.02, -0.02];
/// How fast pitch reset brings the tempo back to 0%, as a fraction of
/// normal speed per second (0.005 = 0.5% a second).
const RATE_RESET_SPEED: f64 = 0.005;

/// A live input's safety ceiling: -1 dBTP.
const LIVE_CEILING: f32 = 0.891_250_9;

#[derive(Clone, Copy)]
struct HotcueLaunch {
    pad: usize,
    position: f64,
    end: Option<f64>,
    slip: bool,
}

/// A hot cue held on a paused deck with "Hold to preview" chosen for paused
/// hot cues: it plays while held, then goes back to its point and stops.
#[derive(Clone, Copy)]
struct HotcueHold {
    pad: usize,
    position: f64,
    /// `play`'s version once the cue started playing; a change after that is
    /// PLAY pressed during the hold, which keeps it playing. None while the
    /// launch waits for its quantize point.
    play: Option<u32>,
    /// Whether a loop was on before the pad was pressed, so letting go of a
    /// saved loop's pad doesn't leave that loop on.
    loop_was_on: bool,
}

#[derive(Clone, Copy)]
struct PendingHotcue {
    launch: HotcueLaunch,
    at: f64,
    /// `play` and `cue_default` versions when it was queued: a pause, play or
    /// CUE press while it waits cancels it.
    play: u32,
    cue: u32,
}

/// Left and right gains for balance `pan` (-1 left, 1 right): the side
/// moved away from fades, the other stays, so the middle is unchanged.
fn live_balance(pan: f32) -> [f32; 2] {
    let pan = pan.clamp(-1.0, 1.0);
    [(1.0 - pan).min(1.0), (1.0 + pan).min(1.0)]
}

/// Left and right deck gains for crossfader position `x` (-1 left, +1
/// right). Shapes: 0 smooth, constant power as in Mixxx's default curve; 1
/// linear, dipping in the middle; 2 scratch, both full until the last
/// `cut_in` of travel (a share of it: 0.02 is 2%), where a side cuts out.
pub(crate) fn xfader_gains(x: f32, shape: u8, cut_in: f32) -> [f32; 2] {
    let t = (x.clamp(-1.0, 1.0) + 1.0) * 0.5;
    match shape {
        1 => [1.0 - t, t],
        2 => {
            let cut = cut_in.clamp(0.001, 0.5);
            [((1.0 - t) / cut).min(1.0), (t / cut).min(1.0)]
        }
        _ => {
            let a = t * std::f32::consts::FRAC_PI_2;
            [a.cos(), a.sin()].map(|g| (g * std::f32::consts::SQRT_2).min(1.0))
        }
    }
}

mod deck;
use deck::{Deck, JOIN_SECONDS};

/// What a deck plays from: a track's audio, or the mix of its stems.
/// Stereo frames a player reads: decoded audio, or a mix of stems.
pub trait Frames {
    /// Frame `i`, or silence where there is none.
    fn frame(&self, i: usize) -> [f32; 2];
    /// Frame `k`, which may be before the start.
    fn frame_at(&self, k: isize) -> [f32; 2] {
        if k >= 0 {
            self.frame(k as usize)
        } else {
            [0.0; 2]
        }
    }
    /// The next frames read run on from `start` (see [`StemMix`]).
    fn begin(&self, _start: f64) {}
}

/// The audio played gaplessly before and after a deck's own.
type Joins = (Option<Arc<Audio>>, Option<Arc<Audio>>);

fn joined<'a>(audio: &'a Audio, joins: &'a Joins) -> Joined<'a> {
    Joined {
        audio,
        before: joins.0.as_deref(),
        after: joins.1.as_deref(),
    }
}

/// A track's audio joined to the tracks played gaplessly before and after
/// it, so reads across either end hear the other track instead of silence.
pub(crate) struct Joined<'a> {
    audio: &'a Audio,
    before: Option<&'a Audio>,
    after: Option<&'a Audio>,
}

impl Joined<'_> {
    /// Reads `other` at `k` frames of `self.audio` from its start.
    fn other(&self, other: &Audio, k: f64) -> [f32; 2] {
        let k = k * other.sample_rate as f64 / self.audio.sample_rate.max(1) as f64;
        if other.sample_rate == self.audio.sample_rate {
            Frames::frame_at(other, k.round() as isize)
        } else {
            read(other, k)
        }
    }
}

impl Frames for Joined<'_> {
    #[inline]
    fn frame(&self, i: usize) -> [f32; 2] {
        self.frame_at(i as isize)
    }

    fn frame_at(&self, k: isize) -> [f32; 2] {
        let len = self.audio.len() as isize;
        match (self.before, self.after) {
            (Some(b), _) if k < 0 => {
                let at = b.len() as f64 * self.audio.sample_rate as f64
                    / b.sample_rate.max(1) as f64
                    + k as f64;
                self.other(b, at)
            }
            (_, Some(a)) if k >= len => self.other(a, (k - len) as f64),
            _ if k >= 0 => self.audio.frame(k as usize),
            _ => [0.0; 2],
        }
    }
}

impl Frames for Audio {
    #[inline]
    fn frame(&self, i: usize) -> [f32; 2] {
        Audio::frame(self, i)
    }
}

/// A deck's stems mixed at their gains. The gains glide from `from` to `to`
/// over the `span` frames read after [`Frames::begin`], so a mute or a fader
/// move doesn't click, whether the frames go straight out or through the
/// time-stretcher (which reads ahead of the play position).
pub(crate) struct StemMix<'a> {
    stems: &'a Stems,
    /// The high-quality stems taking over from `stems`, once complete, and
    /// how far the crossfade to them has got at the start and end of the
    /// span (see [`Stems::mix_blend`]).
    up: Option<&'a Stems>,
    up_from: f32,
    up_to: f32,
    /// The track itself, which separated stems play under (see [`Stems::mix`]).
    audio: &'a Audio,
    from: [f32; MAX_STEMS],
    to: [f32; MAX_STEMS],
    /// Separated stems all at full gain play the track itself, so no stem
    /// frames are read at all.
    unity: bool,
    /// Only the stems, each at its gain, without the original: a deck's
    /// stem effect send (see [`StemFx`]).
    solo: bool,
    span: f64,
    start: std::cell::Cell<f64>,
}

impl<'a> StemMix<'a> {
    /// The mix with the crossfade to the high-quality stems going from
    /// `up.0` to `up.1` over the span.
    fn blending(
        stems: &'a Stems,
        audio: &'a Audio,
        from: [f32; MAX_STEMS],
        to: [f32; MAX_STEMS],
        up: (f32, f32),
        span: f64,
    ) -> Self {
        let upgrade = stems.ready_upgrade();
        let separated = stems.is_separated() && upgrade.is_none_or(Stems::is_separated);
        Self {
            stems,
            up: upgrade,
            up_from: up.0,
            up_to: up.1,
            audio,
            from,
            to,
            unity: separated && from.iter().chain(&to).all(|&g| g == 1.0),
            solo: false,
            span: span.max(1.0),
            start: std::cell::Cell::new(0.0),
        }
    }

    /// Only the stems with a weight, at that weight (gliding from `from`
    /// to `to` over the span), without the original under them.
    fn solo(
        stems: &'a Stems,
        audio: &'a Audio,
        from: [f32; MAX_STEMS],
        to: [f32; MAX_STEMS],
        up: (f32, f32),
        span: f64,
    ) -> Self {
        Self {
            unity: false,
            solo: true,
            ..Self::blending(stems, audio, from, to, up, span)
        }
    }
}

impl Frames for StemMix<'_> {
    #[inline]
    fn frame(&self, i: usize) -> [f32; 2] {
        if self.unity {
            return self.audio.frame(i);
        }
        let t = ((i as f64 - self.start.get()).abs() / self.span).min(1.0) as f32;
        let gains = std::array::from_fn(|k| self.from[k] + (self.to[k] - self.from[k]) * t);
        let w = self.up_from + (self.up_to - self.up_from) * t;
        if self.solo {
            return self.stems.solo_blend(self.up, w, i, &gains);
        }
        self.stems
            .mix_blend(self.up, w, i, &gains, || self.audio.frame(i))
    }

    fn begin(&self, start: f64) {
        self.start.set(start);
    }
}

/// How long a jump in the play position fades over: long enough to hide the
/// step in the waveform, short enough not to be heard as a fade.
pub(crate) const DECLICK_SECONDS: f64 = 0.006;
/// How long a playing deck stays in the time-stretcher after key lock and
/// key shifts stop needing it, so quick key lock toggles carry on through
/// it instead of crossfading in and out on every press.
const SHIFT_LINGER_SECONDS: f64 = 1.0;

/// How long the stems made on load crossfade into high-quality ones once
/// those are ready, so a muted stem doesn't click at the switch.
pub(crate) const STEM_UPGRADE_SECONDS: f64 = 0.02;

/// How far around the play position high-quality stems must be there
/// before a deck crossfades to them: more than a buffer, the
/// time-stretcher's reach ahead and a fast scratch, so the crossfade is
/// over before the deck reads past them.
pub(crate) const STEM_UPGRADE_MARGIN_SECONDS: f64 = 0.5;

/// Below this speed, in multiples of normal, a deck fades out with its
/// speed: there the music is too low to hear anyway, and what is left is the
/// held sample's level stepping as the deck starts and stops, which clicks.
const SLOW_FADE_SPEED: f64 = 0.1;

/// The gain for a deck moving at `speed`: 1 from [`SLOW_FADE_SPEED`] up,
/// easing down to 0 at a standstill.
#[inline]
fn slow_gain(speed: f64) -> f32 {
    let x = (speed.abs() / SLOW_FADE_SPEED).min(1.0) as f32;
    x * x * (3.0 - 2.0 * x)
}

/// A short crossfade as a deck goes into the time-stretcher (from playing
/// as a record) or out of it, over this many output frames. The two differ
/// in pitch and phase once the speed isn't 1, so a hard switch clicks.
#[derive(Clone, Copy)]
enum ShiftFade {
    In(usize),
    Out(usize),
}

/// A short crossfade over a jump in a deck's play position (a beatjump,
/// hotcue, seek, or a loop wrapping), as DJ software does to keep jumps from
/// clicking: the audio from before the jump plays on for a few milliseconds,
/// fading out while the audio from after it fades in.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Declick {
    /// Where the audio from before the jump is read, in source frames.
    pub(crate) pos: f64,
    /// Output frames still to fade, of `len`.
    pub(crate) left: u32,
    len: u32,
}

impl Declick {
    pub(crate) fn new(pos: f64, sample_rate: f64) -> Self {
        Self::frames(pos, (DECLICK_SECONDS * sample_rate).round().max(1.0) as u32)
    }

    pub(crate) fn frames(pos: f64, len: u32) -> Self {
        Self {
            pos,
            left: len,
            len,
        }
    }

    /// Mixes the next frame: `new` from after the jump, `old` from before it.
    #[inline]
    pub(crate) fn mix(&mut self, new: [f32; 2], old: [f32; 2]) -> [f32; 2] {
        self.left = self.left.saturating_sub(1);
        crossfade(old, new, 1.0 - self.left as f32 / self.len as f32)
    }
}

/// The test tone at frame `n`: a 440 Hz beep, a quarter of full scale,
/// 0.4 s on and 0.2 s off, faded in and out so it doesn't click.
/// The metronome's next sample for deck `d`: a click as the play position
/// passes each beat of its grid going forwards, higher on bar 1.
fn metronome(d: &mut Deck, source_rate: f64, moving: bool, rate: f64) -> f32 {
    const LENGTH: f64 = 0.05;
    let Some(track) = &d.track else {
        return 0.0;
    };
    let at = track.grid.beat_at(d.pos / source_rate);
    if !moving {
        // Starting right on a beat (from a cue, say) clicks it.
        d.metronome_beat = (at - 0.001).floor();
        return 0.0;
    }
    let beat = at.floor();
    // Only a step to the next beat clicks: not a jump, a loop or reverse.
    if beat == d.metronome_beat + 1.0 {
        let bar_one = beat.rem_euclid(4.0) == 0.0;
        d.click = Some((0, if bar_one { 1_760.0 } else { 1_320.0 }));
    }
    d.metronome_beat = beat;
    let Some((n, hz)) = d.click else {
        return 0.0;
    };
    let t = n as f64 / rate;
    if t >= LENGTH {
        d.click = None;
        return 0.0;
    }
    d.click = Some((n + 1, hz));
    let env = (t / 0.001).min(1.0) * (-t * 80.0).exp();
    (0.4 * env * (std::f64::consts::TAU * hz as f64 * t).sin()) as f32
}

fn test_tone(n: u64, rate: f64) -> f32 {
    let t = n as f64 / rate;
    let at = t % 0.6;
    if at >= 0.4 {
        return 0.0;
    }
    let fade = (at / 0.01).min((0.4 - at) / 0.01).min(1.0);
    (0.25 * fade * (std::f64::consts::TAU * 440.0 * t).sin()) as f32
}

/// A raised-cosine crossfade, all `old` at `t` = 0 and all `new` at 1.
#[inline]
pub(crate) fn crossfade(old: [f32; 2], new: [f32; 2], t: f32) -> [f32; 2] {
    let w = 0.5 - 0.5 * (std::f32::consts::PI * t).cos();
    [
        old[0] + (new[0] - old[0]) * w,
        old[1] + (new[1] - old[1]) * w,
    ]
}

/// Reads a stereo frame at a fractional position with 4-point Hermite
/// interpolation. Works the same in either direction; outside the track it
/// reads silence.
#[inline]
pub(crate) fn read<F: Frames + ?Sized>(audio: &F, pos: f64) -> [f32; 2] {
    let i = pos.floor() as isize;
    let t = (pos - i as f64) as f32;
    let at = |k: isize| audio.frame_at(k);
    let (xm1, x0, x1, x2) = (at(i - 1), at(i), at(i + 1), at(i + 2));
    let mut y = [0.0; 2];
    for c in 0..2 {
        let c0 = x0[c];
        let c1 = 0.5 * (x1[c] - xm1[c]);
        let c2 = xm1[c] - 2.5 * x0[c] + 2.0 * x1[c] - 0.5 * x2[c];
        let c3 = 0.5 * (x2[c] - xm1[c]) + 1.5 * (x0[c] - x1[c]);
        y[c] = ((c3 * t + c2) * t + c1) * t + c0;
    }
    y
}

/// The master limiter's ceiling: -0.5 dBFS, a little room for the peaks
/// between samples that a DAC or an MP3 encoder can make.
pub(crate) const LIMIT_CEILING: f32 = 0.944;

/// How fast a playing deck's auto gain moves to a new value, in dB per second.
const AUTO_GAIN_GLIDE_DB: f32 = 6.0;

/// Moves gain `from` towards `to` by at most `max_db`.
fn glide_db(from: f32, to: f32, max_db: f32) -> f32 {
    let (a, b) = (from.max(1e-6).log10() * 20.0, to.max(1e-6).log10() * 20.0);
    10f32.powf((a + (b - a).clamp(-max_db, max_db)) / 20.0)
}

/// Peak level to a meter position: -40 dBFS..0 dBFS maps to 0..1.
/// Seconds a waveform drag takes to catch up with the pointer.
const SCRUB_GLIDE: f64 = 0.06;
/// Fastest a waveform drag plays through a track, in multiples of normal speed.
const SCRUB_MAX_SPEED: f64 = 60.0;

/// Waveform scrubbing plays the track many times faster, which pushes it
/// up into a shrill whine. Fast passes are low-passed and turned down, more
/// the faster they go, so they sound like a muffled rush instead; at normal
/// speed the audio is untouched.
fn soften_scrub(s: [f32; 2], speed: f64, sr: f64, state: &mut [f32; 2]) -> [f32; 2] {
    let speed = speed.max(1.0);
    let cutoff = (SCRUB_TONE_HZ / speed).max(120.0);
    let a = (1.0 - (-std::f64::consts::TAU * cutoff / sr).exp()) as f32;
    let gain = (2.0 / speed).clamp(0.3, 1.0) as f32;
    let mut out = [0.0; 2];
    for c in 0..2 {
        state[c] += a * (s[c] - state[c]);
        out[c] = state[c] * gain;
    }
    out
}

/// The low-pass cutoff of waveform scrubbing at normal speed; it falls in
/// proportion as the speed rises.
const SCRUB_TONE_HZ: f64 = 12_000.0;

pub(crate) fn meter(peak: f32) -> f32 {
    if peak <= 1e-4 {
        0.0
    } else {
        ((20.0 * peak.log10() + 40.0) / 40.0).clamp(0.0, 1.0)
    }
}

/// How fast meters fall, in meter units per second.
const VU_FALL: f32 = 1.5;

/// How fast the master meter falls: 0.5 units, 20 dB, a second, close to a
/// DIN peak programme meter, so its readings can be read.
const MASTER_VU_FALL: f32 = 0.5;

/// The master limiter's ceiling while recording or on air, by default:
/// -1 dBTP, as streaming services and EBU R128 ask.
pub const DEFAULT_AIR_CEILING_DB: f64 = -1.0;

/// Channels of the mixes in the buffer [`Engine::process`] renders: master,
/// headphones and booth, in pairs.
pub const MIX_CHANNELS: usize = 6;
/// Sources with their own output pair after the mixes: each deck (its
/// Groove Box included), then the sampler.
pub const TAP_SOURCES: usize = NUM_DECKS + 1;
/// The widest buffer [`Engine::process`] renders: the mixes, then a pair
/// for each deck and the sampler (see [`DeckTap`]).
pub const OUTPUT_CHANNELS: usize = MIX_CHANNELS + 2 * TAP_SOURCES;

/// What the deck and sampler outputs carry, as `[Master],deck_tap`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeckTap {
    /// After tempo, key lock, stems and gain; before EQ, filter and deck FX.
    Clean,
    /// After EQ, filter and deck FX; before the channel fader and crossfader.
    PreFader,
    /// What the deck adds to the master mix: these outputs add up to the
    /// master before its effects and the limiter.
    PostFader,
}

impl DeckTap {
    pub fn from_value(v: f64) -> DeckTap {
        match v.round() as i32 {
            0 => DeckTap::Clean,
            2 => DeckTap::PostFader,
            _ => DeckTap::PreFader,
        }
    }
}

/// Left and right gains for `[Master],balance` (-1 = left only, 1 = right only).
fn balance_gains(b: f32) -> [f32; 2] {
    [(1.0 - b).min(1.0), (1.0 + b).min(1.0)]
}

/// Groove Box hits queued per deck for the app: a few seconds' worth.
const GROOVE_HITS_QUEUED: usize = 1024;

pub struct Engine {
    sample_rate: f64,
    decks: [Deck; NUM_DECKS],
    master: MasterControls,
    fx: EffectRack,
    /// Per-buffer scratch for the mix's stages, [`BLOCK`] frames each, made
    /// up front: each deck's audio and metronome click, the main mix and the
    /// headphone cue before the main mix's effects.
    deck_buf: Vec<Vec<[f32; 2]>>,
    /// The Mixer's strips with FX off, through the deck's chain up to its
    /// effect units, joining the deck after them: one deck plays the Mixer.
    mixer_dry: Vec<[f32; 2]>,
    click_buf: Vec<Vec<f32>>,
    main_buf: Vec<[f32; 2]>,
    cue_buf: Vec<[f32; 2]>,
    /// Each deck's and the sampler's own output for this buffer, filled
    /// only when the buffer has room for them (see [`OUTPUT_CHANNELS`]).
    tap_buf: Vec<Vec<[f32; 2]>>,
    /// The deck and sampler outputs wait as long as the master does in the
    /// limiter, so they stay sample-aligned with it: the last of each
    /// source's audio, the limiter's latency long.
    tap_delay: Vec<Vec<[f32; 2]>>,
    samplers: Samplers,
    /// Each deck's Groove Box (playing only while `[GrooveN],enabled`),
    /// its sound for this buffer, and the gain each deck is ducked by.
    grooves: Vec<GrooveBox>,
    groove_buf: Vec<Vec<[f32; 2]>>,
    duck_buf: Vec<Vec<f32>>,
    duck_env: [f32; NUM_DECKS],
    /// Each deck's `live_input` and Groove Box switch as last seen, to tell
    /// which one the DJ picked last.
    live_seen: [usize; NUM_DECKS],
    groove_seen: [bool; NUM_DECKS],
    /// Each deck's Looper (playing only while `[LooperN],enabled` and it
    /// has its memory), its sound for this buffer, whether it was on last
    /// buffer, and the main mix of the last buffer, which it can record.
    loopers: Loopers,
    looper_buf: Vec<Vec<[f32; 2]>>,
    looper_seen: [bool; NUM_DECKS],
    /// Each deck's `[RemixN]` controls, the one Remix deck's sound (only
    /// one deck is the Remix deck at a time), and each deck's
    /// `[RemixN],enabled` as last seen, to tell when one is picked.
    remix_controls: Vec<RemixControls>,
    remix: Box<RemixDeck>,
    remix_seen: [bool; NUM_DECKS],
    last_main: Vec<[f32; 2]>,
    last_main_len: usize,
    looper_supply: Option<crate::looper::LooperSupply>,
    commands: rtrb::Consumer<Command>,
    returned: rtrb::Producer<Returned>,
    master_vu: [f32; 2],
    master_peak_hold: [f32; 2],
    master_gain: f32,
    balance: f32,
    xfade: [f32; NUM_DECKS],
    /// Seconds played, for blinking indicators.
    clock: f64,
    limiter: Limiter,
    /// Room EQ on the main output and on the booth, and their controls
    /// (`[RoomEQ_Main]`, `[RoomEQ_Booth]`).
    room_eq: [RoomEq; 2],
    room_eq_controls: [RoomEqControls; 2],
    /// While the main Room EQ is on, the mix without it goes through this
    /// limiter for recording, going on air, the loudness meter, the
    /// headphones and the loopers, at the main limiter's ceiling. Off, they
    /// take the main output, and this one stands aside.
    rec_limiter: Limiter,
    rec_split: bool,
    visual: Arc<VisualPositions>,
    link: Link,
    /// The master deck: the one Link and MIDI clock follow.
    link_master: Option<usize>,
    /// The master deck's beat and tempo as heard, for MIDI clock out.
    beat_clock: Arc<crate::midi_clock::BeatClock>,
    /// The MIDI clock coming in, which decks follow with the leader source
    /// on Clock.
    clock_in: Arc<crate::clock_in::ClockIn>,
    /// `[Master],sync_leader_source`: the master deck, Link or the clock in.
    leader_source: ControlHandle,
    /// The deck synced decks follow.
    sync_leader: Option<usize>,
    /// The leader picked by hand (its MASTER badge clicked), kept while it
    /// has a track with a tempo.
    sync_pinned: Option<usize>,
    /// Copies the master out while recording.
    record: RecordTap,
    record_feed: Option<Feed>,
    /// Copies the master out for the loudness meter, all the time.
    meter: RecordTap,
    meter_feed: Option<Feed>,
    /// Each deck's live sound for its waveform (see [`crate::live_wave`]).
    live_waves: [crate::live_wave::LiveWave; NUM_DECKS],
    live_wave_rx: Option<[rtrb::Consumer<crate::live_wave::LiveSlice>; NUM_DECKS]>,
    /// Each Groove Box's hits as played, for its deck's waveform.
    groove_hit_rx: Option<[rtrb::Consumer<crate::groove::GrooveHit>; NUM_DECKS]>,
    /// Copies the master out for broadcasting, while on air.
    broadcast: RecordTap,
    broadcast_feed: Option<Feed>,
    /// Copies the main output as it leaves (after Room EQ and the
    /// limiter) for the Room EQ page's spectrum, while it's open.
    spectrum: RecordTap,
    spectrum_feed: Option<Feed>,
    /// Plays a track into the headphones for the info panel.
    preview: Preview,
    preview_input: Option<PreviewInput>,
    sampler_input: Option<SamplerInput>,
    /// The microphone and auxiliary inputs, and the ducking of the music
    /// under the microphone.
    inputs: [Input; NUM_INPUTS],
    /// The scales of the decks' Session track faces.
    face_scales: Vec<crate::inputs::FaceScale>,
    ducker: Ducker,
    /// Frames into the test tone's beeps (see [`test_tone`]).
    tone_frame: u64,
}

/// How far (in beats) Link's beat may drift from the master deck's before
/// it is pulled back.
const LINK_PHASE_TOLERANCE: f64 = 0.01;

/// Whether the Link session at `link_beat` has drifted from the master
/// deck at `deck_beat` and needs pulling back. The session counts bars of
/// `quantum` beats, so a jump of whole beats (a beat jump, a hot cue a beat
/// away) puts it off too. While the deck loops `loop_beats` that aren't
/// whole bars, each pass would pull the session's bar around, so only the
/// beat is kept and the session counts on; leaving the loop lines the bar
/// up again.
fn link_off_beat(deck_beat: f64, link_beat: f64, quantum: f64, loop_beats: Option<f64>) -> bool {
    let whole_bars = |beats: f64| {
        let bars = beats / quantum;
        bars >= 1.0 - 1e-3 && (bars - bars.round()).abs() < 1e-3
    };
    let span = match loop_beats {
        Some(beats) if !whole_bars(beats) => 1.0,
        _ => quantum,
    };
    span * phase_error(deck_beat / span, link_beat / span).abs() > LINK_PHASE_TOLERANCE
}

/// What a synced deck follows this buffer: another deck, the Link
/// session or the clock coming in.
#[derive(Clone, Copy, Debug)]
struct Leader {
    bpm: f64,
    /// Its beat as this buffer is heard.
    beat: f64,
    /// Playing: its beat moves, so followers bend to stay on it.
    moving: bool,
    nudged: bool,
    /// Tells leaders apart, so a new one lines the beats up again.
    id: usize,
    /// The deck leading, if a deck leads.
    deck: Option<usize>,
    /// Its beats count bars (beat 0 is bar 1), so followers land on the
    /// same beat of the bar.
    bars: bool,
}

/// How far `target` is ahead of `beat` within a bar of four: -2..2.
fn bar_error(target: f64, beat: f64) -> f64 {
    let e = (target - beat).rem_euclid(4.0);
    if e >= 2.0 {
        e - 4.0
    } else {
        e
    }
}

/// The most a synced deck bends its speed, as a fraction, to catch up with
/// its leader's beat.
const SYNC_MAX_BEND: f64 = 0.03;

/// Half, the same or double the leader's tempo, whichever is closest to
/// `own`, as other DJ software does: 153 BPM syncs to 160 against 80.
/// How a deck got where it is this buffer, for [`Engine::land_in_phase`].
#[derive(Clone, Copy, PartialEq, Eq)]
enum Move {
    None,
    /// Started from where it was paused.
    Start,
    /// Jumped: a hot cue, CUE, beat jump or a click on the overview.
    Jump,
}

fn sync_ratio(leader: f64, own: f64) -> f64 {
    [1.0, 2.0, 0.5]
        .into_iter()
        .min_by(|a, b| {
            (leader * a / own)
                .ln()
                .abs()
                .total_cmp(&(leader * b / own).ln().abs())
        })
        .unwrap_or(1.0)
}

impl Engine {
    /// Whether a deck holds a track a streaming service lent to be heard
    /// only (see [`crate::Protection`]): nothing records, broadcasts or
    /// loops it then.
    fn protected_loaded(&self) -> bool {
        self.decks
            .iter()
            .any(|d| d.track.as_ref().is_some_and(|t| t.protection().is_some()))
    }

    /// Each deck's Color FX, picked from the menu beside its filter knob:
    /// `loaded_chain_preset` set, or stepped with next/prev_chain_preset.
    /// Stepping skips 0 (none).
    fn update_color_fx(&mut self) {
        let n = COLOR_FX.len() as f64;
        for d in &mut self.decks {
            let mut chosen = d.c.cfx_preset.get().round();
            if d.c.cfx_edges[0].pressed(&d.c.cfx_next) {
                chosen = if chosen >= n { 1.0 } else { chosen + 1.0 };
            }
            if d.c.cfx_edges[1].pressed(&d.c.cfx_prev) {
                chosen = if chosen <= 1.0 { n } else { chosen - 1.0 };
            }
            let chosen = chosen.clamp(0.0, n);
            if d.c.cfx_preset.get() != chosen {
                d.c.cfx_preset.set(chosen);
            }
        }
    }

    /// Creates all engine controls in `registry`.
    pub fn new(registry: &ControlRegistry, sample_rate: f64) -> (Self, EngineInput) {
        let master = create_global_controls(registry);
        // The rate the engine runs at, as Mixxx's [App],samplerate.
        registry
            .indicator("[App]", "samplerate", 384_000.0)
            .set(sample_rate);
        let decks = std::array::from_fn(|d| Deck {
            c: DeckControls::create(registry, d),
            vinyl: Vinyl::new(registry, d, BLOCK),
            track: None,
            audio: None,
            pos: 0.0,
            last_written_position: 0.0,
            loop_start: 0.0,
            loop_end: 0.0,
            loop_in_pending: false,
            grid_edit: None,
            clock: 0.0,
            last_clock: 0.0,
            taps: TapTempo::default(),
            tap_at: 0.0,
            tapped: None,
            bpmlock_seen: 0,
            beats_mode_seen: 0,
            beats_edit_seen: 0,
            metronome_beat: f64::NAN,
            click: None,
            velocity: 0.0,
            jog_pending: 0.0,
            scratch_pending: 0.0,
            jog_in: 0.0,
            jog_rate: 0.0,
            search_quiet: 0.0,
            bend_rate: 0.0,
            slip: None,
            slip_moving: false,
            slip_cue: None,
            hotcue_request: None,
            pending_hotcue: None,
            rolling: false,
            slicer: None,
            slicer_shape: (8.0, true),
            slice_held: None,
            freeze: None,
            was_playing: false,
            cue_edge: Edge::default(),
            cup_edge: Edge::default(),
            zero_edge: Edge::default(),
            cup_held: false,
            previewing: None,
            hotcue_hold: None,
            eject_edge: Edge::default(),
            sync_edge: Edge::default(),
            was_synced: false,
            key_matched_pitch: None,
            played_for_sync: false,
            following: false,
            sync_speed: None,
            sync_bend: 0.0,
            sync_ratio: 1.0,
            sync_pair: (0, 0),
            phase_offset: 0.0,
            rate_written: 0.0,
            eq: Isolator::new(sample_rate),
            filter: ColorFx::new(sample_rate),
            sculpt: Sculpt::new(sample_rate),
            live_limiter: Limiter::new(sample_rate, LIVE_CEILING),
            dry: DryChain::new(sample_rate),
            live_trim: 1.0,
            live_pan: 0.0,
            side_before_live: None,
            pads_instrument: 0,
            auto_trim: AutoTrim::default(),
            eq_gains: [1.0; 3],
            pregain: 1.0,
            track_gain: false,
            auto_gain: 1.0,
            volume: 1.0,
            quick: 1.0,
            vu: [0.0; 2],
            peak_hold: 0.0,
            file_key: None,
            shifter: KeyShifter::new(sample_rate),
            shift_idle: 0.0,
            shifted: vec![[0.0; 2]; 4096],
            scrub_tone: [0.0; 2],
            expected_pos: None,
            declick: None,
            stem_gains: [1.0; MAX_STEMS],
            stem_upgrade: 0.0,
            stems_shown: 0,
            stem_fx: StemFx::new(sample_rate),
            stem_send: [0.0; MAX_STEMS],
            stem_fed: [0.0; MAX_STEMS],
            stem_muted: [false; MAX_STEMS],
            stem_shifter: KeyShifter::new(sample_rate),
            stem_shifted: vec![[0.0; 2]; 4096],
            hand_over: None,
            join_after: None,
            join_before: None,
        });
        let fx = EffectRack::new(registry, sample_rate);
        let (samplers, sampler_input) = Samplers::new(registry, sample_rate);
        let kits: Arc<[crate::kits::Kit]> = crate::kits::build(sample_rate).into();
        let mut groove_hit_rx = Vec::with_capacity(NUM_DECKS);
        let grooves = (0..NUM_DECKS)
            .map(|d| {
                let mut g = GrooveBox::new(registry, d, kits.clone(), sample_rate);
                let (tx, rx) = rtrb::RingBuffer::new(GROOVE_HITS_QUEUED);
                g.hit_tx = Some(tx);
                groove_hit_rx.push(rx);
                g
            })
            .collect();
        let groove_hit_rx = groove_hit_rx.try_into().ok();
        let (looper_supply, looper_intake): (_, LooperIntake) = crate::looper::channel(NUM_DECKS);
        let loopers = Loopers::new(registry, NUM_DECKS, sample_rate, looper_intake);
        let (preview, preview_input) = Preview::new(registry, sample_rate);
        let (commands_tx, commands) = rtrb::RingBuffer::new(QUEUE);
        let (returned, returned_rx) = rtrb::RingBuffer::new(QUEUE * 2);
        let (record, record_feed) = recorder::tap(sample_rate);
        let (meter, meter_feed) = recorder::tap(sample_rate);
        meter_feed.set_active(true);
        let (broadcast, broadcast_feed) = recorder::tap(sample_rate);
        let (spectrum, spectrum_feed) = recorder::tap(sample_rate);
        let mut live_wave_rx = Vec::with_capacity(NUM_DECKS);
        let live_waves = std::array::from_fn(|_| {
            let (wave, rx) = crate::live_wave::channel(sample_rate);
            live_wave_rx.push(rx);
            wave
        });
        let live_wave_rx = live_wave_rx.try_into().ok();
        let inputs = std::array::from_fn(|i| Input::new(registry, i, sample_rate));
        let face_scales = crate::inputs::create_session_faces(registry);
        let ducker = Ducker::new(registry, sample_rate);
        crate::midi_clock::create_controls(registry);
        (
            Self {
                inputs,
                face_scales,
                ducker,
                visual: Arc::default(),
                link: Link::new(registry),
                link_master: None,
                beat_clock: Arc::default(),
                clock_in: Arc::default(),
                leader_source: registry
                    .get(crate::midi_clock::LEADER_GROUP, "sync_leader_source")
                    .expect("sync leader source"),
                sync_leader: None,
                sync_pinned: None,
                record,
                record_feed: Some(record_feed),
                meter,
                meter_feed: Some(meter_feed),
                live_waves,
                live_wave_rx,
                groove_hit_rx,
                broadcast,
                broadcast_feed: Some(broadcast_feed),
                spectrum,
                spectrum_feed: Some(spectrum_feed),
                preview,
                preview_input: Some(preview_input),
                sampler_input: Some(sampler_input),
                sample_rate,
                decks,
                master,
                fx,
                deck_buf: vec![vec![[0.0; 2]; BLOCK]; NUM_DECKS],
                mixer_dry: vec![[0.0; 2]; BLOCK],
                click_buf: vec![vec![0.0; BLOCK]; NUM_DECKS],
                main_buf: vec![[0.0; 2]; BLOCK],
                cue_buf: vec![[0.0; 2]; BLOCK],
                tap_buf: vec![vec![[0.0; 2]; BLOCK]; TAP_SOURCES],
                tap_delay: vec![
                    vec![
                        [0.0; 2];
                        Limiter::new(sample_rate, LIMIT_CEILING).latency().max(1)
                    ];
                    TAP_SOURCES
                ],
                samplers,
                grooves,
                groove_buf: vec![vec![[0.0; 2]; BLOCK]; NUM_DECKS],
                duck_buf: vec![vec![1.0; BLOCK]; NUM_DECKS],
                duck_env: [0.0; NUM_DECKS],
                live_seen: [0; NUM_DECKS],
                groove_seen: [false; NUM_DECKS],
                loopers,
                looper_buf: vec![vec![[0.0; 2]; BLOCK]; NUM_DECKS],
                looper_seen: [false; NUM_DECKS],
                remix_controls: (0..NUM_DECKS)
                    .map(|d| RemixControls::new(registry, d))
                    .collect(),
                remix: Box::new(RemixDeck::new(sample_rate, kits.clone())),
                remix_seen: [false; NUM_DECKS],
                last_main: vec![[0.0; 2]; BLOCK],
                last_main_len: 0,
                looper_supply: Some(looper_supply),
                commands,
                returned,
                master_vu: [0.0; 2],
                master_peak_hold: [0.0; 2],
                master_gain: 1.0,
                balance: 0.0,
                xfade: [1.0; NUM_DECKS],
                clock: 0.0,
                limiter: Limiter::new(sample_rate, LIMIT_CEILING),
                room_eq: [RoomEq::new(sample_rate), RoomEq::new(sample_rate)],
                room_eq_controls: [crate::room_eq::MAIN_GROUP, crate::room_eq::BOOTH_GROUP]
                    .map(|g| RoomEqControls::create(registry, g)),
                rec_limiter: Limiter::new(sample_rate, LIMIT_CEILING),
                rec_split: false,
                tone_frame: 0,
            },
            EngineInput {
                commands: commands_tx,
                returned: returned_rx,
            },
        )
    }

    pub fn sample_rate(&self) -> f64 {
        self.sample_rate
    }

    /// The app's end of the loopers' memory; there is one.
    pub(crate) fn take_looper_supply(&mut self) -> Option<crate::looper::LooperSupply> {
        self.looper_supply.take()
    }

    /// The other end of the recording tap; there is only one.
    pub(crate) fn take_record_feed(&mut self) -> Option<Feed> {
        self.record_feed.take()
    }

    /// The other end of the loudness meter's tap; there is only one.
    pub(crate) fn take_meter_feed(&mut self) -> Option<Feed> {
        self.meter_feed.take()
    }

    /// The app's ends of the decks' live sound queues; there is one set.
    pub(crate) fn take_live_waves(
        &mut self,
    ) -> Option<[rtrb::Consumer<crate::live_wave::LiveSlice>; NUM_DECKS]> {
        self.live_wave_rx.take()
    }

    /// The app's ends of the Groove Boxes' hit queues; there is one set.
    pub(crate) fn take_groove_hits(
        &mut self,
    ) -> Option<[rtrb::Consumer<crate::groove::GrooveHit>; NUM_DECKS]> {
        self.groove_hit_rx.take()
    }

    /// The other end of the broadcast's tap; there is only one.
    pub(crate) fn take_broadcast_feed(&mut self) -> Option<Feed> {
        self.broadcast_feed.take()
    }

    /// The other end of the spectrum's tap; there is only one.
    pub(crate) fn take_spectrum_feed(&mut self) -> Option<Feed> {
        self.spectrum_feed.take()
    }

    /// Plays input `input` (see [`crate::inputs`]) from `feed`, or from
    /// nothing. Returns the feed it played before, to be dropped off the
    /// audio thread.
    pub(crate) fn set_input(&mut self, input: usize, feed: Option<InputFeed>) -> Option<InputFeed> {
        self.inputs[input].set_feed(feed)
    }

    /// Deck `deck`'s timecode comes from `feed` from now on, or from
    /// nothing (see [`crate::vinyl`]). Returns the old feed, to be dropped
    /// off the audio thread.
    pub(crate) fn set_vinyl_feed(
        &mut self,
        deck: usize,
        feed: Option<InputFeed>,
    ) -> Option<InputFeed> {
        self.decks[deck].vinyl.set_feed(feed)
    }

    /// Deck `deck` reads its timecode with `decoder` from now on, with
    /// `lead_in` seconds of record before the track, or not at all. Returns the old one, to be dropped off the audio thread.
    pub(crate) fn set_vinyl_decoder(
        &mut self,
        deck: usize,
        decoder: Option<Box<Decoder>>,
        lead_in: f64,
    ) -> Option<Box<Decoder>> {
        self.decks[deck].vinyl.set_decoder(decoder, lead_in)
    }

    /// The Session plays from `source`, or nothing. Returns the old one, to
    /// be dropped off the audio thread.
    pub(crate) fn set_session(
        &mut self,
        source: Option<Box<dyn crate::inputs::SessionSource>>,
    ) -> Option<Box<dyn crate::inputs::SessionSource>> {
        self.inputs[SESSION].set_source(source)
    }

    /// Input `input` plays the Mixer deck's Groove Box, or not.
    pub(crate) fn set_input_groove(&mut self, input: usize, on: bool) {
        self.inputs[input].set_groove(on);
    }

    /// The other end of the preview player's queues; there is only one.
    pub(crate) fn take_preview_input(&mut self) -> Option<PreviewInput> {
        self.preview_input.take()
    }

    /// The other end of the sampler's queues; there is only one.
    pub(crate) fn take_sampler_input(&mut self) -> Option<SamplerInput> {
        self.sampler_input.take()
    }

    fn apply_commands(&mut self) {
        while let Ok(cmd) = self.commands.pop() {
            match cmd {
                Command::Load { deck, track } => {
                    // The tempo a playing deck follows from this one, kept
                    // below so that deck doesn't jump to the new track's.
                    let followed = self.sync_leader == Some(deck)
                        && (0..NUM_DECKS).any(|k| {
                            k != deck && self.decks[k].following && self.decks[k].c.play.get_bool()
                        });
                    let held_bpm = followed
                        .then(|| self.decks[deck].effective_bpm())
                        .filter(|&b| b > 0.0);
                    // A track loaded on a Groove Box or a live input makes
                    // it a track deck again.
                    self.grooves[deck].c.enabled.set_bool(false);
                    self.loopers.loopers[deck].c.enabled.set_bool(false);
                    self.looper_seen[deck] = false;
                    self.decks[deck].c.live_input.set(0.0);
                    self.live_seen[deck] = 0;
                    let d = &mut self.decks[deck];
                    d.c.play.set_bool(false);
                    d.expected_pos = None;
                    d.declick = None;
                    d.c.duration.set(track.duration);
                    d.c.track_loaded.set_bool(true);
                    d.show_grid_lock(track.info.grid_locked);
                    d.show_grid_mode(&track);
                    d.c.beats_edit.set_bool(false);
                    d.c.cue_point.set(track.first_beat);
                    d.c.loop_enabled.set_bool(false);
                    d.loop_in_pending = false;
                    d.hotcue_request = None;
                    d.pending_hotcue = None;
                    d.hotcue_hold = None;
                    d.c.loop_in_pending.set_bool(false);
                    for h in &d.c.hotcues {
                        h.enabled.set_bool(false);
                        h.kind.set(0.0);
                        h.end_position.set(-1.0);
                    }
                    d.c.hotcue_focus.set(-1.0);
                    let [reset_fx, reset_eq, reset_gain, reset_tempo] =
                        self.master.auto_reset.each_ref().map(|c| c.get_bool());
                    // The track's own gain, set in its info; auto gain levels
                    // it on top.
                    if let Some(db) = track.info.gain_db {
                        d.c.pregain
                            .set(10f64.powf(db as f64 / 20.0).clamp(0.0, 4.0));
                        d.track_gain = true;
                    } else if d.track_gain || reset_gain {
                        d.c.pregain.set(1.0);
                        d.track_gain = false;
                    }
                    if reset_eq {
                        for (eq, kill) in d.c.eq.iter().zip(&d.c.eq_kill) {
                            eq.set(1.0);
                            kill.set_bool(false);
                        }
                        d.c.filter.set(0.5);
                        for (c, v) in d.c.sculpt.iter().zip(SCULPT_DEFAULTS) {
                            c.set(v);
                        }
                    }
                    // The stems pads belong to the track they were pressed
                    // on: a muted stem (Acapella, Instrumental or a stem's
                    // own pad) left over from the last track would silence
                    // whatever part of the new one it holds, with nothing
                    // lit to say why until its stems are ready. So every
                    // stem plays again; their levels, on the EQ knobs in
                    // stems mode, reset with the EQ.
                    // Their effects too, and whatever still rings from the
                    // last track.
                    for s in &d.c.stems {
                        s.mute.set_bool(false);
                        s.fx.set_bool(false);
                        if reset_eq {
                            s.volume.set(1.0);
                        }
                    }
                    d.stem_fx.clear();
                    d.stem_send = [0.0; MAX_STEMS];
                    d.stem_fed = [0.0; MAX_STEMS];
                    d.stem_muted = [false; MAX_STEMS];
                    d.stem_shifter.stop();
                    if reset_fx {
                        let playing = std::array::from_fn(|k| self.decks[k].c.play.get_bool());
                        self.fx.reset_deck(deck, playing);
                    }
                    self.fx.release_pad_fx(deck);
                    let d = &mut self.decks[deck];
                    // Hot cues and saved loops from the library.
                    for cue in &track.info.hotcues {
                        if let Some(h) = d.c.hotcues.get(cue.number) {
                            if cue.seconds >= 0.0 && cue.seconds < track.duration {
                                h.position.set(cue.seconds);
                                match cue.end.filter(|&end| end > cue.seconds) {
                                    Some(end) => {
                                        h.end_position.set(end.min(track.duration));
                                        h.kind.set(HOTCUE_LOOP);
                                    }
                                    None => h.kind.set(HOTCUE_CUE),
                                }
                                h.enabled.set_bool(true);
                            }
                        }
                    }
                    d.audio = track.audio.clone();
                    // A drag that never saw its release (the Player bar
                    // moving to the other deck mid-drag) would hold this
                    // deck still for good; a new track starts free.
                    d.c.seek_hold.set_bool(false);
                    d.c.scrub_enable.set_bool(false);
                    d.velocity = 0.0;
                    d.jog_pending = 0.0;
                    d.scratch_pending = 0.0;
                    d.jog_in = 0.0;
                    d.jog_rate = 0.0;
                    d.slip = None;
                    d.slip_moving = false;
                    d.slip_cue = None;
                    if let Some(old) = d.track.replace(track.clone()) {
                        // If the queue is full the old track is freed here; rare and harmless.
                        let _ = self.returned.push(Returned::Done(old));
                    }
                    d.set_seconds(track.first_beat);
                    // The tempo fader back to 0%, unless it holds the tempo a
                    // playing deck follows (below).
                    if reset_tempo && !d.c.rate.is_locked() {
                        d.c.rate_reset.set_bool(false);
                        d.c.rate.set(0.0);
                    }
                    if let Some(held) = held_bpm.filter(|_| track.bpm > 0.0) {
                        // At the held tempo, or half or double it, whichever
                        // is nearest the track's own.
                        let own = track.bpm_at(track.first_beat);
                        let speed = held * sync_ratio(held, own) / own;
                        let range = d.c.rate_range.get() * d.rate_dir();
                        d.c.rate.set((speed - 1.0) / range);
                    }
                    if held_bpm.is_none() {
                        self.match_bpm_on_load(deck, &track);
                    }
                    self.decks[deck].key_matched_pitch = None;
                    self.match_key_on_load(deck, &track);
                    // The headphones follow the deck the DJ just loaded, as
                    // VirtualDJ's pflOnSelect does. The cue never reaches
                    // the master, so this can't touch what the room hears.
                    if self.master.pfl_on_load.get_bool() && !self.master.autodj_enabled.get_bool()
                    {
                        for (k, d) in self.decks.iter().enumerate() {
                            d.c.pfl.set_bool(k == deck);
                        }
                    }
                }
                Command::Analysed { deck, track } => {
                    let d = &mut self.decks[deck];
                    let same = match (&d.audio, &track.audio) {
                        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                        _ => false,
                    };
                    if !same {
                        let _ = self.returned.push(Returned::Done(track));
                        continue;
                    }
                    let old_first_beat = d.track.as_ref().map_or(0.0, |t| t.first_beat);
                    d.c.duration.set(track.duration);
                    // Move the cue point and play position if they are still
                    // where loading put them.
                    let cue_untouched = (d.c.cue_point.get() - old_first_beat).abs() < 1e-9;
                    let parked = cue_untouched
                        && !d.c.play.get_bool()
                        && (d.seconds() - old_first_beat).abs() < 1e-9;
                    if cue_untouched {
                        d.c.cue_point.set(track.first_beat);
                    }
                    let first_beat = track.first_beat;
                    d.show_grid_lock(track.info.grid_locked);
                    d.show_grid_mode(&track);
                    if let Some(old) = d.track.replace(track) {
                        let _ = self.returned.push(Returned::Done(old));
                    }
                    if parked {
                        d.set_seconds(first_beat);
                    }
                }
                Command::Regrid { deck, track } => {
                    let d = &mut self.decks[deck];
                    let same = match (&d.audio, &track.audio) {
                        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                        _ => false,
                    };
                    let old = if same {
                        d.show_grid_lock(track.info.grid_locked);
                        d.show_grid_mode(&track);
                        d.track.replace(track)
                    } else {
                        Some(track)
                    };
                    if let Some(old) = old {
                        let _ = self.returned.push(Returned::Done(old));
                    }
                }
            }
        }
    }

    /// Ejects a stopped deck's track when its eject button is pressed, or
    /// when the deck is turned into a Groove Box.
    fn eject(&mut self) {
        for (deck, d) in self.decks.iter_mut().enumerate() {
            let groove = self.grooves[deck].enabled() && d.track.is_some();
            if groove {
                d.c.play.set_bool(false);
            }
            let pressed = d.eject_edge.pressed(&d.c.eject) && !d.c.play.get_bool();
            // Ejecting an empty Groove Box, Looper, Remix or live input
            // deck makes it an empty track deck.
            if pressed && d.track.is_none() {
                self.grooves[deck].c.enabled.set_bool(false);
                self.loopers.loopers[deck].c.enabled.set_bool(false);
                self.remix_controls[deck].enabled.set_bool(false);
                d.c.live_input.set(0.0);
            }
            if pressed || groove {
                if let Some(track) = d.unload() {
                    // The loader clears the deck from the loaded tracks the UI shows.
                    let _ = self.returned.push(Returned::Ejected { deck, track });
                }
            }
        }
    }

    /// Plays live inputs through decks (`[ChannelN],live_input`). The input
    /// picked last for a deck wins over its Groove Box and the other way
    /// round; an input plays through one deck at a time, so picking it for
    /// another deck takes it off the first; and a deck's track is ejected
    /// (its deck stopped) when an input takes it over.
    fn live_inputs(&mut self) {
        for deck in 0..NUM_DECKS {
            // A Looper picked takes the deck from its track, input or
            // Groove Box; picking one of those takes it from the Looper.
            let looper = self.loopers.loopers[deck].enabled();
            if looper && !self.looper_seen[deck] {
                self.grooves[deck].c.enabled.set_bool(false);
                self.groove_seen[deck] = false;
                let d = &mut self.decks[deck];
                d.c.live_input.set(0.0);
                self.live_seen[deck] = 0;
                d.c.play.set_bool(false);
                if let Some(track) = d.unload() {
                    let _ = self.returned.push(Returned::Ejected { deck, track });
                }
                if d.side_before_live.is_none() {
                    d.side_before_live = Some(d.c.orientation.get());
                    d.c.orientation.set(1.0);
                }
            } else if looper {
                let live = self.decks[deck].live_input();
                let picked_live = live > 0 && live != self.live_seen[deck];
                let picked_groove = self.grooves[deck].enabled() && !self.groove_seen[deck];
                if picked_live || picked_groove {
                    self.loopers.loopers[deck].c.enabled.set_bool(false);
                }
            }
            let looper = self.loopers.loopers[deck].enabled();
            self.looper_seen[deck] = looper;
            let live = self.decks[deck].live_input();
            let groove = self.grooves[deck].enabled();
            if live > 0 && live != self.live_seen[deck] {
                self.grooves[deck].c.enabled.set_bool(false);
                for other in (0..NUM_DECKS).filter(|&k| k != deck) {
                    // Decks share the Session's lanes, one track each.
                    let same = live != SESSION_TRACK_LIVE
                        || self.decks[other].c.session_track.get()
                            == self.decks[deck].c.session_track.get();
                    if self.decks[other].live_input() == live && same {
                        self.decks[other].c.live_input.set(0.0);
                        self.live_seen[other] = 0;
                    }
                }
                let d = &mut self.decks[deck];
                d.c.play.set_bool(false);
                if let Some(track) = d.unload() {
                    let _ = self.returned.push(Returned::Ejected { deck, track });
                }
                // Off the crossfader (Thru) while it plays live; its side
                // comes back with tracks.
                if d.side_before_live.is_none() {
                    d.side_before_live = Some(d.c.orientation.get());
                    d.c.orientation.set(1.0);
                }
                // An untouched trim is set from what it first plays; the
                // Mixer's strips have trims of their own.
                if d.c.live_trim.get() == 0.0
                    && live != MIXER
                    && live != SESSION_LIVE
                    && live != SESSION_TRACK_LIVE
                {
                    d.auto_trim.arm();
                } else {
                    d.auto_trim.disarm();
                }
            } else if live > 0 && groove && !self.groove_seen[deck] {
                self.decks[deck].c.live_input.set(0.0);
            }
            let d = &mut self.decks[deck];
            if d.live_input() == 0 && !looper {
                if let Some(side) = d.side_before_live.take() {
                    d.c.orientation.set(side);
                }
                d.auto_trim.disarm();
            } else if d.auto_trim.armed() {
                // Turned by the DJ: theirs from now on.
                if d.c.live_trim.get() != 0.0 {
                    d.auto_trim.disarm();
                } else if let Some(db) = d.auto_trim.finish(self.sample_rate) {
                    d.c.live_trim.set(db);
                }
            }
            self.live_seen[deck] = self.decks[deck].live_input();
            self.groove_seen[deck] = self.grooves[deck].enabled();
        }
    }

    /// The deck that is the Remix deck, if any.
    fn remix_deck(&self) -> Option<usize> {
        self.remix_controls
            .iter()
            .position(|c| c.enabled.get_bool())
    }

    /// Keeps one Remix deck: picking Remix on a deck moves it there with
    /// its settings, takes the deck from its track, input, Groove Box or
    /// Looper, and picking one of those on the Remix deck turns it back
    /// into that.
    fn remix_decks(&mut self) {
        for deck in 0..NUM_DECKS {
            let on = self.remix_controls[deck].enabled.get_bool();
            if on && !self.remix_seen[deck] {
                for other in (0..NUM_DECKS).filter(|&k| k != deck) {
                    if self.remix_controls[other].enabled.get_bool() {
                        self.remix_controls[other].enabled.set_bool(false);
                        self.remix_seen[other] = false;
                        let (to, from) = (&self.remix_controls[deck], &self.remix_controls[other]);
                        to.take_settings(from);
                    }
                }
                self.grooves[deck].c.enabled.set_bool(false);
                self.groove_seen[deck] = false;
                self.loopers.loopers[deck].c.enabled.set_bool(false);
                self.looper_seen[deck] = false;
                let d = &mut self.decks[deck];
                d.c.live_input.set(0.0);
                self.live_seen[deck] = 0;
                d.c.play.set_bool(false);
                if let Some(track) = d.unload() {
                    let _ = self.returned.push(Returned::Ejected { deck, track });
                }
            } else if on {
                let d = &self.decks[deck];
                let taken = d.track.is_some()
                    || d.live_input() > 0
                    || self.grooves[deck].enabled()
                    || self.loopers.loopers[deck].enabled();
                if taken {
                    self.remix_controls[deck].enabled.set_bool(false);
                }
            }
            self.remix_seen[deck] = self.remix_controls[deck].enabled.get_bool();
        }
    }

    /// The leading deck's tempo and beat as heard (the deck SYNC follows,
    /// else the first playing deck with a tempo), and which deck it is.
    fn leading_beat(&self) -> (Option<(f64, f64)>, Option<usize>) {
        let playing =
            |d: &Deck| d.c.play.get_bool() && d.track.as_ref().is_some_and(|t| t.bpm > 0.0);
        let leading = self
            .sync_leader
            .filter(|&k| playing(&self.decks[k]))
            .or_else(|| (0..NUM_DECKS).find(|&k| playing(&self.decks[k])));
        let leader = leading.and_then(|k| {
            let d = &self.decks[k];
            Some((d.effective_bpm(), d.track.as_ref()?.beat_at(d.seconds())))
        });
        (leader, leading)
    }

    /// The Link instance, to turn on and off off the audio thread (see
    /// [`crate::link::watch`]).
    pub(crate) fn link_handle(&self) -> Arc<crate::ablink::AblLink> {
        self.link.handle()
    }

    /// A synced deck follows its leader's tempo, at half or double when
    /// that is closer to its own, and stays on the leader's beat: drift is
    /// caught up by bending the speed a little, never by jumping, and a
    /// nudge by hand moves where it sits against the beat. Turning sync on
    /// while playing, or beatsync, lines the beats up at once. With Link on,
    /// the master deck also leads the Link session (see [`Engine::lead_link`]).
    fn sync(&mut self, link: Option<Moment>) {
        let synced: [bool; NUM_DECKS] =
            std::array::from_fn(|i| self.decks[i].c.sync_enabled.get_bool());
        self.pick_sync_leader(synced);
        let changed = self.pick_master_deck();
        let source = LeaderSource::from_value(self.leader_source.get());
        let external = self.external_leader(source, link);
        // Link follows the master deck, unless the decks follow Link.
        if let Some(m) = link.filter(|_| source != LeaderSource::Link) {
            self.lead_link(m, changed);
        }
        self.publish_beat_clock(external);
        if external.is_some() {
            // Every synced deck follows the outside leader.
            self.sync_leader = None;
            self.show_sync_leader(synced);
        }
        for i in 0..NUM_DECKS {
            let other = self.sync_target(i);
            // sync_key: shift the key to the other deck's, or its relative.
            let d = &mut self.decks[i];
            if d.c.sync_key_edge.pressed(&d.c.sync_key) {
                let theirs = other.and_then(|o| Key::from_mixxx_number(self.decks[o].c.key.get()));
                let d = &self.decks[i];
                if let (Some(mine), Some(theirs)) = (d.file_key, theirs) {
                    let unshifted = mine.playing(0.0, d.speed(), d.c.keylock.get_bool());
                    d.c.pitch.set(unshifted.shift_to_match(theirs) as f64);
                }
            }
            // key_match: the KEY button, up to two semitones; again, back.
            let d = &mut self.decks[i];
            if d.c.key_match_edge.pressed(&d.c.key_match) {
                if d.key_matched_pitch.take().is_some() {
                    d.c.pitch.set(0.0);
                } else {
                    let theirs =
                        other.and_then(|o| Key::from_mixxx_number(self.decks[o].c.key.get()));
                    let d = &mut self.decks[i];
                    if let (Some(mine), Some(theirs)) = (d.file_key, theirs) {
                        let unshifted = mine.playing(0.0, d.speed(), d.c.keylock.get_bool());
                        if let Some(shift) = unshifted.shift_to_key_match(theirs, KEY_MATCH_RANGE) {
                            d.c.pitch.set(shift as f64);
                            if shift != 0 {
                                d.c.keylock.set_bool(true);
                            }
                            d.key_matched_pitch = Some(shift as f64);
                        }
                    }
                }
            }
            let d = &mut self.decks[i];
            // Any other key change, or a new track, ends the match.
            if d.key_matched_pitch
                .is_some_and(|p| p != d.c.pitch.get() || d.file_key.is_none())
            {
                d.key_matched_pitch = None;
            }
            d.c.key_matched.set_bool(d.key_matched_pitch.is_some());
            let just_synced = synced[i] && !self.decks[i].was_synced;
            let following = synced[i] && self.sync_leader != Some(i);
            let d = &mut self.decks[i];
            d.was_synced = synced[i];
            let was_following = std::mem::replace(&mut d.following, following);
            let playing = d.c.play.get_bool();
            let started = playing && !std::mem::replace(&mut d.played_for_sync, playing);
            let once = d.sync_edge.pressed(&d.c.beatsync)
                || (started && !synced[i] && self.master.sync_on_play.get_bool());
            // Set again below while following.
            d.sync_speed = None;
            d.sync_bend = 0.0;
            // What this deck follows: the outside leader, or a deck.
            let leader = match external {
                Some(e) => Some(e),
                None => other.and_then(|o| {
                    let theirs = self.decks[o].track.clone().filter(|t| t.bpm > 0.0)?;
                    let l = &self.decks[o];
                    Some(Leader {
                        bpm: l.effective_bpm(),
                        beat: theirs.beat_at(l.seconds()),
                        moving: l.c.play.get_bool(),
                        nudged: l.nudging(),
                        id: Arc::as_ptr(&theirs) as usize,
                        deck: Some(o),
                        bars: false,
                    })
                }),
            };
            let Some(leader) = leader else {
                continue;
            };
            let Some(mine) = self.decks[i].track.clone() else {
                continue;
            };
            if !(following || once) || mine.bpm <= 0.0 || leader.bpm <= 0.0 {
                continue;
            }
            let pair = (Arc::as_ptr(&mine) as usize, leader.id);
            let fresh = just_synced || once || !was_following || self.decks[i].sync_pair != pair;
            // With both decks synced, a move of the follower's fader moves
            // the leader, so either fader sets the tempo.
            if let Some(other) = leader.deck.filter(|&o| following && synced[o] && !fresh) {
                let theirs = self.decks[other].track.clone().expect("leader's track");
                let d = &self.decks[i];
                let rate = d.c.rate.get();
                if (rate - d.rate_written).abs() > 1e-9 {
                    let range = d.c.rate_range.get() * d.rate_dir();
                    let wanted = mine.bpm_at(d.seconds()) * (1.0 + rate * range);
                    let l = &self.decks[other];
                    let at = theirs.bpm_at(l.seconds());
                    let range = l.c.rate_range.get() * l.rate_dir();
                    l.c.rate.set((wanted / d.sync_ratio / at - 1.0) / range);
                }
            }
            // Tempos where each deck is, so a deck whose tempo drifts keeps
            // the other in step all the way through. A leading deck's tempo
            // is read again: the fader above may have moved it.
            let here = mine.bpm_at(self.decks[i].seconds());
            let leader_bpm = leader
                .deck
                .map_or(leader.bpm, |o| self.decks[o].effective_bpm());
            let (leader_beat, leader_moving, leader_nudged) =
                (leader.beat, leader.moving, leader.nudged);
            let d = &mut self.decks[i];
            if fresh {
                d.sync_pair = pair;
                d.sync_ratio = sync_ratio(leader_bpm, here);
                d.phase_offset = 0.0;
            }
            let speed = leader_bpm * d.sync_ratio / here;
            let range = d.c.rate_range.get() * d.rate_dir();
            d.c.rate.set((speed - 1.0) / range);
            d.rate_written = d.c.rate.get();
            d.sync_speed = following.then_some(speed);

            let beat = mine.beat_at(d.seconds());
            let target = leader_beat * d.sync_ratio;
            // Beats this deck is behind where it belongs (negative: ahead).
            let behind = phase_error(target + d.phase_offset, beat);
            let playing = d.c.play.get_bool();
            if once || (just_synced && playing) || (started && following && leader_moving) {
                // Lands on the nearest beat in phase, half a beat at most
                // away (a beat on, at the very start of the track). With a
                // leader that counts bars (Link, a started clock), on the
                // same beat of the bar: two beats at most away.
                let behind = if leader.bars && d.sync_ratio == 1.0 {
                    bar_error(target + d.phase_offset, beat)
                } else {
                    behind
                };
                let to = mine.seconds_at(beat + behind);
                // Before the track's start: a beat (or a bar) on.
                let step = if leader.bars && d.sync_ratio == 1.0 {
                    4.0
                } else {
                    1.0
                };
                let to = if to < 0.0 {
                    mine.seconds_at(beat + behind + step)
                } else {
                    to
                };
                d.set_seconds(to);
                d.sync_bend = 0.0;
            } else if !following || !playing || !leader_moving {
                d.sync_bend = 0.0;
            } else if d.nudging() || leader_nudged {
                d.phase_offset = phase_error(beat, target);
                d.sync_bend = 0.0;
            } else {
                // Closes the gap over about a beat, never faster than
                // SYNC_MAX_BEND, which is too little to hear.
                d.sync_bend = behind.clamp(-SYNC_MAX_BEND, SYNC_MAX_BEND);
            }
        }
    }

    /// The deck synced decks follow. With one deck synced it follows a
    /// playing deck among the others; with more, the leader is the synced
    /// deck that has been playing longest, handing over when it stops, as
    /// Link's master deck does.
    fn pick_sync_leader(&mut self, synced: [bool; NUM_DECKS]) {
        self.read_pinned_leader();
        let count = synced.iter().filter(|&&s| s).count();
        let has_bpm = |d: &Deck| d.track.as_ref().is_some_and(|t| t.bpm > 0.0);
        if let Some(p) = self.sync_pinned.filter(|&p| has_bpm(&self.decks[p])) {
            self.sync_leader = Some(p);
        } else if count == 0 {
            self.sync_leader = None;
        } else {
            self.pick_soft_leader(synced, count);
        }
        self.show_sync_leader(synced);
    }

    /// Takes a pin or unpin from the decks' `sync_leader` controls: 2 on a
    /// deck not pinned pins it (the newest wins), anything else on the
    /// pinned deck unpins it.
    fn read_pinned_leader(&mut self) {
        let pinned = |d: &Deck| d.c.sync_leader.get().round() as i32 == 2;
        if let Some(p) = self.sync_pinned {
            if !pinned(&self.decks[p]) {
                self.sync_pinned = None;
            }
        }
        if let Some(k) =
            (0..NUM_DECKS).find(|&k| self.sync_pinned != Some(k) && pinned(&self.decks[k]))
        {
            self.sync_pinned = Some(k);
        }
    }

    /// Writes the leader back to the decks' `sync_leader` controls: 2 on the
    /// pinned deck, 1 on the leader while another deck follows it.
    fn show_sync_leader(&self, synced: [bool; NUM_DECKS]) {
        // Lit while any deck syncs: on the deck it follows, or on a synced
        // deck leading on its own.
        let followed = synced.iter().any(|&s| s);
        for (k, d) in self.decks.iter().enumerate() {
            let v = if self.sync_pinned == Some(k) {
                2.0
            } else if followed && self.sync_leader == Some(k) {
                1.0
            } else {
                0.0
            };
            d.c.sync_leader.set(v);
        }
    }

    fn pick_soft_leader(&mut self, synced: [bool; NUM_DECKS], count: usize) {
        let candidate = |k: usize| if count == 1 { !synced[k] } else { synced[k] };
        let playing =
            |d: &Deck| d.c.play.get_bool() && d.track.as_ref().is_some_and(|t| t.bpm > 0.0);
        // A synced deck left playing on its own after a mix leads, so the
        // stopped deck's next track doesn't move it, and keeps leading
        // while it plays.
        let alone = |k: usize| count == 1 && synced[k];
        let current = self.sync_leader.filter(|&k| candidate(k) || alone(k));
        self.sync_leader = current
            .filter(|&k| playing(&self.decks[k]))
            .or_else(|| (0..NUM_DECKS).find(|&k| candidate(k) && playing(&self.decks[k])))
            .or_else(|| (0..NUM_DECKS).find(|&k| alone(k) && playing(&self.decks[k])))
            .or(current.filter(|&k| candidate(k)))
            .or_else(|| (0..NUM_DECKS).find(|&k| candidate(k) && self.decks[k].track.is_some()))
            .or_else(|| (0..NUM_DECKS).find(|&k| candidate(k)));
    }

    /// BPM matching on load (`bpm_match_on_load`): a track loaded while
    /// another deck plays takes that deck's tempo, or half or double it,
    /// whichever is nearest its own. Its beats aren't lined up: PLAY (with
    /// sync on play) or SYNC does that.
    fn match_bpm_on_load(&mut self, deck: usize, track: &Track) {
        if !self.master.bpm_match_on_load.get_bool() || track.bpm <= 0.0 {
            return;
        }
        let Some(o) = self
            .sync_target(deck)
            .filter(|&o| self.decks[o].c.play.get_bool())
        else {
            return;
        };
        let theirs = self.decks[o].effective_bpm();
        if theirs <= 0.0 {
            return;
        }
        let d = &self.decks[deck];
        if d.c.rate.is_locked() {
            return;
        }
        let own = track.bpm_at(track.first_beat);
        let speed = theirs * sync_ratio(theirs, own) / own;
        let range = d.c.rate_range.get() * d.rate_dir();
        d.c.rate.set(((speed - 1.0) / range).clamp(-1.0, 1.0));
    }

    /// Key matching on load: a track loaded while another deck plays is
    /// shifted by up to `key_match_on_load` semitones so its key mixes with
    /// that deck's, with key lock on so the tempo fader doesn't move it
    /// away again. A track that already mixes, or that no shift in range
    /// brings close enough, plays in its own key.
    fn match_key_on_load(&mut self, deck: usize, track: &Track) {
        let range = self.master.key_match_on_load.get().round() as i32;
        if range <= 0 {
            return;
        }
        let playing = |k: usize| k != deck && self.decks[k].c.play.get_bool();
        let other = self
            .sync_leader
            .filter(|&k| playing(k))
            .or_else(|| (0..NUM_DECKS).find(|&k| playing(k)));
        let theirs = other.and_then(|o| Key::from_mixxx_number(self.decks[o].c.key.get()));
        let (Some(mine), Some(theirs)) = (Key::parse(&track.key), theirs) else {
            return;
        };
        let d = &self.decks[deck];
        // Without key lock the speed counts too, as when it plays.
        let heard = mine.playing(0.0, d.speed(), d.c.keylock.get_bool());
        if heard.compatible(theirs) {
            d.c.pitch.set(0.0);
            return;
        }
        let shift = mine.shift_to_mix(theirs, range, key::mixing());
        d.c.pitch.set(shift.unwrap_or(0) as f64);
        if shift.is_some() {
            d.c.keylock.set_bool(true);
        }
    }

    /// The deck `deck` syncs to: the leader, or else a playing deck, or
    /// else any deck with a track.
    fn sync_target(&self, deck: usize) -> Option<usize> {
        let has_bpm = |d: &Deck| d.track.as_ref().is_some_and(|t| t.bpm > 0.0);
        self.sync_leader
            .filter(|&k| k != deck)
            .or_else(|| {
                (0..NUM_DECKS).find(|&k| {
                    k != deck && has_bpm(&self.decks[k]) && self.decks[k].c.play.get_bool()
                })
            })
            .or_else(|| (0..NUM_DECKS).find(|&k| k != deck && has_bpm(&self.decks[k])))
    }

    /// Resolves hot-cue presses after every deck has read its controls. A
    /// press in the first half of a quantize step jumps at once and catches
    /// up to the current phase. In the second half, the upcoming point is
    /// nearer, so keep the old audio playing and launch there instead of
    /// pulling the cue backwards ahead of the beat.
    fn resolve_hotcue_launches(&mut self) {
        for i in 0..NUM_DECKS {
            let Some(launch) = self.decks[i].hotcue_request.take() else {
                continue;
            };
            let pending_at = (|| {
                let other = self.sync_target(i)?;
                let (d, l) = (&self.decks[i], &self.decks[other]);
                if !(d.c.quantize.get_bool() || d.following) || !l.c.play.get_bool() || d.nudging()
                {
                    return None;
                }
                let (Some(mine), Some(theirs)) = (&d.track, &l.track) else {
                    return None;
                };
                if mine.bpm <= 0.0 || theirs.bpm <= 0.0 {
                    return None;
                }
                let (ratio, offset) = if d.following {
                    (d.sync_ratio, d.phase_offset)
                } else {
                    (sync_ratio(l.effective_bpm(), d.effective_bpm()), 0.0)
                };
                let step = if d.following {
                    d.quantize_beats().max(1.0)
                } else {
                    d.quantize_beats()
                };
                let cue_beat = mine.beat_at(launch.position);
                let leader_beat = theirs.beat_at(l.seconds());
                let leader_phase = leader_beat * ratio + offset;
                let error = phase_error(leader_phase / step, cue_beat / step);
                if error >= -1e-6 {
                    return None;
                }
                let wait_beats = -error * step / ratio;
                let until = theirs.beats_from(l.seconds(), wait_beats) - l.seconds();
                let wait = until / l.forward_speed();
                (wait.is_finite() && wait > 0.0).then_some(self.clock + wait)
            })();

            let d = &mut self.decks[i];
            d.pending_hotcue = None;
            if let Some(at) = pending_at {
                d.pending_hotcue = Some(PendingHotcue {
                    launch,
                    at,
                    play: d.c.play.version(),
                    cue: d.c.cue_default.version(),
                });
            } else {
                d.launch_hotcue(launch);
            }
        }
    }

    /// With quantize on, or on a synced deck, a deck that jumps (hot cue,
    /// CUE, beat jump, a click on the overview) while the other deck plays
    /// lands on the same part of the beat, at most half a step from where
    /// it was going, as in Mixxx.
    ///
    /// PLAY on a paused deck starts where it was paused. Only a synced deck
    /// is lined up as it starts, and then just within the beat (half a beat
    /// at most), never by the quantize size: a start that moved by up to
    /// half a bar sounded like a jump.
    fn land_in_phase(&mut self, moved: [Move; NUM_DECKS]) {
        for (i, moved) in moved.into_iter().enumerate() {
            let Some(other) = self.sync_target(i) else {
                continue;
            };
            let (d, l) = (&self.decks[i], &self.decks[other]);
            let wanted = match moved {
                Move::None => false,
                Move::Start => d.following,
                Move::Jump => d.c.quantize.get_bool() || d.following,
            };
            if !wanted || !d.c.play.get_bool() || !l.c.play.get_bool() || d.nudging() {
                continue;
            }
            let (Some(mine), Some(theirs)) = (&d.track, &l.track) else {
                continue;
            };
            if mine.bpm <= 0.0 || theirs.bpm <= 0.0 {
                continue;
            }
            let (ratio, offset) = if d.following {
                (d.sync_ratio, d.phase_offset)
            } else {
                (sync_ratio(l.effective_bpm(), d.effective_bpm()), 0.0)
            };
            // Quantize lines the jump up within its step (a bar at 4 beats,
            // a sixteenth at 1/16); a synced deck keeps at least the beat,
            // which its phase lock holds.
            let step = if moved == Move::Start {
                1.0
            } else if d.following {
                d.quantize_beats().max(1.0)
            } else {
                d.quantize_beats()
            };
            let beat = mine.beat_at(d.seconds());
            let theirs_beat = theirs.beat_at(l.seconds()) * ratio + offset;
            let mut to = beat + step * phase_error(theirs_beat / step, beat / step);
            // A start before the track or a jump into a loop stays inside it.
            let looping = d.c.loop_enabled.get_bool() && d.loop_end > d.loop_start;
            let first = if looping { d.loop_start - 1e-6 } else { 0.0 };
            if mine.seconds_at(to) < first {
                to += step;
            }
            let to = mine.seconds_at(to);
            if looping && !(d.loop_start - 1e-6..d.loop_end).contains(&to) {
                continue;
            }
            self.decks[i].set_seconds(to);
        }
    }

    /// Picks the master deck, which Link and MIDI clock follow: the deck
    /// synced decks follow while it plays, so SYNC on one of two playing
    /// decks makes the other master. Else the deck playing; with both
    /// playing it stays the one that started first, and when it stops the
    /// other takes over. True when it changed.
    fn pick_master_deck(&mut self) -> bool {
        let playing =
            |d: &Deck| d.c.play.get_bool() && d.track.as_ref().is_some_and(|t| t.bpm > 0.0);
        let master = self
            .sync_leader
            .filter(|&k| playing(&self.decks[k]))
            .or(self.link_master.filter(|&k| playing(&self.decks[k])))
            .or_else(|| (0..NUM_DECKS).find(|&i| playing(&self.decks[i])));
        let changed = master != self.link_master;
        self.link_master = master;
        self.link
            .c
            .master_deck
            .set(master.map_or(0.0, |k| k as f64 + 1.0));
        changed
    }

    /// Makes Link follow the master deck: the session takes its tempo and
    /// beat, and other apps follow. With no deck playing, the session keeps
    /// its last tempo.
    fn lead_link(&mut self, m: Moment, changed: bool) {
        let Some(k) = self.link_master else { return };
        let d = &self.decks[k];
        let Some(track) = &d.track else { return };
        let tempo = d.effective_bpm();
        let beat = track.beat_at(d.seconds());
        let looping = d.c.loop_enabled.get_bool() && d.loop_end > d.loop_start;
        let loop_beats = looping.then(|| track.beat_at(d.loop_end) - track.beat_at(d.loop_start));
        let off_beat = link_off_beat(beat, m.beat, self.link.quantum(), loop_beats);
        let align = changed || m.just_enabled || off_beat;
        if align || (tempo - m.tempo).abs() > 1e-6 {
            self.link.lead(tempo, align.then_some(beat));
        }
    }

    /// Publishes the master deck's beat and tempo as this buffer is heard,
    /// for MIDI clock out (see [`crate::midi_clock`]).
    fn publish_beat_clock(&mut self, external: Option<Leader>) {
        let heard_at = self.link.heard_at;
        // Following Link or a clock, the clock out passes that on.
        if let Some(e) = external {
            let tempo = if e.moving { e.bpm } else { 0.0 };
            self.beat_clock.publish(heard_at, e.beat, tempo);
            return;
        }
        let now = self.link_master.and_then(|k| {
            let d = &self.decks[k];
            let track = d.track.as_ref()?;
            Some((track.beat_at(d.seconds()), d.effective_bpm()))
        });
        match now {
            Some((beat, tempo)) if tempo > 0.0 => self.beat_clock.publish(heard_at, beat, tempo),
            _ => self.beat_clock.publish(heard_at, 0.0, 0.0),
        }
    }

    /// The leader from outside the decks the source names, as this buffer
    /// is heard: the Link session (while Link is on) or the clock coming
    /// in (while it comes). None for Deck, or when there is none, and the
    /// decks follow each other as usual.
    fn external_leader(&self, source: LeaderSource, link: Option<Moment>) -> Option<Leader> {
        match source {
            LeaderSource::Deck => None,
            LeaderSource::Link => link.map(|m| Leader {
                bpm: m.tempo,
                beat: m.beat,
                moving: true,
                nudged: false,
                id: usize::MAX,
                deck: None,
                bars: true,
            }),
            LeaderSource::Clock => {
                let r = self.clock_in.read()?;
                let heard_at = self.link.heard_at as f64;
                if heard_at - r.at.heard_at > crate::clock_in::STALE {
                    return None;
                }
                Some(Leader {
                    bpm: r.at.tempo,
                    beat: r.at.beat_at(heard_at),
                    moving: r.running,
                    nudged: false,
                    id: usize::MAX - 1,
                    deck: None,
                    bars: r.running,
                })
            }
        }
    }

    /// The clock coming in, for [`crate::midi_clock::start`].
    pub(crate) fn clock_in(&self) -> Arc<crate::clock_in::ClockIn> {
        self.clock_in.clone()
    }

    /// The master deck's beat clock, for [`crate::midi_clock::start`].
    pub(crate) fn beat_clock(&self) -> Arc<crate::midi_clock::BeatClock> {
        self.beat_clock.clone()
    }

    /// Where each deck is, for smooth drawing; updated every buffer.
    /// The plugin host's link to the effect slots, for
    /// [`crate::plugins::PluginHost::start`]; there is one, taken once.
    pub fn take_plugin_link(&mut self) -> Option<crate::effects::PluginLink> {
        self.fx.take_plugin_link()
    }

    /// Each instrument's hardware synth MIDI thread's queues, for
    /// [`crate::hardware_synth::start`]; taken once.
    pub fn take_hardware_links(&mut self) -> Option<Vec<crate::hardware_synth::HardwareLink>> {
        self.fx.take_hardware_links()
    }

    /// The app's handle to each instrument's guitar capture and cabinet.
    pub fn guitars(&self) -> Vec<crate::guitar::Guitar> {
        crate::inputs::INSTRUMENTS
            .iter()
            .map(|&i| {
                self.inputs[i]
                    .guitar_handle()
                    .expect("every instrument input has a guitar rig")
            })
            .collect()
    }

    /// What deck `d` shows in its scope while it plays a Session track.
    pub fn session_view(&self, d: usize) -> std::sync::Arc<crate::effects::InstrumentView> {
        self.fx.session_view(d)
    }

    /// What instrument `n` plays, for its deck to show.
    pub fn instrument_view(&self, n: usize) -> std::sync::Arc<crate::effects::InstrumentView> {
        self.fx.instrument_view(n)
    }

    /// Where notes for instrument `n` come in; taken once.
    pub fn take_note_input(&mut self, n: usize) -> Option<crate::effects::NoteInput> {
        self.fx.take_note_input(n)
    }

    /// Stops every playing deck, where it is.
    pub(crate) fn pause_decks(&mut self) {
        for d in &mut self.decks {
            d.previewing = None;
            d.hotcue_hold = None;
            d.c.play.set_bool(false);
        }
    }

    pub fn visual_positions(&self) -> Arc<VisualPositions> {
        self.visual.clone()
    }

    /// Renders one buffer of interleaved audio with `channels` channels. With
    /// four or more channels, channels 3 and 4 carry the headphone mix.
    /// Gapless playback: a deck with a `play_next` deck reads on past its
    /// track's end into that deck's track. In the buffer where its track
    /// ends it plays on into the next track to the end of the buffer, and
    /// the next deck takes over from there (see [`Self::hand_over`]), so
    /// the two join with neither a gap nor an overlap. (A UI timer can only
    /// start the next deck to within a screen frame.)
    fn start_gapless(&mut self, frames: usize) {
        let out_rate = self.sample_rate;
        for d in &mut self.decks {
            d.join_after = None;
            // Reads before the start hear the track before only just after
            // it ended.
            if !(d.c.play.get_bool() && d.pos < JOIN_SECONDS * d.source_rate()) {
                d.join_before = None;
            }
        }
        for i in 0..NUM_DECKS {
            let next = self.decks[i].c.play_next.get().round() as usize;
            let Some(j) = next.checked_sub(1).filter(|&j| j < NUM_DECKS && j != i) else {
                continue;
            };
            if self.decks[j].audio.is_none() || self.decks[j].c.play.get_bool() {
                continue;
            }
            let a = &mut self.decks[i];
            let Some(len) = a.audio.as_ref().map(|x| x.len() as f64) else {
                continue;
            };
            let looping = a.c.loop_enabled.get_bool() && a.loop_end > a.loop_start;
            if !a.c.play.get_bool() || looping || a.velocity <= 0.0 {
                continue;
            }
            a.join_after = Some(j);
            let step = a.velocity * a.source_rate() / out_rate;
            if a.pos + step * frames as f64 >= len {
                a.c.play_next.set(0.0);
                a.hand_over = Some(j);
            }
        }
    }

    /// The other half of [`Self::start_gapless`]: deck `i` has played past
    /// its track's end into deck `j`'s, which starts where it got to, with
    /// the time-stretcher's state if it was in use, so even a key-locked
    /// deck carries on without a seam.
    /// Returns whether deck `i`'s track has ended.
    fn hand_over(&mut self, i: usize, j: usize) -> bool {
        let (a_len, a_rate, at) = {
            let a = &self.decks[i];
            let Some(audio) = a.audio.as_ref() else {
                return true;
            };
            (
                audio.len() as f64,
                a.source_rate(),
                Arc::as_ptr(audio) as usize,
            )
        };
        let [a, b] = self.decks.get_disjoint_mut([i, j]).expect("two decks");
        a.hand_over = None;
        let past = a.pos - a_len;
        if past < 0.0 {
            // It slowed down and didn't get there after all.
            a.c.play_next.set((j + 1) as f64);
            return false;
        }
        a.pos = a_len;
        if b.audio.is_none() || b.c.play.get_bool() {
            return true;
        }
        let scale = b.source_rate() / a_rate;
        b.pos = (past * scale).max(0.0);
        if a.shifter.is_active() {
            std::mem::swap(&mut a.shifter, &mut b.shifter);
            b.shifter.carry_over(a_len, scale);
            a.shifter.stop();
        }
        b.join_before = Some((i, at));
        b.c.play.set_bool(true);
        true
    }

    /// Copies each deck's and the sampler's output for this buffer into its
    /// pair of `out` (after the mixes), as late as the limiter makes the
    /// master when `delayed` (else at once, for an external mixer, where
    /// there is no master to keep in step with), through the soft clipper;
    /// channels past the last pair are cleared.
    fn write_taps(
        &mut self,
        taps: &[Vec<[f32; 2]>],
        out: &mut [f32],
        channels: usize,
        frames: usize,
        delayed: bool,
    ) {
        let pairs = ((channels - MIX_CHANNELS) / 2).min(TAP_SOURCES);
        for (k, (line, tap)) in self.tap_delay.iter_mut().zip(taps).take(pairs).enumerate() {
            let tap = &tap[..frames];
            let at = MIX_CHANNELS + 2 * k;
            if !delayed {
                for (o, v) in out.chunks_exact_mut(channels).zip(tap) {
                    o[at] = soft_clip(v[0]);
                    o[at + 1] = soft_clip(v[1]);
                }
                continue;
            }
            let late = line.len();
            for (f, o) in out.chunks_exact_mut(channels).enumerate() {
                let v = if f < late { line[f] } else { tap[f - late] };
                o[at] = soft_clip(v[0]);
                o[at + 1] = soft_clip(v[1]);
            }
            // Keep the last `late` frames of what was waiting and this buffer.
            if frames >= late {
                line.copy_from_slice(&tap[frames - late..]);
            } else {
                line.rotate_left(frames);
                line[late - frames..].copy_from_slice(tap);
            }
        }
        let end = MIX_CHANNELS + 2 * pairs;
        if end < channels {
            for o in out.chunks_exact_mut(channels) {
                o[end..].fill(0.0);
            }
        }
    }

    pub fn process(&mut self, out: &mut [f32], channels: usize) {
        let channels = channels.max(1);
        let frames = out.len() / channels;
        if frames == 0 {
            return;
        }
        if frames > BLOCK {
            // Longer buffers than the mix's blocks are rare: play them in parts.
            for part in out.chunks_mut(BLOCK * channels) {
                self.process(part, channels);
            }
            return;
        }
        crate::dsp::flush_denormals();
        let dt = frames as f64 / self.sample_rate;
        // Positions published below are where the decks are at the end of
        // this buffer, which starts playing after the current one.
        let buffer_end = Instant::now() + Duration::from_secs_f64(dt);
        self.apply_commands();
        self.eject();
        self.live_inputs();
        // Timecode is read before the decks take their controls, so the
        // record moves the deck in the buffer it was heard in.
        for d in &mut self.decks {
            d.vinyl.decode(frames);
        }
        self.remix_decks();
        for d in &mut self.decks {
            d.change_rate_range();
        }
        let link = self.link.begin(frames, self.sample_rate);
        self.sync(link);
        let before = self.decks.each_ref().map(|d| d.pos);
        let clock = self.clock;
        for (deck, d) in self.decks.iter_mut().enumerate() {
            d.clock = clock;
            d.reset_rate(dt);
            d.handle_controls();
            d.c.speed.set(d.speed());
            if let (Some((edit, seconds)), Some(track)) = (d.grid_edit.take(), &d.track) {
                let _ = self.returned.push(Returned::GridEdit {
                    deck,
                    track: track.clone(),
                    edit,
                    seconds,
                });
            }
        }
        self.resolve_hotcue_launches();
        let moved = std::array::from_fn(|deck| {
            let d = &self.decks[deck];
            if d.pos != before[deck] {
                Move::Jump
            } else if !d.was_playing && d.c.play.get_bool() {
                Move::Start
            } else {
                Move::None
            }
        });
        self.land_in_phase(moved);
        self.start_gapless(frames);
        // The audio each deck's own joins on to, for this buffer.
        let joins: [Joins; NUM_DECKS] = std::array::from_fn(|i| {
            let d = &self.decks[i];
            let before = d.join_before.and_then(|(k, at)| {
                self.decks[k]
                    .audio
                    .clone()
                    .filter(|a| Arc::as_ptr(a) as usize == at)
            });
            (
                before,
                d.join_after.and_then(|k| self.decks[k].audio.clone()),
            )
        });
        self.update_color_fx();
        self.samplers.update();
        self.loopers.update();
        self.preview.update();
        // Tempo-synced effects on the main mix follow the first playing deck.
        let main_deck = self
            .decks
            .iter()
            .position(|d| d.c.play.get_bool() && d.track.as_ref().is_some_and(|t| t.bpm > 0.0))
            .unwrap_or(0);
        let main_beat = self.decks[main_deck].beat_seconds();
        // Gates, LFOs and rolls lock to each playing deck's beat grid; on a
        // stopped deck they run free rather than freeze.
        let grid = |d: &Deck| {
            d.track
                .as_ref()
                .filter(|t| t.bpm > 0.0 && d.c.play.get_bool())
                .map(|t| t.beat_at(d.seconds()))
        };
        self.fx.set_beats(std::array::from_fn(|t| {
            if t < MAIN {
                grid(&self.decks[t])
            } else if t == MAIN {
                grid(&self.decks[main_deck])
            } else {
                None
            }
        }));
        // The Resonator rings in each deck's key as it plays now.
        let tonic = |d: &Deck| Key::from_mixxx_number(d.c.key.get()).map(|k| k.tonic);
        self.fx.set_tonics(std::array::from_fn(|t| {
            if t < MAIN {
                tonic(&self.decks[t])
            } else if t == MAIN {
                tonic(&self.decks[main_deck])
            } else {
                None
            }
        }));
        // The Remix deck follows its source deck's grid, else the main mix's.
        if let Some(r) = self.remix_deck() {
            let c = &self.remix_controls[r];
            let follow = match remix::source(c.source.get()) {
                Some(Source::Deck(k)) if k != r => k,
                _ => main_deck,
            };
            let d = &self.decks[follow];
            self.remix.prepare(c, d.beat_seconds(), grid(d));
        }
        let main_transport = self.decks[main_deck].transport();
        self.fx.set_transport(std::array::from_fn(|t| {
            if t >= MAIN {
                main_transport
            } else {
                self.decks[t].transport()
            }
        }));
        self.fx.prepare(
            std::array::from_fn(|t| {
                if t >= MAIN {
                    main_beat
                } else {
                    self.decks[t].beat_seconds()
                }
            }),
            self.clock,
        );
        debug_assert_eq!(TARGETS, NUM_DECKS + 1 + NUM_INPUTS);
        // The input each deck plays instead of a track, if any: that input's
        // own channel is quiet meanwhile.
        let source_on: [usize; NUM_DECKS] = std::array::from_fn(|i| {
            let d = &self.decks[i];
            if d.track.is_none() && !self.grooves[i].enabled() && !self.loopers.loopers[i].enabled()
            {
                d.live_input()
            } else {
                0
            }
        });
        // 1 + the input each deck plays on its own (the Session's
        // `SESSION_LIVE` too), 0 for none or the Mixer.
        let live_on = source_on.map(|v| crate::inputs::live_input_source(v).map_or(0, |i| i + 1));
        // Decks playing one Session track each, from the Session's lanes,
        // and the track each wants (the Session gets the wish with this
        // buffer and plays it from the next).
        let lane_on = source_on.map(|v| v == SESSION_TRACK_LIVE);
        let wants: [Option<usize>; NUM_DECKS] = std::array::from_fn(|i| {
            let t = self.decks[i].c.session_track.get().round() as usize;
            (lane_on[i] && t > 0).then(|| t - 1)
        });
        self.inputs[SESSION].want_lanes(wants);
        // Decks playing the Mixer: the auxiliary channels summed, each
        // strip at its own level (one deck at a time, see `live_inputs`).
        let mixer_on = source_on.map(|v| v == MIXER);
        // Decks playing their Looper, and the input each plays through
        // (0 for the main mix, which it only records).
        let looper_on: [bool; NUM_DECKS] = std::array::from_fn(|i| {
            self.loopers.loopers[i].active() && self.decks[i].track.is_none()
        });
        let looper_in: [usize; NUM_DECKS] = std::array::from_fn(|i| {
            if looper_on[i] {
                self.loopers.loopers[i].input()
            } else {
                0
            }
        });
        let master_key = self
            .link_master
            .and_then(|k| Key::from_mixxx_number(self.decks[k].c.key.get()));
        // The instrument plugin gets its block now and plays while the decks
        // are worked out below; the inputs render once that is done.
        self.fx.set_heard_at(self.link.heard_at);
        // A deck's KEYBOARD pads play the instrument it plays, or the first
        // one while it plays none.
        let pads_play: [usize; NUM_DECKS] =
            std::array::from_fn(|d| match live_on[d].checked_sub(1) {
                Some(i) if crate::inputs::instrument_number(i).is_some() => i,
                _ => INSTRUMENT,
            });
        for (d, &p) in self.decks.iter_mut().zip(&pads_play) {
            d.pads_instrument = crate::inputs::instrument_number(p).unwrap_or(0);
        }
        for f in &self.face_scales {
            f.update(master_key);
        }
        for (i, input) in self.inputs.iter_mut().enumerate() {
            input.set_master_key(master_key);
            input.set_pad_decks(pads_play.map(|p| p == i));
            let on_deck = live_on.contains(&(i + 1)) || looper_in.contains(&(i + 1));
            input.start(frames, &mut self.fx, input_target(i), on_deck);
        }
        let duck = self.ducker.settings();

        let mut x = self.master.crossfader.get() as f32;
        if self.master.xfader_reverse.get_bool() {
            x = -x;
        }
        let sides = xfader_gains(
            x,
            self.master.xfader_shape.get() as u8,
            self.master.xfader_cut_in.get() as f32,
        );
        // Each deck follows the side it is assigned to; thru decks skip the
        // crossfader, and so does every deck while it is switched off.
        let xfader_on =
            self.master.xfader_enabled.get_bool() || self.master.autodj_enabled.get_bool();
        // A hardware mixer does the mixing: each deck goes out on its own at
        // full level, and openDJ's mixer (EQ, filter, faders, crossfader,
        // cue, master effects and limiter) stands aside.
        let external = self.master.external_mixer.get_bool();
        let xfade_target: [f32; NUM_DECKS] =
            std::array::from_fn(|i| match self.decks[i].c.orientation.get().round() as i32 {
                _ if !xfader_on || external => 1.0,
                0 => sides[0],
                2 => sides[1],
                _ => 1.0,
            });
        let master_target = self.master.gain.get() as f32;
        // Recording or on air (either tap copying), the limiter keeps true
        // peaks under the air ceiling (-1 dBTP), where lossy encoders don't
        // clip; otherwise under -0.5 dB.
        let ceiling = if self.record.is_active() || self.broadcast.is_active() {
            10f32
                .powf(self.master.air_ceiling.get() as f32 / 20.0)
                .min(LIMIT_CEILING)
        } else {
            LIMIT_CEILING
        };
        if ceiling != self.limiter.ceiling() {
            self.limiter.set_ceiling(ceiling);
        }
        for (eq, c) in self.room_eq.iter_mut().zip(&self.room_eq_controls) {
            let (on, bands) = c.read();
            eq.set(on, &bands);
        }
        // The main Room EQ coming in, the recording's limiter takes over
        // where the main one is, so the recording runs on without a seam.
        // Going out, the two run on until the main one, which may have
        // been holding a boost down, has come back to where the other is;
        // then it takes over the other's state, and the main output and
        // the recording are one again.
        let settling =
            self.rec_split && (self.limiter.gain() - self.rec_limiter.gain()).abs() > 1e-4;
        let split = (self.room_eq[0].is_active() || settling) && !external;
        if split && !self.rec_split {
            self.rec_limiter.copy_state_from(&self.limiter);
        } else if !split && self.rec_split {
            self.limiter.copy_state_from(&self.rec_limiter);
        }
        self.rec_split = split;
        self.rec_limiter.set_ceiling(ceiling);
        let auto_gain_on = self.master.auto_gain.get_bool();
        let auto_gain_target = self.master.auto_gain_target.get() as f32;
        let balance_target = self.master.balance.get() as f32;
        let head_gain = self.master.head_gain.get() as f32;
        // headMix: -1 = cue only, +1 = main only. Constant power, as in
        // Mixxx, so the centre plays both equally loud.
        let mix = (self.master.head_mix.get() as f32 + 1.0) * std::f32::consts::FRAC_PI_4;
        let (cue_mix, main_mix) = (mix.cos(), mix.sin());
        let booth_gain = self.master.booth_gain.get() as f32;
        let head_split = self.master.head_split.get_bool();
        let tone = self.master.test_tone.get().round() as u8;
        // Deck and sampler outputs, only when the buffer has their channels:
        // otherwise none of the tap work below runs.
        let tap = (channels > MIX_CHANNELS).then(|| {
            if external {
                DeckTap::PreFader
            } else {
                DeckTap::from_value(self.master.deck_tap.get())
            }
        });
        if tone == 0 {
            self.tone_frame = 0;
        }

        struct Plan {
            moving: bool,
            /// Speed at the start and end of the buffer.
            velocity: (f64, f64),
            /// Source frames per output frame at normal speed.
            ratio: f64,
            /// How far the slip position moves this buffer, in source frames.
            slip_step: f64,
            loop_frames: Option<(f64, f64)>,
            eq_from: [f32; 3],
            eq_to: [f32; 3],
            pre: (f32, f32),
            /// The live input's trim (linear) and balance.
            live_trim: (f32, f32),
            live_pan: (f32, f32),
            quick: (f32, f32),
            vol: (f32, f32),
            xf: (f32, f32),
            pfl: bool,
            /// The metronome is on and the deck has a grid: source frames
            /// per second, to find the beat at the play position.
            metronome: Option<f64>,
            /// This buffer's audio is in the deck's `shifted` buffer.
            shifted: bool,
            /// The deck goes into or out of the time-stretcher this buffer.
            shift_fade: Option<ShiftFade>,
            /// Dragging a scrolling waveform: fast passes are softened.
            scrub: bool,
            /// Stem gains at the start and end of the buffer, when the deck
            /// plays stems.
            stems: Option<([f32; MAX_STEMS], [f32; MAX_STEMS])>,
            /// The crossfade to high-quality stems at the start and end.
            stem_upgrade: (f32, f32),
            /// What each stem sends into the stem effect at the start and
            /// end, while any does.
            stem_send: Option<([f32; MAX_STEMS], [f32; MAX_STEMS])>,
            /// The stem effect plays this buffer (sent to, or ringing on).
            stem_fx: bool,
        }
        let plans: [Plan; NUM_DECKS] = std::array::from_fn(|i| {
            let d = &mut self.decks[i];
            let sr = d.source_rate();
            let eq_to = std::array::from_fn(|k| {
                if external {
                    1.0
                } else if d.c.eq_kill[k].get_bool() {
                    0.0
                } else {
                    d.c.eq[k].get() as f32
                }
            });
            let beat = d.beat_seconds();
            d.filter
                .prepare(d.c.cfx_preset.get(), d.c.filter.get(), beat);
            let k = d.c.sculpt.each_ref().map(|c| c.get());
            d.sculpt.set(k[0], k[1], k[2], k[3]);
            let loop_frames = (d.c.loop_enabled.get_bool() && d.loop_end > d.loop_start)
                .then_some((d.loop_start * sr, d.loop_end * sr));
            let target = d.target_velocity(dt);
            let ratio = sr / self.sample_rate;
            let playing = d.c.play.get_bool() && d.audio.is_some();
            let auto_target = match d.audio.as_ref().and_then(|a| a.loudness()) {
                Some(l) if auto_gain_on => l.gain(auto_gain_target, LIMIT_CEILING),
                _ => 1.0,
            };
            // A playing deck glides to a new auto gain (its analysis just
            // finished, or auto gain was switched); a stopped one jumps.
            let auto_gain = if playing {
                glide_db(d.auto_gain, auto_target, AUTO_GAIN_GLIDE_DB * dt as f32)
            } else {
                auto_target
            };
            d.auto_gain = auto_gain;
            d.c.replaygain.set(auto_gain as f64);
            // The hardware mixer has its own trim; auto gain still levels.
            let pregain = if external {
                1.0
            } else {
                d.c.pregain.get() as f32
            };
            // Mute silences the deck in the main mix; it can still be cued.
            let volume = if external {
                1.0
            } else if d.c.mute.get_bool() {
                0.0
            } else {
                d.c.volume.get() as f32
            };
            // Play and stop act at once, as in Mixxx; scratching, jog and
            // search speeds ramp across the buffer.
            let held =
                d.c.scratch2_enable.get_bool() || d.c.scrub_enable.get_bool() || d.vinyl.active();
            // Holding the overview cuts the sound at once instead of winding
            // down through what the deck was playing.
            let from = if d.c.seek_hold.get_bool() || (playing != d.was_playing && !held) {
                target
            } else {
                d.velocity
            };
            d.was_playing = playing;
            // Key lock and key shifts go through the time-stretcher while
            // playing forwards, nudges and pitch bends included; scratching,
            // searching and reverse play as a record does. At normal speed,
            // key lock alone has no work to do, so do not switch audio paths.
            // Once the stretcher is running it lingers a moment after it
            // has no work left: turning key lock off and on again then only
            // changes its transpose instead of leaving it and re-seeding it.
            let keylock = d.c.keylock.get_bool();
            let semitones = d.c.pitch.get();
            let can_shift = from > 0.0
                && target > 0.0
                && from.max(target) <= MAX_RATE
                && !held
                && d.c.rate_search.get() == 0.0;
            let at_normal_speed = (from - 1.0).abs() < 1e-6 && (target - 1.0).abs() < 1e-6;
            let needed = semitones.abs() > 1e-3 || (keylock && !at_normal_speed);
            d.shift_idle = if needed || !d.shifter.is_active() {
                0.0
            } else {
                d.shift_idle + dt
            };
            let shifting = can_shift
                && (needed || (d.shifter.is_active() && d.shift_idle < SHIFT_LINGER_SECONDS));
            // The deck was heard moving last buffer (not starting from a stop).
            let was_moving = d.velocity != 0.0 && from != 0.0;
            let was_shifting = d.shifter.is_active();
            let shift_fade_frames = (DECLICK_SECONDS * self.sample_rate).round().max(1.0) as usize;
            let mut shift_fade = None;
            let stems = d.audio.as_ref().and_then(|a| a.stems()).map(|s| &**s);
            let shown = stems.map_or(0, |s| s as *const Stems as usize);
            if shown != d.stems_shown {
                d.stems_shown = shown;
                d.c.stem_count.set(stems.map_or(0, Stems::count) as f64);
                for (k, c) in d.c.stems.iter().enumerate() {
                    let info = stems.and_then(|s| s.info.get(k));
                    c.color.set(info.map_or(-1.0, |i| i.color as f64));
                }
                d.stem_gains = [1.0; MAX_STEMS];
                // Stems that are already high quality when they turn up
                // start there.
                d.stem_upgrade = if stems
                    .and_then(Stems::ready_upgrade)
                    .is_some_and(Stems::is_complete)
                {
                    1.0
                } else {
                    0.0
                };
            }
            // High-quality stems separated from the play position outwards
            // take over a stretch at a time: crossfade to them where they
            // are there around the deck, and back ahead of a stretch they
            // haven't reached yet.
            let upgrade = match stems.and_then(Stems::ready_upgrade) {
                Some(up) => {
                    let margin = (STEM_UPGRADE_MARGIN_SECONDS * d.source_rate()) as usize;
                    let there = up.has_around(d.pos.max(0.0) as usize, margin);
                    let step = frames as f32 / (STEM_UPGRADE_SECONDS * self.sample_rate) as f32;
                    let to = if there {
                        (d.stem_upgrade + step).min(1.0)
                    } else {
                        (d.stem_upgrade - step).max(0.0)
                    };
                    (d.stem_upgrade, to)
                }
                None => (0.0, 0.0),
            };
            d.stem_upgrade = upgrade.1;
            d.stem_fx
                .prepare(d.c.stem_fx.get(), beat, d.c.stem_fx_beats.get());
            let capture = d.stem_fx.capture_seconds(beat);
            let mut send_to = [0.0f32; MAX_STEMS];
            let stem_gains = stems.map(|s| {
                // Separated drums play as kick (stem 1) and hi-hats (stem
                // 5), but stem 1 is Drums to the pads, the Stems bar and
                // controllers: muting it, or echoing it out, takes the
                // hi-hats with it. Stem 5 still mutes the hi-hats alone,
                // and each keeps its own level for the mixer's knobs.
                let drums = s.drums_split().then(|| &d.c.stems[0]);
                let to = std::array::from_fn(|k| {
                    let c = &d.c.stems[k];
                    let with_drums = drums.filter(|_| k == HIHAT_STEM);
                    let fx = c.fx.get_bool() || with_drums.is_some_and(|c| c.fx.get_bool());
                    let mute = c.mute.get_bool() || with_drums.is_some_and(|c| c.mute.get_bool());
                    if !fx {
                        d.stem_fed[k] = 0.0;
                    }
                    // Muted with its effect just switched on (an echo out
                    // in one press): it plays on until the echo holds it.
                    let held = mute && fx && !d.stem_muted[k] && d.stem_fed[k] < capture;
                    let muted = mute && !held;
                    d.stem_muted[k] = muted;
                    let gain = if muted { 0.0 } else { c.volume.get() as f32 };
                    if fx && gain > 0.0 {
                        d.stem_fed[k] += dt;
                        send_to[k] = gain;
                    }
                    gain
                });
                (d.stem_gains, to)
            });
            // The stems sent into the stem effect, gliding like the gains.
            let send_from = d.stem_send;
            d.stem_send = send_to;
            let sending = stem_gains.is_some()
                && d.audio.is_some()
                && send_from.iter().chain(&send_to).any(|&g| g > 0.0);
            let stem_send = sending.then_some((send_from, send_to));
            match &d.audio {
                Some(audio) if shifting => {
                    // The average of the speed ramp the frame loop below takes.
                    let speed = from + (target - from) * (frames + 1) as f64 / (2 * frames) as f64;
                    if d.shifted.len() < frames {
                        d.shifted.resize(frames, [0.0; 2]);
                    }
                    let transpose = transpose_factor(semitones, speed, keylock);
                    let out = &mut d.shifted[..frames];
                    match (stems, stem_gains) {
                        (Some(s), Some((from, to))) => {
                            let span = speed * ratio * frames as f64;
                            let mix = StemMix::blending(s, audio, from, to, upgrade, span);
                            d.shifter.render(
                                &mix,
                                d.pos,
                                speed,
                                ratio,
                                transpose,
                                loop_frames,
                                out,
                            );
                        }
                        _ => d.shifter.render(
                            &joined(audio, &joins[i]),
                            d.pos,
                            speed,
                            ratio,
                            transpose,
                            loop_frames,
                            out,
                        ),
                    }
                    // The stems sent into the stem effect, through their own
                    // stretcher, while there are any.
                    match (stems, stem_send) {
                        (Some(s), Some((from, to))) => {
                            if d.stem_shifted.len() < frames {
                                d.stem_shifted.resize(frames, [0.0; 2]);
                            }
                            let span = speed * ratio * frames as f64;
                            let mix = StemMix::solo(s, audio, from, to, upgrade, span);
                            d.stem_shifter.render(
                                &mix,
                                d.pos,
                                speed,
                                ratio,
                                transpose,
                                loop_frames,
                                &mut d.stem_shifted[..frames],
                            );
                        }
                        _ => d.stem_shifter.stop(),
                    }
                    // Coming into the stretcher from playing as a record
                    // (after a scratch, say): fade over from the record.
                    if !was_shifting && was_moving {
                        shift_fade = Some(ShiftFade::In(shift_fade_frames.min(frames)));
                    }
                }
                Some(audio) if was_shifting && (from != 0.0 || target != 0.0) => {
                    // Leaving the stretcher while still moving: fade from
                    // what it would have played on.
                    let n = shift_fade_frames.min(frames);
                    if d.shifted.len() < n {
                        d.shifted.resize(n, [0.0; 2]);
                    }
                    let out = &mut d.shifted[..n];
                    match (stems, stem_gains) {
                        (Some(s), Some((from, to))) => {
                            let span = d.shifter.last_step() * n as f64;
                            let mix = StemMix::blending(s, audio, from, to, upgrade, span);
                            d.shifter.render_on(&mix, d.pos, loop_frames, out);
                        }
                        _ => {
                            d.shifter
                                .render_on(&joined(audio, &joins[i]), d.pos, loop_frames, out)
                        }
                    }
                    d.shifter.stop();
                    d.stem_shifter.stop();
                    shift_fade = Some(ShiftFade::Out(n));
                }
                _ => {
                    d.shifter.stop();
                    d.stem_shifter.stop();
                }
            }
            if let Some((_, to)) = stem_gains {
                d.stem_gains = to;
            }
            // A beatjump, hotcue, seek or sync jump moved the play position:
            // fade from where the deck would have been, so it doesn't click.
            // (The time-stretcher fades its own jumps.)
            match d.expected_pos {
                Some(e) if !shifting && (d.pos - e).abs() > 0.5 => {
                    d.declick = Some(Declick::new(e, self.sample_rate));
                }
                _ if shifting => d.declick = None,
                _ => {}
            }
            Plan {
                stems: stem_gains,
                stem_upgrade: upgrade,
                stem_send,
                stem_fx: stem_send.is_some() || d.stem_fx.ringing(),
                shifted: shifting && d.audio.is_some(),
                shift_fade,
                scrub: d.c.scrub_enable.get_bool(),
                moving: d.audio.is_some() && (from != 0.0 || target != 0.0),
                velocity: (from, target),
                ratio,
                slip_step: if playing || d.slip_moving {
                    d.forward_speed() * ratio * frames as f64
                } else {
                    0.0
                },
                loop_frames,
                eq_from: d.eq_gains,
                eq_to,
                // A fast jog search plays silently; the ramp avoids clicks.
                pre: (
                    d.pregain,
                    if d.search_quiet > 0.0 {
                        0.0
                    } else {
                        pregain * auto_gain
                    },
                ),
                live_trim: (d.live_trim, 10f32.powf(d.c.live_trim.get() as f32 / 20.0)),
                live_pan: (d.live_pan, d.c.live_pan.get() as f32),
                quick: (
                    d.quick,
                    if d.c.quick_enabled.get_bool() && !external {
                        1.0
                    } else {
                        0.0
                    },
                ),
                vol: (d.volume, volume),
                xf: (self.xfade[i], xfade_target[i]),
                pfl: d.c.pfl.get_bool() && !external,
                metronome: (d.c.metronome.get_bool()
                    && d.track.as_ref().is_some_and(|t| !t.grid.is_empty()))
                .then_some(sr),
            }
        });
        // Groove Boxes render their buffer first, on the beat of the
        // leading deck (the one SYNC follows, else the first playing), else
        // Link's, else their own tempo.
        let mut groove_buf = std::mem::take(&mut self.groove_buf);
        let mut duck_buf = std::mem::take(&mut self.duck_buf);
        // The Mixer deck's own Groove Box plays while a strip takes it.
        let groove_strip = mixer_on
            .iter()
            .position(|&m| m)
            .filter(|_| self.inputs.iter().any(|inp| inp.plays_groove()));
        let groove_on: [bool; NUM_DECKS] = std::array::from_fn(|i| {
            (self.grooves[i].enabled() || groove_strip == Some(i)) && self.decks[i].track.is_none()
        });
        for g in duck_buf.iter_mut() {
            g[..frames].fill(1.0);
        }
        if groove_on.iter().any(|&on| on) {
            let (leader, leading) = self.leading_beat();
            let leader_key = leading
                .and_then(|k| Key::from_mixxx_number(self.decks[k].c.key.get()))
                .map(|k| k.tonic);
            let link_beat = link.map(|m| (m.tempo, m.beat));
            for i in (0..NUM_DECKS).filter(|&i| groove_on[i]) {
                let g = &mut self.grooves[i];
                if leader_key.is_some() {
                    g.key = leader_key;
                }
                // Unfollowed, it keeps its own tempo; half or double time
                // counts the mix's beats at half or twice the rate.
                let follow = g.c.follow.get_bool();
                let scale = g.c.tempo_scale.get().clamp(0.5, 2.0);
                let scaled = |s: Option<(f64, f64)>| {
                    s.filter(|_| follow)
                        .map(|(bpm, beat)| (bpm * scale, beat * scale))
                };
                let source = pick_source(scaled(leader), scaled(link_beat), g.c.bpm.get());
                if source.beat.is_some() {
                    // Shown, and kept for when the leader stops.
                    g.c.bpm.set(source.bpm);
                }
                g.c.following.set_bool(source.beat.is_some());
                let mut kicks = [0usize; 32];
                let mut n = 0;
                let play = self.decks[i].c.play.get_bool();
                g.render(play, source, &mut groove_buf[i][..frames], |f| {
                    if n < kicks.len() {
                        kicks[n] = f;
                        n += 1;
                    }
                });
                let target = (g.c.duck_deck.get().round() as usize).wrapping_sub(1);
                if target < NUM_DECKS && target != i {
                    let depth = 1.0 - 10f32.powf(-(g.c.duck_amount.get() as f32) / 20.0);
                    // Back up over about half a 16th.
                    let recover = 15.0 / source.bpm.max(1.0) * 0.5 * self.sample_rate;
                    let fall = (-1.0 / recover).exp() as f32;
                    let mut env = self.duck_env[target];
                    let mut k = 0;
                    for (f, gain) in duck_buf[target][..frames].iter_mut().enumerate() {
                        while k < n && kicks[k] == f {
                            env = 1.0;
                            k += 1;
                        }
                        *gain *= 1.0 - depth * env;
                        env *= fall;
                    }
                    self.duck_env[target] = env;
                }
            }
        }
        let mixing = mixer_on.contains(&true);
        // The Mixer's strips: the auxiliary inputs, and the mic if it is
        // one.
        let strips: [bool; NUM_INPUTS] =
            std::array::from_fn(|k| mixing && self.inputs[k].mixer_strip());
        let any_solo = (0..NUM_INPUTS).any(|k| strips[k] && self.inputs[k].soloed());
        // A deck playing the Mixer with the mic in it isn't ducked under
        // the mic, as the voice would duck itself.
        let unducked = mixer_on
            .iter()
            .position(|&m| m)
            .filter(|_| strips[MICROPHONE]);
        // A guitar's looper keeps to the mix's bars, as the Loopers do.
        if self.inputs.iter().any(|i| i.guitar_loop_bpm().is_some()) {
            let (leader, _) = self.leading_beat();
            let link_beat = link.map(|m| (m.tempo, m.beat));
            for input in &mut self.inputs {
                if let Some(bpm) = input.guitar_loop_bpm() {
                    input.set_guitar_tempo(crate::groove::pick_source(leader, link_beat, bpm));
                }
            }
        }
        for (i, input) in self.inputs.iter_mut().enumerate() {
            if let Some(m) = groove_strip.filter(|_| input.plays_groove()) {
                input.take_groove(&groove_buf[m][..frames]);
            }
            let on_deck = live_on.contains(&(i + 1)) || looper_in.contains(&(i + 1));
            let routing = if on_deck {
                Routing::Deck
            } else if strips[i] {
                Routing::Mixer { any_solo }
            } else if i == MICROPHONE || i == SESSION {
                // The mic talks over the music with MIC, Mixer or not; the
                // Session is a channel of its own.
                Routing::Main
            } else {
                Routing::Off
            };
            input.render(frames, &mut self.fx, input_target(i), dt as f32, routing);
        }
        let master = (self.master_gain, master_target);
        let balance = (self.balance, balance_target);

        let mut deck_peak = [[0.0f32; 2]; NUM_DECKS];
        let mut master_peak = [0.0f32; 2];
        let mut master_clip = [false; 2];
        let mut ended = [false; NUM_DECKS];
        let out_rate = self.sample_rate;
        let quick_step = fade_step(out_rate as f32);
        // The mix runs in stages over the whole buffer, so effects can work
        // a block at a time (plugin slots need that): each deck's audio up
        // to its effects, then the effects, then the mix up to the main
        // mix's effects, then those, then the rest.
        let mut deck_buf = std::mem::take(&mut self.deck_buf);
        let mut mixer_dry = std::mem::take(&mut self.mixer_dry);
        let mixer_deck = mixer_on.iter().position(|&m| m);
        let mut click_buf = std::mem::take(&mut self.click_buf);
        let mut main_buf = std::mem::take(&mut self.main_buf);
        let mut cue_buf = std::mem::take(&mut self.cue_buf);
        let mut tap_buf = std::mem::take(&mut self.tap_buf);
        // Loopers play and record on the same beat as the Groove Boxes.
        let mut looper_buf = std::mem::take(&mut self.looper_buf);
        if looper_on.iter().any(|&on| on) {
            let protected = self.protected_loaded();
            let (leader, _) = self.leading_beat();
            let link_beat = link.map(|m| (m.tempo, m.beat));
            for i in (0..NUM_DECKS).filter(|&i| looper_on[i]) {
                let l = &mut self.loopers.loopers[i];
                let source = pick_source(leader, link_beat, l.c.bpm.get());
                let input = looper_in[i]
                    .checked_sub(1)
                    .and_then(|k| self.inputs.get(k))
                    .map(|inp| &inp.raw[..frames]);
                // A protected track is never looped from the mix.
                let mix = (input.is_none() && self.last_main_len > 0 && !protected)
                    .then(|| &self.last_main[..self.last_main_len]);
                let play = self.decks[i].c.play.get_bool();
                let heard = Heard { input, mix };
                if l.render(play, source, heard, &mut looper_buf[i][..frames]) {
                    self.decks[i].c.play.set_bool(true);
                }
            }
        }
        // The Remix deck plays its source's channel after the source's EQ,
        // so it comes after every other deck in the frame loop.
        let remix_at = self.remix_deck();
        let remix_src = remix_at.and_then(|r| {
            remix::source(self.remix_controls[r].source.get()).filter(|&s| s != Source::Deck(r))
        });
        let mut order: [usize; NUM_DECKS] = std::array::from_fn(|i| i);
        if let Some(r) = remix_at {
            order[r..].rotate_left(1);
        }
        for (i, wave) in self.live_waves.iter_mut().enumerate() {
            if live_on[i] == 0
                && !lane_on[i]
                && !mixer_on[i]
                && !groove_on[i]
                && !looper_on[i]
                && remix_at != Some(i)
            {
                wave.idle();
            }
        }
        for f in 0..frames {
            let r = (f + 1) as f32 / frames as f32;
            let lerp = |(a, b): (f32, f32)| a + (b - a) * r;
            for &i in &order {
                let d = &mut self.decks[i];
                let p = &plans[i];
                let mut s = [0.0f32; 2];
                let mut send = [0.0f32; 2];
                if p.moving && !ended[i] {
                    let audio = d.audio.as_ref().unwrap();
                    let (v0, v1) = p.velocity;
                    // Ramp the speed across the buffer so scratching does not zip.
                    let v = v0 + (v1 - v0) * r as f64;
                    let source = |pos: f64| match (p.stems, audio.stems()) {
                        (Some((from, to)), Some(stems)) => {
                            let gains = std::array::from_fn(|k| from[k] + (to[k] - from[k]) * r);
                            let (u0, u1) = p.stem_upgrade;
                            let w = u0 + (u1 - u0) * r;
                            read(
                                &StemMix::blending(stems, audio, gains, gains, (w, w), 1.0),
                                pos,
                            )
                        }
                        _ => read(&joined(audio, &joins[i]), pos),
                    };
                    s = if p.shifted {
                        d.shifted[f]
                    } else {
                        source(d.pos)
                    };
                    if let (Some((from, to)), Some(stems)) = (p.stem_send, audio.stems()) {
                        send = if p.shifted {
                            d.stem_shifted[f]
                        } else {
                            let w = std::array::from_fn(|k| from[k] + (to[k] - from[k]) * r);
                            let (u0, u1) = p.stem_upgrade;
                            let u = u0 + (u1 - u0) * r;
                            read(&StemMix::solo(stems, audio, w, w, (u, u), 1.0), d.pos)
                        };
                    }
                    match p.shift_fade {
                        Some(ShiftFade::In(n)) if f < n => {
                            s = crossfade(source(d.pos), s, (f + 1) as f32 / n as f32);
                        }
                        // `shifted` holds what the stretcher would have played on.
                        Some(ShiftFade::Out(n)) if f < n => {
                            s = crossfade(d.shifted[f], s, (f + 1) as f32 / n as f32);
                        }
                        _ => {}
                    }
                    let step = v * p.ratio;
                    if let Some(dc) = &mut d.declick {
                        s = dc.mix(s, source(dc.pos));
                        dc.pos += step;
                        if dc.left == 0 {
                            d.declick = None;
                        }
                    }
                    if p.scrub {
                        s = soften_scrub(s, v.abs(), out_rate, &mut d.scrub_tone);
                    }
                    // Near a standstill the sound fades with the speed, so
                    // touching the platter, holding it, and a scratch
                    // settling to a stop don't click on the held sample.
                    let g = slow_gain(v);
                    if g < 1.0 {
                        s = [s[0] * g, s[1] * g];
                        send = [send[0] * g, send[1] * g];
                    }
                    let before = d.pos;
                    d.pos += step;
                    if let Some((a, b)) = p.loop_frames {
                        let unwrapped = d.pos;
                        if v > 0.0 && d.pos >= b {
                            d.pos -= b - a;
                        } else if v < 0.0 && d.pos < a && before >= a {
                            d.pos += b - a;
                        }
                        // The loop wrapped: fade from the audio running on
                        // past its end (or before its start, in reverse).
                        if d.pos != unwrapped && !p.shifted {
                            d.declick = Some(Declick::new(unwrapped, out_rate));
                        }
                    }
                    let len = audio.len() as f64;
                    // Handing over, it plays on into the next track.
                    if d.pos >= len && d.hand_over.is_none() {
                        d.pos = len;
                        ended[i] = true;
                    } else if d.pos < 0.0 {
                        d.pos = 0.0;
                    }
                }
                if p.stem_fx {
                    let wet = d.stem_fx.process(send, p.stem_send.is_some() && p.moving);
                    s[0] += wet[0];
                    s[1] += wet[1];
                }
                if groove_on[i] {
                    s = groove_buf[i][f];
                }
                if looper_on[i] {
                    s = looper_buf[i][f];
                }
                // A record played through: the input in place of the track.
                if let Some(pass) = d.vinyl.passing() {
                    s = pass[f];
                }
                if remix_at == Some(i) {
                    let x = match remix_src {
                        Some(Source::Deck(k)) => deck_buf[k][f],
                        Some(Source::Input(k)) => self.inputs[k].raw[f],
                        None => [0.0; 2],
                    };
                    s = self.remix.play(x);
                    // Insert: the source is heard only through the Remix deck.
                    if let (true, Some(Source::Deck(k))) = (self.remix.insert(), remix_src) {
                        deck_buf[k][f] = [0.0; 2];
                    }
                }
                // The Mixer's strips with FX off, kept apart (see below).
                let mut dry = None;
                if live_on[i] > 0 || mixer_on[i] || lane_on[i] {
                    let x = if lane_on[i] {
                        self.inputs[SESSION].lanes[i]
                            .get(f)
                            .copied()
                            .unwrap_or([0.0; 2])
                    } else if mixer_on[i] {
                        // The strips after their trim, effects, pan and
                        // fader: the deck's own trim, EQ, filter and fader
                        // act on the sums, the Mixer's master; its effect
                        // units only on the strips with FX on.
                        let mut sums = [[0.0f32; 2]; 2];
                        for inp in self.inputs.iter().filter(|inp| inp.in_mixer) {
                            let g = lerp(inp.level_ramp);
                            let sum = &mut sums[usize::from(!inp.through_fx())];
                            sum[0] += inp.buf[f][0] * g;
                            sum[1] += inp.buf[f][1] * g;
                        }
                        dry = Some(sums[1]);
                        sums[0]
                    } else {
                        self.inputs[live_on[i] - 1].raw[f]
                    };
                    d.auto_trim.listen(x);
                    let [l, r] = live_balance(lerp(p.live_pan));
                    let t = lerp(p.live_trim);
                    s = [x[0] * t * l, x[1] * t * r];
                    dry = dry.map(|x| [x[0] * t * l, x[1] * t * r]);
                }
                let gains = std::array::from_fn(|k| p.eq_from[k] + (p.eq_to[k] - p.eq_from[k]) * r);
                let pre = lerp(p.pre);
                s = [s[0] * pre, s[1] * pre];
                let dry = dry.map(|x| [x[0] * pre, x[1] * pre]);
                // A live deck's sound for its waveform, after the trim and
                // before the EQ, as a track's waveform shows the track.
                if live_on[i] > 0
                    || lane_on[i]
                    || mixer_on[i]
                    || groove_on[i]
                    || looper_on[i]
                    || remix_at == Some(i)
                {
                    let heard = dry.map_or(s, |x| [s[0] + x[0], s[1] + x[1]]);
                    self.live_waves[i].push(heard);
                }
                if tap == Some(DeckTap::Clean) {
                    tap_buf[i][f] = dry.map_or(s, |x| [s[0] + x[0], s[1] + x[1]]);
                }
                // Bypass fades at the effects' fixed rate, not over the
                // buffer, so a short buffer doesn't click.
                let q = fade(p.quick.0, p.quick.1, (f + 1) as f32 * quick_step);
                s = d.eq.process(s, gains);
                let filtered = d.filter.process(s);
                for c in 0..2 {
                    s[c] += (filtered[c] - s[c]) * q;
                }
                if !external {
                    s = d.sculpt.process(s);
                }
                if live_on[i] > 0 || lane_on[i] || mixer_on[i] || looper_on[i] {
                    s = d.live_limiter.process(s);
                }
                if let Some(x) = dry {
                    mixer_dry[f] = d.dry.process(x, gains, q, !external);
                }
                deck_buf[i][f] = s;
                click_buf[i][f] = 0.0;
                if let Some(sr) = p.metronome {
                    let c = metronome(d, sr, p.moving, out_rate);
                    click_buf[i][f] = c;
                }
            }
        }
        for (i, buf) in deck_buf.iter().enumerate() {
            if live_on[i] == SESSION_TRACK_LIVE {
                self.fx.show_session_deck(i, Some(&buf[..frames]), false);
            }
        }
        {
            // All decks at once, so their plugins work side by side.
            let mut blocks: [(usize, &mut [[f32; 2]]); NUM_DECKS] = {
                let mut bufs = deck_buf.iter_mut();
                std::array::from_fn(|i| (i, &mut bufs.next().expect("a buffer per deck")[..frames]))
            };
            self.fx.process_blocks(&mut blocks);
        }
        // A deck playing one Session track shows it in its scope, after
        // its effects when that's what the scope follows.
        for (i, buf) in deck_buf.iter().enumerate() {
            let session = live_on[i] == SESSION_TRACK_LIVE;
            self.fx
                .show_session_deck(i, session.then(|| &buf[..frames]), true);
        }
        // Each instrument's scope can follow its deck after the effects.
        for (n, &input) in INSTRUMENTS.iter().enumerate() {
            if let Some(i) = (0..NUM_DECKS).find(|&i| live_on[i] == input + 1) {
                self.fx.show_instrument_deck(n, &deck_buf[i][..frames]);
            }
        }
        let preview_main = self.preview.on_main();
        // The Mixer's dry strips join its deck after the deck's effects.
        if let Some(m) = mixer_deck {
            for (d, x) in deck_buf[m][..frames].iter_mut().zip(&mixer_dry) {
                *d = [d[0] + x[0], d[1] + x[1]];
            }
        }
        for f in 0..frames {
            let r = (f + 1) as f32 / frames as f32;
            let lerp = |(a, b): (f32, f32)| a + (b - a) * r;
            let mut main = [0.0f32; 2];
            // The deck playing the Mixer with the mic in it (`unducked`).
            let mut keep = [0.0f32; 2];
            let mut cue = [0.0f32; 2];
            for i in 0..NUM_DECKS {
                let p = &plans[i];
                let c = click_buf[i][f];
                let s = [deck_buf[i][f][0] + c, deck_buf[i][f][1] + c];
                for c in 0..2 {
                    deck_peak[i][c] = deck_peak[i][c].max(s[c].abs());
                }
                if p.pfl {
                    cue[0] += s[0];
                    cue[1] += s[1];
                }
                if external {
                    continue;
                }
                let g = lerp(p.vol) * lerp(p.xf) * duck_buf[i][f];
                let to = if unducked == Some(i) {
                    &mut keep
                } else {
                    &mut main
                };
                to[0] += s[0] * g;
                to[1] += s[1] * g;
                // Pre-fader outputs are this deck's `deck_buf` and click,
                // copied in `write_taps`.
                if tap == Some(DeckTap::PostFader) {
                    tap_buf[i][f] = [s[0] * g, s[1] * g];
                }
            }
            // The preview player is for the headphones only, unless the
            // Mixed Set Editor plays a recording back through the main mix.
            let preview = self.preview.next();
            cue[0] += preview[0];
            cue[1] += preview[1];
            if preview_main && !external {
                main[0] += preview[0];
                main[1] += preview[1];
            }
            let samples = self.samplers.next();
            if !external {
                main[0] += samples[0];
                main[1] += samples[1];
            }
            if tap.is_some() {
                tap_buf[NUM_DECKS][f] = samples;
            }
            // The auxiliary input joins the music; the microphone is added
            // after the main mix's effects, which leave the voice alone, and
            // the music ducks under it.
            let mic = &self.inputs[MICROPHONE];
            let m = mic.buf[f];
            let gm = lerp(mic.level_ramp);
            // With an external mixer, the main mix holds only the inputs
            // (the mixer's record out on Aux), for recording and going on
            // air; the mic is the mixer's.
            let ducked = if external {
                1.0
            } else {
                self.ducker.next(duck, mic.live && gm > 0.0, m)
            };
            // The auxiliary inputs, the instrument and the Session play
            // with the music.
            for input in INSTRUMENTS.into_iter().chain([SESSION]).chain(AUXILIARIES) {
                let inp = &self.inputs[input];
                let a = inp.buf[f];
                // A Mixer strip is in its deck's sound instead.
                let ga = if inp.in_mixer {
                    0.0
                } else {
                    lerp(inp.level_ramp)
                };
                for c in 0..2 {
                    main[c] += a[c] * ga;
                }
                if inp.pfl {
                    cue[0] += a[0];
                    cue[1] += a[1];
                }
                // The Session's tracks cued on their own strips.
                if let Some(c) = inp.session_cue.get(f) {
                    cue[0] += c[0];
                    cue[1] += c[1];
                }
            }
            for (v, k) in main.iter_mut().zip(keep) {
                *v = *v * ducked + k;
            }
            // Post-fader, the outputs duck with the music, so they still add
            // up to the main mix.
            if tap == Some(DeckTap::PostFader) {
                for t in tap_buf.iter_mut() {
                    t[f] = t[f].map(|v| v * ducked);
                }
            }
            main_buf[f] = main;
            cue_buf[f] = cue;
        }
        if !external {
            self.fx.process_block(MAIN, &mut main_buf[..frames]);
        }
        for f in 0..frames {
            let r = (f + 1) as f32 / frames as f32;
            let lerp = |(a, b): (f32, f32)| a + (b - a) * r;
            let mut main = main_buf[f];
            let mut cue = cue_buf[f];
            if external {
                // Nothing on master and booth; the headphones keep the
                // preview player and the test tone.
                if tone == 2 {
                    let t = test_tone(self.tone_frame, out_rate);
                    self.tone_frame += 1;
                    cue = [cue[0] + t, cue[1] + t];
                }
                for c in 0..2 {
                    master_peak[c] = master_peak[c].max(main[c].abs());
                }
                let o = &mut out[f * channels..(f + 1) * channels];
                let mixes = channels.min(MIX_CHANNELS);
                o[..mixes].fill(0.0);
                if channels >= 4 {
                    for c in 0..2 {
                        o[2 + c] = soft_clip(cue[c] * head_gain);
                    }
                }
                if tap.is_none() {
                    o[mixes..].fill(0.0);
                }
                continue;
            }
            let mic = &self.inputs[MICROPHONE];
            let m = mic.buf[f];
            // A Mixer strip, the mic is in its deck's sound instead.
            let gm = if mic.in_mixer {
                0.0
            } else {
                lerp(mic.level_ramp)
            };
            for c in 0..2 {
                main[c] += m[c] * gm;
            }
            if mic.pfl {
                cue[0] += m[0];
                cue[1] += m[1];
            }
            if tone != 0 {
                let t = test_tone(self.tone_frame, out_rate);
                self.tone_frame += 1;
                let to = if tone == 1 { &mut main } else { &mut cue };
                to[0] += t;
                to[1] += t;
            }
            // The booth hears the main mix before the main level, through
            // its Room EQ, at its own level, bent rather than clipped when
            // it runs hot.
            let booth = if channels >= 6 {
                self.room_eq[1]
                    .process(main)
                    .map(|v| soft_clip(v * booth_gain))
            } else {
                [0.0; 2]
            };
            let mg = lerp(master);
            let bal = balance_gains(lerp(balance));
            let mut hot = main.map(|v| v * mg);
            // What is recorded and heard in the headphones: the mix without
            // Room EQ, limited on its own while the main output has it.
            let rec = split.then(|| self.rec_limiter.process(hot));
            if split {
                hot = self.room_eq[0].process(hot);
            }
            for c in 0..2 {
                master_clip[c] |= hot[c].abs() > 1.0;
            }
            // Limited rather than clipped when the mix runs hot.
            let limited = self.limiter.process(hot);
            let main_out = [limited[0] * bal[0], limited[1] * bal[1]];
            for c in 0..2 {
                master_peak[c] = master_peak[c].max(main_out[c].abs());
            }
            // From here on, `main` is the mix without Room EQ.
            let rec = rec.unwrap_or(limited);
            let main = [rec[0] * bal[0], rec[1] * bal[1]];
            main_buf[f] = main;
            let o = &mut out[f * channels..(f + 1) * channels];
            o[0] = main_out[0];
            if channels > 1 {
                o[1] = main_out[1];
            }
            if channels >= 4 {
                if head_split {
                    let mono = |v: [f32; 2]| (v[0] + v[1]) * 0.5;
                    o[2] = soft_clip(mono(cue) * head_gain);
                    o[3] = soft_clip(mono(main) * head_gain);
                } else {
                    for c in 0..2 {
                        o[2 + c] = soft_clip((cue[c] * cue_mix + main[c] * main_mix) * head_gain);
                    }
                }
            }
            if channels >= 6 {
                o[4] = booth[0];
                o[5] = booth[1];
            }
            let mut used = match channels {
                0..=3 => 2,
                4 | 5 => 4,
                _ => MIX_CHANNELS,
            };
            if tap.is_some() {
                // Written below, source by source.
                used = channels;
            }
            for v in o.iter_mut().skip(used) {
                *v = 0.0;
            }
        }
        if let Some(tap) = tap {
            if tap == DeckTap::PreFader {
                for (t, (d, c)) in tap_buf.iter_mut().zip(deck_buf.iter().zip(&click_buf)) {
                    for (t, (d, c)) in t[..frames].iter_mut().zip(d.iter().zip(c)) {
                        *t = [d[0] + c, d[1] + c];
                    }
                }
            }
            // With an external mixer, a sampler without its own output
            // plays on Deck 1's.
            if external && channels < OUTPUT_CHANNELS {
                let (decks, sampler) = tap_buf.split_at_mut(NUM_DECKS);
                for (d, s) in decks[0][..frames].iter_mut().zip(&sampler[0][..frames]) {
                    *d = [d[0] + s[0], d[1] + s[1]];
                }
            }
            self.write_taps(&tap_buf, out, channels, frames, !external);
        }
        self.deck_buf = deck_buf;
        self.mixer_dry = mixer_dry;
        self.click_buf = click_buf;
        self.groove_buf = groove_buf;
        self.looper_buf = looper_buf;
        self.duck_buf = duck_buf;
        self.main_buf = main_buf;
        self.cue_buf = cue_buf;
        self.tap_buf = tap_buf;
        self.fx.finish(frames);

        // Remember where the ramps ended, and publish positions and meters.
        self.clock += dt;
        // On for half a second, off for half a second, as Mixxx blinks
        // play and cue on controllers.
        for (i, ended) in ended.iter_mut().enumerate() {
            if let Some(j) = self.decks[i].hand_over {
                *ended |= self.hand_over(i, j);
            }
        }
        let blink = self.clock.rem_euclid(1.0) < 0.5;
        for (i, d) in self.decks.iter_mut().enumerate() {
            let p = &plans[i];
            d.eq_gains = p.eq_to;
            d.pregain = p.pre.1;
            d.live_trim = p.live_trim.1;
            d.live_pan = p.live_pan.1;
            d.quick = fade(p.quick.0, p.quick.1, frames as f32 * quick_step);
            d.volume = p.vol.1;
            self.xfade[i] = p.xf.1;
            d.velocity = if ended[i] { 0.0 } else { p.velocity.1 };
            d.expected_pos = (p.moving && !ended[i]).then_some(d.pos);
            if d.expected_pos.is_none() {
                d.declick = None;
            }
            if ended[i] {
                d.previewing = None;
                d.hotcue_hold = None;
                d.c.play.set_bool(false);
            }
            // Paused with a track: play blinks, as on Pioneer players.
            let paused = !d.c.play.get_bool() && d.track.is_some();
            d.c.play_indicator
                .set_bool(d.c.play.get_bool() || (paused && blink));
            d.peak_hold = if deck_peak[i].iter().any(|&p| p > 1.0) {
                PEAK_HOLD
            } else {
                (d.peak_hold - dt as f32).max(0.0)
            };
            d.c.peak.set_bool(d.peak_hold > 0.0);
            // Metered with or without a track: a live input, the Groove Box
            // or the Looper plays through the deck too.
            for ((vu, peak), control) in d.vu.iter_mut().zip(deck_peak[i]).zip(&d.c.vu_lr) {
                *vu = meter(peak).max(*vu - VU_FALL * dt as f32);
                control.set(*vu as f64);
            }
            d.c.vu.set(d.vu[0].max(d.vu[1]) as f64);
            let Some(track) = d.track.clone() else {
                d.c.cue_indicator.set(0.0);
                continue;
            };
            if let Some(slip) = d.slip.as_mut() {
                *slip = (*slip + p.slip_step).min(d.audio.as_ref().map_or(0.0, |a| a.len() as f64));
            }
            let ghost = d.slip.map_or(-1.0, |at| at / d.source_rate());
            if d.c.slip_position.get() != ghost {
                d.c.slip_position.set(ghost);
            }
            if p.moving {
                let s = d.seconds();
                d.c.playposition.set(s / track.duration);
                d.last_written_position = d.c.playposition.get();
            }
            self.visual.publish(i, d.seconds(), d.velocity, buffer_end);
            let at_cue = (d.seconds() - d.c.cue_point.get()).abs() < 0.01;
            // Lit while held or paused at the cue point; paused anywhere
            // else it blinks, since pressing it there sets a new cue point.
            let playing = d.c.play.get_bool();
            d.c.cue_indicator
                .set_bool((!playing && (at_cue || blink)) || d.c.cue_default.get_bool());
            let beat = track.beat_at(d.seconds());
            d.c.beat_position.set(beat);
            let phase = beat.rem_euclid(1.0);
            d.c.beat_active.set_bool(p.moving && phase < 0.15);
        }
        self.master_gain = master_target;
        self.balance = balance_target;
        for c in 0..2 {
            self.master_vu[c] =
                meter(master_peak[c]).max(self.master_vu[c] - MASTER_VU_FALL * dt as f32);
            self.master_peak_hold[c] = if master_clip[c] {
                PEAK_HOLD
            } else {
                (self.master_peak_hold[c] - dt as f32).max(0.0)
            };
            self.master.peak[c + 1].set_bool(self.master_peak_hold[c] > 0.0);
        }
        self.samplers.publish();
        self.preview.publish();
        self.master.peak[0].set_bool(self.master_peak_hold.iter().any(|&h| h > 0.0));
        self.master.vu_l.set(self.master_vu[0] as f64);
        self.master.vu_r.set(self.master_vu[1] as f64);
        self.master
            .vu
            .set(self.master_vu[0].max(self.master_vu[1]) as f64);
        // The main mix as heard, without Room EQ, for loopers recording it
        // next buffer.
        for f in 0..frames {
            self.last_main[f] = if external {
                [
                    out[f * channels],
                    out[(f * channels + 1).min(out.len() - 1)],
                ]
            } else {
                self.main_buf[f]
            };
        }
        self.last_main_len = frames;
        // What is recorded and sent on air: one Auxiliary input as it comes
        // in (a hardware mixer's record out), or else the main mix, which
        // with an external mixer is only the inputs (see above).
        let source = match self.master.record_source.get().round() as usize {
            0 => None,
            n => AUXILIARIES.get(n - 1).copied(),
        };
        // The main mix is in `main_buf`: limited and without Room EQ, or
        // with an external mixer, the inputs as they are.
        let rec = match source {
            Some(input) => self.inputs[input].raw[..frames].as_flattened(),
            None => self.main_buf[..frames].as_flattened(),
        };
        // A protected track never reaches a recording or the air, whatever
        // the source: with an external mixer its record out carries the
        // decks too.
        let protected = self.protected_loaded();
        self.master.protected.set_bool(protected);
        if protected {
            self.record.push_silence(frames);
            self.broadcast.push_silence(frames);
        } else {
            self.record.push(rec, 2);
            self.broadcast.push(rec, 2);
        }
        self.meter.push(rec, 2);
        if !external {
            self.spectrum.push(out, channels);
        }
    }
}

/// A deck's EQ, filter, Model 1 sculpt and live limiter again, for the
/// Mixer's strips with FX off: they sound through the deck as the rest do,
/// but skip its effect units.
struct DryChain {
    eq: Isolator,
    filter: ColorFx,
    sculpt: Sculpt,
    limiter: Limiter,
}

impl DryChain {
    fn new(sample_rate: f64) -> Self {
        Self {
            eq: Isolator::new(sample_rate),
            filter: ColorFx::new(sample_rate),
            sculpt: Sculpt::new(sample_rate),
            limiter: Limiter::new(sample_rate, LIVE_CEILING),
        }
    }

    /// One frame through it, with the deck's EQ `gains`, filter amount `q`
    /// and sculpt (`sculpt`, off with an external mixer).
    fn process(&mut self, x: [f32; 2], gains: [f32; 3], q: f32, sculpt: bool) -> [f32; 2] {
        let mut s = self.eq.process(x, gains);
        let filtered = self.filter.process(s);
        for c in 0..2 {
            s[c] += (filtered[c] - s[c]) * q;
        }
        if sculpt {
            s = self.sculpt.process(s);
        }
        self.limiter.process(s)
    }
}

#[cfg(test)]
mod tests;
#[cfg(all(test, feature = "dvs", not(feature = "no-dvs")))]
mod vinyl_tests;
