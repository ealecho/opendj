//! Serato's older library files, which Serato DJ 4 and 5 still write on
//! quit for other apps: the fallback when `master.sqlite` can't be read.
//! Each `_Serato_` folder (in the Music folder, and at the root of each
//! music drive) holds:
//!
//! - `database V2`: the tracks on that drive.
//! - `Subcrates/*.crate`: one file per crate; `%%` in its name nests it
//!   (`House%%Deep.crate` is Deep inside House).
//! - `neworder.pref`: the crates' order, one `[crate]<name>` line each.
//!
//! The two binary files are runs of entries: a 4-letter tag, a big-endian
//! u32 length and the value, whose type the tag's first letter gives: `o`
//! a nested run, `t` and `p` UTF-16BE text, `u` a u32, `s` a u16, `b` a
//! byte. A track (`otrk`) in `database V2` has `pfil` (its path from the
//! drive's root, without the leading `/`), `tsng` (title), `tart`, `talb`,
//! `tgen`, `tkey`, `tbpm`, `tlen` ("03:36.00"), `tcom`, `tgrp`, `tlbl`,
//! `tcmp`, `ttyr`, `trmx`, `utkn`, `uadd` (added, Unix time), `utpc`
//! (plays), `ulbl` (colour, as stored in the tags), `bbgl` (grid lock) and
//! `bmis` (missing). A crate's `otrk` holds `ptrk`, the path. Layout as
//! serato-tools (MIT) documents it, checked on a real Serato 5.1 export.
//! History isn't in these files from Serato 4 on.

use std::path::{Path, PathBuf};

use opendj_engine::import::{ImportedEntry, ImportedList, ImportedListKind};

use super::library::{self, Asset};
use crate::ImportedLibrary;

/// One entry's value.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    List(Vec<(String, Value)>),
    Text(String),
    Number(u32),
    Raw(Vec<u8>),
}

impl Value {
    fn text(&self) -> &str {
        match self {
            Value::Text(t) => t,
            _ => "",
        }
    }

    fn number(&self) -> Option<u32> {
        match self {
            Value::Number(n) => Some(*n),
            _ => None,
        }
    }
}

/// The entries in `b`, stopping at the first that doesn't fit.
pub fn parse(mut b: &[u8]) -> Vec<(String, Value)> {
    let mut out = Vec::new();
    while b.len() >= 8 {
        let tag = String::from_utf8_lossy(&b[..4]).into_owned();
        let len = u32::from_be_bytes([b[4], b[5], b[6], b[7]]) as usize;
        let Some(data) = b.get(8..8 + len) else {
            break;
        };
        let value = match tag.as_bytes()[0] {
            _ if tag == "vrsn" => Value::Text(utf16(data)),
            b'o' | b'r' => Value::List(parse(data)),
            b't' | b'p' => Value::Text(utf16(data)),
            b'u' if len == 4 => {
                Value::Number(u32::from_be_bytes([data[0], data[1], data[2], data[3]]))
            }
            b's' if len == 2 => Value::Number(u32::from(u16::from_be_bytes([data[0], data[1]]))),
            b'b' if len == 1 => Value::Number(u32::from(data[0])),
            _ => Value::Raw(data.to_vec()),
        };
        out.push((tag, value));
        b = &b[8 + len..];
    }
    out
}

fn utf16(b: &[u8]) -> String {
    let units: Vec<u16> = b
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_be_bytes(*c))
        .collect();
    String::from_utf16_lossy(&units)
}

/// The `_Serato_` folders to read: `main` first, then each mounted
/// drive's.
pub fn folders(main: &Path) -> Vec<PathBuf> {
    let mut out = vec![main.to_path_buf()];
    if let Ok(dir) = std::fs::read_dir("/Volumes") {
        for d in dir.flatten() {
            let s = d.path().join("_Serato_");
            if s.join("database V2").is_file() && !out.contains(&s) {
                out.push(s);
            }
        }
    }
    out
}

/// The drive a `_Serato_` folder's paths start from: the boot drive for
/// the one in a home folder, else the folder it sits in.
fn drive_root(serato: &Path) -> PathBuf {
    match serato.parent() {
        Some(p) if serato.starts_with("/Volumes") => p.to_path_buf(),
        _ => PathBuf::from("/"),
    }
}

/// `tlen`, "03:36.00" or "1:02:03.5", in milliseconds.
fn length_ms(text: &str) -> i64 {
    text.split(':')
        .try_fold(0.0, |acc, part| {
            part.trim().parse::<f64>().ok().map(|v| acc * 60.0 + v)
        })
        .map_or(0, |s| (s * 1000.0).round() as i64)
}

fn asset(fields: &[(String, Value)]) -> Option<Asset> {
    let get = |tag: &str| fields.iter().find(|(t, _)| t == tag).map(|(_, v)| v);
    let text = |tag: &str| get(tag).map(|v| v.text().to_string()).unwrap_or_default();
    let number = |tag: &str| get(tag).and_then(Value::number);
    if number("bmis") == Some(1) {
        return None;
    }
    let path = text("pfil");
    if path.is_empty() {
        return None;
    }
    Some(Asset {
        portable_id: path,
        artist: text("tart"),
        title: text("tsng"),
        album: text("talb"),
        genre: text("tgen"),
        key: text("tkey"),
        bpm: text("tbpm").trim().parse().unwrap_or(0.0),
        length_ms: length_ms(&text("tlen")),
        color: number("ulbl").map(i64::from),
        rating: 0.0,
        comment: text("tcom"),
        grouping: text("tgrp"),
        label: text("tlbl"),
        composer: text("tcmp"),
        remixer: text("trmx"),
        year: text("ttyr"),
        track_number: number("utkn").map(|n| n.to_string()).unwrap_or_default(),
        added: number("uadd").map_or(0, i64::from),
        play_count: number("utpc").map_or(0, i64::from),
        locked: number("bbgl") == Some(1),
    })
}

/// A crate in a `_Serato_` folder: where it sits and its tracks' paths.
struct Crate {
    folders: Vec<String>,
    name: String,
    paths: Vec<PathBuf>,
}

/// The crates in `serato`, in `neworder.pref`'s order, then the rest by
/// name.
fn crates(serato: &Path) -> Vec<Crate> {
    let root = drive_root(serato);
    let Ok(dir) = std::fs::read_dir(serato.join("Subcrates")) else {
        return Vec::new();
    };
    let mut names: Vec<String> = dir
        .flatten()
        .filter_map(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            n.strip_suffix(".crate").map(str::to_string)
        })
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    let order: Vec<String> = std::fs::read(serato.join("neworder.pref"))
        .map(|b| utf16(&b))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.strip_prefix("[crate]").map(str::to_string))
        .collect();
    names.sort_by_key(|n| order.iter().position(|o| o == n).unwrap_or(usize::MAX));
    names
        .into_iter()
        .filter_map(|n| {
            let data = std::fs::read(serato.join("Subcrates").join(format!("{n}.crate"))).ok()?;
            let paths = parse(&data)
                .into_iter()
                .filter_map(|(tag, v)| match (tag.as_str(), v) {
                    ("otrk", Value::List(f)) => f
                        .iter()
                        .find(|(t, _)| t == "ptrk")
                        .map(|(_, p)| root.join(p.text().trim_start_matches('/'))),
                    _ => None,
                })
                .collect();
            let mut parts: Vec<String> = n.split("%%").map(str::to_string).collect();
            let name = parts.pop().unwrap_or_default();
            Some(Crate {
                folders: parts,
                name,
                paths,
            })
        })
        .collect()
}

/// The tracks in each folder of `serato` and their crates.
fn tracks(serato: &Path) -> Vec<(Asset, PathBuf)> {
    let root = drive_root(serato);
    let Ok(data) = std::fs::read(serato.join("database V2")) else {
        return Vec::new();
    };
    parse(&data)
        .into_iter()
        .filter_map(|(tag, v)| match (tag.as_str(), v) {
            ("otrk", Value::List(f)) => asset(&f),
            _ => None,
        })
        .map(|a| {
            let file = root.join(a.portable_id.trim_start_matches('/'));
            (a, file)
        })
        .collect()
}

/// What [`read`] would bring in, as a line for the DJ.
pub fn preview(serato: &[PathBuf]) -> Result<String, String> {
    let tracks: usize = serato.iter().map(|s| tracks(s).len()).sum();
    let crates: usize = serato.iter().map(|s| crates(s).len()).sum();
    if tracks == 0 && crates == 0 {
        return Err("can't read Serato's library".into());
    }
    let n = |count: usize, one: &str, many: &str| {
        format!("{count} {}", if count == 1 { one } else { many })
    };
    Ok(format!(
        "{} and {}, from Serato's older library files, so without History.",
        n(tracks, "track", "tracks"),
        n(crates, "crate", "crates"),
    ))
}

/// The tracks in the `serato` folders whose files `exists` says are here,
/// and their crates when `groups` has crates.
pub fn read(
    serato: &[PathBuf],
    groups: &[&str],
    exists: impl Fn(&Path) -> bool,
) -> Result<ImportedLibrary, String> {
    if !serato.iter().any(|s| s.join("database V2").is_file()) {
        return Err("can't read Serato's library: no database V2".into());
    }
    let mut out = ImportedLibrary {
        tracks: Vec::new(),
        lists: Vec::new(),
    };
    for s in serato {
        for (a, file) in tracks(s) {
            if exists(&file) {
                out.tracks.push(library::track(&a, file));
            }
        }
        if groups.contains(&library::CRATES) {
            for c in crates(s) {
                out.lists.push(ImportedList {
                    folders: c.folders,
                    name: c.name,
                    kind: ImportedListKind::List,
                    entries: c
                        .paths
                        .into_iter()
                        .map(|p| ImportedEntry {
                            path: p,
                            played_at: None,
                            streamed: None,
                        })
                        .collect(),
                });
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(tag: &str, value: &[u8]) -> Vec<u8> {
        let mut b = tag.as_bytes().to_vec();
        b.extend_from_slice(&(value.len() as u32).to_be_bytes());
        b.extend_from_slice(value);
        b
    }

    fn text(s: &str) -> Vec<u8> {
        s.encode_utf16().flat_map(u16::to_be_bytes).collect()
    }

    fn folder(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("opendj-serato-v2-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Subcrates")).unwrap();
        dir
    }

    #[test]
    fn reads_tracks_and_crates() {
        let dir = folder("read");
        let track = |path: &str, title: &str, extra: Vec<u8>| {
            let mut t = [
                entry("ttyp", &text("mp3")),
                entry("pfil", &text(path)),
                entry("tsng", &text(title)),
                entry("tart", &text("DJ A")),
                entry("tbpm", &text("124.00")),
                entry("tlen", &text("05:01.50")),
                entry("tkey", &text("Am")),
                entry("uadd", &1_700_000_000u32.to_be_bytes()),
                entry("utpc", &3u32.to_be_bytes()),
                entry("bbgl", &[1]),
            ]
            .concat();
            t.extend(extra);
            entry("otrk", &t)
        };
        let db = [
            entry("vrsn", &text("2.0/Serato Scratch LIVE Database")),
            track(
                "Users/dj/Music/a.mp3",
                "Drop It",
                entry("ulbl", &0xFF99FFu32.to_be_bytes()),
            ),
            track("Users/dj/Music/b.mp3", "Second", Vec::new()),
            track("Users/dj/Music/gone.mp3", "Gone", entry("bmis", &[1])),
        ]
        .concat();
        std::fs::write(dir.join("database V2"), db).unwrap();
        let crate_file = |paths: &[&str]| {
            let mut b = entry("vrsn", &text("1.0/Serato ScratchLive Crate"));
            for p in paths {
                b.extend(entry("otrk", &entry("ptrk", &text(p))));
            }
            b
        };
        std::fs::write(
            dir.join("Subcrates/House.crate"),
            crate_file(&["Users/dj/Music/a.mp3"]),
        )
        .unwrap();
        std::fs::write(
            dir.join("Subcrates/House%%Deep.crate"),
            crate_file(&["Users/dj/Music/b.mp3", "Users/dj/Music/a.mp3"]),
        )
        .unwrap();
        std::fs::write(dir.join("Subcrates/Alpha.crate"), crate_file(&[])).unwrap();
        let order: Vec<u8> =
            text("[begin record]\n[crate]House\n[crate]House%%Deep\n[end record]\n");
        std::fs::write(dir.join("neworder.pref"), order).unwrap();

        let dirs = [dir.clone()];
        let preview = preview(&dirs).unwrap();
        let lib = read(&dirs, &[library::CRATES], |p| p.starts_with("/Users/dj")).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();

        assert_eq!(
            preview,
            "2 tracks and 3 crates, from Serato's older library files, so without History."
        );
        let titles: Vec<&str> = lib.tracks.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(titles, ["Drop It", "Second"]);
        let t = &lib.tracks[0];
        assert_eq!((t.bpm, t.duration, t.key.as_str()), (124.0, 301.5, "Am"));
        assert_eq!(t.info.color, Some(0x993399));
        assert_eq!(t.info.play_count, 3);
        assert_eq!(t.info.added, 1_700_000_000);
        assert_eq!(lib.tracks[1].info.color, None);

        let lists: Vec<(Vec<String>, &str, Vec<PathBuf>)> = lib
            .lists
            .iter()
            .map(|l| {
                (
                    l.folders.clone(),
                    l.name.as_str(),
                    l.entries.iter().map(|e| e.path.clone()).collect(),
                )
            })
            .collect();
        assert_eq!(
            lists,
            [
                (
                    vec![],
                    "House",
                    vec![PathBuf::from("/Users/dj/Music/a.mp3")]
                ),
                (
                    vec!["House".to_string()],
                    "Deep",
                    vec![
                        PathBuf::from("/Users/dj/Music/b.mp3"),
                        PathBuf::from("/Users/dj/Music/a.mp3")
                    ]
                ),
                (vec![], "Alpha", vec![]),
            ]
        );
    }

    #[test]
    fn lengths_and_roots() {
        assert_eq!(length_ms("03:36.00"), 216_000);
        assert_eq!(length_ms("1:02:03.5"), 3_723_500);
        assert_eq!(length_ms(""), 0);
        assert_eq!(
            drive_root(Path::new("/Volumes/Music/_Serato_")),
            PathBuf::from("/Volumes/Music")
        );
        assert_eq!(
            drive_root(Path::new("/Users/dj/Music/_Serato_")),
            PathBuf::from("/")
        );
    }

    #[test]
    fn says_when_there_is_nothing() {
        let dir = folder("none");
        let e = read(std::slice::from_ref(&dir), &[], |_| true).unwrap_err();
        assert!(preview(std::slice::from_ref(&dir)).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(e.starts_with("can't read Serato's library"));
    }

    /// Reads a real `_Serato_` folder: `OPENDJ_SERATO_V2=<folder> cargo
    /// test -p opendj-plugins serato_real_v2 -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn serato_real_v2() {
        let Some(dir) = std::env::var_os("OPENDJ_SERATO_V2") else {
            return;
        };
        let dirs = [PathBuf::from(dir)];
        println!("{}", preview(&dirs).unwrap());
        let lib = read(&dirs, &[library::CRATES], |_| true).unwrap();
        for t in lib.tracks.iter().take(3) {
            println!("{} - {} {} {}", t.artist, t.title, t.bpm, t.duration);
        }
        for l in &lib.lists {
            println!("{:?} / {}: {}", l.folders, l.name, l.entries.len());
        }
    }
}
