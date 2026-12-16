//! Sends the engine's mixes to output devices with cpal, as a list of
//! routes: each route takes the master,
//! headphone (cue) or booth mix, or one deck or the sampler on its own, to a
//! pair of channels on a device. Without
//! a usable device (a headless machine, CI) the engine runs on a timer
//! instead, so everything except the sound itself keeps working.
//!
//! The master route's device runs the engine in its callback. Other devices
//! are fed through ring buffers; as their clocks drift from the master
//! device's, they drop or pad a little audio to keep the delay short.
//!
//! The microphone and auxiliary inputs come in the same way, from input
//! devices: each device is opened once, with every channel its inputs take,
//! and its callback queues each input's frames for the engine (see
//! [`crate::inputs`]). Some drivers (ASIO, ALSA `hw:`) refuse a second
//! stream on a device, and two streams on one device drift apart.
//!
//! [`Health`] keeps watch: how much of each buffer the engine takes, the
//! dropouts the device reports or that show as late callbacks, and a device
//! that goes away, which is reopened once it is back.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, ErrorKind, FromSample, SampleFormat, SizedSample, SupportedBufferSize};
use opendj_control::{ControlHandle, ControlRegistry};

use crate::engine::{Engine, MIX_CHANNELS, OUTPUT_CHANNELS};
use crate::inputs::{
    InputFeed, AUXILIARIES, GROOVE_BOX, INSTRUMENT, MICROPHONE, NUM_AUXILIARIES, NUM_INPUTS,
};
use crate::NUM_DECKS;

/// The engine's inputs and then the decks' timecode inputs: every
/// [`InputRole::index`].
const NUM_SLOTS: usize = NUM_INPUTS + NUM_DECKS;

/// What an output plays, each a stereo pair of the buffer the engine
/// renders: the mixes, or one deck or the sampler on its own (for a DAW or
/// an external mixer; what they carry is `[Master],deck_tap`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Master,
    Headphones,
    Booth,
    Deck1,
    Deck2,
    Deck3,
    Deck4,
    Sampler,
}

impl Role {
    pub const ALL: [Role; 8] = [
        Role::Master,
        Role::Headphones,
        Role::Booth,
        Role::Deck1,
        Role::Deck2,
        Role::Deck3,
        Role::Deck4,
        Role::Sampler,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Role::Master => "master",
            Role::Headphones => "headphones",
            Role::Booth => "booth",
            Role::Deck1 => "deck1",
            Role::Deck2 => "deck2",
            Role::Deck3 => "deck3",
            Role::Deck4 => "deck4",
            Role::Sampler => "sampler",
        }
    }

    pub fn from_name(name: &str) -> Option<Role> {
        Role::ALL.into_iter().find(|r| r.name() == name)
    }

    /// One deck or the sampler on its own, not a mix.
    pub fn is_tap(self) -> bool {
        self.source() * 2 >= MIX_CHANNELS
    }

    /// Its pair in the engine's buffer.
    fn source(self) -> usize {
        self as usize
    }
}

/// Channels the engine renders for `setup`: the mixes, and the deck and
/// sampler pairs up to the last one routed. Without deck outputs it is the
/// six of the mixes, so the engine does no tap work at all.
fn render_width(setup: &AudioSetup) -> usize {
    setup
        .routes
        .iter()
        .map(|r| 2 * r.role.source() + 2)
        .fold(MIX_CHANNELS, usize::max)
}

/// One output: a mix to channels `2 * pair + 1` and `2 * pair + 2` of the
/// device called `device` (empty for the system default).
#[derive(Clone, Debug, PartialEq)]
pub struct Route {
    pub role: Role,
    pub device: String,
    pub pair: u16,
}

/// The engine's inputs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputRole {
    /// Mono: one channel of the device, heard in both sides.
    Microphone,
    /// Stereo by default (a pair of channels), or mono. Up to eight, the
    /// Mixer deck's strips.
    Auxiliary,
    Auxiliary2,
    Auxiliary3,
    Auxiliary4,
    Auxiliary5,
    Auxiliary6,
    Auxiliary7,
    Auxiliary8,
    /// A hardware synth the instrument deck plays (see
    /// [`crate::hardware_synth`]): its sound comes back here. Mono or a
    /// pair, as the auxiliary inputs. After the others, so they keep their
    /// place.
    Instrument,
    /// A turntable or CDJ playing timecode for deck 1 to 4 (DVS, see
    /// [`crate::vinyl`]): stereo, always. Last, so the others keep their
    /// place.
    Vinyl1,
    Vinyl2,
    Vinyl3,
    Vinyl4,
}

impl InputRole {
    pub const ALL: [InputRole; 14] = [
        InputRole::Microphone,
        InputRole::Auxiliary,
        InputRole::Auxiliary2,
        InputRole::Auxiliary3,
        InputRole::Auxiliary4,
        InputRole::Auxiliary5,
        InputRole::Auxiliary6,
        InputRole::Auxiliary7,
        InputRole::Auxiliary8,
        InputRole::Instrument,
        InputRole::Vinyl1,
        InputRole::Vinyl2,
        InputRole::Vinyl3,
        InputRole::Vinyl4,
    ];

    /// The timecode inputs, by deck.
    pub const VINYLS: [InputRole; NUM_DECKS] = [
        InputRole::Vinyl1,
        InputRole::Vinyl2,
        InputRole::Vinyl3,
        InputRole::Vinyl4,
    ];

    /// The auxiliary inputs, in order.
    pub const AUXILIARIES: [InputRole; NUM_AUXILIARIES] = [
        InputRole::Auxiliary,
        InputRole::Auxiliary2,
        InputRole::Auxiliary3,
        InputRole::Auxiliary4,
        InputRole::Auxiliary5,
        InputRole::Auxiliary6,
        InputRole::Auxiliary7,
        InputRole::Auxiliary8,
    ];

    pub fn name(self) -> &'static str {
        match self {
            InputRole::Microphone => "microphone",
            InputRole::Auxiliary => "auxiliary",
            InputRole::Auxiliary2 => "auxiliary2",
            InputRole::Auxiliary3 => "auxiliary3",
            InputRole::Auxiliary4 => "auxiliary4",
            InputRole::Auxiliary5 => "auxiliary5",
            InputRole::Auxiliary6 => "auxiliary6",
            InputRole::Auxiliary7 => "auxiliary7",
            InputRole::Auxiliary8 => "auxiliary8",
            InputRole::Instrument => "instrument",
            InputRole::Vinyl1 => "vinyl1",
            InputRole::Vinyl2 => "vinyl2",
            InputRole::Vinyl3 => "vinyl3",
            InputRole::Vinyl4 => "vinyl4",
        }
    }

    pub fn from_name(name: &str) -> Option<InputRole> {
        InputRole::ALL.into_iter().find(|r| r.name() == name)
    }

    /// Its input in the engine (see [`crate::inputs`]); a timecode input,
    /// which feeds its deck's decoder rather than an input channel, comes
    /// after them: [`NUM_INPUTS`] plus its deck.
    pub fn index(self) -> usize {
        if let Some(d) = self.vinyl_deck() {
            return NUM_INPUTS + d;
        }
        match self.aux_number() {
            Some(n) => AUXILIARIES[n - 1],
            None if self == InputRole::Instrument => INSTRUMENT,
            None => MICROPHONE,
        }
    }

    /// The deck (0 to 3) a timecode input drives.
    pub fn vinyl_deck(self) -> Option<usize> {
        InputRole::VINYLS.iter().position(|r| *r == self)
    }

    /// 1 for the first auxiliary input to 8 for the last; none for the
    /// microphone.
    pub fn aux_number(self) -> Option<usize> {
        InputRole::AUXILIARIES
            .iter()
            .position(|r| *r == self)
            .map(|n| n + 1)
    }

    /// Whether it can take one channel or two (the auxiliary inputs).
    pub fn can_be_stereo(self) -> bool {
        self != InputRole::Microphone
    }

    /// Whether it always takes two channels (timecode needs both).
    pub fn must_be_stereo(self) -> bool {
        self.vinyl_deck().is_some()
    }
}

/// One input: from channel `channel + 1` of the device called `device`
/// (empty for the system default), and for a stereo input the channel after.
#[derive(Clone, Debug, PartialEq)]
pub struct InputRoute {
    pub role: InputRole,
    pub device: String,
    pub channel: u16,
    /// An auxiliary input taking one channel, heard in both sides. The
    /// microphone is always mono.
    pub mono: bool,
}

impl InputRoute {
    /// Channels it takes from the device.
    pub fn channels(&self) -> u16 {
        if self.role.must_be_stereo() {
            2
        } else if self.mono || !self.role.can_be_stereo() {
            1
        } else {
            2
        }
    }
}

/// The routes in use, in the order the settings show them, and how the
/// devices run.
#[derive(Clone, Debug, PartialEq)]
pub struct AudioSetup {
    pub routes: Vec<Route>,
    /// At most one for each input role; the first counts.
    pub inputs: Vec<InputRoute>,
    /// The rate to run at, if the clock device can; else the device's own.
    /// Read when the engine starts.
    pub sample_rate: Option<u32>,
    /// Frames per audio callback, within what each device allows; else the
    /// device's default. Smaller is less delay but more risk of dropouts.
    pub buffer_frames: Option<u32>,
    /// A hardware mixer does the mixing (`[Master],external_mixer`): the
    /// master and booth routes are left out, as they would be silent, so
    /// their channels are free for decks.
    pub external_mixer: bool,
}

impl AudioSetup {
    /// The routes that play: all of them, or without master and booth for
    /// an external mixer.
    pub fn in_use(&self, route: &Route) -> bool {
        !(self.external_mixer && matches!(route.role, Role::Master | Role::Booth))
    }
}

impl Default for AudioSetup {
    /// The master mix on the system's default device.
    fn default() -> Self {
        Self {
            routes: vec![Route {
                role: Role::Master,
                device: String::new(),
                pair: 0,
            }],
            inputs: Vec::new(),
            sample_rate: None,
            buffer_frames: None,
            external_mixer: false,
        }
    }
}

/// Sample rates offered in the settings.
pub const SAMPLE_RATES: [u32; 4] = [44_100, 48_000, 88_200, 96_000];
/// Buffer sizes offered in the settings, in frames.
pub const BUFFER_SIZES: [u32; 6] = [64, 128, 256, 512, 1024, 2048];

/// How the audio keeps up, as Mixxx's `[App],audio_latency_*` controls (for
/// the settings and controller mappings), and whether an output device went
/// away.
pub(crate) struct Health {
    /// Percent of the buffer's time the slowest callback of the last half
    /// second took to render. Over 100 the device runs dry.
    usage: ControlHandle,
    /// The highest `usage` since the outputs opened.
    peak: ControlHandle,
    /// On for half a second after a dropout.
    overload: ControlHandle,
    /// Dropouts since the start: callbacks that took longer than their
    /// buffer, came late, or that the device reported (xruns).
    overloads: ControlHandle,
    /// An output stream reported its device gone or its stream invalid.
    lost: AtomicBool,
    /// The system refused the audio thread real-time priority.
    realtime_denied: AtomicBool,
}

/// Seconds `usage` takes the worst of, and that `overload` stays on.
const HEALTH_WINDOW: f64 = 0.5;
/// Seconds after the outputs open before callbacks count: devices start
/// unevenly.
const HEALTH_WARMUP: f64 = 1.0;
/// A callback this many buffers after the one before means audio was missed.
const LATE_CALLBACK: f64 = 3.0;
/// How often a lost device is looked for.
const RETRY: Duration = Duration::from_secs(2);
/// How soon after the outputs open the stand-in default device can stop
/// and be reopened without a word: opening the outputs, or the device scan
/// that follows start-up, can disturb its first stream.
const SETTLE: Duration = Duration::from_secs(10);

impl Health {
    pub(crate) fn new(reg: &ControlRegistry) -> Arc<Self> {
        Arc::new(Self {
            usage: reg.indicator("[App]", "audio_latency_usage", 1000.0),
            peak: reg.indicator("[App]", "audio_latency_peak", 1000.0),
            overload: reg.indicator("[App]", "audio_latency_overload", 1.0),
            overloads: reg.indicator("[App]", "audio_latency_overload_count", f64::MAX),
            lost: AtomicBool::new(false),
            realtime_denied: AtomicBool::new(false),
        })
    }

    fn count_overload(&self) {
        self.overloads.set(self.overloads.get() + 1.0);
        self.overload.set_bool(true);
    }

    /// An output stream's error callback. It can run inside a system
    /// callback (iPadOS's route-change notification when a controller is
    /// unplugged), where a panic can't unwind and aborts the app, so it
    /// never panics: `eprintln!` would, if stderr or the error's text
    /// fails.
    fn stream_error(&self, err: &cpal::Error) {
        match err.kind() {
            // Counted, not logged: this can come from the audio thread.
            ErrorKind::Xrun => self.count_overload(),
            ErrorKind::DeviceNotAvailable | ErrorKind::StreamInvalidated => {
                self.lost.store(true, Ordering::Release);
                log_quietly(format_args!("audio output lost: {err}"));
            }
            ErrorKind::RealtimeDenied => {
                self.realtime_denied.store(true, Ordering::Relaxed);
                log_quietly(format_args!("audio output: {err}"));
            }
            _ => log_quietly(format_args!("audio output error: {err}")),
        }
    }
}

/// Writes a line to stderr, ignoring any failure (see
/// [`Health::stream_error`]).
fn log_quietly(line: std::fmt::Arguments) {
    use std::io::Write;
    let _ = writeln!(std::io::stderr(), "{line}");
}

/// Times the clock device's callbacks for [`Health`]. Lives in the callback.
struct Meter {
    health: Arc<Health>,
    /// Seconds of audio rendered since the outputs opened.
    elapsed: f64,
    last: Option<(Instant, f64)>,
    worst: f64,
    window: f64,
    overload_left: f64,
}

impl Meter {
    fn new(health: Arc<Health>) -> Self {
        Self {
            health,
            elapsed: 0.0,
            last: None,
            worst: 0.0,
            window: HEALTH_WINDOW,
            overload_left: 0.0,
        }
    }

    /// After a callback that started at `start` and rendered `period`
    /// seconds of audio.
    fn measure(&mut self, start: Instant, period: f64) {
        let now = Instant::now();
        let used = now.duration_since(start).as_secs_f64() / period;
        let late = self.last.is_some_and(|(at, before)| {
            start.duration_since(at).as_secs_f64() > LATE_CALLBACK * before.max(period)
        });
        self.last = Some((start, period));
        self.elapsed += period;
        if self.elapsed < HEALTH_WARMUP {
            return;
        }
        if used > 1.0 || late {
            self.health.count_overload();
            self.overload_left = HEALTH_WINDOW;
        } else if self.overload_left > 0.0 {
            self.overload_left -= period;
            if self.overload_left <= 0.0 {
                self.health.overload.set_bool(false);
            }
        }
        self.worst = self.worst.max(used);
        self.window -= period;
        if self.window <= 0.0 {
            let percent = (self.worst * 100.0).round();
            self.health.usage.set(percent);
            if percent > self.health.peak.get() {
                self.health.peak.set(percent);
            }
            self.worst = 0.0;
            self.window = HEALTH_WINDOW;
        }
    }
}

/// An output device and how many channels it can play.
#[derive(Clone, Debug, PartialEq)]
pub struct OutputDevice {
    pub name: String,
    pub channels: u16,
}

/// What ASIO drivers' names start with in the device lists, next to the
/// Windows Audio (WASAPI) devices.
#[cfg(windows)]
const ASIO_PREFIX: &str = "ASIO: ";

mod devices;
mod open_guard;
use devices::{asio_guard, forget, keep, kept};
pub use devices::{devices_generation, devices_scanning, rescan_devices, scan_devices, DeviceScan};
pub use open_guard::{crashed_opening, recover as recover_crashed, set_guard_file};

/// Whether the device listed as `name` is an ASIO driver's.
#[cfg(windows)]
pub fn is_asio(name: &str) -> bool {
    name.starts_with(ASIO_PREFIX)
}

/// Whether the device listed as `name` is an ASIO driver's: ASIO is only
/// on Windows.
#[cfg(not(windows))]
pub fn is_asio(_name: &str) -> bool {
    false
}

/// What raw ALSA cards' names start with in the device lists when the
/// system runs PipeWire: they open the card itself, past PipeWire.
#[cfg(target_os = "linux")]
const ALSA_PREFIX: &str = "ALSA: ";

/// Whether the system's audio goes through PipeWire: its socket was there
/// when openDJ first asked. cpal then lists PipeWire's own devices (each
/// output by name, shared with other apps, one clock for all of them),
/// and raw ALSA cards come second under [`ALSA_PREFIX`].
#[cfg(target_os = "linux")]
pub fn on_pipewire() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| cpal::default_host().id() == cpal::HostId::PipeWire)
}

/// Whether the system's audio goes through PipeWire: only on Linux.
#[cfg(not(target_os = "linux"))]
pub fn on_pipewire() -> bool {
    false
}

/// The audio systems devices are listed from, each with what its devices'
/// names start with: Windows Audio (WASAPI) and, on Windows, ASIO drivers
/// ("ASIO: Focusrite USB ASIO"); on Linux with PipeWire, PipeWire's devices
/// and then raw ALSA cards ("ALSA: hw:CARD=FLX4"); elsewhere only the
/// system's own.
fn hosts() -> Vec<(&'static str, cpal::Host)> {
    #[allow(unused_mut)]
    let mut hosts = vec![("", cpal::default_host())];
    #[cfg(windows)]
    if let Ok(asio) = cpal::host_from_id(cpal::HostId::Asio) {
        hosts.push((ASIO_PREFIX, asio));
    }
    #[cfg(target_os = "linux")]
    if on_pipewire() {
        if let Ok(alsa) = cpal::host_from_id(cpal::HostId::Alsa) {
            hosts.push((ALSA_PREFIX, alsa));
        }
    }
    hosts
}

/// The audio system a listed device name belongs to, and the device's own
/// name there.
fn host_of(name: &str) -> (cpal::Host, &str) {
    for (prefix, host) in hosts() {
        if let Some(rest) = name.strip_prefix(prefix).filter(|_| !prefix.is_empty()) {
            return (host, rest);
        }
    }
    (cpal::default_host(), name)
}

/// The output devices, for choosing between them, as last scanned (see
/// [`scan_devices`]): reading them loads no driver.
pub fn output_devices() -> Vec<OutputDevice> {
    if no_audio() {
        return Vec::new();
    }
    devices::outputs()
}

/// The input devices, for choosing between them, as last scanned.
pub fn input_devices() -> Vec<OutputDevice> {
    if no_audio() {
        return Vec::new();
    }
    devices::inputs()
}

/// The input device called `name`, or the default one for an empty name.
/// An ASIO device found before is taken as it was found (see [`find`]).
fn find_input(name: &str) -> Option<cpal::Device> {
    if name.is_empty() {
        return cpal::default_host().default_input_device();
    }
    if let Some(d) = kept(name).filter(|d| d.supports_input()) {
        return Some(d);
    }
    if devices::known_missing(name) {
        return None;
    }
    let _asio = is_asio(name).then(asio_guard);
    let (host, own) = host_of(name);
    let found = host
        .input_devices()
        .ok()
        .and_then(|mut list| list.find(|d| device_name(d) == own))
        .or_else(|| saved_before_pipewire(name, true));
    if let Some(d) = &found {
        keep(name, d);
    }
    found
}

/// The system's default output device, by name, as last scanned.
pub fn default_output_device() -> Option<String> {
    if no_audio() {
        return None;
    }
    devices::default_output()
}

/// A device saved by name before openDJ used PipeWire, when its name is
/// a raw ALSA card's: openDJ then keeps opening that card, as it did.
/// Picking a PipeWire device in Settings › Audio moves it over.
#[cfg(target_os = "linux")]
fn saved_before_pipewire(name: &str, input: bool) -> Option<cpal::Device> {
    if !on_pipewire() || name.starts_with(ALSA_PREFIX) {
        return None;
    }
    let alsa = cpal::host_from_id(cpal::HostId::Alsa).ok()?;
    let mut list = if input {
        alsa.input_devices().ok()?
    } else {
        alsa.output_devices().ok()?
    };
    list.find(|d| device_name(d) == name)
}

#[cfg(not(target_os = "linux"))]
fn saved_before_pipewire(_name: &str, _input: bool) -> Option<cpal::Device> {
    None
}

/// Whether the device listed as `name` plays through PipeWire: any but a
/// raw ALSA card, when the system runs PipeWire.
fn through_pipewire(name: &str) -> bool {
    #[cfg(target_os = "linux")]
    if name.starts_with(ALSA_PREFIX) {
        return false;
    }
    let _ = name;
    on_pipewire()
}

fn no_audio() -> bool {
    std::env::var_os("OPENDJ_NO_AUDIO").is_some()
}

fn device_name(d: &cpal::Device) -> String {
    d.description()
        .map(|d| d.name().to_string())
        .unwrap_or_else(|_| "audio device".into())
}

/// The device called `name`, or the default device for an empty name.
///
/// An ASIO device found before (by a scan or a lookup) is taken as it was
/// found: a stream opens from it by loading only its own driver, whereas
/// looking it up again loads each driver listed before it, which is slow,
/// and stops at the first one while openDJ holds another (ASIO allows one
/// driver at a time). One the last full scan didn't find isn't looked for
/// again (see [`devices::known_missing`]).
fn find(name: &str) -> Option<cpal::Device> {
    if name.is_empty() {
        return cpal::default_host().default_output_device();
    }
    if let Some(d) = kept(name).filter(|d| d.supports_output()) {
        return Some(d);
    }
    if devices::known_missing(name) {
        eprintln!(
            "audio output: {name} wasn't found by the device scan; not loading the drivers again"
        );
        return None;
    }
    look(name)
}

/// Looks the output device called `name` up afresh: for ASIO, by loading
/// the drivers in turn up to its own. One not found is forgotten.
fn look(name: &str) -> Option<cpal::Device> {
    if name.is_empty() {
        return find("");
    }
    let _asio = is_asio(name).then(asio_guard);
    let (host, own) = host_of(name);
    let found = host
        .output_devices()
        .ok()
        .and_then(|mut list| list.find(|d| device_name(d) == own))
        .or_else(|| saved_before_pipewire(name, false));
    match &found {
        Some(d) => keep(name, d),
        None => forget(name),
    }
    found
}

/// The device whose callback runs the engine: the first master route's,
/// else the first route's, else the system default.
fn clock_device(setup: &AudioSetup) -> &str {
    let mut used = setup.routes.iter().filter(|r| setup.in_use(r));
    let first = used.clone().next();
    used.find(|r| r.role == Role::Master)
        .or(first)
        .map_or("", |r| r.device.as_str())
}

/// Whether a deck or sampler output goes to another device than the
/// master's: each device keeps its own clock, so those outputs can drift
/// apart from the master and from each other by a few samples.
pub fn deck_outputs_split(setup: &AudioSetup) -> bool {
    let clock = clock_device(setup);
    setup
        .routes
        .iter()
        .any(|r| r.role.is_tap() && r.device != clock)
}

/// The sample rate the engine runs at: the one chosen if the clock device
/// can play it, else the clock device's own.
pub(crate) fn sample_rate(setup: &AudioSetup) -> f64 {
    if no_audio() {
        return 44_100.0;
    }
    let Some(device) = find(clock_device(setup)).or_else(|| find("")) else {
        return 44_100.0;
    };
    if let Some(rate) = setup.sample_rate {
        if config_at(&device, rate as f64, 1).is_some() {
            return rate as f64;
        }
    }
    device
        .default_output_config()
        .map_or(44_100.0, |c| c.sample_rate() as f64)
}

/// A stream config at `rate` with at least `channels` channels, preferring
/// float samples and the fewest channels.
fn config_at(
    device: &cpal::Device,
    rate: f64,
    channels: u16,
) -> Option<cpal::SupportedStreamConfig> {
    let mut ranges: Vec<_> = device
        .supported_output_configs()
        .ok()?
        .filter(|r| r.channels() >= channels)
        .collect();
    ranges.sort_by_key(|r| (r.sample_format() != SampleFormat::F32, r.channels()));
    let exact = ranges
        .iter()
        .find_map(|r| r.try_with_sample_rate(rate as u32));
    // iPadOS lists only the route's own rate (44.1 kHz for a DDJ-FLX4), but
    // its output unit converts from any rate: the engine keeps its own
    // rather than going silent when a controller at another rate is
    // plugged in after it started.
    #[cfg(target_os = "ios")]
    let exact = exact.or_else(|| {
        ranges.first().map(|r| {
            cpal::SupportedStreamConfig::new(
                r.channels(),
                rate as u32,
                *r.buffer_size(),
                r.sample_format(),
            )
        })
    });
    exact
}

/// The routes going to one device: (engine pair, device pair, route index).
struct DeviceRoutes {
    name: String,
    device: cpal::Device,
    routes: Vec<(usize, usize, usize)>,
}

/// Copies `pairs` of `mix` (one frame of the engine's buffer) into `out`.
fn write_pairs(out: &mut [f32], mix: &[f32], pairs: &[(usize, usize)]) {
    out.fill(0.0);
    for &(src, dst) in pairs {
        for c in 0..2 {
            if let Some(o) = out.get_mut(2 * dst + c) {
                *o = mix[2 * src + c];
            }
        }
    }
}

struct Timer {
    running: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Timer {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[derive(Clone, Copy)]
struct ExternalRouting {
    width: usize,
    pairs: [(usize, usize); 8],
    pair_count: usize,
}

impl Default for ExternalRouting {
    fn default() -> Self {
        Self {
            width: MIX_CHANNELS,
            pairs: [(0, 0); 8],
            pair_count: 1,
        }
    }
}

/// Pull handle for an external audio sink (such as Android's multi-channel USB
/// `AudioTrack`) that drives [`Engine::process`] directly instead of `cpal`.
#[derive(Clone)]
pub struct ExternalOutput {
    engine: Arc<Mutex<Engine>>,
    health: Arc<Health>,
    rate: f64,
    active: Arc<AtomicBool>,
    label: Arc<Mutex<String>>,
    routing: Arc<Mutex<ExternalRouting>>,
}

impl ExternalOutput {
    fn new(engine: Arc<Mutex<Engine>>, health: Arc<Health>, rate: f64) -> Self {
        Self {
            engine,
            health,
            rate,
            active: Arc::new(AtomicBool::new(false)),
            label: Arc::new(Mutex::new("External audio".into())),
            routing: Arc::new(Mutex::new(ExternalRouting::default())),
        }
    }

    pub fn sample_rate(&self) -> f64 {
        self.rate
    }

    pub fn is_active(&self) -> bool {
        self.active.load(Ordering::Acquire)
    }

    fn update_routing(&self, setup: &AudioSetup) {
        let width = render_width(setup);
        let mut pairs = [(0usize, 0usize); 8];
        let mut pair_count = 0usize;
        for r in setup.routes.iter().filter(|r| setup.in_use(r)) {
            if pair_count < pairs.len() {
                pairs[pair_count] = (r.role.source(), r.pair as usize);
                pair_count += 1;
            }
        }
        if let Ok(mut guard) = self.routing.lock() {
            *guard = ExternalRouting {
                width,
                pairs,
                pair_count,
            };
        }
    }

    /// Renders `out.len() / channels` interleaved frames into `out`.
    /// Intended to be called exclusively from the external audio thread while
    /// [`Self::is_active`] is true.
    pub fn render(&self, out: &mut [f32], channels: usize) {
        if channels == 0 || out.is_empty() || !self.active.load(Ordering::Acquire) {
            out.fill(0.0);
            return;
        }
        let frames = out.len() / channels;
        if frames == 0 {
            out.fill(0.0);
            return;
        }
        let routing = self.routing.try_lock().map(|g| *g).unwrap_or_default();
        let width = routing.width;
        let active_pairs = &routing.pairs[..routing.pair_count];

        thread_local! {
            static MIX_BUF: std::cell::RefCell<Vec<f32>> = const { std::cell::RefCell::new(Vec::new()) };
        }
        let start = Instant::now();
        MIX_BUF.with(|cell| {
            let mut mix = cell.borrow_mut();
            let needed = frames * width;
            if mix.len() < needed {
                mix.resize(needed, 0.0);
            }
            let mix_slice = &mut mix[..needed];
            match self.engine.try_lock() {
                Ok(mut e) => e.process(mix_slice, width),
                Err(_) => mix_slice.fill(0.0),
            }
            for (dst, src) in out
                .chunks_exact_mut(channels)
                .zip(mix_slice.chunks_exact(width))
            {
                write_pairs(dst, src, active_pairs);
            }
        });
        let elapsed = start.elapsed().as_secs_f64();
        let budget = frames as f64 / self.rate.max(1.0);
        if budget > 0.0 {
            let usage = (elapsed / budget * 100.0).clamp(0.0, 1000.0);
            self.health.usage.set(usage);
        }
    }
}

/// The running outputs. Dropping it stops them.
pub(crate) struct Outputs {
    engine: Arc<Mutex<Engine>>,
    external: ExternalOutput,
    rate: f64,
    streams: Vec<Opened>,
    timer: Option<Timer>,
    /// The clock device and rate, or why there is no sound.
    pub(crate) main_status: String,
    /// Each route's state, in the setup's order: its format, or what is wrong.
    pub(crate) route_status: Vec<String>,
    inputs: Vec<Opened>,
    /// Each open input device's channel meters (see [`Levels`]), by its
    /// name as the setup gives it.
    levels: Vec<(String, Levels)>,
    /// An input device opened only for its meters, while the input picker
    /// shows one that no input uses: its name and stream.
    watched: Option<(String, Option<Opened>)>,
    /// Each input's state, by [`InputRole::index`]: its device and format,
    /// what is wrong, or empty when it has no device.
    input_status: [String; NUM_SLOTS],
    /// Whether each open input has sent anything but silence yet. macOS
    /// sends silence to an app not allowed to use the microphone.
    heard: [Option<Arc<AtomicBool>>; NUM_SLOTS],
    /// Each open input's queue and callback size, in frames (see
    /// [`InputFeed`]): how far behind it is heard.
    delays: [Option<(Arc<AtomicUsize>, Arc<AtomicUsize>)>; NUM_SLOTS],
    health: Arc<Health>,
    /// The setup the outputs were last opened with, to reopen a lost device.
    setup: AudioSetup,
    /// When to look for a lost device next.
    retry_at: Option<Instant>,
    /// The look for a lost device, while it runs on its own thread: says
    /// whether the device is there.
    looking: Option<std::sync::mpsc::Receiver<bool>>,
    /// An input stream stopped (its device reset or went away): set from
    /// its error callback, so the inputs are reopened.
    input_lost: Arc<AtomicBool>,
    /// When to try reopening the inputs next.
    input_retry_at: Option<Instant>,
    /// The person was told the device went away.
    lost_reported: bool,
    /// The system default device's name while it plays the master because
    /// the chosen device was missing when the outputs opened.
    fell_back: Option<String>,
    /// When the outputs were last opened.
    opened_at: Instant,
    /// When an ASIO device last started opening, while the guard file
    /// names it (see [`open_guard`]).
    guarded_since: Option<Instant>,
    /// Closed for quitting (see [`Outputs::close`]): nothing opens again.
    closed: bool,
}

impl Outputs {
    pub(crate) fn new(engine: Engine, setup: &AudioSetup, health: Arc<Health>) -> Self {
        let rate = engine.sample_rate();
        let engine = Arc::new(Mutex::new(engine));
        let external = ExternalOutput::new(engine.clone(), health.clone(), rate);
        let mut o = Self {
            // The callbacks only ever try-lock, so they never wait.
            engine,
            external,
            rate,
            streams: Vec::new(),
            timer: None,
            main_status: String::new(),
            route_status: Vec::new(),
            inputs: Vec::new(),
            levels: Vec::new(),
            watched: None,
            input_status: Default::default(),
            heard: Default::default(),
            delays: Default::default(),
            health,
            setup: setup.clone(),
            retry_at: None,
            looking: None,
            input_lost: Arc::new(AtomicBool::new(false)),
            input_retry_at: None,
            lost_reported: false,
            fell_back: None,
            opened_at: Instant::now(),
            guarded_since: None,
            closed: false,
        };
        o.configure(setup);
        o
    }

    /// Closes every output and input stream and stops the stand-in timer,
    /// for good: the app is quitting. Dropping a stream joins its audio
    /// thread and unloads its driver, which only works while that thread
    /// is still alive. Left to the end of the process, Windows has already
    /// ended the thread: the join panics, or a driver waits on it and the
    /// process never ends. Whether every thread it started has finished:
    /// a look for a lost device (see [`Outputs::look_for`]) still loading
    /// drivers after 2 s is left behind.
    pub(crate) fn close(&mut self) -> bool {
        self.closed = true;
        // Quitting on its own: the devices opened didn't take openDJ down.
        open_guard::disarm();
        self.streams.clear();
        self.inputs.clear();
        self.drop_watched();
        self.timer = None;
        self.levels.clear();
        // After the sound has stopped: this can wait.
        let looked = self.looking.take().is_none_or(|rx| {
            !matches!(
                rx.recv_timeout(Duration::from_secs(2)),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout)
            )
        });
        devices::set_asio_held(false);
        looked
    }

    /// Opens the devices `setup` names, closing the ones in use.
    pub(crate) fn configure(&mut self, setup: &AudioSetup) {
        if self.closed {
            return;
        }
        self.configure_outputs(setup);
        self.configure_inputs(setup);
    }

    /// Opens the input devices `setup` names, closing the ones in use, and
    /// leaves the outputs as they are.
    pub(crate) fn configure_inputs(&mut self, setup: &AudioSetup) {
        if self.closed {
            return;
        }
        let _asio = setup
            .inputs
            .iter()
            .any(|r| is_asio(&r.device))
            .then(asio_guard);
        self.guard(setup.inputs.iter().map(|r| r.device.as_str()));
        // Stop the old streams before taking their queues from the engine.
        self.inputs.clear();
        self.levels.clear();
        self.heard = Default::default();
        self.delays = Default::default();
        self.input_lost.store(false, Ordering::Release);
        // Kept for reopening them after their device resets.
        self.setup.inputs = setup.inputs.clone();
        let mut feeds: [Option<InputFeed>; NUM_SLOTS] = Default::default();
        self.input_status = Default::default();
        // Strips playing the Mixer deck's Groove Box open no device.
        let mut grooves = [false; NUM_SLOTS];
        for r in setup
            .inputs
            .iter()
            .filter(|r| r.device == GROOVE_BOX && r.role.vinyl_deck().is_none())
        {
            grooves[r.role.index()] = true;
            self.input_status[r.role.index()] = GROOVE_BOX.to_string();
        }
        for (device, routes) in group_inputs(&setup.inputs) {
            if no_audio() {
                for r in routes {
                    self.input_status[r.role.index()] = format!("{device} unavailable");
                }
                continue;
            }
            for (i, opened) in self.open_inputs(&device, &routes, setup.buffer_frames) {
                match opened {
                    Ok((feed, status, heard)) => {
                        self.delays[i] = Some((feed.queued.clone(), feed.period.clone()));
                        feeds[i] = Some(feed);
                        self.heard[i] = Some(heard);
                        self.input_status[i] = status;
                    }
                    Err(e) => self.input_status[i] = e,
                }
            }
        }
        let mut old = Vec::new();
        if let Ok(mut engine) = self.engine.lock() {
            for (i, feed) in feeds.into_iter().enumerate() {
                if i < NUM_INPUTS {
                    engine.set_input_groove(i, grooves[i]);
                    old.push(engine.set_input(i, feed));
                } else {
                    old.push(engine.set_vinyl_feed(i - NUM_INPUTS, feed));
                }
            }
        }
        drop(old);
        // A device watched for its meters that the inputs now open is
        // metered by their stream instead.
        let watched = self.watched.take().map(|(name, _)| name);
        self.watch_input(watched.as_deref());
        self.publish_asio_held();
    }

    /// Each input's state, by [`InputRole::index`]: its device and format,
    /// what is wrong, or empty when it has no device.
    pub(crate) fn input_status(&self) -> Vec<String> {
        self.input_status
            .iter()
            .zip(&self.heard)
            .map(|(status, heard)| match heard {
                Some(h) if !h.load(Ordering::Relaxed) => format!(
                    "{status} · silent so far{}",
                    if cfg!(target_os = "macos") {
                        ": allow openDJ in System Settings › Privacy & Security › Microphone"
                    } else {
                        ""
                    }
                ),
                _ => status.clone(),
            })
            .collect()
    }

    /// How far behind each input is heard, in milliseconds, by
    /// [`InputRole::index`]: what waits in its queue plus one callback of
    /// the device. `None` for an input that isn't open.
    pub(crate) fn input_delays(&self) -> Vec<Option<f64>> {
        self.delays
            .iter()
            .map(|d| {
                d.as_ref().map(|(queued, period)| {
                    let frames = queued.load(Ordering::Relaxed) + period.load(Ordering::Relaxed);
                    frames as f64 * 1000.0 / self.rate
                })
            })
            .collect()
    }

    /// The peak of each channel of each open input device since the last
    /// call, by the device's name as the setup gives it (empty for the
    /// system default): for the input picker's meters.
    pub(crate) fn input_levels(&self) -> Vec<(String, Vec<f32>)> {
        self.levels
            .iter()
            .map(|(name, levels)| (name.clone(), levels.take()))
            .collect()
    }

    /// Meters the input device called `device` (empty for the system
    /// default) while the input picker shows it, opening it for that if no
    /// input uses it; `None` closes it again.
    pub(crate) fn watch_input(&mut self, device: Option<&str>) {
        if self.closed {
            return;
        }
        let Some(device) = device else {
            self.drop_watched();
            self.publish_asio_held();
            return;
        };
        if self.watched.as_ref().is_some_and(|(d, _)| d == device) {
            return;
        }
        self.drop_watched();
        let open = self.levels.iter().any(|(d, _)| d == device);
        let stream = if open || no_audio() {
            None
        } else {
            let _asio = is_asio(device).then(asio_guard);
            self.guard([device]);
            self.open_meter(device)
        };
        self.watched = Some((device.to_string(), stream));
        self.publish_asio_held();
    }

    fn drop_watched(&mut self) {
        if let Some((name, Some(_))) = self.watched.take() {
            self.levels.retain(|(d, _)| *d != name);
        }
    }

    /// Opens `device` with all its channels just for their meters.
    fn open_meter(&mut self, device: &str) -> Option<Opened> {
        let dev = find_input(device)?;
        let config = input_config_wide(&dev, self.rate, 1)?;
        let channels = config.channels() as usize;
        let levels = Levels::new(channels);
        // Its stream stopping is no reason to reopen the inputs.
        let lost = Arc::new(AtomicBool::new(false));
        let stream = input_stream(&dev, &config, self.setup.buffer_frames, &lost, {
            let levels = levels.clone();
            move |data: &[f32]| levels.meter(channels, data)
        })
        .map_err(|e| eprintln!("audio input {device}: {e}"))
        .ok()?;
        self.levels.push((device.to_string(), levels));
        Some(stream)
    }

    /// Opens the input device called `device` once for all of `routes`,
    /// with buffers of `frames` as the outputs have (else the device's
    /// default), and fans its channels out to one queue per input. Returns,
    /// for each input by [`InputRole::index`], its queue, status and whether
    /// it has sent anything but silence yet, or what is wrong.
    #[allow(clippy::type_complexity)]
    fn open_inputs(
        &mut self,
        device: &str,
        routes: &[InputRoute],
        frames: Option<u32>,
    ) -> Vec<(usize, Result<(InputFeed, String, Arc<AtomicBool>), String>)> {
        let label = if device.is_empty() {
            "System default"
        } else {
            device
        };
        let Some(dev) = find_input(device) else {
            return routes
                .iter()
                .map(|r| (r.role.index(), Err(format!("{label} unavailable"))))
                .collect();
        };
        let name = device_name(&dev);
        let khz = self.rate / 1000.0;
        // Inputs past the device's channels at this rate can't open; the
        // others still do.
        let mut out = Vec::new();
        let mut fits = Vec::new();
        for r in routes {
            if input_config_at(&dev, self.rate, r.channel + r.channels()).is_some() {
                fits.push(r);
            } else {
                out.push((
                    r.role.index(),
                    Err(format!(
                        "{name} can't record {} at {khz} kHz",
                        channel_names(r.channel, r.channels())
                    )),
                ));
            }
        }
        let needed = fits.iter().map(|r| r.channel + r.channels()).max();
        let Some(config) = needed.and_then(|n| input_config_wide(&dev, self.rate, n)) else {
            return out;
        };
        let period = Arc::new(AtomicUsize::new(0));
        let mut taps = Vec::new();
        let mut opened = Vec::new();
        for r in &fits {
            // Half a second of room; the engine keeps it much emptier.
            let (tx, rx) = rtrb::RingBuffer::<f32>::new((self.rate * 0.5) as usize * 2);
            let heard = Arc::new(AtomicBool::new(false));
            taps.push(Tap {
                first: r.channel as usize,
                stereo: r.channels() == 2,
                tx,
                heard: heard.clone(),
            });
            let status = format!(
                "{name} · {} · {khz} kHz",
                channel_names(r.channel, r.channels())
            );
            let feed = InputFeed {
                rx,
                period: period.clone(),
                queued: Arc::default(),
            };
            opened.push((r.role.index(), feed, status, heard));
        }
        let channels = config.channels() as usize;
        let levels = Levels::new(channels);
        let stream = input_stream(&dev, &config, frames, &self.input_lost, {
            let levels = levels.clone();
            move |data: &[f32]| {
                period.store(data.len() / channels, Ordering::Relaxed);
                fan_out(&mut taps, channels, data);
                levels.meter(channels, data);
            }
        });
        match stream {
            Ok(stream) => {
                self.inputs.push(stream);
                self.levels.push((device.to_string(), levels));
                out.extend(
                    opened
                        .into_iter()
                        .map(|(i, feed, status, heard)| (i, Ok((feed, status, heard)))),
                );
            }
            Err(e) => out.extend(opened.into_iter().map(|(i, ..)| (i, Err(e.clone())))),
        }
        out
    }

    pub(crate) fn external_output(&self) -> ExternalOutput {
        self.external.clone()
    }

    pub(crate) fn set_external_output(&mut self, active: bool, label: Option<String>) {
        if let Some(l) = label {
            if let Ok(mut guard) = self.external.label.lock() {
                *guard = l;
            }
        }
        let prev = self.external.active.swap(active, Ordering::AcqRel);
        if prev != active || active {
            let setup = self.setup.clone();
            self.configure_outputs(&setup);
        }
    }

    /// Reopens the outputs after a device went away or its stream stopped,
    /// once the clock device is there again. Call it every so often; it says
    /// what happened, for the person at the decks.
    pub(crate) fn recover(&mut self) -> Option<String> {
        if self.closed || self.external.is_active() {
            return None;
        }
        if self
            .guarded_since
            .is_some_and(|t| t.elapsed() >= open_guard::HOLD)
        {
            self.guarded_since = None;
            open_guard::disarm();
        }
        if !self.health.lost.load(Ordering::Acquire) {
            return self.recover_inputs();
        }
        let name = clock_device(&self.setup).to_string();
        // A driver that asked to be reset (after a change in its control
        // panel) is still held by the stopped streams; looking it up would
        // then stop at the first other driver listed and miss it.
        if is_asio(&name) {
            self.release_asio();
        }
        let present = self.look_for(&name)?;
        // The default device stands in for a missing chosen one: while that
        // is still missing, open the default again rather than stop. The
        // system's default is quick to find: no ASIO driver is loaded.
        let fallback = self
            .fell_back
            .clone()
            .filter(|_| !present && find("").is_some());
        let label = match &self.fell_back {
            Some(default) if !present => default.clone(),
            _ if name.is_empty() => "The system's audio output".to_string(),
            _ => name.clone(),
        };
        if !present && fallback.is_none() {
            if std::mem::replace(&mut self.lost_reported, true) {
                return None;
            }
            // The engine ran in the lost stream's callback. Run it on the
            // timer instead, so the app keeps answering (load, seek, cue)
            // while the decks stand still: frozen, a playing deck's
            // waveform jumps back and forth as the screen guesses ahead.
            self.streams.clear();
            if let Ok(mut engine) = self.engine.lock() {
                engine.pause_decks();
            }
            if self.timer.is_none() {
                self.timer = Some(self.start_timer());
            }
            self.main_status = format!("{label} went away");
            return Some(format!(
                "{label} went away, so the decks stopped. openDJ plays there again \
                 once it is back, or pick another in Settings › Audio."
            ));
        }
        self.health.lost.store(false, Ordering::Release);
        // Opening the outputs clears these.
        let reported = self.lost_reported;
        let was_fallback = self.fell_back.is_some();
        let settling = self.opened_at.elapsed() < SETTLE;
        let setup = self.setup.clone();
        self.configure_outputs(&setup);
        // The device's inputs went with it (an interface that resets takes
        // both): open them again too, or nothing comes in until the input
        // is picked again.
        self.configure_inputs(&setup);
        if reported || (was_fallback && present) {
            Some(format!("{label} is back."))
        } else if fallback.is_some() && settling {
            None
        } else {
            Some(format!("{label} stopped; openDJ reopened it."))
        }
    }

    /// Whether the output device called `name` is there, or `None` while
    /// the look is under way or not due yet. Every [`RETRY`] it looks on its
    /// own thread, so the caller (the UI) never waits: finding an ASIO
    /// device loads every installed ASIO driver in turn, which can take
    /// seconds when their hardware is unplugged.
    fn look_for(&mut self, name: &str) -> Option<bool> {
        use std::sync::mpsc::TryRecvError;
        if let Some(rx) = &self.looking {
            let present = match rx.try_recv() {
                Ok(present) => present,
                Err(TryRecvError::Empty) => return None,
                // The look panicked: count the device as missing.
                Err(TryRecvError::Disconnected) => false,
            };
            self.looking = None;
            self.retry_at = Some(Instant::now() + RETRY);
            return Some(present);
        }
        let now = Instant::now();
        if self.retry_at.is_some_and(|t| now < t) {
            return None;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let wanted = name.to_string();
        // Logged the first time and when found, not every few seconds while
        // the device stays away.
        let first = !self.lost_reported;
        let spawned = std::thread::Builder::new()
            .name("opendj-output-look".into())
            .spawn(move || {
                let started = Instant::now();
                // Looked up afresh, not taken from the device scan: the
                // device kept from before may be unplugged, and one the scan
                // missed may have been plugged in since.
                let present = look(&wanted).is_some();
                if first || present {
                    eprintln!(
                        "audio output: looked for {wanted:?} in {} ms: {}",
                        started.elapsed().as_millis(),
                        if present { "there" } else { "missing" }
                    );
                }
                // Dropped by now if the outputs were opened again meanwhile.
                let _ = tx.send(present);
            });
        match spawned {
            Ok(_) => self.looking = Some(rx),
            Err(e) => {
                eprintln!("audio output: can't look for {name:?}: {e}");
                self.retry_at = Some(now + RETRY);
            }
        }
        None
    }

    /// Reopens the inputs after one of their streams stopped, every so often
    /// until they open again.
    fn recover_inputs(&mut self) -> Option<String> {
        if !self.input_lost.load(Ordering::Acquire) {
            return None;
        }
        let now = Instant::now();
        if self.input_retry_at.is_some_and(|t| now < t) {
            return None;
        }
        self.input_retry_at = Some(now + RETRY);
        let setup = self.setup.clone();
        self.configure_inputs(&setup);
        let wanted: usize = group_inputs(&setup.inputs)
            .iter()
            .map(|(_, routes)| routes.len())
            .sum();
        let open = self.heard.iter().filter(|h| h.is_some()).count();
        if open < wanted {
            // Not back yet: try again in a while.
            self.input_lost.store(true, Ordering::Release);
            return None;
        }
        self.input_retry_at = None;
        Some("An audio input stopped; openDJ reopened it.".to_string())
    }

    /// Whether one of the open streams holds an ASIO driver.
    fn holds_asio(&self) -> bool {
        let outputs = !self.streams.is_empty()
            && self
                .setup
                .routes
                .iter()
                .zip(&self.route_status)
                .any(|(r, s)| is_asio(&r.device) && s.starts_with(|c: char| c.is_ascii_digit()));
        let inputs = !self.inputs.is_empty()
            && self
                .setup
                .inputs
                .iter()
                .any(|r| is_asio(&r.device) && self.heard[r.role.index()].is_some());
        let watched = matches!(&self.watched, Some((name, Some(_))) if is_asio(name));
        outputs || inputs || watched
    }

    /// Tells the device scan whether an ASIO driver is held (see
    /// [`devices::set_asio_held`]).
    fn publish_asio_held(&self) {
        devices::set_asio_held(self.holds_asio());
    }

    /// Closes the streams holding an ASIO driver, which unloads it.
    fn release_asio(&mut self) {
        if !self.holds_asio() {
            return;
        }
        self.streams.clear();
        self.inputs.clear();
        self.drop_watched();
        devices::set_asio_held(false);
    }

    /// Whether the system refused the audio thread real-time priority.
    /// The Session plays from `source`, or nothing; the old one comes back,
    /// to be dropped here rather than on the audio thread.
    pub(crate) fn set_session(
        &self,
        source: Option<Box<dyn crate::inputs::SessionSource>>,
    ) -> Option<Box<dyn crate::inputs::SessionSource>> {
        self.engine.lock().ok()?.set_session(source)
    }

    /// Deck `deck` reads timecode as `setup` says, or not at all (see
    /// [`crate::vinyl`]). The decoder is made here, off the audio thread,
    /// and the old one dropped here too.
    pub(crate) fn set_vinyl(
        &self,
        deck: usize,
        setup: Option<&crate::vinyl::VinylSetup>,
    ) -> Result<(), String> {
        if deck >= NUM_DECKS {
            return Err(format!("No deck {}", deck + 1));
        }
        let decoder = setup
            .map(|s| crate::vinyl::build_decoder(s, self.rate))
            .transpose()?;
        let old = self
            .engine
            .lock()
            .map_err(|_| "The engine stopped".to_string())?
            .set_vinyl_decoder(deck, decoder, setup.map_or(0.0, |s| s.lead_in));
        drop(old);
        Ok(())
    }

    pub(crate) fn realtime_denied(&self) -> bool {
        self.health.realtime_denied.load(Ordering::Relaxed)
    }

    /// Names the ASIO devices among `devices` in the guard file before
    /// they open, until they have played a few seconds (see
    /// [`open_guard`]).
    fn guard<'a>(&mut self, devices: impl IntoIterator<Item = &'a str>) {
        let asio: Vec<&str> = devices.into_iter().filter(|d| is_asio(d)).collect();
        if asio.is_empty() {
            return;
        }
        open_guard::arm(asio);
        if open_guard::is_armed() {
            self.guarded_since = Some(Instant::now());
        }
    }

    fn configure_outputs(&mut self, setup: &AudioSetup) {
        // A device scan loading drivers meanwhile would keep the ASIO
        // device's own from loading.
        let _asio = setup
            .routes
            .iter()
            .any(|r| is_asio(&r.device))
            .then(asio_guard);
        self.guard(
            setup
                .routes
                .iter()
                .filter(|r| setup.in_use(r))
                .map(|r| r.device.as_str()),
        );
        self.streams.clear();
        self.timer = None;
        self.setup = setup.clone();
        self.health.lost.store(false, Ordering::Release);
        self.lost_reported = false;
        self.retry_at = None;
        // A look still running is for the old setup.
        self.looking = None;
        self.fell_back = None;
        self.opened_at = Instant::now();
        self.route_status = vec![String::new(); setup.routes.len()];
        self.external.update_routing(setup);
        if self.external.is_active() {
            let label = self
                .external
                .label
                .lock()
                .map(|g| g.clone())
                .unwrap_or_else(|_| "External audio".into());
            let khz = self.rate / 1000.0;
            self.main_status = format!("{label} · {khz} kHz");
            for (i, r) in setup.routes.iter().enumerate() {
                self.route_status[i] = if setup.in_use(r) {
                    format!("{label} · {khz} kHz")
                } else {
                    "Not used with an external mixer".into()
                };
            }
            self.publish_asio_held();
            return;
        }
        let opened = self.open(setup);
        self.publish_asio_held();
        if let Err(e) = opened {
            eprintln!("audio output unavailable ({e}); running without sound");
            self.streams.clear();
            self.timer = Some(self.start_timer());
            self.main_status = if no_audio() {
                "No audio output".into()
            } else {
                e
            };
            for s in &mut self.route_status {
                if s.is_empty() || !s.contains("unavailable") {
                    *s = self.main_status.clone();
                }
            }
        }
    }

    fn open(&mut self, setup: &AudioSetup) -> Result<(), String> {
        if no_audio() {
            return Err("OPENDJ_NO_AUDIO is set".into());
        }
        let khz = self.rate / 1000.0;
        let buffer = setup.buffer_frames;
        // The clock goes by the name the routes use, so the routes to it are
        // grouped with it: an ASIO driver's listed name carries the "ASIO: "
        // prefix that its own name lacks. Under two names the device would be
        // opened twice, and an ASIO driver plays only its latest stream.
        let wanted = clock_device(setup);
        let found = find(wanted).filter(|_| !wanted.is_empty());
        // The chosen master device is missing (unplugged, say): the system's
        // default plays instead.
        let fell_back = !wanted.is_empty() && found.is_none();
        let (clock, clock_name) = match found {
            Some(clock) => (clock, wanted.to_string()),
            None => {
                let clock = find("").ok_or("no output device")?;
                let name = device_name(&clock);
                (clock, name)
            }
        };
        let mut moved = Vec::new();

        // Group the routes by device, the clock device first. A route to
        // channels another route already uses is left out.
        let mut devices = vec![DeviceRoutes {
            name: clock_name.clone(),
            device: clock,
            routes: Vec::new(),
        }];
        for (i, r) in setup.routes.iter().enumerate() {
            if !setup.in_use(r) {
                self.route_status[i] = "Not used with an external mixer".into();
                continue;
            }
            let name = if r.device.is_empty() {
                find("").map(|d| device_name(&d)).unwrap_or_default()
            } else {
                r.device.clone()
            };
            let mut pair = r.pair as usize;
            let mut note = None;
            let at = match devices.iter().position(|d| d.name == name) {
                Some(at) => at,
                None => match find(&name) {
                    Some(device) => {
                        devices.push(DeviceRoutes {
                            name: name.clone(),
                            device,
                            routes: Vec::new(),
                        });
                        devices.len() - 1
                    }
                    // The master plays on the default device's first pair
                    // rather than nowhere. Headphones, booth and deck outputs
                    // stay silent: the cue on the main speakers would be
                    // worse than none.
                    None if fell_back && r.role == Role::Master => {
                        note = Some(format!("{name} unavailable · playing on {clock_name}"));
                        pair = 0;
                        0
                    }
                    None => {
                        self.route_status[i] = format!("{name} unavailable");
                        continue;
                    }
                },
            };
            if let Some(&(_, _, other)) = devices[at].routes.iter().find(|x| x.1 == pair) {
                self.route_status[i] =
                    format!("same channels as {}", setup.routes[other].role.name());
                continue;
            }
            devices[at].routes.push((r.role.source(), pair, i));
            moved.extend(note.map(|n| (i, n)));
        }

        // Open the other devices first, so the clock knows where to feed.
        let mut feeds = Vec::new();
        for d in devices.drain(1..).collect::<Vec<_>>() {
            if d.routes.is_empty() {
                continue;
            }
            let needed = d
                .routes
                .iter()
                .map(|r| r.1 as u16 * 2 + 2)
                .max()
                .unwrap_or(2);
            let Some(config) = config_at(&d.device, self.rate, needed) else {
                for &(_, pair, i) in &d.routes {
                    self.route_status[i] = format!(
                        "{} unavailable at {khz} kHz with ch {} & {}",
                        d.name,
                        2 * pair + 1,
                        2 * pair + 2
                    );
                }
                continue;
            };
            let channels = config.channels() as usize;
            let width = d.routes.len() * 2;
            // A quarter second of audio in flight at most.
            let (tx, mut rx) = rtrb::RingBuffer::<f32>::new((self.rate * 0.5) as usize * width);
            let pairs: Vec<(usize, usize)> =
                d.routes.iter().enumerate().map(|(k, r)| (k, r.1)).collect();
            let mut frame = [0.0f32; OUTPUT_CHANNELS];
            match stream(
                &d.device,
                &config,
                buffer,
                &self.health,
                move |data: &mut [f32]| {
                    let frames = data.len() / channels;
                    // Keep at most two buffers queued: drop the oldest beyond that.
                    let excess = rx.slots().saturating_sub(frames * width * 2) / width * width;
                    for _ in 0..excess {
                        let _ = rx.pop();
                    }
                    for out in data.chunks_exact_mut(channels) {
                        if rx.slots() >= width {
                            for v in &mut frame[..width] {
                                *v = rx.pop().unwrap_or(0.0);
                            }
                            write_pairs(out, &frame, &pairs);
                        } else {
                            out.fill(0.0);
                        }
                    }
                },
            ) {
                Ok(s) => {
                    self.streams.push(s);
                    for &(_, _, i) in &d.routes {
                        self.route_status[i] = format!("{khz} kHz · {channels} out");
                    }
                    let sources: Vec<usize> = d.routes.iter().map(|r| r.0).collect();
                    feeds.push((tx, sources));
                }
                Err(e) => {
                    for &(_, _, i) in &d.routes {
                        self.route_status[i] = format!("{}: {e}", d.name);
                    }
                }
            }
        }

        // The clock device runs the engine and feeds the others.
        let d = devices.pop().expect("clock device");
        let needed = d
            .routes
            .iter()
            .map(|r| r.1 as u16 * 2 + 2)
            .max()
            .unwrap_or(2);
        let config = config_at(&d.device, self.rate, needed)
            .or_else(|| config_at(&d.device, self.rate, 1))
            .ok_or_else(|| format!("{clock_name} can't play at {khz} kHz"))?;
        let channels = config.channels() as usize;
        let pairs: Vec<(usize, usize)> = d.routes.iter().map(|r| (r.0, r.1)).collect();
        for &(_, pair, i) in &d.routes {
            self.route_status[i] = if 2 * pair + 2 <= channels {
                format!("{khz} kHz · {channels} out")
            } else {
                format!("{clock_name} has no ch {} & {}", 2 * pair + 1, 2 * pair + 2)
            };
        }
        let engine = self.engine.clone();
        let width = render_width(setup);
        let mut mix = vec![0.0f32; 16_384 * width];
        let mut feeds = feeds;
        let mut meter = Meter::new(self.health.clone());
        let rate = self.rate;
        self.streams.push(stream(
            &d.device,
            &config,
            buffer,
            &self.health,
            move |data: &mut [f32]| {
                let start = Instant::now();
                let frames = data.len() / channels;
                if mix.len() < frames * width {
                    mix.resize(frames * width, 0.0);
                }
                let mix = &mut mix[..frames * width];
                match engine.try_lock() {
                    Ok(mut e) => e.process(mix, width),
                    Err(_) => mix.fill(0.0),
                }
                for (out, m) in data.chunks_exact_mut(channels).zip(mix.chunks_exact(width)) {
                    write_pairs(out, m, &pairs);
                    for (tx, sources) in &mut feeds {
                        if tx.slots() >= sources.len() * 2 {
                            for &s in sources.iter() {
                                let _ = tx.push(m[2 * s]);
                                let _ = tx.push(m[2 * s + 1]);
                            }
                        }
                    }
                }
                if frames > 0 {
                    meter.measure(start, frames as f64 / rate);
                }
            },
        )?);
        let system = if through_pipewire(&clock_name) {
            " · PipeWire"
        } else {
            ""
        };
        self.main_status = match buffer_frames(&config, buffer) {
            BufferSize::Fixed(n) => format!(
                "{clock_name}{system} · {khz} kHz · {n} samples ({:.1} ms)",
                n as f64 / self.rate * 1000.0
            ),
            BufferSize::Default => format!("{clock_name}{system} · {khz} kHz"),
        };
        for (i, note) in moved {
            self.route_status[i] = note;
        }
        if fell_back {
            eprintln!("audio output: {wanted} missing; playing the master on {clock_name}");
            self.fell_back = Some(clock_name);
        }
        Ok(())
    }

    fn start_timer(&self) -> Timer {
        let running = Arc::new(AtomicBool::new(true));
        let engine = self.engine.clone();
        let rate = self.rate;
        let thread = {
            let running = running.clone();
            std::thread::Builder::new()
                .name("engine-timer".into())
                .spawn(move || {
                    const FRAMES: usize = 512;
                    let mut buf = vec![0.0f32; FRAMES * 2];
                    let period = Duration::from_secs_f64(FRAMES as f64 / rate);
                    let mut next = Instant::now();
                    while running.load(Ordering::Relaxed) {
                        if let Ok(mut e) = engine.lock() {
                            e.process(&mut buf, 2);
                        }
                        next += period;
                        if let Some(wait) = next.checked_duration_since(Instant::now()) {
                            std::thread::sleep(wait);
                        } else {
                            next = Instant::now();
                        }
                    }
                })
                .expect("spawn engine timer")
        };
        Timer {
            running,
            thread: Some(thread),
        }
    }
}

/// The buffer size to ask `config`'s device for: `frames` within its range.
fn buffer_frames(config: &cpal::SupportedStreamConfig, frames: Option<u32>) -> BufferSize {
    match (frames, config.buffer_size()) {
        (None, _) => BufferSize::Default,
        (Some(n), &SupportedBufferSize::Range { min, max }) => BufferSize::Fixed(n.clamp(min, max)),
        (Some(n), SupportedBufferSize::Unknown) => BufferSize::Fixed(n),
    }
}

/// The inputs in use (the first route for each role), grouped by device,
/// so each device is opened once.
fn group_inputs(inputs: &[InputRoute]) -> Vec<(String, Vec<InputRoute>)> {
    let mut groups: Vec<(String, Vec<InputRoute>)> = Vec::new();
    for role in InputRole::ALL {
        // A strip playing the Groove Box opens no device.
        let Some(r) = inputs
            .iter()
            .find(|r| r.role == role && r.device != GROOVE_BOX)
        else {
            continue;
        };
        match groups.iter_mut().find(|(d, _)| *d == r.device) {
            Some((_, routes)) => routes.push(r.clone()),
            None => groups.push((r.device.clone(), vec![r.clone()])),
        }
    }
    groups
}

/// One input's share of a device's stream: its channel (and the next, for
/// stereo) into its queue for the engine.
struct Tap {
    first: usize,
    stereo: bool,
    tx: rtrb::Producer<f32>,
    /// Set once its channels carry anything but silence.
    heard: Arc<AtomicBool>,
}

/// Queues each tap's frames from `data`, `channels` interleaved, as stereo
/// pairs (a mono input is heard in both sides). A full queue drops the rest
/// of the callback for that input only.
fn fan_out(taps: &mut [Tap], channels: usize, data: &[f32]) {
    for tap in taps {
        let width = if tap.stereo { 2 } else { 1 };
        if !tap.heard.load(Ordering::Relaxed)
            && data
                .chunks_exact(channels)
                .any(|f| f[tap.first..tap.first + width].iter().any(|v| *v != 0.0))
        {
            tap.heard.store(true, Ordering::Relaxed);
        }
        for frame in data.chunks_exact(channels) {
            if tap.tx.slots() < 2 {
                break;
            }
            let l = frame[tap.first];
            let r = if tap.stereo { frame[tap.first + 1] } else { l };
            let _ = tap.tx.push(l);
            let _ = tap.tx.push(r);
        }
    }
}

/// "In 1", or "In 1 & 2" for a pair.
pub fn channel_names(first: u16, count: u16) -> String {
    if count >= 2 {
        format!("In {} & {}", first + 1, first + 2)
    } else {
        format!("In {}", first + 1)
    }
}

/// Each channel's peak on an input device since it was last read, shared
/// between the device's callback, which raises them, and the app, which
/// takes them. Held as f32 bits: for levels of 0 and up, their order as
/// integers is their order as numbers, so `fetch_max` works on them.
#[derive(Clone)]
struct Levels(Arc<[AtomicU32]>);

impl Levels {
    fn new(channels: usize) -> Self {
        Self((0..channels).map(|_| AtomicU32::new(0)).collect())
    }

    /// Raises each channel's peak to the loudest of `data`, `channels`
    /// interleaved.
    fn meter(&self, channels: usize, data: &[f32]) {
        let mut peaks = [0.0f32; 64];
        let n = channels.min(self.0.len()).min(peaks.len());
        for frame in data.chunks_exact(channels) {
            for (p, v) in peaks[..n].iter_mut().zip(frame) {
                *p = p.max(v.abs());
            }
        }
        for (level, p) in self.0.iter().zip(&peaks[..n]) {
            if p.is_finite() {
                level.fetch_max(p.to_bits(), Ordering::Relaxed);
            }
        }
    }

    /// Each channel's peak since the last time, starting over.
    fn take(&self) -> Vec<f32> {
        self.0
            .iter()
            .map(|l| f32::from_bits(l.swap(0, Ordering::Relaxed)))
            .collect()
    }
}

/// An input stream config at `rate` with at least `channels` channels, and
/// all the device's own if it has more (as many as its default config has),
/// so the input picker can meter every one.
fn input_config_wide(
    device: &cpal::Device,
    rate: f64,
    channels: u16,
) -> Option<cpal::SupportedStreamConfig> {
    let own = device.default_input_config().map_or(0, |c| c.channels());
    input_config_at(device, rate, wide_channels(own, channels))
        .or_else(|| input_config_at(device, rate, channels))
}

/// The channels to open a device with: those the inputs need, or the
/// device's own (`own`, 0 if unknown) when it has more, up to 64.
fn wide_channels(own: u16, needed: u16) -> u16 {
    own.min(64).max(needed)
}

/// An input stream config at `rate` with at least `channels` channels,
/// preferring float samples and the fewest channels.
fn input_config_at(
    device: &cpal::Device,
    rate: f64,
    channels: u16,
) -> Option<cpal::SupportedStreamConfig> {
    let mut ranges: Vec<_> = device
        .supported_input_configs()
        .ok()?
        .filter(|r| r.channels() >= channels)
        .collect();
    ranges.sort_by_key(|r| (r.sample_format() != SampleFormat::F32, r.channels()));
    ranges
        .into_iter()
        .find_map(|r| r.try_with_sample_rate(rate as u32))
}

/// Opens and starts an input stream that hands `take` its audio in f32,
/// interleaved, with buffers of `frames` if the device takes them (the
/// outputs' size: a bigger input buffer is heard as delay), else its
/// default. `lost` is set if the stream stops.
fn input_stream(
    device: &cpal::Device,
    config: &cpal::SupportedStreamConfig,
    frames: Option<u32>,
    lost: &Arc<AtomicBool>,
    take: impl FnMut(&[f32]) + Send + 'static,
) -> Result<Opened, String> {
    let take = Arc::new(Mutex::new(take));
    let closing = Arc::new(AtomicBool::new(false));
    let open = |size: BufferSize| {
        let take = take.clone();
        // Only this stream's callback locks it, so it never waits.
        let take = move |data: &[f32]| {
            if let Ok(mut t) = take.try_lock() {
                t(data)
            }
        };
        let lost = lost.clone();
        let closing = closing.clone();
        let error = move |err: cpal::Error| match err.kind() {
            _ if closing.load(Ordering::Acquire) => {}
            ErrorKind::Xrun => {}
            ErrorKind::DeviceNotAvailable | ErrorKind::StreamInvalidated => {
                lost.store(true, Ordering::Release);
                log_quietly(format_args!("audio input lost: {err}"));
            }
            _ => log_quietly(format_args!("audio input error: {err}")),
        };
        match config.sample_format() {
            SampleFormat::F32 => build_input::<f32>(device, config, size, take, error),
            SampleFormat::I16 => build_input::<i16>(device, config, size, take, error),
            SampleFormat::I32 => build_input::<i32>(device, config, size, take, error),
            SampleFormat::U16 => build_input::<u16>(device, config, size, take, error),
            SampleFormat::I24 => build_input::<cpal::I24>(device, config, size, take, error),
            SampleFormat::U24 => build_input::<cpal::U24>(device, config, size, take, error),
            SampleFormat::I8 => build_input::<i8>(device, config, size, take, error),
            SampleFormat::U8 => build_input::<u8>(device, config, size, take, error),
            SampleFormat::U32 => build_input::<u32>(device, config, size, take, error),
            SampleFormat::I64 => build_input::<i64>(device, config, size, take, error),
            SampleFormat::F64 => build_input::<f64>(device, config, size, take, error),
            other => Err(format!("unsupported sample format {other:?}")),
        }
    };
    let size = buffer_frames(config, frames);
    let stream = match open(size) {
        Err(e) if size != BufferSize::Default => {
            eprintln!("audio input: {size:?} refused ({e}); using the device's default");
            open(BufferSize::Default)
        }
        other => other,
    }?;
    stream.play().map_err(|e| e.to_string())?;
    Ok(Opened { stream, closing })
}

fn build_input<T>(
    device: &cpal::Device,
    config: &cpal::SupportedStreamConfig,
    buffer_size: BufferSize,
    mut take: impl FnMut(&[f32]) + Send + 'static,
    error: impl FnMut(cpal::Error) + Send + 'static,
) -> Result<cpal::Stream, String>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let channels = config.channels() as usize;
    let mut scratch = vec![0.0f32; 16_384 * channels];
    device
        .build_input_stream::<T, _, _>(
            cpal::StreamConfig {
                buffer_size,
                ..config.config()
            },
            move |data: &[T], _| {
                if scratch.len() < data.len() {
                    // Rare: a device delivering more than asked for.
                    scratch.resize(data.len(), 0.0);
                }
                let buf = &mut scratch[..data.len()];
                for (s, d) in buf.iter_mut().zip(data) {
                    *s = <f32 as FromSample<T>>::from_sample_(*d);
                }
                take(buf);
            },
            error,
            None,
        )
        .map_err(|e| e.to_string())
}

/// Opens and starts an output stream that `fill` renders in f32, with
/// buffers of `frames` if the device takes them, else its default.
fn stream(
    device: &cpal::Device,
    config: &cpal::SupportedStreamConfig,
    frames: Option<u32>,
    health: &Arc<Health>,
    fill: impl FnMut(&mut [f32]) + Send + 'static,
) -> Result<Opened, String> {
    let fill = Arc::new(Mutex::new(fill));
    let closing = Arc::new(AtomicBool::new(false));
    let open = |size: BufferSize| {
        let fill = fill.clone();
        // Only this stream's callback locks it, so it never waits.
        let fill = move |data: &mut [f32]| {
            if let Ok(mut f) = fill.try_lock() {
                f(data)
            }
        };
        let health = health.clone();
        let closing = closing.clone();
        let error = move |err: cpal::Error| {
            if !closing.load(Ordering::Acquire) {
                health.stream_error(&err)
            }
        };
        match config.sample_format() {
            SampleFormat::F32 => build::<f32>(device, config, size, fill, error),
            SampleFormat::I16 => build::<i16>(device, config, size, fill, error),
            SampleFormat::I32 => build::<i32>(device, config, size, fill, error),
            SampleFormat::U16 => build::<u16>(device, config, size, fill, error),
            SampleFormat::I24 => build::<cpal::I24>(device, config, size, fill, error),
            SampleFormat::U24 => build::<cpal::U24>(device, config, size, fill, error),
            SampleFormat::I8 => build::<i8>(device, config, size, fill, error),
            SampleFormat::U8 => build::<u8>(device, config, size, fill, error),
            SampleFormat::U32 => build::<u32>(device, config, size, fill, error),
            SampleFormat::I64 => build::<i64>(device, config, size, fill, error),
            SampleFormat::F64 => build::<f64>(device, config, size, fill, error),
            other => Err(format!("unsupported sample format {other:?}")),
        }
    };
    let size = buffer_frames(config, frames);
    let stream = match open(size) {
        Err(e) if size != BufferSize::Default => {
            eprintln!("audio output: {size:?} refused ({e}); using the device's default");
            open(BufferSize::Default)
        }
        other => other,
    }?;
    stream.play().map_err(|e| e.to_string())?;
    Ok(Opened { stream, closing })
}

/// An open, playing stream. Dropping it closes it, and its errors from
/// then on are ignored: PipeWire reports a stream that openDJ closes as
/// disconnected, which would otherwise read as the device going away.
pub(crate) struct Opened {
    #[allow(dead_code)] // Held to keep the stream open.
    stream: cpal::Stream,
    closing: Arc<AtomicBool>,
}

impl Drop for Opened {
    fn drop(&mut self) {
        // Before `stream` closes: fields drop after this.
        self.closing.store(true, Ordering::Release);
    }
}

fn build<T>(
    device: &cpal::Device,
    config: &cpal::SupportedStreamConfig,
    buffer_size: BufferSize,
    mut fill: impl FnMut(&mut [f32]) + Send + 'static,
    error: impl FnMut(cpal::Error) + Send + 'static,
) -> Result<cpal::Stream, String>
where
    T: SizedSample + FromSample<f32>,
{
    // Scratch buffer, sized generously up front so the callback does not allocate.
    let channels = config.channels() as usize;
    let mut scratch = vec![0.0f32; 16_384 * channels];
    device
        .build_output_stream::<T, _, _>(
            cpal::StreamConfig {
                buffer_size,
                ..config.config()
            },
            move |data: &mut [T], _| {
                if scratch.len() < data.len() {
                    scratch.resize(data.len(), 0.0);
                }
                let buf = &mut scratch[..data.len()];
                fill(buf);
                for (d, s) in data.iter_mut().zip(buf.iter()) {
                    *d = T::from_sample(*s);
                }
            },
            error,
            None,
        )
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input_route(role: InputRole, device: &str, channel: u16, mono: bool) -> InputRoute {
        InputRoute {
            role,
            device: device.to_string(),
            channel,
            mono,
        }
    }

    fn tap(first: usize, stereo: bool) -> (Tap, rtrb::Consumer<f32>) {
        let (tx, rx) = rtrb::RingBuffer::new(64);
        let heard = Arc::new(AtomicBool::new(false));
        (
            Tap {
                first,
                stereo,
                tx,
                heard,
            },
            rx,
        )
    }

    fn drain(rx: &mut rtrb::Consumer<f32>) -> Vec<f32> {
        std::iter::from_fn(|| rx.pop().ok()).collect()
    }

    /// Two frames of a four-channel device: channel c of frame f is
    /// `f * 10 + c + 1`.
    const FOUR: [f32; 8] = [1.0, 2.0, 3.0, 4.0, 11.0, 12.0, 13.0, 14.0];

    #[test]
    fn a_mono_input_hears_its_channel_in_both_sides() {
        let (t, mut rx) = tap(2, false);
        let mut taps = [t];
        fan_out(&mut taps, 4, &FOUR);
        assert_eq!(drain(&mut rx), [3.0, 3.0, 13.0, 13.0]);
        assert!(taps[0].heard.load(Ordering::Relaxed));
    }

    #[test]
    fn a_stereo_input_takes_its_pair() {
        let (t, mut rx) = tap(0, true);
        fan_out(&mut [t], 4, &FOUR);
        assert_eq!(drain(&mut rx), [1.0, 2.0, 11.0, 12.0]);
    }

    #[test]
    fn two_inputs_share_one_stream_of_their_device() {
        let (a, mut ra) = tap(0, true);
        let (b, mut rb) = tap(3, false);
        let mut taps = [a, b];
        fan_out(&mut taps, 4, &FOUR);
        assert_eq!(drain(&mut ra), [1.0, 2.0, 11.0, 12.0]);
        assert_eq!(drain(&mut rb), [4.0, 4.0, 14.0, 14.0]);

        // Silence on one input's channel leaves it unheard.
        let (c, _rc) = tap(0, false);
        let (d, _rd) = tap(1, false);
        let mut taps = [c, d];
        fan_out(&mut taps, 2, &[0.0, 0.5, 0.0, 0.5]);
        assert!(!taps[0].heard.load(Ordering::Relaxed));
        assert!(taps[1].heard.load(Ordering::Relaxed));
    }

    #[test]
    fn a_full_queue_drops_only_its_own_input() {
        let (tx, mut full) = rtrb::RingBuffer::new(2);
        let a = Tap {
            first: 0,
            stereo: true,
            tx,
            heard: Arc::new(AtomicBool::new(false)),
        };
        let (b, mut rb) = tap(2, true);
        fan_out(&mut [a, b], 4, &FOUR);
        assert_eq!(drain(&mut full), [1.0, 2.0]);
        assert_eq!(drain(&mut rb), [3.0, 4.0, 13.0, 14.0]);
    }

    #[test]
    fn eight_auxiliary_inputs_by_name_and_number() {
        assert_eq!(InputRole::AUXILIARIES.len(), 8);
        for (n, role) in (1..).zip(InputRole::AUXILIARIES) {
            assert_eq!(role.aux_number(), Some(n));
            assert_eq!(InputRole::from_name(role.name()), Some(role));
            assert_eq!(role.index(), AUXILIARIES[n - 1]);
            assert!(role.can_be_stereo());
        }
        // Saved names from before stay the same.
        assert_eq!(InputRole::Auxiliary.name(), "auxiliary");
        assert_eq!(InputRole::Auxiliary3.name(), "auxiliary3");
        assert_eq!(InputRole::Microphone.aux_number(), None);
        assert_eq!(InputRole::Microphone.index(), MICROPHONE);
    }

    #[test]
    fn each_channel_of_an_input_device_has_a_meter() {
        let levels = Levels::new(4);
        // Two frames of four channels; channel 3 is silent.
        levels.meter(4, &[0.1, -0.5, 0.0, 0.2, 0.3, 0.25, 0.0, -0.9]);
        levels.meter(4, &[0.05, 0.0, 0.0, 0.0]);
        assert_eq!(levels.take(), [0.3, 0.5, 0.0, 0.9]);
        // Read, they start over.
        assert_eq!(levels.take(), [0.0; 4]);
        // A clipping channel reads over 1; garbage doesn't stick.
        levels.meter(4, &[1.5, f32::NAN, 0.0, 0.0]);
        let got = levels.take();
        assert_eq!(got[0], 1.5);
        assert_eq!(got[1], 0.0);
    }

    #[test]
    fn input_devices_open_with_all_their_channels() {
        // A four-input interface opens with all four, for the meters, even
        // when one stereo input on 1/2 is all that plays.
        assert_eq!(wide_channels(4, 2), 4);
        // An input past what the default config says still gets its own.
        assert_eq!(wide_channels(2, 6), 6);
        // Unknown, or a driver offering hundreds: what the inputs need, or
        // at most 64.
        assert_eq!(wide_channels(0, 2), 2);
        assert_eq!(wide_channels(512, 2), 64);
    }

    #[test]
    fn inputs_open_each_device_once() {
        // The saved Aux 1 to 3 routes, as before: two on the M4, one on a
        // second interface, and the microphone on the system default.
        let inputs = [
            input_route(InputRole::Auxiliary, "M4", 0, false),
            input_route(InputRole::Auxiliary3, "Other", 0, true),
            input_route(InputRole::Auxiliary2, "M4", 2, true),
            input_route(InputRole::Microphone, "", 3, true),
            // A second route for a role doesn't count.
            input_route(InputRole::Auxiliary, "Other", 1, false),
        ];
        let groups = group_inputs(&inputs);
        let summary: Vec<(&str, Vec<(InputRole, u16)>)> = groups
            .iter()
            .map(|(d, rs)| (d.as_str(), rs.iter().map(|r| (r.role, r.channel)).collect()))
            .collect();
        assert_eq!(
            summary,
            [
                ("", vec![(InputRole::Microphone, 3)]),
                (
                    "M4",
                    vec![(InputRole::Auxiliary, 0), (InputRole::Auxiliary2, 2)]
                ),
                ("Other", vec![(InputRole::Auxiliary3, 0)]),
            ]
        );
    }

    /// A meter with `seconds` of callbacks behind it, each `period` long
    /// and taking `share` of it.
    fn metered(seconds: f64, period: f64, share: f64) -> (Arc<ControlRegistry>, Meter) {
        let reg = ControlRegistry::new();
        let mut meter = Meter::new(Health::new(&reg));
        for _ in 0..(seconds / period) as usize {
            meter.measure(
                Instant::now() - Duration::from_secs_f64(period * share),
                period,
            );
        }
        (reg, meter)
    }

    fn app(reg: &ControlRegistry, item: &str) -> f64 {
        reg.get("[App]", item).unwrap().get()
    }

    #[test]
    fn measures_the_share_of_each_buffer_used() {
        let (reg, _) = metered(2.0, 0.01, 0.2);
        let usage = app(&reg, "audio_latency_usage");
        assert!((19.0..30.0).contains(&usage), "{usage}");
        assert!(app(&reg, "audio_latency_peak") >= usage);
        assert_eq!(app(&reg, "audio_latency_overload_count"), 0.0);
    }

    #[test]
    fn counts_slow_and_late_callbacks_as_dropouts() {
        let (reg, mut meter) = metered(2.0, 0.01, 0.2);
        // Took longer than its buffer.
        meter.measure(Instant::now() - Duration::from_millis(15), 0.01);
        assert_eq!(app(&reg, "audio_latency_overload_count"), 1.0);
        assert_eq!(app(&reg, "audio_latency_overload"), 1.0);
        // Came four buffers after the one before.
        meter.measure(Instant::now() + Duration::from_millis(40), 0.01);
        assert_eq!(app(&reg, "audio_latency_overload_count"), 2.0);
        // The light goes out half a second later.
        for _ in 0..60 {
            meter.measure(Instant::now(), 0.01);
        }
        assert_eq!(app(&reg, "audio_latency_overload"), 0.0);
        assert_eq!(app(&reg, "audio_latency_overload_count"), 2.0);
    }

    #[test]
    fn ignores_the_first_second() {
        let (reg, mut meter) = metered(0.5, 0.01, 0.2);
        meter.measure(Instant::now() - Duration::from_millis(15), 0.01);
        assert_eq!(app(&reg, "audio_latency_overload_count"), 0.0);
        assert_eq!(app(&reg, "audio_latency_usage"), 0.0);
    }

    fn route(role: Role, device: &str, pair: u16) -> Route {
        Route {
            role,
            device: device.into(),
            pair,
        }
    }

    #[test]
    fn renders_deck_pairs_only_up_to_the_last_one_routed() {
        let mut setup = AudioSetup::default();
        setup.routes.push(route(Role::Headphones, "", 1));
        assert_eq!(render_width(&setup), MIX_CHANNELS);
        setup.routes.push(route(Role::Deck2, "", 2));
        assert_eq!(render_width(&setup), 10);
        setup.routes.push(route(Role::Sampler, "", 3));
        assert_eq!(render_width(&setup), OUTPUT_CHANNELS);
        assert!(Role::Deck1.is_tap() && Role::Sampler.is_tap());
        assert!(!Role::Booth.is_tap());
        assert!(Role::ALL
            .iter()
            .all(|r| Role::from_name(r.name()) == Some(*r)));
    }

    #[test]
    fn warns_when_deck_outputs_leave_the_master_device() {
        let mut setup = AudioSetup {
            routes: vec![route(Role::Master, "BlackHole 16ch", 0)],
            ..AudioSetup::default()
        };
        setup.routes.push(route(Role::Deck1, "BlackHole 16ch", 1));
        setup.routes.push(route(Role::Headphones, "DDJ-FLX4", 1));
        assert!(!deck_outputs_split(&setup));
        setup.routes.push(route(Role::Deck2, "DDJ-FLX4", 0));
        assert!(deck_outputs_split(&setup));
    }

    #[test]
    fn an_external_mixer_frees_the_master_device() {
        let mut setup = AudioSetup {
            routes: vec![
                route(Role::Master, "Mac speakers", 0),
                route(Role::Deck1, "DJM-A9", 0),
                route(Role::Deck2, "DJM-A9", 1),
            ],
            ..AudioSetup::default()
        };
        assert_eq!(clock_device(&setup), "Mac speakers");
        setup.external_mixer = true;
        assert!(!setup.in_use(&setup.routes[0]));
        assert!(setup.in_use(&setup.routes[1]));
        assert_eq!(clock_device(&setup), "DJM-A9");
        assert!(!deck_outputs_split(&setup));
    }

    #[test]
    fn device_errors_count_dropouts_and_losses() {
        let reg = ControlRegistry::new();
        let health = Health::new(&reg);
        health.stream_error(&ErrorKind::Xrun.into());
        assert_eq!(app(&reg, "audio_latency_overload_count"), 1.0);
        assert!(!health.lost.load(Ordering::Acquire));
        health.stream_error(&ErrorKind::DeviceNotAvailable.into());
        assert!(health.lost.load(Ordering::Acquire));
        health.stream_error(&ErrorKind::RealtimeDenied.into());
        assert!(health.realtime_denied.load(Ordering::Relaxed));
    }

    #[test]
    fn external_output_silences_when_inactive() {
        let reg = ControlRegistry::new();
        let (engine, _input) = Engine::new(&reg, 48_000.0);
        let engine = Arc::new(Mutex::new(engine));
        let health = Health::new(&reg);
        let ext = ExternalOutput::new(engine, health, 48_000.0);
        assert!(!ext.is_active());
        assert_eq!(ext.sample_rate(), 48_000.0);

        let mut buf = vec![0.5f32; 64 * 4];
        ext.render(&mut buf, 4);
        assert!(buf.iter().all(|&s| s == 0.0));
    }

    #[test]
    fn external_output_pulls_master_and_headphone_cue_pairs() {
        let reg = ControlRegistry::new();
        let (engine, mut input) = Engine::new(&reg, 48_000.0);
        let rate = 48_000u32;
        let frames: Vec<[f32; 2]> = (0..(rate as usize / 2))
            .map(|i| {
                let s = (2.0 * std::f32::consts::PI * 440.0 * i as f32 / rate as f32).sin() * 0.5;
                [s, s]
            })
            .collect();
        let mut track = crate::track::Track::streamed("test", "1", "Test", "Tone");
        track.audio = Some(Arc::new(crate::track::Audio::from_frames(rate, frames)));
        track.duration = 0.5;
        input
            .send(crate::engine::Command::Load {
                deck: 0,
                track: Arc::new(track),
            })
            .ok()
            .unwrap();
        reg.get("[Channel1]", "volume").unwrap().set(0.0);
        reg.get("[Channel1]", "pfl").unwrap().set_bool(true);
        reg.get("[Master]", "gain").unwrap().set(1.0);
        reg.get("[Master]", "headGain").unwrap().set(1.0);
        reg.get("[Master]", "headMix").unwrap().set(-1.0);

        let setup = AudioSetup {
            routes: vec![
                Route {
                    role: Role::Master,
                    device: "Test USB".into(),
                    pair: 0,
                },
                Route {
                    role: Role::Headphones,
                    device: "Test USB".into(),
                    pair: 1,
                },
            ],
            ..AudioSetup::default()
        };
        let engine = Arc::new(Mutex::new(engine));
        let health = Health::new(&reg);
        let ext = ExternalOutput::new(engine, health, 48_000.0);
        ext.update_routing(&setup);
        ext.active.store(true, Ordering::Release);

        // Process the Load command and settle the initial fader state, then press play.
        let mut out = vec![0.0f32; 512 * 4];
        for _ in 0..4 {
            ext.render(&mut out, 4);
        }
        reg.get("[Channel1]", "play").unwrap().set_bool(true);

        // Fader down + PFL on: Master (ch 0..2) stays silent while Headphones (ch 2..4) cues the deck.
        ext.render(&mut out, 4);
        let master_peak_off = out
            .chunks_exact(4)
            .map(|f| f[0].abs().max(f[1].abs()))
            .fold(0.0f32, f32::max);
        let cue_peak_on = out
            .chunks_exact(4)
            .map(|f| f[2].abs().max(f[3].abs()))
            .fold(0.0f32, f32::max);
        assert!(
            master_peak_off < 1e-4,
            "expected silent master with fader down, got {master_peak_off}"
        );
        assert!(
            cue_peak_on > 0.05,
            "expected cue audio with PFL on, got {cue_peak_on}"
        );

        // Fader up + PFL off: settle smoothers, then Master (ch 0..2) carries audio while Headphones (ch 2..4) is silent.
        reg.get("[Channel1]", "volume").unwrap().set(1.0);
        reg.get("[Channel1]", "pfl").unwrap().set_bool(false);
        for _ in 0..4 {
            ext.render(&mut out, 4);
        }
        let master_peak_on = out
            .chunks_exact(4)
            .map(|f| f[0].abs().max(f[1].abs()))
            .fold(0.0f32, f32::max);
        let cue_peak_off = out
            .chunks_exact(4)
            .map(|f| f[2].abs().max(f[3].abs()))
            .fold(0.0f32, f32::max);
        assert!(
            master_peak_on > 0.05,
            "expected master audio with fader up, got {master_peak_on}"
        );
        assert!(
            cue_peak_off < 1e-4,
            "expected silent cue with PFL off, got {cue_peak_off}"
        );
    }
}
