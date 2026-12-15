//! The microphone and auxiliary inputs, Mixxx's `[Microphone]` and
//! `[Auxiliary1]` to `[Auxiliary8]`, the instrument, `[Instrument1]`, and
//! the Session, `[Session1]`: openDJ Studio's clip launcher, which the app
//! plugs in as a [`SessionSource`].
//! The microphone and auxiliaries take
//! audio from an input device (see [`crate::output`]), the instrument from an
//! instrument plugin playing the notes it is sent (see
//! [`crate::plugins`]). Each goes through its gain, a 3-band EQ and the
//! effect units routed to it, then its fader.
//!
//! The microphone is heard while `talkover` is on. It joins the main mix
//! after the main mix's effects, so they don't touch the voice, and can duck
//! the music while the DJ talks (`[Master],talkover_ducking`). The auxiliary
//! input joins the music while `main_mix` is on. Both can be cued in the
//! headphones, and both are in recordings, which take the main mix.
//!
//! An input device runs on its own clock, so its audio comes through a queue
//! that the engine keeps short: it waits for a callback's worth before
//! playing, drops audio when the queue grows, and pads with silence when
//! it runs dry.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use opendj_control::{Behavior, ControlHandle, ControlRegistry};

use crate::controls::alias;
use crate::dsp::Isolator;
use crate::effects::EffectRack;

pub const NUM_INPUTS: usize = 14;
pub const MICROPHONE: usize = 0;
pub const AUXILIARY: usize = 1;
/// The instrument plugin, joining the music as the auxiliary inputs do.
pub const INSTRUMENT: usize = 2;
/// The second and third auxiliary inputs, after the instrument so the
/// first three keep their numbers.
pub const AUXILIARY_2: usize = 3;
pub const AUXILIARY_3: usize = 4;
/// The fourth to eighth, the rest of the Mixer deck's strips.
pub const AUXILIARY_4: usize = 5;
pub const AUXILIARY_5: usize = 6;
pub const AUXILIARY_6: usize = 7;
pub const AUXILIARY_7: usize = 8;
pub const AUXILIARY_8: usize = 9;
pub const NUM_AUXILIARIES: usize = 8;
/// The Session (openDJ Studio's clips, see [`SessionSource`]): a channel of
/// its own that joins the music, as a deck does. After the auxiliaries, so
/// the others keep their numbers.
pub const SESSION: usize = 10;
/// The second to fourth instruments, `[Instrument2]` to `[Instrument4]`,
/// after the Session so saved decks and mappings keep their numbers. A
/// deck plays one as `live_input` 1 + its input, as any other.
pub const INSTRUMENT_2: usize = 11;
pub const INSTRUMENT_3: usize = 12;
pub const INSTRUMENT_4: usize = 13;
/// How many instruments play at once: one per deck.
pub const NUM_INSTRUMENTS: usize = crate::NUM_DECKS;
/// The instrument inputs, in order: `[Instrument1]` to `[Instrument4]`.
pub const INSTRUMENTS: [usize; NUM_INSTRUMENTS] =
    [INSTRUMENT, INSTRUMENT_2, INSTRUMENT_3, INSTRUMENT_4];

/// Which instrument (0 for `[Instrument1]`) an input is, if it is one.
pub const fn instrument_number(input: usize) -> Option<usize> {
    match input {
        INSTRUMENT => Some(0),
        INSTRUMENT_2 => Some(1),
        INSTRUMENT_3 => Some(2),
        INSTRUMENT_4 => Some(3),
        _ => None,
    }
}

/// Instrument `n`'s control group (0 for `[Instrument1]`).
pub const fn instrument_group(n: usize) -> &'static str {
    input_group(INSTRUMENTS[n])
}
/// The auxiliary inputs, in order.
pub const AUXILIARIES: [usize; NUM_AUXILIARIES] = [
    AUXILIARY,
    AUXILIARY_2,
    AUXILIARY_3,
    AUXILIARY_4,
    AUXILIARY_5,
    AUXILIARY_6,
    AUXILIARY_7,
    AUXILIARY_8,
];

/// `[ChannelN],live_input` for the Mixer: the deck plays the auxiliary
/// channels, the Mixer's strips, summed (see [`Routing::Mixer`]). After the
/// inputs' own values, 1 + each input, as it was before the Session came:
/// saved decks and mappings keep it. So the Session's own value is
/// [`SESSION_LIVE`]; the instruments after it have their own.
pub const MIXER: usize = 11;
const _: () = assert!(MIXER == SESSION + 1);
/// `[ChannelN],live_input` for the Session mix: the deck plays
/// `[Session1]` through its own channel, which goes quiet meanwhile. Not
/// 1 + [`SESSION`], which is the Mixer's (see [`MIXER`]), so after the
/// instruments.
pub const SESSION_LIVE: usize = INSTRUMENT_4 + 2;
/// `[ChannelN],live_input` for one Session track, `[ChannelN],session_track`
/// (1 + the track): the Session plays it into the deck's lane (see
/// [`SessionSource::render_lanes`]) instead of its own channel.
pub const SESSION_TRACK_LIVE: usize = SESSION_LIVE + 1;
/// The highest `live_input`: a Session track.
pub const MAX_LIVE_INPUT: usize = SESSION_TRACK_LIVE;

/// The input a deck's `live_input` plays, if it plays one on its own (not
/// the Mixer, which sums several).
pub const fn live_input_source(live: usize) -> Option<usize> {
    match live {
        0 | MIXER => None,
        SESSION_LIVE => Some(SESSION),
        // The Session's lane, not one of its inputs.
        SESSION_TRACK_LIVE => None,
        l if l <= NUM_INPUTS => Some(l - 1),
        _ => None,
    }
}

/// The Session's sound: openDJ Studio's engine, which the app runs on a
/// real-time thread of its own (`opendj-studio-engine`), so a heavy set
/// never makes the decks wait. Called on the audio thread once a buffer;
/// it must not block, lock or allocate.
pub trait SessionSource: Send {
    /// Fills `out` with the buffer about to be heard: silence when the
    /// Session has nothing ready.
    fn render(&mut self, out: &mut [[f32; 2]]);

    /// As [`SessionSource::render`], and fills each deck's lane with the
    /// Session track it plays on its own, `wants[deck]` (the track
    /// leaves `out` for it), and `cue` with the tracks cued for the
    /// headphones. Lanes and `cue` are at least as long as `out`. A source
    /// without lanes leaves them silent.
    fn render_lanes(
        &mut self,
        out: &mut [[f32; 2]],
        lanes: &mut SessionLanes,
        cue: &mut [[f32; 2]],
        wants: [Option<usize>; crate::NUM_DECKS],
    ) {
        let _ = wants;
        self.render(out);
        for lane in lanes.iter_mut() {
            let n = out.len().min(lane.len());
            lane[..n].fill([0.0; 2]);
        }
        let n = out.len().min(cue.len());
        cue[..n].fill([0.0; 2]);
    }
}

/// What the Session plays into each deck's lane: one track each.
pub type SessionLanes = [Vec<[f32; 2]>; crate::NUM_DECKS];

/// The device an auxiliary input's route names when the strip plays the
/// Mixer deck's own Groove Box instead of an interface's channels.
pub const GROOVE_BOX: &str = "Groove Box";

/// Where an input's sound goes this buffer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Routing {
    /// Into the main mix, on its own channel, while it is on.
    Main,
    /// A deck plays it on its own (from `raw`): its channel is quiet.
    Deck,
    /// A strip of the Mixer a deck plays: its fader level is the strip's,
    /// for the deck to sum. A soloed strip plays whether on or off; while
    /// any strip of the Mixer is soloed (`any_solo`), only soloed ones do.
    Mixer { any_solo: bool },
    /// Not heard: an aux input or the instrument that no deck plays, on
    /// its own or in the Mixer. Its on switch is a Mixer strip's, so it
    /// doesn't put it in the main mix by itself.
    Off,
}

/// Knobs the instrument's plugin parameters show on:
/// `[Instrument1],parameter1` to `parameter32`, 0 to 1 across each one's
/// own range. As many as the plugin host shares with a helper.
pub const INSTRUMENT_PARAMETERS: usize = opendj_plugin_host::shm::MAX_PARAMS;

/// The input's control group.
pub const fn input_group(input: usize) -> &'static str {
    [
        "[Microphone]",
        "[Auxiliary1]",
        "[Instrument1]",
        "[Auxiliary2]",
        "[Auxiliary3]",
        "[Auxiliary4]",
        "[Auxiliary5]",
        "[Auxiliary6]",
        "[Auxiliary7]",
        "[Auxiliary8]",
        "[Session1]",
        "[Instrument2]",
        "[Instrument3]",
        "[Instrument4]",
    ][input]
}

/// The input's EQ, named as the decks' are.
pub fn input_eq_group(input: usize) -> String {
    format!("[EqualizerRack1_{}_Effect1]", input_group(input))
}

/// The engine's end of an input device's queue: stereo frames, interleaved.
pub(crate) struct InputFeed {
    pub(crate) rx: rtrb::Consumer<f32>,
    /// Frames the device delivered in its last callback.
    pub(crate) period: Arc<AtomicUsize>,
    /// Frames left waiting in the queue after the engine's last read: with
    /// `period`, how far behind the input is heard.
    pub(crate) queued: Arc<AtomicUsize>,
}

/// `[Master],talkover_ducking`, as in Mixxx: off, ducking while the
/// microphone picks up a voice, or for as long as talkover is on.
pub const DUCK_OFF: f64 = 0.0;
pub const DUCK_AUTO: f64 = 1.0;
pub const DUCK_MANUAL: f64 = 2.0;
/// How much ducking takes off the music by default: 12 dB.
pub const DEFAULT_DUCK_STRENGTH: f64 = 0.75;

/// A microphone peak above this (about -30 dBFS) counts as talking.
const DUCK_THRESHOLD: f32 = 0.03;
/// Seconds the music stays down after the last loud peak, so it doesn't
/// pump between words.
const DUCK_HOLD: f32 = 0.5;
/// Time constants of the music going down and coming back up, in seconds.
const DUCK_ATTACK: f32 = 0.03;
const DUCK_RELEASE: f32 = 0.6;

/// The Instrument input's pads, `pad_1` to `pad_16`: the white keys from
/// middle C up, moved by `octave`, for the Keyboard pad page and
/// controllers.
pub const INSTRUMENT_PADS: usize = 16;
/// The notes of the pads in the octave from C: a major scale.
const SCALE: [u8; 7] = [0, 2, 4, 5, 7, 9, 11];
/// Middle C.
const MIDDLE_C: i32 = 60;

/// The MIDI note pad `n` (from 0) plays, `octave` octaves up or down.
pub fn pad_note(n: usize, octave: i32) -> u8 {
    let note = MIDDLE_C + 12 * (octave + (n / SCALE.len()) as i32) + SCALE[n % SCALE.len()] as i32;
    note.clamp(0, 127) as u8
}

/// The instrument's pads and the notes they hold.
struct Pads {
    pads: [ControlHandle; INSTRUMENT_PADS],
    octave: ControlHandle,
    /// `keyboard_pads`: the decks' KEYBOARD pads play the first eight.
    keyboard_pads: ControlHandle,
    /// Each deck's `keyboard_N_activate`.
    decks: [[ControlHandle; 8]; crate::NUM_DECKS],
    /// The note each held pad started, so it stops that note even when the
    /// octave moved meanwhile.
    held: [Option<u8>; INSTRUMENT_PADS],
}

impl Pads {
    fn create(reg: &ControlRegistry, g: &str) -> Self {
        Self {
            pads: std::array::from_fn(|n| reg.push(g, &format!("pad_{}", n + 1))),
            octave: reg.create(g, "octave", 0.0, -3.0, 3.0, Behavior::Free),
            keyboard_pads: reg.toggle(g, "keyboard_pads"),
            decks: std::array::from_fn(|d| {
                let dg = crate::controls::deck_group(d);
                std::array::from_fn(|n| reg.push(&dg, &format!("keyboard_{}_activate", n + 1)))
            }),
            held: [None; INSTRUMENT_PADS],
        }
    }

    /// Sends a note on for each pad pressed and a note off for each let go.
    /// `decks` are the decks whose KEYBOARD pads play this instrument.
    fn play(&mut self, fx: &mut EffectRack, instrument: usize, decks: [bool; crate::NUM_DECKS]) {
        let octave = self.octave.get().round() as i32;
        let keyboard = self.keyboard_pads.get_bool();
        for (n, (pad, held)) in self.pads.iter().zip(&mut self.held).enumerate() {
            let deck_pad = keyboard
                && n < 8
                && self
                    .decks
                    .iter()
                    .zip(decks)
                    .any(|(d, on)| on && d[n].get_bool());
            match (pad.get_bool() || deck_pad, *held) {
                (true, None) => {
                    let note = pad_note(n, octave);
                    fx.queue_note(instrument, [0x90, note, 100]);
                    *held = Some(note);
                }
                (false, Some(note)) => {
                    fx.queue_note(instrument, [0x80, note, 0]);
                    *held = None;
                }
                _ => {}
            }
        }
    }
}

/// How fast meters fall, in meter units per second, as the decks' do.
const VU_FALL: f32 = 1.5;
/// Seconds a clip light stays on.
const PEAK_HOLD: f32 = 0.5;
/// The floor of a strip's `peak_db` readout, in dBFS.
const PEAK_DB_FLOOR: f32 = -60.0;
/// The top of it: how far over full scale it can read.
const PEAK_DB_TOP: f32 = 24.0;
/// Seconds a strip's peak readout holds its highest before it falls.
const PEAK_DB_HOLD: f32 = 2.0;
/// How fast it then falls, in dB per second (the meter's own fall).
const PEAK_DB_FALL: f32 = 60.0;

struct InputControls {
    /// `talkover` for the microphone, `main_mix` for the auxiliary input.
    on: ControlHandle,
    pregain: ControlHandle,
    volume: ControlHandle,
    mute: ControlHandle,
    pfl: ControlHandle,
    configured: ControlHandle,
    eq: [ControlHandle; 3],
    eq_kill: [ControlHandle; 3],
    vu: ControlHandle,
    vu_lr: [ControlHandle; 2],
    peak: ControlHandle,
    /// An auxiliary input's place between left (-1) and right (1).
    pan: Option<ControlHandle>,
    /// An auxiliary input's `solo` in the Mixer.
    solo: Option<ControlHandle>,
    /// An auxiliary input's `fx` in the Mixer: through the deck's effects.
    fx: Option<ControlHandle>,
    /// The microphone's and the instrument's `mixer`: a strip of the Mixer.
    mixer: Option<ControlHandle>,
    /// A strip's `peak_db`: its highest peak lately, in dBFS, read past
    /// full scale, for the readout over its meter.
    peak_db: Option<ControlHandle>,
}

impl InputControls {
    fn create(reg: &ControlRegistry, input: usize) -> Self {
        let g = input_group(input);
        let eqg = input_eq_group(input);
        alias(reg, g, "peak_indicator", g, "PeakIndicator");
        alias(reg, g, "vu_meter", g, "VuMeter");
        alias(reg, g, "vu_meter_left", g, "VuMeterL");
        alias(reg, g, "vu_meter_right", g, "VuMeterR");
        // Mixxx's microphones and auxiliaries can be put on a crossfader
        // side; here they always bypass it, so this is stored only.
        reg.create(g, "orientation", 1.0, 0.0, 2.0, Behavior::Free);
        reg.indicator(&eqg, "num_parameters", 3.0).set(3.0);
        reg.indicator(&eqg, "num_button_parameters", 3.0).set(3.0);
        let on = if input == MICROPHONE {
            reg.toggle(g, "talkover")
        } else {
            // Mixxx 2.4 renamed `master` to `main_mix`; mappings use both.
            // Off until the DJ turns it on, as the microphone is.
            let on = reg.toggle(g, "main_mix");
            alias(reg, g, "master", g, "main_mix");
            on
        };
        if instrument_number(input).is_some() {
            instrument_controls(reg, g);
        }
        // The Mixer deck's strip controls, for the auxiliary inputs (fed by
        // an interface's channels), the microphone and the instrument
        // plugin: `solo` within the Mixer, and `fx` for the strip through
        // the deck's effects.
        let instrument = instrument_number(input).is_some();
        let strip = AUXILIARIES.contains(&input) || input == MICROPHONE || instrument;
        let pan = strip.then(|| reg.create(g, "pan", 0.0, -1.0, 1.0, Behavior::Linear));
        let solo = strip.then(|| reg.toggle(g, "solo"));
        // On from the start: a strip sounds through its deck's effects as
        // a track does, and FX off takes it out of them.
        let fx = strip.then(|| {
            let fx = reg.toggle(g, "fx");
            fx.set_bool(true);
            fx
        });
        // The microphone and the instrument as strips of the Mixer too,
        // while a deck plays it: off by default, so each stays on its own
        // channel (or deck).
        let mixer = (input == MICROPHONE || instrument).then(|| reg.toggle(g, "mixer"));
        let peak_db = strip.then(|| {
            let top = f64::from(PEAK_DB_TOP);
            let floor = f64::from(PEAK_DB_FLOOR);
            reg.create(g, "peak_db", floor, floor, top, Behavior::Indicator)
        });
        let configured = reg.indicator(g, "input_configured", 1.0);
        alias(reg, g, "enabled", g, "input_configured");
        Self {
            on,
            pregain: reg.create(g, "pregain", 1.0, 0.0, 4.0, Behavior::CenteredOnDefault),
            volume: reg.create(g, "volume", 1.0, 0.0, 1.0, Behavior::Linear),
            mute: reg.toggle(g, "mute"),
            pfl: reg.toggle(g, "pfl"),
            configured,
            eq: [1, 2, 3].map(|n| {
                reg.create(
                    &eqg,
                    &format!("parameter{n}"),
                    1.0,
                    0.0,
                    4.0,
                    Behavior::CenteredOnDefault,
                )
            }),
            eq_kill: [1, 2, 3].map(|n| reg.toggle(&eqg, &format!("button_parameter{n}"))),
            vu: reg.indicator(g, "VuMeter", 1.0),
            vu_lr: ["L", "R"].map(|s| reg.indicator(g, &format!("VuMeter{s}"), 1.0)),
            peak: reg.indicator(g, "PeakIndicator", 1.0),
            pan,
            solo,
            fx,
            mixer,
            peak_db,
        }
    }
}

/// The hardware synth limiter's ceiling: -1 dBFS, as a live input's.
const HARDWARE_CEILING: f32 = 0.891_250_9;

/// The most a hardware synth's input gain lifts it: +18 dB.
pub const HARDWARE_GAIN_MAX: f64 = 7.943;

/// A hardware synth's sound as it comes in on the Instrument input:
/// `[Instrument1],hardware_gain` (linear, 1 = 0 dB) then a limiter at
/// -1 dBFS while `[Instrument1],hardware_limit` is on.
struct HardwareInput {
    gain_control: ControlHandle,
    gain: f32,
    on: ControlHandle,
    limiter: crate::dsp::Limiter,
}

impl HardwareInput {
    fn new(reg: &ControlRegistry, g: &str, sample_rate: f64) -> Self {
        Self {
            gain_control: reg.create(
                g,
                "hardware_gain",
                1.0,
                0.0,
                HARDWARE_GAIN_MAX,
                Behavior::Linear,
            ),
            gain: 1.0,
            on: reg.create(g, "hardware_limit", 1.0, 0.0, 1.0, Behavior::Toggle),
            limiter: crate::dsp::Limiter::new(sample_rate, HARDWARE_CEILING),
        }
    }
}

/// One input channel.
pub(crate) struct Input {
    c: InputControls,
    index: usize,
    /// Which instrument it is (0 for `[Instrument1]`); none for the others.
    instrument: Option<usize>,
    /// The instrument's pads; none for the device inputs.
    pads: Option<Pads>,
    /// The instrument's `parameterN` knobs; empty for the device inputs.
    params: Vec<ControlHandle>,
    /// The instrument's scale mode, root, type and the mask shown (see
    /// `crate::scale`); none for the device inputs.
    scale: Option<[ControlHandle; 5]>,
    /// Its chord mode, learned chord and learn switch.
    chord: Option<[ControlHandle; 3]>,
    /// How its chords strum (time, crescendo, from which end) and whether
    /// keys outside the scale are muted.
    feel: Option<[ControlHandle; 4]>,
    /// Its arpeggiator: on, mode, rate, gate, octaves, hold and swing.
    arp: Option<[ControlHandle; 7]>,
    /// Its step sequencer (see [`crate::seq`]).
    seq: Option<crate::seq::Seq>,
    /// The instrument's: a hardware synth's input gain and limiter.
    limit: Option<HardwareInput>,
    /// The instrument's: a guitar's rig (see [`crate::guitar`]).
    guitar: Option<Box<crate::guitar::GuitarRig>>,
    /// The master deck's key, for Auto.
    master_key: Option<crate::key::Key>,
    /// The decks whose KEYBOARD pads play this instrument (see
    /// [`Input::set_pad_decks`]).
    pad_decks: [bool; crate::NUM_DECKS],
    feed: Option<InputFeed>,
    /// The Session's sound (see [`SessionSource`]); only for [`SESSION`].
    source: Option<Box<dyn SessionSource>>,
    /// The Session's deck lanes this buffer, and the track each deck wants
    /// in its lane (see [`Input::want_lanes`]).
    pub(crate) lanes: SessionLanes,
    /// The Session's tracks cued for the headphones this buffer.
    pub(crate) session_cue: Vec<[f32; 2]>,
    lane_wants: [Option<usize>; crate::NUM_DECKS],
    /// It plays the Mixer deck's Groove Box (see [`GROOVE_BOX`]) instead of
    /// a device.
    groove: bool,
    /// The Groove Box's sound for this buffer, when the engine rendered it.
    groove_block: Vec<[f32; 2]>,
    groove_got: usize,
    /// How full its queue runs.
    queue: Queue,
    eq: Isolator,
    eq_gains: [f32; 3],
    pregain: f32,
    level: f32,
    /// The pan's left and right gains at the end of the last buffer.
    pan: [f32; 2],
    vu: [f32; 2],
    peak_hold: f32,
    /// The strip's peak readout in dBFS, and the seconds it still holds.
    peak_db: (f32, f32),
    /// This buffer's audio after gain, EQ and effects, before the fader.
    pub(crate) buf: Vec<[f32; 2]>,
    /// This buffer's audio as it came in, for a deck playing the input.
    pub(crate) raw: Vec<[f32; 2]>,
    /// The fader level at the start and end of this buffer: 0 while the
    /// input is off or muted.
    pub(crate) level_ramp: (f32, f32),
    /// Heard in the headphones.
    pub(crate) pfl: bool,
    /// A strip of the Mixer a deck plays: the deck sums it at
    /// `level_ramp`, so it stays out of the main mix itself.
    pub(crate) in_mixer: bool,
    /// On and connected: the microphone is talking over the music.
    pub(crate) live: bool,
}

impl Input {
    pub(crate) fn new(reg: &ControlRegistry, input: usize, sample_rate: f64) -> Self {
        let instrument = instrument_number(input).is_some();
        Self {
            c: InputControls::create(reg, input),
            index: input,
            instrument: instrument_number(input),
            pads: instrument.then(|| Pads::create(reg, input_group(input))),
            scale: instrument.then(|| {
                [
                    "scale_mode",
                    "scale_root",
                    "scale_type",
                    "scale_mask",
                    "scale_now",
                ]
                .map(|k| {
                    reg.get(input_group(input), k)
                        .expect("the instrument's scale controls exist")
                })
            }),
            chord: instrument.then(|| {
                ["chord_mode", "chord_shape", "chord_learn"].map(|k| {
                    reg.get(input_group(input), k)
                        .expect("the instrument's chord controls exist")
                })
            }),
            feel: instrument.then(|| {
                [
                    "chord_strum",
                    "chord_crescendo",
                    "chord_strum_from",
                    "scale_off",
                ]
                .map(|k| {
                    reg.get(input_group(input), k)
                        .expect("the instrument's strum controls exist")
                })
            }),
            arp: instrument.then(|| {
                [
                    "arp",
                    "arp_mode",
                    "arp_rate",
                    "arp_gate",
                    "arp_octaves",
                    "arp_hold",
                    "arp_swing",
                ]
                .map(|k| {
                    reg.get(input_group(input), k)
                        .expect("the instrument's arpeggiator controls exist")
                })
            }),
            seq: instrument.then(|| {
                crate::seq::Seq::new(crate::seq::SeqControls::new(reg, input_group(input)))
            }),
            limit: instrument.then(|| HardwareInput::new(reg, input_group(input), sample_rate)),
            guitar: instrument.then(|| {
                Box::new(crate::guitar::GuitarRig::new(
                    reg,
                    input_group(input),
                    sample_rate,
                ))
            }),
            master_key: None,
            pad_decks: [false; crate::NUM_DECKS],
            params: if instrument {
                (1..=INSTRUMENT_PARAMETERS)
                    .filter_map(|k| reg.get(input_group(input), &format!("parameter{k}")))
                    .collect()
            } else {
                Vec::new()
            },
            feed: None,
            source: None,
            lanes: Default::default(),
            session_cue: Vec::new(),
            lane_wants: [None; crate::NUM_DECKS],
            groove: false,
            groove_block: vec![[0.0; 2]; 4096],
            groove_got: 0,
            queue: Queue::default(),
            eq: Isolator::new(sample_rate),
            eq_gains: [1.0; 3],
            pregain: 1.0,
            level: 0.0,
            pan: [1.0; 2],
            vu: [0.0; 2],
            peak_hold: 0.0,
            peak_db: (PEAK_DB_FLOOR, 0.0),
            buf: vec![[0.0; 2]; 4096],
            raw: vec![[0.0; 2]; 4096],
            level_ramp: (0.0, 0.0),
            pfl: false,
            in_mixer: false,
            live: false,
        }
    }

    /// The looper's own tempo when the guitar's looper is running and
    /// wants the mix's tempo.
    pub(crate) fn guitar_loop_bpm(&self) -> Option<f64> {
        self.guitar
            .as_ref()
            .filter(|g| g.looping())
            .map(|g| g.loop_bpm())
    }

    pub(crate) fn set_guitar_tempo(&mut self, tempo: crate::groove::Source) {
        if let Some(g) = &mut self.guitar {
            g.set_tempo(tempo);
        }
    }

    /// The app's handle to the instrument's guitar rig.
    pub(crate) fn guitar_handle(&self) -> Option<crate::guitar::Guitar> {
        self.guitar.as_ref().map(|g| g.handle())
    }

    /// Its `fx` is on: in the Mixer, it goes through the deck's effect
    /// units; off, it skips them.
    pub(crate) fn through_fx(&self) -> bool {
        self.c.fx.as_ref().is_some_and(|s| s.get_bool())
    }

    /// A strip of the Mixer while a deck plays it: every auxiliary input,
    /// and the microphone or the instrument when its `mixer` is on.
    pub(crate) fn mixer_strip(&self) -> bool {
        AUXILIARIES.contains(&self.index) || self.c.mixer.as_ref().is_some_and(|m| m.get_bool())
    }

    /// It plays the Mixer deck's Groove Box.
    pub(crate) fn plays_groove(&self) -> bool {
        self.groove
    }

    /// Plays the Mixer deck's Groove Box from now on, or not.
    pub(crate) fn set_groove(&mut self, on: bool) {
        self.groove = on;
        self.c.configured.set_bool(on || self.feed.is_some());
    }

    /// The Groove Box's sound for the coming [`Input::render`].
    pub(crate) fn take_groove(&mut self, block: &[[f32; 2]]) {
        if self.groove_block.len() < block.len() {
            self.groove_block.resize(block.len(), [0.0; 2]);
        }
        self.groove_block[..block.len()].copy_from_slice(block);
        self.groove_got = block.len();
    }

    /// Soloed in the Mixer.
    pub(crate) fn soloed(&self) -> bool {
        self.c.solo.as_ref().is_some_and(|s| s.get_bool())
    }

    /// The decks whose KEYBOARD pads play this instrument from now on.
    pub(crate) fn set_pad_decks(&mut self, decks: [bool; crate::NUM_DECKS]) {
        self.pad_decks = decks;
    }

    /// The master deck's key now, which scale mode Auto plays in.
    pub(crate) fn set_master_key(&mut self, key: Option<crate::key::Key>) {
        self.master_key = key;
    }

    /// The Session track each deck plays on its own from the next buffer
    /// (see [`SESSION_TRACK_LIVE`]).
    pub(crate) fn want_lanes(&mut self, wants: [Option<usize>; crate::NUM_DECKS]) {
        self.lane_wants = wants;
    }

    /// Plays the Session from `source` from now on, or nothing. Returns the
    /// old source, to be dropped off the audio thread.
    pub(crate) fn set_source(
        &mut self,
        source: Option<Box<dyn SessionSource>>,
    ) -> Option<Box<dyn SessionSource>> {
        self.c.configured.set_bool(source.is_some());
        std::mem::replace(&mut self.source, source)
    }

    /// Plays from `feed` from now on, or from nothing. Returns the old feed,
    /// to be dropped off the audio thread.
    pub(crate) fn set_feed(&mut self, feed: Option<InputFeed>) -> Option<InputFeed> {
        self.queue = Queue::default();
        self.c.configured.set_bool(self.groove || feed.is_some());
        std::mem::replace(&mut self.feed, feed)
    }

    /// The Instrument input's first half of a buffer of `frames`: takes the
    /// scale, chord, arpeggiator, pads and knobs and hands the plugin its
    /// block, so it plays while the decks are worked out; [`Input::render`]
    /// picks the sound up. Nothing for the other inputs.
    pub(crate) fn start(
        &mut self,
        frames: usize,
        fx: &mut EffectRack,
        target: usize,
        on_deck: bool,
    ) {
        let Some(n) = self.instrument else {
            return;
        };
        if let Some([mode, root, kind, mask_shown, now_shown]) = &self.scale {
            let scale = crate::scale::scale_for(
                mode.get().round() as u8,
                root.get().round() as u8,
                kind.get().round() as usize,
                self.master_key,
            );
            let mask = scale.map_or(0, |(r, s)| crate::scale::mask(r, s));
            mask_shown.set(mask as f64);
            now_shown.set(scale.map_or(0.0, |(r, s)| (1 + s * 12 + r as usize) as f64));
            fx.set_scale(n, mask, scale.map_or(0, |(r, _)| r));
        }
        if let Some([mode, shape, learn]) = &self.chord {
            if let Some(learned) = fx.take_learned_chord(n) {
                shape.set(learned as f64);
                learn.set(0.0);
                mode.set(crate::scale::MINE as f64);
            }
            fx.set_chord(
                n,
                mode.get().round() as u8,
                shape.get().max(0.0) as u32,
                learn.get() > 0.5,
            );
        }
        if let Some([strum, crescendo, from, off]) = &self.feel {
            let ms = strum.get().clamp(0.0, crate::scale::MAX_STRUM_MS);
            fx.set_feel(
                n,
                crate::scale::Feel {
                    strum: (ms / 1000.0 * f64::from(fx.sample_rate())).round() as u32,
                    from: from.get().round() as u8,
                    crescendo: crescendo.get() as f32,
                    mute: off.get() > 0.5,
                },
            );
        }
        if let Some([on, mode, rate, gate, octaves, hold, swing]) = &self.arp {
            fx.set_arp(
                n,
                crate::arp::ArpSettings {
                    on: on.get() > 0.5,
                    mode: mode.get().round() as u8,
                    rate: rate.get().round().max(0.0) as usize,
                    gate: gate.get(),
                    octaves: octaves.get().round() as u8,
                    hold: hold.get() > 0.5,
                    swing: swing.get(),
                },
            );
        }
        if let Some(pads) = &mut self.pads {
            pads.play(fx, n, self.pad_decks);
        }
        if let Some(seq) = &mut self.seq {
            fx.sequence(n, seq, frames, target);
        }
        let mut params = [0.0f32; INSTRUMENT_PARAMETERS];
        for (p, c) in params.iter_mut().zip(&self.params) {
            *p = c.get() as f32;
        }
        fx.start_instrument(n, frames, target, &params, on_deck);
    }

    /// Takes in `frames` from the device and runs them through the gain,
    /// the EQ and the effects routed to `target`; the result is in `buf`.
    /// `dt` is the buffer's length in seconds. `routing` says where it is
    /// heard (see [`Routing`]).
    pub(crate) fn render(
        &mut self,
        frames: usize,
        fx: &mut EffectRack,
        target: usize,
        dt: f32,
        routing: Routing,
    ) {
        if self.buf.len() < frames {
            self.buf.resize(frames, [0.0; 2]);
        }
        if self.raw.len() < frames {
            self.raw.resize(frames, [0.0; 2]);
        }
        let buf = &mut self.buf[..frames];
        let source = if let Some(n) = self.instrument {
            // A hardware synth's sound comes in on the Instrument input
            // route; with a plugin that input is read and let go, so it
            // never stands in the queue.
            let got = match &mut self.feed {
                Some(feed) => pull(feed, &mut self.queue, buf),
                None => 0,
            };
            let guitar = self.guitar.as_deref_mut().filter(|g| g.active());
            let playing = if let Some(rig) = guitar {
                // A guitar comes in on the same route and plays through its
                // rig (gate, amp, cab, tuner) as the instrument's sound.
                buf[got..].fill([0.0; 2]);
                rig.process(buf);
                fx.finish_hardware(n, buf);
                true
            } else if fx.plays_hardware(n) {
                buf[got..].fill([0.0; 2]);
                // Its own gain (an interface's line input can come in
                // low) and a limiter after it, before the deck or the strip
                // hears it.
                if let Some(h) = &mut self.limit {
                    let gain = (h.gain, h.gain_control.get() as f32);
                    h.gain = gain.1;
                    let on = h.on.get_bool();
                    for (f, s) in buf.iter_mut().enumerate() {
                        let r = (f + 1) as f32 / frames as f32;
                        let g = gain.0 + (gain.1 - gain.0) * r;
                        *s = [s[0] * g, s[1] * g];
                        if on {
                            *s = h.limiter.process(*s);
                        }
                    }
                }
                fx.finish_hardware(n, buf);
                true
            } else {
                fx.finish_instrument(n, buf)
            };
            let guitar = self.guitar.as_ref().is_some_and(|g| g.active());
            self.c.configured.set_bool(fx.has_instrument(n) || guitar);
            playing
        } else if let Some(source) = &mut self.source {
            for lane in self.lanes.iter_mut() {
                if lane.len() < frames {
                    lane.resize(frames, [0.0; 2]);
                }
            }
            if self.session_cue.len() < frames {
                self.session_cue.resize(frames, [0.0; 2]);
            }
            source.render_lanes(buf, &mut self.lanes, &mut self.session_cue, self.lane_wants);
            true
        } else if self.groove {
            // Silent while no deck plays the Mixer to render it.
            let got = std::mem::take(&mut self.groove_got).min(frames);
            buf[..got].copy_from_slice(&self.groove_block[..got]);
            buf[got..].fill([0.0; 2]);
            true
        } else {
            let got = match &mut self.feed {
                Some(feed) => pull(feed, &mut self.queue, buf),
                None => 0,
            };
            buf[got..].fill([0.0; 2]);
            self.feed.is_some()
        };

        if self.source.is_none() {
            // No Session: its lanes are silent too.
            for lane in self.lanes.iter_mut() {
                lane.fill([0.0; 2]);
            }
            self.session_cue.fill([0.0; 2]);
        }
        self.raw[..frames].copy_from_slice(buf);
        let on = self.c.on.get_bool();
        let (on, live) = match routing {
            Routing::Main => (on && !self.c.mute.get_bool(), on),
            Routing::Deck | Routing::Off => (false, false),
            Routing::Mixer { any_solo } => {
                let solo = self.c.solo.as_ref().is_some_and(|s| s.get_bool());
                let heard = if any_solo { solo } else { on };
                let heard = heard && !self.c.mute.get_bool();
                (heard, heard)
            }
        };
        let on = on && source;
        let level = if on { self.c.volume.get() as f32 } else { 0.0 };
        self.level_ramp = (self.level, level);
        self.level = level;
        self.live = live && source;
        self.pfl =
            self.c.pfl.get_bool() && matches!(routing, Routing::Main | Routing::Mixer { .. });
        self.in_mixer = matches!(routing, Routing::Mixer { .. });
        let pre = (self.pregain, self.c.pregain.get() as f32);
        self.pregain = pre.1;
        let eq_from = self.eq_gains;
        let eq_to: [f32; 3] = std::array::from_fn(|k| {
            if self.c.eq_kill[k].get_bool() {
                0.0
            } else {
                self.c.eq[k].get() as f32
            }
        });
        self.eq_gains = eq_to;

        for (f, s) in buf.iter_mut().enumerate() {
            let r = (f + 1) as f32 / frames as f32;
            let g = pre.0 + (pre.1 - pre.0) * r;
            let gains = std::array::from_fn(|k| eq_from[k] + (eq_to[k] - eq_from[k]) * r);
            *s = self.eq.process([s[0] * g, s[1] * g], gains);
        }
        fx.process_block(target, buf);
        if let Some(pan) = &self.c.pan {
            let to = pan_gains(pan.get() as f32);
            let from = std::mem::replace(&mut self.pan, to);
            if from != to || to != [1.0; 2] {
                for (f, s) in buf.iter_mut().enumerate() {
                    let r = (f + 1) as f32 / frames as f32;
                    for c in 0..2 {
                        s[c] *= from[c] + (to[c] - from[c]) * r;
                    }
                }
            }
        }
        let mut peak = [0.0f32; 2];
        for s in buf.iter() {
            for c in 0..2 {
                peak[c] = peak[c].max(s[c].abs());
            }
        }

        self.peak_hold = if peak.iter().any(|&p| p > 1.0) {
            PEAK_HOLD
        } else {
            (self.peak_hold - dt).max(0.0)
        };
        self.c.peak.set_bool(self.peak_hold > 0.0);
        for ((vu, p), control) in self.vu.iter_mut().zip(peak).zip(&self.c.vu_lr) {
            *vu = crate::engine::meter(p).max(*vu - VU_FALL * dt);
            control.set(*vu as f64);
        }
        self.c.vu.set(self.vu[0].max(self.vu[1]) as f64);
        if let Some(control) = &self.c.peak_db {
            self.peak_db = hold_peak(self.peak_db, peak[0].max(peak[1]), dt);
            control.set(f64::from(self.peak_db.0));
        }
    }
}

/// A peak readout after a buffer whose peak was `peak` (linear) and which
/// lasted `dt` seconds, from `(db, held)`: a new high jumps up and holds
/// for [`PEAK_DB_HOLD`]; after that it falls at [`PEAK_DB_FALL`], never
/// below the buffer's own peak.
fn hold_peak((db, held): (f32, f32), peak: f32, dt: f32) -> (f32, f32) {
    let now = if peak > 0.0 {
        (20.0 * peak.log10()).clamp(PEAK_DB_FLOOR, PEAK_DB_TOP)
    } else {
        PEAK_DB_FLOOR
    };
    if now >= db {
        (now, PEAK_DB_HOLD)
    } else if held > 0.0 {
        (db, (held - dt).max(0.0))
    } else {
        ((db - PEAK_DB_FALL * dt).max(now), 0.0)
    }
}

/// The left and right gains of a pan from -1 (left) to 1 (right): a
/// balance, as Ableton's and a DJ mixer's are: the far side fades out and
/// the near side stays at full level, so centre is unchanged.
fn pan_gains(pan: f32) -> [f32; 2] {
    let pan = pan.clamp(-1.0, 1.0);
    [(1.0 - pan).min(1.0), (1.0 + pan).min(1.0)]
}

/// Frames an input's queue keeps in hand at its emptiest, against the
/// jitter between the input's and the output's callbacks: 1.3 ms at 48 kHz.
const QUEUE_SLACK: usize = 64;
/// Frames played between looks at how low the queue ran: about a third of
/// a second at 48 kHz.
const QUEUE_WINDOW: usize = 16_384;

/// How full an input's queue runs, to keep its delay down.
pub(crate) struct Queue {
    /// Waiting for the queue to fill before playing from it.
    filling: bool,
    /// The fewest frames left queued after a read in this window.
    low: usize,
    /// Frames played in this window.
    played: usize,
}

impl Default for Queue {
    fn default() -> Self {
        Self {
            filling: true,
            low: usize::MAX,
            played: 0,
        }
    }
}

/// Throws away `frames` of the oldest audio in `feed`.
fn skip(feed: &mut InputFeed, frames: usize) {
    if let Ok(chunk) = feed.rx.read_chunk(frames * 2) {
        chunk.commit_all();
    }
}

/// Reads up to `out.len()` frames from `feed`, keeping its queue short.
/// Returns how many it read.
///
/// Audio waiting in the queue is heard as delay, so the queue is kept as
/// short as the callbacks allow: it waits for one input callback and one
/// output buffer before playing, and every window it drops what was never
/// needed, the queue's low point less [`QUEUE_SLACK`]. A device running
/// ahead is cut back at once.
pub(crate) fn pull(feed: &mut InputFeed, q: &mut Queue, out: &mut [[f32; 2]]) -> usize {
    let n = pull_inner(feed, q, out);
    feed.queued.store(feed.rx.slots() / 2, Ordering::Relaxed);
    n
}

fn pull_inner(feed: &mut InputFeed, q: &mut Queue, out: &mut [[f32; 2]]) -> usize {
    let frames = out.len();
    let enough = feed.period.load(Ordering::Relaxed).max(frames);
    let queued = feed.rx.slots() / 2;
    if q.filling {
        if queued < enough {
            return 0;
        }
        q.filling = false;
        q.low = usize::MAX;
        q.played = 0;
    }
    if queued > 2 * enough + frames {
        skip(feed, queued - enough);
        q.low = usize::MAX;
        q.played = 0;
    }
    let n = (feed.rx.slots() / 2).min(frames);
    if let Ok(chunk) = feed.rx.read_chunk(n * 2) {
        let (a, b) = chunk.as_slices();
        for (k, v) in a.iter().chain(b).enumerate() {
            out[k / 2][k % 2] = *v;
        }
        chunk.commit_all();
    }
    if n < frames {
        q.filling = true;
        return n;
    }
    q.low = q.low.min(feed.rx.slots() / 2);
    q.played += n;
    if q.played >= QUEUE_WINDOW {
        if q.low > QUEUE_SLACK {
            skip(feed, q.low - QUEUE_SLACK);
        }
        q.low = usize::MAX;
        q.played = 0;
    }
    n
}

/// Turns the music down while the microphone talks over it.
pub(crate) struct Ducker {
    mode: ControlHandle,
    strength: ControlHandle,
    /// The music's gain now.
    gain: f32,
    /// Samples left before the music comes back up.
    hold: f32,
    hold_len: f32,
    attack: f32,
    release: f32,
}

impl Ducker {
    pub(crate) fn new(reg: &ControlRegistry, sample_rate: f64) -> Self {
        let sr = sample_rate as f32;
        let coef = |seconds: f32| 1.0 - (-1.0 / (seconds * sr)).exp();
        Self {
            mode: reg.create(
                "[Master]",
                "talkover_ducking",
                DUCK_AUTO,
                0.0,
                2.0,
                Behavior::Free,
            ),
            strength: reg.create(
                "[Master]",
                "duckStrength",
                DEFAULT_DUCK_STRENGTH,
                0.0,
                1.0,
                Behavior::Linear,
            ),
            gain: 1.0,
            hold: 0.0,
            hold_len: DUCK_HOLD * sr,
            attack: coef(DUCK_ATTACK),
            release: coef(DUCK_RELEASE),
        }
    }

    /// The mode and how far down the music goes (as a gain), read once per
    /// buffer.
    pub(crate) fn settings(&self) -> (f64, f32) {
        (
            self.mode.get().round(),
            1.0 - self.strength.get().clamp(0.0, 1.0) as f32,
        )
    }

    /// The music's gain for one frame, given the microphone's frame (before
    /// its fader) and whether it is talking over the music.
    #[inline]
    pub(crate) fn next(&mut self, (mode, low): (f64, f32), live: bool, mic: [f32; 2]) -> f32 {
        let loud = mic[0].abs().max(mic[1].abs()) > DUCK_THRESHOLD;
        if live && mode == DUCK_AUTO && loud {
            self.hold = self.hold_len;
        } else {
            self.hold = (self.hold - 1.0).max(0.0);
        }
        let ducked = live && ((mode == DUCK_MANUAL) || (mode == DUCK_AUTO && self.hold > 0.0));
        let target = if ducked { low } else { 1.0 };
        let k = if target < self.gain {
            self.attack
        } else {
            self.release
        };
        self.gain += (target - self.gain) * k;
        self.gain
    }
}

/// openDJ FM's algorithm (1 to 32, 0 when something else plays) and how
/// much each of its six operators plays now (0 to 1), as `fm_algorithm`
/// and `fm_op1` to `fm_op6`, for the deck's ALGO view.
pub(crate) fn fm_readout(reg: &ControlRegistry, group: &str) -> Vec<ControlHandle> {
    std::iter::once(reg.indicator(group, "fm_algorithm", 32.0))
        .chain((1..=6).map(|k| reg.indicator(group, &format!("fm_op{k}"), 1.0)))
        .collect()
}

/// An instrument slot's controls beside its input's own: which instrument
/// plays, its window, its first parameters, its knob page, presets, and
/// the scale, chord and arpeggiator its notes go through.
fn instrument_controls(reg: &ControlRegistry, g: &str) {
    // Which instrument plays: 1 + its place in the plugin host's
    // instrument list, 0 for none.
    reg.create(
        g,
        "instrument",
        0.0,
        0.0,
        crate::effects::MAX_PLUGINS as f64,
        Behavior::Linear,
    );
    // The instrument's own window, as an effect slot's `show_editor`.
    reg.toggle(g, "show_editor");
    // Its first parameters (see `INSTRUMENT_PARAMETERS`), and how
    // many it has, as an effect slot's.
    for k in 1..=INSTRUMENT_PARAMETERS {
        reg.create(g, &format!("parameter{k}"), 0.0, 0.0, 1.0, Behavior::Linear);
    }
    reg.indicator(g, "num_parameters", INSTRUMENT_PARAMETERS as f64);
    fm_readout(reg, g);
    // The page of eight knobs the instrument deck shows, from 0: a
    // keyboard's knobs turn the same ones (the app keeps the two in
    // step).
    let pages = INSTRUMENT_PARAMETERS.div_ceil(8) as f64;
    reg.create(g, "knob_page", 0.0, 0.0, pages - 1.0, Behavior::Free);
    // A controller asks the app for the next or previous preset of
    // what plays (set to 1), a preset by its place in
    // `[Instrument1],presets` (1 = first), or an instrument by its
    // place in the instrument list (1 = first); the app does it and
    // sets the control back to 0.
    for key in [
        "preset_next",
        "preset_prev",
        "preset_load",
        "instrument_load",
    ] {
        reg.create(g, key, 0.0, 0.0, 1000.0, Behavior::Free);
    }
    // Scale mode (see `crate::scale`): Auto by default.
    reg.create(g, "scale_mode", 1.0, 0.0, 2.0, Behavior::Free);
    reg.create(g, "scale_root", 0.0, 0.0, 11.0, Behavior::Free);
    let types = (crate::scale::SCALES.len() - 1) as f64;
    reg.create(g, "scale_type", 0.0, 0.0, types, Behavior::Free);
    reg.indicator(g, "scale_mask", 4095.0);
    reg.indicator(g, "scale_now", (12 * crate::scale::SCALES.len()) as f64);
    // Chord mode: off by default; Mine is a major triad until one
    // is learned.
    let chords = (crate::scale::CHORDS.len() - 1) as f64;
    reg.create(g, "chord_mode", 0.0, 0.0, chords, Behavior::Free);
    let shape = crate::scale::DEFAULT_SHAPE as f64;
    reg.create(
        g,
        "chord_shape",
        shape,
        0.0,
        u32::MAX as f64,
        Behavior::Free,
    );
    reg.create(g, "chord_learn", 0.0, 0.0, 1.0, Behavior::Free);
    // How chords strum (ms between notes, 0 for none), and what a
    // key outside the scale does: Snap (0) or Mute (1).
    let strum = crate::scale::MAX_STRUM_MS;
    reg.create(g, "chord_strum", 0.0, 0.0, strum, Behavior::Linear);
    reg.create(
        g,
        "chord_crescendo",
        0.0,
        -1.0,
        1.0,
        Behavior::CenteredOnDefault,
    );
    let from = (crate::scale::STRUM_FROM.len() - 1) as f64;
    reg.create(g, "chord_strum_from", 0.0, 0.0, from, Behavior::Free);
    reg.create(g, "scale_off", 0.0, 0.0, 1.0, Behavior::Free);
    // The arpeggiator (see `crate::arp`): off, Up, 1/16, half gate.
    use crate::arp::{DEFAULT_RATE, MODES, RATES};
    reg.create(g, "arp", 0.0, 0.0, 1.0, Behavior::Free);
    reg.create(
        g,
        "arp_mode",
        0.0,
        0.0,
        (MODES.len() - 1) as f64,
        Behavior::Free,
    );
    let rate = DEFAULT_RATE as f64;
    reg.create(
        g,
        "arp_rate",
        rate,
        0.0,
        (RATES.len() - 1) as f64,
        Behavior::Free,
    );
    reg.create(g, "arp_gate", 0.5, 0.05, 1.0, Behavior::Linear);
    reg.create(g, "arp_octaves", 1.0, 1.0, 4.0, Behavior::Free);
    reg.create(g, "arp_hold", 0.0, 0.0, 1.0, Behavior::Free);
    // Swing: where every other step lands between its neighbours,
    // 0.5 straight to 0.75.
    reg.create(g, "arp_swing", 0.5, 0.5, 0.75, Behavior::Linear);
}

/// The group a deck playing one Session track shows its instrument face
/// from: the same controls as an instrument slot's, which the app keeps in
/// step with the track's instrument and its MIDI Effect Rack. Nothing in
/// the engine plays from them.
pub fn session_face_group(deck: usize) -> String {
    format!("[SessionDeck{}]", deck + 1)
}

/// A deck's [`session_face_group`] scale controls: the engine works out
/// the scale its SCALE tile shows (`scale_mask`, `scale_now`) as it does an
/// instrument slot's, Auto following the leading deck's key.
pub(crate) struct FaceScale([ControlHandle; 5]);

impl FaceScale {
    pub(crate) fn update(&self, master: Option<crate::key::Key>) {
        let [mode, root, kind, mask_shown, now_shown] = &self.0;
        let scale = crate::scale::scale_for(
            mode.get().round() as u8,
            root.get().round() as u8,
            kind.get().round() as usize,
            master,
        );
        let mask = scale.map_or(0, |(r, s)| crate::scale::mask(r, s));
        mask_shown.set(mask as f64);
        now_shown.set(scale.map_or(0.0, |(r, s)| (1 + s * 12 + r as usize) as f64));
    }
}

/// Makes each deck's [`session_face_group`].
pub(crate) fn create_session_faces(reg: &ControlRegistry) -> Vec<FaceScale> {
    (0..crate::NUM_DECKS)
        .map(|d| {
            let g = session_face_group(d);
            instrument_controls(reg, &g);
            // The tiles start off: a track has no Scale · Chord · Arp rack
            // until one turns on.
            if let Some(mode) = reg.get(&g, "scale_mode") {
                mode.set(0.0);
            }
            reg.create(&g, "octave", 0.0, -3.0, 3.0, Behavior::Free);
            reg.indicator(&g, "input_configured", 1.0).set(1.0);
            FaceScale(
                [
                    "scale_mode",
                    "scale_root",
                    "scale_type",
                    "scale_mask",
                    "scale_now",
                ]
                .map(|k| reg.get(&g, k).expect("the face's scale controls exist")),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pan_fades_the_far_side_and_keeps_centre() {
        assert_eq!(pan_gains(0.0), [1.0, 1.0]);
        assert_eq!(pan_gains(-1.0), [1.0, 0.0]);
        assert_eq!(pan_gains(1.0), [0.0, 1.0]);
        assert_eq!(pan_gains(0.5), [0.5, 1.0]);
    }

    #[test]
    fn the_peak_readout_holds_then_falls_and_reads_past_full_scale() {
        let close = |a: f32, b: f32| (a - b).abs() < 0.01;
        // Twice full scale reads +6 dB.
        let (db, held) = hold_peak((PEAK_DB_FLOOR, 0.0), 2.0, 0.01);
        assert!(close(db, 6.02) && held == PEAK_DB_HOLD);
        // Quieter buffers keep it while it holds...
        let mut p = (db, held);
        for _ in 0..199 {
            p = hold_peak(p, 0.1, 0.01);
        }
        assert!(close(p.0, 6.02), "{p:?}");
        // ...then it falls, no lower than what plays (-20 dB).
        for _ in 0..100 {
            p = hold_peak(p, 0.1, 0.01);
        }
        assert!(close(p.0, -20.0), "{p:?}");
        // Silence reads the floor.
        assert_eq!(hold_peak((PEAK_DB_FLOOR, 0.0), 0.0, 0.01).0, PEAK_DB_FLOOR);
    }

    #[test]
    fn the_instrument_input_plays_a_guitar_through_its_rig() {
        let reg = ControlRegistry::new();
        let mut fx = EffectRack::new(&reg, 48_000.0);
        let mut input = Input::new(&reg, INSTRUMENT, 48_000.0);
        assert!(input.guitar_handle().is_some());
        let (f, mut tx) = feed(256);
        input.set_feed(Some(f));
        let g = input_group(INSTRUMENT);
        reg.get(g, "guitar").unwrap().set_bool(true);
        reg.get(g, "guitar_gate").unwrap().set_bool(false);
        // Left only, as a guitar on input 1 of a pair: both sides get half.
        for _ in 0..8 {
            for _ in 0..256 {
                tx.push(0.4).unwrap();
                tx.push(0.0).unwrap();
            }
            input.render(256, &mut fx, 0, 256.0 / 48_000.0, Routing::Deck);
        }
        let raw = &input.raw[..256];
        assert!(
            raw.iter()
                .all(|s| (s[0] - 0.2).abs() < 1e-4 && s[0] == s[1]),
            "{:?}",
            &raw[..4]
        );
        assert_eq!(reg.get(g, "input_configured").unwrap().get(), 1.0);
        assert!(reg.get(g, "guitar_latency").unwrap().get() > 0.0);
    }

    fn feed(period: usize) -> (InputFeed, rtrb::Producer<f32>) {
        let (tx, rx) = rtrb::RingBuffer::new(16_384);
        let period = Arc::new(AtomicUsize::new(period));
        let queued = Arc::default();
        (InputFeed { rx, period, queued }, tx)
    }

    fn push(tx: &mut rtrb::Producer<f32>, frames: usize, v: f32) {
        for _ in 0..frames * 2 {
            tx.push(v).unwrap();
        }
    }

    #[test]
    fn the_queue_stays_short_and_waits_out_gaps() {
        let (mut feed, mut tx) = feed(128);
        let mut q = Queue::default();
        let mut out = [[0.0f32; 2]; 256];
        // Waits for a buffer's worth before playing.
        push(&mut tx, 128, 1.0);
        assert_eq!(pull(&mut feed, &mut q, &mut out), 0);
        push(&mut tx, 128, 1.0);
        assert_eq!(pull(&mut feed, &mut q, &mut out), 256);
        assert_eq!(out[255], [1.0, 1.0]);
        // A device that ran ahead is cut back to one buffer queued.
        push(&mut tx, 2048, 2.0);
        assert_eq!(pull(&mut feed, &mut q, &mut out), 256);
        assert_eq!(feed.rx.slots() / 2, 0);
        // Running dry plays what is there and waits again.
        push(&mut tx, 100, 3.0);
        assert_eq!(pull(&mut feed, &mut q, &mut out), 100);
        assert!(q.filling);
    }

    #[test]
    fn a_queue_that_stays_full_is_trimmed_to_a_little_slack() {
        // An input delivering 512 frames at a time into 256-frame output
        // buffers, with 400 frames more than it needs sitting in the queue:
        // under the cut-back point, so heard as 8 ms of extra delay.
        let (mut feed, mut tx) = feed(512);
        let mut q = Queue::default();
        let mut out = [[0.0f32; 2]; 256];
        push(&mut tx, 512 + 400, 1.0);
        let mut delay = Vec::new();
        for k in 0..400 {
            if k % 2 == 1 {
                push(&mut tx, 512, 1.0);
            }
            assert_eq!(pull(&mut feed, &mut q, &mut out), 256, "dropout at {k}");
            delay.push(feed.rx.slots() / 2);
        }
        // Never ran dry, and after a window or two the low point is just
        // the slack: what is left is the input's own callback.
        assert!(!q.filling);
        let low = delay[200..].iter().min().unwrap();
        assert!(*low <= QUEUE_SLACK, "{low}");
        assert!(delay[200..].iter().max().unwrap() <= &(512 + QUEUE_SLACK));
    }

    #[test]
    fn ducking_follows_the_voice() {
        let reg = ControlRegistry::new();
        let sr = 48_000.0;
        let mut d = Ducker::new(&reg, sr);
        let settings = d.settings();
        assert_eq!(settings.0, DUCK_AUTO);
        let run = |d: &mut Ducker, seconds: f32, live: bool, v: f32| {
            let mut g = 1.0;
            for _ in 0..(seconds * sr as f32) as usize {
                g = d.next(settings, live, [v, v]);
            }
            g
        };
        // Talking takes the music down 12 dB within a fifth of a second.
        assert!((run(&mut d, 0.2, true, 0.2) - 0.25).abs() < 0.01);
        // It stays down between words, then comes back.
        assert!(run(&mut d, 0.3, true, 0.0) < 0.26);
        assert!(run(&mut d, 3.0, true, 0.0) > 0.99);
        // A voice with the mic off doesn't duck.
        assert!(run(&mut d, 0.5, false, 0.2) > 0.99);
        // Manual ducks while the mic is on, voice or not.
        reg.get("[Master]", "talkover_ducking")
            .unwrap()
            .set(DUCK_MANUAL);
        let manual = d.settings();
        let mut g = 1.0;
        for _ in 0..9600 {
            g = d.next(manual, true, [0.0; 2]);
        }
        assert!((g - 0.25).abs() < 0.01);
    }
}
