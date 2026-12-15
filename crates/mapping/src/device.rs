//! Device files: what a controller has.

use std::collections::BTreeMap;

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const DEVICE_FORMAT: &str = "opendj-device";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Device {
    pub format: String,
    pub version: u64,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vendor: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(default, rename = "match", skip_serializing_if = "Match::is_empty")]
    pub matches: Match,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<u8>,
    /// Messages sent, in order, when an app opens the controller for a
    /// mapping (SysEx included, as hex: `"F0 00 20 29 02 0C 0E 01 F7"`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub on_connect: Vec<String>,
    /// Messages sent when the app lets the controller go.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub on_disconnect: Vec<String>,
    /// 2.1: the controller wants MIDI clock on its output (tempo LEDs, a
    /// groovebox): apps send it their clock while a mapping runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clock: Option<bool>,
    #[serde(default)]
    pub controls: IndexMap<String, Control>,
    #[serde(default, skip_serializing_if = "IndexMap::is_empty")]
    pub palettes: IndexMap<String, IndexMap<String, u8>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drawing: Option<Drawing>,
    /// Fields this version doesn't know, kept when the file is written back.
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Match {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub midi_ports: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub usb: Vec<String>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl Match {
    fn is_empty(&self) -> bool {
        self.midi_ports.is_empty() && self.usb.is_empty() && self.extra.is_empty()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Control {
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub midi: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encoding: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hid: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub light: Option<ControlLight>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deck: Option<u8>,
    /// The control whose message this is in one of the controller's own
    /// modes (its SHIFT, a pad mode): `deck1.loop.in` for
    /// `deck1.loop.in.shift`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of: Option<String>,
    /// The mode's name as the controller writes it: `SHIFT`, `Hot cue`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ControlLight {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub midi: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hid: Option<Value>,
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub palette: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_notes: Option<bool>,
    /// For an `rgb` light: the message that sets its colour, as hex bytes
    /// with `{r}`, `{g}` and `{b}` (each 0-127).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Drawing {
    pub width: f64,
    pub height: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    #[serde(default, skip_serializing_if = "IndexMap::is_empty")]
    pub parts: IndexMap<String, [f64; 4]>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

pub const CONTROL_KINDS: &[&str] = &[
    "button", "pad", "knob", "encoder", "fader", "jog", "touch", "switch", "strip", "pressure",
    "meter", "screen", "display",
];
pub const ENCODINGS: &[&str] = &["absolute", "rel64", "twos", "signbit"];
pub const CATEGORIES: &[&str] = &[
    "keys",
    "pads",
    "assignable",
    "surfaces",
    "decks",
    "mixers",
    "standalone",
    "sequencers",
    "grooveboxes",
    "synths",
    "pedals",
    "wind",
];
pub const LIGHT_TYPES: &[&str] = &["single", "dimmable", "palette", "rgb"];

impl Device {
    pub fn new(name: &str) -> Self {
        Self {
            format: DEVICE_FORMAT.into(),
            version: 2,
            name: name.into(),
            ..Default::default()
        }
    }

    pub fn from_json(text: &str) -> Result<Self, String> {
        let d: Device = serde_json::from_str(text).map_err(|e| e.to_string())?;
        if d.format != DEVICE_FORMAT {
            return Err(format!("format is {:?}, not {DEVICE_FORMAT:?}", d.format));
        }
        if d.version > 2 {
            return Err(format!(
                "version {} is newer than this reader (2)",
                d.version
            ));
        }
        Ok(d)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("a device always serialises") + "\n"
    }

    /// The control a MIDI message comes from, if the file names one.
    pub fn control_for(&self, status: u8, number: u8) -> Option<&str> {
        self.controls.iter().find_map(|(name, c)| {
            let m = crate::Midi::parse(c.midi.as_deref()?)?;
            m.same_control(status, number).then_some(name.as_str())
        })
    }
}

/// Is this a valid control name: lower-case words joined by dots.
pub fn is_control_name(name: &str) -> bool {
    let mut parts = name.split('.');
    let first_ok = parts
        .next()
        .is_some_and(|p| p.starts_with(|c: char| c.is_ascii_lowercase()) && word(p));
    first_ok && parts.all(|p| !p.is_empty() && word(p))
}

fn word(p: &str) -> bool {
    p.chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        for ok in [
            "deck1.play",
            "mixer.ch2.eq.low",
            "shift",
            "grid.r1c1",
            "key.c3",
        ] {
            assert!(is_control_name(ok), "{ok}");
        }
        for bad in ["Deck1.play", "deck1..play", "1deck", "deck1.", "deck-1"] {
            assert!(!is_control_name(bad), "{bad}");
        }
    }

    #[test]
    fn keeps_unknown_fields() {
        let text = r#"{"format":"opendj-device","version":2,"name":"X","future":{"a":1},
            "controls":{"deck1.play":{"kind":"button","midi":"90 0B","glow":true}}}"#;
        let d = Device::from_json(text).unwrap();
        let back: Value = serde_json::from_str(&d.to_json()).unwrap();
        assert_eq!(back["future"]["a"], 1);
        assert_eq!(back["controls"]["deck1.play"]["glow"], true);
        assert_eq!(d.control_for(0x80, 0x0B), Some("deck1.play"));
    }

    #[test]
    fn refuses_newer_versions() {
        let text = r#"{"format":"opendj-device","version":3,"name":"X","controls":{}}"#;
        assert!(Device::from_json(text).unwrap_err().contains("newer"));
    }
}

/// A `display` control's screen (spec 2.1): its size, pixels and how a
/// frame is sent.
#[derive(Clone, Debug, PartialEq)]
pub struct Display {
    pub width: usize,
    pub height: usize,
    /// `rgb565`, `rgb565be`, `bgr565`, `rgb888` or `mono`.
    pub pixels: String,
    pub via: Via,
    /// Hex bytes with `{x}`, `{y}`, `{w}`, `{h}` (each two bytes, high first).
    pub header: String,
    pub footer: String,
    pub line_bytes: Option<usize>,
    pub xor: String,
    /// It takes part of a frame; else always the whole.
    pub partial: bool,
}

/// How a display's frames reach it.
#[derive(Clone, Debug, PartialEq)]
pub enum Via {
    /// A USB bulk endpoint: the device (`vendor:product`, else the device
    /// file's first `match.usb`), its interface and endpoint.
    Usb {
        device: Option<String>,
        interface: u8,
        endpoint: u8,
    },
    /// HID output reports of `chunk` bytes after the report id.
    Hid { report: u8, chunk: usize },
}

pub const PIXEL_FORMATS: &[&str] = &["rgb565", "rgb565be", "bgr565", "bgr565be", "rgb888", "mono"];

impl Control {
    /// This control's screen, if it is a `display` that says enough to
    /// draw on; why not otherwise.
    pub fn display(&self) -> Result<Display, String> {
        let num = |k: &str| self.extra.get(k).and_then(Value::as_u64);
        let width = num("width")
            .filter(|w| (8..=4096).contains(w))
            .ok_or("needs width (8 to 4096)")?;
        let height = num("height")
            .filter(|h| (8..=4096).contains(h))
            .ok_or("needs height (8 to 4096)")?;
        let pixels = self
            .extra
            .get("pixels")
            .and_then(Value::as_str)
            .filter(|p| PIXEL_FORMATS.contains(p))
            .ok_or_else(|| format!("needs pixels: one of {}", PIXEL_FORMATS.join(", ")))?
            .to_string();
        let frame = self
            .extra
            .get("frame")
            .and_then(Value::as_object)
            .ok_or("needs frame (how a frame is sent)")?;
        let text = |k: &str| {
            frame
                .get(k)
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string()
        };
        let byte = |k: &str| {
            frame
                .get(k)
                .and_then(Value::as_str)
                .and_then(|t| u8::from_str_radix(t.trim(), 16).ok())
        };
        let via = match frame.get("via").and_then(Value::as_str) {
            Some("usb") => Via::Usb {
                device: frame.get("usb").and_then(Value::as_str).map(str::to_string),
                interface: frame
                    .get("interface")
                    .and_then(Value::as_u64)
                    .filter(|i| *i < 256)
                    .ok_or("frame needs interface")? as u8,
                endpoint: byte("endpoint").ok_or("frame needs endpoint (hex)")?,
            },
            Some("hid") => Via::Hid {
                report: frame
                    .get("report")
                    .and_then(Value::as_u64)
                    .filter(|r| *r < 256)
                    .ok_or("frame needs report")? as u8,
                chunk: frame
                    .get("chunk")
                    .and_then(Value::as_u64)
                    .filter(|c| (1..=65536).contains(c))
                    .ok_or("frame needs chunk (bytes a report)")? as usize,
            },
            _ => return Err("frame needs via: usb or hid".into()),
        };
        let header = text("header");
        let template_ok = |t: &str| {
            t.split_whitespace().all(|w| {
                matches!(w, "{x}" | "{y}" | "{w}" | "{h}")
                    || (w.len() == 2 && u8::from_str_radix(w, 16).is_ok())
            })
        };
        if !template_ok(&header) {
            return Err("frame header must be hex bytes with {x}, {y}, {w}, {h}".into());
        }
        let hex_ok = |t: &str| {
            t.split_whitespace()
                .all(|w| w.len() == 2 && u8::from_str_radix(w, 16).is_ok())
        };
        let footer = text("footer");
        let xor = text("xor");
        if !hex_ok(&footer) || !hex_ok(&xor) {
            return Err("frame footer and xor must be hex bytes".into());
        }
        Ok(Display {
            width: width as usize,
            height: height as usize,
            pixels,
            via,
            header,
            footer,
            line_bytes: frame
                .get("line_bytes")
                .and_then(Value::as_u64)
                .map(|n| n as usize),
            xor,
            partial: frame
                .get("partial")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        })
    }
}
