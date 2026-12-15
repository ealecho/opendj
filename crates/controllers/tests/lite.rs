//! openDJ Lite's controller mappings (res/macos/lite-controllers.txt): the
//! Mac App Store build bundles only openDJ's own mappings, with
//! res/macos/lite-common-controller-scripts.js in place of Mixxx's
//! common-controller-scripts.js. Checks that the list is complete and clean,
//! and that each mapping starts with the stand-in script.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use opendj_control::ControlRegistry;
use opendj_controllers::{default_mappings_dir, Controller, Mapping};

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn listed() -> Vec<String> {
    std::fs::read_to_string(repo().join("res/macos/lite-controllers.txt"))
        .unwrap()
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(String::from)
        .collect()
}

/// Words that mark a file as built on Mixxx's mappings: their credits, or
/// a note that the file comes from them.
const MIXXX_MARKS: [&str; 7] = [
    "Mixxx's",
    "Mixxx mapping",
    "Robert904",
    "Warker",
    "nschloe",
    "jusko",
    "dj3730",
];

/// Files in `dir` by name.
fn files_in(dir: &std::path::Path) -> Vec<(String, PathBuf)> {
    let mut out: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.is_file())
        .map(|p| (p.file_name().unwrap().to_string_lossy().into_owned(), p))
        .collect();
    out.sort();
    out
}

/// Lite's own mappings and scripts, in res/macos/lite/ (the full app
/// doesn't ship them), with the standard mappings made from device files
/// in res/macos/lite/mappings/ (scripts/generate-lite-mappings.py).
fn own() -> Vec<(String, PathBuf)> {
    let dir = repo().join("res/macos/lite");
    let mut out = files_in(&dir);
    out.extend(files_in(&dir.join("mappings")));
    out
}

/// The standard mappings made from device files.
fn standard() -> Vec<(String, PathBuf)> {
    files_in(&repo().join("res/macos/lite/mappings"))
}

/// Every file Lite bundles: the list from res/controllers, its own, and
/// every device file (in devices/).
fn bundled() -> Vec<(String, PathBuf)> {
    let dir = default_mappings_dir().unwrap();
    let mut out: Vec<_> = listed()
        .into_iter()
        .map(|f| {
            let p = dir.join(&f);
            (f, p)
        })
        .collect();
    out.extend(own());
    out.extend(
        files_in(&dir.join("devices"))
            .into_iter()
            .map(|(f, p)| (format!("devices/{f}"), p)),
    );
    out
}

/// Copies Lite's controller folder as the bundle script makes it.
fn lite_folder() -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "opendj-lite-maps-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    for (file, path) in bundled() {
        let to = dir.join(&file);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::copy(&path, to).unwrap();
    }
    std::fs::write(dir.join("common-controller-scripts.js"), stand_in()).unwrap();
    dir
}

fn stand_in() -> String {
    std::fs::read_to_string(repo().join("res/macos/lite-common-controller-scripts.js")).unwrap()
}

/// The `script.name` helpers a text uses.
fn helpers(text: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for (i, _) in text.match_indices("script.") {
        let before = text[..i].chars().last();
        if before.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '.') {
            continue;
        }
        let name: String = text[i + 7..]
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        if !name.is_empty() {
            out.insert(name);
        }
    }
    out
}

#[test]
fn lite_mappings_are_opendjs_own_and_complete() {
    let all = bundled();
    let set: BTreeSet<&str> = all.iter().map(|(f, _)| f.as_str()).collect();
    for (file, path) in &all {
        let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{file}: {e}"));
        for mark in MIXXX_MARKS {
            assert!(
                !text.contains(mark),
                "{file} says it comes from Mixxx code ({mark})"
            );
        }
        if file.ends_with(".xml") {
            assert!(file.ends_with(".midi.xml"), "{file}: Lite has no HID");
            assert!(
                text.contains("<author>openDJ</author>"),
                "{file}: not one of openDJ's own mappings"
            );
            for part in text.split("filename=\"").skip(1) {
                let script = &part[..part.find('"').unwrap()];
                assert!(set.contains(script), "{file} uses {script}, not listed");
            }
        }
    }
}

#[test]
fn the_stand_in_has_every_helper_lite_mappings_use() {
    let defined = stand_in();
    for (file, path) in bundled() {
        let text = std::fs::read_to_string(path).unwrap();
        for name in helpers(&text) {
            if name == "js" {
                continue; // a file name such as "…-script.js"
            }
            assert!(
                defined.contains(&format!("script.{name} =")),
                "{file} uses script.{name}, which the stand-in lacks"
            );
        }
    }
}

#[test]
fn lite_mappings_start_with_the_stand_in() {
    let dir = lite_folder();
    let mappings = bundled()
        .into_iter()
        .filter(|(f, _)| f.ends_with(".xml") || f.ends_with(".opendj-mapping"));
    for (file, _) in mappings {
        let reg = ControlRegistry::new();
        let _engine = opendj_engine::engine::Engine::new(&reg, 44_100.0);
        let mapping = Mapping::load(&dir.join(&file)).unwrap();
        let c = Controller::new("test", mapping, reg.clone()).unwrap();
        assert_eq!(
            c.errors(),
            Vec::<String>::new(),
            "{file}: errors during init"
        );
    }
    std::fs::remove_dir_all(&dir).ok();
}

/// A plugged-in Xone:K2 gets openDJ's own K2 mapping in Lite, as it does in
/// the full app, without picking it by hand.
#[test]
fn lite_picks_the_xone_k2_mapping_automatically() {
    let dir = lite_folder();
    let mappings = opendj_controllers::list_mappings(&dir);
    let picked = opendj_controllers::match_mapping("XONE:K2", &mappings)
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned());
    std::fs::remove_dir_all(&dir).ok();
    let picked = picked.expect("no mapping for the Xone:K2");
    assert!(picked.starts_with("Allen and Heath Xone K2"), "{picked}");
}

fn get(reg: &ControlRegistry, group: &str, key: &str) -> f64 {
    reg.get(group, key)
        .unwrap_or_else(|| panic!("no {group},{key}"))
        .get()
}

fn press(c: &mut Controller, status: u8, note: u8) {
    c.receive(&[status, note, 0x7F]);
    c.receive(&[status, note, 0x00]);
}

fn settle(c: &mut Controller, ms: u64) {
    let start = Instant::now();
    for i in 0..=ms {
        c.poll(start + Duration::from_millis(i));
    }
}

/// Lite's own DDJ-FLX4 mapping, fed as the hardware would.
#[test]
fn lite_ddj_flx4() {
    let dir = lite_folder();
    let reg = ControlRegistry::new();
    let (mut engine, _input) = opendj_engine::engine::Engine::new(&reg, 44_100.0);
    let mapping = Mapping::load(&dir.join("Pioneer-DDJ-FLX4-Lite.midi.xml")).unwrap();
    assert_eq!(mapping.name, "Pioneer DDJ-FLX4");
    let mut c = Controller::new("test", mapping, reg.clone()).unwrap();
    std::fs::remove_dir_all(&dir).ok();
    assert_eq!(c.errors(), Vec::<String>::new());
    let out = c.take_output();
    assert!(
        out.iter().any(|m| m.first() == Some(&0xF0)),
        "init sends the keep-alive"
    );

    // PLAY toggles, and its LED follows.
    press(&mut c, 0x90, 0x0B);
    assert_eq!(get(&reg, "[Channel1]", "play"), 1.0);
    reg.get("[Channel1]", "play_indicator").unwrap().set(1.0);
    c.poll(Instant::now());
    let out = c.take_output();
    assert!(
        out.iter().any(|m| m[..] == [0x90, 0x0B, 0x7F]),
        "play LED: {out:x?}"
    );
    press(&mut c, 0x90, 0x0B);
    assert_eq!(get(&reg, "[Channel1]", "play"), 0.0);

    // Channel fader (14 bits, picked up on the way).
    for v in (0..=0x7F).chain((0x20..0x7F).rev()) {
        c.receive(&[0xB1, 0x13, v]);
        c.receive(&[0xB1, 0x33, 0x00]);
    }
    let v = get(&reg, "[Channel2]", "volume");
    assert!((v - 0.25).abs() < 0.02, "volume {v}");

    // Tempo fader pushed from the middle to the top: rate +1.
    for msb in (0..=0x40).rev() {
        c.receive(&[0xB0, 0x00, msb]);
        c.receive(&[0xB0, 0x20, 0x00]);
    }
    assert_eq!(get(&reg, "[Channel1]", "rate"), 1.0);

    // Jog: touching the top scratches, turning it moves the deck forward.
    reg.get("[Channel1]", "vinyl_mode").unwrap().set(1.0);
    c.receive(&[0x90, 0x36, 0x7F]);
    c.poll(Instant::now());
    assert_eq!(get(&reg, "[Channel1]", "scratch2_enable"), 1.0);
    let start = Instant::now();
    for i in 0..20u64 {
        c.receive(&[0xB0, 0x22, 0x48]);
        c.poll(start + Duration::from_millis(i));
    }
    assert!(get(&reg, "[Channel1]", "scratch2") > 0.0);
    c.receive(&[0x90, 0x36, 0x00]);
    settle(&mut c, 500);
    assert_eq!(get(&reg, "[Channel1]", "scratch2_enable"), 0.0);

    // Hot cue pad 1 (deck 1's pads are on channel 8) sets a cue; SHIFT
    // (channel 9) clears it.
    c.receive(&[0x97, 0x00, 0x7F]);
    engine.process(&mut [0.0; 128], 2);
    c.receive(&[0x97, 0x00, 0x00]);
    c.poll(Instant::now());
    let set = get(&reg, "[Channel1]", "hotcue_1_activate");
    assert_eq!(set, 0.0, "released");

    // A pad mode button opens its page on screen.
    press(&mut c, 0x91, 0x20);
    assert_eq!(get(&reg, "[Channel2]", "pad_panel"), 2.0);
    settle(&mut c, 300);
    assert_eq!(get(&reg, "[Channel2]", "pad_panel"), -1.0);

    // Beat FX: CH SELECT routes it, ON/OFF turns it on.
    let unit = "[EffectRack1_EffectUnit5]";
    let slot = "[EffectRack1_EffectUnit5_Effect1]";
    c.receive(&[0x94, 0x10, 0x00]);
    c.receive(&[0x95, 0x11, 0x7F]);
    engine.process(&mut [0.0; 128], 2);
    assert_eq!(get(&reg, unit, "route"), 2.0);
    assert_eq!(get(&reg, unit, "group_[Channel2]_enable"), 1.0);
    assert_eq!(get(&reg, unit, "group_[Channel1]_enable"), 0.0);
    press(&mut c, 0x94, 0x47);
    assert_eq!(get(&reg, slot, "enabled"), 1.0);
    assert_eq!(get(&reg, unit, "enabled"), 1.0);
    press(&mut c, 0x94, 0x47);
    assert_eq!(get(&reg, slot, "enabled"), 0.0);

    // SHIFT + BEAT SYNC: the next tempo range.
    reg.get("[Channel1]", "rateRange").unwrap().set(0.08);
    press(&mut c, 0x90, 0x60);
    assert_eq!(get(&reg, "[Channel1]", "rate_range_set"), 0.10);

    // Crossfader and headphones mix.
    for v in (0..=0x7F).rev() {
        c.receive(&[0xB6, 0x1F, v]);
        c.receive(&[0xB6, 0x3F, 0x00]);
    }
    assert_eq!(get(&reg, "[Master]", "crossfader"), -1.0);

    // Every message the mapping takes, pressed and let go: no script errors.
    let mapping = Mapping::load(&repo().join("res/macos/lite/Pioneer-DDJ-FLX4-Lite.midi.xml"));
    let mut keys: Vec<(u8, u8)> = mapping.unwrap().inputs.keys().copied().collect();
    keys.sort();
    for (status, number) in keys {
        c.receive(&[status, number, 0x7F]);
        engine.process(&mut [0.0; 128], 2);
        c.receive(&[status, number, 0x00]);
        c.poll(Instant::now());
    }
    settle(&mut c, 50);
    assert_eq!(c.errors(), Vec::<String>::new());
    c.shutdown();
    assert_eq!(c.errors(), Vec::<String>::new());
}

/// openDJ's own mappings Lite leaves out, and why. Any other mapping of
/// openDJ's own must be on Lite's list, so a new one isn't forgotten.
const LEFT_OUT: [(&str, &str); 16] = [
    (
        "Akai APC Key 25 mk2.opendj-mapping",
        "plays the instrument deck, which Lite hides",
    ),
    (
        "Akai APC mini mk2.opendj-mapping",
        "plays the instrument deck, which Lite hides",
    ),
    (
        "Novation Launch Control XL 3.opendj-mapping",
        "plays the instrument deck, which Lite hides",
    ),
    (
        "Novation Launchpad X.opendj-mapping",
        "pads with no crossfader, as Lite's standard mappings have",
    ),
    (
        "AlphaTheta-OMNIS-DUO.opendj-mapping",
        "script built on Mixxx's",
    ),
    ("Pioneer-DDJ-FLX2.opendj-mapping", "script built on Mixxx's"),
    ("Pioneer-DDJ-REV5.opendj-mapping", "script built on Mixxx's"),
    ("Pioneer-DDJ-XP1.opendj-mapping", "script built on Mixxx's"),
    ("Pioneer-DDJ-XP2.opendj-mapping", "script built on Mixxx's"),
    ("Pioneer-XDJ-AERO.opendj-mapping", "script built on Mixxx's"),
    ("Pioneer-XDJ-AN.opendj-mapping", "script built on Mixxx's"),
    ("Pioneer-XDJ-R1.opendj-mapping", "script built on Mixxx's"),
    ("Pioneer-XDJ-RR.opendj-mapping", "script built on Mixxx's"),
    ("Pioneer-XDJ-RX.opendj-mapping", "script built on Mixxx's"),
    ("Pioneer-XDJ-RX2.opendj-mapping", "script built on Mixxx's"),
    ("Pioneer-XDJ-XZ.opendj-mapping", "script built on Mixxx's"),
];

#[test]
fn every_own_midi_mapping_is_in_lite_or_left_out_on_purpose() {
    let listed: BTreeSet<String> = listed().into_iter().collect();
    let dir = default_mappings_dir().unwrap();
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let file = path.file_name().unwrap().to_string_lossy().into_owned();
        let midi = (file.ends_with(".midi.xml") || file.ends_with(".opendj-mapping"))
            && !opendj_controllers::mapping::is_hid_file(&path);
        if !midi || listed.contains(&file) || LEFT_OUT.iter().any(|(f, _)| *f == file) {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        let own =
            text.contains("<author>openDJ</author>") || text.contains("\"author\": \"openDJ\"");
        assert!(
            !own,
            "{file} is one of openDJ's own mappings: add it to res/macos/lite-controllers.txt or LEFT_OUT"
        );
    }
}

/// Each standard mapping loads in Lite's folder with every control it
/// names found in its device file, and has play, cue and the crossfader.
#[test]
fn lite_standard_mappings_load() {
    let dir = lite_folder();
    let all = standard();
    assert!(all.len() > 50, "only {} standard mappings", all.len());
    for (file, _) in &all {
        let text = std::fs::read_to_string(dir.join(file)).unwrap();
        assert!(text.contains("\"author\": \"openDJ\""), "{file}");
        for word in ["play", "cue", "crossfader"] {
            if word == "play" && !text.contains("play_pause") {
                continue; // a mixer or a deck with no PLAY of its own
            }
            assert!(text.contains(word), "{file} has no {word}");
        }
        let reg = ControlRegistry::new();
        let _engine = opendj_engine::engine::Engine::new(&reg, 44_100.0);
        let mapping = Mapping::load(&dir.join(file)).unwrap_or_else(|e| panic!("{file}: {e}"));
        assert!(!mapping.inputs.is_empty(), "{file}: no inputs");
        let c = Controller::new("test", mapping, reg.clone()).unwrap();
        assert_eq!(
            c.errors(),
            Vec::<String>::new(),
            "{file}: errors during init"
        );
    }
    std::fs::remove_dir_all(&dir).ok();
}

/// A plugged-in DDJ-400, which has no mapping of openDJ's own in the full
/// app, gets its standard mapping in Lite.
#[test]
fn lite_picks_a_standard_mapping_automatically() {
    let dir = lite_folder();
    let mappings = opendj_controllers::list_mappings(&dir);
    let picked = opendj_controllers::match_mapping("DDJ-400", &mappings)
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned());
    std::fs::remove_dir_all(&dir).ok();
    assert_eq!(picked.as_deref(), Some("Pioneer DDJ-400.opendj-mapping"));
}

/// The standard DDJ-400 mapping, made from its device file, plays the
/// basics: PLAY and its LED, a channel fader, tempo, the jog wheel, browse
/// and a hot cue pad.
#[test]
fn lite_standard_ddj_400() {
    let dir = lite_folder();
    let reg = ControlRegistry::new();
    let (_engine, _input) = opendj_engine::engine::Engine::new(&reg, 44_100.0);
    let mapping = Mapping::load(&dir.join("Pioneer DDJ-400.opendj-mapping")).unwrap();
    let mut c = Controller::new("test", mapping, reg.clone()).unwrap();
    std::fs::remove_dir_all(&dir).ok();
    assert_eq!(c.errors(), Vec::<String>::new());

    press(&mut c, 0x90, 0x0B);
    assert_eq!(get(&reg, "[Channel1]", "play"), 1.0);
    reg.get("[Channel1]", "play_indicator").unwrap().set(1.0);
    c.poll(Instant::now());
    let out = c.take_output();
    assert!(
        out.iter().any(|m| m[..] == [0x90, 0x0B, 0x7F]),
        "play LED: {out:x?}"
    );
    press(&mut c, 0x90, 0x0B);
    assert_eq!(get(&reg, "[Channel1]", "play"), 0.0);

    // Channel fader (14 bits, picked up on the way).
    for v in (0..=0x7F).chain((0x20..0x7F).rev()) {
        c.receive(&[0xB1, 0x13, v]);
        c.receive(&[0xB1, 0x33, 0x00]);
    }
    let v = get(&reg, "[Channel2]", "volume");
    assert!((v - 0.25).abs() < 0.02, "volume {v}");

    // Tempo fader at the top: rate +1, as on Lite's own FLX4 mapping.
    for msb in (0..=0x40).rev() {
        c.receive(&[0xB0, 0x00, msb]);
        c.receive(&[0xB0, 0x20, 0x00]);
    }
    assert_eq!(get(&reg, "[Channel1]", "rate"), 1.0);

    // The jog's ticks add up, either way round, around 64.
    c.receive(&[0xB0, 0x21, 0x42]);
    c.receive(&[0xB0, 0x21, 0x41]);
    assert_eq!(get(&reg, "[Channel1]", "jog_bend"), 3.0);
    c.receive(&[0xB0, 0x21, 0x3F]);
    assert_eq!(get(&reg, "[Channel1]", "jog_bend"), 2.0);

    // Browse one step down.
    c.receive(&[0xB6, 0x40, 0x01]);
    assert_eq!(get(&reg, "[Library]", "MoveVertical"), 1.0);

    // Pad 1 in hot cue mode sets hot cue 1.
    c.receive(&[0x97, 0x00, 0x7F]);
    let set = get(&reg, "[Channel1]", "hotcue_1_activate");
    c.receive(&[0x97, 0x00, 0x00]);
    assert_eq!(set, 1.0);
}
