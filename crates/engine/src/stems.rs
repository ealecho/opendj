//! Stems: a track split into up to four parts (drums, bass, other and
//! vocals) that play together with their own volume and mute, as in Mixxx 2.6.
//!
//! Stems come from Native Instruments STEM files (`.stem.mp4` / `.stem.m4a`):
//! an MP4 with the full mix as its first audio stream, the four stems as the
//! next four, and a JSON manifest at `moov/udta/stem` naming and colouring
//! them. Or they come from separating an ordinary file with Demucs (see
//! [`separate`]), which leaves four FLAC files in the cache.
//!
//! The full mix stays the track's [`Audio`](crate::track::Audio), for the
//! waveform and analysis; a deck with stems plays their sum instead.

use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};

use crate::background::{self, Task};

use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::codecs::CodecParameters;
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader};
use symphonia::core::io::{MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;

/// Stems per track, as in NI's format and Mixxx.
pub const MAX_STEMS: usize = 5;

/// Stems in an NI STEM file or a Demucs separation.
const FILE_STEMS: usize = 4;

/// Where a drums stem splits into kick (below) and hi-hats (above, with the
/// snares and claps).
pub(crate) const KICK_SPLIT_HZ: f64 = 150.0;

/// The stem (from 0) the hi-hats split from the drums go to, and its name.
pub const HIHAT_STEM: usize = 4;
const HIHAT_NAME: &str = "HiHat";

/// A stem's name and colour (0xRRGGBB).
#[derive(Clone, Debug, PartialEq)]
pub struct StemInfo {
    pub name: String,
    pub color: u32,
}

/// The names and colours of separated stems (drums become Kick and HiHat,
/// see [`split_drums`]), for the stem pads and the Stems waveform: warm
/// drums and vocals (kick red, hi-hats salmon, vocals yellow) against cool
/// music (bass navy, instruments lilac), so stacked stems part by hue. NI
/// STEM files without their own take them too. In NI's order: drums, bass, other ("synth") and vocals.
pub fn default_info() -> Vec<StemInfo> {
    [
        ("Drums", KICK_COLOR),
        ("Bass", 0x3E4A94),
        ("Instru", 0xA58AE8),
        ("Vocal", 0xF2CF6A),
    ]
    .map(|(name, color)| StemInfo {
        name: name.into(),
        color,
    })
    .to_vec()
}

const KICK_COLOR: u32 = 0xC9444A;
const HIHAT_COLOR: u32 = 0xF4A08C;

/// Frames per chunk, as in [`Audio`](crate::track::Audio).
pub(crate) const CHUNK: usize = 1 << 16;

/// One frame of all stems, 16-bit: half the memory of floats, and stems are
/// five times a track's audio.
pub(crate) type StemFrame = [[i16; 2]; MAX_STEMS];

/// How a track's stems were made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quality {
    /// Spleeter, when the track was loaded: quick, with some bleed.
    Fast,
    /// HTDemucs (or an NI STEM file): kept in the cache.
    High,
}

/// A track's stems, filled in while they may already be playing: decoded
/// in order, or separated a chunk at a time from wherever the DJ is.
/// Frames not there yet read as silence, or as the original for separated
/// stems (see [`Stems::mix`]).
pub struct Stems {
    pub info: Vec<StemInfo>,
    pub sample_rate: u32,
    pub quality: Quality,
    /// Separated from the track rather than mastered with it, so they play
    /// as the original minus what is turned down (see [`Stems::mix`]).
    separated: bool,
    chunks: Box<[OnceLock<Box<[StemFrame]>>]>,
    /// How many frames there are expected to be.
    frames: usize,
    decoded: AtomicUsize,
    complete: AtomicBool,
    /// Better stems that replace these once they are there.
    upgrade: OnceLock<Arc<Stems>>,
}

impl Stems {
    fn new(info: Vec<StemInfo>, sample_rate: u32, expected_frames: usize) -> Self {
        Stems {
            info,
            sample_rate,
            quality: Quality::High,
            separated: false,
            chunks: (0..expected_frames / CHUNK + 2)
                .map(|_| OnceLock::new())
                .collect(),
            frames: expected_frames,
            decoded: AtomicUsize::new(0),
            complete: AtomicBool::new(false),
            upgrade: OnceLock::new(),
        }
    }

    /// Separated stems of `frames` frames, filled in by [`Stems::fill`].
    pub(crate) fn separated(
        info: Vec<StemInfo>,
        sample_rate: u32,
        frames: usize,
        quality: Quality,
    ) -> Stems {
        Stems {
            quality,
            separated: true,
            ..Stems::new(info, sample_rate, frames)
        }
    }

    /// Fills chunk `k`, the frames from `k * CHUNK`; the last is complete
    /// once every chunk is filled.
    pub(crate) fn fill(&self, k: usize, frames: Box<[StemFrame]>) {
        let n = frames.len();
        if let Some(slot) = self.chunks.get(k) {
            if slot.set(frames).is_ok() {
                self.decoded.fetch_add(n, Ordering::AcqRel);
            }
        }
    }

    /// Marks the stems as complete.
    pub(crate) fn finish(&self) {
        self.complete.store(true, Ordering::Release);
    }

    /// The stems that play: the upgrade once it is complete, else these.
    pub fn current(&self) -> &Stems {
        match self.upgrade.get() {
            Some(u) if u.is_complete() => u,
            _ => self,
        }
    }

    /// Sets the better stems that replace these: each stretch of them
    /// plays as soon as it is there (see [`Stems::mix_blend`]), and they
    /// are [`Stems::current`] once complete. False if there already are
    /// some, or they don't fit.
    pub fn set_upgrade(&self, stems: Arc<Stems>) -> bool {
        stems.sample_rate == self.sample_rate
            && stems.count() == self.count()
            && self.upgrade.set(stems).is_ok()
    }

    /// The better stems set with [`Stems::set_upgrade`], however far along.
    pub fn upgrade(&self) -> Option<&Arc<Stems>> {
        self.upgrade.get()
    }

    /// Fills the chunks still missing from `from`, which are the same
    /// stems complete (decoded from the cache once a separation that was
    /// filling these is done), and marks these complete.
    pub(crate) fn fill_missing(&self, from: &Stems) {
        if from.sample_rate != self.sample_rate || from.count() != self.count() {
            return;
        }
        for (k, chunk) in from.chunks.iter().enumerate() {
            if let Some(c) = chunk.get() {
                if self.chunks.get(k).is_some_and(|s| s.get().is_none()) {
                    self.fill(k, c.clone());
                }
            }
        }
        self.finish();
    }

    /// Whether frame `i` is there.
    #[inline]
    pub(crate) fn has(&self, i: usize) -> bool {
        self.frame_at(i).is_some()
    }

    /// Whether the frames from `margin` before `i` to `margin` after are
    /// there (the end of the track counts as there).
    pub(crate) fn has_around(&self, i: usize, margin: usize) -> bool {
        if self.is_complete() {
            return true;
        }
        // Past the end of the track there is nothing to wait for.
        let to = (i + margin).min(self.frames.saturating_sub(1));
        let from = i.saturating_sub(margin).min(to);
        (from / CHUNK..=to / CHUNK).all(|k| self.chunks.get(k).is_some_and(|c| c.get().is_some()))
    }

    /// Stems that are already decoded: `frames[i][k]` is stem k's frame i.
    pub fn from_frames(
        info: Vec<StemInfo>,
        sample_rate: u32,
        frames: &[[[f32; 2]; MAX_STEMS]],
    ) -> Arc<Stems> {
        let stems = Stems::new(info, sample_rate, frames.len());
        for (slot, chunk) in stems.chunks.iter().zip(frames.chunks(CHUNK)) {
            let chunk: Box<[StemFrame]> = chunk
                .iter()
                .map(|f| f.map(|[l, r]| [to_i16(l), to_i16(r)]))
                .collect();
            let _ = slot.set(chunk);
        }
        stems.decoded.store(frames.len(), Ordering::Release);
        stems.complete.store(true, Ordering::Release);
        Arc::new(stems)
    }

    pub fn count(&self) -> usize {
        self.info.len().min(MAX_STEMS)
    }

    /// Whether the drums play as kick (first) and hi-hats (fifth, at
    /// [`HIHAT_STEM`]), as [`split_drums`] makes them.
    pub fn drums_split(&self) -> bool {
        self.info.len() == MAX_STEMS && self.info[HIHAT_STEM].name == HIHAT_NAME
    }

    pub fn decoded(&self) -> usize {
        self.decoded.load(Ordering::Acquire)
    }

    pub fn is_complete(&self) -> bool {
        self.complete.load(Ordering::Acquire)
    }

    /// How much of the track is sung along it, `rate` a second, 0 to 255,
    /// from the vocal stem of complete high-quality stems: its share of all
    /// the stems, mapped as the vocal pass's (see [`crate::vocals::to_levels`]).
    /// None for fast stems, stems without
    /// a vocal stem, or before they are complete.
    pub fn vocal_levels(&self, rate: f64) -> Option<Vec<u8>> {
        let s = self.current();
        if s.quality != Quality::High || !s.is_complete() || rate <= 0.0 {
            return None;
        }
        let k = s
            .info
            .iter()
            .take(s.count())
            .position(|i| i.name.to_ascii_lowercase().starts_with("vocal"))?;
        let window = ((f64::from(s.sample_rate) / rate).round() as usize).max(1);
        let n = s.count();
        // Each window's vocal power and all the stems' power.
        let mut power: Vec<(f64, f64)> = Vec::new();
        let mut at = 0usize;
        for chunk in s.chunks.iter() {
            let Some(frames) = chunk.get() else {
                at += CHUNK;
                continue;
            };
            for f in frames.iter() {
                let w = at / window;
                if power.len() <= w {
                    power.resize(w + 1, (0.0, 0.0));
                }
                let p =
                    |[l, r]: [i16; 2]| f64::from(l) * f64::from(l) + f64::from(r) * f64::from(r);
                power[w].0 += p(f[k]);
                power[w].1 += f.iter().take(n).map(|&x| p(x)).sum::<f64>();
                at += 1;
            }
        }
        // The vocals' share of the mix, as the vocal pass finds it, so what
        // bleeds into the vocal stem of a track without a voice stays low
        // instead of being scaled up to the loudest moment.
        let shares: Vec<f32> = power
            .iter()
            .map(|&(v, all)| {
                if all > 1e-9 {
                    (v / all).sqrt() as f32
                } else {
                    0.0
                }
            })
            .collect();
        Some(crate::vocals::to_levels(&shares, rate))
    }

    /// Each stem's peak along the stems that play (see [`Stems::current`]),
    /// `rate` a second, as waveform slices hold levels: the square root of
    /// the peak relative to the loudest stem's, scaled to 0..255. None
    /// until they are complete.
    pub fn levels(&self, rate: f64) -> Option<Vec<[u8; MAX_STEMS]>> {
        let s = self.current();
        if !s.is_complete() || rate <= 0.0 {
            return None;
        }
        let window = ((f64::from(s.sample_rate) / rate).round() as usize).max(1);
        let n = s.count();
        let mut peaks: Vec<[u16; MAX_STEMS]> = Vec::new();
        let mut at = 0usize;
        for chunk in s.chunks.iter() {
            let Some(frames) = chunk.get() else {
                at += CHUNK;
                continue;
            };
            for f in frames.iter() {
                let w = at / window;
                if peaks.len() <= w {
                    peaks.resize(w + 1, [0; MAX_STEMS]);
                }
                for (k, [l, r]) in f.iter().enumerate().take(n) {
                    let v = l.unsigned_abs().max(r.unsigned_abs());
                    peaks[w][k] = peaks[w][k].max(v);
                }
                at += 1;
            }
        }
        let loudest = peaks.iter().flatten().copied().max().unwrap_or(0);
        if loudest == 0 {
            return Some(Vec::new());
        }
        let scale = |v: u16| ((f32::from(v) / f32::from(loudest)).sqrt() * 255.0).round() as u8;
        Some(peaks.into_iter().map(|p| p.map(scale)).collect())
    }

    /// The mix of frame `i` with each stem scaled by its gain. Separated
    /// stems play as `original() − Σ (1 − gain) × stem`: the track itself
    /// at full gains, and the original where the stems aren't separated
    /// yet. Stems from an NI file play as their sum.
    #[inline]
    pub fn mix(
        &self,
        i: usize,
        gains: &[f32; MAX_STEMS],
        original: impl FnOnce() -> [f32; 2],
    ) -> [f32; 2] {
        self.mix_blend(self.ready_upgrade(), 1.0, i, gains, original)
    }

    /// The better stems that take over from these where they are there,
    /// once any are.
    #[inline]
    pub(crate) fn ready_upgrade(&self) -> Option<&Stems> {
        self.upgrade.get().filter(|u| u.decoded() > 0).map(|u| &**u)
    }

    #[inline]
    fn frame_at(&self, i: usize) -> Option<&StemFrame> {
        self.chunks
            .get(i / CHUNK)
            .and_then(OnceLock::get)
            .and_then(|c| c.get(i % CHUNK))
    }

    /// Whether these play as the original less what is turned down.
    pub(crate) fn is_separated(&self) -> bool {
        self.separated
    }

    /// Frame `i` of these stems blended into `up`'s by `w` (0 these, 1
    /// `up`), so the switch to high-quality stems is a short crossfade
    /// rather than a click where a stem is muted. Both separated (as they
    /// always are when one upgrades the other), the blend is of the stems
    /// themselves, under one read of the original. Where `up` isn't there
    /// yet, these play.
    #[inline]
    pub(crate) fn mix_blend(
        &self,
        up: Option<&Stems>,
        w: f32,
        i: usize,
        gains: &[f32; MAX_STEMS],
        original: impl FnOnce() -> [f32; 2],
    ) -> [f32; 2] {
        let (up, w) = match up {
            Some(u) if w >= 1.0 && u.has(i) => return u.mix_blend(None, 0.0, i, gains, original),
            Some(u) if w > 0.0 => (Some(u), w.min(1.0)),
            _ => (None, 0.0),
        };
        if self.separated {
            let mut out = original();
            let a = self.frame_at(i);
            let b = up.filter(|u| u.separated).and_then(|u| u.frame_at(i));
            let (wa, wb) = ((1.0 - w) / 32_768.0, w / 32_768.0);
            for k in 0..MAX_STEMS {
                let cut = 1.0 - gains[k];
                if cut == 0.0 {
                    continue;
                }
                let mut s = [0.0f32; 2];
                if let Some(a) = a {
                    s[0] += a[k][0] as f32 * if b.is_some() { wa } else { 1.0 / 32_768.0 };
                    s[1] += a[k][1] as f32 * if b.is_some() { wa } else { 1.0 / 32_768.0 };
                }
                if let Some(b) = b {
                    let wb = if a.is_some() { wb } else { w / 32_768.0 };
                    s[0] += b[k][0] as f32 * wb;
                    s[1] += b[k][1] as f32 * wb;
                }
                out[0] -= s[0] * cut;
                out[1] -= s[1] * cut;
            }
            return out;
        }
        let sum = |f: Option<&StemFrame>| {
            let mut out = [0.0; 2];
            if let Some(f) = f {
                for (s, g) in f.iter().zip(gains) {
                    out[0] += s[0] as f32 * g;
                    out[1] += s[1] as f32 * g;
                }
            }
            [out[0] / 32_768.0, out[1] / 32_768.0]
        };
        let a = sum(self.frame_at(i));
        match up {
            Some(u) => {
                // Not expected (an NI file isn't upgraded), but kept smooth.
                let b = u.mix_blend(None, 0.0, i, gains, original);
                [a[0] + (b[0] - a[0]) * w, a[1] + (b[1] - a[1]) * w]
            }
            None => a,
        }
    }

    /// Frame `i` of only the stems with a weight, each scaled by it, with
    /// no original under them: what a deck sends into its stem effect (see
    /// `StemFx`). Blended into `up`'s by `w`, as [`Stems::mix_blend`].
    /// Frames not separated yet are silence.
    #[inline]
    pub(crate) fn solo_blend(
        &self,
        up: Option<&Stems>,
        w: f32,
        i: usize,
        weights: &[f32; MAX_STEMS],
    ) -> [f32; 2] {
        let sum = |f: Option<&StemFrame>| {
            let mut out = [0.0; 2];
            if let Some(f) = f {
                for (s, g) in f.iter().zip(weights) {
                    if *g != 0.0 {
                        out[0] += s[0] as f32 * g;
                        out[1] += s[1] as f32 * g;
                    }
                }
            }
            [out[0] / 32_768.0, out[1] / 32_768.0]
        };
        match up.filter(|u| w > 0.0 && u.has(i)) {
            Some(u) if w >= 1.0 => sum(u.frame_at(i)),
            Some(u) => {
                let (a, b) = (sum(self.frame_at(i)), sum(u.frame_at(i)));
                [a[0] + (b[0] - a[0]) * w, a[1] + (b[1] - a[1]) * w]
            }
            None => sum(self.frame_at(i)),
        }
    }

    /// How the stems that play now were made.
    pub fn playing_quality(&self) -> Quality {
        self.current().quality
    }
}

impl std::fmt::Debug for Stems {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Stems({} @ {} Hz)", self.count(), self.sample_rate)
    }
}

/// Converts a sample to 16 bits, clipping.
pub(crate) fn to_i16(x: f32) -> i16 {
    (x * 32_768.0).round().clamp(-32_768.0, 32_767.0) as i16
}

/// One stream being decoded: a file, and which of its audio tracks.
struct Input {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track_id: u32,
    rate: u32,
    frames: Option<u64>,
    queue: VecDeque<[i16; 2]>,
    done: bool,
    buf: Vec<f32>,
}

impl Input {
    /// Opens the `index`th audio track of `path`.
    fn open(path: &Path, index: usize) -> Result<Input, String> {
        let err = |e: Error| format!("{}: {e}", path.display());
        let file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mss = MediaSourceStream::new(Box::new(file), MediaSourceStreamOptions::default());
        let mut hint = Hint::new();
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            hint.with_extension(ext);
        }
        let format = symphonia::default::get_probe()
            .probe(
                &hint,
                mss,
                FormatOptions::default(),
                MetadataOptions::default(),
            )
            .map_err(err)?;
        let track = format
            .tracks()
            .iter()
            .filter(|t| matches!(t.codec_params, Some(CodecParameters::Audio(_))))
            .nth(index)
            .ok_or_else(|| format!("{}: no audio stream {index}", path.display()))?;
        let Some(CodecParameters::Audio(params)) = track.codec_params.clone() else {
            unreachable!("filtered above");
        };
        let decoder = symphonia::default::get_codecs()
            .make_audio_decoder(&params, &AudioDecoderOptions::default())
            .map_err(err)?;
        Ok(Input {
            track_id: track.id,
            rate: params.sample_rate.unwrap_or(0),
            frames: track.num_frames,
            format,
            decoder,
            queue: VecDeque::new(),
            done: false,
            buf: Vec::new(),
        })
    }

    /// Decodes this stream's next packet into the queue.
    fn step(&mut self) -> Result<(), String> {
        loop {
            let packet = match self.format.next_packet() {
                Ok(Some(p)) => p,
                Ok(None) => {
                    self.done = true;
                    return Ok(());
                }
                Err(Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                    self.done = true;
                    return Ok(());
                }
                Err(e) => return Err(e.to_string()),
            };
            if packet.track_id != self.track_id {
                continue;
            }
            let decoded = match self.decoder.decode(&packet) {
                Ok(d) => d,
                Err(Error::DecodeError(_)) => continue,
                Err(e) => return Err(e.to_string()),
            };
            let spec = decoded.spec();
            if self.rate == 0 {
                self.rate = spec.rate();
            }
            let channels = spec.channels().count().max(1);
            decoded.copy_to_vec_interleaved(&mut self.buf);
            for f in self.buf.chunks_exact(channels) {
                let r = if channels > 1 { f[1] } else { f[0] };
                self.queue.push_back([to_i16(f[0]), to_i16(r)]);
            }
            return Ok(());
        }
    }
}

/// Where a track's stems come from.
#[derive(Clone, Debug, PartialEq)]
pub enum StemSource {
    /// An NI STEM file: audio streams 1 to 4 of the file itself.
    NiStem(PathBuf),
    /// One file per stem, in [`default_info`]'s order. The Other stem's
    /// may be missing: it is then what the others leave of the track (see
    /// [`Decode::with_original`]).
    Files(Vec<PathBuf>),
}

/// Where the stems of the file at `path` are, if it has any: the file itself
/// when it is an NI STEM file, else a finished separation in the cache.
pub fn find(path: &Path) -> Option<StemSource> {
    if is_ni_stem(path) {
        return Some(StemSource::NiStem(path.to_owned()));
    }
    let dir = crate::cache::stems_dir(path)?;
    let files = separated_files(&dir);
    let kept = files
        .iter()
        .enumerate()
        .all(|(k, f)| k == OTHER || f.is_file());
    (kept && !is_stale(&dir, &files[0])).then_some(StemSource::Files(files))
}

/// The file that marks a separation as lined up with its track at any
/// sample rate (see [`mark_aligned`]).
const ALIGNED: &str = "aligned";

/// Marks the stems in `dir` as made at the track's own rate, sample for
/// sample with it, and not on the Neural Engine (the mark says "2"; see
/// [`from_the_neural_engine`]).
pub(crate) fn mark_aligned(dir: &Path) {
    let _ = std::fs::write(dir.join(ALIGNED), b"2");
}

/// When HQ stems started running on the Neural Engine on Macs
/// (2026-11-28 02:00 UTC). It computes only in fp16, and its stems came out
/// audibly wrong (14 to 26 dB from the CPU's), so muting one left most of
/// it in.
const NEURAL_ENGINE_FROM: u64 = 1_795_831_200;

/// Whether the stems in `dir` may have been separated on the Neural Engine:
/// marked aligned with the old empty mark on a Mac since it was used. They
/// are made again (on the GPU now).
fn from_the_neural_engine(dir: &Path) -> bool {
    if !cfg!(target_vendor = "apple") {
        return false;
    }
    let mark = dir.join(ALIGNED);
    let Ok(meta) = std::fs::metadata(&mark) else {
        return false;
    };
    let made = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    meta.len() == 0 && made >= NEURAL_ENGINE_FROM
}

/// Whether the stems in `dir` came from a separation that stretched tracks
/// not at 44.1 kHz: before [`ALIGNED`] marks, HTDemucs was told every track
/// was at 44.1 kHz, so its stems drifted off any other track and played
/// over it. 44.1 kHz stems from then are fine; others are made again. So
/// are stems the Neural Engine may have made.
fn is_stale(dir: &Path, first: &Path) -> bool {
    (!dir.join(ALIGNED).is_file() && flac_rate(first).is_some_and(|r| r != 44_100))
        || from_the_neural_engine(dir)
}

/// A FLAC file's sample rate, from its STREAMINFO block (always first).
fn flac_rate(path: &Path) -> Option<u32> {
    let mut head = [0u8; 21];
    File::open(path).ok()?.read_exact(&mut head).ok()?;
    if &head[..4] != b"fLaC" || head[4] & 0x7F != 0 {
        return None;
    }
    // Marker, block header, min/max block size and min/max frame size,
    // then the rate in 20 bits.
    Some(u32::from(head[18]) << 12 | u32::from(head[19]) << 4 | u32::from(head[20]) >> 4)
}

/// Whether `path` is named like an NI STEM file.
pub fn is_ni_stem(path: &Path) -> bool {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    name.ends_with(".stem.mp4") || name.ends_with(".stem.m4a")
}

/// Where the Other stem is in [`separated_files`]. Separations from v1.0
/// don't keep it: it is the track less the other three, so leaving it out
/// saves a quarter of the space.
pub(crate) const OTHER: usize = 2;

/// The four files a separation into `dir` leaves (or three, see [`OTHER`]).
fn separated_files(dir: &Path) -> Vec<PathBuf> {
    ["drums", "bass", "other", "vocals"]
        .iter()
        .map(|s| dir.join(format!("{s}.flac")))
        .collect()
}

/// Opens `source`'s stems; they decode as [`Decode::run`] goes.
pub struct Decode {
    stems: Arc<Stems>,
    inputs: Vec<Input>,
    /// The stem each input is (by index into a frame).
    places: Vec<usize>,
    /// Whether the Other stem is made from the track (see
    /// [`Decode::with_original`]), with the track once given.
    derive: bool,
    original: Option<Arc<crate::track::Audio>>,
    /// Splits the first stem, drums, into kick and hi-hats (see
    /// [`split_drums`]).
    split: Option<crate::dsp::Lr4>,
}

/// Splits a drums frame into kick (through `low`) and hi-hats, the rest: the
/// two add up to the drums exactly, so taking both out of a separated track
/// takes out the drums and nothing else.
pub(crate) fn split(low: &mut crate::dsp::Lr4, drums: [f32; 2]) -> ([f32; 2], [f32; 2]) {
    let kick = low.process(drums);
    (kick, [drums[0] - kick[0], drums[1] - kick[1]])
}

/// With the usual four stems, the drums stem (first) becomes a kick stem and
/// a fifth, hi-hat stem takes the rest of the kit.
pub(crate) fn split_drums(info: &mut Vec<StemInfo>) -> bool {
    if info.len() != FILE_STEMS || !info[0].name.eq_ignore_ascii_case("drums") {
        return false;
    }
    info[0].name = "Kick".into();
    info.push(StemInfo {
        name: HIHAT_NAME.into(),
        color: HIHAT_COLOR,
    });
    true
}

impl Decode {
    pub fn open(source: &StemSource) -> Result<Decode, String> {
        let (inputs, info) = match source {
            StemSource::NiStem(path) => {
                let info = read_manifest(path).unwrap_or_else(default_info);
                let inputs = (1..=FILE_STEMS)
                    .map(|i| Input::open(path, i))
                    .collect::<Result<Vec<_>, _>>()?;
                (inputs, info)
            }
            StemSource::Files(files) => {
                let inputs = files
                    .iter()
                    .enumerate()
                    .filter(|(k, f)| *k != OTHER || f.is_file())
                    .map(|(_, f)| Input::open(f, 0))
                    .collect::<Result<Vec<_>, _>>()?;
                (inputs, default_info())
            }
        };
        let derive = matches!(source, StemSource::Files(f) if f.len() == FILE_STEMS)
            && inputs.len() == FILE_STEMS - 1;
        let places = (0..FILE_STEMS)
            .filter(|&k| !(derive && k == OTHER))
            .collect();
        let rate = inputs[0].rate;
        if rate == 0 || inputs.iter().any(|i| i.rate != rate) {
            return Err("stems have different or unknown sample rates".into());
        }
        let expected = inputs.iter().filter_map(|i| i.frames).max().unwrap_or(0) as usize;
        let mut info = info;
        info.truncate(inputs.len() + usize::from(derive));
        let split =
            split_drums(&mut info).then(|| crate::dsp::Lr4::lowpass(rate as f64, KICK_SPLIT_HZ));
        let mut stems = Stems::new(info, rate, expected.max(CHUNK));
        stems.separated = matches!(source, StemSource::Files(_));
        Ok(Decode {
            stems: Arc::new(stems),
            inputs,
            places,
            derive,
            original: None,
            split,
        })
    }

    /// The track the stems are of, which a separation that didn't keep
    /// its Other stem ([`OTHER`]) needs: Other is then the track less the
    /// other stems, so all of them still add up to it.
    pub fn with_original(mut self, audio: Arc<crate::track::Audio>) -> Self {
        self.original = Some(audio);
        self
    }

    pub fn stems(&self) -> &Arc<Stems> {
        &self.stems
    }

    /// Decodes to the end; stops early (with an error) if `keep_going`
    /// returns false.
    pub fn run(mut self, mut keep_going: impl FnMut() -> bool) -> Result<Arc<Stems>, String> {
        if self.derive && self.original.is_none() {
            return Err("these stems need their track".into());
        }
        let stems = self.stems.clone();
        let mut at = 0usize;
        let mut buf: Vec<StemFrame> = Vec::with_capacity(CHUNK);
        let mut chunk = 0;
        let mut publish = |buf: &mut Vec<StemFrame>| {
            if buf.is_empty() {
                return;
            }
            let n = buf.len();
            let frames = std::mem::replace(buf, Vec::with_capacity(CHUNK));
            if let Some(slot) = stems.chunks.get(chunk) {
                let _ = slot.set(frames.into_boxed_slice());
                chunk += 1;
                stems.decoded.fetch_add(n, Ordering::AcqRel);
            }
        };
        loop {
            // Feed the stream that is furthest behind, so the queues stay short.
            let next = self
                .inputs
                .iter_mut()
                .filter(|i| !i.done)
                .min_by_key(|i| i.queue.len());
            let Some(input) = next else { break };
            input.step()?;
            // Frames all stems have reached are ready; a stream that ended
            // early plays silence from there.
            loop {
                let all = self.inputs.iter().all(|i| !i.queue.is_empty() || i.done);
                let any = self.inputs.iter().any(|i| !i.queue.is_empty());
                if !(all && any) {
                    break;
                }
                let mut frame = [[0i16; 2]; MAX_STEMS];
                for (k, i) in self.places.iter().zip(self.inputs.iter_mut()) {
                    frame[*k] = i.queue.pop_front().unwrap_or_default();
                }
                if let Some(track) = self.original.as_ref().filter(|_| self.derive) {
                    // The track may still be decoding as it loads.
                    while !track.is_complete() && track.decoded() <= at {
                        if !keep_going() {
                            return Err("stem decoding cancelled".into());
                        }
                        std::thread::sleep(std::time::Duration::from_millis(2));
                    }
                    let orig = track.frame(at);
                    frame[OTHER] = std::array::from_fn(|c| {
                        let rest: f32 = (0..FILE_STEMS)
                            .filter(|&k| k != OTHER)
                            .map(|k| f32::from(frame[k][c]) / 32_768.0)
                            .sum();
                        to_i16(orig[c] - rest)
                    });
                }
                at += 1;
                if let Some(low) = &mut self.split {
                    let drums = frame[0].map(|v| v as f32 / 32_768.0);
                    let (kick, hats) = split(low, drums);
                    frame[0] = kick.map(to_i16);
                    frame[FILE_STEMS] = hats.map(to_i16);
                }
                buf.push(frame);
                if buf.len() == CHUNK {
                    publish(&mut buf);
                    if !keep_going() {
                        return Err("stem decoding cancelled".into());
                    }
                }
            }
        }
        publish(&mut buf);
        self.stems.complete.store(true, Ordering::Release);
        Ok(self.stems)
    }
}

/// Reads an MP4 box header at the reader's position: size and type, with
/// the size counting the header. None at the end of the file.
fn box_header(f: &mut (impl Read + Seek), end: u64) -> Option<(u64, [u8; 4], u64)> {
    let start = f.stream_position().ok()?;
    if start + 8 > end {
        return None;
    }
    let mut h = [0u8; 8];
    f.read_exact(&mut h).ok()?;
    let mut size = u32::from_be_bytes(h[..4].try_into().unwrap()) as u64;
    let kind: [u8; 4] = h[4..].try_into().unwrap();
    let mut header = 8;
    if size == 1 {
        let mut big = [0u8; 8];
        f.read_exact(&mut big).ok()?;
        size = u64::from_be_bytes(big);
        header = 16;
    } else if size == 0 {
        size = end - start;
    }
    (size >= header).then_some((start + size, kind, start + header))
}

/// Finds the box at `path` (e.g. `moov`, `udta`, `stem`) in `f` and returns its
/// contents.
fn find_box(f: &mut (impl Read + Seek), path: &[&[u8; 4]]) -> Option<Vec<u8>> {
    let mut end = f.seek(SeekFrom::End(0)).ok()?;
    f.seek(SeekFrom::Start(0)).ok()?;
    let mut path = path.iter();
    let mut want = path.next()?;
    while let Some((next, kind, body)) = box_header(f, end) {
        if &kind == *want {
            match path.next() {
                Some(w) => {
                    want = w;
                    end = next;
                    f.seek(SeekFrom::Start(body)).ok()?;
                }
                None => {
                    let mut data = vec![0u8; (next - body).min(1 << 20) as usize];
                    f.read_exact(&mut data).ok()?;
                    return Some(data);
                }
            }
        } else {
            f.seek(SeekFrom::Start(next)).ok()?;
        }
    }
    None
}

/// The stem names and colours from an NI STEM file's manifest.
pub fn read_manifest(path: &Path) -> Option<Vec<StemInfo>> {
    let mut f = File::open(path).ok()?;
    let data = find_box(&mut f, &[b"moov", b"udta", b"stem"])?;
    parse_manifest(&data)
}

fn parse_manifest(data: &[u8]) -> Option<Vec<StemInfo>> {
    let json: serde_json::Value = serde_json::from_slice(data).ok()?;
    let stems = json.get("stems")?.as_array()?;
    let info: Vec<StemInfo> = stems
        .iter()
        .take(MAX_STEMS)
        .zip(default_info())
        .map(|(s, default)| StemInfo {
            name: s
                .get("name")
                .and_then(|n| n.as_str())
                .filter(|n| !n.is_empty())
                .map_or(default.name, str::to_owned),
            color: s
                .get("color")
                .and_then(|c| c.as_str())
                .and_then(|c| c.strip_prefix('#'))
                .filter(|c| c.len() == 6)
                .and_then(|c| u32::from_str_radix(c, 16).ok())
                .unwrap_or(default.color),
        })
        .collect();
    (!info.is_empty()).then_some(info)
}

/// How a separation is going.
#[derive(Clone, Debug, PartialEq)]
pub enum Separation {
    /// In the queue, after the one running.
    Waiting,
    Running,
    Done,
    Failed(String),
}

/// Separations asked for this session, by file.
static JOBS: Mutex<Option<HashMap<PathBuf, Separation>>> = Mutex::new(None);

/// How the separation of `path` is going, if one was asked for.
pub fn separation(path: &Path) -> Option<Separation> {
    JOBS.lock().unwrap().as_ref()?.get(path).cloned()
}

/// Every separation asked for this session and how it is going.
pub fn separations() -> Vec<(PathBuf, Separation)> {
    JOBS.lock()
        .unwrap()
        .as_ref()
        .map(|j| j.iter().map(|(p, s)| (p.clone(), s.clone())).collect())
        .unwrap_or_default()
}

fn set_job(path: &Path, state: Separation) {
    JOBS.lock()
        .unwrap()
        .get_or_insert_with(HashMap::new)
        .insert(path.to_owned(), state);
}

fn forget_job(path: &Path) {
    if let Some(j) = JOBS.lock().unwrap().as_mut() {
        j.remove(path);
    }
}

type Done = Box<dyn FnOnce(Result<StemSource, String>) + Send>;

/// The track's audio on the decks that have it, each with its play
/// position (a frame), the deck to start from first; asked as its
/// separation starts (see [`crate::separation::separate_hq_watched`]).
pub type Live = Box<dyn Fn() -> Vec<(Arc<crate::track::Audio>, usize)> + Send>;

/// Separations waiting, in the order they will run.
static QUEUE: Mutex<VecDeque<(PathBuf, Live, Done)>> = Mutex::new(VecDeque::new());
static ADDED: Condvar = Condvar::new();
/// Longest rest between two of the model's chunks while a deck plays.
const MOST_CHUNK_REST: std::time::Duration = std::time::Duration::from_secs(5);

/// Waits while a deck is loading a track (see [`crate::loader::loading`]),
/// for at most [`MOST_LOAD_WAIT`], so the load has the disk, the cores
/// and the GPU to itself.
fn wait_for_loads(keep_going: impl Fn() -> bool) {
    let until = std::time::Instant::now() + MOST_LOAD_WAIT;
    while crate::loader::loading() && keep_going() && std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

/// The longest a separation waits for decks loading at a time: loads
/// end within seconds, but a DJ loading track after track mustn't hold
/// stems off for ever.
const MOST_LOAD_WAIT: std::time::Duration = std::time::Duration::from_secs(20);

/// While a deck plays (and the DJ hasn't chosen Keep going), rests as long
/// as the last chunk took, up to [`MOST_CHUNK_REST`]: separating then takes
/// about twice as long and leaves the GPU and the cores free half the
/// time. Ends early when the deck stops or the separation is stopped.
fn rest_between_chunks(worked: std::time::Duration, keep_going: impl Fn() -> bool) {
    let until = std::time::Instant::now() + worked.min(MOST_CHUNK_REST);
    while background::slow_down() && keep_going() && std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

/// The separation running and how far it is (0 to 1).
static RUNNING: Mutex<Option<(PathBuf, f32)>> = Mutex::new(None);
/// Moves on with each [`stop_separations`]; a separation started before
/// gives up.
static STOPS: AtomicU64 = AtomicU64::new(0);

/// Separates the file at `path` into high-quality stems in the background
/// (see [`crate::separation::separate_hq`]), leaving FLAC files in the
/// cache where [`find`] looks. One runs at a time (each takes the GPU or
/// every core); the rest wait their turn. A deck with the track (`live`)
/// gets its stems a stretch at a time from where it plays. `done` is
/// called with the result when it finishes, unless it was stopped.
pub fn separate(
    path: &Path,
    live: impl Fn() -> Vec<(Arc<crate::track::Audio>, usize)> + Send + 'static,
    done: impl FnOnce(Result<StemSource, String>) + Send + 'static,
) {
    queue(path, Box::new(live), Box::new(done), false);
}

/// As [`separate`], but ahead of every separation waiting (a track just
/// loaded on a deck, wanted before a batch from Analyze); one already
/// waiting moves to the front.
pub fn separate_first(
    path: &Path,
    live: impl Fn() -> Vec<(Arc<crate::track::Audio>, usize)> + Send + 'static,
    done: impl FnOnce(Result<StemSource, String>) + Send + 'static,
) {
    queue(path, Box::new(live), Box::new(done), true);
}

fn queue(path: &Path, live: Live, done: Done, first: bool) {
    match separation(path) {
        Some(Separation::Running) => return,
        Some(Separation::Waiting) => {
            if first {
                let mut q = QUEUE.lock().unwrap();
                if let Some(i) = q.iter().position(|(p, _, _)| p == path) {
                    let job = q.remove(i).expect("found above");
                    q.push_front(job);
                }
            }
            return;
        }
        _ => {}
    }
    if let Err(e) = start_worker() {
        set_job(path, Separation::Failed(e.to_string()));
        return;
    }
    set_job(path, Separation::Waiting);
    let mut q = QUEUE.lock().unwrap();
    let job = (path.to_owned(), live, done);
    if first {
        q.push_front(job);
    } else {
        q.push_back(job);
    }
    drop(q);
    ADDED.notify_one();
}

/// Starts the separation thread, once.
fn start_worker() -> Result<(), String> {
    static WORKER: OnceLock<Result<(), String>> = OnceLock::new();
    WORKER
        .get_or_init(|| {
            std::thread::Builder::new()
                .name("stem-separation".into())
                // The models' deep call chains (unoptimised builds, the
                // GPU set-up on a phone or tablet) outgrow the 2 MB default.
                .stack_size(16 * 1024 * 1024)
                .spawn(separate_queued)
                .map(|_| ())
                .map_err(|e| e.to_string())
        })
        .clone()
}

/// Set by [`warm_up_when_idle`] until the separation thread has done it.
static WARM_UP: AtomicBool = AtomicBool::new(false);

/// Gets HTDemucs ready on the GPU ([`crate::separation::warm_up`]) on the
/// separation thread, once nothing is waiting there and high-quality
/// stems aren't paused, so the first stems a DJ asks for start seconds
/// sooner. For a while after the app starts, when the model has been
/// downloaded before.
pub fn warm_up_when_idle() {
    if crate::separation::model(crate::separation::HTDEMUCS).is_none() || start_worker().is_err() {
        return;
    }
    WARM_UP.store(true, Ordering::Relaxed);
    let _q = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    ADDED.notify_one();
}

/// The separation thread: one file after another, pausing between the
/// model's chunks while the DJ has HQ stems paused. It runs at low
/// priority, and while a deck plays (with While a deck plays on Slow
/// down) it rests between chunks, so the decks, the waveforms and the
/// rest of the UI get the GPU and the cores first; not while a deck waits
/// for this track's stems.
fn separate_queued() {
    background::lower_priority();
    loop {
        let (path, live, done) = {
            let mut q = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if let Some(next) = q.pop_front() {
                    break next;
                }
                if !background::held(Task::Stems) && WARM_UP.swap(false, Ordering::Relaxed) {
                    drop(q);
                    crate::separation::warm_up();
                    q = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
                    continue;
                }
                q = ADDED.wait(q).unwrap_or_else(|e| e.into_inner());
            }
        };
        let stop = STOPS.load(Ordering::Relaxed);
        let keep_going = || STOPS.load(Ordering::Relaxed) == stop;
        background::wait_while_held(Task::Stems, keep_going);
        // A track loading (often this one) first: it reads the file and
        // analyses it, and the deck takes these stems once it has it.
        wait_for_loads(keep_going);
        if !keep_going() {
            continue;
        }
        // One heavy job across openDJ processes: a command-line batch
        // finishes its track first (it stops as soon as a deck plays).
        let _heavy = background::heavy_lock();
        set_job(&path, Separation::Running);
        *RUNNING.lock().unwrap() = Some((path.clone(), 0.0));
        let mut chunk_started = std::time::Instant::now();
        let mut progress = |done: usize, total: usize| {
            if let Some((_, p)) = RUNNING.lock().unwrap().as_mut() {
                *p = done as f32 / total.max(1) as f32;
            }
            if live().is_empty() {
                rest_between_chunks(chunk_started.elapsed(), keep_going);
            }
            background::wait_while_held(Task::Stems, keep_going);
            wait_for_loads(keep_going);
            chunk_started = std::time::Instant::now();
        };
        let on_decks = live();
        let result =
            crate::separation::separate_hq_watched(&path, &on_decks, &mut progress, &keep_going);
        drop(on_decks);
        *RUNNING.lock().unwrap() = None;
        if !keep_going() {
            forget_job(&path);
            continue;
        }
        set_job(
            &path,
            match &result {
                Ok(_) => Separation::Done,
                Err(e) => Separation::Failed(e.clone()),
            },
        );
        done(result);
    }
}

/// The separation running and how far it is (0 to 1).
pub fn separating() -> Option<(PathBuf, f32)> {
    RUNNING.lock().unwrap().clone()
}

/// The files waiting to be separated, in the order they will run.
pub fn separations_waiting() -> Vec<PathBuf> {
    QUEUE
        .lock()
        .unwrap()
        .iter()
        .map(|(p, _, _)| p.clone())
        .collect()
}

/// Moves a waiting file to the front of the queue.
pub fn separate_next(path: &Path) {
    let mut q = QUEUE.lock().unwrap();
    if let Some(at) = q.iter().position(|(p, _, _)| p == path) {
        if let Some(job) = q.remove(at) {
            q.push_front(job);
        }
    }
}

/// Stops the separation running and drops those waiting.
pub fn stop_separations() {
    STOPS.fetch_add(1, Ordering::Relaxed);
    let dropped: Vec<PathBuf> = QUEUE.lock().unwrap().drain(..).map(|(p, _, _)| p).collect();
    for p in dropped {
        forget_job(&p);
    }
}

/// The command that runs Demucs. `OPENDJ_DEMUCS` overrides it; otherwise
/// the first `demucs` program found (see [`search_dirs`]), else the first
/// Python there that has the `demucs` module, else `python3 -m demucs`
/// (`py -m demucs`, through the Python launcher, on Windows).
fn demucs_command() -> Command {
    crate::process::background(find_demucs())
}

fn find_demucs() -> Command {
    use crate::process::exe_name;
    if let Some(cmd) = std::env::var_os("OPENDJ_DEMUCS") {
        return Command::new(cmd);
    }
    // Remembered once found, so later separations skip the search. Not
    // finding it is not remembered: it may be installed while the app runs.
    static FOUND: Mutex<Option<(PathBuf, bool)>> = Mutex::new(None);
    let mut found = FOUND.lock().unwrap();
    if found.is_none() {
        let dirs = search_dirs();
        *found = dirs
            .iter()
            .map(|d| d.join(exe_name("demucs")))
            .find(|p| p.is_file())
            .map(|p| (p, false))
            .or_else(|| {
                dirs.iter()
                    .flat_map(|d| PYTHONS.iter().map(move |p| d.join(exe_name(p))))
                    .filter(|p| p.is_file())
                    .find(|p| has_demucs_module(p))
                    .map(|p| (p, true))
            });
    }
    match found.as_ref() {
        Some((program, false)) => Command::new(program),
        Some((python, true)) => {
            let mut c = Command::new(python);
            c.args(["-m", "demucs"]);
            c
        }
        None => {
            let mut c = Command::new(if cfg!(windows) { "py" } else { "python3" });
            c.args(["-m", "demucs"]);
            c
        }
    }
}

/// The names Python goes by. Windows' python.org installer makes only
/// `python.exe` (its `python3.exe` is usually the Microsoft Store's stand-in).
const PYTHONS: &[&str] = if cfg!(windows) {
    &["python"]
} else {
    &["python3"]
};

/// Where `pip install demucs` may have put Demucs. An app opened from the
/// Finder or a desktop menu doesn't get the PATH set up by the user's shell
/// profile, so this asks the login shell for it and adds the usual Homebrew,
/// python.org, pip `--user`, pyenv and conda folders (on Windows, the
/// python.org installer's folders and their `Scripts`).
fn search_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    if let Some(path) = login_shell_path() {
        dirs.extend(std::env::split_paths(&path));
    }
    let home = crate::paths::home_dir();
    for d in ["/opt/homebrew/bin", "/usr/local/bin"] {
        dirs.push(d.into());
    }
    let mut globbed = |parent: PathBuf, tail: &str| {
        if let Ok(entries) = std::fs::read_dir(&parent) {
            let mut found: Vec<_> = entries.flatten().map(|e| e.path().join(tail)).collect();
            // Newest version first.
            found.sort();
            dirs.extend(found.into_iter().rev());
        }
    };
    globbed(
        "/Library/Frameworks/Python.framework/Versions".into(),
        "bin",
    );
    if cfg!(windows) {
        // python.org installs into %LOCALAPPDATA%\Programs\Python\Python3xx,
        // pip --user into %APPDATA%\Python\Python3xx\Scripts.
        if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
            let base = local.join("Programs").join("Python");
            globbed(base.clone(), "Scripts");
            globbed(base, "");
        }
        if let Some(roaming) = std::env::var_os("APPDATA").map(PathBuf::from) {
            globbed(roaming.join("Python"), "Scripts");
        }
    }
    if let Some(home) = &home {
        globbed(home.join("Library/Python"), "bin");
        for d in [
            ".local/bin",
            ".pyenv/shims",
            "miniconda3/bin",
            "anaconda3/bin",
            "miniforge3/bin",
        ] {
            dirs.push(home.join(d));
        }
    }
    let mut seen = std::collections::HashSet::new();
    dirs.retain(|d| d.is_dir() && seen.insert(d.clone()));
    dirs
}

/// The PATH the user's shell sets up, read from an interactive login shell.
/// Gives up after a few seconds, in case the profile waits for input.
fn login_shell_path() -> Option<String> {
    let shell = std::env::var_os("SHELL")?;
    let mut child = Command::new(shell)
        .args(["-ilc", "printf '\\n@@PATH@@%s@@PATH@@' \"$PATH\""])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while child.try_wait().ok()?.is_none() {
        if std::time::Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let mut out = String::new();
    child.stdout.take()?.read_to_string(&mut out).ok()?;
    let (_, rest) = out.rsplit_once("@@PATH@@")?.0.rsplit_once("@@PATH@@")?;
    Some(rest.to_owned())
}

/// Whether the Python at `python` can import Demucs.
fn has_demucs_module(python: &Path) -> bool {
    crate::process::background(Command::new(python))
        .args(["-c", "import demucs"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Separates the file at `path` with the Demucs command, into the cache.
pub(crate) fn run_demucs(path: &Path) -> Result<StemSource, String> {
    let dir = crate::cache::stems_dir(path).ok_or("no cache folder")?;
    let work = dir.with_extension(format!("work{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let out = demucs_command()
        .args(["-n", "htdemucs", "--flac", "-o"])
        .arg(&work)
        .arg(path)
        .output()
        .map_err(|e| format!("could not run Demucs ({e}); install it with `pip install demucs`"))?;
    if !out.status.success() {
        let _ = std::fs::remove_dir_all(&work);
        let err = String::from_utf8_lossy(&out.stderr);
        let last = err.lines().rev().find(|l| !l.trim().is_empty());
        return Err(match last {
            Some(l) if l.contains("No module named demucs") => {
                "Demucs is not installed; install it with `pip install demucs`".into()
            }
            Some(l) => format!("Demucs failed: {}", l.trim()),
            None => format!("Demucs failed ({})", out.status),
        });
    }
    // Demucs writes <out>/htdemucs/<file name without extension>/<stem>.flac.
    let name = path.file_stem().unwrap_or_default();
    let made = work.join("htdemucs").join(name);
    let files = separated_files(&made);
    if !files.iter().all(|f| f.is_file()) {
        let _ = std::fs::remove_dir_all(&work);
        return Err("Demucs finished but left no stems".into());
    }
    // Demucs writes at its own 44.1 kHz; a deck only takes stems at the
    // track's rate.
    let conformed = (|| -> Result<(), String> {
        let rate = crate::decode::Decoder::open(path)?.audio().sample_rate;
        for f in &files {
            if flac_rate(f) != Some(rate) {
                crate::separation::resample_flac(f, rate)?;
            }
        }
        Ok(())
    })();
    if let Err(e) = conformed {
        let _ = std::fs::remove_dir_all(&work);
        return Err(e);
    }
    mark_aligned(&made);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::rename(&made, &dir).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_dir_all(&work);
    Ok(StemSource::Files(separated_files(&dir)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vocal_levels_come_from_the_vocal_stem() {
        let rate = 1000;
        let frames: Vec<[[f32; 2]; MAX_STEMS]> = (0..3 * rate)
            .map(|i| {
                let mut f = [[0.0; 2]; MAX_STEMS];
                f[1] = [0.3, 0.3];
                // Silent, then singing over the bass, then a whisper.
                f[3] = match i / rate {
                    0 => [0.0, 0.0],
                    1 => [0.9, -0.9],
                    _ => [0.03, 0.03],
                };
                f
            })
            .collect();
        let stems = Stems::from_frames(default_info(), rate as u32, &frames);
        let v = stems.vocal_levels(10.0).unwrap();
        assert_eq!(v.len(), 30);
        assert_eq!((v[5], v[15], v[25]), (0, 255, 0));
    }

    #[test]
    fn levels_follow_each_stem() {
        // One second each: bass loud then vocals at a quarter.
        let rate = 1000;
        let frames: Vec<[[f32; 2]; MAX_STEMS]> = (0..2 * rate)
            .map(|i| {
                let mut f = [[0.0; 2]; MAX_STEMS];
                if i < rate {
                    f[1] = [0.8, -0.8];
                } else {
                    f[3] = [0.2, 0.2];
                }
                f
            })
            .collect();
        let stems = Stems::from_frames(default_info(), rate as u32, &frames);
        let levels = stems.levels(10.0).unwrap();
        assert_eq!(levels.len(), 20);
        assert_eq!(levels[0], [0, 255, 0, 0, 0]);
        // A quarter of the loudest: half, as a square root.
        assert_eq!(levels[15], [0, 0, 0, 128, 0]);
    }
    use crate::decode::tests::write_wav;

    #[test]
    fn manifest_names_and_colours() {
        let json = br##"{"version":1,"mastering_dsp":{},"stems":[
            {"name":"Kick","color":"#FF0000"},{"name":"Bass","color":"#00FF00"},
            {"name":"","color":"bad"},{"name":"Vox","color":"#0000FF"}]}"##;
        let info = parse_manifest(json).unwrap();
        assert_eq!(info.len(), 4);
        assert_eq!(info[0].name, "Kick");
        assert_eq!(info[0].color, 0xFF0000);
        // Missing values take NI's defaults.
        assert_eq!(info[2].name, "Instru");
        assert_eq!(info[2].color, 0xA58AE8);
        assert_eq!(info[3].color, 0x0000FF);
    }

    #[test]
    fn finds_the_manifest_box() {
        let manifest = br##"{"stems":[{"name":"A","color":"#010203"}]}"##;
        let mut stem_box = Vec::new();
        stem_box.extend_from_slice(&(8 + manifest.len() as u32).to_be_bytes());
        stem_box.extend_from_slice(b"stem");
        stem_box.extend_from_slice(manifest);
        let wrap = |kind: &[u8; 4], body: &[u8]| {
            let mut v = (8 + body.len() as u32).to_be_bytes().to_vec();
            v.extend_from_slice(kind);
            v.extend_from_slice(body);
            v
        };
        let mut file = wrap(b"ftyp", b"M4A mp42");
        file.extend(wrap(b"mdat", &[0; 32]));
        let mut moov = wrap(b"mvhd", &[0; 20]);
        moov.extend(wrap(b"udta", &stem_box));
        file.extend(wrap(b"moov", &moov));
        let mut cur = std::io::Cursor::new(file);
        let data = find_box(&mut cur, &[b"moov", b"udta", b"stem"]).unwrap();
        let info = parse_manifest(&data).unwrap();
        assert_eq!(info[0].name, "A");
        assert_eq!(info[0].color, 0x010203);
        assert!(find_box(&mut cur, &[b"moov", b"trak"]).is_none());
    }

    #[test]
    fn decodes_and_mixes_separate_stem_files() {
        let dir = std::env::temp_dir().join(format!("opendj-stems-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let files: Vec<PathBuf> = (0..4)
            .map(|k| {
                let p = dir.join(format!("{k}.wav"));
                // Stem k is a constant level (k + 1) / 10 on the left, and its
                // negative on the right; the last stem is shorter.
                let n = if k == 3 { 50_000 } else { 100_000 };
                let v = ((k + 1) as f32 / 10.0 * 32_768.0) as i16;
                let samples: Vec<i16> = (0..n).flat_map(|_| [v, -v]).collect();
                write_wav(&p, 44_100, 2, &samples);
                p
            })
            .collect();
        let d = Decode::open(&StemSource::Files(files)).unwrap();
        // The drums (first) split into kick and hi-hats.
        assert_eq!(d.stems().count(), 5);
        assert_eq!(d.stems().info[0].name, "Kick");
        assert_eq!(d.stems().info[3].name, "Vocal");
        assert_eq!(d.stems().info[4].name, "HiHat");
        let stems = d.run(|| true).unwrap();
        assert!(stems.is_complete());
        assert_eq!(stems.decoded(), 100_000);
        // Separated stems play as the original (here the sum of the
        // stems) less what is turned down; once the split filters settle.
        let original = |i: usize| move || [if i < 50_000 { 1.0 } else { 0.6 }, 0.0];
        let all = stems.mix(20_000, &[1.0; 5], original(20_000));
        assert!((all[0] - 1.0).abs() < 1e-3);
        // The drums are a constant level, so all kick and no hats.
        let kick = stems.mix(20_000, &[1.0, 0.0, 0.0, 0.0, 0.0], original(20_000));
        assert!((kick[0] - 0.1).abs() < 1e-3, "{kick:?}");
        let hats = stems.mix(20_000, &[0.0, 0.0, 0.0, 0.0, 1.0], original(20_000));
        assert!(hats[0].abs() < 1e-3, "{hats:?}");
        // Drums and vocals muted, bass at half.
        let some = stems.mix(20_000, &[0.0, 0.5, 1.0, 0.0, 0.0], original(20_000));
        assert!((some[0] - 0.4).abs() < 1e-3);
        // Past the end of the short stem it is silent.
        let late = stems.mix(60_000, &[0.0, 0.0, 0.0, 1.0, 0.0], original(60_000));
        assert!(late[0].abs() < 1e-3, "{late:?}");
        // Where there are no stems yet, the original plays.
        assert_eq!(stems.mix(500_000, &[0.0; 5], || [0.7, 0.7]), [0.7, 0.7]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn stretched_stems_from_before_the_rate_fix_are_made_again() {
        let dir = std::env::temp_dir().join(format!("opendj-stale-stems-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("drums.flac");
        let silence = vec![0.0f32; 4096];
        for (rate, stale) in [(48_000, true), (44_100, false), (96_000, true)] {
            crate::recorder::write_flac(&file, rate, [&silence, &silence]).unwrap();
            assert_eq!(flac_rate(&file), Some(rate));
            assert_eq!(is_stale(&dir, &file), stale, "{rate} Hz");
        }
        mark_aligned(&dir);
        assert!(!is_stale(&dir, &file));
        // The old empty mark, written since the Neural Engine was used: made
        // again on a Mac only.
        std::fs::write(dir.join(ALIGNED), b"").unwrap();
        assert_eq!(is_stale(&dir, &file), cfg!(target_vendor = "apple"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn other_is_what_the_kept_stems_leave_of_the_track() {
        let dir = std::env::temp_dir().join(format!("opendj-three-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // Drums 0.1, bass 0.2 and vocals 0.4 (left; negative right); no
        // Other file. The track is 0.9 on the left and -0.7 on the right.
        let files: Vec<PathBuf> = (0..4)
            .map(|k| {
                let p = dir.join(format!("{k}.wav"));
                if k != OTHER {
                    let v = ([0.1, 0.2, 0.0, 0.4][k] * 32_768.0f32) as i16;
                    let samples: Vec<i16> = (0..100_000).flat_map(|_| [v, -v]).collect();
                    write_wav(&p, 44_100, 2, &samples);
                }
                p
            })
            .collect();
        let source = StemSource::Files(files);
        let track = Arc::new(crate::track::Audio::from_frames(
            44_100,
            vec![[0.9, -0.7]; 100_000],
        ));
        assert!(Decode::open(&source).unwrap().run(|| true).is_err());
        let d = Decode::open(&source).unwrap().with_original(track);
        assert_eq!(d.stems().count(), 5);
        let stems = d.run(|| true).unwrap();
        // Muting all but Other leaves the track less the rest.
        let all_but = |i| -stems.mix(i, &[1.0, 1.0, 0.0, 1.0, 1.0], || [0.0; 2])[0];
        assert!((all_but(20_000) - 0.2).abs() < 1e-3, "{}", all_but(20_000));
        // All muted: nothing left of the track.
        let none = stems.mix(20_000, &[0.0; 5], || [0.9, -0.7]);
        assert!(none[0].abs() < 1e-3 && none[1].abs() < 1e-3, "{none:?}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn better_stems_play_where_they_are_there() {
        let info = default_info();
        let n = 3 * CHUNK;
        let layer = |v: i16, chunks: &[usize]| {
            let s = Arc::new(Stems::separated(info.clone(), 44_100, n, Quality::Fast));
            for &k in chunks {
                s.fill(k, vec![[[v; 2]; MAX_STEMS]; CHUNK].into_boxed_slice());
            }
            s
        };
        let fast = layer(1000, &[0, 1, 2]);
        fast.finish();
        let up = layer(2000, &[1]);
        assert!(fast.set_upgrade(up.clone()));
        let mut g = [1.0; MAX_STEMS];
        g[0] = 0.0;
        let cut = |i: usize| -fast.mix(i, &g, || [0.0; 2])[0] * 32_768.0;
        // Only the stems made on load at first and last, the better ones
        // in between.
        assert!((cut(10) - 1000.0).abs() < 0.5, "{}", cut(10));
        assert!(
            (cut(CHUNK + 10) - 2000.0).abs() < 0.5,
            "{}",
            cut(CHUNK + 10)
        );
        assert!((cut(2 * CHUNK + 10) - 1000.0).abs() < 0.5);
        assert!(up.has_around(CHUNK + CHUNK / 2, 100));
        assert!(!up.has_around(CHUNK + 50, 100));
        assert!(fast.current().quality == Quality::Fast);
        // Completed from the cache, they are the stems that play.
        up.fill_missing(&layer(2000, &[0, 1, 2]));
        assert!(up.is_complete() && up.has_around(0, CHUNK));
        assert!((cut(10) - 2000.0).abs() < 0.5);
        assert!(std::ptr::eq(fast.current(), &*up));
    }

    #[test]
    fn recognises_ni_stem_names() {
        assert!(is_ni_stem(Path::new("/m/Track.stem.mp4")));
        assert!(is_ni_stem(Path::new("/m/Track.STEM.M4A")));
        assert!(!is_ni_stem(Path::new("/m/Track.mp4")));
    }
}
