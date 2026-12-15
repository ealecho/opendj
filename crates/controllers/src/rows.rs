//! openDJ mappings' openDJscript rows and lights, as a controller runs them:
//! layers made of the mapping's variables, long, tap and double presses,
//! fader and knob values handed to the line, and lights that ask a line
//! what to show.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use opendj_control::{ControlHandle, ControlRegistry};
use opendj_script::{
    level_control, query_control, run_control, Call, Error, Host, Kind, Script, Timing,
};

use crate::mapping::{Input, Mapping, Options, Output, When, DOUBLE_PRESS, LONG_PRESS};
use crate::modifiers::{holds, Modifiers};

/// How often a script light is asked again.
const LIGHT_EVERY: Duration = Duration::from_millis(40);

/// What a light line ended in.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Shown {
    On,
    Off,
    Blink(u32),
    /// Blinks in a colour: the byte `color` would send.
    BlinkByte(u32, u8),
    /// 2.1: blinks in time with a deck: every this many beats, on the
    /// first half; in a colour if given.
    BeatBlink(f64, u8, Option<u8>),
    Byte(u8),
}

struct ScriptLight {
    output: Output,
    script: Option<Script>,
    /// Shows a level (an LED ring, a meter) rather than on or off.
    level: bool,
    /// The note and value sent last.
    last: Option<(u8, u8)>,
    /// A value light's message sent last.
    last_value: Option<Vec<u8>>,
}

impl ScriptLight {
    fn key(&self) -> (u8, u8) {
        (self.output.status, self.output.control)
    }
}

pub(crate) struct ScriptRows {
    vars: HashMap<String, f64>,
    parsed: HashMap<String, Option<Script>>,
    held: HashMap<(u8, u8), Instant>,
    last_press: HashMap<(u8, u8), Instant>,
    /// Long presses waiting to happen: when, the message, the row.
    pending: Vec<(Instant, (u8, u8), Input)>,
    lights: Vec<ScriptLight>,
    lights_due: Instant,
    start: Instant,
    pub(crate) errors: Vec<String>,
    /// How many decks along the device's decks are moved (see
    /// [`crate::routing`]): a row's `deck 1` plays the deck it follows.
    pub(crate) shift: usize,
    /// Version 2 mappings' typed modifiers.
    mods: Modifiers,
    /// See [`Mapping::most_terms`].
    most_terms: bool,
    /// 2.1 `wait`: the rest of a line, and when it runs.
    later: Vec<(Instant, Script)>,
}

/// Runs a line for a controller: control verbs on the registry, variables
/// and lights here.
struct RowHost<'a> {
    registry: &'a ControlRegistry,
    vars: &'a mut HashMap<String, f64>,
    input: Option<f64>,
    /// `input` is an encoder's clicks.
    steps: bool,
    shown: Option<Shown>,
    colors: &'a [(String, u8)],
    /// See [`ScriptRows::shift`].
    shift: usize,
    /// Lines left by `wait`, with when they run.
    later: &'a mut Vec<(Instant, Script)>,
}

/// `call` with its deck moved `shift` decks along, wrapping after deck 4.
fn shifted<'c>(call: &Call<'c>, shift: usize) -> Call<'c> {
    let decks = crate::routing::DECKS;
    Call {
        verb: call.verb,
        deck: call
            .deck
            .map(|d| ((d as usize - 1 + shift) % decks + 1) as u8),
        args: call.args,
        input: call.input,
        steps: call.steps,
    }
}

impl RowHost<'_> {
    /// The byte `color 'name'` sends on this light, if it knows the colour.
    fn color(&self, name: &str) -> Option<u8> {
        let want = name.to_ascii_lowercase();
        self.colors
            .iter()
            .find(|(c, _)| c.to_ascii_lowercase() == want)
            .map(|(_, b)| *b)
    }
}

impl Host for RowHost<'_> {
    fn master_deck(&self) -> u8 {
        let master = (1..=4u8)
            .find(|d| {
                self.registry
                    .get(&format!("[Channel{d}]"), "sync_leader")
                    .is_some_and(|c| c.get() > 0.0)
            })
            .unwrap_or(1);
        // Verbs move along by `shift` after this: the master stays put.
        let decks = crate::routing::DECKS;
        ((master as usize - 1 + decks - self.shift % decks) % decks + 1) as u8
    }

    fn run(&mut self, call: &Call) -> Result<(), Error> {
        let name = || {
            call.args
                .first()
                .map(|a| a.text().to_string())
                .unwrap_or_default()
        };
        match call.verb.kind {
            Kind::SetVar => {
                let v = call.args.get(1).map(|a| a.number()).unwrap_or(0.0);
                self.vars.insert(name(), v);
            }
            Kind::ToggleVar => {
                let v = self.vars.entry(name()).or_insert(0.0);
                *v = if *v == 0.0 { 1.0 } else { 0.0 };
            }
            Kind::Light => {
                let arg = call.args.first().map(|a| a.number()).unwrap_or(0.0);
                self.shown = Some(match call.verb.name {
                    "on" => Shown::On,
                    "off" => Shown::Off,
                    "blink" if arg < 0.0 => {
                        let colour = call.args.get(1).map(|a| a.text()).unwrap_or("");
                        let deck = call.deck.unwrap_or_else(|| self.master_deck());
                        Shown::BeatBlink(-arg, deck, self.color(colour))
                    }
                    "blink" => {
                        let ms = arg.max(50.0) as u32;
                        let colour = call.args.get(1).map(|a| a.text()).unwrap_or("");
                        match self.color(colour) {
                            Some(b) => Shown::BlinkByte(ms, b),
                            None => Shown::Blink(ms),
                        }
                    }
                    "led" => Shown::Byte(arg.clamp(0.0, 127.0) as u8),
                    _ => match self.color(&name()) {
                        Some(b) => Shown::Byte(b),
                        None => Shown::On,
                    },
                });
            }
            _ => run_control(self.registry, &shifted(call, self.shift))?,
        }
        Ok(())
    }

    fn query(&mut self, call: &Call) -> Result<bool, Error> {
        if call.verb.kind == Kind::Var {
            let name = call.args.first().map(|a| a.text()).unwrap_or("");
            let now = self.vars.get(name).copied().unwrap_or(0.0);
            return Ok(match call.args.get(1).map(|a| a.number()) {
                Some(v) if !v.is_nan() => now == v,
                _ => now > 0.0,
            });
        }
        query_control(self.registry, &shifted(call, self.shift))
    }

    fn level(&mut self, call: &Call) -> Result<f64, Error> {
        if call.verb.kind == Kind::Var {
            let name = call.args.first().map(|a| a.text()).unwrap_or("");
            return Ok(self.vars.get(name).copied().unwrap_or(0.0));
        }
        level_control(self.registry, &shifted(call, self.shift))
    }

    fn input(&self) -> Option<f64> {
        self.input
    }

    fn steps(&self) -> bool {
        self.steps
    }

    fn defer(&mut self, time: Timing, rest: Script) -> Result<(), Error> {
        let bpm = crate::modifiers::leading_bpm(self.registry);
        self.later.push((Instant::now() + time.duration(bpm), rest));
        Ok(())
    }
}

/// Whether a light blinking every `beats` of `deck` is on now: from the
/// deck's play position while it plays, else at its tempo by the clock.
fn beat_lit(registry: &ControlRegistry, deck: u8, beats: f64, millis: u64) -> bool {
    let g = format!("[Channel{deck}]");
    let get = |k: &str| registry.get(&g, k).map(|c| c.get());
    let playing = get("play").is_some_and(|v| v > 0.0);
    let beat = match get("beat_position") {
        Some(b) if playing => b,
        _ => {
            let bpm = get("bpm").filter(|b| *b > 20.0).unwrap_or(120.0);
            millis as f64 / 60_000.0 * bpm
        }
    };
    (beat / beats.max(0.01)).rem_euclid(1.0) < 0.5
}

impl ScriptRows {
    /// Takes the mapping's script lights out of `outputs`; the rest stay
    /// for the usual control-driven lights.
    pub(crate) fn new(mapping: &Mapping, outputs: &mut Vec<Output>) -> Self {
        let mut lights = Vec::new();
        outputs.retain(|o| match &o.script {
            // A bound light on a condition: lit here, as the condition says.
            None if o.condition.is_some() || o.value.is_some() => {
                lights.push(ScriptLight {
                    output: o.clone(),
                    level: false,
                    script: None,
                    last: None,
                    last_value: None,
                });
                false
            }
            Some(line) => {
                // `{name}` lines are read as they're shown (see `poll`).
                let script = (!line.contains('{'))
                    .then(|| opendj_script::parse(line).ok())
                    .flatten();
                lights.push(ScriptLight {
                    output: o.clone(),
                    level: script.as_ref().is_some_and(|s| s.is_level()),
                    script,
                    last: None,
                    last_value: None,
                });
                false
            }
            None => true,
        });
        let now = Instant::now();
        Self {
            vars: mapping.variables.iter().cloned().collect(),
            parsed: HashMap::new(),
            held: HashMap::new(),
            last_press: HashMap::new(),
            pending: Vec::new(),
            later: Vec::new(),
            lights,
            lights_due: now,
            start: now,
            errors: Vec::new(),
            shift: 0,
            mods: Modifiers::new(mapping.modifiers.clone()),
            most_terms: mapping.most_terms,
        }
    }

    /// One message for the mapping's typed modifiers. True when a modifier
    /// takes it, so its rows don't act.
    pub(crate) fn modifier_message(
        &mut self,
        registry: &ControlRegistry,
        status: u8,
        number: u8,
        value: u8,
        now: Instant,
    ) -> bool {
        let bpm = crate::modifiers::leading_bpm(registry);
        self.mods
            .message(&mut self.vars, status, number, value, now, bpm)
    }

    /// Whether a row may act now: its version 2 condition, or its layer.
    pub(crate) fn input_holds(&self, registry: &ControlRegistry, input: &Input) -> bool {
        match &input.condition {
            Some(c) => holds(c, &self.vars, &self.mods.defs, registry),
            None => input.layer.is_empty() || self.layer_holds(&input.layer),
        }
    }

    /// Whether a version 2 condition holds now.
    pub(crate) fn holds(&self, registry: &ControlRegistry, c: &opendj_mapping::Condition) -> bool {
        holds(c, &self.vars, &self.mods.defs, registry)
    }

    /// Whether a row's layer holds now.
    pub(crate) fn layer_holds(&self, layer: &[(String, Option<f64>)]) -> bool {
        layer.iter().all(|(name, want)| {
            let now = self.vars.get(name).copied().unwrap_or(0.0);
            match want {
                Some(v) => now == *v,
                None => now > 0.0,
            }
        })
    }

    /// The bindings of one message that act now. A binding on a layer that
    /// holds wins over the same message's bindings on fewer of its
    /// conditions, as a shifted button does only its shifted action:
    /// `shift` over no layer, `shift & m1=2` over `shift`.
    ///
    /// Version 2 mappings: of each kind of press, only the holding row with
    /// the most terms acts, the last listed on a tie; rows with no
    /// condition all act.
    pub(crate) fn shown_through<'i>(
        &self,
        registry: &ControlRegistry,
        inputs: &'i [Input],
    ) -> Vec<&'i Input> {
        let holding: Vec<&Input> = inputs
            .iter()
            .filter(|i| self.input_holds(registry, i))
            .collect();
        if self.most_terms {
            return holding
                .iter()
                .enumerate()
                .filter(|(n, i)| {
                    !holding.iter().enumerate().any(|(m, o)| {
                        o.when == i.when
                            // Rows with no condition all act, as a Mixxx
                            // mapping's bindings on one message do.
                            && (o.terms > i.terms || (o.terms == i.terms && i.terms > 0 && m > *n))
                            // The two halves of a 14-bit control both act.
                            && o.options.has(Options::FOURTEEN_BIT_LSB)
                                == i.options.has(Options::FOURTEEN_BIT_LSB)
                    })
                })
                .map(|(_, i)| *i)
                .collect();
        }
        holding
            .iter()
            .filter(|i| {
                !holding.iter().any(|o| {
                    o.when == i.when
                        && o.layer.len() > i.layer.len()
                        && i.layer.iter().all(|c| o.layer.contains(c))
                })
            })
            .copied()
            .collect()
    }

    fn run(&mut self, registry: &ControlRegistry, line: &str, input: Option<f64>, steps: bool) {
        let substituted = self.mods.substitute(line, &self.vars);
        let line = substituted.as_str();
        let script = self
            .parsed
            .entry(line.to_string())
            .or_insert_with(|| opendj_script::parse(line).ok())
            .clone();
        let Some(script) = script else {
            self.error(format!("can't read the row '{line}'"));
            return;
        };
        let mut host = RowHost {
            registry,
            vars: &mut self.vars,
            input,
            steps,
            shown: None,
            colors: &[],
            shift: self.shift,
            later: &mut self.later,
        };
        if let Err(e) = script.run(&mut host) {
            self.error(format!("'{line}': {e}"));
        }
    }

    fn error(&mut self, message: String) {
        if self.errors.len() < 50 && !self.errors.contains(&message) {
            self.errors.push(message);
        }
    }

    /// One message for a row with an openDJscript line. `value` is 0 to 1
    /// (a 14-bit pair already joined).
    pub(crate) fn handle(
        &mut self,
        registry: &ControlRegistry,
        input: &Input,
        status: u8,
        number: u8,
        value: f64,
        now: Instant,
    ) {
        let Some(mut line) = input.action.clone() else {
            return;
        };
        // 2.1 `velocity`: `{velocity}` is how hard the pad was hit, 0 to 1.
        if input.velocity && line.contains("{velocity}") {
            line = line.replace("{velocity}", &format!("{:.3}", value.clamp(0.0, 1.0)));
        }
        let key = (status & 0x0F | 0x90, number);
        let opcode = status & 0xF0;
        let note = opcode == 0x80 || opcode == 0x90;
        let continuous = !note && !input.options.has(Options::BUTTON) && input.when == When::Press;
        if continuous {
            let steps = input.options.has(Options::SELECT_KNOB);
            self.run(registry, &line, Some(value), steps);
            return;
        }
        let pressed = opcode != 0x80 && value > 0.0;
        if pressed {
            let first = !self.held.contains_key(&key);
            if first {
                self.held.insert(key, now);
            }
            match input.when {
                When::Press => self.run(registry, &line, Some(value), false),
                When::Double => {
                    if self
                        .last_press
                        .get(&key)
                        .is_some_and(|t| now.duration_since(*t) <= DOUBLE_PRESS)
                    {
                        self.run(registry, &line, Some(value), false);
                    }
                }
                When::Long => self.pending.push((now + LONG_PRESS, key, input.clone())),
                When::Release | When::Tap => {}
            }
        } else {
            let since = self.held.get(&key).map(|t| now.duration_since(*t));
            match input.when {
                When::Release => self.run(registry, &line, Some(0.0), false),
                When::Tap if since.is_some_and(|d| d < LONG_PRESS) => {
                    self.run(registry, &line, Some(0.0), false)
                }
                When::Long => self
                    .pending
                    .retain(|(_, k, i)| !(*k == key && i.action == input.action)),
                _ => {}
            }
        }
    }

    /// After every row of a message has seen it: remembers presses for
    /// double and tap presses.
    pub(crate) fn finish(&mut self, status: u8, number: u8, value: u8, now: Instant) {
        let opcode = status & 0xF0;
        let key = (status & 0x0F | 0x90, number);
        if (opcode == 0x80 || value == 0) && self.held.remove(&key).is_some() {
            self.last_press.insert(key, now);
        }
    }

    /// Runs long presses that are due and asks the lights; the messages to
    /// send go in `sent`.
    pub(crate) fn poll(
        &mut self,
        registry: &ControlRegistry,
        resolve: &dyn Fn(&str, &str) -> ControlHandle,
        now: Instant,
        sent: &mut Vec<Vec<u8>>,
    ) {
        let due: Vec<(Instant, (u8, u8), Input)> = {
            let (due, wait) = self.pending.drain(..).partition(|(t, _, _)| *t <= now);
            self.pending = wait;
            due
        };
        for (_, key, input) in due {
            if self.held.contains_key(&key) {
                if let Some(line) = &input.action {
                    self.run(registry, line, Some(1.0), false);
                }
            }
        }
        // 2.1 `wait`: the rest of lines whose wait is over.
        if self.later.iter().any(|(t, _)| *t <= now) {
            let (due, wait): (Vec<_>, Vec<_>) = self.later.drain(..).partition(|(t, _)| *t <= now);
            self.later = wait;
            for (_, script) in due {
                let mut host = RowHost {
                    registry,
                    vars: &mut self.vars,
                    input: None,
                    steps: false,
                    shown: None,
                    colors: &[],
                    shift: self.shift,
                    later: &mut self.later,
                };
                if let Err(e) = script.run(&mut host) {
                    self.error(format!("after wait: {e}"));
                }
            }
        }
        self.mods.poll(&mut self.vars, now);
        if now < self.lights_due || self.lights.is_empty() {
            return;
        }
        self.lights_due = now + LIGHT_EVERY;
        let millis = now.duration_since(self.start).as_millis() as u64;
        // Lights on conditions: of those on one LED whose conditions hold,
        // the one with most terms shows (the last listed on a tie); an LED
        // none of them holds for is off.
        let mut shows: HashMap<(u8, u8), usize> = HashMap::new();
        let mut first: HashMap<(u8, u8), usize> = HashMap::new();
        for (i, light) in self.lights.iter().enumerate() {
            let Some(c) = &light.output.condition else {
                continue;
            };
            first.entry(light.key()).or_insert(i);
            if !holds(c, &self.vars, &self.mods.defs, registry) {
                continue;
            }
            let wins = shows
                .get(&light.key())
                .is_none_or(|j| self.lights[*j].output.terms <= light.output.terms);
            if wins {
                shows.insert(light.key(), i);
            }
        }
        for (i, light) in self.lights.iter_mut().enumerate() {
            let o = &light.output;
            if o.condition.is_some() && shows.get(&light.key()) != Some(&i) {
                // Another light on this LED shows, or none does: then the
                // first of them turns it off.
                if shows.contains_key(&(o.status, o.control)) || first.get(&light.key()) != Some(&i)
                {
                    continue;
                }
                if let Some(v) = &o.value {
                    let msg = v.message(o, 0.0, [0; 3]);
                    if light.last_value.as_ref() != Some(&msg) {
                        light.last_value = Some(msg.clone());
                        sent.push(msg);
                    }
                    continue;
                }
                let off = (o.control, o.off);
                if light.last != Some(off) {
                    light.last = Some(off);
                    sent.push(vec![o.status, off.0, off.1]);
                }
                continue;
            }
            if let Some(v) = &o.value {
                // A value light: the control's value as brightness.
                let c = resolve(&o.group, &o.key);
                let page = crate::macros::color_of(registry, &c.key().group, &c.key().item);
                let msg = v.message(o, c.get_parameter(), page);
                if light.last_value.as_ref() != Some(&msg) {
                    light.last_value = Some(msg.clone());
                    sent.push(msg);
                }
                continue;
            }
            let substituted;
            let script = match (&light.script, &o.script) {
                (Some(s), _) => s,
                // A line reading a modifier with `{name}`: read again each time.
                (None, Some(line)) => {
                    match opendj_script::parse(&self.mods.substitute(line, &self.vars)) {
                        Ok(s) => {
                            substituted = s;
                            &substituted
                        }
                        Err(_) => continue,
                    }
                }
                (None, None) if o.condition.is_some() => {
                    // A bound light: on while the control is in range.
                    let v = match crate::macros::split(&o.key) {
                        Some(_) => Some(resolve(&o.group, &o.key).get()),
                        None => registry.get(&o.group, &o.key).map(|c| c.get()),
                    };
                    let lit = v.is_some_and(|v| v >= o.min && v <= o.max);
                    let out = (o.control, if lit { o.on } else { o.off });
                    if light.last != Some(out) {
                        light.last = Some(out);
                        sent.push(vec![o.status, out.0, out.1]);
                    }
                    continue;
                }
                (None, None) => continue,
            };
            let mut host = RowHost {
                registry,
                vars: &mut self.vars,
                input: None,
                steps: false,
                shown: None,
                colors: &light.output.colors,
                shift: self.shift,
                later: &mut Vec::new(),
            };
            let o = &light.output;
            let (number, byte) = if light.level {
                match script.level(&mut host) {
                    Ok(v) => (o.control, (v.clamp(0.0, 1.0) * 127.0).round() as u8),
                    Err(_) => continue,
                }
            } else {
                if script.run(&mut host).is_err() {
                    continue;
                }
                match host.shown.unwrap_or(Shown::Off) {
                    Shown::On => (o.control, o.on),
                    Shown::Off => (o.control, o.off),
                    Shown::Byte(b) if o.color_notes => (o.control.saturating_add(b).min(127), 0x7F),
                    Shown::Byte(b) => (o.control, b),
                    Shown::Blink(ms) => {
                        if (millis / ms as u64).is_multiple_of(2) {
                            (o.control, o.on)
                        } else {
                            (o.control, o.off)
                        }
                    }
                    Shown::BeatBlink(beats, deck, colour) => {
                        let lit = beat_lit(registry, deck, beats, millis);
                        match (lit, colour, o.color_notes) {
                            (false, _, _) => (o.control, o.off),
                            (true, None, _) => (o.control, o.on),
                            (true, Some(b), true) => (o.control.saturating_add(b).min(127), 0x7F),
                            (true, Some(b), false) => (o.control, b),
                        }
                    }
                    Shown::BlinkByte(ms, b) => {
                        let lit = (millis / ms as u64).is_multiple_of(2);
                        match (lit, o.color_notes) {
                            (true, true) => (o.control.saturating_add(b).min(127), 0x7F),
                            (true, false) => (o.control, b),
                            (false, _) => (o.control, o.off),
                        }
                    }
                }
            };
            if light.last != Some((number, byte)) {
                light.last = Some((number, byte));
                sent.push(vec![o.status, number, byte]);
            }
        }
    }

    /// Sends every light again on the next poll.
    pub(crate) fn resend(&mut self) {
        for l in &mut self.lights {
            l.last = None;
            l.last_value = None;
        }
    }

    pub(crate) fn next_deadline(&self) -> Option<Instant> {
        let long = self
            .pending
            .iter()
            .map(|(t, _, _)| *t)
            .chain(self.later.iter().map(|(t, _)| *t))
            .chain(self.mods.next_deadline())
            .min();
        let light = (!self.lights.is_empty()).then_some(self.lights_due);
        match (long, light) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use opendj_control::Behavior;

    fn registry() -> std::sync::Arc<ControlRegistry> {
        let reg = ControlRegistry::new();
        for d in 1..=2 {
            let g = format!("[Channel{d}]");
            reg.toggle(&g, "play");
            reg.toggle(&g, "sync_enabled");
            reg.create(&g, "volume", 1.0, 0.0, 1.0, Behavior::Linear);
            reg.indicator(&g, "vu_meter", 1.0);
        }
        reg
    }

    fn row(line: &str, when: When, layer: &[(&str, Option<f64>)]) -> Input {
        Input {
            action: Some(line.into()),
            when,
            layer: layer.iter().map(|(n, v)| (n.to_string(), *v)).collect(),
            ..Default::default()
        }
    }

    fn empty() -> Mapping {
        Mapping {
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
            variables: vec![("shift".into(), 0.0)],
            modifiers: Vec::new(),
            most_terms: false,
            on_connect: Vec::new(),
            clock: false,
            on_disconnect: Vec::new(),
            screens: Vec::new(),
            displays: Vec::new(),
        }
    }

    #[test]
    fn faders_hand_their_value_and_buttons_press() {
        let reg = registry();
        let mut rows = ScriptRows::new(&empty(), &mut Vec::new());
        let t = Instant::now();
        rows.handle(
            &reg,
            &row("deck 2 level", When::Press, &[]),
            0xB0,
            0x13,
            0.5,
            t,
        );
        assert_eq!(reg.get("[Channel2]", "volume").unwrap().get(), 0.5);
        rows.handle(
            &reg,
            &row("deck 1 play_pause", When::Press, &[]),
            0x90,
            0x0B,
            1.0,
            t,
        );
        rows.finish(0x90, 0x0B, 127, t);
        rows.handle(
            &reg,
            &row("deck 1 play_pause", When::Press, &[]),
            0x80,
            0x0B,
            0.0,
            t,
        );
        rows.finish(0x80, 0x0B, 0, t);
        assert_eq!(reg.get("[Channel1]", "play").unwrap().get(), 1.0);
    }

    #[test]
    fn layers_long_and_tap_presses() {
        let reg = registry();
        let mut rows = ScriptRows::new(&empty(), &mut Vec::new());
        let t = Instant::now();
        let shift_on = row("set_var 'shift' 1", When::Press, &[]);
        rows.handle(&reg, &shift_on, 0x90, 0x3F, 1.0, t);
        assert!(rows.layer_holds(&[("shift".into(), None)]));
        let long = row("deck 1 sync", When::Long, &[]);
        let tap = row("deck 1 play", When::Tap, &[]);
        // A short press: only the tap row.
        for r in [&long, &tap] {
            rows.handle(&reg, r, 0x90, 0x58, 1.0, t);
        }
        rows.finish(0x90, 0x58, 127, t);
        let soon = t + Duration::from_millis(100);
        for r in [&long, &tap] {
            rows.handle(&reg, r, 0x80, 0x58, 0.0, soon);
        }
        rows.finish(0x80, 0x58, 0, soon);
        rows.poll(
            &reg,
            &|g, k| reg.free(g, k),
            t + Duration::from_secs(1),
            &mut Vec::new(),
        );
        assert_eq!(reg.get("[Channel1]", "play").unwrap().get(), 1.0);
        assert_eq!(reg.get("[Channel1]", "sync_enabled").unwrap().get(), 0.0);
        // Held: the long row once it's due.
        let t2 = t + Duration::from_secs(2);
        for r in [&long, &tap] {
            rows.handle(&reg, r, 0x90, 0x58, 1.0, t2);
        }
        rows.finish(0x90, 0x58, 127, t2);
        rows.poll(
            &reg,
            &|g, k| reg.free(g, k),
            t2 + Duration::from_millis(600),
            &mut Vec::new(),
        );
        assert_eq!(reg.get("[Channel1]", "sync_enabled").unwrap().get(), 1.0);
    }

    #[test]
    fn a_held_layer_wins_over_no_layer() {
        let reg = registry();
        let mut rows = ScriptRows::new(&empty(), &mut Vec::new());
        let plain = row("deck 1 play_pause", When::Press, &[]);
        let shifted = row("deck 1 goto_start", When::Press, &[("shift", None)]);
        let long = row("deck 1 sync", When::Long, &[]);
        let both = [plain.clone(), shifted.clone(), long.clone()];
        let lines = |rows: &ScriptRows| -> Vec<String> {
            rows.shown_through(&reg, &both)
                .iter()
                .filter_map(|i| i.action.clone())
                .collect()
        };
        assert_eq!(lines(&rows), ["deck 1 play_pause", "deck 1 sync"]);
        rows.vars.insert("shift".into(), 1.0);
        assert_eq!(lines(&rows), ["deck 1 goto_start", "deck 1 sync"]);
    }

    fn v2_row(line: &str, cond: &str) -> Input {
        let c = (!cond.is_empty()).then(|| opendj_mapping::Condition::parse(cond).unwrap());
        Input {
            action: Some(line.into()),
            terms: c.as_ref().map_or(0, |c| c.terms(&Default::default())),
            condition: c,
            ..Default::default()
        }
    }

    fn v2_mapping() -> Mapping {
        let mods = serde_json::json!({
            "shift": { "type": "hold", "midi": "90 3F" },
            "mode": { "type": "cycle", "states": ["hotcues", "loops"], "next_midi": "90 40" }
        });
        Mapping {
            modifiers: mods
                .as_object()
                .unwrap()
                .iter()
                .filter_map(|(n, v)| crate::modifiers::Def::from_json(n, v))
                .collect(),
            most_terms: true,
            ..empty()
        }
    }

    #[test]
    fn version_2_rows_with_most_terms_act() {
        let reg = registry();
        let mut rows = ScriptRows::new(&v2_mapping(), &mut Vec::new());
        let all = [
            v2_row("deck 1 play_pause", ""),
            v2_row("deck 1 hotcue 1", "mode == hotcues"),
            v2_row("deck 1 loop 4", "mode == loops"),
            v2_row("deck 1 goto_start", "shift"),
            v2_row("deck 1 loop_off", "shift & mode == loops"),
            v2_row("deck 1 stop", "deck1.playing & shift"),
        ];
        let lines = |rows: &ScriptRows| -> Vec<String> {
            rows.shown_through(&reg, &all)
                .iter()
                .filter_map(|i| i.action.clone())
                .collect()
        };
        assert_eq!(lines(&rows), ["deck 1 hotcue 1"]);
        let t = Instant::now();
        // The pad mode button steps the cycle, and its press is taken.
        assert!(rows.modifier_message(&reg, 0x90, 0x40, 127, t));
        assert_eq!(lines(&rows), ["deck 1 loop 4"]);
        rows.modifier_message(&reg, 0x90, 0x3F, 127, t);
        assert_eq!(lines(&rows), ["deck 1 loop_off"]);
        // A tie: the last listed acts.
        reg.get("[Channel1]", "play").unwrap().set(1.0);
        assert_eq!(lines(&rows), ["deck 1 stop"]);
        rows.modifier_message(&reg, 0x80, 0x3F, 0, t);
        assert_eq!(lines(&rows), ["deck 1 loop 4"]);
    }

    #[test]
    fn version_2_lights_on_conditions_share_an_led() {
        let reg = registry();
        let light = |line: &str, cond: &str| {
            let c = opendj_mapping::Condition::parse(cond).ok();
            Output {
                status: 0x90,
                control: 0x0B,
                on: 0x7F,
                script: (!line.is_empty()).then(|| line.to_string()),
                group: "[Channel1]".into(),
                key: "sync_enabled".into(),
                min: 0.5,
                max: 1.0,
                terms: c.as_ref().map_or(0, |c| c.terms(&Default::default())),
                condition: c,
                ..Default::default()
            }
        };
        let mut outputs = vec![light("", "!shift"), light("on", "shift")];
        let mut rows = ScriptRows::new(&v2_mapping(), &mut outputs);
        assert!(outputs.is_empty());
        let mut sent = Vec::new();
        let t = Instant::now();
        rows.poll(&reg, &|g, k| reg.free(g, k), t, &mut sent);
        // Unshifted: the bound light shows sync, which is off.
        assert_eq!(sent, [vec![0x90, 0x0B, 0x00]]);
        rows.modifier_message(&reg, 0x90, 0x3F, 127, t);
        sent.clear();
        rows.poll(
            &reg,
            &|g, k| reg.free(g, k),
            t + Duration::from_secs(1),
            &mut sent,
        );
        assert_eq!(sent, [vec![0x90, 0x0B, 0x7F]]);
    }

    #[test]
    fn modifier_values_fill_script_lines() {
        let reg = registry();
        let mut m = v2_mapping();
        m.modifiers.push(
            crate::modifiers::Def::from_json(
                "deck",
                &serde_json::json!({ "type": "cycle", "states": [1, 2], "next_midi": "90 41" }),
            )
            .unwrap(),
        );
        let mut rows = ScriptRows::new(&m, &mut Vec::new());
        let t = Instant::now();
        rows.modifier_message(&reg, 0x90, 0x41, 127, t);
        rows.handle(&reg, &v2_row("deck {deck} play", ""), 0x90, 0x0B, 1.0, t);
        assert_eq!(reg.get("[Channel2]", "play").unwrap().get(), 1.0);
        assert_eq!(reg.get("[Channel1]", "play").unwrap().get(), 0.0);
    }

    #[test]
    fn encoder_clicks_move_a_level_a_step() {
        let reg = registry();
        let mut rows = ScriptRows::new(&empty(), &mut Vec::new());
        let t = Instant::now();
        let mut enc = row("deck 1 level", When::Press, &[]);
        enc.options = Options::new(Options::SELECT_KNOB);
        reg.get("[Channel1]", "volume").unwrap().set(0.5);
        rows.handle(&reg, &enc, 0xB0, 0x00, 2.0, t);
        rows.handle(&reg, &enc, 0xB0, 0x00, -1.0, t);
        let v = reg.get("[Channel1]", "volume").unwrap().get();
        assert!((v - 0.5 - opendj_script::STEP).abs() < 1e-9, "{v}");
    }

    #[test]
    fn lights_ask_their_line() {
        let reg = registry();
        let mut outputs = vec![Output {
            status: 0xB0,
            control: 0x30,
            on: 0x7F,
            script: Some("deck 1 vu_meter > 75% ? off : color 'orange'".into()),
            colors: vec![("orange".into(), 51)],
            ..Default::default()
        }];
        let mut rows = ScriptRows::new(&empty(), &mut outputs);
        assert!(outputs.is_empty());
        let mut sent = Vec::new();
        let t = Instant::now();
        rows.poll(&reg, &|g, k| reg.free(g, k), t, &mut sent);
        assert_eq!(sent, vec![vec![0xB0, 0x30, 51]]);
        reg.get("[Channel1]", "vu_meter").unwrap().set(0.9);
        rows.poll(
            &reg,
            &|g, k| reg.free(g, k),
            t + Duration::from_millis(50),
            &mut sent,
        );
        assert_eq!(sent.last(), Some(&vec![0xB0, 0x30, 0]));
    }

    #[test]
    fn wait_runs_the_rest_of_a_row_later() {
        let reg = registry();
        let mut rows = ScriptRows::new(&empty(), &mut Vec::new());
        let input = row("deck 1 play & wait 50 ms & deck 1 pause", When::Press, &[]);
        let t = Instant::now();
        rows.handle(&reg, &input, 0x90, 1, 1.0, t);
        let play = || reg.get("[Channel1]", "play").unwrap().get();
        assert_eq!(play(), 1.0);
        let due = rows.next_deadline().unwrap();
        assert!(due > t && due <= Instant::now() + Duration::from_millis(50));
        rows.poll(&reg, &|g, k| reg.free(g, k), t, &mut Vec::new());
        assert_eq!(play(), 1.0, "not yet");
        rows.poll(&reg, &|g, k| reg.free(g, k), due, &mut Vec::new());
        assert_eq!(play(), 0.0);
        assert!(rows.next_deadline().is_none());
    }

    #[test]
    fn lights_blink_on_the_beat_of_their_deck() {
        let reg = registry();
        for k in ["beat_position", "bpm"] {
            reg.create(
                "[Channel2]",
                k,
                0.0,
                f64::MIN,
                f64::MAX,
                Behavior::Indicator,
            );
        }
        let mut outputs = vec![Output {
            status: 0x90,
            control: 0x0B,
            on: 0x7F,
            script: Some("deck 2 blink 1 beat".into()),
            ..Default::default()
        }];
        let mut rows = ScriptRows::new(&empty(), &mut outputs);
        let set = |k: &str, v: f64| reg.get("[Channel2]", k).unwrap().set(v);
        set("play", 1.0);
        let mut t = Instant::now();
        let mut shown = |beat: f64| {
            set("beat_position", beat);
            let mut sent = Vec::new();
            rows.resend();
            t += Duration::from_millis(50);
            rows.poll(&reg, &|g, k| reg.free(g, k), t, &mut sent);
            sent.last().map(|m| m[2])
        };
        assert_eq!(shown(16.1), Some(0x7F));
        assert_eq!(shown(16.6), Some(0));
        assert_eq!(shown(17.2), Some(0x7F));
        // Paused: in time with its tempo by the clock, still blinking.
        set("play", 0.0);
        set("bpm", 120.0);
        let seen: std::collections::HashSet<_> = (0..12).map(|_| shown(0.0)).collect();
        assert_eq!(seen.len(), 2, "{seen:?}");
    }
}
