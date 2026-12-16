//! The audio engine.
//!
//! It owns the same controls Mixxx's engine does (`[Channel1],play`,
//! `[Master],crossfader`, ...), plays the decks through a 3-band isolator EQ,
//! a filter and the effect units, mixes them with the crossfader and sends the
//! result to the sound card. The UI only talks to controls.
//!
//! Threads: the audio callback runs [`engine::Engine`]; loader threads put
//! tracks on decks over a wait-free queue as soon as their files are open,
//! then decode and analyse them while they play.

// Checking that HTDemucs on the GPU (burn over wgpu) can be kept in a static
// (`separation::GPU_MODEL`) goes deeper than the default 128.
#![recursion_limit = "256"]

mod ablink;
pub mod analysis;
pub mod arp;
mod auto_trim;
pub mod background;
pub mod bandwidth;
pub mod barphase;
pub mod beatphase;
pub mod beats;
pub mod beatthis;
pub mod cache;
pub mod clock_in;
mod cnn;
mod controls;
pub mod cover;
mod cqt;
pub mod decode;
pub mod drone;
pub mod dsp;
mod effects;
pub mod engine;
pub mod gridfit;
pub mod groove;
pub mod groove_dice;
pub mod groove_fills;
pub mod groove_pads;
pub mod growing;
pub mod guitar;
pub mod guitar_loop;
pub mod hardware_synth;
pub mod import;
pub mod inputs;
pub mod instant_double;
pub mod key;
pub mod key_changes;
pub mod keynet;
/// Time-stretching a source to any speed and key (Signalsmith Stretch);
/// openDJ Studio's audio clips play through it too.
pub mod keyshift;
pub mod kits;
pub mod latch;
pub mod link;
pub mod live_wave;
pub mod loader;
pub mod looper;
pub mod loudness;
pub mod lyrics;
pub mod meter;
pub mod midi_clock;
pub mod mix_order;
mod output;
pub mod paths;
pub mod patterns;
pub mod phrases;
pub mod plugins;
pub mod preview;
pub mod process;
pub mod recorder;
pub mod room_eq;
pub mod sampler;
pub mod scale;
pub mod scan;
pub mod separation;
pub mod seq;
pub mod set_chapters;
pub mod set_checks;
pub mod set_fixes;
pub mod set_render;
pub mod set_timeline;
pub mod smart_cues;
pub mod stem_file;
pub mod stems;
pub mod streams;
pub mod synth;
pub mod tags;
mod tap_tempo;
pub mod track;
pub mod vinyl;
mod visual;
pub mod vocals;
pub mod word_timing;

use std::cell::RefCell;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, RwLock};

use opendj_control::ControlRegistry;

pub use beats::{BeatGrid, GridMarker};
pub use controls::{
    deck_group, default_orientation, effect_group, effect_unit_group, eq_group, pad_fx_unit,
    quick_effect_group, size_name, stem_group, BEATJUMP_SIZES, BEATLOOP_SIZES, BEAT_FX_UNIT,
    DEFAULT_AUTO_GAIN_TARGET, EFFECTS_PER_UNIT, KEYBOARD_SEMITONES, MIC_FX_UNIT, NUM_DECKS,
    NUM_EFFECT_UNITS, NUM_HOTCUES, XFADER_CUT_IN,
};
pub use effects::{
    color_fx_name, effect_name, parameter_names, plugin_index, spectrum_of, step_effect,
    InstrumentView, NoteInput, PluginLink, SoloEffect, AVAILABLE_EFFECTS, COLOR_FX,
    DEFAULT_EFFECTS, EFFECT_MENU_ORDER, MAX_BUTTON_PARAMETERS, MAX_PARAMETERS, MAX_PLUGINS,
    PLUGIN_BASE, SCOPE_BINS, SCOPE_SAMPLES,
};
/// The Remix deck's effect and scene names, as its controls number them.
pub mod remix {
    pub use crate::effects::remix::{
        ISOLATE_EFFECTS, LEVER_EFFECTS, PAD_NAMES, ROLL_RATES, SCENES_DOWN, SCENES_UP,
    };
    pub use crate::kits::KITS;
}
pub use gridfit::GridMode;
pub use output::{
    channel_names, crashed_opening, deck_outputs_split, default_output_device, devices_generation,
    devices_scanning, input_devices, is_asio, on_pipewire, output_devices, recover_crashed,
    rescan_devices, scan_devices, set_guard_file, AudioSetup, DeviceScan, ExternalOutput,
    InputRole, InputRoute, OutputDevice, Role, Route, BUFFER_SIZES, SAMPLE_RATES,
};
pub use recorder::{RecordFormat, RecordSettings, Recorder};
pub use synth::sample_library;
pub use track::{
    hashtags, same_tag, split_tags, tag_name, Audio, Hotcue, KeyTimeline, LibraryInfo, Marker,
    MarkerKind, OverviewSlice, Protection, Source, Track, TrackTag, Waveform, WaveformBin,
    MEMORY_CUE, WAVEFORM_RATE,
};
pub use vinyl::VinylSetup;
pub use visual::VisualPositions;

/// The tracks currently loaded on each deck, with their audio, readable by the
/// UI and the waveform renderers. While a track is being analysed its entry is
/// replaced with fuller versions (more waveform, then tempo and first beat).
pub type LoadedTracks = Arc<RwLock<[Option<Arc<Track>>; NUM_DECKS]>>;

/// Messages for the person at the decks, such as why a track didn't load,
/// oldest first. The UI shows and empties them.
pub type Alerts = Arc<Mutex<Vec<String>>>;

/// The protected track loaded on a deck, if any: while one is, recording,
/// going on air, sampling and exporting are off (see [`Protection`]).
pub fn protected_loaded(loaded: &LoadedTracks) -> Option<Protection> {
    loaded
        .read()
        .ok()?
        .iter()
        .flatten()
        .find_map(|t| t.protection().cloned())
}

pub(crate) fn alert(alerts: &Alerts, message: String) {
    if let Ok(mut a) = alerts.lock() {
        a.push(message);
    }
}

/// What a sampler slot plays; see [`AudioEngine::set_sample`].
#[derive(Clone, Debug, PartialEq)]
pub enum SampleSource {
    Empty,
    /// One of [`sampler::SAMPLE_NAMES`].
    Builtin(usize),
    File(std::path::PathBuf),
}

/// Handle to the running engine. Dropping it stops playback.
pub struct AudioEngine {
    registry: Arc<ControlRegistry>,
    alerts: Alerts,
    requests: Sender<loader::LoadRequest>,
    loaded: LoadedTracks,
    visual: Arc<VisualPositions>,
    output: RefCell<output::Outputs>,
    recorder: Recorder,
    preview: Arc<Mutex<preview::PreviewInput>>,
    /// Counts preview requests, so a file still decoding for an earlier
    /// one stops.
    preview_generation: Arc<AtomicU64>,
    samplers: Arc<Mutex<sampler::SamplerInput>>,
    /// Counts each slot's sample requests, so a file still decoding for an
    /// earlier one is dropped.
    sample_generation: Arc<[AtomicU64; sampler::NUM_SAMPLERS]>,
    rate: f64,
    /// Runs audio plugins in the effect slots, when the helper is installed.
    plugins: Option<plugins::PluginHost>,
    /// Notes for each instrument input, `[Instrument1]` first.
    notes: Vec<Arc<Mutex<NoteInput>>>,
    /// What each instrument plays: notes held and a scope.
    instrument_views: Vec<Arc<InstrumentView>>,
    session_views: Vec<Arc<InstrumentView>>,
    /// Each deck's live sound as waveform slices, until the app takes them.
    live_waves: Mutex<Option<[rtrb::Consumer<live_wave::LiveSlice>; NUM_DECKS]>>,
    /// Each Groove Box's hits as played, until the app takes them.
    groove_hits: Mutex<Option<[rtrb::Consumer<groove::GrooveHit>; NUM_DECKS]>>,
    /// The master for broadcasting, until the broadcaster takes it.
    broadcast_feed: Mutex<Option<recorder::Feed>>,
    /// The main output as it leaves, for the Room EQ page's spectrum.
    spectrum_feed: Mutex<Option<recorder::Feed>>,
    /// Picks the outputs MIDI clock goes to.
    midi_clock: midi_clock::MidiClock,
    beat_clock: Arc<midi_clock::BeatClock>,
    /// The hardware synth each instrument can play instead of a plugin.
    hardware_synths: Vec<hardware_synth::HardwareSynth>,
    /// The guitar each instrument can play: its capture and cabinet.
    guitars: Vec<guitar::Guitar>,
}

/// The master output, for broadcasting: a copy of what the speakers get,
/// after the limiter. The audio thread only copies while it is active.
pub struct MasterFeed(recorder::Feed);

/// The main output as it leaves the engine, copied only while switched on.
pub struct OutputFeed(recorder::Feed);

impl OutputFeed {
    /// Moves every sample waiting (interleaved stereo) onto the end of `out`.
    pub fn drain_into(&mut self, out: &mut Vec<f32>) {
        self.0.drain_into(out);
    }

    /// Starts or stops the copying; it costs nothing while off.
    pub fn set_active(&self, on: bool) {
        self.0.set_active(on);
    }
}

impl MasterFeed {
    /// Moves every sample waiting (interleaved stereo, at the engine's
    /// rate) onto the end of `out`.
    pub fn drain_into(&mut self, out: &mut Vec<f32>) {
        self.0.drain_into(out);
    }

    /// Starts or stops the copying. While it is on, the limiter keeps true
    /// peaks under the air ceiling.
    pub fn set_active(&self, on: bool) {
        self.0.set_active(on);
    }
}

/// The plugin helper, `opendj-plugin-host`, installed beside the app.
pub fn plugin_helper() -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let name = format!("opendj-plugin-host{}", std::env::consts::EXE_SUFFIX);
    let path = exe.parent()?.join(name);
    path.is_file().then_some(path)
}

/// Creates every engine control in `registry` without starting audio, for
/// tools that only need to know which controls exist.
pub fn create_controls(registry: &Arc<ControlRegistry>) {
    let rate = 44_100.0;
    let (mut engine, _input) = engine::Engine::new(registry, rate);
    let feed = engine.take_record_feed().expect("record feed");
    Recorder::new(registry, rate, feed, LoadedTracks::default());
    meter::start(
        registry,
        rate,
        engine.take_meter_feed().expect("meter feed"),
    );
    output::Health::new(registry);
}

impl AudioEngine {
    /// Creates all engine controls in `registry` and starts audio output to
    /// the devices `setup` names. The engine runs at the main device's rate.
    pub fn start(registry: Arc<ControlRegistry>, setup: &AudioSetup) -> Self {
        let rate = output::sample_rate(setup);
        let (mut engine, input) = engine::Engine::new(&registry, rate);
        let feed = engine.take_record_feed().expect("record feed");
        meter::start(
            &registry,
            rate,
            engine.take_meter_feed().expect("meter feed"),
        );
        let broadcast_feed = engine.take_broadcast_feed();
        let spectrum_feed = engine.take_spectrum_feed();
        let preview = engine.take_preview_input().expect("preview input");
        let samplers = engine.take_sampler_input().expect("sampler input");
        let visual = engine.visual_positions();
        let plugin_link = engine.take_plugin_link().expect("plugin link");
        let notes = (0..inputs::NUM_INSTRUMENTS)
            .map(|n| Arc::new(Mutex::new(engine.take_note_input(n).expect("note input"))))
            .collect();
        let instrument_views = (0..inputs::NUM_INSTRUMENTS)
            .map(|n| engine.instrument_view(n))
            .collect();
        let session_views = (0..NUM_DECKS).map(|d| engine.session_view(d)).collect();
        let live_waves = engine.take_live_waves().expect("live waves");
        let groove_hits = engine.take_groove_hits().expect("groove hits");
        let plugins = plugin_helper().map(|helper| {
            plugins::PluginHost::start(
                &registry,
                plugin_link,
                plugins::HostOptions::new(helper, rate as u32),
            )
        });
        link::watch(engine.link_handle(), Arc::downgrade(&registry));
        looper::supply(
            engine.take_looper_supply().expect("looper supply"),
            Arc::downgrade(&registry),
            NUM_DECKS,
            rate,
        );
        let beat_clock = engine.beat_clock();
        let midi_clock = midi_clock::start(
            beat_clock.clone(),
            engine.clock_in(),
            engine.link_handle(),
            &registry,
        );
        let hardware_synths = engine
            .take_hardware_links()
            .expect("hardware links")
            .into_iter()
            .map(|link| hardware_synth::start(link, engine.link_handle(), &registry))
            .collect();
        let guitars = engine.guitars();
        let output = output::Outputs::new(engine, setup, output::Health::new(&registry));

        let loaded: LoadedTracks = Arc::new(RwLock::new(Default::default()));
        let recorder = Recorder::new(&registry, rate, feed, loaded.clone());
        let (requests, rx) = mpsc::channel();
        let alerts = Alerts::default();
        {
            let (loaded, alerts) = (loaded.clone(), alerts.clone());
            std::thread::Builder::new()
                .name("track-loader".into())
                .spawn(move || loader::run(rx, input, loaded, alerts))
                .expect("spawn track loader");
        }
        Self {
            registry,
            alerts,
            requests,
            loaded,
            visual,
            output: RefCell::new(output),
            recorder,
            preview: Arc::new(Mutex::new(preview)),
            preview_generation: Arc::default(),
            samplers: Arc::new(Mutex::new(samplers)),
            sample_generation: Arc::default(),
            rate,
            plugins,
            notes,
            instrument_views,
            session_views,
            live_waves: Mutex::new(Some(live_waves)),
            groove_hits: Mutex::new(Some(groove_hits)),
            broadcast_feed: Mutex::new(broadcast_feed),
            spectrum_feed: Mutex::new(spectrum_feed),
            midi_clock,
            beat_clock,
            hardware_synths,
            guitars,
        }
    }

    /// Loads or unloads a hardware synth on instrument `n` (0 for
    /// `[Instrument1]`).
    pub fn hardware_synth(&self, n: usize) -> hardware_synth::HardwareSynth {
        self.hardware_synths[n.min(self.hardware_synths.len() - 1)].clone()
    }

    /// Loads the amp capture and cabinet of instrument `n`'s guitar (see
    /// [`guitar`]).
    pub fn guitar(&self, n: usize) -> guitar::Guitar {
        self.guitars[n.min(self.guitars.len() - 1)].clone()
    }

    /// MIDI clock out: which outputs it sends to.
    pub fn midi_clock(&self) -> midi_clock::MidiClock {
        self.midi_clock.clone()
    }

    /// The master deck's beat and tempo as each buffer is heard (tempo 0
    /// while no deck plays), for the Session to follow.
    pub fn beat_clock(&self) -> Arc<midi_clock::BeatClock> {
        self.beat_clock.clone()
    }

    /// Plays the Session (openDJ Studio's clips) from `source` on its own
    /// channel, `[Session1]`, or nothing. Returns the source it played
    /// before.
    pub fn set_session(
        &self,
        source: Option<Box<dyn inputs::SessionSource>>,
    ) -> Option<Box<dyn inputs::SessionSource>> {
        self.output.borrow().set_session(source)
    }

    /// Deck `deck` (0 to 3) reads timecode vinyl as `setup` says, from its
    /// timecode input ([`InputRole::Vinyl1`] to `Vinyl4`), or not at all.
    /// The record drives the deck while `vinylcontrol_enabled` is on. Fails
    /// for an unknown timecode, and in openDJ Lite, which has no decoder.
    pub fn set_vinyl(&self, deck: usize, setup: Option<&VinylSetup>) -> Result<(), String> {
        self.output.borrow().set_vinyl(deck, setup)
    }

    /// The timecodes this build reads: each name for [`VinylSetup`] and its
    /// description. None in openDJ Lite.
    pub fn vinyl_timecodes() -> Vec<(&'static str, &'static str)> {
        vinyl::timecodes()
    }

    /// The master output for broadcasting; there is only one, so later
    /// calls get `None`.
    pub fn take_master_feed(&self) -> Option<MasterFeed> {
        self.broadcast_feed.lock().ok()?.take().map(MasterFeed)
    }

    /// The main output as it leaves the engine, after Room EQ, for drawing
    /// its spectrum; there is only one.
    pub fn take_output_feed(&self) -> Option<OutputFeed> {
        self.spectrum_feed.lock().ok()?.take().map(OutputFeed)
    }

    /// The rate the engine runs at, in Hz.
    pub fn sample_rate(&self) -> f64 {
        self.rate
    }

    /// The instruments the Instrument input can load
    /// (`[Instrument1],instrument` 1 is the first).
    pub fn set_instruments(&self, entries: Vec<plugins::PluginEntry>) {
        if let Some(p) = &self.plugins {
            p.set_instruments(entries);
        }
    }

    /// Keeps each plugin's sound in `folder` between uses and sessions (see
    /// [`plugins::PluginHost::set_sound_folder`]).
    pub fn set_plugin_sound_folder(&self, folder: std::path::PathBuf) {
        if let Some(p) = &self.plugins {
            p.set_sound_folder(folder);
        }
    }

    /// Instrument `n`'s plugin key and its whole sound now, for a preset
    /// (see [`plugins::PluginHost::instrument_sound`]); `n` 0 is
    /// `[Instrument1]`.
    pub fn instrument_sound(&self, n: usize) -> Result<(String, Vec<u8>), String> {
        match &self.plugins {
            Some(p) => p.instrument_sound(n),
            None => Err("this build hosts no plugins".into()),
        }
    }

    /// Gives instrument `n`'s plugin `key` a preset's sound (see
    /// [`plugins::PluginHost::load_instrument_sound`]).
    pub fn load_instrument_sound(&self, n: usize, key: &str, data: Vec<u8>) -> Result<(), String> {
        match &self.plugins {
            Some(p) => p.load_instrument_sound(n, key, data),
            None => Err("this build hosts no plugins".into()),
        }
    }

    /// Loads one of plugin `key`'s own presets on instrument `n` (see
    /// [`plugins::PluginHost::load_instrument_preset`]).
    pub fn load_instrument_preset(
        &self,
        n: usize,
        key: &str,
        reference: &str,
    ) -> Result<(), String> {
        match &self.plugins {
            Some(p) => p.load_instrument_preset(n, key, reference),
            None => Err("this build hosts no plugins".into()),
        }
    }

    /// Hands instrument `n`'s plugin sound `changes` over in order and
    /// returns at once (see [`plugins::PluginHost::tell`]): the UI never
    /// waits on the plugin host. A change that fails is shown as an alert
    /// starting with `what`.
    pub fn tell_instrument(&self, n: usize, changes: Vec<plugins::SoundChange>, what: &str) {
        let Some(p) = &self.plugins else {
            self.alert(format!("{what}: this build hosts no plugins."));
            return;
        };
        let (alerts, what) = (self.alerts.clone(), what.to_string());
        p.tell(n, changes, move |result| {
            if let Err(e) = result {
                alert(&alerts, format!("{what}: {e}."));
            }
        });
    }

    /// Instrument `n`'s display file for the deck (see
    /// `opendj_plugin_host::display`); none while no plugin plays there.
    pub fn instrument_display(&self, n: usize) -> Option<std::path::PathBuf> {
        self.plugins.as_ref()?.instrument_display(n)
    }

    /// Effect slot `slot` of unit `unit`'s display file and plugin name.
    pub fn slot_display(&self, unit: usize, slot: usize) -> Option<(std::path::PathBuf, String)> {
        self.plugins.as_ref()?.slot_display(unit, slot)
    }

    /// Instrument `n`'s parameter names, for its knobs
    /// (`[InstrumentN],parameterK` is the K-th); empty while none plays.
    pub fn instrument_parameters(&self, n: usize) -> Vec<String> {
        if let Some(synth) = self.hardware_synths.get(n) {
            let names = synth.names();
            if !names.is_empty() {
                return names;
            }
        }
        self.plugins
            .as_ref()
            .map_or_else(Vec::new, |p| p.instrument_parameters(n))
    }

    /// A name for each page of 8 of instrument `n`'s knobs, from its maker
    /// ("" for none); empty while none plays or it names none.
    pub fn instrument_pages(&self, n: usize) -> Vec<String> {
        self.plugins
            .as_ref()
            .map_or_else(Vec::new, |p| p.instrument_pages(n))
    }

    /// Every parameter of instrument `n`'s plugin, (id, name), to pick
    /// from for a knob; empty while none plays.
    pub fn instrument_all_parameters(&self, n: usize) -> Vec<(u32, String)> {
        self.plugins
            .as_ref()
            .map_or_else(Vec::new, |p| p.instrument_all_parameters(n))
    }

    /// The parameter id each of instrument `n`'s knobs turns.
    pub fn instrument_knob_ids(&self, n: usize) -> Vec<u32> {
        self.plugins
            .as_ref()
            .map_or_else(Vec::new, |p| p.instrument_knob_ids(n))
    }

    /// Instrument `n`'s knobs the DJ picked a parameter for: (knob from 0,
    /// parameter id).
    pub fn instrument_picks(&self, n: usize) -> Vec<(usize, u32)> {
        self.plugins
            .as_ref()
            .map_or_else(Vec::new, |p| p.instrument_picks(n))
    }

    /// Puts parameter `id` on instrument `n`'s knob `knob` (from 0), or
    /// (none) gives it back to the plugin's own choice; the instrument
    /// restarts with its sound to take it.
    pub fn pick_instrument_knob(
        &self,
        n: usize,
        knob: usize,
        id: Option<u32>,
    ) -> Result<(), String> {
        match &self.plugins {
            Some(p) => p.pick_instrument_knob(n, knob, id),
            None => Err("this build hosts no plugins".into()),
        }
    }

    /// Follows the values of instrument `n`'s parameters `ids` (up to 32;
    /// empty stops), read by [`AudioEngine::instrument_watched`].
    pub fn watch_instrument(&self, n: usize, ids: Vec<u32>) {
        if let Some(p) = &self.plugins {
            p.watch_instrument(n, ids);
        }
    }

    /// The followed parameters' ids and values from 0 to 1 (-1 not read
    /// yet).
    pub fn instrument_watched(&self, n: usize) -> (Vec<u32>, Vec<f32>) {
        self.plugins
            .as_ref()
            .map_or_else(Default::default, |p| p.instrument_watched(n))
    }

    /// Sets all of the knob picks of the plugin instrument `n` plays at
    /// once; empty gives every knob back to the plugin's own choice.
    pub fn repick_instrument(&self, n: usize, picks: Vec<(usize, u32)>) -> Result<(), String> {
        match &self.plugins {
            Some(p) => p.repick_instrument(n, picks),
            None => Err("this build hosts no plugins".into()),
        }
    }

    /// Sets all of instrument plugin `key`'s knob picks on instrument `n`,
    /// as a preset has them.
    pub fn set_instrument_picks(
        &self,
        n: usize,
        key: &str,
        picks: Vec<(usize, u32)>,
    ) -> Result<(), String> {
        match &self.plugins {
            Some(p) => p.set_instrument_picks(n, key, picks),
            None => Err("this build hosts no plugins".into()),
        }
    }

    /// Keeps every running plugin's sound and stops the plugins, waiting
    /// until done. Call when quitting.
    pub fn shut_down_plugins(&self) {
        if let Some(p) = &self.plugins {
            p.shut_down();
        }
    }

    /// Closes the audio devices and the MIDI clock's ports for quitting,
    /// while every thread is still alive: the engine itself is often still
    /// held by the window's handlers when the app returns, and dropping its
    /// streams at the very end of the process panics or hangs. Afterwards
    /// nothing plays and no device opens again. Whether every thread it
    /// waited on finished: one stuck in a driver is left behind.
    pub fn close_devices(&self) -> bool {
        // The sound first, then the clock's MIDI ports.
        let outputs = self.output.borrow_mut().close();
        let clock = self
            .midi_clock
            .shut_down_within(std::time::Duration::from_secs(2));
        outputs && clock
    }

    /// Where notes for instrument `n` (0 for `[Instrument1]`) go in, from
    /// any thread.
    pub fn note_input(&self, n: usize) -> Arc<Mutex<NoteInput>> {
        self.notes[n.min(self.notes.len() - 1)].clone()
    }

    /// What instrument `n` plays: the notes held and a scope of its sound,
    /// for the deck playing it to show.
    pub fn instrument_view(&self, n: usize) -> Arc<InstrumentView> {
        self.instrument_views[n.min(self.instrument_views.len() - 1)].clone()
    }

    /// What deck `d` shows in its instrument face's scope while it plays
    /// one Session track: the track's sound, before or after the deck's
    /// effects.
    pub fn session_view(&self, d: usize) -> Arc<InstrumentView> {
        self.session_views[d.min(self.session_views.len() - 1)].clone()
    }

    /// Each deck's sound while it plays a live source (an input, an
    /// instrument or the Groove Box), a slice every millisecond, for its
    /// scrolling waveform. There is one set; later calls get `None`.
    pub fn take_live_waves(&self) -> Option<[rtrb::Consumer<live_wave::LiveSlice>; NUM_DECKS]> {
        self.live_waves.lock().ok()?.take()
    }

    /// Each Groove Box's hits as it plays them, with the beat each fell on,
    /// for its deck's step lanes. There is one set; later calls get `None`.
    pub fn take_groove_hits(&self) -> Option<[rtrb::Consumer<groove::GrooveHit>; NUM_DECKS]> {
        self.groove_hits.lock().ok()?.take()
    }

    /// Whether audio plugins can run: the helper is installed.
    pub fn plugins_available(&self) -> bool {
        self.plugins.is_some()
    }

    /// The plugins the effect slots can load, after the built-in effects.
    pub fn set_plugins(&self, entries: Vec<plugins::PluginEntry>) {
        if let Some(p) = &self.plugins {
            p.set_plugins(entries);
        }
    }

    /// What happened to plugins since the last call (crashes, failures).
    fn plugin_events(&self) -> Vec<plugins::PluginEvent> {
        self.plugins
            .as_ref()
            .map(|p| p.events())
            .unwrap_or_default()
    }

    /// Puts `track` in the preview player (`[PreviewDeck1]`, heard in the
    /// headphones only) at its start, playing if `play`, or empties it. The
    /// file is opened and decoded in the background; it plays while decoding.
    pub fn preview(&self, track: Option<&Track>, play: bool) {
        let generation = self.preview_generation.fetch_add(1, Ordering::AcqRel) + 1;
        let Some(track) = track else {
            if let Ok(mut p) = self.preview.lock() {
                p.send(None, false);
            }
            return;
        };
        let source = track.source.clone();
        let base = track.clone();
        let input = self.preview.clone();
        let current = self.preview_generation.clone();
        let spawned = std::thread::Builder::new()
            .name("preview".into())
            .spawn(move || {
                let latest = || current.load(Ordering::Acquire) == generation;
                let send = |audio: Arc<Audio>| {
                    if latest() {
                        if let Ok(mut p) = input.lock() {
                            p.send(Some(audio), play);
                        }
                    }
                };
                match &source {
                    Source::Synth { seed } => send(Arc::new(synth::render(&base, *seed))),
                    Source::Stream { service, id } => {
                        if let Ok(audio) = streams::decode(service, id) {
                            send(audio);
                        }
                    }
                    Source::File(path) => match decode::Decoder::open(path) {
                        Ok(d) if d.length_known() => {
                            send(d.audio().clone());
                            let _ = d.run(|_| latest());
                        }
                        Ok(d) => {
                            if let Ok(audio) = d.run(|_| latest()) {
                                send(audio);
                            }
                        }
                        Err(e) => eprintln!("can't preview {}: {e}", path.display()),
                    },
                }
            });
        if let Err(e) = spawned {
            eprintln!("could not start the preview: {e}");
        }
    }

    /// Streams the file at `path` into the preview player from `from`
    /// seconds, playing if `play`: decoded a few seconds ahead of the
    /// playhead, so a long recording is never held whole. Seek by calling it
    /// again; the old stream stops.
    pub fn preview_stream(&self, path: std::path::PathBuf, from: f64, play: bool) {
        let generation = self.preview_generation.fetch_add(1, Ordering::AcqRel) + 1;
        let input = self.preview.clone();
        let current = self.preview_generation.clone();
        let spawned = std::thread::Builder::new()
            .name("preview".into())
            .spawn(move || {
                let latest = || current.load(Ordering::Acquire) == generation;
                if let Err(e) = stream_preview(&path, from, play, &input, latest) {
                    eprintln!("can't play {}: {e}", path.display());
                }
            });
        if let Err(e) = spawned {
            eprintln!("could not start the preview: {e}");
        }
    }

    /// Puts the file at `path` in the preview player, playing, while it's
    /// still being downloaded: it will hold `size` bytes, and plays as far
    /// as they've come. Reading stops once something else is previewed.
    pub fn preview_download(&self, path: std::path::PathBuf, size: u64) {
        let generation = self.preview_generation.fetch_add(1, Ordering::AcqRel) + 1;
        let input = self.preview.clone();
        let current = self.preview_generation.clone();
        let spawned = std::thread::Builder::new()
            .name("preview".into())
            .spawn(move || {
                let latest = {
                    let current = current.clone();
                    move || current.load(Ordering::Acquire) == generation
                };
                let wanted: Arc<dyn Fn() -> bool + Send + Sync> = Arc::new(latest.clone());
                match decode::Decoder::open_growing(&path, size, wanted) {
                    // Plays at once, even with no length yet: it's only a
                    // taste, and waiting for the whole file would defeat it.
                    Ok(d) => {
                        if latest() {
                            if let Ok(mut p) = input.lock() {
                                p.send(Some(d.audio().clone()), true);
                            }
                        }
                        let _ = d.run(|_| latest());
                    }
                    Err(e) => eprintln!("can't preview {}: {e}", path.display()),
                }
            });
        if let Err(e) = spawned {
            eprintln!("could not start the preview: {e}");
        }
    }

    /// Puts the built-in sound `n`, the audio file at a path, or nothing on
    /// sampler slot `slot`. Files are decoded in the background; one that
    /// can't be read, or is too long, leaves the slot as it was, and
    /// `done` hears why. `done` gets the sample's length in seconds, and
    /// isn't called when a later request for the slot overtook this one.
    pub fn set_sample(
        &self,
        slot: usize,
        sample: SampleSource,
        done: impl FnOnce(Result<f64, String>) + Send + 'static,
    ) {
        let Some(counter) = self.sample_generation.get(slot) else {
            return;
        };
        let generation = counter.fetch_add(1, Ordering::AcqRel) + 1;
        let (input, all, rate) = (
            self.samplers.clone(),
            self.sample_generation.clone(),
            self.rate,
        );
        let current = move || all[slot].load(Ordering::Acquire) == generation;
        let send = move |sample: Option<sampler::Sample>| {
            let seconds = sample.as_ref().map_or(0.0, |s| s.seconds());
            let sent = input
                .lock()
                .map(|mut i| i.send(slot, sample.map(Arc::new)))
                .unwrap_or(false);
            if sent {
                Ok(seconds)
            } else {
                Err("The sampler is busy, try again.".to_owned())
            }
        };
        match sample {
            SampleSource::Empty => done(send(None)),
            SampleSource::Builtin(n) => done(send(Some(sampler::Sample::builtin(n, rate)))),
            SampleSource::File(path) => {
                let spawned = std::thread::Builder::new()
                    .name("sample-loader".into())
                    .spawn(move || {
                        let loaded = sampler::Sample::load(&path, rate);
                        if current() {
                            done(loaded.and_then(|s| send(Some(s))));
                        }
                    });
                if let Err(e) = spawned {
                    eprintln!("could not load the sample: {e}");
                }
            }
        }
    }

    /// Plays a sampler sound in the headphones, through the preview player.
    pub fn preview_sample(&self, sample: SampleSource) {
        let generation = self.preview_generation.fetch_add(1, Ordering::AcqRel) + 1;
        let (input, current, rate) = (
            self.preview.clone(),
            self.preview_generation.clone(),
            self.rate,
        );
        let play = move |s: sampler::Sample| {
            if current.load(Ordering::Acquire) == generation {
                if let Ok(mut p) = input.lock() {
                    p.send(Some(Arc::new(s.to_audio())), true);
                }
            }
        };
        match sample {
            SampleSource::Empty => {}
            SampleSource::Builtin(n) => play(sampler::Sample::builtin(n, rate)),
            SampleSource::File(path) => {
                let _ = std::thread::Builder::new()
                    .name("preview".into())
                    .spawn(move || match sampler::Sample::load(&path, rate) {
                        Ok(s) => play(s),
                        Err(e) => eprintln!("can't preview {}: {e}", path.display()),
                    });
            }
        }
    }

    /// Puts `track` on `deck` as soon as its file is open; decoding and
    /// analysis carry on in the background (see [`loader`]).
    /// Unless `[Controls],AllowTrackLoadToPlayingDeck` is on, a deck that is
    /// playing keeps its track and this returns false.
    pub fn load_track(&self, deck: usize, track: Arc<Track>) -> bool {
        let on =
            |group: &str, key: &str| self.registry.get(group, key).is_some_and(|c| c.get_bool());
        if on(&deck_group(deck), "play") && !on("[Controls]", "AllowTrackLoadToPlayingDeck") {
            alert(
                &self.alerts,
                format!(
                    "Deck {} is playing, so the track wasn't loaded. Stop the deck first, \
                     or turn off Protect playing decks in Settings.",
                    deck + 1
                ),
            );
            return false;
        }
        // The deck shows the track's name and tags from now on, before its
        // file is even opened.
        loader::ask(deck, &track);
        let _ = self.requests.send(loader::LoadRequest {
            deck,
            track: track.clone(),
        });
        self.recorder.track_loaded(deck, &track);
        self.prepare_hq_stems_auto(&track, true);
        true
    }

    /// Records the master mix; see [`recorder`].
    pub fn recorder(&self) -> &Recorder {
        &self.recorder
    }

    /// Shows `message` to the person at the decks.
    pub fn alert(&self, message: String) {
        alert(&self.alerts, message);
    }

    /// Alerts since the last call, oldest first. Also reopens an audio
    /// output that went away once it is back, so call it every so often.
    pub fn take_alerts(&self) -> Vec<String> {
        let mut alerts: Vec<String> = self
            .alerts
            .lock()
            .map(|mut a| std::mem::take(&mut *a))
            .unwrap_or_default();
        if let Ok(mut output) = self.output.try_borrow_mut() {
            alerts.extend(output.recover());
        }
        alerts.extend(self.plugin_events().into_iter().map(|e| e.to_string()));
        alerts
    }

    /// Whether the system refused the audio thread real-time priority, so
    /// a busy computer is more likely to make it drop out.
    pub fn realtime_denied(&self) -> bool {
        self.output.borrow().realtime_denied()
    }

    /// Shows `cover` as the album art of every deck with the file at
    /// `path` loaded, after the file's cover was changed.
    pub fn set_cover(&self, path: &std::path::Path, cover: Option<Arc<cover::Cover>>) {
        let mut loaded = self.loaded.write().unwrap();
        for slot in loaded.iter_mut() {
            if let Some(t) = slot
                .as_ref()
                .filter(|t| matches!(&t.source, Source::File(p) if p == path))
            {
                *slot = Some(Arc::new(Track {
                    cover: cover.clone(),
                    ..(**t).clone()
                }));
            }
        }
    }

    pub fn loaded_tracks(&self) -> LoadedTracks {
        self.loaded.clone()
    }

    /// Play positions to draw from, smooth between audio buffers.
    pub fn visual_positions(&self) -> Arc<VisualPositions> {
        self.visual.clone()
    }

    /// Switches the outputs to the routes `setup` lists, and the inputs to
    /// its inputs.
    pub fn set_outputs(&self, setup: &AudioSetup) {
        self.output.borrow_mut().configure(setup);
    }

    /// Returns a pull-mode render handle for an external audio sink (such as
    /// Android's multi-channel USB `AudioTrack`).
    pub fn external_output(&self) -> ExternalOutput {
        self.output.borrow().external_output()
    }

    /// Hands audio clocking over to (or takes it back from) an external pull
    /// sink. While active, `cpal` output streams are closed so the external
    /// thread is the sole driver of `Engine::process`.
    pub fn set_external_output(&self, active: bool, label: Option<String>) {
        self.output.borrow_mut().set_external_output(active, label);
    }

    /// Switches the microphone and auxiliary inputs to the devices `setup`
    /// lists, leaving the outputs playing.
    pub fn set_inputs(&self, setup: &AudioSetup) {
        self.output.borrow_mut().configure_inputs(setup);
    }

    /// Each input's state, by [`InputRole::index`]: its device and format,
    /// what is wrong with it, or empty when it has none.
    pub fn input_status(&self) -> Vec<String> {
        self.output.borrow().input_status()
    }

    /// The peak (0 to 1 and up, linear) of each channel of each open input
    /// device since the last call, by the device's name as
    /// [`InputRoute::device`] gives it: the input picker's meters.
    pub fn input_levels(&self) -> Vec<(String, Vec<f32>)> {
        self.output.borrow().input_levels()
    }

    /// How far behind each input is heard, in ms, by [`InputRole::index`]:
    /// its queue plus one device callback; `None` while it isn't open.
    pub fn input_delays(&self) -> Vec<Option<f64>> {
        self.output.borrow().input_delays()
    }

    /// Meters every channel of the input device called `device` (empty for
    /// the system default) while the input picker shows it, opening it if
    /// no input uses it; `None` once the picker closes.
    pub fn watch_input(&self, device: Option<&str>) {
        self.output.borrow_mut().watch_input(device);
    }

    /// Prepares high-quality stems for `track` in the background (see
    /// [`stems::separate`]); when they are ready, they take over on any deck
    /// the track is loaded on. Check on it with [`stems::separation`].
    pub fn prepare_hq_stems(&self, track: &Track) {
        self.prepare_hq(track, false);
    }

    /// Prepares high-quality stems for `track` the way loading and Analyze
    /// Track do when Settings › Analysis › High quality stems is on (see
    /// [`separation::hq_auto`]): nothing when it is off, and nothing for
    /// recordings over an hour (mixed sets). `first` puts it ahead of the
    /// separations waiting (a track just loaded on a deck).
    pub fn prepare_hq_stems_auto(&self, track: &Track, first: bool) {
        if separation::hq_auto() && track.duration <= MAX_AUTO_HQ_SECONDS {
            self.prepare_hq(track, first);
        }
    }

    fn prepare_hq(&self, track: &Track, first: bool) {
        let Source::File(path) = &track.source else {
            return;
        };
        if stems::find(path).is_some() {
            return;
        }
        let loaded = self.loaded.clone();
        let file = path.clone();
        let live = {
            let (loaded, registry, file) =
                (self.loaded.clone(), self.registry.clone(), path.clone());
            // The decks with the track, a playing one first, and where
            // each plays.
            move || {
                let decks = loaded.read().unwrap();
                let mut live: Vec<(bool, Arc<Audio>, usize)> = decks
                    .iter()
                    .enumerate()
                    .filter_map(|(d, t)| {
                        let t = t.as_ref()?;
                        if !matches!(&t.source, Source::File(p) if *p == file) {
                            return None;
                        }
                        let audio = t.audio.clone()?;
                        let group = controls::deck_group(d);
                        let get = |key: &str| registry.get(&group, key).map_or(0.0, |c| c.get());
                        let at =
                            (get("playposition").clamp(0.0, 1.0) * audio.len() as f64) as usize;
                        Some((get("play") > 0.0, audio, at))
                    })
                    .collect();
                live.sort_by_key(|(playing, _, _)| !playing);
                live.into_iter().map(|(_, a, at)| (a, at)).collect()
            }
        };
        let separate = if first {
            stems::separate_first
        } else {
            stems::separate
        };
        separate(path, live, move |result| {
            let source = match result {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("stem separation failed: {e}");
                    return;
                }
            };
            let decks: Vec<_> = loaded.read().unwrap().iter().flatten().cloned().collect();
            // Room for these: the stems used longest ago go, never ones
            // loaded on a deck.
            let mut keep = loaded_paths(&decks);
            keep.push(file.clone());
            separation::trim_cache(&keep);
            for t in decks {
                let here = matches!(&t.source, Source::File(p) if *p == file);
                if let (true, Some(audio)) = (here, &t.audio) {
                    if let Err(e) = loader::load_stems(audio, &source, || true) {
                        eprintln!("could not load stems: {e}");
                    }
                }
            }
        });
    }

    /// The device running the engine, or why there is no sound.
    pub fn status(&self) -> String {
        self.output.borrow().main_status.clone()
    }

    /// Each route's state, in the setup's order.
    pub fn route_status(&self) -> Vec<String> {
        self.output.borrow().route_status.clone()
    }
}

/// The longest track loading or Analyze Track separates into high-quality
/// stems unasked: an hour. Longer ones are mixed sets.
const MAX_AUTO_HQ_SECONDS: f64 = 3600.0;

/// The files of `tracks`.
fn loaded_paths(tracks: &[Arc<Track>]) -> Vec<std::path::PathBuf> {
    tracks
        .iter()
        .filter_map(|t| match &t.source {
            Source::File(p) => Some(p.clone()),
            _ => None,
        })
        .collect()
}

/// Decodes `path` from `from` seconds into a ring the preview player reads,
/// for [`AudioEngine::preview_stream`]; returns once `latest` turns false,
/// the player lets the stream go, or the file ends.
fn stream_preview(
    path: &std::path::Path,
    from: f64,
    play: bool,
    input: &Mutex<preview::PreviewInput>,
    latest: impl Fn() -> bool,
) -> Result<(), String> {
    /// Seconds decoded ahead of the playhead.
    const AHEAD: usize = 4;
    let mut decoder = decode::Decoder::open(path)?;
    let rate = decoder.audio().sample_rate.max(1);
    let total = decoder
        .seconds()
        .map_or(0, |s| (s * rate as f64).round() as usize);
    let from = from.clamp(0.0, (total as f64 / rate as f64 - 0.05).max(0.0));
    let mut skip = decoder.seek(from)?;
    let start = (from * rate as f64).round() as usize;
    let (mut tx, frames) = rtrb::RingBuffer::new(rate as usize * AHEAD);
    let mut stream = Some(preview::Stream {
        frames,
        start,
        total: total.max(start + 1),
        rate,
    });
    // Sent once half a second is ready, so it starts without a gap.
    let ready = rate as usize / 2;
    let send = |stream: &mut Option<preview::Stream>| {
        if let Some(s) = stream.take() {
            if latest() {
                if let Ok(mut p) = input.lock() {
                    p.send_stream(s, play);
                }
            }
        }
    };
    let result = decoder.stream(|_, packet| {
        for f in packet.as_chunks::<2>().0 {
            if skip > 0 {
                skip -= 1;
                continue;
            }
            while tx.is_full() {
                if stream.is_some() {
                    send(&mut stream);
                }
                if !latest() || tx.is_abandoned() {
                    return false;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            let _ = tx.push([f[0], f[1]]);
        }
        if stream.is_some() && tx.slots() + ready <= rate as usize * AHEAD {
            send(&mut stream);
        }
        latest() && !tx.is_abandoned()
    });
    // A short file: sent once decoded.
    send(&mut stream);
    match result {
        Err(e) if e.ends_with("decoding cancelled") => Ok(()),
        r => r.map(|_| ()),
    }
}

#[cfg(test)]
mod stream_tests {
    use super::*;

    #[test]
    fn streams_a_file_from_the_second_asked_for() {
        let dir = std::env::temp_dir().join(format!("opendj-preview-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("set.wav");
        // 3 s at 8 kHz, each sample its frame number / 8.
        let samples: Vec<i16> = (0..24_000).map(|i| (i / 8) as i16).collect();
        decode::tests::write_wav(&path, 8000, 1, &samples);
        let reg = ControlRegistry::new();
        let (mut player, input) = preview::Preview::new(&reg, 8000.0);
        let input = Mutex::new(input);
        // The ring holds 4 s, more than the file, so it decodes in one go.
        stream_preview(&path, 1.5, true, &input, || true).unwrap();
        player.update();
        let at = reg
            .get(preview::PREVIEW_GROUP, "playposition")
            .unwrap()
            .get();
        assert!((at - 0.5).abs() < 1e-6, "{at}");
        // Past the start ramp, it hears frame 12000 onwards.
        let mut last = [0.0; 2];
        for _ in 0..4000 {
            last = player.next();
        }
        let expected = ((12_000 + 3998) / 8) as f32 / 32768.0;
        assert!(
            (last[0] - expected).abs() < 0.002,
            "{} vs {expected}",
            last[0]
        );
        std::fs::remove_dir_all(&dir).ok();
    }
}
