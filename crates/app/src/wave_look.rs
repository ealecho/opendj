//! How the decks' waveforms look: the colour scheme, the stacked bands'
//! palette, whether they are drawn whole or from the bottom up, and where
//! the large waveforms' play line (the needle) is.
//!
//! Picked in the waveforms button's drop-down and kept here, so the renderer can read it
//! every frame without reading the settings file; [`version`] changes with
//! every pick so the renderer applies it once.

use std::sync::atomic::{AtomicU32, Ordering};

use opendj_waveform::{Palette, StemLayout, Style, BAND_PALETTES};

use crate::settings;

pub const COLOR_KEY: &str = "waveform_color";
pub const PALETTE_KEY: &str = "waveform_palette";
/// RGB's palette: 0 Red-Amber (the default), 1 Red-Green-Blue.
pub const RGB_PALETTE_KEY: &str = "waveform_rgb_palette";
/// How the Stems look lays the stems out: 0 Stacked (the default), 1 in
/// 3 Lanes.
pub const STEM_LAYOUT_KEY: &str = "waveform_stem_layout";
/// Full or Half, for the large waveforms and the overviews alike (the key
/// keeps its first name, from when only the overview could be half).
pub const HALF_KEY: &str = "waveform_overview_half";
/// The needle: 0 in the middle, 1 a quarter in from the left.
pub const NEEDLE_KEY: &str = "waveform_needle";
/// Settings › Appearance › Size follows gain, on at first: a deck's gain
/// knob sizes its large waveform (not the overview).
pub const GAIN_KEY: &str = "waveform_follows_gain";
/// The Wave panel's Follow EQ switch, off at first: a deck's EQ knobs and
/// kills shape its large waveform (not the overview).
pub const EQ_KEY: &str = "waveform_follows_eq";
/// Vocals, in the waveforms button's drop-down: what runs along the bottom
/// of the large waveforms, one of [`VOCALS_LABELS`]. Lyrics at first.
pub const VOCALS_KEY: &str = "waveform_vocals";
/// The switches Vocals took over: Show vocals (the cyan strip) and Show
/// lyrics. Read once, when Vocals has never been picked.
const OLD_BAR_KEY: &str = "waveform_vocal_tint";
const OLD_LYRICS_KEY: &str = "waveform_lyrics";
/// What runs along the bottom of the large waveforms, never both: nothing,
/// a cyan bar where someone sings, or the timed lyrics.
pub const VOCALS_LABELS: [&str; 3] = ["Off", "Bar", "Lyrics"];
const VOCALS_BAR: u32 = 1;
const VOCALS_LYRICS: u32 = 2;
/// Phrases, in the waveforms button's drop-down: the overviews' phrase bar
/// and the large waveforms' phrase flags, each kept under its own key.
pub const PHRASES_LABELS: [&str; 4] = ["Off", "Overview", "Waveform", "Both"];
const PHRASE_BAR_KEY: &str = "phrases_visible";
const PHRASE_FLAGS_KEY: &str = "phrase_flags_visible";
/// What the 2-Deck phrase bar's blocks say (Settings › Appearance ›
/// Phrases); the large waveforms' flags always name the next phrase.
pub const PHRASE_LABELS_KEY: &str = "phrase_labels";
pub const PHRASE_LABELS: [&str; 4] = ["Off", "Type", "Type + length", "Length"];
/// Settings' Phrases switch: on shows the phrase bar and the flags.
pub const PHRASES_ON_KEY: &str = "phrases";

/// The color schemes, in the drop-down's order.
pub const COLOR_LABELS: [&str; 4] = ["RGB", "3-Band", "Stems", "Mono"];
/// What each scheme is saved as: Stems kept the 3 it had beside the Blue
/// scheme (2), which is gone; a saved Blue comes back as RGB.
const COLOR_SAVED: [u32; 4] = [0, 1, 3, 4];
/// Mono's tint: 0 the accent (at first), 1 white, 2 one of the accent
/// swatches, [`MONO_SWATCH_KEY`].
pub const MONO_TINT_KEY: &str = "waveform_mono_tint";
pub const MONO_SWATCH_KEY: &str = "waveform_mono_swatch";
pub const MONO_TINT_LABELS: [&str; 3] = ["Accent", "White", "Custom"];
/// Mono's White: a light grey, so its dim end is grey and its bright end
/// white.
const MONO_WHITE: u32 = 0xE4E8EA;
/// The stacked bands' palettes, in [`BAND_PALETTES`] order.
pub const PALETTE_LABELS: [&str; BAND_PALETTES.len()] = ["Blue-Orange-White", "Lilac-Cyan-White"];
/// The Stems look's layouts, in [`StemLayout`] order.
pub const STEM_LAYOUT_LABELS: [&str; 2] = ["Stacked", "3 Lanes"];
pub const SHAPE_LABELS: [&str; 2] = ["Full", "Half"];
/// Where the needle is, as a fraction of the waveform's width, for Center
/// and Left.
pub const NEEDLE_AT: [f32; 2] = [0.5, 0.25];

static COLOR: AtomicU32 = AtomicU32::new(0);
static PALETTE: AtomicU32 = AtomicU32::new(0);
static RGB_PALETTE: AtomicU32 = AtomicU32::new(0);
static STEM_LAYOUT: AtomicU32 = AtomicU32::new(0);
static HALF: AtomicU32 = AtomicU32::new(0);
static NEEDLE: AtomicU32 = AtomicU32::new(0);
static VERSION: AtomicU32 = AtomicU32::new(1);
static GAIN: AtomicU32 = AtomicU32::new(1);
static EQ: AtomicU32 = AtomicU32::new(0);
static VOCALS: AtomicU32 = AtomicU32::new(VOCALS_LYRICS);
static MONO_TINT: AtomicU32 = AtomicU32::new(0);
static MONO_SWATCH: AtomicU32 = AtomicU32::new(0);
/// The skin's waveform colours (`[waveform]` in its scheme), low, mid and
/// high as `0xRRGGBB`, or [`NO_COLOUR`] where it sets none.
static SKIN_WAVE: [AtomicU32; 3] = [
    AtomicU32::new(NO_COLOUR),
    AtomicU32::new(NO_COLOUR),
    AtomicU32::new(NO_COLOUR),
];
const NO_COLOUR: u32 = u32::MAX;
/// The Skin palette's place in the RGB and 3-Band rows: after the
/// built-in ones, shown only while the skin has waveform colours.
pub const SKIN_PALETTE: usize = PALETTE_LABELS.len();
const _: () = assert!(SKIN_PALETTE == opendj_waveform::RGB_PALETTES.len());
/// The last skin whose waveform colours were picked for the DJ (its id and
/// colours), so a skin's colours are picked once, when it is.
const SKIN_SEEN_KEY: &str = "waveform_skin_seen";

/// Reads the saved choices; called once at start.
pub fn load() {
    let read = |key, len: usize| (settings::number(key, 0.0).max(0.0) as usize).min(len - 1) as u32;
    let saved = settings::number(COLOR_KEY, 0.0).max(0.0) as u32;
    COLOR.store(color_from_saved(saved) as u32, Ordering::Relaxed);
    PALETTE.store(read(PALETTE_KEY, SKIN_PALETTE + 1), Ordering::Relaxed);
    RGB_PALETTE.store(read(RGB_PALETTE_KEY, SKIN_PALETTE + 1), Ordering::Relaxed);
    STEM_LAYOUT.store(
        read(STEM_LAYOUT_KEY, STEM_LAYOUT_LABELS.len()),
        Ordering::Relaxed,
    );
    HALF.store(read(HALF_KEY, SHAPE_LABELS.len()), Ordering::Relaxed);
    NEEDLE.store(read(NEEDLE_KEY, NEEDLE_AT.len()), Ordering::Relaxed);
    MONO_TINT.store(
        read(MONO_TINT_KEY, MONO_TINT_LABELS.len()),
        Ordering::Relaxed,
    );
    MONO_SWATCH.store(
        read(MONO_SWATCH_KEY, crate::appearance::SWATCHES.len()),
        Ordering::Relaxed,
    );
    GAIN.store(settings::flag(GAIN_KEY, true) as u32, Ordering::Relaxed);
    EQ.store(settings::flag(EQ_KEY, false) as u32, Ordering::Relaxed);
    VOCALS.store(saved_vocals(), Ordering::Relaxed);
    crate::browser::set_wave_lyrics(vocals() == VOCALS_LYRICS as usize);
    VERSION.fetch_add(1, Ordering::Relaxed);
}

fn pick(cell: &AtomicU32, key: &str, index: usize, len: usize) {
    let i = index.min(len - 1) as u32;
    cell.store(i, Ordering::Relaxed);
    settings::set(key, serde_json::json!(i));
    VERSION.fetch_add(1, Ordering::Relaxed);
}

/// Vocals as saved, or from the two switches it replaced: the bar if Show
/// vocals was on (it was off at first), else the lyrics unless Show lyrics
/// was switched off.
fn saved_vocals() -> u32 {
    let saved = settings::load();
    if let Some(n) = saved[VOCALS_KEY].as_u64() {
        return (n as usize).min(VOCALS_LABELS.len() - 1) as u32;
    }
    vocals_from_switches(
        saved[OLD_BAR_KEY].as_bool().unwrap_or(false),
        saved[OLD_LYRICS_KEY].as_bool().unwrap_or(true),
    )
}

fn vocals_from_switches(bar: bool, lyrics: bool) -> u32 {
    match (bar, lyrics) {
        (true, _) => VOCALS_BAR,
        (false, true) => VOCALS_LYRICS,
        (false, false) => 0,
    }
}

/// The drop-down's scheme for a saved value: RGB for anything unknown,
/// and for the Blue scheme that was dropped.
fn color_from_saved(saved: u32) -> usize {
    COLOR_SAVED.iter().position(|&v| v == saved).unwrap_or(0)
}

pub fn choose_color(index: usize) {
    let i = index.min(COLOR_LABELS.len() - 1);
    COLOR.store(i as u32, Ordering::Relaxed);
    settings::set(COLOR_KEY, serde_json::json!(COLOR_SAVED[i]));
    VERSION.fetch_add(1, Ordering::Relaxed);
}

pub fn choose_palette(index: usize) {
    pick(&PALETTE, PALETTE_KEY, index, SKIN_PALETTE + 1);
}

pub fn choose_rgb_palette(index: usize) {
    pick(&RGB_PALETTE, RGB_PALETTE_KEY, index, SKIN_PALETTE + 1);
}

/// The skin in use changed: `id` and its scheme's waveform colours by
/// band name (none for a skin without them). The Wave menu offers them as
/// Skin under RGB and 3-Band, and picks them the first time this skin (with
/// these colours) is used. Returns whether anything changed.
pub fn set_skin_colours(id: Option<&str>, colours: &[(String, u32)]) -> bool {
    let mut changed = false;
    for (i, band) in opendj_skin::WAVEFORM_BANDS.iter().enumerate() {
        let v = colours
            .iter()
            .find(|(n, _)| n == band)
            .map_or(NO_COLOUR, |(_, c)| *c);
        changed |= SKIN_WAVE[i].swap(v, Ordering::Relaxed) != v;
    }
    if colours.is_empty() {
        if changed {
            VERSION.fetch_add(1, Ordering::Relaxed);
        }
        return changed;
    }
    let key = format!(
        "{}:{}",
        id.unwrap_or(""),
        colours
            .iter()
            .map(|(n, c)| format!("{n}={c:06x}"))
            .collect::<Vec<_>>()
            .join(",")
    );
    if settings::load()[SKIN_SEEN_KEY].as_str() != Some(key.as_str()) {
        settings::set(SKIN_SEEN_KEY, serde_json::json!(key));
        choose_palette(SKIN_PALETTE);
        choose_rgb_palette(SKIN_PALETTE);
        changed = true;
    }
    if changed {
        VERSION.fetch_add(1, Ordering::Relaxed);
    }
    changed
}

/// The skin's waveform colours, each band falling back to `fallback`'s;
/// None when the skin sets none.
fn skin_palette(fallback: Palette) -> Option<Palette> {
    let band = |i: usize, f: [f32; 4]| match SKIN_WAVE[i].load(Ordering::Relaxed) {
        NO_COLOUR => f,
        v => {
            let c = |shift: u32| ((v >> shift) & 0xFF) as f32 / 255.0;
            [c(16), c(8), c(0), 1.0]
        }
    };
    if SKIN_WAVE
        .iter()
        .all(|c| c.load(Ordering::Relaxed) == NO_COLOUR)
    {
        return None;
    }
    Some(Palette {
        low: band(0, fallback.low),
        mid: band(1, fallback.mid),
        high: band(2, fallback.high),
        ..fallback
    })
}

/// The Skin palette's colours for the Wave menu's swatches (low, mid,
/// high), or none when the skin sets no waveform colours.
pub fn skin_swatches() -> Vec<slint::Color> {
    skin_palette(Palette::bands(0))
        .map(|p| {
            [p.low, p.mid, p.high]
                .iter()
                .map(|c| {
                    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
                    slint::Color::from_rgb_u8(b(c[0]), b(c[1]), b(c[2]))
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn choose_stem_layout(index: usize) {
    pick(
        &STEM_LAYOUT,
        STEM_LAYOUT_KEY,
        index,
        STEM_LAYOUT_LABELS.len(),
    );
}

/// How the Stems look lays the stems out.
pub fn stem_layout() -> StemLayout {
    match STEM_LAYOUT.load(Ordering::Relaxed) {
        1 => StemLayout::Lanes,
        _ => StemLayout::Stacked,
    }
}

pub fn choose_half(index: usize) {
    pick(&HALF, HALF_KEY, index, SHAPE_LABELS.len());
}

pub fn choose_needle(index: usize) {
    pick(&NEEDLE, NEEDLE_KEY, index, NEEDLE_AT.len());
}

pub fn choose_mono_tint(index: usize) {
    pick(&MONO_TINT, MONO_TINT_KEY, index, MONO_TINT_LABELS.len());
}

/// Mono's Custom tint: one of the accent swatches.
pub fn choose_mono_swatch(index: usize) {
    pick(
        &MONO_SWATCH,
        MONO_SWATCH_KEY,
        index,
        crate::appearance::SWATCHES.len(),
    );
}

/// The accent changed: Mono following it is drawn again in it.
pub fn accent_changed() {
    VERSION.fetch_add(1, Ordering::Relaxed);
}

/// Mono's tint, `0xRRGGBB`.
pub fn mono_tint() -> u32 {
    let swatches = &crate::appearance::SWATCHES;
    match MONO_TINT.load(Ordering::Relaxed) {
        1 => MONO_WHITE,
        2 => swatches[(MONO_SWATCH.load(Ordering::Relaxed) as usize).min(swatches.len() - 1)].1,
        _ => crate::appearance::accent(),
    }
}

/// Size follows gain was switched; saved by the caller.
pub fn set_follows_gain(on: bool) {
    GAIN.store(on as u32, Ordering::Relaxed);
}

pub fn follows_gain() -> bool {
    GAIN.load(Ordering::Relaxed) == 1
}

/// Switches Follow EQ, and saves it.
pub fn choose_follows_eq(on: bool) {
    EQ.store(on as u32, Ordering::Relaxed);
    settings::set(EQ_KEY, serde_json::json!(on));
}

pub fn follows_eq() -> bool {
    EQ.load(Ordering::Relaxed) == 1
}

/// The EQ gains a deck's large waveform follows, from its low, mid and
/// high knobs (1 flat, 0 to 4) and kills: none unless Follow EQ is on, nor
/// while an outside mixer does the mixing (the knobs then change nothing
/// heard).
pub fn eq_gains(knobs: [f64; 3], kills: [bool; 3], external_mixer: bool) -> Option<[f32; 3]> {
    (follows_eq() && !external_mixer)
        .then(|| std::array::from_fn(|i| if kills[i] { 0.0 } else { knobs[i] as f32 }))
}

/// Picks what runs along the bottom of the large waveforms, and saves it.
pub fn choose_vocals(index: usize) {
    let i = index.min(VOCALS_LABELS.len() - 1) as u32;
    VOCALS.store(i, Ordering::Relaxed);
    settings::set(VOCALS_KEY, serde_json::json!(i));
    crate::browser::set_wave_lyrics(i == VOCALS_LYRICS);
    VERSION.fetch_add(1, Ordering::Relaxed);
}

/// Which of [`VOCALS_LABELS`] is in use.
pub fn vocals() -> usize {
    VOCALS.load(Ordering::Relaxed) as usize
}

/// Whether the large waveforms mark the sung parts with a cyan bar.
pub fn show_vocals() -> bool {
    VOCALS.load(Ordering::Relaxed) == VOCALS_BAR
}

/// Whether the large waveforms label the tempo where it changes: always,
/// as only a grid whose tempo moves (Flexible, or with tempo sections)
/// has labels to show.
pub fn tempo_labels() -> bool {
    true
}

/// Which of [`PHRASES_LABELS`] the overviews' phrase bar and the large
/// waveforms' flags make.
fn phrases_index(bar: bool, flags: bool) -> usize {
    bar as usize + 2 * flags as usize
}

/// How tall a deck's waveforms are drawn for its gain knob (1 at the
/// middle, 0 to 4): unchanged unless Size follows gain is on, and then kept
/// between a quarter and twice the height so a waveform never vanishes.
pub fn gain_scale(pregain: f64) -> f32 {
    if follows_gain() {
        pregain.clamp(0.25, 2.0) as f32
    } else {
        1.0
    }
}

/// Which of [`COLOR_LABELS`] is in use.
pub fn color() -> usize {
    COLOR.load(Ordering::Relaxed) as usize
}

/// Which of [`PALETTE_LABELS`] is in use.
pub fn palette_index() -> usize {
    PALETTE.load(Ordering::Relaxed) as usize
}

/// Whether the waveforms are drawn from the bottom up.
pub fn half() -> bool {
    HALF.load(Ordering::Relaxed) == 1
}

/// Which of [`PHRASE_LABELS`] the phrase bar uses: Type unless picked.
pub fn phrase_label() -> usize {
    (settings::number(PHRASE_LABELS_KEY, 1.0).max(0.0) as usize).min(PHRASE_LABELS.len() - 1)
}

/// Whether the play line sits left rather than in the middle.
pub fn needle_left() -> bool {
    NEEDLE.load(Ordering::Relaxed) == 1
}

/// Where the large waveforms' play line is, as a fraction of their width.
pub fn needle() -> f32 {
    NEEDLE_AT[(NEEDLE.load(Ordering::Relaxed) as usize).min(NEEDLE_AT.len() - 1)]
}

/// Shows the choices in the waveforms button's drop-down and takes its
/// picks.
pub fn install(app: &crate::AppWindow) {
    use slint::ComponentHandle;
    let ui = app.global::<crate::WaveLook>();
    show(&ui);
    let weak = app.as_weak();
    let after = move |choose: &dyn Fn()| {
        choose();
        if let Some(app) = weak.upgrade() {
            show(&app.global::<crate::WaveLook>());
            app.window().request_redraw();
        }
    };
    let a = after.clone();
    ui.on_pick_color(move |i| a(&|| choose_color(i.max(0) as usize)));
    let a = after.clone();
    ui.on_pick_palette(move |i| a(&|| choose_palette(i.max(0) as usize)));
    let a = after.clone();
    ui.on_pick_rgb_palette(move |i| a(&|| choose_rgb_palette(i.max(0) as usize)));
    let a = after.clone();
    ui.on_pick_stem_layout(move |i| a(&|| choose_stem_layout(i.max(0) as usize)));
    let a = after.clone();
    ui.on_pick_half(move |half| a(&|| choose_half(half as usize)));
    let a = after.clone();
    ui.on_pick_needle_left(move |left| a(&|| choose_needle(left as usize)));
    let a = after.clone();
    ui.on_pick_mono_tint(move |i| a(&|| choose_mono_tint(i.max(0) as usize)));
    let a = after.clone();
    ui.on_pick_mono_swatch(move |i| a(&|| choose_mono_swatch(i.max(0) as usize)));
    let a = after.clone();
    ui.on_pick_vocals(move |i| a(&|| choose_vocals(i.max(0) as usize)));
    let a = after.clone();
    ui.on_pick_follows_eq(move |on| a(&|| choose_follows_eq(on)));
    // Phrases: the overviews' bar and the large waveforms' flags.
    let phrases = app.global::<crate::PhraseView>();
    phrases.set_visible(settings::flag(PHRASE_BAR_KEY, true));
    phrases.set_waveform_visible(settings::flag(PHRASE_FLAGS_KEY, true));
    ui.set_phrases(phrases_index(phrases.get_visible(), phrases.get_waveform_visible()) as i32);
    app.global::<crate::PhraseBars>()
        .set_label(phrase_label() as i32);
    let weak = app.as_weak();
    ui.on_pick_phrases(move |i| {
        let i = (i.max(0) as usize).min(PHRASES_LABELS.len() - 1);
        let (bar, flags) = (i & 1 == 1, i & 2 == 2);
        settings::set(PHRASE_BAR_KEY, serde_json::json!(bar));
        settings::set(PHRASE_FLAGS_KEY, serde_json::json!(flags));
        if let Some(app) = weak.upgrade() {
            let phrases = app.global::<crate::PhraseView>();
            phrases.set_visible(bar);
            phrases.set_waveform_visible(flags);
            app.global::<crate::WaveLook>().set_phrases(i as i32);
            app.window().request_redraw();
        }
    });
}

fn show(ui: &crate::WaveLook) {
    ui.set_color(color() as i32);
    ui.set_palette(palette_index() as i32);
    ui.set_rgb_palette(RGB_PALETTE.load(Ordering::Relaxed) as i32);
    ui.set_stem_layout(STEM_LAYOUT.load(Ordering::Relaxed) as i32);
    ui.set_half(half());
    ui.set_needle(needle());
    ui.set_vocals(vocals() as i32);
    ui.set_follows_eq(follows_eq());
    ui.set_mono_tint(MONO_TINT.load(Ordering::Relaxed) as i32);
    ui.set_mono_swatch(MONO_SWATCH.load(Ordering::Relaxed) as i32);
    ui.set_skin_colors(slint::ModelRc::new(slint::VecModel::from(skin_swatches())));
}

/// Shows the Wave menu's choices again, after the skin's colours changed.
pub fn refresh(app: &crate::AppWindow) {
    use slint::ComponentHandle;
    show(&app.global::<crate::WaveLook>());
}

/// Changes whenever a choice does.
pub fn version() -> u32 {
    VERSION.load(Ordering::Relaxed)
}

/// The waveform style for the color scheme in use.
pub fn style() -> Style {
    match color() {
        1 => Style::Bands,
        2 => Style::Stems,
        3 => Style::Tone,
        _ => Style::Rgb,
    }
}

/// The band colours: RGB and 3-Band use the palette picked for each.
pub fn palette() -> Palette {
    match style() {
        Style::Bands => match palette_index() {
            SKIN_PALETTE => skin_palette(Palette::bands(0)).unwrap_or(Palette::bands(0)),
            i => Palette::bands(i),
        },
        Style::Rgb => match RGB_PALETTE.load(Ordering::Relaxed) as usize {
            SKIN_PALETTE => skin_palette(Palette::rgb(0)).unwrap_or(Palette::rgb(0)),
            i => Palette::rgb(i),
        },
        Style::Tone => {
            let v = mono_tint();
            let c = |shift: u32| ((v >> shift) & 0xFF) as f32 / 255.0;
            Palette {
                low: [c(16), c(8), c(0), 1.0],
                ..Palette::default()
            }
        }
        _ => Palette::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Mutex, MutexGuard};

    /// The look lives in statics shared by every test, which run on many
    /// threads: one test's scheme mid-way through another's broke its
    /// palette check. Each test that sets them holds this.
    static LOOK: Mutex<()> = Mutex::new(());

    fn lock() -> MutexGuard<'static, ()> {
        LOOK.lock().unwrap_or_else(|e| e.into_inner())
    }

    #[test]
    fn skin_palette_fills_missing_bands() {
        let _look = lock();
        for c in &SKIN_WAVE {
            c.store(NO_COLOUR, Ordering::Relaxed);
        }
        assert_eq!(skin_palette(Palette::bands(0)), None);
        SKIN_WAVE[0].store(0x0050e0, Ordering::Relaxed);
        let p = skin_palette(Palette::rgb(0)).unwrap();
        assert_eq!(p.low, [0.0, 0x50 as f32 / 255.0, 0xe0 as f32 / 255.0, 1.0]);
        assert_eq!(p.mid, Palette::rgb(0).mid);
        COLOR.store(1, Ordering::Relaxed);
        PALETTE.store(SKIN_PALETTE as u32, Ordering::Relaxed);
        assert_eq!(palette().low, p.low);
        SKIN_WAVE[0].store(NO_COLOUR, Ordering::Relaxed);
        // The skin's colours gone: Skin falls back to the first palette.
        assert_eq!(palette(), Palette::bands(0));
        PALETTE.store(0, Ordering::Relaxed);
        COLOR.store(0, Ordering::Relaxed);
    }

    #[test]
    fn scheme_sets_style_and_palette() {
        let _look = lock();
        COLOR.store(1, Ordering::Relaxed);
        PALETTE.store(1, Ordering::Relaxed);
        assert_eq!(style(), Style::Bands);
        assert_eq!(palette(), Palette::bands(1));
        COLOR.store(0, Ordering::Relaxed);
        assert_eq!(style(), Style::Rgb);
        assert_eq!(palette(), Palette::default());
        RGB_PALETTE.store(1, Ordering::Relaxed);
        assert_eq!(palette(), Palette::rgb(1));
        assert_ne!(palette(), Palette::default());
        RGB_PALETTE.store(0, Ordering::Relaxed);
    }

    #[test]
    fn saved_schemes_come_back_without_blue() {
        let _look = lock();
        assert_eq!(color_from_saved(0), 0);
        assert_eq!(color_from_saved(1), 1);
        // The dropped Blue scheme comes back as RGB; Stems keeps its 3.
        assert_eq!(color_from_saved(2), 0);
        assert_eq!(color_from_saved(3), 2);
        assert_eq!(color_from_saved(4), 3);
        assert_eq!(color_from_saved(9), 0);
        COLOR.store(2, Ordering::Relaxed);
        assert_eq!(style(), Style::Stems);
        COLOR.store(0, Ordering::Relaxed);
    }

    #[test]
    fn mono_is_toned_in_its_tint() {
        let _look = lock();
        COLOR.store(3, Ordering::Relaxed);
        assert_eq!(style(), Style::Tone);
        MONO_TINT.store(1, Ordering::Relaxed);
        assert_eq!(mono_tint(), MONO_WHITE);
        let low = palette().low;
        assert!((low[0] - 0xE4 as f32 / 255.0).abs() < 1e-6);
        MONO_TINT.store(2, Ordering::Relaxed);
        MONO_SWATCH.store(99, Ordering::Relaxed);
        let last = crate::appearance::SWATCHES.len() - 1;
        assert_eq!(mono_tint(), crate::appearance::SWATCHES[last].1);
        MONO_TINT.store(0, Ordering::Relaxed);
        assert_eq!(mono_tint(), crate::appearance::accent());
        MONO_SWATCH.store(0, Ordering::Relaxed);
        COLOR.store(0, Ordering::Relaxed);
    }

    #[test]
    fn needle_is_center_or_a_quarter_in() {
        let _look = lock();
        NEEDLE.store(0, Ordering::Relaxed);
        assert_eq!(needle(), 0.5);
        NEEDLE.store(1, Ordering::Relaxed);
        assert_eq!(needle(), 0.25);
        NEEDLE.store(7, Ordering::Relaxed);
        assert_eq!(needle(), 0.25);
        NEEDLE.store(0, Ordering::Relaxed);
    }

    #[test]
    fn vocals_come_from_the_old_switches() {
        // Show vocals on wins: the bar and the lyrics never show together.
        assert_eq!(vocals_from_switches(true, true), VOCALS_BAR);
        assert_eq!(vocals_from_switches(true, false), VOCALS_BAR);
        assert_eq!(vocals_from_switches(false, true), VOCALS_LYRICS);
        assert_eq!(vocals_from_switches(false, false), 0);
    }

    #[test]
    fn phrases_pick_bar_flags_or_both() {
        assert_eq!(PHRASES_LABELS[phrases_index(false, false)], "Off");
        assert_eq!(PHRASES_LABELS[phrases_index(true, false)], "Overview");
        assert_eq!(PHRASES_LABELS[phrases_index(false, true)], "Waveform");
        assert_eq!(PHRASES_LABELS[phrases_index(true, true)], "Both");
    }

    #[test]
    fn eq_gains_only_when_on() {
        let knobs = [0.5, 1.0, 2.0];
        choose_follows_eq_quietly(false);
        assert_eq!(eq_gains(knobs, [false; 3], false), None);
        choose_follows_eq_quietly(true);
        assert_eq!(eq_gains(knobs, [false; 3], false), Some([0.5, 1.0, 2.0]));
        assert_eq!(
            eq_gains(knobs, [true, false, true], false),
            Some([0.0, 1.0, 0.0])
        );
        assert_eq!(eq_gains(knobs, [false; 3], true), None, "outside mixer");
        choose_follows_eq_quietly(false);
    }

    /// Switches Follow EQ without saving it.
    fn choose_follows_eq_quietly(on: bool) {
        EQ.store(on as u32, Ordering::Relaxed);
    }

    #[test]
    fn gain_sizes_only_when_on() {
        set_follows_gain(false);
        assert_eq!(gain_scale(2.0), 1.0);
        set_follows_gain(true);
        assert_eq!(gain_scale(1.5), 1.5);
        assert_eq!(gain_scale(0.0), 0.25);
        assert_eq!(gain_scale(4.0), 2.0);
        set_follows_gain(false);
    }
}
