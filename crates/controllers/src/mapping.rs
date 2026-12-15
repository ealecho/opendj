//! Reads Mixxx's `.midi.xml` controller mappings: script files, settings,
//! input bindings and LED outputs, following Mixxx's
//! `LegacyMidiControllerMappingFileHandler`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Loaded before a mapping's own scripts, as Mixxx does.
pub const REQUIRED_SCRIPT: &str = "common-controller-scripts.js";

/// How an incoming value is interpreted (`<options>` in the mapping).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Options(u32);

impl Options {
    pub fn new(bits: u32) -> Self {
        Options(bits)
    }

    pub fn bits(self) -> u32 {
        self.0
    }

    /// Mixxx's names for the flags set, as written in `<options>`.
    pub fn names(self) -> Vec<&'static str> {
        NAMES
            .iter()
            .filter(|(_, flag)| self.has(*flag))
            .map(|(n, _)| *n)
            .collect()
    }

    pub fn from_names<'a>(names: impl IntoIterator<Item = &'a str>) -> Self {
        Options(names.into_iter().fold(0, |acc, n| acc | Self::from_name(n)))
    }

    pub const INVERT: u32 = 1 << 0;
    pub const ROT64: u32 = 1 << 1;
    pub const ROT64_INV: u32 = 1 << 2;
    pub const ROT64_FAST: u32 = 1 << 3;
    pub const DIFF: u32 = 1 << 4;
    pub const BUTTON: u32 = 1 << 5;
    pub const SWITCH: u32 = 1 << 6;
    pub const HERC_JOG: u32 = 1 << 7;
    pub const HERC_JOG_FAST: u32 = 1 << 8;
    pub const SPREAD64: u32 = 1 << 9;
    pub const SELECT_KNOB: u32 = 1 << 10;
    pub const SOFT_TAKEOVER: u32 = 1 << 11;
    pub const SCRIPT: u32 = 1 << 12;
    pub const FOURTEEN_BIT_MSB: u32 = 1 << 13;
    pub const FOURTEEN_BIT_LSB: u32 = 1 << 14;
    /// An encoder sending 64 + clicks (65 a click right, 63 a click left).
    pub const REL64: u32 = 1 << 15;
    /// An encoder sending clicks with bit 6 for left (65 a click left).
    pub const SIGNBIT: u32 = 1 << 16;

    pub fn has(self, flag: u32) -> bool {
        self.0 & flag != 0
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn from_name(name: &str) -> u32 {
        match name.to_ascii_lowercase().as_str() {
            "invert" => Self::INVERT,
            "rot64" => Self::ROT64,
            "rot64inv" => Self::ROT64_INV,
            "rot64fast" => Self::ROT64_FAST,
            "diff" => Self::DIFF,
            "button" => Self::BUTTON,
            "switch" => Self::SWITCH,
            "hercjog" => Self::HERC_JOG,
            "hercjogfast" => Self::HERC_JOG_FAST,
            "spread64" => Self::SPREAD64,
            "selectknob" => Self::SELECT_KNOB,
            "soft-takeover" => Self::SOFT_TAKEOVER,
            "script-binding" => Self::SCRIPT,
            "fourteen-bit-msb" => Self::FOURTEEN_BIT_MSB,
            "fourteen-bit-lsb" => Self::FOURTEEN_BIT_LSB,
            // Version 2 encodings (not Mixxx options).
            "rel64" => Self::REL64,
            "signbit" => Self::SIGNBIT,
            // "normal" means no options.
            _ => 0,
        }
    }
}

/// Mixxx's option names, in the spelling its own mappings use.
const NAMES: [(&str, u32); 15] = [
    ("invert", Options::INVERT),
    ("rot64", Options::ROT64),
    ("rot64inv", Options::ROT64_INV),
    ("rot64fast", Options::ROT64_FAST),
    ("diff", Options::DIFF),
    ("button", Options::BUTTON),
    ("switch", Options::SWITCH),
    ("hercjog", Options::HERC_JOG),
    ("hercjogfast", Options::HERC_JOG_FAST),
    ("spread64", Options::SPREAD64),
    ("selectknob", Options::SELECT_KNOB),
    ("soft-takeover", Options::SOFT_TAKEOVER),
    ("Script-Binding", Options::SCRIPT),
    ("fourteen-bit-msb", Options::FOURTEEN_BIT_MSB),
    ("fourteen-bit-lsb", Options::FOURTEEN_BIT_LSB),
];

/// When a row of an openDJ mapping acts, for buttons.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum When {
    /// On press (and, for a fader or knob, on every move).
    #[default]
    Press,
    Release,
    /// Held for [`LONG_PRESS`].
    Long,
    /// Let go before [`LONG_PRESS`].
    Tap,
    /// Pressed twice within [`DOUBLE_PRESS`].
    Double,
}

/// How long a press is held to count as long.
pub const LONG_PRESS: std::time::Duration = std::time::Duration::from_millis(500);
/// How quickly two presses follow to count as a double press.
pub const DOUBLE_PRESS: std::time::Duration = std::time::Duration::from_millis(300);

impl When {
    pub fn name(self) -> &'static str {
        match self {
            When::Press => "press",
            When::Release => "release",
            When::Long => "long",
            When::Tap => "tap",
            When::Double => "double",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "press" | "" => When::Press,
            "release" => When::Release,
            "long" => When::Long,
            "tap" => When::Tap,
            "double" => When::Double,
            _ => return None,
        })
    }
}

/// How a knob, fader or encoder's values are shaped before they reach the
/// control, as set in the row editor's Advanced: openDJ mappings only.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Feel {
    /// The part of the control's range the hardware covers, 0 to 1.
    pub range: Option<(f64, f64)>,
    /// How much a knob or fader's moves are smoothed, 0 (none) to 0.9.
    pub smooth: f64,
    /// An encoder's steps times this; 0 for as sent.
    pub speed: f64,
    /// 2.1: an encoder's clicks count for more the faster it turns, 0 to 1.
    pub accel: f64,
    /// 2.1: a knob or fader's 0-1 position to this power before `range`.
    pub curve: Option<f64>,
}

impl Feel {
    pub fn is_plain(&self) -> bool {
        *self == Feel::default()
    }
}

#[derive(Clone, Debug, Default)]
pub struct Input {
    pub group: String,
    /// A control name, or for script bindings a JS expression naming a function.
    pub key: String,
    pub options: Options,
    /// What the mapping's author wrote about it, if anything.
    pub description: String,
    /// openDJ mappings only: an openDJscript line to run instead of `key`.
    pub action: Option<String>,
    /// openDJ mappings only: variables that must be set for the row to act,
    /// as `(name, value)`; a value of `None` means anything above 0.
    pub layer: Vec<(String, Option<f64>)>,
    pub when: When,
    /// Version 2 mappings: the row's condition, layers expanded; it acts
    /// while this holds instead of `layer`.
    pub condition: Option<opendj_mapping::Condition>,
    /// The condition as the file writes it (`shift & padmode == loops`),
    /// for showing and editing it.
    pub if_text: String,
    /// How many terms the condition has: the holding row with most acts.
    pub terms: usize,
    /// The control's name in the app the row came from (`PLAY_PAUSE`).
    pub name: String,
    pub feel: Feel,
    /// Version 2 `fine`: while this holds, an encoder moves a tenth as far.
    pub fine: Option<opendj_mapping::Condition>,
    /// 2.1 `repeat`: a held press acts again every `.1`, after `.0`.
    pub repeat: Option<(
        opendj_mapping::modifiers::Span,
        opendj_mapping::modifiers::Span,
    )>,
    /// 2.1 `velocity`: a press hands its velocity instead of on.
    pub velocity: bool,
}

/// Lights an LED while a control's value is within `min..=max`, or, in an
/// openDJ mapping, as an openDJscript line says.
#[derive(Clone, Debug, Default)]
pub struct Output {
    pub group: String,
    pub key: String,
    pub status: u8,
    pub control: u8,
    pub on: u8,
    pub off: u8,
    pub min: f64,
    pub max: f64,
    pub description: String,
    /// openDJ mappings only: a line ending in `on`, `off`, `blink`,
    /// `color` or `led`, asked several times a second.
    pub script: Option<String>,
    /// What `color 'name'` sends.
    pub colors: Vec<(String, u8)>,
    /// Version 2 mappings: the light shows while this holds (the one with
    /// most terms, of those on the same LED), and is off otherwise.
    pub condition: Option<opendj_mapping::Condition>,
    pub terms: usize,
    /// The colours are added to the note, sent at full velocity, as on the
    /// Xone K2 (red on the note, amber 36 above, green 72 above).
    pub color_notes: bool,
    /// Version 2 `show: value`: the light shows the control's value.
    pub value: Option<ValueLight>,
}

/// A light showing a control's value (0 to 1) as brightness.
#[derive(Clone, Debug, PartialEq)]
pub struct ValueLight {
    pub kind: ValueKind,
    pub color: ValueColor,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ValueKind {
    /// On above half way.
    Single,
    /// The value times the light's on value.
    Dimmable,
    /// The message with `{r}`, `{g}`, `{b}` (0-127), at value² brightness.
    Rgb(Vec<RgbPart>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RgbPart {
    Byte(u8),
    Red,
    Green,
    Blue,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ValueColor {
    /// The light's on value.
    Own,
    Rgb([u8; 3]),
    /// The colour of the macro page the control's instrument shows.
    Page,
}

impl ValueLight {
    /// From a light's `light_type`, `rgb_message` and `color` (a colour
    /// name already looked up in `colors`).
    pub fn new(kind: &str, message: Option<&str>, color: Option<&str>) -> Option<Self> {
        let kind = match kind {
            "rgb" => ValueKind::Rgb(
                message?
                    .split_whitespace()
                    .map(|w| match w {
                        "{r}" => Some(RgbPart::Red),
                        "{g}" => Some(RgbPart::Green),
                        "{b}" => Some(RgbPart::Blue),
                        w => u8::from_str_radix(w, 16).ok().map(RgbPart::Byte),
                    })
                    .collect::<Option<Vec<_>>>()?,
            ),
            "dimmable" => ValueKind::Dimmable,
            _ => ValueKind::Single,
        };
        let color = match color {
            Some("page") => ValueColor::Page,
            Some(c) => {
                opendj_mapping::validate::hex_color(c).map_or(ValueColor::Own, ValueColor::Rgb)
            }
            None => ValueColor::Own,
        };
        Some(Self { kind, color })
    }

    /// What to send for `value` (0 to 1) on the light at `status`,
    /// `number`, its on and off values, and the colour of its page.
    pub fn message(&self, o: &Output, value: f64, page: [u8; 3]) -> Vec<u8> {
        let v = value.clamp(0.0, 1.0);
        match &self.kind {
            ValueKind::Single => {
                vec![o.status, o.control, if v > 0.5 { o.on } else { o.off }]
            }
            ValueKind::Dimmable => {
                let b = o.off as f64 + (o.on as f64 - o.off as f64) * v;
                vec![o.status, o.control, b.round().clamp(0.0, 127.0) as u8]
            }
            ValueKind::Rgb(parts) => {
                let rgb = match self.color {
                    ValueColor::Rgb(c) => c,
                    ValueColor::Page => page,
                    ValueColor::Own => crate::macros::PAGE_COLORS[0],
                };
                let scale = v * v;
                let level = |c: u8| (c as f64 / 255.0 * 127.0 * scale).round() as u8;
                parts
                    .iter()
                    .map(|p| match p {
                        RgbPart::Byte(b) => *b,
                        RgbPart::Red => level(rgb[0]),
                        RgbPart::Green => level(rgb[1]),
                        RgbPart::Blue => level(rgb[2]),
                    })
                    .collect()
            }
        }
    }
}

/// A mapping setting's value, typed as Mixxx hands it to `engine.getSetting`.
#[derive(Clone, Debug, PartialEq)]
pub enum SettingValue {
    Bool(bool),
    Number(f64),
    Text(String),
}

/// One of a mapping's own settings as the mapping describes it, for showing
/// it: its label, help text, kind and default.
#[derive(Clone, Debug, PartialEq)]
pub struct SettingDef {
    pub variable: String,
    pub label: String,
    pub description: String,
    /// "boolean", "integer", "real", "enum" or "string".
    pub kind: String,
    /// The default as shown: "On", "Red", "4".
    pub default: String,
    /// An enum's choices, by label.
    pub choices: Vec<String>,
}

#[derive(Clone)]
pub struct ScriptFile {
    pub path: PathBuf,
    pub prefix: String,
}

#[derive(Clone)]
pub struct Mapping {
    pub name: String,
    pub author: String,
    pub path: PathBuf,
    pub scripts: Vec<ScriptFile>,
    pub settings: Vec<(String, SettingValue)>,
    /// The same settings with their labels, for showing them.
    pub setting_defs: Vec<SettingDef>,
    /// Keyed by `(status, midino)`; several bindings may share a key.
    pub inputs: HashMap<(u8, u8), Vec<Input>>,
    pub outputs: Vec<Output>,
    /// openDJ mappings only: variables for openDJscript rows and lights,
    /// with their starting values.
    pub variables: Vec<(String, f64)>,
    /// The USB HID devices an HID mapping (`.hid.xml`) is for, from
    /// `<info><devices>`. Empty for MIDI mappings.
    pub products: Vec<crate::hid::Product>,
    /// What kind of controller it is (`category="decks"` on
    /// `<controller>`), when the mapping says.
    pub category: Option<crate::browse::Category>,
    /// Version 2 mappings: their typed modifiers.
    pub modifiers: Vec<crate::modifiers::Def>,
    /// Version 2 mappings: of the rows of a message whose conditions hold,
    /// only those with the most terms act (the last listed on a tie),
    /// rather than version 1's rule of a layer beating the layers it
    /// contains.
    pub most_terms: bool,
    /// Messages to send, in order, once the scripts have started: the
    /// device file's set-up messages, then the mapping's.
    pub on_connect: Vec<Vec<u8>>,
    /// 2.1 `clock`: the controller gets the app's MIDI clock while this
    /// mapping runs (see [`crate::clock_ports`]).
    pub clock: bool,
    /// Messages to send last, after the scripts' `shutdown`.
    pub on_disconnect: Vec<Vec<u8>>,
    /// Version 2 mappings: screens written with text.
    pub screens: Vec<crate::screen::Screen>,
    /// 2.1 pixel screens (a light's `draw`): what each shows.
    pub displays: Vec<crate::display::DisplayDef>,
}

/// Parses `0x7F`, `127` or `0177` the way Qt's `toInt(&ok, 0)` does.
fn parse_int(s: &str) -> Option<i64> {
    let s = s.trim();
    if let Some(h) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        i64::from_str_radix(h, 16).ok()
    } else if s.len() > 1 && s.starts_with('0') {
        i64::from_str_radix(&s[1..], 8).ok()
    } else {
        s.parse().ok()
    }
}

fn byte(s: Option<&str>, default: u8) -> u8 {
    s.and_then(parse_int)
        .map(|v| (v & 0xFF) as u8)
        .unwrap_or(default)
}

/// Parses XML, allowing a DTD: some mappings (the Behringer CMD MM-1) name
/// their MIDI numbers with entities declared in one.
fn parse_xml(xml: &str) -> Result<roxmltree::Document<'_>, roxmltree::Error> {
    let options = roxmltree::ParsingOptions {
        allow_dtd: true,
        ..Default::default()
    };
    roxmltree::Document::parse_with_options(xml, options)
}

fn child<'a>(node: roxmltree::Node<'a, 'a>, name: &str) -> Option<roxmltree::Node<'a, 'a>> {
    node.children().find(|n| n.has_tag_name(name))
}

fn text<'a>(node: roxmltree::Node<'a, 'a>, name: &str) -> Option<&'a str> {
    child(node, name).map(|n| n.text().unwrap_or("").trim())
}

/// Whether `path` is a mapping in openDJ's own format that ships with
/// openDJ, rather than a Mixxx `.midi.xml`.
pub fn is_opendj_file(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e == crate::format::EXTENSION)
}

impl Mapping {
    /// Whether this is an HID mapping: it names USB HID devices, and its
    /// scripts read and write HID reports rather than MIDI messages.
    pub fn is_hid(&self) -> bool {
        !self.products.is_empty()
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        if is_opendj_file(path) {
            return Self::load_opendj(path);
        }
        if let Some(moved) = moved_to_v2(path) {
            return Self::load_opendj(&moved);
        }
        let xml = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let mut m = Self::parse(&xml, path.parent().unwrap_or(Path::new(".")))?;
        m.path = path.to_path_buf();
        Ok(m)
    }

    /// One of openDJ's own mappings that ships with it, in openDJ's format
    /// (`.opendj-mapping`): put over the Mixxx mapping it names, if any,
    /// with its scripts beside it.
    fn load_opendj(path: &Path) -> Result<Self, String> {
        let mine = crate::format::OpenDjMapping::read(path)?;
        let dir = path.parent().unwrap_or(Path::new("."));
        let base = match &mine.based_on {
            Some(b) if dir.join(b) != path => Some(Self::load(&dir.join(b))?),
            _ => None,
        };
        let mut m = mine.build(base.as_ref(), dir);
        m.path = path.to_path_buf();
        Ok(m)
    }

    /// Reads just the `<info><name>` of a mapping, for matching devices
    /// without parsing every file in full.
    pub fn read_name(path: &Path) -> Option<String> {
        if let Some(moved) = moved_to_v2(path) {
            return Self::read_name(&moved);
        }
        if is_opendj_file(path) {
            let v: serde_json::Value = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
            return v["name"].as_str().map(str::to_string);
        }
        let xml = std::fs::read_to_string(path).ok()?;
        let doc = parse_xml(&xml).ok()?;
        let info = child(doc.root_element(), "info")?;
        text(info, "name").map(str::to_string)
    }

    /// The MIDI port names a mapping lists (`<info><ports><port>`, an
    /// openDJ addition Mixxx ignores): it matches only those ports. Empty
    /// for most mappings, which match by their name.
    ///
    /// Kept per file (by its size and modified time): the controller thread
    /// asks for every mapping's ports each second for each MIDI port, and a
    /// version 2 mapping's ports take a search through the device files.
    pub fn read_ports(path: &Path) -> Vec<String> {
        if let Some(moved) = moved_to_v2(path) {
            return Self::read_ports(&moved);
        }
        let stamp = std::fs::metadata(path)
            .ok()
            .map(|m| (m.len(), m.modified().ok()));
        let cache = PORTS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((s, ports)) = cache.get(path) {
            if stamp.is_some() && *s == stamp {
                return ports.clone();
            }
        }
        drop(cache);
        let ports = Self::read_ports_uncached(path);
        PORTS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(path.to_path_buf(), (stamp, ports.clone()));
        ports
    }

    fn read_ports_uncached(path: &Path) -> Vec<String> {
        #[cfg(test)]
        PORT_READS.with(|n| n.set(n.get() + 1));
        if is_opendj_file(path) {
            // A version 2 mapping's ports are its device file's.
            let Ok(text) = std::fs::read_to_string(path) else {
                return Vec::new();
            };
            let v: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
            let Some(device) = v["device"].as_str() else {
                return Vec::new();
            };
            return crate::format::find_device(device, [], path.parent())
                .map(|d| d.matches.midi_ports)
                .unwrap_or_default();
        }
        let Ok(xml) = std::fs::read_to_string(path) else {
            return Vec::new();
        };
        // Most mappings have none: don't parse them for it.
        if !xml.contains("<ports>") {
            return Vec::new();
        }
        let Ok(doc) = parse_xml(&xml) else {
            return Vec::new();
        };
        child(doc.root_element(), "info")
            .and_then(|i| child(i, "ports"))
            .map(|p| {
                p.children()
                    .filter(|n| n.has_tag_name("port"))
                    .filter_map(|n| n.text())
                    .map(|t| t.trim().to_string())
                    .filter(|t| !t.is_empty())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Parses mapping XML; script files are looked up in `dir`.
    pub fn parse(xml: &str, dir: &Path) -> Result<Self, String> {
        let doc = parse_xml(xml).map_err(|e| e.to_string())?;
        let root = doc.root_element();
        let info = child(root, "info");
        let name = info.and_then(|i| text(i, "name")).unwrap_or("").to_string();
        let author = info
            .and_then(|i| text(i, "author"))
            .unwrap_or("")
            .to_string();
        let products = info
            .and_then(|i| child(i, "devices"))
            .map(|d| {
                d.children()
                    .filter(|n| n.has_tag_name("product"))
                    .filter_map(|p| crate::hid::Product::from_attributes(|name| p.attribute(name)))
                    .collect()
            })
            .unwrap_or_default();

        let controller = child(root, "controller").ok_or("no <controller> element")?;
        let category = controller
            .attribute("category")
            .and_then(crate::browse::Category::from_slug);
        let mut scripts = vec![ScriptFile {
            path: dir.join(REQUIRED_SCRIPT),
            prefix: String::new(),
        }];
        if let Some(files) = child(controller, "scriptfiles") {
            for f in files.children().filter(|n| n.has_tag_name("file")) {
                let file = f.attribute("filename").unwrap_or("");
                if file.is_empty() || file.ends_with(".qml") {
                    continue;
                }
                scripts.push(ScriptFile {
                    path: dir.join(file),
                    prefix: f.attribute("functionprefix").unwrap_or("").to_string(),
                });
            }
        }

        let options: Vec<roxmltree::Node> = child(root, "settings")
            .map(|s| {
                s.descendants()
                    .filter(|n| n.has_tag_name("option"))
                    .collect()
            })
            .unwrap_or_default();
        let settings = options.iter().filter_map(|o| parse_setting(*o)).collect();
        let setting_defs = options.iter().filter_map(|o| setting_def(*o)).collect();

        let mut inputs: HashMap<(u8, u8), Vec<Input>> = HashMap::new();
        if let Some(controls) = child(controller, "controls") {
            for c in controls.children().filter(|n| n.has_tag_name("control")) {
                // An empty <key> is a placeholder for a control the
                // mapping doesn't use yet: it does nothing in Mixxx.
                if text(c, "key").unwrap_or("").trim().is_empty() {
                    continue;
                }
                let options = child(c, "options")
                    .map(|o| {
                        o.children()
                            .filter(|n| n.is_element())
                            .fold(0, |acc, n| acc | Options::from_name(n.tag_name().name()))
                    })
                    .unwrap_or(0);
                let status = byte(text(c, "status"), 0);
                // Pitch bend's second byte is part of its value, not a
                // number: Mixxx ignores whatever a mapping wrote there.
                let number = if status & 0xF0 == 0xE0 {
                    0
                } else {
                    byte(text(c, "midino"), 0)
                };
                inputs.entry((status, number)).or_default().push(Input {
                    group: text(c, "group").unwrap_or("").to_string(),
                    key: text(c, "key").unwrap_or("").to_string(),
                    options: Options(options),
                    description: description(c),
                    ..Default::default()
                });
            }
        }

        let mut outputs = Vec::new();
        if let Some(outs) = child(controller, "outputs") {
            for o in outs.children().filter(|n| n.has_tag_name("output")) {
                let float = |name: &str, default: f64| {
                    text(o, name)
                        .and_then(|t| t.parse().ok())
                        .unwrap_or(default)
                };
                outputs.push(Output {
                    group: text(o, "group").unwrap_or("").to_string(),
                    key: text(o, "key").unwrap_or("").to_string(),
                    status: byte(text(o, "status"), 0),
                    control: byte(text(o, "midino"), 0),
                    on: byte(text(o, "on"), 0x7F),
                    off: byte(text(o, "off"), 0x00),
                    min: float("minimum", 0.0),
                    max: float("maximum", 1.0),
                    description: description(o),
                    ..Default::default()
                });
            }
        }

        Ok(Self {
            name,
            author,
            path: PathBuf::new(),
            scripts,
            settings,
            setting_defs,
            inputs,
            outputs,
            variables: Vec::new(),
            products,
            category,
            modifiers: Vec::new(),
            most_terms: false,
            on_connect: Vec::new(),
            clock: false,
            on_disconnect: Vec::new(),
            screens: Vec::new(),
            displays: Vec::new(),
        })
    }
}

/// The version 2 file a bundled Mixxx mapping was moved to: for a
/// `X.midi.xml` that is gone, a `X.opendj-mapping` beside it. Settings and
/// DJs' own mappings that name the old file keep working.
pub fn moved_to_v2(path: &Path) -> Option<PathBuf> {
    if path.exists() {
        return None;
    }
    let name = path.file_name()?.to_str()?;
    let stem = name
        .strip_suffix(".midi.xml")
        .or_else(|| name.strip_suffix(".hid.xml"))?;
    let v2 = path.with_file_name(format!("{stem}.opendj-mapping"));
    v2.exists().then_some(v2)
}

/// The bundled HID mappings that were `X.hid.xml` before version 2.
const MOVED_HID: &[&str] = &[
    "Native Instruments Komplete Kontrol M32",
    "Native Instruments Maschine Mikro MK3",
    "Pioneer-DDJ-FLX10-screens",
    "Traktor Kontrol D2",
    "Traktor Kontrol F1",
    "Traktor Kontrol S2 MK3",
    "Traktor Kontrol S2 Mk1",
    "Traktor Kontrol S2 Mk2",
    "Traktor Kontrol S3",
    "Traktor Kontrol S4 MK2",
    "Traktor Kontrol S4 MK3",
    "Traktor Kontrol S5",
    "Traktor Kontrol S8",
    "Traktor Kontrol X1 MK3",
    "Traktor Kontrol Z1 MK2",
    "Traktor Kontrol Z1",
    "Traktor MX2",
];

/// For a bundled `X.opendj-mapping`, the `X.midi.xml` (or `X.hid.xml`) it
/// was before it moved to version 2: settings and DJs' own mappings saved
/// before then name that one.
pub fn old_name(file: &str) -> Option<String> {
    let stem = file.strip_suffix(".opendj-mapping")?;
    Some(match MOVED_HID.contains(&stem) {
        true => format!("{stem}.hid.xml"),
        false => format!("{stem}.midi.xml"),
    })
}

/// Whether the mapping at `path` is an HID mapping: a Mixxx `.hid.xml`, or
/// a version 2 file whose `controller.hid` names devices.
pub fn is_hid_file(path: &Path) -> bool {
    if let Some(moved) = moved_to_v2(path) {
        return is_hid_file(&moved);
    }
    if path.to_string_lossy().ends_with(".hid.xml") {
        return true;
    }
    if !is_opendj_file(path) {
        return false;
    }
    let Ok(text) = std::fs::read(path) else {
        return false;
    };
    serde_json::from_slice::<serde_json::Value>(&text)
        .ok()
        .and_then(|v| v["controller"]["hid"].as_array().map(|a| !a.is_empty()))
        .unwrap_or(false)
}

/// A `<description>`, with the line breaks and indents of the XML squashed.
fn description(node: roxmltree::Node) -> String {
    text(node, "description")
        .unwrap_or("")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// The settings and their descriptions in a Mixxx `<settings>` element,
/// as a version 2 file keeps it (`settings.mixxx_xml`).
pub(crate) fn settings_from_xml(xml: &str) -> (Vec<(String, SettingValue)>, Vec<SettingDef>) {
    let Ok(doc) = roxmltree::Document::parse(xml) else {
        return (Vec::new(), Vec::new());
    };
    let options: Vec<roxmltree::Node> = doc
        .descendants()
        .filter(|n| n.has_tag_name("option"))
        .collect();
    (
        options.iter().filter_map(|o| parse_setting(*o)).collect(),
        options.iter().filter_map(|o| setting_def(*o)).collect(),
    )
}

fn setting_def(o: roxmltree::Node) -> Option<SettingDef> {
    let variable = o.attribute("variable")?.to_string();
    let kind = o.attribute("type").unwrap_or("string").to_ascii_lowercase();
    let values: Vec<_> = o.children().filter(|n| n.has_tag_name("value")).collect();
    let label_of = |v: &roxmltree::Node| {
        v.attribute("label")
            .map(str::to_string)
            .unwrap_or_else(|| v.text().unwrap_or("").trim().to_string())
    };
    let choices: Vec<String> = values.iter().map(label_of).collect();
    let default = match kind.as_str() {
        "enum" => values
            .iter()
            .find(|v| v.attribute("default") == Some("true"))
            .or(values.first())
            .map(label_of)
            .unwrap_or_default(),
        "boolean" => {
            if o.attribute("default")
                .is_some_and(|d| d.eq_ignore_ascii_case("true"))
            {
                "On".into()
            } else {
                "Off".into()
            }
        }
        _ => o.attribute("default").unwrap_or("").to_string(),
    };
    Some(SettingDef {
        label: o
            .attribute("label")
            .map_or_else(|| variable.clone(), str::to_string),
        variable,
        description: description(o),
        kind,
        default,
        choices,
    })
}

fn parse_setting(o: roxmltree::Node) -> Option<(String, SettingValue)> {
    let var = o.attribute("variable")?.to_string();
    let default = o.attribute("default").unwrap_or("");
    let value = match o
        .attribute("type")
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "boolean" => SettingValue::Bool(default.eq_ignore_ascii_case("true")),
        "integer" | "real" | "number" => SettingValue::Number(default.parse().unwrap_or(0.0)),
        "enum" => {
            let values: Vec<_> = o.children().filter(|n| n.has_tag_name("value")).collect();
            let chosen = values
                .iter()
                .find(|v| v.attribute("default") == Some("true"))
                .or(values.first())?;
            SettingValue::Text(chosen.text().unwrap_or("").trim().to_string())
        }
        _ => SettingValue::Text(default.to_string()),
    };
    Some((var, value))
}

/// A file's size and modified time, as `read_ports` last saw it.
type Stamp = Option<(u64, Option<std::time::SystemTime>)>;

/// The ports of each mapping file read so far (see [`Mapping::read_ports`]).
type PortsCache = std::sync::Mutex<HashMap<PathBuf, (Stamp, Vec<String>)>>;

static PORTS: std::sync::LazyLock<PortsCache> = std::sync::LazyLock::new(Default::default);

#[cfg(test)]
thread_local! {
    /// Mapping files this thread read for their ports, uncached.
    static PORT_READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<MixxxControllerPreset mixxxVersion="" schemaVersion="1">
  <info><name>Test Pad</name><author>me</author></info>
  <settings>
    <group label="Lights">
      <option variable="vuMeter" type="boolean" default="true" label="x"/>
      <option variable="color" type="enum" label="c">
        <value label="Off">off</value>
        <value label="Red" default="true">85</value>
      </option>
    </group>
    <option variable="steps" type="integer" default="4" min="1" max="8" label="s"/>
  </settings>
  <controller id="Test">
    <scriptfiles>
      <file filename="Test-scripts.js" functionprefix="Test"/>
    </scriptfiles>
    <controls>
      <control>
        <group>[Channel1]</group><key>play</key>
        <status>0x90</status><midino>0x0B</midino>
        <options><normal/></options>
      </control>
      <control>
        <group>[Channel1]</group><key>Test.jog</key>
        <status>0xB0</status><midino>33</midino>
        <options><Script-Binding/></options>
      </control>
      <control>
        <group>[Channel1]</group><key>rate</key>
        <status>0xB0</status><midino>0x00</midino>
        <options><fourteen-bit-msb/><soft-takeover/></options>
      </control>
    </controls>
    <outputs>
      <output>
        <group>[Channel1]</group><key>play_indicator</key>
        <status>0x90</status><midino>0x0B</midino>
        <on>0x7F</on><minimum>0.5</minimum>
      </output>
    </outputs>
  </controller>
</MixxxControllerPreset>"#;

    #[test]
    fn parses_bindings_settings_and_outputs() {
        let m = Mapping::parse(XML, Path::new("/maps")).unwrap();
        assert_eq!(m.name, "Test Pad");
        assert_eq!(m.scripts.len(), 2);
        assert_eq!(m.scripts[0].path, Path::new("/maps").join(REQUIRED_SCRIPT));
        assert_eq!(m.scripts[1].prefix, "Test");
        assert_eq!(
            m.settings,
            vec![
                ("vuMeter".into(), SettingValue::Bool(true)),
                ("color".into(), SettingValue::Text("85".into())),
                ("steps".into(), SettingValue::Number(4.0)),
            ]
        );
        assert_eq!(m.inputs[&(0x90, 0x0B)][0].key, "play");
        assert!(m.inputs[&(0x90, 0x0B)][0].options.is_empty());
        assert!(m.inputs[&(0xB0, 33)][0].options.has(Options::SCRIPT));
        let rate = &m.inputs[&(0xB0, 0)][0];
        assert!(rate.options.has(Options::FOURTEEN_BIT_MSB));
        assert!(rate.options.has(Options::SOFT_TAKEOVER));
        let o = &m.outputs[0];
        assert_eq!((o.status, o.control, o.on, o.off), (0x90, 0x0B, 0x7F, 0));
        assert_eq!((o.min, o.max), (0.5, 1.0));
        assert_eq!(m.category, None);
        assert_eq!(
            crate::browse::Category::of(&m, "Test Pad"),
            crate::browse::Category::Decks
        );
        let pads = XML.replacen("<controller", "<controller category=\"pads\"", 1);
        let m = Mapping::parse(&pads, Path::new("/maps")).unwrap();
        assert_eq!(m.category, Some(crate::browse::Category::Pads));
    }

    #[test]
    fn reads_the_bundled_mappings() {
        let dir = crate::default_mappings_dir().expect("bundled mappings");
        for file in [
            "Pioneer-DDJ-FLX4.opendj-mapping",
            "Allen and Heath Xone K2.opendj-mapping",
            "DJ TechTools MIDI Fighter Twister.opendj-mapping",
        ] {
            let m = Mapping::load(&dir.join(file)).unwrap();
            assert!(!m.inputs.is_empty(), "{file}");
            for s in &m.scripts {
                assert!(s.path.exists(), "{}", s.path.display());
            }
        }
    }

    /// The controller thread matches every MIDI port against every mapping
    /// each second: after the first time, no mapping file is read again
    /// for its ports (it was ~6,000 device file parses a port, each second).
    #[test]
    fn ports_are_read_once_per_mapping_file() {
        let dir = crate::default_mappings_dir().unwrap();
        let mappings = crate::manager::list_mappings(&dir);
        assert!(mappings.len() > 100);
        let reads = || PORT_READS.with(|n| n.get());
        crate::manager::match_mapping("XONE:K2", &mappings);
        let first = reads();
        assert!(first > 0);
        let start = std::time::Instant::now();
        for port in [
            "XONE:K2",
            "DDJ-FLX4",
            "Komplete Kontrol M32",
            "Nothing Here",
        ] {
            crate::manager::match_mapping(port, &mappings);
        }
        assert_eq!(reads(), first, "mapping files read again");
        assert!(start.elapsed() < std::time::Duration::from_millis(500));
    }

    #[test]
    fn a_changed_mapping_file_is_read_again() {
        let dir = std::env::temp_dir().join(format!("opendj-ports-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Pad.midi.xml");
        let with = |port: &str| {
            format!("<MixxxControllerPreset><info><name>Pad</name><ports><port>{port}</port></ports></info></MixxxControllerPreset>")
        };
        std::fs::write(&path, with("Pad A")).unwrap();
        assert_eq!(Mapping::read_ports(&path), ["Pad A"]);
        std::fs::write(&path, with("Pad Bee")).unwrap();
        assert_eq!(Mapping::read_ports(&path), ["Pad Bee"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
