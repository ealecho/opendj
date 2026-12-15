//! The spec's examples and every bundled controller mapping.

use std::path::{Path, PathBuf};

use opendj_mapping::validate::{self, Level};
use opendj_mapping::{merge, mixxx, read_file, Device, File, Mapping};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn errors(issues: &[validate::Issue]) -> Vec<String> {
    issues
        .iter()
        .filter(|i| i.level == Level::Error)
        .map(|i| i.to_string())
        .collect()
}

#[test]
fn spec_examples_are_valid() {
    let dir = repo().join("website/schema/controller-mapping/2/examples");
    let mut device: Option<Device> = None;
    let mut mappings = Vec::new();
    for e in std::fs::read_dir(&dir).unwrap() {
        let path = e.unwrap().path();
        match read_file(&path).unwrap() {
            File::Device(d) => {
                assert_eq!(
                    errors(&validate::device(&d)),
                    Vec::<String>::new(),
                    "{}",
                    path.display()
                );
                device = Some(d);
            }
            File::Mapping(m) => mappings.push((path, m)),
        }
    }
    let device = device.expect("an example device file");
    let mut by_name = std::collections::HashMap::new();
    for (path, m) in &mappings {
        let d = m.device.as_ref().map(|_| &device);
        let issues = validate::mapping(m, d);
        assert_eq!(errors(&issues), Vec::<String>::new(), "{}", path.display());
        // An override reads names from its base, so only a whole mapping is
        // checked for warnings here; the merged one is checked below.
        if m.based_on.is_none() {
            assert!(issues.is_empty(), "{}: {issues:#?}", path.display());
        }
        let again = Mapping::from_json(&m.to_json()).unwrap();
        assert_eq!(&again, m, "{} round trip", path.display());
        by_name.insert(
            path.file_name().unwrap().to_string_lossy().to_string(),
            m.clone(),
        );
    }
    let base = &by_name["example-mapping.opendj-mapping"];
    let mine = &by_name["my-example.opendj-mapping"];
    let merged = merge::apply(base, mine);
    let long_sync: Vec<_> = merged
        .rows
        .iter()
        .filter(|r| r.control.as_deref() == Some("deck1.sync") && r.when() == "long")
        .collect();
    assert_eq!(long_sync.len(), 1);
    assert_eq!(long_sync[0].script.as_deref(), Some("deck 1 rate_reset"));
    let issues = validate::mapping(&merged, Some(&device));
    assert!(issues.is_empty(), "merged: {issues:#?}");
}

#[test]
fn bundled_mappings_read_and_round_trip() {
    let dir = repo().join("res/controllers");
    let (mut xml, mut own) = (0, 0);
    let mut bad_midi: Vec<String> = Vec::new();
    let mut paths: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    paths.sort();
    let devices: Vec<Device> = std::fs::read_dir(dir.join("devices"))
        .unwrap()
        .filter_map(|e| match read_file(&e.unwrap().path()) {
            Ok(File::Device(d)) => Some(d),
            _ => None,
        })
        .collect();
    for path in paths {
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        if name.ends_with(".midi.xml") {
            xml += 1;
            let text = std::fs::read_to_string(&path).unwrap();
            let m = mixxx::read(&text).unwrap_or_else(|e| panic!("{name}: {e}"));
            // A few Mixxx files have messages with no status byte ("00 13"):
            // read and written back as they are, and reported by the
            // validator. Any other error fails.
            let errs = errors(&validate::mapping(&m, None));
            let other: Vec<_> = errs
                .iter()
                .filter(|e| !e.contains("isn't a MIDI message"))
                .collect();
            assert!(other.is_empty(), "{name}: {other:#?}");
            if !errs.is_empty() {
                bad_midi.push(name.clone());
            }
            // Through version 2 JSON and back.
            let again = Mapping::from_json(&m.to_json()).unwrap();
            assert_eq!(again, m, "{name}: JSON round trip");
            // Back to Mixxx and in again: nothing lost.
            let (out, report) = mixxx::write(&m, None);
            assert!(report.is_empty(), "{name}: {report:?}");
            let back = mixxx::read(&out).unwrap_or_else(|e| panic!("{name} written: {e}"));
            assert_eq!(back.rows, m.rows, "{name}: rows");
            assert_eq!(back.lights, m.lights, "{name}: lights");
            assert_eq!(back.scripts, m.scripts, "{name}: scripts");
        } else if name.ends_with(".opendj-mapping") {
            own += 1;
            let m = match read_file(&path).unwrap() {
                File::Mapping(m) => m,
                File::Device(_) => panic!("{name} is a device file"),
            };
            // Checked against the device file it names its controls from.
            let device = m.device.as_ref().map(|d| {
                devices
                    .iter()
                    .find(|x| &x.name == d)
                    .unwrap_or_else(|| panic!("{name}: no device file {d}"))
            });
            assert_eq!(
                errors(&validate::mapping(&m, device)),
                Vec::<String>::new(),
                "{name}"
            );
        }
    }
    // Bundled Mixxx files move to version 2 in batches.
    assert!(xml + own > 200, "only {} mappings found", xml + own);
    // Keep the list short: a new file here is a mapping to fix.
    assert!(
        bad_midi.len() <= 3,
        "Mixxx files with invalid MIDI messages: {bad_midi:?}"
    );
    assert!(own >= 70, "only {own} openDJ mappings found");
}

#[test]
fn bundled_device_files_are_valid() {
    let dir = repo().join("res/controllers/devices");
    let mut n = 0;
    let mut problems = Vec::new();
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        if !name.ends_with(".opendj-device") {
            continue;
        }
        n += 1;
        let d = match read_file(&path).unwrap_or_else(|e| panic!("{e}")) {
            File::Device(d) => d,
            File::Mapping(_) => panic!("{name} is a mapping"),
        };
        for i in validate::device(&d) {
            problems.push(format!("{name}: {i}"));
        }
        // Every message of the mapping it was made from has a control name.
        let Some(file) = d.extra.get("mapping").and_then(|m| m.as_str()) else {
            continue;
        };
        let Ok(text) = std::fs::read_to_string(repo().join("res/controllers").join(file)) else {
            continue;
        };
        if !file.ends_with(".midi.xml") {
            continue;
        }
        let mut m = mixxx::read(&text).unwrap();
        opendj_mapping::upgrade::name_controls(&mut m, &d);
        let named = m.rows.iter().filter(|r| r.control.is_some()).count();
        if named == 0 && !m.rows.is_empty() {
            problems.push(format!("{name}: no row got a control name"));
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
    assert!(n >= 100, "only {n} device files");
}
