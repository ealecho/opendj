//! openDJ: the Slint UI wired to the control registry, the audio engine
//! and the GPU waveform renderer.

// No console window behind the app on Windows (debug builds keep it, for
// the log).
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use opendj_control::{ControlHandle, ControlRegistry};
use opendj_engine::cover::Cover;
use opendj_engine::key::Key;
use opendj_engine::scan::scan;
use opendj_engine::stems;
use opendj_engine::synth::SAMPLE_LIBRARY_SIZE;
use opendj_engine::vocals::Levels;
use opendj_engine::{
    deck_group, deck_outputs_split, default_output_device, effect_group, output_devices,
    sample_library, AudioEngine, AudioSetup, Role, Route, Source, Track, VisualPositions, Waveform,
    AVAILABLE_EFFECTS, COLOR_FX, EFFECTS_PER_UNIT, NUM_DECKS, NUM_HOTCUES, WAVEFORM_RATE,
};
use opendj_library::Library;
use opendj_plugins::source::{QueryKind, SourceQuery};
use opendj_waveform::{
    steady_grid, wgpu, Extras, Frame, GpuTrack, GridSection, KeyLabel, LiveLook, Mode, Palette,
    PhraseKind, ScopeBackdrop, TempoLabel, WaveformRenderer, WaveformView, GRID_SECTIONS,
    MAX_TEMPOS,
};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use smooth::{FrameStats, FrameTimer, SmoothClock};

// The built-in skin, compiled in its own crate (crates/ui) so that a change
// here doesn't recompile the generated UI.
use opendj_ui::*;

mod added_mappings;
mod analysis_queue;
mod app_menu;
mod appearance;
mod apple_music;
mod art;
mod arturia;
mod audio_plugins;
mod automix;
mod automix_order;
mod automix_phrases;
mod backup;
mod beat_counter;
mod broadcast;
mod browser;
mod controller_audio;
mod controller_editor;
mod cover_scan;
mod coverart;
mod deck_display;
mod deck_memory;
mod diagnostics;
mod dupe_scan;
mod edition;
mod file_drop;
mod files;
mod fm_algo;
mod frame_pace;
mod gallery;
mod graphics;
mod groove_box;
mod guitar;
mod hardware_synths;
mod inbox;
mod instrument_art;
mod instrument_knobs;
mod instrument_midi;
mod instrument_scope;
mod instrument_seq;
mod instrument_slots;
mod instruments;
mod karaoke_look;
mod keep_going;
mod knob_label;
mod lastfm;
mod layout_bands;
mod layouts;
mod light_edit;
mod links;
mod list_picker;
mod list_text;
mod live_trace;
mod lookup;
mod lrclib;
#[cfg(target_os = "macos")]
mod mac_menu;
#[cfg(target_os = "macos")]
mod mac_titlebar;
mod macro_lanes;
mod map_mode;
mod media_controls;
mod midi_clock;
mod mini_player;
mod mixcloud;
mod mixcloud_upload;
mod mixer_keeper;
mod mixer_picker;
mod msgpack;
mod nks;
mod now_playing;
mod now_playing_view;
mod osc;
mod osc_events;
mod paging;
mod plugin_display;
mod prefs;
mod prep_click;
mod presets;
mod put_back;
mod quality;
mod quick_search;
mod quit_prompt;
mod remote;
mod remote_deck;
mod room_eq;
mod sample_store;
mod sampler;
mod sandbox;
mod scrobble;
mod secondary_click;
mod session;
mod session_decks;
mod session_faces;
mod settings;
mod shortcuts;
mod shutdown;
mod single_instance;
mod skin_fonts;
mod skin_icons;
mod skins;
mod sleep_timer;
mod smooth;
mod sound_scan;
mod soundcloud;
mod sources;
mod splash;
mod spotify;
mod stem_levels;
mod step_lanes;
mod storage;
mod stores;
mod stream_cache;
mod tidal;
mod tour;
mod track_end;
mod transport;
mod tree_navigation;
mod tutorials;
mod ui_font;
mod ui_load;
mod ui_scale;
mod update;
mod usage;
mod vinyl;
mod vocal_pass;
mod wall_clock;
mod wave_look;
mod wave_quality;
mod wave_samples;
mod waveform_height;
mod waveform_zoom;
mod waves;
use deck_display::*;

/// Fills the master and headphone output menus and switches devices when
/// one is picked. The menus list the devices as last scanned (see
/// [`opendj_engine::scan_devices`]): opening one loads no driver, and
/// looks at the system's own devices again in the background.
/// The settings page's output table: shows the routes in use and applies
/// changes to them.
fn install_audio_settings(app: &AppWindow, engine: Rc<AudioEngine>) {
    let devices = Rc::new(RefCell::new(output_devices()));
    let default_device = Rc::new(RefCell::new(default_output_device()));
    // Kept between updates and changed row by row: replacing a list would
    // rebuild its rows and close a menu that is opening.
    let rows_model: Rc<VecModel<OutputRow>> = Default::default();
    let names_model: Rc<VecModel<SharedString>> = Default::default();
    // With an external mixer: a fixed row for each of EXTERNAL_ROLES, and
    // their device list, which starts with None.
    let fixed_model: Rc<VecModel<OutputRow>> = Default::default();
    let fixed_names_model: Rc<VecModel<SharedString>> = Default::default();
    {
        let g = app.global::<AudioSettings>();
        g.set_rows(ModelRc::from(rows_model.clone()));
        g.set_devices(ModelRc::from(names_model.clone()));
        g.set_fixed_rows(ModelRc::from(fixed_model.clone()));
        g.set_fixed_devices(ModelRc::from(fixed_names_model.clone()));
    }
    let show = {
        let app = app.as_weak();
        let default_device = default_device.clone();
        let engine = engine.clone();
        let devices = devices.clone();
        move || {
            let setup = settings::audio_setup();
            let devices = devices.borrow();
            let default_channels = default_device
                .borrow()
                .as_ref()
                .and_then(|name| devices.iter().find(|d| d.name == *name))
                .map_or(2, |d| d.channels);
            let status = engine.route_status();
            if let Some(app) = app.upgrade() {
                let g = app.global::<AudioSettings>();
                g.set_booth(setup.routes.iter().any(|r| r.role == Role::Booth));
                g.set_external(setup.external_mixer);
            }
            let channels_of = |device: &str| {
                if device.is_empty() {
                    default_channels
                } else {
                    devices
                        .iter()
                        .find(|d| d.name == device)
                        .map_or(2, |d| d.channels)
                }
            };
            let pair_names = |pairs: u16| {
                ModelRc::new(VecModel::from(
                    (0..pairs)
                        .map(|p| SharedString::from(format!("ch {}-{}", 2 * p + 1, 2 * p + 2)))
                        .collect::<Vec<_>>(),
                ))
            };
            let fixed: Vec<OutputRow> = EXTERNAL_ROLES
                .iter()
                .map(|&(role, name)| {
                    let at = setup.routes.iter().position(|r| r.role == role);
                    let Some(at) = at else {
                        return OutputRow {
                            role: Role::ALL.iter().position(|&x| x == role).unwrap_or(0) as i32,
                            name: name.into(),
                            device: 0,
                            device_name: "None".into(),
                            pair: 0,
                            pairs: pair_names(1),
                            single: true,
                            status: SharedString::new(),
                            ok: true,
                        };
                    };
                    let r = &setup.routes[at];
                    let found = devices.iter().position(|d| d.name == r.device);
                    let pairs = (channels_of(&r.device) / 2).max(1).max(r.pair + 1);
                    let status = status.get(at).cloned().unwrap_or_default();
                    OutputRow {
                        role: Role::ALL.iter().position(|&x| x == role).unwrap_or(0) as i32,
                        name: name.into(),
                        device: if r.device.is_empty() {
                            1
                        } else {
                            found.map_or(-1, |k| k as i32 + 2)
                        },
                        device_name: if r.device.is_empty() {
                            "System default".into()
                        } else if found.is_some() {
                            r.device.as_str().into()
                        } else {
                            format!("{} (not connected)", r.device).into()
                        },
                        pair: r.pair as i32,
                        pairs: pair_names(pairs),
                        single: pairs <= 1,
                        ok: status.starts_with(|c: char| c.is_ascii_digit()),
                        status: status.into(),
                    }
                })
                .collect();
            update_rows(&fixed_model, fixed);
            let fixed_names: Vec<SharedString> = ["None", "System default"]
                .into_iter()
                .map(String::from)
                .chain(devices.iter().map(|d| d.name.clone()))
                .map(Into::into)
                .collect();
            if fixed_names_model.iter().ne(fixed_names.iter().cloned()) {
                fixed_names_model.set_vec(fixed_names);
            }
            let rows: Vec<OutputRow> = setup
                .routes
                .iter()
                .enumerate()
                .map(|(i, r)| {
                    let found = devices.iter().position(|d| d.name == r.device);
                    let channels = if r.device.is_empty() {
                        default_channels
                    } else {
                        found.map_or(2, |k| devices[k].channels)
                    };
                    let pairs = (channels / 2).max(1).max(r.pair + 1);
                    let status = status.get(i).cloned().unwrap_or_default();
                    OutputRow {
                        role: Role::ALL.iter().position(|&x| x == r.role).unwrap_or(0) as i32,
                        name: SharedString::new(),
                        single: pairs <= 1 && r.pair == 0,
                        device: if r.device.is_empty() {
                            0
                        } else {
                            found.map_or(-1, |k| k as i32 + 1)
                        },
                        device_name: if r.device.is_empty() {
                            "System default".into()
                        } else if found.is_some() {
                            r.device.as_str().into()
                        } else {
                            format!("{} (not connected)", r.device).into()
                        },
                        pair: r.pair as i32,
                        pairs: ModelRc::new(VecModel::from(
                            (0..pairs)
                                .map(|p| {
                                    SharedString::from(format!("{} & {}", 2 * p + 1, 2 * p + 2))
                                })
                                .collect::<Vec<_>>(),
                        )),
                        ok: status.starts_with(|c: char| c.is_ascii_digit()),
                        status: status.into(),
                    }
                })
                .collect();
            let names: Vec<SharedString> = std::iter::once("System default".to_string())
                .chain(devices.iter().map(|d| d.name.clone()))
                .map(Into::into)
                .collect();
            if names_model.iter().ne(names.iter().cloned()) {
                names_model.set_vec(names);
            }
            update_rows(&rows_model, rows);
        }
    };
    show();
    let show = Rc::new(show);
    let g = app.global::<AudioSettings>();
    g.on_refresh({
        let devices = devices.clone();
        let show = show.clone();
        let default_device = default_device.clone();
        move || {
            *devices.borrow_mut() = output_devices();
            *default_device.borrow_mut() = default_output_device();
            show();
            // A device menu opening (or Settings › Audio): the system's
            // devices are looked at again in the background, so one plugged
            // in since start-up shows up moments later. No ASIO driver is
            // loaded, and a scan moments ago isn't repeated.
            opendj_engine::rescan_devices(opendj_engine::DeviceScan::System);
        }
    });
    let change = {
        let show = show.clone();
        let app = app.as_weak();
        move |edit: &dyn Fn(&mut AudioSetup)| {
            let mut setup = settings::audio_setup();
            // The deck output rows under the table come and go with them.
            let taps = |s: &AudioSetup| {
                (
                    s.routes.iter().any(|r| r.role.is_tap()),
                    deck_outputs_split(s),
                )
            };
            let before = taps(&setup);
            edit(&mut setup);
            settings::set_audio_setup(&setup);
            engine.set_outputs(&setup);
            show();
            if taps(&setup) != before {
                if let Some(app) = app.upgrade() {
                    app.global::<Preferences>().invoke_changed();
                }
            }
        }
    };
    let change = Rc::new(change);
    g.on_set_role({
        let change = change.clone();
        move |row, role| {
            change(&|s| {
                if let (Some(r), Some(&role)) =
                    (s.routes.get_mut(row as usize), Role::ALL.get(role as usize))
                {
                    r.role = role;
                }
            })
        }
    });
    g.on_set_device({
        let change = change.clone();
        let devices = devices.clone();
        let default_device = default_device.clone();
        move |row, device| {
            let name = match device {
                0 => String::new(),
                d => devices
                    .borrow()
                    .get(d as usize - 1)
                    .map(|d| d.name.clone())
                    .unwrap_or_default(),
            };
            // Channels of the device called `name` ("" the default), 2 when
            // unknown.
            let channels = |name: &str| {
                let default = default_device.borrow();
                let name = if name.is_empty() {
                    default.as_deref().unwrap_or_default()
                } else {
                    name
                };
                devices
                    .borrow()
                    .iter()
                    .find(|d| d.name == name)
                    .map_or(2, |d| d.channels)
            };
            change(&|s| move_to_device(s, row as usize, &name, channels(&name)))
        }
    });
    g.on_set_pair({
        let change = change.clone();
        move |row, pair| {
            change(&|s| {
                if let Some(r) = s.routes.get_mut(row as usize) {
                    r.pair = pair.max(0) as u16;
                }
            })
        }
    });
    g.on_remove({
        let change = change.clone();
        move |row| {
            change(&|s| {
                if (row as usize) < s.routes.len() {
                    s.routes.remove(row as usize);
                }
            })
        }
    });
    g.on_set_fixed_device({
        let change = change.clone();
        let devices = devices.clone();
        move |row, device| {
            let Some(&(role, _)) = EXTERNAL_ROLES.get(row as usize) else {
                return;
            };
            let name = match device {
                0 => None,
                1 => Some(String::new()),
                d => devices.borrow().get(d as usize - 2).map(|d| d.name.clone()),
            };
            change(&|s| {
                let Some(name) = &name else {
                    s.routes.retain(|r| r.role != role);
                    return;
                };
                // The first pair no other output on the device plays on.
                let taken = |p: u16| {
                    s.routes
                        .iter()
                        .any(|r| r.role != role && s.in_use(r) && r.device == *name && r.pair == p)
                };
                let pair = (0..32).find(|&p| !taken(p)).unwrap_or(0);
                match s.routes.iter_mut().find(|r| r.role == role) {
                    Some(r) => {
                        r.device = name.clone();
                        r.pair = pair;
                    }
                    None => s.routes.push(Route {
                        role,
                        device: name.clone(),
                        pair,
                    }),
                }
            })
        }
    });
    g.on_set_fixed_pair({
        let change = change.clone();
        move |row, pair| {
            let Some(&(role, _)) = EXTERNAL_ROLES.get(row as usize) else {
                return;
            };
            change(&|s| {
                if let Some(r) = s.routes.iter_mut().find(|r| r.role == role) {
                    r.pair = pair.max(0) as u16;
                }
            })
        }
    });
    g.on_add(move || {
        let devices = devices.clone();
        change(&|s| {
            // The first mix not routed yet, on the first route's device, on
            // the first pair it leaves free.
            let role = Role::ALL
                .into_iter()
                .find(|role| s.routes.iter().all(|r| r.role != *role))
                .unwrap_or(Role::Booth);
            let device = s
                .routes
                .first()
                .map(|r| r.device.clone())
                .unwrap_or_default();
            let channels = devices
                .borrow()
                .iter()
                .find(|d| d.name == device)
                .map_or(2, |d| d.channels);
            let pair = (0..(channels / 2).max(1))
                .find(|p| !s.routes.iter().any(|r| r.device == device && r.pair == *p))
                .unwrap_or(0);
            s.routes.push(Route { role, device, pair });
        })
    });
}

/// Moves output `row` of `s` to `device` (with `channels` channels), on the
/// first pair no other output plays there: a controller's headphones row
/// lands on its second pair, not on top of the master. Moving the master
/// to a device with a pair to spare takes the headphones along when they
/// were on the master's old device, as a DJ plugging in a controller
/// expects its headphone socket to play the cue.
fn move_to_device(s: &mut AudioSetup, row: usize, device: &str, channels: u16) {
    let Some(old) = s.routes.get(row).map(|r| (r.role, r.device.clone())) else {
        return;
    };
    let pairs = (channels / 2).max(1);
    let free_pair = |s: &AudioSetup, skip: &[usize]| {
        (0..pairs).find(|&p| {
            !s.routes.iter().enumerate().any(|(i, r)| {
                !skip.contains(&i) && s.in_use(r) && r.device == device && r.pair == p
            })
        })
    };
    let pair = free_pair(s, &[row]).unwrap_or(0);
    s.routes[row].device = device.to_string();
    s.routes[row].pair = pair;
    if old.0 != Role::Master || old.1 == device {
        return;
    }
    let follows: Vec<usize> = s
        .routes
        .iter()
        .enumerate()
        .filter(|(_, r)| r.role == Role::Headphones && r.device == old.1)
        .map(|(i, _)| i)
        .collect();
    for i in follows {
        if let Some(p) = free_pair(s, &[i]) {
            s.routes[i].device = device.to_string();
            s.routes[i].pair = p;
        }
    }
}

/// `cover` cropped to a square in the middle and scaled to `size` pixels,
/// as a JPEG for a controller's screen; empty if it can't be made.
fn cover_jpeg(cover: &opendj_engine::cover::Cover, size: u32) -> Vec<u8> {
    use image::{imageops, ImageBuffer, Rgba};
    let Some(img) =
        ImageBuffer::<Rgba<u8>, _>::from_raw(cover.width, cover.height, cover.rgba.clone())
    else {
        return Vec::new();
    };
    let side = cover.width.min(cover.height);
    if side == 0 || size == 0 {
        return Vec::new();
    }
    let square = imageops::crop_imm(
        &img,
        (cover.width - side) / 2,
        (cover.height - side) / 2,
        side,
        side,
    )
    .to_image();
    let scaled = imageops::resize(&square, size, size, imageops::FilterType::Triangle);
    let rgb = image::DynamicImage::ImageRgba8(scaled).to_rgb8();
    let mut out = Vec::new();
    let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 75);
    match rgb.write_with_encoder(encoder) {
        Ok(()) => out,
        Err(_) => Vec::new(),
    }
}

/// The rows Settings › Audio shows with an external mixer, in order.
const EXTERNAL_ROLES: [(Role, &str); 6] = [
    (Role::Deck1, "Deck 1"),
    (Role::Deck2, "Deck 2"),
    (Role::Deck3, "Deck 3"),
    (Role::Deck4, "Deck 4"),
    (Role::Headphones, "Headphones"),
    (Role::Sampler, "Sampler"),
];

/// Puts `rows` in `model`, changing only the rows that differ: replacing
/// the list would rebuild its rows and close a menu that is opening.
fn update_rows(model: &VecModel<OutputRow>, rows: Vec<OutputRow>) {
    if model.row_count() != rows.len() {
        model.set_vec(rows);
        return;
    }
    for (i, row) in rows.into_iter().enumerate() {
        let old = model.row_data(i).unwrap();
        let same = old.role == row.role
            && old.name == row.name
            && old.device == row.device
            && old.device_name == row.device_name
            && old.pair == row.pair
            && old.single == row.single
            && old.status == row.status
            && old.ok == row.ok
            && old.pairs.iter().eq(row.pairs.iter());
        if !same {
            model.set_row_data(i, row);
        }
    }
}

/// The top bar's height in points, as in main.slint; the macOS title bar
/// is made this tall.
#[cfg(target_os = "macos")]
const TOP_BAR_HEIGHT: f64 = 52.0;

/// The 4-Deck layout's value of `layout` (0 is 2-Deck, 1 Player).
const FOUR_DECK_LAYOUT: i32 = 2;
/// Deck 1 alone, for preparing tracks (prep.slint).
pub(crate) const PREP_LAYOUT: i32 = 3;
/// The Player layout's value of `layout`: one bar over Automix.
const PLAYER_LAYOUT: i32 = 1;
/// Behind the Player bar's overview: the bar's own colour (Theme.panel),
/// so the waveform sits on the bar rather than in a black box.
const PLAYER_OVERVIEW_BACKGROUND: [f32; 4] = [0.102, 0.102, 0.110, 1.0];
/// Whether the Prep layout is offered (the layout menu's chooser, the Cues and
/// Checklist tabs, the checklist settings). Offered from v0.6, switched off at
/// first: the DJ switches it on in the layout menu.
pub(crate) const PREP_OFFERED: bool = true;
/// 2-Deck Basic, the lighter two-deck layout (lite.slint): no jogs or tempo
/// faders, the pads and loop in a bar under the decks.
pub(crate) const LITE_LAYOUT: i32 = 4;
/// Whether 2-Deck Basic is offered. Hidden for now while the two-deck
/// layouts are redone: the code stays, the menu, its chooser and
/// controllers leave it out, and a saved 2-Deck Basic opens 2-Deck.
pub(crate) const LITE_OFFERED: bool = false;
/// The last layout the menu and controllers can pick.
const LAST_LAYOUT: i32 = LITE_LAYOUT;

/// Whether `layout` is one the menu and controllers offer: Prep and
/// 2-Deck Basic only while they are offered.
fn layout_offered(layout: i32) -> bool {
    (0..=LAST_LAYOUT).contains(&layout)
        && (layout != PREP_LAYOUT || PREP_OFFERED)
        && (layout != LITE_LAYOUT || LITE_OFFERED)
}

/// The instrument slot (0 for `[Instrument1]`) a deck playing
/// `[ChannelN],live_input` `live` shows: 3, then 12 to 14 (1 + the engine's
/// input).
fn instrument_slot(live: f64) -> Option<usize> {
    [3.0, 12.0, 13.0, 14.0]
        .iter()
        .position(|&v| v == live.round())
}
/// Each deck's colour (Theme.deck1 to deck4 in theme.slint), as RGBA, for
/// the marks on a live deck's waveform.
const DECK_COLORS: [[f32; 4]; NUM_DECKS] = [
    [0.039, 0.518, 1.0, 1.0],
    [1.0, 0.271, 0.227, 1.0],
    [0.188, 0.820, 0.345, 1.0],
    [1.0, 0.839, 0.039, 1.0],
];

/// The Mixer strips' palette (StripColors.palette in deck_state.slint), as sRGB:
/// an instrument's own color is a place in it.
const STRIP_PALETTE: [u32; 16] = [
    0xff6b5e, 0xff9f0a, 0xffd60a, 0x30d158, 0x64d2ff, 0x5e5ce6, 0xbf5af2, 0xff375f, 0xff8fab,
    0xc9a27e, 0xb4e05a, 0x63e6be, 0x7cc4ff, 0xb69cff, 0xff7ae1, 0x98989d,
];

/// A place in [`STRIP_PALETTE`] as RGBA from 0 to 1 (wrapping, as the
/// palette does).
fn strip_color(index: i32) -> [f32; 4] {
    let hex = STRIP_PALETTE[index.rem_euclid(16) as usize];
    let c = |shift: u32| ((hex >> shift) & 0xff) as f32 / 255.0;
    [c(16), c(8), c(0), 1.0]
}

/// Seconds shown across a live deck's scrolling waveform (an input, an
/// instrument, the Groove Box), whose trace keeps about this much. Track
/// decks follow the shared zoom (waveform_zoom.rs), which starts here too.
const VISIBLE_SECONDS: f64 = waveform_zoom::DEFAULT_SECONDS;

/// Opens the window filling the screen when its preferred size (1680 x 1050
/// in main.slint) doesn't fit, as on a 1512 x 982 MacBook: left at that
/// size it would run off the bottom of the screen, under the Dock. Maximized
/// keeps clear of the menu bar and the Dock or taskbar.
fn fit_to_screen(app: &AppWindow) {
    use slint::winit_030::WinitWindowAccessor;
    app.window().with_winit_window(|w| {
        let Some(monitor) = w.current_monitor() else {
            return;
        };
        let screen = monitor.size().to_logical::<f64>(monitor.scale_factor());
        let window = w.outer_size().to_logical::<f64>(w.scale_factor());
        // Room for the menu bar and the Dock or taskbar.
        if window.width > screen.width || window.height > screen.height - 80.0 {
            w.set_maximized(true);
        }
    });
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--list-controls") {
        list_controls();
        return;
    }
    // `opendj skin validate …`: checks a skin, needs no library or window.
    if std::env::args().nth(1).as_deref() == Some("skin") {
        let args: Vec<String> = std::env::args().skip(2).collect();
        std::process::exit(skins::command(&args));
    }
    // `opendj search …`, `opendj mcp`: library commands, run headless
    // before the single-instance check, so they work beside a running app.
    if let Some(command) = std::env::args()
        .nth(1)
        .filter(|a| !edition::LITE && opendj_mcp::is_command(a))
    {
        std::process::exit(library_command(&command));
    }
    // Before the log opens: a second openDJ would start a new log over the
    // running one's, then fight it for the audio interface.
    // `opendj://skin/…` links wait in the inbox for the running openDJ.
    if !links::early() || !single_instance::check() {
        return;
    }
    diagnostics::install();
    // Picked before the window opens, from what happened last time.
    let graphics = Rc::new(graphics::choose(settings::config_dir().as_deref()));
    if let Err(e) = run(graphics.clone()) {
        diagnostics::startup_failed(&e, graphics.pending(), graphics.drawn());
        std::process::exit(1);
    }
}

/// Runs a library command from [`opendj_mcp`] and returns its exit code.
fn library_command(command: &str) -> i32 {
    // A release build on Windows has no console of its own; print into the
    // terminal that started it, unless output already goes to a pipe (an
    // assistant running `opendj mcp`).
    #[cfg(windows)]
    if command != "mcp" {
        use windows_sys::Win32::System::Console::{
            AttachConsole, GetStdHandle, ATTACH_PARENT_PROCESS, STD_OUTPUT_HANDLE,
        };
        // SAFETY: plain system calls on this process's own handles.
        unsafe {
            let out = GetStdHandle(STD_OUTPUT_HANDLE);
            if out.is_null() || out == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
                AttachConsole(ATTACH_PARENT_PROCESS);
            }
        }
    }
    #[cfg(not(windows))]
    let _ = command;
    let Some(dir) = settings::config_dir() else {
        eprintln!("Can't find openDJ's settings folder");
        return 1;
    };
    let config = opendj_mcp::Config {
        library: opendj_library::default_path(&dir),
        marker: Some(opendj_mcp::change_marker(&dir)),
    };
    prefs::apply_analysis_cache_settings();
    let args: Vec<String> = std::env::args().skip(1).collect();
    opendj_mcp::cli::run(&args, &config)
}

fn run(graphics: Rc<graphics::Choice>) -> Result<(), Box<dyn std::error::Error>> {
    // openDJ Lite: the folders picked in earlier runs, readable again.
    sandbox::open_saved();
    // Before any thread starts: Beat This! takes a few cores, not all.
    opendj_engine::background::configure();
    // Windows wakes sleeping threads only every 15.6 ms unless asked for
    // 1 ms: the controller threads' 1 kHz scratch filter and their timers
    // need it, or a jog is heard in 16 ms steps.
    #[cfg(windows)]
    // SAFETY: a plain system call; it lasts until the process ends.
    unsafe {
        windows_sys::Win32::Media::timeBeginPeriod(1);
    }
    // The graphics, first: with no GPU this may set an environment
    // variable, which is only safe before other threads start.
    graphics.select(|| {
        let backend = slint::BackendSelector::new();
        // On macOS the app draws under a hidden title bar: only
        // the traffic lights stay, over the top bar.
        #[cfg(target_os = "macos")]
        let backend = backend.with_winit_window_attributes_hook(|attributes| {
            use slint::winit_030::winit::platform::macos::WindowAttributesExtMacOS;
            attributes
                .with_titlebar_transparent(true)
                .with_title_hidden(true)
                .with_fullsize_content_view(true)
        });
        backend
    })?;
    // The audio devices, found while the window gets ready and before any
    // output opens: listing ASIO devices loads each installed driver in
    // turn, which takes a while and can cut off a Windows Audio stream
    // already playing through the same interface. Settings and the menus
    // read what this finds.
    let device_scan = std::thread::Builder::new()
        .name("opendj-device-scan".into())
        .spawn(|| opendj_engine::scan_devices(opendj_engine::DeviceScan::All));
    // A restore picked in Settings goes in before anything reads the
    // settings or opens the library.
    let restored =
        settings::config_dir().and_then(|d| backup::apply_pending(&d, backup::folder().as_deref()));
    // Before anything is saved: no settings yet means a first start, which
    // gets the guided tour.
    let first_run = settings::load().as_object().is_none_or(|m| m.is_empty());
    // Wayland and X11 match the window to app.opendj.openDJ.desktop by
    // this, for the dock icon and name.
    let _ = slint::set_xdg_app_id("app.opendj.openDJ");
    // San Francisco on macOS; registered before any window.
    let ui_family = ui_font::install();
    if let Some(family) = ui_family {
        skin_fonts::set_default_ui(family);
    }
    // The splash screen, from here until the main window is up (once the
    // fonts are in, so it draws in the interface's font).
    let splash = splash::Splash::open(graphics.on_wayland());

    let registry = ControlRegistry::new();
    // Not found yet (or the thread didn't start), the device lists are
    // scanned the first time they are read instead.
    splash::step(&splash, "Finding audio devices", "", 0.05);
    if let Ok(scan) = device_scan {
        let _ = scan.join();
    }
    splash::step(&splash, "Starting audio", "", 0.2);
    let engine = Rc::new(AudioEngine::start(
        registry.clone(),
        &settings::audio_setup(),
    ));
    engine.recorder().configure(settings::recording());
    midi_clock::install(engine.midi_clock(), &registry);
    let recorder = engine.recorder().clone();
    let broadcast = broadcast::Broadcast::start(&registry, &engine);
    // The saved library, with the tracks it had last time; the built-in
    // samples until there is anything in it.
    splash::step(&splash, "Opening the library", "", 0.35);
    let library_path = settings::config_dir().map(|d| opendj_library::default_path(&d));
    let db = library_path
        .as_deref()
        .and_then(|p| match Library::open(p) {
            Ok(db) => Some(db),
            Err(e) => {
                eprintln!("can't open the library at {}: {e}", p.display());
                None
            }
        });
    if let Some(db) = &db {
        // Tag groups made from the old numbered fields take their names.
        if let Err(e) = db.name_migrated_tag_groups(&settings::old_tag_field_names()) {
            eprintln!("can't name the tag groups: {e}");
        }
        settings::publish_tag_groups(db);
    }
    // Every saved track shows as there at first: checking each file waits on
    // a sleeping, slow or network drive, so the window opens first and the
    // browser marks the missing ones once a background check is done.
    let saved: Vec<Arc<Track>> = db
        .as_ref()
        .and_then(|db| db.all_tracks(|_| true).ok())
        .unwrap_or_default()
        .into_iter()
        .map(Arc::new)
        .collect();
    let samples = saved.is_empty();
    let tracks_found = if samples {
        String::new()
    } else {
        splash::tracks(saved.len())
    };
    splash::step(&splash, "Building the window", &tracks_found, 0.55);
    let library = if samples { sample_library() } else { saved };
    let app = AppWindow::new()?;
    {
        use slint::winit_030::{EventResult, WinitWindowAccessor};
        #[cfg(target_os = "macos")]
        app.set_traffic_light_inset(76.0);
        // Audio files dragged in from Finder or a file manager load on the
        // deck they're dropped on.
        let file_drop = file_drop::FileDrop::new(&app);
        // An image dropped on a deck playing an instrument becomes its art.
        let dropped = file_drop.files();
        instrument_art::install(&app, move || std::mem::take(&mut *dropped.borrow_mut()));
        // openDJ Lite hides what its sandbox can't run (no remote, mic or
        // Link in the top bar and MASTER panel).
        app.global::<Edition>().set_lite(edition::LITE);
        // Dark, Light or Match system, as last picked, in the skin chosen
        // for it.
        skins::install();
        appearance::install(&app);
        skins::install_ui(&app);
        links::install(&app);
        list_text::install(&app);
        let theme_app = app.as_weak();
        // Control-click opens right-click menus on a Mac.
        let mut control_click = secondary_click::ControlClick::default();
        app.window().on_winit_window_event(move |window, event| {
            file_drop.window_event(window, event);
            if control_click.window_event(window, event) == EventResult::PreventDefault {
                return EventResult::PreventDefault;
            }
            // Moved to a screen with another scale: the interface scale
            // goes back on top of it.
            if let slint::winit_030::winit::event::WindowEvent::ScaleFactorChanged { .. } = event {
                if let Some(app) = theme_app.upgrade() {
                    ui_scale::screen_changed(&app);
                }
            }
            // Back in front: a skin edited meanwhile shows.
            if let slint::winit_030::winit::event::WindowEvent::Focused(true) = event {
                if let Some(app) = theme_app.upgrade() {
                    skins::focus_gained(&app);
                }
            }
            if let slint::winit_030::winit::event::WindowEvent::ThemeChanged(theme) = event {
                if let Some(app) = theme_app.upgrade() {
                    appearance::system_changed(&app, *theme);
                }
            }
            // The traffic lights, centred in the top bar after anything that
            // might have moved them back.
            #[cfg(target_os = "macos")]
            {
                use slint::winit_030::winit::event::WindowEvent;
                if !matches!(
                    event,
                    WindowEvent::CursorMoved { .. } | WindowEvent::RedrawRequested
                ) {
                    window.with_winit_window(|w| {
                        mac_titlebar::center_traffic_lights(w, TOP_BAR_HEIGHT)
                    });
                }
            }
            EventResult::Propagate
        });
    }
    // 2-Deck, Player, 4-Deck, Prep or 2-Deck Basic, as last picked.
    app.global::<PrepUi>().set_offered(PREP_OFFERED);
    // A layout no longer offered (Prep or 2-Deck Basic, while hidden) opens
    // 2-Deck.
    let layout = settings::number("layout", 0.0) as i32;
    app.set_layout(if layout_offered(layout) { layout } else { 0 });
    // `[Skin],layout` lets controllers and the tour set it by number: 0
    // 2-Deck, 1 Player, 2 4-Deck, 3 Prep, 4 2-Deck Basic. Pressed as a
    // toggle, it goes between 2-Deck and Player.
    let layout_control = registry.create(
        "[Skin]",
        "layout",
        app.get_layout() as f64,
        0.0,
        LAST_LAYOUT as f64,
        opendj_control::Behavior::Toggle,
    );
    // VIEW (the DDJ-FLX4's SHIFT + right LOAD): the next of the DJ's
    // layouts (layouts.rs), round to the first.
    let layout_next = registry.push("[Skin]", "layout_next");
    // The deck 3 and 4 switches for two-deck controllers (see
    // opendj_controllers::LAYER_KEYS): clicking a strip's deck number in
    // 4-Deck moves that side over. Outside 4-Deck they go back to decks 1
    // and 2, which are the ones showing.
    let layers =
        opendj_controllers::LAYER_KEYS.map(|k| registry.toggle(opendj_controllers::LAYER_GROUP, k));
    let reset_layers = move |layout: i32| {
        if layout != FOUR_DECK_LAYOUT {
            layers.iter().for_each(|l| l.set_bool(false));
        }
    };
    reset_layers(app.get_layout());
    // The large waveforms, shown or hidden from the top bar.
    app.set_waveforms_visible(settings::flag("waveforms_visible", true));
    app.on_waveforms_visible_changed(|on| {
        settings::set("waveforms_visible", serde_json::json!(on))
    });
    // The FX bar, likewise.
    app.set_fx_bar_visible(settings::flag("fx_bar_visible", true));
    app.on_fx_bar_visible_changed(|on| settings::set("fx_bar_visible", serde_json::json!(on)));
    // The pad grid in the decks (the PADS button), likewise.
    app.set_pads_visible(settings::flag("pads_visible", true));
    app.on_pads_visible_changed(|on| settings::set("pads_visible", serde_json::json!(on)));
    app.set_jogs_visible(settings::flag("lite_jogs", false));
    app.on_jogs_visible_changed(|on| settings::set("lite_jogs", serde_json::json!(on)));
    // The Groove Boxes: their kits' names, and what they held last time,
    // saved again as it changes.
    groove_box::install(&app);
    instruments::install(&app);
    session::install(&app, engine.clone(), registry.clone());
    mixer_picker::install(&app, engine.clone());
    presets::install(&app, engine.clone(), registry.clone());
    instrument_knobs::install(&app, engine.clone());
    let _hardware_synths = hardware_synths::install(&app, engine.clone(), registry.clone());
    guitar::install(&app, engine.clone(), registry.clone());
    fm_algo::install(&app);
    let _preset_keys = presets::follow_controllers(&app);
    instrument_seq::install(&app, registry.clone());
    let groove_keeper = RefCell::new(groove_box::Keeper::new(&registry));
    // The Mixer's channels as they were left, saved again as they change.
    let mixer_keeper = RefCell::new(mixer_keeper::Keeper::new(&registry));
    // The large waveforms' zoom, from the window and controllers.
    let _zoom_timer = waveform_zoom::install(&app, &registry);
    // How tall they are, per layout, likewise.
    let _height_timer = waveform_height::install(&app, &registry);
    let groove_timer = slint::Timer::default();
    {
        let app = app.as_weak();
        groove_timer.start(
            slint::TimerMode::Repeated,
            Duration::from_millis(500),
            move || {
                groove_keeper.borrow_mut().tick();
                mixer_keeper.borrow_mut().tick();
                // Each deck's preset name, as decks change what they play.
                if let Some(app) = app.upgrade() {
                    presets::show(&app);
                }
            },
        );
    }
    // The beat counter in the deck headers: off, beats, or beats and
    // phrases, picked in Settings › Decks.
    {
        let counter = app.global::<BeatCounter>();
        counter.set_mode(beat_counter_mode());
        counter.set_phase_meter(settings::flag("phase_meter", false));
        track_end::load();
        quit_prompt::load();
        wave_look::load();
        wave_quality::load();
        wave_look::install(&app);
        let app_weak = app.as_weak();
        vocal_pass::start(move || {
            let _ = app_weak.upgrade_in_event_loop(|app| app.window().request_redraw());
        });
        let app_weak = app.as_weak();
        stem_levels::start(move || {
            let _ = app_weak.upgrade_in_event_loop(|app| app.window().request_redraw());
        });
        counter.set_decks(ModelRc::new(VecModel::from(vec![
            BeatCount::default();
            NUM_DECKS
        ])));
    }
    {
        use slint::winit_030::WinitWindowAccessor;
        let weak = app.as_weak();
        app.on_drag_window(move || {
            if let Some(app) = weak.upgrade() {
                app.window().with_winit_window(|w| w.drag_window().ok());
            }
        });
        let weak = app.as_weak();
        app.on_zoom_window(move || {
            if let Some(app) = weak.upgrade() {
                app.window()
                    .with_winit_window(|w| w.set_maximized(!w.is_maximized()));
            }
        });
    }
    // The interface and numbers fonts: the skin's, else openDJ's own.
    skin_fonts::paint(&app.global::<Theme>());
    install_audio_settings(&app, engine.clone());

    let controls_version = bind_controls(&app, registry.clone());
    app.global::<EffectList>()
        .set_names(ModelRc::new(VecModel::from(
            AVAILABLE_EFFECTS
                .iter()
                .map(|&n| SharedString::from(n))
                .collect::<Vec<_>>(),
        )));
    app.global::<EffectList>()
        .set_color_fx(ModelRc::new(VecModel::from(
            COLOR_FX
                .iter()
                .map(|&n| SharedString::from(n))
                .collect::<Vec<_>>(),
        )));
    app.global::<EffectList>()
        .set_mic_unit(opendj_engine::MIC_FX_UNIT as i32);
    app.global::<EffectList>()
        .set_builtin_rows(ModelRc::new(VecModel::from(audio_plugins::builtin_rows())));
    audio_plugins::init_picker(&app);
    // Plugins the DJ ticked join the FX lists after the built-in effects.
    let audio_plugins = Rc::new(RefCell::new(audio_plugins::AudioPlugins::new(
        &app,
        engine.clone(),
    )));
    if audio_plugins.borrow().scans_on_start() {
        splash::step(&splash, "Looking for plugins", "", 0.75);
    }
    audio_plugins.borrow_mut().scan_on_start();
    {
        let engine = engine.clone();
        app.global::<DeckActions>()
            .on_prepare_hq_stems(move |deck| {
                let loaded = engine.loaded_tracks();
                let track = loaded.read().unwrap().get(deck as usize).cloned().flatten();
                if let Some(t) = track {
                    engine.prepare_hq_stems(&t);
                }
            });
    }
    let browser = browser::Browser::install(
        &app,
        library.clone(),
        db,
        library_path.clone(),
        engine.clone(),
        &registry,
    );
    browser.borrow_mut().check_missing();
    // Opening Prep shows the In Prep list (the layout menu; a controller's
    // VIEW is handled on the timer below).
    {
        let layout_control = layout_control.clone();
        let reset_layers = reset_layers.clone();
        let browser = browser.clone();
        let app_weak = app.as_weak();
        app.on_layout_changed(move |layout| {
            // A skin layout picked sets its own again after this.
            layouts::built_in_picked();
            layout_control.set(layout as f64);
            settings::set("layout", serde_json::json!(layout));
            reset_layers(layout);
            if layout == PREP_LAYOUT {
                browser.borrow_mut().show_in_prep();
            } else {
                browser.borrow_mut().leave_prep();
            }
            if let Some(app) = app_weak.upgrade() {
                layouts::refresh(&app);
            }
        });
    }
    // The layout menu's chooser.
    {
        let app_weak = app.as_weak();
        layouts::install(&app, move |layout| {
            if let Some(app) = app_weak.upgrade() {
                if app.get_layout() != layout && layout_offered(layout) {
                    app.set_layout(layout);
                    app.invoke_layout_changed(layout);
                }
            }
        });
    }
    let sources = sources::Sources::install(&app, library_path.clone());
    // Streamed tracks from protected add-on sources load through it.
    opendj_engine::streams::set_opener(Box::new(sources::open_stream));
    browser.borrow_mut().play_sites = sources.borrow().playing_sites();
    // An add-on that browses TIDAL's catalog signs in for the TIDAL source,
    // so one sign-in lists, searches and plays.
    if let Some(catalog) = sources.borrow().catalog("tidal") {
        browser.borrow_mut().use_catalog("tidal", catalog);
    }
    {
        // Spotify's "Open in Browser" and "Add to Downloads", the latter
        // when an add-on source searches Spotify links.
        const SPOTIFY_SITE: &str = "open.spotify.com";
        let ui = app.global::<StoreUi>();
        let to = sources
            .borrow()
            .takes_links(SPOTIFY_SITE)
            .unwrap_or_default();
        ui.set_downloads_to(to.into());
        // "Download from TIDAL" on Wanted rows, when an add-on plays TIDAL.
        let service = if sources.borrow().takes_links(browser::TIDAL_SITE).is_some() {
            "TIDAL"
        } else {
            ""
        };
        app.global::<WantedUi>()
            .set_downloads_service(service.into());
        let b = browser.clone();
        ui.on_open_playlist(move |i| {
            if let Some(link) = b.borrow().spotify_playlist_link(i as usize) {
                spotify::open_in_browser(&link);
            }
        });
        // "Download Track": a track search for each.
        let queue_tracks = {
            let (b, s) = (browser.clone(), sources.clone());
            move |tracks: Vec<String>| {
                let n = tracks.len();
                for text in tracks {
                    s.borrow_mut().add_download(
                        SPOTIFY_SITE,
                        SourceQuery {
                            text,
                            kind: QueryKind::Track,
                            ..Default::default()
                        },
                    );
                }
                if n > 0 {
                    let what = if n == 1 {
                        "the track".to_string()
                    } else {
                        format!("{n} tracks")
                    };
                    b.borrow_mut()
                        .wanted_note(format!("Downloading {what} in {to}."));
                }
            }
        };
        let queue = Rc::new(queue_tracks);
        let (b, s, q) = (browser.clone(), sources.clone(), queue.clone());
        ui.on_download_playlist(move |i| {
            let names = b.borrow_mut().list_download_names(i as usize);
            if names.is_empty() {
                return;
            }
            // A playlist search with the songs openDJ read, so the source
            // needs no Spotify sign-in of its own, and downloads go into a
            // folder named after the list.
            let Some(name) = b.borrow().list_name(i as usize) else {
                return q(names);
            };
            s.borrow_mut().add_download(
                SPOTIFY_SITE,
                SourceQuery {
                    text: name,
                    kind: QueryKind::Playlist,
                    songs: names,
                    ..Default::default()
                },
            );
            b.borrow_mut()
                .wanted_note(format!("Downloading the playlist in {to}."));
        });
        let (b, q) = (browser.clone(), queue.clone());
        ui.on_download_tracks(move |first, last| {
            let names = b
                .borrow()
                .download_names(first.max(0) as usize, last.max(0) as usize);
            q(names);
        });
    }
    let sampler = sampler::Sampler::install(&app, engine.clone(), browser.clone(), &registry);
    let automix = Rc::new(RefCell::new(automix::AutoMix::new(&registry)));
    {
        let a = automix.clone();
        app.on_automix_toggle(move || a.borrow_mut().toggle());
        let a = automix.clone();
        app.on_automix_mix_now(move || a.borrow_mut().mix_now());
        let a = automix.clone();
        app.on_automix_cut_now(move || a.borrow_mut().cut_now());
        let a = automix.clone();
        app.on_automix_skip(move || a.borrow_mut().skip());
        let a = automix.clone();
        app.on_automix_set_repeat(move |on| a.borrow_mut().set_repeat(on));
        let a = automix.clone();
        app.on_automix_set_length(move |i| a.borrow_mut().set_length(i.max(0) as usize));
        let a = automix.clone();
        app.on_automix_set_style(move |i| a.borrow_mut().set_style(i.max(0) as usize));
        let a = automix.clone();
        let b = browser.clone();
        let weak = app.as_weak();
        app.on_automix_order(move |i| {
            let Some(&order) = automix_order::ORDERS.get(i.max(0) as usize) else {
                return;
            };
            let (Ok(mut b), Some(app)) = (b.try_borrow_mut(), weak.upgrade()) else {
                return;
            };
            let note = b.order_automix_for(&a.borrow(), order);
            app.set_automix_order_note(note.into());
        });
        let b = browser.clone();
        app.on_automix_order_undo(move || {
            if let Ok(mut b) = b.try_borrow_mut() {
                b.undo_automix_order();
            }
        });
    }

    // The Player layout's search box in the top bar.
    let quick = Rc::new(RefCell::new(quick_search::Quick::install(&app, &browser)));

    // The phone remote: REMOTE in the top bar.
    let remote = Rc::new(RefCell::new(remote::Remote::new(&registry)));
    remote::Remote::install(&remote, &app);

    // Keyboard shortcuts, each an openDJscript line.
    {
        let browser = browser.clone();
        let registry = registry.clone();
        app.on_shortcut(move |text, cmd, alt, shift, master, first, last| {
            let Some(key) = shortcuts::key_name(&text, cmd, alt, shift) else {
                return false;
            };
            let Some(script) = shortcuts::script_for(&key) else {
                return false;
            };
            let mut b = browser.borrow_mut();
            let mut host = shortcuts::AppHost {
                registry: &registry,
                browser: &mut b,
                picked: (first, last),
                master: master.clamp(0, 3) as u8 + 1,
            };
            if let Err(e) = opendj_script::run(&script, &mut host) {
                eprintln!("{key} ({script}): {e}");
            }
            true
        });
    }

    // MIDI controllers, driven by Mixxx's mappings. Started after the browser
    // so the library controls the mappings use already exist.
    for key in settings::controllers_scaled() {
        opendj_controllers::pickup::set_scale(&key, true);
    }
    for (key, feel) in settings::controller_jog_feel() {
        opendj_controllers::jog_feel::set_feel(&key, feel);
    }
    opendj_controllers::routing::load_deck_choices(settings::controller_decks());
    opendj_controllers::browse::load_chosen_categories(settings::controller_kinds());
    // Controllers with screens (the DDJ-FLX10's jogs) draw the decks' waveforms.
    {
        let loaded = engine.loaded_tracks();
        opendj_controllers::waves::set_source(Some(std::sync::Arc::new(
            move |deck, per_second| {
                let track = loaded
                    .read()
                    .ok()
                    .and_then(|l| l.get(deck).cloned().flatten());
                track.map_or_else(Vec::new, |t| {
                    let w = &t.waveform;
                    w.levels.first().map_or_else(Vec::new, |finest| {
                        opendj_controllers::waves::resample(finest, w.bins_per_second, per_second)
                    })
                })
            },
        )));
        // And their cover art, as a small JPEG.
        let loaded = engine.loaded_tracks();
        opendj_controllers::waves::set_cover_source(Some(std::sync::Arc::new(
            move |deck, size| {
                let track = loaded
                    .read()
                    .ok()
                    .and_then(|l| l.get(deck).cloned().flatten());
                track
                    .and_then(|t| t.cover.clone())
                    .map_or_else(Vec::new, |c| cover_jpeg(&c, size))
            },
        )));
    }
    splash::step(&splash, "Connecting controllers", "", 0.85);
    let controllers = match opendj_controllers::default_mappings_dir() {
        Some(dir) => Some(Rc::new(opendj_controllers::Controllers::start_with_added(
            registry.clone(),
            dir,
            added_mappings::dir(),
            settings::controller_mappings(),
            settings::controller_versions(),
        ))),
        None => {
            eprintln!("controller mappings not found; MIDI controllers are disabled");
            None
        }
    };
    // A controller with its own sound card: asked once whether to play
    // through it.
    let _controller_audio = controllers
        .as_ref()
        .map(|c| controller_audio::install(&app, engine.clone(), registry.clone(), c.clone()));
    // Bug reports name the controllers plugged in, and the mapping each runs.
    if let Some(c) = &controllers {
        let c = Rc::downgrade(c);
        diagnostics::set_controllers(move || {
            let Some(c) = c.upgrade() else {
                return Vec::new();
            };
            c.ports()
                .into_iter()
                .filter(|p| !opendj_controllers::is_system_port(&p.name))
                .map(|p| match p.running {
                    Some(m) if m != p.name => format!("{} ({m})", p.name),
                    _ => p.name,
                })
                .collect()
        });
    }
    // MIDI keyboards (devices with no mapping) play the instrument of the
    // deck they follow or are pinned to.
    if let Some(c) = &controllers {
        let notes: Vec<_> = (0..opendj_engine::NUM_DECKS)
            .map(|n| engine.note_input(n))
            .collect();
        c.set_note_sink(Some(std::sync::Arc::new(move |n, data| {
            // While the Session shows in Jam, they play its picked track.
            if session::play_keys(data) {
                return;
            }
            if let Some(Ok(mut n)) = notes.get(n).map(|n| n.lock()) {
                n.send(data);
            }
        })));
    }
    // The instrument deck's pitch bend and mod wheel strips.
    {
        let ui = app.global::<InstrumentsUi>();
        let notes = engine.note_input(0);
        ui.on_bend(move |v| {
            if let Ok(mut n) = notes.lock() {
                n.send(instruments::bend_message(v));
            }
        });
        let notes = engine.note_input(0);
        ui.on_modwheel(move |v| {
            if let Ok(mut n) = notes.lock() {
                n.send(instruments::modwheel_message(v));
            }
        });
    }

    // Start with two sample tracks loaded so the screen is not empty, but
    // leave a deck kept as a Groove Box as it is.
    if samples {
        for (deck, track) in [(0, 0), (1, 4)] {
            let groove = registry
                .get(&opendj_engine::groove::groove_group(deck), "enabled")
                .is_some_and(|c| c.get_bool());
            if !groove {
                engine.load_track(deck, library[track].clone());
            }
        }
    }

    // Bring the library up to date in the background with new and changed
    // files in the music folders, every start. The browser shows the library
    // as saved meanwhile.
    let (scan_tx, scan_rx) = std::sync::mpsc::channel();
    sync_library(library_path.clone(), scan_tx.clone());
    let controller_editor = controller_editor::Editor::install(&app, controllers.clone());
    let map_mode = map_mode::Mapper::install(&app, controllers.clone());
    prefs::apply_saved(&registry);
    room_eq::apply_saved(&registry);
    // Timecode vinyl: each deck's decoder, as saved.
    for (deck, e) in vinyl::apply(&engine, &registry) {
        eprintln!("vinyl deck {}: {e}", deck + 1);
    }
    let _room_eq = room_eq::install(&app, registry.clone(), &engine);
    let _levels = prefs::remember_levels(registry.clone());
    if let Some(note) = restored {
        engine.alert(note);
    }
    if graphics.on_cpu() {
        engine.alert(
            "No graphics card found that openDJ can use, so the processor draws the \
             screen and waveforms may stutter. Installing or updating the graphics \
             driver should fix it."
                .into(),
        );
    }
    // Which MIDI keyboard plays the instrument: shown on the instrument
    // deck, and said once when a keyboard plays it for the first time, so a
    // device that shouldn't is easy to spot (Settings › Controllers turns it
    // off or gives it a deck).
    let _midi_from = instrument_midi::install(&app, controllers.clone());
    // Each instrument's notes and scope, for the deck playing it.
    instrument_slots::install(&app);
    instrument_scope::install(&app);
    let _vinyl_scope = vinyl::install_scope(&app, prefs::AUDIO_PAGE, prefs::VINYL_TAB as i32);
    let instrument_timer = slint::Timer::default();
    {
        struct Shown {
            view: std::sync::Arc<opendj_engine::InstrumentView>,
            held: u128,
            quiet: bool,
            choice: (bool, bool, instrument_scope::Style),
            scope: instrument_scope::Scope,
        }
        let weak = app.as_weak();
        // The instrument slots, then each deck's Session track face.
        let views = (0..instrument_slots::SLOTS)
            .map(|n| engine.instrument_view(n))
            .chain((0..opendj_engine::NUM_DECKS).map(|d| engine.session_view(d)));
        let mut shown: Vec<Shown> = views
            .map(|view| Shown {
                view,
                held: u128::MAX,
                quiet: false,
                choice: (false, false, instrument_scope::Style::Smooth),
                scope: instrument_scope::Scope::default(),
            })
            .collect();
        instrument_timer.start(
            slint::TimerMode::Repeated,
            Duration::from_millis(40),
            move || {
                let Some(app) = weak.upgrade() else {
                    return;
                };
                let ui = app.global::<InstrumentsUi>();
                let (freq, post) = (ui.get_scope_freq(), ui.get_scope_post());
                let style = instrument_scope::Style::from_index(ui.get_scope_style());
                for (n, s) in shown.iter_mut().enumerate() {
                    let held = s.view.held();
                    if held != s.held {
                        s.held = held;
                        let keys: Vec<bool> = (36..84).map(|k| held >> k & 1 == 1).collect();
                        instrument_slots::update(&app, n, |v| {
                            v.held = slint::ModelRc::from(keys.as_slice());
                        });
                    }
                    s.view.set_post(post);
                    let silent = s
                        .view
                        .scope()
                        .iter()
                        .all(|&(lo, hi)| lo == 0.0 && hi == 0.0);
                    let choice = (freq, post, style);
                    if silent && s.quiet && choice == s.choice && (!freq || s.scope.settled()) {
                        continue;
                    }
                    s.quiet = silent;
                    s.choice = choice;
                    let frame = if freq {
                        s.scope
                            .spectrum(&instrument_scope::spectrum_db(&s.view), style)
                    } else {
                        s.scope.wave(&s.view.wave())
                    };
                    instrument_slots::update(&app, n, |v| {
                        v.scope = frame.fill.into();
                        v.scope_line = frame.line.into();
                    });
                }
            },
        );
    }
    let players_timer = slint::Timer::default();
    {
        let (weak, engine) = (app.as_weak(), engine.clone());
        let mut param_names: Vec<Vec<String>> = vec![Vec::new(); instrument_slots::SLOTS];
        let mut page_names: Vec<Vec<String>> = vec![Vec::new(); instrument_slots::SLOTS];
        let mut knobs = vec![Default::default(); instrument_slots::SLOTS];
        players_timer.start(
            slint::TimerMode::Repeated,
            Duration::from_millis(500),
            move || {
                for port in opendj_controllers::routing::take_new_players() {
                    engine.alert(format!(
                        "{} plays the instrument. Settings › Controllers changes that.",
                        short_port_name(&port)
                    ));
                }
                let Some(app) = weak.upgrade() else {
                    return;
                };
                let name = opendj_controllers::routing::last_player()
                    .map(|(p, _)| short_port_name(&p).to_string())
                    .unwrap_or_default();
                let ui = app.global::<InstrumentsUi>();
                if ui.get_playing_from().as_str() != name {
                    ui.set_playing_from(name.into());
                }
                for n in 0..instrument_slots::SLOTS {
                    let names = engine.instrument_parameters(n);
                    if names != param_names[n] {
                        let model: Vec<slint::SharedString> =
                            names.iter().map(|n| n.as_str().into()).collect();
                        instrument_slots::update(&app, n, |v| {
                            v.param_names = slint::ModelRc::from(model.as_slice());
                        });
                        param_names[n] = names;
                    }
                    let pages = engine.instrument_pages(n);
                    if pages != page_names[n] {
                        let model: Vec<slint::SharedString> =
                            pages.iter().map(|n| n.as_str().into()).collect();
                        instrument_slots::update(&app, n, |v| {
                            v.page_names = slint::ModelRc::from(model.as_slice());
                        });
                        page_names[n] = pages;
                    }
                    instrument_knobs::show(&app, &engine, n, &mut knobs[n]);
                }
            },
        );
    }
    // The instrument's own display on its deck (a Pd patch's Lua displays).
    let _display_timer = plugin_display::install(&app, engine.clone());
    // Automatic backups: at start, then checked every hour.
    backup::run_if_due();
    let backup_timer = slint::Timer::default();
    backup_timer.start(
        slint::TimerMode::Repeated,
        Duration::from_secs(3600),
        backup::run_if_due,
    );
    // Weekly usage stats: a sample of the controls each minute, and a send
    // once a week when no deck plays (see usage.rs).
    let usage_timer = slint::Timer::default();
    {
        let weak = app.as_weak();
        let registry = registry.clone();
        let controllers = controllers.as_ref().map(Rc::downgrade);
        let sample = move || {
            let app = weak.upgrade()?;
            let on =
                |group: &str, key: &str| registry.get(group, key).is_some_and(|c| c.get() > 0.5);
            let decks = (0..opendj_engine::NUM_DECKS).map(opendj_engine::deck_group);
            let any = |key: &str| decks.clone().any(|g| on(&g, key));
            let mut features = Vec::new();
            for (seen, name) in [
                (on("[AutoDJ]", "enabled"), "automix"),
                (any("sync_enabled"), "sync"),
                (any("loop_enabled"), "loops"),
                (any("slip_enabled"), "slip"),
                (any("slicer_enabled"), "slicer"),
                (
                    (1..=16).any(|n| on(&format!("[Sampler{n}]"), "play")),
                    "sampler",
                ),
                (
                    registry
                        .get("[Recording]", "status")
                        .is_some_and(|c| c.get() >= 2.0),
                    "recording",
                ),
                (on("[Master]", "external_mixer"), "external_mixer"),
            ] {
                if seen {
                    features.push(name);
                }
            }
            let bundled = opendj_controllers::default_mappings_dir();
            let controllers = controllers
                .as_ref()
                .and_then(|c| c.upgrade())
                .map(|c| {
                    c.ports()
                        .into_iter()
                        .filter(|p| p.running.is_some())
                        .map(|p| {
                            let ours = match (&bundled, &p.mapping_file) {
                                (Some(dir), Some(file)) => dir.join(file).is_file(),
                                _ => false,
                            };
                            p.running.filter(|_| ours)
                        })
                        .collect()
                })
                .unwrap_or_default();
            Some(usage::Sample {
                playing: any("play"),
                layout: layouts::name(app.get_layout()),
                features,
                controllers,
                dropouts: registry
                    .get("[App]", "audio_latency_overload_count")
                    .map_or(0, |c| c.get() as u64),
            })
        };
        if let Some(s) = sample() {
            usage::send_if_due(s.playing);
        }
        usage_timer.start(slint::TimerMode::Repeated, usage::SAMPLE_EVERY, move || {
            if let Some(s) = sample() {
                usage::sample(&s);
                usage::send_if_due(s.playing);
            }
        });
    }
    instruments::show_routes(&app, &engine.input_status(), &engine.status());
    let prefs = prefs::Prefs::install(
        &app,
        registry.clone(),
        controllers.clone(),
        engine.recorder().clone(),
        Box::new(move || sync_library(library_path.clone(), scan_tx.clone())),
        {
            let sources = sources.clone();
            Box::new(move |id| sources.borrow_mut().configure(id))
        },
        {
            let engine = engine.clone();
            let weak = app.as_weak();
            Box::new(move || {
                engine.set_outputs(&settings::audio_setup());
                // The main output's interface sets which strips run on
                // their own clock.
                if let Some(app) = weak.upgrade() {
                    instruments::show_routes(&app, &engine.input_status(), &engine.status());
                }
            })
        },
        prefs::InputHooks {
            changed: {
                let engine = engine.clone();
                let weak = app.as_weak();
                Box::new(move || {
                    engine.set_inputs(&settings::audio_setup());
                    if let Some(app) = weak.upgrade() {
                        instruments::show_routes(&app, &engine.input_status(), &engine.status());
                    }
                })
            },
            status: {
                let engine = engine.clone();
                Box::new(move || engine.input_status())
            },
            vinyl: {
                let engine = engine.clone();
                let registry = registry.clone();
                Box::new(move |deck| {
                    vinyl::apply_deck(
                        &engine,
                        &registry,
                        deck,
                        &vinyl::load(deck),
                        &settings::audio_setup(),
                    )
                })
            },
        },
        audio_plugins.clone(),
        broadcast.clone(),
    );
    // The circling arrows over the Collection sidebar update the collection,
    // as Update collection did in Settings.
    {
        let weak = app.as_weak();
        app.global::<LibraryEdit>().on_update_collection(move || {
            if let Some(app) = weak.upgrade() {
                app.global::<Preferences>().invoke_pressed("rescan".into());
            }
        });
    }
    // OSC for tablets, visuals and show software: Settings › Controllers.
    osc::install(&registry, engine.loaded_tracks(), engine.visual_positions());
    let _osc_timer = {
        let timer = slint::Timer::default();
        timer.start(
            slint::TimerMode::Repeated,
            std::time::Duration::from_millis(500),
            osc::tick,
        );
        timer
    };
    // Library commands and the MCP server (`opendj tag …`) touch a marker
    // file after a change; the browser reads the library again when it
    // moves. They also learn here whether a deck plays.
    let _library_marker_timer = settings::config_dir().map(|dir| {
        let marker = opendj_mcp::change_marker(&dir);
        let modified = |p: &std::path::Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
        let mut seen = modified(&marker);
        let browser = browser.clone();
        let timer = slint::Timer::default();
        timer.start(
            slint::TimerMode::Repeated,
            std::time::Duration::from_secs(1),
            move || {
                // Command-line stems and analysis wait while a deck plays.
                opendj_engine::background::publish_playing();
                let now = modified(&marker);
                // Busy (a menu open): try again on the next tick.
                if now != seen {
                    if let Ok(mut b) = browser.try_borrow_mut() {
                        seen = now;
                        b.changed_outside();
                    }
                }
            },
        );
        timer
    });
    // For the system's Now Playing (installed with the mini player below).
    let media_tracks = engine.loaded_tracks();
    // For Player's Now Playing view (installed with the mini player below).
    let view_tracks = engine.loaded_tracks();
    // For the Player bar's sleep timer (installed with the mini player below).
    let sleep_tracks = engine.loaded_tracks();
    // The now-playing files and overlay follow the mix a few times a second.
    let _now_playing_timer = {
        let mut feed = now_playing::NowPlaying::new(registry.clone(), engine.loaded_tracks());
        let timer = slint::Timer::default();
        timer.start(
            slint::TimerMode::Repeated,
            std::time::Duration::from_millis(250),
            move || feed.tick(),
        );
        timer
    };
    // Scrobbling follows the mix once a second.
    let _scrobble_timer = {
        let mut scrobbler = scrobble::Scrobbler::new(registry.clone(), engine.loaded_tracks());
        let timer = slint::Timer::default();
        timer.start(
            slint::TimerMode::Repeated,
            std::time::Duration::from_secs(1),
            move || scrobbler.tick(),
        );
        timer
    };
    // The ON AIR panel and saving typed passwords, a few times a second.
    let _broadcast_timer = broadcast.clone().map(|b| {
        let app = app.as_weak();
        let timer = slint::Timer::default();
        timer.start(
            slint::TimerMode::Repeated,
            std::time::Duration::from_millis(250),
            move || {
                if let Some(app) = app.upgrade() {
                    b.poll(&app);
                }
            },
        );
        timer
    });

    let tour = tour::Tour::install(
        &app,
        registry.clone(),
        engine.clone(),
        controllers.clone(),
        prefs.clone(),
        first_run,
    );

    let decks = Rc::new(Decks::new(&registry));
    let loaded = engine.loaded_tracks();
    let visual = engine.visual_positions();

    // An instrument deck's large waveform: its view (Wave, Knobs or Notes,
    // the button at its top right steps through them), and from its
    // right-click menu its look, the Notes view's octaves and the scope's
    // backdrop, a deck each, kept in the settings.
    {
        /// Each list: its settings key, its choices (from `first`), its
        /// default.
        #[derive(Clone, Copy, PartialEq)]
        enum List {
            View,
            Look,
            Octaves,
            Backdrop,
        }
        impl List {
            fn spec(self) -> (&'static str, i32, i32, i32) {
                match self {
                    List::View => ("instrument_wave_view", 0, 2, 0),
                    List::Look => ("instrument_wave_look", 0, 1, 0),
                    List::Octaves => (
                        "instrument_wave_octaves",
                        2,
                        4,
                        live_trace::DEFAULT_OCTAVES as i32,
                    ),
                    List::Backdrop => ("instrument_wave_backdrop", 0, 1, 0),
                }
            }
            fn get(self, ui: &MacroLanes) -> ModelRc<i32> {
                match self {
                    List::View => ui.get_view(),
                    List::Look => ui.get_look(),
                    List::Octaves => ui.get_octaves(),
                    List::Backdrop => ui.get_backdrop(),
                }
            }
            fn set(self, ui: &MacroLanes, list: Vec<i32>) {
                let list = ModelRc::new(VecModel::from(list));
                match self {
                    List::View => ui.set_view(list),
                    List::Look => ui.set_look(list),
                    List::Octaves => ui.set_octaves(list),
                    List::Backdrop => ui.set_backdrop(list),
                }
            }
        }
        let ui = app.global::<MacroLanes>();
        for list in [List::View, List::Look, List::Octaves, List::Backdrop] {
            let (key, first, last, default) = list.spec();
            let v = settings::load()[key].clone();
            let saved = (0..NUM_DECKS)
                .map(|d| {
                    v[d].as_i64()
                        .map_or(default, |n| (n as i32).clamp(first, last))
                })
                .collect();
            list.set(&ui, saved);
        }
        // Sets deck `deck`'s entry in one of the lists, and saves it.
        let pick = |app: &AppWindow, list: List, deck: i32, to: &dyn Fn(i32) -> i32| {
            let ui = app.global::<MacroLanes>();
            let (key, first, last, _) = list.spec();
            let mut values: Vec<i32> = list.get(&ui).iter().collect();
            if let Some(v) = values.get_mut(deck.max(0) as usize) {
                *v = to(*v).clamp(first, last);
            }
            settings::set(key, serde_json::json!(values));
            list.set(&ui, values);
            app.window().request_redraw();
        };
        let app_weak = app.as_weak();
        ui.on_cycle(move |deck| {
            if let Some(app) = app_weak.upgrade() {
                pick(&app, List::View, deck, &|v| (v + 1) % 3);
            }
        });
        let app_weak = app.as_weak();
        ui.on_choose(move |what, deck, value| {
            let list = match what.as_str() {
                "look" => List::Look,
                "octaves" => List::Octaves,
                _ => List::Backdrop,
            };
            if let Some(app) = app_weak.upgrade() {
                pick(&app, list, deck, &|_| value);
            }
        });
    }

    // Capture Slint's wgpu device once it exists; all waveform rendering uses
    // it. Waveforms are drawn just before Slint renders each frame, so their
    // play position is as close as possible to when the frame is shown.
    let gpu: Rc<RefCell<Option<Gpu>>> = Rc::new(RefCell::new(None));
    let graphics_choice = graphics.clone();
    // The UI timer's work, also run just before a paced frame (see
    // `frame_pace`), so its changes land in that frame instead of drawing
    // one of their own in between.
    let ui_tick: UiTick = Default::default();
    {
        let gpu = gpu.clone();
        let app_weak = app.as_weak();
        let decks = decks.clone();
        let loaded = loaded.clone();
        let ui_tick = ui_tick.clone();
        let mut live = engine.take_live_waves().map(live_trace::LiveTraces::new);
        let instruments: Vec<_> = (0..instrument_slots::SLOTS)
            .map(|n| engine.instrument_view(n))
            .collect();
        let mut steps = engine.take_groove_hits().map(step_lanes::StepLanes::new);
        let mut grooves = Some(std::array::from_fn(|d| {
            step_lanes::GrooveHandles::new(&registry, d)
        }));
        let mut knobs = Some(macro_lanes::KnobHandles::new(&registry));
        let mut paging = paging::Paging::new(&registry);
        // When the last frame started drawing, for paced frames.
        let frame_started = std::cell::Cell::new(None::<Instant>);
        app.window()
            .set_rendering_notifier(move |state, api| match (state, api) {
                (
                    slint::RenderingState::RenderingSetup,
                    slint::GraphicsAPI::WGPU30 { device, queue, .. },
                ) => {
                    let info = device.adapter_info();
                    eprintln!(
                        "graphics: {} ({:?}, {:?}), driver {} {}",
                        info.name, info.backend, info.device_type, info.driver, info.driver_info
                    );
                    diagnostics::set_graphics(format!("{} ({:?})", info.name, info.backend));
                    wave_quality::set_adapter(
                        &info.name,
                        info.device_type == opendj_waveform::wgpu::DeviceType::Cpu,
                    );
                    graphics::watch(device);
                    graphics::test_loss(device);
                    // Set up again after the GPU was lost: what feeds the
                    // displays comes over from the last device's.
                    if let Some(old) = gpu.borrow_mut().take() {
                        live = old.live;
                        steps = old.steps;
                        grooves = Some(old.grooves);
                        knobs = Some(old.knobs);
                    }
                    let renderer = WaveformRenderer::new(device, queue);
                    let make = |mode| WaveformView::new(device, mode, 1, 1);
                    *gpu.borrow_mut() = Some(Gpu {
                        device: device.clone(),
                        queue: queue.clone(),
                        renderer,
                        scrolling: std::array::from_fn(|_| make(Mode::Scrolling)),
                        overview: std::array::from_fn(|_| make(Mode::Overview)),
                        tracks: Default::default(),
                        samples: Default::default(),
                        phrases: Default::default(),
                        tempos: Default::default(),
                        clocks: Default::default(),
                        frame_timer: Default::default(),
                        frame_stats: Default::default(),
                        live: live.take(),
                        instruments: instruments.clone(),
                        steps: steps.take(),
                        grooves: grooves.take().expect("groove handles"),
                        knobs: knobs.take().expect("knob handles"),
                        macros: Default::default(),
                        knobs_moved: Default::default(),
                        live_tracks: Default::default(),
                        moving: false,
                        images_set: false,
                        phrase_blocks: Default::default(),
                        look: 0,
                    });
                }
                (slint::RenderingState::BeforeRendering, _) => {
                    ui_load::render_start();
                    frame_started.set(Some(Instant::now()));
                    let mut gpu = gpu.borrow_mut();
                    let (Some(app), Some(gpu)) = (app_weak.upgrade(), gpu.as_mut()) else {
                        return;
                    };
                    let tracks = loaded.read().unwrap().clone();
                    let start = Instant::now();
                    gpu.render(&app, &decks, &tracks, &visual);
                    let Gpu {
                        frame_stats,
                        frame_timer,
                        clocks,
                        moving,
                        ..
                    } = gpu;
                    let scale = app.window().scale_factor();
                    let refresh = frame_timer.refresh_hz();
                    frame_stats.frame(
                        start,
                        start.elapsed(),
                        *moving,
                        scale,
                        frame_timer,
                        clocks,
                        || {
                            format!(
                                "{}, {}, quality {:?}, {}",
                                ui_load::take_report(),
                                paging.report(),
                                wave_quality::quality(),
                                frame_pace::report(
                                    refresh,
                                    wave_quality::quality() == opendj_waveform::Quality::Low
                                )
                            )
                        },
                    );
                }
                (slint::RenderingState::AfterRendering, _) => {
                    let took = ui_load::render_end();
                    // The first frame is on screen: these graphics work here.
                    graphics.drew();
                    let gpu = gpu.borrow();
                    let moving = gpu.as_ref().is_some_and(|g| g.moving);
                    let now = Instant::now();
                    let refresh = gpu.as_ref().and_then(|g| g.frame_timer.refresh_hz());
                    if let Some(took) = took {
                        wave_quality::frame_drawn(took, moving, now);
                        frame_pace::frame_drawn(took, moving, refresh, now);
                    }
                    // While a deck moves, draw again as soon as the display
                    // can show it, rather than on the UI timer, which beats
                    // against the display's refresh and makes motion uneven.
                    // On a fast display, whole refreshes later when the
                    // window can't keep up with every one, or at Low.
                    let (true, Some(app)) = (moving, app_weak.upgrade()) else {
                        return;
                    };
                    let low = wave_quality::quality() == opendj_waveform::Quality::Low;
                    let wait = frame_started
                        .get()
                        .and_then(|last| frame_pace::next_frame_in(last, now, refresh, low));
                    match wait {
                        Some(wait) => {
                            let app_weak = app_weak.clone();
                            let ui_tick = ui_tick.clone();
                            slint::Timer::single_shot(wait, move || {
                                frame_pace::tick_from_frame(Instant::now());
                                run_ui_tick(&ui_tick);
                                if let Some(app) = app_weak.upgrade() {
                                    app.window().request_redraw();
                                }
                            });
                        }
                        None => app.window().request_redraw(),
                    }
                }
                _ => {}
            })?;
    }

    // Smart Cues on or off, from the 2-Deck deck bar.
    {
        let smart = app.global::<SmartCuesUi>();
        smart.set_on(browser::smart_cues_chosen().is_some());
        let weak = app.as_weak();
        smart.on_toggle(move || {
            let on = !settings::flag("smart_cues", false);
            settings::set("smart_cues", serde_json::json!(on));
            if let Some(app) = weak.upgrade() {
                app.global::<SmartCuesUi>().set_on(on);
            }
        });
    }

    // The overview's tooltip: the phrase under the pointer.
    {
        let gpu = gpu.clone();
        app.global::<PhraseView>().on_describe(move |d, seconds| {
            let gpu = gpu.try_borrow().ok();
            let cached = gpu
                .as_ref()
                .and_then(|g| g.as_ref()?.phrases.get(d as usize)?.as_ref());
            cached
                .and_then(|(t, p)| phrase_tip(p, t, seconds as f64))
                .unwrap_or_default()
        });
    }

    // A newer release: checked once per start, offered while nothing plays.
    update::install_model_fetch();
    // High-quality stems' GPU kernels, compiled once the app has settled,
    // so the first track prepared starts playing them seconds sooner.
    let _ = std::thread::Builder::new()
        .name("stems-warm-up".into())
        .spawn(|| {
            std::thread::sleep(std::time::Duration::from_secs(20));
            opendj_engine::stems::warm_up_when_idle();
        });
    let update_check = update::check();
    let update: Rc<RefCell<Option<update::Release>>> = Default::default();
    let installing: Rc<RefCell<Option<std::sync::mpsc::Receiver<update::Progress>>>> =
        Default::default();
    // Installed and waiting for the decks to stop before restarting.
    let update_ready = Cell::new(false);
    let play_controls: Vec<ControlHandle> = (0..NUM_DECKS)
        .filter_map(|d| registry.get(&deck_group(d), "play"))
        .collect();
    // Closing the window or picking Quit mid-set asks first.
    {
        let play = play_controls.clone();
        let recorder = recorder.clone();
        let broadcast = broadcast.clone();
        usage::ask_consent(&app);
        quit_prompt::install(&app, move || quit_prompt::Busy {
            decks: play
                .iter()
                .enumerate()
                .filter(|(_, c)| c.get() > 0.5)
                .map(|(i, _)| i + 1)
                .collect(),
            recording: recorder.is_recording(),
            on_air: broadcast.as_ref().is_some_and(|b| b.is_on_air()),
        });
    }
    {
        let update = update.clone();
        let installing = installing.clone();
        let weak = app.as_weak();
        app.on_update_download(move || {
            let Some(release) = update.borrow().clone() else {
                return;
            };
            if let Some(package) = &release.package {
                spotify::open_in_browser(&package.url);
            } else if release.asset.is_none() {
                spotify::open_in_browser(&release.url);
            } else if installing.borrow().is_none() {
                if let Some(app) = weak.upgrade() {
                    app.set_update_status("Starting…".into());
                }
                *installing.borrow_mut() = Some(update::install(release));
            }
        });
    }
    {
        let update = update.clone();
        let weak = app.as_weak();
        app.on_update_dismiss(move || {
            if let Some(r) = update.borrow_mut().take() {
                update::dismiss(&r.version);
            }
            if let Some(app) = weak.upgrade() {
                app.set_update_version("".into());
            }
        });
    }

    let start = Instant::now();
    let twenty_four_hour = wall_clock::system_uses_24_hour();
    let timer = slint::Timer::default();
    let covers: RefCell<[CoverImage; NUM_DECKS]> = Default::default();
    let qualities: RefCell<quality::Qualities> = Default::default();
    let last_tick = Cell::new(Instant::now());
    // When the alert on screen goes away.
    let alert_until: Cell<Option<Instant>> = Cell::new(None);
    let alert_engine = engine.clone();
    let layout_version = Cell::new(layout_control.version());
    let layout_next_version = Cell::new(layout_next.version());
    // Whether the In Prep list was shown for a start in the Prep layout.
    let prep_shown = Cell::new(false);
    // Prep's metronome, on while its grid is open.
    let prep_click = RefCell::new(prep_click::PrepClick::new(&registry, "[Channel1]"));
    let put_back = Rc::new(RefCell::new(put_back::PutBack::new(&registry)));
    let instant_doubles = RefCell::new(opendj_engine::instant_double::InstantDoubles::new(
        &registry,
    ));
    {
        let put_back = put_back.clone();
        let engine = engine.clone();
        app.global::<DeckActions>().on_put_back(move |deck| {
            put_back
                .borrow_mut()
                .put_back(deck.max(0) as usize, &engine);
        });
    }
    // Switched off or on from the crossfader's menu, a controller or a
    // script: remembered for next time, as the Settings switch is.
    let xfader_enabled = registry.create(
        "[Mixer]",
        "crossfader_enabled",
        1.0,
        0.0,
        1.0,
        opendj_control::Behavior::Toggle,
    );
    let xfader_version = Cell::new(xfader_enabled.version());
    // The big browser (the button above the browser), also from a controller
    // as Mixxx's `[Skin],show_maximized_library`.
    let big_browser = registry.toggle("[Skin]", "show_maximized_library");
    let big_browser_version = Cell::new(big_browser.version());
    // What the screen last showed, to redraw only when something changed.
    let shown_controls = Cell::new(u64::MAX);
    let shown_tracks: RefCell<[Option<Arc<Track>>; NUM_DECKS]> = Default::default();
    let shown_positions: Cell<[f64; NUM_DECKS]> = Cell::new([f64::NAN; NUM_DECKS]);
    let deck_rows = Rc::new(VecModel::from(vec![DeckInfo::default(); NUM_DECKS]));
    app.set_decks(ModelRc::from(deck_rows.clone()));
    let clock_rows = Rc::new(VecModel::from(vec![DeckClock::default(); NUM_DECKS]));
    app.global::<DeckClocks>()
        .set_decks(ModelRc::from(clock_rows.clone()));
    let positions = engine.visual_positions();
    // Recordings finished so far, to add the next one's files to Mixed Sets.
    let recordings_seen = Cell::new(recorder.finished().0);
    // A controller's pad mode buttons ask every deck's pads through
    // `pad_tab` and `pad_panel`. The skin has more than one set of pads
    // (one per layout), so none of them takes the request back: it is put
    // back to -1 here, a few frames later, once each has seen it.
    let pad_requests: Vec<(ControlHandle, Cell<u8>)> = (0..NUM_DECKS)
        .flat_map(|d| {
            let g = opendj_engine::deck_group(d);
            ["pad_tab", "pad_panel"]
                .into_iter()
                .filter_map(|k| registry.get(&g, k))
                .collect::<Vec<_>>()
        })
        .map(|h| (h, Cell::new(0)))
        .collect();
    let finished_recorder = recorder.clone();
    // Why recording last refused or stopped, once shown as an alert.
    let rec_error_seen: RefCell<Option<String>> = RefCell::new(None);
    let rec_error_engine = engine.clone();
    let quitting_engine = engine.clone();
    let doubles_engine = engine.clone();
    let quitting_controllers = controllers.clone();
    {
        let app_weak = app.as_weak();
        let tick: Box<dyn FnMut()> = Box::new(move || {
            let Some(app) = app_weak.upgrade() else {
                return;
            };
            ui_load::tick_start();
            // The skin reads controls through `tick`; moving it makes
            // every one of them look again, so only when one changed.
            for (h, frames) in &pad_requests {
                if h.get() < 0.0 {
                    frames.set(0);
                } else if frames.get() >= 3 {
                    h.set(-1.0);
                    frames.set(0);
                } else {
                    frames.set(frames.get() + 1);
                }
            }
            let version = controls_version();
            let controls_changed = shown_controls.replace(version) != version;
            if controls_changed {
                app.global::<Controls>()
                    .set_tick(app.global::<Controls>().get_tick().wrapping_add(1));
            }
            app.global::<Controls>()
                .set_blink(start.elapsed().as_millis() / 500 % 2 == 1);
            // VIEW: on to the next of the DJ's layouts, applied below.
            if layout_next_version.replace(layout_next.version()) != layout_next.version()
                && layout_next.get_bool()
            {
                layout_control.set(layouts::next(app.get_layout()) as f64);
            }
            // Only when a controller moved it since the last look.
            let layout = layout_control.get() as i32;
            if layout_version.replace(layout_control.version()) != layout_control.version()
                && layout != app.get_layout()
                && layout_offered(layout)
            {
                app.set_layout(layout);
                layouts::built_in_picked();
                settings::set("layout", serde_json::json!(layout));
                reset_layers(layout);
                if layout == PREP_LAYOUT {
                    browser.borrow_mut().show_in_prep();
                } else {
                    browser.borrow_mut().leave_prep();
                }
                layouts::refresh(&app);
            }
            if big_browser_version.get() != big_browser.version() {
                app.set_library_expanded(big_browser.get_bool());
            } else if big_browser.get_bool() != app.get_library_expanded() {
                big_browser.set_bool(app.get_library_expanded());
            }
            big_browser_version.set(big_browser.version());
            if xfader_version.replace(xfader_enabled.version()) != xfader_enabled.version() {
                let on = xfader_enabled.get_bool();
                if settings::flag("xfader_enabled", true) != on {
                    settings::set("xfader_enabled", serde_json::json!(on));
                }
            }
            // The newest alert shows for a while; a click closes it.
            if let Some(message) = alert_engine.take_alerts().pop() {
                app.set_alert(message.into());
                alert_until.set(Some(Instant::now() + ALERT_SECONDS));
            } else if let Some((device, target)) = opendj_controllers::browse::take_switches().pop()
            {
                // A controller switched what its browse knob moves.
                app.set_alert(
                    format!(
                        "{} now browses {}.",
                        short_port_name(&device),
                        target.describe()
                    )
                    .into(),
                );
                alert_until.set(Some(Instant::now() + ALERT_SECONDS));
            } else if alert_until.get().is_some_and(|t| Instant::now() >= t) {
                alert_until.set(None);
                app.set_alert("".into());
            }
            if let Ok(release) = update_check.try_recv() {
                app.set_update_action(
                    if release.asset.is_some() {
                        "Install & restart".to_string()
                    } else if let Some(package) = &release.package {
                        format!("Download {}", package.kind)
                    } else {
                        "Download".to_string()
                    }
                    .into(),
                );
                *update.borrow_mut() = Some(release);
            }
            let progress = installing
                .borrow()
                .as_ref()
                .and_then(|rx| rx.try_recv().ok());
            match progress {
                Some(update::Progress::Status(s)) => app.set_update_status(s.into()),
                Some(update::Progress::Done) => update_ready.set(true),
                Some(update::Progress::Failed(message)) => {
                    installing.take();
                    // The button opens the release page from now on.
                    if let Some(r) = update.borrow_mut().as_mut() {
                        r.asset = None;
                    }
                    app.set_update_status("".into());
                    app.set_update_action("Download".into());
                    app.set_alert(message.into());
                    alert_until.set(Some(Instant::now() + ALERT_SECONDS));
                }
                None => {}
            }
            let playing = play_controls.iter().any(|c| c.get() > 0.5);
            opendj_engine::background::set_playing(playing);
            if update_ready.get() {
                if playing {
                    app.set_update_status("Restarts when the decks stop".into());
                } else {
                    update_ready.set(false);
                    update::relaunch();
                    let _ = slint::quit_event_loop();
                }
            }
            // Never pops up mid-set; an install under way stays in view.
            let shown = match &*update.borrow() {
                Some(r) if !playing || installing.borrow().is_some() => r.version.clone(),
                _ => String::new(),
            };
            if app.get_update_version() != shown.as_str() {
                app.set_update_version(shown.into());
            }
            browser.borrow_mut().poll_missing();
            browser.borrow_mut().poll_relink_files();
            if let Ok(scanned) = scan_rx.try_recv() {
                browser.borrow_mut().set_library(scanned);
                // Started in Prep: the In Prep list, once the library is in.
                if app.get_layout() == PREP_LAYOUT && !prep_shown.replace(true) {
                    browser.borrow_mut().show_in_prep();
                }
            }
            ui_load::lap("start of tick");
            browser.borrow_mut().poll_controllers(&app);
            ui_load::lap("browser.poll_controllers");
            // A recording that just stopped shows in Mixed Sets.
            let (finished, files) = finished_recorder.finished();
            if finished != recordings_seen.get() {
                recordings_seen.set(finished);
                browser.borrow_mut().add_recordings(&files);
            }
            // Recording refused or stopped (a streamed track is loaded, a
            // full disk): say why, once.
            let rec_error = finished_recorder.last_error();
            if rec_error != *rec_error_seen.borrow() {
                if let Some(e) = &rec_error {
                    rec_error_engine.alert(e.clone());
                }
                *rec_error_seen.borrow_mut() = rec_error;
            }
            browser.borrow_mut().poll_mix_export(&app);
            ui_load::lap("browser.poll_mix_export");
            browser.borrow_mut().poll_streams();
            ui_load::lap("browser.poll_streams");
            browser.borrow_mut().poll_stores(&app);
            ui_load::lap("browser.poll_stores");
            for track in sources.borrow_mut().poll() {
                browser.borrow_mut().add_imported(track);
            }
            for update in sources.borrow_mut().take_play_updates() {
                browser.borrow_mut().stream_update(update);
            }
            let plays = browser.borrow_mut().take_stream_plays();
            for play in plays {
                // A protected source's tracks play in memory, never downloaded.
                let protected = match play.want {
                    None => sources.borrow().protected_source(&play.link),
                    Some(_) => None,
                };
                match protected {
                    Some(service) => browser.borrow().load_stream(
                        service,
                        &play.link,
                        &play.artist,
                        &play.title,
                        play.deck,
                    ),
                    None => {
                        sources.borrow_mut().play_link(play);
                    }
                }
            }
            for path in sources.borrow_mut().take_loads() {
                browser.borrow_mut().load_cached(&path);
            }
            for t in sources.borrow_mut().take_stream_loads() {
                browser
                    .borrow()
                    .load_stream(t.service, &t.link, &t.artist, &t.title, None);
            }
            for action in sources.borrow_mut().take_preview_actions() {
                browser.borrow().preview_download(action);
            }
            browser.borrow_mut().poll_art();
            ui_load::lap("browser.poll_art");
            browser.borrow_mut().poll_waves();
            ui_load::lap("browser.poll_waves");
            browser.borrow_mut().poll_analysis();
            ui_load::lap("browser.poll_analysis");
            browser.borrow_mut().poll_tasks();
            ui_load::lap("browser.poll_tasks");
            browser.borrow_mut().poll_usb_export();
            ui_load::lap("browser.poll_usb_export");
            browser.borrow_mut().poll_playlist_files();
            ui_load::lap("browser.poll_playlist_files");
            browser.borrow_mut().poll_stem_files();
            ui_load::lap("browser.poll_stem_files");
            browser.borrow_mut().poll_inbox_albums();
            ui_load::lap("browser.poll_inbox_albums");
            browser.borrow_mut().poll_rekordbox_xml();
            ui_load::lap("browser.poll_rekordbox_xml");
            browser.borrow_mut().poll_covers();
            ui_load::lap("browser.poll_covers");
            browser.borrow_mut().poll_sounds();
            ui_load::lap("browser.poll_sounds");
            browser.borrow_mut().poll_dupe_files();
            ui_load::lap("browser.poll_dupe_files");
            browser.borrow_mut().poll_located();
            ui_load::lap("browser.poll_located");
            browser.borrow_mut().poll_cleanup();
            ui_load::lap("browser.poll_cleanup");
            browser.borrow_mut().poll_files();
            ui_load::lap("browser.poll_files");
            sampler.borrow_mut().poll();
            ui_load::lap("sampler.poll");
            prefs.borrow_mut().poll();
            ui_load::lap("prefs.poll");
            tour.borrow_mut().poll();
            ui_load::lap("tour.poll");
            controller_editor.borrow_mut().poll();
            ui_load::lap("controller_editor.poll");
            map_mode.borrow_mut().poll();
            ui_load::lap("map_mode.poll");
            prep_click
                .borrow_mut()
                .tick(app.get_layout() == PREP_LAYOUT);
            ui_load::lap("prep_click.tick");
            if let Some(c) = &controllers {
                let names: Vec<String> = c.connected().into_iter().map(|c| c.port).collect();
                let status = if names.is_empty() {
                    "None".to_string()
                } else {
                    names
                        .iter()
                        .map(|n| short_port_name(n))
                        .collect::<Vec<_>>()
                        .join(" · ")
                };
                let settings = app.global::<AudioSettings>();
                if settings.get_controllers() != status.as_str() {
                    settings.set_controllers(status.into());
                }
            }
            ui_load::lap("controllers status");
            let tracks = loaded.read().unwrap().clone();
            put_back.borrow_mut().tick(&app, &tracks);
            instant_doubles.borrow_mut().tick(&doubles_engine, &tracks);
            ui_load::lap("put_back.tick");
            let camelot = app.global::<KeyNotation>().get_camelot();
            let mut b = browser.borrow_mut();
            b.set_camelot(camelot);
            b.set_decks_shown(if app.get_layout() == FOUR_DECK_LAYOUT {
                4
            } else {
                2
            });
            b.set_loaded(
                &app,
                std::array::from_fn(|d| tracks[d].as_ref().map(|t| t.id)),
            );
            ui_load::lap("browser.set_loaded");
            b.learn_deck_phrases(&tracks);
            ui_load::lap("browser.learn_deck_phrases");
            b.learn_analysis(&tracks);
            ui_load::lap("browser.learn_analysis");
            let fetches = b.deck_fetches();
            b.show_row_fetches();
            ui_load::lap("browser.show_row_fetches");
            b.poll_prep();
            ui_load::lap("browser.poll_prep");
            b.keep(&tracks, 0.016);
            b.tick_memory();
            ui_load::lap("browser.keep");
            let mut host = browser::AutomixHost {
                browser: &mut b,
                engine: &engine,
            };
            let now = Instant::now();
            let dt = now.duration_since(last_tick.replace(now)).as_secs_f64();
            if host.browser.take_album_request() {
                automix.borrow_mut().play_album();
            }
            let player = app.get_layout() == PLAYER_LAYOUT;
            let shown = app.get_player_deck().clamp(0, NUM_DECKS as i32 - 1) as usize;
            let playing = tracks[shown].as_ref().map(|t| t.id);
            host.browser
                .keep_going_tick(player, &automix.borrow(), playing);
            if let Some(mixes) = host.browser.take_mixes() {
                automix.borrow_mut().set_overrides(mixes);
            }
            if host.browser.take_keep_going_automix() {
                automix.borrow_mut().set_enabled(true);
            }
            ui_load::lap("keep_going");
            automix.borrow_mut().tick(&mut host, &tracks, dt.min(0.1));
            ui_load::lap("automix.tick");
            remote.borrow_mut().tick(
                &app,
                &mut automix.borrow_mut(),
                &mut b,
                &tracks,
                dt.min(0.1),
            );
            quick
                .borrow_mut()
                .tick(&app, &mut automix.borrow_mut(), &mut b, &tracks);
            ui_load::lap("remote + quick");
            automix.borrow().show(&app, &tracks);
            let automix_spans = automix.borrow().spans(&tracks);
            drop(b);
            ui_load::lap("automix.show");
            // Row by row and only when it differs: a whole new model
            // would make everything on the decks lay out and draw again.
            for (d, track) in tracks.iter().enumerate() {
                // A track just dropped or LOADed shows its name and tags
                // at once, from the library, while its file opens.
                let asked = opendj_engine::loader::asked(d);
                let track = asked.as_deref().or(track.as_deref());
                let clock = decks.clock(d, track);
                if clock_rows.row_data(d).as_ref() != Some(&clock) {
                    clock_rows.set_row_data(d, clock);
                }
                let mut info = decks.info(d, track, camelot);
                if let Some(image) = covers.borrow_mut()[d].get(track) {
                    info.cover = image;
                    info.has_cover = true;
                }
                let (tag, lossless) = qualities.borrow_mut().get(d, track);
                info.quality = tag.into();
                info.lossless = lossless;
                // Automix's next mix, shaded on the overview. Rounded so
                // small tempo changes don't lay the deck out again.
                if let Some((from, to)) = automix_spans[d] {
                    let round = |f: f64| ((f * 2000.0).round() / 2000.0) as f32;
                    info.automix_from = round(from);
                    info.automix_to = round(to);
                }
                // A streamed track downloading to load here shows its
                // own name, and how it goes over the waveform.
                if let Some(f) = &fetches[d] {
                    info.title = f.title.as_str().into();
                    info.artist = f.artist.as_str().into();
                    info.fetching = true;
                    info.fetch_note = f.note.as_str().into();
                    info.fetch_progress = f.progress;
                    info.fetch_failed = f.failed;
                }
                if !deck_rows
                    .row_data(d)
                    .is_some_and(|old| same_deck_info(&old, &info))
                {
                    // Controller screens (mapping spec 2.1 `draw`) show these.
                    let group = format!("[Channel{}]", d + 1);
                    let share = opendj_controllers::texts::set_text;
                    share(&group, "title", info.title.as_str());
                    share(&group, "artist", info.artist.as_str());
                    share(&group, "key", info.key.as_str());
                    deck_rows.set_row_data(d, info);
                }
            }
            ui_load::lap("deck rows");
            let clock = wall_clock::format(chrono::Local::now().time(), twenty_four_hour);
            if app.get_clock() != clock.as_str() {
                app.set_clock(clock.into());
            }
            // The waveforms are drawn outside Slint, so it can't tell
            // when they change: redraw when a deck moved, a track or its
            // waveform changed, or a control did (cues, loops, zoom).
            // While a deck plays, each frame asks for the next itself.
            let now = Instant::now();
            let at: [f64; NUM_DECKS] = std::array::from_fn(|d| positions.position(d, now).0);
            let moved = at != shown_positions.replace(at);
            let mut shown = shown_tracks.borrow_mut();
            let loaded_changed = shown.iter().zip(tracks.iter()).any(|(a, b)| match (a, b) {
                (Some(a), Some(b)) => !Arc::ptr_eq(a, b),
                (None, None) => false,
                _ => true,
            });
            if loaded_changed {
                *shown = tracks.clone();
            }
            if controls_changed || moved || loaded_changed {
                app.window().request_redraw();
            }
            ui_load::tick_end();
        });
        *ui_tick.borrow_mut() = Some(tick);
        let ui_tick = ui_tick.clone();
        timer.start(
            slint::TimerMode::Repeated,
            Duration::from_millis(16),
            move || {
                // Paced frames run it themselves while a deck moves.
                if frame_pace::tick_on_timer(Instant::now()) {
                    run_ui_tick(&ui_tick);
                }
            },
        );
    }

    // File and Edit: the ☰ menu on Windows and Linux, and the native menu
    // bar on macOS. That one only exists once the event loop runs, and
    // Slint swaps in a fresh one for each window that comes to the front,
    // so keep filling whichever is showing.
    app_menu::install(&app);
    mini_player::install(&app);
    let _sleep_timer = sleep_timer::install(&app, registry.clone(), sleep_tracks);
    // Media keys and the system's Now Playing follow the Player bar.
    let _media_controls = media_controls::install(&app, media_tracks);
    let _now_playing_view = now_playing_view::install(&app, view_tracks);
    #[cfg(target_os = "macos")]
    let _mac_menu = {
        let weak = app.as_weak();
        mac_menu::on_action(move |action| {
            if let Some(app) = weak.upgrade() {
                app_menu::run(&app, action);
            }
        });
        let timer = slint::Timer::default();
        timer.start(
            slint::TimerMode::Repeated,
            std::time::Duration::from_millis(100),
            mac_menu::install,
        );
        timer
    };

    // Until the first frame is drawn, a crash counts against these graphics.
    graphics_choice.arm();
    app.show()?;
    // The splash goes once the main window's first frames are drawn.
    let _splash_close = splash.map(|s| s.close_after(Duration::from_millis(400)));
    // The DJ's interface scale, once the window knows its screen.
    ui_scale::install(&app, first_run);
    fit_to_screen(&app);
    // A GPU lost while openDJ runs (a driver reset, say) ends Slint's event
    // loop; the window then starts its graphics again on a new device and
    // the loop runs on, the audio playing throughout.
    let mut recovery = graphics::Recovery::default();
    loop {
        match app.run() {
            Ok(()) => break,
            Err(e) if recovery.should_restart(&e, graphics_choice.drawn(), Instant::now()) => {
                eprintln!("graphics: {e}");
                recovery.restart(app.window())?;
            }
            Err(e) => return Err(e.into()),
        }
    }
    // The window's handlers still hold the engine and the controllers, so
    // nothing here is dropped until the very end of the process, when
    // Windows has already ended the other threads: a driver let go of then
    // panics or hangs, leaving openDJ running without a window and holding
    // its audio and MIDI devices. So each is let go of now, in order.
    let quit = shutdown::Shutdown::start();
    // Keeps each plugin's sound (tweaks made in its window) for next time.
    quit.step("saving plugin sounds", || {
        quitting_engine.shut_down_plugins()
    });
    // Finishes the files, with the cue sheet, if the DJ quits mid-recording.
    quit.step("finishing the recording", || recorder.stop());
    if let Some(b) = &broadcast {
        quit.step("ending the broadcast", || b.shut_down());
    }
    // The sound stops first, so the room goes quiet as soon as Quit is
    // confirmed, whatever follows.
    quit.step("closing audio devices", || {
        if !quitting_engine.close_devices() {
            quit.abandon("an audio or MIDI clock thread, stuck in a driver");
        }
    });
    // The mappings turn their lights off. The device thread can be stuck
    // asking a MIDI service that stopped answering, so it gets 2 s.
    if let Some(c) = &quitting_controllers {
        quit.step("disconnecting controllers", || {
            if !c.shut_down_within(Duration::from_secs(2)) {
                quit.abandon("the controller thread, stuck in a MIDI or USB call");
            }
        });
    }
    quit.finish();
    Ok(())
}

/// Brings the library up to date in the background: new and changed files
/// in the music folders, and the library of any app the DJ imports from whose
/// files have changed since last time. The tracks as saved are then sent to `tx`,
/// for the browser to show.
fn sync_library(library_path: Option<PathBuf>, tx: std::sync::mpsc::Sender<Vec<Arc<Track>>>) {
    // Read on the UI thread; everything that touches the drives (even
    // whether a folder is there) waits on a thread of its own, as a
    // sleeping or network drive can take seconds to answer.
    let music_folders = settings::music_folders();
    let folders = settings::stage_folders();
    let other_folders: Vec<PathBuf> = folders
        .all()
        .into_iter()
        .map(Path::to_path_buf)
        .chain(settings::mixed_sets_folder())
        .collect();
    let move_files = settings::move_files();
    let importers = stores::enabled_importers();
    // Imports the DJ removed in Settings, to take out before anything else.
    let removed: Vec<String> = stores::importers()
        .iter()
        .map(|i| i.id().to_string())
        .filter(|id| settings::flag(&settings::import_remove_key(id), false))
        .collect();
    std::thread::spawn(move || {
        let music: Vec<PathBuf> = music_folders.into_iter().filter(|d| d.is_dir()).collect();
        // The music folders, the stage folders (the albums folder with
        // them) and the mixed sets folder, each folder once: one inside
        // another (Downloads/Soulseek, a stage folder in a music folder) is
        // scanned with it.
        let mut wanted: Vec<PathBuf> = Vec::new();
        for dir in music
            .iter()
            .cloned()
            .chain(other_folders.into_iter().filter(|d| d.is_dir()))
        {
            if !wanted.contains(&dir) {
                wanted.push(dir);
            }
        }
        let dirs: Vec<PathBuf> = wanted
            .iter()
            .filter(|dir| !wanted.iter().any(|d| d != *dir && dir.starts_with(d)))
            .cloned()
            .collect();
        // ~/Music before the scan noted its folders: the only one it could
        // have looked through without the DJ choosing it.
        let before = library_path
            .as_deref()
            .and_then(|p| Library::open(p).ok())
            .map(|db| {
                db.scanned_folders().unwrap_or_else(|| {
                    opendj_engine::scan::default_music_dir()
                        .into_iter()
                        .collect()
                })
            })
            .unwrap_or_default();
        // Folders scanned before and not now: what was found only there goes.
        let dropped: Vec<PathBuf> = before
            .into_iter()
            .filter(|old| !dirs.iter().any(|d| old.starts_with(d)))
            .collect();
        if dirs.is_empty() && importers.is_empty() && removed.is_empty() && dropped.is_empty() {
            return;
        }
        let mut scanned = Vec::new();
        for dir in &dirs {
            let next = SAMPLE_LIBRARY_SIZE + scanned.len();
            scanned.extend(scan(dir, next));
        }
        let synced = library_path
            .as_deref()
            .map(|path| -> Result<Vec<Track>, String> {
                let mut db = Library::open(path).map_err(|e| e.to_string())?;
                for id in &removed {
                    // Files in the music folders stay, as a scan would bring them in again.
                    let keep = |p: &Path| music.iter().any(|m| p.starts_with(m));
                    match db.remove_import(id, keep) {
                        Ok(r) => eprintln!(
                            "{id}: import removed: {} lists, {} tracks; {} tracks kept",
                            r.lists, r.tracks, r.kept
                        ),
                        Err(e) => eprintln!("can't remove the {id} import: {e}"),
                    }
                    settings::set(&settings::import_remove_key(id), serde_json::json!(false));
                }
                for dir in &dropped {
                    match db.forget_scanned_under(dir, &dirs) {
                        Ok(n) if n > 0 => {
                            eprintln!("library: {n} tracks from {} taken out", dir.display())
                        }
                        Ok(_) => {}
                        Err(e) => eprintln!("can't take out {}: {e}", dir.display()),
                    }
                }
                if let Err(e) = db.set_scanned_folders(&dirs) {
                    eprintln!("can't note the scanned folders: {e}");
                }
                let scanned: Vec<Track> = scanned.iter().map(|t| (**t).clone()).collect();
                let report = db.sync(&scanned).map_err(|e| e.to_string())?;
                if report.added + report.updated > 0 {
                    eprintln!(
                        "library: {} tracks added, {} updated",
                        report.added, report.updated
                    );
                }
                // Own lists made inside an import's folder before those were
                // read-only move out, so the next import can't take them.
                match db.rescue_own_lists() {
                    Ok(0) => {}
                    Ok(n) => eprintln!("library: {n} own lists moved out of imported folders"),
                    Err(e) => eprintln!("can't move own lists out of imports: {e}"),
                }
                for importer in &importers {
                    let Some(database) = settings::import_database(importer.as_ref()) else {
                        continue;
                    };
                    let groups = settings::import_groups(importer.as_ref());
                    let options = settings::import_options(importer.as_ref());
                    let choices = settings::import_list_choices(importer.id());
                    // Made the DJ's own: no lists come in to replace them.
                    let lists_mine =
                        settings::flag(&settings::import_lists_mine_key(importer.id()), false);
                    let mut picked: Vec<_> = choices.iter().collect();
                    picked.sort();
                    // Changing what comes in, or who wins, brings it in again;
                    // so does a change to the other app's library, unless it
                    // is read once (then only Import again does).
                    let changed = if settings::import_once(importer.id()) {
                        format!(
                            "once:{}:{}",
                            database.display(),
                            settings::load()[settings::import_again_key(importer.id()).as_str()]
                        )
                    } else {
                        importer.stamp(&database)
                    };
                    let stamp = format!("{changed}|{}|{options:?}|{picked:?}", groups.join(","));
                    match db.import_options(
                        importer.id(),
                        importer.title(),
                        &stamp,
                        &options,
                        || {
                            let mut library = importer.read(&database, &groups)?;
                            library.lists.retain(|l| {
                                !lists_mine && settings::import_list_wanted(&choices, l)
                            });
                            Ok(library)
                        },
                    ) {
                        Ok(Some(r)) => eprintln!(
                            "{}: {} tracks added, {} updated, {} matched to a copy already \
                             here; {} lists, folders and sessions ({} streamed tracks standing \
                             in, {} already in the library, {} entries without a file here \
                             left out)",
                            importer.id(),
                            r.added,
                            r.updated,
                            r.matched,
                            r.lists,
                            r.streamed,
                            r.filled,
                            r.unmatched
                        ),
                        Ok(None) => {}
                        Err(e) => eprintln!("can't import {}: {e}", database.display()),
                    }
                }
                // An import may have made tag groups for tags seen first.
                settings::publish_tag_groups(&db);
                match db.assign_stages(&folders) {
                    Ok(0) => {}
                    Ok(n) => eprintln!("library: {n} tracks given a stage by their folder"),
                    Err(e) => eprintln!("can't set stages: {e}"),
                }
                if move_files {
                    match db.apply_moves() {
                        Ok(r) => {
                            if r.moved > 0 {
                                eprintln!("library: {} files moved between stage folders", r.moved);
                            }
                            for (path, why) in r.failed {
                                eprintln!("can't move {}: {why}", path.display());
                            }
                        }
                        Err(e) => eprintln!("can't move files: {e}"),
                    }
                }
                db.all_tracks(Path::exists).map_err(|e| e.to_string())
            });
        let tracks: Vec<Arc<Track>> = match synced {
            Some(Ok(tracks)) => tracks.into_iter().map(Arc::new).collect(),
            Some(Err(e)) => {
                eprintln!("can't update the library: {e}");
                // The saved collection stays, as it was last time: the bare
                // scan has no lists, stages or Library Health.
                let saved = library_path
                    .as_deref()
                    .and_then(|p| Library::open(p).ok())
                    .and_then(|db| db.all_tracks(Path::exists).ok())
                    .unwrap_or_default();
                if saved.is_empty() {
                    scanned
                } else {
                    saved.into_iter().map(Arc::new).collect()
                }
            }
            // Without a library database, show what was found.
            None => scanned,
        };
        if !tracks.is_empty() {
            let _ = tx.send(tracks);
        }
    });
}

/// A MIDI port's device name: ALSA ports read "DDJ-FLX4:DDJ-FLX4 MIDI 1 24:0".
fn short_port_name(port: &str) -> &str {
    port.split(':').next().unwrap_or(port)
}

/// Prints every control openDJ has, aliases included, as sorted `[Group],key`
/// lines. The website's controller pages use this list to mark mapping lines
/// that don't do anything in openDJ yet (website/docs/supported-controls.txt).
fn list_controls() {
    print!("{}", control_list());
}

/// The lines `--list-controls` prints, one `[Group],key` per line.
fn control_list() -> String {
    let registry = ControlRegistry::new();
    opendj_engine::create_controls(&registry);
    opendj_engine::instant_double::InstantDoubles::new(&registry);
    broadcast::create_controls(&registry);
    browser::LibraryControls::create(&registry);
    automix::AutoMix::new(&registry);
    waveform_zoom::create_controls(&registry);
    waveform_height::create_controls(&registry);
    let mut keys = registry.keys();
    keys.extend(registry.alias_keys());
    keys.sort();
    keys.iter()
        .map(|k| format!("{},{}\n", k.group, k.item))
        .collect()
}

/// Connects the `Controls` global used by every skin widget to the registry.
/// Names are resolved to an index once; per-frame reads are atomic loads.
/// Resolved controls, indexed by the number handed to the UI.
#[derive(Default)]
struct Resolved {
    handles: Vec<ControlHandle>,
    by_name: HashMap<(String, String), i32>,
}

/// Hooks the skin's controls up to the registry. Returns a count that goes
/// up whenever any control the skin shows changes, so the UI only looks
/// again (and redraws) when something did.
fn bind_controls(app: &AppWindow, registry: Arc<ControlRegistry>) -> impl Fn() -> u64 {
    let handles: Rc<RefCell<Resolved>> = Default::default();
    let controls = app.global::<Controls>();
    controls.set_rate_ranges(ModelRc::new(VecModel::from(
        prefs::RATE_RANGES.map(|r| r as f32).to_vec(),
    )));
    let get = {
        let handles = handles.clone();
        move |i: i32| -> Option<ControlHandle> { handles.borrow().handles.get(i as usize).cloned() }
    };
    {
        let handles = handles.clone();
        controls.on_resolve(move |group, key| {
            let k = (group.to_string(), key.to_string());
            let mut h = handles.borrow_mut();
            if let Some(i) = h.by_name.get(&k) {
                return *i;
            }
            let Some(handle) = registry.get(&k.0, &k.1) else {
                eprintln!("skin refers to unknown control {},{}", k.0, k.1);
                return -1;
            };
            let i = h.handles.len() as i32;
            h.handles.push(handle);
            h.by_name.insert(k, i);
            i
        });
    }
    let g = get.clone();
    controls.on_parameter(move |i, _| g(i).map(|c| c.get_parameter() as f32).unwrap_or(0.0));
    let g = get.clone();
    controls.on_value(move |i, _| g(i).map(|c| c.get() as f32).unwrap_or(0.0));
    // Where a controller's knob or fader is while it waits to pick the
    // control up; -1 while it is where the control is, or not known.
    let g = get.clone();
    controls.on_hardware(move |i, _| {
        g(i).and_then(|c| {
            let hw = opendj_controllers::pickup::hardware_position(c.key())?;
            ((hw - c.get_parameter()).abs() > opendj_controllers::pickup::THRESHOLD)
                .then_some(hw as f32)
        })
        .unwrap_or(-1.0)
    });
    let g = get.clone();
    controls.on_set_parameter(move |i, p| {
        if let Some(c) = g(i) {
            c.set_parameter(p as f64)
        }
    });
    let g = get.clone();
    controls.on_set_value(move |i, v| {
        if let Some(c) = g(i) {
            c.set(v as f64)
        }
    });
    let g = get.clone();
    controls.on_toggle(move |i| {
        if let Some(c) = g(i) {
            c.toggle()
        }
    });
    controls.on_reset(move |i| {
        if let Some(c) = get(i) {
            c.reset()
        }
    });
    move || {
        let h = handles.borrow();
        // Each version only goes up, so their sum moves when any one does;
        // a newly resolved control adds to it too.
        h.handles.iter().map(|c| c.version() as u64).sum::<u64>()
            + h.handles.len() as u64
            + opendj_controllers::pickup::version()
    }
}

#[cfg(test)]
mod control_list_tests {
    /// The website marks mapping lines openDJ doesn't support from this
    /// file. A test rather than a CI step running `--list-controls`, so CI
    /// doesn't build the whole app a second time just for this.
    #[test]
    fn website_list_is_up_to_date() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../website/docs/supported-controls.txt"
        );
        let saved = std::fs::read_to_string(path).unwrap().replace("\r\n", "\n");
        assert!(
            saved == super::control_list(),
            "website/docs/supported-controls.txt is out of date; regenerate it with \
             `cargo run -q -p opendj -- --list-controls > website/docs/supported-controls.txt`"
        );
    }
}

#[cfg(test)]
mod phrase_tip_tests {
    use super::{phrase_bars, Source, Track};
    use std::sync::Arc;

    fn track(bpm: f64, first_beat: f64) -> Track {
        Track {
            id: 0,
            artist: String::new(),
            title: String::new(),
            album: String::new(),
            genre: String::new(),
            rating: 0,
            bpm,
            key: String::new(),
            duration: 240.0,
            first_beat,
            grid: Default::default(),
            source: Source::Synth { seed: 0 },
            waveform: Arc::default(),
            audio: None,
            cover: None,
            info: Default::default(),
        }
    }

    #[test]
    fn the_intro_counts_from_bar_one() {
        // Bar 1 half a second in: the intro runs from 0:00 to bar 17.
        let t = track(96.57, 0.5);
        let bar = 240.0 / 96.57;
        assert_eq!(phrase_bars(&t, 0.0, 0.5 + 16.0 * bar), 16.0);
        assert_eq!(phrase_bars(&t, 0.5 + 16.0 * bar, 0.5 + 48.0 * bar), 32.0);
    }
}

#[cfg(test)]
mod time_tests {
    #[test]
    fn whole_seconds() {
        assert_eq!(super::fmt_seconds(479.96, false), "8:00");
        assert_eq!(super::fmt_seconds(0.2, true), "0:01");
        assert_eq!(super::fmt_seconds(60.0, true), "1:00");
        assert_eq!(super::fmt_seconds(-1.0, true), "0:00");
    }
}

/// File › Export › Mixcloud…: makes the mixed set picked in the list into a
/// Mixcloud MP3 with its tracklist (see `browser::mix_export`). Says so if
/// no mixed set is picked. For any menu that offers it.
pub(crate) fn export_mixcloud(app: &AppWindow) {
    app.global::<FilesUi>()
        .invoke_export_mixcloud(app.get_current_track());
}

#[cfg(test)]
mod output_device_tests {
    use super::{move_to_device, AudioSetup, Role, Route};

    #[test]
    fn covers_become_square_jpegs() {
        let cover = opendj_engine::cover::Cover {
            width: 40,
            height: 20,
            rgba: vec![200; 40 * 20 * 4],
        };
        let jpeg = super::cover_jpeg(&cover, 32);
        assert_eq!(&jpeg[..3], &[0xFF, 0xD8, 0xFF]);
        let back = image::load_from_memory(&jpeg).unwrap();
        assert_eq!((back.width(), back.height()), (32, 32));
    }

    fn route(role: Role, device: &str, pair: u16) -> Route {
        Route {
            role,
            device: device.into(),
            pair,
        }
    }

    #[test]
    fn a_controller_takes_the_master_and_the_headphones_together() {
        // First start: both on the system default.
        let mut s = AudioSetup {
            routes: vec![route(Role::Master, "", 0), route(Role::Headphones, "", 1)],
            ..AudioSetup::default()
        };
        move_to_device(&mut s, 0, "DDJ-FLX10", 4);
        assert_eq!(s.routes[0], route(Role::Master, "DDJ-FLX10", 0));
        assert_eq!(s.routes[1], route(Role::Headphones, "DDJ-FLX10", 1));
    }

    #[test]
    fn headphones_on_their_own_device_stay_there() {
        let mut s = AudioSetup {
            routes: vec![
                route(Role::Master, "", 0),
                route(Role::Headphones, "USB Phones", 0),
            ],
            ..AudioSetup::default()
        };
        move_to_device(&mut s, 0, "DDJ-FLX10", 4);
        assert_eq!(s.routes[1], route(Role::Headphones, "USB Phones", 0));
    }

    #[test]
    fn a_row_moved_to_the_masters_device_takes_the_free_pair() {
        let mut s = AudioSetup {
            routes: vec![
                route(Role::Master, "DDJ-FLX10", 0),
                route(Role::Headphones, "MacBook Pro Speakers", 0),
            ],
            ..AudioSetup::default()
        };
        move_to_device(&mut s, 1, "DDJ-FLX10", 4);
        assert_eq!(s.routes[1], route(Role::Headphones, "DDJ-FLX10", 1));
        // A two-channel device has no pair to spare: the master stays put
        // and the headphones go on its only pair, as before.
        move_to_device(&mut s, 1, "MacBook Pro Speakers", 2);
        assert_eq!(
            s.routes[1],
            route(Role::Headphones, "MacBook Pro Speakers", 0)
        );
        move_to_device(&mut s, 0, "MacBook Pro Speakers", 2);
        assert_eq!(s.routes[0], route(Role::Master, "MacBook Pro Speakers", 0));
    }
}

/// The UI timer's work, once it is set up.
type UiTick = Rc<RefCell<Option<Box<dyn FnMut()>>>>;

fn run_ui_tick(tick: &UiTick) {
    // Never into itself: a frame drawn from inside the tick waits for the next.
    if let Ok(mut tick) = tick.try_borrow_mut() {
        if let Some(tick) = tick.as_mut() {
            tick();
        }
    }
}
