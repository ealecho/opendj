//! Tracks streamed from a service through a protected add-on source (see
//! [`crate::Source::Stream`]). The app installs an [`Opener`] that asks
//! the service's add-on for a track's bytes; they are decoded in memory and
//! the audio is marked with the service's [`Protection`], so the guard
//! keeps it out of recordings, the air, the sampler and the disk.

use std::sync::{Arc, RwLock};

use crate::decode::Decoder;
use crate::track::{Audio, Protection};

/// A streamed track's encoded audio, as the service's add-on hands it over.
pub struct Opened {
    pub bytes: Vec<u8>,
    /// What the bytes are ("flac", "m4a", "mp3"), to help tell the format.
    pub extension: String,
}

/// Fetches the track `id` from `service`.
pub type Opener = dyn Fn(&str, &str) -> Result<Opened, String> + Send + Sync;

static OPENER: RwLock<Option<Arc<Opener>>> = RwLock::new(None);

/// Sets how streamed tracks are fetched; the app does this once at start.
pub fn set_opener(opener: Box<Opener>) {
    *OPENER.write().unwrap() = Some(Arc::from(opener));
}

/// The track `id`'s encoded audio from `service`.
pub fn open(service: &str, id: &str) -> Result<Opened, String> {
    let opener = OPENER
        .read()
        .unwrap()
        .clone()
        .ok_or_else(|| format!("{service} isn't set up"))?;
    opener(service, id)
}

/// The track `id` from `service`, decoded in memory and marked protected.
pub fn decode(service: &str, id: &str) -> Result<Arc<Audio>, String> {
    let opened = open(service, id)?;
    let name = format!("{service}-{id}.{}", opened.extension);
    let audio = Decoder::open_memory(&name, opened.bytes)?.run(|_| true)?;
    audio.protect(Protection {
        service: service.to_string(),
    });
    Ok(audio)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A streamed track decodes from memory and comes out protected.
    #[test]
    fn a_stream_decodes_in_memory_and_is_protected() {
        // 0.1 s of 16-bit stereo at 48 kHz, as a WAV file in memory.
        let samples: Vec<i16> = (0..4_800)
            .flat_map(|i| {
                let v = ((i as f32 * 0.05).sin() * 16_000.0) as i16;
                [v, v]
            })
            .collect();
        let data = (samples.len() * 2) as u32;
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&48_000u32.to_le_bytes());
        wav.extend_from_slice(&(48_000u32 * 4).to_le_bytes());
        wav.extend_from_slice(&4u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data.to_le_bytes());
        for s in samples {
            wav.extend_from_slice(&s.to_le_bytes());
        }
        set_opener(Box::new(move |service, id| {
            if service == "Test" && id == "1" {
                Ok(Opened {
                    bytes: wav.clone(),
                    extension: "wav".into(),
                })
            } else {
                Err("no such track".into())
            }
        }));
        let audio = decode("Test", "1").unwrap();
        assert_eq!(audio.len(), 4_800);
        assert_eq!(audio.protection().unwrap().service, "Test");
        assert!(decode("Test", "2").is_err());
    }
}
