//! The tablet's few settings, in `tablet-automix.json` in the app's config
//! folder (named for the first ones): those the shared Automix keeps (its
//! mix length, style and Repeat; the desktop's are in its settings file),
//! and where the sound goes.

use std::path::PathBuf;

use serde_json::{json, Value};

fn file() -> Option<PathBuf> {
    opendj_engine::paths::config_base().map(|d| d.join("tablet-automix.json"))
}

fn load() -> Value {
    file()
        .and_then(|f| std::fs::read_to_string(f).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}))
}

fn save(change: impl FnOnce(&mut Value)) {
    let Some(file) = file() else {
        return;
    };
    let mut v = load();
    change(&mut v);
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Err(e) = std::fs::write(&file, v.to_string()) {
        eprintln!("can't save the Automix settings: {e}");
    }
}

/// The mix length, an index into Automix's lengths: Phrases at first.
pub fn automix_length() -> usize {
    load()["length"]
        .as_u64()
        .map_or(crate::automix::PHRASES, |i| i as usize)
}

pub fn set_automix_length(i: usize) {
    save(|v| v["length"] = json!(i));
}

/// The mix style, an index into Automix's styles: Smooth at first.
pub fn automix_style() -> usize {
    load()["style"].as_u64().unwrap_or(0) as usize
}

pub fn set_automix_style(i: usize) {
    save(|v| v["style"] = json!(i));
}

pub fn automix_repeat() -> bool {
    load()["repeat"].as_bool().unwrap_or(false)
}

pub fn set_automix_repeat(on: bool) {
    save(|v| v["repeat"] = json!(on));
}

/// Recently played track paths (most recent first), persisted across launches.
pub fn played_history() -> Vec<PathBuf> {
    load()["played_history"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(PathBuf::from))
                .collect()
        })
        .unwrap_or_default()
}

pub fn set_played_history(paths: &[PathBuf]) {
    let list: Vec<String> = paths
        .iter()
        .take(150)
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    save(|v| v["played_history"] = json!(list));
}

/// A user-created playlist persisted in `tablet-automix.json`.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct UserPlaylist {
    pub name: String,
    pub tracks: Vec<PathBuf>,
}

pub fn playlists() -> Vec<UserPlaylist> {
    load()["playlists"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|v| serde_json::from_value::<UserPlaylist>(v.clone()).ok())
                .collect()
        })
        .unwrap_or_default()
}

pub fn set_playlists(lists: &[UserPlaylist]) {
    save(|v| v["playlists"] = json!(lists));
}

/// High-accuracy neural Beat This! analysis (default true: accuracy over speed).
pub fn analysis_accurate() -> bool {
    load()["analysis_accurate"].as_bool().unwrap_or(true)
}

pub fn set_analysis_accurate(on: bool) {
    save(|v| v["analysis_accurate"] = json!(on));
}

/// Selectable BPM analysis ranges: (lo, hi).
pub const BPM_RANGES: [(u64, u64); 4] = [(60, 180), (68, 135), (78, 155), (98, 195)];

pub fn bpm_range_index() -> usize {
    (load()["bpm_range"].as_u64().unwrap_or(0) as usize).min(BPM_RANGES.len() - 1)
}

pub fn set_bpm_range_index(i: usize) {
    save(|v| v["bpm_range"] = json!(i.min(BPM_RANGES.len() - 1)));
}

/// On-The-Go Mode (Android): route Master audio to Bluetooth speaker (or phone
/// speakers) while keeping a USB MIDI controller (e.g. EP-136) plugged in.
pub fn on_the_go() -> bool {
    load()["on_the_go"].as_bool().unwrap_or(false)
}

pub fn set_on_the_go(on: bool) {
    save(|v| v["on_the_go"] = json!(on));
}

/// Where the sound goes, picked in the AUDIO menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Audio {
    /// The master's channel pair: 0 for 1-2, 1 for 3-4.
    pub master: u16,
    /// The headphones' pair, or none.
    pub phones: Option<u16>,
    /// Frames per callback, an index into [`BUFFERS`].
    pub buffer: usize,
    /// External hardware mixer mode (4ch+): Deck A on 1-2, Deck B on 3-4.
    pub external_mixer: bool,
}

/// The buffer sizes offered, in frames: lower is less delay, higher fewer
/// dropouts.
pub const BUFFERS: [u32; 3] = [128, 256, 512];

impl Default for Audio {
    /// Master on 1-2 and, on a four-channel controller, phones on 3-4.
    fn default() -> Self {
        Self {
            master: 0,
            phones: Some(1),
            buffer: 1,
            external_mixer: false,
        }
    }
}

impl Audio {
    /// As picked, kept within the device's `channels`: on a two-channel
    /// output only the master plays, on 1-2.
    pub fn fitted(self, channels: u16) -> Self {
        let pairs = (channels / 2).max(1);
        let master = self.master.min(pairs - 1);
        let phones = self.phones.filter(|&p| p < pairs && p != master);
        let external_mixer = self.external_mixer && pairs >= 2;
        Self {
            master,
            phones,
            buffer: self.buffer.min(BUFFERS.len() - 1),
            external_mixer,
        }
    }
}

fn pair_name(pair: u16) -> String {
    format!("{}-{}", pair * 2 + 1, pair * 2 + 2)
}

impl Audio {
    /// "Master 1-2 · Phones 3-4" or "Deck A 1-2 · Deck B 3-4", for the AUDIO pill.
    pub fn text(&self) -> String {
        if self.external_mixer {
            return "Deck A 1-2 · Deck B 3-4".into();
        }
        match self.phones {
            Some(p) => format!(
                "Master {} · Phones {}",
                pair_name(self.master),
                pair_name(p)
            ),
            None => format!("Master {} · no phones", pair_name(self.master)),
        }
    }
}

pub fn audio() -> Audio {
    let v = load();
    let d = Audio::default();
    Audio {
        master: v["audio_master"].as_u64().map_or(d.master, |p| p as u16),
        phones: match v["audio_phones"].as_i64() {
            Some(p) if p >= 0 => Some(p as u16),
            Some(_) => None,
            None => d.phones,
        },
        buffer: v["audio_buffer"].as_u64().map_or(d.buffer, |b| b as usize),
        external_mixer: v["audio_external_mixer"]
            .as_bool()
            .unwrap_or(d.external_mixer),
    }
}

pub fn set_audio(a: Audio) {
    save(|v| {
        v["audio_master"] = json!(a.master);
        v["audio_phones"] = json!(a.phones.map_or(-1, i64::from));
        v["audio_buffer"] = json!(a.buffer);
        v["audio_external_mixer"] = json!(a.external_mixer);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_channels_have_only_the_master() {
        let a = Audio::default().fitted(2);
        assert_eq!((a.master, a.phones), (0, None));
        let a = Audio {
            master: 1,
            phones: Some(0),
            buffer: 9,
            external_mixer: true,
        }
        .fitted(2);
        assert_eq!((a.master, a.phones, a.buffer, a.external_mixer), (0, None, 2, false));
    }

    #[test]
    fn four_channels_split_master_and_phones() {
        let a = Audio::default().fitted(4);
        assert_eq!((a.master, a.phones), (0, Some(1)));
        assert_eq!(a.text(), "Master 1-2 · Phones 3-4");
        let a = Audio {
            master: 1,
            phones: Some(1),
            buffer: 0,
            external_mixer: false,
        }
        .fitted(4);
        assert_eq!((a.master, a.phones), (1, None));
    }
}
