//! GPU waveform rendering.
//!
//! Each [`WaveformView`] owns a texture. Every frame, [`WaveformView::render`]
//! draws the waveform into it with a fragment shader; the UI shows the same
//! texture as an image, so pixels never leave the GPU. A track's summary
//! (band peaks and RMS, at full resolution and at every coarser level) is
//! uploaded once as a [`GpuTrack`] that a deck's views share; per frame only
//! a small uniform block changes.
//!
//! This follows the approach of Mixxx's `allshader` renderers
//! (`src/waveform/renderers/allshader`), on wgpu instead of OpenGL.
//!
//! Zoomed right in, a scrolling view given the track's audio (see
//! [`WaveformView::set_samples`]) draws the real wave instead (see
//! [`detail`]).

use std::sync::Arc;

pub mod detail;
pub use detail::Samples;

use bytemuck::{Pod, Zeroable};
pub use wgpu;

pub const TEXTURE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// How much a view draws (see [`WaveformView::set_quality`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Quality {
    /// Everything.
    #[default]
    High,
    /// The summary only, for slow graphics: no close-up wave from the
    /// samples, and RGB without its white attacks.
    Low,
}

/// How the waveform is coloured.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Style {
    /// One shape coloured by the balance of the bands (Mixxx's RGB).
    #[default]
    Rgb,
    /// Low, mid and high drawn as separate stacked shapes.
    Bands,
    /// One shape in two flat colours, for a music player's scrubber: the
    /// played part in the accent, the rest grey, the mix zone (see
    /// [`WaveformView::set_mix`]) in a dim accent. No cues or minute dots.
    Mono,
    /// One shape in blue, lighter where the highs are loud (rekordbox's
    /// Blue).
    Blue,
    /// Each stem in its own colour, laid out as [`StemLayout`] says, from
    /// the stem levels a [`GpuTrack`] has (see [`Extras`]); [`Style::Rgb`]
    /// for a track without them.
    Stems,
    /// One tint (the palette's `low`) shaded from dim where the lows lead
    /// to near white where the highs do: the Wave panel's Mono.
    Tone,
}

/// Stems a waveform draws at most, as the engine plays them.
pub const MAX_STEMS: usize = 5;

/// How [`Style::Stems`] lays the stems out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StemLayout {
    /// One waveform, the track's own shape, cut into a layer per stem that
    /// sit one on the other from the line out (see [`StemRole`]), so no
    /// stem hides another.
    #[default]
    Stacked,
    /// A scrolling view split into three thin waveforms, from the top:
    /// drums, music (bass and the rest) and vocals, each stacked as above.
    /// Overviews stay [`StemLayout::Stacked`].
    Lanes,
}

/// What a stem is, which places it: its lane in [`StemLayout::Lanes`] and
/// its layer in [`StemLayout::Stacked`], in this order from the line out
/// (kick and bass at the core, hats on the outside, as the highs are in the
/// 3-Band look).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum StemRole {
    /// The kick, or all the drums in one stem.
    Kick,
    Bass,
    /// Anything else: chords, synths, guitars ("other", "instrumental").
    Music,
    Vocal,
    /// Hi-hats, cymbals and the rest of the drums above the kick.
    Hats,
}

impl StemRole {
    /// The role a stem's name suggests (as NI STEM files, Demucs and the
    /// engine name them); [`StemRole::Music`] for any other name.
    pub fn from_name(name: &str) -> Self {
        let n = name.to_ascii_lowercase();
        let has = |words: &[&str]| words.iter().any(|w| n.contains(w));
        if has(&["vocal", "voice", "vox", "acapella"]) {
            Self::Vocal
        } else if has(&["hat", "cymbal", "perc", "snare"]) {
            Self::Hats
        } else if has(&["kick", "drum", "beat"]) {
            Self::Kick
        } else if has(&["bass", "sub"]) {
            Self::Bass
        } else {
            Self::Music
        }
    }

    /// The lane it takes in [`StemLayout::Lanes`]: 0 drums, 1 music, 2 vocals.
    pub fn lane(self) -> u32 {
        match self {
            Self::Kick | Self::Hats => 0,
            Self::Bass | Self::Music => 1,
            Self::Vocal => 2,
        }
    }
}

/// Each stem's lane and layer (from the line out) for the shader, from
/// their roles: stems with the same role keep their order.
fn stem_places(roles: &[StemRole]) -> [[f32; 4]; MAX_STEMS] {
    let n = roles.len().min(MAX_STEMS);
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_key(|&k| (roles[k], k));
    let mut places = [[0.0; 4]; MAX_STEMS];
    for (layer, &k) in order.iter().enumerate() {
        places[k] = [roles[k].lane() as f32, layer as f32, 0.0, 0.0];
    }
    places
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Zoomed-in view centred on the play position.
    Scrolling,
    /// The whole track, with the played part darkened.
    Overview,
}

/// What to draw this frame. All positions are in seconds.
#[derive(Clone, Debug)]
pub struct Frame {
    pub play_seconds: f64,
    /// Seconds of audio across the full width (scrolling mode only).
    pub visible_seconds: f64,
    pub duration: f64,
    /// The beat number of the track's first bar, numbered 1 on the scrolling
    /// waveform; a multiple of 4, as bar lines fall every fourth beat from 0.
    pub first_bar_beat: f64,
    /// The beat grid's sections around the view, earliest first.
    pub grid: [Option<GridSection>; GRID_SECTIONS],
    pub cue: Option<f64>,
    pub loop_range: Option<(f64, f64)>,
    /// Where a loop being marked out starts (after loop in, before loop
    /// out); drawn up to the play position.
    pub loop_marking: Option<f64>,
    /// Hot cues 1 to 16.
    pub hotcues: [Option<f64>; 16],
    /// Memory cues and saved loops, earliest first, at most
    /// [`MAX_MEMORY`]: a thin line with a small triangle standing on the
    /// bottom edge, and a saved loop's span as a band along the bottom.
    pub memory: Vec<MemoryMark>,
    /// Where the silent playhead is while slip mode holds the track
    /// elsewhere; drawn as a ghost play line.
    pub slip: Option<f64>,
    pub gain: f32,
    /// Where each phrase starts and its kind, earliest first; empty to
    /// draw none, at most [`MAX_PHRASES`]. The overview draws them as a
    /// bar along its foot; the scrolling waveform as a flag at each start,
    /// a line in the phrase's colour with its name in a tab (and on a live
    /// deck, which shows the leading deck's phrases, a thin strip along
    /// the top as well).
    pub phrases: Vec<(f64, PhraseKind)>,
    /// Tempo labels, earliest first. The scrolling waveform draws a tab
    /// with the BPM at each; one on or within [`TEMPO_MERGE_BEATS`] of a
    /// phrase start drawn this frame joins that phrase's flag instead
    /// ("DROP · 124"). The overview draws a tick along its top at each.
    /// At most [`MAX_TEMPOS`].
    pub tempos: Vec<TempoLabel>,
    /// Where a track that changes key moves to another, earliest first:
    /// the scrolling waveform puts the new key on the phrase flag within
    /// [`KEY_MERGE_SECONDS`], else on a tab of its own; the overview draws
    /// a tick in the key's colour along its top. At most [`MAX_KEYS`].
    pub keys: Vec<KeyLabel>,
}

/// Memory cues and saved loops the shader draws at once.
pub const MAX_MEMORY: usize = 16;

/// A memory cue or saved loop on the waveform: where it is, where a saved
/// loop ends, and its colour (0xRRGGBB).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MemoryMark {
    pub seconds: f64,
    pub end: Option<f64>,
    pub color: u32,
}

/// Key labels the shader draws at once: a track has few key changes.
pub const MAX_KEYS: usize = 16;

/// How near a phrase start, in seconds, a key label joins its flag (key
/// changes snap to phrase starts, so they meet exactly or not at all).
pub const KEY_MERGE_SECONDS: f64 = 0.05;

/// The characters a key label can use, after the digits: Camelot ("3B"),
/// Open Key ("4d", "11m") and note names ("D#", "Bbm").
const KEY_GLYPHS: [char; 11] = ['A', 'B', 'C', 'D', 'E', 'F', 'G', 'm', 'd', '#', 'b'];

/// A key label: where the key changes, the new key as the settings write it
/// (up to four of the digits and [`KEY_GLYPHS`]), and its number on the
/// Camelot wheel (1 to 12), which picks its colour.
#[derive(Clone, Debug, PartialEq)]
pub struct KeyLabel {
    pub seconds: f64,
    pub text: String,
    pub wheel: u8,
}

impl KeyLabel {
    /// The value the shader draws: up to four glyphs of five bits (0-9 the
    /// digits, then [`KEY_GLYPHS`]), their count at bit 20, the wheel
    /// number at bit 24, and the top bit set; 0 for nothing drawable.
    fn code(&self) -> u32 {
        let glyphs: Vec<u32> = self
            .text
            .chars()
            .filter_map(|c| match c {
                '0'..='9' => Some(c as u32 - '0' as u32),
                _ => KEY_GLYPHS
                    .iter()
                    .position(|&g| g == c)
                    .map(|i| 10 + i as u32),
            })
            .take(4)
            .collect();
        if glyphs.is_empty() {
            return 0;
        }
        let mut code = 1 << 31 | (glyphs.len() as u32) << 20 | (self.wheel.min(12) as u32) << 24;
        for (i, g) in glyphs.iter().enumerate() {
            code |= g << (5 * i);
        }
        code
    }
}

/// Which phrase each key label joins (an index into `phrases`), if any.
pub fn key_phrases(phrases: &[(f64, PhraseKind)], keys: &[KeyLabel]) -> Vec<Option<usize>> {
    keys.iter()
        .map(|k| {
            phrases
                .iter()
                .take(MAX_PHRASES)
                .position(|(s, _)| (s - k.seconds).abs() <= KEY_MERGE_SECONDS)
        })
        .collect()
}

/// Tempo labels the shader draws at once: those in and around the view.
pub const MAX_TEMPOS: usize = 16;

/// How near a phrase start, in beats, a tempo label joins its flag.
pub const TEMPO_MERGE_BEATS: f64 = 2.0;

/// A tempo label: where it is and the BPM it shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TempoLabel {
    pub seconds: f64,
    pub bpm: f64,
    /// Shown to a tenth of a BPM (while the grid is edited); else whole.
    pub tenths: bool,
}

impl TempoLabel {
    /// The value the shader draws: tenths of a BPM, with the top bit set
    /// to show the tenth.
    fn code(self) -> u32 {
        let tenths = (self.bpm.clamp(0.0, 999.9) * 10.0).round() as u32;
        if self.tenths {
            tenths | 1 << 31
        } else {
            // Whole BPM, rounded as the whole number would be.
            self.bpm.clamp(0.0, 999.0).round() as u32 * 10
        }
    }
}

/// Which phrase each tempo label joins (an index into `phrases`), if any:
/// the nearest start within [`TEMPO_MERGE_BEATS`] of it.
pub fn tempo_phrases(phrases: &[(f64, PhraseKind)], tempos: &[TempoLabel]) -> Vec<Option<usize>> {
    tempos
        .iter()
        .map(|t| {
            let reach = TEMPO_MERGE_BEATS * 60.0 / t.bpm.max(1.0) + 1e-3;
            phrases
                .iter()
                .take(MAX_PHRASES)
                .enumerate()
                .map(|(i, (s, _))| (i, (s - t.seconds).abs()))
                .filter(|&(_, d)| d <= reach)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(i, _)| i)
        })
        .collect()
}

/// Phrases the shader draws at once: far more than a track has, as a phrase
/// is at least 4 bars long and neighbours of one kind are merged.
pub const MAX_PHRASES: usize = 32;

/// A phrase's kind, which sets its colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhraseKind {
    Intro,
    Build,
    Drop,
    Breakdown,
    Outro,
    Chorus,
    Verse,
}

impl PhraseKind {
    /// Every kind, in order.
    pub const ALL: [PhraseKind; 7] = [
        PhraseKind::Intro,
        PhraseKind::Build,
        PhraseKind::Drop,
        PhraseKind::Breakdown,
        PhraseKind::Outro,
        PhraseKind::Chorus,
        PhraseKind::Verse,
    ];

    /// The name on its flag on the scrolling waveform.
    pub fn name(self) -> &'static str {
        match self {
            PhraseKind::Intro => "INTRO",
            PhraseKind::Build => "BUILD",
            PhraseKind::Drop => "DROP",
            PhraseKind::Breakdown => "BREAK",
            PhraseKind::Outro => "OUTRO",
            PhraseKind::Chorus => "CHORUS",
            PhraseKind::Verse => "VERSE",
        }
    }
}

/// Tempo sections the shader draws at once. A section is at least four
/// beats long, so the widest zoom (about 75 s) can hold dozens of them on a
/// drifting grid: with too few, the grid past the last one was drawn at its
/// tempo and slid each time the play position crossed into a new section.
pub const GRID_SECTIONS: usize = 64;

/// Where a stretch of steady beats starts, its tempo, and the number of its
/// first beat (beat 0 is a bar line, then every fourth).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridSection {
    pub seconds: f64,
    pub bpm: f64,
    pub beat: f64,
}

/// A grid at one tempo, with a bar starting at `first_beat`; none for a
/// tempo of 0.
pub fn steady_grid(bpm: f64, first_beat: f64) -> [Option<GridSection>; GRID_SECTIONS] {
    let mut g = [None; GRID_SECTIONS];
    if bpm > 0.0 {
        g[0] = Some(GridSection {
            seconds: first_beat,
            bpm,
            beat: 0.0,
        });
    }
    g
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Params {
    size: [f32; 2],
    play_bin: f32,
    bins_per_pixel: f32,
    num_bins: u32,
    mode: u32,
    grid_count: u32,
    /// 1 while a loop is being marked out: loop_start_bin..loop_end_bin is
    /// drawn grey up to the play position.
    loop_marking: u32,
    cue_bin: f32,
    loop_start_bin: f32,
    loop_end_bin: f32,
    gain: f32,
    num_levels: u32,
    style: u32,
    scale: f32,
    /// How far the text atlas's distance field reaches, in atlas pixels.
    spread: f32,
    low_color: [f32; 4],
    mid_color: [f32; 4],
    high_color: [f32; 4],
    background: [f32; 4],
    hotcues: [[f32; 4]; 4],
    grid_start: [[f32; 4]; GRID_SECTIONS / 4],
    grid_beat: [[f32; 4]; GRID_SECTIONS / 4],
    grid_index: [[f32; 4]; GRID_SECTIONS / 4],
    grid_bar: [[f32; 4]; GRID_SECTIONS / 4],
    /// The text atlas: cell width and height, the digits' advance and
    /// height, in atlas pixels.
    digit: [f32; 4],
    level_offset: [[u32; 4]; 4],
    level_len: [[u32; 4]; 4],
    /// Where each phrase starts, in slices, and its kind (as in
    /// [`PhraseKind`]); `phrase_count` of them.
    phrase_start: [[f32; 4]; MAX_PHRASES / 4],
    phrase_kind: [[u32; 4]; MAX_PHRASES / 4],
    phrase_count: u32,
    /// Slices per minute, for the overview's minute dots; 0 for none.
    minute_bins: f32,
    /// The silent playhead while slipping, in slices; < 0 for none.
    slip_bin: f32,
    /// Where the next mix starts and ends, in slices; drawn by the Mono
    /// style only, and only when the end is past the start.
    mix_start_bin: f32,
    mix_end_bin: f32,
    /// 1 for a live deck: the beat grid and bar numbers run on past the
    /// last slice, which is the play line.
    live: u32,
    /// How opaque the waveform is: 1, or less under lanes of marks.
    trace_alpha: f32,
    /// Rows the lanes split the height into (0 for none), and the marks
    /// drawn on them.
    lane_count: u32,
    mark_count: u32,
    /// The text atlas's width and height, in atlas pixels.
    atlas: [f32; 2],
    /// 1: drawn from the bottom edge up.
    half: u32,
    /// 1: the grid is being edited: beats and bar lines drawn louder, over
    /// the waveform too (scrolling only).
    grid_edit: u32,
    /// Scrolling: where the play line is, as a fraction of the width.
    needle: f32,
    /// 1: the detail texture holds this frame's columns of real audio.
    detail: f32,
    /// 1 / the track's loudest sample, as the summary is scaled.
    detail_scale: f32,
    /// Bit `n` set: lane `n` (from the bottom) is tinted.
    lane_tint: [u32; 4],
    mark_color: [f32; 4],
    lit_color: [f32; 4],
    /// Each phrase name's width in the text atlas, in [`PhraseKind`] order.
    word_width: [[f32; 4]; 2],
    /// Each mark's start and end, in slices, its row, and its kind (as in
    /// [`MarkKind`]).
    marks: [[f32; 4]; MAX_MARKS],
    /// The vocal levels: first texel, count, finest slices per level, and
    /// 1 to tint the sung parts.
    vocal: [f32; 4],
    /// The stem levels: first texel, count, finest slices per level, and
    /// how many stems (0: not drawn).
    stems: [f32; 4],
    stem_colors: [[f32; 4]; MAX_STEMS],
    /// The tempo a phrase's flag shows after its name (see
    /// [`TempoLabel::code`]), 0 for none.
    phrase_tempo: [[u32; 4]; MAX_PHRASES / 4],
    /// Each tempo label drawn on its own: where it is, in slices, and its
    /// value; `tempo_count[0]` of them.
    tempo_at: [[f32; 4]; MAX_TEMPOS / 4],
    tempo_value: [[u32; 4]; MAX_TEMPOS / 4],
    tempo_count: [u32; 4],
    /// Each stem's lane (0 drums, 1 music, 2 vocals) and its layer from
    /// the line out (see [`StemRole`]).
    stem_place: [[f32; 4]; MAX_STEMS],
    /// How the stems are laid out: 0 stacked, 1 in lanes.
    stem_layout: [f32; 4],
    /// A live instrument deck's look: x the [`LiveLook`] (0 a track's
    /// colours, 1 lilac, 2 layers in `look_color`), y the scope's
    /// points (0 for none), z 1 for the Notes view, w the Notes view's
    /// bottom note (fractional while the window slides).
    look: [f32; 4],
    look_color: [f32; 4],
    /// The scope right of the play line: [`SCOPE_POINTS`] samples, oldest
    /// first, from -1 to 1.
    scope: [[f32; 4]; SCOPE_POINTS / 4],
    /// x: the scope's backdrop (see [`ScopeBackdrop`]); y: 1 to scroll in
    /// whole pixels (see [`SNAP_PIXELS_PER_SECOND`]).
    look_extra: [f32; 4],
    /// The key a phrase's flag shows after its name (see [`KeyLabel::code`]),
    /// 0 for none.
    phrase_key: [[u32; 4]; MAX_PHRASES / 4],
    /// Each key label drawn on its own: where it is, in slices, and its
    /// value; `key_count[0]` of them.
    key_at: [[f32; 4]; MAX_KEYS / 4],
    key_value: [[u32; 4]; MAX_KEYS / 4],
    key_count: [u32; 4],
    /// Each glyph's advance in the text atlas, in atlas pixels: the digits,
    /// then [`KEY_GLYPHS`].
    glyph_advance: [[f32; 4]; 6],
    quality: [f32; 4],
    /// Each memory cue: x where it is, y where a saved loop ends (< x for
    /// none), z its colour (0xRRGGBB, exact in an f32); `memory_count[0]`
    /// of them.
    memory: [[f32; 4]; MAX_MEMORY],
    memory_count: [u32; 4],
    /// xyz: the deck's low, mid and high EQ gains; w: 1 to follow them
    /// (see [`WaveformView::set_eq`]).
    eq: [f32; 4],
}

/// The colours [`MarkKind::Level`]'s `color` 1 to 8 picks, as sRGB hex.
/// The shader keeps the same list.
pub const LEVEL_COLORS: [u32; 8] = [
    0xFF6B6B, 0xFFB347, 0xFFE066, 0x7BE495, 0x4FD1C5, 0x63B3ED, 0xB69CFF, 0xF78FB3,
];

/// Marks the shader draws at once (see [`Lanes`]).
pub const MAX_MARKS: usize = 256;

/// Points the scope right of a live instrument deck's play line is drawn
/// through (see [`WaveformView::set_scope`]).
pub const SCOPE_POINTS: usize = 256;

/// How a live instrument deck's waveform is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum LiveLook {
    /// In the deck's waveform style, as a track is.
    #[default]
    Track,
    /// Lilac: a violet body, lilac mids and a near-white core.
    Lilac,
    /// The same three layers in this colour (RGBA): the body darker, the
    /// mids in it, the core a pale tint of it.
    Colored([f32; 4]),
}

/// What lies behind the scope right of a live instrument deck's play line,
/// in the look's colour.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum ScopeBackdrop {
    /// Nothing: the scope is an open line.
    #[default]
    None,
    /// Brighter at the top, fading down.
    Fade,
}

/// What a mark on a live deck's lanes is, which sets how it is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MarkKind {
    /// Played and let go: filled.
    Played,
    /// Still sounding: lit, and runs to the play line.
    Held,
    /// Still to come (a Groove Box's next hits): outlined.
    Coming,
    /// Part of a fill, played: in the lit colour.
    Fill,
    /// Part of a fill still to come: outlined in the lit colour.
    FillComing,
    /// A knob's value over the mark's span, from 0 at the row's foot to 1
    /// at its top, going from `from` to `to`: a line. `color` 0 draws it in the marks' colour; 1 to 8 in one of
    /// eight colours each (see [`LEVEL_COLORS`]), for several knobs on one
    /// lane.
    Level { from: f32, to: f32, color: u8 },
}

impl MarkKind {
    /// How the shader reads it: 0 to 4 for the shapes, 8 and up for a
    /// level: its colour, then its two values in steps of 1/1023, packed
    /// into one number (exact in an `f32`).
    fn code(self) -> f32 {
        let step = |v: f32| (v.clamp(0.0, 1.0) * 1023.0).round();
        match self {
            MarkKind::Played => 0.0,
            MarkKind::Held => 1.0,
            MarkKind::Coming => 2.0,
            MarkKind::Fill => 3.0,
            MarkKind::FillComing => 4.0,
            MarkKind::Level { from, to, color } => {
                8.0 + f32::from(color.min(8)) * 1_048_576.0 + step(from) * 1024.0 + step(to)
            }
        }
    }
}

/// One mark on a lane: a note or a hit, in seconds as the frame counts them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    pub start: f64,
    pub end: f64,
    /// From the bottom, 0 first.
    pub lane: u32,
    pub kind: MarkKind,
}

/// Rows of marks over a live deck's waveform: a note roll or drum lanes.
#[derive(Clone, Debug, PartialEq)]
pub struct Lanes {
    /// Rows the height is split into, from the bottom.
    pub count: u32,
    /// Bit `n` set: row `n` is tinted (a note of the scale).
    pub tinted: u128,
    /// Earliest first; at most [`MAX_MARKS`] are drawn.
    pub marks: Vec<Mark>,
    /// The waveform's opacity under the marks, from 0 to 1.
    pub trace: f32,
    /// The marks' colour, and the colour of held notes and fills, as RGBA.
    pub color: [f32; 4],
    pub lit: [f32; 4],
    /// The Notes view: each mark's `lane` is its MIDI note, drawn as a
    /// capsule tinted by its octave over a band per octave, on
    /// `count` rows from this note up (fractional while the window slides
    /// an octave). Notes outside the rows sit faded on the row nearer them.
    pub notes: Option<f32>,
}

/// Levels the shader can address; the coarsest is 2^15 slices per texel pair,
/// far more than any overview needs.
const MAX_LEVELS: usize = 16;

/// Band colours; by default dark to light: bass deep red, mids amber,
/// highs ice blue, so brightness follows the sound (darker = heavier).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub low: [f32; 4],
    pub mid: [f32; 4],
    pub high: [f32; 4],
    pub background: [f32; 4],
}

impl Default for Palette {
    fn default() -> Self {
        Self {
            // Dark to light: deep red, amber, ice blue (RGB's first palette).
            low: RGB_PALETTES[0][0],
            mid: RGB_PALETTES[0][1],
            high: RGB_PALETTES[0][2],
            background: [0.05, 0.05, 0.055, 1.0],
        }
    }
}

/// An sRGB colour as `0xRRGGBB`, for a [`Palette`].
const fn rgb(hex: u32) -> [f32; 4] {
    [
        ((hex >> 16) & 0xFF) as f32 / 255.0,
        ((hex >> 8) & 0xFF) as f32 / 255.0,
        (hex & 0xFF) as f32 / 255.0,
        1.0,
    ]
}

/// The palettes the stacked bands ([`Style::Bands`]) come in, as low, mid
/// and high: blue, orange and white as on rekordbox; and lilac (openDJ's
/// accent), cyan and white.
pub const BAND_PALETTES: [[[f32; 4]; 3]; 2] = [
    [rgb(0x0050E0), rgb(0xF8A000), rgb(0xF0E8D0)],
    [rgb(0xB69CFF), rgb(0x22C7E0), rgb(0xF4FBFF)],
];

/// The palettes RGB ([`Style::Rgb`]) comes in, as low, mid and high: deep
/// red, amber and ice blue (the default, dark to light); and red, green and
/// blue, the classic additive look.
pub const RGB_PALETTES: [[[f32; 4]; 3]; 2] = [
    [rgb(0xC8372D), rgb(0xF0A830), rgb(0xB4E4FF)],
    [rgb(0xE8322A), rgb(0x3CD25A), rgb(0x3C82FF)],
];

impl Palette {
    /// The default background with one of [`RGB_PALETTES`] (the first if
    /// out of range).
    pub fn rgb(index: usize) -> Self {
        let [low, mid, high] = RGB_PALETTES[if index < RGB_PALETTES.len() { index } else { 0 }];
        Self {
            low,
            mid,
            high,
            ..Self::default()
        }
    }

    /// The default background with one of [`BAND_PALETTES`] (the first if
    /// out of range).
    pub fn bands(index: usize) -> Self {
        let [low, mid, high] = BAND_PALETTES[if index < BAND_PALETTES.len() {
            index
        } else {
            0
        }];
        Self {
            low,
            mid,
            high,
            ..Self::default()
        }
    }
}

/// Shader and pipeline, shared by all views on one device.
pub struct WaveformRenderer {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    /// The scrolling views' column pass (`fs_columns`), and the layout of
    /// the column textures the picture reads. None where the GPU can't draw
    /// into half-float textures: there each pixel works its columns out.
    columns: Option<wgpu::RenderPipeline>,
    column_layout: wgpu::BindGroupLayout,
    max_rows: u32,
    digits: DigitAtlas,
}

impl WaveformRenderer {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("waveform"),
            source: wgpu::ShaderSource::Wgsl(include_str!("waveform.wgsl").into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("waveform"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let column_entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let column_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("waveform columns"),
            entries: &[column_entry(0), column_entry(1), column_entry(2)],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("waveform"),
            bind_group_layouts: &[Some(&layout), Some(&column_layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("waveform"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: TEXTURE_FORMAT,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let columns = draws_half_floats(device).then(|| {
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("waveform columns"),
                bind_group_layouts: &[Some(&layout)],
                immediate_size: 0,
            });
            let target = |format| {
                Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })
            };
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("waveform columns"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_columns"),
                    targets: &[
                        target(COLUMN_LEVELS),
                        target(COLUMN_LEVELS),
                        target(COLUMN_INK),
                    ],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        });
        Self {
            pipeline,
            layout,
            columns,
            column_layout,
            max_rows: device.limits().max_texture_dimension_2d,
            digits: DigitAtlas::new(device, queue),
        }
    }
}

/// A track's waveform summary on the GPU, shared by every view showing it.
pub struct GpuTrack {
    id: usize,
    texture: wgpu::Texture,
    /// Slices per second in the finest level uploaded.
    bins_per_second: f64,
    level_offset: [[u32; 4]; 4],
    level_len: [[u32; 4]; 4],
    num_levels: u32,
    /// Where the vocal levels start (in texels, four to a texel), how many
    /// there are, and finest-level slices per level; none if `count` is 0.
    vocal: [f32; 3],
    /// Where the stem levels start (two texels a level), how many levels
    /// there are, finest-level slices per level, and how many stems.
    stems: [f32; 4],
    stem_colors: [[f32; 4]; MAX_STEMS],
    stem_place: [[f32; 4]; MAX_STEMS],
}

/// What a [`GpuTrack`] can carry beside its waveform.
#[derive(Clone, Copy, Debug, Default)]
pub struct Extras<'a> {
    /// Vocal levels, 0 to 255, `vocal_rate` a second, that
    /// [`WaveformView::set_show_vocals`] marks the sung parts with.
    pub vocals: &'a [u8],
    pub vocal_rate: f64,
    /// Each stem's peak along the track, `stem_rate` a second, as the
    /// square root of its level relative to the loudest, scaled to 0..255
    /// (as waveform slices are), for [`Style::Stems`].
    pub stems: &'a [[u8; MAX_STEMS]],
    pub stem_rate: f64,
    /// Each stem's colour as `0xRRGGBB`; as many as there are stems.
    pub stem_colors: &'a [u32],
    /// What each stem is, which places it (see [`StemRole`]); a stem
    /// without one is [`StemRole::Music`].
    pub stem_roles: &'a [StemRole],
}

impl GpuTrack {
    /// Uploads `levels` (finest first, 8 bytes per slice: band peaks then band
    /// RMS). If the finest levels don't fit the device's texture limits, which
    /// only happens for tracks of an hour or more on small GPUs, they are
    /// skipped and the next level becomes the finest.
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        renderer: &WaveformRenderer,
        id: usize,
        levels: &[Vec<[u8; 8]>],
        bins_per_second: f64,
    ) -> Self {
        Self::with_extras(
            device,
            queue,
            renderer,
            id,
            levels,
            bins_per_second,
            Extras::default(),
        )
    }

    /// Uploads `levels` as [`GpuTrack::new`] does, with the track's vocal
    /// and stem levels (see [`Extras`]).
    pub fn with_extras(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        renderer: &WaveformRenderer,
        id: usize,
        levels: &[Vec<[u8; 8]>],
        bins_per_second: f64,
        extras: Extras,
    ) -> Self {
        let vocals = if extras.vocal_rate > 0.0 {
            extras.vocals
        } else {
            &[]
        };
        let stem_count = extras.stem_colors.len().min(MAX_STEMS);
        let stems = if extras.stem_rate > 0.0 && stem_count > 0 {
            extras.stems
        } else {
            &[]
        };
        let capacity = (BIN_ROW as usize * renderer.max_rows as usize)
            .saturating_sub(vocals.len().div_ceil(4) + 2 * stems.len());
        let texels = |from: usize| -> usize {
            levels[from..]
                .iter()
                .take(MAX_LEVELS)
                .map(|l| 2 * l.len())
                .sum()
        };
        let base = (0..levels.len())
            .find(|&b| texels(b) <= capacity)
            .unwrap_or(levels.len());
        let used = &levels[base..levels.len().min(base + MAX_LEVELS)];
        let (data, level_offset, level_len, [vocal_offset, stem_offset]) =
            pack(used, vocals, stems);
        let rows = data.len() / BIN_ROW as usize;
        let texture = bins_texture(device, rows as u32);
        write_bins(queue, &texture, &data);
        let bins_per_second = bins_per_second / 2f64.powi(base as i32);
        Self {
            id,
            texture,
            bins_per_second,
            level_offset,
            level_len,
            num_levels: used.len() as u32,
            vocal: [
                vocal_offset as f32,
                vocals.len() as f32,
                if vocals.is_empty() {
                    0.0
                } else {
                    (bins_per_second / extras.vocal_rate) as f32
                },
            ],
            stems: if stems.is_empty() {
                [0.0; 4]
            } else {
                [
                    stem_offset as f32,
                    stems.len() as f32,
                    (bins_per_second / extras.stem_rate) as f32,
                    stem_count as f32,
                ]
            },
            stem_colors: std::array::from_fn(|k| {
                extras.stem_colors.get(k).map_or([0.0; 4], |&c| rgb(c))
            }),
            stem_place: stem_places(
                &(0..stem_count)
                    .map(|k| extras.stem_roles.get(k).copied().unwrap_or(StemRole::Music))
                    .collect::<Vec<_>>(),
            ),
        }
    }

    /// Writes `levels` over the slices uploaded, in place, when they have
    /// the same lengths (a live deck's waveform, a fixed window that moves
    /// on every frame). Returns false, writing nothing, when they don't; a
    /// new [`GpuTrack`] is needed then.
    pub fn rewrite(&self, queue: &wgpu::Queue, levels: &[Vec<[u8; 8]>]) -> bool {
        let used = &levels[..levels.len().min(MAX_LEVELS)];
        let (data, level_offset, level_len, _) = pack(used, &[], &[]);
        let rows = (data.len() / BIN_ROW as usize) as u32;
        if used.len() as u32 != self.num_levels
            || self.vocal[1] > 0.0
            || self.stems[1] > 0.0
            || level_len != self.level_len
            || level_offset != self.level_offset
            || rows != self.texture.height()
        {
            return false;
        }
        write_bins(queue, &self.texture, &data);
        true
    }

    /// The id passed to [`GpuTrack::new`], to tell whether a track is already uploaded.
    pub fn id(&self) -> usize {
        self.id
    }

    fn num_bins(&self) -> u32 {
        if self.num_levels == 0 {
            0
        } else {
            self.level_len[0][0]
        }
    }
}

/// Lays levels out as the shader reads them: two texels per slice, each
/// level after the one before, then the vocal and stem levels (their first
/// texels returned last), padded to whole rows of [`BIN_ROW`].
#[allow(clippy::type_complexity)]
fn pack(
    used: &[Vec<[u8; 8]>],
    vocals: &[u8],
    stems: &[[u8; MAX_STEMS]],
) -> (Vec<[u8; 4]>, [[u32; 4]; 4], [[u32; 4]; 4], [u32; 2]) {
    let mut level_offset = [[0u32; 4]; 4];
    let mut level_len = [[0u32; 4]; 4];
    let mut data: Vec<[u8; 4]> = Vec::with_capacity(used.iter().map(|l| 2 * l.len()).sum());
    for (i, level) in used.iter().enumerate() {
        level_offset[i / 4][i % 4] = data.len() as u32;
        level_len[i / 4][i % 4] = level.len() as u32;
        for b in level {
            data.push([b[0], b[1], b[2], b[3]]);
            data.push([b[4], b[5], b[6], b[7]]);
        }
    }
    // Then the vocal levels, four to a texel.
    let vocal_offset = data.len() as u32;
    data.extend(
        vocals
            .chunks(4)
            .map(|c| std::array::from_fn(|k| c.get(k).copied().unwrap_or(0))),
    );
    // Then the stem levels, two texels each.
    let stem_offset = data.len() as u32;
    for s in stems {
        data.push([s[0], s[1], s[2], s[3]]);
        data.push([s[4], 0, 0, 0]);
    }
    // Pad to whole rows so the upload is one rectangle.
    let rows = data.len().div_ceil(BIN_ROW as usize).max(1);
    data.resize(rows * BIN_ROW as usize, [0; 4]);
    (data, level_offset, level_len, [vocal_offset, stem_offset])
}

/// Uploads packed slices (see [`pack`]) into a bins texture of their size.
fn write_bins(queue: &wgpu::Queue, texture: &wgpu::Texture, data: &[[u8; 4]]) {
    let rows = (data.len() / BIN_ROW as usize) as u32;
    queue.write_texture(
        texture.as_image_copy(),
        bytemuck::cast_slice(data),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(BIN_ROW * 4),
            rows_per_image: Some(rows),
        },
        wgpu::Extent3d {
            width: BIN_ROW,
            height: rows,
            depth_or_array_layers: 1,
        },
    );
}

/// One on-screen waveform: a texture the UI shows, drawn from a [`GpuTrack`].
pub struct WaveformView {
    mode: Mode,
    style: Style,
    /// How [`Style::Stems`] lays the stems out.
    stem_layout: StemLayout,
    palette: Palette,
    /// Drawn from the bottom up (see [`WaveformView::set_half`]).
    half: bool,
    /// Where the play line is (see [`WaveformView::set_needle`]).
    needle: f32,
    /// Marks the sung parts (see [`WaveformView::set_show_vocals`]).
    show_vocals: bool,
    /// The next mix, as fractions of the track (Mono style).
    mix: Option<(f32, f32)>,
    texture: wgpu::Texture,
    size: (u32, u32),
    params: wgpu::Buffer,
    track: Option<(Arc<GpuTrack>, wgpu::BindGroup)>,
    empty: wgpu::Texture,
    /// Draws a live deck (see [`WaveformView::set_live`]).
    live: bool,
    /// Draws the grid louder (see [`WaveformView::set_grid_edit`]).
    grid_edit: bool,
    /// Lanes of marks over the waveform (see [`WaveformView::set_lanes`]).
    lanes: Option<Lanes>,
    /// A live instrument deck's look and scope (see
    /// [`WaveformView::set_live_look`] and [`WaveformView::set_scope`]).
    live_look: LiveLook,
    scope: Option<[f32; SCOPE_POINTS]>,
    backdrop: ScopeBackdrop,
    /// The real wave's columns (scrolling views), and the texture they go
    /// to: [`DETAIL_ROW`] columns a row, a row for 1×1 on overviews.
    detail: detail::Columns,
    detail_texture: wgpu::Texture,
    detail_upload: Vec<[f32; 2]>,
    /// Each column's summary and colour, written by the column pass and
    /// read by the picture (scrolling views; 1×1 on overviews); made on
    /// the first frame.
    columns: Option<ColumnTextures>,
    quality: Quality,
    /// The deck's EQ gains the waveform follows (see [`WaveformView::set_eq`]).
    eq: Option<[f32; 3]>,
}

/// A view's column textures (see `columns` in the shader).
struct ColumnTextures {
    targets: [wgpu::TextureView; 3],
    bind: wgpu::BindGroup,
}

impl ColumnTextures {
    fn new(device: &wgpu::Device, renderer: &WaveformRenderer, mode: Mode) -> Self {
        let (w, h) = match mode {
            Mode::Scrolling => (COLUMN_ROW, COLUMN_ROWS),
            Mode::Overview => (1, 1),
        };
        let targets = [COLUMN_LEVELS, COLUMN_LEVELS, COLUMN_INK].map(|format| {
            column_texture(device, w, h, format, renderer.columns.is_some())
                .create_view(&wgpu::TextureViewDescriptor::default())
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("waveform columns"),
            layout: &renderer.column_layout,
            entries: &[0, 1, 2].map(|i| wgpu::BindGroupEntry {
                binding: i as u32,
                resource: wgpu::BindingResource::TextureView(&targets[i]),
            }),
        });
        Self { targets, bind }
    }
}

impl WaveformView {
    pub fn new(device: &wgpu::Device, mode: Mode, width: u32, height: u32) -> Self {
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("waveform params"),
            size: std::mem::size_of::<Params>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let empty = bins_texture(device, 1);
        let detail_texture = match mode {
            Mode::Scrolling => detail_texture(device, DETAIL_ROW, DETAIL_ROWS),
            Mode::Overview => detail_texture(device, 1, 1),
        };
        Self {
            mode,
            style: Style::default(),
            stem_layout: StemLayout::default(),
            palette: Palette::default(),
            half: false,
            needle: 0.5,
            show_vocals: false,
            mix: None,
            texture: create_texture(device, width, height),
            size: (width.max(1), height.max(1)),
            params,
            track: None,
            empty,
            live: false,
            grid_edit: false,
            lanes: None,
            live_look: LiveLook::Track,
            scope: None,
            backdrop: ScopeBackdrop::None,
            detail: detail::Columns::default(),
            detail_texture,
            detail_upload: Vec::new(),
            columns: None,
            quality: Quality::High,
            eq: None,
        }
    }

    /// The track's audio, for drawing the real wave when a scrolling view
    /// is zoomed right in (a screen pixel a millisecond or less); none for
    /// the summary alone. Set it with the track: the audio must be the one
    /// the view's [`GpuTrack`] was made from.
    pub fn set_samples(&mut self, samples: Option<Arc<dyn Samples>>) {
        self.detail.set_samples(samples);
    }

    /// How much to draw: [`Quality::Low`] for slow graphics.
    pub fn set_quality(&mut self, quality: Quality) {
        self.quality = quality;
    }

    pub fn set_style(&mut self, style: Style) {
        self.style = style;
    }

    /// How [`Style::Stems`] lays the stems out; overviews always stack them.
    pub fn set_stem_layout(&mut self, layout: StemLayout) {
        self.stem_layout = layout;
    }

    /// The band colours, keeping the background.
    pub fn set_palette(&mut self, palette: Palette) {
        self.palette = Palette {
            background: self.palette.background,
            ..palette
        };
    }

    /// Draws the waveform from the bottom edge up instead of mirrored about
    /// the middle, as rekordbox does. A scrolling view showing lanes of
    /// marks stays whole.
    pub fn set_half(&mut self, half: bool) {
        self.half = half;
    }

    /// Where a scrolling view's play line is, as a fraction of its width
    /// from the left: 0.5 in the middle (the default), 0.25 a quarter in so
    /// more of what is coming shows.
    pub fn set_needle(&mut self, at: f32) {
        self.needle = at.clamp(0.1, 0.9);
    }

    /// Marks where someone sings with a cyan bar along the bottom of a
    /// scrolling view, from the vocal levels its [`GpuTrack::with_extras`]
    /// has. Not on overviews, nor in the Mono style.
    pub fn set_show_vocals(&mut self, show: bool) {
        self.show_vocals = show;
    }

    /// The stretch where the next mix happens, as fractions of the track
    /// from 0 to 1; the Mono style draws it in a dim accent.
    pub fn set_mix(&mut self, mix: Option<(f32, f32)>) {
        self.mix = mix;
    }

    /// Whether the view shows a live deck, whose waveform ends at the play
    /// line: its beat grid and bar numbers then run on past the end.
    /// Draws the beat grid louder, for editing it (scrolling only).
    pub fn set_grid_edit(&mut self, on: bool) {
        self.grid_edit = on;
    }

    pub fn set_live(&mut self, live: bool) {
        self.live = live;
    }

    /// Lanes of marks drawn over the waveform (a live deck's notes or drum
    /// hits), or none.
    pub fn set_lanes(&mut self, lanes: Option<Lanes>) {
        self.lanes = lanes;
    }

    /// The deck's EQ for a scrolling view to follow, or none to draw the
    /// track as analysed: the low, mid and high gains (0 for a killed band,
    /// 1 flat, up to 4). Each band is drawn at its gain and the shape
    /// shrinks or grows with the level that is left, over a faint grey
    /// outline of the shape as analysed. Overviews and live decks stay as
    /// they are.
    pub fn set_eq(&mut self, gains: Option<[f32; 3]>) {
        self.eq = gains.map(|g| g.map(|v| v.clamp(0.0, 4.0)));
    }

    /// How a live instrument deck's waveform is drawn (scrolling only).
    pub fn set_live_look(&mut self, look: LiveLook) {
        self.live_look = look;
    }

    /// The scope drawn right of a live deck's play line, where nothing has
    /// played yet: [`SCOPE_POINTS`] samples from -1 to 1, oldest first,
    /// tapering to the centre line at both ends, on the same loudness
    /// curve as the waveform. None for none. Scrolling only.
    pub fn set_scope(&mut self, scope: Option<[f32; SCOPE_POINTS]>) {
        self.scope = scope;
    }

    /// What lies behind the scope (see [`WaveformView::set_scope`]).
    pub fn set_scope_backdrop(&mut self, backdrop: ScopeBackdrop) {
        self.backdrop = backdrop;
    }

    /// The colour behind the waveform, as RGBA from 0 to 1.
    pub fn set_background(&mut self, background: [f32; 4]) {
        self.palette.background = background;
    }

    /// The texture the UI displays. Cheap to clone (reference counted).
    pub fn texture(&self) -> wgpu::Texture {
        self.texture.clone()
    }

    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// Recreates the texture at a new size. Returns true if it changed, in which
    /// case the UI must be handed the new [`texture`](Self::texture).
    pub fn resize(&mut self, device: &wgpu::Device, width: u32, height: u32) -> bool {
        let (w, h) = (width.clamp(1, 8192), height.clamp(1, 8192));
        if (w, h) == self.size {
            return false;
        }
        self.texture = create_texture(device, w, h);
        self.size = (w, h);
        true
    }

    /// Shows `track`, or nothing.
    pub fn set_track(
        &mut self,
        device: &wgpu::Device,
        renderer: &WaveformRenderer,
        track: Option<&Arc<GpuTrack>>,
    ) {
        match track {
            None => self.track = None,
            Some(t) => {
                if matches!(&self.track, Some((cur, _)) if Arc::ptr_eq(cur, t)) {
                    return;
                }
                let bind = bind_group(
                    device,
                    renderer,
                    &self.params,
                    &t.texture,
                    &self.detail_texture,
                );
                self.track = Some((t.clone(), bind));
            }
        }
    }

    /// Draws one frame into the texture. `scale` is physical pixels per
    /// logical pixel, so lines and markers keep their size on HiDPI screens.
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        renderer: &WaveformRenderer,
        frame: Option<&Frame>,
        scale: f32,
    ) {
        let (w, h) = self.size;
        let track = self.track.as_ref().map(|(t, _)| t.as_ref());
        let num_bins = track.map_or(0, GpuTrack::num_bins);
        let bins_per_second = track.map_or(1.0, |t| t.bins_per_second);
        let to_bin = |s: f64| (s * bins_per_second) as f32;
        let mut params = Params {
            size: [w as f32, h as f32],
            play_bin: 0.0,
            bins_per_pixel: 1.0,
            num_bins,
            mode: if self.mode == Mode::Scrolling { 0 } else { 1 },
            grid_count: 0,
            loop_marking: 0,
            cue_bin: -1.0,
            loop_start_bin: 0.0,
            loop_end_bin: -1.0,
            gain: 1.0,
            num_levels: track.map_or(0, |t| t.num_levels),
            style: match self.style {
                Style::Rgb => 0,
                Style::Bands => 1,
                Style::Mono => 2,
                Style::Blue => 3,
                Style::Stems => 4,
                Style::Tone => 5,
            },
            scale,
            spread: DIGIT_SPREAD,
            low_color: self.palette.low,
            mid_color: self.palette.mid,
            high_color: self.palette.high,
            background: self.palette.background,
            hotcues: [[-1.0; 4]; 4],
            grid_start: [[0.0; 4]; GRID_SECTIONS / 4],
            grid_beat: [[0.0; 4]; GRID_SECTIONS / 4],
            grid_index: [[0.0; 4]; GRID_SECTIONS / 4],
            grid_bar: [[0.0; 4]; GRID_SECTIONS / 4],
            digit: renderer.digits.metrics,
            level_offset: track.map_or([[0; 4]; 4], |t| t.level_offset),
            level_len: track.map_or([[0; 4]; 4], |t| t.level_len),
            phrase_start: [[0.0; 4]; MAX_PHRASES / 4],
            phrase_kind: [[0; 4]; MAX_PHRASES / 4],
            phrase_count: 0,
            minute_bins: 0.0,
            slip_bin: -1.0,
            mix_start_bin: 0.0,
            mix_end_bin: -1.0,
            live: self.live as u32,
            trace_alpha: 1.0,
            lane_count: 0,
            mark_count: 0,
            atlas: renderer.digits.size,
            half: (self.half && (self.mode == Mode::Overview || self.lanes.is_none())) as u32,
            grid_edit: (self.grid_edit && self.mode == Mode::Scrolling) as u32,
            needle: if self.mode == Mode::Scrolling {
                self.needle
            } else {
                0.5
            },
            detail: 0.0,
            detail_scale: 1.0,
            lane_tint: [0; 4],
            mark_color: [0.0; 4],
            lit_color: [0.0; 4],
            word_width: renderer.digits.words,
            marks: [[0.0; 4]; MAX_MARKS],
            vocal: [0.0; 4],
            stems: [0.0; 4],
            stem_colors: [[0.0; 4]; MAX_STEMS],
            phrase_tempo: [[0; 4]; MAX_PHRASES / 4],
            tempo_at: [[0.0; 4]; MAX_TEMPOS / 4],
            tempo_value: [[0; 4]; MAX_TEMPOS / 4],
            tempo_count: [0; 4],
            stem_place: [[0.0; 4]; MAX_STEMS],
            stem_layout: [0.0; 4],
            look: [0.0; 4],
            look_color: [0.0; 4],
            scope: [[0.0; 4]; SCOPE_POINTS / 4],
            look_extra: [0.0; 4],
            phrase_key: [[0; 4]; MAX_PHRASES / 4],
            key_at: [[0.0; 4]; MAX_KEYS / 4],
            key_value: [[0; 4]; MAX_KEYS / 4],
            key_count: [0; 4],
            glyph_advance: renderer.digits.glyphs,
            quality: [f32::from(self.quality == Quality::Low), 0.0, 0.0, 0.0],
            memory: [[-1.0; 4]; MAX_MEMORY],
            memory_count: [0; 4],
            eq: match (self.mode, self.eq) {
                (Mode::Scrolling, Some([low, mid, high])) => [low, mid, high, 1.0],
                _ => [1.0, 1.0, 1.0, 0.0],
            },
        };
        if self.mode == Mode::Scrolling && self.live {
            match self.live_look {
                LiveLook::Track => {}
                LiveLook::Lilac => params.look[0] = 1.0,
                LiveLook::Colored(c) => {
                    params.look[0] = 2.0;
                    params.look_color = c;
                }
            }
            params.look_extra[0] = match self.backdrop {
                ScopeBackdrop::None => 0.0,
                ScopeBackdrop::Fade => 1.0,
            };
            if let Some(scope) = &self.scope {
                params.look[1] = SCOPE_POINTS as f32;
                for (i, v) in scope.iter().enumerate() {
                    params.scope[i / 4][i % 4] = v.clamp(-1.0, 1.0);
                }
            }
        }
        if let (Some(t), Style::Stems) = (track, self.style) {
            params.stems = t.stems;
            params.stem_colors = t.stem_colors;
            params.stem_place = t.stem_place;
            let lanes = self.stem_layout == StemLayout::Lanes && self.mode == Mode::Scrolling;
            params.stem_layout[0] = lanes as u32 as f32;
        }
        if let (Some(t), true) = (track, self.show_vocals) {
            if t.vocal[1] > 0.0 && t.vocal[2] > 0.0 {
                params.vocal = [t.vocal[0], t.vocal[1], t.vocal[2], 1.0];
            }
        }
        if let Some(l) = &self.lanes {
            params.trace_alpha = l.trace;
            params.lane_count = l.count.min(128);
            params.lane_tint = std::array::from_fn(|i| (l.tinted >> (32 * i)) as u32);
            params.mark_color = l.color;
            params.lit_color = l.lit;
            if let Some(bottom) = l.notes {
                params.look[2] = 1.0;
                params.look[3] = bottom;
            }
        }
        if let Some((a, b)) = self.mix.filter(|_| self.style == Style::Mono) {
            params.mix_start_bin = a * num_bins as f32;
            params.mix_end_bin = b * num_bins as f32;
        }
        if let (Some(f), true) = (frame, num_bins > 0) {
            let bins_per_pixel = match self.mode {
                Mode::Scrolling => f.visible_seconds * bins_per_second / w as f64,
                Mode::Overview => num_bins as f64 / w as f64,
            };
            params.bins_per_pixel = bins_per_pixel as f32;
            // Whole pixels only where the picture moves a few a frame.
            if bins_per_second / bins_per_pixel >= SNAP_PIXELS_PER_SECOND {
                params.look_extra[1] = 1.0;
            }
            let play_bin = f.play_seconds * bins_per_second;
            // Not rounded to whole pixels: the shader keeps each column on the
            // same slices and moves the picture smoothly between pixels.
            params.play_bin = play_bin as f32;
            for (k, section) in f.grid.iter().map_while(|g| g.as_ref()).enumerate() {
                if section.bpm <= 0.0 {
                    break;
                }
                let (r, c) = (k / 4, k % 4);
                params.grid_start[r][c] = to_bin(section.seconds);
                params.grid_beat[r][c] = to_bin(60.0 / section.bpm);
                // Only the bar position matters, which keeps the float exact.
                params.grid_index[r][c] = section.beat.rem_euclid(4.0) as f32;
                params.grid_bar[r][c] =
                    ((section.beat - f.first_bar_beat) / 4.0).floor() as f32 + 1.0;
                params.grid_count = k as u32 + 1;
            }
            params.cue_bin = f.cue.map(to_bin).unwrap_or(-1.0);
            if let Some((a, b)) = f.loop_range {
                params.loop_start_bin = to_bin(a);
                params.loop_end_bin = to_bin(b);
            } else if let Some(a) = f.loop_marking {
                params.loop_start_bin = to_bin(a);
                params.loop_end_bin = play_bin as f32;
                params.loop_marking = 1;
            }
            params.slip_bin = f.slip.map(to_bin).unwrap_or(-1.0);
            params.gain = f.gain;
            for (i, hc) in f.hotcues.iter().enumerate() {
                params.hotcues[i / 4][i % 4] = hc.map(to_bin).unwrap_or(-1.0);
            }
            for (i, m) in f.memory.iter().take(MAX_MEMORY).enumerate() {
                params.memory[i] = [
                    to_bin(m.seconds),
                    m.end.map(to_bin).unwrap_or(-1.0),
                    (m.color & 0xFF_FFFF) as f32,
                    0.0,
                ];
                params.memory_count[0] = i as u32 + 1;
            }
            for (i, (seconds, kind)) in f.phrases.iter().take(MAX_PHRASES).enumerate() {
                params.phrase_start[i / 4][i % 4] = to_bin(*seconds);
                params.phrase_kind[i / 4][i % 4] = *kind as u32;
                params.phrase_count = i as u32 + 1;
            }
            // The overview marks each label with a tick along its top.
            if self.mode == Mode::Overview {
                for (n, t) in f.tempos.iter().take(MAX_TEMPOS).enumerate() {
                    params.tempo_at[n / 4][n % 4] = to_bin(t.seconds);
                    params.tempo_value[n / 4][n % 4] = t.code();
                    params.tempo_count[0] = n as u32 + 1;
                }
            } else {
                let joins = tempo_phrases(&f.phrases, &f.tempos);
                let mut n = 0;
                for (t, join) in f.tempos.iter().zip(joins) {
                    match join {
                        Some(i) => params.phrase_tempo[i / 4][i % 4] = t.code(),
                        None if n < MAX_TEMPOS => {
                            params.tempo_at[n / 4][n % 4] = to_bin(t.seconds);
                            params.tempo_value[n / 4][n % 4] = t.code();
                            n += 1;
                        }
                        None => {}
                    }
                }
                params.tempo_count[0] = n as u32;
            }
            // Key labels: on the overview a tick along the top; scrolling,
            // on a phrase flag or a tab of their own.
            let joins = if self.mode == Mode::Overview {
                vec![None; f.keys.len()]
            } else {
                key_phrases(&f.phrases, &f.keys)
            };
            let mut n = 0;
            for (key, join) in f.keys.iter().zip(joins) {
                let code = key.code();
                if code == 0 {
                    continue;
                }
                match join {
                    Some(i) => params.phrase_key[i / 4][i % 4] = code,
                    None if n < MAX_KEYS => {
                        params.key_at[n / 4][n % 4] = to_bin(key.seconds);
                        params.key_value[n / 4][n % 4] = code;
                        n += 1;
                    }
                    None => {}
                }
            }
            params.key_count[0] = n as u32;
            if let Some(l) = &self.lanes {
                for (i, m) in l.marks.iter().take(MAX_MARKS).enumerate() {
                    params.marks[i] =
                        [to_bin(m.start), to_bin(m.end), m.lane as f32, m.kind.code()];
                    params.mark_count = i as u32 + 1;
                }
            }
            if f.duration > 60.0 && self.style != Style::Mono {
                params.minute_bins = to_bin(60.0);
            }
            self.detail_columns(queue, &mut params, bins_per_second);
        }
        // Scrolling over a track: the column pass first works out each
        // column on screen, from the one left of the left edge's.
        let column_rows = (renderer.columns.is_some()
            && self.mode == Mode::Scrolling
            && params.num_bins > 0
            && params.bins_per_pixel > 0.0)
            .then(|| {
                let at = params.play_bin / params.bins_per_pixel - params.size[0] * params.needle;
                params.look_extra[2] = 1.0;
                params.look_extra[3] = at.floor() - 2.0;
                (w + 5).min(COLUMN_ROW * COLUMN_ROWS).div_ceil(COLUMN_ROW)
            });
        queue.write_buffer(&self.params, 0, bytemuck::bytes_of(&params));
        let columns = self
            .columns
            .get_or_insert_with(|| ColumnTextures::new(device, renderer, self.mode));

        let fallback;
        let bind = match &self.track {
            Some((_, bind)) => bind,
            None => {
                fallback = bind_group(
                    device,
                    renderer,
                    &self.params,
                    &self.empty,
                    &self.detail_texture,
                );
                &fallback
            }
        };
        let view = self
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("waveform"),
        });
        if let (Some(rows), Some(pipeline)) = (column_rows, &renderer.columns) {
            let target = |view| {
                Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })
            };
            let [peak, rms, ink] = &columns.targets;
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("waveform columns"),
                color_attachments: &[target(peak), target(rms), target(ink)],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, bind, &[]);
            pass.set_scissor_rect(0, 0, COLUMN_ROW, rows);
            pass.draw(0..3, 0..1);
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("waveform"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&renderer.pipeline);
            pass.set_bind_group(0, bind, &[]);
            pass.set_bind_group(1, &columns.bind, &[]);
            pass.draw(0..3, 0..1);
        }
        queue.submit(Some(encoder.finish()));
    }
}

impl WaveformView {
    /// Zoomed right in on a scrolling view with the track's audio: works
    /// out the real wave's columns on screen and hands them to the shader.
    /// Never on a live deck: its trace has no audio of its own, and an
    /// earlier track's would draw as a ghost behind it.
    fn detail_columns(&mut self, queue: &wgpu::Queue, params: &mut Params, bins_per_second: f64) {
        let stems = self.style == Style::Stems && params.stems[3] > 0.5;
        let top = self
            .detail
            .samples()
            .and_then(|s| s.top())
            .filter(|t| *t > 0.0);
        let w = params.bins_per_pixel;
        let Some(top) = top.filter(|_| {
            self.mode == Mode::Scrolling
                && self.quality == Quality::High
                && !self.live
                && self.style != Style::Bands
                && !stems
                && w < DETAIL_FROM_BINS_PER_PIXEL
                && w > 0.0
        }) else {
            return;
        };
        // The column at the left edge, as the shader's view_bin() snaps
        // the picture (WGSL's round() rounds halves to even), or the one
        // under it while it glides between pixels; then each pixel also
        // reads the column after its own.
        let cx = params.size[0] * params.needle;
        let at = params.play_bin / w - cx;
        let snapped = params.look_extra[1] > 0.5;
        let first = if snapped {
            at.round_ties_even()
        } else {
            at.floor()
        } as i64;
        let count =
            (self.size.0 as usize + usize::from(!snapped)).min((DETAIL_ROW * DETAIL_ROWS) as usize);
        let cols = self.detail.update(first, count, w, bins_per_second);
        let rows = count.div_ceil(DETAIL_ROW as usize);
        self.detail_upload.clear();
        self.detail_upload.extend_from_slice(cols);
        self.detail_upload
            .resize(rows * DETAIL_ROW as usize, detail::UNKNOWN);
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.detail_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            bytemuck::cast_slice(&self.detail_upload),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(DETAIL_ROW * 8),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width: DETAIL_ROW,
                height: rows as u32,
                depth_or_array_layers: 1,
            },
        );
        // Faded in zoomed right in (`close_zoom` in the shader).
        params.detail = 1.0;
        params.detail_scale = 1.0 / top;
    }
}

/// Columns a row of the column textures; matches `ROW` in the shader.
const COLUMN_ROW: u32 = 2048;
/// Rows of them: the widest view (8192 pixels) and a few columns either
/// side; `COLUMNS` in the shader.
const COLUMN_ROWS: u32 = 5;
/// The column textures' formats: the summary's levels (linear, so finer
/// than the 8-bit summary's square roots allow), and the colour.
const COLUMN_LEVELS: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const COLUMN_INK: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

fn column_texture(
    device: &wgpu::Device,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
    drawn: bool,
) -> wgpu::Texture {
    let mut usage = wgpu::TextureUsages::TEXTURE_BINDING;
    if drawn {
        usage |= wgpu::TextureUsages::RENDER_ATTACHMENT;
    }
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("waveform columns"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    })
}

/// Whether the GPU can draw into the column textures: every backend but
/// some OpenGL drivers.
fn draws_half_floats(device: &wgpu::Device) -> bool {
    use std::future::Future;
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    drop(column_texture(device, 1, 1, COLUMN_LEVELS, true));
    let error = std::pin::pin!(scope.pop());
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    // Native devices answer at once.
    matches!(error.poll(&mut cx), std::task::Poll::Ready(None))
}

/// Columns a row of the detail texture; matches `DETAIL_ROW` in the shader.
const DETAIL_ROW: u32 = 2048;
/// Rows of it: enough for the widest view (see [`WaveformView::resize`]).
const DETAIL_ROWS: u32 = 4;
/// The real wave is drawn below this many slices a pixel, fading in to
/// 1 (`close_zoom` in the shader).
const DETAIL_FROM_BINS_PER_PIXEL: f32 = 4.0;
/// Scrolling at least this many screen pixels a second of track, the
/// picture moves in whole pixels, crisp each frame. Slower (the widest
/// zooms, under about two pixels a frame) whole pixels came unevenly, one
/// frame in three or four standing still, each deck on different frames,
/// so the waveforms seemed to shake: there it glides between pixels.
const SNAP_PIXELS_PER_SECOND: f64 = 120.0;

fn detail_texture(device: &wgpu::Device, width: u32, height: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("waveform detail"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rg32Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}

fn create_texture(device: &wgpu::Device, width: u32, height: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("waveform"),
        size: wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: TEXTURE_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

/// Bins per texture row; matches `ROW` in the shader. 2048 is the smallest
/// maximum texture width wgpu guarantees (WebGL2/GLES downlevel limits).
const BIN_ROW: u32 = 2048;

fn bins_texture(device: &wgpu::Device, rows: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("waveform bins"),
        size: wgpu::Extent3d {
            width: BIN_ROW,
            height: rows.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}

fn bind_group(
    device: &wgpu::Device,
    renderer: &WaveformRenderer,
    params: &wgpu::Buffer,
    bins: &wgpu::Texture,
    detail: &wgpu::Texture,
) -> wgpu::BindGroup {
    let view = bins.create_view(&wgpu::TextureViewDescriptor::default());
    let detail = detail.create_view(&wgpu::TextureViewDescriptor::default());
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("waveform"),
        layout: &renderer.layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: params.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(&renderer.digits.view),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::Sampler(&renderer.digits.sampler),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: wgpu::BindingResource::TextureView(&detail),
            },
        ],
    })
}

/// The font the bar numbers and phrase names are drawn in (tabular, so
/// every digit is as wide).
const DIGIT_FONT: &[u8] = include_bytes!("../../app/ui/fonts/InterTabular-SemiBold.otf");
/// The size the text is rasterized at; the distance field keeps its edges
/// sharp at any size and position on screen.
const DIGIT_PX: f32 = 64.0;
/// How far the distance field reaches either side of an edge, in atlas pixels.
const DIGIT_SPREAD: f32 = 6.0;

/// The text the shader draws, as a signed distance field (0.5 on a glyph's
/// edge, more inside, less outside): the digits 0 to 9 side by side in the
/// first row of cells, then each phrase name (see [`PhraseKind::name`]) on
/// a row of its own, in [`PhraseKind`] order.
struct DigitAtlas {
    view: wgpu::TextureView,
    sampler: wgpu::Sampler,
    /// Cell width and height, the digits' advance and their height, in
    /// atlas pixels.
    metrics: [f32; 4],
    /// The atlas's width and height.
    size: [f32; 2],
    /// Each phrase name's width, from its row's left edge plus the spread.
    words: [[f32; 4]; 2],
    /// Each glyph's advance (the digits, then [`KEY_GLYPHS`]).
    glyphs: [[f32; 4]; 6],
}

impl DigitAtlas {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let atlas = text_field();
        let (width, height) = (atlas.width, atlas.height);
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("waveform text"),
            size: wgpu::Extent3d {
                width: width as u32,
                height: height as u32,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        // Rows padded to the 256 bytes a texture upload needs.
        let row = width.next_multiple_of(256);
        let mut padded = vec![0u8; row * height];
        for y in 0..height {
            padded[y * row..y * row + width]
                .copy_from_slice(&atlas.field[y * width..(y + 1) * width]);
        }
        queue.write_texture(
            texture.as_image_copy(),
            &padded,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row as u32),
                rows_per_image: Some(height as u32),
            },
            wgpu::Extent3d {
                width: width as u32,
                height: height as u32,
                depth_or_array_layers: 1,
            },
        );
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("waveform text"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let mut words = [[0.0; 4]; 2];
        for (i, w) in atlas.words.iter().enumerate() {
            words[i / 4][i % 4] = *w;
        }
        let mut glyphs = [[0.0; 4]; 6];
        for (i, w) in atlas.glyphs.iter().enumerate() {
            glyphs[i / 4][i % 4] = *w;
        }
        Self {
            view: texture.create_view(&wgpu::TextureViewDescriptor::default()),
            sampler,
            metrics: [
                atlas.cell_w as f32,
                atlas.cell_h as f32,
                atlas.advance,
                atlas.digit_h,
            ],
            size: [width as f32, height as f32],
            words,
            glyphs,
        }
    }
}

/// The text atlas as [`text_field`] builds it.
struct TextField {
    cell_w: usize,
    cell_h: usize,
    width: usize,
    height: usize,
    /// `width * height` bytes, row by row.
    field: Vec<u8>,
    advance: f32,
    digit_h: f32,
    words: [f32; 7],
    /// Each glyph's advance: the digits, then [`KEY_GLYPHS`].
    glyphs: [f32; 21],
}

/// Rasterizes the digits and the phrase names and turns them into a
/// distance field. Each cell has its pen position `DIGIT_SPREAD` pixels in
/// from its left and the digits' top `DIGIT_SPREAD` pixels down; the names
/// start `DIGIT_SPREAD` pixels in and sit on the same baseline in their rows.
fn text_field() -> TextField {
    use ab_glyph::{Font, FontRef, OutlinedGlyph, PxScale, ScaleFont};
    let font = FontRef::try_from_slice(DIGIT_FONT).expect("digit font");
    let scaled = font.as_scaled(PxScale::from(DIGIT_PX));
    let glyph = |c: char, x: f32| {
        scaled.outline_glyph(
            scaled
                .glyph_id(c)
                .with_scale_and_position(DIGIT_PX, ab_glyph::point(x, scaled.ascent())),
        )
    };
    let digits: Vec<Option<OutlinedGlyph>> = ('0'..='9').map(|c| glyph(c, 0.0)).collect();
    // The key labels' letters, a cell each on the row after the names.
    let letters: Vec<Option<OutlinedGlyph>> = KEY_GLYPHS.iter().map(|&c| glyph(c, 0.0)).collect();
    let mut glyph_advance = [0.0f32; 21];
    for (i, c) in ('0'..='9').chain(KEY_GLYPHS).enumerate() {
        glyph_advance[i] = scaled.h_advance(scaled.glyph_id(c));
    }
    // Each name laid out with its advances and kerning.
    let mut words: Vec<(Vec<OutlinedGlyph>, f32)> = Vec::new();
    for kind in PhraseKind::ALL {
        let mut x = 0.0;
        let mut prev = None;
        let mut glyphs = Vec::new();
        for c in kind.name().chars() {
            let id = scaled.glyph_id(c);
            if let Some(p) = prev {
                x += scaled.kern(p, id);
            }
            glyphs.extend(glyph(c, x));
            x += scaled.h_advance(id);
            prev = Some(id);
        }
        words.push((glyphs, x));
    }
    let advance = scaled.h_advance(scaled.glyph_id('0'));
    let digit_bounds = digits.iter().flatten().map(|g| g.px_bounds());
    let (top, bottom) = digit_bounds.fold((f32::MAX, f32::MIN), |(t, b), r| {
        (t.min(r.min.y), b.max(r.max.y))
    });
    let digit_h = bottom - top;
    // Round letters overshoot the digits by a pixel or so, into the
    // spread above and below them; the cells grow for any more below.
    let wbottom = words
        .iter()
        .flat_map(|(g, _)| g.iter().map(|g| g.px_bounds().max.y))
        .chain(letters.iter().flatten().map(|g| g.px_bounds().max.y))
        .fold(bottom, f32::max);
    let pad = DIGIT_SPREAD as usize;
    // Cells wide enough for the widest letter (an m).
    let cell_w = glyph_advance.iter().fold(advance, |a, &b| a.max(b)).ceil() as usize + 2 * pad;
    let cell_h = (wbottom - top).ceil() as usize + 2 * pad;
    let widest = words.iter().map(|(_, w)| *w).fold(0.0, f32::max);
    let width = (cell_w * KEY_GLYPHS.len().max(10)).max(widest.ceil() as usize + 2 * pad);
    let height = cell_h * (2 + words.len());
    let mut cover = vec![0f32; width * height];
    let mut draw = |g: &OutlinedGlyph, left: f32, row: usize| {
        let r = g.px_bounds();
        g.draw(|x, y, c| {
            let cx = r.min.x + x as f32 + left;
            let cy = r.min.y - top + y as f32 + DIGIT_SPREAD;
            if cx >= 0.0 && (cx as usize) < width && cy >= 0.0 && (cy as usize) < cell_h {
                cover[(row * cell_h + cy as usize) * width + cx as usize] = c;
            }
        });
    };
    for (d, g) in digits.iter().enumerate() {
        if let Some(g) = g {
            draw(g, (d * cell_w) as f32 + DIGIT_SPREAD, 0);
        }
    }
    for (i, (glyphs, _)) in words.iter().enumerate() {
        for g in glyphs {
            draw(g, DIGIT_SPREAD, i + 1);
        }
    }
    for (i, g) in letters.iter().enumerate() {
        if let Some(g) = g {
            draw(g, (i * cell_w) as f32 + DIGIT_SPREAD, 1 + words.len());
        }
    }
    // Then the distance to the nearest pixel on the other side of the edge,
    // within the spread, signed (inside positive) and mapped to 0..1. Rows
    // are fields of their own, so names never reach into each other.
    let reach = pad as i64;
    let mut field = vec![0u8; width * height];
    for y in 0..height as i64 {
        let row = y / cell_h as i64;
        let (r0, r1) = (row * cell_h as i64, (row + 1) * cell_h as i64);
        for x in 0..width as i64 {
            let inside = cover[y as usize * width + x as usize] >= 0.5;
            let mut best = DIGIT_SPREAD;
            for dy in -reach..=reach {
                for dx in -reach..=reach {
                    let (nx, ny) = (x + dx, y + dy);
                    if nx < 0 || ny < r0 || nx >= width as i64 || ny >= r1 {
                        continue;
                    }
                    if (cover[ny as usize * width + nx as usize] >= 0.5) != inside {
                        let dist = ((dx * dx + dy * dy) as f32).sqrt() - 0.5;
                        best = best.min(dist);
                    }
                }
            }
            let signed = if inside { best } else { -best };
            let v = 0.5 + signed / (2.0 * DIGIT_SPREAD);
            field[y as usize * width + x as usize] = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    }
    let mut widths = [0.0; 7];
    for (i, (_, w)) in words.iter().enumerate() {
        widths[i] = *w;
    }
    TextField {
        cell_w,
        cell_h,
        width,
        height,
        field,
        advance,
        digit_h,
        words: widths,
        glyphs: glyph_advance,
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn stem_roles_from_names() {
        let roles: Vec<_> = [
            "Kick", "HiHat", "Bass", "Instru", "Vocal", "Drums", "other", "Vocals",
        ]
        .iter()
        .map(|n| StemRole::from_name(n))
        .collect();
        use StemRole::*;
        assert_eq!(roles, [Kick, Hats, Bass, Music, Vocal, Kick, Music, Vocal]);
    }

    #[test]
    fn stems_stack_kick_first_hats_last_and_share_lanes() {
        // The engine's order: kick, bass, other, vocals, then hats split
        // from the drums.
        use StemRole::*;
        let p = stem_places(&[Kick, Bass, Music, Vocal, Hats]);
        let layer: Vec<f32> = p.iter().map(|x| x[1]).collect();
        let lane: Vec<f32> = p.iter().map(|x| x[0]).collect();
        assert_eq!(layer, [0.0, 1.0, 2.0, 3.0, 4.0]);
        assert_eq!(lane, [0.0, 1.0, 1.0, 2.0, 0.0]);
        // NI's order (drums, bass, other, vocals) and two of a role.
        let p = stem_places(&[Vocal, Music, Kick, Music]);
        let layer: Vec<f32> = p.iter().take(4).map(|x| x[1]).collect();
        assert_eq!(layer, [3.0, 1.0, 0.0, 2.0]);
    }
    use super::*;

    #[test]
    fn the_atlas_holds_the_digits_and_every_phrase_name() {
        let t = text_field();
        assert_eq!(t.height, t.cell_h * 9);
        assert!(t.width >= t.cell_w * 11);
        // Every row has some ink, and each name fits the atlas.
        for row in 0..9 {
            let ink = (row * t.cell_h..(row + 1) * t.cell_h)
                .flat_map(|y| t.field[y * t.width..(y + 1) * t.width].iter())
                .any(|&v| v > 128);
            assert!(ink, "row {row} is blank");
        }
        for w in t.words {
            assert!(w > t.advance && w + 2.0 * DIGIT_SPREAD <= t.width as f32);
        }
        // CHORUS is the widest name, DROP the narrowest.
        assert!(t.words[5] > t.words[2]);
        // Every key glyph is in the font, and an m is wider than a 1.
        assert!(t.glyphs.iter().all(|&w| w > 0.0));
        assert!(t.glyphs[10 + 7] > t.glyphs[1]);
    }

    #[test]
    fn key_labels_pack_their_glyphs_and_colour() {
        let k = |t: &str| {
            KeyLabel {
                seconds: 0.0,
                text: t.into(),
                wheel: 3,
            }
            .code()
        };
        let c = k("12B");
        assert_eq!(c >> 31, 1);
        assert_eq!((c >> 20) & 0xf, 3);
        assert_eq!((c >> 24) & 0xf, 3);
        assert_eq!([c & 31, (c >> 5) & 31, (c >> 10) & 31], [1, 2, 11]);
        assert_eq!((k("Bbm") >> 10) & 31, 10 + 7);
        assert_eq!(k("?"), 0);
    }
}
