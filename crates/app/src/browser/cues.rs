//! The side panel's Cues tab: the hot cues, memory cues and saved loops of
//! the track on a deck, to name, colour, move between pads and memory, and
//! jump to. Prep's pads show the names and colours set here.
//!
//! The cues the deck shows are in [`super::CueWatch::saved`], which
//! [`Browser::keep`] keeps up to date from the deck's pads; an edit here
//! changes that list, saves it, and sets the pads to match.

use opendj_control::{ControlHandle, ControlRegistry};
use opendj_engine::{
    deck_group, Hotcue, Marker, MarkerKind, Track, MEMORY_CUE, NUM_DECKS, NUM_HOTCUES,
};
use slint::{Color, ComponentHandle, ModelRc, SharedString, VecModel};

use super::Browser;
use crate::{AppWindow, CueList, CueNames, CueRow, SmartCuesUi};

/// The hot cue colours, as `Theme.hotcues`, for pads and the colour dot.
pub(super) const PALETTE: [u32; 8] = [
    0x0064c8, 0x04bc00, 0xdcb800, 0xc45800, 0xc0002c, 0xc42874, 0x7838c4, 0x10bcbc,
];
/// A memory cue's colour until one is picked: the app's lilac.
const MEMORY_COLOR: u32 = 0xb69cff;
/// The Prep layout's number (see `PREP_LAYOUT` in main.rs).
const PREP_LAYOUT: i32 = 3;
/// Mixxx's hotcue_N_type for a cue and a saved loop.
const CUE_TYPE: f64 = 1.0;
const LOOP_TYPE: f64 = 4.0;

/// A deck's pad controls: enabled, position, end, type.
struct Pad {
    enabled: ControlHandle,
    position: ControlHandle,
    end: ControlHandle,
    kind: ControlHandle,
}

/// A deck's controls the tab reads and sets.
pub(super) struct DeckCues {
    pads: Vec<Pad>,
    pub(super) playposition: ControlHandle,
    pub(super) duration: ControlHandle,
    pub(super) loop_enabled: ControlHandle,
    pub(super) loop_start: ControlHandle,
    pub(super) loop_end: ControlHandle,
    /// The main cue point and play, for CALL while paused.
    pub(super) cue_point: ControlHandle,
    pub(super) play: ControlHandle,
    /// CALL: presses of `memory_prev` and `memory_next`.
    pub(super) memory_call: [crate::automix::Press; 2],
    /// MEMORY and DELETE: presses of `memory_set` and `memory_delete`.
    pub(super) memory_edit: [crate::automix::Press; 2],
    /// The saved loop to play, and the press that plays it.
    saved_loop: [ControlHandle; 2],
    saved_loop_activate: ControlHandle,
    /// The hot cue bank shown: 0 = A, 1 = B.
    pub(super) bank: ControlHandle,
}

pub(super) struct CueState {
    pub(super) decks: Vec<DeckCues>,
    /// The cues shown, in their order in the list.
    rows: Vec<Hotcue>,
    /// What the list was made from, so it is made again only on a change.
    shown: Option<(usize, Option<usize>, Vec<Hotcue>, bool)>,
    /// Prep's Automix pads as shown: deck 1's track and its two points.
    mix_shown: Option<(Option<usize>, [Option<f64>; 2])>,
    /// The hot cue names the decks' pads show, deck by deck.
    names_shown: Vec<String>,
}

impl CueState {
    pub(super) fn new(registry: &ControlRegistry) -> Self {
        let decks = (0..NUM_DECKS)
            .map(|d| {
                let g = deck_group(d);
                let c = |k: &str| registry.get(&g, k).expect("deck control");
                DeckCues {
                    pads: (1..=NUM_HOTCUES)
                        .map(|n| Pad {
                            enabled: c(&format!("hotcue_{n}_enabled")),
                            position: c(&format!("hotcue_{n}_position")),
                            end: c(&format!("hotcue_{n}_endposition")),
                            kind: c(&format!("hotcue_{n}_type")),
                        })
                        .collect(),
                    playposition: c("playposition"),
                    duration: c("duration"),
                    loop_enabled: c("loop_enabled"),
                    loop_start: c("loop_start_position"),
                    loop_end: c("loop_end_position"),
                    cue_point: c("cue_point"),
                    play: c("play"),
                    memory_call: ["memory_prev", "memory_next"]
                        .map(|k| crate::automix::Press::new(c(k))),
                    memory_edit: ["memory_set", "memory_delete"]
                        .map(|k| crate::automix::Press::new(c(k))),
                    saved_loop: [c("saved_loop_start"), c("saved_loop_end")],
                    saved_loop_activate: c("saved_loop_activate"),
                    bank: c("hotcue_page"),
                }
            })
            .collect();
        Self {
            decks,
            rows: Vec::new(),
            shown: None,
            mix_shown: None,
            names_shown: Vec::new(),
        }
    }
}

/// The colour a cue shows: its own, else its pad's, else lilac.
pub(super) fn shown_color(c: &Hotcue) -> u32 {
    c.color.unwrap_or(if c.is_memory() {
        MEMORY_COLOR
    } else {
        PALETTE[c.number % PALETTE.len()]
    })
}

/// A track's cues as its row's mini waveform marks them, in the order
/// drawn: memory cues, then saved loops, then hot cues on top.
pub(super) fn list_marks(t: &Track) -> Vec<crate::ListCue> {
    let length = if t.duration > 0.0 {
        t.duration
    } else {
        t.audio.as_ref().map_or(0.0, |a| a.duration())
    };
    if length <= 0.0 {
        return Vec::new();
    }
    let mut cues: Vec<&Hotcue> = t.info.hotcues.iter().collect();
    cues.sort_by_key(|c| (!c.is_memory(), c.end.is_none()));
    cues.into_iter()
        .filter(|c| c.seconds >= 0.0 && c.seconds <= length)
        .map(|c| crate::ListCue {
            at: (c.seconds / length) as f32,
            end: c.end.map_or(-1.0, |e| (e.min(length) / length) as f32),
            color: color(shown_color(c)),
            memory: c.is_memory(),
        })
        .collect()
}

fn color(rgb: u32) -> Color {
    Color::from_rgb_u8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

/// m:ss.t, as the pads show it.
fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0);
    let minutes = (s / 60.0).floor();
    let secs = s - minutes * 60.0;
    format!("{}:{:04.1}", minutes as u64, (secs * 10.0).floor() / 10.0)
}

/// Where a cue is, by bar, or how long a loop is.
fn detail(t: Option<&Track>, c: &Hotcue) -> String {
    let Some(t) = t.filter(|t| t.bpm > 0.0) else {
        return match c.end {
            Some(end) => format!("{:.1} s", end - c.seconds),
            None => String::new(),
        };
    };
    match c.end {
        Some(end) => {
            let bars = (t.beat_at(end) - t.beat_at(c.seconds)) / 4.0;
            let bars = (bars * 4.0).round() / 4.0;
            if bars == 1.0 {
                "1 bar".into()
            } else {
                format!("{bars} bars")
            }
        }
        None => {
            let beat = t.beat_at(c.seconds) - crate::beat_counter::first_bar_beat(t);
            let bar = (beat / 4.0 + 1e-6).floor() as i64 + 1;
            if bar < 1 {
                "before bar 1".into()
            } else {
                format!("bar {bar}")
            }
        }
    }
}

/// The names Automix reads its points by (as imported ones): where a
/// track is mixed in, and where it is mixed out.
const MIX_POINTS: [&str; 2] = ["realStart", "fadeStart"];

/// A track's Automix point `name`.
fn mix_point(t: &Track, name: &str) -> Option<f64> {
    t.info
        .markers
        .iter()
        .find(|m| m.kind == MarkerKind::Automix && m.name == name)
        .map(|m| m.seconds)
}

/// The saved loops among `cues` (memory cues with an end), in time order.
fn saved_loops(cues: &[Hotcue]) -> Vec<&Hotcue> {
    let mut loops: Vec<&Hotcue> = cues
        .iter()
        .filter(|c| c.is_memory() && c.end.is_some())
        .collect();
    loops.sort_by(|a, b| a.seconds.total_cmp(&b.seconds));
    loops
}

/// The memory cues among `cues` (no end), in time order.
fn memory_cues(cues: &[Hotcue]) -> Vec<&Hotcue> {
    let mut marks: Vec<&Hotcue> = cues
        .iter()
        .filter(|c| c.is_memory() && c.end.is_none())
        .collect();
    marks.sort_by(|a, b| a.seconds.total_cmp(&b.seconds));
    marks
}

/// The next free memory cue number.
fn next_memory(cues: &[Hotcue]) -> usize {
    cues.iter()
        .filter(|c| c.is_memory())
        .map(|c| c.number + 1)
        .max()
        .unwrap_or(MEMORY_CUE)
}

impl Browser {
    pub(super) fn install_cues(
        app: &AppWindow,
        with: &(impl Fn(&dyn Fn(&mut Browser)) + Clone + 'static),
    ) {
        let ui = app.global::<CueList>();
        let w = with.clone();
        ui.on_pick_deck(move |d| {
            w(&|b| {
                if let Some(app) = b.app.upgrade() {
                    app.global::<CueList>().set_deck(d.clamp(0, 1));
                }
                b.refresh_cues();
            })
        });
        // A deck pad renamed in place (right-click a hot cue pad).
        let w = with.clone();
        app.global::<CueNames>()
            .on_rename(move |deck, number, name| {
                let name = name.trim().to_string();
                let (Ok(deck), Ok(number)) = (usize::try_from(deck), usize::try_from(number))
                else {
                    return;
                };
                w(&|b| {
                    if deck < NUM_DECKS {
                        b.change_cues(deck, |cues| {
                            if let Some(c) = cues.iter_mut().find(|c| c.number == number) {
                                c.name = name.clone();
                            }
                        })
                    }
                })
            });
        let w = with.clone();
        ui.on_rename(move |row, name| {
            let name = name.trim().to_string();
            w(&|b| b.edit_cue(row, |c| c.name = name.clone()))
        });
        let w = with.clone();
        ui.on_recolor(move |row| {
            w(&|b| {
                b.edit_cue(row, |c| {
                    let now = shown_color(c);
                    let next = PALETTE
                        .iter()
                        .position(|&p| p == now)
                        .map_or(0, |i| (i + 1) % PALETTE.len());
                    c.color = Some(PALETTE[next]);
                })
            })
        });
        let w = with.clone();
        ui.on_renumber(move |row, pad| w(&|b| b.renumber_cue(row, pad)));
        let w = with.clone();
        ui.on_remove(move |row| w(&|b| b.remove_cue(row)));
        let w = with.clone();
        ui.on_go(move |row| w(&|b| b.go_to_cue(row)));
        let w = with.clone();
        ui.on_add_memory(move || w(&|b| b.add_memory_cue()));
        let w = with.clone();
        ui.on_loop_pad(move |slot, clear| w(&|b| b.press_loop_pad(slot, clear)));
        let w = with.clone();
        ui.on_mix_pad(move |which, clear| w(&|b| b.press_mix_pad(which, clear)));
        let w = with.clone();
        ui.on_memory_pad(move |slot, clear| w(&|b| b.press_memory_pad(slot, clear)));
        // The Smart Cues bank menu, and Save Smart Cues on list rows.
        let smart = app.global::<SmartCuesUi>();
        let w = with.clone();
        smart.on_bank(move |deck, action| {
            if let Ok(deck) = usize::try_from(deck) {
                w(&|b| b.smart_bank(deck, action))
            }
        });
        let w = with.clone();
        smart.on_save_rows(move |first, last| w(&|b| b.save_smart_rows(first, last)));
    }

    /// The deck the tab follows: deck 1 in Prep.
    pub(super) fn cue_deck(&self) -> usize {
        let Some(app) = self.app.upgrade() else {
            return 0;
        };
        if app.get_layout() == PREP_LAYOUT {
            0
        } else {
            app.global::<CueList>().get_deck().clamp(0, 1) as usize
        }
    }

    /// The track on `deck`, from the library.
    pub(super) fn cue_track(&self, deck: usize) -> Option<&std::sync::Arc<Track>> {
        self.loaded[deck]
            .and_then(|id| self.index_of.get(&id))
            .map(|&i| &self.library[i])
    }

    /// Puts `cue` on its pad of the deck.
    pub(super) fn set_pad(&self, deck: usize, cue: &Hotcue) {
        let Some(pad) = self
            .cues
            .decks
            .get(deck)
            .and_then(|d| d.pads.get(cue.number))
        else {
            return;
        };
        pad.position.set(cue.seconds);
        pad.end.set(cue.end.unwrap_or(-1.0));
        pad.kind.set(if cue.end.is_some() {
            LOOP_TYPE
        } else {
            CUE_TYPE
        });
        pad.enabled.set_bool(true);
    }

    /// Empties the deck's pad `number`.
    pub(super) fn clear_pad(&self, deck: usize, number: usize) {
        let Some(pad) = self.cues.decks.get(deck).and_then(|d| d.pads.get(number)) else {
            return;
        };
        pad.enabled.set_bool(false);
        pad.kind.set(0.0);
        pad.end.set(-1.0);
    }

    /// The cues of the deck's track, as the deck has them now: the saved
    /// ones and the Smart cues shown beside them.
    pub(super) fn deck_cues(&self, deck: usize) -> Vec<Hotcue> {
        match (self.loaded[deck], self.watch[deck].track) {
            (Some(id), Some((watched, _))) if id == watched => {
                super::smart_cues::shown(&self.watch[deck])
            }
            _ => self
                .cue_track(deck)
                .map(|t| t.info.hotcues.clone())
                .unwrap_or_default(),
        }
    }

    /// Lists the deck's cues again, when they changed. Called every frame.
    pub(super) fn refresh_cues(&mut self) {
        let Some(app) = self.app.upgrade() else {
            return;
        };
        self.refresh_pad_names(&app);
        let deck = self.cue_deck();
        let prep = app.get_layout() == PREP_LAYOUT;
        if prep {
            self.refresh_mix_pads(&app);
        }
        // Cues and Checklist are Prep's tabs: out of Prep, the first tab
        // that shows.
        super::side_tabs::keep_open_tab(&app, prep);
        let cues = self.deck_cues(deck);
        let key = (deck, self.loaded[deck], cues.clone(), prep);
        if self.cues.shown.as_ref() == Some(&key) {
            return;
        }
        let track = self.cue_track(deck).cloned();
        let mut rows = cues.clone();
        rows.sort_by(|a, b| {
            a.seconds
                .total_cmp(&b.seconds)
                .then(a.number.cmp(&b.number))
        });
        let ui = app.global::<CueList>();
        ui.set_prep(prep);
        ui.set_title(
            track
                .as_ref()
                .map(|t| {
                    if t.artist.is_empty() {
                        t.title.clone()
                    } else {
                        format!("{} · {}", t.artist, t.title)
                    }
                })
                .unwrap_or_default()
                .into(),
        );
        let model: Vec<CueRow> = rows
            .iter()
            .map(|c| CueRow {
                pad: if c.is_memory() || c.number >= NUM_HOTCUES {
                    -1
                } else {
                    c.number as i32
                },
                is_loop: c.end.is_some(),
                time: clock(c.seconds).into(),
                detail: detail(track.as_deref(), c).into(),
                name: SharedString::from(c.name.as_str()),
                color: color(shown_color(c)),
            })
            .collect();
        ui.set_rows(ModelRc::new(VecModel::from(model)));
        // Prep's pads are deck 1's.
        let pad_cues = if deck == 0 {
            cues.clone()
        } else {
            self.deck_cues(0)
        };
        let pad = |n: usize| pad_cues.iter().find(|c| c.number == n);
        let names: Vec<SharedString> = (0..NUM_HOTCUES)
            .map(|n| pad(n).map(|c| c.name.as_str().into()).unwrap_or_default())
            .collect();
        let colors: Vec<Color> = (0..NUM_HOTCUES)
            .map(|n| {
                pad(n)
                    .and_then(|c| c.color)
                    .map_or(Color::from_argb_u8(0, 0, 0, 0), color)
            })
            .collect();
        let pad_track = self.cue_track(0).cloned();
        let loops: Vec<CueRow> = saved_loops(&pad_cues)
            .into_iter()
            .take(NUM_HOTCUES)
            .map(|c| CueRow {
                pad: -1,
                is_loop: true,
                time: clock(c.seconds).into(),
                detail: detail(pad_track.as_deref(), c).into(),
                name: SharedString::from(c.name.as_str()),
                color: color(shown_color(c)),
            })
            .collect();
        ui.set_prep_loops(ModelRc::new(VecModel::from(loops)));
        let marks: Vec<CueRow> = memory_cues(&pad_cues)
            .into_iter()
            .take(NUM_HOTCUES)
            .map(|c| CueRow {
                pad: -1,
                is_loop: false,
                time: clock(c.seconds).into(),
                detail: detail(pad_track.as_deref(), c).into(),
                name: SharedString::from(c.name.as_str()),
                color: color(shown_color(c)),
            })
            .collect();
        ui.set_prep_memory(ModelRc::new(VecModel::from(marks)));
        ui.set_pad_names(ModelRc::new(VecModel::from(names)));
        ui.set_pad_colors(ModelRc::new(VecModel::from(colors)));
        self.cues.rows = rows;
        self.cues.shown = Some(key);
    }

    /// Gives the decks' hot cue pads their cues' names (Smart cues' section
    /// names among them), when they change.
    fn refresh_pad_names(&mut self, app: &AppWindow) {
        let names: Vec<String> = (0..NUM_DECKS)
            .flat_map(|d| {
                let cues = if self.loaded[d].is_some() {
                    self.deck_cues(d)
                } else {
                    Vec::new()
                };
                (0..NUM_HOTCUES).map(move |n| {
                    cues.iter()
                        .find(|c| c.number == n)
                        .map(|c| c.name.clone())
                        .unwrap_or_default()
                })
            })
            .collect();
        if names == self.cues.names_shown {
            return;
        }
        let model: Vec<SharedString> = names.iter().map(|n| n.as_str().into()).collect();
        app.global::<CueNames>()
            .set_names(ModelRc::new(VecModel::from(model)));
        self.cues.names_shown = names;
    }

    /// Changes the deck's cues with `change`, saves them and sets the pads
    /// whose cue changed.
    pub(super) fn change_cues(&mut self, deck: usize, change: impl FnOnce(&mut Vec<Hotcue>)) {
        let Some(id) = self.loaded[deck] else {
            return;
        };
        let before = self.deck_cues(deck);
        let mut cues = before.clone();
        change(&mut cues);
        let watched = self.watch[deck].track.map(|(t, _)| t) == Some(id);
        // An unchanged list still keeps a Smart set shown (Save Smart Cues).
        if cues == before && !(watched && !self.watch[deck].smart.is_empty()) {
            return;
        }
        if watched {
            // Own cues the kept Smart cues covered become memory cues.
            super::smart_cues::keep_hidden(&self.watch[deck], &mut cues);
        }
        // The pads first, so the deck's next look at them finds these cues.
        let d = &self.cues.decks[deck];
        for (n, pad) in d.pads.iter().enumerate() {
            let was = before.iter().find(|c| c.number == n);
            let now = cues.iter().find(|c| c.number == n);
            let same = |a: &Hotcue, b: &Hotcue| a.seconds == b.seconds && a.end == b.end;
            match (was, now) {
                (Some(a), Some(b)) if same(a, b) => {}
                (_, Some(c)) => {
                    pad.position.set(c.seconds);
                    pad.end.set(c.end.unwrap_or(-1.0));
                    pad.kind
                        .set(if c.end.is_some() { LOOP_TYPE } else { CUE_TYPE });
                    pad.enabled.set_bool(true);
                }
                (Some(_), None) => {
                    pad.enabled.set_bool(false);
                    pad.kind.set(0.0);
                    pad.end.set(-1.0);
                }
                (None, None) => {}
            }
        }
        let w = &mut self.watch[deck];
        if w.track.map(|(t, _)| t) == Some(id) {
            w.saved = cues.clone();
            // An edit keeps the Smart cues shown with the rest.
            w.smart.clear();
        }
        if opendj_library::row_id(id).is_some() && self.saved() {
            if let Some(db) = &mut self.db {
                if let Err(e) = db.save_cues(id, &cues) {
                    eprintln!("can't save the cues: {e}");
                }
            }
        }
        if let Some(&i) = self.index_of.get(&id) {
            let mut e = (*self.library[i]).clone();
            e.info.hotcues = cues;
            self.library[i] = std::sync::Arc::new(e);
        }
        self.refresh_cues();
        self.refresh_rows();
    }

    /// The cue on list row `row`, by number and place.
    fn cue_at(&self, row: i32) -> Option<(usize, f64)> {
        let c = self.cues.rows.get(usize::try_from(row).ok()?)?;
        Some((c.number, c.seconds))
    }

    fn edit_cue(&mut self, row: i32, edit: impl Fn(&mut Hotcue)) {
        let Some((number, seconds)) = self.cue_at(row) else {
            return;
        };
        let deck = self.cue_deck();
        self.change_cues(deck, |cues| {
            if let Some(c) = cues
                .iter_mut()
                .find(|c| c.number == number && c.seconds == seconds)
            {
                edit(c);
            }
        });
    }

    /// Moves the cue on `row` to hot cue `pad` (from 0), or to the memory
    /// cues (-1). A cue on that pad takes this one's place, or becomes a
    /// memory cue.
    fn renumber_cue(&mut self, row: i32, pad: i32) {
        let Some((number, seconds)) = self.cue_at(row) else {
            return;
        };
        let deck = self.cue_deck();
        self.change_cues(deck, |cues| {
            let Some(k) = cues
                .iter()
                .position(|c| c.number == number && c.seconds == seconds)
            else {
                return;
            };
            let memory = next_memory(cues);
            match usize::try_from(pad).ok().filter(|&p| p < NUM_HOTCUES) {
                Some(to) if to != number => {
                    let from_pad = number < NUM_HOTCUES;
                    if let Some(other) = cues.iter_mut().find(|c| c.number == to) {
                        other.number = if from_pad { number } else { memory };
                    }
                    cues[k].number = to;
                }
                None if number < NUM_HOTCUES => cues[k].number = memory,
                _ => {}
            }
        });
    }

    fn remove_cue(&mut self, row: i32) {
        let Some((number, seconds)) = self.cue_at(row) else {
            return;
        };
        let deck = self.cue_deck();
        self.change_cues(deck, |cues| {
            cues.retain(|c| !(c.number == number && c.seconds == seconds))
        });
    }

    fn go_to_cue(&mut self, row: i32) {
        let Some((_, seconds)) = self.cue_at(row) else {
            return;
        };
        let d = &self.cues.decks[self.cue_deck()];
        let duration = d.duration.get();
        if duration > 0.0 {
            d.playposition.set((seconds / duration).clamp(0.0, 1.0));
        }
    }

    /// A memory cue at the playhead, or the playing loop as a memory loop.
    fn add_memory_cue(&mut self) {
        self.add_memory_cue_on(self.cue_deck());
    }

    /// A memory cue at deck `deck`'s playhead, or its playing loop as a
    /// memory loop.
    pub(super) fn add_memory_cue_on(&mut self, deck: usize) {
        let d = &self.cues.decks[deck];
        let duration = d.duration.get();
        if self.loaded[deck].is_none() || duration <= 0.0 {
            return;
        }
        let (start, end) = (d.loop_start.get(), d.loop_end.get());
        let (seconds, end) = if d.loop_enabled.get_bool() && end > start && start >= 0.0 {
            (start, Some(end))
        } else {
            (d.playposition.get() * duration, None)
        };
        self.change_cues(deck, |cues| {
            if cues
                .iter()
                .any(|c| c.is_memory() && (c.seconds - seconds).abs() < 0.01 && c.end == end)
            {
                return;
            }
            let number = next_memory(cues);
            cues.push(Hotcue {
                number,
                seconds,
                name: String::new(),
                end,
                color: None,
            });
        });
    }
}

impl Browser {
    /// Shows deck 1's Automix points on Prep's Automix pads, when they
    /// changed.
    fn refresh_mix_pads(&mut self, app: &AppWindow) {
        let track = self.cue_track(0).cloned();
        let points = MIX_POINTS.map(|n| track.as_deref().and_then(|t| mix_point(t, n)));
        let key = (self.loaded[0], points);
        if self.cues.mix_shown == Some(key) {
            return;
        }
        let at = |p: Option<f64>| Hotcue {
            number: MEMORY_CUE,
            seconds: p.unwrap_or(0.0),
            name: String::new(),
            end: None,
            color: None,
        };
        let times: Vec<SharedString> = points
            .iter()
            .map(|p| p.map(|s| clock(s).into()).unwrap_or_default())
            .collect();
        let details: Vec<SharedString> = points
            .iter()
            .map(|&p| {
                p.map(|_| detail(track.as_deref(), &at(p)).into())
                    .unwrap_or_default()
            })
            .collect();
        let ui = app.global::<CueList>();
        ui.set_mix_times(ModelRc::new(VecModel::from(times)));
        ui.set_mix_details(ModelRc::new(VecModel::from(details)));
        self.cues.mix_shown = Some(key);
    }

    /// A Loops pad in Prep: plays saved loop `slot`, removes it (`clear`),
    /// or on an empty pad saves the loop playing.
    fn press_loop_pad(&mut self, slot: i32, clear: bool) {
        let cues = self.deck_cues(0);
        let loops = saved_loops(&cues);
        let Ok(slot) = usize::try_from(slot) else {
            return;
        };
        match loops.get(slot).map(|c| (c.number, c.seconds, c.end)) {
            Some((number, seconds, _)) if clear => self.change_cues(0, |cues| {
                cues.retain(|c| !(c.number == number && c.seconds == seconds))
            }),
            Some((_, seconds, Some(end))) => {
                let d = &self.cues.decks[0];
                d.saved_loop[0].set(seconds);
                d.saved_loop[1].set(end);
                d.saved_loop_activate.set_bool(true);
                d.saved_loop_activate.set_bool(false);
            }
            Some(_) => {}
            None if clear => {}
            None => {
                let d = &self.cues.decks[0];
                if d.loop_enabled.get_bool() && d.loop_end.get() > d.loop_start.get() {
                    self.add_memory_cue();
                }
            }
        }
    }

    /// A Memory pad in Prep: jumps to memory cue `slot`, removes it
    /// (`clear`), or on an empty pad adds one at the playhead.
    fn press_memory_pad(&mut self, slot: i32, clear: bool) {
        let cues = self.deck_cues(0);
        let Ok(slot) = usize::try_from(slot) else {
            return;
        };
        let found = memory_cues(&cues).get(slot).map(|c| (c.number, c.seconds));
        let d = &self.cues.decks[0];
        let duration = d.duration.get();
        match found {
            Some((number, seconds)) if clear => self.change_cues(0, |cues| {
                cues.retain(|c| !(c.number == number && c.seconds == seconds))
            }),
            Some((_, seconds)) => {
                if duration > 0.0 {
                    d.playposition.set((seconds / duration).clamp(0.0, 1.0));
                }
            }
            None if clear || duration <= 0.0 || self.loaded[0].is_none() => {}
            None => {
                let seconds = d.playposition.get() * duration;
                self.change_cues(0, |cues| {
                    if cues.iter().any(|c| {
                        c.is_memory() && c.end.is_none() && (c.seconds - seconds).abs() < 0.01
                    }) {
                        return;
                    }
                    let number = next_memory(cues);
                    cues.push(Hotcue {
                        number,
                        seconds,
                        name: String::new(),
                        end: None,
                        color: None,
                    });
                });
            }
        }
    }

    /// An Automix pad in Prep: jumps to mix in (0) or out (1), sets it at
    /// the playhead when not set, or clears it.
    fn press_mix_pad(&mut self, which: i32, clear: bool) {
        let Some(name) = usize::try_from(which).ok().and_then(|w| MIX_POINTS.get(w)) else {
            return;
        };
        let Some(id) = self.loaded[0] else {
            return;
        };
        let Some(track) = self.cue_track(0).cloned() else {
            return;
        };
        let d = &self.cues.decks[0];
        let duration = d.duration.get();
        if duration <= 0.0 {
            return;
        }
        let now = mix_point(&track, name);
        let point = match (now, clear) {
            (Some(s), false) => {
                d.playposition.set((s / duration).clamp(0.0, 1.0));
                return;
            }
            (None, true) => return,
            (Some(_), true) => None,
            (None, false) => Some(d.playposition.get() * duration),
        };
        if opendj_library::row_id(id).is_some() && self.saved() {
            if let Some(db) = &mut self.db {
                if let Err(e) = db.set_automix_point(id, name, point) {
                    eprintln!("can't save the Automix point: {e}");
                }
            }
        }
        if let Some(&i) = self.index_of.get(&id) {
            let mut e = (*self.library[i]).clone();
            e.info
                .markers
                .retain(|m| !(m.kind == MarkerKind::Automix && m.name == *name));
            if let Some(seconds) = point {
                e.info.markers.push(Marker {
                    kind: MarkerKind::Automix,
                    seconds,
                    end: None,
                    name: name.to_string(),
                    color: None,
                    detected: false,
                });
            }
            self.library[i] = std::sync::Arc::new(e);
        }
        if let Some(app) = self.app.upgrade() {
            self.refresh_mix_pads(&app);
        }
    }

    /// Quick review's Tab: to the start of the next phrase of the track on
    /// the Prep deck (`direction` 1), or back to the start of this one, or
    /// the one before when just past a start (-1). Without phrases, 8 bars
    /// at a time.
    pub(super) fn jump_phrase(&mut self, direction: i32) {
        let loaded = self.engine.loaded_tracks();
        let Some(t) = loaded.read().ok().and_then(|l| l[0].clone()) else {
            return;
        };
        let d = &self.cues.decks[0];
        let duration = d.duration.get();
        if duration <= 0.0 {
            return;
        }
        let now = d.playposition.get() * duration;
        let phrases = if opendj_engine::phrases::waveform_ready(&t) {
            opendj_engine::phrases::detect(&t)
        } else {
            opendj_engine::phrases::stored(&t)
        };
        let mut starts: Vec<f64> = phrases.iter().map(|p| p.start).collect();
        if starts.len() < 2 {
            if t.bpm <= 0.0 {
                return;
            }
            // Every 8 bars along the grid.
            let first = t.seconds_at(crate::beat_counter::first_bar_beat(&t));
            let step = 32.0 * 60.0 / t.bpm;
            starts = (0..)
                .map(|n| first + n as f64 * step)
                .take_while(|&s| s < duration)
                .collect();
        }
        if let Some(to) = phrase_target(&starts, now, direction) {
            d.playposition.set((to / duration).clamp(0.0, 1.0));
        }
    }
}

/// Where Tab goes from `now` among phrase `starts` (in order): the next
/// start, or back to this phrase's start (the one before when within a
/// second of it), or the track's start.
fn phrase_target(starts: &[f64], now: f64, direction: i32) -> Option<f64> {
    if direction > 0 {
        starts.iter().copied().find(|&s| s > now + 0.05)
    } else {
        starts
            .iter()
            .copied()
            .rev()
            .find(|&s| s < now - 1.0)
            .or(Some(0.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_goes_phrase_by_phrase() {
        let starts = [0.0, 15.5, 31.0, 62.0];
        assert_eq!(phrase_target(&starts, 0.0, 1), Some(15.5));
        assert_eq!(phrase_target(&starts, 15.5, 1), Some(31.0));
        assert_eq!(phrase_target(&starts, 70.0, 1), None);
        assert_eq!(phrase_target(&starts, 40.0, -1), Some(31.0));
        assert_eq!(phrase_target(&starts, 31.5, -1), Some(15.5));
        assert_eq!(phrase_target(&starts, 0.5, -1), Some(0.0));
    }

    #[test]
    fn list_marks_place_cues_along_the_track() {
        let mut t = (*opendj_engine::sample_library()[0]).clone();
        t.duration = 200.0;
        let cue = |number, seconds, end| Hotcue {
            number,
            seconds,
            name: String::new(),
            end,
            color: None,
        };
        t.info.hotcues = vec![
            cue(0, 50.0, None),
            cue(MEMORY_CUE, 100.0, None),
            cue(1, 150.0, Some(160.0)),
            cue(2, 900.0, None),
        ];
        let marks = list_marks(&t);
        // Past the end: left out. Memory cues first, hot cues drawn last.
        assert_eq!(marks.len(), 3);
        assert!(marks[0].memory && marks[0].at == 0.5);
        assert_eq!((marks[1].at, marks[1].end), (0.75, 0.8));
        assert_eq!((marks[2].at, marks[2].end), (0.25, -1.0));
        assert_eq!(marks[2].color, color(PALETTE[0]));
        // No length known: nothing to place them by.
        t.duration = 0.0;
        t.audio = None;
        assert!(list_marks(&t).is_empty());
    }

    #[test]
    fn clock_reads_like_the_pads() {
        assert_eq!(clock(0.0), "0:00.0");
        assert_eq!(clock(75.36), "1:15.3");
    }

    #[test]
    fn memory_cues_number_on_from_the_last() {
        let cue = |number| Hotcue {
            number,
            seconds: 0.0,
            name: String::new(),
            end: None,
            color: None,
        };
        assert_eq!(next_memory(&[cue(0)]), MEMORY_CUE);
        assert_eq!(next_memory(&[cue(MEMORY_CUE + 2), cue(3)]), MEMORY_CUE + 3);
    }
}
