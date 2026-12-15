//! Controller screens written from version 2 mappings: a light with `text`
//! on a `screen` control. The device file gives the message template
//! (`F0 00 20 29 02 15 06 {target} {field} {text} F7`), its fields and
//! targets; the light says what to show: the parameter last moved, with a
//! pickup hint while its knob hasn't caught it, or fixed words.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
enum Part {
    Byte(u8),
    Target,
    Field,
    Text,
}

/// What a screen shows now: lines by field name, on a target.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub target: Option<&'static str>,
    pub title: String,
    pub value: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    template: Vec<Part>,
    fields: HashMap<String, u8>,
    targets: HashMap<String, u8>,
    length: Option<usize>,
    /// Sent after a target's text changes, to show it (`{target}` filled).
    show: Vec<Part>,
    /// `touched`, or words to show.
    pub text: String,
    pub pickup: bool,
    pub hold: Duration,
    pub resting: Option<String>,
    /// What was last sent, by field, so only changes go out.
    sent: HashMap<(Option<u8>, u8), String>,
}

impl Screen {
    /// From the runtime form `for_runtime` writes (`screens` entries).
    pub fn from_json(v: &Value) -> Option<Self> {
        let parts = |t: &str| {
            t.split_whitespace()
                .map(|w| match w {
                    "{target}" => Some(Part::Target),
                    "{field}" => Some(Part::Field),
                    "{text}" => Some(Part::Text),
                    _ => u8::from_str_radix(w, 16).ok().map(Part::Byte),
                })
                .collect::<Option<Vec<_>>>()
        };
        let template = parts(v["template"].as_str()?)?;
        let show = match v["show"].as_str() {
            Some(t) => parts(t)?,
            None => Vec::new(),
        };
        let numbers = |key: &str| -> HashMap<String, u8> {
            v[key]
                .as_object()
                .map(|o| {
                    o.iter()
                        .filter_map(|(k, n)| Some((k.clone(), number(n)?)))
                        .collect()
                })
                .unwrap_or_default()
        };
        Some(Screen {
            template,
            fields: numbers("fields"),
            targets: numbers("targets"),
            length: v["length"].as_u64().map(|n| n as usize),
            show,
            text: v["text"].as_str()?.to_string(),
            pickup: v["pickup"].as_bool().unwrap_or(false),
            hold: Duration::from_millis(v["hold_ms"].as_u64().unwrap_or(1500)),
            resting: v["resting"].as_str().map(str::to_string),
            sent: HashMap::new(),
        })
    }

    /// The message writing `text` into `field` on `target`. Text is ASCII,
    /// anything else a `?`, cut to the screen's length.
    fn message(&self, target: Option<u8>, field: u8, text: &str) -> Vec<u8> {
        let limit = self.length.unwrap_or(usize::MAX);
        let mut out = Vec::new();
        for p in &self.template {
            match p {
                Part::Byte(b) => out.push(*b),
                Part::Target => out.push(target.unwrap_or(0)),
                Part::Field => out.push(field),
                Part::Text => out.extend(text.chars().take(limit).map(|c| {
                    if c.is_ascii() && !c.is_ascii_control() {
                        c as u8
                    } else {
                        b'?'
                    }
                })),
            }
        }
        out
    }

    /// The messages that bring the screen to `shown`: only fields that
    /// changed. With one field, title and value share it.
    pub fn update(&mut self, shown: &Shown) -> Vec<Vec<u8>> {
        let target = shown.target.and_then(|t| self.targets.get(t).copied());
        let mut lines = Vec::new();
        match (self.fields.get("title"), self.fields.get("value")) {
            (Some(&t), Some(&v)) => {
                lines.push((t, shown.title.clone()));
                lines.push((v, shown.value.clone()));
            }
            _ => {
                let field = self
                    .fields
                    .get("title")
                    .or_else(|| self.fields.values().min())
                    .copied()
                    .unwrap_or(0);
                let joined = match shown.value.is_empty() {
                    true => shown.title.clone(),
                    false => format!("{} {}", shown.title, shown.value),
                };
                lines.push((field, joined));
            }
        }
        let mut out = Vec::new();
        for (field, text) in lines {
            if self.sent.get(&(target, field)) != Some(&text) {
                out.push(self.message(target, field, &text));
                self.sent.insert((target, field), text);
            }
        }
        if !out.is_empty() && !self.show.is_empty() {
            out.push(
                self.show
                    .iter()
                    .map(|p| match p {
                        Part::Target => target.unwrap_or(0),
                        Part::Byte(b) => *b,
                        _ => 0,
                    })
                    .collect(),
            );
        }
        out
    }

    /// What to show at `now`, given the parameter last moved (its name,
    /// value text and when) and its pickup hint.
    pub fn shown(
        &self,
        touched: Option<(&str, &str, Instant)>,
        hint: Option<&str>,
        now: Instant,
    ) -> Option<Shown> {
        if self.text != "touched" {
            return Some(Shown {
                target: Some("resting"),
                title: self.text.clone(),
                value: String::new(),
            });
        }
        match touched {
            Some((name, value, at)) if now < at + self.hold => Some(Shown {
                target: Some("flash"),
                title: name.to_string(),
                value: match (self.pickup, hint) {
                    (true, Some(h)) => h.to_string(),
                    _ => value.to_string(),
                },
            }),
            _ => self.resting.as_ref().map(|r| Shown {
                target: Some("resting"),
                title: r.clone(),
                value: String::new(),
            }),
        }
    }
}

/// `54`, `"36"` (hex) or `"0x36"`.
fn number(v: &Value) -> Option<u8> {
    match v {
        Value::Number(n) => n.as_u64().and_then(|n| u8::try_from(n).ok()),
        Value::String(s) => u8::from_str_radix(s.trim_start_matches("0x"), 16).ok(),
        _ => None,
    }
}

/// A control's name for a screen: the app's (`[Instrument1],parameter3_name`)
/// or one made from its address (`Deck 1 volume`).
pub fn name_of(group: &str, key: &str) -> String {
    let own = crate::texts::text(group, &format!("{key}_name"));
    if !own.is_empty() {
        return own;
    }
    let inner = group.trim_matches(['[', ']']);
    let numbered = |prefix: &str, word: &str| {
        inner
            .strip_prefix(prefix)
            .filter(|n| n.chars().all(|c| c.is_ascii_digit()) && !n.is_empty())
            .map(|n| format!("{word} {n}"))
    };
    let place = numbered("Channel", "Deck")
        .or_else(|| numbered("Sampler", "Sampler"))
        .or_else(|| numbered("Instrument", "Instrument"))
        .or_else(|| numbered("EffectRack1_EffectUnit", "FX"))
        .unwrap_or_else(|| match inner {
            "Master" | "Main" => "Main".into(),
            other => other.replace('_', " "),
        });
    format!("{place} {}", key.replace('_', " "))
}

/// A control's value for a screen: the app's text for it, else a percent.
pub fn value_of(group: &str, key: &str, parameter: f64) -> String {
    let own = crate::texts::text(group, &format!("{key}_text"));
    if !own.is_empty() {
        return own;
    }
    percent(parameter)
}

pub fn percent(parameter: f64) -> String {
    format!("{}%", (parameter.clamp(0.0, 1.0) * 100.0).round() as i32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn lcxl3_json() -> Value {
        json!({
            "template": "F0 00 20 29 02 15 06 {target} {field} {text} F7",
            "fields": { "title": 0, "value": 1 },
            "targets": { "flash": "36", "resting": "35" },
            "length": 9,
            "text": "touched", "pickup": true, "resting": "Deck 1"
        })
    }

    fn lcxl3() -> Screen {
        Screen::from_json(&lcxl3_json()).unwrap()
    }

    #[test]
    fn a_show_message_follows_new_text() {
        let mut v = serde_json::to_value(lcxl3_json()).unwrap();
        v["show"] = json!("F0 00 20 29 02 15 04 {target} 7F F7");
        let mut s = Screen::from_json(&v).unwrap();
        let now = Instant::now();
        let shown = s.shown(Some(("Cutoff", "64%", now)), None, now).unwrap();
        let out = s.update(&shown);
        assert_eq!(out.len(), 3);
        assert_eq!(
            out[2],
            [0xF0, 0x00, 0x20, 0x29, 0x02, 0x15, 0x04, 0x36, 0x7F, 0xF7]
        );
        assert!(s.update(&shown).is_empty());
    }

    #[test]
    fn writes_the_touched_parameter_then_rests() {
        let mut s = lcxl3();
        let now = Instant::now();
        let shown = s
            .shown(Some(("Cutoff frequency", "64%", now)), None, now)
            .unwrap();
        let out = s.update(&shown);
        assert_eq!(out.len(), 2);
        assert_eq!(
            out[0],
            [
                &[0xF0, 0x00, 0x20, 0x29, 0x02, 0x15, 0x06, 0x36, 0x00][..],
                b"Cutoff fr",
                &[0xF7]
            ]
            .concat()
        );
        assert_eq!(out[1][9..12], *b"64%");
        // Nothing changed: nothing sent.
        assert!(s.update(&shown).is_empty());
        // The hold is over: the resting words.
        let later = now + Duration::from_secs(2);
        let rest = s
            .shown(Some(("Cutoff frequency", "64%", now)), None, later)
            .unwrap();
        let out = s.update(&rest);
        assert_eq!(out[0][7], 0x35);
        assert_eq!(out[0][9..15], *b"Deck 1");
    }

    #[test]
    fn pickup_hint_replaces_the_value() {
        let s = lcxl3();
        let now = Instant::now();
        let shown = s
            .shown(Some(("Volume", "80%", now)), Some("Raise to 80%"), now)
            .unwrap();
        assert_eq!(shown.value, "Raise to 80%");
    }

    #[test]
    fn names_from_the_app_or_the_address() {
        assert_eq!(name_of("[Channel2]", "volume"), "Deck 2 volume");
        assert_eq!(name_of("[EffectRack1_EffectUnit1]", "mix"), "FX 1 mix");
        crate::texts::set_text("[Instrument7]", "parameter3_name", "Cutoff");
        assert_eq!(name_of("[Instrument7]", "parameter3"), "Cutoff");
        assert_eq!(value_of("[Instrument7]", "parameter3", 0.5), "50%");
    }
}
