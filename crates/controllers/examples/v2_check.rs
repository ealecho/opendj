//! Converts bundled Mixxx MIDI mappings to version 2 (lifting plain script
//! handlers, naming controls from device files), loads each converted file
//! back as openDJ would and compares it with the original on every mapped
//! message, LEDs included. With `--write`, files that act the same replace
//! their Mixxx original in res/controllers.
//!
//! With `--keep-scripts`, no handler is lifted (for files whose lifted
//! script LEDs don't match yet).
//!
//!     cargo run --release -p opendj-controllers --example v2_check -- [--write] [--keep-scripts] <file…>

use std::sync::Arc;

use opendj_control::ControlRegistry;
use opendj_controllers::{default_mappings_dir, lift, Mapping};

fn main() {
    let template = ControlRegistry::new();
    // Creates every engine control; the engine itself isn't run.
    std::mem::forget(opendj_engine::engine::Engine::new(&template, 44_100.0));
    let registry = || -> Arc<ControlRegistry> { lift::copy_registry(&template) };
    let dir = default_mappings_dir().unwrap();
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let write = args.iter().any(|a| a == "--write");
    let keep_scripts = args.iter().any(|a| a == "--keep-scripts");
    args.retain(|a| a != "--write" && a != "--keep-scripts");
    let tmp = std::env::temp_dir().join(format!("opendj-v2-check-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let (mut ok, mut bad) = (0, 0);
    for file in &args {
        let path = dir.join(file);
        let original = match Mapping::load(&path) {
            Ok(m) => m,
            Err(e) => {
                println!("{file}: can't load: {e}");
                bad += 1;
                continue;
            }
        };
        let (v2, report, named) = match lift::convert_mixxx(&path, keep_scripts, &registry) {
            Ok(x) => x,
            Err(e) => {
                println!("{file}: can't convert: {e}");
                bad += 1;
                continue;
            }
        };
        let stem = file.strip_suffix(".midi.xml").unwrap_or(file);
        // Next to copies of its scripts and the device file, as it will sit.
        for s in &original.scripts {
            let _ = std::fs::copy(&s.path, tmp.join(s.path.file_name().unwrap()));
        }
        let devices = tmp.join("devices");
        let _ = std::fs::create_dir_all(&devices);
        for e in std::fs::read_dir(dir.join("devices")).unwrap().flatten() {
            let to = devices.join(e.file_name());
            if !to.exists() {
                let _ = std::fs::copy(e.path(), to);
            }
        }
        let target = tmp.join(format!("{stem}.opendj-mapping"));
        std::fs::write(&target, v2.to_json()).unwrap();
        let loaded = match Mapping::load(&target) {
            Ok(m) => m,
            Err(e) => {
                println!("{file}: converted file doesn't load: {e}");
                bad += 1;
                continue;
            }
        };
        let mut diffs =
            lift::differences(&original, &loaded, &registry).unwrap_or(vec![(0xFF, 0xFF)]);
        // A number no MIDI message carries (0xA4 in old files) never arrives.
        diffs.retain(|d| d.1 < 0x80 || d.0 >= 0xDD);
        // What the app shows and matches devices by stays the same too.
        let meta = |m: &Mapping| {
            (
                m.name.clone(),
                m.category,
                m.settings.len(),
                m.setting_defs.len(),
                // Mixxx always loads common-controller-scripts.js, again
                // when a file lists it; only the other scripts matter.
                m.scripts
                    .iter()
                    .filter(|s| {
                        !s.path
                            .ends_with(opendj_controllers::mapping::REQUIRED_SCRIPT)
                    })
                    .map(|s| &s.path)
                    .collect::<std::collections::BTreeSet<_>>()
                    .len(),
            )
        };
        // No message the original answers is left out.
        let lost: Vec<_> = original
            .inputs
            .keys()
            // System messages (SysEx) never reach a row, in Mixxx either.
            // Nor do numbers no MIDI message carries (old files have
            // status 0x00 or number 0xA4 rows).
            .filter(|k| (0x80..0xF0).contains(&k.0) && k.1 < 0x80)
            .filter(|k| !loaded.inputs.contains_key(k))
            .collect();
        if !lost.is_empty() {
            println!("{file}: messages left out: {lost:02X?}");
            diffs.push((0xDD, 0xDD));
        }
        if meta(&original) != meta(&loaded) {
            println!(
                "{file}: details differ: {:?} vs {:?}",
                meta(&original),
                meta(&loaded)
            );
            diffs.push((0xEE, 0xEE));
        }
        if diffs.is_empty() {
            ok += 1;
            println!(
                "{file}: same ({} of {} script rows lifted, {named} named)",
                report.lifted.len(),
                report.scripted
            );
            if write {
                std::fs::write(dir.join(format!("{stem}.opendj-mapping")), v2.to_json()).unwrap();
                std::fs::remove_file(&path).unwrap();
            }
        } else {
            bad += 1;
            println!(
                "{file}: DIFFERS after {:02X?}",
                &diffs[..diffs.len().min(8)]
            );
        }
    }
    println!("\n{ok} act the same, {bad} don't");
}
