//! openDJ for tablets, iPad first: a very small DJ app on openDJ's engine.
//!
//! Two decks laid out as the desktop's 2-Deck decks (the header with the
//! phrase counter, hot cue pads in two banks, beat loops, beat jumps and
//! loop rolls, the loop unit, the tempo fader with key lock and SYNC), the
//! tracks in one folder, a crossfader and waveforms, in the desktop app's
//! look; hot cues are kept between launches. Under the decks, panels for
//! the desktop's mixer, the effects, stems and the desktop's Automix. And, for now, two
//! controllers: the Pioneer DDJ-FLX4 and the Allen & Heath Xone:K2 (see
//! `controllers.txt`), whose browse knobs and LOAD buttons pick and load
//! tracks. The desktop app's other parts (plugin hosting, add-on programs,
//! stems with Python, the library database, HID controllers) are left out.
//!
//! It runs on the desktop too (`cargo run -p opendj-tablet`), to try
//! changes without an iPad. See `crates/tablet/README.md` for the iPad
//! build.

#[cfg(target_os = "android")]
mod android;
// The desktop's beat and phrase counter, shared as it is.
#[allow(dead_code)]
#[path = "../../app/src/beat_counter.rs"]
mod beat_counter;
// The desktop's Automix, shared as it is: it mixes decks A and B through
// the crossfader, from the tablet's own list (see `Queue`).
#[allow(dead_code)]
#[path = "../../app/src/automix.rs"]
mod automix;
#[allow(dead_code)]
#[path = "../../app/src/automix_phrases.rs"]
mod automix_phrases;
mod cues;
mod folder;
mod library;
mod models;
mod multitouch;
mod session;
mod settings;
mod wave;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use opendj_control::{ControlHandle, ControlRegistry};
use opendj_engine::{deck_group, AudioEngine, AudioSetup, Role, Route, Track};
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, VecModel};

slint::include_modules!();

// Ableton Link and the time-stretcher bring C++ code; iOS links its C++
// library only when asked.
#[cfg(target_os = "ios")]
#[link(name = "c++")]
unsafe extern "C" {}

const DECKS: usize = 2;
/// Seconds of track across the scrolling waveforms.
const SPAN: f64 = 8.0;
/// How long an alert or toast notice stays on screen.
const ALERT_TIME: Duration = Duration::from_secs(2);

fn show_notice(w: &AppWindow, s: &mut State, msg: impl Into<String>) {
    let msg = msg.into();
    w.set_status(msg.clone().into());
    s.status = (!msg.is_empty()).then_some((msg, Instant::now()));
}

/// Where the tracks are: `OPENDJ_MUSIC` if set; on iPadOS the folder
/// picked with Folder, else the app's own Documents folder, which the Files
/// app shows as On My iPad › openDJ; elsewhere the user's Music folder.
fn music_folder() -> PathBuf {
    if let Some(dir) = std::env::var_os("OPENDJ_MUSIC").filter(|d| !d.is_empty()) {
        return PathBuf::from(dir);
    }
    if let Some(dir) = folder::restore() {
        return dir;
    }
    #[cfg(target_os = "android")]
    if let Some(dir) = android::default_music_dir() {
        return dir;
    }
    let home = opendj_engine::paths::home_dir().unwrap_or_default();
    if cfg!(target_os = "ios") {
        home.join("Documents")
    } else {
        opendj_engine::scan::default_music_dir().unwrap_or(home)
    }
}

/// `m:ss`.
fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0).round() as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

/// The folder's name, for the track list's heading.
fn folder_name(folder: &std::path::Path) -> String {
    folder
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|n| n != "Documents" || !cfg!(target_os = "ios"))
        .unwrap_or_else(|| "On My iPad".into())
}

/// Takes the presses or steps a controller has left on `c`.
fn take(c: &ControlHandle) -> f64 {
    let v = c.get();
    if v != 0.0 {
        c.set(0.0);
    }
    v
}

/// The controller files the app uses, one per line (see `controllers.txt`).
const CONTROLLER_FILES: &str = include_str!("../controllers.txt");

fn controller_files() -> impl Iterator<Item = &'static str> {
    CONTROLLER_FILES
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
}

/// A folder with only the supported controllers' files, copied from the
/// mappings folder (bundled beside the app on iPadOS, the repository's
/// `res/controllers` on the desktop), so no other mapping is picked.
fn controllers_dir() -> Option<PathBuf> {
    let from = opendj_controllers::default_mappings_dir()?;
    let to = opendj_engine::paths::cache_base()?
        .join(opendj_engine::paths::app_folder_name())
        .join("tablet-controllers");
    let _ = std::fs::remove_dir_all(&to);
    std::fs::create_dir_all(&to).ok()?;
    for file in controller_files() {
        // Device files go in a `devices` folder, where mappings find them.
        if let Some(dir) = to.join(file).parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Err(e) = std::fs::copy(from.join(file), to.join(file)) {
            eprintln!("controller file {file}: {e}");
        }
    }
    Some(to)
}

/// The outputs for a device with `channels` channels, as picked in the
/// AUDIO menu: Controller mode (master + headphones) or External Mixer mode
/// (Deck A on 1-2, Deck B on 3-4 for hardware mixers such as EP-136).
fn audio_setup(channels: u16) -> AudioSetup {
    let audio = settings::audio().fitted(channels);
    let mut setup = AudioSetup::default();
    #[cfg(target_os = "android")]
    {
        // Android's mixer and USB audio interfaces natively run at 48 kHz;
        // pinning 48 kHz avoids sample-rate switches on USB hotplug.
        setup.sample_rate = Some(48_000);
    }
    if settings::on_the_go() && channels >= 4 {
        // Dual-output On-The-Go mode: ch 0-1 (Master) -> Bluetooth speaker,
        // ch 2-3 (Headphones Cue) -> K.O. / USB headphones.
        setup.external_mixer = false;
        setup.routes = vec![
            Route {
                role: Role::Master,
                device: String::new(),
                pair: 0,
            },
            Route {
                role: Role::Headphones,
                device: String::new(),
                pair: 1,
            },
        ];
    } else if audio.external_mixer && channels >= 4 {
        setup.external_mixer = true;
        setup.routes = vec![
            Route {
                role: Role::Deck1,
                device: String::new(),
                pair: 0,
            },
            Route {
                role: Role::Deck2,
                device: String::new(),
                pair: 1,
            },
        ];
    } else {
        setup.routes[0].pair = audio.master;
        if let Some(pair) = audio.phones {
            setup.routes.push(Route {
                role: Role::Headphones,
                device: String::new(),
                pair,
            });
        }
    }
    setup.buffer_frames = Some(settings::BUFFERS[audio.buffer]);
    session::set_buffer(settings::BUFFERS[audio.buffer]);
    setup
}

/// Syncs `[Master],external_mixer` in the control registry to match `setup`.
fn apply_external_mixer_control(registry: &ControlRegistry, setup: &AudioSetup) {
    if let Some(c) = registry.get("[Master]", "external_mixer") {
        c.set_bool(setup.external_mixer);
    }
}

/// What the AUDIO pill says for `channels`.
fn outputs_text(channels: u16) -> String {
    settings::audio().fitted(channels).text()
}

/// Shows the AUDIO menu's state: the output, its channels, the picks.
fn show_audio(w: &AppWindow, channels: u16) {
    let audio = settings::audio().fitted(channels);
    w.set_outputs(outputs_text(channels).into());
    w.set_phones(audio.phones.is_some());
    w.set_audio_device(session::output_name().into());
    w.set_audio_channels(channels as i32);
    w.set_audio_master(audio.master as i32);
    w.set_audio_phones(audio.phones.map_or(-1, i32::from));
    w.set_audio_buffer(audio.buffer as i32);
    w.set_audio_external_mixer(audio.external_mixer);
}

/// Up to two letters for a cover tile: the artist's initials, else the
/// title's.
fn initials(track: &Track) -> String {
    let from = if track.artist.trim().is_empty() {
        &track.title
    } else {
        &track.artist
    };
    from.split_whitespace()
        .filter_map(|w| w.chars().find(|c| c.is_alphanumeric()))
        .flat_map(char::to_uppercase)
        .take(2)
        .collect()
}

/// Cue & hot cue marker colors matching `Theme.cue` and `Theme.hotcues`.
const CUE_COLOR: u32 = 0xff9f0a;
const HOTCUE_COLORS: [u32; 8] = [
    0x0064c8, 0x04bc00, 0xdcb800, 0xc45800, 0xc0002c, 0xc42874, 0x7838c4, 0x10bcbc,
];

/// The controls one deck is played with.
struct DeckControls {
    play: ControlHandle,
    cue: ControlHandle,
    cue_lit: ControlHandle,
    cue_point: ControlHandle,
    hotcues: Vec<(usize, ControlHandle, ControlHandle)>,
    sync_enabled: ControlHandle,
    sync_leader: ControlHandle,
    position: ControlHandle,
    bpm: ControlHandle,
    rate: ControlHandle,
    rate_range: ControlHandle,
    rate_range_set: ControlHandle,
    rate_dir: ControlHandle,
    loop_size: ControlHandle,
    looping: ControlHandle,
    loop_start: ControlHandle,
    loop_end: ControlHandle,
    /// A controller's LOAD button for this deck.
    load: ControlHandle,
}

impl DeckControls {
    fn new(reg: &ControlRegistry, deck: usize) -> Self {
        let g = deck_group(deck);
        let get = |item: &str| {
            reg.get(&g, item)
                .unwrap_or_else(|| panic!("the engine has no {g},{item}"))
        };
        let hotcues = (1..=16)
            .filter_map(|n| {
                Some((
                    n,
                    reg.get(&g, &format!("hotcue_{n}_enabled"))?,
                    reg.get(&g, &format!("hotcue_{n}_position"))?,
                ))
            })
            .collect();
        Self {
            play: get("play"),
            cue: get("cue_default"),
            cue_lit: get("cue_indicator"),
            cue_point: get("cue_point"),
            hotcues,
            sync_enabled: get("sync_enabled"),
            sync_leader: get("sync_leader"),
            position: get("playposition"),
            bpm: get("bpm"),
            rate: get("rate"),
            rate_range: get("rateRange"),
            rate_range_set: get("rate_range_set"),
            rate_dir: get("rate_dir"),
            loop_size: get("beatloop_size"),
            looping: get("loop_enabled"),
            loop_start: get("loop_start_position"),
            loop_end: get("loop_end_position"),
            load: reg.free(&g, "LoadSelectedTrack"),
        }
    }

    fn cue_version(&self) -> u64 {
        let mut v = self.cue_point.version() as u64;
        for (_, en, pos) in &self.hotcues {
            v = v
                .wrapping_add(en.version() as u64)
                .wrapping_add(pos.version() as u64);
        }
        v
    }

    fn cue_marks(&self, track: &Track) -> Vec<CueMark> {
        let dur = track.duration.max(1e-6);
        let mut marks = Vec::with_capacity(1 + self.hotcues.len());
        let cue_sec = self.cue_point.get();
        if cue_sec.is_finite() && cue_sec >= 0.0 && cue_sec <= track.duration + 0.05 {
            marks.push(CueMark {
                label: "C".into(),
                color: slint::Color::from_argb_encoded(0xff00_0000 | CUE_COLOR),
                ov: (cue_sec / dur).clamp(0.0, 1.0) as f32,
                sec: cue_sec as f32,
            });
        }
        for (n, en, pos) in &self.hotcues {
            if !en.get_bool() {
                continue;
            }
            let sec = pos.get();
            if !sec.is_finite() || sec < 0.0 {
                continue;
            }
            let rgb = HOTCUE_COLORS[(n - 1) % HOTCUE_COLORS.len()];
            marks.push(CueMark {
                label: n.to_string().into(),
                color: slint::Color::from_argb_encoded(0xff00_0000 | rgb),
                ov: (sec / dur).clamp(0.0, 1.0) as f32,
                sec: sec as f32,
            });
        }
        marks
    }
}

impl DeckControls {
    /// The tempo against the track's own, "+1.2%".
    fn tempo_text(&self) -> String {
        let dir = if self.rate_dir.get() < 0.0 { -1.0 } else { 1.0 };
        let percent = self.rate.get() * self.rate_range.get() * dir * 100.0;
        // No "-0.0%".
        let percent = if percent.abs() < 0.05 { 0.0 } else { percent };
        format!("{percent:+.1}%")
    }

    /// What the loop unit shows: the beat loop size, or while a loop made
    /// with IN and OUT plays, its own length.
    fn loop_text(&self, track: &Track) -> String {
        let size = self.loop_size.get();
        let beats = self
            .looping
            .get_bool()
            .then(|| track.beat_at(self.loop_end.get()) - track.beat_at(self.loop_start.get()))
            .filter(|beats| (beats - size).abs() > 0.01)
            .unwrap_or(size);
        loop_label(beats)
    }
}

/// "4", "1/2", "3.5": a loop length in beats.
fn loop_label(beats: f64) -> String {
    if beats >= 1.0 {
        format!("{}", (beats * 100.0).round() / 100.0)
    } else if beats > 0.0 {
        format!("1/{}", (1.0 / beats).round())
    } else {
        String::new()
    }
}

/// The header's beat and phrase counter for `track` at `seconds`.
fn beat_count(
    track: &Track,
    seconds: f64,
    playing: bool,
    phrases: &[(f64, opendj_waveform::PhraseKind)],
) -> BeatCount {
    let Some(c) = beat_counter::count(track, seconds, phrases) else {
        return BeatCount::default();
    };
    let color = |k| slint::Color::from_argb_encoded(0xff00_0000 | beat_counter::kind_color(k));
    BeatCount {
        shown: true,
        playing,
        beat: c.beat as i32,
        bar: c.bar_in_group as i32,
        last_bar: c.bars_left == 1,
        label: c.label().into(),
        countdown: c.countdown().into(),
        next_text: c.next_text().into(),
        next_color: c
            .next
            .map_or(slint::Color::from_rgb_u8(0x9e, 0x9e, 0xa3), color),
        kind_name: c.kind.map_or("BEAT", beat_counter::kind_name).into(),
        has_kind: c.kind.is_some(),
        kind_color: c.kind.map_or(slint::Color::default(), color),
        ..Default::default()
    }
}

/// Controls the desktop's parts find by name (see `Controls` in
/// crates/app/ui/controls.slint).
#[derive(Default)]
struct Resolved {
    handles: Vec<ControlHandle>,
    /// Indices into `handles` that are real-time VU / peak meters.
    meter_indices: Vec<usize>,
    /// Indices into `handles` that are user/engine state controls.
    state_indices: Vec<usize>,
    by_name: HashMap<(String, String), i32>,
}

fn is_meter_key(key: &str) -> bool {
    matches!(
        key,
        "VuMeter"
            | "VuMeterL"
            | "VuMeterR"
            | "vu_meter"
            | "vu_meter_left"
            | "vu_meter_right"
            | "peak_indicator"
    )
}

/// Binds the `Controls` global to the engine's controls, as the desktop
/// app does. Returns `(ui_version, state_version)` where `ui_version`
/// includes VU meters only when `include_meters` is true (so screens without
/// a mixer never spin Slint's binding graph 60x/sec from audio meter ticks).
fn bind_controls(
    window: &AppWindow,
    registry: Arc<ControlRegistry>,
) -> impl Fn(bool) -> (u64, u64) {
    let handles: Rc<RefCell<Resolved>> = Default::default();
    let controls = window.global::<Controls>();
    let get = {
        let handles = handles.clone();
        move |i: i32| -> Option<ControlHandle> {
            usize::try_from(i)
                .ok()
                .and_then(|i| handles.borrow().handles.get(i).cloned())
        }
    };
    {
        let handles = handles.clone();
        let registry = registry.clone();
        controls.on_resolve(move |group, key| {
            let k = (group.to_string(), key.to_string());
            let mut h = handles.borrow_mut();
            if let Some(i) = h.by_name.get(&k) {
                return *i;
            }
            let Some(handle) = registry.get(&k.0, &k.1) else {
                eprintln!("the window refers to unknown control {},{}", k.0, k.1);
                // Cache the miss so a bad control name logs once instead of
                // spamming stderr on every Controls.tick.
                h.by_name.insert(k, -1);
                return -1;
            };
            let idx = h.handles.len();
            let i = idx as i32;
            let meter = is_meter_key(&k.1);
            h.handles.push(handle);
            if meter {
                h.meter_indices.push(idx);
            } else {
                h.state_indices.push(idx);
            }
            h.by_name.insert(k, i);
            i
        });
    }
    let g = get.clone();
    controls.on_parameter(move |i, _| g(i).map_or(0.0, |c| c.get_parameter() as f32));
    let g = get.clone();
    controls.on_value(move |i, _| g(i).map_or(0.0, |c| c.get() as f32));
    // Where a controller's fader is while it waits to pick the control up.
    let g = get.clone();
    controls.on_hardware(move |i, _| {
        g(i).and_then(|c| {
            let hw = opendj_controllers::pickup::hardware_position(c.key())?;
            ((hw - c.get_parameter()).abs() > opendj_controllers::pickup::THRESHOLD)
                .then_some(hw as f32)
        })
        .unwrap_or(-1.0)
    });
    let bump_tick = {
        let weak = window.as_weak();
        move || {
            if let Some(w) = weak.upgrade() {
                let c = w.global::<Controls>();
                c.set_tick(c.get_tick().wrapping_add(1));
            }
        }
    };
    let release_solo_sync = {
        let registry = registry.clone();
        move |c: &ControlHandle| {
            let key = c.key();
            if key.item != "rate" {
                return;
            }
            let other = match key.group.as_str() {
                "[Channel1]" => "[Channel2]",
                "[Channel2]" => "[Channel1]",
                _ => return,
            };
            let mine_sync = registry.get(&key.group, "sync_enabled");
            let other_sync = registry.get(other, "sync_enabled");
            if mine_sync.as_ref().is_some_and(|s| s.get_bool())
                && !other_sync.as_ref().is_some_and(|s| s.get_bool())
            {
                if let Some(s) = mine_sync {
                    s.set_bool(false);
                }
                if let Some(l) = registry.get(&key.group, "sync_leader") {
                    l.set(0.0);
                }
                if let Some(l) = registry.get(other, "sync_leader") {
                    l.set(0.0);
                }
            }
        }
    };
    let (g, bump, rel) = (get.clone(), bump_tick.clone(), release_solo_sync.clone());
    controls.on_set_parameter(move |i, p| {
        if let Some(c) = g(i) {
            if (c.get_parameter() - p as f64).abs() > 1e-9 {
                rel(&c);
                c.set_parameter(p as f64);
                bump();
            }
        }
    });
    let (g, bump) = (get.clone(), bump_tick.clone());
    controls.on_set_value(move |i, v| {
        if let Some(c) = g(i) {
            if (c.get() - v as f64).abs() > 1e-9 {
                c.set(v as f64);
                bump();
            }
        }
    });
    let (g, bump) = (get.clone(), bump_tick.clone());
    controls.on_toggle(move |i| {
        if let Some(c) = g(i) {
            c.toggle();
            bump();
        }
    });
    controls.on_reset(move |i| {
        if let Some(c) = get(i) {
            release_solo_sync(&c);
            c.reset();
            bump_tick();
        }
    });
    move |include_meters: bool| {
        let h = handles.borrow();
        let state_ver: u64 = h
            .state_indices
            .iter()
            .map(|&i| h.handles[i].version() as u64)
            .sum::<u64>()
            + h.handles.len() as u64
            + opendj_controllers::pickup::version();
        let ui_ver = if include_meters {
            state_ver
                + h.meter_indices
                    .iter()
                    .map(|&i| h.handles[i].version() as u64)
                    .sum::<u64>()
        } else {
            state_ver
        };
        (ui_ver, state_ver)
    }
}

fn apply_touch_outcome(
    window: &AppWindow,
    transport: &[(ControlHandle, ControlHandle); DECKS],
    loaded: &opendj_engine::LoadedTracks,
    out: multitouch::TouchOutcome,
) {
    for d in out.play_toggles {
        if d < DECKS {
            let c = &transport[d].0;
            if c.get_bool() {
                c.set(0.0);
            } else {
                let has_track = loaded
                    .read()
                    .ok()
                    .and_then(|t| t.get(d).cloned().flatten())
                    .is_some();
                if has_track {
                    c.set(1.0);
                }
            }
        }
    }
    for (d, down) in out.cue_changes {
        if d < DECKS {
            transport[d].1.set_bool(down);
        }
    }
    if out.bumped {
        let c = window.global::<Controls>();
        c.set_tick(c.get_tick().wrapping_add(1));
    }
    for ev in out.slint_events {
        use slint::platform::{PointerEventButton, WindowEvent};
        let wev = match ev {
            multitouch::SlintPointerEvent::Pressed(x, y) => WindowEvent::PointerPressed {
                position: slint::LogicalPosition::new(x, y),
                button: PointerEventButton::Left,
            },
            multitouch::SlintPointerEvent::Moved(x, y) => WindowEvent::PointerMoved {
                position: slint::LogicalPosition::new(x, y),
            },
            multitouch::SlintPointerEvent::Released(x, y) => WindowEvent::PointerReleased {
                position: slint::LogicalPosition::new(x, y),
                button: PointerEventButton::Left,
            },
            multitouch::SlintPointerEvent::Exited => WindowEvent::PointerExited,
        };
        window.window().dispatch_event(wev);
    }
}

/// Connects the `MultiTouch` Slint global to the per-finger touch dispatcher
/// (and on Android, wakes the UI thread whenever Kotlin delivers a raw
/// multi-pointer `MotionEvent` batch).
fn bind_multitouch(
    window: &AppWindow,
    registry: Arc<ControlRegistry>,
    transport: [(ControlHandle, ControlHandle); DECKS],
    loaded: opendj_engine::LoadedTracks,
) {
    let mt_state = Arc::new(Mutex::new(multitouch::MultiTouchState::new(registry)));
    let mt = window.global::<MultiTouch>();
    {
        let st = mt_state.clone();
        mt.on_clear(move || {
            if let Ok(mut s) = st.lock() {
                s.clear_zones();
            }
        });
    }
    {
        let st = mt_state.clone();
        mt.on_register(move |kind, group, key, flag, x, y, w, h| {
            let Some(kind) = multitouch::ZoneKind::from_i32(kind) else {
                return;
            };
            if let Ok(mut s) = st.lock() {
                s.register_zone(kind, group.into(), key.into(), flag, x, y, w, h);
            }
        });
    }
    {
        let (st, w_weak, transport, loaded) = (
            mt_state.clone(),
            window.as_weak(),
            transport.clone(),
            loaded.clone(),
        );
        mt.on_set_modal(move |open| {
            #[cfg(target_os = "android")]
            android::set_multitouch_active(!open);
            let out = st.lock().ok().map(|mut s| s.set_modal(open));
            if let (Some(w), Some(out)) = (w_weak.upgrade(), out) {
                apply_touch_outcome(&w, &transport, &loaded, out);
            }
        });
    }

    #[cfg(target_os = "android")]
    {
        let w_weak = window.as_weak();
        android::register_touch_waker(move || {
            let (st, w_weak, transport, loaded) = (
                mt_state.clone(),
                w_weak.clone(),
                transport.clone(),
                loaded.clone(),
            );
            let _ = slint::invoke_from_event_loop(move || {
                let Some(w) = w_weak.upgrade() else {
                    return;
                };
                let scale = w.window().scale_factor().max(0.5);
                let batches = android::drain_touch_batches();
                let now = Instant::now();
                for mut batch in batches {
                    for p in &mut batch.pointers {
                        p.x /= scale;
                        p.y /= scale;
                    }
                    let out = st.lock().ok().map(|mut s| s.handle_batch(&batch, now));
                    if let Some(out) = out {
                        apply_touch_outcome(&w, &transport, &loaded, out);
                    }
                }
            });
        });
    }
}

/// A track's phrases, earliest first, as the beat counter takes them.
type Phrases = Vec<(f64, opendj_waveform::PhraseKind)>;

/// The built-in effects, for the FX panel and the Pad FX pads: their
/// names by `loaded_effect`, each one's second knob named, and the picker's
/// list in the desktop's order (by kind, then A to Z).
fn show_effects(window: &AppWindow) {
    use opendj_engine::{parameter_names, AVAILABLE_EFFECTS, EFFECT_MENU_ORDER};
    let list = window.global::<EffectList>();
    let names: Vec<SharedString> = AVAILABLE_EFFECTS.iter().map(|&n| n.into()).collect();
    list.set_names(ModelRc::new(VecModel::from(names)));
    list.set_builtin_count(AVAILABLE_EFFECTS.len() as i32);
    let params = list.get_slider_params();
    let labels: Vec<SharedString> = (0..AVAILABLE_EFFECTS.len())
        .map(|i| {
            let p = params.row_data(i).unwrap_or(-1);
            usize::try_from(p)
                .ok()
                .and_then(|p| parameter_names((i + 1) as f64).get(p).copied())
                .unwrap_or("")
                .into()
        })
        .collect();
    list.set_slider_labels(ModelRc::new(VecModel::from(labels)));
    let choices: Vec<FxChoice> = EFFECT_MENU_ORDER
        .iter()
        .filter_map(|&n| {
            Some(FxChoice {
                name: (*AVAILABLE_EFFECTS.get(n.checked_sub(1)?)?).into(),
                number: n as i32,
            })
        })
        .collect();
    window.set_effects(ModelRc::new(VecModel::from(choices)));
}

/// What the screen shows that isn't in a control.
struct State {
    tracks: Vec<Arc<Track>>,
    /// The tree's open folder and the tracks listed from it.
    listing: library::Listing,
    /// The tracks on the decks when the list was last shown, by path, to
    /// mark their rows.
    on_decks: Vec<Option<PathBuf>>,
    /// Each deck's overview, and what it was drawn from: the track (by
    /// address) and how much of its waveform there was.
    overviews: [(usize, usize, Image); DECKS],
    /// Each deck's detail waveform cache: (track addr, quantized ms, w, h, finest len, image).
    waves: [(usize, i64, u32, u32, usize, Image); DECKS],
    /// Each deck's cover, and the track (by address) it is for.
    covers: [(usize, Option<Image>); DECKS],
    /// Each deck's cached stem info (refreshed on track load or periodically).
    stems: [(usize, DeckInfo); DECKS],
    /// Persistent Slint models for each deck's cue & hotcue waveform markers,
    /// plus the `(track addr, cue_version)` they were last populated for so we
    /// never call `set_vec` (which resets Slint's repeater tree) during playback.
    cue_models: [Rc<VecModel<CueMark>>; DECKS],
    cue_models_key: [(usize, u64); DECKS],
    status: Option<(String, Instant)>,
    /// The folder the tracks are in.
    folder: PathBuf,
    /// Tracks still in iCloud Drive, being downloaded.
    cloud: HashSet<PathBuf>,
    /// Each deck's phrases for the counter, and the track (by address) and
    /// how much of its waveform they were found from.
    phrases: [(usize, usize, Phrases); DECKS],
    /// The Automix list.
    queue: Queue,
    /// Generation counter to discard stale background cover-loading jobs.
    cover_job: u64,
    /// Cancellation flag for an active Library batch analysis job.
    analyze_cancel: Option<Arc<AtomicBool>>,
    /// Recently played track paths (most recent first) for the Library Played tab.
    played: Vec<PathBuf>,
    /// User-created playlists persisted in settings.
    playlists: Vec<settings::UserPlaylist>,
    /// Currently open playlist in Playlists tab (-1 = list, 0 = Recently Played, 1.. = user).
    open_playlist: i32,
    /// Pending playlist index waiting for the Android SAF USB folder picker.
    pending_export_playlist: Option<usize>,
    /// True while a CDJ USB export job is running in the background.
    exporting: bool,
    /// Last track pointer recorded into `played` for each deck.
    last_recorded_deck: [usize; DECKS],
    /// Cached recording state/seconds for UI updates.
    last_rec_active: bool,
    last_rec_secs: u64,
    /// Applies the default 1/2-beat Echo division once the engine initializes Slot 1.
    echo_half_beat_applied: bool,
}

/// The tracks Automix plays next. Each gets its own id when it is added,
/// so the same track can be on the list twice, and a rescan, which numbers
/// the folder's tracks again, doesn't mix them up.
#[derive(Default)]
struct Queue {
    tracks: Vec<Arc<Track>>,
    next_id: usize,
    /// Bumped on every change, to list it again.
    version: u64,
}

impl Queue {
    /// Ids well clear of the folder's (its file numbers).
    const FIRST_ID: usize = 1 << 40;

    fn add(&mut self, track: &Track) {
        let mut t = track.clone();
        t.id = Self::FIRST_ID + self.next_id;
        self.next_id += 1;
        self.tracks.push(Arc::new(t));
        self.version += 1;
    }

    fn remove_at(&mut self, index: usize) {
        if index < self.tracks.len() {
            self.tracks.remove(index);
            self.version += 1;
        }
    }

    /// Takes out rows `first` to `last`.
    fn remove_rows(&mut self, first: usize, last: usize) {
        if first < self.tracks.len() {
            self.tracks.drain(first..=last.min(self.tracks.len() - 1));
            self.version += 1;
        }
    }
}

/// Automix's view of the tablet: the list, and the engine to load with
/// (with the hot cues saved for the track, as LOAD does).
struct AutomixHost<'a> {
    queue: &'a mut Queue,
    engine: &'a AudioEngine,
    cues: &'a cues::CueStore,
}

impl automix::Host for AutomixHost<'_> {
    fn track_at(&self, index: usize) -> Option<Arc<Track>> {
        self.queue.tracks.get(index).cloned()
    }

    fn queued(&self) -> usize {
        self.queue.tracks.len()
    }

    fn remove(&mut self, id: usize) {
        if let Some(i) = self.queue.tracks.iter().position(|t| t.id == id) {
            self.queue.remove_at(i);
        }
    }

    fn requeue(&mut self, id: usize) {
        if let Some(i) = self.queue.tracks.iter().position(|t| t.id == id) {
            let t = self.queue.tracks.remove(i);
            self.queue.tracks.push(t);
            self.queue.version += 1;
        }
    }

    fn load(&mut self, deck: usize, track: Arc<Track>) {
        self.engine.load_track(deck, with_cues(&track, self.cues));
    }
}

/// The track with the hot cues saved for it, if there are any.
fn with_cues(track: &Arc<Track>, store: &cues::CueStore) -> Arc<Track> {
    let saved = path_of(track).map(|p| store.get(p));
    match saved.filter(|c| !c.is_empty()) {
        Some(hotcues) => {
            let mut t = (**track).clone();
            t.info.hotcues = hotcues;
            Arc::new(t)
        }
        None => track.clone(),
    }
}

/// The stems part of a deck's info, as the desktop fills it: the stems
/// playing, whether high-quality ones are being made, and how far along.
fn stem_info(track: &Track) -> DeckInfo {
    use opendj_engine::stems::{self, Quality, Separation};
    let stems = track.audio.as_ref().and_then(|a| a.stems());
    let hq = stems.is_some_and(|s| s.playing_quality() == Quality::High);
    let separation = path_of(track).and_then(stems::separation);
    let busy = matches!(
        separation,
        Some(Separation::Waiting | Separation::Running | Separation::Done)
    );
    let file = path_of(track).is_some();
    DeckInfo {
        loaded: true,
        stem_names: ModelRc::new(VecModel::from(stems.map_or(Vec::new(), |s| {
            s.info
                .iter()
                .map(|i| SharedString::from(i.name.as_str()))
                .collect()
        }))),
        stem_colors: ModelRc::new(VecModel::from(stems.map_or(Vec::new(), |s| {
            s.info
                .iter()
                .map(|i| slint::Color::from_argb_encoded(0xff00_0000 | i.color))
                .collect()
        }))),
        stem_status: match &separation {
            Some(Separation::Failed(e)) => e.as_str().into(),
            _ => SharedString::new(),
        },
        stem_hq: hq,
        stem_preparing: busy && !hq,
        stem_progress: path_of(track)
            .and_then(|path| {
                stems::separating()
                    .filter(|(p, _)| p == path)
                    .map(|(_, done)| done)
            })
            .unwrap_or(-1.0),
        can_prepare_hq: file && !hq && !busy,
        ..Default::default()
    }
}

fn path_of(track: &Track) -> Option<&std::path::Path> {
    match &track.source {
        opendj_engine::Source::File(p) => Some(p),
        _ => None,
    }
}

impl State {
    /// The track on list row `row`.
    fn picked(&self, row: i32) -> Option<&Arc<Track>> {
        let i = *self.listing.shown.get(usize::try_from(row).ok()?)?;
        self.tracks.get(i)
    }

    /// The track on Previously Played row `row` (matching `rows_for_paths` order).
    fn picked_history(&self, row: i32) -> Option<&Arc<Track>> {
        let row = usize::try_from(row).ok()?;
        let mut seen = 0usize;
        for p in &self.played {
            if let Some(t) = self.tracks.iter().find(|t| path_of(t) == Some(p.as_path())) {
                if seen == row {
                    return Some(t);
                }
                seen += 1;
            }
        }
        None
    }
}

/// Lists the open folder's tracks, and the tree beside them.
fn show_library(w: &AppWindow, s: &mut State) {
    w.set_folders(s.listing.tree());
    w.set_current_folder(s.listing.current as i32);
    w.set_rows(s.listing.rows(&s.tracks, &s.cloud, &s.on_decks));
    sync_playlists(w, s);
    w.set_folder(s.listing.name().into());
    w.set_duration(s.listing.duration(&s.tracks));
    let n = s.listing.shown.len() as i32;
    let at = w.get_selected();
    w.set_selected(if n == 0 { -1 } else { at.clamp(0, n - 1) });
}

/// What the status line says about the iCloud downloads.
fn cloud_status(n: usize) -> SharedString {
    match n {
        0 => SharedString::new(),
        1 => "1 track is downloading from iCloud".into(),
        n => format!("{n} tracks are downloading from iCloud").into(),
    }
}

/// Reads the folder's tracks off the UI thread, then lists them. Tracks
/// still in iCloud are listed by name and asked for.
fn scan(window: slint::Weak<AppWindow>, state: Rc<RefCell<State>>) {
    let folder = state.borrow().folder.clone();
    if let Some(w) = window.upgrade() {
        w.set_status("Reading your tracks…".into());
        w.set_folder(folder_name(&folder).into());
    }
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let (files, cloud) = folder::audio_files(&folder);
        let mut tracks: Vec<Arc<Track>> = files
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let mut t = opendj_engine::scan::read_track(i, p);
                // Enrich tracks with cached analysis BPM & Key if missing from tags.
                if t.bpm <= 0.0 || t.key.is_empty() {
                    if let Some(a) = opendj_engine::cache::load(p) {
                        if t.bpm <= 0.0 && a.bpm > 0.0 {
                            t.bpm = a.bpm;
                        }
                        if t.key.is_empty() {
                            if let Some(k) = a.key {
                                t.key = k.camelot();
                            }
                        }
                    }
                }
                Arc::new(t)
            })
            .collect();
        tracks.sort_by(|a, b| {
            (a.artist.to_lowercase(), a.title.to_lowercase())
                .cmp(&(b.artist.to_lowercase(), b.title.to_lowercase()))
        });
        let cloud: HashSet<PathBuf> = cloud.into_iter().collect();
        let _ = tx.send((tracks, cloud.clone()));
        for path in &cloud {
            folder::download(path);
        }
    });
    // Polled rather than sent across: the tracks stay on this thread.
    let timer = Rc::new(slint::Timer::default());
    let keep = timer.clone();
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(100),
        move || {
            let Ok((tracks, cloud)) = rx.try_recv() else {
                return;
            };
            keep.stop();
            let Some(w) = window.upgrade() else {
                return;
            };
            let mut s = state.borrow_mut();
            w.set_status(if tracks.is_empty() {
                if folder::CAN_PICK {
                    "No tracks here: tap Folder to pick your music, or copy it into openDJ's folder in the Files app"
                        .into()
                } else {
                    "No tracks yet: copy music into the folder, then Rescan".into()
                }
            } else {
                cloud_status(cloud.len())
            });
            s.tracks = tracks;
            s.cloud = cloud;
            s.cover_job = s.cover_job.wrapping_add(1);
            let job_id = s.cover_job;
            let cover_work: Vec<(PathBuf, String)> = s
                .tracks
                .iter()
                .filter_map(|t| {
                    let p = path_of(t)?;
                    if s.cloud.contains(p) || t.cover.is_some() {
                        return None;
                    }
                    Some((p.to_path_buf(), t.album.clone()))
                })
                .collect();
            let s = &mut *s;
            s.listing.refresh(&s.folder, &s.tracks, None);
            w.set_selected(0);
            show_library(&w, s);
            if !cover_work.is_empty() {
                load_library_covers(window.clone(), state.clone(), job_id, cover_work);
            }
        },
    );
}

/// Progressively decodes 96x96 album art thumbnails on a low-priority thread
/// so the library appears immediately and real album art fills in smoothly.
fn load_library_covers(
    window: slint::Weak<AppWindow>,
    state: Rc<RefCell<State>>,
    job_id: u64,
    work: Vec<(PathBuf, String)>,
) {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        opendj_engine::background::lower_priority();
        let mut batch = Vec::with_capacity(12);
        for (path, album) in work {
            if let Some(cover) = opendj_engine::cover::find_sized(&path, &album, 96) {
                batch.push((path, Arc::new(cover)));
                if batch.len() >= 12 {
                    if tx.send(std::mem::take(&mut batch)).is_err() {
                        return;
                    }
                }
            }
        }
        if !batch.is_empty() {
            let _ = tx.send(batch);
        }
    });
    let timer = Rc::new(slint::Timer::default());
    let keep = timer.clone();
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(80),
        move || {
            let Some(w) = window.upgrade() else {
                keep.stop();
                return;
            };
            let mut updates = Vec::new();
            let mut disconnected = false;
            loop {
                match rx.try_recv() {
                    Ok(batch) => updates.extend(batch),
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
            if !updates.is_empty() {
                let mut guard = state.borrow_mut();
                if guard.cover_job != job_id {
                    keep.stop();
                    return;
                }
                let by_path: HashMap<PathBuf, Arc<opendj_engine::cover::Cover>> =
                    updates.into_iter().collect();
                let mut changed = false;
                for entry in guard.tracks.iter_mut() {
                    if let Some(cover) = path_of(entry).and_then(|p| by_path.get(p)) {
                        let mut updated = (**entry).clone();
                        updated.cover = Some(cover.clone());
                        *entry = Arc::new(updated);
                        changed = true;
                    }
                }
                if changed {
                    let s = &mut *guard;
                    w.set_rows(s.listing.rows(&s.tracks, &s.cloud, &s.on_decks));
                    sync_playlists(&w, s);
                }
            }
            if disconnected {
                keep.stop();
            }
        },
    );
}

/// Syncs the Playlists list model, open playlist tracks, and Recently Played history rows.
fn sync_playlists(w: &AppWindow, s: &mut State) {
    let mut items = Vec::with_capacity(s.playlists.len() + 1);
    items.push(PlaylistItem {
        name: "Recently Played".into(),
        count: s.played.len() as i32,
        builtin: true,
    });
    for pl in &s.playlists {
        items.push(PlaylistItem {
            name: pl.name.clone().into(),
            count: pl.tracks.len() as i32,
            builtin: false,
        });
    }
    w.set_playlists(ModelRc::new(VecModel::from(items)));
    w.set_history_rows(
        s.listing
            .rows_for_paths(&s.played, &s.tracks, &s.cloud, &s.on_decks),
    );
    if s.open_playlist >= 0 {
        let idx = s.open_playlist as usize;
        let paths: Option<Vec<PathBuf>> = if idx == 0 {
            Some(s.played.clone())
        } else {
            s.playlists.get(idx - 1).map(|p| p.tracks.clone())
        };
        match paths {
            Some(p) => {
                w.set_playlist_rows(
                    s.listing
                        .rows_for_paths(&p, &s.tracks, &s.cloud, &s.on_decks),
                );
            }
            None => {
                s.open_playlist = -1;
                w.set_open_playlist(-1);
                w.set_playlist_rows(ModelRc::new(VecModel::default()));
            }
        }
    }
}

/// Resolves the track at `item_row` inside playlist `playlist_idx` (0 = Recently Played, 1.. = user).
fn playlist_track_at<'a>(s: &'a State, playlist_idx: i32, item_row: i32) -> Option<&'a Arc<Track>> {
    let row = usize::try_from(item_row).ok()?;
    let path = if playlist_idx == 0 {
        s.played.get(row)?
    } else {
        let idx = usize::try_from(playlist_idx - 1).ok()?;
        s.playlists.get(idx)?.tracks.get(row)?
    };
    s.tracks.iter().find(|t| path_of(t) == Some(path.as_path()))
}

/// Runs fresh BPM/Key/BeatGrid/Waveform analysis on a single track in the background.
fn analyze_single_track(
    window: slint::Weak<AppWindow>,
    state: Rc<RefCell<State>>,
    track: Arc<Track>,
) {
    let Some(path) = path_of(&track).map(|p| p.to_path_buf()) else {
        return;
    };
    let title = track.title.clone();
    if let Some(w) = window.upgrade() {
        let mut s = state.borrow_mut();
        show_notice(&w, &mut s, format!("Analyzing {title}…"));
    }
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        opendj_engine::background::lower_priority();
        let res = opendj_engine::loader::analyse_file(&track, true);
        let _ = tx.send(res);
    });
    let timer = Rc::new(slint::Timer::default());
    let keep = timer.clone();
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(120),
        move || match rx.try_recv() {
            Ok(res) => {
                keep.stop();
                let Some(w) = window.upgrade() else {
                    return;
                };
                let mut guard = state.borrow_mut();
                match res {
                    Ok(analysed) => {
                        let key = opendj_engine::key::Key::parse(&analysed.key)
                            .map(|k| k.camelot())
                            .unwrap_or_else(|| analysed.key.clone());
                        if let Some(entry) = guard
                            .tracks
                            .iter_mut()
                            .find(|t| path_of(t) == Some(path.as_path()))
                        {
                            let mut updated = (**entry).clone();
                            if analysed.bpm > 0.0 {
                                updated.bpm = analysed.bpm;
                            }
                            if !key.is_empty() {
                                updated.key = key;
                            }
                            *entry = Arc::new(updated);
                        }
                        let s = &mut *guard;
                        w.set_rows(s.listing.rows(&s.tracks, &s.cloud, &s.on_decks));
                        sync_playlists(&w, s);
                        show_notice(&w, s, format!("Analyzed {title}"));
                    }
                    Err(e) => {
                        show_notice(&w, &mut guard, format!("Analysis failed: {e}"));
                    }
                }
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                keep.stop();
            }
        },
    );
}

/// Runs a Pioneer CDJ (Device Library `export.pdb` + OneLibrary `exportLibrary.db` + ANLZ)
/// export for playlist `playlist_idx` on a background thread.
fn run_cdj_export(
    window: slint::Weak<AppWindow>,
    state: Rc<RefCell<State>>,
    cue_store: Rc<RefCell<cues::CueStore>>,
    playlist_idx: usize,
    target_label: String,
) {
    let Some(w) = window.upgrade() else {
        return;
    };
    let (playlist_name, tracks): (String, Vec<Track>) = {
        let mut s = state.borrow_mut();
        if s.exporting {
            show_notice(&w, &mut s, "Export already in progress");
            return;
        }
        let (name, paths): (String, Vec<PathBuf>) = if playlist_idx == 0 {
            ("Recently Played".into(), s.played.clone())
        } else if let Some(pl) = s.playlists.get(playlist_idx - 1) {
            (pl.name.clone(), pl.tracks.clone())
        } else {
            show_notice(&w, &mut s, "Playlist not found");
            return;
        };
        let store = cue_store.borrow();
        let resolved: Vec<Track> = paths
            .iter()
            .filter_map(|p| {
                s.tracks
                    .iter()
                    .find(|t| path_of(t) == Some(p.as_path()))
                    .map(|t| {
                        let mut tr = (**t).clone();
                        let saved = store.get(p);
                        if !saved.is_empty() {
                            tr.info.hotcues = saved;
                        }
                        tr
                    })
            })
            .collect();
        if resolved.is_empty() {
            show_notice(&w, &mut s, "Playlist has no local tracks to export");
            return;
        }
        s.exporting = true;
        w.set_exporting(true);
        w.set_export_progress(format!("Exporting 0/{} to CDJ USB…", resolved.len()).into());
        show_notice(&w, &mut s, format!("Exporting \"{name}\" to CDJ USB…"));
        (name, resolved)
    };

    enum ExportMsg {
        Progress(String),
        Done(Result<opendj_export::Report, String>),
    }

    let (tx, rx) = std::sync::mpsc::channel();
    let label_for_thread = target_label.clone();
    std::thread::spawn(move || {
        opendj_engine::background::lower_priority();
        let staging = opendj_engine::paths::cache_base()
            .unwrap_or_else(std::env::temp_dir)
            .join("cdj-export");
        let _ = std::fs::remove_dir_all(&staging);
        if let Err(e) = std::fs::create_dir_all(&staging) {
            let _ = tx.send(ExportMsg::Done(Err(format!("staging dir failed: {e}"))));
            return;
        }
        let list = opendj_export::List {
            name: playlist_name.clone(),
            parent: None,
            folder: false,
            tracks: (0..tracks.len()).collect(),
        };
        let opts = opendj_export::Options {
            root: staging.clone(),
            name: if label_for_thread.is_empty() {
                "openDJ".into()
            } else {
                label_for_thread.clone()
            },
            device_library: true,
            one_library: true,
            engine_dj: false,
            camelot: true,
        };
        let tx_step = tx.clone();
        let export_res = opendj_export::export(&tracks, &[list], &opts, &mut |step| {
            let msg = match step {
                opendj_export::Step::Track { done, total, title } => {
                    format!("Exporting {}/{total}: {title}", done + 1)
                }
                opendj_export::Step::Library => "Writing CDJ export.pdb + OneLibrary…".into(),
            };
            let _ = tx_step.send(ExportMsg::Progress(msg));
            true
        });
        let final_res = match export_res {
            Ok(report) => {
                #[cfg(target_os = "android")]
                {
                    let _ = tx.send(ExportMsg::Progress("Copying files to USB stick…".into()));
                    match android::copy_export_staging_to_tree(&staging) {
                        Ok(()) => {
                            let _ = std::fs::remove_dir_all(&staging);
                            Ok(report)
                        }
                        Err(e) => {
                            let _ = std::fs::remove_dir_all(&staging);
                            Err(e)
                        }
                    }
                }
                #[cfg(not(target_os = "android"))]
                {
                    Ok(report)
                }
            }
            Err(e) => {
                let _ = std::fs::remove_dir_all(&staging);
                Err(e.to_string())
            }
        };
        let _ = tx.send(ExportMsg::Done(final_res));
    });

    let timer = Rc::new(slint::Timer::default());
    let keep = timer.clone();
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(150),
        move || {
            let Some(w) = window.upgrade() else {
                keep.stop();
                return;
            };
            loop {
                match rx.try_recv() {
                    Ok(ExportMsg::Progress(msg)) => {
                        w.set_export_progress(msg.into());
                    }
                    Ok(ExportMsg::Done(res)) => {
                        keep.stop();
                        let mut s = state.borrow_mut();
                        s.exporting = false;
                        w.set_exporting(false);
                        w.set_export_progress(SharedString::new());
                        match res {
                            Ok(report) => {
                                show_notice(
                                    &w,
                                    &mut s,
                                    format!(
                                        "Exported {} tracks to CDJ USB ({target_label})",
                                        report.tracks
                                    ),
                                );
                            }
                            Err(e) => {
                                show_notice(&w, &mut s, format!("USB export failed: {e}"));
                            }
                        }
                        return;
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        keep.stop();
                        let mut s = state.borrow_mut();
                        s.exporting = false;
                        w.set_exporting(false);
                        w.set_export_progress(SharedString::new());
                        return;
                    }
                }
            }
        },
    );
}

/// Runs background BPM/Key/BeatGrid/Waveform analysis across unanalyzed tracks
/// (or the entire library when `force` is true), or cancels if already running.
fn toggle_analyze_library(
    window: slint::Weak<AppWindow>,
    state: Rc<RefCell<State>>,
    force: bool,
) {
    let Some(w) = window.upgrade() else {
        return;
    };
    {
        let mut s = state.borrow_mut();
        if let Some(cancel) = s.analyze_cancel.take() {
            cancel.store(true, Ordering::Release);
            w.set_analyzing(false);
            w.set_analyze_progress(SharedString::new());
            show_notice(&w, &mut s, "Analysis stopped");
            return;
        }
    }
    let work: Vec<Arc<Track>> = {
        let mut s = state.borrow_mut();
        if force {
            let all: Vec<Arc<Track>> = s
                .tracks
                .iter()
                .filter(|t| path_of(t).is_some_and(|p| !s.cloud.contains(p)))
                .cloned()
                .collect();
            if all.is_empty() {
                show_notice(&w, &mut s, "No local tracks to reanalyze");
                return;
            }
            all
        } else {
            let shown: Vec<Arc<Track>> = s
                .listing
                .shown
                .iter()
                .filter_map(|&i| s.tracks.get(i).cloned())
                .filter(|t| path_of(t).is_some_and(|p| !s.cloud.contains(p)))
                .collect();
            let unanalyzed: Vec<Arc<Track>> = shown
                .iter()
                .filter(|t| {
                    t.bpm <= 0.0
                        || t.key.is_empty()
                        || path_of(t).is_none_or(|p| opendj_engine::cache::load(p).is_none())
                })
                .cloned()
                .collect();
            if unanalyzed.is_empty() {
                show_notice(&w, &mut s, "All tracks in this folder are already analyzed");
                return;
            }
            unanalyzed
        }
    };

    let total = work.len();
    let cancel = Arc::new(AtomicBool::new(false));
    let accurate = settings::analysis_accurate();
    {
        let mut s = state.borrow_mut();
        s.analyze_cancel = Some(cancel.clone());
        let verb = if force { "Reanalyzing" } else { "Analyzing" };
        show_notice(&w, &mut s, format!("{verb} {total} tracks…"));
    }
    w.set_analyzing(true);
    let verb = if force { "Reanalyzing" } else { "Analyzing" };
    w.set_analyze_progress(format!("{verb} 0/{total}…").into());

    enum Msg {
        Progress {
            path: PathBuf,
            bpm: f64,
            key: String,
            done: usize,
            total: usize,
            title: String,
        },
        Finished {
            done: usize,
            total: usize,
            cancelled: bool,
        },
    }

    let (tx, rx) = std::sync::mpsc::channel();
    let queue = Arc::new(Mutex::new(VecDeque::from(work)));
    let done_count = Arc::new(AtomicUsize::new(0));
    let max_workers = if accurate { 2 } else { 4 };
    let workers = std::thread::available_parallelism()
        .map(|n| n.get().clamp(1, max_workers))
        .unwrap_or(2)
        .min(total);
    std::thread::spawn(move || {
        let mut handles = Vec::with_capacity(workers);
        for _ in 0..workers {
            let queue = queue.clone();
            let cancel = cancel.clone();
            let done_count = done_count.clone();
            let tx = tx.clone();
            handles.push(std::thread::spawn(move || {
                opendj_engine::background::lower_priority();
                loop {
                    if cancel.load(Ordering::Acquire) {
                        return;
                    }
                    let next = queue.lock().ok().and_then(|mut q| q.pop_front());
                    let Some(track) = next else {
                        return;
                    };
                    let path = path_of(&track).map(|p| p.to_path_buf());
                    let title = track.title.clone();
                    let result = opendj_engine::loader::analyse_file(&track, force);
                    let done = done_count.fetch_add(1, Ordering::AcqRel) + 1;
                    if let (Ok(analysed), Some(path)) = (result, path) {
                        let key = opendj_engine::key::Key::parse(&analysed.key)
                            .map(|k| k.camelot())
                            .unwrap_or_else(|| analysed.key.clone());
                        let _ = tx.send(Msg::Progress {
                            path,
                            bpm: analysed.bpm,
                            key,
                            done,
                            total,
                            title,
                        });
                    }
                }
            }));
        }
        for h in handles {
            let _ = h.join();
        }
        let done = done_count.load(Ordering::Acquire);
        let cancelled = cancel.load(Ordering::Acquire);
        let _ = tx.send(Msg::Finished {
            done,
            total,
            cancelled,
        });
    });

    let timer = Rc::new(slint::Timer::default());
    let keep = timer.clone();
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(120),
        move || {
            let Some(w) = window.upgrade() else {
                keep.stop();
                return;
            };
            let mut rows_dirty = false;
            let mut finished = None;
            loop {
                match rx.try_recv() {
                    Ok(Msg::Progress {
                        path,
                        bpm,
                        key,
                        done,
                        total,
                        title,
                    }) => {
                        let mut s = state.borrow_mut();
                        if let Some(entry) = s
                            .tracks
                            .iter_mut()
                            .find(|t| path_of(t) == Some(path.as_path()))
                        {
                            let mut updated = (**entry).clone();
                            if bpm > 0.0 {
                                updated.bpm = bpm;
                            }
                            if !key.is_empty() {
                                updated.key = key;
                            }
                            *entry = Arc::new(updated);
                            rows_dirty = true;
                        }
                        w.set_analyze_progress(format!("Analyzing {done}/{total} · {title}").into());
                    }
                    Ok(Msg::Finished {
                        done,
                        total,
                        cancelled,
                    }) => {
                        finished = Some((done, total, cancelled));
                        break;
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        finished = Some((0, total, true));
                        break;
                    }
                }
            }
            if rows_dirty {
                let mut guard = state.borrow_mut();
                let s = &mut *guard;
                w.set_rows(s.listing.rows(&s.tracks, &s.cloud, &s.on_decks));
                sync_playlists(&w, s);
            }
            if let Some((done, total, cancelled)) = finished {
                keep.stop();
                let mut s = state.borrow_mut();
                s.analyze_cancel = None;
                w.set_analyzing(false);
                w.set_analyze_progress(SharedString::new());
                if cancelled {
                    show_notice(&w, &mut s, format!("Analysis stopped ({done}/{total})"));
                } else {
                    show_notice(&w, &mut s, format!("Analyzed {done} tracks"));
                }
            }
        },
    );
}

/// Re-reads the iCloud tracks that have downloaded since the last look,
/// in place, so the list doesn't jump.
fn arrived(w: &AppWindow, s: &mut State) {
    if s.cloud.is_empty() {
        return;
    }
    let here: Vec<PathBuf> = s
        .cloud
        .iter()
        .filter(|p| folder::is_here(p))
        .cloned()
        .collect();
    if here.is_empty() {
        return;
    }
    for t in s.tracks.iter_mut() {
        if path_of(t).is_some_and(|p| here.iter().any(|h| h == p)) {
            let path = path_of(t).map(|p| p.to_path_buf()).unwrap_or_default();
            *t = Arc::new(opendj_engine::scan::read_track(t.id, &path));
        }
    }
    for p in &here {
        s.cloud.remove(p);
    }
    // In place: the rows keep their order, so the list doesn't jump.
    w.set_rows(s.listing.rows(&s.tracks, &s.cloud, &s.on_decks));
    if s.status.is_none() {
        w.set_status(cloud_status(s.cloud.len()));
    }
}

/// Starts the engine on a thread of its own with room to build it: the
/// engine is a few hundred KB, built by value, and an unoptimised build
/// overflows iPadOS's 1 MB main-thread stack (EXC_BAD_ACCESS in
/// `Engine::new`). The desktop's main thread has 8 MB.
fn start_engine(registry: Arc<ControlRegistry>, setup: AudioSetup) -> AudioEngine {
    std::thread::Builder::new()
        .name("engine-start".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(move || AudioEngine::start(registry, &setup))
        .expect("can't start a thread for the engine")
        .join()
        .unwrap_or_else(|e| std::panic::resume_unwind(e))
}

pub fn run() -> Result<(), slint::PlatformError> {
    session::start();
    models::install();
    // High-quality stems only when asked for (+ HQ on the Stems pads): on a
    // tablet they take minutes of GPU and memory the decks need.
    opendj_engine::separation::set_hq_auto(false);
    // Apply persisted analysis accuracy (Neural Beat This! on by default for
    // accuracy over speed) and BPM range.
    let accurate = settings::analysis_accurate();
    opendj_engine::beatthis::set_enabled(accurate);
    let bpm_range_idx = settings::bpm_range_index();
    let (bpm_lo, bpm_hi) = settings::BPM_RANGES[bpm_range_idx];
    opendj_engine::analysis::set_bpm_range(bpm_lo as f64, bpm_hi as f64);
    let mut channels = session::channels();
    let registry = ControlRegistry::new();
    let initial_setup = audio_setup(channels);
    let engine = Rc::new(start_engine(registry.clone(), initial_setup.clone()));
    apply_external_mixer_control(&registry, &initial_setup);
    // Sensible headphone cue defaults (80% volume, 50/50 Master/Cue blend)
    // so plugging in headphones or using On-The-Go Cue works immediately.
    if let Some(c) = registry.get("[Master]", "headGain") {
        c.set(0.8);
    }
    if let Some(c) = registry.get("[Master]", "headMix") {
        c.set(0.0);
    }
    // Default deck FX slots: Slot 1 = Echo (1), Slot 2 = Reverb (2), Slot 3 = Filter (3),
    // routed per deck with full unit mix so each slot's D/W knob and ON button work immediately.
    for d in 1..=DECKS {
        let unit = format!("[EffectRack1_EffectUnit{d}]");
        if let Some(c) = registry.get(&unit, &format!("group_[Channel{d}]_enable")) {
            c.set(1.0);
        }
        if let Some(c) = registry.get(&unit, "mix") {
            c.set(1.0);
        }
        for (slot, fx_num) in [(1, 1.0), (2, 2.0), (3, 3.0)] {
            let fx = format!("[EffectRack1_EffectUnit{d}_Effect{slot}]");
            if let Some(c) = registry.get(&fx, "loaded_effect") {
                c.set(fx_num);
            }
            // Start deck FX wet/dry halfway so tapping ON is heard immediately.
            if let Some(c) = registry.get(&fx, "meta") {
                c.set(0.5);
            }
        }
    }
    // Default CDJ Beat FX unit (EffectUnit5): Echo loaded, routed to Master,
    // level at 50% so switching to CDJ FX mode works out of the box.
    if let Some(c) = registry.get("[EffectRack1_EffectUnit5]", "group_[Master]_enable") {
        c.set(1.0);
    }
    if let Some(c) = registry.get("[EffectRack1_EffectUnit5]", "mix") {
        c.set(1.0);
    }
    if let Some(c) = registry.get("[EffectRack1_EffectUnit5_Effect1]", "loaded_effect") {
        c.set(1.0);
    }
    if let Some(c) = registry.get("[EffectRack1_EffectUnit5_Effect1]", "meta") {
        c.set(0.5);
    }
    #[cfg(target_os = "android")]
    {
        android::set_on_the_go(settings::on_the_go());
        android::register_external_output(engine.external_output());
    }

    // The browser's controls, before any controller mapping looks for them.
    let decks: [DeckControls; DECKS] = std::array::from_fn(|d| DeckControls::new(&registry, d));
    // Default ±16% tempo range (matches wider mobile transitions without
    // snapping BPM back when releasing SYNC, as in SideDeck).
    for d in &decks {
        d.rate_range_set.set(0.16);
    }
    let decks = Rc::new(decks);
    let browse = [
        (registry.free("[Library]", "MoveVertical"), 1.0),
        (registry.free("[Library]", "ScrollVertical"), 1.0),
        (registry.free("[Library]", "MoveDown"), 1.0),
        (registry.free("[Library]", "MoveUp"), -1.0),
        (registry.free("[Playlist]", "SelectTrackKnob"), 1.0),
        (registry.free("[Playlist]", "SelectNextTrack"), 1.0),
        (registry.free("[Playlist]", "SelectPrevTrack"), -1.0),
    ];
    // There is only a track list: LOAD buttons load rather than open a
    // folder (the Xone:K2 mapping asks which pane has focus; 3 is tracks).
    registry.free("[Library]", "focused_widget").set(3.0);

    // Enable Key Lock (Master Tempo) by default on all decks so tempo and Sync
    // adjustments preserve musical key unless toggled off in the Tempo menu.
    for d in 1..=DECKS {
        if let Some(kl) = registry.get(&format!("[Channel{d}]"), "keylock") {
            kl.set_bool(true);
        }
    }

    let controllers = match controllers_dir() {
        Some(dir) => Some(opendj_controllers::Controllers::start(
            registry.clone(),
            dir,
            Default::default(),
            Default::default(),
        )),
        None => {
            eprintln!("controller mappings not found; controllers are off");
            None
        }
    };

    let window = AppWindow::new()?;
    library::setup(&window);
    let controls_version = bind_controls(&window, registry.clone());
    let transport: [(ControlHandle, ControlHandle); DECKS] =
        std::array::from_fn(|d| (decks[d].play.clone(), decks[d].cue.clone()));
    bind_multitouch(&window, registry.clone(), transport, engine.loaded_tracks());
    show_effects(&window);
    let mut last_version = u64::MAX;
    window.set_can_pick_folder(folder::CAN_PICK);
    window.set_analysis_accurate(accurate);
    window.set_bpm_range(bpm_range_idx as i32);
    window.set_on_the_go(settings::on_the_go());
    {
        let window_weak = window.as_weak();
        window.on_set_on_the_go(move |on| {
            settings::set_on_the_go(on);
            #[cfg(target_os = "android")]
            android::set_on_the_go(on);
            if let Some(w) = window_weak.upgrade() {
                w.set_on_the_go(on);
            }
        });
    }
    {
        let window_weak = window.as_weak();
        window.on_set_analysis_accurate(move |on| {
            settings::set_analysis_accurate(on);
            opendj_engine::beatthis::set_enabled(on);
            if let Some(w) = window_weak.upgrade() {
                w.set_analysis_accurate(on);
            }
        });
    }
    {
        let window_weak = window.as_weak();
        window.on_set_bpm_range(move |idx| {
            let i = (idx.max(0) as usize).min(settings::BPM_RANGES.len() - 1);
            settings::set_bpm_range_index(i);
            let (lo, hi) = settings::BPM_RANGES[i];
            opendj_engine::analysis::set_bpm_range(lo as f64, hi as f64);
            if let Some(w) = window_weak.upgrade() {
                w.set_bpm_range(i as i32);
            }
        });
    }
    show_audio(&window, channels);
    {
        let (engine, registry, window_weak) = (engine.clone(), registry.clone(), window.as_weak());
        window.on_audio_pick(move |master, phones, buffer, external_mixer| {
            settings::set_audio(settings::Audio {
                master: master.max(0) as u16,
                phones: u16::try_from(phones).ok(),
                buffer: buffer.max(0) as usize,
                external_mixer,
            });
            let channels = session::channels();
            let setup = audio_setup(channels);
            apply_external_mixer_control(&registry, &setup);
            engine.set_outputs(&setup);
            if let Some(w) = window_weak.upgrade() {
                show_audio(&w, channels);
            }
        });
    }

    let state = Rc::new(RefCell::new(State {
        tracks: Vec::new(),
        listing: library::Listing::default(),
        on_decks: Vec::new(),
        overviews: Default::default(),
        waves: Default::default(),
        covers: Default::default(),
        stems: Default::default(),
        cue_models: std::array::from_fn(|_| Rc::new(VecModel::default())),
        cue_models_key: [(0, u64::MAX); DECKS],
        status: None,
        folder: music_folder(),
        cloud: HashSet::new(),
        phrases: Default::default(),
        queue: Queue::default(),
        cover_job: 0,
        analyze_cancel: None,
        played: settings::played_history(),
        playlists: settings::playlists(),
        open_playlist: -1,
        pending_export_playlist: None,
        exporting: false,
        last_recorded_deck: [0; DECKS],
        last_rec_active: false,
        last_rec_secs: u64::MAX,
        echo_half_beat_applied: false,
    }));
    {
        let mut s = state.borrow_mut();
        sync_playlists(&window, &mut s);
    }
    let cue_store = Rc::new(RefCell::new(cues::CueStore::open()));
    // The waveforms' look, as the desktop's Wave panel.
    let look = Rc::new(Cell::new(wave::Look::saved()));
    {
        let (style, palette) = look.get().picks();
        window.set_wave_style(style);
        window.set_wave_palette(palette);
        let (look, state, window_weak) = (look.clone(), state.clone(), window.as_weak());
        window.on_wave_look(move |style, palette| {
            let picked = wave::Look::from_picks(style, palette);
            look.set(picked);
            picked.save();
            // The overviews and detail waves are drawn again in it.
            let mut s = state.borrow_mut();
            s.overviews = Default::default();
            s.waves = Default::default();
            if let Some(w) = window_weak.upgrade() {
                let (style, palette) = picked.picks();
                w.set_wave_style(style);
                w.set_wave_palette(palette);
            }
        });
    }
    let mut cue_keeper = cues::CueKeeper::new(&registry, DECKS);

    let load_track = {
        let (engine, state, window, decks, cue_store) = (
            engine.clone(),
            state.clone(),
            window.as_weak(),
            decks.clone(),
            cue_store.clone(),
        );
        move |deck: usize, track: Arc<Track>| {
            let Some(w) = window.upgrade() else {
                return;
            };
            {
                let mut s = state.borrow_mut();
                if let Some(path) = path_of(&track).filter(|p| s.cloud.contains(*p)) {
                    folder::download(path);
                    show_notice(&w, &mut s, "That track is still downloading from iCloud");
                    return;
                }
            }
            let loaded_tracks = engine.loaded_tracks();
            let tracks = loaded_tracks.read().map(|t| t.clone()).unwrap_or_default();
            let deck_has_track = tracks.get(deck).and_then(|t| t.as_ref()).is_some();
            if decks[deck].play.get_bool() {
                if deck_has_track {
                    show_notice(
                        &w,
                        &mut state.borrow_mut(),
                        "That deck is playing: pause it first",
                    );
                    return;
                }
                // Empty deck with play latched on (e.g. accidental tap): clear
                // it so loading a track onto an empty deck never gets blocked.
                decks[deck].play.set_bool(false);
            }
            // Release sync and unpin leader before replacing `deck`'s track so
            // the other playing deck never warps to the newly loaded track's BPM.
            let other = 1 - deck;
            if decks[other].sync_enabled.get_bool() {
                if let (Some(other_t), Some(deck_t)) = (
                    tracks.get(other).and_then(|t| t.as_ref()),
                    tracks.get(deck).and_then(|t| t.as_ref()),
                ) {
                    if other_t.bpm > 0.0 && deck_t.bpm > 0.0 {
                        let ratio = (decks[deck].bpm.get() / other_t.bpm - 1.0).abs();
                        if ratio > decks[other].rate_range.get() && ratio <= 1.0 {
                            decks[other].rate_range_set.set((ratio + 0.02).min(1.0));
                        }
                    }
                }
                decks[other].sync_enabled.set_bool(false);
            }
            decks[deck].sync_enabled.set_bool(false);
            decks[deck].sync_leader.set(0.0);
            decks[other].sync_leader.set(0.0);
            let c = w.global::<Controls>();
            c.set_tick(c.get_tick().wrapping_add(1));
            // With the hot cues saved for it.
            let track = with_cues(&track, &cue_store.borrow());
            if !engine.load_track(deck, track) {
                show_notice(
                    &w,
                    &mut state.borrow_mut(),
                    "That deck is playing: pause it first",
                );
            }
        }
    };

    let load = {
        let (state, window, load_track) = (state.clone(), window.as_weak(), load_track.clone());
        move |deck: usize| {
            let Some(w) = window.upgrade() else {
                return;
            };
            let track = state.borrow().picked(w.get_selected()).cloned();
            if let Some(track) = track {
                load_track(deck, track);
            }
        }
    };

    {
        let (decks, loaded) = (decks.clone(), engine.loaded_tracks());
        window.on_play(move |d| {
            let d = d as usize;
            let c = &decks[d].play;
            if c.get_bool() {
                c.set(0.0);
            } else {
                // Only start playback if a track is actually loaded on this deck.
                let has_track = loaded
                    .read()
                    .ok()
                    .and_then(|t| t.get(d).cloned().flatten())
                    .is_some();
                if has_track {
                    c.set(1.0);
                }
            }
        });
    }
    {
        let decks = decks.clone();
        window.on_cue(move |d, down| decks[d as usize].cue.set_bool(down));
    }
    {
        // SideDeck-style 2-deck sync: tapping SYNC on deck `d` clears sync on
        // the other deck and pins the other deck as leader so `d` immediately
        // matches its BPM (and beat phase when playing) even if the leader is
        // paused. Tapping SYNC again releases sync and keeps the tempo.
        let (decks, loaded, state, window_weak) = (
            decks.clone(),
            engine.loaded_tracks(),
            state.clone(),
            window.as_weak(),
        );
        window.on_sync(move |d| {
            let d = d as usize;
            if d >= DECKS {
                return;
            }
            let other = 1 - d;
            if decks[d].sync_enabled.get_bool() {
                // Keep the exact synced tempo on release even across wide BPM gaps.
                let tracks = loaded.read().map(|t| t.clone()).unwrap_or_default();
                if let (Some(mine), Some(theirs)) = (
                    tracks.get(d).and_then(|t| t.as_ref()),
                    tracks.get(other).and_then(|t| t.as_ref()),
                ) {
                    if mine.bpm > 0.0 && theirs.bpm > 0.0 {
                        let target_bpm = decks[other].bpm.get();
                        let ratio = (target_bpm / mine.bpm - 1.0).abs();
                        if ratio > decks[d].rate_range.get() && ratio <= 1.0 {
                            decks[d].rate_range_set.set((ratio + 0.02).min(1.0));
                        }
                    }
                }
                decks[d].sync_enabled.set_bool(false);
                decks[other].sync_leader.set(0.0);
                decks[d].sync_leader.set(0.0);
                if let Some(w) = window_weak.upgrade() {
                    let c = w.global::<Controls>();
                    c.set_tick(c.get_tick().wrapping_add(1));
                }
                return;
            }
            let tracks = loaded.read().map(|t| t.clone()).unwrap_or_default();
            let mine = tracks.get(d).and_then(|t| t.as_ref());
            let theirs = tracks.get(other).and_then(|t| t.as_ref());
            let (Some(mine), Some(theirs)) = (mine, theirs) else {
                if let Some(w) = window_weak.upgrade() {
                    show_notice(&w, &mut state.borrow_mut(), "Load tracks on both decks to sync");
                }
                return;
            };
            if mine.bpm <= 0.0 || theirs.bpm <= 0.0 {
                if let Some(w) = window_weak.upgrade() {
                    show_notice(&w, &mut state.borrow_mut(), "Waiting for BPM analysis…");
                }
                return;
            }
            decks[other].sync_enabled.set_bool(false);
            decks[d].sync_leader.set(0.0);
            decks[other].sync_leader.set(2.0);
            decks[d].sync_enabled.set_bool(true);
            if let Some(w) = window_weak.upgrade() {
                let c = w.global::<Controls>();
                c.set_tick(c.get_tick().wrapping_add(1));
            }
        });
    }
    {
        let decks = decks.clone();
        window.on_seek(move |d, at| decks[d as usize].position.set(at.clamp(0.0, 1.0) as f64));
    }
    {
        let (state, window_weak) = (state.clone(), window.as_weak());
        window.on_select_folder(move |row| {
            let Some(w) = window_weak.upgrade() else {
                return;
            };
            let mut s = state.borrow_mut();
            let s = &mut *s;
            s.listing.open(row.max(0) as usize, &s.folder, &s.tracks);
            w.set_selected(0);
            show_library(&w, s);
        });
    }
    // The folders have no folders to fold.
    window.on_toggle_folder(|_| {});
    {
        // A double tap loads the track on a deck that isn't playing, A first.
        let (load, decks) = (load.clone(), decks.clone());
        window.on_activate(move |_| {
            if let Some(d) = (0..DECKS).find(|&d| !decks[d].play.get_bool()) {
                load(d);
            }
        });
    }
    {
        let load = load.clone();
        window.on_load(move |d| load(d as usize));
    }
    {
        let (state, load_track) = (state.clone(), load_track.clone());
        window.on_load_history(move |row, d| {
            let track = state.borrow().picked_history(row).cloned();
            if let Some(track) = track {
                load_track(d as usize, track);
            }
        });
    }
    {
        let (window_weak, state) = (window.as_weak(), state.clone());
        window.on_clear_history(move || {
            let mut guard = state.borrow_mut();
            guard.played.clear();
            guard.last_recorded_deck = [0; DECKS];
            settings::set_played_history(&[]);
            if let Some(w) = window_weak.upgrade() {
                sync_playlists(&w, &mut guard);
                show_notice(&w, &mut guard, "Play history cleared");
            }
        });
    }
    {
        let (window_weak, state) = (window.as_weak(), state.clone());
        window.on_analyze_track(move |row| {
            let track = state.borrow().picked(row).cloned();
            if let Some(track) = track {
                analyze_single_track(window_weak.clone(), state.clone(), track);
            }
        });
    }
    {
        let (window_weak, state) = (window.as_weak(), state.clone());
        window.on_analyze_playlist_track(move |row| {
            let track = {
                let s = state.borrow();
                playlist_track_at(&s, s.open_playlist, row).cloned()
            };
            if let Some(track) = track {
                analyze_single_track(window_weak.clone(), state.clone(), track);
            }
        });
    }
    {
        let (window_weak, state) = (window.as_weak(), state.clone());
        window.on_open_playlist_at(move |idx| {
            let Some(w) = window_weak.upgrade() else {
                return;
            };
            let mut s = state.borrow_mut();
            s.open_playlist = idx;
            w.set_open_playlist(idx);
            w.set_playlist_selected(if idx >= 0 { 0 } else { -1 });
            if idx < 0 {
                w.set_playlist_rows(ModelRc::new(VecModel::default()));
            } else {
                sync_playlists(&w, &mut s);
            }
        });
    }
    {
        let (window_weak, state) = (window.as_weak(), state.clone());
        window.on_create_playlist(move |raw| {
            let name = raw.trim();
            let name = if name.is_empty() {
                format!("Playlist {}", state.borrow().playlists.len() + 1)
            } else {
                name.to_string()
            };
            let mut s = state.borrow_mut();
            s.playlists.push(settings::UserPlaylist {
                name: name.clone(),
                tracks: Vec::new(),
            });
            settings::set_playlists(&s.playlists);
            if let Some(w) = window_weak.upgrade() {
                sync_playlists(&w, &mut s);
                show_notice(&w, &mut s, format!("Created \"{name}\""));
            }
        });
    }
    {
        let (window_weak, state) = (window.as_weak(), state.clone());
        window.on_rename_playlist(move |idx, raw| {
            let name = raw.trim();
            if name.is_empty() || idx <= 0 {
                return;
            }
            let mut s = state.borrow_mut();
            if let Some(pl) = s.playlists.get_mut((idx - 1) as usize) {
                pl.name = name.to_string();
                settings::set_playlists(&s.playlists);
                if let Some(w) = window_weak.upgrade() {
                    sync_playlists(&w, &mut s);
                    show_notice(&w, &mut s, format!("Renamed to \"{name}\""));
                }
            }
        });
    }
    {
        let (window_weak, state) = (window.as_weak(), state.clone());
        window.on_duplicate_playlist(move |idx| {
            if idx <= 0 {
                return;
            }
            let mut s = state.borrow_mut();
            if let Some(pl) = s.playlists.get((idx - 1) as usize).cloned() {
                let copy_name = format!("{} (Copy)", pl.name);
                s.playlists.push(settings::UserPlaylist {
                    name: copy_name.clone(),
                    tracks: pl.tracks,
                });
                settings::set_playlists(&s.playlists);
                if let Some(w) = window_weak.upgrade() {
                    sync_playlists(&w, &mut s);
                    show_notice(&w, &mut s, format!("Duplicated as \"{copy_name}\""));
                }
            }
        });
    }
    {
        let (window_weak, state) = (window.as_weak(), state.clone());
        window.on_delete_playlist(move |idx| {
            if idx <= 0 {
                return;
            }
            let mut s = state.borrow_mut();
            let pos = (idx - 1) as usize;
            if pos < s.playlists.len() {
                let removed = s.playlists.remove(pos);
                if s.open_playlist == idx {
                    s.open_playlist = -1;
                } else if s.open_playlist > idx {
                    s.open_playlist -= 1;
                }
                settings::set_playlists(&s.playlists);
                if let Some(w) = window_weak.upgrade() {
                    w.set_open_playlist(s.open_playlist);
                    sync_playlists(&w, &mut s);
                    show_notice(&w, &mut s, format!("Deleted \"{}\"", removed.name));
                }
            }
        });
    }
    {
        let (window_weak, state) = (window.as_weak(), state.clone());
        window.on_add_to_playlist(move |row, pl_idx| {
            let mut s = state.borrow_mut();
            let Some(path) = s.picked(row).and_then(|t| path_of(t)).map(PathBuf::from) else {
                return;
            };
            let target_pos = if pl_idx < 0 {
                s.playlists.len().checked_sub(1)
            } else if pl_idx > 0 {
                Some((pl_idx - 1) as usize)
            } else {
                None
            };
            let Some(pos) = target_pos else {
                return;
            };
            if let Some(pl) = s.playlists.get_mut(pos) {
                let pl_name = pl.name.clone();
                if !pl.tracks.iter().any(|p| p == &path) {
                    pl.tracks.push(path);
                    settings::set_playlists(&s.playlists);
                    if let Some(w) = window_weak.upgrade() {
                        sync_playlists(&w, &mut s);
                        show_notice(&w, &mut s, format!("Added to \"{pl_name}\""));
                    }
                } else if let Some(w) = window_weak.upgrade() {
                    show_notice(&w, &mut s, format!("Already in \"{pl_name}\""));
                }
            }
        });
    }
    {
        let (window_weak, state) = (window.as_weak(), state.clone());
        window.on_remove_from_playlist(move |pl_idx, item_row| {
            if pl_idx <= 0 || item_row < 0 {
                return;
            }
            let mut s = state.borrow_mut();
            if let Some(pl) = s.playlists.get_mut((pl_idx - 1) as usize) {
                let i = item_row as usize;
                if i < pl.tracks.len() {
                    pl.tracks.remove(i);
                    settings::set_playlists(&s.playlists);
                    if let Some(w) = window_weak.upgrade() {
                        sync_playlists(&w, &mut s);
                        show_notice(&w, &mut s, "Removed from playlist");
                    }
                }
            }
        });
    }
    {
        let (window_weak, state) = (window.as_weak(), state.clone());
        window.on_move_playlist_track(move |pl_idx, item_row, delta| {
            if pl_idx <= 0 || item_row < 0 {
                return;
            }
            let mut s = state.borrow_mut();
            if let Some(pl) = s.playlists.get_mut((pl_idx - 1) as usize) {
                let from = item_row as usize;
                let to = (item_row + delta).clamp(0, pl.tracks.len().saturating_sub(1) as i32) as usize;
                if from < pl.tracks.len() && from != to {
                    let item = pl.tracks.remove(from);
                    pl.tracks.insert(to, item);
                    settings::set_playlists(&s.playlists);
                    if let Some(w) = window_weak.upgrade() {
                        sync_playlists(&w, &mut s);
                    }
                }
            }
        });
    }
    {
        let (state, load_track) = (state.clone(), load_track.clone());
        window.on_load_playlist_track(move |row, d| {
            let track = {
                let s = state.borrow();
                playlist_track_at(&s, s.open_playlist, row).cloned()
            };
            if let Some(track) = track {
                load_track(d as usize, track);
            }
        });
    }
    {
        let (window_weak, state) = (window.as_weak(), state.clone());
        window.on_save_history_as_playlist(move |raw| {
            let mut s = state.borrow_mut();
            if s.played.is_empty() {
                if let Some(w) = window_weak.upgrade() {
                    show_notice(&w, &mut s, "No recently played tracks to save");
                }
                return;
            }
            let name = raw.trim();
            let name = if name.is_empty() {
                format!("Set {}", s.playlists.len() + 1)
            } else {
                name.to_string()
            };
            let tracks = s.played.clone();
            s.playlists.push(settings::UserPlaylist {
                name: name.clone(),
                tracks,
            });
            settings::set_playlists(&s.playlists);
            if let Some(w) = window_weak.upgrade() {
                sync_playlists(&w, &mut s);
                show_notice(&w, &mut s, format!("Saved \"{name}\""));
            }
        });
    }
    {
        let (window_weak, state) = (window.as_weak(), state.clone());
        window.on_queue_playlist_automix(move |pl_idx| {
            let mut s = state.borrow_mut();
            let paths: Vec<PathBuf> = if pl_idx == 0 {
                s.played.clone()
            } else if pl_idx > 0 {
                s.playlists
                    .get((pl_idx - 1) as usize)
                    .map(|p| p.tracks.clone())
                    .unwrap_or_default()
            } else {
                Vec::new()
            };
            let mut added = 0usize;
            for p in &paths {
                if let Some(track) = s.tracks.iter().find(|t| path_of(t) == Some(p.as_path())).cloned() {
                    s.queue.add(&track);
                    added += 1;
                }
            }
            if let Some(w) = window_weak.upgrade() {
                show_notice(&w, &mut s, format!("Added {added} tracks to Automix queue"));
            }
        });
    }
    {
        let (window_weak, state, cue_store) =
            (window.as_weak(), state.clone(), cue_store.clone());
        window.on_export_playlist(move |pl_idx| {
            if pl_idx < 0 {
                return;
            }
            let idx = pl_idx as usize;
            #[cfg(target_os = "android")]
            {
                let mut s = state.borrow_mut();
                if s.exporting {
                    if let Some(w) = window_weak.upgrade() {
                        show_notice(&w, &mut s, "Export already in progress");
                    }
                    return;
                }
                s.pending_export_playlist = Some(idx);
                if let Some(w) = window_weak.upgrade() {
                    show_notice(&w, &mut s, "Select your USB stick in the folder picker…");
                }
                android::open_export_picker();
            }
            #[cfg(not(target_os = "android"))]
            {
                run_cdj_export(
                    window_weak.clone(),
                    state.clone(),
                    cue_store.clone(),
                    idx,
                    "openDJ".into(),
                );
            }
        });
    }
    {
        let (window_weak, state) = (window.as_weak(), state.clone());
        window.on_rescan(move || scan(window_weak.clone(), state.clone()));
    }
    {
        let (window_weak, state, engine) = (window.as_weak(), state.clone(), engine.clone());
        window.on_toggle_recording(move || {
            let rec = engine.recorder();
            let mut s = state.borrow_mut();
            if rec.is_recording() {
                let file = rec.file();
                rec.stop();
                s.last_rec_active = false;
                s.last_rec_secs = u64::MAX;
                if let Some(w) = window_weak.upgrade() {
                    w.set_recording(false);
                    w.set_recording_duration(SharedString::new());
                    let msg = file
                        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
                        .map(|n| format!("Saved {n}"))
                        .unwrap_or_else(|| "Recording saved".into());
                    show_notice(&w, &mut s, msg);
                }
            } else {
                // Prefer openDJ/Recordings inside the user's Music folder if writable,
                // otherwise fall back to the app's private data directory.
                let preferred = music_folder().join("Recordings");
                let dir = if std::fs::create_dir_all(&preferred).is_ok()
                    && std::fs::File::create(preferred.join(".write-test"))
                        .map(|_| {
                            let _ = std::fs::remove_file(preferred.join(".write-test"));
                        })
                        .is_ok()
                {
                    preferred
                } else {
                    opendj_engine::paths::config_base()
                        .unwrap_or_else(std::env::temp_dir)
                        .join("Recordings")
                };
                let mut cfg = rec.settings();
                cfg.dir = dir;
                rec.configure(cfg);
                match rec.start() {
                    Ok(_) => {
                        s.last_rec_active = true;
                        s.last_rec_secs = 0;
                        if let Some(w) = window_weak.upgrade() {
                            w.set_recording(true);
                            w.set_recording_duration("00:00".into());
                            show_notice(&w, &mut s, "Recording started");
                        }
                    }
                    Err(e) => {
                        if let Some(w) = window_weak.upgrade() {
                            show_notice(&w, &mut s, format!("Recording failed: {e}"));
                        }
                    }
                }
            }
        });
    }
    window.on_pick_folder(folder::pick);
    {
        let (window_weak, state) = (window.as_weak(), state.clone());
        window.on_analyze_library(move || {
            toggle_analyze_library(window_weak.clone(), state.clone(), false);
        });
    }
    {
        let (window_weak, state) = (window.as_weak(), state.clone());
        window.on_reanalyze_library(move || {
            toggle_analyze_library(window_weak.clone(), state.clone(), true);
        });
    }
    {
        let (window_weak, state) = (window.as_weak(), state.clone());
        window.on_sort_library(move |col| {
            let Some(w) = window_weak.upgrade() else {
                return;
            };
            let mut guard = state.borrow_mut();
            let s = &mut *guard;
            let (by, desc) = s.listing.set_sort(col, &s.tracks);
            w.set_library_sort(by);
            w.set_library_sort_desc(desc);
            w.set_rows(s.listing.rows(&s.tracks, &s.cloud, &s.on_decks));
            if !s.listing.shown.is_empty() {
                w.set_selected(0);
                w.invoke_show_row(0);
            }
        });
    }
    {
        let (window_weak, state) = (window.as_weak(), state.clone());
        window.on_search_library(move |query| {
            let Some(w) = window_weak.upgrade() else {
                return;
            };
            let mut guard = state.borrow_mut();
            let s = &mut *guard;
            s.listing.set_query(&query, &s.folder, &s.tracks);
            w.set_rows(s.listing.rows(&s.tracks, &s.cloud, &s.on_decks));
            w.set_duration(s.listing.duration(&s.tracks));
            let n = s.listing.shown.len() as i32;
            w.set_selected(if n == 0 { -1 } else { 0 });
            if n > 0 {
                w.invoke_show_row(0);
            }
        });
    }
    {
        let (decks, loaded, window_weak) =
            (decks.clone(), engine.loaded_tracks(), window.as_weak());
        window.on_set_deck_bpm(move |d, target| {
            let d = d as usize;
            if d >= DECKS || !target.is_finite() || target < 20.0 || target > 300.0 {
                return;
            }
            let base_bpm = loaded
                .read()
                .ok()
                .and_then(|t| t.get(d).cloned().flatten())
                .map(|t| t.bpm)
                .unwrap_or(0.0);
            if base_bpm <= 0.0 {
                return;
            }
            // Setting BPM manually releases sync on this deck so the engine's
            // sync follower never overwrites the user's chosen BPM.
            if decks[d].sync_enabled.get_bool() {
                decks[d].sync_enabled.set_bool(false);
                decks[d].sync_leader.set(0.0);
                decks[1 - d].sync_leader.set(0.0);
            }
            let ratio = target as f64 / base_bpm - 1.0;
            let mut range = decks[d].rate_range.get().max(0.01);
            if ratio.abs() > range {
                range = (ratio.abs() + 0.02).min(1.0);
                decks[d].rate_range_set.set(range);
            }
            let dir = if decks[d].rate_dir.get() < 0.0 {
                -1.0
            } else {
                1.0
            };
            decks[d].rate.set((ratio / range * dir).clamp(-1.0, 1.0));
            if let Some(w) = window_weak.upgrade() {
                let c = w.global::<Controls>();
                c.set_tick(c.get_tick().wrapping_add(1));
            }
        });
    }

    // Automix: the desktop's, on the tablet's list.
    let automix = Rc::new(RefCell::new(automix::AutoMix::new(&registry)));
    {
        let a = automix.clone();
        window.on_automix_toggle(move || a.borrow_mut().toggle());
        let a = automix.clone();
        window.on_automix_mix_now(move || a.borrow_mut().mix_now());
        let a = automix.clone();
        window.on_automix_skip(move || a.borrow_mut().skip());
        let a = automix.clone();
        window.on_automix_set_length(move |i| a.borrow_mut().set_length(i.max(0) as usize));
        let a = automix.clone();
        window.on_automix_set_style(move |i| a.borrow_mut().set_style(i.max(0) as usize));
        let a = automix.clone();
        window.on_automix_set_repeat(move |on| a.borrow_mut().set_repeat(on));
    }
    {
        let (state, window_weak) = (state.clone(), window.as_weak());
        window.on_queue_add(move |row| {
            let mut s = state.borrow_mut();
            let s = &mut *s;
            let Some(track) = s.picked(row).cloned() else {
                return;
            };
            let track = &track;
            if let Some(path) = path_of(track).filter(|p| s.cloud.contains(*p)) {
                folder::download(path);
                if let Some(w) = window_weak.upgrade() {
                    w.set_status("That track is still downloading from iCloud".into());
                }
                return;
            }
            s.queue.add(track);
        });
    }
    {
        let state = state.clone();
        window.on_queue_remove(move |first, last| {
            state
                .borrow_mut()
                .queue
                .remove_rows(first.max(0) as usize, last.max(0) as usize)
        });
    }
    {
        let (engine, loaded) = (engine.clone(), engine.loaded_tracks());
        window.on_make_hq(move |d| {
            let track = loaded
                .read()
                .ok()
                .and_then(|t| t.get(d as usize).cloned().flatten());
            if let Some(track) = track {
                engine.prepare_hq_stems(&track);
            }
        });
    }
    scan(window.as_weak(), state.clone());

    let decks_model = Rc::new(VecModel::from(vec![DeckView::default(); DECKS]));
    window.set_decks(ModelRc::from(decks_model.clone()));

    // Every frame: the controller's browsing, the decks, the waveforms.
    let frame = slint::Timer::default();
    {
        let window_weak = window.as_weak();
        let decks_model = decks_model.clone();
        let visual = engine.visual_positions();
        let loaded = engine.loaded_tracks();
        let mut frames = 0u32;
        let mut last_frame = Instant::now();
        let mut shown_queue = u64::MAX;
        let mut last_deck_loaded = [0usize; DECKS];
        let mut last_deck_ms = [i64::MIN; DECKS];
        let mut last_deck_playing = [false; DECKS];
        let mut last_deck_cue = [false; DECKS];
        let mut last_deck_cue_ver = [u64::MAX; DECKS];
        let mut last_deck_ver = u64::MAX;
        let mut last_phone_stage = -1i32;
        frame.start(
            slint::TimerMode::Repeated,
            Duration::from_millis(16),
            move || {
                let Some(w) = window_weak.upgrade() else {
                    return;
                };
                frames = frames.wrapping_add(1);
                let now = Instant::now();
                let dt = now.duration_since(last_frame).as_secs_f64();
                last_frame = now;
                // Automix carries on in the background too.
                {
                    let tracks = loaded.read().map(|t| t.clone()).unwrap_or_default();
                    let mut s = state.borrow_mut();
                    let mut host = AutomixHost {
                        queue: &mut s.queue,
                        engine: &engine,
                        cues: &cue_store.borrow(),
                    };
                    automix.borrow_mut().tick(&mut host, &tracks, dt.min(0.1));
                }
                // A call or Siri stopped the outputs and has ended.
                if frames.is_multiple_of(30) && session::take_resumed() {
                    let setup = audio_setup(channels);
                    apply_external_mixer_control(&registry, &setup);
                    engine.set_outputs(&setup);
                }
                #[cfg(target_os = "android")]
                if let Some((active, label)) = android::take_external_sync() {
                    let now_channels = session::channels();
                    channels = now_channels;
                    let setup = audio_setup(channels);
                    apply_external_mixer_control(&registry, &setup);
                    engine.set_outputs(&setup);
                    engine.set_external_output(active, Some(label));
                    show_audio(&w, channels);
                }
                #[cfg(target_os = "android")]
                if android::take_rescan_requested() {
                    scan(window_weak.clone(), state.clone());
                }
                // Apply default 1/2-beat Echo on Deck A & B Slot 1 once the engine
                // finishes loading the initial effect (which defaults to 1/4 beat).
                {
                    let mut s = state.borrow_mut();
                    if !s.echo_half_beat_applied {
                        let ready = (1..=DECKS).all(|d| {
                            registry
                                .get(&format!("[EffectRack1_EffectUnit{d}_Effect1]"), "beats")
                                .is_some_and(|c| c.get() > 0.0)
                        });
                        if ready {
                            for d in 1..=DECKS {
                                if let Some(c) = registry.get(
                                    &format!("[EffectRack1_EffectUnit{d}_Effect1]"),
                                    "beats",
                                ) {
                                    c.set(0.5);
                                }
                            }
                            s.echo_half_beat_applied = true;
                        }
                    }
                }
                // Update live mix recording status & duration when active.
                {
                    let rec = engine.recorder();
                    let active = rec.is_recording();
                    let secs = if active { rec.elapsed().max(0.0) as u64 } else { 0 };
                    let mut s = state.borrow_mut();
                    if active != s.last_rec_active || (active && secs != s.last_rec_secs) {
                        s.last_rec_active = active;
                        s.last_rec_secs = if active { secs } else { u64::MAX };
                        w.set_recording(active);
                        if active {
                            let h = secs / 3600;
                            let m = (secs % 3600) / 60;
                            let sec = secs % 60;
                            let text = if h > 0 {
                                format!("{h}:{m:02}:{sec:02}")
                            } else {
                                format!("{m:02}:{sec:02}")
                            };
                            w.set_recording_duration(text.into());
                        } else {
                            w.set_recording_duration(SharedString::new());
                        }
                    }
                }
                #[cfg(target_os = "android")]
                if let Some(label) = android::take_export_target() {
                    let pending = state.borrow_mut().pending_export_playlist.take();
                    if let Some(idx) = pending {
                        run_cdj_export(
                            window_weak.clone(),
                            state.clone(),
                            cue_store.clone(),
                            idx,
                            label,
                        );
                    }
                }
                // Hot cues set or cleared, from the screen or a controller.
                {
                    let tracks = loaded.read().map(|t| t.clone()).unwrap_or_default();
                    let mut store = cue_store.borrow_mut();
                    for (d, t) in tracks.iter().enumerate().take(DECKS) {
                        cue_keeper.keep(&mut store, d, t.as_deref().and_then(path_of));
                    }
                }
                // In the background (the music playing on), only follow
                // the audio route: iPadOS stops an app that draws there.
                if !session::on_screen() {
                    if frames.is_multiple_of(30) {
                        let now_channels = session::channels();
                        if now_channels != channels {
                            channels = now_channels;
                            engine.set_outputs(&audio_setup(channels));
                        }
                    }
                    return;
                }

                // The desktop parts redraw when a control they read changes.
                // On phone, only include real-time VU meters while the Mix
                // stage is actually on screen so Wave / Pads / FX / Library
                // never spin Slint's binding graph 60x/sec from meter ticks.
                let include_meters = !w.get_phone_mode()
                    || (!w.get_phone_library_open() && w.get_phone_stage() == 1);
                let (ui_version, state_version) = controls_version(include_meters);
                if ui_version != last_version {
                    last_version = ui_version;
                    let controls = w.global::<Controls>();
                    controls.set_tick(controls.get_tick().wrapping_add(1));
                }

                // A folder just picked: list its tracks.
                if let Some(picked) = folder::take_picked() {
                    state.borrow_mut().folder = picked;
                    scan(window_weak.clone(), state.clone());
                }
                // Every few seconds: the iCloud tracks that have arrived.
                if frames.is_multiple_of(240) {
                    arrived(&w, &mut state.borrow_mut());
                }

                // The browse knob and the LOAD buttons.
                let steps: f64 = browse.iter().map(|(c, sign)| take(c) * sign).sum();
                if steps != 0.0 {
                    let s = state.borrow();
                    let in_open_playlist = w.get_phone_mode()
                        && w.get_phone_library_open()
                        && w.get_phone_library_tab() == 1
                        && s.open_playlist >= 0;
                    if in_open_playlist {
                        let len = if s.open_playlist == 0 {
                            s.played.len()
                        } else {
                            s.playlists
                                .get((s.open_playlist - 1) as usize)
                                .map_or(0, |p| p.tracks.len())
                        };
                        if len > 0 {
                            let last = len as i64 - 1;
                            let at = w.get_playlist_selected().max(0) as i64 + steps.round() as i64;
                            let at = at.clamp(0, last) as i32;
                            w.set_playlist_selected(at);
                            w.invoke_show_row(at);
                        }
                    } else if !s.listing.shown.is_empty() {
                        if w.get_phone_mode() && !w.get_phone_library_open() {
                            w.set_phone_library_open(true);
                        }
                        let last = s.listing.shown.len() as i64 - 1;
                        let at = w.get_selected().max(0) as i64 + steps.round() as i64;
                        let at = at.clamp(0, last) as i32;
                        w.set_selected(at);
                        w.invoke_show_row(at);
                    }
                }
                for (d, c) in decks.iter().enumerate() {
                    if take(&c.load) != 0.0 {
                        let in_open_playlist = w.get_phone_mode()
                            && w.get_phone_library_open()
                            && w.get_phone_library_tab() == 1
                            && state.borrow().open_playlist >= 0;
                        if in_open_playlist {
                            let track = {
                                let s = state.borrow();
                                playlist_track_at(&s, s.open_playlist, w.get_playlist_selected())
                                    .cloned()
                            };
                            if let Some(track) = track {
                                load_track(d, track);
                            }
                        } else {
                            load(d);
                        }
                        if w.get_phone_mode() && w.get_phone_library_open() {
                            w.set_phone_library_open(false);
                        }
                    }
                }

                // About twice a second: alerts, the controllers, and the
                // audio route (a controller's sound card plugged in or out).
                if frames.is_multiple_of(15) {
                    let mut s = state.borrow_mut();
                    if let Some(alert) = engine.take_alerts().pop() {
                        show_notice(&w, &mut s, alert);
                    } else if s
                        .status
                        .as_ref()
                        .is_some_and(|(_, at)| now.duration_since(*at) > ALERT_TIME)
                    {
                        s.status = None;
                        w.set_status(SharedString::new());
                    }
                }
                if frames.is_multiple_of(30) {
                    let names: Vec<String> = controllers
                        .as_ref()
                        .map(|c| c.connected().into_iter().map(|c| c.port).collect())
                        .unwrap_or_default();
                    w.set_controllers(names.join(", ").into());
                    let now_channels = session::channels();
                    if now_channels != channels {
                        channels = now_channels;
                        let setup = audio_setup(channels);
                        apply_external_mixer_control(&registry, &setup);
                        engine.set_outputs(&setup);
                    }
                    show_audio(&w, channels);
                    session::keep_awake();
                }

                // The decks, drawn at the window's real pixel size.
                let scale = w.window().scale_factor().max(0.5);
                let size = w.window().size();
                let logical_w = size.width as f32 / scale;
                let logical_h = size.height as f32 / scale;
                if logical_w > 100.0 && logical_h > 100.0 {
                    let want_phone = logical_w.min(logical_h) < 600.0;
                    let want_portrait = logical_h > logical_w;
                    if w.get_phone_mode() != want_phone {
                        w.set_phone_mode(want_phone);
                    }
                    if w.get_portrait() != want_portrait {
                        w.set_portrait(want_portrait);
                    }
                }
                let phone_mode = w.get_phone_mode();
                let portrait = w.get_portrait();
                let phone_stage = w.get_phone_stage();
                let phone_lib = w.get_phone_library_open();
                let stage_key = if phone_lib { 99 } else { phone_stage };
                let stage_changed = stage_key != last_phone_stage;
                last_phone_stage = stage_key;
                let wave_visible = !phone_mode || (!phone_lib && phone_stage == 0);
                // Cap mobile waveform texture size: 1.5x density is razor sharp
                // on phones while cutting CPU raster + GPU upload by ~8x.
                let wave_scale = if phone_mode { scale.min(1.5) } else { scale };
                let width = if phone_mode {
                    (logical_w * wave_scale).round().clamp(256.0, 960.0) as u32
                } else {
                    size.width.clamp(256, 2800)
                };
                let wave_dp = if phone_mode {
                    if portrait { 128.0 } else { 96.0 }
                } else {
                    84.0
                };
                let wave_height = (wave_dp * wave_scale).round().clamp(48.0, 260.0) as u32;
                let overview_height = (30.0 * wave_scale).round().clamp(20.0, 96.0) as u32;
                let tracks = loaded.read().map(|t| t.clone()).unwrap_or_default();
                let controls_changed = state_version != last_deck_ver;
                last_deck_ver = state_version;
                let periodic = frames.is_multiple_of(30);
                for (d, c) in decks.iter().enumerate() {
                    let Some(track) = &tracks[d] else {
                        if last_deck_loaded[d] != 0 {
                            last_deck_loaded[d] = 0;
                            last_deck_ms[d] = i64::MIN;
                            decks_model.set_row_data(d, DeckView::default());
                        }
                        continue;
                    };
                    let id = Arc::as_ptr(track) as usize;
                    let (seconds, _) = visual.position(d, now);
                    let ms = (seconds * 1000.0).round() as i64;
                    let playing = c.play.get_bool();
                    if playing {
                        let mut guard = state.borrow_mut();
                        if guard.last_recorded_deck[d] != id {
                            guard.last_recorded_deck[d] = id;
                            if let Some(p) = path_of(track).map(|p| p.to_path_buf()) {
                                guard.played.retain(|existing| existing != &p);
                                guard.played.insert(0, p);
                                guard.played.truncate(150);
                                settings::set_played_history(&guard.played);
                                let s = &mut *guard;
                                sync_playlists(&w, s);
                            }
                        }
                    }
                    let cue_lit = c.cue_lit.get_bool();
                    let cue_ver = c.cue_version();
                    let finest = track.waveform.levels.first().map_or(0, Vec::len);
                    let overview_stale = {
                        let s = state.borrow();
                        s.overviews[d].0 != id || s.overviews[d].1 != finest
                    };
                    let wave_stale = wave_visible && {
                        let s = state.borrow();
                        let (wid, wms, ww, wh, wlen, _) = &s.waves[d];
                        *wid != id
                            || (*wms - ms).abs() >= 12
                            || *ww != width
                            || *wh != wave_height
                            || *wlen != finest
                    };
                    let time_due = if phone_lib {
                        false
                    } else if wave_visible {
                        playing || (ms - last_deck_ms[d]).abs() >= 16
                    } else {
                        // On Mix, Pads, and FX tabs only the compact header
                        // clock & overview playhead move with time; 15 Hz is
                        // smooth while keeping Pads/FX touch response instant.
                        (ms - last_deck_ms[d]).abs() >= 66
                    };
                    let needs_update = id != last_deck_loaded[d]
                        || time_due
                        || cue_lit != last_deck_cue[d]
                        || cue_ver != last_deck_cue_ver[d]
                        || playing != last_deck_playing[d]
                        || controls_changed
                        || overview_stale
                        || wave_stale
                        || stage_changed
                        || periodic;
                    if !needs_update {
                        continue;
                    }
                    last_deck_loaded[d] = id;
                    last_deck_ms[d] = ms;
                    last_deck_playing[d] = playing;
                    last_deck_cue[d] = cue_lit;
                    last_deck_cue_ver[d] = cue_ver;

                    let mut guard = state.borrow_mut();
                    let s = &mut *guard;
                    let (drawn_id, drawn_len, image) = &mut s.overviews[d];
                    if *drawn_id != id || *drawn_len != finest {
                        let half = (width / 2).max(1);
                        *image = Image::from_rgba8(wave::overview(
                            track,
                            look.get(),
                            half,
                            overview_height,
                        ));
                        (*drawn_id, *drawn_len) = (id, finest);
                    }
                    let overview = image.clone();
                    let (cover_id, cover) = &mut s.covers[d];
                    if *cover_id != id {
                        *cover = track.cover.as_ref().map(|c| {
                            let mut px = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(
                                c.width, c.height,
                            );
                            px.make_mut_bytes().copy_from_slice(&c.rgba);
                            Image::from_rgba8(px)
                        });
                        *cover_id = id;
                    }
                    // The phrases, found again as the waveform fills in.
                    let (phrased_id, phrased_len, phrases) = &mut s.phrases[d];
                    if *phrased_id != id || (*phrased_len != finest && frames.is_multiple_of(60)) {
                        *phrases = beat_counter::track_phrases(track);
                        (*phrased_id, *phrased_len) = (id, finest);
                    }
                    let (wid, wms, ww, wh, wlen, wimg) = &mut s.waves[d];
                    if wave_visible
                        && (*wid != id
                            || (*wms - ms).abs() >= 12
                            || *ww != width
                            || *wh != wave_height
                            || *wlen != finest)
                    {
                        *wimg = Image::from_rgba8(wave::detail(
                            track,
                            look.get(),
                            seconds,
                            SPAN,
                            width,
                            wave_height,
                        ));
                        (*wid, *wms, *ww, *wh, *wlen) = (id, ms, width, wave_height, finest);
                    }
                    let wave_img = wimg.clone();
                    let (stem_id, stem_cached) = &mut s.stems[d];
                    if *stem_id != id || periodic {
                        *stem_cached = stem_info(track);
                        *stem_id = id;
                    }
                    let info = stem_cached.clone();
                    let count = beat_count(track, seconds, playing, phrases);
                    let bpm = c.bpm.get();
                    let cover_img = cover.clone();
                    let loop_start = c.loop_start.get();
                    let loop_end = c.loop_end.get();
                    let loop_active = c.looping.get_bool() && loop_end > loop_start;
                    let (loop_start_ov, loop_end_ov, loop_start_wave, loop_end_wave) =
                        if loop_active {
                            let dur = track.duration.max(1e-6);
                            (
                                (loop_start / dur).clamp(0.0, 1.0) as f32,
                                (loop_end / dur).clamp(0.0, 1.0) as f32,
                                (0.5 + (loop_start - seconds) / SPAN) as f32,
                                (0.5 + (loop_end - seconds) / SPAN) as f32,
                            )
                        } else {
                            (0.0, 0.0, 0.0, 0.0)
                        };
                    if s.cue_models_key[d] != (id, cue_ver) {
                        s.cue_models[d].set_vec(c.cue_marks(track));
                        s.cue_models_key[d] = (id, cue_ver);
                    }
                    let cues = ModelRc::from(s.cue_models[d].clone());
                    drop(guard);
                    decks_model.set_row_data(
                        d,
                        DeckView {
                            loaded: true,
                            title: track.title.clone().into(),
                            artist: track.artist.clone().into(),
                            bpm: if bpm > 0.0 {
                                format!("{bpm:.1}").into()
                            } else {
                                SharedString::new()
                            },
                            key: track.key.clone().into(),
                            elapsed: clock(seconds).into(),
                            remaining: format!("-{}", clock(track.duration - seconds)).into(),
                            playing,
                            tempo: c.tempo_text().into(),
                            loop_size: c.loop_text(track).into(),
                            loop_active,
                            loop_start_ov,
                            loop_end_ov,
                            loop_start_wave,
                            loop_end_wave,
                            cues,
                            count,
                            cue_lit,
                            has_cover: cover_img.is_some(),
                            cover: cover_img.unwrap_or_default(),
                            initials: initials(track).into(),
                            overview,
                            playhead: if track.duration > 0.0 {
                                (seconds / track.duration).clamp(0.0, 1.0) as f32
                            } else {
                                0.0
                            },
                            seconds: seconds as f32,
                            info,
                            wave: wave_img,
                        },
                    );
                }
                automix.borrow().show(&w, &tracks);
                // The list marks the tracks on the decks and updates newly
                // analysed BPM / Key back into the library rows.
                {
                    let on: Vec<Option<PathBuf>> = tracks
                        .iter()
                        .take(DECKS)
                        .map(|t| t.as_deref().and_then(path_of).map(|p| p.to_path_buf()))
                        .collect();
                    let mut s = state.borrow_mut();
                    let mut rows_dirty = s.on_decks != on;
                    if rows_dirty {
                        s.on_decks = on;
                    }
                    if frames.is_multiple_of(30) {
                        for loaded_track in tracks.iter().take(DECKS).flatten() {
                            let Some(lp) = path_of(loaded_track) else {
                                continue;
                            };
                            if let Some(entry) = s
                                .tracks
                                .iter_mut()
                                .find(|t| path_of(t) == Some(lp))
                            {
                                let new_bpm = loaded_track.bpm > 0.0
                                    && (entry.bpm - loaded_track.bpm).abs() > 0.05;
                                let new_key = !loaded_track.key.is_empty()
                                    && entry.key != loaded_track.key;
                                if new_bpm || new_key {
                                    let mut updated = (**entry).clone();
                                    if new_bpm {
                                        updated.bpm = loaded_track.bpm;
                                    }
                                    if new_key {
                                        updated.key = loaded_track.key.clone();
                                    }
                                    *entry = Arc::new(updated);
                                    rows_dirty = true;
                                }
                            }
                        }
                    }
                    if rows_dirty {
                        let s = &mut *s;
                        w.set_rows(s.listing.rows(&s.tracks, &s.cloud, &s.on_decks));
                        sync_playlists(&w, s);
                    }
                }
                {
                    let s = state.borrow();
                    if s.queue.version != shown_queue {
                        shown_queue = s.queue.version;
                        let (rows, total) = library::side_rows(&s.queue.tracks);
                        w.set_automix_list(rows);
                        w.set_automix_total(total);
                    }
                }
            },
        );
    }

    window.run()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn clock_reads_minutes_and_seconds() {
        assert_eq!(clock(0.0), "0:00");
        assert_eq!(clock(61.4), "1:01");
        assert_eq!(clock(-3.0), "0:00");
    }

    #[test]
    fn music_folder_follows_the_environment() {
        // Only checks the override; the defaults depend on the machine.
        let dir = Path::new("/tmp/opendj-tablet-music");
        std::env::set_var("OPENDJ_MUSIC", dir);
        assert_eq!(music_folder(), dir);
        std::env::remove_var("OPENDJ_MUSIC");
    }

    #[test]
    fn initials_come_from_the_artist() {
        let mut t = opendj_engine::scan::read_track(0, Path::new("x.mp3"));
        t.artist = "coastline FM".into();
        assert_eq!(initials(&t), "CF");
        t.artist = String::new();
        t.title = "Midnight Circuit (Dub)".into();
        assert_eq!(initials(&t), "MC");
    }

    #[test]
    fn headphones_only_with_four_channels() {
        assert_eq!(audio_setup(2).routes.len(), 1);
        let four = audio_setup(4);
        assert_eq!(four.routes.len(), 2);
        assert_eq!(
            (four.routes[1].role, four.routes[1].pair),
            (Role::Headphones, 1)
        );
    }

    #[test]
    fn only_the_supported_controllers() {
        let files: Vec<_> = controller_files().collect();
        assert!(files.contains(&"Pioneer-DDJ-FLX4.opendj-mapping"));
        assert!(files.contains(&"Allen and Heath Xone K2 - 2 Decks.opendj-mapping"));
        assert!(files.contains(&"Teenage-Engineering-EP-136.midi.xml"));
        let res = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../res/controllers");
        for f in files {
            assert!(res.join(f).is_file(), "{f} is in res/controllers");
        }
        let mappings = opendj_controllers::list_mappings(&res);
        assert!(
            opendj_controllers::match_mapping("EP-136", &mappings)
                .is_some_and(|p| p.ends_with("Teenage-Engineering-EP-136.midi.xml")),
            "EP-136 should match Teenage-Engineering-EP-136.midi.xml"
        );
        assert!(
            opendj_controllers::match_mapping("Teenage Engineering EP-136 – Port (#0)", &mappings)
                .is_some_and(|p| p.ends_with("Teenage-Engineering-EP-136.midi.xml")),
            "Android EP-136 port name should match Teenage-Engineering-EP-136.midi.xml"
        );
    }

    /// The Xone:K2's mapping (format 2) finds its device file where the
    /// app copies the files, as the iPad build bundles them.
    #[test]
    fn the_k2_mapping_finds_its_device_file() {
        let res = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../res/controllers");
        let dir = std::env::temp_dir().join(format!("tablet-controllers-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for f in controller_files() {
            std::fs::create_dir_all(dir.join(f).parent().unwrap()).unwrap();
            std::fs::copy(res.join(f), dir.join(f)).unwrap();
        }
        let k2 = dir.join("Allen and Heath Xone K2 - 2 Decks.opendj-mapping");
        let read = opendj_controllers::format::OpenDjMapping::read(&k2);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(read.is_ok(), "{:?}", read.err());
    }
}
