//! openDJ's controller mapping format: one JSON file holding a mapping of
//! the DJ's own or one imported from another DJ app, either standing alone
//! or `based_on` a Mixxx mapping and holding only what it changes. A
//! superset of Mixxx's `.midi.xml`: [`OpenDjMapping::from_mixxx`] loses
//! nothing. The reference is `website/docs/src/content/docs/dev/mapping-format.md`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use opendj_mapping::modifiers::Span;
use serde_json::{json, Map, Value};

use crate::mapping::{Input, Mapping, Options, Output, ScriptFile, When, REQUIRED_SCRIPT};

pub const FORMAT: &str = "opendj-mapping";
pub const VERSION: u64 = 1;
/// What a shared mapping file is called: `My FLX4.opendj-mapping`.
pub const EXTENSION: &str = "opendj-mapping";

/// A MIDI message a row listens to or a light sends: `"90 0B"`, a 14-bit
/// pair `"B0 00+B0 20"` (MSB then LSB), or pitch bend `"E0"`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Midi {
    pub status: u8,
    pub number: u8,
    /// The second half of a 14-bit pair.
    pub lsb: Option<(u8, u8)>,
}

impl Midi {
    pub fn new(status: u8, number: u8) -> Self {
        Self {
            status,
            number,
            lsb: None,
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        let one = |t: &str| -> Option<(u8, u8)> {
            let mut parts = t.split_whitespace();
            let status = u8::from_str_radix(parts.next()?, 16).ok()?;
            let number = match parts.next() {
                Some(n) => u8::from_str_radix(n, 16).ok()?,
                // Pitch bend and channel pressure have no number.
                None if matches!(status & 0xF0, 0xE0 | 0xD0) => 0,
                None => return None,
            };
            if status < 0x80 || number > 0x7F || parts.next().is_some() {
                return None;
            }
            Some((status, number))
        };
        let (first, second) = match text.split_once('+') {
            Some((a, b)) => (a, Some(b)),
            None => (text, None),
        };
        let (status, number) = one(first)?;
        let lsb = match second {
            Some(b) => Some(one(b)?),
            None => None,
        };
        Some(Self {
            status,
            number,
            lsb,
        })
    }

    pub fn text(&self) -> String {
        let one = |s: u8, n: u8| {
            if matches!(s & 0xF0, 0xE0 | 0xD0) {
                format!("{s:02X}")
            } else {
                format!("{s:02X} {n:02X}")
            }
        };
        match self.lsb {
            Some((s, n)) => format!("{}+{}", one(self.status, self.number), one(s, n)),
            None => one(self.status, self.number),
        }
    }

    pub fn key(&self) -> (u8, u8) {
        (self.status, self.number)
    }
}

/// What a row does.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// A control, `[Channel1],play`, with Mixxx's option names.
    Bind {
        control: String,
        options: Vec<String>,
    },
    /// A function of the mapping's JavaScript, called with this group.
    Js { function: String, group: String },
    /// An openDJscript line.
    Script(String),
    /// Nothing: an `off` or `remove` row.
    Nothing,
}

/// What one MIDI message does on one layer.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub midi: Midi,
    /// The control's name in the app it came from: `PLAY_PAUSE`.
    pub name: String,
    /// Variables the row needs, as written: `"shift"`, `"m1=2 & m2=0"`.
    pub layer: String,
    pub when: When,
    pub action: Action,
    /// `"jump"`, `"pickup"` or `"scale"`.
    pub takeover: Option<String>,
    /// The part of the control's range the hardware covers, 0 to 1.
    pub range: Option<(f64, f64)>,
    /// How much a knob or fader's moves are smoothed, 0 to 0.9.
    pub smooth: f64,
    /// An encoder's steps times this; 0 for as sent.
    pub speed: f64,
    /// Kept but doing nothing, greyed in the editor.
    pub off: bool,
    /// The action as the other app wrote it.
    pub original: String,
    /// Why it's off.
    pub note: String,
    pub description: String,
    /// Takes the base mapping's bindings for this message away.
    pub remove: bool,
    /// A `script` row on a relative encoder (1 a click right, 127 a click
    /// left): the line gets the clicks, -1 or 1 or more, instead of a level.
    pub steps: bool,
    /// The row's deck is where its control sits (a column of a K2), so the
    /// mapping's `deck_order` picks it when used with four decks.
    pub by_position: bool,
    /// Fields this version doesn't know, kept when written back.
    pub extra: Map<String, Value>,
}

impl Row {
    pub fn new(midi: Midi, action: Action) -> Self {
        Self {
            midi,
            name: String::new(),
            layer: String::new(),
            when: When::Press,
            action,
            takeover: None,
            range: None,
            smooth: 0.0,
            speed: 0.0,
            off: false,
            original: String::new(),
            note: String::new(),
            description: String::new(),
            remove: false,
            steps: false,
            by_position: false,
            extra: Map::new(),
        }
    }

    /// A row for something openDJ can't do yet: kept greyed with the other
    /// app's text and why.
    pub fn unsupported(midi: Midi, name: &str, original: &str, note: &str) -> Self {
        Self {
            name: name.to_string(),
            off: true,
            original: original.to_string(),
            note: note.to_string(),
            ..Self::new(midi, Action::Nothing)
        }
    }

    pub fn bind(midi: Midi, control: &str, options: &[&str]) -> Self {
        Self::new(
            midi,
            Action::Bind {
                control: control.to_string(),
                options: options.iter().map(|o| o.to_string()).collect(),
            },
        )
    }

    pub fn script(midi: Midi, line: &str) -> Self {
        Self::new(midi, Action::Script(line.to_string()))
    }

    /// The layer's conditions: `("m1", Some(2.0))`, or `("shift", None)`
    /// for anything above 0.
    pub fn layer_conditions(&self) -> Vec<(String, Option<f64>)> {
        parse_layer(&self.layer)
    }
}

/// `"m1=2 & shift"` → `[("m1", Some(2)), ("shift", None)]`.
pub fn parse_layer(layer: &str) -> Vec<(String, Option<f64>)> {
    layer
        .split('&')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(|p| match p.split_once('=') {
            Some((name, v)) => (name.trim().to_string(), v.trim().parse().ok()),
            None => (p.to_string(), None),
        })
        .collect()
}

/// What drives a light.
#[derive(Clone, Debug, PartialEq)]
pub enum LightSource {
    /// Mixxx's `<output>`: `on` while the control is within `min..=max`.
    Bind {
        control: String,
        min: f64,
        max: f64,
        on: u8,
        off: u8,
    },
    /// Set by the mapping's JavaScript; listed for the editor.
    Js(String),
    /// An openDJscript line ending in `on`, `off`, `blink`, `color`, `led`.
    Script(String),
    Nothing,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Light {
    pub midi: Midi,
    pub name: String,
    pub source: LightSource,
    /// What `color 'name'` sends on this controller.
    pub colors: Vec<(String, u8)>,
    /// The colours are notes above this one, sent at full velocity (Xone
    /// K2), rather than velocities of this note.
    pub color_notes: bool,
    /// As for rows: the light's deck follows `deck_order`.
    pub by_position: bool,
    /// As for rows: a `script` light shows only while the layer holds, and
    /// is off otherwise.
    pub layer: String,
    pub off: bool,
    pub original: String,
    pub note: String,
    pub extra: Map<String, Value>,
}

impl Light {
    pub fn new(midi: Midi, source: LightSource) -> Self {
        Self {
            midi,
            name: String::new(),
            source,
            colors: Vec::new(),
            color_notes: false,
            by_position: false,
            layer: String::new(),
            off: false,
            original: String::new(),
            note: String::new(),
            extra: Map::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ControllerInfo {
    pub name: String,
    /// MIDI port names it matches.
    pub ports: Vec<String>,
    /// openDJ's drawing of it: `flx4`, `xone-k2`, `twister`.
    pub layout: Option<String>,
    /// What kind of controller it is: a [`crate::browse::Category`] slug.
    pub category: Option<String>,
    /// The USB HID devices an HID mapping runs on.
    pub hid: Vec<crate::hid::Product>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Imported {
    /// `VirtualDJ`, `Traktor`, `rekordbox`, `djay Pro`, `Mixxx`.
    pub app: String,
    pub file: String,
    pub date: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Variable {
    pub name: String,
    pub default: f64,
    /// Kept across restarts.
    pub saved: bool,
}

/// A mapping in openDJ's format.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OpenDjMapping {
    pub name: String,
    pub author: String,
    pub description: String,
    pub controller: ControllerInfo,
    /// The Mixxx mapping underneath, by file name.
    pub based_on: Option<String>,
    pub imported: Option<Imported>,
    /// JavaScript files as `(file, function prefix)`.
    pub scripts: Vec<(String, String)>,
    /// Mixxx's `<settings>` definitions and the DJ's `values`, as JSON.
    pub settings: Value,
    pub variables: Vec<Variable>,
    /// Whether the controller is used with two decks or four. Rows and
    /// lights on the layer `decks=2` or `decks=4` only work in that use, and
    /// the variable `decks` holds it.
    pub decks: Option<u8>,
    /// With four decks, the deck at each position from left to right:
    /// `[3, 1, 2, 4]` as on openDJ's 4-Deck screen.
    pub deck_order: Option<[u8; 4]>,
    pub rows: Vec<Row>,
    pub lights: Vec<Light>,
    /// In a shared file: script files (and a `based_on` mapping openDJ
    /// doesn't ship) by file name.
    pub sources: BTreeMap<String, String>,
    pub extra: Map<String, Value>,
}

fn take_str(o: &mut Map<String, Value>, key: &str) -> String {
    match o.remove(key) {
        Some(Value::String(s)) => s,
        _ => String::new(),
    }
}

fn take_bool(o: &mut Map<String, Value>, key: &str) -> bool {
    matches!(o.remove(key), Some(Value::Bool(true)))
}

fn put(o: &mut Map<String, Value>, key: &str, value: &str) {
    if !value.is_empty() {
        o.insert(key.into(), json!(value));
    }
}

impl Row {
    fn from_json(v: &Value) -> Result<Self, String> {
        let mut o = v.as_object().cloned().ok_or("a row isn't an object")?;
        let midi_text = take_str(&mut o, "midi");
        let midi = Midi::parse(&midi_text).ok_or_else(|| format!("bad midi '{midi_text}'"))?;
        let options: Vec<String> = match o.remove("options") {
            Some(Value::Array(a)) => a
                .iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect(),
            _ => Vec::new(),
        };
        let group = take_str(&mut o, "group");
        let action = if let Some(Value::String(c)) = o.remove("bind") {
            Action::Bind {
                control: c,
                options,
            }
        } else if let Some(Value::String(f)) = o.remove("js") {
            Action::Js { function: f, group }
        } else if let Some(Value::String(s)) = o.remove("script") {
            // A script row's options (`button`) stay with it.
            if !options.is_empty() {
                o.insert("options".into(), json!(options));
            }
            Action::Script(s)
        } else {
            Action::Nothing
        };
        let when_text = take_str(&mut o, "when");
        let when = When::from_name(&when_text).ok_or_else(|| format!("bad when '{when_text}'"))?;
        let takeover = match take_str(&mut o, "takeover") {
            t if t.is_empty() => None,
            t => Some(t),
        };
        let range = match o.remove("range") {
            Some(Value::Array(a)) if a.len() == 2 => {
                Some((a[0].as_f64().unwrap_or(0.0), a[1].as_f64().unwrap_or(1.0)))
            }
            _ => None,
        };
        Ok(Self {
            midi,
            name: take_str(&mut o, "name"),
            layer: take_str(&mut o, "layer"),
            when,
            action,
            takeover,
            range,
            smooth: o.remove("smooth").and_then(|v| v.as_f64()).unwrap_or(0.0),
            speed: o.remove("speed").and_then(|v| v.as_f64()).unwrap_or(0.0),
            off: take_bool(&mut o, "off"),
            original: take_str(&mut o, "original"),
            note: take_str(&mut o, "note"),
            description: take_str(&mut o, "description"),
            remove: take_bool(&mut o, "remove"),
            steps: take_bool(&mut o, "steps"),
            by_position: take_bool(&mut o, "by_position"),
            extra: o,
        })
    }

    fn to_json(&self) -> Value {
        let mut o = Map::new();
        o.insert("midi".into(), json!(self.midi.text()));
        put(&mut o, "name", &self.name);
        put(&mut o, "layer", &self.layer);
        if self.when != When::Press {
            o.insert("when".into(), json!(self.when.name()));
        }
        match &self.action {
            Action::Bind { control, options } => {
                o.insert("bind".into(), json!(control));
                if !options.is_empty() {
                    o.insert("options".into(), json!(options));
                }
            }
            Action::Js { function, group } => {
                o.insert("js".into(), json!(function));
                put(&mut o, "group", group);
            }
            Action::Script(s) => {
                o.insert("script".into(), json!(s));
            }
            Action::Nothing => {}
        }
        if let Some(t) = &self.takeover {
            o.insert("takeover".into(), json!(t));
        }
        if let Some((a, b)) = self.range {
            o.insert("range".into(), json!([a, b]));
        }
        if self.smooth > 0.0 {
            o.insert("smooth".into(), json!(self.smooth));
        }
        if self.speed > 0.0 {
            o.insert("speed".into(), json!(self.speed));
        }
        if self.off {
            o.insert("off".into(), json!(true));
        }
        put(&mut o, "original", &self.original);
        put(&mut o, "note", &self.note);
        put(&mut o, "description", &self.description);
        if self.steps {
            o.insert("steps".into(), json!(true));
        }
        if self.by_position {
            o.insert("by_position".into(), json!(true));
        }
        if self.remove {
            o.insert("remove".into(), json!(true));
        }
        for (k, v) in &self.extra {
            o.entry(k.clone()).or_insert(v.clone());
        }
        Value::Object(o)
    }
}

impl Light {
    fn from_json(v: &Value) -> Result<Self, String> {
        let mut o = v.as_object().cloned().ok_or("a light isn't an object")?;
        let midi_text = take_str(&mut o, "midi");
        let midi = Midi::parse(&midi_text).ok_or_else(|| format!("bad midi '{midi_text}'"))?;
        let num =
            |o: &Map<String, Value>, k: &str, d: f64| o.get(k).and_then(Value::as_f64).unwrap_or(d);
        let source = if let Some(Value::String(c)) = o.remove("bind") {
            let s = LightSource::Bind {
                control: c,
                min: num(&o, "min", 0.5),
                max: num(&o, "max", 1.0),
                on: num(&o, "on_value", 127.0) as u8,
                off: num(&o, "off_value", 0.0) as u8,
            };
            for k in ["min", "max", "on_value", "off_value"] {
                o.remove(k);
            }
            s
        } else if let Some(Value::String(f)) = o.remove("js") {
            LightSource::Js(f)
        } else if let Some(Value::String(s)) = o.remove("script") {
            LightSource::Script(s)
        } else {
            LightSource::Nothing
        };
        let colors = match o.remove("colors") {
            Some(Value::Object(c)) => c
                .iter()
                .filter_map(|(k, v)| v.as_u64().map(|n| (k.clone(), n.min(127) as u8)))
                .collect(),
            _ => Vec::new(),
        };
        Ok(Self {
            midi,
            name: take_str(&mut o, "name"),
            source,
            colors,
            color_notes: take_bool(&mut o, "color_notes"),
            by_position: take_bool(&mut o, "by_position"),
            layer: take_str(&mut o, "layer"),
            off: take_bool(&mut o, "off"),
            original: take_str(&mut o, "original"),
            note: take_str(&mut o, "note"),
            extra: o,
        })
    }

    fn to_json(&self) -> Value {
        let mut o = Map::new();
        o.insert("midi".into(), json!(self.midi.text()));
        put(&mut o, "name", &self.name);
        match &self.source {
            LightSource::Bind {
                control,
                min,
                max,
                on,
                off,
            } => {
                o.insert("bind".into(), json!(control));
                o.insert("min".into(), json!(min));
                o.insert("max".into(), json!(max));
                o.insert("on_value".into(), json!(on));
                o.insert("off_value".into(), json!(off));
            }
            LightSource::Js(f) => {
                o.insert("js".into(), json!(f));
            }
            LightSource::Script(s) => {
                o.insert("script".into(), json!(s));
            }
            LightSource::Nothing => {}
        }
        if !self.colors.is_empty() {
            let c: Map<String, Value> = self
                .colors
                .iter()
                .map(|(k, v)| (k.clone(), json!(v)))
                .collect();
            o.insert("colors".into(), Value::Object(c));
        }
        if self.color_notes {
            o.insert("color_notes".into(), json!(true));
        }
        if self.by_position {
            o.insert("by_position".into(), json!(true));
        }
        put(&mut o, "layer", &self.layer);
        if self.off {
            o.insert("off".into(), json!(true));
        }
        put(&mut o, "original", &self.original);
        put(&mut o, "note", &self.note);
        for (k, v) in &self.extra {
            o.entry(k.clone()).or_insert(v.clone());
        }
        Value::Object(o)
    }
}

/// Whether a row's `layer` is a version 2 condition rather than version 1
/// variables (`shift & m1=2`): it compares with `==`, `!=`, `<` or `>`, or
/// uses `|`, `!` or brackets.
pub fn is_condition(layer: &str) -> bool {
    ["==", "!=", "<", ">", "|", "!", "("]
        .iter()
        .any(|t| layer.contains(t))
}

/// A version 1 layer as a condition: `shift & m1=2`.
fn layer_condition(layer: &[(String, Option<f64>)]) -> opendj_mapping::Condition {
    use opendj_mapping::condition::Op;
    use opendj_mapping::{Condition, Value as V};
    Condition::And(
        layer
            .iter()
            .map(|(n, v)| match v {
                Some(v) => Condition::Compare(n.clone(), Op::Eq, V::Number(*v)),
                None => Condition::Name(n.clone()),
            })
            .collect(),
    )
}

/// A device file by its `name` or file name: from a mapping's `sources`,
/// beside it, or in a `devices` folder beside it.
pub fn find_device<'s>(
    name: &str,
    sources: impl IntoIterator<Item = (&'s String, &'s String)>,
    dir: Option<&Path>,
) -> Option<opendj_mapping::Device> {
    let wanted = |d: &opendj_mapping::Device, file: &str| {
        d.name == name || file == name || file.strip_suffix(".opendj-device") == Some(name)
    };
    for (file, text) in sources {
        if let Ok(d) = opendj_mapping::Device::from_json(text) {
            if wanted(&d, file) {
                return Some(d);
            }
        }
    }
    // Then beside the mapping, and last among the bundled device files, so
    // a mapping added from a file or opendj.app finds its controller too.
    let mut folders: Vec<PathBuf> = dir
        .map(|d| vec![d.to_path_buf(), d.join("devices")])
        .unwrap_or_default();
    if let Some(bundled) = crate::default_mappings_dir() {
        let bundled = bundled.join("devices");
        if !folders.contains(&bundled) {
            folders.push(bundled);
        }
    }
    for folder in folders {
        let direct = folder.join(name);
        for path in [direct.clone(), direct.with_extension("opendj-device")] {
            if let Ok(text) = std::fs::read_to_string(&path) {
                if let Ok(d) = opendj_mapping::Device::from_json(&text) {
                    return Some(d);
                }
            }
        }
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        for e in entries.flatten() {
            let path = e.path();
            if path.extension().and_then(|x| x.to_str()) != Some("opendj-device") {
                continue;
            }
            let file = path
                .file_name()
                .and_then(|f| f.to_str())
                .unwrap_or_default();
            if let Some(d) = std::fs::read_to_string(&path)
                .ok()
                .and_then(|t| opendj_mapping::Device::from_json(&t).ok())
            {
                if wanted(&d, file) {
                    return Some(d);
                }
            }
        }
    }
    None
}

/// Splits `[Channel1],play` into its group and key. Groups may hold
/// brackets of their own: `[QuickEffectRack1_[Channel1]],super1`.
pub fn split_control(control: &str) -> Option<(String, String)> {
    let (group, key) = control.split_once("],")?;
    group
        .starts_with('[')
        .then(|| (format!("{group}]"), key.trim().to_string()))
}

/// The variable that holds whether the controller is used with two decks or
/// four (see [`OpenDjMapping::decks`]).
pub const DECKS: &str = "decks";

/// `text` with the decks 1 to 4 it names (`deck 2`, `[Channel2]`, effect
/// unit 2) moved to `order`: deck n becomes `order[n - 1]`.
pub fn reorder_decks(text: &str, order: [u8; 4]) -> String {
    const BEFORE: [&str; 3] = ["deck ", "[Channel", "EffectUnit"];
    let b = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < b.len() {
        let hit = BEFORE
            .iter()
            .find(|p| text[i..].starts_with(*p))
            .map(|p| p.len());
        if let Some(n) = hit {
            let d = i + n;
            let digit = b.get(d).filter(|c| (b'1'..=b'4').contains(c));
            let alone = !b.get(d + 1).is_some_and(|c| c.is_ascii_digit());
            if let (Some(&c), true) = (digit, alone) {
                out.push_str(&text[i..d]);
                out.push((b'0' + order[(c - b'1') as usize]) as char);
                i = d + 1;
                continue;
            }
        }
        let ch = text[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

impl OpenDjMapping {
    /// The rows and lights for the decks the controller is used with: those
    /// on the other use's layer go, the `decks=` condition goes from the
    /// rest, and with four decks the ones `by_position` follow `deck_order`.
    pub fn for_decks(&self) -> (Vec<Row>, Vec<Light>) {
        let order = match (self.decks, self.deck_order) {
            (Some(4), Some(o)) => Some(o),
            _ => None,
        };
        let v2 = self.runs_conditions();
        // The layer without its `decks=` part, or None when it's for the
        // other use.
        let layer_for = |layer: &str| -> Option<String> {
            // A version 2 condition is evaluated as written.
            if v2 || is_condition(layer) {
                return Some(layer.to_string());
            }
            let Some(d) = self.decks else {
                return Some(layer.to_string());
            };
            let conds = parse_layer(layer);
            if conds
                .iter()
                .any(|(n, v)| n == DECKS && v.is_some_and(|v| v != d as f64))
            {
                return None;
            }
            Some(
                conds
                    .into_iter()
                    .filter(|(n, _)| n != DECKS)
                    .map(|(n, v)| match v {
                        Some(v) => format!("{n}={v}"),
                        None => n,
                    })
                    .collect::<Vec<_>>()
                    .join(" & "),
            )
        };
        let rows = self
            .rows
            .iter()
            .filter_map(|r| {
                let mut r = r.clone();
                r.layer = layer_for(&r.layer)?;
                if let (Some(o), true) = (order, r.by_position) {
                    r.action = match r.action {
                        Action::Bind { control, options } => Action::Bind {
                            control: reorder_decks(&control, o),
                            options,
                        },
                        Action::Script(line) => Action::Script(reorder_decks(&line, o)),
                        a => a,
                    };
                }
                Some(r)
            })
            .collect();
        let lights = self
            .lights
            .iter()
            .filter_map(|l| {
                let mut l = l.clone();
                l.layer = layer_for(&l.layer)?;
                if !v2 && !l.layer.is_empty() {
                    if let LightSource::Script(line) = &l.source {
                        let conds: Vec<String> = parse_layer(&l.layer)
                            .into_iter()
                            .map(|(n, v)| match v {
                                Some(v) => format!("var '{n}' {v}"),
                                None => format!("var '{n}'"),
                            })
                            .collect();
                        l.source =
                            LightSource::Script(format!("({} ? {line} : off)", conds.join(" & ")));
                    }
                    l.layer.clear();
                }
                if let (Some(o), true) = (order, l.by_position) {
                    l.source = match l.source {
                        LightSource::Bind {
                            control,
                            min,
                            max,
                            on,
                            off,
                        } => LightSource::Bind {
                            control: reorder_decks(&control, o),
                            min,
                            max,
                            on,
                            off,
                        },
                        LightSource::Script(line) => LightSource::Script(reorder_decks(&line, o)),
                        s => s,
                    };
                }
                Some(l)
            })
            .collect();
        (rows, lights)
    }

    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
            ..Default::default()
        }
    }

    /// Reads a mapping, including the files openDJ 0.4 wrote (`name`,
    /// `based_on`, `changes`, no `format`).
    pub fn from_json(v: &Value) -> Result<Self, String> {
        let mut o = v.as_object().cloned().ok_or("not a JSON object")?;
        match o.remove("format") {
            Some(Value::String(f)) if f == FORMAT => {}
            None => {}
            Some(_) => return Err("not an openDJ mapping".into()),
        }
        let version = o.remove("version").and_then(|v| v.as_u64()).unwrap_or(1);
        if version == opendj_mapping::mapping::VERSION {
            return Self::from_v2(v.clone(), None);
        }
        if version > VERSION {
            return Err(format!(
                "made by a newer openDJ (format version {version}); update openDJ to open it"
            ));
        }
        let mut rows = Vec::new();
        for key in ["rows", "changes"] {
            if let Some(Value::Array(a)) = o.remove(key) {
                for r in &a {
                    rows.push(Row::from_json(r)?);
                }
            }
        }
        let mut lights = Vec::new();
        if let Some(Value::Array(a)) = o.remove("lights") {
            for l in &a {
                lights.push(Light::from_json(l)?);
            }
        }
        let controller = match o.remove("controller") {
            Some(Value::Object(mut c)) => ControllerInfo {
                name: take_str(&mut c, "name"),
                ports: c
                    .get("ports")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(|p| p.as_str().map(str::to_string))
                            .collect()
                    })
                    .unwrap_or_default(),
                layout: c.get("layout").and_then(Value::as_str).map(str::to_string),
                category: c
                    .get("category")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                hid: c
                    .get("hid")
                    .and_then(|h| {
                        serde_json::from_value::<Vec<opendj_mapping::mapping::HidProduct>>(
                            h.clone(),
                        )
                        .ok()
                    })
                    .unwrap_or_default()
                    .iter()
                    .filter_map(crate::hid::Product::from_v2)
                    .collect(),
            },
            _ => ControllerInfo::default(),
        };
        let imported = match o.remove("imported") {
            Some(Value::Object(mut i)) => Some(Imported {
                app: take_str(&mut i, "app"),
                file: take_str(&mut i, "file"),
                date: take_str(&mut i, "date"),
            }),
            _ => None,
        };
        let scripts = match o.remove("scripts") {
            Some(Value::Array(a)) => a
                .iter()
                .filter_map(|s| {
                    Some((
                        s["file"].as_str()?.to_string(),
                        s["prefix"].as_str().unwrap_or("").to_string(),
                    ))
                })
                .collect(),
            _ => Vec::new(),
        };
        let variables = match o.remove("variables") {
            Some(Value::Object(vars)) => vars
                .iter()
                .map(|(name, v)| Variable {
                    name: name.clone(),
                    default: v["default"].as_f64().unwrap_or(0.0),
                    saved: v["saved"].as_bool().unwrap_or(false),
                })
                .collect(),
            _ => Vec::new(),
        };
        let sources = match o.remove("sources") {
            Some(Value::Object(s)) => s
                .iter()
                .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
                .collect(),
            _ => BTreeMap::new(),
        };
        let based_on = match take_str(&mut o, "based_on") {
            b if b.is_empty() => None,
            b => Some(b),
        };
        Ok(Self {
            name: take_str(&mut o, "name"),
            author: take_str(&mut o, "author"),
            description: take_str(&mut o, "description"),
            controller,
            based_on,
            imported,
            scripts,
            settings: o.remove("settings").unwrap_or(Value::Null),
            variables,
            decks: o
                .remove("decks")
                .and_then(|d| d.as_u64())
                .filter(|d| *d == 2 || *d == 4)
                .map(|d| d as u8),
            deck_order: o.remove("deck_order").and_then(|d| {
                let a: Vec<u8> = d
                    .as_array()?
                    .iter()
                    .filter_map(|x| x.as_u64())
                    .map(|x| x as u8)
                    .collect();
                let mut sorted = a.clone();
                sorted.sort_unstable();
                (sorted == [1, 2, 3, 4]).then(|| [a[0], a[1], a[2], a[3]])
            }),
            rows,
            lights,
            sources,
            extra: o,
        })
    }

    pub fn to_json(&self) -> Value {
        let mut o = Map::new();
        o.insert("format".into(), json!(FORMAT));
        o.insert("version".into(), json!(VERSION));
        o.insert("name".into(), json!(self.name));
        put(&mut o, "author", &self.author);
        put(&mut o, "description", &self.description);
        let c = &self.controller;
        if !c.name.is_empty()
            || !c.ports.is_empty()
            || c.layout.is_some()
            || c.category.is_some()
            || !c.hid.is_empty()
        {
            let mut m = Map::new();
            put(&mut m, "name", &c.name);
            if !c.ports.is_empty() {
                m.insert("ports".into(), json!(c.ports));
            }
            if let Some(l) = &c.layout {
                m.insert("layout".into(), json!(l));
            }
            if let Some(cat) = &c.category {
                m.insert("category".into(), json!(cat));
            }
            if !c.hid.is_empty() {
                let hid: Vec<_> = c.hid.iter().map(crate::hid::Product::to_v2).collect();
                m.insert("hid".into(), json!(hid));
            }
            o.insert("controller".into(), Value::Object(m));
        }
        if let Some(b) = &self.based_on {
            o.insert("based_on".into(), json!(b));
        }
        if let Some(i) = &self.imported {
            let mut m = Map::new();
            put(&mut m, "app", &i.app);
            put(&mut m, "file", &i.file);
            put(&mut m, "date", &i.date);
            o.insert("imported".into(), Value::Object(m));
        }
        if !self.scripts.is_empty() {
            let s: Vec<Value> = self
                .scripts
                .iter()
                .map(|(f, p)| json!({ "file": f, "prefix": p }))
                .collect();
            o.insert("scripts".into(), json!(s));
        }
        if !self.settings.is_null() {
            o.insert("settings".into(), self.settings.clone());
        }
        if !self.variables.is_empty() {
            let v: Map<String, Value> = self
                .variables
                .iter()
                .map(|v| {
                    (
                        v.name.clone(),
                        json!({ "default": v.default, "saved": v.saved }),
                    )
                })
                .collect();
            o.insert("variables".into(), Value::Object(v));
        }
        if let Some(d) = self.decks {
            o.insert("decks".into(), json!(d));
        }
        if let Some(order) = self.deck_order {
            o.insert("deck_order".into(), json!(order));
        }
        o.insert(
            "rows".into(),
            Value::Array(self.rows.iter().map(Row::to_json).collect()),
        );
        if !self.lights.is_empty() {
            o.insert(
                "lights".into(),
                Value::Array(self.lights.iter().map(Light::to_json).collect()),
            );
        }
        if !self.sources.is_empty() {
            o.insert("sources".into(), json!(self.sources));
        }
        for (k, v) in &self.extra {
            o.entry(k.clone()).or_insert(v.clone());
        }
        Value::Object(o)
    }

    pub fn read(path: &Path) -> Result<Self, String> {
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        let v: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        if v.get("version").and_then(Value::as_u64) == Some(opendj_mapping::mapping::VERSION) {
            return Self::from_v2(v, path.parent());
        }
        Self::from_json(&v)
    }

    /// A version 2 mapping (the open spec), read through `opendj-mapping`
    /// and run by the version 1 runtime with its conditions and typed
    /// modifiers (see [`OpenDjMapping::runs_conditions`]): control names
    /// become MIDI through its device file, found by name or file name
    /// beside the mapping, in a `devices` folder there, or in the file's own
    /// `sources`. Controls that can't be found are printed.
    pub fn from_v2(v: Value, dir: Option<&Path>) -> Result<Self, String> {
        let m = opendj_mapping::Mapping::from_value(v)?;
        let device = match &m.device {
            Some(name) => Some(
                find_device(name, &m.sources, dir)
                    .ok_or_else(|| format!("the device file '{name}' wasn't found"))?,
            ),
            None => None,
        };
        let out = opendj_mapping::downgrade::for_runtime(&m, device.as_ref());
        for line in &out.report {
            eprintln!("{}: {line}", m.name);
        }
        Self::from_json(&out.value)
    }

    pub fn write(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(path, serde_json::to_vec_pretty(&self.to_json())?)
    }

    /// A Mixxx mapping in this format, with nothing lost.
    pub fn from_mixxx(m: &Mapping) -> Self {
        let mut keys: Vec<(u8, u8)> = m.inputs.keys().copied().collect();
        keys.sort();
        let mut rows: Vec<Row> = Vec::new();
        // The other halves of 14-bit pairs already written.
        let mut paired: Vec<((u8, u8), String, String)> = Vec::new();
        for key in keys {
            for input in &m.inputs[&key] {
                let o = input.options;
                let mut midi = Midi::new(key.0, key.1);
                if o.has(Options::FOURTEEN_BIT_LSB) || o.has(Options::FOURTEEN_BIT_MSB) {
                    let id = (key, input.group.clone(), input.key.clone());
                    if paired.contains(&id) {
                        continue;
                    }
                    let want_lsb = o.has(Options::FOURTEEN_BIT_MSB);
                    let other = m.inputs.iter().find_map(|(k, list)| {
                        list.iter()
                            .find(|i| {
                                i.group == input.group
                                    && i.key == input.key
                                    && if want_lsb {
                                        i.options.has(Options::FOURTEEN_BIT_LSB)
                                    } else {
                                        i.options.has(Options::FOURTEEN_BIT_MSB)
                                    }
                            })
                            .map(|_| *k)
                    });
                    if let Some(k) = other {
                        paired.push((k, input.group.clone(), input.key.clone()));
                        midi = if want_lsb {
                            Midi {
                                lsb: Some(k),
                                ..midi
                            }
                        } else {
                            Midi {
                                status: k.0,
                                number: k.1,
                                lsb: Some(key),
                            }
                        };
                    }
                }
                let names: Vec<String> = Options::new(
                    o.bits()
                        & !(Options::SCRIPT
                            | Options::FOURTEEN_BIT_MSB
                            | Options::FOURTEEN_BIT_LSB),
                )
                .names()
                .into_iter()
                .map(str::to_string)
                .collect();
                let action = if o.has(Options::SCRIPT) {
                    Action::Js {
                        function: input.key.clone(),
                        group: input.group.clone(),
                    }
                } else {
                    Action::Bind {
                        control: format!("{},{}", input.group, input.key),
                        options: names,
                    }
                };
                let mut row = Row::new(midi, action);
                row.description = input.description.clone();
                rows.push(row);
            }
        }
        let lights = m
            .outputs
            .iter()
            .map(|o| {
                Light::new(
                    Midi::new(o.status, o.control),
                    LightSource::Bind {
                        control: format!("{},{}", o.group, o.key),
                        min: o.min,
                        max: o.max,
                        on: o.on,
                        off: o.off,
                    },
                )
            })
            .collect();
        let settings: Vec<Value> = m
            .setting_defs
            .iter()
            .map(|d| {
                json!({
                    "variable": d.variable,
                    "type": d.kind,
                    "label": d.label,
                    "default": d.default,
                    "choices": d.choices,
                    "description": d.description,
                })
            })
            .collect();
        let file = m
            .path
            .file_name()
            .map(|f| f.to_string_lossy().into_owned())
            .unwrap_or_default();
        Self {
            name: m.name.clone(),
            author: m.author.clone(),
            imported: Some(Imported {
                app: "Mixxx".into(),
                file,
                date: String::new(),
            }),
            scripts: m
                .scripts
                .iter()
                .filter(|s| !s.path.ends_with(REQUIRED_SCRIPT))
                .map(|s| {
                    (
                        s.path
                            .file_name()
                            .map(|f| f.to_string_lossy().into_owned())
                            .unwrap_or_default(),
                        s.prefix.clone(),
                    )
                })
                .collect(),
            settings: if settings.is_empty() {
                Value::Null
            } else {
                json!({ "options": settings })
            },
            rows,
            lights,
            ..Default::default()
        }
    }

    /// Whether rows' and lights' `layer` are version 2 conditions, with
    /// typed modifiers: a version 2 file read for openDJ's runtime
    /// ([`OpenDjMapping::from_v2`]) has `modifiers`.
    pub fn runs_conditions(&self) -> bool {
        self.extra.get("modifiers").is_some_and(Value::is_object)
    }

    /// The version 2 condition in a row's or light's `layer`, layers
    /// expanded, and its number of terms. One that doesn't read never holds.
    fn condition(
        &self,
        v2: bool,
        layer: &str,
        layers: &BTreeMap<String, opendj_mapping::Condition>,
    ) -> (Option<opendj_mapping::Condition>, usize) {
        if !(v2 || is_condition(layer)) || layer.trim().is_empty() {
            return (None, 0);
        }
        let c = opendj_mapping::Condition::parse(layer)
            .or_else(|e| match is_condition(layer) {
                true => Err(e),
                false => opendj_mapping::Condition::from_v1_layer(layer),
            })
            .map(|c| c.expand(layers))
            .unwrap_or_else(|_| opendj_mapping::Condition::Name(String::new()));
        let terms = c.terms(&BTreeMap::new());
        (Some(c), terms)
    }

    /// The mapping as a controller runs it: `base` (the `based_on` Mixxx
    /// mapping, loaded by the caller) with the rows and lights put over it.
    /// Script files are looked up in `scripts_dir`.
    pub fn build(&self, base: Option<&Mapping>, scripts_dir: &Path) -> Mapping {
        let mut m = match base {
            Some(b) => b.clone(),
            None => Mapping {
                name: String::new(),
                author: String::new(),
                path: Default::default(),
                scripts: Vec::new(),
                settings: Vec::new(),
                setting_defs: Vec::new(),
                inputs: Default::default(),
                outputs: Vec::new(),
                products: Vec::new(),
                category: None,
                variables: Vec::new(),
                modifiers: Vec::new(),
                most_terms: false,
                on_connect: Vec::new(),
                clock: false,
                on_disconnect: Vec::new(),
                screens: Vec::new(),
                displays: Vec::new(),
            },
        };
        m.name = self.name.clone();
        // A converted Mixxx file keeps its `<settings>` as XML; the
        // script reads them with engine.getSetting.
        if let Some(xml) = self.settings.get("mixxx_xml").and_then(Value::as_str) {
            let (settings, defs) = crate::mapping::settings_from_xml(xml);
            for (name, value) in settings {
                m.settings.retain(|(n, _)| n != &name);
                m.settings.push((name, value));
            }
            for d in defs {
                m.setting_defs.retain(|x| x.variable != d.variable);
                m.setting_defs.push(d);
            }
        }
        if let Some(c) = self
            .controller
            .category
            .as_deref()
            .and_then(crate::browse::Category::from_slug)
        {
            m.category = Some(c);
        }
        if !self.author.is_empty() {
            m.author = self.author.clone();
        }
        if !self.controller.hid.is_empty() {
            m.products = self.controller.hid.clone();
        }
        // Set-up messages (a version 2 mapping's and its device file's).
        let messages = |key: &str| -> Vec<Vec<u8>> {
            self.extra
                .get(key)
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .filter_map(opendj_mapping::midi::message)
                        .collect()
                })
                .unwrap_or_default()
        };
        if let Some(Value::Bool(on)) = self.extra.get("clock") {
            m.clock = *on;
        }
        if self.extra.contains_key("on_connect") {
            m.on_connect = messages("on_connect");
        }
        if self.extra.contains_key("on_disconnect") {
            m.on_disconnect = messages("on_disconnect");
        }
        if let Some(Value::Array(a)) = self.extra.get("screens") {
            m.screens = a
                .iter()
                .filter_map(crate::screen::Screen::from_json)
                .collect();
        }
        if let Some(Value::Array(a)) = self.extra.get("displays") {
            m.displays = a
                .iter()
                .filter_map(crate::display::DisplayDef::from_json)
                .collect();
            // A USB screen on a device the file doesn't match by USB: the
            // HID device it runs on.
            let ids: Vec<String> = m
                .products
                .iter()
                .map(|p| format!("{:04x}:{:04x}", p.vendor_id, p.product_id))
                .collect();
            for d in &mut m.displays {
                if d.usb.is_empty() {
                    d.usb = ids.clone();
                }
            }
        }
        for (file, prefix) in &self.scripts {
            if m.scripts.is_empty() {
                m.scripts.push(ScriptFile {
                    path: scripts_dir.join(REQUIRED_SCRIPT),
                    prefix: String::new(),
                });
            }
            let path = scripts_dir.join(file);
            if !m.scripts.iter().any(|s| s.path == path) {
                m.scripts.push(ScriptFile {
                    path,
                    prefix: prefix.clone(),
                });
            }
        }
        for v in &self.variables {
            m.variables.retain(|(n, _)| n != &v.name);
            m.variables.push((v.name.clone(), v.default));
        }
        if let Some(d) = self.decks {
            m.variables.retain(|(n, _)| n != DECKS);
            m.variables.push((DECKS.into(), d as f64));
        }
        let (rows, lights) = self.for_decks();
        let layers: BTreeMap<String, opendj_mapping::Condition> = self
            .extra
            .get("layers")
            .and_then(Value::as_object)
            .map(|o| {
                o.iter()
                    .filter_map(|(k, v)| {
                        Some((
                            k.clone(),
                            opendj_mapping::Condition::parse(v.as_str()?).ok()?,
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default();
        if let Some(Value::Object(mods)) = self.extra.get("modifiers") {
            m.most_terms = true;
            m.modifiers = mods
                .iter()
                .filter_map(|(name, v)| crate::modifiers::Def::from_json(name, v))
                .collect();
            for d in &m.modifiers {
                m.variables.retain(|(n, _)| n != &d.name);
                m.variables.push((d.name.clone(), d.default));
            }
        }
        // Rows over a version 2 mapping take its conditions too.
        let v2 = m.most_terms;

        // First the base's bindings the rows replace go, so rows of this
        // file sharing a message all stay.
        let own_messages: Vec<(u8, u8)> = rows.iter().map(|r| r.midi.key()).collect();
        for row in rows.iter().filter(|r| !r.off) {
            let layer = row.layer_conditions();
            let mut keys = vec![row.midi.key()];
            keys.extend(row.midi.lsb);
            // A note-on row also takes over the base's note-off binding of
            // the same note, unless the file has a row of its own for it.
            if row.midi.status & 0xF0 == 0x90 {
                let off = (0x80 | (row.midi.status & 0x0F), row.midi.number);
                if !own_messages.contains(&off) {
                    keys.push(off);
                }
            }
            // An import says everything the message does on every layer, so
            // the base's bindings of it all go; the DJ's own rows replace
            // only the layer and press they're on.
            let whole = self.imported.is_some();
            for k in &keys {
                if let Some(list) = m.inputs.get_mut(k) {
                    list.retain(|i| !whole && !(i.layer == layer && i.when == row.when));
                    if list.is_empty() {
                        m.inputs.remove(k);
                    }
                }
            }
        }
        for row in rows.iter().filter(|r| !r.off && !r.remove) {
            let layer = row.layer_conditions();
            let (condition, terms) = self.condition(v2, &row.layer, &layers);
            // The device control's encoding, for an encoder's rows.
            let encoding = match row.extra.get("encoding").and_then(Value::as_str) {
                Some("rel64") => Options::REL64,
                Some("signbit") => Options::SIGNBIT,
                Some("twos") => Options::DIFF,
                _ => 0,
            };
            let fine = row
                .extra
                .get("fine")
                .and_then(Value::as_str)
                .and_then(|t| self.condition(true, t, &layers).0);
            let base_input = Input {
                layer: layer.clone(),
                if_text: if condition.is_some() {
                    row.layer.trim().to_string()
                } else {
                    String::new()
                },
                condition,
                terms,
                when: row.when,
                name: row.name.clone(),
                description: row.description.clone(),
                feel: crate::mapping::Feel {
                    range: row.range,
                    smooth: row.smooth.clamp(0.0, 0.9),
                    speed: row.speed.max(0.0),
                    accel: row
                        .extra
                        .get("accel")
                        .and_then(Value::as_f64)
                        .unwrap_or(0.0)
                        .clamp(0.0, 1.0),
                    curve: row
                        .extra
                        .get("curve")
                        .and_then(opendj_mapping::mapping::curve_power)
                        .filter(|p| *p != 1.0),
                },
                fine,
                repeat: row
                    .extra
                    .get("repeat")
                    .and_then(Value::as_str)
                    .and_then(Span::parse)
                    .map(|every| {
                        let delay = row
                            .extra
                            .get("repeat_delay")
                            .and_then(Value::as_str)
                            .and_then(Span::parse)
                            .unwrap_or(Span::Time(std::time::Duration::from_millis(400)));
                        (delay, every)
                    }),
                velocity: row
                    .extra
                    .get("velocity")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                ..Default::default()
            };
            match &row.action {
                Action::Bind { control, options } => {
                    let Some((group, key)) = split_control(control) else {
                        continue;
                    };
                    let mut bits = Options::from_names(options.iter().map(String::as_str)).bits();
                    if bits & RELATIVE_OPTIONS == 0 {
                        bits |= encoding;
                    }
                    if row.takeover.as_deref() == Some("pickup") {
                        bits |= Options::SOFT_TAKEOVER;
                    }
                    let input = Input {
                        group,
                        key,
                        ..base_input
                    };
                    match row.midi.lsb {
                        Some(lsb) => {
                            push(
                                &mut m,
                                row.midi.key(),
                                Input {
                                    options: Options::new(bits | Options::FOURTEEN_BIT_MSB),
                                    ..input.clone()
                                },
                            );
                            push(
                                &mut m,
                                lsb,
                                Input {
                                    options: Options::new(bits | Options::FOURTEEN_BIT_LSB),
                                    ..input
                                },
                            );
                        }
                        None => {
                            let input = Input {
                                options: Options::new(bits),
                                ..input
                            };
                            // A controller that lets go with a Note Off
                            // sends it on its own status: the row hears it
                            // as the release, so CUE, bend and hot cues
                            // learned on a pad let go. Over a base, the
                            // note-on row took the base's own note-off
                            // binding away above. A file standing alone
                            // (a Mixxx mapping read in) says its note-offs
                            // itself.
                            let off = (0x80 | (row.midi.status & 0x0F), row.midi.number);
                            if base.is_some()
                                && row.midi.status & 0xF0 == 0x90
                                && !own_messages.contains(&off)
                            {
                                push(&mut m, off, input.clone());
                            }
                            push(&mut m, row.midi.key(), input)
                        }
                    }
                }
                Action::Js { function, group } => {
                    let input = Input {
                        group: group.clone(),
                        key: function.clone(),
                        options: Options::new(Options::SCRIPT),
                        ..base_input
                    };
                    match row.midi.lsb {
                        // A 14-bit pair: the handler hears both halves,
                        // as in Mixxx, and joins them itself.
                        Some(lsb) => {
                            push(
                                &mut m,
                                row.midi.key(),
                                Input {
                                    options: Options::new(
                                        Options::SCRIPT | Options::FOURTEEN_BIT_MSB,
                                    ),
                                    ..input.clone()
                                },
                            );
                            push(
                                &mut m,
                                lsb,
                                Input {
                                    options: Options::new(
                                        Options::SCRIPT | Options::FOURTEEN_BIT_LSB,
                                    ),
                                    ..input
                                },
                            );
                        }
                        None => push(&mut m, row.midi.key(), input),
                    }
                }
                Action::Script(line) => {
                    let input = Input {
                        action: Some(line.clone()),
                        options: if row.steps {
                            Options::new(Options::SELECT_KNOB | encoding)
                        } else if row
                            .extra
                            .get("options")
                            .and_then(Value::as_array)
                            .is_some_and(|o| o.iter().any(|v| v == "button"))
                        {
                            // A button sending CCs: presses and releases,
                            // not every value.
                            Options::new(Options::BUTTON)
                        } else {
                            Options::default()
                        },
                        ..base_input
                    };
                    match row.midi.lsb {
                        Some(lsb) => {
                            push(
                                &mut m,
                                row.midi.key(),
                                Input {
                                    options: Options::new(Options::FOURTEEN_BIT_MSB),
                                    ..input.clone()
                                },
                            );
                            push(
                                &mut m,
                                lsb,
                                Input {
                                    options: Options::new(Options::FOURTEEN_BIT_LSB),
                                    ..input
                                },
                            );
                        }
                        None => {
                            // A controller that lets go with a Note Off
                            // (the Xone K2) sends it on its own status: the
                            // row sees it as the release, for SHIFT and for
                            // long and tap presses.
                            let off = (0x80 | (row.midi.status & 0x0F), row.midi.number);
                            if row.midi.status & 0xF0 == 0x90 && !own_messages.contains(&off) {
                                push(&mut m, off, input.clone());
                            }
                            push(&mut m, row.midi.key(), input)
                        }
                    }
                }
                Action::Nothing => {}
            }
        }

        for light in lights.iter().filter(|l| !l.off) {
            let key = light.midi.key();
            // `Nothing` turns the base's light on this message off.
            if !matches!(light.source, LightSource::Js(_)) {
                m.outputs.retain(|o| (o.status, o.control) != key);
            }
        }
        for light in lights.iter().filter(|l| !l.off) {
            let (s, n) = light.midi.key();
            let output = match &light.source {
                LightSource::Bind {
                    control,
                    min,
                    max,
                    on,
                    off,
                } => {
                    let Some((group, key)) = split_control(control) else {
                        continue;
                    };
                    let text = |k: &str| light.extra.get(k).and_then(Value::as_str);
                    let color = text("color");
                    // A palette colour: the light's on value.
                    let on = color
                        .and_then(|c| light.colors.iter().find(|(name, _)| name == c))
                        .map_or(*on, |(_, b)| *b);
                    let value = (text("show") == Some("value"))
                        .then(|| {
                            crate::mapping::ValueLight::new(
                                text("light_type").unwrap_or("single"),
                                text("rgb_message"),
                                color,
                            )
                        })
                        .flatten();
                    Output {
                        group,
                        key,
                        status: s,
                        control: n,
                        on,
                        off: *off,
                        min: *min,
                        max: *max,
                        value,
                        ..Default::default()
                    }
                }
                LightSource::Script(line) => Output {
                    status: s,
                    control: n,
                    on: 0x7F,
                    script: Some(line.clone()),
                    colors: light.colors.clone(),
                    color_notes: light.color_notes,
                    ..Default::default()
                },
                LightSource::Js(_) | LightSource::Nothing => continue,
            };
            let (condition, terms) = self.condition(v2, &light.layer, &layers);
            m.outputs.push(Output {
                condition,
                terms,
                ..output
            });
        }
        // Version 1 rows run by version 2's rules (one file over the
        // other): their layers become conditions with as many terms.
        if m.most_terms {
            for input in m.inputs.values_mut().flatten() {
                if input.condition.is_none() && !input.layer.is_empty() {
                    input.condition = Some(layer_condition(&input.layer));
                    input.terms = input.layer.len();
                }
            }
        }
        m
    }

    /// How many rows work and how many are greyed, for an import report.
    pub fn counts(&self) -> (usize, usize) {
        let off = self.rows.iter().filter(|r| r.off).count()
            + self.lights.iter().filter(|l| l.off).count();
        (self.rows.len() + self.lights.len() - off, off)
    }
}

/// Options that say how a relative control's messages read.
const RELATIVE_OPTIONS: u32 = Options::ROT64
    | Options::ROT64_INV
    | Options::ROT64_FAST
    | Options::DIFF
    | Options::SPREAD64
    | Options::SELECT_KNOB
    | Options::HERC_JOG
    | Options::HERC_JOG_FAST
    | Options::REL64
    | Options::SIGNBIT;

fn push(m: &mut Mapping, key: (u8, u8), input: Input) {
    m.inputs.entry(key).or_default().push(input);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_up_messages_go_out_after_init_and_last_on_shutdown() {
        let dir = std::env::temp_dir().join(format!("opendj-v2-hello-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("devices")).unwrap();
        std::fs::write(
            dir.join("devices/Hello.opendj-device"),
            r#"{ "format": "opendj-device", "version": 2, "name": "Hello Pad",
                 "on_connect": ["9F 0C 7F", "F0 00 20 29 02 15 02 7F F7"],
                 "on_disconnect": ["9F 0C 00"],
                 "controls": { "pad1": { "kind": "pad", "midi": "90 24" } } }"#,
        )
        .unwrap();
        let path = dir.join("Hello.opendj-mapping");
        std::fs::write(
            &path,
            r#"{ "format": "opendj-mapping", "version": 2, "name": "Hello",
                 "device": "Hello Pad", "on_connect": ["B6 45 7F"],
                 "rows": [ { "control": "pad1", "bind": "[Channel1],play" } ] }"#,
        )
        .unwrap();
        let built = crate::mapping::Mapping::load(&path).unwrap();
        assert_eq!(built.on_connect.len(), 3);
        let reg = opendj_control::ControlRegistry::new();
        reg.create(
            "[Channel1]",
            "play",
            0.0,
            0.0,
            1.0,
            opendj_control::Behavior::Toggle,
        );
        let mut c = crate::Controller::new("Hello", built, reg).unwrap();
        let out = c.take_output();
        assert_eq!(out[0], [0x9F, 0x0C, 0x7F]);
        assert_eq!(out[1].len(), 9);
        assert_eq!(out[2], [0xB6, 0x45, 0x7F]);
        c.shutdown();
        assert_eq!(c.take_output().last().unwrap(), &vec![0x9F, 0x0C, 0x00]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_script_knob_on_a_14_bit_pair_hears_both_halves() {
        let dir = std::env::temp_dir().join(format!("opendj-v2-js14-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("devices")).unwrap();
        std::fs::write(
            dir.join("devices/Knob.opendj-device"),
            r#"{ "format": "opendj-device", "version": 2, "name": "Knob Box",
                 "controls": { "filter": { "kind": "knob", "midi": "B6 17+B6 37" } } }"#,
        )
        .unwrap();
        let path = dir.join("Knob.opendj-mapping");
        std::fs::write(
            &path,
            r#"{ "format": "opendj-mapping", "version": 2, "name": "Knob",
                 "device": "Knob Box",
                 "rows": [ { "control": "filter", "js": "Box.filter", "group": "[Channel1]" } ] }"#,
        )
        .unwrap();
        let built = crate::mapping::Mapping::load(&path).unwrap();
        let msb = &built.inputs[&(0xB6, 0x17)][0];
        let lsb = &built.inputs[&(0xB6, 0x37)][0];
        assert_eq!(msb.key, "Box.filter");
        assert_eq!(lsb.key, "Box.filter");
        assert!(msb.options.has(Options::SCRIPT) && msb.options.has(Options::FOURTEEN_BIT_MSB));
        assert!(lsb.options.has(Options::SCRIPT) && lsb.options.has(Options::FOURTEEN_BIT_LSB));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_screen_shows_the_fader_moved_and_its_pickup_hint() {
        let dir = std::env::temp_dir().join(format!("opendj-v2-screen-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("devices")).unwrap();
        std::fs::write(
            dir.join("devices/Screen.opendj-device"),
            r#"{ "format": "opendj-device", "version": 2, "name": "Screen Box",
                 "controls": {
                   "fader1": { "kind": "fader", "midi": "B0 05" },
                   "display": { "kind": "screen",
                     "text": "F0 00 20 29 02 15 06 {target} {field} {text} F7",
                     "fields": { "title": 0, "value": 1 },
                     "targets": { "flash": "36", "resting": "35" }, "length": 16 } } }"#,
        )
        .unwrap();
        let path = dir.join("Screen.opendj-mapping");
        std::fs::write(
            &path,
            r#"{ "format": "opendj-mapping", "version": 2, "name": "Screen", "device": "Screen Box",
                 "rows": [ { "control": "fader1", "bind": "[Channel1],volume" } ],
                 "lights": [ { "control": "display", "text": "touched", "pickup": true } ] }"#,
        )
        .unwrap();
        let built = crate::mapping::Mapping::load(&path).unwrap();
        assert_eq!(built.screens.len(), 1);
        let reg = opendj_control::ControlRegistry::new();
        reg.create(
            "[Channel1]",
            "volume",
            1.0,
            0.0,
            1.0,
            opendj_control::Behavior::Linear,
        );
        let mut c = crate::Controller::new("Screen", built, reg.clone()).unwrap();
        c.take_output();
        let text = |out: &[Vec<u8>]| -> Vec<String> {
            out.iter()
                .filter(|m| m[0] == 0xF0)
                .map(|m| String::from_utf8_lossy(&m[9..m.len() - 1]).into_owned())
                .collect()
        };
        // At the top, where the volume is: it takes it.
        c.receive(&[0xB0, 0x05, 0x7F]);
        c.poll(std::time::Instant::now());
        assert_eq!(text(&c.take_output()), ["Deck 1 volume", "100%"]);
        // The volume moved on screen; the fader, still near the top,
        // hasn't caught it.
        std::thread::sleep(std::time::Duration::from_millis(60));
        reg.get("[Channel1]", "volume").unwrap().set(0.2);
        c.receive(&[0xB0, 0x05, 0x7E]);
        c.poll(std::time::Instant::now());
        let shown = text(&c.take_output());
        assert_eq!(shown, ["Lower to 20%"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn version_2_1_screens_reach_the_runtime_mapping() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../res/controllers");
        let m = crate::mapping::Mapping::load(&root.join("Traktor Kontrol S4 MK3.opendj-mapping"))
            .unwrap();
        let shown: Vec<_> = m
            .displays
            .iter()
            .map(|d| (d.control.as_str(), d.deck))
            .collect();
        assert_eq!(shown, [("deck1.screen", 1), ("deck2.screen", 2)]);
        let d = &m.displays[0];
        assert_eq!((d.width, d.height), (320, 240));
        assert_eq!(d.usb, ["17cc:1720"]);
        assert!(matches!(
            d.via,
            opendj_mapping::device::Via::Usb {
                interface: 4,
                endpoint: 3,
                ..
            }
        ));
    }

    #[test]
    fn version_2_1_clock_from_the_device_file_unless_the_mapping_says_no() {
        let dir = std::env::temp_dir().join(format!("opendj-v21-clock-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("devices")).unwrap();
        std::fs::write(
            dir.join("devices/Box.opendj-device"),
            r#"{ "format": "opendj-device", "version": 2, "name": "Groove Box", "clock": true,
                 "controls": { "pad1": { "kind": "pad", "midi": "90 24" } } }"#,
        )
        .unwrap();
        let write = |name: &str, extra: &str| {
            let path = dir.join(format!("{name}.opendj-mapping"));
            std::fs::write(
                &path,
                format!(
                    r#"{{ "format": "opendj-mapping", "version": 2, "name": "{name}", "device": "Groove Box"{extra},
                         "rows": [ {{ "control": "pad1", "bind": "[Channel1],play" }} ] }}"#
                ),
            )
            .unwrap();
            crate::mapping::Mapping::load(&path).unwrap()
        };
        assert!(write("Asks", "").clock);
        assert!(!write("Declines", r#", "clock": false"#).clock);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn version_2_1_repeat_curves_pressure_and_velocity() {
        let dir = std::env::temp_dir().join(format!("opendj-v21-rows-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Rows.opendj-mapping");
        std::fs::write(
            &path,
            r#"{ "format": "opendj-mapping", "version": 2, "name": "Rows",
                 "rows": [
                   { "midi": "90 01", "bind": "[Test],flip", "repeat": "30 ms", "repeat_delay": "60 ms" },
                   { "midi": "B0 02", "bind": "[Test],curved", "curve": "log" },
                   { "midi": "B0 03", "bind": "[Test],straight" },
                   { "midi": "A0 24", "bind": "[Test],poly" },
                   { "midi": "D0", "bind": "[Test],chan" },
                   { "midi": "90 05", "bind": "[Test],vel", "velocity": true }
                 ] }"#,
        )
        .unwrap();
        let built = crate::mapping::Mapping::load(&path).unwrap();
        let reg = opendj_control::ControlRegistry::new();
        use opendj_control::Behavior;
        let g = "[Test]";
        reg.create(g, "flip", 0.0, 0.0, 1.0, Behavior::Toggle);
        for k in ["curved", "straight", "poly", "chan", "vel"] {
            reg.create(g, k, 0.0, 0.0, 1.0, Behavior::Linear);
        }
        let get = |k: &str| reg.get(g, k).unwrap().get();
        let mut c = crate::Controller::new("Rows", built, reg.clone()).unwrap();

        // Held: one flip on the press, then one every 30 ms after 60 ms.
        let flip = reg.get(g, "flip").unwrap();
        let start = flip.version();
        c.receive(&[0x90, 0x01, 0x7F]);
        assert_eq!(flip.version() - start, 1);
        let t0 = std::time::Instant::now();
        while t0.elapsed() < std::time::Duration::from_millis(200) {
            c.poll(std::time::Instant::now());
            std::thread::sleep(std::time::Duration::from_millis(3));
        }
        let held = flip.version() - start;
        assert!((3..=7).contains(&held), "{held} flips in 200 ms");
        c.receive(&[0x80, 0x01, 0x00]);
        let after = flip.version();
        std::thread::sleep(std::time::Duration::from_millis(80));
        c.poll(std::time::Instant::now());
        assert_eq!(flip.version(), after, "repeats stop on release");

        // Faders sweep up to half way: the log curve is past half, the
        // plain one at it. Pressure (poly and channel) moves like a knob.
        for v in (0..=64u8).step_by(4) {
            c.receive(&[0xB0, 0x02, v]);
            c.receive(&[0xB0, 0x03, v]);
            c.receive(&[0xA0, 0x24, v]);
            c.receive(&[0xD0, v]);
        }
        assert!((get("straight") - 0.5).abs() < 0.02, "{}", get("straight"));
        assert!(get("curved") > 0.65, "{}", get("curved"));
        assert!((get("poly") - 0.5).abs() < 0.02, "{}", get("poly"));
        assert!((get("chan") - 0.5).abs() < 0.02, "{}", get("chan"));

        // Velocity: a soft hit sets about half; letting go leaves it.
        c.receive(&[0x90, 0x05, 0x40]);
        assert!((get("vel") - 0.5).abs() < 0.02, "{}", get("vel"));
        c.receive(&[0x80, 0x05, 0x00]);
        assert!((get("vel") - 0.5).abs() < 0.02, "{}", get("vel"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn macro_knobs_follow_the_page_with_value_lights_and_fine_moves() {
        let dir = std::env::temp_dir().join(format!("opendj-v2-macros-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("devices")).unwrap();
        std::fs::write(
            dir.join("devices/Knobs.opendj-device"),
            r#"{ "format": "opendj-device", "version": 2, "name": "Knob Box",
                 "controls": {
                   "shift": { "kind": "button", "midi": "90 3F" },
                   "knob1": { "kind": "knob", "midi": "B0 0D",
                     "light": { "midi": "B0 0D", "type": "rgb", "message": "F0 01 {r} {g} {b} F7" } },
                   "enc1": { "kind": "encoder", "midi": "B0 4D", "encoding": "twos" } } }"#,
        )
        .unwrap();
        let path = dir.join("Knobs.opendj-mapping");
        std::fs::write(
            &path,
            r#"{ "format": "opendj-mapping", "version": 2, "name": "Knobs", "device": "Knob Box",
                 "modifiers": { "shift": { "type": "hold", "control": "shift" } },
                 "rows": [
                   { "control": "knob1", "bind": "[Instrument1],macro1" },
                   { "control": "enc1", "bind": "[Instrument1],macro2", "options": ["diff"], "fine": "shift" }
                 ],
                 "lights": [ { "control": "knob1", "bind": "[Instrument1],macro1", "show": "value", "color": "page" } ] }"#,
        )
        .unwrap();
        let built = crate::mapping::Mapping::load(&path).unwrap();
        let reg = opendj_control::ControlRegistry::new();
        let g = "[Instrument1]";
        use opendj_control::Behavior;
        reg.create(g, "knob_page", 0.0, 0.0, 3.0, Behavior::Free);
        for k in 1..=32 {
            reg.create(g, &format!("parameter{k}"), 0.0, 0.0, 1.0, Behavior::Linear);
        }
        let p = |k: usize| reg.get(g, &format!("parameter{k}")).unwrap().get();
        let mut c = crate::Controller::new("Knobs", built, reg.clone()).unwrap();
        let rgb = |c: &mut crate::Controller| -> Option<Vec<u8>> {
            c.poll(std::time::Instant::now());
            c.take_output()
                .into_iter()
                .rfind(|m| m[0] == 0xF0)
                .map(|m| m[2..5].to_vec())
        };
        rgb(&mut c);
        // Page 1: the knob turns parameter 1, and its light shows the
        // value in page 1's colour.
        c.receive(&[0xB0, 0x0D, 0x00]);
        c.receive(&[0xB0, 0x0D, 0x7F]);
        assert_eq!(p(1), 1.0);
        let [r, gr, b] =
            crate::macros::PAGE_COLORS[0].map(|v| (v as f64 / 255.0 * 127.0).round() as u8);
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert_eq!(rgb(&mut c), Some(vec![r, gr, b]));
        // Page 2: the same knob is parameter 9, still at 0: the light goes out.
        reg.get(g, "knob_page").unwrap().set(1.0);
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert_eq!(rgb(&mut c), Some(vec![0, 0, 0]));
        c.receive(&[0xB0, 0x0D, 0x00]);
        c.receive(&[0xB0, 0x0D, 0x40]);
        assert!(p(9) > 0.4 && p(1) == 1.0);
        // The encoder is macro 2, parameter 10: a click, then a fine one.
        c.receive(&[0xB0, 0x4D, 0x01]);
        let one = p(10);
        assert!(one > 0.0 && one < 0.01, "{one}");
        c.receive(&[0x90, 0x3F, 0x7F]);
        c.receive(&[0xB0, 0x4D, 0x01]);
        let fine = p(10) - one;
        assert!((fine - one * 0.1).abs() < 1e-9, "{fine}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_version_2_mapping_loads_through_its_device_file() {
        let dir = std::env::temp_dir().join(format!("opendj-v2-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("devices")).unwrap();
        std::fs::write(
            dir.join("devices/Tiny.opendj-device"),
            r#"{ "format": "opendj-device", "version": 2, "name": "Tiny Controller",
                 "match": { "midi_ports": ["Tiny MIDI"] },
                 "controls": {
                   "shift": { "kind": "button", "midi": "90 3F" },
                   "deck1.play": { "kind": "button", "midi": "90 0B", "light": { "midi": "90 0B" } }
                 } }"#,
        )
        .unwrap();
        let path = dir.join("Tiny.opendj-mapping");
        std::fs::write(
            &path,
            r#"{ "format": "opendj-mapping", "version": 2, "name": "Tiny",
                 "device": "Tiny Controller",
                 "modifiers": { "shift": { "type": "hold", "control": "shift" } },
                 "rows": [
                   { "control": "deck1.play", "bind": "[Channel1],play" },
                   { "control": "deck1.play", "if": "shift", "script": "deck 1 start" }
                 ],
                 "lights": [ { "control": "deck1.play", "bind": "[Channel1],play_indicator" } ] }"#,
        )
        .unwrap();
        let m = OpenDjMapping::read(&path).unwrap();
        assert_eq!(m.controller.ports, vec!["Tiny MIDI".to_string()]);
        assert!(m.runs_conditions());
        let play: Vec<&Row> = m
            .rows
            .iter()
            .filter(|r| r.midi.key() == (0x90, 0x0B))
            .collect();
        assert_eq!(play.len(), 2);
        assert_eq!(play[1].layer, "shift");
        let built = crate::mapping::Mapping::load(&path).unwrap();
        assert!(built.most_terms);
        assert_eq!(built.modifiers[0].keys, [(0x90, 0x3F)]);
        assert!(built.variables.contains(&("shift".to_string(), 0.0)));
        let inputs = &built.inputs[&(0x90, 0x0B)];
        assert_eq!(inputs.len(), 2);
        assert_eq!(inputs[1].terms, 1);
        assert!(inputs[0].condition.is_none());
        assert_eq!(built.outputs.len(), 1);
        // The DJ's own version 1 changes over it run by its rules.
        let own = dir.join("Mine.opendj-mapping");
        std::fs::write(
            &own,
            r#"{ "format": "opendj-mapping", "version": 1, "name": "Mine",
                 "based_on": "Tiny.opendj-mapping",
                 "rows": [ { "midi": "90 0B", "layer": "shift", "script": "deck 1 sync" } ] }"#,
        )
        .unwrap();
        let mine = OpenDjMapping::read(&own).unwrap();
        let base = crate::mapping::Mapping::load(&path).unwrap();
        let built = mine.build(Some(&base), &dir);
        let inputs = &built.inputs[&(0x90, 0x0B)];
        assert_eq!(inputs.len(), 2, "{inputs:#?}");
        let shifted = inputs
            .iter()
            .find(|i| i.action.as_deref() == Some("deck 1 sync"))
            .unwrap();
        assert_eq!((shifted.terms, shifted.condition.is_some()), (1, true));
        assert_eq!(built.modifiers.len(), 1);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_rows_feel_round_trips_and_reaches_its_input() {
        let v = json!({ "midi": "B0 13", "bind": "[Channel1],volume", "range": [0.2, 0.8], "smooth": 0.5, "speed": 2.0 });
        let row = Row::from_json(&v).unwrap();
        assert_eq!(row.range, Some((0.2, 0.8)));
        assert_eq!((row.smooth, row.speed), (0.5, 2.0));
        let back = row.to_json();
        assert_eq!(back["smooth"], json!(0.5));
        assert_eq!(back["speed"], json!(2.0));
        assert_eq!(back["range"], json!([0.2, 0.8]));
        let plain =
            Row::from_json(&json!({ "midi": "B0 13", "bind": "[Channel1],volume" })).unwrap();
        assert!(plain.to_json().get("smooth").is_none());
    }

    #[test]
    fn midi_text_round_trips() {
        for t in ["90 0B", "B0 00+B0 20", "E1"] {
            assert_eq!(Midi::parse(t).unwrap().text(), t);
        }
        assert_eq!(Midi::parse("b0 13"), Some(Midi::new(0xB0, 0x13)));
        assert!(Midi::parse("90").is_none());
        assert!(Midi::parse("12 34").is_none());
        assert!(Midi::parse("90 80").is_none());
    }

    /// A K2 lets go of a button with a Note Off: a row on the Note On hears
    /// it as the release.
    #[test]
    fn note_rows_hear_their_note_off() {
        let mut m = OpenDjMapping::new("K2");
        let mut up = Row::script(Midi::new(0x9E, 0x0F), "set_var 'shift' 0");
        up.when = When::Release;
        m.rows = vec![Row::script(Midi::new(0x9E, 0x0F), "set_var 'shift' 1"), up];
        let built = m.build(None, Path::new("."));
        assert_eq!(built.inputs[&(0x9E, 0x0F)].len(), 2);
        assert_eq!(built.inputs[&(0x8E, 0x0F)].len(), 2);
    }

    /// Over a base, a control bound to a note hears that note's Note Off
    /// too, so a pad learned for CUE lets go of the preview when released.
    #[test]
    fn bound_notes_hear_their_note_off() {
        let dir = crate::default_mappings_dir().expect("bundled mappings");
        let base = Mapping::load(&dir.join("Pioneer-DDJ-FLX4.opendj-mapping")).unwrap();
        let mut m = OpenDjMapping::new("Pads");
        m.rows = vec![Row::bind(
            Midi::new(0x9F, 0x7E),
            "[Channel1],cue_default",
            &[],
        )];
        let built = m.build(Some(&base), &dir);
        let off = &built.inputs[&(0x8F, 0x7E)];
        assert_eq!(off.len(), 1);
        assert_eq!(
            (off[0].group.as_str(), off[0].key.as_str()),
            ("[Channel1]", "cue_default")
        );
    }

    #[test]
    fn layers_parse() {
        assert_eq!(
            parse_layer("m1=2 & shift"),
            vec![("m1".to_string(), Some(2.0)), ("shift".to_string(), None)]
        );
        assert!(parse_layer("").is_empty());
    }

    #[test]
    fn splits_controls() {
        assert_eq!(
            split_control("[QuickEffectRack1_[Channel1]],super1"),
            Some(("[QuickEffectRack1_[Channel1]]".into(), "super1".into()))
        );
        assert_eq!(
            split_control("[EqualizerRack1_[Channel2]_Effect1],parameter3"),
            Some((
                "[EqualizerRack1_[Channel2]_Effect1]".into(),
                "parameter3".into()
            ))
        );
        assert_eq!(split_control("play"), None);
    }

    #[test]
    fn reads_opendj_0_4_files() {
        let v = json!({ "name": "FLX4 house", "based_on": "Pioneer-DDJ-FLX4.opendj-mapping", "changes": [] });
        let m = OpenDjMapping::from_json(&v).unwrap();
        assert_eq!(m.name, "FLX4 house");
        assert_eq!(
            m.based_on.as_deref(),
            Some("Pioneer-DDJ-FLX4.opendj-mapping")
        );
        assert!(m.rows.is_empty());
        assert!(OpenDjMapping::from_json(&json!({ "format": "x" })).is_err());
        assert!(OpenDjMapping::from_json(&json!({ "format": FORMAT, "version": 9 })).is_err());
    }

    #[test]
    fn rows_round_trip_and_keep_unknown_fields() {
        let v = json!({
            "format": FORMAT, "version": 1, "name": "Test",
            "variables": { "k2mode": { "default": 0.0, "saved": true } },
            "rows": [
                { "midi": "97 04", "name": "HOTCUE_PAD5", "script": "deck 1 play_pause" },
                { "midi": "B0 13+B0 33", "bind": "[Channel1],volume", "takeover": "pickup" },
                { "midi": "90 58", "when": "long", "layer": "shift", "script": "master_deck", "future": 3 },
                { "midi": "B0 21", "off": true, "original": "touchwheel", "note": "no verb yet" }
            ],
            "lights": [ { "midi": "97 04", "script": "deck 1 play ? on : off", "colors": { "red": 15 } } ],
            "later": { "a": 1 }
        });
        let m = OpenDjMapping::from_json(&v).unwrap();
        assert_eq!(m.rows.len(), 4);
        assert_eq!(m.rows[2].when, When::Long);
        assert_eq!(m.counts(), (4, 1));
        let again = OpenDjMapping::from_json(&m.to_json()).unwrap();
        assert_eq!(again, m);
        assert_eq!(m.to_json()["later"]["a"], 1);
        assert_eq!(m.to_json()["rows"][2]["future"], 3);
    }

    #[test]
    fn rows_go_over_the_base_mapping() {
        let dir = crate::default_mappings_dir().expect("bundled mappings");
        let base = Mapping::load(&dir.join("Pioneer-DDJ-FLX4.opendj-mapping")).unwrap();
        let play = (0x90, 0x0B);
        assert!(base.inputs.contains_key(&play));
        let mut own = OpenDjMapping::new("Mine");
        own.based_on = Some("Pioneer-DDJ-FLX4.opendj-mapping".into());
        own.rows
            .push(Row::script(Midi::new(0x90, 0x0B), "deck 1 sync"));
        own.rows.push(Row::unsupported(
            Midi::new(0x90, 0x0C),
            "CUE",
            "pioneer_cue",
            "no verb yet",
        ));
        let built = own.build(Some(&base), &dir);
        let inputs = &built.inputs[&play];
        assert_eq!(inputs.len(), 1);
        assert_eq!(inputs[0].action.as_deref(), Some("deck 1 sync"));
        // The greyed row leaves the base binding working.
        assert_eq!(
            built.inputs[&(0x90, 0x0C)].len(),
            base.inputs[&(0x90, 0x0C)].len()
        );
        assert_eq!(built.name, "Mine");
    }

    #[test]
    fn a_mixxx_mapping_converts_and_builds_back_the_same() {
        let dir = crate::default_mappings_dir().expect("bundled mappings");
        for file in [
            "Pioneer-DDJ-FLX4.opendj-mapping",
            "Allen and Heath Xone K2.opendj-mapping",
            "DJ TechTools MIDI Fighter Twister.opendj-mapping",
        ] {
            let mixxx = Mapping::load(&dir.join(file)).unwrap();
            let own = OpenDjMapping::from_mixxx(&mixxx);
            let again = OpenDjMapping::from_json(&own.to_json()).unwrap();
            let built = again.build(None, &dir);
            let count = |m: &Mapping| m.inputs.values().map(Vec::len).sum::<usize>();
            assert_eq!(count(&built), count(&mixxx), "{file}");
            for (k, list) in &mixxx.inputs {
                for i in list {
                    assert!(
                        built.inputs[k].iter().any(|b| b.group == i.group
                            && b.key == i.key
                            && b.options == i.options),
                        "{file} {k:02X?} {}",
                        i.key
                    );
                }
            }
            assert_eq!(built.outputs.len(), mixxx.outputs.len(), "{file}");
            assert_eq!(built.scripts.len(), mixxx.scripts.len(), "{file}");
        }
    }
}
