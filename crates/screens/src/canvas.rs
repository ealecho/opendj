//! A frame of RGB pixels and what views draw on it with.

use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use std::sync::OnceLock;

pub type Rgb = [u8; 3];

/// A screen's worth of pixels, row by row from the top left.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<Rgb>,
}

/// Part of a frame: left, top, width, height.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
}

impl Frame {
    pub fn new(width: usize, height: usize, fill: Rgb) -> Self {
        Self {
            width,
            height,
            pixels: vec![fill; width * height],
        }
    }

    pub fn whole(&self) -> Rect {
        Rect {
            x: 0,
            y: 0,
            w: self.width,
            h: self.height,
        }
    }

    pub fn get(&self, x: usize, y: usize) -> Rgb {
        self.pixels[y * self.width + x]
    }

    /// The smallest rectangle holding every pixel that differs from
    /// `before`; `None` when nothing changed. A frame of another size
    /// changed everywhere.
    pub fn changed_since(&self, before: Option<&Frame>) -> Option<Rect> {
        let Some(before) = before.filter(|b| b.width == self.width && b.height == self.height)
        else {
            return Some(self.whole());
        };
        let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0, 0);
        for y in 0..self.height {
            let row = y * self.width;
            for x in 0..self.width {
                if self.pixels[row + x] != before.pixels[row + x] {
                    x0 = x0.min(x);
                    x1 = x1.max(x);
                    y0 = y0.min(y);
                    y1 = y1.max(y);
                }
            }
        }
        (x0 != usize::MAX).then(|| Rect {
            x: x0,
            y: y0,
            w: x1 - x0 + 1,
            h: y1 - y0 + 1,
        })
    }

    /// Mixes `c` into the pixel at `x`,`y` by `alpha` (0 to 1); outside
    /// the frame does nothing.
    pub fn blend(&mut self, x: i64, y: i64, c: Rgb, alpha: f32) {
        if x < 0 || y < 0 || x as usize >= self.width || y as usize >= self.height {
            return;
        }
        let a = alpha.clamp(0.0, 1.0);
        let p = &mut self.pixels[y as usize * self.width + x as usize];
        for i in 0..3 {
            p[i] = (p[i] as f32 * (1.0 - a) + c[i] as f32 * a).round() as u8;
        }
    }

    pub fn fill(&mut self, x: i64, y: i64, w: i64, h: i64, c: Rgb) {
        let x0 = x.max(0) as usize;
        let y0 = y.max(0) as usize;
        let x1 = ((x + w).max(0) as usize).min(self.width);
        let y1 = ((y + h).max(0) as usize).min(self.height);
        for yy in y0..y1 {
            for xx in x0..x1 {
                self.pixels[yy * self.width + xx] = c;
            }
        }
    }

    /// Draws `img` scaled into the box (bilinear-free: nearest pixel, fine
    /// at screen sizes).
    pub fn image(&mut self, img: &Frame, x: i64, y: i64, w: i64, h: i64) {
        if img.width == 0 || img.height == 0 || w <= 0 || h <= 0 {
            return;
        }
        for yy in 0..h {
            let sy = (yy as usize * img.height) / h as usize;
            for xx in 0..w {
                let sx = (xx as usize * img.width) / w as usize;
                self.blend(x + xx, y + yy, img.get(sx, sy), 1.0);
            }
        }
    }

    /// Draws `img` in a circle of radius `r` around `cx`,`cy`, turned by
    /// `turn` (0 to 1 of a turn), as a jog wheel shows a record's label.
    pub fn disc(&mut self, img: &Frame, cx: f64, cy: f64, r: f64, turn: f64) {
        if img.width == 0 || img.height == 0 {
            return;
        }
        let (s, c) = (turn * std::f64::consts::TAU).sin_cos();
        let r_i = r.ceil() as i64;
        for dy in -r_i..=r_i {
            for dx in -r_i..=r_i {
                let (fx, fy) = (dx as f64 + 0.5, dy as f64 + 0.5);
                let d = (fx * fx + fy * fy).sqrt();
                if d > r {
                    continue;
                }
                // Turned back into the picture's own square.
                let u = (fx * c + fy * s) / (2.0 * r) + 0.5;
                let v = (-fx * s + fy * c) / (2.0 * r) + 0.5;
                let sx = ((u * img.width as f64) as usize).min(img.width - 1);
                let sy = ((v * img.height as f64) as usize).min(img.height - 1);
                let edge = (r - d).min(1.0) as f32;
                self.blend(cx as i64 + dx, cy as i64 + dy, img.get(sx, sy), edge);
            }
        }
    }

    /// A ring between radii `inner` and `outer`, lit from 12 o'clock
    /// clockwise to `upto` (0 to 1) in `on`, the rest in `off`.
    #[allow(clippy::too_many_arguments)]
    pub fn ring(&mut self, cx: f64, cy: f64, inner: f64, outer: f64, upto: f64, on: Rgb, off: Rgb) {
        let r_i = outer.ceil() as i64;
        for dy in -r_i..=r_i {
            for dx in -r_i..=r_i {
                let (fx, fy) = (dx as f64 + 0.5, dy as f64 + 0.5);
                let d = (fx * fx + fy * fy).sqrt();
                if d < inner - 1.0 || d > outer + 1.0 {
                    continue;
                }
                let cover = ((d - inner + 1.0).min(outer + 1.0 - d)).clamp(0.0, 1.0) as f32;
                let angle = (fx.atan2(-fy) / std::f64::consts::TAU).rem_euclid(1.0);
                let c = if angle <= upto { on } else { off };
                self.blend(cx as i64 + dx, cy as i64 + dy, c, cover);
            }
        }
    }

    /// A short line from the centre outward at `at` (0 to 1 of a turn from
    /// 12 o'clock), between radii `from` and `to`.
    pub fn tick(&mut self, cx: f64, cy: f64, from: f64, to: f64, at: f64, c: Rgb) {
        let (s, co) = (at * std::f64::consts::TAU).sin_cos();
        let steps = ((to - from) * 2.0).ceil().max(1.0) as i64;
        for i in 0..=steps {
            let r = from + (to - from) * i as f64 / steps as f64;
            let (x, y) = (cx + s * r, cy - co * r);
            for (ox, oy) in [(0.0, 0.0), (0.5, 0.0), (0.0, 0.5)] {
                self.blend((x + ox) as i64, (y + oy) as i64, c, 1.0);
            }
        }
    }

    /// Writes `text` with its left edge at `x` and its baseline at `y`,
    /// `size` pixels high, cut to `max_w` pixels with "…"; returns how wide
    /// it came out.
    pub fn text(&mut self, text: &str, x: f64, y: f64, size: f32, c: Rgb, max_w: f64) -> f64 {
        let font = font();
        let scaled = font.as_scaled(PxScale::from(size));
        let ellipsis = scaled.h_advance(font.glyph_id('…'));
        let width = |s: &str| -> f64 {
            let mut w = 0.0;
            let mut last = None;
            for ch in s.chars() {
                let id = font.glyph_id(ch);
                if let Some(l) = last {
                    w += scaled.kern(l, id);
                }
                w += scaled.h_advance(id);
                last = Some(id);
            }
            w as f64
        };
        let mut shown: String = text.to_string();
        if width(&shown) > max_w {
            while !shown.is_empty() && width(&shown) + ellipsis as f64 > max_w {
                shown.pop();
            }
            shown = format!("{}…", shown.trim_end());
        }
        let mut pen = x as f32;
        let mut last = None;
        for ch in shown.chars() {
            let id = font.glyph_id(ch);
            if let Some(l) = last {
                pen += scaled.kern(l, id);
            }
            let glyph = id.with_scale_and_position(size, ab_glyph::point(pen, y as f32));
            if let Some(outlined) = font.outline_glyph(glyph) {
                let b = outlined.px_bounds();
                outlined.draw(|gx, gy, cov| {
                    self.blend(
                        b.min.x as i64 + gx as i64,
                        b.min.y as i64 + gy as i64,
                        c,
                        cov,
                    );
                });
            }
            pen += scaled.h_advance(id);
            last = Some(id);
        }
        pen as f64 - x
    }
}

/// The app's interface font (Inter, SIL OFL).
fn font() -> &'static FontRef<'static> {
    static FONT: OnceLock<FontRef<'static>> = OnceLock::new();
    FONT.get_or_init(|| {
        FontRef::try_from_slice(include_bytes!(
            "../../app/ui/fonts/InterTabular-SemiBold.otf"
        ))
        .expect("the bundled font reads")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_changed_part_is_sent() {
        let a = Frame::new(10, 8, [0, 0, 0]);
        assert_eq!(a.changed_since(None), Some(a.whole()));
        assert_eq!(a.changed_since(Some(&a)), None);
        let mut b = a.clone();
        b.fill(2, 3, 3, 2, [255, 0, 0]);
        b.blend(8, 1, [9, 9, 9], 1.0);
        assert_eq!(
            b.changed_since(Some(&a)),
            Some(Rect {
                x: 2,
                y: 1,
                w: 7,
                h: 4
            })
        );
    }

    #[test]
    fn long_text_is_cut_to_fit() {
        let mut f = Frame::new(200, 40, [0, 0, 0]);
        let w = f.text(
            "A very long track title that won't fit",
            0.0,
            28.0,
            20.0,
            [255; 3],
            120.0,
        );
        assert!(w <= 121.0, "{w}");
        assert!(f.pixels.iter().any(|p| p[0] > 128));
        // Nothing past the box.
        assert!((125..200).all(|x| (0..40).all(|y| f.get(x, y) == [0, 0, 0])));
    }
}
