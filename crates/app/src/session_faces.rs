//! Decks that play a Session track on its own show the track's instrument
//! on the same face as an instrument deck: its name and OPEN on the title,
//! the scope, its knobs page by page, the octave and the SCALE, CHORD and
//! ARP tiles. The face reads `[SessionDeckN]` (see
//! `opendj_engine::inputs::session_face_group`), which this keeps in step
//! with the track: the instrument's knobs both ways, OPEN with its window,
//! and the tiles with the track's Scale · Chord · Arp rack (a MIDI Effect
//! Rack put before the instrument the first time a tile turns on).

use std::rc::Rc;

use opendj_control::{ControlHandle, ControlRegistry};
use opendj_engine::inputs::{session_face_group, INSTRUMENT_PARAMETERS};
use opendj_studio_engine::clip::{DeviceInfo, PluginFormat};
use opendj_studio_engine::control::Controls;
use opendj_studio_engine::devices::Settings;
use opendj_studio_engine::midifx::MidiSettings;
use opendj_studio_engine::plugins::Plugins;
use opendj_studio_engine::rack::{self, Kind, ARP_AT, CHORD_AT, ON, SCALE_AT, SCALE_CHORD_ARP};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::{AppWindow, DeckFace, InstrumentsUi};

const DECKS: usize = opendj_engine::NUM_DECKS;

/// The rack's parts in the order the tiles go: Scale, Chord, Arp.
const PARTS: [usize; 3] = [SCALE_AT, CHORD_AT, ARP_AT];

/// The `[SessionDeckN]` controls a face reads and turns.
struct Handles {
    params: Vec<ControlHandle>,
    count: ControlHandle,
    editor: ControlHandle,
    octave: ControlHandle,
    /// `scale_root` and `scale_type`, which the tile's menu picks.
    root: ControlHandle,
    kind: ControlHandle,
    /// `scale_mode` (0 off), `scale_now` (worked out by the engine: 0 for
    /// none, else 1 + scale * 12 + root), `chord_mode` (0 off),
    /// `chord_shape`, `arp`, `arp_mode`, `arp_rate`, `arp_gate`,
    /// `arp_octaves`.
    notes: [ControlHandle; 9],
}

impl Handles {
    fn new(reg: &ControlRegistry, d: usize) -> Option<Self> {
        let g = session_face_group(d);
        let get = |k: &str| reg.get(&g, k);
        Some(Handles {
            params: (1..=INSTRUMENT_PARAMETERS)
                .map(|k| get(&format!("parameter{k}")))
                .collect::<Option<_>>()?,
            count: get("num_parameters")?,
            editor: get("show_editor")?,
            octave: get("octave")?,
            root: get("scale_root")?,
            kind: get("scale_type")?,
            notes: [
                get("scale_mode")?,
                get("scale_now")?,
                get("chord_mode")?,
                get("chord_shape")?,
                get("arp")?,
                get("arp_mode")?,
                get("arp_rate")?,
                get("arp_gate")?,
                get("arp_octaves")?,
            ],
        })
    }

    fn notes(&self) -> [f64; 9] {
        self.notes.each_ref().map(|h| h.get())
    }
}

/// One deck's face, as last written.
#[derive(Default)]
struct Face {
    track: Option<usize>,
    /// The instrument's place in the track's chain.
    device: Option<usize>,
    /// Each knob's value as last written to the face or taken from it.
    written: Vec<f64>,
    names: Vec<String>,
    pages: Vec<String>,
    editor: f64,
    /// The tiles' controls as last written or taken.
    notes: [f64; 9],
    /// The tiles show the track's rack afresh (another track came).
    pull: bool,
}

pub(crate) struct Faces {
    model: Rc<VecModel<DeckFace>>,
    faces: Vec<Face>,
    handles: Vec<Handles>,
}

impl Faces {
    pub(crate) fn new(reg: &ControlRegistry) -> Self {
        let model = Rc::new(VecModel::from(vec![DeckFace { track: -1 }; DECKS]));
        let handles: Vec<Handles> = (0..DECKS).filter_map(|d| Handles::new(reg, d)).collect();
        let faces = (0..DECKS)
            .map(|d| Face {
                notes: handles.get(d).map_or([0.0; 9], Handles::notes),
                ..Face::default()
            })
            .collect();
        Faces {
            model,
            faces,
            handles,
        }
    }

    pub(crate) fn model(&self) -> ModelRc<DeckFace> {
        ModelRc::from(self.model.clone())
    }

    /// The octave keys play in on the deck showing track `t`, if one does.
    pub(crate) fn octave_of(&self, t: usize) -> i32 {
        self.faces
            .iter()
            .zip(&self.handles)
            .find(|(f, _)| f.track == Some(t))
            .map_or(0, |(_, h)| h.octave.get().round() as i32)
    }

    /// Keeps each deck's face in step with the track it shows (`shown`,
    /// deck by deck).
    pub(crate) fn update(
        &mut self,
        app: &AppWindow,
        c: &Controls,
        plugins: &Plugins,
        shown: [Option<usize>; DECKS],
    ) {
        let mut titles_changed = false;
        for (d, t) in shown.into_iter().enumerate() {
            let (Some(face), Some(h)) = (self.faces.get_mut(d), self.handles.get(d)) else {
                continue;
            };
            if face.track != t {
                face.track = t;
                face.device = None;
                face.written.clear();
                face.pull = true;
                titles_changed = true;
                if let Some(mut row) = self.model.row_data(d) {
                    row.track = t.map_or(-1, |t| t as i32);
                    self.model.set_row_data(d, row);
                }
                if t.is_none() {
                    h.count.set(0.0);
                    face.names.clear();
                    face.pages.clear();
                    show_names(app, d, face);
                }
            }
            let Some(t) = t else {
                continue;
            };
            let chain = c.devices(t);
            let device = instrument_of(&chain);
            if device != face.device {
                face.device = device;
                face.written.clear();
                titles_changed = true;
            }
            knobs(app, c, d, t, face, h);
            if let Some(i) = device {
                let editor = h.editor.get();
                if editor != face.editor {
                    face.editor = editor;
                    if chain.get(i).is_some_and(|x| x.plugin.is_some()) {
                        plugins.toggle_window(t, i);
                    }
                }
            }
            tiles(c, plugins, t, &chain, face, h);
        }
        if titles_changed {
            self.show_titles(app, c);
        }
    }

    /// The decks' instrument names, formats and colours for their titles.
    fn show_titles(&self, app: &AppWindow, c: &Controls) {
        let ui = app.global::<InstrumentsUi>();
        let mut names = Vec::new();
        let mut formats = Vec::new();
        let mut colors = Vec::new();
        for f in &self.faces {
            let device = f
                .track
                .zip(f.device)
                .and_then(|(t, i)| c.devices(t).get(i).cloned());
            let track = f.track.and_then(|t| c.tracks().get(t).cloned());
            names.push(SharedString::from(match (&device, &track) {
                (Some(d), _) => d.name.clone(),
                (None, Some(t)) => t.name.clone(),
                _ => String::new(),
            }));
            formats.push(SharedString::from(device.as_ref().map_or("", format_of)));
            // The instrument face's own colour, as for a plug-in with none.
            colors.push(13);
        }
        ui.set_session_names(ModelRc::new(VecModel::from(names)));
        ui.set_session_formats(ModelRc::new(VecModel::from(formats)));
        ui.set_session_colors(ModelRc::new(VecModel::from(colors)));
    }
}

/// The track's instrument: the first device that plays notes.
fn instrument_of(chain: &[DeviceInfo]) -> Option<usize> {
    chain.iter().position(|d| {
        d.builtin.as_ref().is_some_and(Settings::is_instrument)
            || d.plugin.as_ref().is_some_and(|p| p.instrument)
    })
}

/// A plug-in's format as the deck's chip names it; empty for a built-in.
fn format_of(d: &DeviceInfo) -> &'static str {
    match d.plugin.as_ref().map(|p| &p.format) {
        Some(PluginFormat::Au(_)) => "AU",
        Some(PluginFormat::Vst3(_)) => "VST3",
        Some(PluginFormat::Named) => "",
        Some(_) => "CLAP",
        None => "",
    }
}

/// The instrument's knobs: a turn on the deck goes to the instrument, and
/// the instrument's own moves (its window, the Session's device bar) show.
fn knobs(app: &AppWindow, c: &Controls, d: usize, t: usize, face: &mut Face, h: &Handles) {
    let Some(i) = face.device else {
        if !face.names.is_empty() || h.count.get() != 0.0 {
            h.count.set(0.0);
            face.names.clear();
            face.pages.clear();
            show_names(app, d, face);
        }
        return;
    };
    let builtin = c.builtin(t, i);
    let (names, values, pages): (Vec<String>, Vec<f64>, Vec<String>) = match &builtin {
        Some(b) => {
            let params = b.params();
            (
                params.iter().map(|p| p.name.clone()).collect(),
                params.iter().map(|p| f64::from(p.norm())).collect(),
                Vec::new(),
            )
        }
        None => match c.plugin_knobs(t, i) {
            Some(page) => (
                page.knobs.iter().map(|k| k.name.clone()).collect(),
                page.knobs.iter().map(|k| f64::from(k.value)).collect(),
                page.pages,
            ),
            None => (Vec::new(), Vec::new(), Vec::new()),
        },
    };
    let n = names.len().min(h.params.len());
    if face.names.len() != n || face.names[..] != names[..n] || face.pages != pages {
        face.names = names[..n].to_vec();
        face.pages = pages;
        h.count.set(n as f64);
        show_names(app, d, face);
    }
    if face.written.len() != n {
        face.written = values[..n].to_vec();
        for (k, v) in face.written.iter().enumerate() {
            h.params[k].set(*v);
        }
        return;
    }
    for k in 0..n {
        let on_deck = h.params[k].get();
        if (on_deck - face.written[k]).abs() > 1e-6 {
            // Turned on the deck.
            face.written[k] = on_deck;
            match &builtin {
                Some(b) => {
                    if let Some(p) = b.params().get(k) {
                        c.set_device_param(t, i, k, p.at_norm(on_deck as f32));
                    }
                }
                None => c.set_plugin_knob(t, i, k, on_deck as f32),
            }
        } else if (values[k] - face.written[k]).abs() > 1e-6 {
            face.written[k] = values[k];
            h.params[k].set(values[k]);
        }
    }
}

/// The knob names and page names on deck `d`'s face.
fn show_names(app: &AppWindow, d: usize, face: &Face) {
    let names: Vec<SharedString> = face.names.iter().map(SharedString::from).collect();
    let pages: Vec<SharedString> = face.pages.iter().map(SharedString::from).collect();
    crate::instrument_slots::update(app, crate::instrument_slots::session_slot(d), |v| {
        v.param_names = ModelRc::new(VecModel::from(names));
        v.page_names = ModelRc::new(VecModel::from(pages));
    });
}

/// The engine's arpeggiator orders (`opendj_engine::arp::MODES`) as the
/// Arpeggiator's styles: Up, Down, Up Down, Random (5), Played (4).
const ARP_STYLE: [f32; 5] = [0.0, 1.0, 2.0, 5.0, 4.0];

/// The engine's scale `s` (`opendj_engine::scale::SCALES`) as the Scale
/// device's, by name.
fn studio_scale(s: usize) -> Option<usize> {
    let name = opendj_engine::scale::SCALES.get(s)?;
    let name = if *name == "Blues" {
        "Minor Blues"
    } else {
        name
    };
    opendj_studio_engine::scale::SCALES
        .iter()
        .position(|x| x.name.eq_ignore_ascii_case(name))
}

/// The engine's scale for the Scale device's scale `s`, when it has it.
fn engine_scale(s: usize) -> Option<usize> {
    let name = opendj_studio_engine::scale::SCALES.get(s)?.name;
    let name = if name == "Minor Blues" { "Blues" } else { name };
    opendj_engine::scale::SCALES
        .iter()
        .position(|x| x.eq_ignore_ascii_case(name))
}

/// A chord tile's choice (`opendj_engine::scale::CHORDS`) as the Chord
/// device's added notes: the Scale after it pulls them into the scale.
fn chord_shifts(mode: u8, shape: u32) -> [i8; 6] {
    let mut out = [0i8; 6];
    let notes: Vec<i8> = match mode {
        opendj_engine::scale::TRIAD => vec![4, 7],
        opendj_engine::scale::SEVENTH => vec![4, 7, 11],
        opendj_engine::scale::POWER => vec![7, 12],
        opendj_engine::scale::MINE => (1..24).filter(|s| shape >> s & 1 == 1).collect(),
        _ => Vec::new(),
    };
    for (o, n) in out.iter_mut().zip(notes) {
        *o = n;
    }
    out
}

/// The tiles: a change on the deck goes to the track's Scale · Chord · Arp
/// rack (made the first time a tile turns on), and the rack's parts going
/// on or off elsewhere show on them.
fn tiles(
    c: &Controls,
    plugins: &Plugins,
    t: usize,
    chain: &[DeviceInfo],
    face: &mut Face,
    h: &Handles,
) {
    let now = h.notes();
    let [scale_mode, _, chord_mode, _, arp, ..] = now;
    if face.notes[1] < 0.0 {
        // The scale the engine worked out for the track's rack.
        face.notes[1] = now[1];
    }
    let was = face.notes;
    let changed = |k: usize| (now[k] - was[k]).abs() > 1e-6;
    let rack_at = note_rack(chain);
    let wants = [scale_mode > 0.0, chord_mode > 0.0, arp > 0.0];
    if std::mem::take(&mut face.pull) {
        // Another track: its rack's parts, or all off without one.
        let parts = rack_at.map_or([false; 3], |(_, p)| p);
        h.notes[0].set(if parts[0] {
            f64::from(opendj_engine::scale::PICKED)
        } else {
            0.0
        });
        h.notes[2].set(if parts[1] {
            f64::from(opendj_engine::scale::TRIAD)
        } else {
            0.0
        });
        h.notes[4].set(if parts[2] { 1.0 } else { 0.0 });
        if let Some((at, _)) = rack_at {
            if let Some(Settings::Midi(MidiSettings::Scale { root, scale })) =
                inner(chain, at, SCALE_AT)
            {
                h.root.set(f64::from(root));
                if let Some(s) = engine_scale(usize::from(scale)) {
                    h.kind.set(s as f64);
                }
            }
        }
        // `scale_now` follows on the engine's next block: counted as
        // the rack's own then, not a turn.
        face.notes = h.notes();
        face.notes[1] = -1.0;
        return;
    }
    if (0..9).any(changed) {
        face.notes = now;
        let Some((at, parts)) = rack_at else {
            // No rack yet: the first tile on brings one.
            if let Some(part) = wants.iter().position(|&w| w) {
                let mut fresh = fresh_rack(part);
                if let Some(Settings::Rack(r)) = &mut fresh.builtin {
                    for (p, on) in wants.iter().enumerate() {
                        r.set(rack::inner(0, PARTS[p], ON), if *on { 1.0 } else { 0.0 });
                    }
                    write_settings(&mut |k, v| r.set(k, v), now, &|_| true);
                }
                plugins.insert(t, 0, fresh);
            }
            return;
        };
        for (p, (&want, &on)) in wants.iter().zip(&parts).enumerate() {
            if want != on {
                c.set_device_param(
                    t,
                    at,
                    rack::inner(0, PARTS[p], ON),
                    if want { 1.0 } else { 0.0 },
                );
            }
        }
        write_settings(&mut |k, v| c.set_device_param(t, at, k, v), now, &changed);
        return;
    }
    // Nothing turned on the deck: the rack's parts going on or off (the
    // Session's device bar) show on the tiles.
    let Some((at, parts)) = rack_at else {
        return;
    };
    let mut set = |k: usize, v: f64| {
        h.notes[k].set(v);
        face.notes[k] = v;
    };
    if parts[0] != wants[0] {
        if parts[0] {
            // The rack's own scale, where the tile has it.
            if let Some(Settings::Midi(MidiSettings::Scale { root, scale })) =
                inner(chain, at, SCALE_AT)
            {
                h.root.set(f64::from(root));
                if let Some(s) = engine_scale(usize::from(scale)) {
                    h.kind.set(s as f64);
                }
            }
            set(0, f64::from(opendj_engine::scale::PICKED));
        } else {
            set(0, 0.0);
        }
    }
    if parts[1] != wants[1] {
        set(
            2,
            if parts[1] {
                f64::from(opendj_engine::scale::TRIAD)
            } else {
                0.0
            },
        );
    }
    if parts[2] != wants[2] {
        set(4, if parts[2] { 1.0 } else { 0.0 });
    }
}

/// Writes the tiles' settings (`notes`, as [`Handles::notes`]) that
/// `changed` (by place) into the rack's Scale, Chord and Arpeggiator
/// through `set` (a rack index, value): the rest stay as set elsewhere.
fn write_settings(
    set: &mut dyn FnMut(usize, f32),
    notes: [f64; 9],
    changed: &dyn Fn(usize) -> bool,
) {
    let [_, scale_now, chord_mode, chord_shape, _, arp_mode, arp_rate, arp_gate, arp_octaves] =
        notes;
    let now = scale_now.round() as usize;
    if now > 0 && changed(1) {
        let (s, root) = ((now - 1) / 12, (now - 1) % 12);
        if let Some(scale) = studio_scale(s) {
            set(rack::inner(0, SCALE_AT, 0), root as f32);
            set(rack::inner(0, SCALE_AT, 1), scale as f32);
        }
    }
    let mode = chord_mode.round().max(0.0) as u8;
    if mode > 0 && (changed(2) || changed(3)) {
        for (k, s) in chord_shifts(mode, chord_shape.max(0.0) as u32)
            .iter()
            .enumerate()
        {
            set(rack::inner(0, CHORD_AT, k), f32::from(*s));
        }
    }
    if changed(5) {
        let style = ARP_STYLE[(arp_mode.round().max(0.0) as usize).min(ARP_STYLE.len() - 1)];
        set(rack::inner(0, ARP_AT, 0), style);
    }
    if changed(6) {
        let per_beat = opendj_engine::arp::RATES
            [(arp_rate.round().max(0.0) as usize).min(opendj_engine::arp::RATES.len() - 1)]
        .1;
        let note = opendj_studio_engine::fx::nearest_note(1.0 / per_beat);
        set(rack::inner(0, ARP_AT, 1), note as f32);
    }
    if changed(7) {
        set(rack::inner(0, ARP_AT, 2), arp_gate as f32);
    }
    if changed(8) {
        set(rack::inner(0, ARP_AT, 3), arp_octaves.round() as f32);
    }
}

/// Device `at` of the first chain of the rack at `rack` in `chain`.
fn inner(chain: &[DeviceInfo], rack: usize, at: usize) -> Option<Settings> {
    let Some(Settings::Rack(r)) = &chain.get(rack)?.builtin else {
        return None;
    };
    r.branches.first()?.devices.get(at)?.builtin.clone()
}

/// The chain's Scale · Chord · Arp rack: its place, and Scale, Chord and
/// Arp on. Any MIDI Effect Rack whose first chain runs Chord, Scale and
/// Arpeggiator in its places counts, renamed or not.
fn note_rack(chain: &[DeviceInfo]) -> Option<(usize, [bool; 3])> {
    chain.iter().enumerate().find_map(|(i, d)| {
        let Some(Settings::Rack(r)) = &d.builtin else {
            return None;
        };
        let devices = &r.branches.first()?.devices;
        let named = |at: usize, name: &str| devices.get(at).is_some_and(|x| x.name == name);
        let fits = r.kind == Kind::Midi
            && named(CHORD_AT, "Chord")
            && named(SCALE_AT, "Scale")
            && named(ARP_AT, "Arpeggiator");
        fits.then(|| (i, PARTS.map(|at| devices[at].on)))
    })
}

/// A new Scale · Chord · Arp rack with only part `part` on.
fn fresh_rack(part: usize) -> DeviceInfo {
    let mut r = rack::scale_chord_arp();
    for (p, at) in PARTS.iter().enumerate() {
        if p != part {
            r.set(rack::inner(0, *at, ON), 0.0);
        }
    }
    DeviceInfo {
        name: SCALE_CHORD_ARP.into(),
        kind: "Built-in".into(),
        on: true,
        plugin: None,
        builtin: Some(Settings::Rack(r)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tiles_scales_are_the_scale_devices_both_ways() {
        for s in 0..opendj_engine::scale::SCALES.len() {
            let studio = studio_scale(s).expect("each tile scale has a Scale device scale");
            assert_eq!(engine_scale(studio), Some(s));
        }
    }

    #[test]
    fn a_chord_tile_adds_its_notes() {
        assert_eq!(
            chord_shifts(opendj_engine::scale::TRIAD, 0),
            [4, 7, 0, 0, 0, 0]
        );
        assert_eq!(chord_shifts(opendj_engine::scale::CHORD_OFF, 0), [0; 6]);
        // Mine: a bit a semitone above the key (the key itself left out).
        let shape = 1 | 1 << 3 | 1 << 7;
        assert_eq!(
            chord_shifts(opendj_engine::scale::MINE, shape),
            [3, 7, 0, 0, 0, 0]
        );
    }

    #[test]
    fn the_first_tile_on_brings_a_rack_with_only_that_part_on() {
        for part in 0..3 {
            let chain = vec![fresh_rack(part)];
            let (at, parts) = note_rack(&chain).expect("found");
            assert_eq!(at, 0);
            let want: Vec<bool> = (0..3).map(|p| p == part).collect();
            assert_eq!(parts.to_vec(), want);
        }
    }

    #[test]
    fn only_changed_settings_reach_the_rack() {
        let mut written = Vec::new();
        let mut notes = [0.0; 9];
        notes[7] = 0.8;
        write_settings(&mut |k, v| written.push((k, v)), notes, &|k| k == 7);
        assert_eq!(written, vec![(rack::inner(0, ARP_AT, 2), 0.8)]);
    }
}
