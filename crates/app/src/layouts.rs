//! The DJ's layouts: which of openDJ's layouts the layout menu at the top
//! left offers, in their order, and the menu's chooser (its pencil) where
//! each is switched on or off and dragged into place. A controller's VIEW
//! (`[Skin],layout_next`) steps through the ones switched on.
//!
//! settings.json keeps the layouts switched on, in menu order, under
//! `layouts` (as before the chooser), and every layout's place under
//! `layouts_order`, so one switched off keeps its row.

use slint::{ComponentHandle, ModelRc, VecModel};

use crate::{settings, AppWindow, LayoutEntry, LayoutOptionRow, LayoutsUi, SkinsUi};

/// A layout in the chooser: its number and whether it is switched on.
type Row = (i32, bool);

/// The layouts switched on, as layout numbers in menu order.
const KEY: &str = "layouts";
/// Every layout's place in the chooser, on or off.
const ORDER_KEY: &str = "layouts_order";

/// Every layout, in the chooser's starting order: its number (the value of
/// `layout`, which never changes so saved settings keep working), its name
/// and what it's for. Layout 0, the full decks, was "2-Deck Pro" and 4 was
/// "2-Deck" until 0.7.
const ALL: [(i32, &str, &str); 5] = [
    (
        1,
        "Player",
        "A music player that mixes for you, with one bar along the bottom.",
    ),
    (
        0,
        "2-Deck",
        "Two full decks with jogs, tempo faders and pads.",
    ),
    (2, "4-Deck", "Four deck strips around the mixer."),
    (
        3,
        "Prep",
        "Deck 1 alone, for getting tracks ready: grid, cues and a checklist.",
    ),
    (
        4,
        "2-Deck Basic",
        "Two light decks without jogs, with pads and loops in a bar under them.",
    ),
];

/// A layout's name, as Settings › Appearance shows it.
pub fn name(layout: i32) -> Option<&'static str> {
    ALL.iter()
        .find(|(l, _, _)| *l == layout)
        .map(|(_, n, _)| *n)
}

/// The layouts switched on at first, in order: Player, 2-Deck, 4-Deck and
/// Prep. 2-Deck Basic starts off.
const START: [i32; 4] = [1, 0, 2, 3];

/// Whether layout `l` exists and is offered (Prep and 2-Deck Basic only
/// while they are).
fn offered(l: i32) -> bool {
    ALL.iter().any(|&(n, _, _)| n == l)
        && (l != crate::PREP_LAYOUT || crate::PREP_OFFERED)
        && (l != crate::LITE_LAYOUT || crate::LITE_OFFERED)
}

/// Every offered layout once, each with its switch: the saved order first
/// (`order`, or failing that the saved `on` list), then the ones it
/// doesn't know in ALL's order. Nothing usable saved gives the start.
fn clean(
    on: Option<Vec<i32>>,
    order: Option<Vec<i32>>,
    offered: impl Fn(i32) -> bool,
) -> Vec<(i32, bool)> {
    let on: Vec<i32> = on
        .unwrap_or_default()
        .into_iter()
        .filter(|&l| offered(l))
        .collect();
    let on = if on.is_empty() {
        START.into_iter().filter(|&l| offered(l)).collect()
    } else {
        on
    };
    let mut list: Vec<(i32, bool)> = Vec::new();
    let saved_order = order.unwrap_or_else(|| on.clone());
    for l in saved_order
        .into_iter()
        .chain(ALL.iter().map(|&(n, _, _)| n))
    {
        if offered(l) && !list.iter().any(|&(x, _)| x == l) {
            list.push((l, on.contains(&l)));
        }
    }
    list
}

fn load() -> Vec<(i32, bool)> {
    let s = settings::load();
    let ints = |key: &str| {
        s[key].as_array().map(|a| {
            a.iter()
                .filter_map(|v| v.as_i64())
                .map(|v| v as i32)
                .collect()
        })
    };
    clean(ints(KEY), ints(ORDER_KEY), offered)
}

/// The layouts switched on, in `list`'s order.
fn on_of(list: &[(i32, bool)]) -> Vec<i32> {
    list.iter().filter(|t| t.1).map(|t| t.0).collect()
}

/// The DJ's layouts, in menu order.
pub fn chosen() -> Vec<i32> {
    on_of(&load())
}

fn save(list: &[(i32, bool)]) {
    settings::set(KEY, serde_json::json!(on_of(list)));
    let order: Vec<i32> = list.iter().map(|t| t.0).collect();
    settings::set(ORDER_KEY, serde_json::json!(order));
}

/// The layout after `current` in `list`, back to the first after the last
/// (or the first when `current` isn't in it).
fn next_in(list: &[i32], current: i32) -> i32 {
    match list.iter().position(|&l| l == current) {
        Some(i) => list[(i + 1) % list.len()],
        None => list.first().copied().unwrap_or(current),
    }
}

/// The layout VIEW goes to from `current`.
pub fn next(current: i32) -> i32 {
    next_in(&chosen(), current)
}

/// Whether `l`'s switch can't be turned off: it is the one in use, or the
/// last one on.
fn locked(list: &[(i32, bool)], l: i32, current: i32) -> bool {
    let on = list.iter().filter(|t| t.1).count();
    list.iter()
        .any(|&(x, o)| x == l && o && (x == current || on <= 1))
}

/// `list` with `l` switched off, unless it is locked on.
fn switched_off(list: &[(i32, bool)], l: i32, current: i32) -> Vec<(i32, bool)> {
    if locked(list, l, current) {
        return list.to_vec();
    }
    list.iter().map(|&(x, o)| (x, o && x != l)).collect()
}

/// `list` with `l` switched on, where it is.
fn switched_on(list: &[(i32, bool)], l: i32) -> Vec<(i32, bool)> {
    list.iter().map(|&(x, o)| (x, o || x == l)).collect()
}

/// `list` with `l` moved `by` rows, kept in bounds.
fn moved(list: &[(i32, bool)], l: i32, by: i32) -> Vec<(i32, bool)> {
    let mut list = list.to_vec();
    if let Some(i) = list.iter().position(|&(x, _)| x == l) {
        let j = (i as i32 + by).clamp(0, list.len() as i32 - 1) as usize;
        let x = list.remove(i);
        list.insert(j, x);
    }
    list
}

/// The starting list, for Reset to default; the layout in use stays on.
fn reset(current: i32) -> Vec<(i32, bool)> {
    let list = clean(None, None, offered);
    switched_on(&list, current)
}

fn entry(l: i32, on: bool, locked: bool) -> LayoutEntry {
    let (_, name, detail) = ALL
        .iter()
        .find(|&&(n, _, _)| n == l)
        .copied()
        .unwrap_or(ALL[1]);
    LayoutEntry {
        layout: l,
        base: l,
        name: name.into(),
        detail: detail.into(),
        on,
        locked,
        target: l,
        sub: false,
    }
}

fn model(list: impl IntoIterator<Item = LayoutEntry>) -> ModelRc<LayoutEntry> {
    ModelRc::new(VecModel::from(list.into_iter().collect::<Vec<_>>()))
}

/// A skin layout's number in the menu: this plus its place in the skin.
const SKIN_FIRST: i32 = 100;

/// Where the skin layout showing is kept: {"skin": id, "file": path}.
const SKIN_KEY: &str = "skin_layout";

/// Where the DJ's layout options are kept: {"<skin>/<file>": {id: value}}.
const OPTIONS_KEY: &str = "skin_layout_options";

/// Set while the layout menu's switch is on Standard: the built-in layouts
/// show as openDJ draws them, with the skin's look kept.
const STANDARD_KEY: &str = "skin_layouts_standard";

/// The layout menu's switch is on Standard.
fn standard() -> bool {
    settings::load()[STANDARD_KEY].as_bool().unwrap_or(false)
}

/// The layout menu's rows for the layouts `shown`, given the skin
/// layouts in use as (base, name) and whether the switch is on Standard.
/// On Skin, a layout the skin has its own version of picks that version
/// (its name beside it); with two or more, each follows as a row of its own.
fn menu_rows(shown: &[i32], skins: &[(i32, String)], standard: bool) -> Vec<LayoutEntry> {
    let mut rows = Vec::new();
    for &l in shown {
        let mut e = entry(l, true, false);
        let own: Vec<(i32, &str)> = if standard {
            Vec::new()
        } else {
            skins
                .iter()
                .enumerate()
                .filter(|(_, (base, _))| *base == l)
                .map(|(i, (_, name))| (SKIN_FIRST + i as i32, name.as_str()))
                .collect()
        };
        match own.as_slice() {
            [] => {
                e.detail = Default::default();
                rows.push(e);
            }
            [(n, name)] => {
                e.layout = *n;
                e.target = *n;
                e.detail = (*name).into();
                rows.push(e);
            }
            [(first, _), ..] => {
                e.target = *first;
                e.detail = "▾".into();
                rows.push(e);
                rows.extend(own.iter().map(|&(n, name)| LayoutEntry {
                    layout: n,
                    base: l,
                    name: name.into(),
                    detail: Default::default(),
                    on: true,
                    locked: false,
                    target: n,
                    sub: true,
                }));
            }
        }
    }
    rows
}

/// The DJ's value for option `id` of layout `file` in skin `skin`.
fn saved_option(skin: &str, file: &str, id: &str) -> Option<String> {
    settings::load()[OPTIONS_KEY][format!("{skin}/{file}")][id]
        .as_str()
        .map(str::to_string)
}

/// Keeps the DJ's value for an option.
fn save_option(skin: &str, file: &str, id: &str, value: &str) {
    let mut all = settings::load()[OPTIONS_KEY].clone();
    if !all.is_object() {
        all = serde_json::json!({});
    }
    let key = format!("{skin}/{file}");
    if !all[&key].is_object() {
        all[&key] = serde_json::json!({});
    }
    all[&key][id] = value.into();
    settings::set(OPTIONS_KEY, all);
}

/// Skin layout `l` of skin `skin` with the DJ's option values set.
fn with_saved(skin: &str, l: &opendj_skin::SkinLayout) -> opendj_skin::SkinLayout {
    l.with_options(|id| saved_option(skin, &l.file, id))
}

/// The skin in use for the appearance showing, and its layouts (none in a
/// safe start).
fn skin_layouts(app: &AppWindow) -> (Option<String>, Vec<opendj_skin::SkinLayout>) {
    let light = app.global::<crate::Theme>().get_light();
    let id = crate::skins::active_skin_id(light);
    (id, crate::skins::active_layouts(light))
}

/// The skin layout showing, as saved: the skin's id and the file.
fn saved_skin_layout() -> Option<(String, String)> {
    let s = settings::load();
    let v = &s[SKIN_KEY];
    Some((
        v["skin"].as_str()?.to_string(),
        v["file"].as_str()?.to_string(),
    ))
}

/// Which of `list` (the layouts of skin `id`) shows, with its number in
/// the menu: the saved one, while its skin is in use and its base is the
/// layout showing.
fn showing_in(
    saved: Option<(String, String)>,
    id: Option<&str>,
    list: &[opendj_skin::SkinLayout],
    layout: i32,
) -> Option<(i32, opendj_skin::SkinLayout)> {
    let (skin, file) = saved?;
    if id != Some(skin.as_str()) {
        return None;
    }
    let i = list.iter().position(|l| l.file == file)?;
    (list[i].base_layout() == layout).then(|| (SKIN_FIRST + i as i32, list[i].clone()))
}

/// A built-in layout was picked (or the layout changed some other way):
/// no skin layout shows any more.
pub fn built_in_picked() {
    if saved_skin_layout().is_some() {
        settings::set(SKIN_KEY, serde_json::Value::Null);
    }
}

/// The waveform step for a band height.
fn wave_level(height: &str) -> i32 {
    match height {
        "small" => 2,
        "medium" => 4,
        "large" => 6,
        _ => 8,
    }
}

/// Shows skin layout number `n`: its base layout through `switch`, then
/// what it shows or hides and how tall (refresh sets its band order).
fn pick_skin(app: &AppWindow, n: i32, switch: &dyn Fn(i32)) {
    let (Some(id), list) = skin_layouts(app) else {
        return;
    };
    let Some(l) = usize::try_from(n - SKIN_FIRST)
        .ok()
        .and_then(|i| list.get(i))
    else {
        return;
    };
    let l = with_saved(&id, l);
    let base = l.base_layout();
    if app.get_layout() != base {
        switch(base);
    }
    settings::set(SKIN_KEY, serde_json::json!({ "skin": id, "file": l.file }));
    for path in [
        "band.fx-bar.show",
        "band.waveforms.show",
        "band.waveforms.height",
    ] {
        apply_band(app, &l, path);
    }
}

/// Sets what the layout says for `path`, one of the band settings the
/// window keeps itself (the FX bar and waveforms switches, the waveform
/// height); the rest follow from `refresh`.
fn apply_band(app: &AppWindow, l: &opendj_skin::SkinLayout, path: &str) {
    match path {
        "band.fx-bar.show" => {
            if let Some(on) = l.band("fx-bar").and_then(|b| b.show) {
                app.set_fx_bar_visible(on);
                app.invoke_fx_bar_visible_changed(on);
            }
        }
        "band.waveforms.show" => {
            if let Some(on) = l.band("waveforms").and_then(|b| b.show) {
                app.set_waveforms_visible(on);
                app.invoke_waveforms_visible_changed(on);
            }
        }
        "band.waveforms.height" => {
            if let Some(h) = l.band("waveforms").and_then(|b| b.height.as_ref()) {
                app.global::<crate::WaveHeight>()
                    .invoke_set_level(l.base_layout(), wave_level(h));
            }
        }
        _ => {}
    }
}

/// An option of the skin layout showing changed in Settings.
fn option_changed(app: &AppWindow, id: &str, value: &str) {
    let (Some(skin), list) = skin_layouts(app) else {
        return;
    };
    let Some((_, l)) = showing_in(saved_skin_layout(), Some(&skin), &list, app.get_layout()) else {
        return;
    };
    let Some(o) = l.options.iter().find(|o| o.id == id) else {
        return;
    };
    save_option(&skin, &l.file, id, value);
    apply_band(app, &with_saved(&skin, &l), &o.controls);
    refresh(app);
}

/// Settings' rows for the options of `l` (as set, `set`).
fn option_rows(
    l: &opendj_skin::SkinLayout,
    set: impl Fn(&str) -> Option<String>,
) -> Vec<LayoutOptionRow> {
    l.options
        .iter()
        .map(|o| {
            let v = set(&o.id)
                .filter(|v| o.choices.contains(v) || o.kind == "switch")
                .unwrap_or_else(|| o.default.clone());
            LayoutOptionRow {
                id: o.id.as_str().into(),
                label: o.label.as_str().into(),
                switch: o.kind == "switch",
                on: v == "true",
                choices: model_of(
                    o.choices
                        .iter()
                        .map(|c| slint::SharedString::from(c.as_str())),
                ),
                chosen: o.choices.iter().position(|c| *c == v).unwrap_or(0) as i32,
            }
        })
        .collect()
}

fn model_of<T: Clone + 'static>(list: impl IntoIterator<Item = T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(list.into_iter().collect::<Vec<_>>()))
}

/// Changes the layout, as the layout menu does.
type Switch = std::rc::Rc<dyn Fn(i32)>;

thread_local! {
    /// How the layout menu changes the layout, for `skin_loaded`.
    static SWITCH: std::cell::RefCell<Option<Switch>> =
        const { std::cell::RefCell::new(None) };
}

/// A skin was just loaded: show its layout, the one built on the layout in
/// use if it has one, else its first. A skin without layouts leaves the
/// layout as it is.
pub fn skin_loaded(app: &AppWindow) {
    if standard() {
        refresh(app);
        return;
    }
    let (_, list) = skin_layouts(app);
    let Some(i) = pick_for(&list, app.get_layout()) else {
        refresh(app);
        return;
    };
    let Some(switch) = SWITCH.with_borrow(|s| s.clone()) else {
        return;
    };
    pick_skin(app, SKIN_FIRST + i as i32, &*switch);
    refresh(app);
}

/// Which of a skin's layouts to show on loading it while `layout` shows.
fn pick_for(list: &[opendj_skin::SkinLayout], layout: i32) -> Option<usize> {
    if list.is_empty() {
        return None;
    }
    Some(
        list.iter()
            .position(|l| l.base_layout() == layout)
            .unwrap_or(0),
    )
}

/// Fills the layout menu and its chooser from the saved
/// list and the layout showing. Call it whenever either changes.
pub fn refresh(app: &AppWindow) {
    let current = app.get_layout();
    let list = load();
    let (id, skins) = skin_layouts(app);
    let shown = showing_in(saved_skin_layout(), id.as_deref(), &skins, current);
    let skins_ui = app.global::<SkinsUi>();
    match (&shown, &id) {
        (Some((_, l)), Some(skin)) => {
            skins_ui.set_layout_name(l.name.as_str().into());
            skins_ui
                .set_layout_options(model_of(option_rows(l, |o| saved_option(skin, &l.file, o))));
        }
        _ => {
            skins_ui.set_layout_name(Default::default());
            skins_ui.set_layout_options(model_of(Vec::new()));
        }
    }
    let showing = match (shown, &id) {
        (Some((n, l)), Some(skin)) => Some((n, with_saved(skin, &l))),
        _ => None,
    };
    match &showing {
        Some((_, l)) => {
            let names: Vec<&str> = l.bands.iter().map(String::as_str).collect();
            let hidden: Vec<&str> = l
                .band
                .iter()
                .filter(|(_, b)| b.show == Some(false))
                .map(|(n, _)| n.as_str())
                .collect();
            let slots = l.band("sampler").and_then(|b| b.slots).unwrap_or(8) as i32;
            crate::layout_bands::set_with(app, &names, &hidden, slots);
        }
        None => crate::layout_bands::set_default(app),
    }
    crate::layout_bands::set_style(
        app,
        showing.as_ref().map(|(_, l)| &l.deck),
        showing.as_ref().and_then(|(_, l)| l.mixer_knobs.as_deref()),
    );
    let ui = app.global::<LayoutsUi>();
    ui.set_current(showing.as_ref().map_or(current, |(n, _)| *n));
    ui.set_current_name(
        showing
            .as_ref()
            .map_or(String::new(), |(_, l)| l.name.clone())
            .into(),
    );
    ui.set_has_skin_layouts(!skins.is_empty());
    let standard = standard();
    ui.set_standard(standard);
    // The menu also shows the layout in use when it isn't one of the DJ's
    // (the tour, or a mapping that sets a layout by number), at the end.
    let mut shown = on_of(&list);
    if !shown.contains(&current) && offered(current) {
        shown.push(current);
    }
    let skins: Vec<(i32, String)> = skins
        .iter()
        .map(|l| (l.base_layout(), l.name.clone()))
        .collect();
    ui.set_menu(model(menu_rows(&shown, &skins, standard)));
    ui.set_all(model(
        list.iter()
            .map(|&(l, on)| entry(l, on, locked(&list, l, current))),
    ));
}

/// Wires the menu's chooser and its Dark / Light / Auto row. `switch`
/// changes the layout as the menu does.
pub fn install(app: &AppWindow, switch: impl Fn(i32) + 'static) {
    let ui = app.global::<LayoutsUi>();
    let switch: std::rc::Rc<dyn Fn(i32)> = std::rc::Rc::new(switch);
    SWITCH.with_borrow_mut(|s| *s = Some(switch.clone()));
    let weak = app.as_weak();
    let sw = switch.clone();
    ui.on_pick_skin(move |n| {
        if let Some(app) = weak.upgrade() {
            pick_skin(&app, n, &*sw);
            refresh(&app);
        }
    });
    let weak = app.as_weak();
    let sw = switch.clone();
    ui.on_standard_picked(move |on| {
        let Some(app) = weak.upgrade() else {
            return;
        };
        settings::set(STANDARD_KEY, on.into());
        if on {
            // The built-in layout the skin's one was built on, drawn plain.
            built_in_picked();
        } else {
            let (_, list) = skin_layouts(&app);
            if let Some(i) = list
                .iter()
                .position(|l| l.base_layout() == app.get_layout())
            {
                pick_skin(&app, SKIN_FIRST + i as i32, &*sw);
            }
        }
        refresh(&app);
    });
    let weak = app.as_weak();
    ui.on_pick(move |l| {
        built_in_picked();
        switch(l);
        if let Some(app) = weak.upgrade() {
            refresh(&app);
        }
    });
    let weak = app.as_weak();
    let change = move |f: &dyn Fn(&[Row], i32) -> Vec<Row>| {
        if let Some(app) = weak.upgrade() {
            save(&f(&load(), app.get_layout()));
            refresh(&app);
        }
    };
    let change = std::rc::Rc::new(change);
    let c = change.clone();
    ui.on_toggled(move |l| {
        c(&|list, current| {
            if list.iter().any(|&(x, on)| x == l && on) {
                switched_off(list, l, current)
            } else {
                switched_on(list, l)
            }
        })
    });
    let c = change.clone();
    ui.on_moved(move |l, by| c(&|list, _| moved(list, l, by)));
    let c = change.clone();
    ui.on_reset(move || c(&|_, current| reset(current)));
    let weak = app.as_weak();
    app.global::<SkinsUi>().on_layout_option({
        let weak = app.as_weak();
        move |id, value| {
            if let Some(app) = weak.upgrade() {
                option_changed(&app, &id, &value);
            }
        }
    });
    ui.on_appearance_picked(move |m| {
        if let Some(app) = weak.upgrade() {
            crate::appearance::choose(&app, m.max(0) as usize);
        }
    });
    refresh(app);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(_: i32) -> bool {
        true
    }

    fn ons(list: &[(i32, bool)]) -> Vec<i32> {
        on_of(list)
    }

    #[test]
    fn starts_with_player_2deck_4deck_prep() {
        let list = clean(None, None, all);
        assert_eq!(ons(&list), vec![1, 0, 2, 3]);
        assert_eq!(list.last(), Some(&(4, false)));
        assert_eq!(ons(&clean(Some(vec![]), None, all)), vec![1, 0, 2, 3]);
    }

    #[test]
    fn hides_2deck_basic_while_not_offered() {
        // A DJ who had 2-Deck Basic switched on gets the rest, without it.
        let list = clean(Some(vec![1, 4, 0]), Some(vec![1, 4, 0, 2, 3]), offered);
        assert_eq!(offered(4), crate::LITE_OFFERED);
        if !crate::LITE_OFFERED {
            assert_eq!(ons(&list), vec![1, 0]);
            assert!(!list.iter().any(|t| t.0 == 4));
        }
    }

    #[test]
    fn keeps_a_list_saved_before_the_chooser() {
        // 0.6 saved only the layouts in the menu.
        let list = clean(Some(vec![1, 4, 0, 2]), None, all);
        assert_eq!(
            list,
            vec![(1, true), (4, true), (0, true), (2, true), (3, false)]
        );
    }

    #[test]
    fn keeps_the_places_of_ones_switched_off() {
        let list = clean(Some(vec![2, 1]), Some(vec![4, 2, 0, 1, 3]), all);
        assert_eq!(
            list,
            vec![(4, false), (2, true), (0, false), (1, true), (3, false)]
        );
        assert_eq!(ons(&list), vec![2, 1]);
    }

    #[test]
    fn drops_unknown_hidden_and_repeated() {
        let offered = |l: i32| (0..=4).contains(&l) && l != 3;
        let list = clean(Some(vec![2, 9, 2, 3, 1]), None, offered);
        assert_eq!(ons(&list), vec![2, 1]);
        assert!(!list.iter().any(|t| t.0 == 3 || t.0 == 9));
        assert_eq!(list.len(), 4);
    }

    #[test]
    fn a_skin_layout_shows_only_with_its_skin_and_base() {
        let text = "name = \"Club\"\nbase = \"4-deck\"\n";
        let (l, _) = opendj_skin::parse_layout("layouts/club.toml", text).unwrap();
        let list = vec![l];
        let saved = || Some(("ember".to_string(), "layouts/club.toml".to_string()));
        assert_eq!(
            showing_in(saved(), Some("ember"), &list, 2).map(|t| t.0),
            Some(SKIN_FIRST)
        );
        // Another skin in use, or a built-in layout picked since.
        assert!(showing_in(saved(), Some("paper"), &list, 2).is_none());
        assert!(showing_in(saved(), Some("ember"), &list, 0).is_none());
        assert!(showing_in(None, Some("ember"), &list, 2).is_none());
    }

    #[test]
    fn loading_a_skin_shows_its_layout_for_the_deck_count_in_use() {
        let lay = |base: &str| {
            let text = format!("name = \"L\"\nbase = \"{base}\"\n");
            opendj_skin::parse_layout("layouts/l.toml", &text)
                .unwrap()
                .0
        };
        let list = [lay("2-deck"), lay("4-deck")];
        assert_eq!(pick_for(&list, 2), Some(1));
        assert_eq!(pick_for(&list, 0), Some(0));
        assert_eq!(pick_for(&list, 1), Some(0));
        assert_eq!(pick_for(&[], 0), None);
    }

    #[test]
    fn view_steps_round() {
        assert_eq!(next_in(&[1, 4], 4), 1);
        assert_eq!(next_in(&[1, 4], 1), 4);
        assert_eq!(next_in(&[1, 4, 2], 0), 1);
        assert_eq!(next_in(&[4], 4), 4);
    }

    #[test]
    fn the_layout_in_use_and_the_last_one_stay_on() {
        let list = vec![(1, true), (4, true), (0, false)];
        assert_eq!(ons(&switched_off(&list, 4, 4)), vec![1, 4]);
        assert_eq!(ons(&switched_off(&list, 1, 4)), vec![4]);
        let one = vec![(4, true), (1, false)];
        assert_eq!(ons(&switched_off(&one, 4, 1)), vec![4]);
        assert!(locked(&one, 4, 1));
        assert!(!locked(&one, 1, 1));
    }

    #[test]
    fn switching_on_keeps_the_row() {
        let list = vec![(1, true), (4, false), (0, true)];
        assert_eq!(switched_on(&list, 4), vec![(1, true), (4, true), (0, true)]);
    }

    #[test]
    fn moves_within_bounds() {
        let list = vec![(1, true), (4, false), (0, true)];
        assert_eq!(moved(&list, 0, -1), vec![(1, true), (0, true), (4, false)]);
        assert_eq!(moved(&list, 1, -1), list);
        assert_eq!(moved(&list, 1, 5), vec![(4, false), (0, true), (1, true)]);
    }

    #[test]
    fn reset_keeps_the_layout_in_use() {
        if crate::LITE_OFFERED {
            assert!(reset(4).contains(&(4, true)));
            assert!(reset(1).contains(&(4, false)));
        } else {
            // 2-Deck Basic, hidden, isn't in the chooser at all.
            assert!(reset(0).contains(&(0, true)));
            assert!(!reset(1).iter().any(|t| t.0 == 4));
        }
    }

    #[test]
    fn the_menu_keeps_built_in_names_and_opens_the_skins_version() {
        let skins = vec![
            (0, "Flight Deck".to_string()),
            (2, "Formation".to_string()),
            (2, "Wide".to_string()),
        ];
        let rows = menu_rows(&[1, 0, 2], &skins, false);
        let names: Vec<(String, String, i32, bool)> = rows
            .iter()
            .map(|e| (e.name.to_string(), e.detail.to_string(), e.target, e.sub))
            .collect();
        assert_eq!(
            names,
            vec![
                ("Player".into(), "".into(), 1, false),
                ("2-Deck".into(), "Flight Deck".into(), SKIN_FIRST, false),
                ("4-Deck".into(), "▾".into(), SKIN_FIRST + 1, false),
                ("Formation".into(), "".into(), SKIN_FIRST + 1, true),
                ("Wide".into(), "".into(), SKIN_FIRST + 2, true),
            ]
        );
        // The one row for 2-Deck is ticked while its skin version shows.
        assert_eq!(rows[1].layout, SKIN_FIRST);
    }

    #[test]
    fn standard_lists_the_built_in_layouts_only() {
        let skins = vec![(0, "Flight Deck".to_string())];
        let rows = menu_rows(&[1, 0], &skins, true);
        assert!(rows
            .iter()
            .all(|e| e.target == e.layout && e.target < SKIN_FIRST && !e.sub));
        assert_eq!(rows.len(), 2);
    }
}
