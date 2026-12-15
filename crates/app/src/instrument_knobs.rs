//! Which parameter each of the instrument's knobs turns. A right click on a
//! knob (`ParamKnob` in `ui/deck_instrument.slint`) searches all of the plugin's
//! parameters and puts the one picked there; the plugin restarts with its
//! sound to take it, and keeps the pick (beside its kept sound, and in a
//! preset saved from it).

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use opendj_engine::AudioEngine;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::{AppWindow, InstrumentsUi, KnobLabel, ParamMatch, ParamRow};

/// The most parameters a search lists.
const SHOWN: usize = 300;

/// `all`'s parameters whose name holds every word of `text`, ignoring
/// case, in the plugin's order.
fn matches(all: &[(u32, String)], text: &str) -> Vec<(u32, String)> {
    every_match(all, text).take(SHOWN).cloned().collect()
}

fn every_match<'a>(
    all: &'a [(u32, String)],
    text: &str,
) -> impl Iterator<Item = &'a (u32, String)> {
    let words: Vec<String> = text.split_whitespace().map(str::to_lowercase).collect();
    all.iter().filter(move |(_, name)| {
        let name = name.to_lowercase();
        words.iter().all(|w| name.contains(w.as_str()))
    })
}

/// The plugin panel's full list: every parameter matching `text`, each
/// with the first knob (from 0) whose id is its own, -1 for none.
fn rows(all: &[(u32, String)], knob_ids: &[u32], text: &str) -> Vec<(u32, String, i32)> {
    every_match(all, text)
        .map(|(id, name)| {
            let knob = knob_ids
                .iter()
                .position(|k| k == id)
                .map_or(-1, |k| k as i32);
            (*id, name.clone(), knob)
        })
        .collect()
}

/// The main sound controls, in knob order, each as the words one of the
/// plugin's parameter names should hold (any of the alternatives): page 1
/// the filter, envelope and LFO, page 2 the colour and the effects.
const RECOMMENDED: &[&[&str]] = &[
    &["cutoff", "filter freq", "filter 1 freq", "brightness"],
    &["resonance", "reso", "emphasis"],
    &["env amount", "env amt", "filter env", "env depth"],
    &["attack"],
    &["decay"],
    &["sustain"],
    &["release"],
    &["lfo rate", "lfo 1 rate", "lfo speed", "lfo1 rate"],
    &["drive", "distortion", "saturation"],
    &["detune"],
    &["glide", "portamento"],
    &["lfo amount", "lfo depth", "lfo 1 amount", "lfo1 amount"],
    &["chorus"],
    &["delay"],
    &["reverb"],
    &["volume", "master level", "output"],
];

/// Words that mark a parameter as no sound control.
const NOT_SOUND: &[&str] = &[
    "bypass", "midi", "program", "preset", "bank", "tempo", "sync",
];

/// The recommended picks from `all` (the plugin's every parameter): for
/// each of [`RECOMMENDED`] in turn, the first parameter whose name holds
/// one of its words, on the next knob; missing ones are skipped.
fn recommended(all: &[(u32, String)]) -> Vec<(usize, u32)> {
    let names: Vec<(u32, String)> = all
        .iter()
        .map(|(id, n)| (*id, n.to_lowercase()))
        .filter(|(_, n)| !NOT_SOUND.iter().any(|w| n.contains(w)))
        .collect();
    let mut picks: Vec<(usize, u32)> = Vec::new();
    for words in RECOMMENDED {
        let found = names.iter().find(|(id, n)| {
            !picks.iter().any(|&(_, p)| p == *id) && words.iter().any(|w| n.contains(w))
        });
        if let Some((id, _)) = found {
            picks.push((picks.len(), *id));
        }
    }
    picks
}

/// `picks` with knobs `a` and `b` (from 0) trading parameters: each takes
/// the id the other turns now (`ids`, every knob's), as picks of their own.
fn swapped(picks: &[(usize, u32)], ids: &[u32], a: usize, b: usize) -> Option<Vec<(usize, u32)>> {
    let (&ia, &ib) = (ids.get(a)?, ids.get(b)?);
    let mut out: Vec<(usize, u32)> = picks
        .iter()
        .copied()
        .filter(|&(k, id)| k != a && k != b && id != ia && id != ib)
        .collect();
    out.push((a, ib));
    out.push((b, ia));
    out.sort_unstable();
    Some(out)
}

/// The Map Macros list shown: the instrument slot, its rows, and which
/// rows are on screen (the first and how many), whose values are followed.
struct Listed {
    inst: usize,
    rows: Rc<VecModel<ParamRow>>,
    first: usize,
    count: usize,
}

thread_local! {
    static LISTED: RefCell<Option<Listed>> = const { RefCell::new(None) };
    static VALUES: RefCell<Option<slint::Timer>> = const { RefCell::new(None) };
}

/// The most parameters a plugin helper follows the values of at once
/// (`opendj_plugin_host::shm::MAX_WATCH`).
const MOST_FOLLOWED: usize = 32;

/// How often the followed rows' values are shown.
const VALUES_EVERY: Duration = Duration::from_millis(100);

/// Lists instrument `inst`'s parameters matching `text` in the plugin
/// panel.
fn list(app: &AppWindow, engine: &AudioEngine, inst: usize, text: &str) {
    let all = engine.instrument_all_parameters(inst);
    let found: Vec<ParamRow> = rows(&all, &engine.instrument_knob_ids(inst), text)
        .into_iter()
        .map(|(id, name, knob)| ParamRow {
            id: id as i32,
            name: SharedString::from(name),
            knob,
            value: -1.0,
        })
        .collect();
    let model = Rc::new(VecModel::from(found));
    let ui = app.global::<InstrumentsUi>();
    ui.set_all_params_total(all.len() as i32);
    ui.set_all_params(ModelRc::from(model.clone()));
    LISTED.with(|l| {
        let (first, count) = l
            .borrow()
            .as_ref()
            .filter(|l| l.inst == inst)
            .map_or((0, 0), |l| (l.first, l.count));
        *l.borrow_mut() = Some(Listed {
            inst,
            rows: model,
            first,
            count,
        });
    });
}

/// The ids of `rows` `first` to `first + count - 1`, up to the most a
/// helper follows.
fn on_screen(rows: &[u32], first: usize, count: usize) -> Vec<u32> {
    rows.iter()
        .skip(first)
        .take(count.min(MOST_FOLLOWED))
        .copied()
        .collect()
}

/// Shows the followed rows' latest values, keeps the engine following the
/// rows on screen, and stops once the list is gone.
fn show_values(app: &AppWindow, engine: &AudioEngine) {
    let ui = app.global::<InstrumentsUi>();
    let open = ui.get_panel_shown() && !(ui.get_has_display() && !ui.get_panel_controls());
    LISTED.with(|l| {
        let mut l = l.borrow_mut();
        let Some(listed) = l.as_mut() else {
            return;
        };
        let want = if open && ui.get_panel_slot().max(0) as usize == listed.inst {
            let ids: Vec<u32> = listed.rows.iter().map(|r| r.id as u32).collect();
            on_screen(&ids, listed.first, listed.count)
        } else {
            Vec::new()
        };
        let (ids, values) = engine.instrument_watched(listed.inst);
        if ids != want {
            engine.watch_instrument(listed.inst, want.clone());
        }
        if want.is_empty() {
            if !open {
                *l = None;
            }
            return;
        }
        for i in 0..listed.rows.row_count() {
            let Some(mut row) = listed.rows.row_data(i) else {
                continue;
            };
            let v = ids
                .iter()
                .position(|&id| id as i32 == row.id)
                .and_then(|k| values.get(k).copied())
                .unwrap_or(-1.0);
            if row.value != v {
                row.value = v;
                listed.rows.set_row_data(i, row);
            }
        }
    });
}

pub fn install(app: &AppWindow, engine: Rc<AudioEngine>) {
    let ui = app.global::<InstrumentsUi>();
    ui.on_knob_label(|name, width, size, lines| {
        let l = crate::knob_label::layout(&name, width, size, lines.max(1) as usize);
        KnobLabel {
            text: l.text.into(),
            size: l.size,
            cut: l.cut,
        }
    });
    let weak = app.as_weak();
    let e = engine.clone();
    ui.on_search_params(move |inst, text| {
        // Not a Session track's face: its knobs follow the track's own.
        if inst < 0 || inst as usize >= crate::instrument_slots::SLOTS {
            return;
        }
        let Some(app) = weak.upgrade() else {
            return;
        };
        let inst = inst.max(0) as usize;
        let found: Vec<ParamMatch> = matches(&e.instrument_all_parameters(inst), &text)
            .into_iter()
            .map(|(id, name)| ParamMatch {
                id: id as i32,
                name: SharedString::from(name),
            })
            .collect();
        app.global::<InstrumentsUi>()
            .set_param_matches(ModelRc::new(VecModel::from(found)));
    });
    let weak = app.as_weak();
    let e = engine.clone();
    ui.on_list_params(move |inst, text| {
        // Not a Session track's face: its knobs follow the track's own.
        if inst < 0 || inst as usize >= crate::instrument_slots::SLOTS {
            return;
        }
        if let Some(app) = weak.upgrade() {
            list(&app, &e, inst.max(0) as usize, &text);
        }
    });
    ui.on_watch_rows(|inst, first, count| {
        LISTED.with(|l| {
            if let Some(listed) = l.borrow_mut().as_mut() {
                if listed.inst != inst.max(0) as usize {
                    return;
                }
                listed.first = first.max(0) as usize;
                listed.count = count.max(0) as usize;
            }
        });
    });
    let weak = app.as_weak();
    let e = engine.clone();
    let timer = slint::Timer::default();
    timer.start(slint::TimerMode::Repeated, VALUES_EVERY, move || {
        if let Some(app) = weak.upgrade() {
            show_values(&app, &e);
        }
    });
    VALUES.with(|v| *v.borrow_mut() = Some(timer));
    let e = engine.clone();
    ui.on_swap_knobs(move |inst, a, b| {
        // Not a Session track's face: its knobs follow the track's own.
        if inst < 0 || inst as usize >= crate::instrument_slots::SLOTS {
            return;
        }
        let n = inst.max(0) as usize;
        if a == b || a < 0 || b < 0 {
            return;
        }
        let Some(picks) = swapped(
            &e.instrument_picks(n),
            &e.instrument_knob_ids(n),
            a as usize,
            b as usize,
        ) else {
            return;
        };
        if let Err(err) = e.repick_instrument(n, picks) {
            eprintln!("instrument knobs {} and {}: {err}", a + 1, b + 1);
        }
    });
    let e = engine.clone();
    ui.on_reset_knobs(move |inst| {
        // Not a Session track's face: its knobs follow the track's own.
        if inst < 0 || inst as usize >= crate::instrument_slots::SLOTS {
            return;
        }
        if let Err(err) = e.repick_instrument(inst.max(0) as usize, Vec::new()) {
            eprintln!("instrument knobs back to the plugin's own: {err}");
        }
    });
    let e = engine.clone();
    ui.on_recommend_knobs(move |inst| {
        // Not a Session track's face: its knobs follow the track's own.
        if inst < 0 || inst as usize >= crate::instrument_slots::SLOTS {
            return;
        }
        let n = inst.max(0) as usize;
        // A plugin whose maker laid out pages has them as its own order.
        let picks = if e.instrument_pages(n).is_empty() {
            recommended(&e.instrument_all_parameters(n))
        } else {
            Vec::new()
        };
        if let Err(err) = e.repick_instrument(n, picks) {
            eprintln!("instrument knobs recommended: {err}");
        }
    });
    ui.on_pick_knob(move |inst, knob, id| {
        // Not a Session track's face: its knobs follow the track's own.
        if inst < 0 || inst as usize >= crate::instrument_slots::SLOTS {
            return;
        }
        let id = u32::try_from(id).ok();
        if let Err(e) = engine.pick_instrument_knob(inst.max(0) as usize, knob.max(0) as usize, id)
        {
            eprintln!("instrument knob {}: {e}", knob + 1);
        }
    });
}

/// Shows which of instrument `n`'s knobs were picked and what each turns,
/// when they changed.
pub fn show(
    app: &AppWindow,
    engine: &AudioEngine,
    n: usize,
    last: &mut (Vec<(usize, u32)>, Vec<u32>),
) {
    let now = (engine.instrument_picks(n), engine.instrument_knob_ids(n));
    if now == *last {
        return;
    }
    let mut picked = vec![false; now.1.len()];
    for &(knob, _) in &now.0 {
        if let Some(p) = picked.get_mut(knob) {
            *p = true;
        }
    }
    let ids: Vec<i32> = now.1.iter().map(|&id| id as i32).collect();
    crate::instrument_slots::update(app, n, |v| {
        v.knob_picked = ModelRc::new(VecModel::from(picked));
        v.knob_ids = ModelRc::new(VecModel::from(ids));
    });
    *last = now;
    // The plugin panel's list shows which knob turns each parameter.
    let ui = app.global::<InstrumentsUi>();
    if ui.get_panel_shown() && ui.get_panel_slot().max(0) as usize == n {
        list(app, engine, n, &ui.get_all_params_text());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_search_matches_every_word_in_any_case() {
        let all = vec![
            (1, "Filter Cutoff".to_string()),
            (2, "Filter Resonance".to_string()),
            (3, "Env Attack".to_string()),
        ];
        let ids = |text| {
            matches(&all, text)
                .iter()
                .map(|(id, _)| *id)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(""), [1, 2, 3]);
        assert_eq!(ids("filter"), [1, 2]);
        assert_eq!(ids("res FIL"), [2]);
        assert!(ids("lfo").is_empty());
    }

    #[test]
    fn recommended_knobs_follow_the_sound_controls_by_name() {
        let all: Vec<(u32, String)> = [
            "Bypass",
            "MIDI Channel",
            "Osc 1 Wave",
            "Filter Cutoff",
            "Filter Resonance",
            "Amp Attack",
            "Amp Release",
            "Filter Attack",
        ]
        .iter()
        .enumerate()
        .map(|(i, n)| (i as u32, n.to_string()))
        .collect();
        // Cutoff, resonance, the first attack and release, on knobs 0-3.
        assert_eq!(recommended(&all), vec![(0, 3), (1, 4), (2, 5), (3, 6)]);
        assert!(recommended(&[(0, "Bypass".into())]).is_empty());
    }

    #[test]
    fn swapping_two_knobs_trades_their_parameters() {
        // Knob 0 turns 10 (its own choice), knob 1 turns 20 (picked), knob
        // 2 turns 30 (picked).
        let picks = vec![(1, 20), (2, 30)];
        let ids = [10, 20, 30];
        assert_eq!(
            swapped(&picks, &ids, 0, 1),
            Some(vec![(0, 20), (1, 10), (2, 30)])
        );
        assert_eq!(swapped(&picks, &ids, 0, 5), None);
    }

    #[test]
    fn the_rows_on_screen_are_followed_up_to_the_helpers_most() {
        let ids: Vec<u32> = (0..100).collect();
        assert_eq!(on_screen(&ids, 10, 3), [10, 11, 12]);
        assert_eq!(on_screen(&ids, 98, 10), [98, 99]);
        assert_eq!(on_screen(&ids, 0, 80).len(), MOST_FOLLOWED);
    }

    #[test]
    fn a_row_shows_the_first_knob_that_turns_it() {
        let all = vec![
            (1, "Filter Cutoff".to_string()),
            (2, "Filter Resonance".to_string()),
            (3, "Env Attack".to_string()),
        ];
        let knobs = rows(&all, &[3, 1, 1], "");
        assert_eq!(
            knobs.iter().map(|r| (r.0, r.2)).collect::<Vec<_>>(),
            [(1, 1), (2, -1), (3, 0)]
        );
        assert_eq!(rows(&all, &[], "res").len(), 1);
    }
}
