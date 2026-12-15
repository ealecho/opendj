//! Serato DJ's prep as it keeps it in each audio file's own tags: hot cues
//! with their colours and names, saved loops, the track colour, the beat
//! grid and its lock, and the DJ's track gain. Serato DJ Pro 4 and 5 still
//! keep these in the files, beside the library in `master.sqlite`.
//!
//! - [`markers2`]: the `Serato Markers2` tag (cues, loops, colour, lock).
//! - [`beatgrid`]: the `Serato BeatGrid` tag.
//! - [`autotags`]: the `Serato Autotags` tag (gain).
//! - [`tags`]: where each format keeps them (ID3 GEOB frames, MP4
//!   freeform atoms, FLAC and Ogg Vorbis comments).
//!
//! The layouts follow Mixxx's `src/track/serato` (GPL-2.0-or-later), with
//! field checks compared against serato-tools (MIT). Only read, never
//! written.

use std::path::Path;

use opendj_engine::beats::BeatGrid;
use opendj_engine::import::ImportPart;
use opendj_engine::{Hotcue, Source, Track};

use crate::{ImportedLibrary, LibraryImport, ListGroup};

pub mod autotags;
pub mod beatgrid;
mod colours;
pub mod dbv2;
pub mod library;
pub mod markers2;
pub mod tags;

/// Serato keeps 8 hot cues and, apart from them, 8 saved loops; the loops
/// go on openDJ's second bank of pads (9 to 16) in the same order.
pub const LOOP_PADS_FROM: usize = 8;

/// Brings a Serato DJ 4 or 5 library in at start, when the DJ turns it on
/// in Settings › Library › Import: its tracks with the cues, loops, grid
/// and colour in their tags, its crates and smart crates (as the tracks
/// they held), and its History, with streamed tracks as placeholders.
/// It reads a copy of `master.sqlite` (see [`library`]) and never writes
/// Serato's files.
pub struct Serato;

impl LibraryImport for Serato {
    fn id(&self) -> &str {
        "serato"
    }

    fn title(&self) -> &str {
        "Serato DJ"
    }

    fn database(&self) -> Option<std::path::PathBuf> {
        library::default_database().or_else(|| {
            let old = home_serato()?.join("database V2");
            old.is_file().then_some(old)
        })
    }

    fn missing_hint(&self) -> &str {
        "Serato DJ 4 or newer keeps its library in master.sqlite, in Library/Application Support/Serato/Library in your home folder. Open your library once in Serato DJ 4 or 5 first."
    }

    fn parts(&self) -> Vec<ImportPart> {
        vec![
            ImportPart::NewTracks,
            ImportPart::HotCues,
            ImportPart::Loops,
            ImportPart::Grids,
            ImportPart::Colors,
            ImportPart::Ratings,
        ]
    }

    fn list_groups(&self) -> Vec<ListGroup> {
        vec![
            ListGroup {
                id: library::CRATES,
                title: "Crates",
                detail: "Your Serato crates, with their sub-crates in folders.",
                on_by_default: true,
            },
            ListGroup {
                id: library::SMART,
                title: "Smart crates",
                detail: "As lists of the tracks each one held in Serato.",
                on_by_default: false,
            },
            ListGroup {
                id: library::HISTORY,
                title: "History",
                detail: "Every session you played in Serato, in the History tab.",
                on_by_default: true,
            },
        ]
    }

    fn stamp(&self, database: &Path) -> String {
        crate::mixxx::sqlite_stamp(database)
    }

    fn preview(&self, database: &Path) -> Result<String, String> {
        match older_files(database) {
            Some(dirs) => dbv2::preview(&dirs),
            None => library::preview(database).or_else(|e| match fallback() {
                Some(dirs) => dbv2::preview(&dirs),
                None => Err(e),
            }),
        }
    }

    fn read(&self, database: &Path, groups: &[&str]) -> Result<ImportedLibrary, String> {
        let lib = match older_files(database) {
            Some(dirs) => dbv2::read(&dirs, groups, Path::exists)?,
            None => match library::read(database, groups, Path::exists) {
                Ok(lib) => lib,
                Err(e) => {
                    let dirs = fallback().ok_or(e.clone())?;
                    eprintln!("{e}; reading Serato's older library files instead");
                    dbv2::read(&dirs, groups, Path::exists)?
                }
            },
        };
        eprintln!(
            "Serato library: {} tracks here, {} lists",
            lib.tracks.len(),
            lib.lists.len()
        );
        Ok(lib)
    }
}

/// `~/Music/_Serato_`, where Serato keeps its older library files.
fn home_serato() -> Option<std::path::PathBuf> {
    Some(opendj_engine::paths::home_dir()?.join("Music/_Serato_"))
}

/// The `_Serato_` folders to read when the DJ chose a `database V2`
/// rather than `master.sqlite`.
fn older_files(database: &Path) -> Option<Vec<std::path::PathBuf>> {
    if database.file_name()? != "database V2" {
        return None;
    }
    Some(dbv2::folders(database.parent()?))
}

/// The `_Serato_` folders to read when `master.sqlite` can't be.
fn fallback() -> Option<Vec<std::path::PathBuf>> {
    let home = home_serato()?;
    home.join("database V2")
        .is_file()
        .then(|| dbv2::folders(&home))
}

/// What Serato keeps in one file's tags, on Serato's timeline.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SeratoTags {
    /// Hot cues and saved loops, as openDJ keeps them.
    pub hotcues: Vec<Hotcue>,
    /// The track colour as Serato's library shows it.
    pub color: Option<u32>,
    /// The DJ locked the beat grid in Serato.
    pub bpm_lock: bool,
    pub grid: Option<BeatGrid>,
    /// The track gain the DJ set in Serato, in dB, when not 0.
    pub gain_db: Option<f32>,
}

impl SeratoTags {
    /// From the tags' payloads, any of which may be missing: `markers2`
    /// and `beatgrid` as [`tags::Payloads`] holds them.
    pub fn from_payloads(p: &tags::Payloads) -> SeratoTags {
        let mut out = SeratoTags::default();
        if let Some(m) = p.markers2.as_deref().and_then(markers2::Markers2::parse) {
            out.hotcues = m.hotcues();
            out.color = m.color;
            out.bpm_lock = m.bpm_lock;
        }
        out.grid = p
            .beatgrid
            .as_deref()
            .and_then(beatgrid::parse)
            .map(BeatGrid::new);
        if let Some(a) = p.autotags.as_deref().and_then(autotags::parse) {
            out.gain_db = (a.gain_db.abs() > 0.0005).then_some(a.gain_db);
        }
        out
    }

    /// Whether the file had anything of Serato's worth bringing in.
    pub fn is_empty(&self) -> bool {
        self.hotcues.is_empty()
            && self.color.is_none()
            && self.grid.is_none()
            && self.gain_db.is_none()
    }

    /// The same, `seconds` later.
    pub fn shifted(mut self, seconds: f64) -> SeratoTags {
        if seconds != 0.0 {
            for c in &mut self.hotcues {
                *c = c.shifted(seconds);
            }
            self.grid = self.grid.map(|g| g.shifted(seconds));
        }
        self
    }

    /// Puts Serato's prep on `track`: its cues and loops in place of the
    /// track's, the colour, the gain, and the grid, kept against analysis
    /// (locked too when Serato's BPM lock was on). Times should already be
    /// on openDJ's timeline (see [`read`]).
    pub fn apply(&self, track: &mut Track) {
        if !self.hotcues.is_empty() {
            track.info.hotcues = self.hotcues.clone();
        }
        if self.color.is_some() {
            track.info.color = self.color;
        }
        if self.gain_db.is_some() {
            track.info.gain_db = self.gain_db;
        }
        if let Some(grid) = &self.grid {
            track.set_grid(grid.clone());
            track.info.fixed_grid = true;
            track.info.grid_locked = self.bpm_lock;
        }
    }
}

/// The Serato prep in the tags of the file at `path`, moved onto openDJ's
/// timeline. None when the file can't be read or has none.
pub fn read(path: &Path) -> Option<SeratoTags> {
    let tags = SeratoTags::from_payloads(&tags::read(path)?);
    if tags.is_empty() {
        return None;
    }
    Some(tags.shifted(-opendj_engine::decode::serato_offset(path)))
}

/// Puts the Serato prep in a file track's tags on it (see [`read`] and
/// [`SeratoTags::apply`]); whether there was any.
pub fn apply_to(track: &mut Track) -> bool {
    let Source::File(path) = &track.source else {
        return false;
    };
    let Some(tags) = read(path) else {
        return false;
    };
    tags.apply(track);
    true
}

/// Decodes base64 the way Serato writes it: line breaks anywhere, padding
/// often left off, and a last character sometimes cut off, which only
/// loses bits that were padding. Other characters end the text. None for
/// empty input.
pub(crate) fn base64(text: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for &c in text {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'\n' | b'\r' | b' ' | b'\t' => continue,
            _ => break,
        };
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    (!out.is_empty()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_takes_what_serato_writes() {
        assert_eq!(base64(b"AQE=").unwrap(), [1, 1]);
        assert_eq!(base64(b"AQE").unwrap(), [1, 1]);
        // Serato cuts the last character of a block that needs padding.
        assert_eq!(base64(b"AQ").unwrap(), [1]);
        assert_eq!(base64(b"QU\nJD\r\nRA").unwrap(), b"ABCD");
        assert_eq!(base64(b"QUJD\0\0\0").unwrap(), b"ABC");
        assert_eq!(base64(b""), None);
    }
}

#[cfg(test)]
mod file_tests {
    use std::borrow::Cow;
    use std::path::{Path, PathBuf};

    use lofty::config::WriteOptions;
    use lofty::id3::v2::{BinaryFrame, Frame, FrameId, GeneralEncapsulatedObject, Id3v2Tag};
    use lofty::tag::TagExt;
    use opendj_engine::{Source, Track};

    use super::markers2::tests::{cue_body, geob, loop_body};

    /// A silent MP3 (MPEG-1 Layer III, 44.1 kHz) of 40 frames.
    fn write_mp3(path: &Path) {
        let mut data = Vec::new();
        for _ in 0..40 {
            let mut f = vec![0u8; 417];
            f[..4].copy_from_slice(&[0xff, 0xfb, 0x90, 0x00]);
            data.extend(f);
        }
        std::fs::write(path, data).unwrap();
    }

    fn add_geob(tag: &mut Id3v2Tag, name: &str, data: Vec<u8>) {
        let obj = GeneralEncapsulatedObject::new(
            lofty::TextEncoding::Latin1,
            Some("application/octet-stream".into()),
            None,
            Some(name.into()),
            data,
        );
        tag.insert(Frame::Binary(BinaryFrame::new(
            FrameId::Valid(Cow::Borrowed("GEOB")),
            obj.as_bytes(WriteOptions::default()).unwrap(),
        )));
    }

    #[test]
    fn brings_an_mp3s_serato_prep_onto_a_track() {
        let dir = std::env::temp_dir().join(format!("opendj-serato-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path: PathBuf = dir.join("a.mp3");
        write_mp3(&path);
        let mut tag = Id3v2Tag::new();
        add_geob(
            &mut tag,
            "Serato Markers2",
            geob(&[
                ("COLOR", vec![0, 0x99, 0xff, 0x99]),
                ("CUE", cue_body(0, 500, [0xcc, 0, 0], "In")),
                ("LOOP", loop_body(1, 1_000, 2_000, false, "")),
                ("BPMLOCK", vec![1]),
            ]),
        );
        add_geob(
            &mut tag,
            "Serato BeatGrid",
            super::beatgrid::tests::tag(&[], (0.25, 120.0)),
        );
        add_geob(
            &mut tag,
            "Serato Autotags",
            b"\x01\x01120.00\x00-2.000\x00-1.500\x00".to_vec(),
        );
        tag.save_to_path(&path, WriteOptions::default()).unwrap();

        let mut t = Track {
            id: 0,
            artist: String::new(),
            title: String::new(),
            album: String::new(),
            genre: String::new(),
            rating: 0,
            bpm: 0.0,
            key: String::new(),
            duration: 0.0,
            first_beat: 0.0,
            grid: Default::default(),
            source: Source::File(path.clone()),
            waveform: Default::default(),
            audio: None,
            cover: None,
            info: Default::default(),
        };
        assert!(super::apply_to(&mut t));
        let none = dir.join("none.mp3");
        write_mp3(&none);
        assert_eq!(super::read(&none), None);
        std::fs::remove_dir_all(&dir).unwrap();

        // Serato runs one frame later than openDJ on an MP3.
        let lead = 1152.0 / 44_100.0;
        let close = |a: f64, b: f64| (a - b).abs() < 1e-9;
        assert_eq!(t.info.hotcues.len(), 2);
        assert!(close(t.info.hotcues[0].seconds, 0.5 - lead));
        assert_eq!(t.info.hotcues[1].number, 9);
        assert!(close(t.info.hotcues[1].end.unwrap(), 2.0 - lead));
        assert_eq!(t.info.color, Some(0x339933));
        assert_eq!(t.info.gain_db, Some(-1.5));
        assert!(t.info.fixed_grid && t.info.grid_locked);
        assert!(close(t.first_beat, 0.25 - lead));
        assert_eq!(t.bpm, 120.0);
    }

    /// Prints what the reader finds in real files: run with
    /// `OPENDJ_SERATO_FILES=<file>[:<file>...] cargo test -p opendj-plugins
    /// serato_real -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn serato_real_files() {
        let files = std::env::var("OPENDJ_SERATO_FILES").unwrap_or_default();
        for f in files.split(':').filter(|f| !f.is_empty()) {
            let path = Path::new(f);
            println!("{f}");
            println!(
                "  payloads: {:?}",
                super::tags::read(path).map(|p| (
                    p.markers2.map(|b| b.len()),
                    p.beatgrid.map(|b| b.len()),
                    p.autotags.map(|b| b.len()),
                ))
            );
            println!("  {:#?}", super::read(path));
        }
    }
}
