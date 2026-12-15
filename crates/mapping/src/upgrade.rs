//! Version 1 files read as version 2.
//!
//! `layer` becomes `if` (`"m1=2 & m2=0"` → `"m1 == 2 & m2 == 0"`), `variables`
//! become modifiers of type `value`, files from openDJ 0.4 (`changes` and no
//! `format`) have their `changes` read as `rows`. Rows keep `midi`.

use serde_json::{Map, Value};

use crate::condition::Condition;
use crate::mapping::{Mapping, Modifier, MAPPING_FORMAT, VERSION};

pub fn from_v1(v: Value) -> Result<Mapping, String> {
    let Value::Object(mut o) = v else {
        return Err("a mapping is a JSON object".into());
    };
    if !o.contains_key("rows") {
        if let Some(changes) = o.remove("changes") {
            o.insert("rows".into(), changes);
        }
    }
    let variables = o.remove("variables");
    for list in ["rows", "lights"] {
        if let Some(Value::Array(items)) = o.get_mut(list) {
            for item in items.iter_mut() {
                if let Value::Object(r) = item {
                    layer_to_if(r)?;
                }
            }
        }
    }
    o.insert("format".into(), Value::String(MAPPING_FORMAT.into()));
    o.insert("version".into(), Value::from(VERSION));
    if !o.contains_key("name") {
        o.insert("name".into(), Value::String("Untitled".into()));
    }
    let mut m: Mapping = serde_json::from_value(Value::Object(o)).map_err(|e| e.to_string())?;
    if let Some(Value::Object(vars)) = variables {
        for (name, spec) in vars {
            let mut modifier = Modifier {
                kind: "value".into(),
                ..Default::default()
            };
            if let Value::Object(s) = spec {
                modifier.default = s.get("default").cloned();
                modifier.saved = s.get("saved").and_then(Value::as_bool);
            }
            m.modifiers.insert(name, modifier);
        }
    }
    Ok(m)
}

/// Puts the device file's control names on rows, lights and modifiers
/// that give only MIDI, and names the device. Returns how many it named.
pub fn name_controls(m: &mut Mapping, d: &crate::device::Device) -> usize {
    use crate::midi::Midi;
    let find = |text: &Option<String>, light: bool| -> Option<String> {
        let want = Midi::parse(text.as_deref()?)?;
        d.controls
            .iter()
            .find(|(_, c)| {
                let have = if light {
                    c.light.as_ref().and_then(|l| l.midi.as_deref())
                } else {
                    c.midi.as_deref()
                };
                // A 14-bit row keeps its own MIDI unless the device names
                // the same pair: the name alone would lose the LSB.
                have.and_then(Midi::parse).is_some_and(|h| {
                    (light || h.lsb == want.lsb)
                        && h.status == want.status
                        && h.number == want.number
                        || (!light
                            && h.status & 0xF0 == 0x90
                            && want.status == (0x80 | (h.status & 0x0F))
                            && h.number == want.number)
                })
            })
            .map(|(name, _)| name.clone())
    };
    // A note's release, named, would turn into the press of its control:
    // it keeps its own MIDI unless the device names it as the release, or
    // the row already says it acts on release.
    let release_of = |text: &Option<String>| -> Option<String> {
        let want = Midi::parse(text.as_deref()?)?;
        d.controls
            .iter()
            .find(|(_, c)| {
                c.release
                    .as_deref()
                    .and_then(Midi::parse)
                    .is_some_and(|h| h.status == want.status && h.number == want.number)
            })
            .map(|(name, _)| name.clone())
    };
    let is_release = |text: &Option<String>| {
        text.as_deref()
            .and_then(Midi::parse)
            .is_some_and(|m| m.status & 0xF0 == 0x80)
    };
    let mut n = 0;
    for r in &mut m.rows {
        if r.control.is_none() && is_release(&r.midi) && r.when() != "release" {
            if let Some(name) = release_of(&r.midi) {
                r.control = Some(name);
                r.midi = None;
                r.when = Some("release".into());
                n += 1;
            }
            continue;
        }
        if r.control.is_none() {
            if let Some(name) = find(&r.midi, false) {
                r.control = Some(name);
                r.midi = None;
                n += 1;
            }
        }
    }
    for l in &mut m.lights {
        if l.control.is_none() {
            if let Some(name) = find(&l.midi, true) {
                l.control = Some(name);
                l.midi = None;
                n += 1;
            }
        }
    }
    for md in m.modifiers.values_mut() {
        if md.control.is_none() {
            if let Some(name) = find(&md.midi, false) {
                md.control = Some(name);
                md.midi = None;
                n += 1;
            }
        }
    }
    if n > 0 {
        m.device = Some(d.name.clone());
    }
    n
}

fn layer_to_if(r: &mut Map<String, Value>) -> Result<(), String> {
    if let Some(Value::String(layer)) = r.remove("layer") {
        if !layer.trim().is_empty() {
            let c = Condition::from_v1_layer(&layer)?;
            r.insert("if".into(), Value::String(c.to_string()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_controls_from_a_device_file() {
        let d = crate::device::Device::from_json(
            r#"{ "format": "opendj-device", "version": 2, "name": "Tiny",
                 "controls": { "deck1.play": { "kind": "button", "midi": "90 0B",
                                               "light": { "midi": "90 0B" } } } }"#,
        )
        .unwrap();
        let mut m = Mapping::from_json(
            r#"{ "format": "opendj-mapping", "version": 1, "name": "T",
                 "rows": [ { "midi": "90 0B", "bind": "[Channel1],play" },
                           { "midi": "80 0B", "when": "release", "script": "x" },
                           { "midi": "90 0C", "script": "y" } ],
                 "lights": [ { "midi": "90 0B", "bind": "[Channel1],play_indicator" } ] }"#,
        )
        .unwrap();
        assert_eq!(name_controls(&mut m, &d), 3);
        assert_eq!(m.device.as_deref(), Some("Tiny"));
        assert_eq!(m.rows[1].control.as_deref(), Some("deck1.play"));
        assert_eq!(m.rows[2].midi.as_deref(), Some("90 0C"));
        assert!(crate::validate::mapping(&m, Some(&d)).is_empty());
    }

    #[test]
    fn keeps_releases_and_14_bit_pairs_the_device_does_not_name() {
        let d = crate::device::Device::from_json(
            r#"{ "format": "opendj-device", "version": 2, "name": "Tiny",
                 "controls": { "deck1.play": { "kind": "button", "midi": "90 0B" },
                               "deck1.tempo": { "kind": "fader", "midi": "B0 00" } } }"#,
        )
        .unwrap();
        let mut m = Mapping::from_json(
            r#"{ "format": "opendj-mapping", "version": 1, "name": "T",
                 "rows": [ { "midi": "90 0B", "js": "T.play" },
                           { "midi": "80 0B", "js": "T.play" },
                           { "midi": "B0 00+B0 20", "bind": "[Channel1],rate" } ] }"#,
        )
        .unwrap();
        assert_eq!(name_controls(&mut m, &d), 1);
        assert_eq!(m.rows[0].control.as_deref(), Some("deck1.play"));
        // Named, the release would act on the press too; the pair would
        // lose its LSB.
        assert_eq!(m.rows[1].midi.as_deref(), Some("80 0B"));
        assert!(m.rows[2].control.is_none());
    }

    #[test]
    fn version_1_file() {
        let text = r#"{
          "format": "opendj-mapping", "version": 1, "name": "K2",
          "variables": { "shift": { "default": 0, "saved": false } },
          "rows": [
            { "midi": "9E 0F", "name": "SHIFT", "script": "set_var 'shift' 1" },
            { "midi": "BE 00", "layer": "shift", "script": "adjust '[Master],headGain'", "steps": true },
            { "midi": "BE 01", "layer": "m1=2 & m2=0", "bind": "[Channel1],pregain", "smooth": 0.5 }
          ],
          "lights": [ { "midi": "9E 34", "layer": "shift", "script": "on" } ],
          "future_field": [1, 2]
        }"#;
        let m = Mapping::from_json(text).unwrap();
        assert_eq!(m.version, 2);
        assert_eq!(m.rows[1].condition.as_deref(), Some("shift"));
        assert_eq!(m.rows[2].condition.as_deref(), Some("m1 == 2 & m2 == 0"));
        assert_eq!(m.rows[2].smooth, Some(0.5));
        assert_eq!(m.lights[0].condition.as_deref(), Some("shift"));
        assert_eq!(m.modifiers["shift"].kind, "value");
        assert_eq!(m.extra["future_field"], serde_json::json!([1, 2]));
        let again = Mapping::from_json(&m.to_json()).unwrap();
        assert_eq!(again, m);
    }

    #[test]
    fn opendj_0_4_file() {
        let text = r#"{ "name": "Old", "based_on": "Pioneer-DDJ-FLX4.midi.xml",
            "changes": [ { "midi": "90 0B", "bind": "[Channel1],cue_default" } ] }"#;
        let m = Mapping::from_json(text).unwrap();
        assert_eq!(m.rows.len(), 1);
        assert_eq!(m.based_on.as_deref(), Some("Pioneer-DDJ-FLX4.midi.xml"));
    }

    #[test]
    fn newer_versions_refused() {
        let e = Mapping::from_json(r#"{"format":"opendj-mapping","version":3,"name":"x"}"#)
            .unwrap_err();
        assert!(e.contains("newer"));
    }
}
