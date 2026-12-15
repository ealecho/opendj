//! The views a mapping's light can `draw` on a pixel screen: what the app
//! shows of a deck, its effects or the library, laid out for any size from
//! a 128 x 64 strip to a 960 x 160 bar.

use crate::canvas::{Frame, Rgb};

/// A view a light row names in `draw`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    /// The deck: cover, title, artist, BPM, key, time and the track's
    /// overview with cue marks.
    Deck,
    /// A round screen in a jog wheel: the cover turning like a record, a
    /// ring for the way through the track, cue marks.
    Jog,
    /// The waveform scrolling past the play position.
    Waveform,
    /// The effect unit's knobs.
    Fx,
    /// The instrument's macro page.
    Macros,
    /// The library list under the browse cursor.
    Browser,
}

impl View {
    pub const NAMES: &'static [&'static str] =
        &["deck", "jog", "waveform", "fx", "macros", "browser"];

    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "deck" => View::Deck,
            "jog" => View::Jog,
            "waveform" => View::Waveform,
            "fx" => View::Fx,
            "macros" => View::Macros,
            "browser" => View::Browser,
            _ => return None,
        })
    }
}

/// Colours, from the skin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Theme {
    pub background: Rgb,
    pub panel: Rgb,
    pub text: Rgb,
    pub dim: Rgb,
    pub accent: Rgb,
    /// The waveform's lows, mids and highs.
    pub bands: [Rgb; 3],
}

impl Default for Theme {
    /// openDJ's own: dark panels, Electric Lilac.
    fn default() -> Self {
        Self {
            background: [0x10, 0x11, 0x12],
            panel: [0x16, 0x18, 0x19],
            text: [0xF2, 0xF2, 0xF5],
            dim: [0x8A, 0x8A, 0x92],
            accent: [0xB6, 0x9C, 0xFF],
            bands: [[0x4A, 0x6C, 0xF7], [0xB6, 0x9C, 0xFF], [0xF2, 0xF2, 0xF5]],
        }
    }
}

/// One deck, as the views show it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Deck {
    pub number: u8,
    pub loaded: bool,
    pub title: String,
    pub artist: String,
    pub bpm: f64,
    pub key: String,
    /// The way through the track, 0 to 1.
    pub position: f64,
    /// Seconds.
    pub duration: f64,
    pub playing: bool,
    /// Slices of the track's waveform, `rate` a second: the peak of the low,
    /// mid and high bands and the whole signal, 0 to 255.
    pub waveform: Vec<[u8; 4]>,
    pub rate: f64,
    pub cover: Option<Frame>,
    /// Hot cues: where (0 to 1) and their colour.
    pub cues: Vec<(f64, Rgb)>,
}

/// A knob on the effects or macros view.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Knob {
    pub name: String,
    /// 0 to 1.
    pub value: f64,
    /// Its value as the app writes it ("12.5 kHz"); empty for a percent.
    pub text: String,
}

/// Everything the views read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub deck: Deck,
    /// The effect unit's or the instrument's name.
    pub heading: String,
    pub knobs: Vec<Knob>,
    /// The macro page's colour.
    pub page_color: Option<Rgb>,
    /// The library list around the cursor, and which line it is on.
    pub lines: Vec<String>,
    pub cursor: usize,
}

/// Draws `view` of `state` on a `width` x `height` screen.
pub fn render(view: View, state: &State, width: usize, height: usize, theme: &Theme) -> Frame {
    let mut f = Frame::new(width, height, theme.background);
    match view {
        View::Deck => deck(&mut f, &state.deck, theme),
        View::Jog => jog(&mut f, &state.deck, theme),
        View::Waveform => scrolling(&mut f, &state.deck, theme, 0, height as i64),
        View::Fx => knobs(&mut f, state, theme, theme.accent),
        View::Macros => knobs(
            &mut f,
            state,
            theme,
            state.page_color.unwrap_or(theme.accent),
        ),
        View::Browser => browser(&mut f, state, theme),
    }
    f
}

/// Type sizes from the screen's height: small screens still read.
fn sizes(f: &Frame) -> (f32, f32, f32) {
    let h = f.height.min(f.width * 2 / 3).max(32) as f32;
    let big = (h * 0.12).clamp(10.0, 40.0);
    (big, big * 0.78, big * 0.62)
}

fn time(seconds: f64) -> String {
    let s = seconds.max(0.0).round() as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

fn bpm_text(bpm: f64) -> String {
    if bpm <= 0.0 {
        "—".into()
    } else if (bpm - bpm.round()).abs() < 0.05 {
        format!("{:.0}", bpm)
    } else {
        format!("{:.1}", bpm)
    }
}

fn deck(f: &mut Frame, d: &Deck, t: &Theme) {
    let (w, h) = (f.width as f64, f.height as f64);
    let (big, mid, small) = sizes(f);
    let pad = (h * 0.04).clamp(3.0, 12.0);
    // Top line: deck number, BPM on the right.
    let top = pad + big as f64;
    let label = format!("DECK {}", d.number);
    let chip = f.text(&label, pad, top - 2.0, small, t.accent, w / 3.0);
    let bpm = bpm_text(d.bpm);
    let bpm_w = f.text(&bpm, -1000.0, -1000.0, big, t.text, w);
    f.text(&bpm, w - pad - bpm_w, top, big, t.text, w);
    let _ = chip;
    if !d.loaded {
        f.text("No track", pad, h / 2.0, mid, t.dim, w - 2.0 * pad);
        return;
    }
    // Cover on the left of the middle, title and artist beside it.
    let strip = (h * 0.22).max(12.0);
    let body_top = top + pad;
    let body_h = (h - body_top - strip - 2.0 * pad).max(0.0);
    let mut text_x = pad;
    if let Some(cover) = &d.cover {
        let s = body_h.min(w * 0.4);
        if s >= 16.0 {
            f.image(cover, pad as i64, body_top as i64, s as i64, s as i64);
            text_x = pad * 2.0 + s;
        }
    }
    let text_w = w - text_x - pad;
    f.text(&d.title, text_x, body_top + big as f64, big, t.text, text_w);
    f.text(
        &d.artist,
        text_x,
        body_top + big as f64 + mid as f64 * 1.3,
        mid,
        t.dim,
        text_w,
    );
    // Key and time left.
    let line = body_top + body_h;
    let left = format!("-{}", time(d.duration * (1.0 - d.position)));
    let kw = f.text(&d.key, text_x, line, mid, t.accent, text_w / 2.0);
    let lw = f.text(&left, -1000.0, -1000.0, mid, t.text, w);
    if text_x + kw + lw + pad < w {
        f.text(&left, w - pad - lw, line, mid, t.text, w);
    }
    // The track's overview, with the play position and cues.
    let y = (h - strip - pad) as i64;
    overview(f, d, t, pad as i64, y, (w - 2.0 * pad) as i64, strip as i64);
}

/// The whole track in a strip, played part dimmed.
#[allow(clippy::too_many_arguments)]
fn overview(f: &mut Frame, d: &Deck, t: &Theme, x: i64, y: i64, w: i64, h: i64) {
    f.fill(x, y, w, h, t.panel);
    if d.waveform.is_empty() || w <= 0 {
        return;
    }
    let mid = y + h / 2;
    let played = (d.position.clamp(0.0, 1.0) * w as f64) as i64;
    for col in 0..w {
        let from = col as usize * d.waveform.len() / w as usize;
        let to = (((col + 1) as usize * d.waveform.len()) / w as usize).max(from + 1);
        let s = d.waveform[from..to.min(d.waveform.len())]
            .iter()
            .fold([0u8; 4], |a, b| {
                [
                    a[0].max(b[0]),
                    a[1].max(b[1]),
                    a[2].max(b[2]),
                    a[3].max(b[3]),
                ]
            });
        let alpha = if col < played { 0.45 } else { 1.0 };
        bars(f, x + col, mid, h / 2, s, t, alpha);
    }
    for (at, c) in &d.cues {
        let cx = x + (at.clamp(0.0, 1.0) * w as f64) as i64;
        f.fill(cx, y, 1, h, *c);
        f.fill(cx - 1, y, 3, 3, *c);
    }
    f.fill(x + played, y - 1, 2, h + 2, t.text);
}

/// One column of waveform around `mid`: lows outermost, highs inside.
fn bars(f: &mut Frame, x: i64, mid: i64, half: i64, s: [u8; 4], t: &Theme, alpha: f32) {
    for (band, value) in [(0usize, s[0]), (1, s[1]), (2, s[2])] {
        let len = (value as f64 / 255.0 * half as f64).round() as i64;
        for dy in -len..=len {
            f.blend(x, mid + dy, t.bands[band], alpha);
        }
    }
}

/// The waveform around the play position, about eight seconds across.
fn scrolling(f: &mut Frame, d: &Deck, t: &Theme, y: i64, h: i64) {
    let w = f.width as i64;
    let mid = y + h / 2;
    if d.waveform.is_empty() || d.rate <= 0.0 {
        f.fill(0, mid, w, 1, t.dim);
        return;
    }
    let now = d.position * d.duration * d.rate;
    let across = 8.0 * d.rate;
    for col in 0..w {
        let at = now + (col as f64 / w as f64 - 0.5) * across;
        if at < 0.0 || at as usize >= d.waveform.len() {
            continue;
        }
        let alpha = if (col as f64) < w as f64 / 2.0 {
            0.55
        } else {
            1.0
        };
        bars(f, col, mid, h / 2 - 1, d.waveform[at as usize], t, alpha);
    }
    for (at, c) in &d.cues {
        let col = ((at * d.duration * d.rate - now) / across + 0.5) * w as f64;
        if (0.0..w as f64).contains(&col) {
            f.fill(col as i64, y, 2, h, *c);
        }
    }
    f.fill(w / 2 - 1, y, 2, h, t.text);
}

fn jog(f: &mut Frame, d: &Deck, t: &Theme) {
    let (w, h) = (f.width as f64, f.height as f64);
    let (big, mid, _) = sizes(f);
    let (cx, cy) = (w / 2.0, h / 2.0);
    let r = w.min(h) / 2.0 - 1.0;
    let band = (r * 0.08).max(3.0);
    f.ring(cx, cy, r - band, r, d.position, t.accent, t.panel);
    for (at, c) in &d.cues {
        f.tick(cx, cy, r - band * 2.0, r, *at, *c);
    }
    let inner = r - band * 1.6;
    // Turns as a record does, 33⅓ times a minute.
    let turn = d.position * d.duration * 33.333 / 60.0;
    match &d.cover {
        Some(cover) if d.loaded => f.disc(cover, cx, cy, inner, turn),
        _ => {
            f.ring(cx, cy, 0.0, inner, 0.0, t.panel, t.panel);
            f.tick(cx, cy, inner * 0.2, inner, turn, t.dim);
        }
    }
    // BPM and time left across the middle, on a band so they read over art.
    let label = bpm_text(d.bpm);
    let bw = f.text(&label, -1000.0, -1000.0, big, t.text, w);
    f.fill(
        (cx - bw / 2.0 - 4.0) as i64,
        (cy - big as f64 * 0.9) as i64,
        (bw + 8.0) as i64,
        (big as f64 * 1.1) as i64,
        t.background,
    );
    f.text(&label, cx - bw / 2.0, cy, big, t.text, w);
    if d.loaded {
        let left = format!("-{}", time(d.duration * (1.0 - d.position)));
        let lw = f.text(&left, -1000.0, -1000.0, mid, t.text, w);
        let y = cy + mid as f64 * 1.5;
        f.fill(
            (cx - lw / 2.0 - 3.0) as i64,
            (y - mid as f64 * 0.95) as i64,
            (lw + 6.0) as i64,
            (mid as f64 * 1.2) as i64,
            t.background,
        );
        f.text(&left, cx - lw / 2.0, y, mid, t.dim, w);
    }
}

fn knobs(f: &mut Frame, s: &State, t: &Theme, colour: Rgb) {
    let (w, h) = (f.width as f64, f.height as f64);
    let (big, mid, small) = sizes(f);
    let pad = (h * 0.04).clamp(3.0, 10.0);
    f.text(
        &s.heading,
        pad,
        pad + big as f64,
        big,
        colour,
        w - 2.0 * pad,
    );
    let n = s.knobs.len().clamp(1, 8);
    // One row on wide screens, two rows of four otherwise.
    let (cols, rows) = if w / h >= 3.0 || n <= 4 {
        (n, 1)
    } else {
        (n.div_ceil(2), 2)
    };
    let top = pad * 2.0 + big as f64;
    let cell_w = (w - pad) / cols as f64;
    let cell_h = (h - top) / rows as f64;
    for (i, k) in s.knobs.iter().take(8).enumerate() {
        let (c, r) = (i % cols, i / cols);
        let x = pad / 2.0 + c as f64 * cell_w;
        let y = top + r as f64 * cell_h;
        let rad = (cell_w.min(cell_h - mid as f64 * 2.6) / 2.0 - 4.0).max(4.0);
        let (kx, ky) = (x + cell_w / 2.0, y + rad + 2.0);
        f.ring(
            kx,
            ky,
            rad * 0.72,
            rad,
            k.value.clamp(0.0, 1.0),
            colour,
            t.panel,
        );
        let name_y = ky + rad + small as f64 * 1.3;
        let nw = f.text(&k.name, -1000.0, -1000.0, small, t.text, cell_w - 4.0);
        f.text(&k.name, kx - nw / 2.0, name_y, small, t.text, cell_w - 4.0);
        let value = if k.text.is_empty() {
            format!("{:.0}%", k.value * 100.0)
        } else {
            k.text.clone()
        };
        let vw = f.text(&value, -1000.0, -1000.0, small, t.dim, cell_w - 4.0);
        f.text(
            &value,
            kx - vw / 2.0,
            name_y + small as f64 * 1.25,
            small,
            t.dim,
            cell_w - 4.0,
        );
    }
}

fn browser(f: &mut Frame, s: &State, t: &Theme) {
    let (w, h) = (f.width as f64, f.height as f64);
    let (_, mid, _) = sizes(f);
    let line_h = mid as f64 * 1.5;
    let pad = 4.0;
    let shown = ((h - pad) / line_h).floor().max(1.0) as usize;
    // The cursor stays in view, a third of the way down where it can.
    let first = s
        .cursor
        .saturating_sub(shown / 3)
        .min(s.lines.len().saturating_sub(shown));
    for (row, (i, line)) in s
        .lines
        .iter()
        .enumerate()
        .skip(first)
        .take(shown)
        .enumerate()
    {
        let y = pad + row as f64 * line_h;
        if i == s.cursor {
            f.fill(0, y as i64, w as i64, line_h as i64, [0x8C, 0x72, 0xD9]);
        }
        let c = if i == s.cursor { [0xFF; 3] } else { t.text };
        f.text(line, pad * 2.0, y + line_h * 0.72, mid, c, w - pad * 4.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> State {
        let mut cover = Frame::new(64, 64, [0x30, 0x20, 0x60]);
        cover.fill(0, 0, 32, 32, [0xE0, 0x60, 0x40]);
        cover.fill(32, 32, 32, 32, [0x40, 0xC0, 0xA0]);
        let waveform = (0..2400)
            .map(|i| {
                let beat = ((i % 50) as f64 / 50.0 * std::f64::consts::PI).sin();
                let swell = 0.5 + 0.5 * ((i as f64) / 300.0).sin().abs();
                let v = |k: f64| (255.0 * swell * k * (0.4 + 0.6 * beat)) as u8;
                [v(0.9), v(0.6), v(0.35), v(1.0)]
            })
            .collect();
        State {
            deck: Deck {
                number: 1,
                loaded: true,
                title: "Lilac Skies (Extended Mix)".into(),
                artist: "Open Wave".into(),
                bpm: 124.0,
                key: "8A".into(),
                position: 0.37,
                duration: 240.0,
                playing: true,
                waveform,
                rate: 10.0,
                cover: Some(cover),
                cues: vec![(0.1, [0xE0, 0x40, 0x40]), (0.5, [0x40, 0xC0, 0x60])],
            },
            heading: "Echo · Reverb".into(),
            knobs: [
                "Time", "Feedback", "Mix", "Low Cut", "Size", "Damp", "Width", "Mix",
            ]
            .iter()
            .enumerate()
            .map(|(i, n)| Knob {
                name: n.to_string(),
                value: i as f64 / 7.0,
                text: if i == 0 {
                    "1/2 beat".into()
                } else {
                    String::new()
                },
            })
            .collect(),
            page_color: Some([0x40, 0xC0, 0xA0]),
            lines: (1..=40)
                .map(|i| format!("Track {i} — Artist {i}"))
                .collect(),
            cursor: 12,
        }
    }

    /// Writes a view as a PNG when `OPENDJ_SCREENS_PNG` names a folder.
    fn save(name: &str, f: &Frame) {
        let Ok(dir) = std::env::var("OPENDJ_SCREENS_PNG") else {
            return;
        };
        let file = std::fs::File::create(format!("{dir}/{name}.png")).unwrap();
        let mut e = png::Encoder::new(file, f.width as u32, f.height as u32);
        e.set_color(png::ColorType::Rgb);
        let mut w = e.write_header().unwrap();
        w.write_image_data(&f.pixels.concat()).unwrap();
    }

    #[test]
    fn every_view_draws_at_every_size() {
        let s = sample();
        let t = Theme::default();
        for &(w, h) in &[
            (320usize, 240usize),
            (480, 272),
            (960, 160),
            (240, 240),
            (128, 64),
        ] {
            for name in View::NAMES {
                let view = View::parse(name).unwrap();
                let f = render(view, &s, w, h, &t);
                assert_eq!(f.pixels.len(), w * h);
                let drawn = f.pixels.iter().filter(|p| **p != t.background).count();
                assert!(drawn > w * h / 50, "{name} at {w}x{h} drew {drawn} pixels");
                save(&format!("{name}-{w}x{h}"), &f);
            }
        }
    }

    #[test]
    fn the_deck_view_moves_with_the_track() {
        let mut s = sample();
        let t = Theme::default();
        let a = render(View::Deck, &s, 320, 240, &t);
        s.deck.position = 0.38;
        let b = render(View::Deck, &s, 320, 240, &t);
        let changed = b.changed_since(Some(&a)).unwrap();
        // The overview's playhead (and the time) moved, not the cover.
        assert!(changed.w < 320 || changed.h < 240, "{changed:?}");
        s.deck.loaded = false;
        let empty = render(View::Deck, &s, 320, 240, &t);
        assert_ne!(empty, b);
    }
}
