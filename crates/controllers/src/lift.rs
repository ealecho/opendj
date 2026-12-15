//! Lifting script handlers out of a Mixxx mapping, for `opendj mapping
//! convert`: a message whose JavaScript handler only sets one app control
//! the way a plain binding would becomes that binding, so a version 2 file
//! says what the control does instead of naming a function.
//!
//! Nothing is guessed from the script's text. The mapping runs as it would
//! with a controller plugged in, each scripted message is sent with a few
//! values, and what changed is watched: app controls, the script's own
//! objects, its timers. A handler that set one control and touched nothing
//! else is a candidate; then the original and the lifted mapping are run
//! side by side over every scripted message, and a candidate that leaves
//! any control or MIDI output different from the original's stays a script.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use opendj_control::{ConfigKey, ControlRegistry};

use crate::mapping::{Mapping, Options};
use crate::Controller;

/// A scripted message that became a plain binding.
#[derive(Clone, Debug, PartialEq)]
pub struct Lift {
    pub status: u8,
    pub number: u8,
    /// The script function the mapping called (`PioneerDDJFLX4.playPressed`).
    pub function: String,
    pub group: String,
    pub key: String,
    /// Mixxx option names for the binding (`button`), none for a plain one.
    pub options: Vec<&'static str>,
}

#[derive(Debug, Default)]
pub struct Report {
    /// Messages handled by a single script binding.
    pub scripted: usize,
    pub lifted: Vec<Lift>,
}

/// The values a message is tried with: press and release for notes, a
/// sweep (with the relative-encoder steps either side of 64) for CCs.
fn probes(status: u8) -> &'static [u8] {
    match status & 0xF0 {
        0x90 => &[0x7F, 0x00, 0x7F, 0x00],
        0x80 => &[0x00],
        0xB0 => &[0x00, 0x20, 0x40, 0x41, 0x3F, 0x60, 0x7F, 0x00],
        // Pitch bend's number byte is the low bits of its value.
        0xA0 | 0xD0 | 0xE0 => &[0x00, 0x40, 0x7F, 0x00],
        _ => &[],
    }
}

/// Bindings to try, in order, for a handler that set one control.
fn candidates(status: u8) -> &'static [&'static [&'static str]] {
    match status & 0xF0 {
        0x80 | 0x90 => &[&["button"], &[], &["switch"]],
        _ => &[&[], &["invert"], &["rot64"], &["diff"], &["button"]],
    }
}

/// Every control of a registry, resolved once, in one order: registries
/// made by [`copy_registry`] from one template list theirs alike.
struct Controls(Vec<(ConfigKey, opendj_control::ControlHandle)>);

impl Controls {
    fn of(reg: &ControlRegistry) -> Self {
        Controls(
            reg.keys()
                .into_iter()
                .filter_map(|k| {
                    let h = reg.get(&k.group, &k.item)?;
                    Some((k, h))
                })
                .collect(),
        )
    }

    fn values(&self) -> Vec<u64> {
        self.0.iter().map(|(_, h)| h.get().to_bits()).collect()
    }

    /// The controls whose value differs between two snapshots.
    fn changed(&self, before: &[u64], after: &[u64]) -> Vec<ConfigKey> {
        before
            .iter()
            .zip(after)
            .zip(&self.0)
            .filter(|((a, b), _)| a != b)
            .map(|(_, (k, _))| k.clone())
            .collect()
    }
}

/// The messages that run exactly one script binding.
fn scripted(m: &Mapping) -> Vec<(u8, u8)> {
    let mut out: Vec<_> = m
        .inputs
        .iter()
        .filter(|((s, _), inputs)| {
            !probes(*s).is_empty()
                && inputs.len() == 1
                && inputs[0].options.has(Options::SCRIPT)
                && inputs[0].action.is_none()
                && inputs[0].layer.is_empty()
                && inputs[0].condition.is_none()
        })
        .map(|(k, _)| *k)
        .collect();
    out.sort();
    out
}

/// What sending each scripted message showed.
#[derive(Default)]
struct Seen {
    /// Messages whose handler only ever set one control, read no other,
    /// and left the script's objects and timers alone.
    plain: BTreeMap<(u8, u8), ConfigKey>,
    /// Messages whose handler changed the script's objects (a SHIFT or
    /// mode button), which other handlers may read.
    state: Vec<(u8, u8)>,
}

fn observe(
    m: &Mapping,
    messages: &[(u8, u8)],
    registry: &dyn Fn() -> Arc<ControlRegistry>,
) -> Seen {
    let reg = registry();
    let Ok(mut c) = Controller::new("lift", m.clone(), reg.clone()) else {
        return Seen::default();
    };
    c.take_output();
    c.start_reads();
    let controls = Controls::of(&reg);
    let mut out = Seen::default();
    for &(s, n) in messages {
        let mut key: Option<ConfigKey> = None;
        let mut plain = true;
        for &v in probes(s) {
            let before = controls.values();
            let state = c.script_state();
            let deadline = c.next_deadline();
            c.take_reads();
            // A note the script routes onto another acts as that one: its
            // row is never what answers it, so it isn't lifted.
            if c.routed_note(s, n) != n {
                plain = false;
            }
            c.receive(&[s, n, v]);
            c.take_output();
            let reads = c.take_reads();
            if c.script_state() != state {
                if !out.state.contains(&(s, n)) {
                    out.state.push((s, n));
                }
                plain = false;
            }
            if c.next_deadline() != deadline {
                plain = false;
            }
            let wrote = controls.changed(&before, &controls.values());
            // It may read what it writes (a toggle), nothing else: a
            // handler that looks at the deck acts differently later.
            if reads
                .iter()
                .any(|r| !wrote.contains(r) && key.as_ref() != Some(r))
            {
                plain = false;
            }
            // Every value is still sent, so a press is let go again.
            for k in wrote {
                match &key {
                    None => key = Some(k),
                    Some(x) if *x == k => {}
                    Some(_) => plain = false,
                }
            }
        }
        if std::env::var_os("OPENDJ_LIFT_DEBUG").is_some() {
            eprintln!("observe {s:02X} {n:02X}: plain {plain} key {key:?}");
        }
        if let (true, Some(k)) = (plain, key) {
            out.plain.insert((s, n), k);
        }
    }
    out
}

/// `m` with the chosen messages bound straight to their control.
fn apply(m: &Mapping, chosen: &BTreeMap<(u8, u8), (ConfigKey, usize)>) -> Mapping {
    let mut m = m.clone();
    for (&(s, n), (k, i)) in chosen {
        if let Some(input) = m.inputs.get_mut(&(s, n)).and_then(|v| v.first_mut()) {
            input.group = k.group.clone();
            input.key = k.item.clone();
            input.options = Options::from_names(candidates(s)[*i].iter().copied());
        }
    }
    m
}

/// Runs `a` and `b` side by side over `messages` and returns the chosen
/// messages after which they differed. After a difference `b`'s controls
/// are set back to `a`'s, so one failure doesn't spoil the rest.
/// Then, for each message in `state`, holds it down and tries the chosen
/// messages again, and again after letting go, so handlers that read a
/// SHIFT or mode the script keeps are tried in each.
fn compare(
    a: &Mapping,
    b: &Mapping,
    messages: &[(u8, u8)],
    chosen: &BTreeMap<(u8, u8), (ConfigKey, usize)>,
    state: &[(u8, u8)],
    lights: bool,
    registry: &dyn Fn() -> Arc<ControlRegistry>,
) -> Option<BTreeSet<(u8, u8)>> {
    // Polls all happen at this moment, before any timer is due: timers
    // would fire at wall-clock times that differ between the two runs.
    let start = std::time::Instant::now();
    let (ra, rb) = (registry(), registry());
    let mut ca = Controller::new("lift", a.clone(), ra.clone()).ok()?;
    let mut cb = Controller::new("lift", b.clone(), rb.clone()).ok()?;
    ca.take_output();
    cb.take_output();
    let (xa, xb) = (Controls::of(&ra), Controls::of(&rb));
    if xa.0.len() != xb.0.len() || xa.0.iter().zip(&xb.0).any(|(a, b)| a.0 != b.0) {
        return None;
    }
    let mut failed = BTreeSet::new();
    if lights {
        ca.poll(start);
        cb.poll(start);
        if ca.take_output() != cb.take_output() {
            failed.insert((0, 0));
        }
    }
    let mut send = |msg: [u8; 3], blame: bool| {
        ca.receive(&msg);
        cb.receive(&msg);
        if lights {
            // Script connections and bound LEDs answer on the next poll.
            ca.poll(start);
            cb.poll(start);
        }
        let (oa, ob) = (ca.take_output(), cb.take_output());
        let (va, vb) = (xa.values(), xb.values());
        if oa != ob || va != vb {
            if blame && chosen.contains_key(&(msg[0], msg[1])) {
                failed.insert((msg[0], msg[1]));
            }
            if lights && std::env::var_os("OPENDJ_LIFT_DEBUG").is_some() {
                eprintln!("{msg:02X?}: out {oa:02X?} vs {ob:02X?}");
                for ((x, y), (k, _)) in va.iter().zip(&vb).zip(&xb.0) {
                    if x != y {
                        eprintln!("  {k:?}: {} vs {}", f64::from_bits(*x), f64::from_bits(*y));
                    }
                }
            }
            for ((x, y), (_, h)) in va.iter().zip(&vb).zip(&xb.0) {
                if x != y {
                    h.force(f64::from_bits(*x));
                }
            }
        }
    };
    for &(s, n) in messages {
        for &v in probes(s) {
            send([s, n, v], true);
        }
    }
    let try_chosen = |send: &mut dyn FnMut([u8; 3], bool)| {
        for &(s, n) in chosen.keys() {
            for &v in probes(s) {
                send([s, n, v], true);
            }
        }
    };
    for &(s, n) in state {
        if chosen.is_empty() {
            break;
        }
        send([s, n, 0x7F], false);
        try_chosen(&mut send);
        send([s, n, 0], false);
        try_chosen(&mut send);
    }
    Some(failed)
}

/// Lifts what can be lifted from `m`. `registry` makes a fresh registry
/// holding the app's controls (the engine's, in openDJ), for each run.
pub fn lift(m: &Mapping, registry: &dyn Fn() -> Arc<ControlRegistry>) -> Report {
    let messages = scripted(m);
    let mut report = Report {
        scripted: messages.len(),
        ..Default::default()
    };
    if messages.is_empty() || m.is_hid() {
        return report;
    }
    let seen = observe(m, &messages, registry);
    let mut chosen: BTreeMap<(u8, u8), (ConfigKey, usize)> = seen
        .plain
        .into_iter()
        .map(|(msg, k)| (msg, (k, 0)))
        .collect();
    // Each round tries the next binding for what failed; a message out of
    // bindings stays a script. Stops once a round passes.
    for _ in 0..8 {
        if chosen.is_empty() {
            break;
        }
        let lifted = apply(m, &chosen);
        let Some(failed) = compare(m, &lifted, &messages, &chosen, &seen.state, false, registry)
        else {
            chosen.clear();
            break;
        };
        if std::env::var_os("OPENDJ_LIFT_DEBUG").is_some() {
            eprintln!("round: {} chosen, failed {failed:02X?}", chosen.len());
        }
        if failed.is_empty() {
            break;
        }
        for msg in failed {
            let (s, _) = msg;
            let next = chosen.get(&msg).map(|(_, i)| i + 1).unwrap_or(usize::MAX);
            if next < candidates(s).len() {
                chosen.get_mut(&msg).unwrap().1 = next;
            } else {
                chosen.remove(&msg);
            }
        }
    }
    // The last round's choices must pass as a whole.
    if !chosen.is_empty() {
        let lifted = apply(m, &chosen);
        match compare(m, &lifted, &messages, &chosen, &seen.state, false, registry) {
            Some(f) if f.is_empty() => {}
            _ => chosen.clear(),
        }
    }
    for ((s, n), (k, i)) in chosen {
        let function = m.inputs[&(s, n)][0].key.clone();
        report.lifted.push(Lift {
            status: s,
            number: n,
            function,
            group: k.group,
            key: k.item,
            options: candidates(s)[i].to_vec(),
        });
    }
    report
}

/// Puts `lifts` into a version 2 mapping read from the same Mixxx file:
/// each lifted row binds its control instead of calling the function.
pub fn apply_to_v2(m: &mut opendj_mapping::Mapping, lifts: &[Lift]) -> usize {
    let scripted: Vec<(u8, u8, String)> = m
        .rows
        .iter()
        .filter_map(|r| {
            let midi = opendj_mapping::Midi::parse(r.midi.as_deref()?)?;
            Some((midi.status, midi.number, r.js.clone()?))
        })
        .collect();
    let lift_of = |status: u8, number: u8, js: &str| {
        lifts
            .iter()
            .find(|l| l.status == status && l.number == number && l.function == js)
    };
    // A note's press and release share a control name in version 2, so a
    // row named for one acts on both: lift them together or not at all.
    let partner_agrees = |status: u8, number: u8, js: &str, l: &Lift| {
        if !matches!(status & 0xF0, 0x80 | 0x90) {
            return true;
        }
        let other = status ^ 0x10;
        if !scripted
            .iter()
            .any(|(s, n, f)| *s == other && *n == number && f == js)
        {
            return true;
        }
        lift_of(other, number, js)
            .is_some_and(|o| o.group == l.group && o.key == l.key && o.options == l.options)
    };
    let mut n = 0;
    for row in &mut m.rows {
        let Some(js) = &row.js else { continue };
        let Some(midi) = row.midi.as_deref().and_then(opendj_mapping::Midi::parse) else {
            continue;
        };
        if midi.lsb.is_some() {
            continue;
        }
        if let Some(l) = lift_of(midi.status, midi.number, js)
            .filter(|l| partner_agrees(midi.status, midi.number, js, l))
        {
            row.bind = Some(format!("{},{}", l.group, l.key));
            row.js = None;
            row.group = None;
            row.options = l.options.iter().map(|o| o.to_string()).collect();
            n += 1;
        }
    }
    n
}

/// The messages of `a` (every mapped note and CC, scripted or not) after
/// which `b` leaves a control or the MIDI output (LEDs included, polled
/// after each message) different, run side by side as in [`lift`]: an
/// end-to-end check of a converted file. `(0, 0)` stands for the LEDs sent
/// at start.
pub fn differences(
    a: &Mapping,
    b: &Mapping,
    registry: &dyn Fn() -> Arc<ControlRegistry>,
) -> Option<Vec<(u8, u8)>> {
    // Both files' messages: a row of `b` can answer one `a` never mapped.
    let mut messages: Vec<_> = a
        .inputs
        .keys()
        .chain(b.inputs.keys())
        .copied()
        .filter(|(s, _)| !probes(*s).is_empty())
        .collect();
    messages.sort();
    messages.dedup();
    let all: BTreeMap<_, _> = messages
        .iter()
        .map(|&m| (m, (ConfigKey::new("", ""), 0)))
        .collect();
    compare(a, b, &messages, &all, &[], true, registry).map(|f| f.into_iter().collect())
}

/// A fresh registry with the same controls (ranges, behaviours, values)
/// and aliases as `template`: cheaper than building the app's controls
/// again for every run.
pub fn copy_registry(template: &ControlRegistry) -> Arc<ControlRegistry> {
    let reg = ControlRegistry::new();
    for k in template.keys() {
        if let Some(h) = template.get(&k.group, &k.item) {
            let (min, max) = h.range();
            reg.create(&k.group, &k.item, h.default_value(), min, max, h.behavior())
                .force(h.get());
        }
    }
    for alias in template.alias_keys() {
        if let Some(h) = template.get(&alias.group, &alias.item) {
            reg.insert_alias(alias, h.key().clone());
        }
    }
    reg
}

/// The bundled device file made from the Mixxx mapping at `path`: one in a
/// `devices` folder beside it whose `mapping` is the file's name.
pub fn device_beside(path: &std::path::Path) -> Option<opendj_mapping::Device> {
    let name = path.file_name()?.to_str()?;
    fn stem(s: &str) -> &str {
        s.strip_suffix(".midi.xml")
            .or_else(|| s.strip_suffix(".opendj-mapping"))
            .unwrap_or(s)
    }
    let dir = path.parent()?.join("devices");
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let p = e.path();
        if p.extension().and_then(|x| x.to_str()) != Some("opendj-device") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&p) else {
            continue;
        };
        if !text.contains(stem(name)) {
            continue;
        }
        if let Ok(d) = opendj_mapping::Device::from_json(&text) {
            // Named as a Mixxx file, or as the version 2 file it became.
            if d.extra.get("mapping").and_then(|v| v.as_str()).map(stem) == Some(stem(name)) {
                return Some(d);
            }
        }
    }
    None
}

/// A Mixxx `.midi.xml` mapping as version 2: plain script handlers lifted
/// (unless `keep_scripts`), rows named from the device file beside it.
pub fn convert_mixxx(
    path: &std::path::Path,
    keep_scripts: bool,
    registry: &dyn Fn() -> Arc<ControlRegistry>,
) -> Result<(opendj_mapping::Mapping, Report, usize), String> {
    let xml = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut v2 = opendj_mapping::mixxx::read(&xml)?;
    let report = if keep_scripts {
        Report::default()
    } else {
        lift(&Mapping::load(path)?, registry)
    };
    apply_to_v2(&mut v2, &report.lifted);
    let named = match device_beside(path) {
        Some(d) => opendj_mapping::upgrade::name_controls(&mut v2, &d),
        None => 0,
    };
    Ok((v2, report, named))
}
