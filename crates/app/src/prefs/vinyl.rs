//! Settings › Audio › Vinyl: timecode vinyl (DVS), one deck at a time. Its
//! timecode input, the record, and how the record drives the deck.

use opendj_engine::AudioEngine;

use super::*;
use crate::vinyl;

/// The row showing the timecode input's signal scope (vinyl_scope.slint).
const VINYL_SCOPE: i32 = 27;
/// Lead-in times offered, in seconds.
const LEAD_INS: [f64; 6] = [0.0, 5.0, 10.0, 15.0, 20.0, 30.0];
/// Input boosts offered, in dB (`[VinylControl],gain`).
pub(super) const BOOSTS: [f64; 5] = [0.0, 6.0, 12.0, 18.0, 24.0];
/// Where the boost is saved.
pub(super) const BOOST_KEY: &str = "vinyl_boost_db";

/// `[VinylControl],gain` for a boost of `db`.
pub(super) fn boost_gain(db: f64) -> f64 {
    10f64.powf(db / 20.0)
}

/// What `vinylcontrol_status` says, for the row under the settings.
fn status_text(status: f64) -> &'static str {
    match status.round() as i32 {
        1 => "Reading timecode.",
        2 => "Speed only: no position read yet, or the needle is near the record's end.",
        3 => "No signal: the needle is up, or the input is too quiet (try Phono or a boost).",
        _ => "Off.",
    }
}

impl Prefs {
    /// Each deck's `vinylcontrol_status`, to fill the page again when one
    /// changes.
    pub(super) fn vinyl_statuses(&self) -> [f64; NUM_DECKS] {
        std::array::from_fn(|d| {
            self.registry
                .get(&format!("[Channel{}]", d + 1), "vinylcontrol_status")
                .map_or(0.0, |c| c.get())
        })
    }

    /// The input menu: "None", then each pair of channels of each input
    /// device; the saved one if it isn't plugged in. Each choice's device
    /// and first channel.
    fn vinyl_inputs(&self, deck: usize) -> (Vec<String>, Vec<(String, u16)>, usize) {
        let setup = settings::audio_setup();
        let saved = setup
            .inputs
            .iter()
            .find(|r| r.role == InputRole::VINYLS[deck]);
        let mut shown = vec!["None".to_string()];
        let mut picks = vec![(String::new(), 0)];
        for d in input_devices().iter().filter(|d| d.channels >= 2) {
            for first in (0..d.channels - 1).step_by(2) {
                shown.push(format!("{} · {}", d.name, channel_names(first, 2)));
                picks.push((d.name.clone(), first));
            }
        }
        let mut chosen = 0;
        if let Some(r) = saved {
            chosen = match picks
                .iter()
                .position(|(d, c)| *d == r.device && *c == r.channel)
            {
                Some(i) => i,
                None => {
                    let name = if r.device.is_empty() {
                        "System default"
                    } else {
                        &r.device
                    };
                    shown.push(format!(
                        "{name} · {} (not connected)",
                        channel_names(r.channel, 2)
                    ));
                    picks.push((r.device.clone(), r.channel));
                    picks.len() - 1
                }
            };
        }
        (shown, picks, chosen)
    }

    pub(super) fn vinyl_items(&mut self) -> Vec<PrefItem> {
        let timecodes = AudioEngine::vinyl_timecodes();
        if timecodes.is_empty() {
            return vec![item(
                "",
                NOTE,
                "",
                "Timecode vinyl isn't part of this edition of openDJ.",
            )];
        }
        let deck = self.vinyl_deck.min(NUM_DECKS - 1);
        let v = vinyl::load(deck);
        let (inputs, _, input) = self.vinyl_inputs(deck);
        let wired = input > 0;
        let status = self.vinyl_statuses()[deck];
        let boost = settings::number(BOOST_KEY, 0.0);
        let mut items = vec![
            item(
                "",
                NOTE,
                "",
                "Play tracks from a turntable or CDJ with a timecode record or CD \
                 (DVS). Connect it to an audio interface with phono or line inputs.",
            ),
            PrefItem {
                choices: strings(&(1..=NUM_DECKS).map(|d| d.to_string()).collect::<Vec<_>>()),
                chosen: deck as i32,
                ..item("vinyl_deck", SEGMENTED, "Deck", "")
            },
            PrefItem {
                choices: strings(&inputs),
                chosen: input as i32,
                ..item(
                    "vinyl_input",
                    MENU,
                    "Input",
                    "The pair of input channels the turntable or CDJ is on.",
                )
            },
            PrefItem {
                on: v.enabled && wired,
                ..item(
                    "vinyl_enabled",
                    SWITCH,
                    "Vinyl control",
                    "The record drives the deck: speed, direction and where the needle is.",
                )
            },
            PrefItem {
                choices: strings(&timecodes.iter().map(|t| t.1).collect::<Vec<_>>()),
                chosen: timecodes
                    .iter()
                    .position(|t| t.0 == v.timecode)
                    .unwrap_or(0) as i32,
                ..item(
                    "vinyl_timecode",
                    MENU,
                    "Timecode",
                    "The control record or CD.",
                )
            },
            PrefItem {
                choices: strings(&["33", "45"]),
                chosen: i32::from(v.rpm45),
                ..item("vinyl_speed", SEGMENTED, "Record speed", "")
            },
            PrefItem {
                choices: strings(&["Line", "Phono"]),
                chosen: i32::from(v.phono),
                ..item(
                    "vinyl_level",
                    SEGMENTED,
                    "Input level",
                    "Phono: the turntable goes straight into the interface. Line: a CDJ, \
                     or a mixer's or interface's phono preamp in between.",
                )
            },
            PrefItem {
                choices: strings(&["Absolute", "Relative", "Constant"]),
                chosen: v.mode as i32,
                ..item(
                    "vinyl_mode",
                    MENU,
                    "Mode",
                    "Absolute: the deck plays where the needle is. Relative: it follows the \
                     record's speed only, so loops and hot cues work. Constant: it keeps \
                     the record's speed; the needle can be lifted.",
                )
            },
            PrefItem {
                choices: strings(&["Off", "Cue point", "Nearest hot cue"]),
                chosen: v.cueing as i32,
                ..item(
                    "vinyl_cueing",
                    MENU,
                    "Needle drop",
                    "In relative mode, where dropping the needle takes the deck.",
                )
            },
            PrefItem {
                choices: strings(
                    &LEAD_INS
                        .iter()
                        .map(|&s| {
                            if s == 0.0 {
                                "None".to_string()
                            } else {
                                format!("{s:.0} s")
                            }
                        })
                        .collect::<Vec<_>>(),
                ),
                chosen: LEAD_INS
                    .iter()
                    .position(|&s| (s - v.lead_in).abs() < 0.5)
                    .unwrap_or(0) as i32,
                ..item(
                    "vinyl_lead_in",
                    MENU,
                    "Lead-in",
                    "Record before the track starts: the needle there waits at the \
                     track's start.",
                )
            },
            item("", HEADING, "All decks", ""),
            PrefItem {
                choices: strings(
                    &BOOSTS
                        .iter()
                        .map(|&db| {
                            if db == 0.0 {
                                "None".to_string()
                            } else {
                                format!("+{db:.0} dB")
                            }
                        })
                        .collect::<Vec<_>>(),
                ),
                chosen: BOOSTS
                    .iter()
                    .position(|&db| (db - boost).abs() < 0.5)
                    .unwrap_or(0) as i32,
                ..item(
                    "vinyl_boost",
                    MENU,
                    "Input boost",
                    "Raises quiet timecode before it is read.",
                )
            },
        ];
        let state = if !wired {
            "Pick an input to use vinyl control on this deck."
        } else {
            status_text(status)
        };
        let note = if self.vinyl_note.is_empty() {
            state.to_string()
        } else {
            format!("{state} {}", self.vinyl_note)
        };
        items.insert(4, item("vinyl_status", NOTE, "", &note));
        if wired {
            items.insert(5, item("vinyl_scope", VINYL_SCOPE, "", ""));
        }
        vinyl::show_scope(deck);
        items
    }

    /// A Vinyl row changed; true if it was one.
    pub(super) fn vinyl_picked(&mut self, id: &str, index: usize) -> bool {
        let deck = self.vinyl_deck.min(NUM_DECKS - 1);
        let mut v = vinyl::load(deck);
        match id {
            "vinyl_deck" => {
                self.vinyl_deck = index.min(NUM_DECKS - 1);
                self.vinyl_note.clear();
                self.refresh();
                return true;
            }
            "vinyl_input" => {
                let (_, picks, _) = self.vinyl_inputs(deck);
                let Some((device, first)) = picks.get(index).cloned() else {
                    return true;
                };
                let role = InputRole::VINYLS[deck];
                let mut setup = settings::audio_setup();
                setup.inputs.retain(|r| r.role != role);
                if index > 0 {
                    setup.inputs.push(InputRoute {
                        role,
                        device,
                        channel: first,
                        mono: false,
                    });
                }
                settings::set_audio_setup(&setup);
                (self.inputs.changed)();
            }
            "vinyl_timecode" => {
                let Some((name, _)) = AudioEngine::vinyl_timecodes().get(index).copied() else {
                    return true;
                };
                v.timecode = name.to_string();
            }
            "vinyl_speed" => v.rpm45 = index == 1,
            "vinyl_level" => v.phono = index == 1,
            "vinyl_mode" => v.mode = index.min(2) as u8,
            "vinyl_cueing" => v.cueing = index.min(2) as u8,
            "vinyl_lead_in" => v.lead_in = LEAD_INS.get(index).copied().unwrap_or(0.0),
            "vinyl_boost" => {
                let db = BOOSTS.get(index).copied().unwrap_or(0.0);
                settings::set(BOOST_KEY, json!(db));
                self.set("[VinylControl]", "gain", boost_gain(db));
                self.refresh();
                return true;
            }
            _ => return false,
        }
        vinyl::save(deck, &v);
        self.vinyl_apply(deck);
        true
    }

    /// The Vinyl control switch; true if it was it.
    pub(super) fn vinyl_toggled(&mut self, id: &str, on: bool) -> bool {
        if id != "vinyl_enabled" {
            return false;
        }
        let deck = self.vinyl_deck.min(NUM_DECKS - 1);
        let mut v = vinyl::load(deck);
        v.enabled = on;
        vinyl::save(deck, &v);
        self.vinyl_apply(deck);
        true
    }

    fn vinyl_apply(&mut self, deck: usize) {
        self.vinyl_note = match (self.inputs.vinyl)(deck) {
            Ok(()) => String::new(),
            Err(e) => format!("{e}."),
        };
        self.vinyl_shown = self.vinyl_statuses();
        self.refresh();
    }

    /// Fills the Vinyl tab again when a deck's status changed while it shows.
    pub(super) fn vinyl_poll(&mut self) {
        let statuses = self.vinyl_statuses();
        if statuses == self.vinyl_shown {
            return;
        }
        self.vinyl_shown = statuses;
        let shown = self.app.upgrade().is_some_and(|app| {
            let g = app.global::<Preferences>();
            g.get_open()
                && g.get_page() == AUDIO_PAGE
                && g.get_query().is_empty()
                && g.get_tab() as usize == VINYL_TAB
        });
        if shown {
            self.refresh();
        }
    }
}

/// Applies the saved input boost (see [`apply_saved`]).
pub(super) fn boost_saved() -> f64 {
    boost_gain(settings::number(BOOST_KEY, 0.0))
}
