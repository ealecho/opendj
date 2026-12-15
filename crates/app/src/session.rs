//! The Session: a set's clips from openDJ Studio's engine, on a channel
//! of their own (`[Session1]`), following the master deck's beat.
//!
//! The grid and Push both work the set through openDJ Studio's
//! [`Controls`], so a fader moved on one shows on the other. Push 2 is
//! looked for while a set is open (`opendj_push`), with the same modes as in
//! openDJ Studio.
//!
//! A Session saves as openDJ Studio's own set file (`.odset`) in
//! Music/openDJ/Sessions, under a name asked for the first time; it saves
//! itself every half minute after a change (an unnamed one to a file in
//! openDJ's settings folder, so it comes back on the next start).
//!
//! File › Open Session or Live Set… reads the set on a thread of its own (recordings
//! take a while to decode), then starts the studio on its real-time thread
//! (`opendj_studio_engine::session`) and hands its feed to the audio
//! engine. The Jam source shows its clips to launch while one is open.
//!
//! The grid and Push both work the set through openDJ Studio's
//! [`Controls`], so a fader moved on one shows on the other. Push 2 is
//! looked for while a set is open (`opendj_push`), with the same modes as in
//! openDJ Studio.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use opendj_control::ControlRegistry;
use opendj_engine::AudioEngine;
use opendj_studio_engine::als;
use opendj_studio_engine::clip::{MidiFrom, Sound, Track, SCENES};
use opendj_studio_engine::control::{pan_text, Controls, Mix, UNITY};
use opendj_studio_engine::devices::Settings;
use opendj_studio_engine::engine::{MidiOut, Quantize, SlotState, Studio, Trash};
use opendj_studio_engine::plugins::{Plugins, State};
use opendj_studio_engine::session::{self, SessionThread};
use opendj_studio_engine::set_file::{self, SetFile};
use slint::{Color, ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::{
    AppWindow, SessionDevice, SessionKnob, SessionRecent, SessionSlot, SessionTrack, SessionUi,
};

/// How often the grid reads the studio's states and meters.
const TICK: Duration = Duration::from_millis(33);

/// A set read from disk, ready to start.
struct Opened {
    tracks: Vec<Track>,
    tempo: f64,
    scenes: usize,
    name: String,
    note: String,
    /// Returns A and B (a new Session has them; a Live set's own returns
    /// don't come in yet).
    returns: bool,
    /// The main fader (0..1).
    main_volume: f32,
    /// The files each track misses (recordings and samples), by path.
    missing: Vec<Vec<String>>,
    /// Decks 1 to 4 and the track each plays (1 + its number, 0 none).
    decks: Vec<u32>,
}

/// A set that plays.
pub(crate) struct Running {
    /// The set's clips, mixer and devices, shared with Push.
    pub(crate) controls: Arc<Controls>,
    /// Edits the audio thread let go of, freed on the UI thread.
    trash: rtrb::Consumer<Trash>,
    /// Notes for tracks' MIDI To ports, which openDJ doesn't open yet.
    midi_out: rtrb::Consumer<MidiOut>,
    /// Push 2 while the set is open; dropping it hands Push back to Live.
    _push: opendj_push::Push,
    /// Kept for as long as the set is open; dropping it stops the thread.
    _thread: SessionThread,
    pub(crate) tracks: usize,
    scenes: usize,
    slots: Rc<VecModel<SessionSlot>>,
    lanes: Rc<VecModel<SessionTrack>>,
    /// Returns A and B, when the set has them.
    returns: Rc<VecModel<SessionTrack>>,
    /// The controls' version last shown.
    seen: u64,
    /// The controls' version last saved: a newer one has changes to save.
    saved: u64,
    _timer: slint::Timer,
    /// Saves the Session every [`AUTOSAVE`] while it has changes.
    _autosave: slint::Timer,
    /// The set's plug-ins, running in their helpers.
    pub(crate) plugins: Plugins,
    /// The files each track misses, by path.
    missing: Vec<Vec<String>>,
    /// Each track's Drum Rack or Simpler samples came in.
    kits: Vec<bool>,
    /// Ticks since the tracks' marks were last checked.
    pub(crate) checked: u32,
    /// The device bar: its rows, each device's knobs, what they show, and
    /// for which track.
    devices: Rc<VecModel<SessionDevice>>,
    knob_models: Vec<Rc<VecModel<SessionKnob>>>,
    shown_devices: Vec<DevRow>,
    device_track: Option<usize>,
    /// A file an Amp or Cab couldn't play: its track, device and why.
    file_error: Option<(usize, usize, String)>,
    /// Decks playing the Session's tracks (see [`crate::session_decks`]).
    pub(crate) decks: crate::session_decks::DeckLinks,
    /// Those decks' faces (see [`crate::session_faces`]).
    pub(crate) faces: crate::session_faces::Faces,
}

impl Running {
    /// Changes a return's strip and sends its gain (none while muted).
    fn return_strip(&mut self, bus: i32, change: impl FnOnce(&mut SessionTrack)) {
        let Some(mut lane) = usize::try_from(bus)
            .ok()
            .and_then(|b| self.returns.row_data(b))
        else {
            return;
        };
        change(&mut lane);
        self.controls
            .set_return_volume(bus as usize, lane.volume, lane.mute);
        self.returns.set_row_data(bus as usize, lane);
    }

    /// The set as it is now, for its file.
    fn snapshot(&self) -> SetFile {
        let c = &self.controls;
        let mut tracks = c.snapshot();
        // Plug-ins as they sound now, not as the set opened.
        for (t, track) in tracks.iter_mut().enumerate() {
            for (d, device) in track.devices.iter_mut().enumerate() {
                self.plugins.keep_sounds(t, d, device);
            }
        }
        let mut file = SetFile::new(tracks, c.monitor.tempo());
        file.main_volume = c.main_volume();
        file.decks = self.decks.saved(self.tracks);
        file.returns = self
            .returns
            .iter()
            .map(|r| (r.name.to_string(), RETURN_COLOR))
            .collect();
        file
    }
}

/// A track number from the UI, if it is one of the set's.
fn track_of(r: &Running, track: i32) -> Option<usize> {
    usize::try_from(track).ok().filter(|&t| t < r.tracks)
}

thread_local! {
    /// A track copied or cut, to paste.
    static CLIPBOARD: RefCell<Option<(Track, Vec<String>)>> = const { RefCell::new(None) };
    static RUNNING: RefCell<Option<Running>> = const { RefCell::new(None) };
    /// The Live set open now; none for a new Session.
    static CURRENT: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
    static ENGINE: RefCell<Option<(Rc<AudioEngine>, Arc<ControlRegistry>)>> = const { RefCell::new(None) };
}

/// Hooks the grid's buttons up.
pub fn install(app: &AppWindow, engine: Rc<AudioEngine>, registry: Arc<ControlRegistry>) {
    ENGINE.with(|e| *e.borrow_mut() = Some((engine, registry)));
    let ui = app.global::<SessionUi>();
    let weak = app.as_weak();
    ui.on_open_set(move || {
        if let Some(app) = weak.upgrade() {
            open_dialog(&app);
        }
    });
    let weak = app.as_weak();
    ui.on_open_recent(move |index| {
        let path = usize::try_from(index)
            .ok()
            .and_then(|i| recent_sets().into_iter().nth(i));
        if let (Some(app), Some(path)) = (weak.upgrade(), path) {
            open(&app, path);
        }
    });
    show_recent(app);
    ui.set_mac(cfg!(target_os = "macos"));
    let weak = app.as_weak();
    ui.on_save(move || {
        if let Some(app) = weak.upgrade() {
            save(&app);
        }
    });
    let weak = app.as_weak();
    ui.on_save_as(move || {
        if let Some(app) = weak.upgrade() {
            ask_name(&app);
        }
    });
    let weak = app.as_weak();
    ui.on_save_named(move |name| {
        if let Some(app) = weak.upgrade() {
            save_named(&app, &name);
        }
    });
    let weak = app.as_weak();
    ui.on_new_session(move || {
        if let Some(app) = weak.upgrade() {
            new_session(&app);
        }
    });
    let weak = app.as_weak();
    ui.on_start_default(move || {
        if let Some(app) = weak.upgrade() {
            start_default(&app);
        }
    });
    // The app may come up on the Jam view, before the hooks above were set.
    let weak = app.as_weak();
    slint::Timer::single_shot(Duration::ZERO, move || {
        if let Some(app) = weak.upgrade() {
            let ui = app.global::<SessionUi>();
            if ui.get_shown() && !ui.get_open() && !ui.get_loading() {
                start_default(&app);
            }
        }
    });
    let weak = app.as_weak();
    ui.on_close_set(move || {
        close();
        if let Some(app) = weak.upgrade() {
            closed(&app);
        }
    });
    ui.on_launch(|track, scene| {
        with_running(|r| {
            if let (Some(t), Ok(s)) = (track_of(r, track), usize::try_from(scene)) {
                r.controls.select(t, Some(s));
                r.controls.launch(t, s);
            }
        })
    });
    ui.on_stop(|track| {
        with_running(|r| {
            if let Some(t) = track_of(r, track) {
                r.controls.stop(t);
            }
        })
    });
    ui.on_scene(|scene| {
        with_running(|r| {
            if let Ok(s) = usize::try_from(scene) {
                r.controls.launch_scene(s);
            }
        })
    });
    ui.on_stop_all(|| with_running(|r| r.controls.stop_all()));
    install_bar(&ui);
    ui.on_set_volume(|track, position| {
        with_running(|r| {
            if let Some(t) = track_of(r, track) {
                r.controls.set_mix(t, Mix::Volume, position);
            }
        })
    });
    ui.on_set_main_volume(|position| with_running(|r| r.controls.set_main_volume(position)));
    ui.on_set_send(|track, bus, level| {
        with_running(|r| {
            if let Some(t) = track_of(r, track) {
                let which = if bus == 0 { Mix::SendA } else { Mix::SendB };
                r.controls.set_mix(t, which, level);
            }
        })
    });
    ui.set_palette(ModelRc::new(VecModel::from(
        als::PALETTE.iter().map(|&c| color(c)).collect::<Vec<_>>(),
    )));
    let weak = app.as_weak();
    ui.on_track_action(move |track, action| {
        if let Some(app) = weak.upgrade() {
            track_action(&app, track, action.as_str());
        }
    });
    ui.on_rename_track(|track, name| {
        let name = name.trim().to_string();
        if name.is_empty() {
            return;
        }
        with_running(|r| {
            let Some(t) = track_of(r, track) else { return };
            r.controls.set_track_name(t, &name);
            if let Some(mut lane) = r.lanes.row_data(t) {
                lane.name = name.into();
                r.lanes.set_row_data(t, lane);
            }
        })
    });
    ui.on_set_track_color(|track, index| {
        let Some(&rgb) = usize::try_from(index)
            .ok()
            .and_then(|i| als::PALETTE.get(i))
        else {
            return;
        };
        with_running(|r| {
            let Some(t) = track_of(r, track) else { return };
            r.controls.set_track_color(t, rgb);
            if let Some(mut lane) = r.lanes.row_data(t) {
                lane.color = color(rgb);
                r.lanes.set_row_data(t, lane);
            }
        })
    });
    install_device_bar(&ui);
    ui.on_track_payload(crate::instruments::session_track_payload);
    ui.on_track_item(|data| {
        data.plain_text()
            .ok()
            .and_then(|t| crate::instruments::parse_for_track(&t))
            .unwrap_or(-1)
    });
    ui.on_drop_device(|track, item| {
        with_running(|r| {
            let Some(t) = track_of(r, track) else { return };
            let Some(device) = crate::instruments::track_device(item) else {
                return;
            };
            // It starts in its helper; the track's mark shows it loading.
            if r.plugins.drop_new(t, None, device).is_some() {
                r.controls.select_track(t);
                r.checked = 0;
            }
        })
    });
    let weak = app.as_weak();
    ui.on_drop_on_deck(move |deck, item| {
        let Some(app) = weak.upgrade() else {
            return false;
        };
        drop_on_deck(&app, deck, item)
    });
    ui.on_set_return_volume(|bus, position| {
        with_running(|r| r.return_strip(bus, |l| l.volume = position.clamp(0.0, 1.0)))
    });
    ui.on_toggle_return_mute(|bus| with_running(|r| r.return_strip(bus, |l| l.mute = !l.mute)));
    ui.on_set_pan(|track, pan| {
        with_running(|r| {
            let pan = snap_pan(pan);
            if let Some(t) = track_of(r, track) {
                r.controls.set_mix(t, Mix::Pan, pan);
            }
        })
    });
    ui.on_toggle_mute(|track| {
        with_running(|r| {
            if let Some(t) = track_of(r, track) {
                r.controls.toggle_mute(t);
            }
        })
    });
    // Solos add up, as the grid's always have.
    ui.on_toggle_solo(|track| {
        with_running(|r| {
            if let Some(t) = track_of(r, track) {
                r.controls.toggle_solo(t, true);
            }
        })
    });
    // Cues add up too, as a DJ mixer's.
    ui.on_toggle_cue(|track| {
        with_running(|r| {
            let Some(t) = track_of(r, track) else { return };
            if let Some(mut lane) = r.lanes.row_data(t) {
                lane.cue = !lane.cue;
                r.controls.set_cue(t, lane.cue);
                r.lanes.set_row_data(t, lane);
            }
        })
    });
    ui.on_set_input(|track, index| {
        with_running(|r| {
            let Some(t) = track_of(r, track) else { return };
            let midi = r
                .controls
                .tracks()
                .get(t)
                .is_some_and(|i| i.sound != Sound::Audio);
            if !midi {
                return;
            }
            let from = if index == 0 {
                MidiFrom::All
            } else {
                MidiFrom::None
            };
            r.controls.edit_io(t, |io| io.midi_from = from.clone());
            if let Some(mut lane) = r.lanes.row_data(t) {
                lane.input = input_text(true, &from).into();
                r.lanes.set_row_data(t, lane);
            }
        })
    });
    let weak = app.as_weak();
    ui.on_reset_peak(move |which| {
        if which == -1 {
            if let Some(app) = weak.upgrade() {
                app.global::<SessionUi>().set_main_peak(NO_PEAK);
            }
            return;
        }
        with_running(|r| {
            let (model, at) = match usize::try_from(which) {
                Ok(t) => (&r.lanes, t),
                Err(_) => (&r.returns, (-2 - which) as usize),
            };
            if let Some(mut lane) = model.row_data(at) {
                lane.peak = NO_PEAK;
                model.set_row_data(at, lane);
            }
        })
    });
    let weak = app.as_weak();
    ui.on_set_main_pan(move |pan| {
        let pan = snap_pan(pan);
        with_running(|r| r.controls.set_main_pan(pan));
        if let Some(app) = weak.upgrade() {
            let ui = app.global::<SessionUi>();
            ui.set_main_pan(pan);
            ui.set_main_pan_text(pan_text(pan).into());
        }
    });
    ui.on_set_return_pan(|bus, pan| {
        let pan = snap_pan(pan);
        with_running(|r| {
            r.controls.set_return_pan(bus.max(0) as usize, pan);
            if let Some(mut lane) = usize::try_from(bus)
                .ok()
                .and_then(|b| r.returns.row_data(b))
            {
                lane.pan = pan;
                lane.pan_text = pan_text(pan).into();
                r.returns.set_row_data(bus as usize, lane);
            }
        })
    });
    ui.on_mix_payload(crate::instruments::session_mix_payload);
}

/// A pan, snapped to the centre near it.
fn snap_pan(pan: f32) -> f32 {
    let pan = pan.clamp(0.0, 1.0);
    if (pan - 0.5).abs() < 0.03 {
        0.5
    } else {
        pan
    }
}

/// The open set's controls (clips, mixer, devices, the selected track),
/// for other parts of the app; None while no set is open.
#[allow(dead_code)]
pub(crate) fn with_controls<R>(f: impl FnOnce(&Arc<Controls>) -> R) -> Option<R> {
    RUNNING.with(|r| r.borrow().as_ref().map(|r| f(&r.controls)))
}

pub(crate) fn with_running(f: impl FnOnce(&mut Running)) {
    RUNNING.with(|r| {
        if let Some(r) = r.borrow_mut().as_mut() {
            f(r);
        }
    });
}

/// Track `t`'s strip and header, placed `i`th.
fn lane_of(t: &Track, i: usize) -> SessionTrack {
    SessionTrack {
        name: t.name.clone().into(),
        color: color(t.color.unwrap_or_else(|| als::color(i))),
        progress: -1.0,
        kind: if t.sound == Sound::Audio {
            "AUDIO"
        } else {
            "MIDI"
        }
        .into(),
        stopping: false,
        level: 0.0,
        volume: t.volume.unwrap_or(UNITY),
        pan: t.pan,
        pan_text: pan_text(t.pan).into(),
        mute: t.muted,
        solo: t.solo,
        send_a: t.sends[0],
        send_b: t.sends[1],
        peak: NO_PEAK,
        input: input_text(t.sound != Sound::Audio, &t.io.midi_from).into(),
        inputs: input_choices(t.sound != Sound::Audio),
        ..SessionTrack::default()
    }
}

/// A strip's peak before anything played.
const NO_PEAK: f32 = -200.0;

/// What the input picker says a track listens to.
fn input_text(midi: bool, from: &MidiFrom) -> String {
    match from {
        _ if !midi => "No input".into(),
        MidiFrom::All => "All MIDI".into(),
        MidiFrom::Port(name) => name.clone(),
        MidiFrom::None => "No input".into(),
    }
}

/// The input picker's choices: a MIDI track plays the MIDI keyboards (while
/// it is the picked track) or nothing. An audio track takes no input yet.
fn input_choices(midi: bool) -> ModelRc<SharedString> {
    let choices: Vec<SharedString> = if midi {
        vec!["All MIDI".into(), "No input".into()]
    } else {
        vec!["No input".into()]
    };
    ModelRc::new(VecModel::from(choices))
}

/// A peak in dB, louder of the last one and `peak` (linear).
fn peak_db(last: f32, peak: f32) -> f32 {
    if peak > 0.0 {
        last.max(20.0 * peak.log10())
    } else {
        last
    }
}

/// A new, empty track: MIDI (the built-in Lead plays it until an
/// instrument goes on) or audio.
fn new_track(audio: bool) -> Track {
    if audio {
        Track::new("Audio", Sound::Audio, vec![None; SCENES])
    } else {
        Track::new("MIDI", Sound::Lead, vec![None; SCENES])
    }
}

impl Running {
    /// Track `t` as it is now, its plug-ins' sounds included, and the
    /// files it misses: what Copy keeps.
    fn copy_of(&self, t: usize) -> Option<(Track, Vec<String>)> {
        let track = self.snapshot().tracks.into_iter().nth(t)?;
        Some((track, self.missing.get(t).cloned().unwrap_or_default()))
    }

    /// Puts `track` in at `at` while the set plays. Returns where it went;
    /// None when the set is full.
    fn add(&mut self, at: usize, track: Track, missing: Vec<String>) -> Option<usize> {
        let kit = track.kit.is_some();
        let mut lane = lane_of(&track, at);
        let at = self.plugins.add_track(at, track)?;
        self.decks.tracks_moved(at, true);
        if let Some(info) = self.controls.tracks().get(at) {
            lane.color = color(info.color);
        }
        self.lanes.insert(at, lane);
        self.missing.insert(at.min(self.missing.len()), missing);
        self.kits.insert(at.min(self.kits.len()), kit);
        self.tracks += 1;
        self.relist_slots();
        Some(at)
    }

    /// Takes track `at` out while the set plays.
    fn remove(&mut self, at: usize) -> bool {
        if self.plugins.remove_track(at).is_none() {
            return false;
        }
        self.decks.tracks_moved(at, false);
        self.lanes.remove(at);
        if at < self.missing.len() {
            self.missing.remove(at);
        }
        if at < self.kits.len() {
            self.kits.remove(at);
        }
        self.tracks -= 1;
        self.relist_slots();
        true
    }

    /// The grid's slots again, after tracks came or went; their states
    /// follow on the next tick.
    fn relist_slots(&mut self) {
        let c = &self.controls;
        let rows: Vec<SessionSlot> = (0..self.scenes)
            .flat_map(|s| (0..self.tracks).map(move |t| (t, s)))
            .map(|(t, s)| {
                let name = c.clip_info(t, s).map(|(n, _)| n);
                SessionSlot {
                    state: i32::from(name.is_some()),
                    name: name.map_or(SharedString::new(), |n| n.as_str().into()),
                }
            })
            .collect();
        self.slots.set_vec(rows);
        self.checked = 0;
    }
}

/// A device as the device bar shows it, kept to tell what changed.
#[derive(Clone, PartialEq)]
pub(crate) struct DevRow {
    name: String,
    kind: String,
    on: bool,
    plugin: bool,
    /// The file an Amp or Cab plays (empty for other devices).
    file: String,
    note: String,
    knobs: Vec<SessionKnob>,
}

/// Knobs a device card shows.
const CARD_KNOBS: usize = 8;

/// Track `t`'s devices for the device bar.
pub(crate) fn device_rows(
    c: &Controls,
    plugins: &Plugins,
    t: usize,
    file_error: Option<&(usize, usize, String)>,
) -> Vec<DevRow> {
    c.devices(t)
        .iter()
        .enumerate()
        .map(|(d, info)| {
            let knobs: Vec<SessionKnob> = if let Some(b) = &info.builtin {
                b.params()
                    .iter()
                    .take(CARD_KNOBS)
                    .map(|p| SessionKnob {
                        name: p.name.as_str().into(),
                        text: p.text().into(),
                        value: p.norm(),
                        bipolar: p.bipolar,
                        switch: p.is_switch(),
                    })
                    .collect()
            } else {
                c.plugin_knobs(t, d)
                    .map(|page| {
                        page.knobs
                            .iter()
                            .take(CARD_KNOBS)
                            .map(|k| SessionKnob {
                                name: k.name.as_str().into(),
                                text: format!("{:.0} %", k.value * 100.0).into(),
                                value: k.value,
                                bipolar: false,
                                switch: false,
                            })
                            .collect()
                    })
                    .unwrap_or_default()
            };
            // A file it couldn't play says so on its chip, as the knobs
            // fill the card.
            let file = match info.builtin.as_ref().and_then(|b| b.file_label()) {
                Some(_) if file_error.is_some_and(|e| e.0 == t && e.1 == d) => {
                    "Can't play that file".into()
                }
                label => label.unwrap_or_default(),
            };
            let note = match plugins.state(t, d) {
                Some(State::Running) => String::new(),
                Some(state) => state.text(),
                None if info.builtin.is_none() && info.plugin.is_none() => {
                    "No built-in match yet: not played".into()
                }
                None => String::new(),
            };
            DevRow {
                name: info.name.clone(),
                kind: info.kind.clone(),
                on: info.on,
                plugin: info.plugin.is_some(),
                file,
                note,
                knobs,
            }
        })
        .collect()
}

/// Shows `rows` in `devices` (each device's knobs in `knob_models`), where
/// `shown` is what they show now: only what changed, so a knob being
/// dragged stays under the pointer. `same_list`: the rows are the same
/// track's devices as before, in the same number.
pub(crate) fn show_rows(
    devices: &VecModel<SessionDevice>,
    knob_models: &mut Vec<Rc<VecModel<SessionKnob>>>,
    shown: &[DevRow],
    same_list: bool,
    rows: &[DevRow],
) {
    let row = |r: &DevRow, knobs: &Rc<VecModel<SessionKnob>>| SessionDevice {
        name: r.name.as_str().into(),
        kind: r.kind.as_str().into(),
        on: r.on,
        plugin: r.plugin,
        file: r.file.as_str().into(),
        note: r.note.as_str().into(),
        knobs: ModelRc::from(knobs.clone()),
    };
    if !same_list || shown.len() != rows.len() {
        *knob_models = rows
            .iter()
            .map(|r| Rc::new(VecModel::from(r.knobs.clone())))
            .collect();
        let list: Vec<SessionDevice> = rows
            .iter()
            .zip(knob_models.iter())
            .map(|(r, k)| row(r, k))
            .collect();
        devices.set_vec(list);
        return;
    }
    for (i, (new, old)) in rows.iter().zip(shown).enumerate() {
        if new == old {
            continue;
        }
        let knobs = &knob_models[i];
        if new.knobs.len() != old.knobs.len() {
            knobs.set_vec(new.knobs.clone());
        } else {
            for (k, (a, b)) in new.knobs.iter().zip(&old.knobs).enumerate() {
                if a != b {
                    knobs.set_row_data(k, a.clone());
                }
            }
        }
        let head = |r: &DevRow| {
            (
                r.name.clone(),
                r.kind.clone(),
                r.on,
                r.plugin,
                r.file.clone(),
                r.note.clone(),
            )
        };
        if head(new) != head(old) {
            devices.set_row_data(i, row(new, knobs));
        }
    }
}

impl Running {
    /// Shows track `t`'s devices in the device bar.
    fn show_devices(&mut self, t: usize) {
        let rows = device_rows(&self.controls, &self.plugins, t, self.file_error.as_ref());
        let same_list = self.device_track == Some(t);
        show_rows(
            &self.devices,
            &mut self.knob_models,
            &self.shown_devices,
            same_list,
            &rows,
        );
        self.shown_devices = rows;
        self.device_track = Some(t);
    }
}

/// Runs `f` on the device bar's track and device `device`.
fn on_device(device: i32, f: impl FnOnce(&mut Running, usize, usize)) {
    with_running(|r| {
        let (Some(t), Ok(d)) = (r.device_track, usize::try_from(device)) else {
            return;
        };
        f(r, t, d);
        r.checked = 0;
    });
}

/// Asks for the file an Amp (a `.nam` capture) or Cab (an impulse
/// response) plays, reads it off the UI thread, and swaps the device for
/// one that plays it, keeping its knobs.
fn pick_device_file(t: usize, d: usize, settings: Settings) {
    let prompt = match settings {
        Settings::Amp(_) => "Pick an amp capture (.nam)",
        _ => "Pick a cabinet impulse response",
    };
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let Some(path) = crate::prefs::system_dialog(prompt, false) else {
            return;
        };
        let mut s = settings;
        // The rate only checks the file plays; the device makes its own.
        let picked = s.pick_file(&path, 48_000.0).map(|()| s);
        let _ = tx.send(picked);
    });
    let timer = Rc::new(slint::Timer::default());
    let keep = timer.clone();
    timer.start(
        slint::TimerMode::Repeated,
        std::time::Duration::from_millis(100),
        move || match rx.try_recv() {
            Ok(picked) => {
                keep.stop();
                with_running(|r| {
                    let Some(mut info) = r.controls.devices(t).get(d).cloned() else {
                        return;
                    };
                    let taken = match (info.builtin.as_mut(), picked) {
                        (_, Err(e)) => {
                            eprintln!("Session device file: {e}");
                            r.file_error = Some((t, d, e));
                            r.checked = 0;
                            r.controls.bump();
                            return;
                        }
                        (Some(now), Ok(new)) => now.take_file(new),
                        (None, Ok(_)) => false,
                    };
                    // The device moved or changed while the dialog was up.
                    if !taken {
                        return;
                    }
                    r.file_error = None;
                    r.plugins.replace(t, d, info);
                    r.checked = 0;
                });
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(_) => keep.stop(),
        },
    );
}

/// Hooks the device bar up.
fn install_device_bar(ui: &SessionUi) {
    ui.on_device_on(|d, on| on_device(d, |r, t, d| r.controls.set_device_on(t, d, on)));
    ui.on_device_remove(|d| {
        on_device(d, |r, t, d| {
            r.plugins.remove(t, d);
            r.file_error = None;
        })
    });
    ui.on_device_window(|d| {
        on_device(d, |r, t, d| match r.controls.builtin(t, d) {
            Some(s) if s.file_label().is_some() => pick_device_file(t, d, s),
            _ => {
                r.plugins.toggle_window(t, d);
            }
        })
    });
    ui.on_device_knob(|d, k, value| {
        on_device(d, |r, t, d| {
            let k = usize::try_from(k).unwrap_or(0);
            if let Some(b) = r.controls.builtin(t, d) {
                if let Some(p) = b.params().get(k) {
                    r.controls.set_device_param(t, d, k, p.at_norm(value));
                }
            } else {
                r.controls.set_plugin_knob(t, d, k, value);
            }
        })
    });
    ui.on_device_switch(|d, k| {
        on_device(d, |r, t, d| {
            let k = usize::try_from(k).unwrap_or(0);
            if let Some(p) = r
                .controls
                .builtin(t, d)
                .and_then(|b| b.params().get(k).cloned())
            {
                r.controls.set_device_param(t, d, k, p.next());
            }
        })
    });
}

/// Runs a track menu action on track `track`; a new track goes after it.
/// Tracks come and go while the set plays.
fn track_action(app: &AppWindow, track: i32, action: &str) {
    let Ok(t) = usize::try_from(track) else {
        return;
    };
    let ui = app.global::<SessionUi>();
    let mut pick = None;
    with_running(|r| {
        if t >= r.tracks {
            return;
        }
        match action {
            "copy" | "cut" => {
                let copied = r.copy_of(t);
                if copied.is_some() {
                    CLIPBOARD.with(|c| *c.borrow_mut() = copied);
                    ui.set_can_paste(true);
                }
                if action == "cut" && r.remove(t) {
                    pick = Some(t.min(r.tracks - 1));
                }
            }
            "delete" => {
                if r.remove(t) {
                    pick = Some(t.min(r.tracks - 1));
                }
            }
            "paste" => {
                if let Some((track, missing)) = CLIPBOARD.with(|c| c.borrow().clone()) {
                    pick = r.add(t + 1, track, missing);
                }
            }
            "duplicate" => {
                if let Some((track, missing)) = r.copy_of(t) {
                    pick = r.add(t + 1, track, missing);
                }
            }
            "insert-audio" | "insert-midi" => {
                pick = r.add(t + 1, new_track(action == "insert-audio"), Vec::new());
            }
            // On a deck of its own, or back in the Session only.
            "back" => {
                r.decks.back(t, r.tracks);
                r.controls.bump();
            }
            _ if action.starts_with("deck-") => {
                if let Some(d) = action[5..]
                    .parse::<usize>()
                    .ok()
                    .and_then(|d| d.checked_sub(1))
                {
                    r.decks.show(t, d);
                    r.controls.bump();
                }
            }
            _ => {}
        }
        if let Some(p) = pick {
            r.controls.select_track(p);
        }
    });
    if let Some(p) = pick {
        ui.set_focus_track(p as i32);
    }
}

/// An instrument (a plug-in, or a plug-in's preset) dragged from the Jam
/// tree onto deck `deck`: it comes in as a new MIDI track at the Session's
/// end, named after it, which the deck then plays on its own (the track the
/// deck played before goes back to the Session only). False when the
/// Session isn't running or the item isn't one a track takes; the deck then
/// loads it the old way.
fn drop_on_deck(app: &AppWindow, deck: i32, item: i32) -> bool {
    let Ok(d) = usize::try_from(deck) else {
        return false;
    };
    let Some(device) = crate::instruments::track_device(item) else {
        return false;
    };
    if !opendj_studio_engine::control::is_instrument(&device) {
        return false;
    }
    let mut pick = None;
    with_running(|r| {
        let mut track = new_track(false);
        track.name = device.name.clone();
        let Some(t) = r.add(r.tracks, track, Vec::new()) else {
            return;
        };
        // It starts in its helper; the track's mark shows it loading.
        r.plugins.drop_new(t, None, device);
        r.checked = 0;
        r.decks.show(t, d);
        r.controls.select_track(t);
        r.controls.bump();
        pick = Some(t);
    });
    if let Some(t) = pick {
        app.global::<SessionUi>().set_focus_track(t as i32);
    }
    pick.is_some()
}

/// Asks for a Live set and opens it.
pub fn open_dialog(app: &AppWindow) {
    let weak = app.as_weak();
    crate::prefs::choose_file(
        "Open a Session (.odset) or a Live Set (.als)",
        move |path| {
            let _ = weak.upgrade_in_event_loop(move |app| {
                let is_set = path.extension().is_some_and(|e| {
                    e.eq_ignore_ascii_case("als") || e.eq_ignore_ascii_case(set_file::EXTENSION)
                });
                if is_set {
                    open(&app, path);
                } else {
                    app.global::<SessionUi>()
                        .set_error("That isn't a Session (.odset) or a Live set (.als).".into());
                    show(&app);
                }
            });
        },
    );
}

/// Reads the set at `path` off the UI thread, then plays it in place of
/// the one open.
pub fn open(app: &AppWindow, path: PathBuf) {
    let Some(rate) = ENGINE.with(|e| e.borrow().as_ref().map(|(a, _)| a.sample_rate())) else {
        return;
    };
    let ui = app.global::<SessionUi>();
    ui.set_loading(true);
    ui.set_error(SharedString::new());
    show(app);
    let weak = app.as_weak();
    std::thread::spawn(move || {
        let opened = read(&path, rate);
        let _ = weak.upgrade_in_event_loop(move |app| {
            app.global::<SessionUi>().set_loading(false);
            match opened {
                Ok(o) => {
                    start(&app, o, rate);
                    CURRENT.with(|c| *c.borrow_mut() = Some(path.clone()));
                    if path != autosave_path() {
                        remember_set(&app, &path);
                    }
                    crate::settings::set(LAST_SET, serde_json::json!(path.to_string_lossy()));
                }
                Err(e) => {
                    eprintln!("can't open {}: {e}", path.display());
                    app.global::<SessionUi>().set_error(e.into());
                }
            }
        });
    });
}

/// Settings key: the set open when the app last ran, or "" for a new one.
const LAST_SET: &str = "session_last";

/// Opens the set open last time, or a new Session when there was none (or
/// it was a new one, or its file is gone).
pub fn start_default(app: &AppWindow) {
    let last = PathBuf::from(crate::settings::string(LAST_SET));
    if last.as_os_str().is_empty() || !last.is_file() {
        new_session(app);
    } else {
        open(app, last);
    }
}

/// The tracks a new Session starts with: two MIDI tracks and two audio
/// tracks, their clip slots empty.
fn blank_tracks() -> Vec<Track> {
    [
        ("MIDI", Sound::Lead),
        ("MIDI", Sound::Lead),
        ("Audio", Sound::Audio),
        ("Audio", Sound::Audio),
    ]
    .into_iter()
    .map(|(name, sound)| Track::new(name, sound, vec![None; SCENES]))
    .collect()
}

/// Plays a new, empty Session in place of the one open.
pub fn new_session(app: &AppWindow) {
    let Some(rate) = ENGINE.with(|e| e.borrow().as_ref().map(|(a, _)| a.sample_rate())) else {
        return;
    };
    let ui = app.global::<SessionUi>();
    ui.set_error(SharedString::new());
    start(
        app,
        Opened {
            tracks: blank_tracks(),
            tempo: 120.0,
            scenes: SCENES,
            name: UNSAVED.into(),
            note: String::new(),
            returns: true,
            main_volume: UNITY,
            missing: Vec::new(),
            decks: Vec::new(),
        },
        rate,
    );
    crate::settings::set(LAST_SET, serde_json::json!(""));
    CURRENT.with(|c| *c.borrow_mut() = None);
    show_recent(app);
    show(app);
}

/// Settings key: the Live sets opened lately, newest first.
const RECENT_SETS: &str = "session_recent";
/// How many are kept (the Session menu shows the first few).
const RECENT_SETS_KEPT: usize = 30;

/// The Live sets opened lately that are still there, newest first.
pub fn recent_sets() -> Vec<PathBuf> {
    crate::settings::paths(RECENT_SETS)
        .into_iter()
        .filter(|p| p.is_file())
        .collect()
}

/// Puts `path` first among the sets opened lately.
fn remember_set(app: &AppWindow, path: &Path) {
    let mut sets = crate::settings::paths(RECENT_SETS);
    sets.retain(|p| p != path);
    sets.insert(0, path.to_path_buf());
    sets.truncate(RECENT_SETS_KEPT);
    let list: Vec<String> = sets
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    crate::settings::set(RECENT_SETS, serde_json::json!(list));
    show_recent(app);
}

/// How many sets the Session menu lists.
const RECENT_SHOWN: usize = 8;

/// Fills the Session menu's Recent list, the set open now marked.
fn show_recent(app: &AppWindow) {
    let current = CURRENT.with(|c| c.borrow().clone());
    let rows: Vec<SessionRecent> = recent_sets()
        .into_iter()
        .take(RECENT_SHOWN)
        .map(|p| SessionRecent {
            name: p
                .file_stem()
                .map_or(String::new(), |n| n.to_string_lossy().into())
                .into(),
            detail: p
                .parent()
                .and_then(|d| d.file_name())
                .map_or(String::new(), |n| n.to_string_lossy().into())
                .into(),
            current: current.as_ref() == Some(&p),
        })
        .collect();
    app.global::<SessionUi>()
        .set_recent(ModelRc::new(VecModel::from(rows)));
}

/// Brings the Jam source up, where the clips are.
fn show(app: &AppWindow) {
    let ui = app.global::<SessionUi>();
    ui.set_show_request(ui.get_show_request() + 1);
}

/// The set, its recordings decoded and its drum and reverb samples at
/// `rate`, with a line on what didn't come in.
fn read(path: &Path, rate: f64) -> Result<Opened, String> {
    if is_session_file(path) {
        return read_session(path, rate);
    }
    let mut set = als::read(path)?;
    let (missing, mut notes) = load_sounds(&mut set.tracks, rate);
    if !set.left_out.is_empty() {
        notes.push("Arrangement and some parts left out".into());
    }
    Ok(Opened {
        scenes: set.scenes.clamp(1, SCENES),
        tempo: set.tempo,
        tracks: set.tracks,
        name: path
            .file_stem()
            .map_or(String::new(), |n| n.to_string_lossy().into()),
        note: notes.join(" · "),
        returns: false,
        main_volume: UNITY,
        missing,
        decks: Vec::new(),
    })
}

/// Loads the tracks' recordings, Drum Rack and Simpler samples and reverb
/// rooms at `rate`. Returns the files each track misses (by name), and a
/// line on how many of each kind went missing.
fn load_sounds(tracks: &mut [Track], rate: f64) -> (Vec<Vec<String>>, Vec<String>) {
    let recordings = als::decode_audio(tracks);
    let mut missing = vec![Vec::new(); tracks.len()];
    let mut samples = 0;
    for (t, track) in tracks.iter_mut().enumerate() {
        let one = std::slice::from_mut(track);
        let mut lost = als::load_kits(one, rate);
        lost.extend(als::load_irs(one, rate));
        lost.extend(als::load_simplers(one, rate));
        samples += lost.len();
        let clips = track
            .slots
            .iter()
            .flatten()
            .filter_map(|c| c.audio.as_ref())
            .map(|a| a.path.display().to_string())
            .filter(|p| recordings.contains(p));
        let mut names: Vec<String> = lost.into_iter().chain(clips).collect();
        names.sort();
        names.dedup();
        missing[t] = names;
    }
    for m in missing.iter().flatten() {
        eprintln!("not found: {m}");
    }
    let mut notes = Vec::new();
    if !recordings.is_empty() {
        notes.push(format!("{} recordings not found", recordings.len()));
    }
    if samples > 0 {
        notes.push(format!("{samples} samples not found"));
    }
    (missing, notes)
}

/// A file's name, for a track's list of what it misses.
fn file_name_of(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map_or_else(|| path.to_string(), |n| n.to_string_lossy().into())
}

fn is_session_file(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(set_file::EXTENSION))
}

/// A saved Session (openDJ Studio's own set file), its recordings, kits
/// and samples loaded at `rate`.
fn read_session(path: &Path, rate: f64) -> Result<Opened, String> {
    let file = set_file::read(path)?;
    let mut tracks = file.tracks;
    let (missing, notes) = load_sounds(&mut tracks, rate);
    let name = if path == autosave_path() {
        UNSAVED.to_string()
    } else {
        path.file_stem()
            .map_or(String::new(), |n| n.to_string_lossy().into())
    };
    Ok(Opened {
        tracks,
        tempo: file.tempo,
        scenes: SCENES,
        name,
        note: notes.join(" · "),
        returns: !file.returns.is_empty(),
        main_volume: file.main_volume,
        missing,
        decks: file.decks,
    })
}

/// The name an unsaved Session shows.
const UNSAVED: &str = "New Session";

/// The returns' colour in a saved Session.
const RETURN_COLOR: u32 = 0x8e8e93;

/// How long after a change the Session saves itself.
const AUTOSAVE: Duration = Duration::from_secs(30);

/// Where Sessions are saved: Music/openDJ/Sessions.
fn sessions_folder() -> PathBuf {
    opendj_engine::scan::default_music_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("openDJ")
        .join("Sessions")
}

/// Where a Session not saved under a name yet saves itself.
fn autosave_path() -> PathBuf {
    crate::settings::config_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join(format!("Unsaved Session.{}", set_file::EXTENSION))
}

/// The file the Session saves to: a Session saved under a name, not a Live
/// set or a new one.
fn save_path() -> Option<PathBuf> {
    CURRENT
        .with(|c| c.borrow().clone())
        .filter(|p| is_session_file(p) && *p != autosave_path())
}

/// ⌘S: saves to the Session's file, or asks for a name the first time.
pub fn save(app: &AppWindow) {
    if !app.global::<SessionUi>().get_open() {
        return;
    }
    match save_path() {
        Some(path) => {
            if let Err(e) = write_to(app, &path) {
                app.global::<SessionUi>().set_error(e.into());
            }
        }
        None => ask_name(app),
    }
}

/// Save As: asks for a name, the Session's own to start with.
pub fn ask_name(app: &AppWindow) {
    let ui = app.global::<SessionUi>();
    if !ui.get_open() {
        return;
    }
    ui.set_name_error(SharedString::new());
    ui.set_naming(true);
    show(app);
}

/// A name as a file name: no path separators or characters some systems
/// refuse, trimmed.
fn file_name(name: &str) -> String {
    name.chars()
        .map(|c| {
            if "/\\:*?\"<>|".contains(c) || c.is_control() {
                '-'
            } else {
                c
            }
        })
        .collect::<String>()
        .trim()
        .trim_matches('.')
        .to_string()
}

/// Saves the Session as `name` in the Sessions folder, which it then saves
/// to.
fn save_named(app: &AppWindow, name: &str) {
    let ui = app.global::<SessionUi>();
    let stem = file_name(name);
    if stem.is_empty() {
        ui.set_name_error("Give the Session a name.".into());
        return;
    }
    let folder = sessions_folder();
    if let Err(e) = std::fs::create_dir_all(&folder) {
        ui.set_name_error(format!("Can't make {}: {e}", folder.display()).into());
        return;
    }
    let path = folder.join(format!("{stem}.{}", set_file::EXTENSION));
    if path.exists() && save_path().as_ref() != Some(&path) {
        ui.set_name_error(format!("There's already a Session called {stem}.").into());
        return;
    }
    match write_to(app, &path) {
        Ok(()) => {
            ui.set_naming(false);
            ui.set_name(stem.into());
            CURRENT.with(|c| *c.borrow_mut() = Some(path.clone()));
            crate::settings::set(LAST_SET, serde_json::json!(path.to_string_lossy()));
            remember_set(app, &path);
            let _ = std::fs::remove_file(autosave_path());
        }
        Err(e) => ui.set_name_error(e.into()),
    }
}

/// Writes the Session to `path`.
fn write_to(app: &AppWindow, path: &Path) -> Result<(), String> {
    let _ = app;
    let file = RUNNING.with(|r| {
        r.borrow()
            .as_ref()
            .map(|r| (r.snapshot(), r.controls.version()))
    });
    let Some((file, version)) = file else {
        return Err("No Session is open.".into());
    };
    set_file::write(path, &file)?;
    with_running(|r| r.saved = version);
    Ok(())
}

/// Saves the Session after a change: to its file, or (not named yet) to
/// the unsaved Session's file, which opens on the next start.
fn autosave(app: &AppWindow) {
    let changed = RUNNING.with(|r| {
        r.borrow()
            .as_ref()
            .is_some_and(|r| r.controls.version() != r.saved)
    });
    if !changed {
        return;
    }
    let path = save_path().unwrap_or_else(|| {
        let path = autosave_path();
        CURRENT.with(|c| *c.borrow_mut() = Some(path.clone()));
        crate::settings::set(LAST_SET, serde_json::json!(path.to_string_lossy()));
        path
    });
    if let Err(e) = write_to(app, &path) {
        eprintln!("can't save the Session: {e}");
    }
}

fn color(rgb: u32) -> Color {
    Color::from_rgb_u8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

/// A meter's next height (0..1 over -60..+6 dB) from its last height and
/// the peak since: jumps up, falls back about 20 dB a second (as Studio's).
fn meter(last: f32, peak: f32) -> f32 {
    let now = if peak > 0.0 {
        ((20.0 * peak.log10() + 60.0) / 66.0).clamp(0.0, 1.0)
    } else {
        0.0
    };
    now.max(last - 0.01)
}

/// Starts `opened` on the Session channel, in place of what played there.
fn start(app: &AppWindow, opened: Opened, rate: f64) {
    let Some((engine, registry)) = ENGINE.with(|e| e.borrow().clone()) else {
        return;
    };
    close();
    let Opened {
        tracks,
        tempo,
        scenes,
        name,
        note,
        returns,
        main_volume,
        missing,
        decks,
    } = opened;
    let lanes: Vec<SessionTrack> = tracks
        .iter()
        .enumerate()
        .map(|(i, t)| lane_of(t, i))
        .collect();
    let return_lanes: Vec<SessionTrack> = if returns {
        ["A Reverb", "B Delay"]
            .into_iter()
            .map(|name| SessionTrack {
                name: name.into(),
                color: color(RETURN_COLOR),
                volume: UNITY,
                pan: 0.5,
                pan_text: pan_text(0.5).into(),
                peak: NO_PEAK,
                ..SessionTrack::default()
            })
            .collect()
    } else {
        Vec::new()
    };
    let mut slots = Vec::with_capacity(scenes * tracks.len());
    for s in 0..scenes {
        for t in &tracks {
            let clip = t.slots.get(s).and_then(Option::as_ref);
            slots.push(SessionSlot {
                name: clip.map_or(SharedString::new(), |c| c.name.clone().into()),
                state: if clip.is_some() { 1 } else { 0 },
            });
        }
    }
    let count = tracks.len();
    let (mut studio, remote) = Studio::new(&tracks, rate, tempo);
    if returns {
        studio.engine.add_returns();
    }
    // The set's main fader, from the first block.
    let colors: Vec<u32> = (0..count).map(als::color).collect();
    let controls = Arc::new(Controls::new(
        &tracks,
        &colors,
        remote.commands,
        remote.monitor,
    ));
    // The set's main fader, from the first block.
    controls.set_main_volume(main_volume);
    // The set's plug-ins, each in a helper process of its own, so one that
    // crashes takes only itself down; they join the tracks as they start.
    let plugins = Plugins::start(&tracks, rate as u32, controls.clone());
    let kits: Vec<bool> = tracks.iter().map(|t| t.kit.is_some()).collect();
    drop(tracks);
    let (feed, thread) = match session::start(studio, engine.beat_clock()) {
        Ok(started) => started,
        Err(e) => {
            app.global::<SessionUi>()
                .set_error(format!("The Session couldn't start: {e}").into());
            return;
        }
    };
    // The old feed (none, after close) is dropped here, not on the audio
    // thread.
    drop(engine.set_session(Some(Box::new(feed))));
    if let Some(on) = registry.get("[Session1]", "main_mix") {
        on.set_bool(true);
    }
    let ui = app.global::<SessionUi>();
    let slots = Rc::new(VecModel::from(slots));
    let lanes = Rc::new(VecModel::from(lanes));
    let return_lanes = Rc::new(VecModel::from(return_lanes));
    ui.set_name(name.into());
    ui.set_note(note.into());
    ui.set_scenes(scenes as i32);
    ui.set_main_volume(main_volume);
    ui.set_main_level(0.0);
    ui.set_main_level_r(0.0);
    ui.set_main_peak(NO_PEAK);
    ui.set_main_pan(0.5);
    ui.set_main_pan_text(pan_text(0.5).into());
    ui.set_tracks(ModelRc::from(lanes.clone()));
    ui.set_slots(ModelRc::from(slots.clone()));
    ui.set_returns(ModelRc::from(return_lanes.clone()));
    let devices = Rc::new(VecModel::default());
    ui.set_devices(ModelRc::from(devices.clone()));
    let faces = crate::session_faces::Faces::new(&registry);
    ui.set_deck_faces(faces.model());
    ui.set_open(true);
    let timer = slint::Timer::default();
    let weak = app.as_weak();
    timer.start(slint::TimerMode::Repeated, TICK, move || {
        if let Some(app) = weak.upgrade() {
            tick(&app);
        }
    });
    let autosave_timer = slint::Timer::default();
    let weak = app.as_weak();
    autosave_timer.start(slint::TimerMode::Repeated, AUTOSAVE, move || {
        if let Some(app) = weak.upgrade() {
            autosave(&app);
        }
    });
    let push = opendj_push::start(controls.clone(), Default::default());
    // Saved as opened: only later changes save.
    let saved_version = controls.version();
    RUNNING.with(|r| {
        *r.borrow_mut() = Some(Running {
            controls,
            trash: remote.trash,
            midi_out: remote.midi_out,
            _push: push,
            seen: 0,
            saved: saved_version,
            _thread: thread,
            tracks: count,
            scenes,
            slots,
            lanes,
            returns: return_lanes,
            _timer: timer,
            _autosave: autosave_timer,
            plugins,
            missing,
            kits,
            checked: 0,
            devices,
            knob_models: Vec::new(),
            shown_devices: Vec::new(),
            file_error: None,
            device_track: None,
            decks: crate::session_decks::DeckLinks::new(&registry),
            faces,
        })
    });
    // A saved Session's tracks go back on the decks they played on.
    with_running(|r| r.decks.restore(&registry, &decks, r.tracks));
}

/// Reads the studio's slot states, progress and meters into the grid.
/// The Session track MIDI keyboards play while the Session shows in Jam:
/// its controls and the picked track. None: they play the instrument deck.
static KEYS: std::sync::Mutex<Option<(Arc<Controls>, usize)>> = std::sync::Mutex::new(None);
/// Octaves the keys move by: the Octave of the deck showing that track.
static KEY_OCTAVE: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

/// Plays a MIDI keyboard's message on the picked Session track, if the
/// Session is showing with a MIDI track picked. Called on the MIDI thread.
pub(crate) fn play_keys(data: [u8; 3]) -> bool {
    let Ok(keys) = KEYS.lock() else {
        return false;
    };
    let Some((c, t)) = keys.as_ref() else {
        return false;
    };
    // The octave the deck showing the track plays in.
    let shift = 12 * KEY_OCTAVE.load(std::sync::atomic::Ordering::Relaxed);
    let key = u8::try_from((i32::from(data[1] & 0x7F) + shift).clamp(0, 127)).unwrap_or(60);
    match (data[0] & 0xF0, data[2]) {
        (0x90, v) if v > 0 => c.note(*t, key, f32::from(v) / 127.0),
        (0x80 | 0x90, _) => c.note(*t, key, 0.0),
        _ => c.midi(*t, data),
    }
    true
}

fn set_keys(keys: Option<(Arc<Controls>, usize)>) {
    if let Ok(mut k) = KEYS.lock() {
        let same = match (&*k, &keys) {
            (Some((a, x)), Some((b, y))) => Arc::ptr_eq(a, b) && x == y,
            (None, None) => true,
            _ => false,
        };
        if !same {
            opendj_controllers::routing::set_session_keys(keys.is_some());
            *k = keys;
        }
    }
}

fn tick(app: &AppWindow) {
    if RUNNING.with(|r| r.borrow().is_none()) {
        set_keys(None);
    }
    with_running(|r| {
        // Edits the audio thread let go of are freed here.
        while r.trash.pop().is_ok() {}
        while r.midi_out.pop().is_ok() {}
        r.controls.record_tick();
        let c = r.controls.clone();
        let m = &c.monitor;
        // Mixer, clips and selection: from either the grid or Push.
        let version = c.version();
        let changed = version != r.seen;
        r.seen = version;
        for s in 0..r.scenes {
            for t in 0..r.tracks {
                let i = s * r.tracks + t;
                let Some(mut slot) = r.slots.row_data(i) else {
                    continue;
                };
                let state = match m.slot(t, s) {
                    SlotState::Empty => 0,
                    SlotState::Stopped => 1,
                    SlotState::Queued => 2,
                    SlotState::Playing => 3,
                };
                // Clips Push recorded, made or removed.
                let name: SharedString = if changed {
                    c.clip_info(t, s)
                        .map_or(SharedString::new(), |(n, _)| n.as_str().into())
                } else {
                    slot.name.clone()
                };
                if slot.state != state || slot.name != name {
                    slot.state = state;
                    slot.name = name;
                    r.slots.set_row_data(i, slot);
                }
            }
        }
        for t in 0..r.tracks {
            let Some(mut lane) = r.lanes.row_data(t) else {
                continue;
            };
            let progress = m.progress(t);
            let [pl, pr] = m.take_peaks(t);
            let (level, level_r) = (meter(lane.level, pl), meter(lane.level_r, pr));
            let peak = peak_db(lane.peak, pl.max(pr));
            let stopping = m.stopping(t);
            let mut dirty = (lane.progress - progress).abs() > 0.002
                || (lane.level - level).abs() > 0.002
                || (lane.level_r - level_r).abs() > 0.002
                || (lane.peak - peak).abs() > 0.05
                || lane.stopping != stopping;
            if changed {
                let (volume, pan) = (c.mix(t, Mix::Volume), c.mix(t, Mix::Pan));
                let (mute, solo) = (c.muted(t), c.soloed(t));
                let sends = (c.mix(t, Mix::SendA), c.mix(t, Mix::SendB));
                if lane.volume != volume
                    || lane.pan != pan
                    || lane.mute != mute
                    || lane.solo != solo
                    || (lane.send_a, lane.send_b) != sends
                {
                    (lane.send_a, lane.send_b) = sends;
                    lane.volume = volume;
                    lane.pan = pan;
                    lane.pan_text = pan_text(pan).into();
                    lane.mute = mute;
                    lane.solo = solo;
                    dirty = true;
                }
            }
            // Plug-ins come up (or don't) in their own time.
            if changed || r.checked == 0 {
                let (stand_in, warning, loading) = marks(&c, &r.plugins, &r.missing, &r.kits, t);
                let devices = c
                    .devices(t)
                    .iter()
                    .map(|d| d.name.as_str())
                    .collect::<Vec<_>>()
                    .join(" › ");
                if lane.stand_in.as_str() != stand_in
                    || lane.warning.as_str() != warning
                    || lane.loading != loading
                    || lane.devices.as_str() != devices
                {
                    lane.devices = devices.into();
                    lane.stand_in = stand_in.into();
                    lane.warning = warning.into();
                    lane.loading = loading;
                    dirty = true;
                }
            }
            if dirty {
                lane.progress = progress;
                lane.level = level;
                lane.level_r = level_r;
                lane.peak = peak;
                lane.stopping = stopping;
                r.lanes.set_row_data(t, lane);
            }
        }
        // Each track's deck, for the badge on its header.
        for t in 0..r.tracks {
            let deck = r.decks.deck_of(t, r.tracks).map_or(0, |d| d as i32 + 1);
            if let Some(mut lane) = r.lanes.row_data(t) {
                if lane.deck != deck {
                    lane.deck = deck;
                    r.lanes.set_row_data(t, lane);
                }
            }
        }
        // The device bar follows the picked track.
        let ui = app.global::<SessionUi>();
        let picked = usize::try_from(ui.get_focus_track())
            .ok()
            .unwrap_or_else(|| c.selected_track())
            .min(r.tracks.saturating_sub(1));
        // MIDI keyboards play the picked MIDI track while the Session shows,
        // else a MIDI track a deck plays (when no deck plays a plug-in).
        let midi = c
            .tracks()
            .get(picked)
            .is_some_and(|t| t.sound != Sound::Audio)
            && c.io(picked).midi_from != MidiFrom::None;
        r.decks.sync(&c, r.tracks);
        let keys = if ui.get_shown() && midi {
            Some(picked)
        } else if ui.get_shown() {
            None
        } else {
            r.decks.keys_track(&c, r.tracks)
        };
        let octave = keys.map_or(0, |t| r.faces.octave_of(t));
        KEY_OCTAVE.store(octave, std::sync::atomic::Ordering::Relaxed);
        set_keys(keys.map(|t| (c.clone(), t)));
        if changed || r.checked == 0 || r.device_track != Some(picked) {
            ui.set_device_track(picked as i32);
            r.show_devices(picked);
        }
        // Decks that play a track on their own show its chain.
        let shown = r.decks.all_shown(r.tracks);
        r.faces.update(app, &c, &r.plugins, shown);
        r.checked = (r.checked + 1) % MARKS_EVERY;
        for b in 0..r.returns.row_count() {
            let Some(mut lane) = r.returns.row_data(b) else {
                continue;
            };
            let p = m.take_return_peak(b);
            let level = meter(lane.level, p);
            let peak = peak_db(lane.peak, p);
            if (lane.level - level).abs() > 0.002 || (lane.peak - peak).abs() > 0.05 {
                lane.level = level;
                lane.level_r = level;
                lane.peak = peak;
                r.returns.set_row_data(b, lane);
            }
        }
        let ui = app.global::<SessionUi>();
        if changed {
            ui.set_main_volume(c.main_volume());
        }
        ui.set_playing(m.playing());
        ui.set_blink(m.beat().rem_euclid(1.0) < 0.5);
        let beat = m.beat();
        ui.set_tempo_text(format!("{:.2}", m.tempo()).into());
        ui.set_position_text(position_text(beat).into());
        ui.set_beat_in_bar(beat.max(0.0).rem_euclid(4.0).floor() as i32);
        ui.set_recording(c.recording().is_some());
        let key = c.key();
        ui.set_key_root(i32::from(key.root % 12));
        ui.set_key_scale(key.scale as i32);
        ui.set_key_text(
            format!(
                "{} {}",
                opendj_studio_engine::scale::NOTE_NAMES[usize::from(key.root % 12)],
                key.scale().name
            )
            .into(),
        );
        ui.set_quantize_text(c.quantize().label().into());
        let [ml, mr] = m.take_main_peaks();
        ui.set_main_level(meter(ui.get_main_level(), ml));
        ui.set_main_level_r(meter(ui.get_main_level_r(), mr));
        ui.set_main_peak(peak_db(ui.get_main_peak(), ml.max(mr)));
    });
}

/// The Session bar's transport, key and quantize.
fn install_bar(ui: &SessionUi) {
    use opendj_studio_engine::scale::{NOTE_NAMES, SCALES};
    let strings = |v: Vec<SharedString>| ModelRc::new(VecModel::from(v));
    ui.set_key_roots(strings(NOTE_NAMES.iter().map(|&n| n.into()).collect()));
    ui.set_key_scales(strings(SCALES.iter().map(|s| s.name.into()).collect()));
    ui.set_quantize_options(strings(QUANTIZE.iter().map(|q| q.label().into()).collect()));
    ui.on_transport_play(|| with_running(|r| r.controls.set_playing(true)));
    ui.on_transport_stop(|| {
        with_running(|r| {
            r.controls.stop_all();
            r.controls.set_playing(false);
        })
    });
    ui.on_transport_record(|| {
        with_running(|r| {
            let c = &r.controls;
            let (t, s) = c.recording().unwrap_or_else(|| c.steps_slot());
            c.record(t, s);
        })
    });
    ui.on_pick_key_root(|root| {
        with_running(|r| r.controls.edit_key(|k| k.root = root.clamp(0, 11) as u8))
    });
    ui.on_pick_key_scale(|scale| {
        with_running(|r| {
            r.controls
                .edit_key(|k| k.scale = (scale.max(0) as usize).min(SCALES.len() - 1))
        })
    });
    ui.on_pick_quantize(|index| {
        let Some(&want) = usize::try_from(index).ok().and_then(|i| QUANTIZE.get(i)) else {
            return;
        };
        with_running(|r| {
            // The engine steps through its choices; step to the one picked.
            for _ in 0..QUANTIZE.len() {
                if r.controls.quantize() == want {
                    break;
                }
                r.controls.next_quantize();
            }
        })
    });
}

/// Launch quantize's choices, in the menu's order.
const QUANTIZE: [Quantize; 3] = [Quantize::Bar, Quantize::Beat, Quantize::Off];

/// Where `beat` is as bar.beat.sixteenth, counted from 1 in 4/4.
fn position_text(beat: f64) -> String {
    let beat = beat.max(0.0);
    let bar = (beat / 4.0).floor() as i64 + 1;
    let in_bar = beat.rem_euclid(4.0);
    let sixteenth = (in_bar.fract() * 4.0).floor() as i64 + 1;
    format!("{bar}.{}.{sixteenth}", in_bar.floor() as i64 + 1)
}

/// How many ticks apart the tracks' marks are checked (about twice a
/// second), besides on every change.
const MARKS_EVERY: u32 = 15;

/// What track `t` plays in place of the set's own sound ("built-in Bass",
/// empty when the set's own sound plays), what doesn't sound as the set
/// saved it (a line each), and whether a plug-in is still starting.
fn marks(
    c: &Controls,
    plugins: &Plugins,
    missing: &[Vec<String>],
    kits: &[bool],
    t: usize,
) -> (String, String, bool) {
    let mut lines = Vec::new();
    let mut loading = false;
    // An instrument plug-in that plays, in place of the built-in sound.
    let mut playing = false;
    for (d, device) in c.devices(t).iter().enumerate() {
        let Some(p) = &device.plugin else {
            let rack = device.name.ends_with("Drum Rack)") || device.name == "Drum Rack";
            if device.builtin.is_none() && !rack && device.kind == "Live" {
                lines.push(format!("{}: no built-in match, not played", device.name));
            }
            continue;
        };
        match plugins.state(t, d) {
            Some(State::Running) => playing |= p.instrument,
            Some(State::Loading) => loading = true,
            Some(State::Missing(why)) | Some(State::Failed(why)) => {
                if p.instrument {
                    lines.push(format!("{}: {why}", device.name));
                } else {
                    lines.push(format!("{}: {why}, skipped", device.name));
                }
            }
            None => {}
        }
        if let Some(note) = plugins.substitute(t, d) {
            lines.push(note);
        }
    }
    let info = &c.tracks()[t];
    let stand_in = match &info.sound {
        _ if playing || loading => String::new(),
        Sound::Audio => String::new(),
        Sound::Drums(_) if kits.get(t).copied().unwrap_or(false) => String::new(),
        Sound::Drums(kit) => format!("{kit} kit"),
        Sound::Bass => "built-in Bass".into(),
        Sound::Pad => "built-in Pad".into(),
        Sound::Lead => "built-in Lead".into(),
    };
    for path in missing.get(t).into_iter().flatten() {
        lines.push(format!("Not found: {}", file_name_of(path)));
    }
    (stand_in, lines.join("\n"), loading)
}

/// Stops the set and takes it off the channel.
fn close() {
    with_running(|r| r.decks.release());
    let engine = ENGINE.with(|e| e.borrow().as_ref().map(|(a, _)| a.clone()));
    if let Some(engine) = engine {
        drop(engine.set_session(None));
    }
    // After the channel let go of the feed, so its last block isn't waited
    // on; dropping the thread joins it.
    RUNNING.with(|r| r.borrow_mut().take());
}

/// Clears the grid after [`close`].
fn closed(app: &AppWindow) {
    let ui = app.global::<SessionUi>();
    ui.set_open(false);
    ui.set_playing(false);
    ui.set_tracks(ModelRc::default());
    ui.set_slots(ModelRc::default());
    ui.set_returns(ModelRc::default());
    ui.set_deck_faces(ModelRc::default());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_position_counts_bars_beats_and_sixteenths_from_one() {
        assert_eq!(position_text(0.0), "1.1.1");
        assert_eq!(position_text(5.5), "2.2.3");
        assert_eq!(position_text(-1.0), "1.1.1");
    }

    #[test]
    fn a_new_session_has_two_midi_and_two_audio_tracks() {
        let tracks = blank_tracks();
        let kinds: Vec<_> = tracks.iter().map(|t| t.sound == Sound::Audio).collect();
        assert_eq!(kinds, [false, false, true, true]);
        assert!(tracks
            .iter()
            .all(|t| t.slots.len() == SCENES && t.slots.iter().all(Option::is_none)));
        assert_eq!(tracks[2].name, "Audio");
    }

    #[test]
    fn a_name_becomes_a_safe_file_name() {
        assert_eq!(file_name(" Club Jam "), "Club Jam");
        assert_eq!(file_name("A/B: live?"), "A-B- live-");
        assert_eq!(file_name("..."), "");
    }

    #[test]
    fn a_session_saves_and_opens_again() {
        let mut tracks = blank_tracks();
        tracks[1].sends = [0.4, 0.0];
        tracks[2].muted = true;
        let mut file = SetFile::new(tracks, 124.0);
        file.returns = vec![("A Reverb".into(), RETURN_COLOR)];
        let dir = std::env::temp_dir().join(format!("opendj-session-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Jam.odset");
        set_file::write(&path, &file).unwrap();
        let opened = read(&path, 48_000.0).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(opened.name, "Jam");
        assert_eq!(opened.tempo, 124.0);
        assert!(opened.returns);
        assert_eq!(opened.tracks.len(), 4);
        assert_eq!(opened.tracks[1].sends, [0.4, 0.0]);
        assert!(opened.tracks[2].muted);
    }
}
