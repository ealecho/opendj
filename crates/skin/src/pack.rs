//! Skin packages (add-skin-format 2.1): folders and `.opendjskin` zips in
//! the `Skins/` folder, each with a `skin.toml` manifest and scheme files.
//!
//! A zip is read in memory, never unpacked. Anything a scheme gets wrong (an
//! unknown name, a bad colour, a wrong type) is a warning and the rest of the
//! scheme still applies; a missing or unreadable manifest refuses the skin.

use crate::check::{line_of, renamed, scheme_contrast, MAX_PREVIEW};
use crate::{parse_color, parse_value, Overrides, Value, BASES, STYLE_NAMES};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The skin API this openDJ reads.
pub const SKIN_API: i64 = 1;
/// A zip bigger than this is refused.
pub const MAX_ZIP: u64 = 20 * 1024 * 1024;
/// A zipped skin's extension.
pub const EXTENSION: &str = "opendjskin";

/// A skin as read from its manifest.
#[derive(Clone, Debug)]
pub struct Skin {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub description: String,
    pub license: String,
    /// `opendj` or `studio`.
    pub app: String,
    /// The skin's base: Light when true, else Dark.
    pub light: bool,
    pub schemes: Vec<Scheme>,
    /// Preview pictures, as paths inside the skin.
    pub previews: Vec<String>,
    /// The folder or zip it came from.
    pub source: PathBuf,
    /// Problems found, each `file:line: message`.
    pub warnings: Vec<String>,
    /// One of the sample skins that come with openDJ.
    pub bundled: bool,
    /// Its own icons from `icons/<name>.svg`, by built-in icon name; only
    /// the ones that passed the SVG checks.
    pub icons: Vec<(String, Vec<u8>)>,
    /// Its control faces, by [`FACES`] name (`knob`, `fader-cap` …); only
    /// the ones that passed the SVG checks.
    pub faces: Vec<(String, Vec<u8>)>,
    /// Its font files from `fonts/` (path inside the skin, bytes), when
    /// their licence allows sharing them.
    pub fonts: Vec<(String, Vec<u8>)>,
    /// The family for the interface (`[fonts] ui`), if the skin sets one.
    pub ui_font: Option<String>,
    /// The family for readouts (`[fonts] numbers`), if the skin sets one.
    pub number_font: Option<String>,
    /// Its layouts from `layouts/*.toml`, by file name; only the ones that
    /// could be read.
    pub layouts: Vec<crate::SkinLayout>,
}

/// A font file bigger than this is refused.
pub const MAX_FONT: u64 = 4 * 1024 * 1024;

/// The control faces a skin can draw, by name, and the file each is read
/// from (add-skin-assets 2.2).
pub const FACES: [(&str, &str); 5] = [
    ("knob", "knobs/face.svg"),
    ("fader-cap", "faders/cap.svg"),
    ("crossfader-cap", "faders/crossfader-cap.svg"),
    ("jog-center", "jog/center.svg"),
    ("jog-ring", "jog/ring.svg"),
];

/// One colour scheme of a skin.
#[derive(Clone, Debug)]
pub struct Scheme {
    pub name: String,
    /// Starts from Light when true, else Dark.
    pub light: bool,
    pub over: Overrides,
}

impl Skin {
    /// A scheme by name, or the first.
    pub fn scheme(&self, name: &str) -> Option<&Scheme> {
        self.schemes
            .iter()
            .find(|s| s.name == name)
            .or(self.schemes.first())
    }

    /// What the skin brings, as the short chips Get more skins and the
    /// Skins tab show: "Full skin" or "Colors", its sides, "High contrast",
    /// "Icons", "Font", "Knob faces" and a chip per layout base.
    pub fn chips(&self) -> Vec<String> {
        let mut out = Vec::new();
        let full = !self.icons.is_empty() && !self.faces.is_empty() && !self.layouts.is_empty();
        out.push(if full { "Full skin" } else { "Colors" }.to_string());
        let dark = self.schemes.iter().any(|s| !s.light);
        let light = self.schemes.iter().any(|s| s.light);
        out.push(
            match (dark, light) {
                (true, true) => "Dark + Light",
                (false, true) => "Light only",
                _ => "Dark only",
            }
            .into(),
        );
        if self
            .schemes
            .iter()
            .any(|s| s.name.to_ascii_lowercase().contains("contrast"))
        {
            out.push("High contrast".into());
        }
        if !self.icons.is_empty() {
            out.push("Icons".into());
        }
        if self.ui_font.is_some() || self.number_font.is_some() {
            out.push("Font".into());
        }
        if !self.faces.is_empty() {
            out.push("Knob faces".into());
        }
        for l in &self.layouts {
            let chip = match l.base.as_str() {
                "4-deck" => "4-Deck layout",
                "player" => "Player layout",
                "lite" => "Lite layout",
                _ => "2-Deck layout",
            }
            .to_string();
            if !out.contains(&chip) {
                out.push(chip);
            }
        }
        out
    }
}

/// A skin's files: a folder, a zip read into memory, or one built in.
enum Files {
    Dir(PathBuf),
    Zip(HashMap<String, Vec<u8>>),
    Embedded(&'static [(&'static str, &'static [u8])]),
}

/// The sample skins that come with openDJ, by file inside each.
/// Each sample's files, `(path inside the skin, bytes)`. A sample's fonts
/// are binary, so every file is embedded as bytes.
macro_rules! sample {
    ($dir:literal: $($file:literal),+ $(,)?) => {
        &[$(($file, include_bytes!(concat!("../samples/", $dir, "/", $file)))),+]
    };
}

const BUNDLED: [&[(&str, &[u8])]; 6] = [
    sample!("ember": "skin.toml", "schemes/ember-light.toml", "schemes/ember.toml"),
    sample!("paper": "skin.toml", "schemes/paper-night.toml", "schemes/paper.toml"),
    sample!("nocturne": "skin.toml", "schemes/daybreak.toml", "schemes/high-contrast.toml", "schemes/nocturne.toml"),
    sample!("mono": "skin.toml", "schemes/mono-contrast.toml", "schemes/mono-light.toml", "schemes/mono.toml"),
    sample!("ink": "skin.toml", "schemes/ink.toml"),
    sample!("circuit": "skin.toml", "fonts/OFL.txt", "fonts/ShareTechMono-Regular.ttf", "icons/close.svg", "icons/deck-play.svg", "icons/eject.svg", "icons/folder.svg", "icons/headphones.svg", "icons/next.svg", "icons/pause.svg", "icons/play.svg", "icons/plus.svg", "icons/power.svg", "icons/previous.svg", "icons/search.svg", "icons/settings.svg", "icons/star-filled.svg", "icons/star.svg", "knobs/face.svg", "layouts/stage.toml", "schemes/circuit-light.toml", "schemes/circuit.toml"),
];

/// The sample skins that come with openDJ (add-skin-format 2.7). Their
/// `bundled` is set and `source` is empty.
pub fn bundled() -> Vec<Skin> {
    bundled_for("opendj")
}

/// The sample skins for an app, `opendj` or `studio`.
pub fn bundled_for(app: &str) -> Vec<Skin> {
    BUNDLED
        .iter()
        .filter_map(|files| load_files(&Files::Embedded(files), Path::new("")).ok())
        .filter(|s| s.app == app)
        .map(|mut s| {
            s.bundled = true;
            s
        })
        .collect()
}

/// A bundled skin's files, `(path inside the skin, bytes)`, to write out as
/// a copy the DJ can edit.
pub fn bundled_files(id: &str) -> Option<&'static [(&'static str, &'static [u8])]> {
    BUNDLED
        .iter()
        .copied()
        .find(|files| load_files(&Files::Embedded(files), Path::new("")).is_ok_and(|s| s.id == id))
}

/// A skin's `icons/*.svg` that openDJ can draw, by name; a warning for
/// each one that's refused or has no built-in icon of that name.
fn read_icons(files: &Files, app: &str, warnings: &mut Vec<String>) -> Vec<(String, Vec<u8>)> {
    let mut icons = Vec::new();
    let mut names = files.list("icons/");
    names.sort();
    for file in names {
        let Some(name) = file
            .strip_prefix("icons/")
            .and_then(|f| f.strip_suffix(".svg"))
        else {
            continue;
        };
        if app != "opendj" {
            warnings.push(format!("{file}: openDJ Studio doesn't use skin icons yet"));
            continue;
        }
        if !crate::ICON_NAMES.contains(&name) {
            warnings.push(format!(
                "{file}: no built-in icon is called {name}; see the Skin icons reference"
            ));
            continue;
        }
        let Ok(bytes) = files.bytes(&file) else {
            warnings.push(format!("{file}: can't be read"));
            continue;
        };
        match crate::check_svg(&bytes) {
            Ok(()) => icons.push((name.to_string(), bytes)),
            Err((line, why)) => warnings.push(located(
                &file,
                line,
                &format!("{why}; the built-in icon stays"),
            )),
        }
    }
    icons
}

/// A skin's control faces that openDJ can draw, by name; a warning for
/// each one that's refused, and for any other file in their folders.
/// The skin's `layouts/*.toml`, in file name order; a second layout with
/// the same name is skipped.
fn read_layouts(files: &Files, app: &str, warnings: &mut Vec<String>) -> Vec<crate::SkinLayout> {
    let mut names = files.list("layouts/");
    names.retain(|n| n.ends_with(".toml"));
    names.sort();
    if app == "studio" && !names.is_empty() {
        warnings.push("layouts/: openDJ Studio has no skin layouts; skipped".into());
        return Vec::new();
    }
    let mut out: Vec<crate::SkinLayout> = Vec::new();
    for file in names {
        let text = match files.read(&file) {
            Ok(t) => t,
            Err(e) => {
                warnings.push(e);
                continue;
            }
        };
        match crate::parse_layout(&file, &text) {
            Ok((l, w)) => {
                warnings.extend(w);
                if out.iter().any(|o| o.name == l.name) {
                    warnings.push(format!(
                        "{file}: another layout is already named \"{}\"; skipped",
                        l.name
                    ));
                } else {
                    out.push(l);
                }
            }
            Err(e) => warnings.push(e),
        }
    }
    out
}

fn read_faces(files: &Files, app: &str, warnings: &mut Vec<String>) -> Vec<(String, Vec<u8>)> {
    let mut faces = Vec::new();
    let mut found: Vec<String> = ["knobs/", "faders/", "jog/"]
        .iter()
        .flat_map(|d| files.list(d))
        .collect();
    found.sort();
    for file in found {
        let Some((name, _)) = FACES.iter().find(|(_, f)| *f == file) else {
            let names: Vec<&str> = FACES.iter().map(|(_, f)| *f).collect();
            warnings.push(format!(
                "{file}: not a control face openDJ draws ({})",
                names.join(", ")
            ));
            continue;
        };
        if app != "opendj" {
            warnings.push(format!(
                "{file}: openDJ Studio doesn't use control faces yet"
            ));
            continue;
        }
        let Ok(bytes) = files.bytes(&file) else {
            warnings.push(format!("{file}: can't be read"));
            continue;
        };
        match crate::check_svg(&bytes) {
            Ok(()) => faces.push((name.to_string(), bytes)),
            Err((line, why)) => warnings.push(located(
                &file,
                line,
                &format!("{why}; the built-in look stays"),
            )),
        }
    }
    faces
}

/// Whether a font licence lets a skin share its fonts: the SIL Open Font
/// Licence or Apache 2.0.
fn open_font_licence(text: &str) -> bool {
    let t = text.to_ascii_lowercase();
    t.contains("sil open font license") || t.contains("apache license")
}

/// A skin's `fonts/*.ttf` and `*.otf`, if their licence allows it: the
/// skin's `license` is OFL-1.1 or Apache-2.0, or a licence text beside them
/// (`fonts/*.txt`) is one of those.
fn read_fonts(files: &Files, license: &str, warnings: &mut Vec<String>) -> Vec<(String, Vec<u8>)> {
    let mut list = files.list("fonts/");
    list.sort();
    let is_font = |f: &str| {
        let f = f.to_ascii_lowercase();
        f.ends_with(".ttf") || f.ends_with(".otf")
    };
    if !list.iter().any(|f| is_font(f)) {
        return Vec::new();
    }
    let by_manifest = license.contains("OFL-1.1") || license.contains("Apache-2.0");
    let by_text = list
        .iter()
        .filter(|f| f.to_ascii_lowercase().ends_with(".txt"))
        .any(|f| files.read(f).is_ok_and(|t| open_font_licence(&t)));
    if !by_manifest && !by_text {
        warnings.push(
            "fonts/: no open font licence found (license = \"OFL-1.1\" or \"Apache-2.0\", \
             or the font's OFL.txt in fonts/); the built-in fonts stay"
                .into(),
        );
        return Vec::new();
    }
    let mut fonts = Vec::new();
    for file in list.into_iter().filter(|f| is_font(f)) {
        match files.size(&file) {
            Some(n) if n > MAX_FONT => warnings.push(format!(
                "{file}: {:.1} MB; keep a font under {} MB",
                n as f64 / 1024.0 / 1024.0,
                MAX_FONT / 1024 / 1024
            )),
            _ => match files.bytes(&file) {
                Ok(b) => fonts.push((file, b)),
                Err(e) => warnings.push(e),
            },
        }
    }
    fonts
}

impl Files {
    /// The files directly in a folder of the skin (`prefix` ends in `/`),
    /// as paths inside the skin.
    fn list(&self, prefix: &str) -> Vec<String> {
        match self {
            Files::Dir(d) => std::fs::read_dir(d.join(prefix))
                .into_iter()
                .flatten()
                .flatten()
                .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
                .filter_map(|e| e.file_name().into_string().ok())
                .map(|n| format!("{prefix}{n}"))
                .collect(),
            Files::Zip(m) => m
                .keys()
                .filter(|k| k.strip_prefix(prefix).is_some_and(|n| !n.contains('/')))
                .cloned()
                .collect(),
            Files::Embedded(f) => f
                .iter()
                .map(|(n, _)| *n)
                .filter(|k| k.strip_prefix(prefix).is_some_and(|n| !n.contains('/')))
                .map(str::to_string)
                .collect(),
        }
    }

    fn bytes(&self, name: &str) -> Result<Vec<u8>, String> {
        if !safe(name) {
            return Err(format!("{name}: not a path inside the skin"));
        }
        match self {
            Files::Dir(d) => std::fs::read(d.join(name)).map_err(|e| format!("{name}: {e}")),
            Files::Zip(m) => m
                .get(name)
                .cloned()
                .ok_or_else(|| format!("{name}: not in the skin")),
            Files::Embedded(f) => f
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, t)| t.to_vec())
                .ok_or_else(|| format!("{name}: not in the skin")),
        }
    }

    fn size(&self, name: &str) -> Option<u64> {
        if !safe(name) {
            return None;
        }
        match self {
            Files::Dir(d) => std::fs::metadata(d.join(name)).ok().map(|m| m.len()),
            Files::Zip(m) => m.get(name).map(|b| b.len() as u64),
            Files::Embedded(f) => f
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, t)| t.len() as u64),
        }
    }

    fn read(&self, name: &str) -> Result<String, String> {
        let bytes = self.bytes(name)?;
        String::from_utf8(bytes).map_err(|_| format!("{name}: not UTF-8 text"))
    }
}

/// `file:line: message`, or `file: message` with no line.
fn located(file: &str, line: usize, message: &str) -> String {
    if line > 0 {
        format!("{file}:{line}: {message}")
    } else {
        format!("{file}: {message}")
    }
}

/// A relative path that stays inside the skin.
fn safe(name: &str) -> bool {
    let p = Path::new(name);
    !name.is_empty()
        && p.is_relative()
        && !name.starts_with('/')
        && !name.starts_with('\\')
        && p.components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
}

fn read_zip(path: &Path) -> Result<Files, String> {
    let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > MAX_ZIP {
        return Err(format!("over {} MB", MAX_ZIP / 1024 / 1024));
    }
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    read_zip_from(file)
}

fn read_zip_from<R: std::io::Read + std::io::Seek>(file: R) -> Result<Files, String> {
    let mut zip = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
    let mut files = HashMap::new();
    let mut total = 0u64;
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).map_err(|e| e.to_string())?;
        if f.is_dir() {
            continue;
        }
        let name = f.name().map_err(|e| e.to_string())?.replace('\\', "/");
        if f.enclosed_name().is_none() || !safe(&name) {
            return Err(format!("{name}: a path outside the skin"));
        }
        total += f.size();
        if total > MAX_ZIP {
            return Err(format!("over {} MB unpacked", MAX_ZIP / 1024 / 1024));
        }
        let mut bytes = Vec::with_capacity(f.size() as usize);
        f.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
        files.insert(name, bytes);
    }
    // A zip of the skin's folder rather than of its contents: look inside.
    if !files.contains_key("skin.toml") {
        let tops: std::collections::BTreeSet<&str> = files
            .keys()
            .filter_map(|k| k.split_once('/').map(|(t, _)| t))
            .collect();
        if let [top] = tops.into_iter().collect::<Vec<_>>()[..] {
            let prefix = format!("{top}/");
            if files.contains_key(&format!("{prefix}skin.toml")) {
                files = files
                    .into_iter()
                    .filter_map(|(k, v)| k.strip_prefix(&prefix).map(|k| (k.to_string(), v)))
                    .collect();
            }
        }
    }
    Ok(Files::Zip(files))
}

/// Every skin in `dir` for `app` (`opendj` or `studio`), by name, and the
/// problems with what couldn't be read, each `file: message`.
pub fn scan(dir: &Path, app: &str) -> (Vec<Skin>, Vec<String>) {
    let (skins, problems, _) = scan_with(dir, app, &ScanCache::default());
    (skins, problems)
}

/// Skins already read, by path and change time ([`changed_at`]), so a
/// rescan reads again only the skins that changed.
#[derive(Clone, Default)]
pub struct ScanCache(HashMap<PathBuf, (Option<SystemTime>, Result<Skin, String>)>);

/// The newest change time under `p`: a zip, or a folder and the files one
/// and two levels down.
pub fn changed_at(p: &Path) -> Option<SystemTime> {
    let m = std::fs::metadata(p).ok()?;
    let mut t = m.modified().ok();
    if m.is_dir() {
        for e in std::fs::read_dir(p).into_iter().flatten().flatten() {
            t = t.max(e.metadata().ok().and_then(|m| m.modified().ok()));
            if e.path().is_dir() {
                for f in std::fs::read_dir(e.path()).into_iter().flatten().flatten() {
                    t = t.max(f.metadata().ok().and_then(|m| m.modified().ok()));
                }
            }
        }
    }
    t
}

/// [`scan`], reading only the entries whose change time differs from the
/// cache's; returns the cache for next time.
pub fn scan_with(dir: &Path, app: &str, cache: &ScanCache) -> (Vec<Skin>, Vec<String>, ScanCache) {
    let mut skins = Vec::new();
    let mut problems = Vec::new();
    let mut next = ScanCache::default();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return (skins, problems, next);
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for p in paths {
        let is_zip = p.extension().is_some_and(|e| e == EXTENSION);
        if !(is_zip || p.join("skin.toml").is_file()) {
            continue;
        }
        let file = p
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let time = changed_at(&p);
        let read = match cache.0.get(&p) {
            Some((t, r)) if *t == time && time.is_some() => r.clone(),
            _ => load(&p),
        };
        match &read {
            Ok(s) if s.app == app => skins.push(s.clone()),
            Ok(_) => {}
            Err(e) => problems.push(format!("{file}: {e}")),
        }
        next.0.insert(p, (time, read));
    }
    // One skin per id: the first by file name wins.
    let mut seen = std::collections::HashSet::new();
    skins.retain(|s| {
        let fresh = seen.insert(s.id.clone());
        if !fresh {
            problems.push(format!(
                "{}: another skin already has the id {}",
                s.source.display(),
                s.id
            ));
        }
        fresh
    });
    skins.sort_by_key(|s| s.name.to_lowercase());
    (skins, problems, next)
}

/// Reads a `.opendjskin` zip from memory (what opendj.app's gallery checks).
pub fn load_zip_bytes(bytes: &[u8]) -> Result<Skin, String> {
    if bytes.len() as u64 > MAX_ZIP {
        return Err(format!("over {} MB", MAX_ZIP / 1024 / 1024));
    }
    let files = read_zip_from(std::io::Cursor::new(bytes))?;
    load_files(&files, Path::new(""))
}

/// Reads a skin folder or `.opendjskin` zip.
pub fn load(path: &Path) -> Result<Skin, String> {
    let files = if path.is_dir() {
        Files::Dir(path.to_path_buf())
    } else {
        read_zip(path)?
    };
    load_files(&files, path)
}

fn load_files(files: &Files, path: &Path) -> Result<Skin, String> {
    let text = files.read("skin.toml")?;
    let doc: toml::Table = text.parse().map_err(|e: toml::de::Error| {
        let line = e
            .span()
            .map(|s| text[..s.start.min(text.len())].lines().count().max(1));
        located("skin.toml", line.unwrap_or(0), e.message())
    })?;
    let mut warnings = Vec::new();
    let text_of = |k: &str| doc.get(k).and_then(|v| v.as_str()).map(str::to_string);
    let need = |k: &str| text_of(k).ok_or_else(|| format!("skin.toml: no {k}"));
    let id = need("id")?;
    let name = need("name")?;
    let license = need("license")?;
    let api = doc
        .get("skin_api")
        .and_then(|v| v.as_integer())
        .ok_or("skin.toml: no skin_api")?;
    if api > SKIN_API {
        return Err(format!(
            "skin.toml: made for skin API {api}; this openDJ reads {SKIN_API}"
        ));
    }
    let app = text_of("app").unwrap_or_else(|| "opendj".into());
    if app != "opendj" && app != "studio" {
        warnings.push(located(
            "skin.toml",
            line_of(&text, None, "app"),
            &format!("app \"{app}\" is not opendj or studio"),
        ));
    }
    let pal = crate::palette(&app);
    let light = match text_of("base").as_deref() {
        None | Some("dark") => false,
        Some("light") => true,
        Some(other) => {
            warnings.push(located(
                "skin.toml",
                line_of(&text, None, "base"),
                &format!("base \"{other}\" is not dark or light; using dark"),
            ));
            false
        }
    };
    const KNOWN: [&str; 13] = [
        "fonts",
        "id",
        "name",
        "version",
        "author",
        "license",
        "skin_api",
        "app",
        "base",
        "schemes",
        "previews",
        "options",
        "description",
    ];
    for k in doc.keys().filter(|k| !KNOWN.contains(&k.as_str())) {
        warnings.push(located(
            "skin.toml",
            line_of(&text, None, k),
            &format!("unknown field {k}"),
        ));
    }
    let list = |k: &str| -> Vec<String> {
        doc.get(k)
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    };
    let mut schemes = Vec::new();
    for file in list("schemes") {
        match files.read(&file) {
            Ok(text) => match parse_scheme_in(&pal, &text, light) {
                Ok((s, _)) if s.light && !pal.light => warnings.push(located(
                    &file,
                    line_of(&text, None, "base"),
                    &format!(
                        "{}: openDJ Studio has no Light look yet; use base = \"dark\"",
                        s.name
                    ),
                )),
                Ok((s, w)) => {
                    warnings.extend(w.into_iter().map(|(l, m)| located(&file, l, &m)));
                    let line = line_of(&text, Some("colors"), "text").max(line_of(
                        &text,
                        Some("base-colors"),
                        "text",
                    ));
                    warnings.extend(
                        scheme_contrast(&pal, &s)
                            .into_iter()
                            .map(|m| located(&file, line, &format!("{}: {m}", s.name))),
                    );
                    schemes.push(s);
                }
                Err(e) => warnings.push(format!("{file}: {e}")),
            },
            Err(e) => warnings.push(e),
        }
    }
    if schemes.is_empty() {
        return Err("no scheme could be read".into());
    }
    // A skin covers both appearances; one with a single side shows it in
    // both (openDJ Studio is dark only).
    if pal.light {
        let dark = schemes.iter().any(|s| !s.light);
        let light = schemes.iter().any(|s| s.light);
        if !(dark && light) {
            let (has, lacks) = if dark {
                ("dark", "light")
            } else {
                ("light", "dark")
            };
            warnings.push(format!(
                "schemes: no {lacks} scheme, so the {has} one shows in Light and Dark; add one with base = \"{lacks}\""
            ));
        }
    }
    for p in list("previews") {
        match files.size(&p) {
            Some(n) if n > MAX_PREVIEW => warnings.push(format!(
                "{p}: preview is {:.1} MB; keep it under {} MB",
                n as f64 / 1024.0 / 1024.0,
                MAX_PREVIEW / 1024 / 1024
            )),
            Some(_) => {}
            None => warnings.push(located(
                "skin.toml",
                line_of(&text, None, "previews"),
                &format!("preview {p} is not in the skin"),
            )),
        }
    }
    let icons = read_icons(files, &app, &mut warnings);
    let faces = read_faces(files, &app, &mut warnings);
    let font_name = |k: &str| {
        doc.get("fonts")
            .and_then(|f| f.get(k))
            .and_then(|v| v.as_str())
            .map(str::to_string)
    };
    let (ui_font, number_font) = (font_name("ui"), font_name("numbers"));
    if let Some(t) = doc.get("fonts").and_then(|v| v.as_table()) {
        for k in t.keys().filter(|k| *k != "ui" && *k != "numbers") {
            warnings.push(located(
                "skin.toml",
                line_of(&text, Some("fonts"), k),
                &format!("unknown field {k} in [fonts] (ui, numbers)"),
            ));
        }
    }
    let fonts = read_fonts(files, &license, &mut warnings);
    if (ui_font.is_some() || number_font.is_some()) && fonts.is_empty() {
        warnings.push(located(
            "skin.toml",
            line_of(&text, None, "fonts"),
            "[fonts] names a font but the skin brings none openDJ can use",
        ));
    }
    let layouts = read_layouts(files, &app, &mut warnings);
    Ok(Skin {
        id,
        name,
        version: text_of("version").unwrap_or_default(),
        author: text_of("author").unwrap_or_default(),
        description: text_of("description").unwrap_or_default(),
        license,
        app,
        light,
        schemes,
        previews: list("previews"),
        source: path.to_path_buf(),
        icons,
        faces,
        fonts,
        ui_font,
        number_font,
        layouts,
        warnings,
        bundled: false,
    })
}

/// Reads a scheme file; `light` is the skin's base, used when the scheme
/// doesn't name its own. Returns the scheme and its warnings, each with the
/// line it's on (0 when it has none).
pub fn parse_scheme(text: &str, light: bool) -> Result<(Scheme, Vec<(usize, String)>), String> {
    parse_scheme_in(&crate::palette("opendj"), text, light)
}

/// [`parse_scheme`] against an app's tokens and base colours.
pub fn parse_scheme_in(
    pal: &crate::Palette,
    text: &str,
    light: bool,
) -> Result<(Scheme, Vec<(usize, String)>), String> {
    let doc: toml::Table = text.parse().map_err(|e: toml::de::Error| {
        let line = e
            .span()
            .map(|s| text[..s.start.min(text.len())].lines().count().max(1));
        match line {
            Some(l) => format!("line {l}: {}", e.message()),
            None => e.message().to_string(),
        }
    })?;
    let mut w: Vec<(usize, String)> = Vec::new();
    let at = |sec: Option<&str>, key: &str| line_of(text, sec, key);
    let name = doc
        .get("name")
        .and_then(|v| v.as_str())
        .ok_or("no name")?
        .to_string();
    let light = match doc.get("base").and_then(|v| v.as_str()) {
        None => light,
        Some("dark") => false,
        Some("light") => true,
        Some(other) => {
            w.push((
                at(None, "base"),
                format!("base \"{other}\" is not dark or light"),
            ));
            light
        }
    };
    let mut over = Overrides::default();
    let table = pal.table;
    for (k, v) in &doc {
        match k.as_str() {
            "name" | "base" | "appearance" | "description" => {}
            "base-colors" => {
                for (b, v) in v.as_table().into_iter().flatten() {
                    if !pal.bases.iter().any(|(n, _)| n == b) {
                        let msg = if BASES.iter().any(|(n, _)| n == b) {
                            format!("openDJ Studio doesn't use the base colour {b}")
                        } else {
                            format!("unknown base colour {b}")
                        };
                        w.push((at(Some("base-colors"), b), msg));
                        continue;
                    }
                    match v.as_str().and_then(parse_color) {
                        Some(c) => {
                            over.base.insert(b.clone(), c);
                        }
                        None => w.push((
                            at(Some("base-colors"), b),
                            format!("{b}: not a #rrggbb colour"),
                        )),
                    }
                }
            }
            "colors" => {
                for (n, v) in v.as_table().into_iter().flatten() {
                    let line = at(Some("colors"), n);
                    let n = if table.contains_key(n) {
                        n.clone()
                    } else if let Some(new) = renamed(n) {
                        w.push((line, format!("{n} is now called {new}")));
                        new.to_string()
                    } else {
                        w.push((line, format!("unknown token {n}")));
                        continue;
                    };
                    let Some(val) = v.as_str().and_then(parse_value) else {
                        w.push((line, format!("{n}: can't read the value")));
                        continue;
                    };
                    let refs: Vec<&str> = match &val {
                        Value::Token(a) | Value::Alpha(a, _) => vec![a.as_str()],
                        Value::Mix(a, b, _) => vec![a.as_str(), b.as_str()],
                        _ => vec![],
                    };
                    if let Some(bad) = refs
                        .iter()
                        .find(|r| **r != "accent" && !table.contains_key(**r))
                    {
                        w.push((line, format!("{n}: unknown token {bad}")));
                        continue;
                    }
                    over.colors.insert(n, val);
                }
            }
            "style" => {
                for (n, v) in v.as_table().into_iter().flatten() {
                    if !STYLE_NAMES.contains(&n.as_str()) {
                        w.push((at(Some("style"), n), format!("unknown style value {n}")));
                        continue;
                    }
                    match v.as_float().or(v.as_integer().map(|i| i as f64)) {
                        Some(f) => {
                            over.style.insert(n.clone(), f as f32);
                        }
                        None => w.push((at(Some("style"), n), format!("{n}: not a number"))),
                    }
                }
            }
            "waveform" => {
                for (n, v) in v.as_table().into_iter().flatten() {
                    let line = at(Some("waveform"), n);
                    if !WAVEFORM_BANDS.contains(&n.as_str()) {
                        w.push((
                            line,
                            format!("unknown waveform colour {n} (low, mid or high)"),
                        ));
                        continue;
                    }
                    match v.as_str().and_then(parse_color) {
                        Some(c) => {
                            over.waveform.insert(n.clone(), c);
                        }
                        None => w.push((line, format!("{n}: not a #rrggbb colour"))),
                    }
                }
            }
            other => w.push((at(None, other), format!("unknown field {other}"))),
        }
    }
    Ok((Scheme { name, light, over }, w))
}

/// The waveform band colours a scheme's `[waveform]` can set.
pub const WAVEFORM_BANDS: [&str; 3] = ["low", "mid", "high"];

fn hex(c: slint::Color) -> String {
    let s = format!("#{:02x}{:02x}{:02x}", c.red(), c.green(), c.blue());
    if c.alpha() == 255 {
        s
    } else {
        format!("{s}{:02x}", c.alpha())
    }
}

/// A scheme file holding every colour (in [`crate::NAMES`] order) and style
/// value (in [`STYLE_NAMES`] order) given: what Settings' Make a copy writes.
pub fn scheme_text(name: &str, light: bool, colors: &[slint::Color], style: &[f32]) -> String {
    let base = if light { "light" } else { "dark" };
    let mut out = String::from(
        "# Every colour and style value of the look this was copied from.\n\
         # Change any of them: openDJ shows the change when its window is next\n\
         # in front. Fewer lines are fine; what's left out keeps the built-in value.\n",
    );
    out.push_str(&format!(
        "name = \"{name}\"\nbase = \"{base}\"\n\n[colors]\n"
    ));
    for (n, c) in crate::NAMES.iter().zip(colors) {
        out.push_str(&format!("{n} = \"{}\"\n", hex(*c)));
    }
    out.push_str("\n[style]\n");
    for (n, v) in STYLE_NAMES.iter().zip(style) {
        out.push_str(&format!("{n} = {v}\n"));
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn scheme_waveform_colours() {
        let text =
            "name = \"W\"\n[waveform]\nlow = \"#0050e0\"\nhigh = \"#ffffff\"\ntop = \"#000000\"\n";
        let (sc, w) = crate::parse_scheme(text, false).unwrap();
        assert_eq!(sc.over.waveform.len(), 2);
        assert_eq!(
            sc.over.waveform["low"],
            slint::Color::from_rgb_u8(0x00, 0x50, 0xe0)
        );
        assert_eq!(w.len(), 1, "{w:?}");
        assert!(w[0].1.contains("top"));
    }

    #[test]
    fn a_copy_reads_back_as_the_same_look() {
        for light in [false, true] {
            let colors = crate::resolve(crate::builtin(), light, crate::LILAC);
            let style = crate::resolve_style(&Default::default());
            let text = scheme_text("Copy", light, &colors, &style);
            let (sc, warnings) = parse_scheme(&text, false).unwrap();
            assert!(warnings.is_empty(), "{warnings:?}");
            assert_eq!(sc.light, light);
            let again = crate::resolve_with(crate::builtin(), light, crate::LILAC, &sc.over);
            assert_eq!(again, colors);
            assert_eq!(crate::resolve_style(&sc.over.style), style);
        }
    }

    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("opendj-skin-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    const MANIFEST: &str = r#"
id = "test.midnight"
name = "Midnight"
version = "1.0.0"
license = "CC0-1.0"
skin_api = 1
base = "dark"
schemes = ["schemes/blue.toml"]
"#;

    const BLUE: &str = r##"
name = "Blue"
[base-colors]
panel = "#14161c"
accent = "#5aa0ff"
nope = "#000000"
[colors]
text = "#e8eaf0"
selection = "mix(panel, accent, 0.5)"
made-up = "#ffffff"
[style]
roundness = 0.5
"##;

    #[test]
    fn folder_skin() {
        let root = temp("folder");
        let d = root.join("midnight");
        std::fs::create_dir_all(d.join("schemes")).unwrap();
        std::fs::write(d.join("skin.toml"), MANIFEST).unwrap();
        std::fs::write(d.join("schemes/blue.toml"), BLUE).unwrap();
        std::fs::write(root.join("broken.opendjskin"), b"not a zip").unwrap();
        let (skins, problems) = scan(&root, "opendj");
        assert_eq!(skins.len(), 1);
        assert_eq!(problems.len(), 1, "{problems:?}");
        let s = &skins[0];
        assert_eq!(s.id, "test.midnight");
        let blue = s.scheme("Blue").unwrap();
        assert!(!blue.light);
        assert_eq!(blue.over.base.len(), 2);
        assert_eq!(blue.over.colors.len(), 2);
        assert_eq!(blue.over.style["roundness"], 0.5);
        assert_eq!(s.warnings.len(), 3, "{:?}", s.warnings);
        assert!(s.warnings[2].starts_with("schemes: no light scheme"));
        assert!(scan(&root, "studio").0.is_empty());
    }

    #[test]
    fn rescan_reads_only_changed_skins() {
        let root = temp("rescan");
        let d = root.join("midnight");
        std::fs::create_dir_all(d.join("schemes")).unwrap();
        std::fs::write(d.join("skin.toml"), MANIFEST).unwrap();
        std::fs::write(d.join("schemes/blue.toml"), BLUE).unwrap();
        let (skins, _, mut cache) = scan_with(&root, "opendj", &ScanCache::default());
        assert_eq!(skins.len(), 1);
        // Unchanged: the cached read is used, not the files.
        cache.0.get_mut(&d).unwrap().1 = Err("from cache".into());
        let (skins, problems, cache) = scan_with(&root, "opendj", &cache);
        assert!(skins.is_empty());
        assert_eq!(problems, ["midnight: from cache"]);
        // A newer file in the skin: read again.
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
        let f = std::fs::File::options()
            .write(true)
            .open(d.join("schemes/blue.toml"))
            .unwrap();
        f.set_modified(later).unwrap();
        let (skins, problems, cache) = scan_with(&root, "opendj", &cache);
        assert_eq!(skins.len(), 1, "{problems:?}");
        // Removed skins leave the cache.
        std::fs::remove_dir_all(&d).unwrap();
        let (skins, _, cache) = scan_with(&root, "opendj", &cache);
        assert!(skins.is_empty() && cache.0.is_empty());
    }

    #[test]
    fn zip_skin() {
        let root = temp("zip");
        let path = root.join("midnight.opendjskin");
        let f = std::fs::File::create(&path).unwrap();
        let mut z = zip::ZipWriter::new(f);
        let opts = zip::write::SimpleFileOptions::default();
        use std::io::Write;
        z.start_file("Midnight/skin.toml", opts).unwrap();
        z.write_all(MANIFEST.as_bytes()).unwrap();
        z.start_file("Midnight/schemes/blue.toml", opts).unwrap();
        z.write_all(BLUE.as_bytes()).unwrap();
        z.finish().unwrap();
        let s = load(&path).unwrap();
        assert_eq!(s.name, "Midnight");
        assert_eq!(s.schemes[0].name, "Blue");
    }

    #[test]
    fn skin_icons() {
        let play = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M6 4l14 8-14 8z" fill="#fff"/></svg>"##;
        let check = |files: &[(&str, &[u8])], zipped: bool| {
            let root = temp(if zipped { "icons-zip" } else { "icons-dir" });
            let path = if zipped {
                let path = root.join("midnight.opendjskin");
                let mut z = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
                let opts = zip::write::SimpleFileOptions::default();
                use std::io::Write;
                for (n, b) in files {
                    z.start_file(*n, opts).unwrap();
                    z.write_all(b).unwrap();
                }
                z.finish().unwrap();
                path
            } else {
                for (n, b) in files {
                    let p = root.join(n);
                    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
                    std::fs::write(p, b).unwrap();
                }
                root
            };
            let s = load(&path).unwrap();
            let names: Vec<&str> = s.icons.iter().map(|(n, _)| n.as_str()).collect();
            assert_eq!(names, ["play"]);
            let w = s.warnings.join("\n");
            assert!(
                w.contains("icons/close.svg:1: <script> is not allowed"),
                "{w}"
            );
            assert!(
                w.contains("icons/rocket.svg: no built-in icon is called rocket"),
                "{w}"
            );
            let faces: Vec<&str> = s.faces.iter().map(|(n, _)| n.as_str()).collect();
            assert_eq!(faces, ["knob"]);
            assert!(
                w.contains("faders/cap.svg:1: <script> is not allowed"),
                "{w}"
            );
            assert!(w.contains("jog/wheel.svg: not a control face"), "{w}");
        };
        let files: [(&str, &[u8]); 9] = [
            ("skin.toml", MANIFEST.as_bytes()),
            ("schemes/blue.toml", BLUE.as_bytes()),
            ("icons/play.svg", play.as_bytes()),
            ("icons/close.svg", b"<svg><script>x</script></svg>"),
            ("icons/rocket.svg", play.as_bytes()),
            ("icons/notes.txt", b"not an icon"),
            ("knobs/face.svg", play.as_bytes()),
            ("faders/cap.svg", b"<svg><script>x</script></svg>"),
            ("jog/wheel.svg", play.as_bytes()),
        ];
        check(&files, false);
        check(&files, true);
    }

    #[test]
    fn skin_fonts() {
        let font = b"not checked here: the app reads the font";
        let skin = |license: &str, extra: &[(&str, &[u8])]| {
            let root = temp(&format!("fonts-{}", extra.len()));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(root.join("schemes")).unwrap();
            std::fs::create_dir_all(root.join("fonts")).unwrap();
            let manifest = MANIFEST.replace("CC0-1.0", license)
                + "[fonts]\nui = \"Chivo\"\nnumbers = \"Chivo Mono\"\nheadings = \"X\"\n";
            std::fs::write(root.join("skin.toml"), manifest).unwrap();
            std::fs::write(root.join("schemes/blue.toml"), BLUE).unwrap();
            std::fs::write(root.join("fonts/Chivo-Regular.ttf"), font).unwrap();
            for (n, b) in extra {
                std::fs::write(root.join(n), b).unwrap();
            }
            load(&root).unwrap()
        };
        // An open licence in the manifest.
        let s = skin("OFL-1.1", &[]);
        assert_eq!(s.ui_font.as_deref(), Some("Chivo"));
        assert_eq!(s.number_font.as_deref(), Some("Chivo Mono"));
        assert_eq!(s.fonts.len(), 1);
        assert!(s
            .warnings
            .iter()
            .any(|w| w.contains("unknown field headings")));
        // Another licence and no licence text: no fonts.
        let s = skin("CC-BY-4.0", &[("fonts/notes.txt", b"hello")]);
        assert!(s.fonts.is_empty());
        assert!(s
            .warnings
            .iter()
            .any(|w| w.contains("no open font licence")));
        // The font's own OFL text beside it.
        let ofl: &[u8] = b"Copyright ...\nSIL OPEN FONT LICENSE Version 1.1\n";
        let s = skin(
            "CC-BY-4.0",
            &[("fonts/notes.txt", b"hi"), ("fonts/OFL.txt", ofl)],
        );
        assert_eq!(s.fonts.len(), 1);
    }

    #[test]
    fn unsafe_paths() {
        assert!(!safe("../x"));
        assert!(!safe("/etc/passwd"));
        assert!(!safe("a/../../b"));
        assert!(safe("schemes/a.toml"));
    }

    #[test]
    fn newer_api_refused() {
        let root = temp("api");
        std::fs::write(
            root.join("skin.toml"),
            MANIFEST.replace("skin_api = 1", "skin_api = 2"),
        )
        .unwrap();
        assert!(load(&root).unwrap_err().contains("skin API 2"));
    }

    #[test]
    fn chips_say_what_a_skin_brings() {
        let all = bundled();
        let by = |id: &str| all.iter().find(|s| s.id == id).unwrap().chips();
        assert_eq!(by("opendj.ember"), ["Colors", "Dark + Light"]);
        let circuit = by("opendj.circuit");
        assert_eq!(circuit[0], "Full skin");
        for c in [
            "Dark + Light",
            "Icons",
            "Font",
            "Knob faces",
            "2-Deck layout",
        ] {
            assert!(circuit.iter().any(|x| x == c), "{c} missing: {circuit:?}");
        }
    }
}
