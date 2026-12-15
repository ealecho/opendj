//! Version 2 mappings written as version 1, for apps whose controller
//! runtime reads version 1.
//!
//! Control names become MIDI messages through the device file, `hold` and
//! `toggle` modifiers become the `set_var` and `toggle_var` rows version 1
//! mappings use, `value` modifiers become variables, and conditions made of
//! modifiers joined by `&` become layers. Whatever version 1 can't say (other
//! modifier types, `|`, `!`, app-state words, `{name}` in scripts) is kept
//! as an `off` row with a note, and listed in the report.

use std::collections::BTreeMap;

use serde_json::{json, Map, Value};

use crate::condition::{Condition, Op, Value as CValue};
use crate::device::Device;
use crate::mapping::{Light, Mapping, Row};
use crate::midi::Midi;

/// A version 1 mapping as JSON, and what didn't carry over.
#[derive(Clone, Debug, PartialEq)]
pub struct Downgraded {
    pub value: Value,
    pub report: Vec<String>,
}

struct Ctx<'a> {
    m: &'a Mapping,
    /// For a runtime that evaluates conditions and runs modifiers itself.
    runtime: bool,
    device: Option<&'a Device>,
    layers: BTreeMap<String, Condition>,
    report: Vec<String>,
}

pub fn to_v1(m: &Mapping, device: Option<&Device>) -> Downgraded {
    convert(m, device, false)
}

/// As [`to_v1`], for a runtime that runs modifiers and conditions itself
/// (openDJ's): control names still become MIDI, but `modifiers` and
/// `layers` stay, with each modifier's controls also given as MIDI
/// (`midi`, `midis`, `next_midi`, `prev_midi`), and conditions stay as
/// written, in `layer`.
pub fn for_runtime(m: &Mapping, device: Option<&Device>) -> Downgraded {
    convert(m, device, true)
}

fn convert(m: &Mapping, device: Option<&Device>, runtime: bool) -> Downgraded {
    let mut layers = BTreeMap::new();
    let mut report = Vec::new();
    for (name, text) in &m.layers {
        match Condition::parse(text) {
            Ok(c) => {
                layers.insert(name.clone(), c);
            }
            Err(e) => report.push(format!("layer '{name}': {e}")),
        }
    }
    let mut cx = Ctx {
        m,
        runtime,
        device,
        layers,
        report,
    };
    let mut o = Map::new();
    o.insert("format".into(), json!("opendj-mapping"));
    o.insert("version".into(), json!(1));
    o.insert("name".into(), json!(m.name));
    for (key, v) in [("author", &m.author), ("description", &m.description)] {
        if let Some(v) = v {
            o.insert(key.into(), json!(v));
        }
    }
    o.insert("controller".into(), cx.controller());
    if let Some(b) = &m.based_on {
        o.insert("based_on".into(), json!(b));
    }
    if let Some(i) = &m.imported {
        o.insert("imported".into(), i.clone());
    }
    if !m.scripts.is_empty() {
        o.insert("scripts".into(), serde_json::to_value(&m.scripts).unwrap());
    }
    // The device's set-up messages, then the mapping's; going away, the
    // mapping's first.
    let none = Vec::new();
    let (dev_on, dev_off) = device
        .map(|d| (&d.on_connect, &d.on_disconnect))
        .unwrap_or((&none, &none));
    let on: Vec<&String> = dev_on.iter().chain(&m.on_connect).collect();
    let off: Vec<&String> = m.on_disconnect.iter().chain(dev_off).collect();
    if !on.is_empty() {
        o.insert("on_connect".into(), json!(on));
    }
    if !off.is_empty() {
        o.insert("on_disconnect".into(), json!(off));
    }
    // 2.1: the mapping's say, else the device file's.
    if m.clock.or(device.and_then(|d| d.clock)) == Some(true) {
        o.insert("clock".into(), json!(true));
    }
    if let Some(s) = &m.settings {
        o.insert("settings".into(), s.clone());
    }
    if let Some(d) = m.decks {
        o.insert("decks".into(), json!(d));
    }
    if let Some(d) = m.deck_order {
        o.insert("deck_order".into(), json!(d));
    }
    let mut rows;
    if runtime {
        o.insert("modifiers".into(), Value::Object(cx.runtime_modifiers()));
        // The rows a version 1 mapping would have for `hold` and `toggle`
        // too, for editors that show a SHIFT by its `set_var` rows; the
        // runtime's modifier takes those messages, so they don't run twice.
        let said = cx.report.len();
        rows = cx.modifiers().1;
        cx.report.truncate(said);
        if !m.layers.is_empty() {
            o.insert("layers".into(), serde_json::to_value(&m.layers).unwrap());
        }
    } else {
        let (variables, set_rows) = cx.modifiers();
        if !variables.is_empty() {
            o.insert("variables".into(), Value::Object(variables));
        }
        rows = set_rows;
    }
    let consumed = if runtime {
        Vec::new()
    } else {
        cx.consumed_controls()
    };
    for row in &m.rows {
        if row.control.as_ref().is_some_and(|c| consumed.contains(c)) {
            cx.report.push(format!(
                "row on '{}': the control sets a modifier, so the row does nothing",
                row.target()
            ));
            continue;
        }
        rows.extend(cx.row(row));
    }
    o.insert("rows".into(), Value::Array(rows));
    // 2.1 `draw` lights: the screens the runtime draws on, each with its
    // device file's display; a version 1 file can't say them.
    let (drawn, lights): (Vec<&Light>, Vec<&Light>) =
        m.lights.iter().partition(|l| l.draw.is_some());
    let displays: Vec<Value> = drawn.into_iter().filter_map(|l| cx.display(l)).collect();
    if !displays.is_empty() {
        o.insert("displays".into(), Value::Array(displays));
    }
    let (text, lights): (Vec<&Light>, Vec<&Light>) =
        lights.into_iter().partition(|l| l.text.is_some());
    let lights: Vec<Value> = lights.into_iter().filter_map(|l| cx.light(l)).collect();
    if !lights.is_empty() {
        o.insert("lights".into(), Value::Array(lights));
    }
    let screens: Vec<Value> = text.into_iter().filter_map(|l| cx.screen(l)).collect();
    if !screens.is_empty() {
        o.insert("screens".into(), Value::Array(screens));
    }
    if !m.sources.is_empty() {
        o.insert("sources".into(), serde_json::to_value(&m.sources).unwrap());
    }
    for (k, v) in &m.extra {
        o.entry(k.clone()).or_insert(v.clone());
    }
    Downgraded {
        value: Value::Object(o),
        report: cx.report,
    }
}

impl Ctx<'_> {
    /// A `draw` light with its display, for the runtime.
    fn display(&mut self, l: &Light) -> Option<Value> {
        let name = l.control.as_deref()?;
        let control = self.device.and_then(|d| d.controls.get(name));
        let shown = match control.map(|c| c.display()) {
            Some(Ok(_)) if self.runtime => {
                let c = control?;
                let mut v = json!({
                    "control": name,
                    "draw": l.draw,
                    "width": c.extra.get("width"),
                    "height": c.extra.get("height"),
                    "pixels": c.extra.get("pixels"),
                    "frame": c.extra.get("frame"),
                });
                if let Some(Value::Array(usb)) = self.device.map(|d| json!(d.matches.usb)) {
                    v["usb"] = json!(usb);
                }
                if let Some(n) = l.deck {
                    v["deck"] = json!(n);
                }
                if let Some(f) = l.fps {
                    v["fps"] = json!(f);
                }
                if let Some(cond) = &l.condition {
                    v["if"] = json!(cond);
                }
                return Some(v);
            }
            Some(Ok(_)) => "a version 1 file can't draw on screens".to_string(),
            Some(Err(why)) => why,
            None => "it isn't a display in the device file".to_string(),
        };
        self.report
            .push(format!("draw on '{name}': {shown}; left out"));
        None
    }

    fn controller(&self) -> Value {
        let mut c = Map::new();
        if let Some(own) = &self.m.controller {
            c = serde_json::to_value(own)
                .ok()
                .and_then(|v| v.as_object().cloned())
                .unwrap_or_default();
        }
        if let Some(d) = self.device {
            c.entry("name").or_insert(json!(d.name));
            if !d.matches.midi_ports.is_empty() {
                c.entry("ports").or_insert(json!(d.matches.midi_ports));
            }
            if let Some(cat) = &d.category {
                c.entry("category").or_insert(json!(cat));
            }
            if let Some(Value::String(l)) = d.extra.get("layout") {
                c.entry("layout").or_insert(json!(l));
            }
        }
        if let Some(cat) = &self.m.category {
            c.insert("category".into(), json!(cat));
        }
        Value::Object(c)
    }

    /// The MIDI a control name or `midi` field stands for.
    fn midi(&mut self, control: Option<&str>, midi: Option<&str>, light: bool) -> Option<Midi> {
        if let Some(text) = midi {
            let m = Midi::parse(text);
            if m.is_none() {
                self.report.push(format!("'{text}' isn't a MIDI message"));
            }
            return m;
        }
        let name = control?;
        let Some(device) = self.device else {
            self.report.push(format!(
                "'{name}' needs the device file, which wasn't found"
            ));
            return None;
        };
        let Some(c) = device.controls.get(name) else {
            self.report
                .push(format!("'{name}' isn't a control of {}", device.name));
            return None;
        };
        let text = if light {
            c.light.as_ref().and_then(|l| l.midi.as_deref())
        } else {
            c.midi.as_deref()
        };
        let Some(text) = text else {
            self.report.push(format!(
                "'{name}' has no MIDI {}",
                if light { "light" } else { "message" }
            ));
            return None;
        };
        Midi::parse(text)
    }

    fn release_midi(&self, control: Option<&str>) -> Option<Midi> {
        let c = self.device?.controls.get(control?)?;
        Midi::parse(c.release.as_deref()?)
    }

    /// Modifiers as written, with their controls' MIDI added.
    fn runtime_modifiers(&mut self) -> Map<String, Value> {
        let mut out = Map::new();
        let m = self.m;
        for (name, md) in &m.modifiers {
            let mut v = serde_json::to_value(md)
                .ok()
                .and_then(|v| v.as_object().cloned())
                .unwrap_or_default();
            if md.midi.is_some() || md.control.is_some() {
                if let Some(midi) = self.midi(md.control.as_deref(), md.midi.as_deref(), false) {
                    v.insert("midi".into(), json!(midi.to_string()));
                }
            }
            let midis: Vec<String> = md
                .controls
                .iter()
                .filter_map(|c| self.midi(Some(c), None, false).map(|m| m.to_string()))
                .collect();
            if !midis.is_empty() {
                v.insert("midis".into(), json!(midis));
            }
            for (key, control) in [("next_midi", &md.next), ("prev_midi", &md.prev)] {
                if let Some(c) = control {
                    let midi = if Midi::parse(c).is_some() {
                        Midi::parse(c)
                    } else {
                        self.midi(Some(c), None, false)
                    };
                    if let Some(midi) = midi {
                        v.insert(key.into(), json!(midi.to_string()));
                    }
                }
            }
            out.insert(name.clone(), Value::Object(v));
        }
        out
    }

    /// Modifiers as variables, and the rows that set them.
    fn modifiers(&mut self) -> (Map<String, Value>, Vec<Value>) {
        let mut vars = Map::new();
        let mut rows = Vec::new();
        let m = self.m;
        for (name, md) in &m.modifiers {
            let default = match &md.default {
                Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0),
                Some(Value::Bool(b)) => f64::from(u8::from(*b)),
                _ => 0.0,
            };
            vars.insert(
                name.clone(),
                json!({ "default": default, "saved": md.saved.unwrap_or(false) }),
            );
            let set = |line: String, when: &str, midi: Midi| {
                let mut r = Map::new();
                r.insert("midi".into(), json!(midi.to_string()));
                r.insert(
                    "name".into(),
                    json!(md.label.clone().unwrap_or(name.clone())),
                );
                if when != "press" {
                    r.insert("when".into(), json!(when));
                }
                r.insert("script".into(), json!(line));
                Value::Object(r)
            };
            match md.kind.as_str() {
                "value" => {}
                "hold" | "toggle" => {
                    let Some(midi) = self.midi(md.control.as_deref(), md.midi.as_deref(), false)
                    else {
                        continue;
                    };
                    if md.kind == "hold" {
                        rows.push(set(format!("set_var '{name}' 1"), "press", midi));
                        let release = self.release_midi(md.control.as_deref()).unwrap_or(midi);
                        rows.push(set(format!("set_var '{name}' 0"), "release", release));
                    } else {
                        rows.push(set(format!("toggle_var '{name}'"), "press", midi));
                    }
                }
                other => self.report.push(format!(
                    "modifier '{name}': type '{other}' needs a version 2 runtime; it stays at its default"
                )),
            }
        }
        (vars, rows)
    }

    fn consumed_controls(&self) -> Vec<String> {
        self.m
            .modifiers
            .values()
            .filter(|md| md.consumes != Some(false))
            .filter(|md| md.kind == "hold" || md.kind == "toggle")
            .filter_map(|md| md.control.clone())
            .collect()
    }

    /// A condition as a version 1 layer, or why it can't be one.
    fn layer(&self, text: &str) -> Result<String, String> {
        let c = Condition::parse(text)?;
        let mut parts = Vec::new();
        self.flatten(&c, &mut parts, 0)?;
        Ok(parts.join(" & "))
    }

    fn flatten(&self, c: &Condition, out: &mut Vec<String>, depth: usize) -> Result<(), String> {
        match c {
            Condition::Name(n) => {
                if let Some(l) = self.layers.get(n) {
                    if depth > 16 {
                        return Err(format!("layer '{n}' refers to itself"));
                    }
                    return self.flatten(l, out, depth + 1);
                }
                self.known(n)?;
                out.push(n.clone());
            }
            Condition::Compare(n, Op::Eq, v) => {
                self.known(n)?;
                let number = match v {
                    CValue::Number(x) => *x,
                    CValue::Text(t) => {
                        return Err(format!("'{n} == {t}' compares with a state name"))
                    }
                };
                out.push(format!("{n}={number}"));
            }
            Condition::And(cs) => {
                for c in cs {
                    self.flatten(c, out, depth)?;
                }
            }
            Condition::Compare(..) => return Err("only == comparisons".into()),
            Condition::Not(_) => return Err("'!'".into()),
            Condition::Or(_) => return Err("'|'".into()),
        }
        Ok(())
    }

    fn known(&self, name: &str) -> Result<(), String> {
        match self.m.modifiers.get(name) {
            Some(md) if matches!(md.kind.as_str(), "hold" | "toggle" | "value") => Ok(()),
            Some(md) => Err(format!("the {} modifier '{name}'", md.kind)),
            None => Err(format!("the app-state word '{name}'")),
        }
    }

    fn row(&mut self, row: &Row) -> Option<Value> {
        let midi = self.midi(row.control.as_deref(), row.midi.as_deref(), false)?;
        let mut v = serde_json::to_value(row)
            .ok()
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default();
        v.remove("control");
        v.remove("if");
        if row.when() == "release" {
            if let Some(r) = self.release_midi(row.control.as_deref()) {
                v.insert("midi".into(), json!(r.to_string()));
            }
        }
        v.entry("midi").or_insert(json!(midi.to_string()));
        if let Some(c) = &row.control {
            v.entry("name").or_insert(json!(c));
            // How the encoder counts clicks, for the runtime.
            let enc = self
                .device
                .and_then(|d| d.controls.get(c))
                .and_then(|c| c.encoding.as_deref())
                .filter(|e| *e != "absolute");
            if let (true, Some(e)) = (self.runtime, enc) {
                v.insert("encoding".into(), json!(e));
            }
        }
        // 2.1 feel: a version 1 file can't say it.
        if !self.runtime {
            let what = row.control.as_deref().or(row.midi.as_deref()).unwrap_or("");
            for field in ["repeat", "repeat_delay", "accel", "velocity", "curve"] {
                if v.remove(field).is_some() {
                    self.report.push(format!(
                        "row on '{what}': `{field}` needs a version 2.1 app; left out"
                    ));
                }
            }
        }
        let mut problem = None;
        if let (true, Some(text)) = (self.runtime, &row.condition) {
            v.insert("layer".into(), json!(text));
        } else if let Some(text) = &row.condition {
            match self.layer(text) {
                Ok(l) if !l.is_empty() => {
                    v.insert("layer".into(), json!(l));
                }
                Ok(_) => {}
                Err(why) => problem = Some(format!("if '{text}' uses {why}")),
            }
        }
        // The app reads `{name}` itself; a version 1 file can't.
        if let (false, Some(s)) = (self.runtime, &row.script) {
            if self
                .m
                .modifiers
                .keys()
                .any(|n| s.contains(&format!("{{{n}}}")))
            {
                problem = Some(format!("script '{s}' reads a modifier with {{name}}"));
            }
        }
        if let Some(why) = problem {
            self.report
                .push(format!("row on '{}': {why}; kept off", row.target()));
            v.insert("off".into(), json!(true));
            v.insert("note".into(), json!(format!("Needs a newer openDJ: {why}")));
            if let Some(text) = &row.condition {
                v.insert("if".into(), json!(text));
            }
        }
        Some(Value::Object(v))
    }

    /// A light with `text` on a `screen` control, for a runtime that writes
    /// screens: the control's message template with the light's text.
    fn screen(&mut self, light: &Light) -> Option<Value> {
        let name = light.control.as_deref().unwrap_or("");
        let Some(c) = self.device.and_then(|d| d.controls.get(name)) else {
            self.report.push(format!(
                "light on '{name}': text needs a screen control in the device file"
            ));
            return None;
        };
        let Some(template) = c.extra.get("text").and_then(Value::as_str) else {
            self.report.push(format!(
                "light on '{name}': the control has no text message"
            ));
            return None;
        };
        if !self.runtime {
            self.report.push(format!(
                "light on '{name}': screen text needs an app that writes screens"
            ));
            return None;
        }
        let mut v = Map::new();
        v.insert("name".into(), json!(name));
        v.insert("template".into(), json!(template));
        for key in ["fields", "targets", "length", "show"] {
            if let Some(x) = c.extra.get(key) {
                v.insert(key.into(), x.clone());
            }
        }
        v.insert("text".into(), json!(light.text));
        if light.pickup {
            v.insert("pickup".into(), json!(true));
        }
        if let Some(ms) = light.hold_ms {
            v.insert("hold_ms".into(), json!(ms));
        }
        if let Some(r) = &light.resting {
            v.insert("resting".into(), json!(r));
        }
        if let Some(c) = &light.condition {
            v.insert("layer".into(), json!(c));
        }
        Some(Value::Object(v))
    }

    fn light(&mut self, light: &Light) -> Option<Value> {
        let midi = self.midi(light.control.as_deref(), light.midi.as_deref(), true)?;
        let mut v = serde_json::to_value(light)
            .ok()
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default();
        v.remove("control");
        v.remove("if");
        v.insert("midi".into(), json!(midi.to_string()));
        if let Some(c) = &light.control {
            v.entry("name").or_insert(json!(c));
            let dl = self
                .device
                .and_then(|d| d.controls.get(c))
                .and_then(|c| c.light.as_ref());
            if let Some(dl) = dl {
                // The palette's colours, with the light's own over them.
                if let Some(p) = dl
                    .palette
                    .as_ref()
                    .and_then(|p| self.device?.palettes.get(p))
                {
                    let mut colors = p.clone();
                    for (k, b) in light.colors.iter().flatten() {
                        colors.insert(k.clone(), *b);
                    }
                    v.insert("colors".into(), serde_json::to_value(&colors).unwrap());
                }
                if light.color_notes.is_none() && dl.color_notes == Some(true) {
                    v.insert("color_notes".into(), json!(true));
                }
                // A value light: how the LED takes a level or a colour.
                if light.show.is_some() {
                    if let Some(k) = &dl.kind {
                        v.insert("light_type".into(), json!(k));
                    }
                    if let Some(t) = &dl.message {
                        v.insert("rgb_message".into(), json!(t));
                    }
                }
            }
        }
        if let (true, Some(text)) = (self.runtime, &light.condition) {
            v.insert("layer".into(), json!(text));
        } else if let Some(text) = &light.condition {
            match self.layer(text) {
                Ok(l) if !l.is_empty() => {
                    v.insert("layer".into(), json!(l));
                }
                Ok(_) => {}
                Err(why) => {
                    self.report.push(format!(
                        "light on '{}': if '{text}' uses {why}; kept off",
                        light.target()
                    ));
                    v.insert("off".into(), json!(true));
                    v.insert("if".into(), json!(text));
                }
            }
        }
        Some(Value::Object(v))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEVICE: &str = r#"{
      "format": "opendj-device", "version": 2, "name": "Tiny",
      "category": "decks",
      "match": { "midi_ports": ["Tiny MIDI"] },
      "controls": {
        "shift": { "kind": "button", "midi": "90 3F" },
        "deck1.play": { "kind": "button", "midi": "90 0B", "light": { "midi": "90 0B" } },
        "deck1.pad1": { "kind": "pad", "midi": "97 00",
          "light": { "midi": "97 00", "type": "palette", "palette": "pads" } },
        "deck1.tempo": { "kind": "fader", "midi": "B0 00+B0 20" }
      },
      "palettes": { "pads": { "red": 1, "green": 25 } }
    }"#;

    #[test]
    fn version_2_1_row_feel_is_reported_for_version_1_and_kept_for_the_runtime() {
        let d = Device::from_json(DEVICE).unwrap();
        let m = Mapping::from_json(
            r#"{ "format": "opendj-mapping", "version": 2, "name": "T", "device": "Tiny",
                 "rows": [ { "control": "deck1.play", "bind": "[Channel1],play", "repeat": "80 ms" },
                           { "control": "deck1.tempo", "bind": "[Channel1],rate", "curve": "log" } ] }"#,
        )
        .unwrap();
        let old = to_v1(&m, Some(&d));
        let said = old.report.join("\n");
        assert!(
            said.contains("'deck1.play': `repeat` needs a version 2.1 app"),
            "{said}"
        );
        assert!(said.contains("'deck1.tempo': `curve`"), "{said}");
        assert!(!old.value.to_string().contains("repeat"));
        let rt = for_runtime(&m, Some(&d)).value.to_string();
        assert!(rt.contains("\"repeat\":\"80 ms\"") && rt.contains("\"curve\":\"log\""));
    }

    #[test]
    fn set_up_messages_device_first_and_mapping_last_away() {
        let mut d = Device::from_json(DEVICE).unwrap();
        d.on_connect = vec!["9F 0C 7F".into()];
        d.on_disconnect = vec!["9F 0C 00".into()];
        let mut m = Mapping::new("T");
        m.on_connect = vec!["B6 45 7F".into()];
        m.on_disconnect = vec!["B6 45 00".into()];
        let v = for_runtime(&m, Some(&d)).value;
        assert_eq!(v["on_connect"], json!(["9F 0C 7F", "B6 45 7F"]));
        assert_eq!(v["on_disconnect"], json!(["B6 45 00", "9F 0C 00"]));
        let v = for_runtime(&Mapping::new("T"), None).value;
        assert!(v.get("on_connect").is_none());
    }

    #[test]
    fn names_modifiers_and_layers() {
        let d = Device::from_json(DEVICE).unwrap();
        let m = Mapping::from_json(
            r#"{
          "format": "opendj-mapping", "version": 2, "name": "T", "device": "Tiny",
          "modifiers": {
            "shift": { "type": "hold", "control": "shift" },
            "mode": { "type": "cycle", "states": ["a", "b"], "next": "deck1.pad1" }
          },
          "layers": { "shifted": "shift" },
          "rows": [
            { "control": "shift", "script": "x" },
            { "control": "deck1.play", "bind": "[Channel1],play" },
            { "control": "deck1.play", "if": "shifted", "script": "deck 1 start" },
            { "control": "deck1.play", "if": "deck1.playing", "script": "deck 1 stop" },
            { "control": "deck1.tempo", "bind": "[Channel1],rate" }
          ],
          "lights": [ { "control": "deck1.pad1", "script": "color 'red'" } ]
        }"#,
        )
        .unwrap();
        let out = to_v1(&m, Some(&d));
        let v = &out.value;
        assert_eq!(v["controller"]["ports"][0], "Tiny MIDI");
        assert_eq!(v["variables"]["shift"]["default"], 0.0);
        let rows = v["rows"].as_array().unwrap();
        assert_eq!(rows[0]["script"], "set_var 'shift' 1");
        assert_eq!(rows[1]["when"], "release");
        assert_eq!(rows[2]["midi"], "90 0B");
        assert_eq!(rows[3]["layer"], "shift");
        assert_eq!(rows[4]["off"], true);
        assert_eq!(rows[5]["midi"], "B0 00+B0 20");
        assert_eq!(v["lights"][0]["colors"]["green"], 25);
        // The shift row on the shift button, the cycle and the app-state row.
        assert_eq!(out.report.len(), 3, "{:?}", out.report);

        let rt = for_runtime(&m, Some(&d));
        assert!(rt.report.is_empty(), "{:?}", rt.report);
        let v = &rt.value;
        assert_eq!(v["modifiers"]["shift"]["midi"], "90 3F");
        assert_eq!(v["modifiers"]["mode"]["next_midi"], "97 00");
        assert_eq!(v["layers"]["shifted"], "shift");
        let rows = v["rows"].as_array().unwrap();
        assert_eq!(rows[0]["script"], "set_var 'shift' 1");
        assert_eq!(rows[2]["script"], "x");
        assert_eq!(rows[5]["layer"], "deck1.playing");
        assert!(rows[5].get("off").is_none());
    }
}
