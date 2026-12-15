//! Memory cues on the decks: CALL (`memory_prev` / `memory_next`) jumps to
//! the memory cue or saved loop before or after the playhead, as a CDJ's
//! CALL buttons do, and the waveforms are told which to draw. MEMORY
//! (`memory_set`) saves one at the playhead, or the playing loop, and DELETE
//! (`memory_delete`) removes the one the playhead is on.
//!
//! On a paused deck CALL also moves the main cue point there, so CUE comes
//! back to it; a playing deck jumps and plays on. A saved loop is set up,
//! not turned on: RELOOP (or the loop button) plays it, unless a loop is
//! playing already.

use opendj_engine::{Hotcue, NUM_DECKS};

use super::cues::shown_color;
use super::Browser;

/// How near the playhead, in seconds, a point counts as the one it is on:
/// CALL back from just past a point goes to the one before.
const ON_POINT: f64 = 0.25;

/// Where CALL in `direction` (-1 back, 1 on) goes from `now` among the
/// memory cues and saved loops in `cues`: the point and a saved loop's end.
pub(super) fn call_target(cues: &[Hotcue], now: f64, direction: i32) -> Option<(f64, Option<f64>)> {
    let mut points: Vec<(f64, Option<f64>)> = cues
        .iter()
        .filter(|c| c.is_memory())
        .map(|c| (c.seconds, c.end.filter(|&e| e > c.seconds)))
        .collect();
    points.sort_by(|a, b| a.0.total_cmp(&b.0));
    if direction > 0 {
        points.into_iter().find(|p| p.0 > now + 0.01)
    } else {
        points.into_iter().rev().find(|p| p.0 < now - ON_POINT)
    }
}

/// The memory cue or saved loop DELETE removes with the playhead at `now`:
/// the point the playhead is on (as after CALL), else the saved loop that is
/// playing (`playing_loop`, its start and end). By number and place.
pub(super) fn delete_target(
    cues: &[Hotcue],
    now: f64,
    playing_loop: Option<(f64, f64)>,
) -> Option<(usize, f64)> {
    let memory = || cues.iter().filter(|c| c.is_memory());
    memory()
        .filter(|c| (c.seconds - now).abs() < ON_POINT)
        .min_by(|a, b| (a.seconds - now).abs().total_cmp(&(b.seconds - now).abs()))
        .or_else(|| {
            let (start, end) = playing_loop?;
            memory().find(|c| {
                (c.seconds - start).abs() < 0.01 && c.end.is_some_and(|e| (e - end).abs() < 0.01)
            })
        })
        .map(|c| (c.number, c.seconds))
}

impl Browser {
    /// Called every frame: answers CALL presses and tells the waveforms the
    /// decks' memory cues.
    pub fn tick_memory(&mut self) {
        for deck in 0..NUM_DECKS {
            let id = self.loaded[deck];
            let cues = if id.is_some() {
                self.deck_cues(deck)
            } else {
                Vec::new()
            };
            crate::deck_memory::set(
                deck,
                id.map(|id| (id, crate::deck_memory::marks(&cues, shown_color))),
            );
            let Some(d) = self.cues.decks.get_mut(deck) else {
                continue;
            };
            let edits = [d.memory_edit[0].pressed(), d.memory_edit[1].pressed()];
            let presses = [d.memory_call[0].pressed(), d.memory_call[1].pressed()];
            for (pressed, direction) in presses.into_iter().zip([-1, 1]) {
                if !pressed || id.is_none() {
                    continue;
                }
                let duration = d.duration.get();
                if duration <= 0.0 {
                    continue;
                }
                let now = d.playposition.get() * duration;
                let Some((to, end)) = call_target(&cues, now, direction) else {
                    continue;
                };
                d.playposition.set((to / duration).clamp(0.0, 1.0));
                if !d.play.get_bool() {
                    d.cue_point.set(to);
                }
                if let Some(end) = end {
                    if !d.loop_enabled.get_bool() {
                        d.loop_start.set(to);
                        d.loop_end.set(end);
                    }
                }
            }
            if id.is_none() {
                continue;
            }
            if edits[0] {
                self.add_memory_cue_on(deck);
            }
            if edits[1] {
                let d = &self.cues.decks[deck];
                let now = d.playposition.get() * d.duration.get();
                let (start, end) = (d.loop_start.get(), d.loop_end.get());
                let playing = (d.loop_enabled.get_bool() && end > start && start >= 0.0)
                    .then_some((start, end));
                if let Some((number, seconds)) = delete_target(&cues, now, playing) {
                    self.change_cues(deck, |cues| {
                        cues.retain(|c| !(c.number == number && c.seconds == seconds))
                    });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use opendj_engine::MEMORY_CUE;

    fn cue(number: usize, seconds: f64, end: Option<f64>) -> Hotcue {
        Hotcue {
            number,
            seconds,
            name: String::new(),
            end,
            color: None,
        }
    }

    fn cues() -> Vec<Hotcue> {
        vec![
            cue(MEMORY_CUE + 1, 60.0, Some(68.0)),
            cue(MEMORY_CUE, 30.0, None),
            // A hot cue is no memory cue.
            cue(0, 45.0, None),
        ]
    }

    #[test]
    fn call_on_goes_to_the_next_point() {
        assert_eq!(call_target(&cues(), 0.0, 1), Some((30.0, None)));
        assert_eq!(call_target(&cues(), 30.0, 1), Some((60.0, Some(68.0))));
        assert_eq!(call_target(&cues(), 61.0, 1), None);
    }

    #[test]
    fn delete_removes_the_point_the_playhead_is_on() {
        assert_eq!(delete_target(&cues(), 30.1, None), Some((MEMORY_CUE, 30.0)));
        // Not a hot cue, and not a point the playhead is away from.
        assert_eq!(delete_target(&cues(), 45.0, None), None);
        assert_eq!(delete_target(&cues(), 40.0, None), None);
        // Inside a playing saved loop, that loop.
        assert_eq!(
            delete_target(&cues(), 64.0, Some((60.0, 68.0))),
            Some((MEMORY_CUE + 1, 60.0))
        );
        assert_eq!(delete_target(&cues(), 64.0, Some((60.0, 66.0))), None);
    }

    #[test]
    fn call_back_skips_the_point_just_passed() {
        assert_eq!(call_target(&cues(), 70.0, -1), Some((60.0, Some(68.0))));
        assert_eq!(call_target(&cues(), 60.1, -1), Some((30.0, None)));
        assert_eq!(call_target(&cues(), 20.0, -1), None);
    }
}
