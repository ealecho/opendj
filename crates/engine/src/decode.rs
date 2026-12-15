//! Decodes a whole audio file into memory with Symphonia.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::codecs::CodecParameters;
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, TrackType};
use symphonia::core::io::{MediaSource, MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;

use crate::track::{Audio, AudioWriter};

/// File extensions the scanner offers and the decoder can read.
pub const EXTENSIONS: &[&str] = &[
    "mp3", "flac", "wav", "wave", "ogg", "oga", "m4a", "mp4", "aac", "aif", "aiff", "caf", "mka",
];

/// Decodes `path` to stereo frames. Mono is duplicated to both sides; channels
/// beyond the first two are dropped.
pub fn decode(path: &Path) -> Result<Audio, String> {
    let audio = Decoder::open(path)?.run(|_| true)?;
    Ok(Arc::try_unwrap(audio).unwrap_or_else(|_| unreachable!("the writer is gone")))
}

/// How much later the same sound is in rekordbox than in openDJ, in
/// seconds, for the file at `path`: what to add to a time going to
/// rekordbox (a stick, its XML) and take off one coming from it. Only MP3s
/// differ. openDJ decodes them gaplessly, cutting the encoder and decoder
/// delay a LAME tag names (1105 samples for LAME's usual 576); rekordbox
/// keeps it, and also plays an `Info` header frame with a table of contents
/// (LAME's and ffmpeg's CBR) as a frame of silence, where it skips a `Xing`
/// frame as openDJ does. Measured against rekordbox 7's own waveforms by
/// Bake'n Deck (MIT licence, Copyright (c) Masanari Higashi). 0 for other
/// files and for files that can't be read.
pub fn rekordbox_offset(path: &Path) -> f64 {
    mp3_lead(path, |head| {
        (head.tag == *b"Info" && head.toc).then_some(head.samples)
    })
}

/// How much later the same sound is in Traktor than in openDJ, in seconds,
/// for the file at `path`, like [`rekordbox_offset`]. Traktor keeps the
/// encoder and decoder delay too, and plays a `Xing` or `Info` header
/// frame, which openDJ skips, as a frame of silence: about 51 ms for a
/// LAME-tagged MP3. Measured by Backspn (its issue #7). 0 for other files
/// and for files that can't be read.
pub fn traktor_offset(path: &Path) -> f64 {
    mp3_lead(path, |head| Some(head.samples))
}

/// The seconds an MP3 plays before openDJ's first sample in another app:
/// what Symphonia cuts from its start, plus the samples `frame` counts for
/// its leading header frame. 0 for other files and for files that can't be
/// read.
fn mp3_lead(path: &Path, frame: impl Fn(&HeaderFrame) -> Option<u32>) -> f64 {
    use std::io::{Seek, SeekFrom};
    use symphonia::core::codecs::audio::well_known::CODEC_ID_MP3;
    let lead = || -> Option<(u32, u32)> {
        let ext = path.extension().and_then(|e| e.to_str())?;
        if !ext.eq_ignore_ascii_case("mp3") {
            return None;
        }
        let mut file = File::open(path).ok()?;
        let header = header_frame(&mut file).and_then(|h| frame(&h)).unwrap_or(0);
        file.seek(SeekFrom::Start(0)).ok()?;
        let mss = MediaSourceStream::new(Box::new(file), MediaSourceStreamOptions::default());
        let mut hint = Hint::new();
        hint.with_extension(ext);
        let format = symphonia::default::get_probe()
            .probe(
                &hint,
                mss,
                FormatOptions::default(),
                MetadataOptions::default(),
            )
            .ok()?;
        let track = format.default_track(TrackType::Audio)?;
        let Some(CodecParameters::Audio(params)) = &track.codec_params else {
            return None;
        };
        let rate = params.sample_rate.filter(|&r| r > 0)?;
        (params.codec == CODEC_ID_MP3).then(|| (track.delay.unwrap_or(0) + header, rate))
    };
    lead().map_or(0.0, |(frames, rate)| f64::from(frames) / f64::from(rate))
}

/// An MP3's first frame when it is a `Xing` or `Info` header rather than
/// music, which Symphonia skips (it plays a `VBRI` one).
struct HeaderFrame {
    tag: [u8; 4],
    /// Whether it has a table of contents.
    toc: bool,
    /// The frame's samples: 1152 for MPEG-1, 576 for MPEG-2 and 2.5.
    samples: u32,
}

/// How much later the same sound is in Serato DJ than in openDJ, in
/// seconds, for the file at `path`, like [`rekordbox_offset`]: one MP3
/// frame (1152 samples for MPEG-1, 576 for MPEG-2), whatever its header.
/// This is what Mixxx measured for its FFmpeg and MAD decoders (26 ms at
/// 44.1 kHz, 24 ms at 48 kHz; Mixxx's `SeratoTags::guessTimingOffsetMillis`),
/// which cut a LAME tag's delay as openDJ does; still to be checked against
/// Serato itself. 0 for other files and for files that can't be read.
pub fn serato_offset(path: &Path) -> f64 {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    if !ext.eq_ignore_ascii_case("mp3") {
        return 0.0;
    }
    let Ok(mut file) = File::open(path) else {
        return 0.0;
    };
    first_frame(&mut file).map_or(0.0, |(buf, start)| {
        let (samples, rate) = frame_samples(&buf[start..]);
        f64::from(samples) / f64::from(rate)
    })
}

/// The samples in the MPEG Layer III frame `b` starts with, and its rate.
fn frame_samples(b: &[u8]) -> (u32, u32) {
    let version = (b[1] >> 3) & 3;
    let rates = match version {
        3 => [44100, 48000, 32000],
        2 => [22050, 24000, 16000],
        _ => [11025, 12000, 8000],
    };
    let samples = if version == 3 { 1152 } else { 576 };
    (samples, rates[usize::from((b[2] >> 2) & 3).min(2)])
}

/// The first MP3 frame of `file` that another follows, so a stray sync
/// isn't taken for it, after any ID3v2 tag: the bytes read from where the
/// tag ends, and where the frame starts in them.
fn first_frame(file: &mut File) -> Option<(Vec<u8>, usize)> {
    use std::io::{Read, Seek, SeekFrom};
    let mut head = |at: u64| -> Option<Vec<u8>> {
        file.seek(SeekFrom::Start(at)).ok()?;
        let mut buf = Vec::new();
        file.by_ref().take(64 * 1024).read_to_end(&mut buf).ok()?;
        Some(buf)
    };
    let mut buf = head(0)?;
    if buf.starts_with(b"ID3") && buf.len() >= 10 {
        let size = buf[6..10]
            .iter()
            .fold(0u64, |n, &b| n << 7 | u64::from(b & 0x7f));
        let footer = if buf[5] & 0x10 != 0 { 10 } else { 0 };
        buf = head(10 + size + footer)?;
    }
    let start = (0..buf.len()).find(|&i| {
        mp3_frame(&buf[i..])
            .is_some_and(|(len, _)| buf.get(i + len..).and_then(mp3_frame).is_some())
    })?;
    Some((buf, start))
}

/// The header frame `file` starts with, if any.
fn header_frame(file: &mut File) -> Option<HeaderFrame> {
    let (buf, start) = first_frame(file)?;
    let (_, side_info) = mp3_frame(&buf[start..])?;
    let mpeg1 = (buf[start + 1] >> 3) & 3 == 3;
    let samples = if mpeg1 { 1152 } else { 576 };
    let head = buf.get(start + 4 + side_info..start + 12 + side_info)?;
    let tag: [u8; 4] = head[..4].try_into().ok()?;
    (tag == *b"Xing" || tag == *b"Info").then_some(HeaderFrame {
        tag,
        toc: head[7] & 4 != 0,
        samples,
    })
}

/// The length and side information size of the MPEG Layer III frame that
/// `b` starts with.
fn mp3_frame(b: &[u8]) -> Option<(usize, usize)> {
    const MPEG1: [usize; 15] = [
        0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320,
    ];
    const MPEG2: [usize; 15] = [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160];
    if b.len() < 4 || b[0] != 0xff || b[1] & 0xe0 != 0xe0 {
        return None;
    }
    let version = (b[1] >> 3) & 3; // 3 MPEG-1, 2 MPEG-2, 0 MPEG-2.5
    let layer3 = (b[1] >> 1) & 3 == 1;
    let bitrate = (b[2] >> 4) as usize;
    let rate = ((b[2] >> 2) & 3) as usize;
    if version == 1 || !layer3 || bitrate == 0 || bitrate == 15 || rate == 3 {
        return None;
    }
    let (kbps, rates, per_kbit) = match version {
        3 => (MPEG1[bitrate], [44100, 48000, 32000], 144),
        2 => (MPEG2[bitrate], [22050, 24000, 16000], 72),
        _ => (MPEG2[bitrate], [11025, 12000, 8000], 72),
    };
    let len = per_kbit * kbps * 1000 / rates[rate] + ((b[2] >> 1) & 1) as usize;
    let mono = b[3] >> 6 == 3;
    let side_info = match (version == 3, mono) {
        (true, false) => 32,
        (true, true) | (false, false) => 17,
        (false, true) => 9,
    };
    Some((len, side_info))
}

/// An opened file, ready to decode into an [`Audio`] that can play while the
/// rest is still decoding.
pub struct Decoder {
    path: PathBuf,
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track_id: u32,
    writer: AudioWriter,
    /// Whether the file says how long it is; if not, the length is only an
    /// estimate and the audio shouldn't play until decoding is done.
    length_known: bool,
}

impl Decoder {
    /// Opens `path` and reads its headers; doesn't decode any audio yet.
    pub fn open(path: &Path) -> Result<Decoder, String> {
        let file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Decoder::open_source(path, Box::new(file))
    }

    /// Opens `path` while it's still arriving: it will hold `size` bytes,
    /// and reads wait for them while `wanted` says so.
    pub fn open_growing(
        path: &Path,
        size: u64,
        wanted: Arc<dyn Fn() -> bool + Send + Sync>,
    ) -> Result<Decoder, String> {
        let file = crate::growing::GrowingFile::open(path, size, wanted)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        Decoder::open_source(path, Box::new(file))
    }

    /// Opens audio held in memory: a streamed track's bytes, which are
    /// never written to disk. `name` names it in errors and its extension
    /// helps tell the format.
    pub fn open_memory(name: &str, bytes: Vec<u8>) -> Result<Decoder, String> {
        Decoder::open_source(Path::new(name), Box::new(std::io::Cursor::new(bytes)))
    }

    /// Reads the headers of `source`, the bytes of `path`.
    fn open_source(path: &Path, source: Box<dyn MediaSource>) -> Result<Decoder, String> {
        let err = |e: Error| format!("{}: {e}", path.display());
        let source = pad_short_aiff(source).map_err(|e| format!("{}: {e}", path.display()))?;
        let mss = MediaSourceStream::new(source, MediaSourceStreamOptions::default());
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
            .default_track(TrackType::Audio)
            .ok_or_else(|| format!("{}: no audio track", path.display()))?;
        let track_id = track.id;
        let n_frames = track.num_frames;
        let Some(CodecParameters::Audio(params)) = track.codec_params.clone() else {
            return Err(format!("{}: unknown codec", path.display()));
        };
        let decoder = symphonia::default::get_codecs()
            .make_audio_decoder(&params, &AudioDecoderOptions::default())
            .map_err(err)?;
        let sample_rate = params.sample_rate.unwrap_or(0);
        let length_known = n_frames.is_some() && sample_rate > 0;
        // Without a length, guess ten minutes; the audio grows past it as needed.
        let expected = n_frames.map_or(600 * sample_rate.max(44_100) as usize, |n| n as usize);
        let (_, writer) = Audio::writer(sample_rate, expected);
        Ok(Decoder {
            path: path.to_owned(),
            format,
            decoder,
            track_id,
            writer,
            length_known,
        })
    }

    /// Moves to `seconds` into the file, for [`Decoder::stream`] to go on
    /// from there. Returns how many frames the stream gives before that
    /// point (decoding starts at the packet holding it), to be skipped.
    pub fn seek(&mut self, seconds: f64) -> Result<u64, String> {
        use symphonia::core::formats::{SeekMode, SeekTo};
        use symphonia::core::units::Time;
        if seconds <= 0.0 {
            return Ok(0);
        }
        let time = Time::try_from_secs_f64(seconds)
            .ok_or_else(|| format!("{}: can't seek to {seconds} s", self.path.display()))?;
        let to = self
            .format
            .seek(
                SeekMode::Accurate,
                SeekTo::Time {
                    time,
                    track_id: Some(self.track_id),
                },
            )
            .map_err(|e| format!("{}: {e}", self.path.display()))?;
        self.decoder.reset();
        Ok((to.required_ts.get() - to.actual_ts.get()).max(0) as u64)
    }

    /// Moves to frame `frame` of the file, for [`Decoder::next_stereo`] to
    /// go on from there. Returns how many frames the decoder gives before
    /// that frame (it starts at the packet holding it), to be skipped.
    /// Exact to the frame where [`Decoder::seek`]'s seconds may round.
    pub fn seek_frame(&mut self, frame: u64) -> Result<u64, String> {
        use symphonia::core::formats::{SeekMode, SeekTo};
        use symphonia::core::units::Time;
        let rate = self.writer.audio().sample_rate.max(1) as f64;
        // Half a frame in, so rounding can't land a frame early.
        let secs = if frame == 0 {
            0.0
        } else {
            (frame as f64 + 0.5) / rate
        };
        let time = Time::try_from_secs_f64(secs)
            .ok_or_else(|| format!("{}: can't seek to frame {frame}", self.path.display()))?;
        let to = self
            .format
            .seek(
                SeekMode::Accurate,
                SeekTo::Time {
                    time,
                    track_id: Some(self.track_id),
                },
            )
            .map_err(|e| format!("{}: {e}", self.path.display()))?;
        self.decoder.reset();
        Ok((frame as i64 - to.actual_ts.get()).max(0) as u64)
    }

    /// The audio being decoded; frames appear in it as [`Decoder::run`] goes.
    pub fn audio(&self) -> &Arc<Audio> {
        self.writer.audio()
    }

    pub fn length_known(&self) -> bool {
        self.length_known
    }

    /// The file's length in seconds, when its headers say.
    pub fn seconds(&self) -> Option<f64> {
        let a = self.writer.audio();
        (self.length_known && a.sample_rate > 0).then(|| a.len() as f64 / a.sample_rate as f64)
    }

    /// Decodes the next packet into `stereo` (interleaved left, right),
    /// replacing what it held. Returns the packet's sample rate, or None at
    /// the end of the file. With [`Decoder::seek`], for reading a long file
    /// a stretch at a time.
    pub fn next_stereo(&mut self, stereo: &mut Vec<f32>) -> Result<Option<u32>, String> {
        let path = self.path.clone();
        let err = |e: Error| format!("{}: {e}", path.display());
        let mut buf: Vec<f32> = Vec::new();
        loop {
            let packet = match self.format.next_packet() {
                Ok(Some(p)) => p,
                Ok(None) => return Ok(None),
                Err(Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                    return Ok(None)
                }
                Err(e) => return Err(err(e)),
            };
            if packet.track_id != self.track_id {
                continue;
            }
            let decoded = match self.decoder.decode(&packet) {
                Ok(d) => d,
                Err(Error::DecodeError(_)) => continue,
                Err(e) => return Err(err(e)),
            };
            let spec = decoded.spec();
            let channels = spec.channels().count().max(1);
            decoded.copy_to_vec_interleaved(&mut buf);
            stereo.clear();
            for f in buf.chunks_exact(channels) {
                stereo.extend_from_slice(&[f[0], if channels > 1 { f[1] } else { f[0] }]);
            }
            return Ok(Some(spec.rate()));
        }
    }

    /// The file's sample rate and length in frames, when its headers say.
    pub fn frames(&self) -> Option<(u32, u64)> {
        let a = self.writer.audio();
        (self.length_known && a.sample_rate > 0).then(|| (a.sample_rate, a.len() as u64))
    }

    /// Decodes to the end without keeping the audio: `each` gets the sample
    /// rate and each packet as interleaved stereo, and stops decoding early
    /// by returning false. For files too long to hold in memory, such as a
    /// recorded set. Returns the sample rate and the frames decoded.
    pub fn stream(
        mut self,
        mut each: impl FnMut(u32, &[f32]) -> bool,
    ) -> Result<(u32, u64), String> {
        let path = self.path.clone();
        let err = |e: Error| format!("{}: {e}", path.display());
        let mut buf: Vec<f32> = Vec::new();
        let mut stereo: Vec<f32> = Vec::new();
        let mut rate = 0;
        let mut frames = 0u64;
        loop {
            let packet = match self.format.next_packet() {
                Ok(Some(p)) => p,
                Ok(None) => break,
                Err(Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
                Err(e) => return Err(err(e)),
            };
            if packet.track_id != self.track_id {
                continue;
            }
            let decoded = match self.decoder.decode(&packet) {
                Ok(d) => d,
                Err(Error::DecodeError(_)) => continue,
                Err(e) => return Err(err(e)),
            };
            let spec = decoded.spec();
            if rate == 0 {
                rate = spec.rate();
            } else if rate != spec.rate() {
                return Err(format!("{}: sample rate changes", path.display()));
            }
            let channels = spec.channels().count().max(1);
            decoded.copy_to_vec_interleaved(&mut buf);
            stereo.clear();
            for f in buf.chunks_exact(channels) {
                stereo.extend_from_slice(&[f[0], if channels > 1 { f[1] } else { f[0] }]);
            }
            frames += (stereo.len() / 2) as u64;
            if !each(rate, &stereo) {
                return Err(format!("{}: decoding cancelled", path.display()));
            }
        }
        if frames == 0 || rate == 0 {
            return Err(format!("{}: no audio decoded", path.display()));
        }
        Ok((rate, frames))
    }

    /// Decodes to the end, calling `progress` with the audio after each
    /// packet; decoding stops early if it returns false.
    pub fn run(mut self, mut progress: impl FnMut(&Audio) -> bool) -> Result<Arc<Audio>, String> {
        let path = self.path.clone();
        let err = |e: Error| format!("{}: {e}", path.display());
        let mut buf: Vec<f32> = Vec::new();
        loop {
            let packet = match self.format.next_packet() {
                Ok(Some(p)) => p,
                Ok(None) => break,
                Err(Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
                Err(e) => return Err(err(e)),
            };
            if packet.track_id != self.track_id {
                continue;
            }
            let decoded = match self.decoder.decode(&packet) {
                Ok(d) => d,
                // A corrupt packet is skipped, as players do.
                Err(Error::DecodeError(_)) => continue,
                Err(e) => return Err(err(e)),
            };
            let spec = decoded.spec();
            if self.writer.audio().sample_rate != spec.rate() {
                if self.writer.audio().decoded() > 0 {
                    return Err(format!("{}: sample rate changes", path.display()));
                }
                // The headers didn't give the rate; start over with the real one.
                let expected = self.writer.audio().len();
                self.writer = Audio::writer(spec.rate(), expected).1;
                self.length_known = false;
            }
            let channels = spec.channels().count().max(1);
            decoded.copy_to_vec_interleaved(&mut buf);
            for f in buf.chunks_exact(channels) {
                self.writer
                    .push([f[0], if channels > 1 { f[1] } else { f[0] }]);
            }
            if !progress(self.writer.audio()) {
                return Err(format!("{}: decoding cancelled", path.display()));
            }
        }
        let audio = self.writer.finish();
        if audio.is_empty() || audio.sample_rate == 0 {
            return Err(format!("{}: no audio decoded", path.display()));
        }
        Ok(audio)
    }
}

/// AIFF files whose last chunk has an odd length often leave out the pad
/// byte the FORM length counts (some taggers write them like that), and
/// Symphonia then fails with an unexpected end of file. If an AIFF source is
/// shorter than its FORM header says, this reads the missing tail as zeros.
fn pad_short_aiff(mut source: Box<dyn MediaSource>) -> std::io::Result<Box<dyn MediaSource>> {
    use std::io::{Read, Seek, SeekFrom};
    let Some(real) = source.byte_len() else {
        return Ok(source);
    };
    if real < 12 || !source.is_seekable() {
        return Ok(source);
    }
    let mut head = [0u8; 12];
    source.read_exact(&mut head)?;
    source.seek(SeekFrom::Start(0))?;
    let total = 8 + u64::from(u32::from_be_bytes([head[4], head[5], head[6], head[7]]));
    let aiff = &head[..4] == b"FORM" && matches!(&head[8..], b"AIFF" | b"AIFC");
    if !aiff || total <= real {
        return Ok(source);
    }
    Ok(Box::new(ZeroTail {
        inner: source,
        real,
        total,
        pos: 0,
    }))
}

/// A source that goes on past its real end with zeros up to `total` bytes.
struct ZeroTail {
    inner: Box<dyn MediaSource>,
    real: u64,
    total: u64,
    pos: u64,
}

impl std::io::Read for ZeroTail {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = if self.pos < self.real {
            let want = buf.len().min((self.real - self.pos) as usize);
            self.inner.read(&mut buf[..want])?
        } else {
            let n = buf.len().min(self.total.saturating_sub(self.pos) as usize);
            buf[..n].fill(0);
            n
        };
        self.pos += n as u64;
        Ok(n)
    }
}

impl std::io::Seek for ZeroTail {
    fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
        use std::io::SeekFrom;
        let pos = match to {
            SeekFrom::Start(p) => Some(p),
            SeekFrom::End(d) => self.total.checked_add_signed(d),
            SeekFrom::Current(d) => self.pos.checked_add_signed(d),
        }
        .ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::InvalidInput, "seek before start")
        })?;
        self.inner.seek(SeekFrom::Start(pos.min(self.real)))?;
        self.pos = pos;
        Ok(pos)
    }
}

impl MediaSource for ZeroTail {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.total)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::Write;

    /// Writes a 16-bit PCM WAV file.
    pub(crate) fn write_wav(path: &Path, rate: u32, channels: u16, samples: &[i16]) {
        let data_len = (samples.len() * 2) as u32;
        let mut f = File::create(path).unwrap();
        let block = channels * 2;
        f.write_all(b"RIFF").unwrap();
        f.write_all(&(36 + data_len).to_le_bytes()).unwrap();
        f.write_all(b"WAVEfmt ").unwrap();
        f.write_all(&16u32.to_le_bytes()).unwrap();
        f.write_all(&1u16.to_le_bytes()).unwrap();
        f.write_all(&channels.to_le_bytes()).unwrap();
        f.write_all(&rate.to_le_bytes()).unwrap();
        f.write_all(&(rate * block as u32).to_le_bytes()).unwrap();
        f.write_all(&block.to_le_bytes()).unwrap();
        f.write_all(&16u16.to_le_bytes()).unwrap();
        f.write_all(b"data").unwrap();
        f.write_all(&data_len.to_le_bytes()).unwrap();
        for s in samples {
            f.write_all(&s.to_le_bytes()).unwrap();
        }
    }

    #[test]
    fn decodes_mono_wav_to_stereo() {
        let dir = std::env::temp_dir().join(format!("opendj-decode-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("tone.wav");
        let samples: Vec<i16> = (0..48_000)
            .map(|i| ((i as f32 / 48.0).sin() * 16_000.0) as i16)
            .collect();
        write_wav(&path, 48_000, 1, &samples);
        let audio = decode(&path).unwrap();
        assert_eq!(audio.sample_rate, 48_000);
        assert_eq!(audio.len(), 48_000);
        assert!(audio.is_complete());
        let f = audio.frame(100);
        assert_eq!(f[0], f[1]);
        assert!((f[0] - samples[100] as f32 / 32_768.0).abs() < 1e-3);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Writes a 16-bit stereo AIFF with a trailing odd-length ID3 chunk whose
    /// pad byte is left out, like files some taggers write.
    fn write_aiff_missing_pad(path: &Path, rate: u32, frames: &[[i16; 2]]) {
        let mut comm = Vec::new();
        comm.extend_from_slice(&2u16.to_be_bytes());
        comm.extend_from_slice(&(frames.len() as u32).to_be_bytes());
        comm.extend_from_slice(&16u16.to_be_bytes());
        // Sample rate as an 80-bit extended float.
        let exp = 31 - rate.leading_zeros();
        comm.extend_from_slice(&((16_383 + exp) as u16).to_be_bytes());
        comm.extend_from_slice(&((u64::from(rate)) << (63 - exp)).to_be_bytes());
        let mut ssnd = vec![0u8; 8];
        for f in frames {
            ssnd.extend_from_slice(&f[0].to_be_bytes());
            ssnd.extend_from_slice(&f[1].to_be_bytes());
        }
        // An ID3v2.4 tag with one TIT2 frame, 23 bytes long in all.
        let mut id3 = b"ID3\x04\x00\x00\x00\x00\x00\x0d".to_vec();
        id3.extend_from_slice(b"TIT2\x00\x00\x00\x03\x00\x00\x03Hi");
        assert_eq!(id3.len() % 2, 1);
        let mut body = b"AIFF".to_vec();
        for (tag, data) in [(b"COMM", &comm), (b"SSND", &ssnd), (b"ID3 ", &id3)] {
            body.extend_from_slice(tag);
            body.extend_from_slice(&(data.len() as u32).to_be_bytes());
            body.extend_from_slice(data);
        }
        // The FORM length counts the pad byte, which isn't written.
        let mut f = File::create(path).unwrap();
        f.write_all(b"FORM").unwrap();
        f.write_all(&(body.len() as u32 + 1).to_be_bytes()).unwrap();
        f.write_all(&body).unwrap();
    }

    #[test]
    fn decodes_aiff_missing_last_pad_byte() {
        let dir = std::env::temp_dir().join(format!("opendj-aiff-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("short.aiff");
        let frames: Vec<[i16; 2]> = (0..44_100)
            .map(|i| {
                let v = ((i as f32 / 30.0).sin() * 16_000.0) as i16;
                [v, -v]
            })
            .collect();
        write_aiff_missing_pad(&path, 44_100, &frames);
        let audio = decode(&path).unwrap();
        assert_eq!(audio.sample_rate, 44_100);
        assert_eq!(audio.len(), 44_100);
        let f = audio.frame(1_000);
        assert_eq!(f[0], frames[1_000][0] as f32 / 32_768.0);
        assert_eq!(f[1], frames[1_000][1] as f32 / 32_768.0);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn audio_plays_while_decoding() {
        let dir = std::env::temp_dir().join(format!("opendj-stream-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("long.wav");
        // Ten seconds, so it spans several chunks.
        let samples: Vec<i16> = (0..441_000)
            .flat_map(|i| {
                let v = ((i as f32 / 20.0).sin() * 16_000.0) as i16;
                [v, -v]
            })
            .collect();
        write_wav(&path, 44_100, 2, &samples);
        let d = Decoder::open(&path).unwrap();
        assert!(d.length_known());
        let audio = d.audio().clone();
        assert_eq!(audio.len(), 441_000);
        assert_eq!(audio.decoded(), 0);
        let mut seen_partial = false;
        let done = d
            .run(|a| {
                if a.decoded() > 0 && !a.is_complete() {
                    seen_partial = true;
                    assert_eq!(a.frame(100)[0], samples[200] as f32 / 32_768.0);
                    // Not decoded yet: silence.
                    assert_eq!(a.frame(a.len() - 1), [0.0; 2]);
                }
                true
            })
            .unwrap();
        assert!(seen_partial);
        assert!(Arc::ptr_eq(&done, &audio) && audio.is_complete());
        let last = audio.frame(440_999);
        assert_eq!(last[1], samples[2 * 440_999 + 1] as f32 / 32_768.0);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// An MP3 of 40 silent frames (MPEG-1 Layer III, 44.1 kHz, 128 kb/s)
    /// after an ID3v2 tag, led by a `Xing` or `Info` frame (`tag`) with a
    /// table of contents and a LAME tag naming LAME's usual encoder delay.
    fn write_mp3(path: &Path, tag: Option<&[u8; 4]>) {
        let frame = || {
            let mut f = vec![0u8; 417];
            f[..4].copy_from_slice(&[0xff, 0xfb, 0x90, 0x00]);
            f
        };
        let mut data = b"ID3\x04\0\0\0\0\0\x20".to_vec();
        data.resize(10 + 32, 0);
        if let Some(tag) = tag {
            let mut t = tag.to_vec();
            t.extend(5u32.to_be_bytes()); // a frame count and a table of contents
            t.extend(40u32.to_be_bytes());
            t.extend([0; 100]);
            t.extend(b"LAME3.100");
            t.extend([0; 12]);
            t.extend([0x24, 0x03, 0xe8]); // delay 576, padding 1000
            let mut f = frame();
            f[36..36 + t.len()].copy_from_slice(&t);
            data.extend(f);
        }
        for _ in 0..40 {
            data.extend(frame());
        }
        std::fs::write(path, data).unwrap();
    }

    #[test]
    fn rekordbox_runs_later_for_lame_tagged_mp3s() {
        let dir = std::env::temp_dir().join(format!("opendj-rb-offset-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let offset = |name: &str, tag: Option<&[u8; 4]>| {
            let path = dir.join(name);
            write_mp3(&path, tag);
            (rekordbox_offset(&path) * 44_100.0).round()
        };
        // The 576 the LAME tag names and the decoder's 529, which openDJ cuts.
        assert_eq!(offset("xing.mp3", Some(b"Xing")), 1105.0);
        // And a frame of silence for the Info frame.
        assert_eq!(offset("info.mp3", Some(b"Info")), 2257.0);
        assert_eq!(offset("plain.mp3", None), 0.0);
        let wav = dir.join("a.wav");
        write_wav(&wav, 44_100, 2, &[0; 64]);
        assert_eq!(rekordbox_offset(&wav), 0.0);
        assert_eq!(rekordbox_offset(&dir.join("gone.mp3")), 0.0);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn serato_runs_one_frame_later() {
        let dir = std::env::temp_dir().join(format!("opendj-sr-offset-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let offset = |name: &str, tag: Option<&[u8; 4]>| {
            let path = dir.join(name);
            write_mp3(&path, tag);
            (serato_offset(&path) * 44_100.0).round()
        };
        assert_eq!(offset("xing.mp3", Some(b"Xing")), 1152.0);
        assert_eq!(offset("info.mp3", Some(b"Info")), 1152.0);
        assert_eq!(offset("plain.mp3", None), 1152.0);
        let wav = dir.join("a.wav");
        write_wav(&wav, 44_100, 2, &[0; 64]);
        assert_eq!(serato_offset(&wav), 0.0);
        assert_eq!(serato_offset(&dir.join("gone.mp3")), 0.0);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn traktor_runs_later_by_any_header_frame() {
        let dir = std::env::temp_dir().join(format!("opendj-tk-offset-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let offset = |name: &str, tag: Option<&[u8; 4]>| {
            let path = dir.join(name);
            write_mp3(&path, tag);
            (traktor_offset(&path) * 44_100.0).round()
        };
        // The delay openDJ cuts plus the header frame Traktor plays, Xing or Info.
        assert_eq!(offset("xing.mp3", Some(b"Xing")), 2257.0);
        assert_eq!(offset("info.mp3", Some(b"Info")), 2257.0);
        assert_eq!(offset("plain.mp3", None), 0.0);
        // A VBRI header (Fraunhofer's) in the first frame.
        let path = dir.join("vbri.mp3");
        write_mp3(&path, None);
        let mut data = std::fs::read(&path).unwrap();
        data[42 + 36..42 + 40].copy_from_slice(b"VBRI");
        std::fs::write(&path, data).unwrap();
        // Symphonia plays a VBRI frame as Traktor does, so nothing moves.
        assert_eq!(decode(&path).unwrap().len(), 40 * 1152);
        assert_eq!(traktor_offset(&path), 0.0);
        let wav = dir.join("a.wav");
        write_wav(&wav, 44_100, 2, &[0; 64]);
        assert_eq!(traktor_offset(&wav), 0.0);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
