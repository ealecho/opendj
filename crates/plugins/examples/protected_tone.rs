//! A protected source to try the guard with, without a streaming service:
//! "Tone Stream" finds test tones and lends them as a protected stream, the
//! way a streaming service's add-on lends its tracks. openDJ plays them in
//! memory and keeps them out of recordings, the air, the sampler and the
//! disk.
//!
//! Build it with `cargo build --release -p opendj-plugins --example
//! protected_tone` and copy `target/release/examples/protected_tone` into
//! openDJ's `addons` folder (next to its settings). Search "Tone Stream"
//! for a pitch in Hz ("440") or anything else for a few tones, and
//! double-click one to load it onto a free deck.

use std::path::Path;

use opendj_plugins::source::{
    DownloadUpdate, Found, SearchSource, Snapshot, SourceInfo, SourceQuery, Streamed,
};
use opendj_plugins::{Manifest, Plugin, PluginError};

/// Where its tracks' links point; nothing is fetched from there.
const SITE: &str = "tone.opendj.app";
const RATE: u32 = 48_000;
/// Each tone's length, in seconds.
const SECONDS: u32 = 90;
/// Its beat: a soft kick on every beat, so analysis finds a tempo.
const BPM: f64 = 124.0;

const ICON: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M2 12h3l2-6 4 12 4-12 2 6h5" fill="none" stroke="currentColor" stroke-width="2"/></svg>"#;

static SITES: [&str; 1] = [SITE];

struct ToneStream {
    manifest: Manifest,
    found: Vec<Found>,
}

impl ToneStream {
    fn new() -> Self {
        ToneStream {
            manifest: Manifest {
                id: "tone-stream",
                name: "Tone Stream",
                hosts: &[],
                downloads: false,
            },
            found: Vec::new(),
        }
    }
}

/// A tone's link, the id openDJ streams it by.
fn link(hz: u32) -> String {
    format!("https://{SITE}/{hz}")
}

fn found(hz: u32) -> Found {
    Found {
        key: link(hz),
        artist: "Tone Stream".into(),
        title: format!("{hz} Hz"),
        duration: SECONDS as f64,
        format: "WAV".into(),
        quality: "16/48".into(),
        ..Default::default()
    }
}

/// `hz` with a kick on every beat, as a 16-bit stereo WAV file in memory.
fn tone_wav(hz: u32) -> Vec<u8> {
    let frames = RATE * SECONDS;
    let beat = (RATE as f64 * 60.0 / BPM) as u32;
    let samples = (0..frames).map(|i| {
        let t = i as f32 / RATE as f32;
        let tone = (t * hz as f32 * std::f32::consts::TAU).sin() * 0.25;
        let k = (i % beat) as f32 / RATE as f32;
        let kick = (k * 55.0 * std::f32::consts::TAU).sin() * (-k * 30.0).exp() * 0.5;
        ((tone + kick).clamp(-1.0, 1.0) * i16::MAX as f32) as i16
    });
    let data = frames * 4;
    let mut wav = Vec::with_capacity(44 + data as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&RATE.to_le_bytes());
    wav.extend_from_slice(&(RATE * 4).to_le_bytes());
    wav.extend_from_slice(&4u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data.to_le_bytes());
    for s in samples {
        wav.extend_from_slice(&s.to_le_bytes());
        wav.extend_from_slice(&s.to_le_bytes());
    }
    wav
}

impl Plugin for ToneStream {
    fn manifest(&self) -> &Manifest {
        &self.manifest
    }
    fn source(&mut self) -> Option<&mut dyn SearchSource> {
        Some(self)
    }
}

impl SearchSource for ToneStream {
    fn info(&self) -> SourceInfo {
        SourceInfo {
            name: "Tone Stream",
            icon_svg: ICON,
            hint: "A pitch in Hz, e.g. 440",
        }
    }
    fn sites(&self) -> &'static [&'static str] {
        &SITES
    }
    fn describe(&self, query: &SourceQuery) -> Vec<String> {
        vec![format!("Tones for \"{}\"", query.text)]
    }
    fn start(&mut self, query: &SourceQuery) -> Result<String, PluginError> {
        self.found = match query.text.trim().parse::<u32>() {
            Ok(hz) if (20..=20_000).contains(&hz) => vec![found(hz)],
            _ => [220, 330, 440, 660].into_iter().map(found).collect(),
        };
        Ok("tones".into())
    }
    fn results(&mut self, _id: &str) -> Result<Snapshot, PluginError> {
        Ok(Snapshot {
            items: self.found.clone(),
            done: true,
            ..Default::default()
        })
    }
    fn download(&mut self, _: &str, _: &[Found], _: &Path) -> Result<(), PluginError> {
        // Lent to be heard only.
        Err(PluginError::NotSupported)
    }
    fn progress(&mut self) -> Vec<DownloadUpdate> {
        Vec::new()
    }
    fn protected(&self) -> bool {
        true
    }
    fn stream(&mut self, id: &str) -> Result<Streamed, PluginError> {
        let hz = id
            .strip_prefix(&format!("https://{SITE}/"))
            .and_then(|hz| hz.parse::<u32>().ok())
            .filter(|hz| (20..=20_000).contains(hz))
            .ok_or_else(|| PluginError::Network(format!("no tone at {id}")))?;
        Ok(Streamed {
            bytes: tone_wav(hz),
            extension: "wav".into(),
        })
    }
}

fn main() {
    opendj_plugins::remote::serve(Box::new(ToneStream::new()));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tone source says it is protected, finds tones, and lends them
    /// as audio that openDJ decodes in memory and marks protected.
    #[test]
    fn tones_stream_in_memory_and_come_out_protected() {
        let mut tones = ToneStream::new();
        assert!(tones.protected());
        let query = SourceQuery {
            text: "440".into(),
            ..Default::default()
        };
        let id = tones.start(&query).unwrap();
        let items = tones.results(&id).unwrap().items;
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].key, link(440));
        assert!(tones.download(&id, &items, Path::new("/tmp")).is_err());
        assert!(tones.stream("https://example.org/440").is_err());

        opendj_engine::streams::set_opener(Box::new(|_, id| {
            let s = ToneStream::new().stream(id).map_err(|e| e.to_string())?;
            Ok(opendj_engine::streams::Opened {
                bytes: s.bytes,
                extension: s.extension,
            })
        }));
        let audio = opendj_engine::streams::decode("Tone Stream", &link(440)).unwrap();
        assert!(audio.is_protected());
        assert_eq!(audio.protection().unwrap().service, "Tone Stream");
        assert!((audio.duration() - SECONDS as f64).abs() < 0.1);
    }
}
