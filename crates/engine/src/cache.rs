//! Keeps each file's analysis (waveform, tempo, first beat) on disk, as Mixxx
//! does in its library, so a track loaded again shows its waveform at once.
//!
//! Entries live in the user's cache folder (`~/Library/Caches/openDJ` on
//! macOS, `%LOCALAPPDATA%\openDJ` on Windows, `$XDG_CACHE_HOME/opendj` or
//! `~/.cache/opendj` elsewhere, or `OPENDJ_CACHE`), named by a hash of the file's path, size and
//! modification time, so an edited file is analysed again.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::UNIX_EPOCH;

use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use flate2::Compression;

use crate::analysis::{Analysis, WaveformMaker};
use crate::beats::{BeatGrid, GridMarker};
use crate::gridfit::GridMode;
use crate::key::{Detector, Key};
use crate::loudness::Loudness;
use crate::track::{
    Audio, Chroma, KeyTimeline, OverviewSlice, Waveform, WaveformBin, WAVEFORM_RATE,
};

/// Changes whenever the analysis or this format changes, so old entries are ignored.
const MAGIC: &[u8; 8] = b"MXRSAN08";
/// A compact entry wraps the native payload. Older readers treat it as a
/// cache miss, and a future change to MAGIC also invalidates compact entries.
const COMPACT_MAGIC: &[u8; 8] = b"MXRSCM01";

/// Starts each stored overview, followed by the analysis's own [`MAGIC`],
/// so overviews of an older analysis are made again too.
const OVERVIEW_MAGIC: &[u8; 8] = b"ODJOVW02";

/// Slices in a stored overview: the library's mini waveforms.
pub const OVERVIEW_SLICES: usize = 256;
/// Store the existing 125 Hz level of a 1 kHz waveform in compact mode.
const COMPACT_LEVEL: usize = 3;
const COMPACT_RATE: f64 = WAVEFORM_RATE / (1 << COMPACT_LEVEL) as f64;
static COMPACT_ANALYSIS: AtomicBool = AtomicBool::new(false);

pub fn set_compact_analysis(compact: bool) {
    COMPACT_ANALYSIS.store(compact, Ordering::Relaxed);
}

pub fn compact_analysis_enabled() -> bool {
    COMPACT_ANALYSIS.load(Ordering::Relaxed)
}

/// Where tests keep their cache, instead of the user's: one folder for the
/// whole test run, so a test never stores in one and loads from another.
#[cfg(test)]
pub(crate) fn test_dir() -> &'static Path {
    static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        std::env::temp_dir().join(format!("opendj-test-cache-{}", std::process::id()))
    })
}

/// openDJ's cache folder (`OPENDJ_CACHE` overrides it).
pub fn cache_dir() -> Option<PathBuf> {
    #[cfg(test)]
    return Some(test_dir().to_path_buf());
    #[cfg(not(test))]
    {
        if let Some(dir) = std::env::var_os("OPENDJ_CACHE") {
            return Some(PathBuf::from(dir));
        }
        let base = crate::paths::cache_base()?;
        let name = crate::paths::app_folder_name();
        static MOVED: std::sync::Once = std::sync::Once::new();
        MOVED.call_once(|| move_old_folder(&base, name));
        Some(base.join(name))
    }
}

/// Renames the folder an earlier version kept its files in (`mixxx-rs`)
/// to `name` inside `base`, unless `name` is there already.
pub fn move_old_folder(base: &Path, name: &str) {
    let (old, new) = (base.join("mixxx-rs"), base.join(name));
    if old.is_dir() && !new.exists() {
        if let Err(e) = fs::rename(&old, &new) {
            eprintln!("can't move {} to {}: {e}", old.display(), new.display());
        }
    }
}

/// Where downloaded models are kept (see [`crate::separation::models_dir`]).
pub(crate) fn models_dir() -> Option<PathBuf> {
    cache_dir().map(|d| d.join("models"))
}

/// The folder of stored analyses (waveforms, tempo and key per file).
pub fn analysis_dir() -> Option<PathBuf> {
    cache_dir().map(|d| d.join("analysis"))
}

/// How many stored analyses there are and the bytes they take.
pub fn analysis_usage() -> (usize, u64) {
    let Some(entries) = analysis_dir().and_then(|d| fs::read_dir(d).ok()) else {
        return (0, 0);
    };
    entries
        .flatten()
        .filter_map(|e| e.metadata().ok())
        .filter(|m| m.is_file())
        .fold((0, 0), |(n, bytes), m| (n + 1, bytes + m.len()))
}

/// Deletes every stored analysis; tracks are analysed again when next
/// loaded. Separated stems are kept. Returns how many were deleted.
pub fn clear_analysis() -> usize {
    // Their overviews go too, so the library shows them as not analysed.
    if let Some(dir) = cache_dir() {
        let _ = fs::remove_dir_all(dir.join("overviews"));
    }
    let Some(entries) = analysis_dir().and_then(|d| fs::read_dir(d).ok()) else {
        return 0;
    };
    entries
        .flatten()
        .filter(|e| fs::remove_file(e.path()).is_ok())
        .count()
}

/// Deletes stored analyses (and their overviews) that belong to none of
/// `keep` as the files are now: files deleted, moved or out of the
/// collection. Ones touched in the last `days` days stay, in case their
/// drive is only away for now. Returns how many went and the bytes freed.
pub fn clear_unused_analysis(keep: &[PathBuf], days: u64) -> (usize, u64) {
    let Some(dir) = analysis_dir() else {
        return (0, 0);
    };
    let wanted: std::collections::HashSet<PathBuf> = keep.iter().filter_map(|p| entry(p)).collect();
    clear_unused_in(&dir, &wanted, days)
}

fn clear_unused_in(
    dir: &Path,
    wanted: &std::collections::HashSet<PathBuf>,
    days: u64,
) -> (usize, u64) {
    let Ok(entries) = fs::read_dir(dir) else {
        return (0, 0);
    };
    let recent = std::time::SystemTime::now()
        .checked_sub(std::time::Duration::from_secs(days * 86_400))
        .unwrap_or(UNIX_EPOCH);
    let (mut n, mut bytes) = (0, 0);
    for e in entries.flatten() {
        let path = e.path();
        let Ok(meta) = e.metadata() else { continue };
        if !meta.is_file() || wanted.contains(&path) {
            continue;
        }
        if meta.modified().is_ok_and(|m| m > recent) {
            continue;
        }
        if fs::remove_file(&path).is_ok() {
            n += 1;
            bytes += meta.len();
            if let Some(o) = overview_file(&path) {
                let _ = fs::remove_file(o);
            }
        }
    }
    (n, bytes)
}

/// Where `path`'s analysis is kept, or None if the file can't be read.
/// Where the analysis of `path` is kept, named for the file as it is now.
pub(crate) fn entry_path(path: &Path) -> Option<PathBuf> {
    entry(path)
}

fn entry(path: &Path) -> Option<PathBuf> {
    let meta = fs::metadata(path).ok()?;
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    // FNV-1a: stable across Rust versions, unlike the standard hasher.
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let path_bytes = path.as_os_str().as_encoded_bytes();
    for b in path_bytes
        .iter()
        .chain(&meta.len().to_le_bytes())
        .chain(&modified.to_le_bytes())
    {
        h = (h ^ *b as u64).wrapping_mul(0x0100_0000_01b3);
    }
    Some(analysis_dir()?.join(format!("{h:016x}")))
}

/// Where `path`'s analysis is kept now, to hand to [`tags_rewritten`]
/// after rewriting its tags.
pub(crate) fn before_retag(path: &Path) -> Option<PathBuf> {
    entry(path)
}

/// Moves the analysis and separated stems of `path` to where they belong
/// now that its tags were rewritten (which changes its size and time), so
/// neither is worked out again. `old` is what [`before_retag`] gave.
pub(crate) fn tags_rewritten(path: &Path, old: Option<PathBuf>) {
    let (Some(old), Some(new)) = (old, entry(path)) else {
        return;
    };
    if old == new {
        return;
    }
    let _ = fs::rename(&old, &new);
    let stems = |entry: &Path| -> Option<PathBuf> {
        Some(
            entry
                .parent()?
                .parent()?
                .join("stems")
                .join(entry.file_name()?),
        )
    };
    for (from, to) in [
        (stems(&old), stems(&new)),
        (overview_file(&old), overview_file(&new)),
    ] {
        if let (Some(from), Some(to)) = (from, to) {
            if from.exists() {
                let _ = fs::rename(from, to);
            }
        }
    }
}

/// Where `path`'s analysis is kept now, to hand to [`file_moved`] once the
/// file has moved.
pub fn before_move(path: &Path) -> Option<PathBuf> {
    entry(path)
}

/// Moves the analysis and stems of a file that moved to `path` (the cache
/// is keyed by path), so neither is worked out again. `old` is what
/// [`before_move`] gave for its old path.
pub fn file_moved(path: &Path, old: Option<PathBuf>) {
    tags_rewritten(path, old)
}

/// Where the stems separated from `path` are kept.
pub(crate) fn stems_dir(path: &Path) -> Option<PathBuf> {
    let analysis = entry(path)?;
    let name = analysis.file_name()?.to_owned();
    Some(analysis.parent()?.parent()?.join("stems").join(name))
}

/// The folder of high-quality stems, a folder per track.
pub fn stems_root() -> Option<PathBuf> {
    cache_dir().map(|d| d.join("stems"))
}

/// The file whose time says when a track's stems were last used.
const LAST_USED: &str = "last-used";

/// Marks the stems in `dir` as just used, so the cache limit keeps them
/// over ones not loaded for longer.
pub(crate) fn touch_stems(dir: &Path) {
    let _ = fs::write(dir.join(LAST_USED), b"");
}

/// A track's stems folder in `root`: its size and when it was last used.
struct StemsEntry {
    path: PathBuf,
    bytes: u64,
    used: std::time::SystemTime,
}

/// The finished stems folders in `root` (not ones still being written).
fn stems_entries(root: &Path) -> Vec<StemsEntry> {
    let Ok(dirs) = fs::read_dir(root) else {
        return Vec::new();
    };
    dirs.flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter(|e| !e.file_name().to_string_lossy().contains(".work"))
        .map(|e| {
            let path = e.path();
            let (mut bytes, mut used) = (0, std::time::SystemTime::UNIX_EPOCH);
            for f in fs::read_dir(&path).into_iter().flatten().flatten() {
                if let Ok(m) = f.metadata() {
                    bytes += m.len();
                    if let Ok(t) = m.modified() {
                        used = used.max(t);
                    }
                }
            }
            StemsEntry { path, bytes, used }
        })
        .collect()
}

/// How many tracks have high-quality stems kept and the bytes they take.
pub fn stems_usage() -> (usize, u64) {
    let entries = stems_root().map(|r| stems_entries(&r)).unwrap_or_default();
    (entries.len(), entries.iter().map(|e| e.bytes).sum())
}

/// Deletes every kept stem folder; returns how many.
pub fn clear_stems() -> usize {
    let entries = stems_root().map(|r| stems_entries(&r)).unwrap_or_default();
    entries
        .iter()
        .filter(|e| fs::remove_dir_all(&e.path).is_ok())
        .count()
}

/// Deletes the stems used longest ago until the rest take at most
/// `limit` bytes, never the ones of `keep` (the track just separated or
/// playing). Returns how many were deleted.
pub fn trim_stems(limit: u64, keep: &[PathBuf]) -> usize {
    let Some(root) = stems_root() else { return 0 };
    let keep: Vec<PathBuf> = keep.iter().filter_map(|p| stems_dir(p)).collect();
    trim_stems_in(&root, limit, &keep)
}

fn trim_stems_in(root: &Path, limit: u64, keep: &[PathBuf]) -> usize {
    let mut entries = stems_entries(root);
    let mut total: u64 = entries.iter().map(|e| e.bytes).sum();
    entries.sort_by_key(|e| e.used);
    let mut deleted = 0;
    for e in entries {
        if total <= limit {
            break;
        }
        if keep.contains(&e.path) {
            continue;
        }
        if fs::remove_dir_all(&e.path).is_ok() {
            total = total.saturating_sub(e.bytes);
            deleted += 1;
        }
    }
    deleted
}

/// Where the overview of the analysis kept at `entry` is kept: a small
/// file beside the analyses, so the library can draw a whole list of
/// mini waveforms without reading every track's full waveform.
fn overview_file(entry: &Path) -> Option<PathBuf> {
    Some(
        entry
            .parent()?
            .parent()?
            .join("overviews")
            .join(entry.file_name()?),
    )
}

/// The overview of `path` (see [`Waveform::overview`]), if it has been
/// analysed as the file is now. Made from the stored analysis and kept
/// the first time it is asked for, so this may take a moment once.
pub fn overview(path: &Path) -> Option<Vec<OverviewSlice>> {
    let file = overview_file(&entry(path)?)?;
    if let Some(o) = fs::read(&file).ok().and_then(|d| decode_overview(&d)) {
        return Some(o);
    }
    let o = load(path)?.waveform.overview(OVERVIEW_SLICES);
    store_overview(&file, &o);
    Some(o)
}

fn store_overview(file: &Path, o: &[OverviewSlice]) {
    if o.is_empty() {
        return;
    }
    let mut data = Vec::with_capacity(16 + o.len() * 4);
    data.extend_from_slice(OVERVIEW_MAGIC);
    data.extend_from_slice(MAGIC);
    data.extend(o.iter().flatten());
    let write = || -> std::io::Result<()> {
        fs::create_dir_all(file.parent().unwrap())?;
        let tmp = file.with_extension(format!("tmp{}", std::process::id()));
        fs::write(&tmp, &data)?;
        fs::rename(&tmp, file)
    };
    if let Err(e) = write() {
        eprintln!("could not keep overview {}: {e}", file.display());
    }
}

fn decode_overview(data: &[u8]) -> Option<Vec<OverviewSlice>> {
    let rest = data.strip_prefix(OVERVIEW_MAGIC)?.strip_prefix(MAGIC)?;
    let (slices, tail) = rest.as_chunks::<4>();
    (tail.is_empty() && !slices.is_empty()).then(|| slices.to_vec())
}

/// The stored analysis of `path`, if it has one for the file as it is now.
pub fn load(path: &Path) -> Option<Analysis> {
    read_analysis(fs::File::open(entry(path)?).ok()?)
}

fn read_analysis(reader: impl Read) -> Option<Analysis> {
    decode(&read_payload(reader).ok()?)
}

fn read_payload(reader: impl Read) -> std::io::Result<Vec<u8>> {
    let mut data = Vec::new();
    ZlibDecoder::new(reader).read_to_end(&mut data)?;
    Ok(data)
}

fn compressed(analysis: &Analysis, compact: bool) -> std::io::Result<Vec<u8>> {
    compress_payload(&encode(analysis, compact))
}

fn compress_payload(payload: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut writer = ZlibEncoder::new(Vec::new(), Compression::fast());
    writer.write_all(payload)?;
    writer.finish()
}

// Shared with headless writers so an existing-cache conversion never
// replaces analysis that another process wrote after we read it.
fn analysis_lock(dir: &Path) -> std::io::Result<fs::File> {
    let file = fs::File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.with_extension("lock"))?;
    file.lock()?;
    Ok(file)
}

fn replace_analysis(entry: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = entry.with_extension(format!("tmp{}", std::process::id()));
    let result = (|| {
        fs::write(&tmp, bytes)?;
        fs::rename(&tmp, entry)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

/// Stores `analysis` of `path`. Failures are ignored: the cache only saves time.
pub fn store(path: &Path, analysis: &Analysis) {
    let Some(entry) = entry(path) else { return };
    let write = || -> std::io::Result<()> {
        let dir = entry.parent().unwrap();
        fs::create_dir_all(dir)?;
        let _lock = analysis_lock(dir)?;
        replace_analysis(&entry, &compressed(analysis, compact_analysis_enabled())?)
    };
    if let Err(e) = write() {
        eprintln!("could not cache analysis of {}: {e}", path.display());
        return;
    }
    if let Some(file) = overview_file(&entry) {
        store_overview(&file, &analysis.waveform.overview(OVERVIEW_SLICES));
    }
}

fn encode(a: &Analysis, compact: bool) -> Vec<u8> {
    let level = if compact
        && a.waveform.bins_per_second == WAVEFORM_RATE
        && a.waveform.levels.len() > COMPACT_LEVEL
    {
        COMPACT_LEVEL
    } else {
        0
    };
    let finest = a.waveform.levels.get(level).map_or(&[][..], |l| &l[..]);
    // The existing format carries the waveform rate. Both rates use the
    // same format and the same musical results.
    let rate = a.waveform.bins_per_second / (1 << level) as f64;
    let mut out = Vec::with_capacity(40 + finest.len() * 8);
    if rate == COMPACT_RATE {
        out.extend_from_slice(COMPACT_MAGIC);
    }
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&a.bpm.to_le_bytes());
    out.extend_from_slice(&a.first_beat.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    // The key's index (0xff for none), and above it the detector's number;
    // entries from before there was a choice of detector say u64::MAX.
    let key = a.key.map_or(0xff, |k| k.index() as u64) | (a.key_detector.id() as u64) << 8;
    out.extend_from_slice(&key.to_le_bytes());
    let (lufs, peak) = a
        .loudness
        .map_or((f64::NAN, f64::NAN), |l| (l.lufs as f64, l.peak as f64));
    out.extend_from_slice(&lufs.to_le_bytes());
    out.extend_from_slice(&peak.to_le_bytes());
    let markers = a.grid.markers();
    out.extend_from_slice(&(markers.len() as u64).to_le_bytes());
    for m in markers {
        out.extend_from_slice(&m.seconds.to_le_bytes());
        out.extend_from_slice(&m.bpm.to_le_bytes());
    }
    // Grid flags: unsure, then from Beat This!, then the grid mode (two bits).
    let flags = u64::from(a.grid_unsure)
        | u64::from(a.neural_beats) << 1
        | u64::from(a.grid_mode.id()) << 2;
    out.extend_from_slice(&flags.to_le_bytes());
    out.extend_from_slice(&(finest.len() as u64).to_le_bytes());
    for b in finest {
        out.extend_from_slice(b);
    }
    // The chroma comes last, so entries from before it was kept still load
    // (without one).
    let chroma = &a.waveform.chroma;
    out.extend_from_slice(&chroma.per_second.to_le_bytes());
    out.extend_from_slice(&(chroma.steps.len() as u64).to_le_bytes());
    for s in &chroma.steps {
        out.extend_from_slice(s);
    }
    // Beat This!'s beats and downbeats after it, likewise.
    for times in [&a.beats, &a.downbeats] {
        out.extend_from_slice(&(times.len() as u64).to_le_bytes());
        for &t in times {
            out.extend_from_slice(&(t as f32).to_le_bytes());
        }
    }
    // The key over time after them, likewise.
    let keys = &a.waveform.keys;
    out.extend_from_slice(&keys.per_second.to_le_bytes());
    out.extend_from_slice(&keys.offset.to_le_bytes());
    out.extend_from_slice(&(keys.steps.len() as u64).to_le_bytes());
    for s in &keys.steps {
        for v in s {
            out.extend_from_slice(&v.to_le_bytes());
        }
    }
    out
}

/// Replace just the waveform in a native record. Leave the analysis bytes
/// before and after it alone, including optional fields appended by readers
/// of the same native format that are newer than this build.
fn compact_payload(data: &[u8]) -> Option<Vec<u8>> {
    const RATE: usize = 24;
    const MARKERS: usize = 56;
    let analysis = decode_native(data)?;
    if analysis.waveform.bins_per_second != WAVEFORM_RATE {
        return None;
    }
    let bins = analysis.waveform.levels.get(COMPACT_LEVEL)?;
    // Number of markers, 16 bytes per marker, then the grid flags.
    let markers = u64::from_le_bytes(data.get(MARKERS..MARKERS + 8)?.try_into().ok()?);
    let count = usize::try_from(markers)
        .ok()?
        .checked_mul(16)?
        .checked_add(MARKERS + 16)?;
    let old_end = analysis
        .waveform
        .levels
        .first()?
        .len()
        .checked_mul(8)?
        .checked_add(count + 8)?;
    let mut result = Vec::new();
    result.extend_from_slice(COMPACT_MAGIC);
    result.extend_from_slice(data.get(..RATE)?);
    result.extend_from_slice(&COMPACT_RATE.to_le_bytes());
    result.extend_from_slice(data.get(RATE + 8..count)?);
    result.extend_from_slice(&(bins.len() as u64).to_le_bytes());
    result.extend(bins.iter().flatten());
    result.extend_from_slice(data.get(old_end..)?);
    Some(result)
}

/// Rebuild only the display data; keep the cached chroma and musical results.
pub fn restore_file_waveform_detail(analysis: &mut Analysis, path: &Path) -> Result<(), String> {
    if needs_waveform_detail(&analysis.waveform) {
        let audio = crate::decode::decode(path)?;
        restore_waveform_detail(&mut analysis.waveform, &audio, || true);
    }
    Ok(())
}

pub(crate) fn needs_waveform_detail(waveform: &Waveform) -> bool {
    waveform.bins_per_second < WAVEFORM_RATE && !waveform.is_empty()
}

pub(crate) fn restore_waveform_detail(
    waveform: &mut Waveform,
    audio: &Audio,
    keep_going: impl Fn() -> bool,
) -> bool {
    if !needs_waveform_detail(waveform) {
        return false;
    }
    let mut maker = WaveformMaker::new(audio.sample_rate, WAVEFORM_RATE);
    for chunk in audio.decoded_chunks() {
        if !keep_going() {
            return false;
        }
        for frame in chunk {
            maker.push(*frame);
        }
    }
    let mut full = maker.finish();
    full.chroma = std::mem::take(&mut waveform.chroma);
    full.keys = std::mem::take(&mut waveform.keys);
    *waveform = full;
    true
}

/// Rewrites readable full-resolution cache files, retaining the smaller
/// existing overviews. Stops between entries when `keep_going` says to stop.
pub fn compact_existing_analysis(
    keep_going: impl Fn() -> bool,
) -> std::io::Result<(usize, u64, usize)> {
    let Some(dir) = analysis_dir().filter(|dir| dir.exists()) else {
        return Ok((0, 0, 0));
    };
    compact_analysis_dir(&dir, keep_going)
}

fn compact_analysis_dir(
    dir: &Path,
    keep_going: impl Fn() -> bool,
) -> std::io::Result<(usize, u64, usize)> {
    let (mut count, mut saved, mut skipped) = (0, 0, 0);
    for entry in fs::read_dir(dir)? {
        if !keep_going() {
            break;
        }
        let entry = entry?;
        let name = entry.file_name();
        let name = name.as_encoded_bytes();
        if name.len() != 16
            || !name.iter().all(u8::is_ascii_hexdigit)
            || !entry.file_type()?.is_file()
        {
            continue;
        }
        let path = entry.path();
        let _lock = analysis_lock(dir)?;
        let result = (|| -> std::io::Result<Option<u64>> {
            let file = fs::File::open(&path)?;
            let before = file.metadata()?;
            let payload = read_payload(file)?;
            if payload.starts_with(COMPACT_MAGIC) {
                return Ok(None);
            }
            if !payload.starts_with(MAGIC) {
                return Err(std::io::Error::other("unreadable or older cache entry"));
            }
            let Some(compact) = compact_payload(&payload) else {
                return Ok(None);
            };
            let bytes = compress_payload(&compact)?;
            if (bytes.len() as u64) >= before.len() {
                return Ok(None);
            }
            // A previous release does not take the writer lock. Skip entries
            // it has already replaced while we were compressing.
            let current = fs::metadata(&path)?;
            if current.len() != before.len() || current.modified()? != before.modified()? {
                return Ok(None);
            }
            replace_analysis(&path, &bytes)?;
            Ok(Some(before.len() - bytes.len() as u64))
        })();
        match result {
            Ok(Some(bytes)) => {
                count += 1;
                saved += bytes;
            }
            Ok(None) => {}
            Err(_) => skipped += 1,
        }
    }
    Ok((count, saved, skipped))
}

fn decode(data: &[u8]) -> Option<Analysis> {
    if let Some(payload) = data.strip_prefix(COMPACT_MAGIC) {
        let analysis = decode_native(payload)?;
        return (analysis.waveform.bins_per_second == COMPACT_RATE).then_some(analysis);
    }
    decode_native(data)
}

fn decode_native(data: &[u8]) -> Option<Analysis> {
    let (magic, rest) = data.split_first_chunk::<8>()?;
    if magic != MAGIC {
        return None;
    }
    let mut rest = rest;
    let mut num = || -> Option<[u8; 8]> {
        let (n, r) = rest.split_first_chunk::<8>()?;
        rest = r;
        Some(*n)
    };
    let bpm = f64::from_le_bytes(num()?);
    let first_beat = f64::from_le_bytes(num()?);
    let bins_per_second = f64::from_le_bytes(num()?);
    let (key, key_detector) = match u64::from_le_bytes(num()?) {
        u64::MAX => (None, Detector::Standard),
        v => (
            Key::from_index((v & 0xff) as u8),
            Detector::from_id((v >> 8) as u8)?,
        ),
    };
    let lufs = f64::from_le_bytes(num()?);
    let peak = f64::from_le_bytes(num()?);
    let loudness = (lufs.is_finite() && peak.is_finite()).then_some(Loudness {
        lufs: lufs as f32,
        peak: peak as f32,
    });
    let markers = u64::from_le_bytes(num()?) as usize;
    let mut grid = Vec::with_capacity(markers.min(4096));
    for _ in 0..markers {
        grid.push(GridMarker {
            seconds: f64::from_le_bytes(num()?),
            bpm: f64::from_le_bytes(num()?),
        });
    }
    let flags = u64::from_le_bytes(num()?);
    let len = u64::from_le_bytes(num()?) as usize;
    let bytes = len.checked_mul(8).filter(|&b| b > 0 && b <= rest.len())?;
    let (bins, after) = rest.split_at(bytes);
    let finest: Vec<WaveformBin> = bins.as_chunks::<8>().0.to_vec();
    let mut waveform = Waveform::from_finest(bins_per_second, finest);
    let (chroma, after) = decode_chroma(after).unwrap_or_default();
    waveform.chroma = chroma;
    let ((beats, downbeats), after) = decode_beats(after).unwrap_or_default();
    waveform.keys = decode_keys(after).unwrap_or_default();
    Some(Analysis {
        waveform,
        key,
        key_detector,
        bpm,
        first_beat,
        grid: BeatGrid::new(grid),
        grid_unsure: flags & 1 != 0,
        neural_beats: flags & 2 != 0,
        grid_mode: GridMode::from_id((flags >> 2 & 3) as u8).unwrap_or_default(),
        beats,
        downbeats,
        loudness,
    })
}

/// The chroma stored after the waveform, and what follows it; None for
/// entries from before.
fn decode_chroma(data: &[u8]) -> Option<(Chroma, &[u8])> {
    let (rate, rest) = data.split_first_chunk::<8>()?;
    let (len, rest) = rest.split_first_chunk::<8>()?;
    let len = u64::from_le_bytes(*len) as usize;
    let bytes = len.checked_mul(12).filter(|&b| b <= rest.len())?;
    let (steps, after) = rest.split_at(bytes);
    let chroma = Chroma {
        per_second: f64::from_le_bytes(*rate),
        steps: steps.as_chunks::<12>().0.to_vec(),
    };
    Some((chroma, after))
}

/// The beats and downbeats stored after the chroma; None for entries from
/// before.
fn decode_beats(data: &[u8]) -> Option<(Beats, &[u8])> {
    let mut rest = data;
    let mut times = || -> Option<Vec<f64>> {
        let (len, r) = rest.split_first_chunk::<8>()?;
        let len = u64::from_le_bytes(*len) as usize;
        let bytes = len.checked_mul(4).filter(|&b| b <= r.len())?;
        let (values, after) = r.split_at(bytes);
        rest = after;
        Some(
            values
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| f64::from(f32::from_le_bytes(*b)))
                .collect(),
        )
    };
    let beats = times()?;
    let downbeats = times()?;
    Some(((beats, downbeats), rest))
}

/// Beat This!'s beats and downbeats, in seconds.
type Beats = (Vec<f64>, Vec<f64>);

/// The key over time stored after the beats; None for entries from before.
fn decode_keys(data: &[u8]) -> Option<KeyTimeline> {
    let (rate, rest) = data.split_first_chunk::<8>()?;
    let (offset, rest) = rest.split_first_chunk::<8>()?;
    let (len, rest) = rest.split_first_chunk::<8>()?;
    let len = u64::from_le_bytes(*len) as usize;
    let bytes = len.checked_mul(24 * 4).filter(|&b| b <= rest.len())?;
    let steps = rest[..bytes]
        .as_chunks::<{ 24 * 4 }>()
        .0
        .iter()
        .map(|c| {
            std::array::from_fn(|k| f32::from_le_bytes(c[k * 4..k * 4 + 4].try_into().unwrap()))
        })
        .collect();
    Some(KeyTimeline {
        per_second: f64::from_le_bytes(*rate),
        offset: f64::from_le_bytes(*offset),
        steps,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn unused_old_analyses_go() {
        let root = std::env::temp_dir().join(format!("opendj-unused-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let dir = root.join("analysis");
        fs::create_dir_all(&dir).unwrap();
        fs::create_dir_all(root.join("overviews")).unwrap();
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(40 * 86_400);
        for name in ["kept", "gone", "new"] {
            fs::write(dir.join(name), vec![0u8; 100]).unwrap();
            fs::write(root.join("overviews").join(name), b"o").unwrap();
            if name != "new" {
                let f = fs::File::options()
                    .write(true)
                    .open(dir.join(name))
                    .unwrap();
                f.set_modified(old).unwrap();
            }
        }
        let wanted = [dir.join("kept")].into_iter().collect();
        assert_eq!(clear_unused_in(&dir, &wanted, 30), (1, 100));
        assert!(dir.join("kept").exists() && dir.join("new").exists());
        assert!(!dir.join("gone").exists() && !root.join("overviews").join("gone").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn the_stems_used_longest_ago_go_first() {
        let root = std::env::temp_dir().join(format!("opendj-stems-trim-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
        for (i, name) in ["a", "b", "c", "d.work1"].iter().enumerate() {
            let dir = root.join(name);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("drums.flac"), vec![0u8; 1000]).unwrap();
            let f = fs::File::options()
                .write(true)
                .open(dir.join("drums.flac"))
                .unwrap();
            // a is the oldest, c the newest.
            f.set_modified(old + std::time::Duration::from_secs(60 * i as u64))
                .unwrap();
        }
        // "a" is kept (playing), so "b" goes, then "c" isn't needed.
        let deleted = trim_stems_in(&root, 2000, &[root.join("a")]);
        assert_eq!(deleted, 1);
        assert!(root.join("a").exists() && root.join("c").exists());
        assert!(!root.join("b").exists());
        // Folders still being written are never counted or deleted.
        assert!(root.join("d.work1").exists());
        // Touching "a" makes it the newest: now "c" goes first.
        touch_stems(&root.join("a"));
        assert_eq!(trim_stems_in(&root, 1500, &[]), 1);
        assert!(root.join("a").exists() && !root.join("c").exists());
        let _ = fs::remove_dir_all(&root);
    }

    use super::*;
    use crate::analysis::analyse;
    use crate::synth;

    #[test]
    fn round_trips_and_notices_changed_files() {
        let dir = std::env::temp_dir().join(format!("opendj-cache-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let track = dir.join("track.wav");
        fs::write(&track, b"first version").unwrap();
        let mut a = analyse(&synth::render_with(124.0, 0.2, 20.0, 1), None);

        let data = encode(&a, false);
        let b = decode(&data).unwrap();
        assert_eq!((b.bpm, b.first_beat, b.key), (a.bpm, a.first_beat, a.key));
        assert!(a.loudness.is_some());
        assert_eq!(b.loudness, a.loudness);
        assert_eq!(b.waveform.levels, a.waveform.levels);
        assert_eq!(b.grid, a.grid);
        assert!(!a.waveform.chroma.steps.is_empty());
        assert_eq!(b.waveform.chroma, a.waveform.chroma);
        // Cut short inside the waveform: nothing; without the chroma (an
        // entry from before it was kept): the rest, without one. (Two empty
        // lists of beats follow it.)
        assert!(!a.waveform.keys.steps.is_empty());
        assert_eq!(b.waveform.keys, a.waveform.keys);
        // Without the key over time (an entry from before it was kept): the
        // rest, without it.
        let key_bytes = 24 + 96 * a.waveform.keys.steps.len();
        let no_keys = decode(&data[..data.len() - key_bytes]).unwrap();
        assert!(no_keys.waveform.keys.steps.is_empty());
        assert_eq!(no_keys.waveform.chroma, a.waveform.chroma);
        let data = &data[..data.len() - key_bytes];
        let chroma_bytes = 16 + 12 * a.waveform.chroma.steps.len() + 16;
        assert!(decode(&data[..data.len() - chroma_bytes - 3]).is_none());
        let old = decode(&data[..data.len() - chroma_bytes]).unwrap();
        assert_eq!(old.waveform.levels, a.waveform.levels);
        assert!(old.waveform.chroma.steps.is_empty());

        // Beat This!'s beats and the grid mode; entries from before them
        // load without.
        a.beats = vec![0.5, 1.0, 1.5];
        a.downbeats = vec![0.5];
        a.grid_mode = crate::gridfit::GridMode::Flexible;
        let data = encode(&a, false);
        let b = decode(&data).unwrap();
        assert_eq!((&b.beats, &b.downbeats), (&a.beats, &a.downbeats));
        assert_eq!(b.grid_mode, a.grid_mode);
        assert_eq!(b.waveform.chroma, a.waveform.chroma);
        let key_bytes = 24 + 96 * a.waveform.keys.steps.len();
        let before_beats = decode(&data[..data.len() - key_bytes - 16 - 4 * 4]).unwrap();
        assert!(before_beats.beats.is_empty());
        assert_eq!(before_beats.waveform.chroma, a.waveform.chroma);

        // Which detector found the key, and keys from before there was a choice.
        a.key_detector = Detector::Neural;
        let b = decode(&encode(&a, false)).unwrap();
        assert_eq!((b.key, b.key_detector), (a.key, Detector::Neural));
        let mut old = encode(&a, false);
        old[32..40].copy_from_slice(&u64::MAX.to_le_bytes());
        let b = decode(&old).unwrap();
        assert_eq!((b.key, b.key_detector), (None, Detector::Standard));

        // Its overview: peaks and RMS across the track, kept small.
        let o = a.waveform.overview(OVERVIEW_SLICES);
        assert_eq!(o.len(), OVERVIEW_SLICES);
        assert!(o
            .iter()
            .all(|[peak, rms, mid, high]| rms <= peak && *mid as u16 + *high as u16 <= 256));
        let mut kept = OVERVIEW_MAGIC.to_vec();
        kept.extend_from_slice(MAGIC);
        kept.extend(o.iter().flatten());
        assert_eq!(decode_overview(&kept).unwrap(), o);
        assert!(decode_overview(&kept[..kept.len() - 1]).is_none());
        assert!(Waveform::default().overview(8).is_empty());

        let first = entry(&track).unwrap();
        fs::write(&track, b"second, longer version").unwrap();
        assert_ne!(entry(&track).unwrap(), first);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn compact_cache_keeps_results_and_can_restore_waveform_detail() {
        let audio = synth::render_with(124.0, 0.2, 5.0, 1);
        let mut full = analyse(&audio, None);
        full.beats = vec![0.5, 1.0];
        full.downbeats = vec![0.5];
        let full_bytes = compressed(&full, false).unwrap();
        let compact_bytes = compressed(&full, true).unwrap();
        assert!(compact_bytes.len() * 2 < full_bytes.len());

        let mut compact = read_analysis(compact_bytes.as_slice()).unwrap();
        assert_eq!(compact.waveform.bins_per_second, 125.0);
        assert_eq!(
            compact.waveform.levels[0],
            full.waveform.levels[COMPACT_LEVEL]
        );
        assert_eq!(compact.waveform.chroma, full.waveform.chroma);
        assert_eq!(compact.waveform.keys, full.waveform.keys);
        assert_eq!(compact.grid, full.grid);
        assert_eq!(compact.loudness, full.loudness);
        assert_eq!(compact.beats, full.beats);
        assert_eq!(compact.downbeats, full.downbeats);
        assert_eq!(
            (compact.bpm, compact.first_beat, compact.key),
            (full.bpm, full.first_beat, full.key)
        );

        assert!(restore_waveform_detail(
            &mut compact.waveform,
            &audio,
            || true
        ));
        assert_eq!(compact.waveform.levels, full.waveform.levels);
        assert_eq!(compact.waveform.chroma, full.waveform.chroma);
        assert_eq!(compact.waveform.keys, full.waveform.keys);
        assert!(!restore_waveform_detail(
            &mut compact.waveform,
            &audio,
            || true
        ));
        assert_eq!(
            read_analysis(compressed(&compact, false).unwrap().as_slice())
                .unwrap()
                .waveform
                .levels,
            full.waveform.levels,
        );
    }

    #[test]
    fn compact_entries_are_a_miss_for_old_readers_and_keep_native_extensions() {
        let full = analyse(&synth::render_with(124.0, 0.2, 5.0, 1), None);
        let mut native = encode(&full, false);
        assert!(decode_native(&native).is_some());
        let future_extension = b"future optional analysis data";
        native.extend_from_slice(future_extension);
        let mut compact = compact_payload(&native).unwrap();
        assert!(compact.starts_with(COMPACT_MAGIC));
        assert!(compact.ends_with(future_extension));
        assert!(decode_native(&compact).is_none());
        assert_eq!(decode(&compact).unwrap().waveform.keys, full.waveform.keys);
        // A new native epoch invalidates full and wrapped entries alike.
        compact[COMPACT_MAGIC.len()] ^= 0xff;
        assert!(decode(&compact).is_none());
        assert!(compact_payload(&compact).is_none());
    }

    #[test]
    fn compaction_can_be_retried_and_leaves_unknown_entries() {
        let dir = test_dir().join("compact-analysis");
        fs::create_dir_all(&dir).unwrap();
        let full = analyse(&synth::render_with(124.0, 0.2, 5.0, 1), None);
        let bytes = compressed(&full, false).unwrap();
        let original = dir.join("0000000000000001");
        let unknown = dir.join("0000000000000002");
        fs::write(&original, &bytes).unwrap();
        fs::write(&unknown, b"unknown format").unwrap();

        assert_eq!(compact_analysis_dir(&dir, || false).unwrap(), (0, 0, 0));
        let (updated, saved, skipped) = compact_analysis_dir(&dir, || true).unwrap();
        assert_eq!((updated, skipped), (1, 1));
        assert!(saved > 0);
        assert_eq!(fs::read(&unknown).unwrap(), b"unknown format");
        assert_eq!(compact_analysis_dir(&dir, || true).unwrap(), (0, 0, 1));
        let decoded = read_analysis(fs::File::open(original).unwrap()).unwrap();
        assert_eq!(decoded.waveform.bins_per_second, 125.0);
        assert_eq!(decoded.grid, full.grid);
        fs::remove_dir_all(dir).unwrap();
    }
}
