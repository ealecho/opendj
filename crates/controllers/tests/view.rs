//! The Controller Editor's view of three common controllers: script-driven
//! controls get their meaning from the sandbox probe.

use opendj_control::ControlRegistry;
use opendj_controllers::default_mappings_dir;
use opendj_controllers::view::{build, MappingView};

fn view(file: &str) -> MappingView {
    let reg = ControlRegistry::new();
    let _engine = opendj_engine::engine::Engine::new(&reg, 44_100.0);
    build(&default_mappings_dir().unwrap().join(file), reg).unwrap()
}

fn dump(v: &MappingView) {
    if std::env::var_os("DUMP").is_none() {
        return;
    }
    for r in &v.rows {
        eprintln!(
            "{:14} | {:28} | {:10} | {:22} | {:16} | {}",
            r.function.category, r.function.name, r.function.target, r.control, r.layer, r.midi
        );
    }
    for l in &v.lights {
        eprintln!(
            "LIGHT {:14} | {:28} | {:10} | {:22} | {}",
            l.function.category, l.function.name, l.function.target, l.control, l.midi
        );
    }
    eprintln!("notes: {:?}", v.notes);
}

fn has(v: &MappingView, name: &str, target: &str, control: &str, layer: &str) -> bool {
    v.rows.iter().any(|r| {
        r.function.name == name
            && r.function.target == target
            && r.control == control
            && r.layer == layer
    })
}

#[test]
fn ddj_flx4() {
    let v = view("Pioneer-DDJ-FLX4.opendj-mapping");
    dump(&v);
    assert!(has(&v, "Play / pause", "Deck 1", "PLAY/PAUSE", ""));
    assert!(has(&v, "Hot cue 2", "Deck 1", "PAD 2", "Hot cue"));
    assert!(has(
        &v,
        "Clear hot cue 2",
        "Deck 2",
        "PAD 2",
        "Hot cue + SHIFT"
    ));
    // Script bindings, found by trying them.
    assert!(has(&v, "Tempo", "Deck 1", "TEMPO", ""));
    assert!(has(&v, "Jump 4 beats back", "Deck 1", "PAD 1", "Beat jump"));
    assert!(v
        .rows
        .iter()
        .any(|r| r.function.name == "Channel fader" && r.midi == "CC 13, 33 · ch 1"));
    assert!(v
        .lights
        .iter()
        .any(|l| l.function.name == "Play / pause" || l.control == "PLAY/PAUSE"));
}

#[test]
fn xone_k2() {
    let v = view("Allen and Heath Xone K2.opendj-mapping");
    dump(&v);
    // Only the device's channel (15) is listed.
    assert!(v.rows.iter().all(|r| r.midi.ends_with("ch 15")));
    assert!(v
        .rows
        .iter()
        .any(|r| r.function.category == "Mixer" && r.control.starts_with("FADER")));
    assert!(
        v.rows.iter().any(|r| r.layer.contains("SHIFT")),
        "SHIFT layer found"
    );
}

#[test]
fn midi_fighter_twister() {
    let v = view("DJ TechTools MIDI Fighter Twister.opendj-mapping");
    dump(&v);
    assert!(has(&v, "High EQ", "Deck 1", "ENCODER 2", "Bank 1"));
    assert!(has(&v, "Gain", "Deck 2", "ENCODER 4", "Bank 1"));
    assert_eq!(v.options.len(), 11);
    assert!(v
        .options
        .iter()
        .any(|o| o.label == "Use gain knob as vu meter"));
}

/// The DDJ-SB3 sends its own messages while SHIFT is held, and its script
/// also keeps track of SHIFT: each message shows what it does in the layer
/// the controller sends it in, never "SHIFT + SHIFT".
#[test]
fn ddj_sb3_shift_layers() {
    let v = view("Pioneer-DDJ-SB3.opendj-mapping");
    dump(&v);
    assert!(v.rows.iter().all(|r| !r.layer.contains("SHIFT + SHIFT")));
    assert!(has(&v, "Play / pause", "Deck 1", "PLAY/PAUSE", ""));
    assert!(!has(&v, "Play / pause", "Deck 1", "PLAY/PAUSE", "SHIFT"));
    assert!(has(&v, "Key lock", "Deck 1", "KEY LOCK", ""));
}

/// Every popular controller's mapping reads with a picture and no
/// script errors.
#[test]
fn looked_after_mappings_read_cleanly() {
    for c in opendj_controllers::support::all() {
        let Some(file) = c.file else { continue };
        let v = view(&file);
        let hid = opendj_controllers::mapping::is_hid_file(
            &opendj_controllers::default_mappings_dir()
                .unwrap()
                .join(&file),
        );
        // HID mappings are all script: one without a picture has no rows.
        if hid && v.layout.is_none() {
            continue;
        }
        assert!(!v.rows.is_empty(), "{file}");
        // HID mappings are all script: their picture says what each control
        // does, every row in a known place.
        if hid {
            let l = v.layout.as_ref().expect(&file);
            assert!(v.rows.iter().all(|r| r.part.is_some()), "{file}");
            // A control the script doesn't read works on the device itself.
            for p in l
                .parts
                .iter()
                .filter(|p| !p.does.is_empty() && p.hid.is_empty())
            {
                assert!(
                    p.does.iter().all(|d| d.name.contains("on the device")),
                    "{file}: {}",
                    p.id
                );
            }
            continue;
        }
        let failed: Vec<&String> = v.notes.iter().filter(|n| n.contains("failed")).collect();
        assert!(failed.is_empty(), "{file}: {failed:?}");
    }
}

/// A HID controller's picture lists what each control does, in Traktor's
/// layers, with where the control is in the input report.
#[test]
fn traktor_hid_pictures_say_what_controls_do() {
    let v = view("Traktor Kontrol S2 MK3.opendj-mapping");
    dump(&v);
    assert!(has(&v, "Back to the start", "Deck 1", "CUE", "SHIFT"));
    assert!(has(&v, "Stem 1 on or off", "Deck 2", "PAD 1", "Stems"));
    let play = v
        .rows
        .iter()
        .find(|r| r.control == "PLAY" && r.layer.is_empty())
        .unwrap();
    assert_eq!(play.midi, "Report 01 · byte 2 · 0x08");
    for file in [
        "Traktor Kontrol S2 Mk1.opendj-mapping",
        "Traktor Kontrol S3.opendj-mapping",
        "Traktor Kontrol S4 MK3.opendj-mapping",
        "Traktor MX2.opendj-mapping",
        "Traktor Kontrol D2.opendj-mapping",
        "Traktor Kontrol S8.opendj-mapping",
        "Traktor Kontrol S5.opendj-mapping",
    ] {
        let v = view(file);
        let play = v
            .rows
            .iter()
            .any(|r| r.function.name == "Play / pause" && r.control == "PLAY");
        assert!(play, "{file}");
    }
}

/// A version 2 mapping: conditions and modifiers show in the table, and
/// an "Only when" change over it keeps its condition.
#[test]
fn version_2_conditions_and_modifiers_show() {
    let dir = std::env::temp_dir().join(format!("opendj-view-v2-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("Tiny.opendj-device"),
        r#"{ "format": "opendj-device", "version": 2, "name": "Tiny",
             "controls": {
               "shift": { "kind": "button", "midi": "90 3F" },
               "mode": { "kind": "button", "midi": "90 40" },
               "deck1.play": { "kind": "button", "midi": "90 0B" },
               "deck1.pad1": { "kind": "pad", "midi": "97 00" } } }"#,
    )
    .unwrap();
    let path = dir.join("Tiny.opendj-mapping");
    std::fs::write(
        &path,
        r#"{ "format": "opendj-mapping", "version": 2, "name": "Tiny", "device": "Tiny",
             "modifiers": {
               "shift": { "type": "hold", "control": "shift" },
               "padmode": { "type": "cycle", "states": ["hotcues", "loops"], "next": "mode" } },
             "rows": [
               { "control": "deck1.play", "bind": "[Channel1],play" },
               { "control": "deck1.play", "if": "shift & deck1.playing", "bind": "[Channel1],cue_gotoandstop" },
               { "control": "deck1.pad1", "if": "padmode == loops", "script": "deck 1 loop 4" } ] }"#,
    )
    .unwrap();
    let reg = ControlRegistry::new();
    let _engine = opendj_engine::engine::Engine::new(&reg, 44_100.0);
    let v = build(&path, reg).unwrap();
    dump(&v);
    assert!(v.conditions);
    let layers: Vec<&str> = v.rows.iter().map(|r| r.layer.as_str()).collect();
    assert!(layers.contains(&"SHIFT + DECK1 PLAYING"), "{layers:?}");
    assert!(layers.contains(&"PADMODE LOOPS"), "{layers:?}");
    let cycle = v.modifiers.iter().find(|m| m.name == "padmode").unwrap();
    assert_eq!(
        (cycle.kind.as_str(), cycle.values.as_str()),
        ("Cycle", "hotcues → loops")
    );
    assert!(v
        .rows
        .iter()
        .any(|r| r.function.name == "Cycle modifier: padmode next"));
    let loops = v.rows.iter().find(|r| r.layer == "PADMODE LOOPS").unwrap();
    assert_eq!(loops.sources[0].layer_text(), "padmode == loops");
    std::fs::remove_dir_all(&dir).ok();
}
