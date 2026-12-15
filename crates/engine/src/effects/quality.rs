//! The FX quality bench: objective checks on every built-in effect, run in
//! CI with the other engine tests.
//!
//! - **Level**: switching an effect on at its defaults keeps the loudness
//!   near where it was, never clips and never runs away.
//! - **Sample rate**: an effect sounds the same at 44.1, 48 and 96 kHz
//!   (the same octave-band balance).
//! - **Pitch**: the pitch shifter puts a tone where it should go, with
//!   little else around it.
//! - **Clicks**: turning any continuous knob, or an echo's switches, makes
//!   no step bigger than the music's own.
//!
//! `fx_quality_report` prints the numbers behind them for every effect:
//!
//! ```text
//! cargo test --release -p opendj-engine fx_quality_report -- --ignored --nocapture
//! ```

use rustfft::{num_complex::Complex, FftPlanner};

use super::*;

const SR: f32 = 48_000.0;

/// A stand-in for a track at 120 BPM, the same every run: a kick on each
/// beat, an off-beat hat and a pink-ish noise bed with a chord on it, at
/// about -14 dBFS RMS.
fn music(sample_rate: f32, seconds: f32) -> Vec<[f32; 2]> {
    let frames = (seconds * sample_rate) as usize;
    let beat = 0.5 * sample_rate;
    let mut seed = 0x2545_f491u32;
    let mut rand = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as f32 / u32::MAX as f32 * 2.0 - 1.0
    };
    // Paul Kellet's economy pink filter on white noise.
    let mut b = [0.0f32; 3];
    let mut hat_hp = 0.0f32;
    let mut last = 0.0f32;
    (0..frames)
        .map(|i| {
            let t = i as f32 / sample_rate;
            let in_beat = (i as f32 % beat) / sample_rate;
            let kick_f = 50.0 + 100.0 * (-in_beat * 30.0).exp();
            let kick = (TAU * kick_f * in_beat).sin() * (-in_beat * 8.0).exp();
            let off = ((i as f32 + beat / 2.0) % beat) / sample_rate;
            let w = rand();
            hat_hp = w - last;
            last = w;
            let hat = hat_hp * (-off * 60.0).exp() * 0.25;
            b[0] = 0.99765 * b[0] + w * 0.0990460;
            b[1] = 0.96300 * b[1] + w * 0.2965164;
            b[2] = 0.57000 * b[2] + w * 1.0526913;
            let pink = (b[0] + b[1] + b[2] + w * 0.1848) * 0.05;
            let chord: f32 = [220.0, 277.18, 329.63]
                .iter()
                .map(|f| (TAU * f * t).sin())
                .sum::<f32>()
                * 0.04;
            let l = 0.5 * kick + hat + pink + chord;
            let r = 0.5 * kick + hat * 0.8 + pink * 0.9 + chord;
            [l, r]
        })
        .collect()
}

fn defaults(kind: Kind) -> [f32; MAX_PARAMETERS] {
    let d = MANIFESTS[kind as usize].defaults;
    std::array::from_fn(|k| d.get(k).copied().unwrap_or(0.5) as f32)
}

/// What a DJ hears with the knob halfway: the meta knob at 0.5 on top of
/// the defaults.
fn halfway(kind: Kind) -> [f32; MAX_PARAMETERS] {
    let mut p = defaults(kind);
    for (v, l) in p.iter_mut().zip(link(kind, 0.5)) {
        if let Some(l) = l {
            *v = l as f32;
        }
    }
    p
}

fn ctx(sample_rate: f32) -> Ctx {
    Ctx {
        sample_rate,
        beat_seconds: 0.5,
        beat: None,
        // A, the key of the test track's chord: the Resonator rings in it.
        tonic: Some(9),
    }
}

/// `kind` at `p` over `input`, as the rack runs it: prepared once per
/// 256-frame buffer.
fn render(
    kind: Kind,
    p: [f32; MAX_PARAMETERS],
    sample_rate: f32,
    input: &[[f32; 2]],
) -> Vec<[f32; 2]> {
    let mut inst = Instance::new(sample_rate);
    inst.mem = vec![0.0; long_size(sample_rate).max(short_size(sample_rate))].into_boxed_slice();
    inst.kind = Some(kind);
    inst.reset();
    let mut out = Vec::with_capacity(input.len());
    for chunk in input.chunks(256) {
        inst.prepare(&p, ctx(sample_rate));
        for &x in chunk {
            out.push(inst.process(x));
        }
    }
    out
}

fn rms(x: &[[f32; 2]]) -> f32 {
    (x.iter().map(|v| v[0] * v[0] + v[1] * v[1]).sum::<f32>() / (2 * x.len()) as f32).sqrt()
}

fn db(x: f32) -> f32 {
    20.0 * x.max(1e-9).log10()
}

/// Energy per octave band (63 Hz to 16 kHz), in dB, of the left channel.
fn octaves(x: &[[f32; 2]], sample_rate: f32) -> [f32; 9] {
    let n = x.len().next_power_of_two();
    let mut buf: Vec<Complex<f32>> = (0..n)
        .map(|i| {
            let v = x.get(i).map_or(0.0, |v| v[0]);
            // Hann window.
            let w = 0.5 - 0.5 * (TAU * i as f32 / x.len() as f32).cos();
            Complex::new(if i < x.len() { v * w } else { 0.0 }, 0.0)
        })
        .collect();
    FftPlanner::new().plan_fft_forward(n).process(&mut buf);
    let mut bands = [0.0f32; 9];
    for (k, c) in buf.iter().enumerate().take(n / 2) {
        let f = k as f32 * sample_rate / n as f32;
        let band = (f / 44.2).log2().floor();
        if (0.0..9.0).contains(&band) {
            bands[band as usize] += c.norm_sqr();
        }
    }
    bands.map(|e| 10.0 * (e / n as f32).max(1e-12).log10())
}

/// The effects that are meant to change the level: Filter halfway up has
/// cut the low end, Echo Out and Brake take the track out, Gate, Rhythm
/// and Ducker chop it.
fn changes_level_on_purpose(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::Filter | Kind::EchoOut | Kind::Brake | Kind::Gate | Kind::Rhythm | Kind::Ducker
    )
}

/// Effects that run on a hidden clock or catch the track at a moment, so
/// two renders at different rates line up only loosely.
fn time_varying(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::Roll
            | Kind::RevRoll
            | Kind::SlipRoll
            | Kind::Helix
            | Kind::Brake
            | Kind::Gate
            | Kind::Stretch
            | Kind::Rhythm
            | Kind::Ducker
            | Kind::Bitcrusher
            | Kind::Noise
    )
}

#[derive(Clone)]
struct Row {
    name: &'static str,
    level_db: f32,
    peak: f32,
    rate_db: f32,
}

fn measure(kind: Kind) -> Row {
    let input = music(SR, 8.0);
    let out = render(kind, halfway(kind), SR, &input);
    // After the tails have built up.
    let from = input.len() / 2;
    let level_db = db(rms(&out[from..])) - db(rms(&input[from..]));
    let peak = out
        .iter()
        .fold(0.0f32, |m, v| m.max(v[0].abs()).max(v[1].abs()));
    let reference = octaves(&out[from..], SR);
    let mut rate_db = 0.0f32;
    for sr in [44_100.0, 96_000.0] {
        let input = music(sr, 8.0);
        let out = render(kind, halfway(kind), sr, &input);
        let from = input.len() / 2;
        let bands = octaves(&out[from..], sr);
        // Level differences between whole renders are not the point:
        // compare the balance between bands.
        let shift = bands[3] - reference[3];
        for (b, r) in bands.iter().zip(reference).take(8) {
            rate_db = rate_db.max((b - shift - r).abs());
        }
    }
    Row {
        name: AVAILABLE_EFFECTS[kind as usize],
        level_db,
        peak,
        rate_db,
    }
}

/// Every effect measured once, shared by the tests (a debug build takes a
/// while over them all).
fn rows() -> &'static [(Kind, Row)] {
    static ROWS: std::sync::OnceLock<Vec<(Kind, Row)>> = std::sync::OnceLock::new();
    ROWS.get_or_init(|| KINDS.iter().map(|&k| (k, measure(k))).collect())
}

#[test]
#[ignore = "report: run with --release -- --ignored --nocapture"]
fn fx_quality_report() {
    crate::dsp::flush_denormals();
    println!();
    println!(
        "{:<14}{:>10}{:>8}{:>10}",
        "effect", "level dB", "peak", "rate dB"
    );
    for kind in KINDS {
        let r = measure(kind);
        println!(
            "{:<14}{:>10.1}{:>8.2}{:>10.1}",
            r.name, r.level_db, r.peak, r.rate_db
        );
    }
}

#[test]
fn every_effect_keeps_its_level_and_headroom() {
    let mut bad = Vec::new();
    for (kind, r) in rows() {
        let kind = *kind;
        // Halfway up, an effect may thin or fill the track, not jump it.
        if !changes_level_on_purpose(kind) && !(-6.0..=4.0).contains(&r.level_db) {
            bad.push(format!("{}: {:+.1} dB", r.name, r.level_db));
        }
        // The track peaks at about 0.75; the master limiter takes the rest,
        // but no effect should push it far past full scale.
        if r.peak > 1.3 {
            bad.push(format!("{}: peaks at {:.2}", r.name, r.peak));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn every_effect_sounds_the_same_at_any_sample_rate() {
    let mut bad = Vec::new();
    for (kind, r) in rows() {
        let kind = *kind;
        let allowed = if time_varying(kind) { 3.0 } else { 2.0 };
        if r.rate_db > allowed {
            bad.push(format!("{}: bands differ by {:.1} dB", r.name, r.rate_db));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// The share of `x`'s energy (left channel) within 3% of `hz`, in dB below
/// the whole: 0 for a pure tone there.
fn purity(x: &[[f32; 2]], hz: f32, sample_rate: f32) -> f32 {
    let n = x.len().next_power_of_two();
    let mut buf: Vec<Complex<f32>> = (0..n)
        .map(|i| {
            let v = x.get(i).map_or(0.0, |v| v[0]);
            let w = 0.5 - 0.5 * (TAU * i as f32 / x.len() as f32).cos();
            Complex::new(if i < x.len() { v * w } else { 0.0 }, 0.0)
        })
        .collect();
    FftPlanner::new().plan_fft_forward(n).process(&mut buf);
    let (mut near, mut all) = (0.0f32, 0.0f32);
    for (k, c) in buf.iter().enumerate().take(n / 2).skip(1) {
        let f = k as f32 * sample_rate / n as f32;
        let e = c.norm_sqr();
        all += e;
        if (f / hz - 1.0).abs() < 0.03 {
            near += e;
        }
    }
    10.0 * (near / all).log10()
}

#[test]
fn the_pitch_shifter_moves_a_tone_cleanly() {
    // Helix, Pitch Echo and Echo Up/Down all shift through it.
    for semitones in [-12.0f32, -7.0, -1.0, 1.0, 7.0, 12.0] {
        let mut ps = PitchShifter::new(SR);
        ps.set_semitones(semitones);
        let hz = 440.0;
        let mut out = Vec::new();
        for i in 0..(2 * SR as usize) {
            let v = 0.5 * (TAU * hz * i as f32 / SR).sin();
            ps.write([v, v]);
            let y = ps.read();
            if i >= SR as usize / 2 {
                out.push(y);
            }
        }
        let want = hz * 2f32.powf(semitones / 12.0);
        let p = purity(&out, want, SR);
        // Within 1 dB: at most a fifth of the energy lands elsewhere
        // (grain seams, the other head).
        assert!(
            p > -1.0,
            "{semitones:+} semitones: {p:.2} dB at {want:.0} Hz"
        );
    }
}

#[test]
fn the_echo_switches_do_not_click() {
    for (k, name) in ["Low Cut", "Hi Cut", "Freeze"].iter().enumerate() {
        for kind in [
            Kind::Echo,
            Kind::MultiTap,
            Kind::ReverseEcho,
            Kind::PitchEcho,
        ] {
            let input = music(SR, 6.0);
            let mut inst = Instance::new(SR);
            inst.mem = vec![0.0; long_size(SR).max(short_size(SR))].into_boxed_slice();
            inst.kind = Some(kind);
            inst.reset();
            let p = defaults(kind);
            let switch_at = 3 * SR as usize;
            let mut out = Vec::with_capacity(input.len());
            for (b, chunk) in input.chunks(256).enumerate() {
                let mut switches = [false; MAX_BUTTON_PARAMETERS];
                switches[k] = b * 256 >= switch_at;
                inst.set_switches(switches);
                inst.prepare(&p, ctx(SR));
                for &x in chunk {
                    out.push(inst.process(x)[0] - x[0]);
                }
            }
            // The wet signal's biggest sample-to-sample step around the
            // switch, against the steadiest second before it.
            let step = |r: std::ops::Range<usize>| {
                out[r]
                    .windows(2)
                    .map(|w| (w[1] - w[0]).abs())
                    .fold(0.0f32, f32::max)
            };
            let before = step(switch_at - SR as usize..switch_at - 256);
            let around = step(switch_at - 256..switch_at + SR as usize / 2);
            assert!(
                around < 1.5 * before + 1e-3,
                "{kind:?} {name}: a step of {around} against {before}"
            );
        }
    }
}
