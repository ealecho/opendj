//! `opendj mapping`: controller mapping tools for authors, after the open
//! mapping spec (opendj.app/docs/spec/controller-mappings). They need no
//! library and never touch a controller.

use std::io::Write;
use std::path::{Path, PathBuf};

use opendj_controllers::format::{find_device, OpenDjMapping};
use opendj_mapping::validate::{self, Level};
use opendj_mapping::{simulate, Device, File, Mapping};

pub const HELP: &str = "openDJ controller mapping tools

  opendj mapping validate <file…> [--device <file>]
      Checks device files and mappings (version 1 or 2, or Mixxx .midi.xml)
      against the spec. Exits 1 when a file has errors.
  opendj mapping convert <file> [--to v2|mixxx] [--device <file>] [--out <file>] [--keep-scripts]
  opendj mapping convert <file…|folder> --out-dir <folder> [--to v2|mixxx] [--keep-scripts]
      Reads a VirtualDJ mapper, Traktor .tsi, rekordbox .csv, djay Pro
      .djayMidiMapping, Mixxx .midi.xml or openDJ mapping and writes it as a
      version 2 mapping (the default) or a Mixxx .midi.xml. With a device
      file (given, named by the mapping, or one in a devices folder beside
      it made from the same Mixxx file), rows get its control names. Script
      handlers of a Mixxx mapping that only set one control become plain
      bindings, checked by running both versions side by side
      (--keep-scripts leaves them). What didn't convert is listed. Given a
      folder or several files, converts each into --out-dir with the
      scripts they use, and prints a table.
  opendj mapping test <mapping> <recording> [--device <file>]
      Plays recorded MIDI through the mapping and prints what each message
      does. A recording has one message per line, 'ms status data1 data2'
      in hex after the time (250 90 0B 7F); 'state deck1.playing 1' sets app
      state; # starts a comment.

A mapping that names its device file finds it beside itself or in a
devices folder there; --device gives it instead.";

struct Args {
    plain: Vec<String>,
    device: Option<PathBuf>,
    to: Option<String>,
    out: Option<PathBuf>,
    out_dir: Option<PathBuf>,
    keep_scripts: bool,
}

fn parse(args: &[String]) -> Result<Args, String> {
    let mut a = Args {
        plain: Vec::new(),
        device: None,
        to: None,
        out: None,
        out_dir: None,
        keep_scripts: false,
    };
    let mut it = args.iter();
    while let Some(w) = it.next() {
        let mut value = |flag: &str| {
            it.next()
                .cloned()
                .ok_or_else(|| format!("{flag} needs a value"))
        };
        match w.as_str() {
            "--device" => a.device = Some(value("--device")?.into()),
            "--to" => a.to = Some(value("--to")?),
            "--out" => a.out = Some(value("--out")?.into()),
            "--out-dir" => a.out_dir = Some(value("--out-dir")?.into()),
            "--keep-scripts" => a.keep_scripts = true,
            f if f.starts_with("--") => return Err(format!("Unknown option {f}")),
            _ => a.plain.push(w.clone()),
        }
    }
    Ok(a)
}

/// Runs `opendj mapping …`; returns the exit code.
pub fn run(args: &[String]) -> i32 {
    let mut out = std::io::stdout().lock();
    let mut err = std::io::stderr().lock();
    let Some(command) = args.first().map(String::as_str) else {
        let _ = writeln!(out, "{HELP}");
        return 0;
    };
    let result = parse(&args[1..]).and_then(|a| match command {
        "validate" => validate_files(&a, &mut out),
        "convert" => convert(&a, &mut out, &mut err),
        "test" => test(&a, &mut out, &mut err),
        "help" | "--help" | "-h" => {
            let _ = writeln!(out, "{HELP}");
            Ok(0)
        }
        other => Err(format!(
            "Unknown mapping command '{other}'. Try: opendj mapping help"
        )),
    });
    match result {
        Ok(code) => code,
        Err(e) => {
            let _ = writeln!(err, "{e}");
            2
        }
    }
}

fn read_device(path: &Path) -> Result<Device, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Device::from_json(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// The device file a mapping uses: `--device`, or the one it names.
fn device_for(m: &Mapping, path: &Path, given: &Option<PathBuf>) -> Result<Option<Device>, String> {
    if let Some(d) = given {
        return read_device(d).map(Some);
    }
    let Some(name) = &m.device else {
        return Ok(None);
    };
    find_device(name, &m.sources, path.parent())
        .map(Some)
        .ok_or_else(|| {
            format!(
                "{}: the device file '{name}' wasn't found; give it with --device",
                path.display()
            )
        })
}

fn validate_files(a: &Args, out: &mut impl Write) -> Result<i32, String> {
    if a.plain.is_empty() {
        return Err("Usage: opendj mapping validate <file…> [--device <file>]".into());
    }
    let mut code = 0;
    for file in &a.plain {
        let path = Path::new(file);
        let issues = match opendj_mapping::read_file(path) {
            Err(e) => {
                let _ = writeln!(out, "{file}: error: {e}");
                code = 1;
                continue;
            }
            Ok(File::Device(d)) => validate::device(&d),
            Ok(File::Mapping(m)) => match device_for(&m, path, &a.device) {
                Ok(d) => validate::mapping(&m, d.as_ref()),
                Err(e) => {
                    let _ = writeln!(out, "{e}");
                    code = 1;
                    continue;
                }
            },
        };
        if issues.iter().any(|i| i.level == Level::Error) {
            code = 1;
        }
        if issues.is_empty() {
            let _ = writeln!(out, "{file}: ok");
        }
        for i in &issues {
            let _ = writeln!(out, "{file}: {i}");
        }
    }
    Ok(code)
}

/// Any mapping file as version 2, with notes on what didn't come across.
fn read_any(path: &Path) -> Result<(Mapping, Vec<String>), String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if name.ends_with(".opendj-mapping") || name.ends_with(".midi.xml") {
        let text = String::from_utf8_lossy(&bytes);
        return match opendj_mapping::read_str(&text)? {
            File::Mapping(m) => Ok((m, Vec::new())),
            File::Device(_) => Err(format!("{}: is a device file", path.display())),
        };
    }
    let import = opendj_controllers::import::import_file(path)?;
    let mut notes = import.notes.clone();
    if import.mappings.len() > 1 {
        notes.push(format!(
            "The file has {} controllers; converting the first ({}).",
            import.mappings.len(),
            import.mappings[0].name
        ));
    }
    let first: &OpenDjMapping = import
        .mappings
        .first()
        .ok_or_else(|| format!("{}: no controller mapping in it", path.display()))?;
    for r in first.rows.iter().filter(|r| r.off) {
        let what = if r.original.is_empty() {
            &r.name
        } else {
            &r.original
        };
        notes.push(format!("{} {what}: {}", r.midi.text(), r.note));
    }
    let m = Mapping::from_value(first.to_json())?;
    Ok((m, notes))
}

/// What converting one file did, for the folder table.
#[derive(Default)]
struct Converted {
    text: String,
    notes: Vec<String>,
    rows: usize,
    scripted_before: usize,
    scripted_after: usize,
    named: usize,
    scripts: Vec<String>,
}

/// The app's controls, made once (the engine creates them) and copied for
/// every run of a mapping while lifting.
fn controls_template() -> std::sync::Arc<opendj_control::ControlRegistry> {
    let reg = opendj_control::ControlRegistry::new();
    let engine = opendj_engine::engine::Engine::new(&reg, 44_100.0);
    // Only its controls are wanted; it is never run.
    std::mem::forget(engine);
    reg
}

/// The bundled device file made from the Mixxx mapping at `path`: one in
/// a `devices` folder beside it whose `mapping` is the file's name.
fn device_beside(path: &Path) -> Option<Device> {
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
        if let Ok(d) = Device::from_json(&text) {
            // Named as a Mixxx file, or as the version 2 file it became.
            if d.extra.get("mapping").and_then(|v| v.as_str()).map(stem) == Some(stem(name)) {
                return Some(d);
            }
        }
    }
    None
}

fn convert_one(
    path: &Path,
    a: &Args,
    template: &mut Option<std::sync::Arc<opendj_control::ControlRegistry>>,
) -> Result<Converted, String> {
    let (mut m, mut notes) = read_any(path)?;
    let scripted = |m: &Mapping| m.rows.iter().filter(|r| r.js.is_some()).count();
    let scripted_before = scripted(&m);
    let is_mixxx = path
        .to_str()
        .is_some_and(|p| p.to_ascii_lowercase().ends_with(".midi.xml"));
    if is_mixxx && !a.keep_scripts && scripted_before > 0 {
        let runtime = opendj_controllers::Mapping::load(path)?;
        let t = template.get_or_insert_with(controls_template).clone();
        let report = opendj_controllers::lift::lift(&runtime, &|| {
            opendj_controllers::lift::copy_registry(&t)
        });
        let n = opendj_controllers::lift::apply_to_v2(&mut m, &report.lifted);
        if n > 0 {
            notes.push(format!(
                "{n} script rows became plain bindings (checked against the scripts)."
            ));
        }
    }
    let device = match &a.device {
        Some(d) => Some(read_device(d)?),
        None => match device_for(&m, path, &None).ok().flatten() {
            Some(d) => Some(d),
            None if is_mixxx => device_beside(path),
            None => None,
        },
    };
    let mut named = 0;
    if let (Some(d), None) = (&device, &m.device) {
        named = opendj_mapping::upgrade::name_controls(&mut m, d);
        notes.push(format!(
            "{named} rows, lights and modifiers got {}'s control names.",
            d.name
        ));
    }
    let text = match a.to.as_deref().unwrap_or("v2") {
        "v2" | "opendj" => m.to_json(),
        "mixxx" => {
            let (xml, report) = opendj_mapping::mixxx::write(&m, device.as_ref());
            notes.extend(report);
            xml
        }
        other => return Err(format!("--to {other}: use v2 or mixxx")),
    };
    Ok(Converted {
        text,
        notes,
        rows: m.rows.len(),
        scripted_before,
        scripted_after: scripted(&m),
        named,
        scripts: m.scripts.iter().map(|s| s.file.clone()).collect(),
    })
}

fn convert(a: &Args, out: &mut impl Write, err: &mut impl Write) -> Result<i32, String> {
    let many = a.plain.len() > 1 || a.plain.first().is_some_and(|p| Path::new(p).is_dir());
    if a.plain.is_empty() || (many && a.out_dir.is_none()) {
        return Err(
            "Usage: opendj mapping convert <file> [--to v2|mixxx] [--device <file>] [--out <file>]\n   or: opendj mapping convert <file…|folder> --out-dir <folder>"
                .into(),
        );
    }
    let mut template = None;
    if many || a.out_dir.is_some() {
        return convert_many(a, &mut template, out);
    }
    let c = convert_one(Path::new(&a.plain[0]), a, &mut template)?;
    match &a.out {
        Some(p) => std::fs::write(p, &c.text).map_err(|e| format!("{}: {e}", p.display()))?,
        None => {
            let _ = write!(out, "{}", c.text);
        }
    }
    if !c.notes.is_empty() {
        let _ = writeln!(err, "Not converted or changed ({}):", c.notes.len());
        for n in &c.notes {
            let _ = writeln!(err, "  {n}");
        }
    }
    Ok(0)
}

/// Converts every mapping given (a folder's `.midi.xml` files) into
/// `--out-dir`, copying the scripts they use, and prints a table.
fn convert_many(
    a: &Args,
    template: &mut Option<std::sync::Arc<opendj_control::ControlRegistry>>,
    out: &mut impl Write,
) -> Result<i32, String> {
    let dir = a.out_dir.clone().unwrap_or_default();
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut files = Vec::new();
    for p in &a.plain {
        let p = PathBuf::from(p);
        if p.is_dir() {
            let mut found: Vec<_> = std::fs::read_dir(&p)
                .map_err(|e| format!("{}: {e}", p.display()))?
                .flatten()
                .map(|e| e.path())
                .filter(|f| {
                    f.to_str()
                        .is_some_and(|s| s.to_ascii_lowercase().ends_with(".midi.xml"))
                })
                .collect();
            found.sort();
            files.extend(found);
        } else {
            files.push(p);
        }
    }
    let ext = if a.to.as_deref() == Some("mixxx") {
        "midi.xml"
    } else {
        "opendj-mapping"
    };
    let (mut rows, mut before, mut after, mut failed) = (0, 0, 0, 0);
    let _ = writeln!(
        out,
        "{:<48} {:>5} {:>14} {:>6}",
        "File", "Rows", "Script rows", "Named"
    );
    for f in &files {
        let name = f.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        let c = match convert_one(f, a, template) {
            Ok(c) => c,
            Err(e) => {
                failed += 1;
                let _ = writeln!(out, "{name:<48} error: {e}");
                continue;
            }
        };
        let stem = name
            .strip_suffix(".midi.xml")
            .or_else(|| name.rsplit_once('.').map(|(s, _)| s))
            .unwrap_or(name);
        let target = dir.join(format!("{stem}.{ext}"));
        std::fs::write(&target, &c.text).map_err(|e| format!("{}: {e}", target.display()))?;
        for s in &c.scripts {
            let (from, to) = (f.with_file_name(s), dir.join(s));
            if from.exists() && !to.exists() && from != to {
                let _ = std::fs::copy(&from, &to);
            }
        }
        rows += c.rows;
        before += c.scripted_before;
        after += c.scripted_after;
        let _ = writeln!(
            out,
            "{name:<48} {:>5} {:>6} -> {:>5} {:>6}",
            c.rows, c.scripted_before, c.scripted_after, c.named
        );
    }
    let _ = writeln!(
        out,
        "\n{} files, {failed} failed: {rows} rows, script rows {before} -> {after} ({} lifted).",
        files.len(),
        before - after
    );
    Ok(if failed > 0 { 1 } else { 0 })
}

fn test(a: &Args, out: &mut impl Write, err: &mut impl Write) -> Result<i32, String> {
    let [mapping, recording] = a.plain.as_slice() else {
        return Err("Usage: opendj mapping test <mapping> <recording> [--device <file>]".into());
    };
    let path = Path::new(mapping);
    let m = match opendj_mapping::read_file(path)? {
        File::Mapping(m) => m,
        File::Device(_) => return Err(format!("{mapping}: is a device file")),
    };
    let device = device_for(&m, path, &a.device)?;
    let text = std::fs::read_to_string(recording).map_err(|e| format!("{recording}: {e}"))?;
    let events = simulate::read_recording(&text)?;
    let mut player = simulate::Player::new(&m, device.as_ref());
    for line in &player.report {
        let _ = writeln!(err, "{line}");
    }
    // Set-up messages: the device file's, then the mapping's (going away,
    // the mapping's first), as the app sends them.
    let (dev_on, dev_off) = device
        .as_ref()
        .map(|d| (d.on_connect.clone(), d.on_disconnect.clone()))
        .unwrap_or_default();
    for msg in dev_on.iter().chain(&m.on_connect) {
        let _ = writeln!(out, "on connect: sends {msg}");
    }
    for acted in player.play(&events) {
        let _ = writeln!(out, "{acted}");
    }
    for msg in m.on_disconnect.iter().chain(&dev_off) {
        let _ = writeln!(out, "on disconnect: sends {msg}");
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(words: &[&str]) -> Args {
        parse(&words.iter().map(|w| w.to_string()).collect::<Vec<_>>()).unwrap()
    }

    fn spec_examples() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../website/schema/controller-mapping/2/examples")
    }

    #[test]
    fn test_prints_set_up_messages() {
        let dir = std::env::temp_dir().join(format!("opendj-cli-hello-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let device = dir.join("Hello.opendj-device");
        std::fs::write(
            &device,
            r#"{ "format": "opendj-device", "version": 2, "name": "Hello Pad",
                 "on_connect": ["9F 0C 7F"], "on_disconnect": ["9F 0C 00"],
                 "controls": { "pad1": { "kind": "pad", "midi": "90 24" } } }"#,
        )
        .unwrap();
        let mapping = dir.join("Hello.opendj-mapping");
        std::fs::write(
            &mapping,
            r#"{ "format": "opendj-mapping", "version": 2, "name": "Hello", "device": "Hello Pad",
                 "rows": [ { "control": "pad1", "bind": "[Channel1],play" } ] }"#,
        )
        .unwrap();
        let recording = dir.join("rec.txt");
        std::fs::write(&recording, "90 24 7F\n").unwrap();
        let (m, r, d) = (
            mapping.display().to_string(),
            recording.display().to_string(),
            device.display().to_string(),
        );
        let (mut out, mut err) = (Vec::new(), Vec::new());
        test(&args(&[&m, &r, "--device", &d]), &mut out, &mut err).unwrap();
        let text = String::from_utf8(out).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.first(), Some(&"on connect: sends 9F 0C 7F"), "{text}");
        assert_eq!(
            lines.last(),
            Some(&"on disconnect: sends 9F 0C 00"),
            "{text}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn validates_the_spec_examples() {
        let dir = spec_examples();
        let files: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.path().display().to_string())
            .filter(|p| !p.contains("my-example"))
            .collect();
        let refs: Vec<&str> = files.iter().map(String::as_str).collect();
        let mut out = Vec::new();
        let code = validate_files(&args(&refs), &mut out).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert_eq!(code, 0, "{text}");
        assert!(text.contains(": ok"));
    }

    #[test]
    fn converts_a_mixxx_mapping_and_tests_it() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../res/controllers");
        let tmp = std::env::temp_dir().join(format!("opendj-mapping-cli-{}", std::process::id()));
        // The FLX4's Mixxx file as it was before it moved to version 2,
        // with the device file beside it as the bundled ones sit.
        let src = tmp.join("mixxx");
        std::fs::create_dir_all(src.join("devices")).unwrap();
        let xml = src.join("Pioneer-DDJ-FLX4.midi.xml");
        std::fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../controllers/tests/fixtures/Pioneer-DDJ-FLX4.midi.xml"),
            &xml,
        )
        .unwrap();
        std::fs::copy(
            root.join("devices/Pioneer DDJ-FLX4.opendj-device"),
            src.join("devices/Pioneer DDJ-FLX4.opendj-device"),
        )
        .unwrap();
        for script in ["Pioneer-DDJ-FLX4-script.js", "common-controller-scripts.js"] {
            std::fs::copy(root.join(script), src.join(script)).unwrap();
        }
        let v2 = tmp.join("flx4.opendj-mapping");
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let a = args(&[xml.to_str().unwrap(), "--out", v2.to_str().unwrap()]);
        assert_eq!(convert(&a, &mut out, &mut err).unwrap(), 0);
        let m = Mapping::from_json(&std::fs::read_to_string(&v2).unwrap()).unwrap();
        assert!(!m.rows.is_empty());
        // Back to Mixxx.
        let a = args(&[v2.to_str().unwrap(), "--to", "mixxx"]);
        let mut xml_out = Vec::new();
        assert_eq!(convert(&a, &mut xml_out, &mut err).unwrap(), 0);
        assert!(String::from_utf8(xml_out)
            .unwrap()
            .contains("<MixxxControllerPreset"));
        // The bundled device file gave the rows control names; `test`
        // finds it in a devices folder beside the mapping.
        let device = device_beside(&xml).expect("the FLX4 device file");
        assert_eq!(m.device.as_deref(), Some(device.name.as_str()));
        let devices = tmp.join("devices");
        std::fs::create_dir_all(&devices).unwrap();
        std::fs::copy(
            root.join("devices/Pioneer DDJ-FLX4.opendj-device"),
            devices.join("Pioneer DDJ-FLX4.opendj-device"),
        )
        .unwrap();
        // Play a press of the first bound row's message.
        let midi = m
            .rows
            .iter()
            .filter(|r| r.bind.is_some())
            .find_map(|r| {
                let c = device.controls.get(r.control.as_deref()?)?;
                c.midi.clone().filter(|t| t.starts_with('9'))
            })
            .unwrap();
        let rec = tmp.join("rec.txt");
        std::fs::write(&rec, format!("0 {midi} 7F\n")).unwrap();
        let a = args(&[v2.to_str().unwrap(), rec.to_str().unwrap()]);
        let mut played = Vec::new();
        assert_eq!(test(&a, &mut played, &mut err).unwrap(), 0);
        let played = String::from_utf8(played).unwrap();
        assert!(played.contains("press"), "{played}");
        std::fs::remove_dir_all(&tmp).ok();
    }
}
