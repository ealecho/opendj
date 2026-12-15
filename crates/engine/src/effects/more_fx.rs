//! Stretch, Shepard, Reverse Echo and Multi Tap: effects that fill gaps a
//! comparison with other DJ software's effect lists showed. Written for
//! openDJ from the textbook ideas (granular time stretch, Shepard-Risset
//! glissando, reverse delay, multi-tap delay); no code is copied.

use std::f32::consts::{PI, TAU};

use super::{beats, glide, lock_to_beat, soft, tap, Ctx, MAX_PARAMETERS};
use crate::dsp::Svf;

/// The four effects' states, kept together in one box by
/// [`super::Instance`].
pub(super) struct MoreFx {
    pub(super) stretch: Stretch,
    pub(super) shepard: Shepard,
    pub(super) reverse_echo: ReverseEcho,
    pub(super) multi_tap: MultiTap,
}

impl MoreFx {
    pub(super) fn new(sample_rate: f32) -> Self {
        Self {
            stretch: Stretch::new(sample_rate),
            shepard: Shepard::new(sample_rate),
            reverse_echo: ReverseEcho::new(sample_rate),
            multi_tap: MultiTap::new(sample_rate),
        }
    }
}

/// Length of the short fades at a restart, in seconds.
const FADE_SECONDS: f32 = 0.003;

// ---------------------------------------------------------------------------
// Stretch

/// Each grain of the pitch-keeping stretch, in seconds. Two grains overlap
/// by half under sin² windows, which add up to exactly one.
const GRAIN_SECONDS: f32 = 0.06;

/// Slows the music down on the beat: at the start of each cycle it plays
/// live, then falls further and further behind, stretched to 1/2 or 1/4 of
/// its speed, and catches up with the live music at the next cycle. With
/// Repitch it slows like a tape (the pitch drops); without, grains keep the
/// pitch and only time stretches.
pub(super) struct Stretch {
    len: usize,
    write: usize,
    /// How far behind the newest frame the slowed playhead is, in frames.
    lag: f32,
    /// Playback speed (1 = live), gliding towards `speed_target`.
    speed: f32,
    speed_target: f32,
    repitch: bool,
    /// Where the cycle is (0..1), its per-frame step, and whether the beat
    /// lock still has to snap.
    phase: f32,
    step: f32,
    fresh: bool,
    cycle_frames: f32,
    /// The two grains: the lag each reads at and its age in frames.
    grains: [(f32, f32); 2],
    grain_len: f32,
    fade: f32,
    /// Reset since the last `prepare`: the speed starts at its target.
    settle: bool,
}

impl Stretch {
    pub(super) fn new(sample_rate: f32) -> Self {
        let grain_len = GRAIN_SECONDS * sample_rate;
        Self {
            len: 0,
            write: 0,
            lag: 2.0,
            speed: 0.5,
            speed_target: 0.5,
            repitch: false,
            phase: 0.0,
            step: 0.0,
            fresh: true,
            cycle_frames: sample_rate,
            grains: [(2.0, 0.0), (2.0, 0.5 * grain_len)],
            grain_len,
            fade: FADE_SECONDS * sample_rate,
            settle: true,
        }
    }

    pub(super) fn reset(&mut self, mem: &mut [f32]) {
        self.len = mem.len() / 2;
        mem[..2 * self.len].fill(0.0);
        self.write = 0;
        self.lag = 2.0;
        self.grains = [(2.0, 0.0), (2.0, 0.5 * self.grain_len)];
        self.phase = 0.0;
        self.fresh = true;
        self.settle = true;
    }

    pub(super) fn prepare(&mut self, p: &[f32; MAX_PARAMETERS], ctx: Ctx) {
        // Time: a cycle of 1/4 to 2 beats. Stretch: 1x to 4x slower.
        let cycle = beats(p[0], -2, 1);
        self.cycle_frames = (cycle * ctx.beat_seconds * ctx.sample_rate).max(64.0);
        self.step = 1.0 / self.cycle_frames;
        lock_to_beat(
            &mut self.phase,
            &mut self.step,
            &mut self.fresh,
            ctx.beat,
            cycle,
        );
        self.speed_target = 1.0 / (2.0 * p[1]).exp2();
        self.repitch = p[2] >= 0.5;
        if std::mem::take(&mut self.settle) {
            self.speed = self.speed_target;
        }
    }

    #[inline]
    pub(super) fn process(&mut self, mem: &mut [f32], x: [f32; 2]) -> [f32; 2] {
        if self.len < 8 {
            return x;
        }
        let (l, r) = mem[..2 * self.len].split_at_mut(self.len);
        l[self.write] = x[0];
        r[self.write] = x[1];
        self.write += 1;
        if self.write == self.len {
            self.write = 0;
        }
        glide(&mut self.speed, self.speed_target);
        self.phase += self.step;
        if self.phase >= 1.0 {
            // Back to the live music.
            self.phase -= 1.0;
            self.lag = 2.0;
        }
        let most = (self.len as f32 - self.grain_len - 8.0).max(2.0);
        self.lag = (self.lag + 1.0 - self.speed).min(most);
        let into = self.phase * self.cycle_frames;
        let left = self.cycle_frames - into;
        let env = (into / self.fade).min(left / self.fade).min(1.0);
        let y = if self.repitch {
            [tap(l, self.write, self.lag), tap(r, self.write, self.lag)]
        } else {
            let mut y = [0.0; 2];
            for g in &mut self.grains {
                if g.1 >= self.grain_len {
                    *g = (self.lag, g.1 - self.grain_len);
                }
                let w = (PI * g.1 / self.grain_len).sin();
                let w = w * w;
                y[0] += w * tap(l, self.write, g.0);
                y[1] += w * tap(r, self.write, g.0);
                g.1 += 1.0;
            }
            y
        };
        [y[0] * env, y[1] * env]
    }
}

// ---------------------------------------------------------------------------
// Shepard

/// Band-pass filters an octave apart.
const SHEPARD_BANDS: usize = 8;
/// The lowest filter's frequency at the start of its climb.
const SHEPARD_LOW_HZ: f32 = 32.0;
/// Frames between filter retunes (the filters glide in between).
const SHEPARD_RETUNE: u32 = 16;

/// An endless filter sweep: band-passes an octave apart all climb (or fall)
/// together, each fading in at the bottom and out at the top, so the sound
/// seems to rise for ever, as a Shepard tone does. Locked to the beat: one
/// octave every 1/2 to 8 beats.
pub(super) struct Shepard {
    svf: [Svf; SHEPARD_BANDS],
    gains: [f32; SHEPARD_BANDS],
    /// Each filter's frequency now.
    freqs: [f32; SHEPARD_BANDS],
    phase: f32,
    step: f32,
    fresh: bool,
    down: bool,
    q: f32,
    q_target: f32,
    count: u32,
    sample_rate: f32,
}

impl Shepard {
    pub(super) fn new(sample_rate: f32) -> Self {
        Self {
            svf: Default::default(),
            gains: [0.0; SHEPARD_BANDS],
            freqs: [0.0; SHEPARD_BANDS],
            phase: 0.0,
            step: 0.0,
            fresh: true,
            down: false,
            q: 3.0,
            q_target: 3.0,
            count: 0,
            sample_rate,
        }
    }

    pub(super) fn reset(&mut self) {
        self.svf = Default::default();
        self.fresh = true;
        self.count = 0;
        self.q = self.q_target;
    }

    pub(super) fn prepare(&mut self, p: &[f32; MAX_PARAMETERS], ctx: Ctx) {
        // Rate: an octave every 1/2 to 8 beats. Direction: up or down.
        // Resonance: Q 2 to 12.
        let octave = beats(p[0], -1, 3);
        self.step = 1.0 / (octave * ctx.beat_seconds * ctx.sample_rate);
        lock_to_beat(
            &mut self.phase,
            &mut self.step,
            &mut self.fresh,
            ctx.beat,
            octave,
        );
        self.down = p[1] >= 0.5;
        self.q_target = 2.0 + 10.0 * p[2];
    }

    /// Points each filter at its place on the climb and sets its level.
    fn retune(&mut self) {
        let climb = if self.down {
            1.0 - self.phase
        } else {
            self.phase
        };
        for k in 0..SHEPARD_BANDS {
            let pos = k as f32 + climb;
            let f = SHEPARD_LOW_HZ * pos.exp2();
            self.freqs[k] = f;
            self.svf[k].set(self.sample_rate, f, self.q);
            // A raised-cosine bell over the octaves: silent at both ends.
            self.gains[k] = 0.5 - 0.5 * (TAU * pos / SHEPARD_BANDS as f32).cos();
        }
    }

    #[inline]
    pub(super) fn process(&mut self, x: [f32; 2]) -> [f32; 2] {
        self.phase += self.step;
        if self.phase >= 1.0 {
            self.phase -= 1.0;
        }
        if self.count == 0 {
            glide(&mut self.q, self.q_target);
            self.retune();
        }
        self.count = (self.count + 1) % SHEPARD_RETUNE;
        // Narrower bands pass less: make up for it, so turning the
        // resonance up changes the colour more than the level.
        let makeup = 1.4 * self.q.sqrt();
        let mut y = [0.0; 2];
        for (svf, g) in self.svf.iter_mut().zip(self.gains) {
            let k = svf.k;
            let bp = svf.process(x)[1];
            y[0] += g * k * bp[0];
            y[1] += g * k * bp[1];
        }
        [soft(y[0] * makeup), soft(y[1] * makeup)]
    }
}

// ---------------------------------------------------------------------------
// Reverse Echo

/// An echo whose repeats play backwards: each stretch of `Time` is played
/// in reverse once it has been heard, swelling up into the beat. Two
/// readers half a stretch apart under sin² windows keep it click-free.
pub(super) struct ReverseEcho {
    len: usize,
    write: usize,
    /// Frames into the current stretch, and the stretch's length.
    t: f32,
    d: f32,
    d_target: f32,
    feedback: f32,
    feedback_target: f32,
    send: f32,
    send_target: f32,
    tone: [f32; 2],
    tone_coef: f32,
    /// Reset since the last `prepare`: the glides start at their targets.
    settle: bool,
    /// Freeze: takes in nothing and loops what it holds (see
    /// [`super::Instance::set_switches`]).
    pub(super) freeze: bool,
}

impl ReverseEcho {
    pub(super) fn new(sample_rate: f32) -> Self {
        Self {
            len: 0,
            write: 0,
            t: 0.0,
            d: sample_rate * 0.5,
            d_target: sample_rate * 0.5,
            feedback: 0.0,
            feedback_target: 0.0,
            send: 0.0,
            send_target: 0.0,
            tone: [0.0; 2],
            tone_coef: 1.0 - (-TAU * 7_000.0 / sample_rate).exp(),
            settle: true,
            freeze: false,
        }
    }

    pub(super) fn reset(&mut self, mem: &mut [f32]) {
        self.len = mem.len() / 2;
        mem[..2 * self.len].fill(0.0);
        self.write = 0;
        self.t = 0.0;
        self.tone = [0.0; 2];
        self.settle = true;
    }

    pub(super) fn prepare(&mut self, p: &[f32; MAX_PARAMETERS], ctx: Ctx) {
        // Time: 1/4 to 2 beats, as long as half the buffer allows.
        let most = ((self.len as f32 - 8.0) / 2.0).max(64.0);
        self.d_target = (beats(p[0], -2, 1) * ctx.beat_seconds * ctx.sample_rate).clamp(64.0, most);
        self.feedback_target = 0.85 * p[1];
        self.send_target = p[2];
        if std::mem::take(&mut self.settle) {
            self.d = self.d_target;
            self.feedback = self.feedback_target;
            self.send = self.send_target;
        }
    }

    #[inline]
    pub(super) fn process(&mut self, mem: &mut [f32], x: [f32; 2]) -> [f32; 2] {
        if self.len < 8 {
            return x;
        }
        let (l, r) = mem[..2 * self.len].split_at_mut(self.len);
        self.feedback += (self.feedback_target - self.feedback) * 0.002;
        glide(&mut self.send, self.send_target);
        let d = self.d;
        let mut e = [0.0; 2];
        for j in 0..2 {
            let a = (self.t + 0.5 * j as f32 * d) % d;
            // Reading backwards while writing forwards: the reader falls
            // behind twice as fast as time passes.
            let lag = 2.0 * a + 1.0;
            let w = (PI * a / d).sin();
            let w = w * w;
            e[0] += w * tap(l, self.write, lag);
            e[1] += w * tap(r, self.write, lag);
        }
        for (t, v) in self.tone.iter_mut().zip(e) {
            *t += (v - *t) * self.tone_coef;
        }
        if self.freeze {
            // Loops what is in the line, one stretch long, as it is.
            let back = d.round().max(1.0);
            l[self.write] = tap(l, self.write, back);
            r[self.write] = tap(r, self.write, back);
        } else {
            l[self.write] = x[0] * self.send + soft(self.tone[0] * self.feedback);
            r[self.write] = x[1] * self.send + soft(self.tone[1] * self.feedback);
        }
        self.write += 1;
        if self.write == self.len {
            self.write = 0;
        }
        self.t += 1.0;
        if self.t >= d {
            self.t -= d;
            // A new time takes over between stretches.
            self.d = self.d_target;
            self.t = self.t.min(self.d - 1.0);
        }
        [x[0] + e[0], x[1] + e[1]]
    }
}

// ---------------------------------------------------------------------------
// Multi Tap

/// Where the taps sit, as parts of `Time`, how loud each is and which side
/// it leans to (scaled by Spread). The last one feeds back.
const TAPS: [(f32, f32, f32); 4] = [
    (0.25, 0.32, -1.0),
    (0.5, 0.45, 1.0),
    (0.75, 0.28, -0.6),
    (1.0, 0.65, 0.0),
];

/// A delay heard on every quarter of `Time`, the taps thrown left and right,
/// with the whole pattern repeating from the last tap.
pub(super) struct MultiTap {
    len: usize,
    write: usize,
    delay: f32,
    target: f32,
    feedback: f32,
    feedback_target: f32,
    spread: f32,
    spread_target: f32,
    send: f32,
    send_target: f32,
    tone: [f32; 2],
    tone_coef: f32,
    /// Reset since the last `prepare`: the glides start at their targets.
    settle: bool,
    /// Freeze: takes in nothing and loops the pattern it holds.
    pub(super) freeze: bool,
}

impl MultiTap {
    pub(super) fn new(sample_rate: f32) -> Self {
        Self {
            len: 0,
            write: 0,
            delay: -1.0,
            target: 1.0,
            feedback: 0.0,
            feedback_target: 0.0,
            spread: 0.0,
            spread_target: 0.0,
            send: 0.0,
            send_target: 0.0,
            tone: [0.0; 2],
            tone_coef: 1.0 - (-TAU * 6_000.0 / sample_rate).exp(),
            settle: true,
            freeze: false,
        }
    }

    pub(super) fn reset(&mut self, mem: &mut [f32]) {
        self.len = mem.len() / 2;
        mem[..2 * self.len].fill(0.0);
        self.write = 0;
        self.delay = -1.0;
        self.tone = [0.0; 2];
        self.settle = true;
    }

    pub(super) fn prepare(&mut self, p: &[f32; MAX_PARAMETERS], ctx: Ctx) {
        // Time: 1/4 to 4 beats for the whole pattern.
        let most = (self.len as f32 - 4.0).max(1.0);
        self.target = (beats(p[0], -2, 2) * ctx.beat_seconds * ctx.sample_rate).clamp(1.0, most);
        if self.delay < 0.0 && self.len > 0 {
            self.delay = self.target;
        }
        self.feedback_target = 0.8 * p[1];
        self.spread_target = p[2];
        self.send_target = p[3];
        if std::mem::take(&mut self.settle) {
            self.feedback = self.feedback_target;
            self.spread = self.spread_target;
            self.send = self.send_target;
        }
    }

    #[inline]
    pub(super) fn process(&mut self, mem: &mut [f32], x: [f32; 2]) -> [f32; 2] {
        if self.len < 8 {
            return x;
        }
        let (l, r) = mem[..2 * self.len].split_at_mut(self.len);
        self.delay += (self.target - self.delay) * 0.0005;
        self.feedback += (self.feedback_target - self.feedback) * 0.002;
        glide(&mut self.spread, self.spread_target);
        glide(&mut self.send, self.send_target);
        let mut e = [0.0; 2];
        let mut last = [0.0; 2];
        for (part, gain, side) in TAPS {
            let at = (part * self.delay).max(1.0);
            let v = [tap(l, self.write, at), tap(r, self.write, at)];
            let m = 0.5 * (v[0] + v[1]);
            let pan = side * self.spread;
            // Towards one side: the tap's own stereo narrows into the mono
            // sum and moves over, keeping its level.
            let w = pan.abs();
            let (to_l, to_r) = if pan < 0.0 {
                (1.0 + w, 1.0 - w)
            } else {
                (1.0 - w, 1.0 + w)
            };
            e[0] += gain * ((1.0 - w) * v[0] + w * m * to_l);
            e[1] += gain * ((1.0 - w) * v[1] + w * m * to_r);
            last = v;
        }
        for (t, v) in self.tone.iter_mut().zip(last) {
            *t += (v - *t) * self.tone_coef;
        }
        if self.freeze {
            // Loops the whole pattern as it is.
            let back = self.delay.round().max(1.0);
            l[self.write] = tap(l, self.write, back);
            r[self.write] = tap(r, self.write, back);
        } else {
            l[self.write] = x[0] * self.send + soft(self.tone[0] * self.feedback);
            r[self.write] = x[1] * self.send + soft(self.tone[1] * self.feedback);
        }
        self.write += 1;
        if self.write == self.len {
            self.write = 0;
        }
        [x[0] + e[0], x[1] + e[1]]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    /// 120 BPM, no beat grid.
    fn ctx() -> Ctx {
        Ctx {
            sample_rate: SR,
            beat_seconds: 0.5,
            beat: None,
            tonic: None,
        }
    }

    fn params(p: &[f32]) -> [f32; MAX_PARAMETERS] {
        let mut out = [0.0; MAX_PARAMETERS];
        out[..p.len()].copy_from_slice(p);
        out
    }

    fn sine(hz: f32, i: usize) -> [f32; 2] {
        let v = 0.5 * (TAU * hz * i as f32 / SR).sin();
        [v, v]
    }

    /// Upward zero crossings per second of the left channel.
    fn pitch(y: &[[f32; 2]]) -> f32 {
        let ups = y
            .windows(2)
            .filter(|w| w[0][0] < 0.0 && w[1][0] >= 0.0)
            .count();
        ups as f32 * SR / y.len() as f32
    }

    fn rms(y: &[[f32; 2]]) -> f32 {
        (y.iter().map(|v| v[0] * v[0] + v[1] * v[1]).sum::<f32>() / (2 * y.len()) as f32).sqrt()
    }

    #[test]
    fn stretch_keeps_the_pitch_and_repitch_drops_it() {
        // A 2 beat (1 s) cycle at a quarter of the speed.
        for (repitch, want) in [(0.0, 440.0), (1.0, 110.0)] {
            let mut mem = vec![0.0; 2 * 96_004];
            let mut fx = Stretch::new(SR);
            fx.reset(&mut mem);
            fx.prepare(&params(&[1.0, 1.0, repitch]), ctx());
            let y: Vec<_> = (0..24_000)
                .map(|i| fx.process(&mut mem, sine(440.0, i)))
                .collect();
            // Past the first quarter, once the speed has settled.
            let heard = pitch(&y[12_000..23_000]);
            assert!(
                (heard - want).abs() < 0.08 * want,
                "repitch {repitch}: {heard} Hz"
            );
            assert!(y.iter().all(|v| v[0].is_finite() && v[0].abs() < 1.0));
        }
    }

    #[test]
    fn stretch_at_full_speed_plays_live() {
        let mut mem = vec![0.0; 2 * 96_004];
        let mut fx = Stretch::new(SR);
        fx.reset(&mut mem);
        fx.prepare(&params(&[1.0, 0.0, 1.0]), ctx());
        let x: Vec<_> = (0..20_000).map(|i| sine(300.0, i)).collect();
        let y: Vec<_> = x.iter().map(|&v| fx.process(&mut mem, v)).collect();
        for i in 1_000..19_000 {
            assert!((y[i][0] - x[i - 1][0]).abs() < 1e-3, "frame {i}");
        }
    }

    #[test]
    fn stretch_restarts_on_the_beat() {
        // 1/4 beat cycles at 120 BPM: back to live every 6,000 frames.
        let mut mem = vec![0.0; 2 * 96_004];
        let mut fx = Stretch::new(SR);
        fx.reset(&mut mem);
        let c = Ctx {
            beat: Some(0.0),
            ..ctx()
        };
        fx.prepare(&params(&[0.0, 1.0, 1.0]), c);
        for _ in 0..5_999 {
            fx.process(&mut mem, [0.1, 0.1]);
        }
        assert!(fx.lag > 4_000.0);
        fx.process(&mut mem, [0.1, 0.1]);
        fx.process(&mut mem, [0.1, 0.1]);
        assert!(fx.lag < 5.0);
    }

    #[test]
    fn shepard_keeps_a_steady_level_while_it_climbs() {
        let mut fx = Shepard::new(SR);
        fx.prepare(&params(&[0.5, 0.0, 0.3]), ctx());
        let mut levels = Vec::new();
        for phase in 0..20 {
            fx.phase = phase as f32 / 20.0;
            fx.retune();
            levels.push(fx.gains.iter().sum::<f32>());
            let top = fx.freqs.iter().copied().fold(0.0, f32::max);
            assert!(top > 0.0);
        }
        // The bells always add up to half the bands.
        for l in levels {
            assert!((l - 0.5 * SHEPARD_BANDS as f32).abs() < 1e-3);
        }
    }

    #[test]
    fn shepard_rises_and_falls() {
        // Where the loudest band sits, a little later in the cycle.
        let centre = |down: f32| {
            let mut fx = Shepard::new(SR);
            fx.prepare(&params(&[0.5, down, 0.3]), ctx());
            fx.phase = 0.2;
            fx.retune();
            let a = fx.freqs[3];
            fx.phase = 0.3;
            fx.retune();
            fx.freqs[3] - a
        };
        assert!(centre(0.0) > 0.0);
        assert!(centre(1.0) < 0.0);
    }

    #[test]
    fn shepard_on_noise_stays_near_the_input_level() {
        let mut fx = Shepard::new(SR);
        let mut seed = 1u32;
        let mut noise = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5
        };
        for q in [0.0, 0.5, 1.0] {
            fx.reset();
            fx.prepare(&params(&[0.5, 0.0, q]), ctx());
            let x: Vec<_> = (0..96_000)
                .map(|_| {
                    let v = 0.3 * noise();
                    [v, v]
                })
                .collect();
            let y: Vec<_> = x.iter().map(|&v| fx.process(v)).collect();
            let ratio = rms(&y[4_800..]) / rms(&x[4_800..]);
            assert!((0.3..1.5).contains(&ratio), "resonance {q}: level {ratio}");
        }
    }

    #[test]
    fn reverse_echo_plays_a_sound_backwards_and_dies_away() {
        // Time 1/4 beat (6,000 frames), no feedback.
        let mut mem = vec![0.0; 2 * 96_004];
        let mut fx = ReverseEcho::new(SR);
        fx.reset(&mut mem);
        fx.prepare(&params(&[0.0, 0.0, 1.0]), ctx());
        assert_eq!(fx.d, 6_000.0);
        // A rising ramp over 1,000 frames.
        let y: Vec<_> = (0..30_000)
            .map(|i| {
                let v = if i < 1_000 { i as f32 / 1_000.0 } else { 0.0 };
                fx.process(&mut mem, [v, v])
            })
            .collect();
        let wet: Vec<f32> = y
            .iter()
            .enumerate()
            .map(|(i, v)| {
                let dry = if i < 1_000 { i as f32 / 1_000.0 } else { 0.0 };
                v[0] - dry
            })
            .collect();
        // Something comes back, and none of it after two stretches.
        assert!(wet[1_000..13_000].iter().any(|v| v.abs() > 0.05));
        assert!(wet[14_000..].iter().all(|v| v.abs() < 1e-6));
        // Backwards: in the first echo, the loud end of the ramp comes
        // before its quiet start.
        let first = wet[1_000..13_000]
            .iter()
            .position(|v| v.abs() > 0.05)
            .unwrap()
            + 1_000;
        let loudest = wet[1_000..13_000]
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
            .unwrap()
            .0
            + 1_000;
        assert!(loudest <= first + 900, "first {first}, loudest {loudest}");
    }

    #[test]
    fn reverse_echo_full_feedback_stays_bounded() {
        let mut mem = vec![0.0; 2 * 96_004];
        let mut fx = ReverseEcho::new(SR);
        fx.reset(&mut mem);
        fx.prepare(&params(&[0.5, 1.0, 1.0]), ctx());
        for i in 0..20 * 48_000 {
            let y = fx.process(&mut mem, sine(220.0, i));
            assert!(y[0].is_finite() && y[0].abs() < 4.0);
        }
    }

    #[test]
    fn multi_tap_repeats_on_each_quarter() {
        // Time 1 beat (24,000 frames), no feedback, no spread.
        let mut mem = vec![0.0; 2 * 96_004];
        let mut fx = MultiTap::new(SR);
        fx.reset(&mut mem);
        fx.prepare(&params(&[0.5, 0.0, 0.0, 1.0]), ctx());
        let y: Vec<_> = (0..30_000)
            .map(|i| fx.process(&mut mem, if i == 0 { [1.0, 1.0] } else { [0.0; 2] }))
            .collect();
        for (part, gain, _) in TAPS {
            let at = (part * 24_000.0) as usize;
            let peak = y[at - 3..at + 3]
                .iter()
                .map(|v| v[0].abs())
                .fold(0.0, f32::max);
            assert!((peak - gain).abs() < 0.1, "tap at {at}: {peak}");
        }
        assert!(y[1..5_990].iter().all(|v| v[0].abs() < 1e-3));
    }

    #[test]
    fn multi_tap_spread_moves_taps_aside() {
        let mut mem = vec![0.0; 2 * 96_004];
        let mut fx = MultiTap::new(SR);
        fx.reset(&mut mem);
        fx.prepare(&params(&[0.5, 0.0, 1.0, 1.0]), ctx());
        let y: Vec<_> = (0..13_000)
            .map(|i| fx.process(&mut mem, if i == 0 { [1.0, 1.0] } else { [0.0; 2] }))
            .collect();
        // The first tap leans left, the second right.
        let at = |i: usize| {
            y[i - 3..i + 3].iter().fold([0.0f32; 2], |m, v| {
                [m[0].max(v[0].abs()), m[1].max(v[1].abs())]
            })
        };
        let first = at(6_000);
        let second = at(12_000);
        assert!(first[0] > 2.0 * first[1]);
        assert!(second[1] > 2.0 * second[0]);
    }

    /// Renders each effect on a piece of music for listening: 4 s as it is,
    /// then 12 s through the effect at its defaults (and the variants).
    /// `OPENDJ_FX_IN` is raw stereo 32-bit float at 48 kHz, `OPENDJ_FX_BPM`
    /// its tempo; the renders go to `OPENDJ_FX_OUT` as the same raw format.
    #[test]
    #[ignore]
    fn render_for_listening() {
        let (Ok(input), Ok(out)) = (
            std::env::var("OPENDJ_FX_IN"),
            std::env::var("OPENDJ_FX_OUT"),
        ) else {
            return;
        };
        let bpm: f32 = std::env::var("OPENDJ_FX_BPM").map_or(125.0, |b| b.parse().unwrap());
        let bytes = std::fs::read(input).unwrap();
        let x: Vec<[f32; 2]> = bytes
            .as_chunks::<8>()
            .0
            .iter()
            .map(|c| {
                let f = |b: &[u8]| f32::from_le_bytes(b.try_into().unwrap());
                [f(&c[..4]), f(&c[4..])]
            })
            .collect();
        let c = Ctx {
            beat_seconds: 60.0 / bpm,
            ..ctx()
        };
        let dry = (4.0 * SR) as usize;
        let total = x.len().min((16.0 * SR) as usize);
        type Fx = Box<dyn FnMut(&mut [f32], [f32; 2]) -> [f32; 2]>;
        let mut runs: Vec<(&str, Fx)> = Vec::new();
        let mut add = |name, p: [f32; MAX_PARAMETERS], kind: u8| {
            let fx: Fx = match kind {
                0 => {
                    let mut fx = Stretch::new(SR);
                    let mut first = true;
                    Box::new(move |mem, v| {
                        if first {
                            fx.reset(mem);
                            first = false;
                        }
                        fx.prepare(&p, c);
                        fx.process(mem, v)
                    })
                }
                1 => {
                    let mut fx = Shepard::new(SR);
                    Box::new(move |_, v| {
                        fx.prepare(&p, c);
                        fx.process(v)
                    })
                }
                2 => {
                    let mut fx = ReverseEcho::new(SR);
                    let mut first = true;
                    Box::new(move |mem, v| {
                        if first {
                            fx.reset(mem);
                            first = false;
                        }
                        fx.prepare(&p, c);
                        fx.process(mem, v)
                    })
                }
                _ => {
                    let mut fx = MultiTap::new(SR);
                    let mut first = true;
                    Box::new(move |mem, v| {
                        if first {
                            fx.reset(mem);
                            first = false;
                        }
                        fx.prepare(&p, c);
                        fx.process(mem, v)
                    })
                }
            };
            runs.push((name, fx));
        };
        add("stretch", params(&[2.0 / 3.0, 0.5, 0.0]), 0);
        add("stretch-quarter", params(&[2.0 / 3.0, 1.0, 0.0]), 0);
        add("stretch-repitch", params(&[2.0 / 3.0, 0.5, 1.0]), 0);
        add("shepard-up", params(&[0.5, 0.0, 0.3]), 1);
        add("shepard-down", params(&[0.5, 1.0, 0.3]), 1);
        add("shepard-resonant", params(&[0.25, 0.0, 0.9]), 1);
        add("reverse-echo", params(&[2.0 / 3.0, 0.4, 1.0]), 2);
        add("reverse-echo-half", params(&[1.0 / 3.0, 0.6, 1.0]), 2);
        add("multi-tap", params(&[0.5, 0.4, 0.7, 1.0]), 3);
        for (name, mut fx) in runs {
            let mut mem = vec![0.0; 2 * (2.0 * SR) as usize + 8];
            let mut bytes = Vec::with_capacity(8 * total);
            for (i, &v) in x[..total].iter().enumerate() {
                let y = if i < dry { v } else { fx(&mut mem, v) };
                bytes.extend(y[0].to_le_bytes());
                bytes.extend(y[1].to_le_bytes());
            }
            std::fs::write(format!("{out}/{name}.f32"), bytes).unwrap();
        }
    }
}
