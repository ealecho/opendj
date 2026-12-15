//! Controller mappings the DJ adds from a file (Settings › Controllers ›
//! Add mapping from file…): a zip downloaded from a controller's page on
//! opendj.app, a `.midi.xml` with its scripts beside it, or an
//! `.opendj-mapping` (a community mapping from opendj.app's Gear pages). Their files go
//! in the `added-mappings` folder in openDJ's settings folder, which the
//! controller list reads after the bundled mappings
//! ([`crate::all_mappings`]). openDJ never downloads a mapping
//! itself: in openDJ Lite these are the only code it runs from outside its
//! bundle, and only because the DJ picked them.

use std::io::Read;
use std::path::Path;
#[cfg(test)]
use std::path::PathBuf;

/// A zip bigger than this isn't a mapping.
const MAX_ZIP_BYTES: u64 = 20 * 1024 * 1024;

/// Whether a file in a zip or beside a mapping is one to copy: a plain
/// name (no folder) of a mapping or a script.
fn wanted(name: &str) -> bool {
    !name.contains('/')
        && !name.contains('\\')
        && !name.starts_with('.')
        && (is_mapping(name) || name.ends_with(".js") || name.ends_with(".opendj-device"))
}

fn is_mapping(name: &str) -> bool {
    name.ends_with(".midi.xml") || name.ends_with(".opendj-mapping")
}

/// The script files a mapping names: Mixxx's `filename="…"`, or a version
/// 2 mapping's `scripts[].file`.
fn named_scripts(name: &str, text: &[u8]) -> Vec<String> {
    if name.ends_with(".opendj-mapping") {
        let v: serde_json::Value = serde_json::from_slice(text).unwrap_or_default();
        return v["scripts"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|s| s["file"].as_str().map(str::to_string))
            .collect();
    }
    let xml = String::from_utf8_lossy(text);
    xml.split("filename=\"")
        .skip(1)
        .map(|part| part[..part.find('"').unwrap_or(0)].to_string())
        .collect()
}

/// The files a picked `.zip` or `.midi.xml` brings, by name.
fn read_files(path: &Path) -> Result<Vec<(String, Vec<u8>)>, String> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if name.to_lowercase().ends_with(".zip") {
        let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
        if size > MAX_ZIP_BYTES {
            return Err("This zip is too big to be a controller mapping.".into());
        }
        let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
        let mut zip = zip::ZipArchive::new(file)
            .map_err(|_| "This file isn't a zip openDJ can read.".to_string())?;
        let mut out = Vec::new();
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i).map_err(|e| e.to_string())?;
            let Ok(name) = entry.name().map(|n| n.into_owned()) else {
                continue;
            };
            if !entry.is_file() || !wanted(&name) {
                continue;
            }
            let mut bytes = Vec::new();
            entry
                .by_ref()
                .take(MAX_ZIP_BYTES)
                .read_to_end(&mut bytes)
                .map_err(|e| e.to_string())?;
            out.push((name, bytes));
        }
        Ok(out)
    } else if is_mapping(&name) {
        let text = std::fs::read(path).map_err(|e| e.to_string())?;
        let scripts = named_scripts(&name, &text);
        let mut out = vec![(name, text)];
        // Its scripts, from the same folder.
        let folder = path.parent().unwrap_or(Path::new("."));
        for script in &scripts {
            let script = script.as_str();
            if !wanted(script) || out.iter().any(|(n, _)| n == script) {
                continue;
            }
            match std::fs::read(folder.join(script)) {
                Ok(bytes) => out.push((script.to_string(), bytes)),
                Err(_) => {
                    return Err(format!(
                        "{script} isn't beside the mapping. Download the mapping's zip \
                         from opendj.app and add that instead."
                    ))
                }
            }
        }
        Ok(out)
    } else {
        Err("Pick a mapping's zip or .opendj-mapping from opendj.app, or a .midi.xml file.".into())
    }
}

/// Copies the mappings and scripts a picked file brings into `into`, and
/// returns the names of the mappings added.
pub fn install(path: &Path, into: &Path) -> Result<Vec<String>, String> {
    let files = read_files(path)?;
    let mappings: Vec<&(String, Vec<u8>)> = files.iter().filter(|(n, _)| is_mapping(n)).collect();
    if mappings.is_empty() {
        return Err("There's no controller mapping (.midi.xml) in this file.".into());
    }
    // Every mapping with scripts loads common-controller-scripts.js first.
    let needs_common = mappings
        .iter()
        .any(|(n, t)| n.ends_with(".midi.xml") || !named_scripts(n, t).is_empty());
    let has_common = !needs_common
        || files
            .iter()
            .any(|(n, _)| n == crate::mapping::REQUIRED_SCRIPT)
        || into.join(crate::mapping::REQUIRED_SCRIPT).is_file();
    if !has_common {
        return Err(format!(
            "{} is missing. Download the mapping's zip from opendj.app and add that instead.",
            crate::mapping::REQUIRED_SCRIPT
        ));
    }
    std::fs::create_dir_all(into).map_err(|e| e.to_string())?;
    for (name, bytes) in &files {
        std::fs::write(into.join(name), bytes).map_err(|e| e.to_string())?;
    }
    Ok(mappings
        .iter()
        .map(|(n, _)| {
            crate::Mapping::read_name(&into.join(n)).unwrap_or_else(|| {
                n.trim_end_matches(".midi.xml")
                    .trim_end_matches(".opendj-mapping")
                    .to_string()
            })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("opendj-added-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    const XML: &str = r#"<MixxxControllerPreset><info><name>Test Pad</name></info>
        <controller id="x"><scriptfiles><file functionprefix="T" filename="Test-scripts.js"/>
        </scriptfiles><controls/></controller></MixxxControllerPreset>"#;

    fn zip_with(path: &Path, files: &[(&str, &str)]) {
        let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        for (name, text) in files {
            z.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            z.write_all(text.as_bytes()).unwrap();
        }
        z.finish().unwrap();
    }

    #[test]
    fn a_downloaded_zip_is_added() {
        let d = temp("zip");
        let zip = d.join("test-pad.zip");
        zip_with(
            &zip,
            &[
                ("Test Pad.midi.xml", XML),
                ("Test-scripts.js", "var T = {};"),
                ("common-controller-scripts.js", "var script = {};"),
                ("../escape.js", "nope"),
                ("folder/inner.js", "nope"),
                ("readme.txt", "nope"),
            ],
        );
        let into = d.join("added");
        assert_eq!(install(&zip, &into).unwrap(), vec!["Test Pad".to_string()]);
        let mut names: Vec<String> = std::fs::read_dir(&into)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(
            names,
            [
                "Test Pad.midi.xml",
                "Test-scripts.js",
                "common-controller-scripts.js"
            ]
        );
        assert!(!d.join("escape.js").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_mapping_file_brings_its_scripts() {
        let d = temp("xml");
        let src = d.join("src");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("Test Pad.midi.xml"), XML).unwrap();
        let into = d.join("added");
        // Its script isn't there yet.
        assert!(install(&src.join("Test Pad.midi.xml"), &into).is_err());
        std::fs::write(src.join("Test-scripts.js"), "var T = {};").unwrap();
        // Nor is common-controller-scripts.js.
        assert!(install(&src.join("Test Pad.midi.xml"), &into).is_err());
        std::fs::write(src.join("common-controller-scripts.js"), "").unwrap();
        std::fs::write(
            src.join("Test Pad.midi.xml"),
            XML.replace(
                "</scriptfiles>",
                r#"<file filename="common-controller-scripts.js"/></scriptfiles>"#,
            ),
        )
        .unwrap();
        assert_eq!(
            install(&src.join("Test Pad.midi.xml"), &into).unwrap(),
            vec!["Test Pad".to_string()]
        );
        assert!(into.join("Test-scripts.js").is_file());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_community_mapping_is_added() {
        let d = temp("v2");
        let file = d.join("My FLX4.opendj-mapping");
        std::fs::write(
            &file,
            r#"{"format":"opendj-mapping","version":2,"name":"My FLX4","rows":[]}"#,
        )
        .unwrap();
        let into = d.join("added");
        assert_eq!(install(&file, &into).unwrap(), vec!["My FLX4".to_string()]);
        assert!(into.join("My FLX4.opendj-mapping").is_file());
        // One with a script needs it beside it.
        std::fs::write(
            &file,
            r#"{"format":"opendj-mapping","version":2,"name":"My FLX4","scripts":[{"file":"my.js"}]}"#,
        )
        .unwrap();
        assert!(install(&file, &into).unwrap_err().contains("my.js"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn other_files_are_refused() {
        let d = temp("other");
        std::fs::write(d.join("notes.txt"), "hi").unwrap();
        assert!(install(&d.join("notes.txt"), &d.join("added")).is_err());
        let zip = d.join("empty.zip");
        zip_with(&zip, &[("readme.txt", "hi")]);
        assert!(install(&zip, &d.join("added")).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }
}
