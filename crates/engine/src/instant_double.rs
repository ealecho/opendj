//! Instant Doubles: `[ChannelN],CloneFromDeck` loads another deck's track
//! onto deck N and lines it up, as in Mixxx. The value is the deck to copy
//! (1 to 4); a negative value copies the first other deck that is playing.
//! Once the track is on, deck N jumps to where the other deck is now, takes
//! its tempo, key lock and key shift, and plays if the other deck plays.
//!
//! A deck that is playing takes no track while Protect playing decks is on
//! (the loader says so), the same as LOAD.

use std::sync::Arc;

use crate::{deck_group, AudioEngine, Track, NUM_DECKS};
use opendj_control::{ControlHandle, ControlRegistry};

/// The deck controls a copy reads and sets.
struct Deck {
    clone_from: ControlHandle,
    loaded: ControlHandle,
    duration: ControlHandle,
    playposition: ControlHandle,
    play: ControlHandle,
    /// Copied as they are: tempo, its range, key lock and key shift.
    copied: [ControlHandle; 4],
}

pub struct InstantDoubles {
    decks: Vec<Deck>,
    /// For each deck, the deck it is copying once its track is on.
    pending: [Option<(usize, usize)>; NUM_DECKS],
}

impl InstantDoubles {
    pub fn new(reg: &ControlRegistry) -> Self {
        let decks = (0..NUM_DECKS)
            .map(|d| {
                let g = deck_group(d);
                let c = |k: &str| {
                    reg.get(&g, k)
                        .unwrap_or_else(|| panic!("missing control {g},{k}"))
                };
                Deck {
                    clone_from: reg.free(&g, "CloneFromDeck"),
                    loaded: c("track_loaded"),
                    duration: c("duration"),
                    playposition: c("playposition"),
                    play: c("play"),
                    copied: [c("rateRange"), c("rate"), c("keylock"), c("pitch")],
                }
            })
            .collect();
        Self {
            decks,
            pending: [None; NUM_DECKS],
        }
    }

    /// Called every frame with the tracks on the decks.
    pub fn tick(&mut self, engine: &AudioEngine, tracks: &[Option<Arc<Track>>]) {
        for d in 0..self.decks.len() {
            let asked = self.decks[d].clone_from.get();
            if asked != 0.0 {
                self.decks[d].clone_from.set(0.0);
                if let Some(from) = self.source(d, asked, tracks) {
                    let track = tracks[from].clone().expect("source has a track");
                    let id = track.id;
                    if engine.load_track(d, track) {
                        self.pending[d] = Some((from, id));
                    }
                }
            }
            if let Some((from, id)) = self.pending[d] {
                self.line_up(d, from, id, tracks);
            }
        }
    }

    /// The deck `asked` names for deck `to`: 1 to 4, or the first other
    /// deck playing when negative. None when it has no track.
    fn source(&self, to: usize, asked: f64, tracks: &[Option<Arc<Track>>]) -> Option<usize> {
        let has_track = |d: usize| d != to && tracks.get(d).is_some_and(Option::is_some);
        if asked < 0.0 {
            return (0..self.decks.len()).find(|&d| has_track(d) && self.decks[d].play.get_bool());
        }
        let d = (asked.round() as usize).checked_sub(1)?;
        (d < self.decks.len() && has_track(d)).then_some(d)
    }

    /// Once deck `to` holds the track with `id`, puts it where deck `from`
    /// is now with its tempo, and plays it if `from` plays.
    fn line_up(&mut self, to: usize, from: usize, id: usize, tracks: &[Option<Arc<Track>>]) {
        let on = tracks
            .get(to)
            .and_then(Option::as_ref)
            .is_some_and(|t| t.id == id);
        let (target, source) = (&self.decks[to], &self.decks[from]);
        if !on || !target.loaded.get_bool() || target.duration.get() <= 0.0 {
            return;
        }
        self.pending[to] = None;
        for (mine, theirs) in target.copied.iter().zip(&source.copied) {
            mine.set(theirs.get());
        }
        target.playposition.set(source.playposition.get());
        if source.play.get_bool() {
            target.play.set_bool(true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_deck_named_or_the_first_other_one_playing_is_copied() {
        let reg = ControlRegistry::new();
        for d in 0..NUM_DECKS {
            let g = deck_group(d);
            for k in ["track_loaded", "duration", "playposition", "play"] {
                reg.free(&g, k);
            }
            for k in ["rateRange", "rate", "keylock", "pitch"] {
                reg.free(&g, k);
            }
        }
        let doubles = InstantDoubles::new(&reg);
        let track = || Some(Arc::new(Track::streamed("s", "l", "a", "t")));
        let tracks = vec![track(), None, track(), track()];
        assert_eq!(doubles.source(1, 1.0, &tracks), Some(0));
        // Not itself, nor an empty deck.
        assert_eq!(doubles.source(0, 1.0, &tracks), None);
        assert_eq!(doubles.source(0, 2.0, &tracks), None);
        assert_eq!(doubles.source(0, 9.0, &tracks), None);
        // The first other deck playing.
        assert_eq!(doubles.source(1, -1.0, &tracks), None);
        reg.get("[Channel4]", "play").unwrap().set(1.0);
        assert_eq!(doubles.source(1, -1.0, &tracks), Some(3));
    }

    #[test]
    fn the_copy_lines_up_once_its_track_is_on() {
        let reg = ControlRegistry::new();
        for d in 0..NUM_DECKS {
            let g = deck_group(d);
            for k in ["track_loaded", "duration", "playposition", "play"] {
                reg.free(&g, k);
            }
            for k in ["rateRange", "rate", "keylock", "pitch"] {
                reg.free(&g, k);
            }
        }
        let c = |g: &str, k: &str| reg.get(g, k).unwrap();
        let mut doubles = InstantDoubles::new(&reg);
        let track = Arc::new(Track::streamed("s", "l", "a", "t"));
        c("[Channel1]", "playposition").set(0.42);
        c("[Channel1]", "play").set(1.0);
        c("[Channel1]", "rate").set(0.03);
        c("[Channel1]", "keylock").set(1.0);
        doubles.pending[1] = Some((0, track.id));
        // Not on deck 2 yet: nothing moves.
        let tracks = vec![Some(track.clone()), None, None, None];
        doubles.line_up(1, 0, track.id, &tracks);
        assert!(doubles.pending[1].is_some());
        // On and loaded: deck 2 jumps to deck 1's place and plays along.
        c("[Channel2]", "track_loaded").set(1.0);
        c("[Channel2]", "duration").set(200.0);
        let tracks = vec![Some(track.clone()), Some(track.clone()), None, None];
        doubles.line_up(1, 0, track.id, &tracks);
        assert!(doubles.pending[1].is_none());
        assert_eq!(c("[Channel2]", "playposition").get(), 0.42);
        assert_eq!(c("[Channel2]", "rate").get(), 0.03);
        assert!(c("[Channel2]", "play").get_bool());
        assert!(c("[Channel2]", "keylock").get_bool());
    }

    #[test]
    fn the_engine_has_every_control_it_reads() {
        let reg = ControlRegistry::new();
        crate::create_controls(&reg);
        InstantDoubles::new(&reg);
        assert!(reg.get("[Channel4]", "CloneFromDeck").is_some());
    }
}
