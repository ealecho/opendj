//! Lifting script handlers out of Mixxx mappings (`src/lift.rs`), checked
//! end to end: the lifted version 2 file, loaded as openDJ loads it, must
//! act as the Mixxx file does on every message.

use std::path::Path;
use std::sync::Arc;

use opendj_control::ControlRegistry;
use opendj_controllers::default_mappings_dir;
use opendj_controllers::lift;
use opendj_controllers::Mapping;

fn registry() -> Arc<ControlRegistry> {
    static TEMPLATE: std::sync::OnceLock<Arc<ControlRegistry>> = std::sync::OnceLock::new();
    let t = TEMPLATE.get_or_init(|| {
        let reg = ControlRegistry::new();
        // Creates every engine control; the engine itself isn't run.
        let engine = opendj_engine::engine::Engine::new(&reg, 44_100.0);
        std::mem::forget(engine);
        reg
    });
    lift::copy_registry(t)
}

/// The FLX4's Mixxx mapping as it was before it moved to version 2
/// (`tests/fixtures`), copied beside the bundled scripts it calls.
fn original_flx4(test: &str) -> std::path::PathBuf {
    let out = std::env::temp_dir().join(format!("opendj-lift-{test}-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&out);
    let file = "Pioneer-DDJ-FLX4.midi.xml";
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(file);
    std::fs::copy(&fixture, out.join(file)).unwrap();
    let dir = default_mappings_dir().unwrap();
    for e in std::fs::read_dir(&dir).unwrap().flatten() {
        if e.path().extension().is_some_and(|x| x == "js") {
            let _ = std::fs::copy(e.path(), out.join(e.file_name()));
        }
    }
    let devices = out.join("devices");
    let _ = std::fs::create_dir_all(&devices);
    let device = "Pioneer DDJ-FLX4.opendj-device";
    std::fs::copy(dir.join("devices").join(device), devices.join(device)).unwrap();
    out.join(file)
}

/// Converts the Mixxx file at `path` with lifting, writes the version 2
/// file beside it, loads it back and compares it with the original.
fn round_trip(path: &Path) -> (lift::Report, usize, Vec<(u8, u8)>) {
    let original = Mapping::load(path).unwrap();
    let report = lift::lift(&original, &registry);
    let xml = std::fs::read_to_string(path).unwrap();
    let mut v2 = opendj_mapping::mixxx::read(&xml).unwrap();
    let n = lift::apply_to_v2(&mut v2, &report.lifted);
    let target = path.with_file_name("lifted.opendj-mapping");
    std::fs::write(&target, v2.to_json()).unwrap();
    let loaded = Mapping::load(&target).unwrap();
    let diffs = lift::differences(&original, &loaded, &registry).unwrap();
    (report, n, diffs)
}

#[test]
fn ddj_flx4_lifts_and_acts_the_same() {
    let (report, n, diffs) = round_trip(&original_flx4("round-trip"));
    eprintln!(
        "FLX4: {} scripted, {} lifted, {} rows",
        report.scripted,
        report.lifted.len(),
        n
    );
    assert_eq!(diffs, Vec::<(u8, u8)>::new());
    assert_eq!(n, report.lifted.len());
}

/// The bundled version 2 file acts as the Mixxx mapping it replaced, on
/// every message, LEDs included.
#[test]
fn bundled_ddj_flx4_acts_as_its_mixxx_original() {
    let original = Mapping::load(&original_flx4("bundled")).unwrap();
    let dir = default_mappings_dir().unwrap();
    let bundled = Mapping::load(&dir.join("Pioneer-DDJ-FLX4.opendj-mapping")).unwrap();
    let diffs = lift::differences(&original, &bundled, &registry).unwrap();
    assert_eq!(diffs, Vec::<(u8, u8)>::new());
    // Settings and pickers named the old file: it still loads, as the new one.
    let old = Mapping::load(&dir.join("Pioneer-DDJ-FLX4.midi.xml")).unwrap();
    assert!(old.path.ends_with("Pioneer-DDJ-FLX4.opendj-mapping"));
}

/// A note the script routes onto another (`midi.routeNote`, as pad pages
/// do) acts as that other note: its own row is never what answers it, so
/// it is not lifted to what the other note's row does.
#[test]
fn routed_notes_are_not_lifted() {
    let out = std::env::temp_dir().join(format!("opendj-lift-routed-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&out);
    let dir = default_mappings_dir().unwrap();
    for f in ["common-controller-scripts.js", "midi-components-0.0.js"] {
        let _ = std::fs::copy(dir.join(f), out.join(f));
    }
    std::fs::write(
        out.join("Routed-script.js"),
        "var Routed = {};\n\
         Routed.init = function() { midi.routeNote(0, 0x10, 0x11); };\n\
         Routed.shutdown = function() {};\n\
         Routed.page = function(_c, _n, value, _s, group) { engine.setValue(group, \"cue_default\", value ? 1 : 0); };\n\
         Routed.other = function(_c, _n, value, _s, group) { engine.setValue(group, \"play\", value ? 1 : 0); };\n",
    )
    .unwrap();
    let row = |note: u8, key: &str| {
        format!(
            "<control><group>[Channel1]</group><key>{key}</key><status>0x90</status>\
             <midino>0x{note:02X}</midino><options><Script-Binding/></options></control>"
        )
    };
    let xml = format!(
        "<?xml version=\"1.0\"?><MixxxControllerPreset schemaVersion=\"1\">\
         <info><name>Routed</name></info><controller id=\"Routed\">\
         <scriptfiles><file functionprefix=\"Routed\" filename=\"Routed-script.js\"/></scriptfiles>\
         <controls>{}{}</controls><outputs/></controller></MixxxControllerPreset>",
        row(0x10, "Routed.page"),
        row(0x11, "Routed.other")
    );
    let path = out.join("Routed.midi.xml");
    std::fs::write(&path, xml).unwrap();
    let (report, _, diffs) = round_trip(&path);
    assert!(
        !report.lifted.iter().any(|l| l.number == 0x10),
        "routed note lifted: {:?}",
        report.lifted
    );
    assert_eq!(diffs, Vec::<(u8, u8)>::new());
}
