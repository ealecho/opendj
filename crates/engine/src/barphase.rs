//! Settles where bar 1 falls when a beat tracker's downbeats can't agree.
//!
//! A neural tracker's downbeats can split between two places in the bar:
//! in a drum & bass drop it may hear the snare's half-time feel and mark
//! beat 3, in the breakdown beat 1; on a long track it can slip a beat
//! halfway through. The grid takes the place most of them land on, so a
//! track whose two places come close can end up with bar 1 a beat or two
//! off, and flip with small changes in the audio.
//!
//! Dance music changes at bar lines: a drop, a breakdown or a new layer
//! starts on beat 1. So when the downbeats split, this measures how much
//! the sound (low, high and whole band levels) changes at each beat
//! between the bars before it and the bars after it, takes the beats
//! where it changes most, and counts at which place in the bar they fall.
//! A clear winner among the places the downbeats split between gets them
//! all. This is the usual novelty measure from music structure analysis.

use crate::beatphase::LowPass;
use crate::beats::BeatGrid;
use crate::track::Audio;

/// Frames a second the band levels are measured at.
const RATE: f64 = 200.0;
/// Corner (Hz) of the low band (kick and bass).
const LOW_HZ: f32 = 120.0;
/// Corner (Hz) above which the high band starts (hats, snare crack).
const HIGH_HZ: f32 = 1500.0;
/// A place in the bar takes part when it has at least this share of the
/// votes of the place most downbeats land on.
const SPLIT: f64 = 0.5;
/// Beats either side of a beat compared to find how much the sound changes
/// there (two bars).
const SPAN: usize = 8;
/// A change counts when it is the largest within this many beats either
/// side, and this many times the median change.
const PEAK_REACH: usize = 4;
const PEAK_OVER_MEDIAN: f64 = 2.0;
/// The winning place's changes must sum to this many times the next one's.
const WIN: f64 = 2.0;

/// Moves `downbeats` (seconds, sorted) onto one place in the bar of `grid`
/// when they split between places and the changes in `audio` clearly pick
/// one of them. Returns whether they moved.
pub fn settle(audio: &Audio, grid: &BeatGrid, downbeats: &mut [f64]) -> bool {
    if grid.is_empty() || downbeats.is_empty() {
        return false;
    }
    let place = |t: f64| grid.beat_at(t).round().rem_euclid(4.0) as usize;
    let mut votes = [0usize; 4];
    for &d in downbeats.iter() {
        votes[place(d)] += 1;
    }
    let most = *votes.iter().max().unwrap_or(&0) as f64;
    let split: Vec<usize> = (0..4)
        .filter(|&k| votes[k] > 0 && votes[k] as f64 >= SPLIT * most)
        .collect();
    if split.len() < 2 {
        return false;
    }
    let change = changes(audio, grid);
    let score = peak_places(&change);
    let mut ranked = split.clone();
    ranked.sort_by(|&a, &b| score[b].total_cmp(&score[a]));
    let (win, next) = (ranked[0], ranked[1]);
    let debug = std::env::var_os("OPENDJ_BARPHASE_DEBUG").is_some();
    if debug {
        eprintln!("barphase: votes {votes:?} changes {score:.1?}");
    }
    if score[win] <= 0.0 || score[win] < WIN * score[next] {
        return false;
    }
    let mut moved = false;
    for d in downbeats.iter_mut() {
        let k = place(*d);
        if k == win || !split.contains(&k) {
            continue;
        }
        // The nearest beat at the winning place: -2..=1 beats away.
        let by = ((win as i64 - k as i64 + 2).rem_euclid(4) - 2) as f64;
        *d = grid.seconds_at(grid.beat_at(*d).round() + by);
        moved = true;
    }
    if moved {
        downbeats.sort_by(f64::total_cmp);
    }
    if debug {
        eprintln!("barphase: bar 1 on place {win}, moved {moved}");
    }
    moved
}

/// How much the sound changes at each beat of `grid` (numbered from the
/// grid's first marker, which is a bar line), from the bars before to the
/// bars after.
fn changes(audio: &Audio, grid: &BeatGrid) -> Vec<(i64, f64)> {
    let levels = band_levels(audio);
    let frames = levels.len();
    if frames == 0 {
        return Vec::new();
    }
    let first = grid.beat_at(0.0).ceil() as i64;
    let last = grid.beat_at(frames as f64 / RATE).floor() as i64;
    // Each beat's levels, as logs of mean squares: the low and high bands
    // as the beat starts (the kick and the hats or snare on it), the whole
    // signal over the beat, and the low band half a beat on (where a
    // bassline sits between kicks).
    let level = |band: usize, n: i64, from: f64, to: f64| {
        let at = |f: f64| ((grid.seconds_at(n as f64 + f) * RATE).max(0.0) as usize).min(frames);
        let (a, b) = (at(from), at(to));
        let sum: f64 = levels[a..b.max(a)].iter().map(|l| f64::from(l[band])).sum();
        (sum / (b.max(a) - a).max(1) as f64 + 1e-6).ln()
    };
    let feats: Vec<(i64, [f64; 4])> = (first..last)
        .map(|n| {
            (
                n,
                [
                    level(0, n, 0.0, 0.25),
                    level(1, n, 0.0, 0.25),
                    level(2, n, 0.0, 1.0),
                    level(0, n, 0.5, 0.75),
                ],
            )
        })
        .collect();
    if feats.len() <= 2 * SPAN {
        return Vec::new();
    }
    (SPAN..feats.len() - SPAN)
        .map(|i| {
            let mean = |r: std::ops::Range<usize>| {
                let mut m = [0f64; 4];
                for (_, f) in &feats[r] {
                    for (m, v) in m.iter_mut().zip(f) {
                        *m += v / SPAN as f64;
                    }
                }
                m
            };
            let (before, after) = (mean(i - SPAN..i), mean(i..i + SPAN));
            let d = before
                .iter()
                .zip(after)
                .map(|(a, b)| (a - b).powi(2))
                .sum::<f64>()
                .sqrt();
            (feats[i].0, d)
        })
        .collect()
}

/// The size of the largest changes summed by their place in the bar.
fn peak_places(change: &[(i64, f64)]) -> [f64; 4] {
    let mut score = [0f64; 4];
    if change.is_empty() {
        return score;
    }
    let mut sorted: Vec<f64> = change.iter().map(|c| c.1).collect();
    sorted.sort_by(f64::total_cmp);
    let floor = PEAK_OVER_MEDIAN * sorted[sorted.len() / 2];
    for (i, &(n, c)) in change.iter().enumerate() {
        let lo = i.saturating_sub(PEAK_REACH);
        let hi = (i + PEAK_REACH + 1).min(change.len());
        let top = change[lo..hi].iter().all(|o| o.1 <= c);
        if top && c > floor {
            score[n.rem_euclid(4) as usize] += c;
        }
    }
    score
}

/// Counts samples into frames of `rate` a second on average. A frame
/// isn't always the same whole number of samples (44 100 / 200 isn't
/// whole), so frame `k` still starts at `k / rate` seconds over a long
/// track.
struct Frames {
    per_frame: f64,
    samples: u64,
    frames: u64,
    in_frame: usize,
}

impl Frames {
    fn new(sample_rate: u32, rate: f64) -> Self {
        Self {
            per_frame: f64::from(sample_rate) / rate,
            samples: 0,
            frames: 0,
            in_frame: 0,
        }
    }

    /// Counts one sample; at the end of a frame, the frame's length.
    fn tick(&mut self) -> Option<usize> {
        self.samples += 1;
        self.in_frame += 1;
        let end = ((self.frames + 1) as f64 * self.per_frame).round() as u64;
        if self.samples < end {
            return None;
        }
        self.frames += 1;
        Some(std::mem::take(&mut self.in_frame))
    }
}

/// Mean square level of the low band, the high band and the whole signal,
/// [`RATE`] frames a second.
fn band_levels(audio: &Audio) -> Vec<[f32; 3]> {
    let rate = audio.sample_rate as f32;
    let mut frames = Frames::new(audio.sample_rate, RATE);
    let mut low = (LowPass::new(LOW_HZ, rate), LowPass::new(LOW_HZ, rate));
    let mut mid = (LowPass::new(HIGH_HZ, rate), LowPass::new(HIGH_HZ, rate));
    let mut out = Vec::new();
    let mut sum = [0f32; 3];
    for chunk in audio.decoded_chunks() {
        for f in chunk {
            let x = (f[0] + f[1]) * 0.5;
            let l = low.1.run(low.0.run(x));
            let h = x - mid.1.run(mid.0.run(x));
            sum[0] += l * l;
            sum[1] += h * h;
            sum[2] += x * x;
            if let Some(n) = frames.tick() {
                out.push(sum.map(|s| s / n as f32));
                sum = [0.0; 3];
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    const SR: u32 = 22050;
    const PERIOD: f64 = 60.0 / 174.0;
    const BARS: usize = 64;

    /// Drums on every beat throughout, and a bass that comes in for 16
    /// bars and drops out for 16, starting on beat 1 of bar 1.
    fn sections() -> Audio {
        let beats = BARS * 4;
        let len = (beats as f64 * PERIOD * f64::from(SR)) as usize + SR as usize;
        let mut frames = vec![[0f32; 2]; len];
        for i in 0..beats {
            let start = (i as f64 * PERIOD * f64::from(SR)) as usize;
            for j in 0..(SR as usize / 20) {
                let t = j as f32 / SR as f32;
                // A hat-like click: noise from a cheap hash.
                let noise = ((start + j) as f32 * 12.9898).sin() * 43758.547;
                let v = 0.2 * (noise - noise.floor() - 0.5) * (-t * 60.0).exp();
                if let Some(f) = frames.get_mut(start + j) {
                    f[0] += v;
                    f[1] += v;
                }
            }
        }
        let beat_len = PERIOD * f64::from(SR);
        for (k, f) in frames.iter_mut().enumerate() {
            let bar = (k as f64 / beat_len / 4.0) as usize;
            if (bar / 16) % 2 == 1 {
                let v = 0.5 * (TAU * 50.0 * k as f32 / SR as f32).sin();
                f[0] += v;
                f[1] += v;
            }
        }
        Audio::from_frames(SR, frames)
    }

    #[test]
    fn frames_keep_time_when_the_rate_does_not_divide() {
        let mut frames = Frames::new(44_100, RATE);
        let mut count = 0;
        for _ in 0..44_100 * 180 {
            if frames.tick().is_some() {
                count += 1;
            }
        }
        assert_eq!(count, 200 * 180);
    }

    #[test]
    fn split_downbeats_move_to_where_the_sections_change() {
        let audio = sections();
        let grid = BeatGrid::constant(174.0, 0.0);
        // Downbeats split: more on beat 3 than on beat 1.
        let mut downbeats: Vec<f64> = (0..BARS)
            .map(|b| {
                let beat = if b % 3 == 0 { 0 } else { 2 };
                (b * 4 + beat) as f64 * PERIOD
            })
            .collect();
        assert!(settle(&audio, &grid, &mut downbeats));
        for d in &downbeats {
            let n = grid.beat_at(*d).round() as i64;
            assert_eq!(n.rem_euclid(4), 0, "{d}");
        }
    }

    #[test]
    fn downbeats_that_agree_stay() {
        let audio = sections();
        let grid = BeatGrid::constant(174.0, 0.0);
        let mut downbeats: Vec<f64> = (0..BARS).map(|b| (b * 4 + 2) as f64 * PERIOD).collect();
        downbeats[0] = 0.0;
        let before = downbeats.clone();
        assert!(!settle(&audio, &grid, &mut downbeats));
        assert_eq!(downbeats, before);
    }
}
