//! Plays recorded MIDI through a mapping without an app: which rows act on
//! each message, as the spec says (modifiers, conditions, most terms wins,
//! `when`). App-state words read what the recording sets with `state`
//! lines, and are otherwise false.
//!
//! A recording is text, one message per line: the time in milliseconds and
//! the message in hex, `250 90 0B 7F`. The time may be left out (then it is
//! the line before's). `state deck1.playing 1` sets app state; `#` starts a
//! comment.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::time::{Duration, Instant};

use serde_json::Value as Json;

use crate::condition::{Condition, Lookup, Value};
use crate::device::Device;
use crate::mapping::Mapping;
use crate::midi::Midi;
use crate::modifiers::{key, Def, Modifiers, DOUBLE_PRESS};

/// Held this long, a press is a long press.
pub const LONG_PRESS: Duration = Duration::from_millis(500);

/// One recorded line.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Midi {
        at: Duration,
        bytes: [u8; 3],
    },
    State {
        at: Duration,
        name: String,
        value: Value,
    },
}

/// Reads a recording.
pub fn read_recording(text: &str) -> Result<Vec<Event>, String> {
    let mut out = Vec::new();
    let mut at = Duration::ZERO;
    for (n, raw) in text.lines().enumerate() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let bad = || format!("line {}: can't read '{raw}'", n + 1);
        let words: Vec<&str> = line.split_whitespace().collect();
        if words[0] == "state" {
            let [_, name, v] = words.as_slice() else {
                return Err(bad());
            };
            let value = v
                .parse::<f64>()
                .map(Value::Number)
                .unwrap_or_else(|_| Value::Text(v.to_string()));
            out.push(Event::State {
                at,
                name: name.to_string(),
                value,
            });
            continue;
        }
        let hex = match words.len() {
            4 => {
                let ms: f64 = words[0].trim_end_matches("ms").parse().map_err(|_| bad())?;
                at = Duration::from_secs_f64(ms.max(0.0) / 1000.0);
                &words[1..]
            }
            3 => &words[..],
            _ => return Err(bad()),
        };
        let mut bytes = [0u8; 3];
        for (b, w) in bytes.iter_mut().zip(hex) {
            *b = u8::from_str_radix(w, 16).map_err(|_| bad())?;
        }
        out.push(Event::Midi { at, bytes });
    }
    Ok(out)
}

/// What one message did.
#[derive(Clone, Debug, PartialEq)]
pub struct Acted {
    pub at: Duration,
    pub midi: [u8; 3],
    /// `press`, `release`, `long`, `tap`, `double`, or `modifier`.
    pub when: String,
    /// The row's control name, or its MIDI.
    pub target: String,
    /// `bind [Channel1],play`, `script deck 1 start`, `js X.y [Channel1]`,
    /// or `shift = 1` for a modifier.
    pub action: String,
}

impl fmt::Display for Acted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:>6} ms  {:02X} {:02X} {:02X}  {:<8} {:<16} {}",
            self.at.as_millis(),
            self.midi[0],
            self.midi[1],
            self.midi[2],
            self.when,
            self.target,
            self.action
        )
    }
}

struct RowRt {
    key: (u8, u8),
    /// A Control Change on a fader or knob: every message is a move.
    continuous: bool,
    when: String,
    condition: Option<Condition>,
    terms: usize,
    target: String,
    action: String,
}

/// A mapping being played.
pub struct Player {
    rows: Vec<RowRt>,
    mods: Modifiers,
    vars: HashMap<String, f64>,
    state: BTreeMap<String, Value>,
    held: HashMap<(u8, u8), Duration>,
    long_done: HashSet<(u8, u8)>,
    last_press: HashMap<(u8, u8), Duration>,
    start: Instant,
    /// What didn't resolve (controls the device file lacks).
    pub report: Vec<String>,
}

fn action_text(r: &Json) -> String {
    if let Some(b) = r["bind"].as_str() {
        return format!("bind {b}");
    }
    if let Some(s) = r["script"].as_str() {
        return format!("script {s}");
    }
    if let Some(j) = r["js"].as_str() {
        return format!("js {j} {}", r["group"].as_str().unwrap_or(""));
    }
    "nothing".into()
}

impl Player {
    pub fn new(m: &Mapping, device: Option<&Device>) -> Self {
        let rt = crate::downgrade::for_runtime(m, device);
        let layers = m.parsed_layers();
        let mods: Vec<Def> = rt.value["modifiers"]
            .as_object()
            .map(|o| o.iter().filter_map(|(n, v)| Def::from_json(n, v)).collect())
            .unwrap_or_default();
        let vars = mods.iter().map(|d| (d.name.clone(), d.default)).collect();
        let kind_of = |name: &str| {
            device
                .and_then(|d| d.controls.get(name))
                .map(|c| c.kind.as_str())
        };
        let rows = rt.value["rows"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|r| !r["off"].as_bool().unwrap_or(false))
            .filter_map(|r| {
                let midi = Midi::parse(r["midi"].as_str()?)?;
                let condition = r["layer"]
                    .as_str()
                    .filter(|l| !l.trim().is_empty())
                    .map(|l| {
                        Condition::parse(l)
                            .map(|c| c.expand(&layers))
                            .unwrap_or_else(|_| Condition::Name(String::new()))
                    });
                let name = r["name"].as_str().unwrap_or_default();
                let cc = midi.status & 0xF0 == 0xB0 || midi.status & 0xF0 == 0xE0;
                let continuous =
                    cc && !matches!(kind_of(name), Some("button" | "pad" | "touch" | "switch"));
                Some(RowRt {
                    key: key(midi.status, midi.number),
                    continuous,
                    when: r["when"].as_str().unwrap_or("press").to_string(),
                    terms: condition.as_ref().map_or(0, |c| c.terms(&BTreeMap::new())),
                    condition,
                    target: if name.is_empty() {
                        midi.to_string()
                    } else {
                        name.to_string()
                    },
                    action: action_text(r),
                })
            })
            .collect();
        Self {
            rows,
            mods: Modifiers::new(mods),
            vars,
            state: BTreeMap::new(),
            held: HashMap::new(),
            long_done: HashSet::new(),
            last_press: HashMap::new(),
            start: Instant::now(),
            report: rt.report,
        }
    }

    fn holds(&self, c: &Option<Condition>) -> bool {
        let Some(c) = c else { return true };
        let look = Look {
            vars: &self.vars,
            defs: &self.mods.defs,
            state: &self.state,
        };
        c.eval(&look, &BTreeMap::new())
    }

    /// The rows that act for a message key and `when`: of those whose
    /// condition holds, the one with most terms (the last on a tie); rows
    /// with no condition all act.
    fn best(&self, k: (u8, u8), when: &str, continuous: Option<bool>) -> Vec<&RowRt> {
        let mut best: Vec<&RowRt> = Vec::new();
        for r in &self.rows {
            if r.key != k || r.when != when || continuous.is_some_and(|c| c != r.continuous) {
                continue;
            }
            if !self.holds(&r.condition) {
                continue;
            }
            match best.first().map(|b| b.terms) {
                None => best.push(r),
                Some(t) if r.terms > t || (r.terms == t && t > 0) => best = vec![r],
                Some(t) if r.terms == t => best.push(r),
                Some(_) => {}
            }
        }
        best
    }

    /// Long presses that are due by `at`.
    fn longs(&mut self, at: Duration, out: &mut Vec<Acted>) {
        let due: Vec<((u8, u8), Duration)> = self
            .held
            .iter()
            .filter(|(k, t)| !self.long_done.contains(*k) && at >= **t + LONG_PRESS)
            .map(|(k, t)| (*k, *t))
            .collect();
        for (k, t) in due {
            self.long_done.insert(k);
            for r in self.best(k, "long", None) {
                out.push(Acted {
                    at: t + LONG_PRESS,
                    midi: [k.0, k.1, 0x7F],
                    when: "long".into(),
                    target: r.target.clone(),
                    action: r.action.clone(),
                });
            }
        }
    }

    pub fn feed(&mut self, event: &Event) -> Vec<Acted> {
        let mut out = Vec::new();
        let (at, bytes) = match event {
            Event::State { at, name, value } => {
                self.longs(*at, &mut out);
                self.state.insert(name.clone(), value.clone());
                return out;
            }
            Event::Midi { at, bytes } => (*at, *bytes),
        };
        self.longs(at, &mut out);
        let [status, number, value] = bytes;
        // Channel pressure has one data byte: its value.
        let (number, value) = if status & 0xF0 == 0xD0 {
            (0, number)
        } else {
            (number, value)
        };
        // Pitch bend's second byte is the low half of its value.
        let k = key(status, if status & 0xF0 == 0xE0 { 0 } else { number });
        let before = self.vars.clone();
        let taken = self.mods.message(
            &mut self.vars,
            status,
            number,
            value,
            self.start + at,
            120.0,
        );
        for d in &self.mods.defs {
            let now = self.vars.get(&d.name).copied();
            if now != before.get(&d.name).copied() {
                out.push(Acted {
                    at,
                    midi: bytes,
                    when: "modifier".into(),
                    target: d.name.clone(),
                    action: format!("{} = {}", d.name, d.shown(now.unwrap_or(0.0))),
                });
            }
        }
        if taken {
            return out;
        }
        // A fader or knob: every message is a move.
        let moves = self.best(k, "press", Some(true));
        if !moves.is_empty() {
            for r in moves {
                out.push(Acted {
                    at,
                    midi: bytes,
                    when: "press".into(),
                    target: r.target.clone(),
                    action: r.action.clone(),
                });
            }
            return out;
        }
        let pressed = status & 0xF0 != 0x80 && value > 0;
        let mut whens = Vec::new();
        if pressed {
            whens.push("press");
            if self
                .last_press
                .get(&k)
                .is_some_and(|t| at.saturating_sub(*t) <= DOUBLE_PRESS)
            {
                whens.push("double");
            }
            self.held.insert(k, at);
            self.long_done.remove(&k);
        } else {
            whens.push("release");
            if let Some(t) = self.held.remove(&k) {
                if at.saturating_sub(t) < LONG_PRESS {
                    whens.push("tap");
                }
                self.last_press.insert(k, t);
            }
        }
        for when in whens {
            for r in self.best(k, when, Some(false)) {
                out.push(Acted {
                    at,
                    midi: bytes,
                    when: when.into(),
                    target: r.target.clone(),
                    action: r.action.clone(),
                });
            }
        }
        out
    }

    /// Plays a whole recording.
    pub fn play(&mut self, events: &[Event]) -> Vec<Acted> {
        let mut out: Vec<Acted> = events.iter().flat_map(|e| self.feed(e)).collect();
        let end = events
            .iter()
            .map(|e| match e {
                Event::Midi { at, .. } | Event::State { at, .. } => *at,
            })
            .max()
            .unwrap_or_default();
        self.longs(end + LONG_PRESS, &mut out);
        out
    }
}

struct Look<'a> {
    vars: &'a HashMap<String, f64>,
    defs: &'a [Def],
    state: &'a BTreeMap<String, Value>,
}

impl Lookup for Look<'_> {
    fn value(&self, name: &str) -> Option<Value> {
        if let Some(v) = self.vars.get(name) {
            return Some(match self.defs.iter().find(|d| d.name == name) {
                Some(d) => d.shown(*v),
                None => Value::Number(*v),
            });
        }
        self.state.get(name).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plays_a_recording() {
        let m = Mapping::from_json(
            r#"{
          "format": "opendj-mapping", "version": 2, "name": "T",
          "modifiers": {
            "shift": { "type": "hold", "midi": "90 3F" },
            "mode": { "type": "cycle", "states": ["hotcues", "rolls"], "next_midi": "90 40" }
          },
          "rows": [
            { "midi": "90 0B", "bind": "[Channel1],play" },
            { "midi": "90 0B", "if": "shift", "script": "deck 1 start" },
            { "midi": "90 0B", "if": "deck1.playing & shift", "script": "deck 1 stop" },
            { "midi": "97 00", "if": "mode == rolls", "script": "deck 1 roll 0.25" },
            { "midi": "97 00", "if": "mode == rolls", "when": "release", "script": "deck 1 roll_off" },
            { "midi": "90 0C", "when": "long", "script": "deck 1 sync_lock" },
            { "midi": "B0 13", "bind": "[Channel1],volume" }
          ]
        }"#,
        )
        .unwrap();
        let rec = read_recording(
            "0 90 0B 7F\n10 80 0B 00\n\
             100 90 3F 7F\n90 0B 7F   # shifted\n\
             state deck1.playing 1\n110 90 0B 7F\n120 90 3F 00\n\
             200 90 40 7F\n210 97 00 7F\n220 87 00 00\n\
             300 90 0C 7F\n900 80 0C 00\n1000 B0 13 40\n",
        )
        .unwrap();
        let acted = Player::new(&m, None).play(&rec);
        let lines: Vec<String> = acted
            .iter()
            .map(|a| format!("{} {}", a.when, a.action))
            .collect();
        assert_eq!(
            lines,
            [
                "press bind [Channel1],play",
                "modifier shift = 1",
                "press script deck 1 start",
                "press script deck 1 stop",
                "modifier shift = 0",
                "modifier mode = rolls",
                "press script deck 1 roll 0.25",
                "release script deck 1 roll_off",
                "long script deck 1 sync_lock",
                "press bind [Channel1],volume",
            ],
            "{acted:#?}"
        );
    }
}
