//! Serato DJ 4 and 5's library, `master.sqlite` (schema 203 in Serato DJ
//! Lite 5.1), read from a copy so a running Serato is never disturbed.
//!
//! - `location`: one row per drive (its `path` is empty; the boot drive is
//!   `root.sqlite` beside `master.sqlite`, each music drive has its own
//!   `<drive>/_Serato_/Library/location.sqlite`).
//! - `asset`: one row per track, sample, plugin or streamed track. `type`
//!   (`audio`, `video`, `plugin`, ...), `format` (`mp3`, ..., `streaming`),
//!   `portable_id`: the file's path from its drive's root without the
//!   leading `/` ("Users/dj/Music/a.mp3"), or `streaming://spotify/<id>`.
//!   Tags as Serato shows them (`name` is the title), `bpm`, `key` ("Am"),
//!   `length_ms`, `rating` (0 to 1), `color` (stored as in the tags'
//!   `COLOR`; `FFFFFF` for none), `time_added`, `dj_play_count`,
//!   `is_beatgrid_locked`.
//! - `space`: sections of Serato's browser: "Serato Library" holds the
//!   DJ's own tracks and crates; others are iTunes, each streaming service,
//!   Serato's samples and plugins. `space_asset` says which assets are in
//!   which.
//! - `container`: crates, nested by `parent_id`, ordered by `list_order`,
//!   in a space; each space has a root (`type` 0). Crates are `type` 1.
//!   A smart crate has a `smart_crate_rules` row (JSON rules).
//! - `location_container` and `container_asset`: a crate's tracks, by
//!   `list_order`.
//! - `history_session` (`start_time`, `name`) and `history_entry`: each
//!   play, with the track's own copy of its tags, `portable_id`,
//!   `start_time` and `played`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use opendj_engine::import::{ImportedEntry, ImportedList, ImportedListKind, StreamedTrack};
use opendj_engine::{LibraryInfo, Source, Track};
use rusqlite::{Connection, OpenFlags, Row};

use super::colours;
use crate::ImportedLibrary;

pub const CRATES: &str = "crates";
pub const SMART: &str = "smart";
pub const HISTORY: &str = "history";

/// The space that holds the DJ's own tracks and crates.
const LIBRARY_SPACE: &str = "Serato Library";

/// Serato's library where Serato keeps it (or `OPENDJ_SERATO_LIBRARY`).
pub fn default_database() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("OPENDJ_SERATO_LIBRARY") {
        return Some(PathBuf::from(p));
    }
    let home = opendj_engine::paths::home_dir()?;
    let path = home.join("Library/Application Support/Serato/Library/master.sqlite");
    path.is_file().then_some(path)
}

/// A copy of the library in a folder of its own, removed when dropped.
struct Copy {
    dir: PathBuf,
}

impl Drop for Copy {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn open(path: &Path) -> Result<(Connection, Copy), String> {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "opendj-serato-{}-{}",
        std::process::id(),
        N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let copy = Copy { dir };
    let to = copy.dir.join("master.sqlite");
    let side = |p: &Path, s: &str| {
        let mut o = p.as_os_str().to_owned();
        o.push(s);
        PathBuf::from(o)
    };
    std::fs::copy(path, &to).map_err(|e| format!("can't read Serato's library: {e}"))?;
    for s in ["-wal", "-shm"] {
        if side(path, s).is_file() {
            let _ = std::fs::copy(side(path, s), side(&to, s));
        }
    }
    let db = Connection::open_with_flags(&to, OpenFlags::SQLITE_OPEN_READ_WRITE)
        .and_then(|db| {
            db.query_row(
                "SELECT COUNT(*) FROM asset, space, container LIMIT 1",
                [],
                |r| r.get::<_, i64>(0),
            )?;
            Ok(db)
        })
        .map_err(|e| format!("can't read Serato's library: {e}"))?;
    Ok((db, copy))
}

fn err(e: rusqlite::Error) -> String {
    format!("can't read Serato's library: {e}")
}

/// One track as Serato keeps it, in `asset` or `history_entry`.
#[derive(Clone, Debug, Default)]
pub(super) struct Asset {
    pub(super) portable_id: String,
    pub(super) artist: String,
    pub(super) title: String,
    pub(super) album: String,
    pub(super) genre: String,
    pub(super) key: String,
    pub(super) bpm: f64,
    pub(super) length_ms: i64,
    pub(super) color: Option<i64>,
    pub(super) rating: f64,
    pub(super) comment: String,
    pub(super) grouping: String,
    pub(super) label: String,
    pub(super) composer: String,
    pub(super) remixer: String,
    pub(super) year: String,
    pub(super) track_number: String,
    pub(super) added: i64,
    pub(super) play_count: i64,
    pub(super) locked: bool,
}

const ASSET_COLUMNS: &str = "portable_id, artist, name, album, genre, key, \
    COALESCE(bpm, 0), COALESCE(length_ms, 0), color, COALESCE(rating, 0), comments, \
    grouping, label, composer, remixer, year, track_number, time_added, \
    COALESCE(dj_play_count, 0), is_beatgrid_locked";

impl Asset {
    fn from_row(r: &Row) -> rusqlite::Result<Asset> {
        asset_at(r, 0)
    }

    fn streamed(&self) -> Option<StreamedTrack> {
        let rest = self.portable_id.strip_prefix("streaming://")?;
        let (service, id) = rest.split_once('/').unwrap_or((rest, ""));
        Some(StreamedTrack {
            service: match service {
                "tidal" | "spotify" | "soundcloud" | "beatport" | "beatsource" => service,
                "applemusic" | "apple_music" | "apple" => "applemusic",
                _ => "online",
            }
            .to_string(),
            id: id.to_string(),
            uri: self.portable_id.clone(),
            artist: self.artist.clone(),
            title: self.title.clone(),
            duration: self.length_ms.max(0) as f64 / 1000.0,
            isrc: String::new(),
        })
    }
}

/// What the importer reads from the library, before files are found.
struct Library {
    /// The DJ's own tracks (Serato Library space), by asset id, in order.
    tracks: Vec<(i64, Asset)>,
    /// Crates by id: parent, name, whether smart, and their asset ids.
    crates: Vec<Crate>,
    /// Every asset a crate or history names, by id.
    assets: HashMap<i64, Asset>,
    sessions: Vec<Session>,
}

struct Crate {
    id: i64,
    parent: Option<i64>,
    name: String,
    smart: bool,
    items: Vec<i64>,
}

struct Session {
    started: i64,
    plays: Vec<(Asset, i64)>,
}

impl Library {
    fn load(path: &Path) -> Result<Library, String> {
        let (db, _copy) = open(path)?;
        let space: Option<i64> = db
            .query_row(
                "SELECT id FROM space WHERE name = ?1",
                [LIBRARY_SPACE],
                |r| r.get(0),
            )
            .ok();
        let mut tracks = Vec::new();
        if let Some(space) = space {
            let mut q = db
                .prepare(&format!(
                    "SELECT a.id, {ASSET_COLUMNS} FROM asset a \
                     JOIN space_asset s ON s.asset_id = a.id AND s.space_id = ?1 \
                     WHERE a.type IN ('audio', 'video') AND a.format != 'streaming' \
                     AND a.is_missing = 0 ORDER BY a.id"
                ))
                .map_err(err)?;
            let rows = q
                .query_map([space], |r| Ok((r.get::<_, i64>(0)?, asset_at(r, 1)?)))
                .map_err(err)?;
            for row in rows {
                tracks.push(row.map_err(err)?);
            }
        }

        let mut crates = Vec::new();
        if let Some(space) = space {
            let mut q = db
                .prepare(
                    "SELECT c.id, c.parent_id, c.name, \
                     EXISTS (SELECT 1 FROM smart_crate_rules r WHERE r.container_id = c.id) \
                     FROM container c WHERE c.space_id = ?1 AND c.type != 0 \
                     ORDER BY c.list_order, c.id",
                )
                .map_err(err)?;
            let rows = q
                .query_map([space], |r| {
                    Ok(Crate {
                        id: r.get(0)?,
                        parent: r.get(1)?,
                        name: r.get(2)?,
                        smart: r.get::<_, i64>(3)? != 0,
                        items: Vec::new(),
                    })
                })
                .map_err(err)?;
            for row in rows {
                crates.push(row.map_err(err)?);
            }
            let mut q = db
                .prepare(
                    "SELECT ca.asset_id FROM location_container lc \
                     JOIN container_asset ca ON ca.location_container_id = lc.id \
                     WHERE lc.container_id = ?1 ORDER BY ca.list_order, ca.id",
                )
                .map_err(err)?;
            for c in &mut crates {
                let rows = q.query_map([c.id], |r| r.get(0)).map_err(err)?;
                for row in rows {
                    c.items.push(row.map_err(err)?);
                }
            }
        }

        let mut assets: HashMap<i64, Asset> = tracks.iter().cloned().collect();
        let wanted: Vec<i64> = crates
            .iter()
            .flat_map(|c| c.items.iter().copied())
            .filter(|id| !assets.contains_key(id))
            .collect();
        if !wanted.is_empty() {
            let mut q = db
                .prepare(&format!("SELECT {ASSET_COLUMNS} FROM asset WHERE id = ?1"))
                .map_err(err)?;
            for id in wanted {
                if let Ok(a) = q.query_row([id], Asset::from_row) {
                    assets.insert(id, a);
                }
            }
        }

        let mut sessions = Vec::new();
        let mut q = db
            .prepare("SELECT id, start_time FROM history_session ORDER BY start_time, id")
            .map_err(err)?;
        let rows = q
            .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))
            .map_err(err)?;
        let ids: Vec<(i64, i64)> = rows.collect::<Result<_, _>>().map_err(err)?;
        let mut q = db
            .prepare(&format!(
                "SELECT {ASSET_COLUMNS}, start_time FROM history_entry \
                 WHERE session_id = ?1 AND played != 0 ORDER BY start_time, id"
            ))
            .map_err(err)?;
        for (id, started) in ids {
            let rows = q
                .query_map([id], |r| Ok((Asset::from_row(r)?, r.get::<_, i64>(20)?)))
                .map_err(err)?;
            let plays: Vec<(Asset, i64)> = rows.collect::<Result<_, _>>().map_err(err)?;
            if !plays.is_empty() {
                sessions.push(Session { started, plays });
            }
        }
        Ok(Library {
            tracks,
            crates,
            assets,
            sessions,
        })
    }
}

/// An [`Asset`] from the columns starting at `at`.
fn asset_at(r: &Row, at: usize) -> rusqlite::Result<Asset> {
    Ok(Asset {
        portable_id: r.get(at)?,
        artist: r.get(at + 1)?,
        title: r.get(at + 2)?,
        album: r.get(at + 3)?,
        genre: r.get(at + 4)?,
        key: r.get(at + 5)?,
        bpm: r.get(at + 6)?,
        length_ms: r.get(at + 7)?,
        color: r.get(at + 8)?,
        rating: r.get(at + 9)?,
        comment: r.get(at + 10)?,
        grouping: r.get(at + 11)?,
        label: r.get(at + 12)?,
        composer: r.get(at + 13)?,
        remixer: r.get(at + 14)?,
        year: r.get(at + 15)?,
        track_number: r.get(at + 16)?,
        added: r.get(at + 17)?,
        play_count: r.get(at + 18)?,
        locked: r.get::<_, i64>(at + 19)? != 0,
    })
}

/// Where a file named by its path from a drive's root is: on the boot
/// drive, else on the first mounted drive (`/Volumes/<name>`) that has it.
fn file_path(portable_id: &str, exists: &impl Fn(&Path) -> bool) -> PathBuf {
    let rel = portable_id.trim_start_matches('/');
    let boot = Path::new("/").join(rel);
    if exists(&boot) {
        return boot;
    }
    if let Ok(dir) = std::fs::read_dir("/Volumes") {
        for d in dir.flatten() {
            let p = d.path().join(rel);
            if exists(&p) {
                return p;
            }
        }
    }
    boot
}

/// What [`read`] would bring in, as a line for the DJ.
pub fn preview(path: &Path) -> Result<String, String> {
    let lib = Library::load(path)?;
    let n = |count: usize, one: &str, many: &str| {
        format!("{count} {}", if count == 1 { one } else { many })
    };
    let crates = lib.crates.iter().filter(|c| !c.smart).count();
    let smart = lib.crates.len() - crates;
    Ok(format!(
        "{}, {}, {} and {}.",
        n(lib.tracks.len(), "track", "tracks"),
        n(crates, "crate", "crates"),
        n(smart, "smart crate", "smart crates"),
        n(
            lib.sessions.len(),
            "session of history",
            "sessions of history"
        ),
    ))
}

/// The tracks whose files `exists` says are here, each with the cues,
/// loops and grid in its tags, and the lists in `groups`.
pub fn read(
    path: &Path,
    groups: &[&str],
    exists: impl Fn(&Path) -> bool,
) -> Result<ImportedLibrary, String> {
    let lib = Library::load(path)?;
    let mut tracks = Vec::new();
    for (_, a) in &lib.tracks {
        let file = file_path(&a.portable_id, &exists);
        if exists(&file) {
            tracks.push(track(a, file));
        }
    }
    let entry = |a: &Asset, played_at: Option<i64>| -> ImportedEntry {
        match a.streamed() {
            Some(s) => ImportedEntry {
                path: PathBuf::from(&a.portable_id),
                played_at,
                streamed: Some(s),
            },
            None => ImportedEntry {
                path: file_path(&a.portable_id, &exists),
                played_at,
                streamed: None,
            },
        }
    };
    let mut lists = Vec::new();
    let by_id: HashMap<i64, &Crate> = lib.crates.iter().map(|c| (c.id, c)).collect();
    for c in &lib.crates {
        let wanted = if c.smart {
            groups.contains(&SMART)
        } else {
            groups.contains(&CRATES)
        };
        if !wanted {
            continue;
        }
        let mut folders = Vec::new();
        let mut up = c.parent.and_then(|p| by_id.get(&p));
        while let Some(p) = up {
            folders.insert(0, p.name.clone());
            up = p.parent.and_then(|q| by_id.get(&q));
        }
        // A crate with sub-crates is also a list of its own in Serato.
        lists.push(ImportedList {
            folders,
            name: c.name.clone(),
            // Smart crates come in as the tracks they last held; their
            // rules are not yet turned into searches.
            kind: ImportedListKind::List,
            entries: c
                .items
                .iter()
                .filter_map(|id| lib.assets.get(id))
                .map(|a| entry(a, None))
                .collect(),
        });
    }
    if groups.contains(&HISTORY) {
        for s in &lib.sessions {
            lists.push(ImportedList {
                folders: Vec::new(),
                name: crate::djay::day_name(s.started),
                kind: ImportedListKind::History { started: s.started },
                entries: s.plays.iter().map(|(a, t)| entry(a, Some(*t))).collect(),
            });
        }
    }
    Ok(ImportedLibrary { tracks, lists })
}

pub(super) fn track(a: &Asset, file: PathBuf) -> Track {
    let mut t = Track {
        id: 0,
        artist: a.artist.clone(),
        title: a.title.clone(),
        album: a.album.clone(),
        genre: a.genre.clone(),
        rating: (a.rating.clamp(0.0, 1.0) * 5.0).round() as u8,
        bpm: a.bpm.max(0.0),
        key: a.key.clone(),
        duration: a.length_ms.max(0) as f64 / 1000.0,
        first_beat: 0.0,
        grid: Default::default(),
        source: Source::File(file),
        waveform: Default::default(),
        audio: None,
        cover: None,
        info: LibraryInfo {
            comment: a.comment.clone(),
            grouping: a.grouping.clone(),
            color: a.color.and_then(|c| colours::track(c as u32)),
            play_count: a.play_count.max(0) as u32,
            added: a.added,
            year: a.year.clone(),
            track_number: a
                .track_number
                .split('/')
                .next()
                .and_then(|n| n.trim().parse().ok())
                .unwrap_or(0),
            label: a.label.clone(),
            composer: a.composer.clone(),
            remixer: a.remixer.clone(),
            ..Default::default()
        },
    };
    // Cues, loops, colour and grid live in the file's own tags.
    super::apply_to(&mut t);
    if t.info.fixed_grid && a.locked {
        t.info.grid_locked = true;
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small library in Serato 5's layout (only the columns read).
    pub fn library(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "opendj-serato-{name}-{}.sqlite",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let db = Connection::open(&path).unwrap();
        db.execute_batch(include_str!("fixture.sql")).unwrap();
        path
    }

    #[test]
    fn reads_tracks_crates_and_history() {
        let path = library("read");
        let here = |p: &Path| p.starts_with("/Users/dj/Music");
        let lib = read(&path, &[CRATES, SMART, HISTORY], here).unwrap();
        let preview = preview(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(
            preview,
            "3 tracks, 3 crates, 1 smart crate and 2 sessions of history."
        );

        // The one on a drive that isn't here is left out; samples,
        // plugins, iTunes and streamed tracks aren't the DJ's tracks.
        let titles: Vec<&str> = lib.tracks.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(titles, ["Drop It", "Second"]);
        let t = &lib.tracks[0];
        assert_eq!(t.artist, "DJ A");
        assert_eq!(t.album, "LP");
        assert_eq!(t.key, "Am");
        assert_eq!(t.bpm, 124.0);
        assert_eq!(t.duration, 301.5);
        assert_eq!(t.rating, 4);
        assert_eq!(t.info.color, Some(0x993399));
        assert_eq!(t.info.play_count, 7);
        assert_eq!(t.info.track_number, 3);
        assert_eq!(t.info.added, 1_700_000_000);
        assert!(matches!(&t.source, Source::File(p) if p == Path::new("/Users/dj/Music/a.mp3")));
        assert_eq!(lib.tracks[1].info.color, None);

        let names: Vec<(Vec<String>, &str, usize)> = lib
            .lists
            .iter()
            .map(|l| (l.folders.clone(), l.name.as_str(), l.entries.len()))
            .collect();
        assert_eq!(
            names,
            [
                (vec![], "House", 2),
                (vec!["House".to_string()], "Deep", 1),
                (vec![], "Warm up", 2),
                (vec![], "Smart", 1),
                (vec![], "2026-11-18", 2),
                (vec![], "2026-11-21", 1),
            ]
        );
        let warm = &lib.lists[2];
        assert_eq!(
            warm.entries[0].path,
            PathBuf::from("/Users/dj/Music/b.flac")
        );
        let s = warm.entries[1].streamed.as_ref().unwrap();
        assert_eq!(
            (
                s.service.as_str(),
                s.id.as_str(),
                s.title.as_str(),
                s.duration
            ),
            ("spotify", "4Bc7Bm", "Flor", 200.0)
        );
        let h = &lib.lists[4];
        assert_eq!(
            h.kind,
            ImportedListKind::History {
                started: 1_795_000_000
            }
        );
        assert_eq!(h.entries[0].played_at, Some(1_795_000_010));
        assert!(h.entries[1].streamed.is_some());

        let only_crates = read(&library("crates"), &[CRATES], |_| false).unwrap();
        assert_eq!(only_crates.lists.len(), 3);
        assert!(only_crates.tracks.is_empty());
    }

    #[test]
    fn says_when_it_isnt_serato() {
        let path =
            std::env::temp_dir().join(format!("opendj-serato-not-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        Connection::open(&path)
            .unwrap()
            .execute_batch("CREATE TABLE x (a)")
            .unwrap();
        let e = read(&path, &[], |_| true).unwrap_err();
        std::fs::remove_file(&path).unwrap();
        assert!(e.starts_with("can't read Serato's library"), "{e}");
    }

    /// Reads a real library: `OPENDJ_SERATO_REAL=<master.sqlite> cargo
    /// test -p opendj-plugins serato_real_library -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn serato_real_library() {
        let Some(path) = std::env::var_os("OPENDJ_SERATO_REAL") else {
            return;
        };
        let path = PathBuf::from(path);
        println!("{}", preview(&path).unwrap());
        let lib = read(&path, &[CRATES, SMART, HISTORY], |_| true).unwrap();
        println!("{} tracks", lib.tracks.len());
        for l in &lib.lists {
            let streamed = l.entries.iter().filter(|e| e.streamed.is_some()).count();
            println!(
                "{:?} {:?} / {}: {} ({} streamed)",
                l.kind,
                l.folders,
                l.name,
                l.entries.len(),
                streamed
            );
        }
    }
}
