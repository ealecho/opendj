//! The Mac's library on the iPad, read from one of its backups.
//!
//! The desktop app backs its library up as an `.opendjbackup` zip with a
//! snapshot of `library.sqlite` in it (see the app's `backup.rs`), once a
//! day into a folder the DJ picks. With that folder on the SD card that
//! holds the music, or in iCloud Drive, the iPad finds the newest backup
//! inside the music folder it was given (or in its own Documents folder),
//! copies the library out of it, and reads it: the tracks' beat grids,
//! keys, hot cues, loops and phrases, and the DJ's crates, playlists and
//! smart lists. Nothing is written back: the Mac stays the library's home.
//!
//! Tracks are matched to the iPad's files by the end of their path, since
//! the card or iCloud folder sits somewhere else on each device: the
//! Mac's `/Volumes/Music/Collection/House/Song.mp3` is the iPad's
//! `<picked folder>/House/Song.mp3`.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use opendj_engine::{Source, Track};
use opendj_library::query::{Context, Indexed, Query};
use opendj_library::{Playlist, PlaylistKind};

/// A desktop backup's extension.
pub const EXTENSION: &str = "opendjbackup";
/// Automatic and Back up now backups start with this, then the date
/// ("2026-12-10 0915"), so their names sort oldest to newest.
const AUTO_PREFIX: &str = "openDJ backup ";
/// The library inside a backup.
const LIBRARY: &str = "library.sqlite";
/// How deep below the music folder backups are looked for.
const DEPTH: usize = 3;

/// The backup to read, if there is one.
#[derive(Debug, PartialEq)]
pub enum Found {
    None,
    /// The newest is still in iCloud: it has been asked for.
    InCloud(PathBuf),
    Here(PathBuf),
}

/// An iCloud placeholder's real file: `.b.opendjbackup.icloud` stands for
/// `b.opendjbackup`.
fn placeholder_for(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?.to_str()?;
    let real = name.strip_prefix('.')?.strip_suffix(".icloud")?;
    Some(path.with_file_name(real))
}

fn is_backup(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == EXTENSION)
}

/// The backups in `dirs` (and their folders, a few deep), each with
/// whether it is still in iCloud.
fn backups_in(dirs: &[&Path]) -> Vec<(PathBuf, bool)> {
    let mut out = Vec::new();
    let mut stack: Vec<(PathBuf, usize)> = dirs.iter().map(|d| (d.to_path_buf(), 0)).collect();
    while let Some((d, depth)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in entries.flatten() {
            let path = e.path();
            let Ok(kind) = e.file_type() else { continue };
            if let Some(real) = placeholder_for(&path).filter(|r| is_backup(r)) {
                out.push((real, true));
            } else if e.file_name().to_string_lossy().starts_with('.') {
                continue;
            } else if kind.is_dir() && depth < DEPTH {
                stack.push((path, depth + 1));
            } else if kind.is_file() && is_backup(&path) {
                let cloud = opendj_engine::scan::is_cloud_only(&path);
                out.push((path, cloud));
            }
        }
    }
    out
}

/// The newest backup in `dirs`: the dated ones go by the date in their
/// name (an iCloud placeholder's own time isn't the backup's), others by
/// when they were written.
pub fn find(dirs: &[&Path]) -> Found {
    let all = backups_in(dirs);
    let name = |p: &Path| {
        p.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    let newest = all
        .iter()
        .filter(|(p, _)| name(p).starts_with(AUTO_PREFIX))
        .max_by_key(|(p, _)| name(p))
        .or_else(|| {
            all.iter().max_by_key(|(p, _)| {
                std::fs::metadata(p)
                    .and_then(|m| m.modified())
                    .unwrap_or(std::time::UNIX_EPOCH)
            })
        });
    match newest {
        None => Found::None,
        Some((p, true)) => Found::InCloud(p.clone()),
        Some((p, false)) => Found::Here(p.clone()),
    }
}

/// Where the library copied out of a backup is kept, and the note of
/// which backup it came from.
fn copy_paths() -> Option<(PathBuf, PathBuf)> {
    let dir = opendj_engine::paths::config_base()?.join(opendj_engine::paths::app_folder_name());
    Some((
        dir.join("tablet-library.sqlite"),
        dir.join("tablet-library-from.txt"),
    ))
}

/// What identifies a backup file: its name, size and time.
fn stamp(backup: &Path) -> String {
    let meta = std::fs::metadata(backup).ok();
    let secs = meta
        .as_ref()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    format!(
        "{}\n{}\n{secs}",
        backup.display(),
        meta.map_or(0, |m| m.len())
    )
}

/// Copies the library out of `backup` to `to`, unless the copy there came
/// from this very backup (as `note` says).
pub fn unpack(backup: &Path, to: &Path, note: &Path) -> Result<(), String> {
    let stamp = stamp(backup);
    if to.is_file() && std::fs::read_to_string(note).is_ok_and(|s| s == stamp) {
        return Ok(());
    }
    let file = std::fs::File::open(backup).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
    let mut entry = zip
        .by_name(LIBRARY)
        .map_err(|_| "this backup has no library in it".to_string())?;
    if let Some(dir) = to.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let partial = to.with_extension("partial");
    let mut out = std::fs::File::create(&partial).map_err(|e| e.to_string())?;
    let mut buf = Vec::new();
    entry.read_to_end(&mut buf).map_err(|e| e.to_string())?;
    std::io::Write::write_all(&mut out, &buf).map_err(|e| e.to_string())?;
    drop(out);
    // The old copy's WAL files would be read with the new database.
    for ext in ["sqlite-wal", "sqlite-shm"] {
        let _ = std::fs::remove_file(to.with_extension(ext));
    }
    std::fs::rename(&partial, to).map_err(|e| e.to_string())?;
    let _ = std::fs::write(note, stamp);
    Ok(())
}

/// The Mac's library: its tracks (with the Mac's paths), lists and what
/// is in each.
#[derive(Default)]
pub struct Shared {
    pub tracks: Vec<Track>,
    pub lists: Vec<Playlist>,
    /// Each list's tracks, as indices into `tracks`, in the list's order.
    pub members: HashMap<i64, Vec<usize>>,
    /// The backup's name, for the status line.
    pub from: String,
}

impl Shared {
    /// Reads the library at `db`, copied out of backup `from`.
    pub fn read(db: &Path, from: &Path) -> Result<Self, String> {
        let lib = opendj_library::Library::open(db).map_err(|e| e.to_string())?;
        let tracks = lib.all_tracks(|_| true).map_err(|e| e.to_string())?;
        let index: HashMap<usize, usize> =
            tracks.iter().enumerate().map(|(i, t)| (t.id, i)).collect();
        let lists = lib.playlists().map_err(|e| e.to_string())?;
        let mut members = HashMap::new();
        for p in &lists {
            if matches!(p.kind, PlaylistKind::List | PlaylistKind::Crate) {
                let ids = lib.playlist_tracks(p.id).map_err(|e| e.to_string())?;
                members.insert(
                    p.id,
                    ids.iter().filter_map(|id| index.get(id).copied()).collect(),
                );
            }
        }
        let from = from
            .file_stem()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        Ok(Self {
            tracks,
            lists,
            members,
            from,
        })
    }

    /// Finds the newest backup in `dirs`, copies its library out when it
    /// is new, and reads it. None when there is no backup here yet (one in
    /// iCloud is asked for).
    pub fn load(dirs: &[&Path]) -> Result<Option<Self>, String> {
        let backup = match find(dirs) {
            Found::None => return Ok(None),
            Found::InCloud(p) => {
                crate::folder::download(&p);
                return Err("Your Mac's library backup is downloading from iCloud".into());
            }
            Found::Here(p) => p,
        };
        let (db, note) = copy_paths().ok_or("no folder for the library")?;
        unpack(&backup, &db, &note)?;
        Self::read(&db, &backup).map(Some)
    }

    /// Which of `files` (the iPad's) is each library track's: by the
    /// longest end of its path that one of them has, where a file name
    /// alone counts only when no other file has it. Then the tracks left
    /// are looked for where the matched ones say each Mac folder is on the
    /// iPad: the card's `Collection` may be iCloud's `DB`, and a song in
    /// two folders is then still told apart. Returns, per file, the
    /// track's index.
    pub fn matches(&self, files: &[PathBuf]) -> HashMap<usize, usize> {
        let ends: Vec<Vec<String>> = files.iter().map(|f| parts(f)).collect();
        // Every end of every file path ("House/Song.mp3", "Song.mp3"),
        // with the file it ends; None when two files end the same way.
        let mut by_end: HashMap<&[String], Option<usize>> = HashMap::new();
        for (i, p) in ends.iter().enumerate() {
            for k in 0..p.len() {
                by_end
                    .entry(&p[k..])
                    .and_modify(|v| *v = None)
                    .or_insert(Some(i));
            }
        }
        let paths: Vec<Option<Vec<String>>> = self
            .tracks
            .iter()
            .map(|t| match &t.source {
                Source::File(path) => Some(parts(path)),
                _ => None,
            })
            .collect();
        let mut found: HashMap<usize, usize> = HashMap::new();
        // How often each Mac folder turned out to be each iPad folder.
        let mut moves: HashMap<(&[String], &[String]), usize> = HashMap::new();
        for (t, p) in paths.iter().enumerate() {
            let Some(p) = p else { continue };
            let hit = (0..p.len()).find_map(|k| Some((k, by_end.get(&p[k..]).copied().flatten()?)));
            if let Some((k, file)) = hit {
                if found.contains_key(&file) {
                    continue;
                }
                found.insert(file, t);
                let f = &ends[file];
                let same = p.len() - k;
                // Only a match that names a folder says where folders went.
                if same >= 2 {
                    *moves.entry((&p[..k], &f[..f.len() - same])).or_default() += 1;
                }
            }
        }
        let mut best: HashMap<&[String], (&[String], usize)> = HashMap::new();
        for ((mac, ipad), n) in moves {
            let e = best.entry(mac).or_insert((ipad, 0));
            if n > e.1 {
                *e = (ipad, n);
            }
        }
        let exact: HashMap<&[String], usize> = ends
            .iter()
            .enumerate()
            .map(|(i, p)| (p.as_slice(), i))
            .collect();
        let taken: std::collections::HashSet<usize> = found.values().copied().collect();
        for (t, p) in paths.iter().enumerate() {
            let Some(p) = p else { continue };
            if taken.contains(&t) {
                continue;
            }
            let file = (1..p.len()).rev().find_map(|k| {
                let (ipad, _) = best.get(&p[..k])?;
                let mut want = ipad.to_vec();
                want.extend_from_slice(&p[k..]);
                exact.get(want.as_slice()).copied()
            });
            if let Some(file) = file {
                found.entry(file).or_insert(t);
            }
        }
        found
    }

    /// The tracks a smart list finds, as indices into `tracks`.
    pub fn smart(&self, list: &Playlist) -> Vec<usize> {
        let query = Query::parse(list.query.as_deref().unwrap_or(""));
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        let cx = Context {
            now,
            ..Default::default()
        };
        let mut found: Vec<usize> = self
            .tracks
            .iter()
            .enumerate()
            .filter(|(_, t)| query.matches(t, &Indexed::new(t), &cx))
            .map(|(i, _)| i)
            .collect();
        if let Some(limit) = list.limit {
            limit.apply(&mut found, |i| &self.tracks[i]);
        }
        found
    }
}

/// A path's parts, folded for matching: iPadOS and macOS both ignore case.
fn parts(path: &Path) -> Vec<String> {
    path.components()
        .filter_map(|c| match c {
            std::path::Component::Normal(s) => Some(s.to_string_lossy().to_lowercase()),
            _ => None,
        })
        .collect()
}

/// `track` as the iPad plays it: the Mac's details, the iPad's file.
pub fn on_ipad(track: &Track, id: usize, file: &Path) -> Track {
    Track {
        id,
        source: Source::File(file.to_path_buf()),
        ..track.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "opendj-tablet-shared-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn track(path: &str) -> Track {
        opendj_engine::scan::read_track(0, Path::new(path))
    }

    #[test]
    fn tracks_match_by_the_end_of_their_path() {
        let shared = Shared {
            tracks: vec![
                track("/Volumes/Music/Collection/House/Song.mp3"),
                track("/Volumes/Music/Collection/Techno/Song.mp3"),
                track("/Volumes/Music/Collection/Inbox/Only Here.flac"),
                track("/Volumes/Music/Collection/Gone.mp3"),
            ],
            ..Default::default()
        };
        let files: Vec<PathBuf> = [
            "/private/var/mobile/DB/House/Song.mp3",
            "/private/var/mobile/DB/Techno/song.MP3",
            "/private/var/mobile/DB/Elsewhere/Only Here.flac",
            "/private/var/mobile/DB/New.mp3",
        ]
        .iter()
        .map(PathBuf::from)
        .collect();
        let m = shared.matches(&files);
        assert_eq!(m.get(&0), Some(&0));
        // Case doesn't count, as on the Mac and iPad.
        assert_eq!(m.get(&1), Some(&1));
        // Moved to another folder, but its name is the only one.
        assert_eq!(m.get(&2), Some(&2));
        assert_eq!(m.get(&3), None);
        assert_eq!(m.len(), 3);
    }

    #[test]
    fn a_renamed_top_folder_still_tells_same_names_apart() {
        // The SD card's Collection is iCloud's DB on the iPad.
        let shared = Shared {
            tracks: vec![
                track("/Volumes/Music/Collection/Song.mp3"),
                track("/Volumes/Music/Collection/Warm up/Song.mp3"),
                track("/Volumes/Music/Collection/House/Other.mp3"),
            ],
            ..Default::default()
        };
        let files: Vec<PathBuf> = [
            "/iCloud/DB/Song.mp3",
            "/iCloud/DB/Warm up/Song.mp3",
            "/iCloud/DB/House/Other.mp3",
        ]
        .iter()
        .map(PathBuf::from)
        .collect();
        let m = shared.matches(&files);
        assert_eq!(m.get(&0), Some(&0));
        assert_eq!(m.get(&1), Some(&1));
        assert_eq!(m.get(&2), Some(&2));
    }

    #[test]
    fn a_shared_name_alone_matches_nothing() {
        let shared = Shared {
            tracks: vec![track("/Mac/Other/Song.mp3")],
            ..Default::default()
        };
        let files = vec![
            PathBuf::from("/a/House/Song.mp3"),
            PathBuf::from("/a/Techno/Song.mp3"),
        ];
        assert!(shared.matches(&files).is_empty());
    }

    #[test]
    fn the_newest_dated_backup_wins_and_icloud_ones_are_asked_for() {
        let dir = temp("find");
        assert_eq!(find(&[&dir]), Found::None);
        let sub = dir.join("openDJ Backups");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(sub.join("openDJ backup 2026-12-09 0900.opendjbackup"), "x").unwrap();
        std::fs::write(sub.join("openDJ backup 2026-12-10 0900.opendjbackup"), "x").unwrap();
        assert_eq!(
            find(&[&dir]),
            Found::Here(sub.join("openDJ backup 2026-12-10 0900.opendjbackup"))
        );
        std::fs::write(
            sub.join(".openDJ backup 2026-12-11 0900.opendjbackup.icloud"),
            "x",
        )
        .unwrap();
        assert_eq!(
            find(&[&dir]),
            Found::InCloud(sub.join("openDJ backup 2026-12-11 0900.opendjbackup"))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reads_a_backups_library_with_its_lists_and_cues() {
        use std::io::Write;
        let dir = temp("read");
        let mac = dir.join("mac.sqlite");
        {
            let mut lib = opendj_library::Library::open(&mac).unwrap();
            let mut a = track("/Volumes/Music/Collection/House/A.mp3");
            a.title = "A".into();
            a.bpm = 124.0;
            let mut b = track("/Volumes/Music/Collection/House/B.mp3");
            b.title = "B".into();
            let added = lib.add_files(&[a, b]).unwrap();
            lib.save_cues(
                added[0].id,
                &[opendj_engine::Hotcue {
                    number: 0,
                    seconds: 12.5,
                    end: None,
                    name: "Drop".into(),
                    color: None,
                }],
            )
            .unwrap();
            let list = lib
                .create_playlist("Warm up", None, PlaylistKind::List)
                .unwrap();
            lib.add_to_playlist(list, &[added[1].id, added[0].id])
                .unwrap();
            lib.create_smart_list("Bs", None, "title:B").unwrap();
        }
        // Zipped as the desktop's backup does.
        let backup = dir.join("openDJ backup 2026-12-10 0900.opendjbackup");
        let snap = dir.join("snap.sqlite");
        opendj_library::snapshot(&mac, &snap).unwrap();
        {
            let mut zip = zip::ZipWriter::new(std::fs::File::create(&backup).unwrap());
            zip.start_file(LIBRARY, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(&std::fs::read(&snap).unwrap()).unwrap();
            zip.finish().unwrap();
        }
        let (db, note) = (dir.join("copy.sqlite"), dir.join("from.txt"));
        unpack(&backup, &db, &note).unwrap();
        // The same backup again isn't copied again.
        let before = std::fs::metadata(&db).unwrap().modified().unwrap();
        unpack(&backup, &db, &note).unwrap();
        assert_eq!(std::fs::metadata(&db).unwrap().modified().unwrap(), before);

        let shared = Shared::read(&db, &backup).unwrap();
        assert_eq!(shared.from, "openDJ backup 2026-12-10 0900");
        assert_eq!(shared.tracks.len(), 2);
        let a = shared.tracks.iter().position(|t| t.title == "A").unwrap();
        assert_eq!(shared.tracks[a].info.hotcues[0].name, "Drop");
        let list = shared.lists.iter().find(|l| l.name == "Warm up").unwrap();
        let names: Vec<&str> = shared.members[&list.id]
            .iter()
            .map(|&i| shared.tracks[i].title.as_str())
            .collect();
        assert_eq!(names, ["B", "A"]);
        let smart = shared.lists.iter().find(|l| l.name == "Bs").unwrap();
        let found: Vec<&str> = shared
            .smart(smart)
            .iter()
            .map(|&i| shared.tracks[i].title.as_str())
            .collect();
        assert_eq!(found, ["B"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
