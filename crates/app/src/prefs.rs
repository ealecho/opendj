//! The settings window: builds the rows of each page from what is set now,
//! applies changes to the engine's controls at once and keeps them in
//! settings.json. Saved choices are applied again at start.
//!
//! Each section's rows and its own buttons live in `prefs/<section>.rs`, so
//! a new setting in one section touches only that file. The rest of a
//! section, still here, moves out as it's next changed.

mod analysis_cache;
mod audio;
mod backups;
mod broadcasting;
mod controllers;
mod events;
mod instruments;
mod karaoke;
mod keyboard;
mod library;
mod pages;
mod plugins;
mod privacy;
mod sources;
mod storage;
mod tags;
mod vinyl;

pub(crate) use analysis_cache::apply_analysis_cache_settings;
use broadcasting::{
    air_ceiling_item, lastfm_items, loudness_target_item, scrobble_items, station_field,
};
use plugins::{plugin_formats, plugin_groups, PluginView};

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;

use crate::audio_plugins::{AudioPlugins, Found};
use crate::backup;
use crate::broadcast::{self, Broadcast};
use crate::list_picker::{Picker, Ticked};
use crate::osc;
use opendj_control::ControlRegistry;
use opendj_controllers::routing::{self, DeckChoice};
use opendj_controllers::{is_system_port, own, Controllers, MappingChoice, Port};
use opendj_engine::inputs::{DEFAULT_DUCK_STRENGTH, DUCK_AUTO};
use opendj_engine::{
    analysis, beatthis, cache, channel_names, deck_group, deck_outputs_split, engine,
    input_devices, key, meter, separation, AudioSetup, InputRole, InputRoute, RecordFormat,
    Recorder, BUFFER_SIZES, DEFAULT_AUTO_GAIN_TARGET, NUM_DECKS, SAMPLE_RATES, XFADER_CUT_IN,
};
use opendj_engine::{DeviceScan, GridMode};
use opendj_library::query;
use opendj_plugins::source::DOWNLOAD_FOLDER;
use opendj_plugins::{CueRule, GridRule, ImportPart, LibraryImport, Plugin, SettingKind};
use serde_json::json;
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::tour::Part;
use crate::{
    beat_counter_mode, settings, short_port_name, shortcuts, AppWindow, AudioSettings, BeatCounter,
    ControllerEditor, ImportWizard, InputRow, InputSettings, KeyNotation, PluginErrors, PrefItem,
    Preferences, StoragePart, StorageUi, Tour,
};

// The parts Settings' pages are made of. A page shows one or more of
// them on each of its tabs (see `page_tabs`).
const AUDIO: i32 = 0;
const MIXER: i32 = 1;
const DECKS: i32 = 2;
/// Light or dark, waveforms and track colors.
const LAYOUTS: i32 = 3;
/// The Appearance part's tabs, after Theme (THEME_TAB), which comes first
/// on the page.
const APPEARANCE_TABS: [&str; 5] = ["Waveform", "Phrases", "Decks", "Library", "Karaoke"];
/// The Appearance part's Theme tab: Light or Dark, the accent color and
/// the interface scale.
const THEME_TAB: usize = 5;
/// The Appearance part's Skins tab, after Theme: the skin in use, the
/// DJ's skins and Get more skins.
const SKINS_TAB: usize = 6;
/// Settings › Appearance › Skins as a page tab, for opening it from elsewhere.
pub const SKINS_PAGE_TAB: i32 = 1;
const CONTROLLERS: i32 = 4;
const KEYBOARD: i32 = 5;
const LIBRARY: i32 = 6;
/// The library part's Import tab.
const IMPORT_TAB: usize = 3;
/// The library part's Health tab: online lookup and clean-up.
const HEALTH_TAB: usize = 4;
/// The library part's Storage tab: the storage bar and backups.
const STORAGE_TAB: usize = 5;
const ANALYSIS: i32 = 7;
/// Where music comes from: the rail's sources, their sign-ins, download
/// folders and the cache they share.
const SOURCES: i32 = 8;
/// Scrobbling, shown with the sources.
const PLAYER: i32 = 9;
/// CLAP, VST3 and AU plugins.
const AUDIO_PLUGINS: i32 = 10;
/// The plugins part's tabs.
const PLUGIN_TABS: [&str; 3] = ["Effects", "Instruments", "Setup"];
/// The Folders tab's place in PLUGIN_TABS.
const FOLDERS_TAB: usize = 2;
const BROADCAST: i32 = 11;
/// The update check and usage stats.
const PRIVACY: i32 = 12;
/// Settings › Instruments & plugins › Hardware synths: hardware synths and
/// other MIDI instruments.
const INSTRUMENTS: i32 = 13;
/// The media keys, shown on Controllers › Keyboard.
const MEDIA_KEYS: i32 = 14;
/// Timecode vinyl (DVS), on Settings › Audio › Vinyl.
const VINYL: i32 = 15;
/// How many parts there are.
const PARTS: i32 = 16;

// Settings' pages, in the order of the sidebar (PAGE_NAMES).
/// Settings › Audio, for opening it from elsewhere.
pub const AUDIO_PAGE: i32 = 0;
const DECKS_PAGE: i32 = 1;
const MIXER_PAGE: i32 = 2;
/// Settings › Appearance, for opening it from elsewhere (Theme is its
/// first tab).
pub const APPEARANCE_PAGE: i32 = 3;
/// Settings › Library, for opening it from elsewhere.
pub const LIBRARY_PAGE: i32 = 4;
/// Settings › Sources, for opening it from elsewhere.
pub const SOURCES_PAGE: i32 = 5;
const CONTROLLERS_PAGE: i32 = 6;
/// Settings › Instruments & plugins, for opening it from elsewhere.
pub const PLUGINS_PAGE: i32 = 7;
/// Settings › Instruments & plugins, whose Hardware tab sets up hardware
/// synths.
pub const INSTRUMENTS_PAGE: i32 = PLUGINS_PAGE;
/// The plugin instruments' tab on that page; the effects' is next.
pub const PLUGIN_INSTRUMENTS_TAB: i32 = 1;
/// Help & Privacy: about openDJ, reporting a bug, the logs, the update
/// check and usage stats; last in the sidebar.
const GENERAL_PAGE: i32 = 8;
/// The sidebar's names, by page number.
const PAGE_NAMES: [&str; 9] = [
    "Audio",
    "Decks",
    "Mixer",
    "Appearance",
    "Library",
    "Sources",
    "Controllers",
    "Instruments & plugins",
    "Help & Privacy",
];
/// The group heading above a page in the sidebar ("" for none; " " for a
/// gap with no name).
const PAGE_GROUPS: [&str; 9] = ["Play", "", "", "", "Music", "", "Gear", "", " "];
/// Library › General: the library's folders and its stages.
pub const STAGES_TAB: usize = 0;
/// Audio › Broadcast.
const BROADCAST_TAB: usize = 3;
/// Audio › Vinyl, after Broadcast (neither is in openDJ Lite).
pub const VINYL_TAB: usize = 4;

/// Whether this build has part `p`: openDJ Lite has no Sources, scrobbling,
/// Broadcast or timecode vinyl, and Plugins only when built with `lite-au`.
fn part_offered(p: i32) -> bool {
    if p == AUDIO_PLUGINS {
        return crate::edition::PLUGINS;
    }
    !crate::edition::LITE || !matches!(p, SOURCES | PLAYER | BROADCAST | VINYL)
}

/// A page's tabs, each with the parts it shows and the part's own tab. A
/// page without tabs has one, unnamed. Parts this build doesn't have are
/// left out, and so are tabs left empty.
fn page_tabs(page: i32) -> Vec<(&'static str, Vec<(i32, usize)>)> {
    let tabs: Vec<(&str, Vec<(i32, usize)>)> = match page {
        GENERAL_PAGE => vec![("", vec![(PRIVACY, 0)])],
        DECKS_PAGE => vec![
            ("Playing", vec![(DECKS, 0)]),
            ("Tempo and key", vec![(DECKS, 1)]),
            ("Smart Cues", vec![(DECKS, 3)]),
        ],
        MIXER_PAGE => vec![("", vec![(MIXER, 0)])],
        // The decks' header joins the decks' looks.
        APPEARANCE_PAGE => [
            ("Theme", vec![(LAYOUTS, THEME_TAB)]),
            ("Skins", vec![(LAYOUTS, SKINS_TAB)]),
        ]
        .into_iter()
        .chain(APPEARANCE_TABS.iter().enumerate().map(|(t, &name)| {
            let mut parts = vec![(LAYOUTS, t)];
            if t == 2 {
                parts.push((DECKS, 2));
            }
            (name, parts)
        }))
        .collect(),
        LIBRARY_PAGE => vec![
            ("General", vec![(LIBRARY, 0), (LIBRARY, 1)]),
            ("Analysis", vec![(ANALYSIS, 0)]),
            ("Tags", vec![(LIBRARY, 2)]),
            ("Import", vec![(LIBRARY, IMPORT_TAB)]),
            ("Health", vec![(LIBRARY, HEALTH_TAB)]),
            ("Storage", vec![(LIBRARY, STORAGE_TAB)]),
        ],
        SOURCES_PAGE => vec![("", vec![(SOURCES, 0), (PLAYER, 0)])],
        AUDIO_PAGE => vec![
            ("Devices", vec![(AUDIO, 0)]),
            ("Recording", vec![(AUDIO, 1)]),
            ("Room EQ", vec![(AUDIO, 2)]),
            ("Broadcast", vec![(BROADCAST, 0), (BROADCAST, 1)]),
            ("Vinyl", vec![(VINYL, 0)]),
        ],
        CONTROLLERS_PAGE => vec![
            ("Controllers", vec![(CONTROLLERS, 0)]),
            ("Keyboard", vec![(KEYBOARD, 0), (MEDIA_KEYS, 0)]),
            ("MIDI clock", vec![(CONTROLLERS, 1)]),
            ("OSC", vec![(CONTROLLERS, 2)]),
        ],
        // Setup (formats, folders, scan), plugin instruments, plugin
        // effects, then hardware synths.
        PLUGINS_PAGE => vec![
            (PLUGIN_TABS[FOLDERS_TAB], vec![(AUDIO_PLUGINS, FOLDERS_TAB)]),
            (PLUGIN_TABS[1], vec![(AUDIO_PLUGINS, 1)]),
            (PLUGIN_TABS[0], vec![(AUDIO_PLUGINS, 0)]),
            ("Hardware", vec![(INSTRUMENTS, 0)]),
        ],
        _ => Vec::new(),
    };
    tabs.into_iter()
        .map(|(name, parts)| {
            let parts: Vec<_> = parts
                .into_iter()
                .filter(|&(p, _)| part_offered(p))
                .collect();
            (name, parts)
        })
        .filter(|(_, parts)| !parts.is_empty())
        .collect()
}

/// The page a part is shown on (its first, for a search's page name).
fn page_of(part: i32) -> i32 {
    (0..PAGE_NAMES.len() as i32)
        .find(|&p| {
            page_tabs(p)
                .iter()
                .any(|(_, parts)| parts.iter().any(|&(q, _)| q == part))
        })
        .unwrap_or(GENERAL_PAGE)
}

/// The page list as shown: a page this build doesn't have keeps its place,
/// so page numbers stay the same, with no name (the list skips it).
fn page_names() -> Vec<&'static str> {
    (0..PAGE_NAMES.len() as i32)
        .map(|p| {
            if page_tabs(p).is_empty() {
                ""
            } else {
                PAGE_NAMES[p as usize]
            }
        })
        .collect()
}

/// Bitrates offered for a broadcast, in kb/s.
const BITRATES: [u32; 7] = [64, 96, 128, 160, 192, 256, 320];

const SWITCH: i32 = 0;
const MENU: i32 = 1;
const BUTTON: i32 = 2;
const PATH: i32 = 3;
const OUTPUTS: i32 = 4;
const NOTE: i32 = 6;
const HEADING: i32 = 7;
const SEGMENTED: i32 = 8;
const TEXT: i32 = 9;
/// A controller: its name, a green light and Connected (or what stops
/// it) and Configure (`value` its label), pressing id + "#configure".
const CONTROLLER: i32 = 10;
const SHORTCUT: i32 = 11;
/// A tick box, indented by `chosen`; `value` "some" shows a folder partly
/// ticked, and `action` its open or closed arrow, pressing id + "#fold".
const TICK: i32 = 12;
/// The inputs table (see [`Prefs::inputs_item`]).
const INPUTS_TABLE: i32 = 13;
/// Filter chips (`choices`, on by bit in `chosen`) and a search box
/// (`value`, its hint in `detail`), above a long list.
const FILTER_BAR: i32 = 16;
/// A source on Settings › Sources: its name, a status dot (`chosen` 0
/// grey, 1 green, 2 orange), what it's doing, and its In rail switch
/// (`on`). `action` is its fold arrow, empty when there's nothing to open.
const SOURCE_ROW: i32 = 17;
/// A + at the end of a row, pressing its id.
const ADD_ROW: i32 = 14;
/// A menu of `choices` to pick from and × (id + "#remove").
const PICK_ROW: i32 = 15;
/// A tag group on Settings › Library › Tags: its name in `title`, how
/// much it's used in `detail`, a text field to rename it (`value`; typing
/// sends id), Several/One per track (`chosen`; picks send id) and ×
/// (pressing id + "#remove").
const TAG_GROUP: i32 = 18;
/// One tag of an open group: a color menu (`choices`, `chosen`), its name
/// renamed on Return (`value`; typed sends id) and × (id + "#remove").
const TAG_ROW: i32 = 19;
/// A list of folders as rows, with "+ Add folder" under it (see `folder_list`).
const FOLDER_LIST: i32 = 21;
/// The storage bar with its Manage menu (see StorageUi in preferences.slint).
const STORAGE: i32 = 23;
/// The Room EQ editor (see room_eq.slint).
const ROOM_EQ: i32 = 24;
/// The accent color's swatches and picker (see accent.slint); picks go
/// straight to appearance.rs through AccentUi.
const ACCENT: i32 = 25;
/// The skins for each appearance and the Skins folder (skins.slint).
const SKINS: i32 = 26;
/// A row that opens a page of its own (an app's What comes in on
/// Settings › Library › Import): `title`, `detail` under it and a chevron;
/// pressing the row sends id.
const NAV_ROW: i32 = 28;
/// The Manage menu's clean-ups, in its order.
const STORAGE_ACTIONS: [&str; 5] = [
    "Clear analysis cache…",
    "Clear high quality stems…",
    "Clear played tracks…",
    "Clear analyses of files gone…",
    "Show cache folder",
];
/// A folder list's title icon in `chosen`: the sidebar's stage icons (its node
/// kinds), or 0 for a folder.
const STAGE_ICON_INBOX: i32 = 10;
const STAGE_ICON_PREP: i32 = 11;
const STAGE_ICON_READY: i32 = 19;

/// Tempo fader ranges, as fractions of normal speed.
pub(crate) const RATE_RANGES: [f64; 8] = [0.04, 0.06, 0.08, 0.10, 0.16, 0.24, 0.50, 1.00];
const DEFAULT_RATE_RANGE: f64 = 0.08;
/// Analysis tempo ranges, plus our default.
const BPM_RANGES: [(f64, f64); 6] = [
    (60.0, 120.0),
    (60.0, 180.0),
    (70.0, 180.0),
    (88.0, 175.0),
    (98.0, 195.0),
    (118.0, 235.0),
];
/// Mixxx's cue_mode values for the two CUE behaviours offered: Mixxx's own
/// (preview while held) and Numark's (set and return only).
const CUE_MODES: [f64; 2] = [0.0, 3.0];
/// `hotcue_mode` values for paused hot cues: Hold to preview, Tap to play.
const HOTCUE_MODES: [f64; 2] = [1.0, 0.0];
/// Auto gain targets offered, in LUFS.
/// The recording formats offered, as (format, bits).
const RECORD_FORMATS: [(RecordFormat, u16, &str); 4] = [
    (RecordFormat::Wav, 24, "WAV · 24-bit"),
    (RecordFormat::Wav, 16, "WAV · 16-bit"),
    (RecordFormat::Flac, 24, "FLAC · 24-bit"),
    (RecordFormat::Flac, 16, "FLAC · 16-bit"),
];

/// Scratch crossfader cut-ins on offer, as shares of the travel.
const XFADER_CUT_INS: [f64; 4] = [0.005, 0.01, 0.02, 0.05];

/// The Scratch crossfader curve's cut-in, from the settings.
fn xfader_cut_in() -> f64 {
    settings::number("xfader_cut_in", XFADER_CUT_IN)
}

const AUTO_GAIN_TARGETS: [f64; 7] = [-8.0, -10.0, -12.0, -14.0, -16.0, -18.0, -23.0];

/// Loudness meter targets offered, in LUFS, with what each is for.
const LOUDNESS_TARGETS: [(f64, &str); 4] = [
    (-16.0, "Internet radio · −16 LUFS"),
    (-18.0, "Podcast or talk · −18 LUFS"),
    (-14.0, "Livestream · −14 LUFS"),
    (-23.0, "Broadcast, EBU R128 · −23 LUFS"),
];

/// The master limiter's ceilings offered while recording or on air, in dBTP.
const AIR_CEILINGS: [(f64, &str); 2] = [(-1.0, "−1 dBTP"), (-2.0, "−2 dBTP · for low bitrates")];

/// How far ducking turns the music down, in dB, as offered.
const DUCK_DB: [f64; 4] = [6.0, 12.0, 18.0, 24.0];

/// `[Master],duckStrength` for ducking by `db`.
fn duck_strength(db: f64) -> f64 {
    1.0 - 10f64.powf(-db / 20.0)
}

/// Applies the saved choices to the engine's controls, at start.
pub fn apply_saved(registry: &ControlRegistry) {
    let set = |group: &str, key: &str, value: f64| {
        if let Some(c) = registry.get(group, key) {
            c.set(value);
        }
    };
    for d in 0..NUM_DECKS {
        let g = deck_group(d);
        set(&g, "cue_mode", settings::number("cue_mode", CUE_MODES[0]));
        set(
            &g,
            "hotcue_mode",
            settings::number("hotcue_mode", HOTCUE_MODES[1]),
        );
        set(
            &g,
            "rateRange",
            settings::number("rate_range", DEFAULT_RATE_RANGE),
        );
        set(&g, "rate_dir", rate_dir());
        set(&g, "quantize", f(settings::flag("quantize", true)));
        set(&g, "vinyl_mode", f(settings::flag("vinyl_mode", true)));
        if settings::flag("keylock_default", true) {
            set(&g, "keylock", 1.0);
        }
    }
    set(
        "[Controls]",
        "AllowTrackLoadToPlayingDeck",
        f(!settings::flag("protect_playing", true)),
    );
    set(
        "[Mixer Profile]",
        "xFaderShape",
        settings::number("xfader_shape", 0.0),
    );
    set("[Mixer Profile]", "xFaderCutIn", xfader_cut_in());
    set(
        "[Mixer Profile]",
        "xFaderReverse",
        f(settings::flag("xfader_reverse", false)),
    );
    set(
        "[Mixer]",
        "crossfader_enabled",
        f(settings::flag("xfader_enabled", true)),
    );
    set(
        "[Master]",
        "headSplit",
        f(settings::flag("head_split", false)),
    );
    set("[Master]", "deck_tap", settings::number("deck_tap", 1.0));
    set("[VinylControl]", "gain", vinyl::boost_saved());
    // An Auxiliary input taken away since falls back to the mix.
    let source = settings::number("record_source", 0.0) as u8;
    let source = if record_sources(&settings::audio_setup(), &settings::mixer_names())
        .iter()
        .any(|(v, _)| *v == source)
    {
        source
    } else {
        0
    };
    set("[Master]", "record_source", source as f64);
    set(
        "[Master]",
        "external_mixer",
        f(settings::flag("external_mixer", false)),
    );
    set(
        "[Master]",
        "talkover_ducking",
        settings::number("talkover_ducking", DUCK_AUTO),
    );
    set(
        "[Master]",
        "duckStrength",
        settings::number("duck_strength", DEFAULT_DUCK_STRENGTH),
    );
    set(
        "[ReplayGain]",
        "ReplayGainEnabled",
        f(settings::flag("auto_gain", true)),
    );
    set(
        "[ReplayGain]",
        "target_lufs",
        settings::number("auto_gain_target", DEFAULT_AUTO_GAIN_TARGET),
    );
    set(
        "[Master]",
        "loudness_target",
        settings::number("loudness_target", meter::DEFAULT_LOUDNESS_TARGET),
    );
    set(
        "[Master]",
        "air_ceiling",
        settings::number("air_ceiling", engine::DEFAULT_AIR_CEILING_DB),
    );
    let (lo, hi) = bpm_range();
    analysis::set_bpm_range(lo, hi);
    key::set_detector(key_detector());
    beatthis::set_enabled(settings::flag("neural_beats", true));
    apply_analysis_cache_settings();
    opendj_engine::gridfit::set_default_mode(grid_mode());
    separation::set_on_load(settings::flag("stems_on_load", true));
    separation::set_hq_auto(settings::flag("hq_stems_auto", true));
    apply_stems_cache_limit();
    key::set_mixing(key_mixing());
    key::set_notation(settings::key_notation());
    set("[Controls]", "key_match_on_load", key_match_range() as f64);
    for (id, _, _) in AUTO_RESETS {
        set("[Controls]", id, f(settings::flag(id, true)));
    }
    set(
        "[Controls]",
        "pfl_on_load",
        f(settings::flag("pfl_on_load", true)),
    );
    for id in ["bpm_match_on_load", "sync_on_play"] {
        set("[Controls]", id, f(settings::flag(id, false)));
    }
    // The levels as the DJ left them; the first time, the engine's own
    // starting levels stand (master 50%, phones 25%, cue only).
    for (key, id) in LEVEL_KEYS {
        if let Some(value) = settings::load()[id].as_f64() {
            set("[Master]", key, value);
        }
    }
}

/// The `[Master]` levels kept between runs, with their settings keys.
const LEVEL_KEYS: [(&str, &str); 4] = [
    ("gain", "master_level"),
    ("headGain", "phones_level"),
    ("headMix", "cue_mix"),
    ("booth_gain", "booth_level"),
];

/// The `[Master]` levels as set now.
fn levels(registry: &ControlRegistry) -> Vec<Option<f64>> {
    LEVEL_KEYS
        .iter()
        .map(|(key, _)| registry.get("[Master]", key).map(|c| c.get()))
        .collect()
}

/// Keeps the master, phones, cue mix and booth levels in settings.json
/// whenever they change, so the next start puts them back. Checked every
/// couple of seconds rather than at quit, which a crash or a forced quit
/// would skip. Keep the timer alive for as long as the app runs.
pub fn remember_levels(registry: Arc<ControlRegistry>) -> slint::Timer {
    let saved = RefCell::new(levels(&registry));
    let timer = slint::Timer::default();
    timer.start(
        slint::TimerMode::Repeated,
        std::time::Duration::from_secs(2),
        move || {
            let now = levels(&registry);
            if now == *saved.borrow() {
                return;
            }
            for ((_, id), value) in LEVEL_KEYS.iter().zip(&now) {
                if let Some(value) = value {
                    settings::set(id, json!(value));
                }
            }
            *saved.borrow_mut() = now;
        },
    );
    timer
}

/// What loading a track puts back to normal on its deck, as settings and
/// `[Controls]` keys of the same name, with their titles and help.
const AUTO_RESETS: [(&str, &str, &str); 4] = [
    (
        "auto_reset_fx",
        "Effects",
        "The deck's effects switch off. Their beats and dry/wet stay as you set them.",
    ),
    (
        "auto_reset_eq",
        "EQ and filter",
        "EQ, kills, filter and sculpt go back to the middle.",
    ),
    (
        "auto_reset_gain",
        "Gain",
        "The gain knob goes back to 0 dB; auto gain still levels each track.",
    ),
    (
        "auto_reset_tempo",
        "Tempo",
        "The tempo fader goes back to 0%. A synced deck still takes the tempo it follows.",
    ),
];

fn key_mixing() -> key::Mixing {
    key::Mixing::from_id(settings::number("key_mixing", 0.0) as u8)
}

/// How far tracks are shifted to match keys on load: 0 (off), 1 or 2
/// semitones.
/// Shows the automatic deck helpers in the deck options panel under each deck's key.
fn show_deck_auto(app: &AppWindow) {
    let g = app.global::<crate::DeckAuto>();
    g.set_bpm(settings::flag("bpm_match_on_load", false));
    g.set_key(key_match_range() > 0);
    g.set_sync(settings::flag("sync_on_play", false));
    g.set_pitch(settings::flag("keylock_default", true));
}

pub fn key_match_range() -> u8 {
    settings::number("key_match_on_load", 1.0).clamp(0.0, 2.0) as u8
}

/// How grids follow the tempo for tracks without a mode of their own.
fn grid_mode() -> GridMode {
    GridMode::from_name(&settings::string("grid_mode")).unwrap_or_default()
}

fn key_detector() -> key::Detector {
    let id = settings::number("key_detector", 0.0) as u8;
    key::Detector::from_id(id).unwrap_or_default()
}

fn f(on: bool) -> f64 {
    if on {
        1.0
    } else {
        0.0
    }
}

fn bpm_range() -> (f64, f64) {
    let lo = settings::number("bpm_min", analysis::DEFAULT_BPM_RANGE.0);
    let hi = settings::number("bpm_max", analysis::DEFAULT_BPM_RANGE.1);
    (lo, hi)
}

/// Setting up an import from another DJ app, on the Library page: the step
/// shown and the choices so far, saved when the DJ presses Import.
struct WizardState {
    importer: String,
    /// 0 finds the database, 1 picks the lists, 2 says whose tags win.
    step: usize,
    database: Option<PathBuf>,
    /// What the database holds, or why it can't be read.
    preview: String,
    /// Whether `database` could be read; Next waits for one that can.
    readable: bool,
    groups: Vec<&'static str>,
    /// The lists to tick, read when step 1 is shown.
    picker: Option<Picker>,
    /// Opened from Settings to change which lists come in: only step 1,
    /// saved by its button.
    only_lists: bool,
    theirs_win: bool,
}

impl WizardState {
    fn new(importer: &dyn LibraryImport) -> Self {
        let mut w = WizardState {
            importer: importer.id().to_string(),
            step: 0,
            database: None,
            preview: String::new(),
            readable: false,
            groups: settings::import_groups(importer),
            picker: None,
            only_lists: false,
            theirs_win: settings::import_theirs_win(importer.id()),
        };
        w.set_database(importer, settings::import_database(importer));
        w
    }

    fn set_database(&mut self, importer: &dyn LibraryImport, database: Option<PathBuf>) {
        self.preview = match &database {
            None if !importer.missing_hint().is_empty() => format!(
                "No {} library was found where it is usually kept. {}",
                importer.title(),
                importer.missing_hint()
            ),
            None => format!(
                "No {} library was found where it is usually kept. Choose its database file.",
                importer.title()
            ),
            Some(db) => match importer.preview(db) {
                Ok(p) if p.is_empty() => String::new(),
                Ok(p) => format!("Found {p}"),
                Err(e) => format!("Can't read it: {e}"),
            },
        };
        self.readable = !self.preview.starts_with("Can't");
        self.database = database;
        self.picker = None;
    }

    /// Reads the lists to tick, if they haven't been yet.
    fn read_lists(&mut self, importer: &dyn LibraryImport) {
        if self.picker.is_some() {
            return;
        }
        let Some(db) = &self.database else {
            return;
        };
        let choices = settings::import_list_choices(importer.id());
        match Picker::read(importer, db, &self.groups, &choices) {
            Ok(p) => self.picker = Some(p),
            Err(e) => {
                self.preview = format!("Can't read its lists: {e}");
                self.picker = Some(Picker::default());
            }
        }
    }

    /// Saves which lists come in, from the ticks.
    fn save_lists(&self, importer: &dyn LibraryImport) {
        let Some(p) = &self.picker else {
            return;
        };
        let id = importer.id();
        let groups = p.groups();
        for g in importer.list_groups() {
            settings::set(
                &settings::import_group_key(id, g.id),
                json!(groups.contains(&g.id)),
            );
        }
        settings::set(&settings::import_lists_key(id), json!(p.choices()));
    }
}

pub struct Prefs {
    app: slint::Weak<AppWindow>,
    registry: Arc<ControlRegistry>,
    controllers: Option<Rc<Controllers>>,
    /// Updates the library from the music folder.
    rescan: Box<dyn Fn()>,
    recorder: Recorder,
    /// Paths picked in the system's file dialogs, by setting.
    chosen_tx: Sender<(String, PathBuf)>,
    chosen_rx: Receiver<(String, PathBuf)>,
    /// What the last Rescan or Clear did, shown on its row.
    library_note: String,
    /// Settings › Privacy shows the next usage stats payload.
    usage_shown: bool,
    /// Whether the Clean-up rules on the Health tab are open.
    cleanup_open: bool,
    /// What the last import change set going, shown on the Import tab.
    import_note: String,
    /// The tag group whose Remove was pressed, waiting for a second press.
    removing_group: Option<i64>,
    /// The tag group whose tags are listed under it.
    open_group: Option<i64>,
    /// The tag whose × was pressed, waiting for a second press.
    removing_tag: Option<i64>,
    /// The Manage menu's clean-up waiting for a yes, by its place in
    /// [`STORAGE_ACTIONS`].
    storage_pending: Option<usize>,
    /// What the last clean-up freed.
    storage_note: String,
    analysis_cache: analysis_cache::AnalysisCache,
    /// What the last Back up now or Restore did, shown on its row.
    backup_note: String,
    /// Back up now runs on its own thread; its outcome comes back here.
    backup_tx: Sender<String>,
    backup_rx: Receiver<String>,
    backup_running: bool,
    /// The devices shown on the controllers page.
    ports: Vec<Port>,
    /// Plugins with settings, shown on Settings › Sources.
    plugins: Vec<Box<dyn Plugin>>,
    /// Whether each of `plugins` plays from a cache: the DJ's own server.
    plugin_plays: Vec<bool>,
    /// openDJ's own services an add-on works behind ("tidal").
    behind_services: Vec<&'static str>,
    /// The source open on Settings › Sources, by its place in the rail.
    open_source: Option<i32>,
    /// The instrument open on Settings › Instruments & plugins › Hardware synths, by its id; + was
    /// pressed and the pick row shows; the instrument whose Remove was
    /// pressed, waiting for a second press.
    open_instrument: Option<String>,
    /// The controller whose settings show under its row (its Configure).
    open_controller: Option<String>,
    adding_instrument: bool,
    removing_instrument: Option<String>,
    /// The MIDI ports as last shown there (see
    /// [`crate::hardware_synths::ports_generation`]).
    instrument_ports: u64,
    /// What the last Clear or Sign out on Settings › Sources did.
    sources_note: String,
    /// The rail's sources by name, in its order (see
    /// [`crate::browser::all_source_names`]).
    rail_names: Vec<String>,
    /// Tells the rest of the app a plugin's settings changed, by its id.
    plugin_changed: Box<dyn Fn(&str)>,
    /// Opens the outputs again with the saved audio settings.
    audio_changed: Box<dyn Fn()>,
    /// Opens the inputs again with the saved audio settings, and tells
    /// each input's state (see [`opendj_engine::AudioEngine::input_status`]).
    inputs: InputHooks,
    /// The device lists last shown (see [`opendj_engine::devices_generation`]):
    /// when a scan changes them, Settings › Audio is filled again.
    devices_shown: u64,
    /// Refresh devices was pressed while a deck played and waits for a
    /// second press (see `refresh_devices_item`).
    refresh_pending: bool,
    /// A device scan was under way when Settings › Audio was last filled.
    devices_scanning: bool,
    /// The inputs table's rows last shown, and what each row's menus
    /// offered: the devices ("" for None), and the first channel of each
    /// choice and whether it is mono.
    input_menus: Vec<InputMenu>,
    /// Auxiliary rows after the first that + added and that have no device
    /// yet: 0 to 2.
    aux_added: usize,
    /// The import being set up, if any.
    wizard: Option<WizardState>,
    /// The import whose Remove was pressed once, waiting for a second press.
    removing: Option<String>,
    /// The app whose import page is open on Settings › Library › Import.
    open_import: Option<String>,
    /// Which of the open app's import pages shows.
    import_page: ImportPage,
    /// Add import's list of apps shows on Settings › Library › Import.
    adding_import: bool,
    /// What the last change of a shortcut's key did, shown on the page.
    shortcut_note: String,
    /// What Add mapping from file did last (Settings › Controllers).
    mapping_note: String,
    /// CLAP, VST3 and AU effects: folders, scan and the FX lists.
    audio_plugins: Rc<RefCell<AudioPlugins>>,
    /// How the plugin list on Settings › Plugins is narrowed.
    plugin_view: PluginView,
    /// The page and tab the rows were last filled for, so a refill of the
    /// same view changes rows in place and the search box keeps its focus.
    filled: Option<(i32, usize)>,
    /// Counts fills of the rows, so the tour's setup dialog, which shows
    /// some of the same rows, knows to fill its own again.
    pub generation: u64,
    /// Broadcasting, when the engine could give it the master.
    broadcast: Option<Rc<Broadcast>>,
    /// The station open for changes on Settings › Broadcast.
    editing_station: Option<usize>,
    /// What each station's Test found, by its id.
    station_notes: std::collections::HashMap<String, String>,
    tested_tx: Sender<(String, String)>,
    tested_rx: Receiver<(String, String)>,
    /// The deck Settings › Audio › Vinyl shows (0 to 3).
    vinyl_deck: usize,
    /// What went wrong setting that deck's vinyl up, if anything.
    vinyl_note: String,
    /// Each deck's `vinylcontrol_status` as last shown.
    vinyl_shown: [f64; NUM_DECKS],
}

/// One inputs-table row's menus: its role, the devices ("" for None), and
/// the first channel of each choice and whether it is mono.
type InputMenu = (InputRole, Vec<String>, Vec<(u16, bool)>);

/// What the settings window needs from the engine for its inputs.
pub struct InputHooks {
    pub changed: Box<dyn Fn()>,
    pub status: Box<dyn Fn() -> Vec<String>>,
    /// Sets deck N's timecode vinyl up again as saved (see
    /// [`crate::vinyl::apply_deck`]).
    pub vinyl: Box<dyn Fn(usize) -> Result<(), String>>,
}

impl Prefs {
    #[allow(clippy::too_many_arguments)]
    pub fn install(
        app: &AppWindow,
        registry: Arc<ControlRegistry>,
        controllers: Option<Rc<Controllers>>,
        recorder: Recorder,
        rescan: Box<dyn Fn()>,
        plugin_changed: Box<dyn Fn(&str)>,
        audio_changed: Box<dyn Fn()>,
        inputs: InputHooks,
        audio_plugins: Rc<RefCell<AudioPlugins>>,
        broadcast: Option<Rc<Broadcast>>,
    ) -> Rc<RefCell<Prefs>> {
        let (chosen_tx, chosen_rx) = mpsc::channel();
        let (tested_tx, tested_rx) = mpsc::channel();
        let (backup_tx, backup_rx) = mpsc::channel();
        // An add-on that works behind one of openDJ's own services (see
        // `SearchSource::catalog`) shows as that service, not on its own.
        let mut behind_services = Vec::new();
        let mut plugins: Vec<Box<dyn Plugin>> = crate::stores::configured()
            .into_iter()
            .filter(|p| !p.settings().is_empty())
            .filter_map(|mut p| match p.source().and_then(|s| s.catalog()) {
                Some(service) => {
                    behind_services.push(service);
                    None
                }
                None => Some(p),
            })
            .collect();
        let plugin_plays = plugins
            .iter_mut()
            .map(|p| p.source().is_some_and(|s| s.plays()))
            .collect();
        let g = app.global::<Preferences>();
        g.set_pages(strings(&page_names()));
        g.set_groups(strings(&PAGE_GROUPS));
        g.set_audio_page(AUDIO_PAGE);
        g.set_plugins_page(PLUGINS_PAGE);
        g.set_broadcast_page(AUDIO_PAGE);
        g.set_broadcast_tab(BROADCAST_TAB as i32);
        let prefs = Rc::new(RefCell::new(Prefs {
            app: app.as_weak(),
            registry,
            controllers,
            rescan,
            recorder,
            chosen_tx,
            chosen_rx,
            library_note: String::new(),
            usage_shown: false,
            cleanup_open: false,
            import_note: String::new(),
            removing_group: None,
            open_group: None,
            removing_tag: None,
            storage_pending: None,
            storage_note: String::new(),
            analysis_cache: analysis_cache::AnalysisCache::default(),
            backup_note: String::new(),
            backup_tx,
            backup_rx,
            backup_running: false,
            ports: Vec::new(),
            plugins,
            plugin_plays,
            behind_services,
            open_source: None,
            open_instrument: None,
            open_controller: None,
            adding_instrument: false,
            removing_instrument: None,
            instrument_ports: 0,
            sources_note: String::new(),
            rail_names: crate::browser::all_source_names(),
            plugin_changed,
            audio_changed,
            inputs,
            devices_shown: opendj_engine::devices_generation(),
            devices_scanning: false,
            refresh_pending: false,
            input_menus: Vec::new(),
            aux_added: 0,
            wizard: None,
            removing: None,
            open_import: None,
            import_page: ImportPage::Main,
            adding_import: false,
            shortcut_note: String::new(),
            mapping_note: String::new(),
            audio_plugins,
            plugin_view: PluginView::default(),
            filled: None,
            generation: 0,
            broadcast,
            editing_station: None,
            station_notes: Default::default(),
            tested_tx,
            tested_rx,
            vinyl_deck: 0,
            vinyl_note: String::new(),
            vinyl_shown: [0.0; NUM_DECKS],
        }));
        let p = prefs.clone();
        g.on_changed(move || p.borrow_mut().shown());
        let audio = app.global::<AudioSettings>();
        let p = prefs.clone();
        audio.on_set_rate(move |i| p.borrow_mut().picked("sample_rate", i.max(0) as usize));
        let p = prefs.clone();
        audio.on_set_buffer(move |i| p.borrow_mut().picked("buffer_frames", i.max(0) as usize));
        let p = prefs.clone();
        let weak = app.as_weak();
        g.on_toggled(move |id, on| {
            p.borrow_mut().toggled(&id, on);
            if let Some(app) = weak.upgrade() {
                show_deck_auto(&app);
            }
        });
        // The deck options panel under each deck's key: the same settings.
        show_deck_auto(app);
        let p = prefs.clone();
        app.global::<crate::DeckAuto>().on_toggle(move |id, on| {
            let mut p = p.borrow_mut();
            if id == "key_match_on_load" {
                p.picked(&id, on as usize);
            } else {
                p.toggled(&id, on);
            }
            if let Some(app) = p.app.upgrade() {
                show_deck_auto(&app);
            }
            // The settings page shows them too.
            p.refresh();
        });
        let p = prefs.clone();
        let weak = app.as_weak();
        g.on_picked(move |id, i| {
            p.borrow_mut().picked(&id, i.max(0) as usize);
            if let Some(app) = weak.upgrade() {
                show_deck_auto(&app);
            }
        });
        let p = prefs.clone();
        g.on_pressed(move |id| p.borrow_mut().pressed(&id));
        let p = prefs.clone();
        g.on_typed(move |id, text| p.borrow_mut().typed(&id, &text));
        let p = prefs.clone();
        g.on_key_captured(move |id, text, cmd, alt, shift| {
            p.borrow_mut().key_captured(&id, &text, cmd, alt, shift)
        });
        let inputs = app.global::<InputSettings>();
        let p = prefs.clone();
        inputs.on_set_device(move |row, i| {
            p.borrow_mut()
                .input_picked(row.max(0) as usize, Some(i.max(0) as usize), None)
        });
        let p = prefs.clone();
        inputs.on_set_channel(move |row, i| {
            p.borrow_mut()
                .input_picked(row.max(0) as usize, None, Some(i.max(0) as usize))
        });
        let p = prefs.clone();
        inputs.on_add(move || p.borrow_mut().input_added());
        let p = prefs.clone();
        inputs.on_remove(move |row| p.borrow_mut().input_removed(row.max(0) as usize));
        let p = prefs.clone();
        inputs.on_rename(move |row, name| {
            // An auxiliary input's name is its Mixer strip's: "" goes back
            // to the default.
            let p = p.borrow();
            if let Some(aux) = p
                .input_menus
                .get(row.max(0) as usize)
                .and_then(|(role, _, _)| role.aux_number())
            {
                settings::set_mixer_name(aux - 1, &name);
            }
        });
        prefs
    }

    /// Called every frame: picks up chosen paths and plugged-in devices.
    pub fn poll(&mut self) {
        // Synths plugged in or out show on Settings › Instruments & plugins › Hardware synths.
        let ports = crate::hardware_synths::ports_generation();
        if ports != self.instrument_ports {
            self.instrument_ports = ports;
            let shown = self.app.upgrade().is_some_and(|app| {
                let g = app.global::<Preferences>();
                g.get_open() && g.get_page() == INSTRUMENTS_PAGE
            });
            if shown {
                self.refresh();
            }
        }
        if self.analysis_cache.poll() {
            self.refresh();
        }
        self.vinyl_poll();
        let mut tested = crate::storage::take_fresh() | crate::lastfm::take_fresh();
        while let Ok((id, note)) = self.tested_rx.try_recv() {
            self.station_notes.insert(id, note);
            tested = true;
        }
        if tested {
            self.refresh();
        }
        if let Ok(note) = self.backup_rx.try_recv() {
            self.backup_running = false;
            self.backup_note = note;
            self.refresh();
        }
        while let Ok((id, path)) = self.chosen_rx.try_recv() {
            if id == backup::FOLDER_KEY {
                settings::set(&id, json!(path.to_string_lossy()));
                backup::run_if_due();
                self.refresh();
                continue;
            }
            if id == "backup_restore" {
                self.backup_note = match settings::config_dir()
                    .ok_or_else(|| "There is no settings folder.".to_string())
                    .and_then(|d| backup::stage_restore(&d, &path))
                {
                    Ok(s) => format!(
                        "Restores {} when openDJ next starts. Quit and open it again.",
                        s.describe()
                    ),
                    Err(e) => e,
                };
                self.refresh();
                continue;
            }
            if id == "controllers_add_mapping" {
                self.mapping_note = match (&self.controllers, crate::added_mappings::dir()) {
                    (Some(c), Some(dir)) => match opendj_controllers::added::install(&path, &dir) {
                        Ok(names) => {
                            c.reload_mappings();
                            format!(
                                "Added {}. Plug the controller in, or press Reconnect.",
                                names.join(", ")
                            )
                        }
                        Err(e) => e,
                    },
                    _ => "There is no settings folder to keep the mapping in.".to_string(),
                };
                self.refresh();
                continue;
            }
            if id == "keyboard_set_import" {
                let file = path
                    .file_name()
                    .map(|f| f.to_string_lossy().into_owned())
                    .unwrap_or_default();
                self.shortcut_note = match opendj_controllers::import::import_file(&path) {
                    Ok(i) if !i.shortcuts.is_empty() => {
                        let set = shortcuts::import_set(&file, &i.shortcuts);
                        let mut note = format!("{set}: {}", i.summary());
                        if !i.skipped_shortcuts.is_empty() {
                            let keys: Vec<String> = i
                                .skipped_shortcuts
                                .iter()
                                .map(|(k, _)| shortcuts::display(k))
                                .collect();
                            note.push_str(&format!(" Not done yet: {}.", keys.join(", ")));
                        }
                        note
                    }
                    Ok(_) => format!("{file} has no keyboard shortcuts in it."),
                    Err(e) => e,
                };
                self.refresh();
                continue;
            }
            if id == "import_wizard_db" {
                if let Some(w) = &mut self.wizard {
                    if let Some(i) = importer(&w.importer) {
                        w.set_database(i.as_ref(), Some(path));
                    }
                }
                self.refresh();
                continue;
            }
            if id.starts_with("import_database:") {
                settings::set(&id, json!(path.to_string_lossy()));
                (self.rescan)();
                self.library_note = "Updating what comes in from other apps…".into();
                self.import_note = self.library_note.clone();
                self.refresh();
                continue;
            }
            if id.starts_with("plugin:") {
                self.typed(&id, &path.to_string_lossy());
                self.refresh();
                continue;
            }
            if id == "audio_plugin_folder_add" {
                let p = self.audio_plugins.borrow();
                let mut folders = p.folders();
                if !folders.contains(&path) {
                    folders.push(path);
                }
                p.set_folders(&folders);
                drop(p);
                self.refresh();
                continue;
            }
            if id == "music_folder_add" {
                let mut folders = settings::music_folders();
                if !folders.contains(&path) {
                    folders.push(path);
                }
                settings::set_music_folders(&folders);
                self.music_folders_changed();
                continue;
            }
            if id == "stage_inbox_add" {
                let mut inbox = settings::paths(settings::STAGE_INBOX);
                if !inbox.contains(&path) {
                    inbox.push(path);
                }
                let inbox: Vec<String> = inbox
                    .iter()
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect();
                settings::set(settings::STAGE_INBOX, json!(inbox));
                self.stages_changed();
                continue;
            }
            if id == settings::STAGE_TRIAGE || id == settings::STAGE_COLLECTION {
                settings::set(&id, json!(path.to_string_lossy()));
                self.stages_changed();
                continue;
            }
            if id == settings::ALBUMS_FOLDER || id == settings::MIXED_SETS_FOLDER {
                settings::set(&id, json!(path.to_string_lossy()));
                self.recorder.configure(settings::recording());
                self.music_folders_changed();
                continue;
            }
            settings::set(&id, json!(path.to_string_lossy()));
            if id == crate::now_playing::FOLDER {
                crate::now_playing::settings_changed();
                self.refresh();
                continue;
            }
            if id == "recording_folder" {
                self.recorder.configure(settings::recording());
            } else {
                self.library_note = "Rescan to bring in tracks from there.".into();
            }
            self.refresh();
        }
        let Some(app) = self.app.upgrade() else {
            return;
        };
        let g = app.global::<Preferences>();
        if self.audio_plugins.borrow_mut().poll() && g.get_open() && g.get_page() == PLUGINS_PAGE {
            self.refresh();
        }
        // A device scan finished: the output menus and table, and the
        // inputs on Settings › Audio, show what it found.
        let devices = opendj_engine::devices_generation();
        let scanning = opendj_engine::devices_scanning();
        if devices != self.devices_shown || scanning != self.devices_scanning {
            self.devices_shown = devices;
            self.devices_scanning = scanning;
            app.global::<AudioSettings>().invoke_refresh();
            if g.get_open() && g.get_page() == AUDIO_PAGE {
                self.refresh();
            }
        }
        // The controller list follows what is plugged in.
        if g.get_open() && g.get_page() == CONTROLLERS_PAGE && g.get_query().is_empty() {
            let ports = self
                .controllers
                .as_ref()
                .map(|c| c.ports())
                .unwrap_or_default();
            if ports != self.ports {
                self.ports = ports;
                self.refresh();
            }
        }
    }
}

/// The decks' `rate_dir`: -1 unless the tempo faders are set to speed up
/// as they go up.
fn rate_dir() -> f64 {
    if settings::flag("tempo_up_faster", false) {
        1.0
    } else {
        -1.0
    }
}

/// The library, for changing its tag groups here.
fn open_library() -> Option<opendj_library::Library> {
    let path = settings::config_dir().map(|d| opendj_library::default_path(&d))?;
    opendj_library::Library::open(&path).ok()
}

/// Changes the library's tag groups; the browser picks the change up.
fn with_library(
    change: impl FnOnce(&mut opendj_library::Library) -> Result<(), opendj_library::Error>,
) {
    let Some(mut db) = open_library() else {
        return;
    };
    if let Err(e) = change(&mut db) {
        eprintln!("can't change the tag groups: {e}");
    }
    settings::publish_tag_groups(&db);
}

/// "1 tag", "12 tracks".
fn count(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

/// The DJ's own mappings that stand alone, made with Quick map.
fn quick_maps() -> Vec<own::OwnMapping> {
    settings::own_mappings_dir()
        .map(|d| own::all(&d))
        .unwrap_or_default()
        .into_iter()
        .filter(|m| m.based_on.is_empty())
        .collect()
}

/// The mapping file a controller's Edit opens: the one it uses, or, for a
/// stand-in device, the one named as running.
fn edit_file(c: &Controllers, port: &Port) -> Option<String> {
    // HID mappings are all script: the editor has nothing to show.
    if port.hid {
        return None;
    }
    port.mapping_file.clone().or_else(|| {
        let running = port.running.as_ref()?;
        c.mappings()
            .into_iter()
            .find(|(name, _)| name == running)
            .map(|(_, file)| file)
    })
}

/// Makes the rows in `model` match `items`, changing only the rows that
/// differ, so the rows that stay keep their state (a search box its
/// focus). False when `model` isn't a list that can be changed in place.
fn patch_rows(model: &ModelRc<PrefItem>, items: &[PrefItem]) -> bool {
    use slint::Model;
    let Some(rows) = model.as_any().downcast_ref::<VecModel<PrefItem>>() else {
        return false;
    };
    for (i, it) in items.iter().enumerate() {
        match rows.row_data(i) {
            Some(old) if old == *it => {}
            Some(_) => rows.set_row_data(i, it.clone()),
            None => rows.push(it.clone()),
        }
    }
    while rows.row_count() > items.len() {
        rows.remove(rows.row_count() - 1);
    }
    true
}

/// Over the outputs: where the mixing happens. The outputs table under it
/// follows the choice.
fn mixer_mode_item() -> PrefItem {
    PrefItem {
        choices: strings(&["Internal", "External"]),
        chosen: i32::from(settings::flag("external_mixer", false)),
        ..item(
            "external_mixer",
            SEGMENTED,
            "Mixer",
            "External: a hardware mixer (DJM, Xone, Rane) does the EQ, faders, \
             crossfader and headphone cue. Each deck plays on its own output at full \
             level, and openDJ's mixer, Automix and limiter are off.",
        )
    }
}

/// Under the outputs, once a deck or the sampler has an output of its own:
/// what those outputs carry and a warning when they are on another device
/// than the master. With an external mixer, a line on wiring it.
fn deck_output_items() -> Vec<PrefItem> {
    let setup = settings::audio_setup();
    let tapped = setup.routes.iter().any(|r| r.role.is_tap());
    if setup.external_mixer {
        return vec![item(
            "",
            NOTE,
            "",
            if tapped {
                "Wire each deck's channels to a mixer channel. A sampler without its own \
                 output plays on Deck 1's."
            } else {
                "Pick a device for each deck and wire its channels to a mixer channel."
            },
        )];
    }
    let mut items = Vec::new();
    if !tapped {
        return items;
    }
    items.push(PrefItem {
        choices: strings(&["Clean", "Pre-fader", "Post-fader"]),
        chosen: settings::number("deck_tap", 1.0) as i32,
        ..item(
            "deck_tap",
            SEGMENTED,
            "Deck outputs",
            "Clean: before EQ, filter and deck FX, for your own effects in a DAW. \
             Pre-fader: after them, before the channel fader and crossfader. \
             Post-fader: what each deck adds to the master mix; together they add up to it.",
        )
    });
    if deck_outputs_split(&setup) {
        items.push(item(
            "",
            NOTE,
            "",
            "Some deck outputs are on another device than the master, so they can drift \
             apart by a few samples. Put them all on one device (or a macOS aggregate \
             device) to record them in step.",
        ));
    }
    items
}

/// Auxiliary rows the inputs table can add after the first.
const MAX_EXTRA_AUX: usize = InputRole::AUXILIARIES.len() - 1;

/// Forgets the auxiliary input `role`; the ones after it move up one.
fn remove_aux(setup: &mut AudioSetup, role: InputRole) {
    setup.inputs.retain(|r| r.role != role);
    let Some(from) = role.aux_number() else {
        return;
    };
    for r in &mut setup.inputs {
        if let Some(n) = r.role.aux_number().filter(|&n| n > from) {
            r.role = InputRole::AUXILIARIES[n - 2];
        }
    }
}

/// What recording and going on air take: the master mix, or one of the
/// Mixer's channels as it comes in (with an external mixer, its record
/// out), by the channel's name as the Mixer shows it (`names`, "Ch N"
/// until renamed). Each choice with its `[Master],record_source` value.
fn record_sources(setup: &AudioSetup, names: &[String]) -> Vec<(u8, String)> {
    let first = if setup.external_mixer {
        "All channels, as mixed"
    } else {
        "Master mix"
    };
    let mut list = vec![(0, first.to_string())];
    for (n, role) in (1..).zip(InputRole::AUXILIARIES) {
        if let Some(r) = setup.inputs.iter().find(|r| r.role == role) {
            let device = if r.device.is_empty() {
                "System default"
            } else {
                &r.device
            };
            let name = names
                .get(usize::from(n) - 1)
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .map_or_else(|| format!("Ch {n}"), String::from);
            let channels = channel_names(r.channel, r.channels())
                .trim_start_matches("In ")
                .replace(" & ", "/");
            list.push((n, format!("{name} · {device} {channels}")));
        }
    }
    list
}

fn record_source_item() -> PrefItem {
    let setup = settings::audio_setup();
    let list = record_sources(&setup, &settings::mixer_names());
    let chosen = settings::number("record_source", 0.0) as u8;
    let names: Vec<String> = list.iter().map(|(_, n)| n.clone()).collect();
    PrefItem {
        choices: strings(&names),
        chosen: list.iter().position(|(v, _)| *v == chosen).unwrap_or(0) as i32,
        ..item(
            "record_source",
            MENU,
            "Recording input",
            "What recordings and broadcasts take: the master mix, or one Mixer channel as it \
             comes in. With an external mixer, pick the channel its record out comes in on.",
        )
    }
}

/// A row's place in Settings' section cards (PrefItem::card).
const IN_CARD: i32 = 4;
const CARD_FIRST: i32 = 1;
const CARD_LAST: i32 = 2;
const CARD_HEADING: i32 = 8;

/// Puts a page's rows in section cards: each run of rows between headings
/// shares a rounded panel, with its heading above in sentence case.
fn into_cards(items: &mut [PrefItem]) {
    let heading = |i: &PrefItem| i.kind == HEADING;
    for i in 0..items.len() {
        if heading(&items[i]) {
            items[i].card = CARD_HEADING;
            items[i].title = sentence_case(&items[i].title).into();
            continue;
        }
        let first = i == 0 || heading(&items[i - 1]);
        let last = i + 1 == items.len() || heading(&items[i + 1]);
        items[i].card =
            IN_CARD | if first { CARD_FIRST } else { 0 } | if last { CARD_LAST } else { 0 };
    }
}

/// "NOW PLAYING FEED" as "Now playing feed", keeping acronyms such as MIDI
/// and BPM. A title already in mixed case is left alone.
fn sentence_case(title: &str) -> String {
    const KEEP: [&str; 24] = [
        "MIDI", "OSC", "HID", "EQ", "BPM", "USB", "MCP", "VST3", "AU", "CLAP", "DJ", "AI", "CPU",
        "GPU", "HQ", "FX", "ID", "URL", "LUFS", "TIDAL", "DVS", "MP3", "FLAC", "WAV",
    ];
    if title.chars().any(char::is_lowercase) {
        return title.to_string();
    }
    title
        .split(' ')
        .enumerate()
        .map(|(n, word)| {
            if KEEP.contains(&word.trim_matches(|c: char| !c.is_alphanumeric())) {
                return word.to_string();
            }
            let lower = word.to_lowercase();
            if n > 0 {
                return lower;
            }
            let mut chars = lower.chars();
            chars
                .next()
                .map(|c| c.to_uppercase().chain(chars).collect())
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn item(id: &str, kind: i32, title: &str, detail: &str) -> PrefItem {
    PrefItem {
        id: id.into(),
        kind,
        title: title.into(),
        detail: detail.into(),
        ..Default::default()
    }
}

/// The Clean-up heading on Settings › Library › Health, which folds.
const CLEANUP_FOLD: &str = "cleanup#fold";

/// The music folders' list on Settings › Library.
const MUSIC_FOLDERS_LIST: &str = "music_folders";
/// The plugin folders' list on Settings › Plugins › Folders.
const PLUGIN_FOLDERS_LIST: &str = "audio_plugin_folders";

/// Settings › Controllers › OSC: tablets, visuals and show software
/// controlling openDJ and following it over Open Sound Control.
fn osc_items() -> Vec<PrefItem> {
    let on = settings::flag(osc::ENABLED, false);
    let mut items = vec![switch(
        osc::ENABLED,
        "OSC",
        "Lets TouchOSC, Open Stage Control, Resolume, TouchDesigner, QLab and other \
             Open Sound Control apps press any button and move any fader, and follow \
             what changes. /channel1/play 1 plays deck 1. See the user guide for every address.",
        on,
    )];
    if !on {
        return items;
    }
    let status = osc::status();
    if !status.is_empty() {
        items.push(item("osc_status", NOTE, "", &status));
    }
    items.push(PrefItem {
        value: osc::port().to_string().into(),
        ..item(
            osc::PORT,
            TEXT,
            "Port",
            "The UDP port openDJ listens on. 9000 at first.",
        )
    });
    let (_, bad) = osc::targets();
    items.push(PrefItem {
        value: settings::string(osc::TARGETS).into(),
        ..item(
            osc::TARGETS,
            TEXT,
            "Send to",
            &if bad.is_empty() {
                "Apps to send changes and events (beats, phrases, tracks, hot cues) to, as address:port, separated by commas, \
                 for example 192.168.1.20:8000. An app that sends from the same computer gets \
                 its answers here too."
                    .to_string()
            } else {
                format!("Not understood: {}", bad.join(", "))
            },
        )
    });
    items.push(switch(
        osc::LOCAL_ONLY,
        "Only this computer",
        "Off, tablets and other computers on your network can control openDJ too.",
        settings::flag(osc::LOCAL_ONLY, true),
    ));
    items.push(switch(
        osc::SEND_ONLY,
        "Send only",
        "Ignores incoming controls, so other apps can follow openDJ but not change it. \
         /subscribe still works.",
        settings::flag(osc::SEND_ONLY, false),
    ));
    items
}

/// A list of folders shown by name, as in Finder, with + (pick one in the
/// system's folder picker; on a `single` list, in place of the one there)
/// and − (take the selected one off) under it.
/// `info` goes in the ⓘ beside the title (none when empty). A `single`
/// list holds one folder; a `fixed` one can't be changed here. The row
/// presses `id#add`, `id#remove:<index>` and `id#reveal:<path>`.
fn folder_list(
    id: &str,
    title: &str,
    info: &str,
    folders: &[PathBuf],
    single: bool,
    fixed: bool,
) -> PrefItem {
    let names: Vec<String> = folders.iter().map(|p| folder_name(p)).collect();
    let paths: Vec<String> = folders
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    PrefItem {
        choices: strings(&names),
        paths: strings(&paths),
        on: single,
        action: if fixed { "fixed".into() } else { "".into() },
        ..item(id, FOLDER_LIST, title, info)
    }
}

/// What an imported library is called in its list: the folder its file is
/// in, as the app's own folder ("VirtualDJ"), or the file's name.
fn library_name(p: &Path) -> String {
    p.parent()
        .filter(|d| d.file_name().is_some())
        .map(folder_name)
        .unwrap_or_else(|| folder_name(p))
}

/// What a folder is called in a list: its own name, not its whole path.
fn folder_name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| p.to_string_lossy().into_owned())
}

fn switch(id: &str, title: &str, detail: &str, on: bool) -> PrefItem {
    PrefItem {
        on,
        ..item(id, SWITCH, title, detail)
    }
}

fn strings<S: AsRef<str>>(v: &[S]) -> ModelRc<SharedString> {
    ModelRc::new(VecModel::from(
        v.iter()
            .map(|s| s.as_ref().into())
            .collect::<Vec<SharedString>>(),
    ))
}

/// How big the sources' cache may grow, in GB.
const SOURCES_CACHE_GB: [f64; 6] = [2.0, 5.0, 10.0, 20.0, 50.0, 100.0];

/// How many GB of high-quality stems may be kept; 0 is no limit.
const STEMS_CACHE_GB: [f64; 6] = [2.0, 5.0, 10.0, 20.0, 50.0, 0.0];
const DEFAULT_STEMS_CACHE_GB: f64 = 10.0;

/// Gives the engine the stems cache limit and trims the cache to it in
/// the background.
fn apply_stems_cache_limit() {
    let gb = settings::number("stems_cache_gb", DEFAULT_STEMS_CACHE_GB);
    separation::set_cache_limit((gb * (1u64 << 30) as f64) as u64);
    let _ = std::thread::Builder::new()
        .name("stems-cache".into())
        .spawn(|| separation::trim_cache(&[]));
}

fn size(bytes: u64) -> String {
    match bytes {
        b if b >= 1 << 30 => format!("{:.1} GB", b as f64 / (1u64 << 30) as f64),
        b if b >= 1 << 20 => format!("{:.0} MB", b as f64 / (1u64 << 20) as f64),
        b => format!("{:.0} KB", b as f64 / 1024.0),
    }
}

/// A path as a row shows it, or `none`.
fn show(p: Option<PathBuf>, none: &str) -> String {
    p.map_or(none.to_string(), |p| p.to_string_lossy().into_owned())
}

/// The importer with this id.
fn importer(id: &str) -> Option<Box<dyn LibraryImport>> {
    crate::stores::importers()
        .into_iter()
        .find(|i| i.id() == id)
}

/// Whose tags win when a track's differ.
fn theirs_row(id: &str, title: &str, theirs_win: bool) -> PrefItem {
    PrefItem {
        choices: strings(&[title, "openDJ"]),
        chosen: if theirs_win { 0 } else { 1 },
        ..item(
            id,
            SEGMENTED,
            "When tags differ",
            "Whose titles, ratings and colors a track keeps.",
        )
    }
}

/// The pages of one app's import on Settings › Library › Import.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ImportPage {
    /// Its library, preset, updates and lists.
    Main,
    /// What comes in: a switch per part.
    Parts,
    /// Who wins when both apps changed a track.
    Rules,
}

/// The step of the import wizard shown, with its buttons.
fn wizard_rows(importer: &dyn LibraryImport, w: &WizardState) -> Vec<PrefItem> {
    let title = importer.title();
    match w.step {
        0 => vec![
            PrefItem {
                value: show(w.database.clone(), "Not found").into(),
                action: "Choose…".into(),
                ..item("import_wizard_db", PATH, &format!("{title} database"), "")
            },
            item("", NOTE, "", &w.preview),
        ],
        1 => match &w.picker {
            Some(p) if !p.nodes[0].children.is_empty() => pick_rows(p),
            Some(_) => vec![item(
                "",
                NOTE,
                "",
                &format!("{title} has no lists to bring in, only tracks."),
            )],
            None => importer
                .list_groups()
                .into_iter()
                .map(|g| {
                    switch(
                        &format!("import_wizard_group:{}", g.id),
                        g.title,
                        g.detail,
                        w.groups.contains(&g.id),
                    )
                })
                .collect(),
        },
        _ => vec![
            theirs_row("import_wizard_theirs", title, w.theirs_win),
            item(
                "",
                NOTE,
                "",
                &format!(
                    "Grids and cues you edit in openDJ stay either way. Import brings it in \
                     now. openDJ checks {title}'s files each time it starts and brings in \
                     what changed; you can change these choices in Settings › Library."
                ),
            ),
        ],
    }
}

/// The tree of lists to tick: a folder's tick box does all of it, its
/// arrow opens it.
fn pick_rows(p: &Picker) -> Vec<PrefItem> {
    p.visible()
        .into_iter()
        .map(|i| {
            let n = &p.nodes[i];
            let ticked = if n.list.is_some() {
                if n.on {
                    Ticked::All
                } else {
                    Ticked::None
                }
            } else {
                p.ticked(i)
            };
            let detail = if i == 0 {
                p.summary()
            } else {
                n.detail.clone()
            };
            PrefItem {
                on: ticked == Ticked::All,
                value: if ticked == Ticked::Some { "some" } else { "" }.into(),
                chosen: n.depth as i32,
                action: match (n.list.is_some(), n.open) {
                    (true, _) => "",
                    (false, true) => "▾",
                    (false, false) => "▸",
                }
                .into(),
                ..item(&format!("import_pick:{i}"), TICK, &n.title, &detail)
            }
        })
        .collect()
}

/// Shows the import wizard's dialog, or hides it.
fn show_wizard(app: &AppWindow, w: Option<&WizardState>) {
    let g = app.global::<ImportWizard>();
    let Some((w, importer)) = w.and_then(|w| Some((w, importer(&w.importer)?))) else {
        g.set_open(false);
        return;
    };
    let title = importer.title();
    let step = match w.step {
        0 => format!("Find your {title} library"),
        1 => "Choose which lists come across".to_string(),
        _ => "Choose whose tags win when they differ".to_string(),
    };
    if w.only_lists {
        g.set_title(format!("{title} lists").into());
        g.set_step("Tick the lists to bring in. A folder's tick box does everything in it.".into());
    } else {
        g.set_title(format!("Import from {title}").into());
        g.set_step(format!("Step {} of 3 · {step}", w.step + 1).into());
    }
    g.set_items(ModelRc::new(VecModel::from(wizard_rows(
        importer.as_ref(),
        w,
    ))));
    g.set_next_label(
        if w.only_lists {
            "Save"
        } else if w.step < 2 {
            "Next"
        } else {
            "Import"
        }
        .into(),
    );
    g.set_can_next(w.database.is_some() && w.readable);
    g.set_can_back(w.step > 0 && !w.only_lists);
    g.set_open(true);
}

/// Opens the system's dialog for picking a folder or a file, on its own
/// thread; the path comes back through `tx`. macOS uses AppleScript's,
/// Windows its own Open dialog, Linux zenity's.
fn choose(id: &str, prompt: &str, folder: bool, tx: Sender<(String, PathBuf)>) {
    let id = id.to_string();
    open_dialog(prompt, folder, move |path| {
        let _ = tx.send((id, path));
    });
}

/// Opens the system's dialog for picking a file; `picked` gets the path on
/// the dialog's thread, unless it was cancelled.
pub fn choose_file(prompt: &str, picked: impl FnOnce(PathBuf) + Send + 'static) {
    open_dialog(prompt, false, picked);
}

/// Opens the system's dialog for picking a folder; `picked` gets the path
/// on the dialog's thread, unless it was cancelled.
pub fn choose_folder(prompt: &str, picked: impl FnOnce(PathBuf) + Send + 'static) {
    open_dialog(prompt, true, picked);
}

fn open_dialog(prompt: &str, folder: bool, picked: impl FnOnce(PathBuf) + Send + 'static) {
    // openDJ Lite on macOS: the sandbox's open panel, which also keeps
    // access to what is picked (osascript can't run in the sandbox).
    if crate::sandbox::PANEL {
        crate::sandbox::open_panel(prompt, folder, picked);
        return;
    }
    let prompt = prompt.to_string();
    std::thread::spawn(move || {
        if let Some(path) = system_dialog(&prompt, folder) {
            picked(path);
        }
    });
}

/// The path picked in the system's dialog, or `None` if it was cancelled.
#[cfg(windows)]
pub(crate) fn system_dialog(prompt: &str, folder: bool) -> Option<PathBuf> {
    let dialog = rfd::FileDialog::new().set_title(prompt);
    if folder {
        dialog.pick_folder()
    } else {
        dialog.pick_file()
    }
}

/// The path picked in the system's dialog, or `None` if it was cancelled.
#[cfg(not(windows))]
pub(crate) fn system_dialog(prompt: &str, folder: bool) -> Option<PathBuf> {
    let output = if cfg!(target_os = "macos") {
        let what = if folder { "folder" } else { "file" };
        std::process::Command::new("osascript")
            .arg("-e")
            .arg(format!(
                "POSIX path of (choose {what} with prompt {})",
                applescript_string(prompt)
            ))
            .output()
    } else {
        let mut cmd = std::process::Command::new("zenity");
        cmd.arg("--file-selection").arg(format!("--title={prompt}"));
        if folder {
            cmd.arg("--directory");
        }
        cmd.output()
    };
    match output {
        Ok(out) if out.status.success() => {
            let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
            (!path.is_empty()).then(|| PathBuf::from(path))
        }
        // Cancelled (error -128), or the script failed: say which.
        Ok(out) => {
            let err = String::from_utf8_lossy(&out.stderr);
            if !err.contains("-128") && !err.trim().is_empty() {
                eprintln!("file dialog failed: {}", err.trim());
            }
            None
        }
        Err(e) => {
            eprintln!("can't open a file dialog: {e}");
            None
        }
    }
}

/// `text` as an AppleScript string literal: quotes and backslashes
/// escaped, so a prompt naming "a list" doesn't end the string early.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn applescript_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        if c == '"' || c == '\\' {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('"');
    out
}

/// The channels an input can take from a device with `channels` of them:
/// each one for the microphone; each pair, then each one (mono), for an
/// auxiliary input.
pub(crate) fn channel_choices(role: InputRole, channels: u16) -> Vec<(u16, bool)> {
    let mut out = Vec::new();
    if role.can_be_stereo() {
        out.extend(
            (0..channels.saturating_sub(1))
                .step_by(2)
                .map(|c| (c, false)),
        );
    }
    out.extend((0..channels).map(|c| (c, true)));
    out
}

/// "Red" for "red".
fn capitalized(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    #[test]
    fn headings_in_sentence_case() {
        assert_eq!(super::sentence_case("NOW PLAYING FEED"), "Now playing feed");
        assert_eq!(super::sentence_case("MIDI CLOCK"), "MIDI clock");
        assert_eq!(super::sentence_case("Inbox"), "Inbox");
    }

    use super::*;
    use opendj_engine::plugins::Plugin;

    #[test]
    fn removing_an_auxiliary_input_moves_the_later_ones_up() {
        let aux = |n: usize, channel: u16| InputRoute {
            role: InputRole::AUXILIARIES[n - 1],
            device: "M4".into(),
            channel,
            mono: false,
        };
        let mut setup = AudioSetup {
            inputs: vec![aux(1, 0), aux(2, 2), aux(5, 4), aux(8, 6)],
            ..AudioSetup::default()
        };
        remove_aux(&mut setup, InputRole::Auxiliary2);
        let left: Vec<_> = setup
            .inputs
            .iter()
            .map(|r| (r.role.aux_number().unwrap(), r.channel))
            .collect();
        assert_eq!(left, [(1, 0), (4, 4), (7, 6)]);
        let recording: Vec<u8> = record_sources(&setup, &[])
            .iter()
            .map(|(v, _)| *v)
            .collect();
        assert_eq!(recording, [0, 1, 4, 7]);
    }

    #[test]
    fn recording_offers_the_mixer_channels_by_name() {
        let mut setup = AudioSetup {
            inputs: vec![
                InputRoute {
                    role: InputRole::AUXILIARIES[0],
                    device: "M4".into(),
                    channel: 0,
                    mono: false,
                },
                InputRoute {
                    role: InputRole::AUXILIARIES[2],
                    device: "iPhone".into(),
                    channel: 2,
                    mono: true,
                },
            ],
            ..AudioSetup::default()
        };
        let names = ["".to_string(), "".into(), "Vocals".into()];
        let labels = |setup: &AudioSetup| -> Vec<String> {
            record_sources(setup, &names)
                .into_iter()
                .map(|(_, l)| l)
                .collect()
        };
        assert_eq!(
            labels(&setup),
            ["Master mix", "Ch 1 · M4 1/2", "Vocals · iPhone 3"]
        );
        setup.external_mixer = true;
        assert_eq!(labels(&setup)[0], "All channels, as mixed");
    }

    #[test]
    fn applescript_prompt_keeps_quotes_inside() {
        assert_eq!(
            applescript_string(r#"Choose where to save "Late \ Set""#),
            r#""Choose where to save \"Late \\ Set\"""#
        );
    }

    #[test]
    fn auxiliary_inputs_offer_pairs_then_mono_channels() {
        assert_eq!(
            channel_choices(InputRole::Auxiliary2, 4),
            [
                (0, false),
                (2, false),
                (0, true),
                (1, true),
                (2, true),
                (3, true)
            ]
        );
        assert_eq!(channel_choices(InputRole::Auxiliary, 1), [(0, true)]);
        assert_eq!(
            channel_choices(InputRole::Microphone, 2),
            [(0, true), (1, true)]
        );
    }

    fn found(name: &str, vendor: &str, format: &'static str) -> Found {
        Found {
            key: format!("{format}:{name}"),
            name: name.into(),
            vendor: vendor.into(),
            format,
            plugin: Plugin::Au { id: name.into() },
            features: Vec::new(),
        }
    }

    #[test]
    fn plugins_are_grouped_by_maker_and_narrowed() {
        let list = vec![
            found("Pro-Q 3", "FabFilter", "VST3"),
            found("Pro-Q 3", "FabFilter", "CLAP"),
            found("Diva", "u-he", "CLAP"),
            found("Thing", "", "AU"),
            found("Saturn 2", "fabfilter", "AU"),
        ];
        assert_eq!(plugin_formats(&list), ["CLAP", "VST3", "AU"]);
        let all = plugin_groups(&list, &[], "");
        let makers: Vec<&str> = all.iter().map(|(m, _)| m.as_str()).collect();
        // A to Z whatever the case; a maker spelt two ways is one maker.
        assert_eq!(makers, ["FabFilter", "Other", "u-he"]);
        assert_eq!(all[0].1.len(), 3);
        let clap = plugin_groups(&list, &["CLAP".into()], "");
        assert_eq!(clap.iter().map(|(_, f)| f.len()).sum::<usize>(), 2);
        let searched = plugin_groups(&list, &[], "fab pro");
        assert_eq!(searched.len(), 1);
        assert_eq!(searched[0].1.len(), 2);
        assert_eq!(plugin_groups(&list, &[], "SATURN").len(), 1);
        assert!(plugin_groups(&list, &["AU".into()], "diva").is_empty());
    }

    #[test]
    fn rows_change_in_place() {
        let rows = ModelRc::new(VecModel::from(vec![
            item("a", NOTE, "A", ""),
            item("b", NOTE, "B", ""),
            item("c", NOTE, "C", ""),
        ]));
        let new = [item("a", NOTE, "A", ""), item("x", TICK, "X", "")];
        assert!(patch_rows(&rows, &new));
        let got: Vec<PrefItem> = slint::Model::iter(&rows).collect();
        assert_eq!(got, new);
        let other: ModelRc<PrefItem> = ModelRc::default();
        assert!(!patch_rows(&other, &new));
    }
}
