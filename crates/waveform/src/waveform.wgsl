// Waveform shader. One fragment = one pixel; the whole view is one triangle.
//
// The track's summary lives in a texture, uploaded once per track: for every
// slice two texels, band peaks (low, mid, high, all) then band RMS, each the
// square root of the level scaled to 0..1. Coarser levels (pairs of slices
// merged) follow the finest one, so any zoom reads at most a few texels per
// pixel. Each frame only the uniforms (play position, zoom, markers) change.

struct Params {
    size: vec2<f32>,          // target size in pixels
    play_bin: f32,            // play position, in finest-level slices
    bins_per_pixel: f32,
    num_bins: u32,            // slices in the finest level
    mode: u32,                // 0 = scrolling, 1 = overview
    grid_count: u32,          // tempo sections in grid_* (0 = no grid)
    loop_marking: u32,        // 1 = loop being marked out: grey, up to the play position
    cue_bin: f32,
    loop_start_bin: f32,
    loop_end_bin: f32,        // < loop_start = no loop
    gain: f32,
    num_levels: u32,
    style: u32,               // 0 = RGB (colour by frequency), 1 = stacked bands, 2 = mono (player scrubber), 3 = blue
    scale: f32,               // physical pixels per logical pixel
    spread: f32,              // how far the text atlas's distance field reaches, in atlas pixels
    low_color: vec4<f32>,
    mid_color: vec4<f32>,
    high_color: vec4<f32>,
    background: vec4<f32>,
    hotcues: array<vec4<f32>, 4>,      // 16 hotcue positions in slices, < 0 = unset
    grid_start: array<vec4<f32>, 16>, // where each tempo section starts, in slices
    grid_beat: array<vec4<f32>, 16>,  // its beat length in slices
    grid_index: array<vec4<f32>, 16>, // its first beat's place in the bar (0 = bar line)
    grid_bar: array<vec4<f32>, 16>,   // the number of the bar its first beat is in (1 = the first)
    digit: vec4<f32>,                  // text atlas: cell width, cell height, the digits' advance and height
    level_offset: array<vec4<u32>, 4>, // first texel of each level
    level_len: array<vec4<u32>, 4>,    // slices in each level
    phrase_start: array<vec4<f32>, 8>, // where each phrase starts, in slices
    phrase_kind: array<vec4<u32>, 8>,  // its kind: intro, build, drop, breakdown, outro, chorus, verse
    phrase_count: u32,
    minute_bins: f32,                  // slices per minute, for the overview's minute dots (0 = none)
    slip_bin: f32,                     // the silent playhead while slipping, in slices (< 0 = none)
    mix_start_bin: f32,                // the next mix, in slices (Mono style; none unless end > start)
    mix_end_bin: f32,
    live: u32,                         // 1: a live deck; the grid runs on past the last slice
    trace_alpha: f32,                  // the waveform's opacity (less under lanes of marks)
    lane_count: u32,                   // rows of marks from the bottom (0 = none)
    mark_count: u32,
    atlas_w: f32,                      // the text atlas's width and height
    atlas_h: f32,
    half: u32,                         // 1: drawn from the bottom edge up
    grid_edit: u32,                    // 1: the grid is being edited: drawn louder, over the waveform too
    needle: f32,                       // scrolling: where the play line is, as a fraction of the width
    detail: f32,                       // 1: the detail texture holds this frame's columns of real audio (zoomed in)
    detail_scale: f32,                 // 1 / the track's loudest sample, as the summary is scaled
    lane_tint: vec4<u32>,              // bit n: row n tinted (a scale note)
    mark_color: vec4<f32>,
    lit_color: vec4<f32>,
    word_width: array<vec4<f32>, 2>,   // each phrase name's width in the text atlas, by kind
    marks: array<vec4<f32>, 256>,      // start and end slice, row, kind (0 played, 1 held, 2 coming, 3 fill, 4 coming fill, 8+ level: 8 + colour * 2^20 + from * 1024 + to)
    vocal: vec4<f32>,                  // vocal levels: first texel, count, finest slices per level, 1 = tint the sung parts
    stems: vec4<f32>,                  // stem levels: first texel (two a level), count, finest slices per level, stems (0 = not drawn)
    stem_colors: array<vec4<f32>, 5>,  // each stem's colour
    phrase_tempo: array<vec4<u32>, 8>, // the tempo after each phrase's name (as tempo_value), 0 = none
    tempo_at: array<vec4<f32>, 4>,     // each tempo label on its own, in slices
    tempo_value: array<vec4<u32>, 4>,  // its BPM in tenths; top bit: show the tenth
    tempo_count: vec4<u32>,            // x: how many
    stem_place: array<vec4<f32>, 5>,   // each stem's lane (0 drums, 1 music, 2 vocals) and layer from the line out
    stem_layout: vec4<f32>,            // x: 0 stacked, 1 in three lanes
    look: vec4<f32>,                   // live instrument deck: x look (0 track, 1 lilac, 2 layers in look_color), y scope points (0 = none), z 1 = Notes view, w its bottom note
    look_color: vec4<f32>,             // the instrument's colour, for look 2
    scope: array<vec4<f32>, 64>,       // the scope right of the play line, oldest first, -1 to 1
    look_extra: vec4<f32>,             // x: 1 = a backdrop behind the scope, fading down; y: 1 = scroll in whole pixels; z: 1 = the column textures hold this frame's columns, from column w
    phrase_key: array<vec4<u32>, 8>,   // the key after each phrase's name (as key_value), 0 = none
    key_at: array<vec4<f32>, 4>,       // each key label on its own, in slices
    key_value: array<vec4<u32>, 4>,    // glyphs (5 bits each, 0-9 digits, 10+ letters), count at bit 20, wheel number at 24
    key_count: vec4<u32>,              // x: how many
    glyph_advance: array<vec4<f32>, 6>, // each glyph's advance in the atlas: digits, then A B C D E F G m d # b
    quality: vec4<f32>,                // x: 1 = Low, for slow graphics: no white attacks
    memory: array<vec4<f32>, 16>,      // memory cues: x where, y a saved loop's end (< x = none), z colour 0xRRGGBB
    memory_count: vec4<u32>,           // x: how many
    eq: vec4<f32>,                     // xyz: the low, mid and high EQ gains (0 killed, 1 flat, up to 4); w: 1 to follow them
};

@group(0) @binding(0) var<uniform> p: Params;
@group(0) @binding(1) var bins: texture_2d<f32>;
// Text as a signed distance field (0.5 on the edge): digits 0 to 9 side by
// side in the first row of cells, then a row for each phrase name, by kind.
@group(0) @binding(2) var digits_atlas: texture_2d<f32>;
@group(0) @binding(3) var digits_sampler: sampler;
// Scrolling, zoomed right in: the real audio's lowest and highest sample
// under each screen column (column x at x % DETAIL_ROW, x / DETAIL_ROW);
// min > max where it isn't known yet.
@group(0) @binding(4) var detail: texture_2d<f32>;
// Scrolling: each column's summary and colour, worked out once a frame by
// fs_columns before the picture is drawn (see `columns`). Column first + j
// is at texel (j % ROW, j / ROW); `first` is look_extra.w.
@group(1) @binding(0) var column_peak: texture_2d<f32>;
@group(1) @binding(1) var column_rms: texture_2d<f32>;
@group(1) @binding(2) var column_ink: texture_2d<f32>;
// Columns the column textures hold: the widest view and a few either side.
const COLUMNS: i32 = 10240;
const ROW: u32 = 2048u;
const DETAIL_ROW: i32 = 2048;

// Hotcue colours, matching the pads in the skin.
const HOTCUE_COLORS = array<vec3<f32>, 8>(
    vec3<f32>(0.00, 0.39, 0.78), // #0064C8
    vec3<f32>(0.02, 0.74, 0.00), // #04BC00
    vec3<f32>(0.86, 0.72, 0.00), // #DCB800
    vec3<f32>(0.77, 0.35, 0.00), // #C45800
    vec3<f32>(0.75, 0.00, 0.17), // #C0002C
    vec3<f32>(0.77, 0.16, 0.45), // #C42874
    vec3<f32>(0.47, 0.22, 0.77), // #7838C4
    vec3<f32>(0.06, 0.74, 0.74), // #10BCBC
);
const AMBER = vec3<f32>(0.91, 0.70, 0.23);
// A loop: Electric Lilac (#B69CFF); light grey while it is being marked out.
const LOOP_LILAC = vec3<f32>(0.714, 0.612, 1.0);
const LOOP_MARKING = vec3<f32>(0.82, 0.82, 0.84);
const CUE_ORANGE = vec3<f32>(1.0, 0.6, 0.1);
// Mono style (the Player's scrubber): played, the next mix, the rest.
const MONO_LILAC = vec3<f32>(0.714, 0.612, 1.0);
const MONO_MIX = vec3<f32>(0.357, 0.298, 0.541);
const MONO_GREY = vec3<f32>(0.40, 0.40, 0.44);
// How far the Wave panel's Mono lightens towards white where the highs lead.
const MONO_HIGH_WHITE: f32 = 0.35;
// Blue style: the body, and what it lightens towards where the highs are loud.
// 3-Band weights (see three_band): the mids and highs against the lows,
// and how much darker the mid colour is where the low and the mids overlap.
// The analyser's lift of the low, mid and high levels (BAND_GAIN in
// crates/engine/src/analysis.rs).
const BAND_LIFT = vec3<f32>(1.0, 1.4, 2.0);
// How much of the highs' peak the overview's outline keeps (overview_peak).
const HIGH_SHELF: f32 = 0.12;
// Follow EQ's outline of the waveform as analysed, behind the shape the
// deck plays: a faint grey.
const EQ_OUTLINE = vec3<f32>(0.59, 0.59, 0.63);
const EQ_OUTLINE_ALPHA: f32 = 0.22;
// How dark a shape's edges are next to its centre line (shaded).
const EDGE_SHADE: f32 = 0.62;
// How far RGB's bass lightens towards white on the centre line, a glare
// (bass_glare).
const BASS_GLARE: f32 = 0.32;
// The large scrolling waveforms' tallest peak, as a share of their room:
// headroom, so a loud passage keeps dark space between its hits.
const WAVE_TOP: f32 = 0.72;
// How much more the lows count than the mids in RGB's colour mix, so a
// tone near the low/mid crossover (about 250 Hz) reads orange, not olive.
const LOW_WEIGHT: f32 = 1.6;
// RGB on the large waveforms: a slice's peak level (0 to 1) below which
// its colour fades to QUIET_GREY, and above which it is in full colour.
const QUIET_FROM: f32 = 0.02;
const QUIET_TO: f32 = 0.3;
const QUIET_GREY = vec3<f32>(0.58, 0.58, 0.60);
// How white the start of a hit with all three bands sounding at once (a
// kick's click, a clap) turns, at most. Only where the level jumps against
// the moment just before (ATTACK_RISE times or more, looking ATTACK_BACK ms
// back), so a dense mix that stays full across the bands keeps its colour.
const ATTACK_WHITE: f32 = 0.75;
const ATTACK_RISE = vec2<f32>(1.6, 2.6);
const ATTACK_BACK = vec2<f32>(60.0, 15.0);
// The lilac look of a live instrument deck: a violet body, lilac mids and
// a near-white core; its scope a pale lilac line.
const LOOK_VIOLET = vec3<f32>(0.431, 0.275, 0.745);
const LOOK_LILAC = vec3<f32>(0.714, 0.612, 1.0);
const LOOK_CORE = vec3<f32>(0.925, 0.902, 1.0);
const SCOPE_LILAC = vec3<f32>(0.886, 0.839, 1.0);
// The Notes view's colour for each octave, C2 to C6 (mint, sky, lilac,
// pink, orange); lower and higher octaves take the nearest.
const OCTAVE_HUES = array<vec3<f32>, 5>(
    vec3<f32>(0.388, 0.902, 0.745), // #63E6BE
    vec3<f32>(0.486, 0.769, 1.0),   // #7CC4FF
    vec3<f32>(0.714, 0.612, 1.0),   // #B69CFF
    vec3<f32>(1.0, 0.561, 0.671),   // #FF8FAB
    vec3<f32>(1.0, 0.624, 0.039),   // #FF9F0A
);
const BAND_MID: f32 = 0.75;
const BAND_HIGH: f32 = 0.2;
const BAND_BOTH = vec3<f32>(0.7, 0.6, 0.6);
const BLUE_BODY = vec3<f32>(0.173, 0.482, 0.898);   // #2C7BE5
const BLUE_HIGHS = vec3<f32>(0.863, 0.922, 1.0);    // #DCEBFF
// Show vocals: the strip over the sung parts.
const VOCAL_CYAN = vec3<f32>(0.247, 0.831, 0.933); // #3FD4EE
// Phrase colours, in PhraseKind order: intro, build (up), drop (peak),
// breakdown (break or bridge), outro, chorus (main), verse.
const PHRASE_COLORS = array<vec3<f32>, 7>(
    vec3<f32>(0.141, 0.353, 0.471), // #245A78
    vec3<f32>(0.580, 0.447, 0.835), // #9472D5
    vec3<f32>(0.792, 0.294, 0.408), // #CA4B68
    vec3<f32>(0.914, 0.608, 0.408), // #E99B68
    vec3<f32>(0.141, 0.353, 0.471), // #245A78
    vec3<f32>(0.282, 0.773, 0.631), // #48C5A1
    vec3<f32>(0.788, 0.663, 0.306), // #C9A94E
);

// Tempo labels: a neutral grey tab with white figures.
const TEMPO_GREY = vec3<f32>(0.333, 0.333, 0.353); // #55555A

// The colours knobs' levels can be drawn in (MarkKind::Level's colour 1 to 8).
const LEVEL_COLORS = array<vec3<f32>, 8>(
    vec3<f32>(1.000, 0.420, 0.420), // #FF6B6B
    vec3<f32>(1.000, 0.702, 0.278), // #FFB347
    vec3<f32>(1.000, 0.878, 0.400), // #FFE066
    vec3<f32>(0.482, 0.894, 0.584), // #7BE495
    vec3<f32>(0.310, 0.820, 0.773), // #4FD1C5
    vec3<f32>(0.388, 0.702, 0.929), // #63B3ED
    vec3<f32>(0.714, 0.612, 1.000), // #B69CFF
    vec3<f32>(0.969, 0.561, 0.702), // #F78FB3
);

struct Slice {
    peak: vec4<f32>,
    rms: vec4<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let uv = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(uv * 2.0 - 1.0, 0.0, 1.0);
}

fn level_offset(l: u32) -> u32 {
    return p.level_offset[l / 4u][l % 4u];
}

fn level_len(l: u32) -> u32 {
    return p.level_len[l / 4u][l % 4u];
}

fn texel(t: u32) -> vec4<f32> {
    return textureLoad(bins, vec2<u32>(t % ROW, t / ROW), 0);
}

// Vocal level `j` (0 to 1), four to a texel after the levels.
fn vocal_level(j: u32) -> f32 {
    let v = texel(u32(p.vocal.x) + j / 4u);
    return v[j % 4u];
}

// How much of the track around `bin` is vocals, 0 to 1: interpolated
// between levels, and on the overview the most over the column.
fn vocal_at(bin: f32) -> f32 {
    let count = u32(p.vocal.y);
    if (count == 0u || p.vocal.z <= 0.0 || bin < 0.0) {
        return 0.0;
    }
    let per = p.vocal.z;
    let span = max(p.bins_per_pixel / per, 1.0);
    var most = 0.0;
    let steps = min(u32(ceil(span)), 16u);
    for (var i = 0u; i < steps; i = i + 1u) {
        let x = bin / per - 0.5 * span + (f32(i) + 0.5) * span / f32(steps);
        let j = u32(clamp(floor(x), 0.0, f32(count - 1u)));
        let k = min(j + 1u, count - 1u);
        let v = mix(vocal_level(j), vocal_level(k), clamp(fract(x), 0.0, 1.0));
        most = max(most, v);
    }
    return most;
}

// Stem level `j`: each stem's peak (0 to 1, a square root), two texels
// after the vocal levels.
fn stem_level(j: u32) -> array<f32, 5> {
    let t = u32(p.stems.x) + 2u * j;
    let a = texel(t);
    let b = texel(t + 1u);
    return array<f32, 5>(a.x, a.y, a.z, a.w, b.x);
}

// Each stem's peak over the slice range [a, b) (in finest-level slices), as
// a linear level: the loudest level the range covers, weighted by how much
// of it it covers (as the waveform's columns are, so the shapes stay put as
// they scroll), or zoomed in past one level a pixel, interpolated between
// levels.
fn stems_range(a: f32, b: f32) -> array<f32, 5> {
    var most = array<f32, 5>(0.0, 0.0, 0.0, 0.0, 0.0);
    let count = u32(p.stems.y);
    let per = p.stems.z;
    if (count == 0u || per <= 0.0 || b <= 0.0) {
        return most;
    }
    let la = max(a, 0.0) / per;
    let lb = b / per;
    if (lb - la <= 1.0) {
        let c = (la + lb) * 0.5 - 0.5;
        if (c > f32(count)) {
            return most;
        }
        let j = u32(clamp(floor(c), 0.0, f32(count - 1u)));
        let k = min(j + 1u, count - 1u);
        let lo = stem_level(j);
        let hi = stem_level(k);
        let t = clamp(c - floor(c), 0.0, 1.0);
        for (var s = 0u; s < 5u; s = s + 1u) {
            let v = mix(lo[s], hi[s], t);
            most[s] = v * v;
        }
        return most;
    }
    let first = i32(floor(la));
    let last = min(min(i32(ceil(lb)) - 1, first + 63), i32(count) - 1);
    for (var i = first; i <= last; i = i + 1) {
        let cover = clamp(min(lb, f32(i + 1)) - max(la, f32(i)), 0.0, 1.0);
        let w = smoothstep(0.0, 0.5, cover);
        let l = stem_level(u32(i));
        for (var s = 0u; s < 5u; s = s + 1u) {
            most[s] = max(most[s], l[s] * l[s] * w);
        }
    }
    return most;
}

// How much of a stacked waveform a stem's layer takes: its level on a
// gentler curve, so quiet stems (hats) still show as more than a hairline.
fn stem_weight(v: f32) -> f32 {
    return pow(max(v, 0.0), 0.8);
}

// The Stems look, stacked: `total` pixels of waveform (from the line the
// waveform grows from) cut into a layer per stem, in layer order from the
// line out, each as thick as its share of the stems' levels. Only the
// stems in `lane` (all of them for a lane below 0). Layers sit one on the
// other, so no stem hides another.
fn stem_layers(base: vec3<f32>, levels: array<f32, 5>, lane: f32, total: f32, d: f32) -> vec3<f32> {
    let n = min(u32(p.stems.w), 5u);
    var sum = 0.0;
    for (var s = 0u; s < n; s = s + 1u) {
        if (lane < 0.0 || p.stem_place[s].x == lane) {
            sum = sum + stem_weight(levels[s]);
        }
    }
    if (sum <= 0.0 || total < 0.5) {
        return base;
    }
    // Each layer's outer edge, in pixels from the line.
    var edge = array<f32, 5>(0.0, 0.0, 0.0, 0.0, 0.0);
    var acc = 0.0;
    for (var r = 0u; r < n; r = r + 1u) {
        for (var s = 0u; s < n; s = s + 1u) {
            if (u32(p.stem_place[s].y) == r && (lane < 0.0 || p.stem_place[s].x == lane)) {
                acc = acc + stem_weight(levels[s]) / sum * total;
                edge[s] = acc;
            }
        }
    }
    // Outermost first, so each layer's own edge is smooth over the next.
    var color = base;
    for (var i = 0u; i < n; i = i + 1u) {
        let r = n - 1u - i;
        for (var s = 0u; s < n; s = s + 1u) {
            if (u32(p.stem_place[s].y) == r && edge[s] > 0.0) {
                let c = p.stem_colors[s].rgb;
                let shade = 0.78 + 0.22 * sqrt(clamp(1.0 - d / total, 0.0, 1.0));
                color = over(color, c * shade, fill(edge[s], d) * 0.95);
            }
        }
    }
    return color;
}

// The Stems look in three lanes, top to bottom: drums, music and vocals,
// each its own small waveform of its stems stacked. `y` is the pixel's row
// and `wave_h` the waveform's height; a lane's height comes from its stems
// together.
fn stem_lanes(base: vec3<f32>, levels: array<f32, 5>, y: f32, wave_h: f32) -> vec3<f32> {
    let gap = 2.0 * max(p.scale, 1.0);
    let lane_h = (wave_h - 2.0 * gap) / 3.0;
    let lane = min(floor(y / (lane_h + gap)), 2.0);
    let top = lane * (lane_h + gap);
    if (y > top + lane_h || lane_h < 2.0) {
        return base;
    }
    var d = abs(y - (top + lane_h * 0.5)) - 0.5;
    var span = lane_h * 0.5 - 1.0;
    if (p.half == 1u) {
        d = top + lane_h - 0.5 - y;
        span = lane_h - 2.0;
    }
    // The lane's stems' peaks together.
    let n = min(u32(p.stems.w), 5u);
    var power = 0.0;
    for (var s = 0u; s < n; s = s + 1u) {
        if (p.stem_place[s].x == lane) {
            power = power + levels[s] * levels[s];
        }
    }
    let total = height(min(sqrt(power), 1.0)) * span;
    return stem_layers(base, levels, lane, total, d);
}

// Levels are stored as square roots; this returns them as linear levels.
fn load(l: u32, i: i32) -> Slice {
    if (i < 0 || u32(i) >= level_len(l)) {
        return Slice(vec4<f32>(0.0), vec4<f32>(0.0));
    }
    let t = level_offset(l) + 2u * u32(i);
    let pk = texel(t);
    let rm = texel(t + 1u);
    return Slice(pk * pk, rm * rm);
}

// The audio under the slice range [a, b) (in finest-level slices).
fn sample_range(a: f32, b: f32) -> Slice {
    let w = b - a;
    if (w <= 1.0) {
        // Zoomed in further than one slice per pixel: interpolate between
        // slice centres so the outline is smooth rather than stepped.
        let c = (a + b) * 0.5 - 0.5;
        let i = floor(c);
        let t = c - i;
        let s0 = load(0u, i32(i));
        let s1 = load(0u, i32(i) + 1);
        return Slice(mix(s0.peak, s1.peak, t), mix(s0.rms, s1.rms, t));
    }
    // Pick the level where a pixel spans one to two slices. As the zoom
    // glides out towards the next level, fade into it over the last quarter
    // of the way, so the outline doesn't jump where the level changes.
    let at = log2(w);
    let lvl = min(u32(floor(at)), p.num_levels - 1u);
    let fine = sample_level(lvl, a, b);
    let fade = smoothstep(0.75, 1.0, fract(at));
    if (fade <= 0.0 || lvl + 1u >= p.num_levels) {
        return fine;
    }
    let coarse = sample_level(lvl + 1u, a, b);
    return Slice(mix(fine.peak, coarse.peak, fade), mix(fine.rms, coarse.rms, fade));
}

// The slices of level `lvl` under [a, b) (in finest-level slices),
// combined and weighted by how much of each the range covers. The weighting
// keeps peaks from popping as the waveform scrolls.
fn sample_level(lvl: u32, a: f32, b: f32) -> Slice {
    let s = exp2(f32(lvl));
    let la = a / s;
    let lb = b / s;
    var peak = vec4<f32>(0.0);
    var power = vec4<f32>(0.0);
    var total = 0.0;
    let first = i32(floor(la));
    let last = min(i32(ceil(lb)) - 1, first + 63);
    for (var i = first; i <= last; i = i + 1) {
        let cover = clamp(min(lb, f32(i + 1)) - max(la, f32(i)), 0.0, 1.0);
        let sl = load(lvl, i);
        peak = max(peak, sl.peak * smoothstep(0.0, 0.5, cover));
        power = power + sl.rms * sl.rms * cover;
        total = total + cover;
    }
    return Slice(peak, sqrt(power / max(total, 1e-6)));
}

// The two columns a pixel at slice `bin` falls between, and how far it is
// towards the second. Scrolling, columns are fixed to the track (column i
// covers slices i to i + 1 times bins_per_pixel), so each always shows the
// same slices and nothing shimmers. The pixel draws both columns' shapes and
// blends the pictures, so the waveform glides between pixels without its
// peaks shrinking as they cross one (blending the levels instead drew a
// spike at half height halfway between pixels: the outline bobbed up and
// down as it scrolled). The overview takes one column per pixel.
struct Columns {
    a: Slice,
    b: Slice,
    // Each column as analysed, before the EQ (eq_slice): the grey outline
    // where a band is turned down.
    a0: Slice,
    b0: Slice,
    // Each column's colour (wave_ink).
    ink_a: vec4<f32>,
    ink_b: vec4<f32>,
    t: f32,
    // Where column a starts and how wide a column is, in slices.
    start: f32,
    width: f32,
};

fn columns(bin: f32) -> Columns {
    let w = p.bins_per_pixel;
    if (p.mode != 0u) {
        let s = sample_range(bin - 0.5 * w, bin + 0.5 * w);
        let ink = wave_ink(s, bin);
        return Columns(s, s, s, s, ink, ink, 0.0, bin - 0.5 * w, w);
    }
    let c = bin / w - 0.5;
    let i = floor(c);
    if (p.look_extra.z > 0.5) {
        // Worked out once for each column by fs_columns, rather than again
        // for every pixel down it. The levels are kept as analysed; the
        // colour already follows the EQ.
        let ja = column_index(i);
        let jb = column_index(i + 1.0);
        let a0 = Slice(textureLoad(column_peak, ja, 0), textureLoad(column_rms, ja, 0));
        let b0 = Slice(textureLoad(column_peak, jb, 0), textureLoad(column_rms, jb, 0));
        let a = eq_slice(a0);
        let b = eq_slice(b0);
        var ink_a = textureLoad(column_ink, ja, 0);
        var ink_b = textureLoad(column_ink, jb, 0);
        if (p.style == 2u) {
            // Mono's colour changes at the play position, within a column.
            ink_a = wave_ink(a, bin);
            ink_b = wave_ink(b, bin);
        }
        return Columns(a, b, a0, b0, ink_a, ink_b, c - i, i * w, w);
    }
    let a0 = sample_range(i * w, (i + 1.0) * w);
    let b0 = sample_range((i + 1.0) * w, (i + 2.0) * w);
    let a = eq_slice(a0);
    let b = eq_slice(b0);
    return Columns(a, b, a0, b0, wave_ink(a, bin), wave_ink(b, bin), c - i, i * w, w);
}

// Whether the large waveform follows the deck's EQ knobs (Follow EQ).
fn eq_on() -> bool {
    return p.eq.w > 0.5 && p.mode == 0u && p.live == 0u;
}

// How much a slice's overall level changes with the EQ: its bands' power
// (without the analyser's lift) with and without the gains. The bands are
// split at the EQ's own crossovers, so a killed band takes out what no
// longer sounds.
fn eq_ratio(s: Slice) -> f32 {
    let r = s.rms.xyz / BAND_LIFT;
    let before = dot(r, r);
    if (before < 1e-9) {
        return 1.0;
    }
    let g = r * p.eq.xyz;
    return sqrt(dot(g, g) / before);
}

// A slice as the deck plays it with its EQ: each band by its gain, the
// whole by eq_ratio. As analysed when Follow EQ is off, on the overview
// and on a live deck.
fn eq_slice(s: Slice) -> Slice {
    if (!eq_on()) {
        return s;
    }
    let k = eq_ratio(s);
    return Slice(
        vec4<f32>(s.peak.xyz * p.eq.xyz, s.peak.w * k),
        vec4<f32>(s.rms.xyz * p.eq.xyz, s.rms.w * k),
    );
}

// How tall the real wave is drawn up close with Follow EQ: the column's
// level through the EQ (the samples themselves are as recorded).
fn eq_level(s: Slice) -> f32 {
    if (!eq_on()) {
        return 1.0;
    }
    return eq_ratio(s);
}

// The height, 0 to 1, of Follow EQ's grey outline: the slice's shape as
// analysed, in 3-Band its tallest layer.
fn eq_outline(s: Slice) -> f32 {
    if (p.style == 1u) {
        let low = height(body(s.rms.x, s.peak.x));
        let mid = height(body(s.rms.y, s.peak.y) * BAND_MID);
        let high = height(body(s.rms.z, s.peak.z) * BAND_HIGH);
        return max(low, max(mid, high));
    }
    return shape(s);
}

// Where column `i` is in the column textures.
fn column_index(i: f32) -> vec2<i32> {
    let j = clamp(i32(i - p.look_extra.w), 0, COLUMNS - 1);
    return vec2<i32>(j % i32(ROW), j / i32(ROW));
}

struct ColumnOut {
    @location(0) peak: vec4<f32>,
    @location(1) rms: vec4<f32>,
    @location(2) ink: vec4<f32>,
};

// One column of a scrolling view a pixel (see `columns`): its summary and
// colour, for the picture drawn after it. Drawing every pixel down a
// column worked these out again each time, the colour's look back for an
// attack included, two hundred times over on a tall waveform.
@fragment
fn fs_columns(@builtin(position) frag: vec4<f32>) -> ColumnOut {
    let j = floor(frag.x) + f32(ROW) * floor(frag.y);
    let i = p.look_extra.w + j;
    let w = p.bins_per_pixel;
    let s = sample_range(i * w, (i + 1.0) * w);
    var ink = vec4<f32>(0.0);
    if (p.style != 2u) {
        ink = wave_ink(eq_slice(s), (i + 0.5) * w);
    }
    return ColumnOut(s.peak, s.rms, ink);
}

// The play position the scrolling picture is drawn at: snapped so the
// columns land on whole screen pixels. Gliding between pixels by blending
// two columns kept the shape's size, but its outline went soft halfway
// between pixels and sharp again on them, every frame or two: in loud busy
// passages the top edge seemed to shimmer up and down. Snapped, each frame
// is crisp and the waveform moves a whole screen pixel at a time. The play
// line, the marks and the grid all move with it. Moving under about two
// pixels a frame (the widest zooms) the whole-pixel steps came unevenly and
// the waveforms seemed to shake, so there it glides between pixels.
fn view_bin() -> f32 {
    if (p.look_extra.y < 0.5) {
        return p.play_bin;
    }
    let w = p.bins_per_pixel;
    let cx = p.size.x * p.needle;
    return (round(p.play_bin / w - cx) + cx) * w;
}

fn column_bin(x: f32) -> f32 {
    if (p.mode == 0u) {
        return view_bin() + (x - p.size.x * p.needle) * p.bins_per_pixel;
    }
    return x * p.bins_per_pixel;
}

// Display height for a linear level: a gentle curve so quiet passages and
// breakdowns stay visible next to the drops.
fn height(v: f32) -> f32 {
    return clamp(pow(v, 0.8) * 0.94 * p.gain, 0.0, 1.0);
}

// Each band's peak in a slice, without the analyser's lift, 0 to 1.
fn band_peaks(s: Slice) -> vec3<f32> {
    return s.peak.xyz / BAND_LIFT;
}

// The overview's outline, 0 to 1: the slice's peak (so a kick keeps its
// spike and a DC offset its height), with the highs' part of it held to
// HIGH_SHELF, so bass and mids lead and hiss and hats stay low. Fitted to
// another DJ app's overview of a 40 Hz to 8 kHz sweep: full height to
// about 800 Hz, about 40% by 1.3 kHz and almost nothing above 3 kHz.
fn overview_peak(s: Slice) -> f32 {
    let b = band_peaks(s);
    let shelf = (b.x + b.y + HIGH_SHELF * b.z) / max(b.x + b.y + b.z, 1e-5);
    return overview_height(s.peak.w * shelf * 0.95);
}

// The overview's height for a level, 0 to 1: linear, so it keeps the
// track's ups and downs (the scrolling view evens them out with `height`).
fn overview_height(v: f32) -> f32 {
    return clamp(v * p.gain, 0.0, 1.0);
}

// The waveform is one solid shape: the RMS body, doubled so a loud track
// fills about as much height as its peaks did, and never past the peaks.
// Short hits no longer stick out as a fainter outline.
fn body(rms: f32, peak: f32) -> f32 {
    return min(rms * 2.0, peak);
}

// Coverage of a pixel by a filled shape that reaches `edge` (pixels from the centre).
fn fill(edge: f32, d: f32) -> f32 {
    return clamp(edge - d + 0.5, 0.0, 1.0);
}

// Coverage of a pixel by a vertical line `half_w` pixels either side of `at`.
// On the overview, thin lines snap to the nearest pixel centre so they stay
// crisp instead of smearing across two half-lit columns; scrolling, they
// glide between pixels with the waveform.
fn line(x: f32, at: f32, half_w: f32) -> f32 {
    let c = select(at, floor(at) + 0.5, half_w <= 0.5 && p.mode == 1u);
    return clamp(half_w + 0.5 - abs(x - c), 0.0, 1.0);
}

// How much of pixel `x` the `w` pixels just left of `at` cover.
fn gap_before(x: f32, at: f32, w: f32) -> f32 {
    return clamp(min(x + 0.5, at) - max(x - 0.5, at - w), 0.0, 1.0);
}

// The x pixel of a slice position.
fn bin_x(bin: f32) -> f32 {
    if (p.mode == 0u) {
        return (bin - view_bin()) / p.bins_per_pixel + p.size.x * p.needle;
    }
    return bin / p.bins_per_pixel;
}

// The phrase at slice `bin`: its index, or -1 before the first or with none.
fn phrase_at(bin: f32) -> i32 {
    var found = -1;
    for (var i = 0u; i < p.phrase_count; i = i + 1u) {
        if (p.phrase_start[i / 4u][i % 4u] <= bin) {
            found = i32(i);
        }
    }
    return found;
}

fn over(base: vec3<f32>, c: vec3<f32>, a: f32) -> vec3<f32> {
    return mix(base, c, clamp(a, 0.0, 1.0));
}

// Colour of a column from the balance of its bands, like Mixxx's RGB waveform:
// bass-heavy is deep red, mids amber, hats and vocals ice blue.
fn band_color(s: Slice) -> vec3<f32> {
    // Each band's level, without the lift the analyser gives the mids and
    // highs (BAND_GAIN in analysis.rs) so the 3-Band layers read: a quiet
    // pad over a bassline still leans to the bass, as on other DJ apps.
    let w = s.rms.xyz * s.rms.xyz / BAND_LIFT * vec3<f32>(LOW_WEIGHT, 1.0, 1.0) + 1e-5;
    let sum = w.x + w.y + w.z;
    let c = (w.x * p.low_color.rgb + w.y * p.mid_color.rgb + w.z * p.high_color.rgb) / sum;
    // Mixed colours stay as vivid as pure ones, at the brightness of the
    // palette colours they come from, so the deep red lows stay darker than the ice-blue highs.
    let v = (w.x * vmax(p.low_color.rgb) + w.y * vmax(p.mid_color.rgb) + w.z * vmax(p.high_color.rgb)) / sum;
    return c / max(vmax(c), 0.35) * v;
}

// Tempo section `i`'s start, beat length, first beat's place in the bar and
// bar number (see Params).
fn grid_start(i: u32) -> f32 {
    return p.grid_start[i / 4u][i % 4u];
}
fn grid_beat(i: u32) -> f32 {
    return p.grid_beat[i / 4u][i % 4u];
}
fn grid_index(i: u32) -> f32 {
    return p.grid_index[i / 4u][i % 4u];
}
fn grid_bar(i: u32) -> f32 {
    return p.grid_bar[i / 4u][i % 4u];
}

fn vmax(c: vec3<f32>) -> f32 {
    return max(c.r, max(c.g, c.b));
}

// Coverage of pixel (x, y) by the number of the bar whose line is the last
// one at or before it: drawn just right of the line along the top. Drawn
// here rather than by the UI so it moves with the waveform; the digits come
// from a distance field, so they stay sharp between pixels.
fn bar_number(x: f32, y: f32, k: f32, sec: u32) -> f32 {
    let beat_len = grid_beat(sec);
    // Only where bars are far enough apart for their numbers.
    if (beat_len <= 0.0 || 4.0 * beat_len / p.bins_per_pixel < 28.0 * k) {
        return 0.0;
    }
    // Atlas pixels per screen pixel, for digits 8 points tall.
    let s = p.digit.w / (8.0 * k);
    let ay = (y - 3.0 * k) * s + p.spread;
    if (ay < 0.0 || ay > p.digit.y) {
        return 0.0;
    }
    let start = grid_start(sec);
    let n = floor((column_bin(x) - start) / beat_len);
    let index = i32(grid_index(sec));
    let m = n - f32(((i32(n) + index) % 4 + 4) % 4);
    let at = start + m * beat_len;
    // The first section's bars run back to the start of the track; later
    // ones begin at their section.
    if (at < 0.0 || (at >= f32(p.num_bins) && p.live == 0u) || (sec > 0u && at < start - 0.001 * beat_len)) {
        return 0.0;
    }
    let bar = i32(grid_bar(sec)) + (i32(m) + index) / 4;
    if (bar < 1) {
        return 0.0;
    }
    let ax = (x - bin_x(at) - 3.0 * k) * s;
    if (ax < 0.0) {
        return 0.0;
    }
    var digits = 1;
    var place = 1;
    while (bar / (place * 10) > 0) {
        digits = digits + 1;
        place = place * 10;
    }
    let which = i32(floor(ax / p.digit.z));
    if (which >= digits) {
        return 0.0;
    }
    for (var i = 0; i < which; i = i + 1) {
        place = place / 10;
    }
    let digit = (bar / place) % 10;
    let gx = ax - f32(which) * p.digit.z + p.spread;
    let uv = vec2<f32>((f32(digit) * p.digit.x + gx) / p.atlas_w, ay / p.atlas_h);
    let field = textureSampleLevel(digits_atlas, digits_sampler, uv, 0.0).r;
    // The field's distance from the edge, in screen pixels.
    let dist = (field - 0.5) * 2.0 * p.spread / s;
    return clamp(dist + 0.5, 0.0, 1.0);
}

// Coverage of pixel (x, y) by the name of phrase kind `kind`, 8 points
// tall, its pen starting at `left` and its top at `top`.
fn phrase_name(x: f32, y: f32, k: f32, kind: u32, left: f32, top: f32) -> f32 {
    let s = p.digit.w / (8.0 * k);
    let ay = (y - top) * s + p.spread;
    let ax = (x - left) * s + p.spread;
    let w = p.word_width[kind / 4u][kind % 4u];
    if (ay < 0.0 || ay > p.digit.y || ax < 0.0 || ax > w + 2.0 * p.spread) {
        return 0.0;
    }
    let uv = vec2<f32>(ax / p.atlas_w, (f32(kind + 1u) * p.digit.y + ay) / p.atlas_h);
    let field = textureSampleLevel(digits_atlas, digits_sampler, uv, 0.0).r;
    let dist = (field - 0.5) * 2.0 * p.spread / s;
    return clamp(dist + 0.5, 0.0, 1.0);
}

// Coverage of pixel (x, y) by digit `d`, 8 points tall, its pen at `left`
// and its top at `top`.
fn digit_at(x: f32, y: f32, k: f32, d: u32, left: f32, top: f32) -> f32 {
    let s = p.digit.w / (8.0 * k);
    let ay = (y - top) * s + p.spread;
    let gx = (x - left) * s + p.spread;
    if (ay < 0.0 || ay > p.digit.y || gx < 0.0 || gx > p.digit.x) {
        return 0.0;
    }
    let uv = vec2<f32>((f32(d) * p.digit.x + gx) / p.atlas_w, ay / p.atlas_h);
    let field = textureSampleLevel(digits_atlas, digits_sampler, uv, 0.0).r;
    let dist = (field - 0.5) * 2.0 * p.spread / s;
    return clamp(dist + 0.5, 0.0, 1.0);
}

// How many digits a whole number has.
fn digit_count(n: u32) -> u32 {
    var digits = 1u;
    var rest = n / 10u;
    while (rest > 0u) {
        digits = digits + 1u;
        rest = rest / 10u;
    }
    return digits;
}

// The width of a tempo (see tempo_value) drawn by tempo_text, in pixels.
fn tempo_width(value: u32, k: f32) -> f32 {
    let s = p.digit.w / (8.0 * k);
    let adv = p.digit.z / s;
    let tenths = value & 0x7fffffffu;
    var w = f32(digit_count(tenths / 10u)) * adv;
    if ((value >> 31u) == 1u) {
        w = w + 2.5 * k + adv;
    }
    return w;
}

// Coverage of pixel (x, y) by a tempo (see tempo_value), 8 points tall, its
// pen at `left` and its top at `top`: the whole BPM, then a point and the
// tenth where it is shown.
fn tempo_text(x: f32, y: f32, k: f32, value: u32, left: f32, top: f32) -> f32 {
    let s = p.digit.w / (8.0 * k);
    let adv = p.digit.z / s;
    let tenths = value & 0x7fffffffu;
    let whole = tenths / 10u;
    let n = digit_count(whole);
    let ax = x - left;
    if (ax < 0.0) {
        return 0.0;
    }
    let which = u32(floor(ax / adv));
    if (which < n) {
        var place = 1u;
        for (var i = 1u; i < n - which; i = i + 1u) {
            place = place * 10u;
        }
        return digit_at(x, y, k, (whole / place) % 10u, left + f32(which) * adv, top);
    }
    if ((value >> 31u) == 0u) {
        return 0.0;
    }
    // The point, a round dot on the baseline, then the tenth.
    let dot_x = left + f32(n) * adv + 1.25 * k;
    let dot = clamp(0.9 * k - length(vec2<f32>(x - dot_x, y - (top + 7.2 * k))) + 0.5, 0.0, 1.0);
    return max(dot, digit_at(x, y, k, tenths % 10u, left + f32(n) * adv + 2.5 * k, top));
}

// The atlas row of the key labels' letters (after the digits and the seven
// phrase names), a cell each.
const KEY_ROW: f32 = 8.0;

// Key colours by Camelot number (1 to 12), as the decks colour keys.
const KEY_COLORS = array<vec3<f32>, 12>(
    vec3<f32>(0.310, 0.890, 0.776), // 1  #4fe3c6
    vec3<f32>(0.373, 0.902, 0.557), // 2  #5fe68e
    vec3<f32>(0.576, 0.910, 0.373), // 3  #93e85f
    vec3<f32>(0.804, 0.902, 0.361), // 4  #cde65c
    vec3<f32>(0.945, 0.827, 0.369), // 5  #f1d35e
    vec3<f32>(0.957, 0.663, 0.376), // 6  #f4a960
    vec3<f32>(0.949, 0.502, 0.424), // 7  #f2806c
    vec3<f32>(0.937, 0.435, 0.604), // 8  #ef6f9a
    vec3<f32>(0.863, 0.447, 0.831), // 9  #dc72d4
    vec3<f32>(0.678, 0.502, 0.957), // 10 #ad80f4
    vec3<f32>(0.498, 0.584, 0.965), // 11 #7f95f6
    vec3<f32>(0.361, 0.765, 0.941), // 12 #5cc3f0
);

// A key label's colour (see key_value).
fn key_color(value: u32) -> vec3<f32> {
    let n = (value >> 24u) & 15u;
    return KEY_COLORS[clamp(n, 1u, 12u) - 1u];
}

// Glyph `g` of a key label (see key_value).
fn key_glyph(value: u32, i: u32) -> u32 {
    return (value >> (5u * i)) & 31u;
}

// The width of a key label drawn by key_text, in pixels.
fn key_width(value: u32, k: f32) -> f32 {
    let s = p.digit.w / (8.0 * k);
    var w = 0.0;
    for (var i = 0u; i < min((value >> 20u) & 15u, 4u); i = i + 1u) {
        let g = key_glyph(value, i);
        w = w + p.glyph_advance[g / 4u][g % 4u];
    }
    return w / s;
}

// Coverage of pixel (x, y) by key label `value`, 8 points tall, its pen at
// `left` and its top at `top`.
fn key_text(x: f32, y: f32, k: f32, value: u32, left: f32, top: f32) -> f32 {
    let s = p.digit.w / (8.0 * k);
    var pen = left;
    for (var i = 0u; i < min((value >> 20u) & 15u, 4u); i = i + 1u) {
        let g = key_glyph(value, i);
        let adv = p.glyph_advance[g / 4u][g % 4u] / s;
        if (x >= pen - 1.0 * k && x < pen + adv + 1.0 * k) {
            if (g < 10u) {
                let c = digit_at(x, y, k, g, pen, top);
                if (c > 0.0) { return c; }
            } else {
                let ay = (y - top) * s + p.spread;
                let gx = (x - pen) * s + p.spread;
                if (ay >= 0.0 && ay <= p.digit.y && gx >= 0.0 && gx <= p.digit.x) {
                    let uv = vec2<f32>((f32(g - 10u) * p.digit.x + gx) / p.atlas_w, (KEY_ROW * p.digit.y + ay) / p.atlas_h);
                    let field = textureSampleLevel(digits_atlas, digits_sampler, uv, 0.0).r;
                    let c = clamp((field - 0.5) * 2.0 * p.spread / s + 0.5, 0.0, 1.0);
                    if (c > 0.0) { return c; }
                }
            }
        }
        pen = pen + adv;
    }
    return 0.0;
}

// A key chip: the key label on its colour, from `left` at the tab row.
// Returns the colour after it, given the colour before.
fn key_chip(color: vec3<f32>, x: f32, y: f32, k: f32, value: u32, left: f32, tab_top: f32) -> vec3<f32> {
    let w = key_width(value, k) + 6.0 * k;
    let cover = clamp(min(x + 0.5, left + w) - max(x - 0.5, left), 0.0, 1.0);
    if (cover <= 0.0) {
        return color;
    }
    let c = key_color(value);
    var out = over(color, c, 0.95 * cover);
    out = over(out, vec3<f32>(0.08, 0.07, 0.16), key_text(x, y, k, value, left + 3.0 * k, tab_top + 2.5 * k));
    return out;
}

// A phrase kind's colour.
fn phrase_color(kind: u32) -> vec3<f32> {
    return PHRASE_COLORS[min(kind, 6u)];
}

// 3-Band, layered as rekordbox does it. Each band is its RMS body, solid
// (no peak outlines), weighted so the highs stay a highlight on top rather
// than the whole shape: the analysis lifts the mids and highs (by 1.4 and 2)
// so the RGB colours read, which is undone here, and the highs are drawn
// smaller again, as rekordbox does.
//
// Scrolling: the louder of low and mid at the back in its own colour, the
// part where both sound (the quieter one's height) in a darker mid, and the
// highs on top. The overview stacks the bands inside its usual outline
// (see overview_peak): low from the line, the mids on it and the highs on
// top.
fn three_band(base: vec3<f32>, s: Slice, d: f32, span: f32) -> vec3<f32> {
    var color = base;
    if (p.mode == 1u) {
        // The outline as the other looks draw it, split between the bands
        // by their peaks on a square-root scale, so the highs keep a
        // readable white edge although the outline holds them down.
        let hr = overview_peak(s) * span;
        let b = sqrt(band_peaks(s));
        let sum = max(b.x + b.y + b.z, 1e-5);
        let lr = hr * b.x / sum;
        let mr = hr * (b.x + b.y) / sum;
        let k = edge_shade(d / max(hr, 1.0));
        color = over(color, p.high_color.rgb * k, fill(hr, d));
        color = over(color, p.mid_color.rgb * k, fill(mr, d));
        color = over(color, p.low_color.rgb * k, fill(lr, d));
        return color;
    }
    let low = body(s.rms.x, s.peak.x);
    let mid = body(s.rms.y, s.peak.y) * BAND_MID;
    let high = body(s.rms.z, s.peak.z) * BAND_HIGH;
    let lr = height(low) * span;
    let mr = height(mid) * span;
    let hr = height(high) * span;
    let back = select(p.mid_color.rgb, p.low_color.rgb, lr > mr);
    color = over(color, back, fill(max(lr, mr), d));
    color = over(color, p.mid_color.rgb * BAND_BOTH, fill(min(lr, mr), d));
    color = over(color, p.high_color.rgb, fill(hr, d));
    return color;
}

// Column `s`'s waveform over `base`, at `d` pixels from the centre line.
// How tall the one-shape looks draw a slice, 0 to 1. Zoomed out, levels
// are squashed (stored as square roots, then curved by `height`) so quiet
// parts stay readable. Zoomed in, the shape moves towards the slice's true
// loudness, so the gaps between hits and between bass cycles stay open
// instead of filling in to a solid block.
// The overview (but the Player's Mono scrubber) draws the slice's peak with
// the highs held down (overview_peak).
fn shape(s: Slice) -> f32 {
    if (p.mode == 1u && p.style != 2u) {
        return overview_peak(s);
    }
    let squashed = height(body(s.rms.w, s.peak.w));
    let loud = clamp(pow(s.peak.w * s.peak.w, 0.85) * 0.94 * p.gain, 0.0, 1.0);
    return mix(squashed, loud, close_zoom());
}

// 0 for the overview and zoomed-out scrolling, rising to 1 once a screen
// pixel covers about one slice (a millisecond) or less.
fn close_zoom() -> f32 {
    if (p.mode != 0u) {
        return 0.0;
    }
    return 1.0 - smoothstep(1.0, 4.0, p.bins_per_pixel);
}

// The colour a style draws a slice in; alpha 1 where it shades darker
// towards its edges, for depth.
fn wave_ink(s: Slice, bin: f32) -> vec4<f32> {
    if (p.style == 2u) {
        // Mono: played in lilac, the mix zone in a dim lilac, the rest grey.
        var c = MONO_GREY;
        if (bin < p.play_bin) {
            c = MONO_LILAC;
        } else if (p.mix_end_bin > p.mix_start_bin && bin >= p.mix_start_bin && bin <= p.mix_end_bin) {
            c = MONO_MIX;
        }
        return vec4<f32>(c, 0.0);
    }
    if (p.style == 3u) {
        // Blue: lighter where the highs are loud.
        let highs = clamp(s.rms.z / max(s.rms.w, 0.05) * 1.2, 0.0, 1.0);
        return vec4<f32>(mix(BLUE_BODY, BLUE_HIGHS, highs * 0.8), 0.0);
    }
    if (p.style == 5u) {
        // Mono: the tint, dimmer where it is quiet, lightened towards
        // white only where the highs are loud (a hi-hat, a snare's crack).
        // The highs' share is taken without the analyser's lift: with it,
        // most music read as bright and the tint washed out to white.
        let tint = p.low_color.rgb;
        let loud = smoothstep(QUIET_FROM, QUIET_TO, s.peak.w);
        let highs = s.rms.z / BAND_LIFT.z / max(s.rms.w, 0.05);
        let white = MONO_HIGH_WHITE * smoothstep(0.1, 0.5, highs);
        return vec4<f32>(mix(tint * (0.45 + 0.55 * loud), vec3<f32>(1.0), white), 1.0);
    }
    // RGB, and Stems for a track without them.
    if (p.style == 0u && p.mode == 0u && p.live == 0u) {
        return vec4<f32>(rgb_live_color(s, bin), 1.0);
    }
    return vec4<f32>(band_color(s), 1.0);
}

// RGB on the large waveforms: the band colour, turning white where all
// three bands sound at once (a kick's click), and fading to grey as the
// sound dies away, so each hit stands out from its own tail.
fn rgb_live_color(s: Slice, bin: f32) -> vec3<f32> {
    let w = s.rms.xyz * s.rms.xyz / BAND_LIFT + 1e-5;
    let share = w / (w.x + w.y + w.z);
    let spread = 3.0 * min(share.x, min(share.y, share.z));
    let loud = smoothstep(QUIET_FROM, QUIET_TO, s.peak.w);
    if (p.quality.x > 0.5) {
        return mix(QUIET_GREY, band_color(s), loud);
    }
    let before = eq_slice(sample_range(bin - ATTACK_BACK.x, bin - ATTACK_BACK.y));
    let rise = s.peak.w / max(before.peak.w, 0.01);
    let attack = smoothstep(ATTACK_RISE.x, ATTACK_RISE.y, rise);
    let c = mix(band_color(s), vec3<f32>(1.0), ATTACK_WHITE * smoothstep(0.15, 0.55, spread) * attack * loud);
    return mix(QUIET_GREY, c, loud);
}

// A bright core fading darker towards the edges (edge_shade), with a white
// glare of `glare` on the centre line; `t` is how far out the pixel is,
// from 0 at the core to 1 on the edge.
fn shaded(ink: vec4<f32>, t: f32, glare: f32) -> vec3<f32> {
    if (ink.a < 0.5) {
        return ink.rgb;
    }
    let c = 0.5 + 0.5 * cos(3.14159265 * clamp(t, 0.0, 1.0));
    return mix(ink.rgb * edge_shade(t), vec3<f32>(1.0), glare * c);
}

// RGB's glare: the bass's share of the slice, so a kick or a bassline
// glows on its centre line and mids and highs only darken at the edges.
fn bass_glare(s: Slice) -> f32 {
    if (p.style != 0u) {
        return 0.0;
    }
    let w = s.rms.xyz * s.rms.xyz / BAND_LIFT + 1e-5;
    return BASS_GLARE * w.x / (w.x + w.y + w.z);
}

// Lightest on the centre line, fading smoothly to EDGE_SHADE at the edge;
// `t` is how far out the pixel is, 0 to 1.
fn edge_shade(t: f32) -> f32 {
    let c = 0.5 + 0.5 * cos(3.14159265 * clamp(t, 0.0, 1.0));
    return EDGE_SHADE + (1.0 - EDGE_SHADE) * c;
}

// A live instrument deck's own looks, in three layers: the body dark, the
// mids and highs in the colour, a near-white core. Lilac, or the
// instrument's own colour.
fn look_layers() -> array<vec3<f32>, 3> {
    if (p.look.x < 1.5) {
        return array<vec3<f32>, 3>(LOOK_VIOLET, LOOK_LILAC, LOOK_CORE);
    }
    let c = p.look_color.rgb;
    return array<vec3<f32>, 3>(c * 0.55, c, mix(c, vec3<f32>(1.0), 0.8));
}

fn live_look(base: vec3<f32>, s: Slice, d: f32, span: f32) -> vec3<f32> {
    let h = shape(s) * span;
    let bright = body(max(s.rms.y, s.rms.z), max(s.peak.y, s.peak.z)) * BAND_MID;
    let mids = min(h, height(bright) * span);
    let layers = look_layers();
    var c = over(base, layers[0], fill(h, d) * 0.8);
    c = over(c, layers[1], fill(mids, d) * 0.8);
    return over(c, layers[2], fill(mids * 0.35, d) * 0.8);
}

fn wave(base: vec3<f32>, s: Slice, ink: vec4<f32>, d: f32, span: f32) -> vec3<f32> {
    if (p.live == 1u && p.look.x > 0.5) {
        return live_look(base, s, d, span);
    }
    if (p.style == 1u) {
        return three_band(base, s, d, span);
    }
    // One solid shape (the RMS body, without a peak outline).
    let rms_h = shape(s) * span;
    return over(base, shaded(ink, d / max(rms_h, 1.0), bass_glare(s)), fill(rms_h, d));
}

// The real audio under pixel column x: its lowest and highest sample.
fn detail_at(x: f32) -> vec2<f32> {
    let i = i32(floor(x));
    return textureLoad(detail, vec2<i32>(i % DETAIL_ROW, i / DETAIL_ROW), 0).xy;
}

// A sample's height, signed: linear, so quiet parts stay small next to
// the hits.
fn sample_height(v: f32) -> f32 {
    let a = abs(v) * p.detail_scale;
    return sign(v) * clamp(a * 0.94 * p.gain, 0.0, 1.0);
}

// The real wave, zoomed right in: the column's samples from lowest to
// highest, above and below the centre line as they swing (for a half
// waveform, the larger swing up from the bottom edge). `yy` is pixels above
// the centre line, `x` the pixel column. Where cycles crowd together (from
// about a third of a millisecond a pixel out) the line is drawn about three
// pixels wide, so the wave reads as a solid stroke; closer in it stays a
// thin line.
fn detail_wave(base: vec3<f32>, s: Slice, ink: vec4<f32>, x: f32, yy: f32, d: f32, span: f32, mm: vec2<f32>) -> vec3<f32> {
    let lo = sample_height(mm.x) * span;
    let hi = sample_height(mm.y) * span;
    if (p.half == 1u) {
        let edge = max(-lo, hi);
        return over(base, shaded(ink, d / max(edge, 1.0), bass_glare(s)), fill(edge, d));
    }
    // A round brush along the trace: each column's span from its lowest to
    // its highest sample, and its neighbours', widened by `r` in every
    // direction, so a flat stretch and a steep one draw equally thick.
    let thick = smoothstep(0.15, 0.6, p.bins_per_pixel);
    let r = 0.5 + 1.0 * thick;
    var dist = span_dist(0.0, yy, lo, hi);
    let reach_cols = i32(ceil(r));
    for (var o = -reach_cols; o <= reach_cols; o = o + 1) {
        if (o == 0) { continue; }
        let nb = detail_at(x + f32(o));
        if (nb.x <= nb.y) {
            dist = min(dist, span_dist(f32(o), yy, sample_height(nb.x) * span, sample_height(nb.y) * span));
        }
    }
    let cover = clamp(r + 0.5 - dist, 0.0, 1.0);
    // Shaded by height against the whole waveform's, not the column's own
    // swing, so a stroke keeps one shade across steep and flat stretches.
    return over(base, shaded(ink, abs(yy) / max(span, 1.0), bass_glare(s)), cover);
}

// Distance from a pixel `dx` columns and `yy` pixels up to a column's span
// from `lo` to `hi`.
fn span_dist(dx: f32, yy: f32, lo: f32, hi: f32) -> f32 {
    return length(vec2<f32>(dx, max(max(lo - yy, yy - hi), 0.0)));
}

// Distance from `q` to the segment from `a` to `b`.
fn segment_dist(q: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let ab = b - a;
    let t = clamp(dot(q - a, ab) / max(dot(ab, ab), 1e-6), 0.0, 1.0);
    return length(q - (a + ab * t));
}

// The cosine taper that brings the scope to the centre line at both ends:
// 0 at each end, 1 from 18% in.
fn scope_taper(u: f32) -> f32 {
    let e = 0.18;
    let w = min(u, 1.0 - u);
    if (w >= e) { return 1.0; }
    return 0.5 - 0.5 * cos(3.14159265 * max(w, 0.0) / e);
}

// Scope point `j` on screen: spread from the play line to the right edge,
// its height on the waveform's loudness curve (the waveform's levels are
// square roots too), from the centre line or for a half waveform the
// bottom edge.
fn scope_point(j: i32, cx: f32, w: f32, n: f32, wave_h: f32, span: f32) -> vec2<f32> {
    let u = f32(j) / (n - 1.0);
    let v = p.scope[j / 4][j % 4];
    let h = height(sqrt(abs(v))) * span * scope_taper(u);
    if (p.half == 1u) {
        return vec2<f32>(cx + u * w, wave_h - 0.5 - h);
    }
    return vec2<f32>(cx + u * w, wave_h * 0.5 - sign(v) * h);
}

fn scope_line(base0: vec3<f32>, x: f32, y: f32, k: f32, wave_h: f32, span: f32) -> vec3<f32> {
    let cx = p.size.x * p.needle;
    let w = p.size.x - cx;
    if (x < cx || w < 2.0) { return base0; }
    var base = base0;
    // A backdrop behind the scope in the look's colour, brighter at the
    // top and fading down, as the Notes view's bands do.
    if (p.look_extra.x > 0.5) {
        let tint = select(LOOK_LILAC, p.look_color.rgb, p.look.x > 1.5);
        base = over(base, tint, 0.14 * (1.0 - clamp(y / wave_h, 0.0, 1.0)));
    }
    let n = p.look.y;
    let at = (x - cx) / w * (n - 1.0);
    let q = vec2<f32>(x, y);
    var dist = 1e6;
    // The segments near this column, with room for steep ones.
    let first = i32(floor(at)) - 4;
    for (var j = max(first, 0); j < min(first + 9, i32(n) - 1); j = j + 1) {
        let a = scope_point(j, cx, w, n, wave_h, span);
        let b = scope_point(j + 1, cx, w, n, wave_h, span);
        dist = min(dist, segment_dist(q, a, b));
    }
    let ink = select(SCOPE_LILAC, mix(p.look_color.rgb, vec3<f32>(1.0), 0.6), p.look.x > 1.5);
    var c = over(base, ink, exp(-dist / (2.0 * k)) * 0.3);
    // 1.5 pixels wide.
    return over(c, ink, clamp(0.75 * k + 0.5 - dist, 0.0, 1.0) * 0.95);
}

// The Notes view's colour for a MIDI note's octave.
fn octave_hue(note: f32) -> vec3<f32> {
    let octave = i32(floor(note / 12.0)) - 1;
    return OCTAVE_HUES[clamp(octave - 2, 0, 4)];
}

fn note_view(base: vec3<f32>, x: f32, y: f32, k: f32, wave_h: f32) -> vec3<f32> {
    var color = base;
    let rows = f32(p.lane_count);
    let lh = wave_h / rows;
    let bottom = p.look.w;
    // The note at this height, with rows centred on whole notes.
    let at = (wave_h - y) / lh + bottom - 0.5;
    // Each octave's band: strongest at its C, clear by its B.
    let c_note = floor((at + 0.5) / 12.0) * 12.0;
    let into = at + 0.5 - c_note;
    color = over(color, octave_hue(c_note), 0.16 * (1.0 - into / 12.0));
    // A capsule's half height: up to 2.5 points, a little short of a row.
    let hh = clamp(lh * 0.5 - 0.5 * k, 1.0 * k, 2.5 * k);
    for (var i = 0u; i < p.mark_count; i = i + 1u) {
        let m = p.marks[i];
        let x0 = bin_x(m.x);
        let x1 = max(bin_x(m.y), x0 + 2.0 * k);
        if (x < x0 - 6.0 * k || x > x1 + 6.0 * k) { continue; }
        let note = m.z;
        let rel = note - bottom;
        // Outside the rows: on the nearer edge row, faded.
        let below = rel < -0.5;
        let above = rel > rows - 0.5;
        let cy = wave_h - (clamp(rel, 0.0, rows - 1.0) + 0.5) * lh;
        let fade = select(1.0, 0.4, below || above);
        if (abs(y - cy) > hh + 6.0 * k) { continue; }
        let held = u32(m.w) == 1u;
        let r = min(hh, 0.5 * (x1 - x0));
        let mid = vec2<f32>(0.5 * (x0 + x1), cy);
        let half_size = vec2<f32>(0.5 * (x1 - x0), hh);
        let q = abs(vec2<f32>(x, y) - mid) - half_size + vec2<f32>(r, r);
        let sd = length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
        let hue = octave_hue(note);
        if (held) {
            color = over(color, mix(hue, vec3<f32>(1.0), 0.5), exp(-max(sd, 0.0) / (2.0 * k)) * 0.45 * fade);
            color = over(color, vec3<f32>(1.0), clamp(0.5 - sd, 0.0, 1.0) * fade);
        } else {
            color = over(color, mix(hue, vec3<f32>(1.0), 0.3), clamp(0.5 - sd, 0.0, 1.0) * 0.9 * fade);
        }
    }
    return color;
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let x = frag.x;
    let y = frag.y;
    let k = max(p.scale, 1.0);
    let bin = column_bin(x);
    // The overview keeps strips along the bottom, from the top: the
    // waveform, a dot at every minute, then the phrase bar.
    var bar_h = 0.0;
    var dots_h = 0.0;
    if (p.mode == 1u) {
        bar_h = select(0.0, 6.0 * k, p.phrase_count > 0u);
        dots_h = select(0.0, 6.0 * k, p.minute_bins > 0.0);
        // Too short to hold the strips under a waveform at least as tall
        // (drawn at a placeholder size): the waveform alone, never only the
        // strips. The 2-Deck overview, above its beat strip, is about 3x.
        if (p.size.y < 2.0 * (bar_h + dots_h)) {
            bar_h = 0.0;
            dots_h = 0.0;
        }
    }
    let wave_h = p.size.y - bar_h - dots_h;
    let half_h = wave_h * 0.5;
    // Pixels from the line the waveform grows from, and the tallest a peak
    // can reach: the centre line, or for a half waveform the bottom edge.
    var d = abs(y - half_h) - 0.5;
    var span = half_h - 1.0;
    // Pixels from the nearer edge marks hang from: both, or only the top.
    var edge_dist = half_h - d;
    if (p.half == 1u) {
        d = select(1e6, wave_h - 0.5 - y, y < wave_h);
        span = wave_h - 2.0;
        edge_dist = y;
    }
    // Headroom on the large waveforms (not a live deck's own looks).
    if (p.mode == 0u && p.live == 0u) {
        span = span * WAVE_TOP;
    }
    var color = p.background.rgb;

    // Loop region tint.
    let loop_color = select(LOOP_LILAC, LOOP_MARKING, p.loop_marking == 1u);
    if (p.loop_end_bin > p.loop_start_bin && bin >= p.loop_start_bin && bin <= p.loop_end_bin) {
        color = over(color, loop_color, 0.16);
    }

    let has_track = p.num_bins > 0u && bin >= 0.0 && bin < f32(p.num_bins);
    // Where the beat grid shows: over the track, and on a live deck on past
    // the play line too.
    let in_grid = has_track || (p.live == 1u && p.num_bins > 0u && bin >= 0.0);
    // The tempo section this pixel is in: the last one starting before it.
    var sec = 0u;
    for (var i = 1u; i < p.grid_count; i = i + 1u) {
        if (bin >= grid_start(i)) { sec = i; }
    }
    let beat_len = grid_beat(sec);
    let beats_visible = p.mode == 0u && p.grid_count > 0u && beat_len / p.bins_per_pixel > 4.0 * k;

    // Beat grid behind the waveform: faint beats, amber bars.
    var beat_a = 0.0;
    var bar_a = 0.0;
    if (beats_visible && in_grid) {
        let n = round((bin - grid_start(sec)) / beat_len);
        let bx = bin_x(grid_start(sec) + n * beat_len);
        let in_bar = ((i32(n) + i32(grid_index(sec))) % 4 + 4) % 4;
        let is_bar = in_bar == 0;
        // The first section's beats run back to the start of the track.
        if (sec > 0u || grid_start(sec) + n * beat_len >= 0.0) {
            // Bar lines a little wider while the grid is edited.
            let a = line(x, bx, select(0.5, 0.9, is_bar && p.grid_edit == 1u) * k);
            if (is_bar) { bar_a = a; } else { beat_a = a; }
        }
        if (p.grid_edit == 1u) {
            color = over(color, vec3<f32>(1.0), beat_a * 0.30);
            color = over(color, LOOP_LILAC, bar_a * 0.70);
        } else {
            color = over(color, vec3<f32>(1.0), beat_a * 0.10);
            color = over(color, AMBER, bar_a * 0.30);
        }
    }

    // Faint centre line, so silence still reads as a track (not where the
    // waveform is hidden, under the Notes view).
    if (has_track && p.trace_alpha > 0.0) {
        color = over(color, vec3<f32>(1.0), fill(0.5 * k, d) * 0.12);
    }

    // The waveform; fainter under lanes of marks.
    let under_wave = color;
    if (has_track) {
        let cols = columns(bin);
        let stems = p.style == 4u && p.stems.w > 0.5;
        // Follow EQ: the waveform as analysed stays behind as a faint grey
        // outline, so a turned-down band shows where it comes back.
        if (eq_on() && !(stems && p.stem_layout.x > 0.5)) {
            let ga = fill(eq_outline(cols.a0) * span, d);
            let gb = fill(eq_outline(cols.b0) * span, d);
            color = over(color, EQ_OUTLINE, mix(ga, gb, cols.t) * EQ_OUTLINE_ALPHA);
        }
        if (stems) {
            // Each stem's levels per column too, blended like the others.
            let ha = stems_range(cols.start, cols.start + cols.width);
            let hb = stems_range(cols.start + cols.width, cols.start + 2.0 * cols.width);
            if (p.stem_layout.x > 0.5) {
                color = mix(stem_lanes(color, ha, y, wave_h), stem_lanes(color, hb, y, wave_h), cols.t);
            } else {
                // The track's own shape, cut into the stems' layers.
                let ta = shape(cols.a) * span;
                let tb = shape(cols.b) * span;
                color = mix(stem_layers(color, ha, -1.0, ta, d), stem_layers(color, hb, -1.0, tb, d), cols.t);
            }
        } else {
            let summary = mix(wave(color, cols.a, cols.ink_a, d, span), wave(color, cols.b, cols.ink_b, d, span), cols.t);
            // Zoomed right in, the real wave takes over from the summary.
            var real = summary;
            let k_detail = select(0.0, close_zoom(), p.detail > 0.5 && p.style != 1u);
            if (k_detail > 0.0) {
                let mm = detail_at(x);
                if (mm.x <= mm.y) {
                    real = detail_wave(color, cols.a, cols.ink_a, x, half_h - y, d, span * eq_level(cols.a0), mm);
                    // Between pixels: blended with the next column's picture,
                    // as the summary is.
                    let mb = detail_at(x + 1.0);
                    if (cols.t > 0.0 && mb.x <= mb.y) {
                        let rb = detail_wave(color, cols.b, cols.ink_b, x + 1.0, half_h - y, d, span * eq_level(cols.b0), mb);
                        real = mix(real, rb, cols.t);
                    }
                }
            }
            color = mix(summary, real, k_detail);
        }
    }

    color = mix(under_wave, color, p.trace_alpha);

    // Vocals › Bar: a cyan bar along the bottom of the large waveform
    // where someone sings, where the lyrics run when they show instead, so
    // the waveform keeps its own colours.
    if (has_track && p.mode == 0u && p.vocal.w > 0.5 && p.style != 2u) {
        let bar = 4.0 * k;
        let from_bottom = p.size.y - y;
        if (from_bottom < bar + 0.5) {
            let v = vocal_at(bin);
            if (v > 0.0) {
                color = over(color, VOCAL_CYAN, 0.9 * v * clamp(bar - from_bottom + 0.5, 0.0, 1.0));
            }
        }
    }

    // The Notes view: two octaves of rows, each octave a band fading from
    // its C up, in its own colour, and each note a capsule tinted by its
    // octave; held notes white and glowing.
    if (p.lane_count > 0u && p.look.z > 0.5) {
        color = note_view(color, x, y, k, wave_h);
    } else if (p.lane_count > 0u) {
    // Lanes of marks (a live deck's notes or drum hits), in rows from the
    // bottom: tinted rows, then each mark on this pixel's row.
        let lh = wave_h / f32(p.lane_count);
        let row = u32(clamp(floor((wave_h - y) / lh), 0.0, f32(p.lane_count - 1u)));
        let top = wave_h - (f32(row) + 1.0) * lh;
        if (((p.lane_tint[row / 32u] >> (row % 32u)) & 1u) == 1u) {
            color = over(color, p.lit_color.rgb, 0.08);
        }
        // A pixel's gap between rows, where they are tall enough.
        let gap = select(0.0, 0.5 * k, lh > 4.0 * k);
        let y0 = top + gap;
        let y1 = top + lh - gap;
        if (y >= y0 && y <= y1) {
            for (var i = 0u; i < p.mark_count; i = i + 1u) {
                let m = p.marks[i];
                if (u32(m.z) != row) { continue; }
                let x0 = bin_x(m.x);
                let x1 = max(bin_x(m.y), x0 + 2.0 * k);
                if (x < x0 || x > x1) { continue; }
                // A knob's level: a line from one value to the other.
                if (m.w >= 8.0) {
                    let packed = u32(m.w - 8.0);
                    let hue = packed / 1048576u;
                    let code = packed % 1048576u;
                    let v0 = f32(code / 1024u) / 1023.0;
                    let v1 = f32(code % 1024u) / 1023.0;
                    // Colour 0 is the marks' colour; 1 to 8 a colour each,
                    // for lines sharing one lane.
                    var ink = p.mark_color.rgb;
                    if (hue > 0u) {
                        ink = LEVEL_COLORS[min(hue, 8u) - 1u];
                    }
                    let span = max(bin_x(m.y) - x0, 1.0);
                    // Half open, so neighbours don't draw their shared pixel twice.
                    if (x >= x0 + span) { continue; }
                    let v = mix(v0, v1, clamp((x - x0) / span, 0.0, 1.0));
                    let pad = min(1.5 * k, 0.2 * (y1 - y0));
                    let ly = y1 - pad - v * (y1 - y0 - 2.0 * pad);
                    let slope = (v1 - v0) * (y1 - y0 - 2.0 * pad) / span;
                    let dist = abs(y - ly) / sqrt(1.0 + slope * slope);
                    color = over(color, ink, clamp(1.25 * k - dist, 0.0, 1.0));
                    continue;
                }
                let edge = min(min(x - x0, x1 - x), min(y - y0, y1 - y));
                let outline = edge < 1.25 * k;
                let kind = u32(m.w);
                if (kind == 0u) {
                    color = over(color, p.mark_color.rgb, 0.85);
                } else if (kind == 1u) {
                    color = over(color, mix(p.mark_color.rgb, vec3<f32>(1.0), 0.35), 1.0);
                    if (outline) { color = over(color, p.lit_color.rgb, 1.0); }
                } else if (kind == 2u) {
                    if (outline) { color = over(color, p.mark_color.rgb, 0.9); }
                } else if (kind == 3u) {
                    color = over(color, p.lit_color.rgb, 0.85);
                } else if (outline) {
                    color = over(color, p.lit_color.rgb, 0.9);
                }
            }
        }
    }

    // A live instrument deck's scope, right of the play line where nothing
    // has played yet: an open line on the waveform's centre line, tapered
    // to it at both ends.
    if (p.mode == 0u && p.live == 1u && p.look.y > 1.5) {
        color = scope_line(color, x, y, k, wave_h, span);
    }

    // Beat ticks along the top and bottom edges, over the waveform. While
    // the grid is edited, its lines run through the waveform as well, bars
    // in lilac.
    if (beats_visible && in_grid) {
        let edge = edge_dist;
        let tick = clamp(6.0 * k - edge + 0.5, 0.0, 1.0);
        let editing = p.grid_edit == 1u;
        let bar_color = select(AMBER, LOOP_LILAC, editing);
        if (editing) {
            color = over(color, vec3<f32>(1.0), beat_a * 0.35);
            color = over(color, LOOP_LILAC, bar_a * 0.75);
        }
        color = over(color, vec3<f32>(0.85), beat_a * tick * 0.8);
        color = over(color, bar_color, bar_a * clamp(10.0 * k - edge + 0.5, 0.0, 1.0));
        color = over(color, vec3<f32>(1.0), bar_number(x, y, k, sec) * 0.85);
    }

    // Phrases (overview): a bar along the bottom in each phrase's colour.
    // Each phrase starts exactly on its bar; the gap before the next one is
    // taken from the end of the phrase, so starts line up with cues and grid.
    if (p.phrase_count > 0u && has_track && bar_h > 0.0) {
        let ph = phrase_at(bin);
        // How much of this pixel the gap before its phrase or before the
        // next one covers (the first phrase's start, the track's, has none).
        var edge = 0.0;
        if (ph > 0) {
            let i = u32(ph);
            edge = gap_before(x, bin_x(p.phrase_start[i / 4u][i % 4u]), 2.0 * k);
        }
        let next = u32(ph + 1);
        if (next < p.phrase_count) {
            edge = max(edge, gap_before(x, bin_x(p.phrase_start[next / 4u][next % 4u]), 2.0 * k));
        }
        let from_bottom = p.size.y - y;
        if (ph >= 0 && from_bottom <= bar_h + 0.5) {
            let i = u32(ph);
            let c = phrase_color(p.phrase_kind[i / 4u][i % 4u]);
            let a = clamp(bar_h - from_bottom + 0.5, 0.0, 1.0);
            color = over(color, c, a * 0.9 * (1.0 - edge));
        }
    }

    // Phrases (scrolling): a flag at each start, a line in the phrase's
    // colour down the waveform and its name in a tab just under the bar
    // numbers, clear of the hotcue flags at the top and the lyrics at the
    // foot. Where the waveform is too short for tabs, the lines alone.
    if (p.mode == 0u && p.phrase_count > 0u) {
        let tab_top = 15.0 * k;
        let tab_h = 13.0 * k;
        let tabs = p.size.y >= 40.0 * k;
        let s = p.digit.w / (8.0 * k);
        for (var i = 0u; i < p.phrase_count; i = i + 1u) {
            let sx = bin_x(p.phrase_start[i / 4u][i % 4u]);
            if (x < sx - 2.0 * k || x > sx + 120.0 * k) { continue; }
            let kind = min(p.phrase_kind[i / 4u][i % 4u], 6u);
            let c = phrase_color(kind);
            color = over(color, c, line(x, sx, 0.75 * k) * 0.9);
            if (tabs && y >= tab_top && y <= tab_top + tab_h) {
                let text_w = p.word_width[kind / 4u][kind % 4u] / s;
                // A tempo label that joined the flag: a dot, then its BPM.
                let tempo = p.phrase_tempo[i / 4u][i % 4u];
                var tempo_w = 0.0;
                if (tempo != 0u) {
                    tempo_w = 8.0 * k + tempo_width(tempo, k);
                }
                let tab_w = text_w + tempo_w + 8.0 * k;
                // A key change at the phrase: a chip in the key's colour
                // just after the tab.
                let key = p.phrase_key[i / 4u][i % 4u];
                if (key != 0u) {
                    color = key_chip(color, x, y, k, key, sx + tab_w + 2.0 * k, tab_top);
                }
                // How much of this pixel the tab covers. Its sides are
                // smoothed like the lines, so the tab glides with the name
                // in it: cut at whole pixels, its edges stepped while the
                // name moved smoothly, and the name seemed to wobble.
                let cover = clamp(min(x + 0.5, sx + tab_w) - max(x - 0.5, sx), 0.0, 1.0);
                if (cover > 0.0) {
                    color = over(color, c, 0.92 * cover);
                    // Dark letters on the light colours, white on the others.
                    let lum = dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
                    let ink = select(vec3<f32>(1.0), vec3<f32>(0.08, 0.07, 0.16), lum > 0.55);
                    color = over(color, ink, phrase_name(x, y, k, kind, sx + 4.0 * k, tab_top + 2.5 * k));
                    if (tempo != 0u) {
                        let after = sx + 4.0 * k + text_w;
                        let mid = clamp(0.9 * k - length(vec2<f32>(x - (after + 4.0 * k), y - (tab_top + 6.5 * k))) + 0.5, 0.0, 1.0);
                        let digits = tempo_text(x, y, k, tempo, after + 8.0 * k, tab_top + 2.5 * k);
                        color = over(color, ink, max(mid, digits));
                    }
                }
            }
        }
        // A live deck shows the leading deck's phrases: a thin strip along
        // the top as well, so the coming one shows ahead of the play line.
        if (p.live == 1u && y < 3.0 * k) {
            let ph = phrase_at(bin);
            if (ph >= 0) {
                let i = u32(ph);
                var edge = 0.0;
                let next = i + 1u;
                if (next < p.phrase_count) {
                    edge = gap_before(x, bin_x(p.phrase_start[next / 4u][next % 4u]), 2.0 * k);
                }
                let c = phrase_color(p.phrase_kind[i / 4u][i % 4u]);
                color = over(color, c, 0.9 * (1.0 - edge));
            }
        }
    }

    // Tempo labels (scrolling): where the tempo changes, a faint line and
    // the BPM in a grey tab at the phrase flags' height. One at a phrase
    // start is in its flag instead.
    if (p.mode == 0u && p.tempo_count.x > 0u) {
        let tab_top = 15.0 * k;
        let tab_h = 13.0 * k;
        let tabs = p.size.y >= 40.0 * k;
        for (var i = 0u; i < min(p.tempo_count.x, 16u); i = i + 1u) {
            let sx = bin_x(p.tempo_at[i / 4u][i % 4u]);
            if (x < sx - 2.0 * k || x > sx + 60.0 * k) { continue; }
            color = over(color, TEMPO_GREY, line(x, sx, 0.75 * k) * 0.6);
            if (tabs && y >= tab_top && y <= tab_top + tab_h) {
                let value = p.tempo_value[i / 4u][i % 4u];
                let tab_w = tempo_width(value, k) + 8.0 * k;
                let cover = clamp(min(x + 0.5, sx + tab_w) - max(x - 0.5, sx), 0.0, 1.0);
                if (cover > 0.0) {
                    color = over(color, TEMPO_GREY, 0.92 * cover);
                    color = over(color, vec3<f32>(1.0), tempo_text(x, y, k, value, sx + 4.0 * k, tab_top + 2.5 * k));
                }
            }
        }
    }

    // Key labels (scrolling) away from any phrase start: a faint line in
    // the key's colour and the key on a chip at the flags' height.
    if (p.mode == 0u && p.key_count.x > 0u) {
        let tab_top = 15.0 * k;
        let tab_h = 13.0 * k;
        let tabs = p.size.y >= 40.0 * k;
        for (var i = 0u; i < min(p.key_count.x, 16u); i = i + 1u) {
            let sx = bin_x(p.key_at[i / 4u][i % 4u]);
            if (x < sx - 2.0 * k || x > sx + 60.0 * k) { continue; }
            let value = p.key_value[i / 4u][i % 4u];
            color = over(color, key_color(value), line(x, sx, 0.75 * k) * 0.7);
            if (tabs && y >= tab_top && y <= tab_top + tab_h) {
                color = key_chip(color, x, y, k, value, sx, tab_top);
            }
        }
    }

    // Key labels (overview): the key along the top, starting at the change,
    // on a dark backing; a short tick in its colour where there's no room.
    if (p.mode == 1u && p.key_count.x > 0u) {
        // Text 7 points tall where the overview has room.
        let t = 7.0 / 8.0 * k;
        let text = p.size.y >= 24.0 * k;
        for (var i = 0u; i < min(p.key_count.x, 16u); i = i + 1u) {
            let sx = bin_x(p.key_at[i / 4u][i % 4u]);
            if (x < sx - 2.0 * k || x > sx + 40.0 * k) { continue; }
            let value = p.key_value[i / 4u][i % 4u];
            let c = key_color(value);
            if (!text && y < 4.0 * k) {
                color = over(color, c, line(x, sx, 0.75 * k));
            }
            if (text && y < 9.0 * t) {
                let left = sx + 1.0 * k;
                let w = key_width(value, t);
                let back = clamp(min(x + 0.5, left + w + 1.5 * k) - max(x - 0.5, left - 1.0 * k), 0.0, 1.0);
                color = over(color, vec3<f32>(0.0), 0.55 * back);
                color = over(color, c, key_text(x, y, t, value, left, 0.5 * k));
            }
        }
    }

    // Tempo labels (overview): a short light tick down from the top.
    if (p.mode == 1u && p.tempo_count.x > 0u && y < 4.0 * k) {
        for (var i = 0u; i < min(p.tempo_count.x, 16u); i = i + 1u) {
            let sx = bin_x(p.tempo_at[i / 4u][i % 4u]);
            color = over(color, vec3<f32>(0.85), line(x, sx, 0.75 * k) * 0.9);
        }
    }

    // Loop edges.
    if (p.loop_end_bin > p.loop_start_bin) {
        // No end edge while marking: the play position is the end.
        let end = select(line(x, bin_x(p.loop_end_bin), 0.75 * k), 0.0, p.loop_marking == 1u);
        let a = max(line(x, bin_x(p.loop_start_bin), 0.75 * k), end);
        color = over(color, loop_color, a * 0.9);
    }

    if (p.mode == 1u) {
        // Overview: darken what has been played (Mono colours it instead).
        if (bin < p.play_bin && p.style != 2u) {
            color = color * 0.45;
        }
        // A dot at every minute, between the waveform and the phrase bar,
        // undimmed so they read the same either side of the play position.
        if (dots_h > 0.0) {
            let m = round(bin / p.minute_bins);
            if (m >= 1.0 && m * p.minute_bins < f32(p.num_bins)) {
                let c = vec2<f32>(bin_x(m * p.minute_bins), wave_h + dots_h * 0.5);
                let r = 1.5 * k;
                let dot = clamp(r + 0.5 - length(vec2<f32>(x, y) - c), 0.0, 1.0);
                color = over(color, vec3<f32>(1.0), dot * 0.7);
            }
        }
    }

    // Cue point: a line with flags at both edges (of the waveform, clear of
    // the overview's dots and phrase bar).
    if (p.cue_bin >= 0.0 && y < wave_h && p.style != 2u) {
        let cx = bin_x(p.cue_bin);
        let edge = edge_dist;
        let flag = clamp(5.0 * k - abs(x - cx) - edge * 0.8 + 0.5, 0.0, 1.0);
        color = over(color, CUE_ORANGE, max(line(x, cx, 0.5 * k) * 0.8, flag));
    }

    // Memory cues and saved loops, under the hot cues: a thin line in the
    // cue's colour with a small triangle standing on the bottom edge (as
    // the track list's mini waveforms mark them), and a saved loop's span
    // as a band along the bottom.
    if (p.style != 2u && y < wave_h) {
        for (var i = 0u; i < min(p.memory_count.x, 16u); i = i + 1u) {
            let m = p.memory[i];
            let packed = u32(m.z);
            let c = vec3<f32>(
                f32((packed >> 16u) & 255u),
                f32((packed >> 8u) & 255u),
                f32(packed & 255u),
            ) / 255.0;
            let mx = bin_x(m.x);
            if (m.y > m.x) {
                let ex = bin_x(m.y);
                let band = clamp(min(x - mx, ex - x) + 0.5, 0.0, 1.0)
                    * select(0.0, 1.0, y >= wave_h - 3.0 * k);
                color = over(color, c, band * 0.55);
                color = over(color, c, line(x, ex, 0.5 * k) * 0.5);
            }
            // The triangle: 7 wide, 5 tall, its point up.
            let up = wave_h - y;
            let tri = clamp(3.5 * k - abs(x - mx) - up * 0.7 + 0.5, 0.0, 1.0);
            let a = max(line(x, mx, 0.5 * k) * 0.6, select(0.0, tri, up < 5.0 * k));
            color = over(color, c, a);
        }
    }

    // Hotcues: a coloured line with a flag at the top.
    for (var h = 0; h < 16; h = h + 1) {
        let pos = p.hotcues[h / 4][h % 4];
        if (pos >= 0.0 && y < wave_h && p.style != 2u) {
            let hx = bin_x(pos);
            let in_flag = x >= hx - 0.5 && x <= hx + 7.0 * k && y <= 7.0 * k;
            let a = max(line(x, hx, 0.5 * k), select(0.0, 1.0, in_flag));
            // Hot cues 9-16 take 1-8's colors, as on the pads.
            color = over(color, HOTCUE_COLORS[h % 8], a * 0.95);
        }
    }

    // Slip: the silent playhead, a dashed lilac line where the track will
    // carry on from when the trick ends.
    if (p.slip_bin >= 0.0) {
        let dash = select(0.0, 1.0, fract(y / (6.0 * k)) < 0.6);
        color = over(color, vec3<f32>(0.71, 0.61, 1.0), line(x, bin_x(p.slip_bin), 1.0 * k) * dash);
    }

    // Play position.
    if (p.mode == 1u) {
        color = over(color, vec3<f32>(1.0), line(x, bin_x(p.play_bin), 0.75 * k));
    } else {
        let cx = p.size.x * p.needle;
        // White with a soft shadow either side, readable over any colour.
        color = over(color, vec3<f32>(0.0), clamp(1.0 - (abs(x - cx) - k) / (3.0 * k), 0.0, 1.0) * 0.35);
        color = over(color, vec3<f32>(1.0), line(x, cx, 1.0 * k));
    }

    return vec4<f32>(color, 1.0);
}
