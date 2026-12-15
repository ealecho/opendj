//! Pan, Helix, Slip Roll, Pitch Echo and Robot: effects DJs know from club
//! mixers, written for openDJ from textbook ideas (auto-pan, looped slices
//! through a pitch shifter, an echo with a shifter in its loop, ring
//! modulation into a comb). No code is taken from other DJ software.

use std::f32::consts::{FRAC_PI_4, TAU};

use super::{beats, glide, lock_to_beat, soft, Ctx, Echo, PitchShifter, MAX_PARAMETERS};

/// Pan: the track swings between the speakers once per cycle of 1/4 to 16
/// beats, locked to the beat grid, as far as Depth says. Equal-power, so it
/// doesn't dip in the middle.
pub(super) struct Pan {
    phase: f32,
    step: f32,
    unlocked: bool,
    depth: f32,
    depth_target: f32,
}

impl Pan {
    pub(super) fn new() -> Self {
        Self {
            phase: 0.0,
            step: 0.0,
            unlocked: true,
            depth: 0.0,
            depth_target: 0.0,
        }
    }

    pub(super) fn reset(&mut self) {
        self.phase = 0.0;
        self.unlocked = true;
        self.depth = self.depth_target;
    }

    pub(super) fn prepare(&mut self, p: &[f32; MAX_PARAMETERS], ctx: Ctx) {
        // Time: 1/4 to 16 beats a swing there and back; Depth.
        let cycle = beats(p[0], -2, 4);
        self.step = 1.0 / (cycle * ctx.beat_seconds * ctx.sample_rate);
        lock_to_beat(
            &mut self.phase,
            &mut self.step,
            &mut self.unlocked,
            ctx.beat,
            cycle,
        );
        self.depth_target = p[1];
    }

    #[inline]
    pub(super) fn process(&mut self, x: [f32; 2]) -> [f32; 2] {
        glide(&mut self.depth, self.depth_target);
        // Starting in the middle, swinging right first.
        let pos = self.depth * (TAU * self.phase).sin();
        self.phase += self.step;
        if self.phase >= 1.0 {
            self.phase -= 1.0;
        }
        let angle = (pos + 1.0) * FRAC_PI_4;
        let (l, r) = (angle.cos(), angle.sin());
        // sqrt(2) so the middle is as loud as no pan.
        let s = std::f32::consts::SQRT_2;
        [x[0] * l * s, x[1] * r * s]
    }
}

/// Helix: catches a slice of 1/8 to 1 beat when switched on and loops it,
/// each time round a little higher or lower in pitch (Speed: 0 falls fast,
/// the middle holds, 1 rises fast), up to two octaves away.
pub(super) struct Helix {
    len: usize,
    slice: usize,
    recorded: usize,
    pos: usize,
    shifter: PitchShifter,
    /// Semitones a pass, and how far it has gone.
    per_pass: f32,
    shift: f32,
    fade: f32,
}

impl Helix {
    pub(super) fn new(sample_rate: f32, len: usize) -> Self {
        Self {
            len,
            slice: 1,
            recorded: 0,
            pos: 0,
            shifter: PitchShifter::new(sample_rate),
            per_pass: 0.0,
            shift: 0.0,
            fade: 1.0,
        }
    }

    pub(super) fn reset(&mut self) {
        self.recorded = 0;
        self.pos = 0;
        self.shift = 0.0;
        self.shifter.reset();
    }

    pub(super) fn prepare(&mut self, p: &[f32; MAX_PARAMETERS], ctx: Ctx) {
        // Time: 1/8 to 1 beat; Speed: up to two semitones a pass either way.
        let b = beats(p[0], -3, 0);
        self.slice = ((b * ctx.beat_seconds * ctx.sample_rate) as usize).clamp(64, self.len - 1);
        self.per_pass = (p[1] - 0.5) * 4.0;
        self.fade = 0.003 * ctx.sample_rate;
    }

    #[inline]
    pub(super) fn process(&mut self, mem: &mut [f32], x: [f32; 2]) -> [f32; 2] {
        let (l, r) = mem[..2 * self.len].split_at_mut(self.len);
        // Live while the slice comes in.
        if self.recorded < self.slice {
            l[self.recorded] = x[0];
            r[self.recorded] = x[1];
            self.recorded += 1;
            self.shifter.write(x);
            self.shifter.read();
            return x;
        }
        let slice = self.slice.min(self.recorded);
        if self.pos >= slice {
            self.pos = 0;
            self.shift = (self.shift + self.per_pass).clamp(-24.0, 24.0);
            self.shifter.set_semitones(self.shift);
        }
        let p = self.pos;
        self.pos += 1;
        let env = (p as f32 / self.fade)
            .min((slice - p) as f32 / self.fade)
            .min(1.0);
        self.shifter.write([l[p] * env, r[p] * env]);
        self.shifter.read()
    }
}

/// Slip Roll: a roll whose length follows its knob (1/32 to 1 beat) while
/// it plays. Each time the length changes it catches the track afresh from
/// where it is now, so the roll slips along with the music instead of
/// staying on the moment it was switched on.
pub(super) struct SlipRoll {
    len: usize,
    slice: usize,
    recorded: usize,
    pos: usize,
    fade: f32,
}

impl SlipRoll {
    pub(super) fn new(len: usize) -> Self {
        Self {
            len,
            slice: 1,
            recorded: 0,
            pos: 0,
            fade: 1.0,
        }
    }

    pub(super) fn reset(&mut self) {
        self.recorded = 0;
        self.pos = 0;
    }

    pub(super) fn prepare(&mut self, p: &[f32; MAX_PARAMETERS], ctx: Ctx) {
        // Length: 1 beat at 0 down to 1/32 at full, in powers of two.
        let b = beats(1.0 - p[0], -5, 0);
        let slice = ((b * ctx.beat_seconds * ctx.sample_rate) as usize).clamp(64, self.len - 1);
        if slice != self.slice {
            self.slice = slice;
            // Catch the track afresh.
            self.recorded = 0;
            self.pos = 0;
        }
        self.fade = 0.003 * ctx.sample_rate;
    }

    #[inline]
    pub(super) fn process(&mut self, mem: &mut [f32], x: [f32; 2]) -> [f32; 2] {
        let (l, r) = mem[..2 * self.len].split_at_mut(self.len);
        if self.recorded < self.slice {
            l[self.recorded] = x[0];
            r[self.recorded] = x[1];
            self.recorded += 1;
            return x;
        }
        if self.pos >= self.slice {
            self.pos = 0;
        }
        let p = self.pos;
        self.pos += 1;
        let env = (p as f32 / self.fade)
            .min((self.slice - p) as f32 / self.fade)
            .min(1.0);
        [l[p] * env, r[p] * env]
    }
}

/// Pitch Echo: an echo whose repeats each come back shifted by Pitch, up
/// to an octave up or down.
pub(super) struct PitchEcho {
    pub(super) echo: Echo,
    shifter: PitchShifter,
}

impl PitchEcho {
    pub(super) fn new(sample_rate: f32) -> Self {
        Self {
            echo: Echo::new(sample_rate),
            shifter: PitchShifter::new(sample_rate),
        }
    }

    pub(super) fn reset(&mut self, mem: &mut [f32]) {
        self.echo.reset(mem);
        self.shifter.reset();
    }

    pub(super) fn prepare(&mut self, p: &[f32; MAX_PARAMETERS], ctx: Ctx) {
        // Time: 1/4 to 2 beats; Pitch: -12..+12 semitones a repeat, in
        // whole semitones; Feedback; Send.
        self.echo.set_time(beats(p[0], -2, 1), ctx);
        self.shifter.set_semitones(((p[1] - 0.5) * 24.0).round());
        self.echo.feedback_target = 0.9 * p[2];
        self.echo.send_target = p[3];
        self.echo.settle();
    }

    #[inline]
    pub(super) fn process(&mut self, mem: &mut [f32], x: [f32; 2]) -> [f32; 2] {
        let shifter = &mut self.shifter;
        self.echo.process_with(mem, x, |v| {
            shifter.write(v);
            shifter.read()
        })
    }
}

/// The longest comb delay Robot needs, in frames: a period of its lowest
/// pitch at 96 kHz, with room to spare.
const ROBOT_COMB: usize = 2048;

/// Robot: ring modulation by a sine at Pitch (60 Hz to about 1 kHz), into a
/// comb tuned to the same pitch, for a metallic, talking-machine voice. Mod
/// sets how much of the comb rings.
pub(super) struct Robot {
    phase: f32,
    freq: f32,
    freq_target: f32,
    ring: f32,
    ring_target: f32,
    comb: Box<[[f32; 2]; ROBOT_COMB]>,
    write: usize,
    sample_rate: f32,
}

impl Robot {
    pub(super) fn new(sample_rate: f32) -> Self {
        Self {
            phase: 0.0,
            freq: 120.0,
            freq_target: 120.0,
            ring: 0.0,
            ring_target: 0.0,
            comb: Box::new([[0.0; 2]; ROBOT_COMB]),
            write: 0,
            sample_rate,
        }
    }

    pub(super) fn reset(&mut self) {
        self.comb.fill([0.0; 2]);
        self.phase = 0.0;
        self.freq = self.freq_target;
        self.ring = self.ring_target;
    }

    pub(super) fn prepare(&mut self, p: &[f32; MAX_PARAMETERS]) {
        // Pitch: 60 Hz to 960 Hz, evenly in octaves; Mod: the comb.
        self.freq_target = 60.0 * 16f32.powf(p[0]);
        self.ring_target = 0.85 * p[1];
    }

    #[inline]
    pub(super) fn process(&mut self, x: [f32; 2]) -> [f32; 2] {
        glide(&mut self.freq, self.freq_target);
        glide(&mut self.ring, self.ring_target);
        let carrier = (TAU * self.phase).sin();
        self.phase += self.freq / self.sample_rate;
        if self.phase >= 1.0 {
            self.phase -= 1.0;
        }
        let period = (self.sample_rate / self.freq).clamp(2.0, (ROBOT_COMB - 2) as f32);
        // Read between samples, so a moving pitch slides instead of
        // stepping a whole sample at a time.
        let d = period as usize;
        let frac = period - d as f32;
        let a = self.comb[(self.write + ROBOT_COMB - d) % ROBOT_COMB];
        let b = self.comb[(self.write + ROBOT_COMB - d - 1) % ROBOT_COMB];
        let back = [a[0] + (b[0] - a[0]) * frac, a[1] + (b[1] - a[1]) * frac];
        let mut y = [0.0; 2];
        for c in 0..2 {
            // Ring modulation keeps the level of the voice; the comb adds
            // its pitch on top.
            let m = x[c] * carrier * std::f32::consts::SQRT_2;
            y[c] = m + soft(back[c] * self.ring);
        }
        self.comb[self.write] = y;
        self.write = (self.write + 1) % ROBOT_COMB;
        y
    }
}

/// The five, boxed together in each instance.
pub(super) struct MissingFx {
    pub(super) pan: Pan,
    pub(super) helix: Helix,
    pub(super) slip_roll: SlipRoll,
    pub(super) pitch_echo: PitchEcho,
    pub(super) robot: Robot,
}

impl MissingFx {
    /// `len`: frames of delay memory per channel the instance is lent.
    pub(super) fn new(sample_rate: f32, len: usize) -> Self {
        Self {
            pan: Pan::new(),
            helix: Helix::new(sample_rate, len),
            slip_roll: SlipRoll::new(len),
            pitch_echo: PitchEcho::new(sample_rate),
            robot: Robot::new(sample_rate),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;
    const LEN: usize = 96_004;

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

    fn rms(y: &[f32]) -> f32 {
        (y.iter().map(|v| v * v).sum::<f32>() / y.len() as f32).sqrt()
    }

    #[test]
    fn pan_swings_right_then_left_and_keeps_the_middle() {
        let mut pan = Pan::new();
        pan.reset();
        // One swing a beat (half a second), full depth.
        pan.prepare(&params(&[1.0 / 3.0, 1.0]), ctx());
        pan.reset();
        let y: Vec<[f32; 2]> = (0..24_000).map(|_| pan.process([1.0, 1.0])).collect();
        // A quarter of the way round: all right; three quarters: all left.
        assert!(y[6_000][0] < 0.01 && y[6_000][1] > 1.4);
        assert!(y[18_000][1] < 0.01 && y[18_000][0] > 1.4);
        // No depth: as it was.
        let mut flat = Pan::new();
        flat.prepare(&params(&[1.0 / 3.0, 0.0]), ctx());
        flat.reset();
        let v = flat.process([0.5, 0.5]);
        assert!((v[0] - 0.5).abs() < 1e-4 && (v[1] - 0.5).abs() < 1e-4);
    }

    #[test]
    fn helix_loops_its_slice_rising_each_pass() {
        let mut mem = vec![0.0; 2 * LEN];
        let mut h = Helix::new(SR, LEN);
        h.reset();
        // A 1/2 beat (quarter second) slice, rising fastest.
        h.prepare(&params(&[2.0 / 3.0, 1.0]), ctx());
        let y: Vec<[f32; 2]> = (0..SR as usize * 2)
            .map(|i| h.process(&mut mem, sine(440.0, i)))
            .collect();
        // Passes are 12 000 frames; compare the second with the sixth.
        let pass = |k: usize| pitch(&y[k * 12_000 + 2_000..(k + 1) * 12_000 - 2_000]);
        let (early, late) = (pass(2), pass(6));
        assert!(late > early * 1.3, "{early} {late}");
    }

    #[test]
    fn slip_roll_catches_the_track_afresh_when_its_length_changes() {
        let mut mem = vec![0.0; 2 * LEN];
        let mut r = SlipRoll::new(LEN);
        r.reset();
        // A ramp makes where it plays from visible.
        let ramp = |i: usize| [i as f32, i as f32];
        r.prepare(&params(&[0.4]), ctx());
        let slice = r.slice;
        let mut i = 0;
        for _ in 0..slice * 3 {
            r.process(&mut mem, ramp(i));
            i += 1;
        }
        // Still rolling the first slice.
        let y = r.process(&mut mem, ramp(i));
        assert!(y[0] < slice as f32);
        i += 1;
        // Shorter: it plays the track live again from here, then rolls that.
        r.prepare(&params(&[0.8]), ctx());
        let y = r.process(&mut mem, ramp(i));
        assert_eq!(y[0], i as f32);
    }

    #[test]
    fn pitch_echo_shifts_each_repeat() {
        let mut mem = vec![0.0; 2 * LEN];
        let mut e = PitchEcho::new(SR);
        e.reset(&mut mem);
        // 1/2 beat, an octave up, some feedback, full send.
        e.prepare(&params(&[1.0 / 3.0, 1.0, 0.6, 1.0]), ctx());
        let y: Vec<[f32; 2]> = (0..SR as usize)
            .map(|i| {
                let x = if i < 4_800 { sine(220.0, i) } else { [0.0; 2] };
                e.process(&mut mem, x)
            })
            .collect();
        let part = |k: usize| {
            let p = &y[k * 12_000..(k + 1) * 12_000];
            let loud: Vec<usize> = (0..p.len()).filter(|&i| p[i][0].abs() > 0.02).collect();
            pitch(&p[loud[0]..*loud.last().unwrap()])
        };
        // The first repeat as played; the second an octave up.
        let (first, second) = (part(1), part(2));
        assert!((second / first - 2.0).abs() < 0.2, "{first} {second}");
    }

    #[test]
    fn robot_moves_a_tone_to_its_sidebands() {
        let mut r = Robot::new(SR);
        // 120 Hz, no comb.
        r.prepare(&params(&[0.25, 0.0]));
        r.reset();
        let y: Vec<f32> = (0..48_000)
            .map(|i| r.process(sine(1_000.0, i))[0])
            .collect();
        // Energy at 1000 +- 120 Hz, none left at 1000.
        let at = |hz: f32| {
            let (mut re, mut im) = (0.0f32, 0.0f32);
            for (i, v) in y.iter().enumerate() {
                let a = TAU * hz * i as f32 / SR;
                re += v * a.cos();
                im += v * a.sin();
            }
            (re * re + im * im).sqrt() / y.len() as f32
        };
        assert!(at(1_000.0) < 0.01 * at(880.0));
        assert!(at(1_120.0) > 0.1);
        assert!(rms(&y) > 0.2);
    }

    /// Renders each effect on a piece of music for listening: 4 s dry, then
    /// 10 s through the effect, then dry. Slip Roll's knob steps up every
    /// two beats; Jet's knob sweeps right, then left. `OPENDJ_FX_IN` is raw
    /// stereo 32-bit float at 48 kHz, `OPENDJ_FX_BPM` its tempo; the renders
    /// go to `OPENDJ_FX_OUT` as `<name>.f32` in the same raw format.
    #[test]
    #[ignore]
    fn render_missing_for_listening() {
        let (Ok(input), Ok(out)) = (
            std::env::var("OPENDJ_FX_IN"),
            std::env::var("OPENDJ_FX_OUT"),
        ) else {
            return;
        };
        let bpm: f32 = std::env::var("OPENDJ_FX_BPM").map_or(120.0, |b| b.parse().unwrap());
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
        let beat = 60.0 / bpm;
        let c = Ctx {
            beat_seconds: beat,
            ..ctx()
        };
        let (on, off) = ((4.0 * SR) as usize, (14.0 * SR) as usize);
        let total = x.len().min((18.0 * SR) as usize);
        for name in ["pan", "helix", "slip-roll", "pitch-echo", "robot", "jet"] {
            let mut fx = MissingFx::new(SR, LEN);
            let mut jet = super::super::ColorFx::new(SR as f64);
            let mut mem = vec![0.0; 2 * LEN];
            let mut y = Vec::with_capacity(total);
            for (i, &v) in x[..total].iter().enumerate() {
                if i < on || i >= off {
                    y.push(v);
                    continue;
                }
                let t = (i - on) as f32 / SR;
                if i % 256 == 0 {
                    if i == on {
                        fx.pan.reset();
                        fx.helix.reset();
                        fx.slip_roll.reset();
                        fx.pitch_echo.reset(&mut mem);
                        fx.robot.reset();
                    }
                    match name {
                        "pan" => fx.pan.prepare(&params(&[1.0 / 3.0, 1.0]), c),
                        "helix" => fx.helix.prepare(&params(&[2.0 / 3.0, 0.75]), c),
                        "slip-roll" => {
                            let step = ((t / (2.0 * beat)) as usize).min(4);
                            fx.slip_roll.prepare(&params(&[0.2 * step as f32]), c)
                        }
                        "pitch-echo" => fx
                            .pitch_echo
                            .prepare(&params(&[1.0 / 3.0, 0.5 + 7.0 / 24.0, 0.5, 1.0]), c),
                        "robot" => fx.robot.prepare(&params(&[0.25, 0.5])),
                        _ => {
                            // Right over 5 s, then left.
                            let knob = if t < 5.0 {
                                0.5 + 0.5 * t / 5.0
                            } else {
                                0.5 - 0.5 * (t - 5.0) / 5.0
                            };
                            jet.prepare(7.0, knob as f64, beat as f64);
                        }
                    }
                }
                y.push(match name {
                    "pan" => fx.pan.process(v),
                    "helix" => fx.helix.process(&mut mem, v),
                    "slip-roll" => fx.slip_roll.process(&mut mem, v),
                    "pitch-echo" => fx.pitch_echo.process(&mut mem, v),
                    "robot" => fx.robot.process(v),
                    _ => jet.process(v),
                });
            }
            let raw: Vec<u8> = y.iter().flatten().flat_map(|f| f.to_le_bytes()).collect();
            std::fs::write(format!("{out}/{name}.f32"), raw).unwrap();
        }
    }
}
