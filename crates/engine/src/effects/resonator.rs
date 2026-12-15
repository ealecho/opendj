//! Resonator: the music strikes a bank of 24 tuned modes, as an audio input
//! strikes Mutable Instruments Rings. The modes come from the `mi-plaits-dsp`
//! port of Plaits' resonator (MIT), which Plaits took from Rings. They are
//! tuned to the root of the target's key (C when it has none), so the ringing
//! sits in the track's key.
//!
//! The resonator works on blocks of [`BLOCK`] frames, so what it adds comes
//! one block (about a third of a millisecond) late; the dry signal passes
//! straight through.

use mi_plaits_dsp::physical_modelling::resonator::{Resonator as Modes, MAX_NUM_MODES};

use super::{glide, soft, Ctx, MAX_PARAMETERS};

/// Frames per resonator block.
const BLOCK: usize = 16;

/// The root's octave: C3 to B3.
const C3_HZ: f32 = 130.812_78;

/// Brings the modes' summed level back to about the input's.
const MAKEUP: f32 = 0.35;

/// How fast the ringing's level follows the music, in seconds.
const LEVEL_SECONDS: f32 = 0.3;

pub(super) struct Resonator {
    sample_rate: f32,
    /// Left and right banks, struck at different points so they ring with
    /// different overtones and the sound is wide.
    modes: [Modes; 2],
    input: [[f32; BLOCK]; 2],
    output: [[f32; BLOCK]; 2],
    /// Frame within the current block.
    at: usize,
    /// Root as a fraction of the sample rate.
    f0: f32,
    structure: f32,
    structure_target: f32,
    brightness: f32,
    brightness_target: f32,
    decay: f32,
    decay_target: f32,
    send: f32,
    send_target: f32,
    /// Input high-pass state: the lowest bass would only boom.
    hp: [f32; 2],
    hp_coef: f32,
    /// Mean square of what strikes the modes and of their ringing, over
    /// about [`LEVEL_SECONDS`], and the gain that keeps the ringing no
    /// louder than the music: music in the key the modes are tuned to
    /// (their whole point) would otherwise ring 12 dB over the track.
    level_in: f32,
    level_out: f32,
    level_coef: f32,
    gain: f32,
    fresh: bool,
}

/// `tonic` (0..12 from C) in the octave above C3, as a fraction of `rate`.
pub(super) fn root(tonic: Option<u8>, rate: f32) -> f32 {
    let semitones = tonic.unwrap_or(0).min(11) as f32;
    C3_HZ * 2f32.powf(semitones / 12.0) / rate
}

impl Resonator {
    pub(super) fn new(sample_rate: f32) -> Self {
        let mut s = Self {
            sample_rate,
            modes: [Modes::new(), Modes::new()],
            input: [[0.0; BLOCK]; 2],
            output: [[0.0; BLOCK]; 2],
            at: 0,
            f0: root(None, sample_rate),
            structure: 0.25,
            structure_target: 0.25,
            brightness: 0.6,
            brightness_target: 0.6,
            decay: 0.6,
            decay_target: 0.6,
            send: 1.0,
            send_target: 1.0,
            hp: [0.0; 2],
            // About 80 Hz.
            hp_coef: (-std::f32::consts::TAU * 80.0 / sample_rate).exp(),
            level_in: 0.0,
            level_out: 0.0,
            level_coef: 1.0 - (-(BLOCK as f32) / (LEVEL_SECONDS * sample_rate)).exp(),
            gain: 1.0,
            fresh: true,
        };
        s.reset();
        s
    }

    pub(super) fn reset(&mut self) {
        self.modes[0].init(0.15, MAX_NUM_MODES);
        self.modes[1].init(0.35, MAX_NUM_MODES);
        self.input = [[0.0; BLOCK]; 2];
        self.output = [[0.0; BLOCK]; 2];
        self.at = 0;
        self.hp = [0.0; 2];
        self.level_in = 0.0;
        self.level_out = 0.0;
        self.gain = 1.0;
        self.fresh = true;
    }

    /// Structure, Brightness, Decay, Send (all 0..1).
    pub(super) fn prepare(&mut self, p: &[f32; MAX_PARAMETERS], ctx: Ctx) {
        self.f0 = root(ctx.tonic, self.sample_rate);
        // The stiffness table is read one step past the index, so stay just
        // below its end.
        self.structure_target = p[0].clamp(0.0, 0.995);
        self.brightness_target = p[1].clamp(0.0, 1.0);
        // The bank's own damping runs from a short knock to minutes of ring;
        // the knob keeps to the musical part of it.
        self.decay_target = 0.3 + 0.62 * p[2].clamp(0.0, 1.0);
        self.send_target = p[3].clamp(0.0, 1.0);
        if self.fresh {
            self.fresh = false;
            self.structure = self.structure_target;
            self.brightness = self.brightness_target;
            self.decay = self.decay_target;
            self.send = self.send_target;
        }
    }

    #[inline]
    pub(super) fn process(&mut self, x: [f32; 2]) -> [f32; 2] {
        glide(&mut self.send, self.send_target);
        for (c, &v) in x.iter().enumerate() {
            // One-pole high-pass: x minus its low-passed self.
            self.hp[c] = v + self.hp_coef * (self.hp[c] - v);
            self.input[c][self.at] = (v - self.hp[c]) * self.send;
        }
        let y = [self.output[0][self.at], self.output[1][self.at]];
        self.at += 1;
        if self.at == BLOCK {
            self.at = 0;
            self.run_block();
        }
        [x[0] + soft(y[0]), x[1] + soft(y[1])]
    }

    /// Rings the banks with the block just gathered.
    fn run_block(&mut self) {
        // The knobs glide once a block, about 20 ms across the range.
        for _ in 0..BLOCK {
            glide(&mut self.structure, self.structure_target);
            glide(&mut self.brightness, self.brightness_target);
            glide(&mut self.decay, self.decay_target);
        }
        let mut energy_in = 0.0;
        let mut energy_out = 0.0;
        for c in 0..2 {
            energy_in += self.input[c].iter().map(|v| v * v).sum::<f32>();
            let out = &mut self.output[c];
            *out = [0.0; BLOCK];
            self.modes[c].process(
                self.f0,
                self.structure,
                self.brightness,
                self.decay,
                &self.input[c],
                out,
            );
            for v in out.iter_mut() {
                *v *= MAKEUP;
            }
            energy_out += out.iter().map(|v| v * v).sum::<f32>();
        }
        // The ringing never louder than the (high-passed) music striking
        // it; quieter ringing is left as it is.
        let n = (2 * BLOCK) as f32;
        self.level_in += (energy_in / n - self.level_in) * self.level_coef;
        self.level_out += (energy_out / n - self.level_out) * self.level_coef;
        let want = if self.level_out > self.level_in && self.level_out > 1e-12 {
            (self.level_in / self.level_out).sqrt()
        } else {
            1.0
        };
        for c in 0..2 {
            for v in self.output[c].iter_mut() {
                // A smooth step from the last block's gain to this one's.
                self.gain += (want - self.gain) * (1.0 / 64.0);
                *v *= self.gain;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(tonic: Option<u8>) -> Ctx {
        Ctx {
            sample_rate: 48_000.0,
            beat_seconds: 0.5,
            beat: None,
            tonic,
        }
    }

    fn rms(v: &[f32]) -> f32 {
        (v.iter().map(|x| x * x).sum::<f32>() / v.len() as f32).sqrt()
    }

    #[test]
    fn root_follows_the_key() {
        assert!((root(None, 48_000.0) * 48_000.0 - C3_HZ).abs() < 0.01);
        // A is 9 semitones above C: 220 Hz.
        assert!((root(Some(9), 48_000.0) * 48_000.0 - 220.0).abs() < 0.01);
    }

    #[test]
    fn rings_on_after_the_input_stops_and_stays_in_range() {
        let mut r = Resonator::new(48_000.0);
        r.prepare(&[0.25, 0.6, 0.8, 1.0], ctx(Some(9)));
        // Half a second of noise, then silence.
        let mut seed = 1u32;
        let mut wet = Vec::new();
        for i in 0..48_000 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let n = if i < 24_000 {
                (seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5
            } else {
                0.0
            };
            let y = r.process([n, n]);
            assert!(y[0].is_finite() && y[0].abs() < 4.0);
            wet.push(y[0] - n);
        }
        let during = rms(&wet[12_000..24_000]);
        let after = rms(&wet[24_100..26_000]);
        assert!(during > 0.01, "the modes ring: {during}");
        assert!(
            after > 0.1 * during,
            "and keep ringing: {after} vs {during}"
        );
        assert!(during < 1.5, "near the input's level: {during}");
    }

    #[test]
    fn send_zero_passes_the_music_through() {
        let mut r = Resonator::new(48_000.0);
        r.prepare(&[0.25, 0.6, 0.6, 0.0], ctx(None));
        for i in 0..4_800 {
            let x = (i as f32 * 0.05).sin() * 0.5;
            let y = r.process([x, x]);
            assert!((y[0] - x).abs() < 1e-6);
        }
    }
}
