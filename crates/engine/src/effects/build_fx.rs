//! The Build family: one-knob risers and fallers for build-ups, Reverb Up and
//! Down, Spiral Up and Down, Echo Up and Down. Turning the knob up (the Beat
//! FX's LEVEL/DEPTH, or a deck slot's meta knob) thins the track out with a
//! high-pass (Up) or darkens it with a low-pass (Down) while the reverb or the
//! echoes swell over it, so one knob carries the whole build. Written for
//! openDJ; no code is taken from other DJ software.

use std::f32::consts::TAU;

use super::{beats, glide, Ctx, Echo, PitchShifter, Reverb, MAX_PARAMETERS};
use crate::dsp::Svf;

/// An echo whose repeats darken only slightly (about 16 kHz), so a build
/// keeps its air.
fn bright_echo(sample_rate: f32) -> Echo {
    let mut echo = Echo::new(sample_rate);
    echo.tone_coef = 1.0 - (-TAU * 16_000.0 / sample_rate).exp();
    echo
}

/// The track under the effect: filtered towards the sky (Up) or the floor
/// (Down) and turned down as the build grows, so the effect takes over.
struct Track {
    /// The filter glides to its cutoff by itself.
    svf: Svf,
    /// What the effect is fed: never the sub-bass (which would boom in a
    /// reverb or a long echo), and thinner (Up) or darker (Down) still.
    feed_hp: Svf,
    feed_lp: Svf,
    up: bool,
    /// How loud the track stays, gliding to `target`.
    level: f32,
    target: f32,
    sample_rate: f32,
}

impl Track {
    fn new(sample_rate: f32) -> Self {
        Self {
            svf: Svf::default(),
            feed_hp: Svf::default(),
            feed_lp: Svf::default(),
            up: true,
            level: 1.0,
            target: 1.0,
            sample_rate,
        }
    }

    fn reset(&mut self) {
        self.svf = Svf::default();
        self.feed_hp = Svf::default();
        self.feed_lp = Svf::default();
        self.level = self.target;
    }

    fn set(&mut self, up: bool, build: f32) {
        let b = build.clamp(0.0, 1.0);
        self.up = up;
        // Up rises from 20 Hz to 2 kHz, Down falls from 20 kHz to 300 Hz,
        // both evenly in octaves.
        let cutoff = if up {
            20.0 * 100f32.powf(b)
        } else {
            20_000.0 * (300.0f32 / 20_000.0).powf(b)
        };
        self.svf.set(self.sample_rate, cutoff, 0.8);
        let (hp, lp) = if up {
            (cutoff.max(250.0), 20_000.0)
        } else {
            (120.0, cutoff.min(3_000.0))
        };
        self.feed_hp.set(self.sample_rate, hp, 0.7);
        self.feed_lp.set(self.sample_rate, lp, 0.7);
        // Full at no build, half at full build.
        self.target = 1.0 - 0.5 * b * b;
    }

    #[inline]
    fn process(&mut self, x: [f32; 2]) -> [f32; 2] {
        glide(&mut self.level, self.target);
        let bands = self.svf.process(x);
        let y = if self.up { bands[2] } else { bands[0] };
        [y[0] * self.level, y[1] * self.level]
    }

    /// What the effect is fed for the track `x`.
    #[inline]
    fn feed(&mut self, x: [f32; 2]) -> [f32; 2] {
        let thin = self.feed_hp.process(x)[2];
        self.feed_lp.process(thin)[0]
    }

    /// How much of the effect is heard for this build: in by a third of the
    /// knob, then full.
    fn send(build: f32) -> f32 {
        (3.0 * build).clamp(0.0, 1.0)
    }
}

/// Reverb Up and Down: the track thins (or darkens) while a reverb grows
/// from a room to a long hall over it, brighter going up, darker going down.
pub(super) struct BuildReverb {
    pub(super) reverb: Reverb,
    track: Track,
}

impl BuildReverb {
    pub(super) fn new(sample_rate: f32) -> Self {
        Self {
            reverb: Reverb::new(sample_rate),
            track: Track::new(sample_rate),
        }
    }

    pub(super) fn reset(&mut self, mem: &mut [f32]) {
        self.reverb.reset(mem);
        self.track.reset();
    }

    pub(super) fn prepare(&mut self, up: bool, p: &[f32; MAX_PARAMETERS]) {
        // Build.
        let b = p[0];
        self.track.set(up, b);
        let (bandwidth, damping) = if up { (0.9, 0.15) } else { (0.35, 0.8) };
        self.reverb
            .prepare(&[0.35 + 0.5 * b, bandwidth, damping, Track::send(b)]);
    }

    #[inline]
    pub(super) fn process(&mut self, mem: &mut [f32], x: [f32; 2]) -> [f32; 2] {
        let f = self.track.feed(x);
        let wet = self.reverb.process(mem, f);
        let dry = self.track.process(x);
        [dry[0] + wet[0] - f[0], dry[1] + wet[1] - f[1]]
    }
}

/// Echo Up and Down: each repeat comes back a little higher (or lower) in
/// pitch, so the echoes climb (or sink) over a thinning (or darkening)
/// track. The step and the feedback grow with the build.
pub(super) struct BuildEcho {
    pub(super) echo: Echo,
    shifter: PitchShifter,
    track: Track,
}

impl BuildEcho {
    pub(super) fn new(sample_rate: f32) -> Self {
        Self {
            echo: bright_echo(sample_rate),
            shifter: PitchShifter::new(sample_rate),
            track: Track::new(sample_rate),
        }
    }

    pub(super) fn reset(&mut self, mem: &mut [f32]) {
        self.echo.reset(mem);
        self.shifter.reset();
        self.track.reset();
    }

    pub(super) fn prepare(&mut self, up: bool, p: &[f32; MAX_PARAMETERS], ctx: Ctx) {
        // Time: 1/4 to 2 beats; Build.
        let b = p[1];
        self.track.set(up, b);
        self.echo.set_time(beats(p[0], -2, 1), ctx);
        self.echo.feedback_target = 0.55 + 0.35 * b;
        self.echo.send_target = Track::send(b);
        self.echo.settle();
        // One to three semitones a repeat.
        let step = 1.0 + 2.0 * b;
        self.shifter.set_semitones(if up { step } else { -step });
    }

    #[inline]
    pub(super) fn process(&mut self, mem: &mut [f32], x: [f32; 2]) -> [f32; 2] {
        let f = self.track.feed(x);
        let shifter = &mut self.shifter;
        let y = self.echo.process_with(mem, f, |v| {
            shifter.write(v);
            shifter.read()
        });
        let dry = self.track.process(x);
        [dry[0] + y[0] - f[0], dry[1] + y[1] - f[1]]
    }
}

/// Spiral Up and Down: an echo whose time keeps shrinking (Up), so the
/// repeats speed up and rise, or keeps growing (Down), so they slow down and
/// fall, over a thinning (or darkening) track.
pub(super) struct BuildSpiral {
    pub(super) echo: Echo,
    track: Track,
    up: bool,
    /// The time it starts from, in samples; samples since it was turned on;
    /// samples for the time to halve (or double).
    base: f32,
    t: f32,
    halving: f32,
}

impl BuildSpiral {
    pub(super) fn new(sample_rate: f32) -> Self {
        Self {
            echo: bright_echo(sample_rate),
            track: Track::new(sample_rate),
            up: true,
            base: 1.0,
            t: 0.0,
            halving: 1.0,
        }
    }

    pub(super) fn reset(&mut self, mem: &mut [f32]) {
        self.echo.reset(mem);
        self.track.reset();
        self.t = 0.0;
    }

    pub(super) fn prepare(&mut self, up: bool, p: &[f32; MAX_PARAMETERS], ctx: Ctx) {
        // Time: 1/4 to 1 beat to start from; Build. It halves (or doubles)
        // every 4 beats.
        let b = p[1];
        self.up = up;
        self.track.set(up, b);
        self.echo.set_time(beats(p[0], -2, 0), ctx);
        self.base = self.echo.target;
        self.echo.feedback_target = 0.5 + 0.4 * b;
        self.echo.pingpong_target = 0.5;
        self.echo.send_target = Track::send(b);
        self.echo.settle();
        self.halving = 4.0 * ctx.beat_seconds * ctx.sample_rate;
    }

    #[inline]
    pub(super) fn process(&mut self, mem: &mut [f32], x: [f32; 2]) -> [f32; 2] {
        // Up: down to an eighth of the starting time; Down: up to four times
        // it, as far as the buffer goes. Then it holds there.
        let turns = self.t / self.halving;
        self.echo.target = if self.up {
            (self.base * (-turns).exp2()).max(self.base / 8.0)
        } else {
            (self.base * turns.exp2())
                .min(self.base * 4.0)
                .min((self.echo.len - 2) as f32)
        };
        self.t += 1.0;
        let f = self.track.feed(x);
        let y = self.echo.process(mem, f);
        let dry = self.track.process(x);
        [dry[0] + y[0] - f[0], dry[1] + y[1] - f[1]]
    }
}

/// The three, boxed together in each instance.
pub(super) struct BuildFx {
    pub(super) reverb: BuildReverb,
    pub(super) echo: BuildEcho,
    pub(super) spiral: BuildSpiral,
}

impl BuildFx {
    pub(super) fn new(sample_rate: f32) -> Self {
        Self {
            reverb: BuildReverb::new(sample_rate),
            echo: BuildEcho::new(sample_rate),
            spiral: BuildSpiral::new(sample_rate),
        }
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

    fn rms(y: &[[f32; 2]]) -> f32 {
        (y.iter().map(|v| v[0] * v[0] + v[1] * v[1]).sum::<f32>() / (2 * y.len()) as f32).sqrt()
    }

    /// Upward zero crossings per second of the left channel.
    fn pitch(y: &[[f32; 2]]) -> f32 {
        let ups = y
            .windows(2)
            .filter(|w| w[0][0] < 0.0 && w[1][0] >= 0.0)
            .count();
        ups as f32 * SR / y.len() as f32
    }

    #[test]
    fn the_track_thins_going_up_and_darkens_going_down() {
        let level = |up: bool, build: f32, hz: f32| {
            let mut t = Track::new(SR);
            t.set(up, build);
            let y: Vec<[f32; 2]> = (0..SR as usize).map(|i| t.process(sine(hz, i))).collect();
            rms(&y[SR as usize / 2..])
        };
        // No build: the track as it is.
        assert!((level(true, 0.0, 200.0) / 0.354 - 1.0).abs() < 0.1);
        assert!((level(false, 0.0, 2_000.0) / 0.354 - 1.0).abs() < 0.1);
        // Full build: Up loses the bass, Down the top.
        assert!(level(true, 1.0, 100.0) < 0.01 * level(true, 0.0, 100.0));
        assert!(level(false, 1.0, 5_000.0) < 0.01 * level(false, 0.0, 5_000.0));
    }

    #[test]
    fn no_build_leaves_the_track_alone() {
        // Reverb Up at 0 adds nothing; the track comes through.
        let mut mem = vec![0.0; 2 * 96_004];
        let mut r = BuildReverb::new(SR);
        r.reset(&mut mem);
        r.prepare(true, &params(&[0.0]));
        let y: Vec<[f32; 2]> = (0..SR as usize)
            .map(|i| r.process(&mut mem, sine(500.0, i)))
            .collect();
        assert!((rms(&y[24_000..]) / 0.354 - 1.0).abs() < 0.05);
    }

    #[test]
    fn echo_up_repeats_climb_and_echo_down_repeats_sink() {
        for up in [true, false] {
            let mut mem = vec![0.0; 2 * 96_004];
            let mut e = BuildEcho::new(SR);
            // 1/2 beat (a quarter of a second), full build.
            e.reset(&mut mem);
            e.prepare(up, &params(&[1.0 / 3.0, 1.0]), ctx());
            // A tenth of a second of 440 Hz, then silence.
            let y: Vec<[f32; 2]> = (0..SR as usize * 2)
                .map(|i| {
                    let x = if i < 4_800 { sine(440.0, i) } else { [0.0; 2] };
                    e.process(&mut mem, x)
                })
                .collect();
            // The repeats a quarter of a second apart (later by the
            // shifter's lag): the pitch over the part that sounds.
            let repeat = |k: usize| {
                let part = &y[k * 12_000..(k + 1) * 12_000];
                let loud: Vec<usize> = (0..part.len())
                    .filter(|&i| part[i][0].abs() > 0.02)
                    .collect();
                let (a, b) = (loud[0], *loud.last().unwrap());
                pitch(&part[a..b])
            };
            // The first repeat is the input itself; each after is shifted.
            let (first, third) = (repeat(1), repeat(3));
            if up {
                assert!(third > first * 1.1, "{first} {third}");
            } else {
                assert!(third < first / 1.1, "{first} {third}");
            }
        }
    }

    #[test]
    fn spiral_up_speeds_up_and_spiral_down_slows_down() {
        for up in [true, false] {
            let mut mem = vec![0.0; 2 * 96_004];
            let mut s = BuildSpiral::new(SR);
            s.reset(&mut mem);
            s.prepare(up, &params(&[0.5, 1.0]), ctx());
            let base = s.base;
            for _ in 0..(SR as usize * 2) {
                s.process(&mut mem, [0.0; 2]);
            }
            // After two seconds (four beats), the time has halved or doubled.
            let ratio = s.echo.target / base;
            if up {
                assert!((ratio - 0.5).abs() < 0.02, "{ratio}");
            } else {
                assert!((ratio - 2.0).abs() < 0.05, "{ratio}");
            }
        }
    }

    /// Renders each Build effect on a piece of music for listening: 4 s dry,
    /// the knob turned from 0 to full over 16 beats, held for 4 beats, then
    /// off. `OPENDJ_FX_IN` is raw stereo 32-bit float at 48 kHz,
    /// `OPENDJ_FX_BPM` its tempo; the renders go to `OPENDJ_FX_OUT` as
    /// `build-<name>.f32` in the same raw format.
    #[test]
    #[ignore]
    fn render_build_for_listening() {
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
        let on = (4.0 * SR) as usize;
        let ramp = (16.0 * beat * SR) as usize;
        let off = on + ramp + (4.0 * beat * SR) as usize;
        let total = x.len().min(off + (4.0 * SR) as usize);
        for (name, family, up) in [
            ("reverb-up", 0, true),
            ("reverb-down", 0, false),
            ("spiral-up", 1, true),
            ("spiral-down", 1, false),
            ("echo-up", 2, true),
            ("echo-down", 2, false),
        ] {
            let mut fx = BuildFx::new(SR);
            let mut mem = vec![0.0; 2 * 96_004];
            let mut y = Vec::with_capacity(total);
            for (i, &v) in x[..total].iter().enumerate() {
                if i < on || i >= off {
                    y.push(v);
                    continue;
                }
                if i % 256 == 0 {
                    let b = ((i - on) as f32 / ramp as f32).min(1.0);
                    if i == on {
                        match family {
                            0 => fx.reverb.reset(&mut mem),
                            1 => fx.spiral.reset(&mut mem),
                            _ => fx.echo.reset(&mut mem),
                        }
                    }
                    match family {
                        0 => fx.reverb.prepare(up, &params(&[b])),
                        1 => fx.spiral.prepare(up, &params(&[0.5, b]), c),
                        _ => fx.echo.prepare(up, &params(&[1.0 / 3.0, b]), c),
                    }
                }
                y.push(match family {
                    0 => fx.reverb.process(&mut mem, v),
                    1 => fx.spiral.process(&mut mem, v),
                    _ => fx.echo.process(&mut mem, v),
                });
            }
            let raw: Vec<u8> = y.iter().flatten().flat_map(|f| f.to_le_bytes()).collect();
            std::fs::write(format!("{out}/build-{name}.f32"), raw).unwrap();
        }
    }
}
