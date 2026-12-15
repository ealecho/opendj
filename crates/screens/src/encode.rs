//! A frame as the bytes a controller's screen takes, as its device file's
//! `display` control describes them.

use crate::canvas::{Frame, Rect, Rgb};

/// How a screen's pixels are written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pixels {
    /// 16 bits, red high, low byte first.
    Rgb565,
    /// 16 bits, red high, high byte first.
    Rgb565Be,
    /// 16 bits, blue high, low byte first (Ableton Push 2).
    Bgr565,
    /// 16 bits, blue high, high byte first (Traktor Kontrol S4 MK3).
    Bgr565Be,
    /// Three bytes: red, green, blue.
    Rgb888,
    /// One bit a pixel, eight across a byte, the leftmost in the top bit:
    /// lit where the pixel is brighter than half.
    Mono,
}

impl Pixels {
    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "rgb565" => Pixels::Rgb565,
            "rgb565be" => Pixels::Rgb565Be,
            "bgr565" => Pixels::Bgr565,
            "bgr565be" => Pixels::Bgr565Be,
            "rgb888" => Pixels::Rgb888,
            "mono" => Pixels::Mono,
            _ => return None,
        })
    }

    /// Writes one row of pixels.
    fn row(self, px: &[Rgb], out: &mut Vec<u8>) {
        let r565 = |[r, g, b]: Rgb| (r as u16 >> 3) << 11 | (g as u16 >> 2) << 5 | b as u16 >> 3;
        let b565 = |[r, g, b]: Rgb| (b as u16 >> 3) << 11 | (g as u16 >> 2) << 5 | r as u16 >> 3;
        match self {
            Pixels::Rgb565 => px.iter().for_each(|p| out.extend(r565(*p).to_le_bytes())),
            Pixels::Rgb565Be => px.iter().for_each(|p| out.extend(r565(*p).to_be_bytes())),
            Pixels::Bgr565 => px.iter().for_each(|p| out.extend(b565(*p).to_le_bytes())),
            Pixels::Bgr565Be => px.iter().for_each(|p| out.extend(b565(*p).to_be_bytes())),
            Pixels::Rgb888 => px.iter().for_each(|p| out.extend(p)),
            Pixels::Mono => {
                for eight in px.chunks(8) {
                    let mut byte = 0u8;
                    for (i, [r, g, b]) in eight.iter().enumerate() {
                        let light = (*r as u32 * 3 + *g as u32 * 6 + *b as u32) / 10;
                        if light >= 128 {
                            byte |= 0x80 >> i;
                        }
                    }
                    out.push(byte);
                }
            }
        }
    }
}

/// One piece of a header: a byte, or where and how big the part sent is
/// (two bytes each, high first).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Byte(u8),
    X,
    Y,
    W,
    H,
}

/// Reads `"84 00 {x} {y} {w} {h}"`; `None` if a piece is neither a hex
/// byte nor one of the four.
pub fn template(text: &str) -> Option<Vec<Part>> {
    text.split_whitespace()
        .map(|t| match t {
            "{x}" => Some(Part::X),
            "{y}" => Some(Part::Y),
            "{w}" => Some(Part::W),
            "{h}" => Some(Part::H),
            hex if hex.len() == 2 => u8::from_str_radix(hex, 16).ok().map(Part::Byte),
            _ => None,
        })
        .collect()
}

/// How a whole message for a screen is laid out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Format {
    pub pixels: Pixels,
    pub header: Vec<Part>,
    pub footer: Vec<u8>,
    /// Each row padded to this many bytes (Push 2: 2048).
    pub line_bytes: Option<usize>,
    /// The pixel bytes are XORed with this pattern, repeating (Push 2).
    pub xor: Vec<u8>,
    /// The screen takes a part of a frame; otherwise always the whole.
    pub partial: bool,
}

impl Format {
    /// The part of `frame` to send for `changed`: itself, or the whole
    /// frame for screens that only take whole ones.
    pub fn area(&self, frame: &Frame, changed: Rect) -> Rect {
        if self.partial {
            changed
        } else {
            frame.whole()
        }
    }

    /// The message sending `area` of `frame`: header, rows, footer.
    pub fn encode(&self, frame: &Frame, area: Rect) -> Vec<u8> {
        let mut out = Vec::new();
        for p in &self.header {
            match p {
                Part::Byte(b) => out.push(*b),
                Part::X => out.extend((area.x as u16).to_be_bytes()),
                Part::Y => out.extend((area.y as u16).to_be_bytes()),
                Part::W => out.extend((area.w as u16).to_be_bytes()),
                Part::H => out.extend((area.h as u16).to_be_bytes()),
            }
        }
        let start = out.len();
        for y in area.y..(area.y + area.h).min(frame.height) {
            let row = y * frame.width;
            let from = row + area.x.min(frame.width);
            let to = row + (area.x + area.w).min(frame.width);
            let before = out.len();
            self.pixels.row(&frame.pixels[from..to], &mut out);
            if let Some(n) = self.line_bytes {
                out.resize(before + n.max(out.len() - before), 0);
            }
        }
        if !self.xor.is_empty() {
            for (i, b) in out[start..].iter_mut().enumerate() {
                *b ^= self.xor[i % self.xor.len()];
            }
        }
        out.extend(&self.footer);
        out
    }
}

/// A message cut into HID output reports of `size` bytes after the
/// report's id.
pub fn reports(message: &[u8], id: u8, size: usize) -> Vec<Vec<u8>> {
    message
        .chunks(size.max(1))
        .map(|c| {
            let mut r = Vec::with_capacity(c.len() + 1);
            r.push(id);
            r.extend(c);
            r
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixels_pack_as_the_screen_wants() {
        let mut out = Vec::new();
        Pixels::Rgb565.row(&[[255, 0, 0]], &mut out);
        Pixels::Rgb565Be.row(&[[255, 0, 0]], &mut out);
        Pixels::Bgr565.row(&[[255, 0, 0]], &mut out);
        Pixels::Rgb888.row(&[[1, 2, 3]], &mut out);
        Pixels::Mono.row(&[[255; 3], [0; 3], [255; 3]], &mut out);
        assert_eq!(
            out,
            [0x00, 0xF8, 0xF8, 0x00, 0x1F, 0x00, 1, 2, 3, 0b1010_0000]
        );
    }

    #[test]
    fn a_part_with_its_place_in_the_header() {
        let mut f = Frame::new(4, 3, [0, 0, 0]);
        f.fill(1, 1, 2, 1, [255, 255, 255]);
        let fmt = Format {
            pixels: Pixels::Rgb565Be,
            header: template("84 00 {x} {y} {w} {h}").unwrap(),
            footer: vec![0x40, 0x00],
            line_bytes: None,
            xor: Vec::new(),
            partial: true,
        };
        let area = fmt.area(
            &f,
            f.changed_since(Some(&Frame::new(4, 3, [0; 3]))).unwrap(),
        );
        assert_eq!(
            fmt.encode(&f, area),
            [0x84, 0, 0, 1, 0, 1, 0, 2, 0, 1, 0xFF, 0xFF, 0xFF, 0xFF, 0x40, 0]
        );
        assert!(template("84 {z}").is_none());
    }

    #[test]
    fn whole_frames_padded_and_masked_like_push_2() {
        let f = Frame::new(2, 2, [0, 0, 0]);
        let fmt = Format {
            pixels: Pixels::Bgr565,
            header: template("FF CC").unwrap(),
            footer: Vec::new(),
            line_bytes: Some(6),
            xor: vec![0xE7, 0xF3],
            partial: false,
        };
        let area = fmt.area(
            &f,
            Rect {
                x: 1,
                y: 1,
                w: 1,
                h: 1,
            },
        );
        assert_eq!(area, f.whole());
        let m = fmt.encode(&f, area);
        assert_eq!(m.len(), 2 + 12);
        assert_eq!(&m[..2], [0xFF, 0xCC]);
        assert!(m[2..].chunks(2).all(|c| c == [0xE7, 0xF3]));
        assert_eq!(reports(&m, 2, 8).len(), 2);
        assert_eq!(reports(&m, 2, 8)[0][0], 2);
    }
}
