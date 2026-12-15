//! Runs the assignable controllers' mappings (Launch Control XL 3,
//! Launchpad X) against the real engine controls, feeding them MIDI as the
//! hardware would.

use std::sync::Arc;
use std::time::{Duration, Instant};

use opendj_control::ControlRegistry;
use opendj_controllers::{default_mappings_dir, Controller, Mapping};

fn load(file: &str) -> (Arc<ControlRegistry>, Controller) {
    let reg = ControlRegistry::new();
    // Creates every engine control; the engine itself isn't run.
    let _engine = opendj_engine::engine::Engine::new(&reg, 44_100.0);
    let path = default_mappings_dir().unwrap().join(file);
    let mapping = Mapping::load(&path).unwrap();
    let c = Controller::new("test", mapping, reg.clone()).unwrap();
    assert_eq!(
        c.errors(),
        Vec::<String>::new(),
        "{file}: errors during init"
    );
    (reg, c)
}

fn get(reg: &ControlRegistry, group: &str, key: &str) -> f64 {
    reg.get(group, key)
        .unwrap_or_else(|| panic!("{group},{key} missing"))
        .get()
}

/// Lets lights and screens catch up.
fn settle(c: &mut Controller) -> Vec<Vec<u8>> {
    std::thread::sleep(Duration::from_millis(50));
    c.poll(Instant::now());
    c.take_output()
}

const NOVATION: [u8; 5] = [0xF0, 0x00, 0x20, 0x29, 0x02];

#[test]
fn launch_control_xl_3_turns_the_instruments_macro_pages() {
    let (reg, mut c) = load("Novation Launch Control XL 3.opendj-mapping");
    let hello = c.take_output();
    assert_eq!(hello[0], [0x9F, 0x0C, 0x7F], "DAW mode first");
    assert!(hello.contains(&vec![0xB6, 0x45, 0x7F]), "relative encoders");
    let g = "[Instrument1]";
    // Encoder 1 (relative, 64 + clicks) turns macro 1: parameter 1.
    for _ in 0..10 {
        c.receive(&[0xBF, 0x4D, 0x41]);
    }
    let p1 = get(&reg, g, "parameter1");
    assert!(p1 > 0.1 && p1 < 0.2, "parameter1 {p1}");
    // Its light shows the value in page 1's colour; the screen names it.
    let out = settle(&mut c);
    let led = out
        .iter()
        .find(|m| m.starts_with(&NOVATION) && m[6] == 0x01 && m[8] == 0x0D)
        .expect("encoder 1's light");
    assert!(
        led[11] > led[9] && led[11] > 0,
        "lilac: blue over red {led:02X?}"
    );
    assert!(
        out.iter()
            .any(|m| m.starts_with(&NOVATION) && m[6] == 0x06 && m[7] == 0x36),
        "the screen shows the knob turned"
    );
    // SHIFT: a tenth as far.
    c.receive(&[0xB6, 0x3F, 0x7F]);
    c.receive(&[0xBF, 0x4D, 0x41]);
    c.receive(&[0xB6, 0x3F, 0x00]);
    let fine = get(&reg, g, "parameter1") - p1;
    assert!(fine > 0.0 && fine < 0.005, "fine {fine}");
    // Row 2 is the next page: parameter 9.
    c.receive(&[0xBF, 0x55, 0x45]);
    assert!(get(&reg, g, "parameter9") > 0.0);
    // PAGE DOWN: the encoders move a page on.
    c.receive(&[0xB0, 0x6B, 0x7F]);
    c.receive(&[0xB0, 0x6B, 0x00]);
    assert_eq!(get(&reg, g, "knob_page"), 1.0);
    let p9 = get(&reg, g, "parameter9");
    c.receive(&[0xBF, 0x4D, 0x41]);
    assert!(
        get(&reg, g, "parameter9") > p9,
        "encoder 1 is parameter 9 now"
    );
    c.receive(&[0xB0, 0x6A, 0x7F]);
    assert_eq!(get(&reg, g, "knob_page"), 0.0);
    // Fader 1 is deck 1's volume; it picks up from the top.
    for v in (0x20..=0x7F).rev() {
        c.receive(&[0xBF, 0x05, v]);
    }
    let vol = get(&reg, "[Channel1]", "volume");
    assert!(vol < 0.3, "volume {vol}");
    // The lower row's first button plays deck 1 only with a track; the
    // top row's first is its cue.
    c.receive(&[0xB0, 0x25, 0x7F]);
    c.receive(&[0xB0, 0x25, 0x00]);
    assert_eq!(get(&reg, "[Channel1]", "pfl"), 1.0);
    assert_eq!(c.errors(), Vec::<String>::new());
}

#[test]
fn launchpad_x_plays_two_decks_in_programmer_mode() {
    let (reg, mut c) = load("Novation Launchpad X.opendj-mapping");
    let hello = c.take_output();
    assert_eq!(
        hello[0],
        [0xF0, 0x00, 0x20, 0x29, 0x02, 0x0C, 0x0E, 0x01, 0xF7],
        "Programmer mode first"
    );
    let press = |c: &mut Controller, msg: [u8; 2]| {
        c.receive(&[msg[0], msg[1], 0x7F]);
        c.receive(&[msg[0], msg[1], 0x00]);
    };
    // Row 1, pad 2: the left deck's headphones; scene 2 puts deck 3 there.
    press(&mut c, [0x90, 0x0C]);
    assert_eq!(get(&reg, "[Channel1]", "pfl"), 1.0);
    press(&mut c, [0xB0, 0x4F]);
    press(&mut c, [0x90, 0x0C]);
    assert_eq!(get(&reg, "[Channel3]", "pfl"), 1.0);
    // Scene 2 lit, scene 1 off.
    let out = settle(&mut c);
    assert!(out.contains(&vec![0xB0, 0x4F, 45]), "{out:02X?}");
    // NOTE: loops; row 7 rolls while held, on the left deck (3 now).
    press(&mut c, [0xB0, 0x60]);
    let roll = "beatlooproll_0.125_activate";
    c.receive(&[0x90, 0x47, 0x7F]);
    assert_eq!(get(&reg, "[Channel3]", roll), 1.0);
    c.receive(&[0x90, 0x47, 0x00]);
    assert_eq!(get(&reg, "[Channel3]", roll), 0.0);
    assert_eq!(c.errors(), Vec::<String>::new());
}
