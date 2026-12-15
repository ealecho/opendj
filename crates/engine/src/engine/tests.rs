use super::*;
use crate::beats::BeatGrid;
use crate::inputs::AUXILIARY;
use crate::loader::prepare;
use crate::synth;
use crate::track::Hotcue;
use crate::AVAILABLE_EFFECTS;
use crate::KEYBOARD_SEMITONES;

const SR: f64 = 48_000.0;

fn short_track(bpm: f64, seconds: f64) -> Arc<Track> {
    let mut t = (*synth::sample_library()[0]).clone();
    t.bpm = bpm;
    t.first_beat = 0.1;
    t.duration = seconds;
    Arc::new(prepare(&t).unwrap())
}

/// Runs the engine for `seconds`, returning the peak output level.
fn run(engine: &mut Engine, seconds: f64) -> f32 {
    let mut buf = vec![0.0f32; 512 * 2];
    let mut peak = 0.0f32;
    for _ in 0..(seconds * SR / 512.0).ceil() as usize {
        engine.process(&mut buf, 2);
        peak = buf.iter().fold(peak, |p, v| p.max(v.abs()));
    }
    peak
}

/// Runs the engine for `seconds`, returning the output.
fn record(engine: &mut Engine, seconds: f64) -> Vec<f32> {
    let mut out = Vec::new();
    let mut buf = vec![0.0f32; 512 * 2];
    for _ in 0..(seconds * SR / 512.0).ceil() as usize {
        engine.process(&mut buf, 2);
        out.extend_from_slice(&buf);
    }
    out
}

fn setup() -> (Arc<ControlRegistry>, Engine, EngineInput) {
    let reg = ControlRegistry::new();
    let (engine, input) = Engine::new(&reg, SR);
    // The tests measure levels at unity, not at the DJ's starting levels.
    for (key, value) in [("gain", 1.0), ("headGain", 1.0), ("headMix", 0.0)] {
        reg.get("[Master]", key).unwrap().set(value);
    }
    (reg, engine, input)
}

fn load(input: &mut EngineInput, deck: usize, track: Arc<Track>) {
    input.send(Command::Load { deck, track }).ok().unwrap();
}

/// A track of a steady sine tone in `key`.
fn tone_track(hz: f64, key: &str) -> Arc<Track> {
    long_tone_track(hz, key, 4.0)
}

fn long_tone_track(hz: f64, key: &str, seconds: f64) -> Arc<Track> {
    let mut t = (*short_track(120.0, seconds)).clone();
    let frames = (0..(SR * seconds) as usize)
        .map(|i| {
            let v = (2.0 * std::f64::consts::PI * hz * i as f64 / SR).sin() as f32 * 0.5;
            [v, v]
        })
        .collect();
    t.audio = Some(Arc::new(Audio::from_frames(SR as u32, frames)));
    t.key = key.into();
    Arc::new(t)
}

/// Runs the engine in real time, as Link's clock does.
#[cfg_attr(any(feature = "no-link", not(feature = "link")), allow(dead_code))]
fn run_live(engine: &mut Engine, seconds: f64) {
    let mut buf = vec![0.0f32; 512 * 2];
    let start = Instant::now();
    for n in 0..(seconds * SR / 512.0).ceil() as usize {
        let due = start + Duration::from_secs_f64(n as f64 * 512.0 / SR);
        std::thread::sleep(due.saturating_duration_since(Instant::now()));
        engine.process(&mut buf, 2);
    }
}

#[test]
fn a_color_fx_for_each_deck() {
    let (reg, mut engine, _input) = setup();
    let c = |d: usize, k: &str| {
        reg.get(&format!("[QuickEffectRack1_[Channel{}]]", d + 1), k)
            .unwrap()
    };
    let presets = || {
        (0..NUM_DECKS)
            .map(|d| c(d, "loaded_chain_preset").get())
            .collect::<Vec<_>>()
    };
    run(&mut engine, 0.01);
    assert_eq!(presets(), vec![1.0; NUM_DECKS], "Filter to start with");
    // Picking one on a deck leaves the others alone.
    c(2, "loaded_chain_preset").set(3.0);
    run(&mut engine, 0.01);
    assert_eq!(presets(), vec![1.0, 1.0, 3.0, 1.0]);
    // Stepping on deck 3 wraps round past the last.
    for want in [4.0, 5.0, 6.0, 7.0, 1.0] {
        c(2, "next_chain_preset").set(1.0);
        c(2, "next_chain_preset").set(0.0);
        run(&mut engine, 0.01);
        assert_eq!(presets()[2], want);
    }
    c(1, "prev_chain_preset").set(1.0);
    c(1, "prev_chain_preset").set(0.0);
    run(&mut engine, 0.01);
    assert_eq!(presets(), vec![1.0, 7.0, 1.0, 1.0]);
}

#[test]
fn link_is_off_beat_by_whole_beats_within_the_bar() {
    // A beat or two away is off; a whole bar away is not.
    assert!(link_off_beat(9.0, 8.0, 4.0, None));
    assert!(link_off_beat(10.0, 8.0, 4.0, None));
    assert!(!link_off_beat(12.0, 8.0, 4.0, None));
    assert!(!link_off_beat(8.005, 8.0, 4.0, None));
    assert!(link_off_beat(8.1, 8.0, 4.0, None));
    // Loops of whole bars keep the bar; shorter ones only the beat.
    assert!(link_off_beat(9.0, 8.0, 4.0, Some(8.0)));
    assert!(!link_off_beat(9.0, 8.0, 4.0, Some(1.0)));
    assert!(!link_off_beat(10.0, 8.0, 4.0, Some(2.0)));
    assert!(!link_off_beat(10.0, 8.0, 4.0, Some(6.0)));
    assert!(link_off_beat(8.1, 8.0, 4.0, Some(2.0)));
}

// Needs the real Link (the `no-link` stand-in never joins a session).
#[cfg(all(feature = "link", not(feature = "no-link")))]
#[test]
fn ableton_link_follows_the_master_deck() {
    let (reg, mut engine, mut input) = setup();
    let link = engine.link_handle();
    link.enable(true);
    // Another app in the session is at 128 BPM.
    let mut state = rusty_link::SessionState::new();
    link.capture_app_session_state(&mut state);
    state.set_tempo(128.0, link.clock_micros());
    link.commit_app_session_state(&state);
    load(&mut input, 0, short_track(120.0, 8.0));
    load(&mut input, 1, short_track(124.0, 8.0));
    run(&mut engine, 0.05);
    let c = |g: &str, k: &str| reg.get(g, k).unwrap();
    let master = || c("[Link]", "master_deck").get();
    let session_tempo = |state: &mut rusty_link::SessionState| {
        link.capture_app_session_state(state);
        state.tempo()
    };
    assert_eq!(master(), 0.0, "no deck playing");
    c("[Channel1]", "play").set_bool(true);
    run_live(&mut engine, 0.5);
    assert_eq!(master(), 1.0);
    // The deck keeps its tempo; the session takes it.
    assert!((c("[Channel1]", "bpm").get() - 120.0).abs() < 0.01);
    let t = session_tempo(&mut state);
    assert!((t - 120.0).abs() < 0.01, "session tempo {t}");
    // On the deck's beat.
    let check_phase = |engine: &mut Engine, deck: usize| {
        let mut s = rusty_link::SessionState::new();
        link.capture_app_session_state(&mut s);
        let d = &engine.decks[deck];
        let track = d.track.clone().unwrap();
        // The next buffer starts where the deck is now.
        let heard = engine.link.heard_at + (512.0 / SR * 1e6) as i64;
        // Within the bar: other apps count the session's bars.
        let e = bar_error(track.beat_at(d.seconds()), s.beat_at_time(heard, 4.0));
        assert!(e.abs() < 0.05, "bar error {e}");
    };
    check_phase(&mut engine, 0);
    // A jump of one beat moves the session's bar with the deck.
    c("[Channel1]", "beatjump").set(1.0);
    run_live(&mut engine, 0.03);
    check_phase(&mut engine, 0);
    // Moving the master's tempo moves the session's.
    let rate = c("[Channel1]", "rate");
    rate.set((126.0 / 120.0 - 1.0) / c("[Channel1]", "rateRange").get());
    run_live(&mut engine, 0.3);
    let t = session_tempo(&mut state);
    assert!((t - 126.0).abs() < 0.01, "session tempo {t}");
    check_phase(&mut engine, 0);
    // The second deck starting doesn't take over; the first stopping
    // hands the session to it.
    c("[Channel2]", "play").set_bool(true);
    run_live(&mut engine, 0.2);
    assert_eq!(master(), 1.0);
    c("[Channel1]", "play").set_bool(false);
    run_live(&mut engine, 0.3);
    assert_eq!(master(), 2.0);
    let t = session_tempo(&mut state);
    assert!((t - 124.0).abs() < 0.01, "session tempo {t}");
    check_phase(&mut engine, 1);
    link.enable(false);
}

#[test]
fn plays_stems_with_their_own_volume_and_mute() {
    // The full mix is silent, so all sound comes from the stems: a tone
    // in the first and silence in the others.
    let mut t = (*short_track(120.0, 4.0)).clone();
    let n = (SR * 4.0) as usize;
    let audio = Audio::from_frames(SR as u32, vec![[0.0; 2]; n]);
    let frames: Vec<_> = (0..n)
        .map(|i| {
            let v = (std::f64::consts::TAU * 220.0 * i as f64 / SR).sin() as f32 * 0.5;
            [[v, v], [0.0; 2], [0.0; 2], [0.0; 2], [0.0; 2]]
        })
        .collect();
    let stems = crate::stems::Stems::from_frames(crate::stems::default_info(), SR as u32, &frames);
    assert!(audio.set_stems(stems));
    t.audio = Some(Arc::new(audio));
    let track = Arc::new(t);
    let level = |configure: &dyn Fn(&ControlRegistry)| {
        let out = render(&track, configure);
        let tail = &out[out.len() / 2..];
        (tail.iter().map(|v| v * v).sum::<f32>() / tail.len() as f32).sqrt()
    };
    let full = level(&|_| {});
    assert!(full > 0.2, "the stems play: {full}");
    let reg_stem = |reg: &ControlRegistry, key: &str| reg.get("[Channel1_Stem1]", key).unwrap();
    let muted = level(&|reg| reg_stem(reg, "mute").set_bool(true));
    assert!(muted < 1e-4, "a muted stem is silent: {muted}");
    let half = level(&|reg| reg_stem(reg, "volume").set(0.5));
    assert!(
        (half / full - 0.5).abs() < 0.02,
        "half volume: {}",
        half / full
    );
    // Through the time-stretcher too.
    let locked = level(&|reg| {
        reg.get("[Channel1]", "keylock").unwrap().set_bool(true);
        reg.get("[Channel1]", "rate").unwrap().set(0.5);
        reg_stem(reg, "volume").set(0.5);
    });
    assert!(
        (locked / full - 0.5).abs() < 0.1,
        "key lock: {}",
        locked / full
    );
    // The engine reports the stems.
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, track.clone());
    run(&mut engine, 0.01);
    assert_eq!(reg.get("[Channel1]", "stem_count").unwrap().get(), 4.0);
    assert_eq!(reg_stem(&reg, "color").get(), 0xC9444A as f64);
    assert_eq!(reg.get("[Channel2]", "stem_count").unwrap().get(), 0.0);
}

#[test]
fn separated_stems_play_the_original_less_what_is_turned_down() {
    // The track is two tones; stem 1 holds the first, stem 2 the second.
    let mut t = (*short_track(120.0, 4.0)).clone();
    let n = (SR * 4.0) as usize;
    let tone = |hz: f64, i: usize| (std::f64::consts::TAU * hz * i as f64 / SR).sin() as f32 * 0.3;
    let audio = Audio::from_frames(
        SR as u32,
        (0..n)
            .map(|i| [tone(220.0, i) + tone(330.0, i); 2])
            .collect(),
    );
    let mut info = crate::stems::default_info();
    crate::stems::split_drums(&mut info);
    let stems = Arc::new(crate::stems::Stems::separated(
        info,
        SR as u32,
        n,
        crate::stems::Quality::Fast,
    ));
    // Only the first 0.9 s is separated (of the 1.5 s rendered).
    let frames = (0..(SR * 0.9) as usize)
        .map(|i| {
            let mut f = [[0i16; 2]; MAX_STEMS];
            f[0] = [crate::stems::to_i16(tone(220.0, i)); 2];
            f[1] = [crate::stems::to_i16(tone(330.0, i)); 2];
            f
        })
        .collect();
    stems.fill(0, frames);
    assert!(audio.set_stems(stems));
    t.audio = Some(Arc::new(audio));
    let track = Arc::new(t);
    let out = render(&track, |reg| {
        reg.get("[Channel1_Stem1]", "mute").unwrap().set_bool(true)
    });
    let rms = |x: &[f32]| (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt();
    let full = render(&track, |_| {});
    let quarter = out.len() / 4;
    let (first, second) = (&out[quarter..2 * quarter], &out[3 * quarter..]);
    let (full_first, full_second) = (&full[quarter..2 * quarter], &full[3 * quarter..]);
    // Muted where separated: one tone of two left.
    let ratio = rms(first) / rms(full_first);
    assert!((ratio - 0.71).abs() < 0.08, "one tone left: {ratio}");
    // Not separated yet: the original plays.
    let ratio = rms(second) / rms(full_second);
    assert!((ratio - 1.0).abs() < 0.02, "the original: {ratio}");
}

#[test]
fn muting_the_drums_stem_also_mutes_the_hi_hats_split_from_it() {
    // Separated drums play as kick (stem 1) and hi-hats (stem 5); stem 1
    // is Drums on the pads, the Stems bar and controllers, so muting it
    // takes out the whole kit. Kick, hi-hats and bass are a tone each.
    let mut t = (*short_track(120.0, 2.0)).clone();
    // One chunk of stems (see Stems::fill), more than the 1.5 s rendered.
    let n = crate::stems::CHUNK;
    let tone = |hz: f64, i: usize| (std::f64::consts::TAU * hz * i as f64 / SR).sin() as f32 * 0.05;
    let audio = Audio::from_frames(
        SR as u32,
        (0..n)
            .map(|i| [tone(220.0, i) + tone(440.0, i) + tone(330.0, i); 2])
            .collect(),
    );
    let mut info = crate::stems::default_info();
    assert!(crate::stems::split_drums(&mut info));
    let stems = Arc::new(crate::stems::Stems::separated(
        info,
        SR as u32,
        n,
        crate::stems::Quality::Fast,
    ));
    let frames = (0..n)
        .map(|i| {
            let mut f = [[0i16; 2]; MAX_STEMS];
            f[0] = [crate::stems::to_i16(tone(220.0, i)); 2];
            f[4] = [crate::stems::to_i16(tone(440.0, i)); 2];
            f[1] = [crate::stems::to_i16(tone(330.0, i)); 2];
            f
        })
        .collect();
    stems.fill(0, frames);
    assert!(audio.set_stems(stems));
    t.audio = Some(Arc::new(audio));
    let track = Arc::new(t);
    let rms = |x: &[f32]| (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt();
    let full = render(&track, |_| {});
    let level = |configure: &dyn Fn(&ControlRegistry)| {
        let out = render(&track, configure);
        let q = out.len() / 4;
        rms(&out[q..2 * q]) / rms(&full[q..2 * q])
    };
    // Drums muted: only the bass is left, one tone of three.
    let drums = level(&|reg| reg.get("[Channel1_Stem1]", "mute").unwrap().set_bool(true));
    assert!((drums - 0.577).abs() < 0.06, "only the bass left: {drums}");
    // Hi-hats alone muted: kick and bass are left, two of three.
    let hats = level(&|reg| reg.get("[Channel1_Stem5]", "mute").unwrap().set_bool(true));
    assert!((hats - 0.816).abs() < 0.06, "kick and bass left: {hats}");
}

/// A track whose only sound is a 440 Hz tone in the vocal stem (stem
/// 4), as an NI stem file (the stems play as their sum).
fn vocal_tone_track(seconds: f64) -> Arc<Track> {
    let mut t = (*short_track(120.0, seconds)).clone();
    let n = (SR * seconds) as usize;
    let audio = Audio::from_frames(SR as u32, vec![[0.0; 2]; n]);
    let frames: Vec<_> = (0..n)
        .map(|i| {
            let v = (std::f64::consts::TAU * 440.0 * i as f64 / SR).sin() as f32 * 0.3;
            [[0.0; 2], [0.0; 2], [0.0; 2], [v, v], [0.0; 2]]
        })
        .collect();
    let stems = crate::stems::Stems::from_frames(crate::stems::default_info(), SR as u32, &frames);
    assert!(audio.set_stems(stems));
    t.audio = Some(Arc::new(audio));
    Arc::new(t)
}

/// Echoes the vocals out in one press (effect on and mute together)
/// after half a second of play; returns the left channel from the press.
fn echo_out_vocals(configure: impl Fn(&ControlRegistry), fx: bool) -> Vec<f32> {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, vocal_tone_track(12.0));
    run(&mut engine, 0.01);
    configure(&reg);
    run(&mut engine, 0.01);
    reg.get("[Channel1]", "play").unwrap().set_bool(true);
    record(&mut engine, 0.5);
    if fx {
        reg.get("[QuickEffectRack1_[Channel1_Stem4]]", "enabled")
            .unwrap()
            .set_bool(true);
    }
    reg.get("[Channel1_Stem4]", "mute").unwrap().set_bool(true);
    record(&mut engine, 3.0).into_iter().step_by(2).collect()
}

#[test]
fn a_stem_echoes_out_when_muted_with_its_effect_on() {
    let rms = |x: &[f32]| (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt();
    let at = |s: f64| (s * SR) as usize;
    // Without the effect a mute is a mute.
    let dry = echo_out_vocals(|_| {}, false);
    assert!(rms(&dry[at(0.1)..at(0.5)]) < 1e-4, "muted");
    let wet = echo_out_vocals(|_| {}, true);
    // The vocal plays on for one echo (half a beat at 120 BPM) so the
    // echo has something to hold, then rings on and fades.
    assert!(rms(&wet[..at(0.2)]) > 0.15, "held until the echo has it");
    let tail = rms(&wet[at(0.4)..at(0.9)]);
    assert!(tail > 0.08, "the echo rings on: {tail}");
    let later = rms(&wet[at(2.5)..at(3.0)]);
    assert!(later < tail / 4.0, "and fades: {later} after {tail}");
    // Sample to sample: no step bigger than the tone's own.
    let step = wet.windows(2).fold(0f32, |m, w| m.max((w[1] - w[0]).abs()));
    assert!(step < 0.05, "a click: {step}");
    // Through the time-stretcher too.
    let locked = echo_out_vocals(
        |reg| {
            reg.get("[Channel1]", "keylock").unwrap().set_bool(true);
            reg.get("[Channel1]", "rate").unwrap().set(0.3);
        },
        true,
    );
    let tail = rms(&locked[at(0.4)..at(0.9)]);
    assert!(tail > 0.03, "key-locked echo: {tail}");
}

#[test]
fn a_stem_effect_adds_to_the_stem_and_stops_when_rung_out() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, vocal_tone_track(14.0));
    run(&mut engine, 0.01);
    reg.get("[Channel1]", "play").unwrap().set_bool(true);
    let before = record(&mut engine, 0.5);
    let fx = reg
        .get("[QuickEffectRack1_[Channel1_Stem4]]", "enabled")
        .unwrap();
    fx.set_bool(true);
    // The first echo comes half a beat later: until then nothing changes.
    let on = record(&mut engine, 0.2);
    let reference = {
        let (reg, mut engine, mut input) = setup();
        load(&mut input, 0, vocal_tone_track(14.0));
        run(&mut engine, 0.01);
        reg.get("[Channel1]", "play").unwrap().set_bool(true);
        record(&mut engine, 0.5);
        record(&mut engine, 0.2)
    };
    assert_eq!(before.len() + on.len(), before.len() + reference.len());
    let diff = on
        .iter()
        .zip(&reference)
        .fold(0f32, |m, (a, b)| m.max((a - b).abs()));
    assert!(diff < 1e-4, "the dry stem is untouched: {diff}");
    record(&mut engine, 1.0);
    assert!(engine.decks[0].stem_fx.ringing());
    // Switched off, it rings out and the deck stops running it.
    fx.set_bool(false);
    record(&mut engine, 9.0);
    assert!(!engine.decks[0].stem_fx.ringing());
    assert!(!engine.decks[0].stem_shifter.is_active());
    // A load switches every stem's effect off.
    fx.set_bool(true);
    load(&mut input, 0, vocal_tone_track(2.0));
    run(&mut engine, 0.05);
    assert!(!fx.get_bool());
}

/// Peak level over each 10 ms of the left channel.
fn peaks(left: &[f32]) -> Vec<f32> {
    left.chunks((SR * 0.01) as usize)
        .map(|c| c.iter().fold(0f32, |m, v| m.max(v.abs())))
        .collect()
}

#[test]
fn stem_trans_chops_the_stem_and_stops_at_once() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, vocal_tone_track(14.0));
    run(&mut engine, 0.01);
    reg.get("[Channel1]", "stem_fx").unwrap().set(4.0);
    reg.get("[Channel1]", "stem_fx_beats").unwrap().set(0.25);
    reg.get("[Channel1]", "play").unwrap().set_bool(true);
    record(&mut engine, 0.5);
    let fx = reg
        .get("[QuickEffectRack1_[Channel1_Stem4]]", "enabled")
        .unwrap();
    fx.set_bool(true);
    // A quarter beat at 120 BPM is 125 ms: open half, shut half.
    let chopped = peaks(&record(&mut engine, 1.0));
    let shut = chopped.iter().filter(|&&p| p < 0.01).count();
    let open = chopped.iter().filter(|&&p| p > 0.25).count();
    assert!(
        shut > 30 && open > 30,
        "shut {shut}, open {open}: {chopped:?}"
    );
    // Let go, the stem is back whole at once, with nothing ringing on.
    fx.set_bool(false);
    record(&mut engine, 0.05);
    assert!(!engine.decks[0].stem_fx.ringing());
    let after = peaks(&record(&mut engine, 0.5));
    assert!(after.iter().all(|&p| p > 0.25), "{after:?}");
}

#[test]
fn stem_roll_repeats_in_place_of_the_stem() {
    let (reg, mut engine, mut input) = setup();
    let mut t = (*vocal_tone_track(14.0)).clone();
    // A tone that rises, so a repeat is told apart from playing on.
    let n = (SR * 14.0) as usize;
    let frames: Vec<_> = (0..n)
        .map(|i| {
            let v = (i as f32 / n as f32) * 0.5;
            [[0.0; 2], [0.0; 2], [0.0; 2], [v, v], [0.0; 2]]
        })
        .collect();
    let audio = Audio::from_frames(SR as u32, vec![[0.0; 2]; n]);
    assert!(audio.set_stems(crate::stems::Stems::from_frames(
        crate::stems::default_info(),
        SR as u32,
        &frames
    )));
    t.audio = Some(Arc::new(audio));
    load(&mut input, 0, Arc::new(t));
    run(&mut engine, 0.01);
    reg.get("[Channel1]", "stem_fx").unwrap().set(3.0);
    reg.get("[Channel1]", "stem_fx_beats").unwrap().set(0.5);
    reg.get("[Channel1]", "play").unwrap().set_bool(true);
    record(&mut engine, 2.0);
    let fx = reg
        .get("[QuickEffectRack1_[Channel1_Stem4]]", "enabled")
        .unwrap();
    fx.set_bool(true);
    let rolled = record(&mut engine, 1.5);
    // Playing on, the level would climb by about 0.05 over 1.5 s; the
    // roll keeps going back to where it started.
    let early = rolled[(SR * 0.3) as usize];
    let late = rolled[(SR * 1.4) as usize];
    assert!((late - early).abs() < 0.03, "{early} {late}");
    fx.set_bool(false);
    record(&mut engine, 0.05);
    assert!(!engine.decks[0].stem_fx.ringing());
}

#[test]
fn high_quality_stems_take_over_without_a_click() {
    // The stems made on load hold the whole tone in stem 1; the better
    // ones hold none of it. With stem 1 muted, the deck goes from
    // silence to the tone when they take over: it must fade, not jump.
    let mut t = (*short_track(120.0, 4.0)).clone();
    let n = (SR * 4.0) as usize;
    let tone = |i: usize| (std::f64::consts::TAU * 220.0 * i as f64 / SR).sin() as f32 * 0.3;
    let audio = Audio::from_frames(SR as u32, (0..n).map(|i| [tone(i); 2]).collect());
    let info = crate::stems::default_info();
    let layer = |stem: bool, quality| {
        let s = Arc::new(crate::stems::Stems::separated(
            info.clone(),
            SR as u32,
            n,
            quality,
        ));
        for (k, start) in (0..n).step_by(crate::stems::CHUNK).enumerate() {
            let frames = (start..(start + crate::stems::CHUNK).min(n))
                .map(|i| {
                    let mut f = [[0i16; 2]; MAX_STEMS];
                    if stem {
                        f[0] = [crate::stems::to_i16(tone(i)); 2];
                    }
                    f
                })
                .collect();
            s.fill(k, frames);
        }
        s.finish();
        s
    };
    let fast = layer(true, crate::stems::Quality::Fast);
    assert!(audio.set_stems(fast.clone()));
    t.audio = Some(Arc::new(audio));
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, Arc::new(t));
    run(&mut engine, 0.01);
    reg.get("[Channel1_Stem1]", "mute").unwrap().set_bool(true);
    run(&mut engine, 0.01);
    reg.get("[Channel1]", "play").unwrap().set_bool(true);
    let before = record(&mut engine, 0.3);
    let quiet = before[before.len() / 2..]
        .iter()
        .fold(0f32, |m, v| m.max(v.abs()));
    assert!(quiet < 1e-3, "the muted stem is the whole tone: {quiet}");
    assert!(fast.set_upgrade(layer(false, crate::stems::Quality::High)));
    let after = record(&mut engine, 0.3);
    let loud = after[after.len() / 2..]
        .iter()
        .fold(0f32, |m, v| m.max(v.abs()));
    assert!(loud > 0.2, "the better stems play the tone: {loud}");
    // Left channel, sample to sample: no step bigger than the tone's own.
    let left: Vec<f32> = before.iter().chain(&after).step_by(2).copied().collect();
    let step = left
        .windows(2)
        .fold(0f32, |m, w| m.max((w[1] - w[0]).abs()));
    assert!(step < 0.02, "a click at the switch: {step}");
}

#[test]
fn high_quality_stems_play_a_stretch_at_a_time() {
    // As above, but the better stems only have their first chunk, as
    // when they are separated from the play position outwards: the deck
    // fades to them there, and back to the stems made on load before
    // it reaches the chunk they don't have yet.
    let mut t = (*short_track(120.0, 4.0)).clone();
    let n = (SR * 4.0) as usize;
    let tone = |i: usize| (std::f64::consts::TAU * 220.0 * i as f64 / SR).sin() as f32 * 0.3;
    let audio = Audio::from_frames(SR as u32, (0..n).map(|i| [tone(i); 2]).collect());
    let info = crate::stems::default_info();
    let layer = |stem: bool, quality, chunks: usize| {
        let s = Arc::new(crate::stems::Stems::separated(
            info.clone(),
            SR as u32,
            n,
            quality,
        ));
        for (k, start) in (0..n).step_by(crate::stems::CHUNK).enumerate().take(chunks) {
            let end = (start + crate::stems::CHUNK).min(n);
            let frames = (start..end)
                .map(|i| {
                    let mut f = [[0i16; 2]; MAX_STEMS];
                    if stem {
                        f[0] = [crate::stems::to_i16(tone(i)); 2];
                    }
                    f
                })
                .collect();
            s.fill(k, frames);
        }
        s
    };
    let fast = layer(true, crate::stems::Quality::Fast, usize::MAX);
    fast.finish();
    assert!(audio.set_stems(fast.clone()));
    assert!(fast.set_upgrade(layer(false, crate::stems::Quality::High, 1)));
    t.audio = Some(Arc::new(audio));
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, Arc::new(t));
    run(&mut engine, 0.01);
    reg.get("[Channel1_Stem1]", "mute").unwrap().set_bool(true);
    run(&mut engine, 0.01);
    reg.get("[Channel1]", "play").unwrap().set_bool(true);
    let peak = |v: &[f32]| v.iter().fold(0f32, |m, x| m.max(x.abs()));
    // The first chunk is high quality: the tone plays.
    let first = record(&mut engine, 0.6);
    assert!(peak(&first[first.len() / 2..]) > 0.2, "{}", peak(&first));
    // Half a second before the second chunk, which isn't there yet, the
    // muted stem is cut again.
    let later = record(&mut engine, 0.8);
    assert!(peak(&later[later.len() / 2..]) < 1e-3, "{}", peak(&later));
    let left: Vec<f32> = first.iter().chain(&later).step_by(2).copied().collect();
    let step = left
        .windows(2)
        .fold(0f32, |m, w| m.max((w[1] - w[0]).abs()));
    assert!(step < 0.02, "a click: {step}");
}

#[test]
fn booth_follows_the_main_mix_at_its_own_level() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, tone_track(440.0, "A"));
    run(&mut engine, 0.05);
    reg.get("[Channel1]", "play").unwrap().set(1.0);
    reg.get("[Master]", "booth_gain").unwrap().set(0.5);
    let mut buf = vec![0.0f32; 512 * 6];
    let mut peak = [0.0f32; 6];
    for _ in 0..40 {
        engine.process(&mut buf, 6);
        for f in buf.as_chunks::<6>().0 {
            for (p, v) in peak.iter_mut().zip(f) {
                *p = p.max(v.abs());
            }
        }
    }
    assert!(peak[0] > 0.1, "main {peak:?}");
    assert!(peak[4] > 0.05 && peak[4] < peak[0], "booth {peak:?}");
    reg.get("[Master]", "booth_gain").unwrap().set(0.0);
    engine.process(&mut buf, 6);
    engine.process(&mut buf, 6);
    assert!(buf
        .as_chunks::<6>()
        .0
        .iter()
        .all(|f| f[4] == 0.0 && f[5] == 0.0));
}

/// Two engines playing the same tone at `pregain` to the main, headphone
/// (main only) and booth outputs, one with `room` set on its Room EQ controls
/// after `on_at` buffers (and back to flat `off_at`). Returns each
/// engine's six-channel output and recording.
fn room_eq_pair(
    pregain: f64,
    room: &[(&str, &str, f64)],
    on_at: usize,
    off_at: usize,
    buffers: usize,
) -> [(Vec<f32>, Vec<f32>); 2] {
    std::array::from_fn(|n| {
        let (reg, mut engine, mut input) = setup();
        reg.get("[Master]", "headMix").unwrap().set(1.0);
        load(&mut input, 0, tone_track(440.0, "A"));
        engine.process(&mut vec![0.0; 512 * 6], 6);
        let c = |k: &str| reg.get("[Channel1]", k).unwrap();
        c("pregain").set(pregain);
        c("play").set_bool(true);
        let mut feed = engine.take_record_feed().unwrap();
        feed.set_active(true);
        let (mut out, mut rec) = (Vec::new(), Vec::new());
        let mut buf = vec![0.0f32; 512 * 6];
        for b in 0..buffers {
            if n == 1 && (b == on_at || b == off_at) {
                for (g, k, v) in room {
                    let c = reg.get(g, k).unwrap();
                    if b == on_at {
                        c.set(*v);
                    } else {
                        c.reset();
                    }
                }
            }
            engine.process(&mut buf, 6);
            out.extend_from_slice(&buf);
            feed.drain_into(&mut rec);
        }
        (out, rec)
    })
}

/// One channel of six-channel audio, from `skip` frames on: its RMS.
fn channel_rms(out: &[f32], channel: usize, skip: usize) -> f32 {
    let v: Vec<f32> = out.chunks(6).skip(skip).map(|f| f[channel]).collect();
    (v.iter().map(|x| x * x).sum::<f32>() / v.len() as f32).sqrt()
}

#[test]
fn room_eq_reaches_the_main_output_only() {
    let bell = [
        ("[RoomEQ_Main]", "enabled", 1.0),
        ("[RoomEQ_Main]", "b3_freq", 440.0),
        ("[RoomEQ_Main]", "b3_gain", -6.0),
    ];
    let [(plain, plain_rec), (eqd, eqd_rec)] = room_eq_pair(1.0, &bell, 10, usize::MAX, 60);
    // The recording and the headphones are the same, sample for sample,
    // and the recording is the main output without Room EQ.
    assert_eq!(plain_rec, eqd_rec);
    let main_pair = |o: &[f32]| o.chunks(6).flat_map(|f| [f[0], f[1]]).collect::<Vec<_>>();
    assert_eq!(
        &plain_rec[..],
        &main_pair(&plain)[plain.len() / 6 * 2 - plain_rec.len()..]
    );
    for (a, b) in plain.chunks(6).zip(eqd.chunks(6)) {
        assert_eq!(a[2..4], b[2..4], "headphones");
        assert_eq!(a[4..6], b[4..6], "booth");
    }
    // The main output is about 6 dB down once the bell has glided in.
    let skip = 20 * 512;
    let drop = 20.0 * (channel_rms(&eqd, 0, skip) / channel_rms(&plain, 0, skip)).log10();
    assert!((drop + 6.0).abs() < 1.0, "{drop}");
}

#[test]
fn booth_room_eq_reaches_the_booth_only() {
    let shelf = [
        ("[RoomEQ_Booth]", "enabled", 1.0),
        ("[RoomEQ_Booth]", "b5_freq", 300.0),
        ("[RoomEQ_Booth]", "b5_gain", -4.0),
    ];
    let [(plain, plain_rec), (eqd, eqd_rec)] = room_eq_pair(0.5, &shelf, 10, usize::MAX, 40);
    assert_eq!(plain_rec, eqd_rec);
    for (a, b) in plain.chunks(6).zip(eqd.chunks(6)) {
        assert_eq!(a[..4], b[..4], "main and headphones");
    }
    let skip = 20 * 512;
    let drop = 20.0 * (channel_rms(&eqd, 4, skip) / channel_rms(&plain, 4, skip)).log10();
    assert!(drop < -3.0 && drop > -4.5, "{drop}");
}

#[test]
fn room_eq_coming_and_going_leaves_no_seam() {
    // A boost into the limiter, on and then off again: the recording
    // never notices, and the main output comes back to exactly what it
    // was without Room EQ.
    let boost = [
        ("[RoomEQ_Main]", "enabled", 1.0),
        ("[RoomEQ_Main]", "b2_freq", 1000.0),
        ("[RoomEQ_Main]", "b2_gain", 6.0),
    ];
    let [(plain, plain_rec), (eqd, eqd_rec)] = room_eq_pair(3.0, &boost, 10, 30, 160);
    assert_eq!(plain_rec, eqd_rec);
    let late = 150 * 512 * 6;
    assert_eq!(plain[late..], eqd[late..]);
    // While on, the boost was limited, not clipped, and changed the sound.
    let mid = &eqd[20 * 512 * 6..30 * 512 * 6];
    assert!(mid.chunks(6).all(|f| f[0].abs() <= LIMIT_CEILING));
    assert_ne!(&plain[20 * 512 * 6..30 * 512 * 6], mid);
    // Left channel, sample to sample: no jump as it comes and goes.
    let left: Vec<f32> = eqd.chunks(6).map(|f| f[0]).collect();
    let step = left
        .windows(2)
        .fold(0f32, |m, w| m.max((w[1] - w[0]).abs()));
    let plain_left: Vec<f32> = plain.chunks(6).map(|f| f[0]).collect();
    let plain_step = plain_left
        .windows(2)
        .fold(0f32, |m, w| m.max((w[1] - w[0]).abs()));
    assert!(step < plain_step * 1.3, "{step} vs {plain_step}");
}

/// Renders `buffers` of 512 frames at the full output width and returns
/// each channel's peak over the last half of them.
fn tap_peaks(engine: &mut Engine, buffers: usize) -> [f32; OUTPUT_CHANNELS] {
    let mut buf = vec![0.0f32; 512 * OUTPUT_CHANNELS];
    let mut peak = [0.0f32; OUTPUT_CHANNELS];
    for n in 0..buffers {
        engine.process(&mut buf, OUTPUT_CHANNELS);
        if n >= buffers / 2 {
            for f in buf.as_chunks::<OUTPUT_CHANNELS>().0 {
                for (p, v) in peak.iter_mut().zip(f) {
                    *p = p.max(v.abs());
                }
            }
        }
    }
    peak
}

#[test]
fn deck_outputs_stay_silent_in_a_six_channel_buffer() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, tone_track(440.0, "A"));
    run(&mut engine, 0.05);
    reg.get("[Channel1]", "play").unwrap().set(1.0);
    // A buffer wider than the mixes but given as six channels: nothing
    // past the booth pair is touched.
    let mut buf = vec![7.0f32; 512 * 8];
    engine.process(&mut buf[..512 * 6], 6);
    assert!(buf[512 * 6..].iter().all(|&v| v == 7.0));
    let peak = tap_peaks(&mut engine, 20);
    assert!(peak[0] > 0.1, "main {peak:?}");
    assert!(peak[6] > 0.1, "deck 1 {peak:?}");
    assert!(
        peak[8] == 0.0 && peak[14] == 0.0,
        "only deck 1 plays {peak:?}"
    );
}

#[test]
fn clean_deck_outputs_keep_what_the_eq_takes_out() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, tone_track(60.0, "A"));
    run(&mut engine, 0.05);
    reg.get("[Channel1]", "play").unwrap().set(1.0);
    reg.get("[EqualizerRack1_[Channel1]_Effect1]", "button_parameter1")
        .unwrap()
        .set(1.0);
    reg.get("[Master]", "deck_tap").unwrap().set(0.0);
    let clean = tap_peaks(&mut engine, 40);
    assert!(clean[6] > 0.3, "the clean output keeps the bass {clean:?}");
    assert!(clean[0] < 0.1, "the master loses it {clean:?}");
    reg.get("[Master]", "deck_tap").unwrap().set(1.0);
    let pre = tap_peaks(&mut engine, 40);
    assert!(pre[6] < 0.1, "pre-fader is after the EQ {pre:?}");
}

#[test]
fn post_fader_deck_outputs_follow_the_crossfader_and_add_up_to_master() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, tone_track(440.0, "A"));
    load(&mut input, 1, tone_track(330.0, "E"));
    run(&mut engine, 0.05);
    for (deck, side) in [("[Channel1]", 0.0), ("[Channel2]", 2.0)] {
        reg.get(deck, "orientation").unwrap().set(side);
        reg.get(deck, "volume").unwrap().set(0.5);
        reg.get(deck, "play").unwrap().set(1.0);
    }
    reg.get("[Master]", "deck_tap").unwrap().set(2.0);
    reg.get("[Master]", "crossfader").unwrap().set(-1.0);
    let left = tap_peaks(&mut engine, 40);
    assert!(left[6] > 0.1, "deck 1 {left:?}");
    assert!(left[8] < 1e-4, "deck 2 is faded out {left:?}");
    // Pre-fader, deck 2 is there whatever the crossfader does.
    reg.get("[Master]", "deck_tap").unwrap().set(1.0);
    let pre = tap_peaks(&mut engine, 40);
    assert!(pre[8] > 0.3, "deck 2 pre-fader {pre:?}");
    // In the middle, the post-fader outputs sum to the master, sample
    // for sample.
    reg.get("[Master]", "deck_tap").unwrap().set(2.0);
    reg.get("[Master]", "crossfader").unwrap().set(0.0);
    tap_peaks(&mut engine, 20);
    let mut buf = vec![0.0f32; 512 * OUTPUT_CHANNELS];
    let mut worst = 0.0f32;
    let mut loud = 0.0f32;
    for _ in 0..10 {
        engine.process(&mut buf, OUTPUT_CHANNELS);
        for f in buf.as_chunks::<OUTPUT_CHANNELS>().0 {
            for c in 0..2 {
                let sum = f[6 + c] + f[8 + c] + f[10 + c] + f[12 + c] + f[14 + c];
                worst = worst.max((f[c] - sum).abs());
                loud = loud.max(f[c].abs());
            }
        }
    }
    assert!(loud > 0.1, "the master plays {loud}");
    assert!(
        worst < 1e-4,
        "post-fader outputs miss the master by {worst}"
    );
}

#[test]
fn an_external_mixer_gets_each_deck_at_full_level_and_no_master() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, tone_track(60.0, "A"));
    load(&mut input, 1, tone_track(440.0, "A"));
    run(&mut engine, 0.05);
    let deck1 = |key: &str| reg.get("[Channel1]", key).unwrap();
    deck1("play").set(1.0);
    reg.get("[Channel2]", "play").unwrap().set(1.0);
    // openDJ's mixer would silence deck 1 several times over.
    deck1("volume").set(0.0);
    deck1("orientation").set(2.0);
    reg.get("[Master]", "crossfader").unwrap().set(-1.0);
    reg.get("[EqualizerRack1_[Channel1]_Effect1]", "button_parameter1")
        .unwrap()
        .set(1.0);
    // Clean, which the external mixer overrides with Pre-fader.
    reg.get("[Master]", "deck_tap").unwrap().set(0.0);
    let inside = tap_peaks(&mut engine, 40);
    assert!(inside[6] > 0.3, "the clean output keeps it {inside:?}");
    reg.get("[Master]", "external_mixer").unwrap().set(1.0);
    let peak = tap_peaks(&mut engine, 40);
    assert!(peak[6] > 0.45, "deck 1 at full level {peak:?}");
    assert!(peak[8] > 0.45, "deck 2 at full level {peak:?}");
    for c in [0, 1, 4, 5] {
        assert_eq!(peak[c], 0.0, "master and booth stay silent {peak:?}");
    }
}

/// What deck outputs cost: four playing decks rendered with no deck
/// outputs and with all of them. Run with
/// `cargo test --release -p opendj-engine deck_output_cost -- --ignored --nocapture`.
#[test]
#[ignore]
fn deck_output_cost() {
    let (reg, mut engine, mut input) = setup();
    for deck in 0..NUM_DECKS {
        load(
            &mut input,
            deck,
            long_tone_track(110.0 * (deck + 1) as f64, "A", 60.0),
        );
    }
    run(&mut engine, 0.05);
    for deck in 1..=NUM_DECKS {
        reg.get(&format!("[Channel{deck}]"), "play")
            .unwrap()
            .set(1.0);
    }
    let mut time = |channels: usize| {
        let mut buf = vec![0.0f32; 256 * channels];
        let start = Instant::now();
        for _ in 0..50 {
            engine.process(&mut buf, channels);
        }
        start.elapsed().as_secs_f64()
    };
    // The best of many short runs, taking turns, as the machine's own
    // noise is bigger than the difference: no deck outputs, four decks,
    // four decks and the sampler.
    let widths = [MIX_CHANNELS, OUTPUT_CHANNELS - 2, OUTPUT_CHANNELS];
    let mut best = [f64::MAX; 3];
    for n in 0..70 {
        for k in 0..3 {
            let k = (k + n) % 3;
            best[k] = best[k].min(time(widths[k]));
        }
    }
    println!(
        "50 buffers of 256, best of 100: no deck outputs {:.2} ms, four decks {:+.2}%, \
         four decks and the sampler {:+.2}%",
        best[0] * 1e3,
        (best[1] / best[0] - 1.0) * 100.0,
        (best[2] / best[0] - 1.0) * 100.0
    );
}

#[test]
fn auto_gain_levels_tracks_and_glides_while_playing() {
    use crate::loudness::Loudness;
    let (reg, mut engine, mut input) = setup();
    let track = tone_track(440.0, "A");
    // As loud as a club master: auto gain should take 6 dB off.
    let audio = track.audio.as_ref().unwrap();
    audio.set_loudness(Loudness {
        lufs: -8.0,
        peak: 0.5,
    });
    load(&mut input, 0, track);
    run(&mut engine, 0.05);
    let gain = reg.get("[Channel1]", "replaygain").unwrap();
    assert!((gain.get() - 0.501).abs() < 0.01, "{}", gain.get());
    reg.get("[Channel1]", "play").unwrap().set(1.0);
    let peak = |out: &[f32]| {
        out[out.len() / 2..]
            .iter()
            .fold(0.0f32, |p, v| p.max(v.abs()))
    };
    let levelled = peak(&record(&mut engine, 0.5));

    // Switched off while playing, the gain glides back up at 6 dB/s
    // rather than jumping.
    reg.get("[ReplayGain]", "ReplayGainEnabled")
        .unwrap()
        .set(0.0);
    run(&mut engine, 0.5);
    let halfway = gain.get();
    assert!(halfway > 0.6 && halfway < 0.8, "{halfway}");
    let full = peak(&record(&mut engine, 1.0));
    assert_eq!(gain.get(), 1.0);
    assert!(
        (20.0 * (full / levelled).log10() - 6.0).abs() < 0.2,
        "{levelled} {full}"
    );
}

#[test]
fn loading_a_track_resets_fx_eq_gain_and_tempo() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(120.0, 4.0));
    load(&mut input, 1, short_track(120.0, 4.0));
    run(&mut engine, 0.02);
    let c = |g: &str, k: &str| reg.get(g, k).unwrap();
    let deck1 = |k: &str| c("[Channel1]", k);
    let eq = |k: &str| c("[EqualizerRack1_[Channel1]_Effect1]", k);
    let slot = |u: usize, k: &str| c(&format!("[EffectRack1_EffectUnit{u}_Effect1]"), k);
    deck1("pregain").set(2.0);
    deck1("rate").set(0.4);
    eq("parameter1").set(0.2);
    eq("button_parameter3").set_bool(true);
    c("[QuickEffectRack1_[Channel1]]", "super1").set(0.8);
    c("[Sculpt_[Channel1]]", "lpf").set(0.3);
    // Deck 1's unit (with Echo, which has a length in beats), and the
    // Beat FX on decks 1 and 2 with deck 2 playing.
    slot(1, "loaded_effect").set(1.0);
    run(&mut engine, 0.01);
    slot(1, "enabled").set_bool(true);
    slot(1, "beats").set(2.0);
    c("[EffectRack1_EffectUnit1]", "mix").set(0.4);
    slot(5, "enabled").set_bool(true);
    c("[Channel2]", "play").set_bool(true);
    run(&mut engine, 0.02);

    load(&mut input, 0, short_track(124.0, 4.0));
    run(&mut engine, 0.02);
    assert_eq!(deck1("pregain").get(), 1.0);
    assert_eq!(deck1("rate").get(), 0.0);
    assert_eq!(eq("parameter1").get(), 1.0);
    assert!(!eq("button_parameter3").get_bool());
    assert_eq!(c("[QuickEffectRack1_[Channel1]]", "super1").get(), 0.5);
    assert_eq!(c("[Sculpt_[Channel1]]", "lpf").get(), 1.0);
    // Off, with its beats and dry/wet kept.
    assert!(!slot(1, "enabled").get_bool());
    assert_eq!(slot(1, "beats").get(), 2.0);
    assert_eq!(c("[EffectRack1_EffectUnit1]", "mix").get(), 0.4);
    // The Beat FX still plays on deck 2.
    assert!(slot(5, "enabled").get_bool());

    // Switched off, loading leaves them as they are.
    for k in ["fx", "eq", "gain", "tempo"] {
        c("[Controls]", &format!("auto_reset_{k}")).set_bool(false);
    }
    deck1("pregain").set(2.0);
    deck1("rate").set(0.4);
    eq("parameter1").set(0.2);
    slot(1, "enabled").set_bool(true);
    load(&mut input, 0, short_track(126.0, 4.0));
    run(&mut engine, 0.02);
    assert_eq!(deck1("pregain").get(), 2.0);
    assert_eq!(deck1("rate").get(), 0.4);
    assert_eq!(eq("parameter1").get(), 0.2);
    assert!(slot(1, "enabled").get_bool());
}

#[test]
fn loading_a_track_brings_back_its_stems_and_lets_go_of_pad_fx() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(120.0, 4.0));
    run(&mut engine, 0.02);
    let c = |g: &str, k: &str| reg.get(g, k).unwrap();
    let stem = |s: usize, k: &str| c(&format!("[Channel1_Stem{s}]"), k);
    let pad_slot = || c("[EffectRack1_EffectUnit6_Effect1]", "enabled");
    // Acapella (only the vocals, stem 4), a level turned down and a
    // Pad FX left on.
    for s in [1, 2, 3, 5] {
        stem(s, "mute").set_bool(true);
    }
    stem(4, "volume").set(0.3);
    pad_slot().set_bool(true);
    run(&mut engine, 0.02);

    load(&mut input, 0, short_track(124.0, 4.0));
    run(&mut engine, 0.02);
    for s in 1..=5 {
        assert!(!stem(s, "mute").get_bool(), "stem {s} plays");
    }
    assert_eq!(stem(4, "volume").get(), 1.0);
    assert!(!pad_slot().get_bool());

    // With auto reset off, the stems still play again and the Pad FX
    // still let go; only the levels stay.
    for k in ["fx", "eq", "gain"] {
        c("[Controls]", &format!("auto_reset_{k}")).set_bool(false);
    }
    stem(4, "mute").set_bool(true);
    stem(4, "volume").set(0.3);
    pad_slot().set_bool(true);
    load(&mut input, 0, short_track(126.0, 4.0));
    run(&mut engine, 0.02);
    assert!(!stem(4, "mute").get_bool());
    assert_eq!(stem(4, "volume").get(), 0.3);
    assert!(!pad_slot().get_bool());
}

#[test]
fn loading_a_track_cues_its_deck_in_the_headphones() {
    let (reg, mut engine, mut input) = setup();
    let pfl = |d: usize| reg.get(&crate::deck_group(d), "pfl").unwrap();
    let cued = || {
        (0..NUM_DECKS)
            .map(|d| pfl(d).get_bool())
            .collect::<Vec<_>>()
    };
    pfl(0).set_bool(true);
    pfl(2).set_bool(true);
    load(&mut input, 1, short_track(124.0, 4.0));
    run(&mut engine, 0.02);
    assert_eq!(cued(), [false, true, false, false]);

    // Automix picks the decks itself, so the cue stays where it is.
    reg.get("[AutoDJ]", "enabled").unwrap().set_bool(true);
    load(&mut input, 0, short_track(124.0, 4.0));
    run(&mut engine, 0.02);
    assert_eq!(cued(), [false, true, false, false]);
    reg.get("[AutoDJ]", "enabled").unwrap().set_bool(false);

    // Switched off, loading leaves the cue alone.
    reg.get("[Controls]", "pfl_on_load")
        .unwrap()
        .set_bool(false);
    load(&mut input, 3, short_track(124.0, 4.0));
    run(&mut engine, 0.02);
    assert_eq!(cued(), [false, true, false, false]);
}

#[test]
fn a_hot_mix_is_limited_to_the_ceiling() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(120.0, 4.0));
    run(&mut engine, 0.02);
    let c = |k: &str| reg.get("[Channel1]", k).unwrap();
    c("pregain").set(4.0);
    c("play").set_bool(true);
    let peak = run(&mut engine, 1.0);
    assert!(
        peak <= LIMIT_CEILING && peak > LIMIT_CEILING * 0.9,
        "{peak}"
    );
}

#[test]
fn recording_or_on_air_limits_true_peaks_to_the_air_ceiling() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(120.0, 4.0));
    run(&mut engine, 0.02);
    let c = |k: &str| reg.get("[Channel1]", k).unwrap();
    c("pregain").set(4.0);
    c("play").set_bool(true);
    // Recording: -1 dBTP, measured between the samples too.
    engine.record_feed.as_ref().unwrap().set_active(true);
    let out = record(&mut engine, 1.0);
    let air = 10f32.powf(-1.0 / 20.0);
    assert!((engine.limiter.ceiling() - air).abs() < 1e-6);
    let mut tp = crate::loudness::TruePeak::new();
    let peak = out
        .as_chunks::<2>()
        .0
        .iter()
        .skip(4800)
        .map(|f| tp.push(*f))
        .fold(0.0f32, f32::max);
    assert!(peak <= air * 1.002 && peak > air * 0.9, "{peak}");
    // -2 dBTP when chosen.
    reg.get("[Master]", "air_ceiling").unwrap().set(-2.0);
    run(&mut engine, 0.05);
    assert!((engine.limiter.ceiling() - 10f32.powf(-2.0 / 20.0)).abs() < 1e-6);
    // Not recording: back to -0.5 dB.
    engine.record_feed.as_ref().unwrap().set_active(false);
    run(&mut engine, 0.05);
    assert_eq!(engine.limiter.ceiling(), LIMIT_CEILING);
    // On air counts the same as recording.
    let mut feed = engine.take_broadcast_feed().unwrap();
    feed.set_active(true);
    run(&mut engine, 0.05);
    assert!((engine.limiter.ceiling() - 10f32.powf(-2.0 / 20.0)).abs() < 1e-6);
    let mut got = Vec::new();
    feed.drain_into(&mut got);
    assert!(got.len() >= (0.04 * SR) as usize * 2, "{}", got.len());
    feed.set_active(false);
    run(&mut engine, 0.05);
    assert_eq!(engine.limiter.ceiling(), LIMIT_CEILING);
}

/// A track a streaming service lent to be heard only: the speakers get it,
/// recording and the air get silence, the loudness meter still reads it.
#[test]
fn a_protected_track_never_reaches_a_recording_or_the_air() {
    let (reg, mut engine, mut input) = setup();
    let t = long_tone_track(440.0, "A", 2.0);
    t.audio.as_ref().unwrap().protect(crate::Protection {
        service: "Beatport".into(),
    });
    load(&mut input, 0, t);
    run(&mut engine, 0.02);
    let protected = reg.get("[Master]", "protected").unwrap();
    assert!(protected.get_bool());
    reg.get("[Channel1]", "play").unwrap().set_bool(true);
    engine.record_feed.as_ref().unwrap().set_active(true);
    let mut air = engine.take_broadcast_feed().unwrap();
    air.set_active(true);
    let mut meter = engine.meter_feed.take().unwrap();
    meter.set_active(true);
    let heard = run(&mut engine, 0.3);
    assert!(heard > 0.1, "{heard}");
    let peak = |feed: &mut Feed| {
        let mut got = Vec::new();
        feed.drain_into(&mut got);
        assert!(got.len() >= (0.25 * SR) as usize * 2, "{}", got.len());
        got.iter().fold(0.0f32, |p, v| p.max(v.abs()))
    };
    assert_eq!(peak(engine.record_feed.as_mut().unwrap()), 0.0);
    assert_eq!(peak(&mut air), 0.0);
    assert!(peak(&mut meter) > 0.1);

    // Ejected, the mix goes out again.
    load(&mut input, 0, long_tone_track(440.0, "A", 2.0));
    run(&mut engine, 0.02);
    assert!(!protected.get_bool());
    reg.get("[Channel1]", "play").unwrap().set_bool(true);
    run(&mut engine, 0.02);
    air.drain_into(&mut Vec::new());
    run(&mut engine, 0.3);
    assert!(peak(&mut air) > 0.1);
}

/// The strongest frequency between 300 and 700 Hz in the left channel.
fn main_pitch(interleaved: &[f32]) -> f64 {
    let x: Vec<f32> = interleaved.iter().step_by(2).copied().collect();
    let x = &x[x.len() - 12_000..];
    (300..700)
        .map(|hz| {
            let w = 2.0 * std::f64::consts::PI * hz as f64 / SR;
            let (re, im) = x.iter().enumerate().fold((0.0, 0.0), |(re, im), (i, &v)| {
                (
                    re + v as f64 * (w * i as f64).cos(),
                    im + v as f64 * (w * i as f64).sin(),
                )
            });
            (hz as f64, re * re + im * im)
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap()
        .0
}

#[test]
fn rate_dir_sets_which_way_the_tempo_fader_goes() {
    let (reg, mut engine, mut input) = setup();
    let c = |k: &str| reg.get("[Channel1]", k).unwrap();
    load(&mut input, 0, tone_track(440.0, "Am"));
    run(&mut engine, 0.05);
    // Pioneer's way: the fader at the top (+1) slows the deck by the range.
    c("rate_dir").set(-1.0);
    c("rate").set(1.0);
    c("play").set_bool(true);
    let from = c("playposition").get() * c("duration").get();
    run(&mut engine, 1.0);
    let moved = c("playposition").get() * c("duration").get() - from;
    assert!((moved - 0.92).abs() < 0.02, "{moved}");
    // "+" still speeds up: the fader moves down.
    c("rate").set(0.0);
    c("rate_perm_up").set_bool(true);
    run(&mut engine, 0.02);
    c("rate_perm_up").set_bool(false);
    assert!(c("rate").get() < 0.0);
}

#[test]
fn pitch_reset_glides_pauses_and_jumps() {
    let (reg, mut engine, _input) = setup();
    let c = |k: &str| reg.get("[Channel1]", k).unwrap();
    // +4% at the default ±8%.
    c("rate").set(0.5);
    c("rate_reset").set_bool(true);
    run(&mut engine, 1.0);
    // Half a percent a second: about +3.5% now.
    assert!(
        (c("rate").get() * 0.08 - 0.035).abs() < 0.001,
        "{}",
        c("rate").get()
    );
    // Pressed again it stops where it is.
    c("rate_reset").set_bool(false);
    let held = c("rate").get();
    run(&mut engine, 0.5);
    assert_eq!(c("rate").get(), held);
    // Again: it carries on to 0% and turns itself off.
    c("rate_reset").set_bool(true);
    run(&mut engine, 8.0);
    assert_eq!(c("rate").get(), 0.0);
    assert!(!c("rate_reset").get_bool());
    // Slower than 0% glides up the same way.
    c("rate").set(-0.1);
    c("rate_reset").set_bool(true);
    run(&mut engine, 0.5);
    assert!(c("rate").get() > -0.1 && c("rate").get() < 0.0);
    // rate_set_zero is at once, and ends the glide.
    c("rate_set_zero").set_bool(true);
    c("rate_set_zero").set_bool(false);
    run(&mut engine, 0.02);
    assert_eq!(c("rate").get(), 0.0);
    assert!(!c("rate_reset").get_bool());
}

#[test]
fn key_lock_and_key_shift() {
    let (reg, mut engine, mut input) = setup();
    let c = |k: &str| reg.get("[Channel1]", k).unwrap();
    load(&mut input, 0, tone_track(440.0, "Am"));
    load(&mut input, 1, tone_track(440.0, "Em"));
    run(&mut engine, 0.05);
    assert_eq!(
        Key::from_mixxx_number(c("file_key").get()),
        Key::parse("Am")
    );
    // Faster without key lock: pitch and key rise with the speed.
    c("rate").set(0.75); // +6% at the default ±8%
    c("play").set_bool(true);
    assert!((main_pitch(&record(&mut engine, 0.6)) - 466.0).abs() < 4.0);
    // Key lock brings the original pitch back at the same speed.
    c("keylock").set_bool(true);
    assert!((main_pitch(&record(&mut engine, 0.6)) - 440.0).abs() < 4.0);
    assert_eq!(Key::from_mixxx_number(c("key").get()), Key::parse("Am"));
    // pitch_up: one semitone higher (466 Hz) and the key follows.
    c("pitch_up").set_bool(true);
    run(&mut engine, 0.02);
    c("pitch_up").set_bool(false);
    assert_eq!(c("pitch").get(), 1.0);
    assert!((main_pitch(&record(&mut engine, 0.6)) - 466.0).abs() < 4.0);
    assert_eq!(Key::from_mixxx_number(c("key").get()), Key::parse("A#m"));
    // sync_key: Am to play with Em, by the smallest shift (Am is already
    // compatible as a neighbour, but matching wants the same number: Em
    // is 9A, Am 8A, so up 7 or down 5; ±6 limit gives -5).
    c("sync_key").set_bool(true);
    run(&mut engine, 0.02);
    c("sync_key").set_bool(false);
    assert_eq!(c("pitch").get(), -5.0);
    assert_eq!(Key::from_mixxx_number(c("key").get()), Key::parse("Em"));
    c("reset_key").set_bool(true);
    run(&mut engine, 0.02);
    assert_eq!(c("pitch").get(), 0.0);
    // pitch_adjust is the same control.
    reg.get("[Channel1]", "pitch_adjust").unwrap().set(2.0);
    assert_eq!(c("pitch").get(), 2.0);
}

#[test]
fn key_button_matches_and_undoes() {
    let (reg, mut engine, mut input) = setup();
    let c = |k: &str| reg.get("[Channel2]", k).unwrap();
    load(&mut input, 0, tone_track(440.0, "Am"));
    load(&mut input, 1, tone_track(440.0, "Ab"));
    run(&mut engine, 0.05);
    // Ab (4B) against Am (8A): one down to G (9B), with key lock.
    c("key_match").set_bool(true);
    run(&mut engine, 0.02);
    c("key_match").set_bool(false);
    assert_eq!(c("pitch").get(), -1.0);
    assert!(c("keylock").get_bool());
    assert!(c("key_matched").get_bool());
    assert_eq!(Key::from_mixxx_number(c("key").get()), Key::parse("G"));
    // Pressed again: back to its own key.
    c("key_match").set_bool(true);
    run(&mut engine, 0.02);
    c("key_match").set_bool(false);
    run(&mut engine, 0.02);
    assert_eq!(c("pitch").get(), 0.0);
    assert!(!c("key_matched").get_bool());
    // A shift by hand ends the match.
    c("key_match").set_bool(true);
    run(&mut engine, 0.02);
    c("key_match").set_bool(false);
    c("pitch").set(1.0);
    run(&mut engine, 0.02);
    assert!(!c("key_matched").get_bool());
}

#[test]
fn matches_keys_on_load() {
    let (reg, mut engine, mut input) = setup();
    let c = |k: &str| reg.get("[Channel2]", k).unwrap();
    let range = reg.get("[Controls]", "key_match_on_load").unwrap();
    load(&mut input, 0, tone_track(440.0, "Am"));
    run(&mut engine, 0.05);
    reg.get("[Channel1]", "play").unwrap().set_bool(true);
    run(&mut engine, 0.05);
    // Off: loaded as it is.
    load(&mut input, 1, tone_track(440.0, "Bbm"));
    run(&mut engine, 0.02);
    assert_eq!((c("pitch").get(), c("keylock").get_bool()), (0.0, false));
    // Bbm (3A) one down is Am (8A), with key lock on.
    range.set(1.0);
    load(&mut input, 1, tone_track(440.0, "Bbm"));
    run(&mut engine, 0.02);
    assert_eq!((c("pitch").get(), c("keylock").get_bool()), (-1.0, true));
    assert_eq!(Key::from_mixxx_number(c("key").get()), Key::parse("Am"));
    // Already mixing: no shift.
    load(&mut input, 1, tone_track(440.0, "Em"));
    run(&mut engine, 0.02);
    assert_eq!(c("pitch").get(), 0.0);
    // F#m (11A) needs two down (Em, 9A): out of reach at ±1, not at ±2.
    c("keylock").set_bool(false);
    load(&mut input, 1, tone_track(440.0, "F#m"));
    run(&mut engine, 0.02);
    assert_eq!((c("pitch").get(), c("keylock").get_bool()), (0.0, false));
    range.set(2.0);
    load(&mut input, 1, tone_track(440.0, "F#m"));
    run(&mut engine, 0.02);
    assert_eq!((c("pitch").get(), c("keylock").get_bool()), (-2.0, true));
}

#[test]
fn plays_audio_and_loops() {
    let (reg, mut engine, mut input) = setup();
    let track = short_track(124.0, 20.0);
    load(&mut input, 0, track.clone());
    assert_eq!(run(&mut engine, 0.1), 0.0, "silent while stopped");
    let ctl = |k: &str| reg.get("[Channel1]", k).unwrap();
    let start = ctl("playposition").get();
    ctl("play").set_bool(true);
    assert!(run(&mut engine, 1.0) > 0.1, "audible while playing");
    let now = ctl("playposition").get() * track.duration;
    let expected = start * track.duration + 1.0;
    assert!((now - expected).abs() < 0.02, "{now} vs {expected}");
    assert!(ctl("VuMeter").get() > 0.3);

    // A 1-beat pad loop keeps the position inside one beat.
    ctl("beatloop_1_activate").set_bool(true);
    run(&mut engine, 0.02);
    assert!(ctl("beatloop_1_enabled").get_bool());
    run(&mut engine, 1.5);
    let (a, b) = (
        ctl("loop_start_position").get(),
        ctl("loop_end_position").get(),
    );
    let now = ctl("playposition").get() * track.duration;
    assert!(now >= a - 0.01 && now <= b + 0.01, "{a} <= {now} <= {b}");
    assert!((b - a - track.beat_length()).abs() < 1e-6);

    // Fader down: silence.
    ctl("volume").set(0.0);
    run(&mut engine, 0.05);
    assert!(run(&mut engine, 0.2) < 1e-3);
}

#[test]
fn loop_in_marks_a_loop_until_loop_out_closes_it() {
    let (reg, mut engine, mut input) = setup();
    let track = short_track(120.0, 20.0);
    load(&mut input, 0, track.clone());
    run(&mut engine, 0.02);
    let ctl = |k: &str| reg.get("[Channel1]", k).unwrap();
    ctl("play").set_bool(true);
    run(&mut engine, 0.6);
    let press = |k: &str, engine: &mut Engine| {
        ctl(k).set_bool(true);
        run(engine, 0.01);
        ctl(k).set_bool(false);
    };
    press("loop_in", &mut engine);
    assert!(ctl("loop_in_pending").get_bool());
    assert!(!ctl("loop_enabled").get_bool());
    // In on the nearest beat.
    let start = ctl("loop_start_position").get();
    let beats = (start - track.first_beat) / track.beat_length();
    assert!((beats - beats.round()).abs() < 1e-6, "{beats}");
    run(&mut engine, 1.0);
    press("loop_out", &mut engine);
    run(&mut engine, 0.01);
    assert!(!ctl("loop_in_pending").get_bool());
    assert!(ctl("loop_enabled").get_bool());
    let end = ctl("loop_end_position").get();
    assert!(
        (end - start - 2.0 * track.beat_length()).abs() < 1e-6,
        "{start}..{end}"
    );
    // The beat loop size is left alone.
    assert_eq!(ctl("beatloop_size").get(), 4.0);
}

#[test]
fn beat_loop_uses_the_nearest_quantize_point() {
    let (reg, mut engine, mut input) = setup();
    let track = short_track(120.0, 20.0);
    load(&mut input, 0, track.clone());
    run(&mut engine, 0.02);
    let ctl = |k: &str| reg.get("[Channel1]", k).unwrap();
    ctl("playposition").set(track.seconds_at(3.8) / track.duration);
    ctl("play").set_bool(true);
    run(&mut engine, 0.01);

    ctl("beatloop_1_activate").set_bool(true);
    ctl("beatloop_1_activate").set_bool(false);
    run(&mut engine, 0.01);

    let start = track.beat_at(ctl("loop_start_position").get());
    assert!((start - 4.0).abs() < 1e-6, "started on beat {start}");
    assert!(ctl("loop_enabled").get_bool());
}

#[test]
fn sync_matches_tempo_and_hotcues_catch_fast_presses() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(124.0, 10.0));
    load(&mut input, 1, short_track(128.0, 10.0));
    run(&mut engine, 0.02);
    let hc = reg.get("[Channel1]", "hotcue_1_activate").unwrap();
    hc.set_bool(true);
    hc.set_bool(false);
    run(&mut engine, 0.02);
    assert!(reg
        .get("[Channel1]", "hotcue_1_enabled")
        .unwrap()
        .get_bool());
    assert_eq!(reg.get("[Channel1]", "hotcue_1_status").unwrap().get(), 1.0);
    assert_eq!(reg.get("[Channel1]", "hotcue_focus").unwrap().get(), 1.0);
    reg.get("[Channel2]", "sync_enabled")
        .unwrap()
        .set_bool(true);
    run(&mut engine, 0.02);
    let bpm2 = reg.get("[Channel2]", "bpm").unwrap().get();
    assert!((bpm2 - 124.0).abs() < 0.01, "{bpm2}");

    // Playing together, the beats line up.
    for d in ["[Channel1]", "[Channel2]"] {
        reg.get(d, "play").unwrap().set_bool(true);
    }
    run(&mut engine, 1.3);
    let phase = |deck: usize| {
        let d = &engine.decks[deck];
        let t = d.track.as_ref().unwrap();
        ((d.seconds() - t.first_beat) / t.beat_length()).rem_euclid(1.0)
    };
    let diff = (phase(0) - phase(1)).rem_euclid(1.0);
    assert!(diff.min(1.0 - diff) < 0.01, "{} vs {}", phase(0), phase(1));
}

#[test]
fn synced_decks_follow_the_midi_clock_in_on_its_bars() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(128.0, 30.0));
    run(&mut engine, 0.02);
    reg.get("[Master]", "sync_leader_source").unwrap().set(2.0);
    reg.get("[Channel1]", "play").unwrap().set_bool(true);
    // A drum machine at 132 BPM, started at time 0, one buffer at a
    // time: its beat as the last buffer was heard.
    let clock = engine.clock_in();
    let mut t = 0.0;
    let tick = |engine: &mut Engine, t: f64| {
        clock.publish(crate::clock_in::Reading {
            at: crate::midi_clock::Snapshot {
                heard_at: engine.link.heard_at as f64,
                beat: 2.7 + t * 132.0 / 60.0,
                tempo: 132.0,
            },
            running: true,
        });
        run(engine, 512.0 / SR);
    };
    for _ in 0..20 {
        tick(&mut engine, t);
        t += 512.0 / SR;
    }
    reg.get("[Channel1]", "sync_enabled")
        .unwrap()
        .set_bool(true);
    for _ in 0..(3.0 * SR / 512.0) as usize {
        tick(&mut engine, t);
        t += 512.0 / SR;
    }
    let bpm = reg.get("[Channel1]", "bpm").unwrap().get();
    assert!((bpm - 132.0).abs() < 0.01, "{bpm}");
    // On the drum machine's beat of the bar, not just its beat.
    let d = &engine.decks[0];
    let beat = d.track.as_ref().unwrap().beat_at(d.seconds());
    let theirs = 2.7 + t * 132.0 / 60.0;
    let off = bar_error(theirs, beat).abs();
    assert!(off < 0.06, "deck {beat}, clock {theirs}");
    // No deck leads: the MASTER badges are off.
    assert_eq!(reg.get("[Channel1]", "sync_leader").unwrap().get(), 0.0);
}

#[test]
fn link_stops_leading_while_the_decks_follow_it() {
    let (reg, mut engine, _input) = setup();
    reg.get("[Master]", "sync_leader_source").unwrap().set(1.0);
    // Link off: nothing outside to follow, so the decks lead as usual.
    assert!(engine.external_leader(LeaderSource::Link, None).is_none());
    let m = Moment {
        tempo: 140.0,
        beat: 9.5,
        just_enabled: false,
    };
    let l = engine.external_leader(LeaderSource::Link, Some(m)).unwrap();
    assert_eq!((l.bpm, l.beat, l.bars, l.deck), (140.0, 9.5, true, None));
    assert!(engine
        .external_leader(LeaderSource::Deck, Some(m))
        .is_none());
    run(&mut engine, 0.01);
}

#[test]
fn sync_matches_double_tempo_when_closer() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(80.0, 10.0));
    load(&mut input, 1, short_track(153.0, 10.0));
    run(&mut engine, 0.02);
    reg.get("[Channel2]", "sync_enabled")
        .unwrap()
        .set_bool(true);
    run(&mut engine, 0.02);
    let bpm2 = reg.get("[Channel2]", "bpm").unwrap().get();
    assert!((bpm2 - 160.0).abs() < 0.01, "{bpm2}");
}

/// How far apart the two decks' beats are, in beats (0 to 0.5).
fn phase_gap(engine: &Engine) -> f64 {
    let beat = |i: usize| {
        let d = &engine.decks[i];
        d.track.as_ref().unwrap().beat_at(d.seconds())
    };
    phase_error(beat(0), beat(1)).abs()
}

fn press(reg: &ControlRegistry, group: &str, key: &str) {
    let c = reg.get(group, key).unwrap();
    c.set_bool(true);
    c.set_bool(false);
}

#[test]
fn a_deck_synced_while_stopped_starts_in_phase() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(124.0, 30.0));
    load(&mut input, 1, short_track(128.0, 30.0));
    run(&mut engine, 0.02);
    let c = |d: &str, k: &str| reg.get(d, k).unwrap();
    c("[Channel1]", "play").set_bool(true);
    run(&mut engine, 1.0);
    c("[Channel2]", "sync_enabled").set_bool(true);
    run(&mut engine, 0.79);
    c("[Channel2]", "play").set_bool(true);
    run(&mut engine, 0.05);
    assert!(phase_gap(&engine) < 0.01, "{}", phase_gap(&engine));
    assert!((c("[Channel2]", "bpm").get() - 124.0).abs() < 0.01);
}

#[test]
fn play_starts_an_unsynced_deck_where_it_was_paused() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(124.0, 30.0));
    load(&mut input, 1, short_track(124.0, 30.0));
    run(&mut engine, 0.02);
    let c = |d: &str, k: &str| reg.get(d, k).unwrap();
    c("[Channel1]", "play").set_bool(true);
    run(&mut engine, 1.13);
    // Paused off the beat, with quantize on (as by default) at any size.
    for size in [1.0, 4.0] {
        c("[Channel2]", "quantize_beats").set(size);
        c("[Channel2]", "playposition").set(0.4);
        run(&mut engine, 0.02);
        let paused = engine.decks[1].seconds();
        c("[Channel2]", "play").set_bool(true);
        run(&mut engine, 0.01);
        let moved = engine.decks[1].seconds() - paused;
        // Only as far as it played in that buffer.
        assert!((0.0..0.03).contains(&moved), "size {size}: moved {moved}");
        c("[Channel2]", "play").set_bool(false);
        run(&mut engine, 0.02);
    }
}

#[test]
fn a_freshly_loaded_deck_starts_at_the_start() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(124.0, 30.0));
    run(&mut engine, 0.02);
    reg.get("[Channel1]", "play").unwrap().set_bool(true);
    run(&mut engine, 2.37);
    load(&mut input, 1, short_track(124.0, 30.0));
    run(&mut engine, 0.02);
    let parked = engine.decks[1].seconds();
    reg.get("[Channel2]", "quantize_beats").unwrap().set(4.0);
    reg.get("[Channel2]", "play").unwrap().set_bool(true);
    run(&mut engine, 0.01);
    let moved = engine.decks[1].seconds() - parked;
    assert!((0.0..0.03).contains(&moved), "moved {moved}");
}

#[test]
fn a_synced_deck_starts_in_phase_within_the_beat() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(124.0, 30.0));
    load(&mut input, 1, short_track(124.0, 30.0));
    run(&mut engine, 0.02);
    let c = |d: &str, k: &str| reg.get(d, k).unwrap();
    c("[Channel1]", "play").set_bool(true);
    c("[Channel2]", "sync_enabled").set_bool(true);
    // A bar, which used to move a start by up to two beats.
    c("[Channel2]", "quantize_beats").set(4.0);
    run(&mut engine, 2.6);
    let track = engine.decks[1].track.clone().unwrap();
    // Two and a third beats off the other deck within the bar.
    let theirs = track.beat_at(engine.decks[0].seconds() + 0.05);
    let paused = track.seconds_at(theirs + 2.3 + 8.0);
    c("[Channel2]", "playposition").set(paused / track.duration);
    run(&mut engine, 0.02);
    let paused = engine.decks[1].seconds();
    c("[Channel2]", "play").set_bool(true);
    run(&mut engine, 0.01);
    assert!(phase_gap(&engine) < 0.01, "{}", phase_gap(&engine));
    let beats = (track.beat_at(engine.decks[1].seconds()) - track.beat_at(paused)).abs();
    assert!(beats <= 0.55, "moved {beats} beats");
}

/// How far apart the two decks are within `step` beats, 0 when lined up.
fn step_gap(engine: &Engine, step: f64) -> f64 {
    let beat = |i: usize| {
        let d = &engine.decks[i];
        d.track.as_ref().unwrap().beat_at(d.seconds())
    };
    step * phase_error(beat(0) / step, beat(1) / step).abs()
}

#[test]
fn quantize_size_sets_how_a_jump_lines_up() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(124.0, 30.0));
    load(&mut input, 1, short_track(124.0, 30.0));
    run(&mut engine, 0.02);
    let c = |d: &str, k: &str| reg.get(d, k).unwrap();
    c("[Channel1]", "play").set_bool(true);
    c("[Channel2]", "play").set_bool(true);
    // A bar: a click on the overview lands on the same beat of the bar.
    c("[Channel2]", "quantize_beats").set(4.0);
    run(&mut engine, 2.6);
    c("[Channel2]", "playposition").set(0.37);
    run(&mut engine, 0.02);
    assert!(step_gap(&engine, 4.0) < 0.01, "{}", step_gap(&engine, 4.0));

    // Half a beat: in step on the half beat, not on the beat.
    c("[Channel2]", "quantize_beats").set(0.5);
    c("[Channel2]", "playposition").set(0.3);
    run(&mut engine, 0.02);
    assert!(step_gap(&engine, 0.5) < 0.01, "{}", step_gap(&engine, 0.5));
}

#[test]
fn cue_on_a_paused_deck_is_set_on_the_beat() {
    let (reg, mut engine, mut input) = setup();
    let track = short_track(120.0, 30.0);
    load(&mut input, 0, track.clone());
    run(&mut engine, 0.02);
    let c = |k: &str| reg.get("[Channel1]", k).unwrap();
    // Paused just past beat 6 with quantize on (as by default): the cue
    // point and the deck go to beat 6.
    c("playposition").set(track.seconds_at(6.3) / track.duration);
    run(&mut engine, 0.02);
    press(&reg, "[Channel1]", "cue_default");
    run(&mut engine, 0.02);
    assert!((track.beat_at(c("cue_point").get()) - 6.0).abs() < 1e-3);
    assert!((track.beat_at(engine.decks[0].seconds()) - 6.0).abs() < 1e-3);
    // CUE PLAY too, from just before beat 9.
    c("playposition").set(track.seconds_at(8.8) / track.duration);
    run(&mut engine, 0.02);
    c("cue_play").set_bool(true);
    run(&mut engine, 0.01);
    assert!((track.beat_at(c("cue_point").get()) - 9.0).abs() < 1e-3);
    c("cue_play").set_bool(false);
    run(&mut engine, 0.02);
    c("play").set_bool(false);
    run(&mut engine, 0.02);
    // Quantize off: where the deck is.
    c("quantize").set_bool(false);
    c("playposition").set(track.seconds_at(4.3) / track.duration);
    run(&mut engine, 0.02);
    press(&reg, "[Channel1]", "cue_default");
    run(&mut engine, 0.02);
    assert!((track.beat_at(c("cue_point").get()) - 4.3).abs() < 0.02);
}

#[test]
fn a_hot_cue_is_set_on_the_quantize_step() {
    let (reg, mut engine, mut input) = setup();
    let track = short_track(120.0, 30.0);
    load(&mut input, 0, track.clone());
    run(&mut engine, 0.02);
    let c = |k: &str| reg.get("[Channel1]", k).unwrap();
    let beat_at = |k: &str| track.beat_at(c(k).get());
    // A quarter beat in from beat 2 snaps to the quarter.
    c("quantize_beats").set(0.25);
    c("playposition").set(track.seconds_at(2.27) / track.duration);
    run(&mut engine, 0.02);
    press(&reg, "[Channel1]", "hotcue_1_activate");
    run(&mut engine, 0.02);
    assert!((beat_at("hotcue_1_position") - 2.25).abs() < 1e-3);
    // Quantize off: where it was pressed.
    c("quantize").set_bool(false);
    press(&reg, "[Channel1]", "hotcue_2_activate");
    run(&mut engine, 0.02);
    assert!((beat_at("hotcue_2_position") - 2.27).abs() < 0.02);
}

#[test]
fn a_synced_hot_cue_waits_for_the_upcoming_quantize_point() {
    let (reg, mut engine, mut input) = setup();
    let leader = short_track(120.0, 30.0);
    let follower = short_track(120.0, 30.0);
    load(&mut input, 0, leader.clone());
    load(&mut input, 1, follower.clone());
    run(&mut engine, 0.02);
    let c = |d: &str, k: &str| reg.get(d, k).unwrap();

    // The leader is in the second half of its beat, so the upcoming beat
    // is nearer than the one behind it.
    c("[Channel1]", "playposition").set(leader.seconds_at(3.75) / leader.duration);
    c("[Channel1]", "play").set_bool(true);
    c("[Channel2]", "sync_enabled").set_bool(true);
    c("[Channel2]", "hotcue_1_position").set(follower.seconds_at(8.0));
    c("[Channel2]", "hotcue_1_enabled").set_bool(true);
    c("[Channel2]", "hotcue_1_type").set(HOTCUE_CUE);
    run(&mut engine, 0.01);
    let parked = engine.decks[1].seconds();

    press(&reg, "[Channel2]", "hotcue_1_activate");
    run(&mut engine, 0.01);
    let pending = engine.decks[1]
        .pending_hotcue
        .expect("hot cue should wait for the upcoming beat");
    assert!(pending.at > engine.clock);
    assert!(!c("[Channel2]", "play").get_bool());
    assert!((engine.decks[1].seconds() - parked).abs() < 1e-9);

    run(&mut engine, 0.3);
    assert!(engine.decks[1].pending_hotcue.is_none());
    assert!(c("[Channel2]", "play").get_bool());
    assert!(phase_gap(&engine) < 0.03, "{}", phase_gap(&engine));
}

#[test]
fn a_synced_saved_loop_waits_for_the_upcoming_quantize_point() {
    let (reg, mut engine, mut input) = setup();
    let leader = short_track(120.0, 30.0);
    let follower = short_track(120.0, 30.0);
    load(&mut input, 0, leader.clone());
    load(&mut input, 1, follower.clone());
    run(&mut engine, 0.02);
    let c = |d: &str, k: &str| reg.get(d, k).unwrap();
    let (start, end) = (follower.seconds_at(8.0), follower.seconds_at(12.0));

    c("[Channel1]", "playposition").set(leader.seconds_at(3.75) / leader.duration);
    c("[Channel1]", "play").set_bool(true);
    c("[Channel2]", "sync_enabled").set_bool(true);
    c("[Channel2]", "hotcue_1_position").set(start);
    c("[Channel2]", "hotcue_1_endposition").set(end);
    c("[Channel2]", "hotcue_1_enabled").set_bool(true);
    c("[Channel2]", "hotcue_1_type").set(HOTCUE_LOOP);
    run(&mut engine, 0.01);
    let parked = engine.decks[1].seconds();

    press(&reg, "[Channel2]", "hotcue_1_activate");
    run(&mut engine, 0.01);
    let pending = engine.decks[1]
        .pending_hotcue
        .expect("saved loop should wait for the upcoming beat");
    assert_eq!(pending.launch.end, Some(end));
    assert!(!c("[Channel2]", "loop_enabled").get_bool());
    assert!(!c("[Channel2]", "play").get_bool());
    assert!((engine.decks[1].seconds() - parked).abs() < 1e-9);

    run(&mut engine, 0.3);
    assert!(engine.decks[1].pending_hotcue.is_none());
    assert!(c("[Channel2]", "loop_enabled").get_bool());
    assert!(c("[Channel2]", "play").get_bool());
    assert_eq!(
        (engine.decks[1].loop_start, engine.decks[1].loop_end),
        (start, end)
    );
    assert!(phase_gap(&engine) < 0.03, "{}", phase_gap(&engine));
}

#[test]
fn a_playing_deck_runs_on_while_its_hot_cue_waits() {
    let (reg, mut engine, mut input) = setup();
    let leader = short_track(120.0, 30.0);
    let follower = short_track(120.0, 30.0);
    load(&mut input, 0, leader.clone());
    load(&mut input, 1, follower.clone());
    run(&mut engine, 0.02);
    let c = |d: &str, k: &str| reg.get(d, k).unwrap();

    for d in ["[Channel1]", "[Channel2]"] {
        c(d, "play").set_bool(true);
    }
    c("[Channel2]", "sync_enabled").set_bool(true);
    c("[Channel2]", "hotcue_1_position").set(follower.seconds_at(8.0));
    c("[Channel2]", "hotcue_1_enabled").set_bool(true);
    c("[Channel2]", "hotcue_1_type").set(HOTCUE_CUE);
    run(&mut engine, 0.37);
    let before = engine.decks[1].seconds();

    press(&reg, "[Channel2]", "hotcue_1_activate");
    run(&mut engine, 0.01);
    let after = engine.decks[1].seconds();
    assert!(
        engine.decks[1].pending_hotcue.is_some(),
        "leader beat {}, follower beat {}, following {}",
        leader.beat_at(engine.decks[0].seconds()),
        follower.beat_at(after),
        engine.decks[1].following
    );
    assert!((0.0..0.03).contains(&(after - before)), "{before}..{after}");
    assert!((after - follower.seconds_at(8.0)).abs() > 0.5);

    run(&mut engine, 0.3);
    assert!(engine.decks[1].pending_hotcue.is_none());
    assert!(phase_gap(&engine) < 0.03, "{}", phase_gap(&engine));
}

#[test]
fn pausing_or_cue_cancels_a_waiting_hot_cue() {
    for control in ["play", "cue_default"] {
        let (reg, mut engine, mut input) = setup();
        let leader = short_track(120.0, 30.0);
        let follower = short_track(120.0, 30.0);
        load(&mut input, 0, leader.clone());
        load(&mut input, 1, follower.clone());
        run(&mut engine, 0.02);
        let c = |d: &str, k: &str| reg.get(d, k).unwrap();

        for d in ["[Channel1]", "[Channel2]"] {
            c(d, "play").set_bool(true);
        }
        c("[Channel2]", "sync_enabled").set_bool(true);
        c("[Channel2]", "hotcue_1_position").set(follower.seconds_at(8.0));
        c("[Channel2]", "hotcue_1_enabled").set_bool(true);
        c("[Channel2]", "hotcue_1_type").set(HOTCUE_CUE);
        run(&mut engine, 0.37);

        press(&reg, "[Channel2]", "hotcue_1_activate");
        run(&mut engine, 0.01);
        assert!(engine.decks[1].pending_hotcue.is_some(), "{control}");

        // Pause, or CUE on a playing deck (which stops it at the cue).
        if control == "play" {
            c("[Channel2]", "play").set_bool(false);
        } else {
            press(&reg, "[Channel2]", "cue_default");
        }
        run(&mut engine, 0.3);
        assert!(engine.decks[1].pending_hotcue.is_none(), "{control}");
        assert!(!c("[Channel2]", "play").get_bool(), "{control}");
        let beat = follower.beat_at(engine.decks[1].seconds());
        assert!((beat - 8.0).abs() > 0.5, "{control} launched: beat {beat}");
    }
}

/// A controller's delete is pressed and let go between two blocks; it
/// still deletes.
#[test]
fn a_quick_hot_cue_delete_counts() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(120.0, 30.0));
    run(&mut engine, 0.02);
    let c = |k: &str| reg.get("[Channel1]", k).unwrap();
    press(&reg, "[Channel1]", "hotcue_1_activate");
    run(&mut engine, 0.02);
    assert!(c("hotcue_1_enabled").get_bool());
    press(&reg, "[Channel1]", "hotcue_1_clear");
    run(&mut engine, 0.02);
    assert!(!c("hotcue_1_enabled").get_bool());
}

#[test]
fn a_pinned_leader_stays_leader_until_unpinned() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(124.0, 30.0));
    load(&mut input, 1, short_track(128.0, 30.0));
    run(&mut engine, 0.02);
    let c = |d: &str, k: &str| reg.get(d, k).unwrap();
    c("[Channel1]", "play").set_bool(true);
    run(&mut engine, 0.2);
    for d in ["[Channel1]", "[Channel2]"] {
        c(d, "play").set_bool(true);
        c(d, "sync_enabled").set_bool(true);
    }
    run(&mut engine, 0.2);
    // Deck 1 started first, so it leads.
    assert_eq!(c("[Channel1]", "sync_leader").get(), 1.0);
    assert_eq!(c("[Channel2]", "sync_leader").get(), 0.0);

    c("[Channel2]", "sync_leader").set(2.0);
    run(&mut engine, 0.2);
    assert_eq!(engine.sync_leader, Some(1));
    assert_eq!(c("[Channel1]", "sync_leader").get(), 0.0);
    // Deck 1 now follows, at the tempo they were both playing.
    assert!((c("[Channel1]", "bpm").get() - c("[Channel2]", "bpm").get()).abs() < 0.01);
    assert!(engine.decks[0].following && !engine.decks[1].following);
    // Still leading when it stops.
    c("[Channel2]", "play").set_bool(false);
    run(&mut engine, 0.2);
    assert_eq!(engine.sync_leader, Some(1));
    assert_eq!(c("[Channel2]", "sync_leader").get(), 2.0);

    c("[Channel2]", "sync_leader").set(0.0);
    run(&mut engine, 0.2);
    assert_eq!(engine.sync_leader, Some(0));
    assert_eq!(c("[Channel1]", "sync_leader").get(), 1.0);
}

/// Two decks with tracks and nothing playing, for the master rules
/// below: the deck synced decks follow, and the master deck Link and
/// MIDI clock follow, which are the same deck.
fn master_rules_setup() -> (Arc<ControlRegistry>, Engine, EngineInput) {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(124.0, 30.0));
    load(&mut input, 1, short_track(128.0, 30.0));
    run(&mut engine, 0.02);
    (reg, engine, input)
}

fn master_deck(reg: &ControlRegistry) -> f64 {
    reg.get("[Link]", "master_deck").unwrap().get()
}

#[test]
fn master_rule_the_one_deck_playing_is_master() {
    let (reg, mut engine, _input) = master_rules_setup();
    let c = |d: &str, k: &str| reg.get(d, k).unwrap();
    c("[Channel2]", "play").set_bool(true);
    run(&mut engine, 0.2);
    assert_eq!(master_deck(&reg), 2.0);
    // SYNC on the other deck, stopped: it waits at the playing deck's
    // tempo, which stays master.
    c("[Channel1]", "sync_enabled").set_bool(true);
    run(&mut engine, 0.2);
    assert_eq!(engine.sync_leader, Some(1));
    assert_eq!(master_deck(&reg), 2.0);
    assert!((c("[Channel1]", "bpm").get() - 128.0).abs() < 0.01);
    // And locks to it once it plays.
    c("[Channel1]", "play").set_bool(true);
    run(&mut engine, 0.2);
    assert_eq!(engine.sync_leader, Some(1));
    assert_eq!(master_deck(&reg), 2.0);
    assert!(engine.decks[0].following);
}

#[test]
fn master_rule_sync_on_one_of_two_playing_decks_makes_the_other_master() {
    // Either deck may have started first.
    for (first, pressed) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
        let (reg, mut engine, _input) = master_rules_setup();
        let ch = |d: usize, k: &str| reg.get(&format!("[Channel{}]", d + 1), k).unwrap();
        ch(first, "play").set_bool(true);
        run(&mut engine, 0.2);
        ch(1 - first, "play").set_bool(true);
        run(&mut engine, 0.2);
        ch(pressed, "sync_enabled").set_bool(true);
        run(&mut engine, 0.2);
        let other = 1 - pressed;
        let case = format!("first {first}, pressed {pressed}");
        assert_eq!(engine.sync_leader, Some(other), "{case}");
        assert_eq!(master_deck(&reg), other as f64 + 1.0, "{case}");
        assert!(engine.decks[pressed].following, "{case}");
        assert!(!engine.decks[other].following, "{case}");
        let bpm = |d: usize| ch(d, "bpm").get();
        assert!((bpm(pressed) - bpm(other)).abs() < 0.01, "{case}");
    }
}

#[test]
fn master_rule_sync_with_nothing_playing_makes_the_other_master() {
    for pressed in [0, 1] {
        let (reg, mut engine, _input) = master_rules_setup();
        let ch = |d: usize, k: &str| reg.get(&format!("[Channel{}]", d + 1), k).unwrap();
        ch(pressed, "sync_enabled").set_bool(true);
        run(&mut engine, 0.2);
        let other = 1 - pressed;
        assert_eq!(engine.sync_leader, Some(other), "pressed {pressed}");
        // The synced deck takes the other's tempo, waiting.
        assert!((ch(pressed, "bpm").get() - ch(other, "bpm").get()).abs() < 0.01);
        // Starting the master keeps it master, and the synced deck
        // follows it when it starts too.
        ch(other, "play").set_bool(true);
        run(&mut engine, 0.2);
        ch(pressed, "play").set_bool(true);
        run(&mut engine, 0.2);
        assert_eq!(engine.sync_leader, Some(other), "pressed {pressed}");
        assert_eq!(master_deck(&reg), other as f64 + 1.0, "pressed {pressed}");
        assert!(engine.decks[pressed].following, "pressed {pressed}");
    }
}

#[test]
fn master_rule_master_hands_over_when_it_stops() {
    let (reg, mut engine, mut input) = master_rules_setup();
    let c = |d: &str, k: &str| reg.get(d, k).unwrap();
    c("[Channel1]", "play").set_bool(true);
    run(&mut engine, 0.2);
    c("[Channel2]", "sync_enabled").set_bool(true);
    c("[Channel2]", "play").set_bool(true);
    run(&mut engine, 0.2);
    assert_eq!(engine.sync_leader, Some(0));
    assert_eq!(master_deck(&reg), 1.0);
    let bpm = c("[Channel2]", "bpm").get();
    // The master stops: the deck still playing takes over, at the tempo
    // it was playing.
    c("[Channel1]", "play").set_bool(false);
    run(&mut engine, 0.2);
    assert_eq!(engine.sync_leader, Some(1));
    assert_eq!(master_deck(&reg), 2.0);
    assert!((c("[Channel2]", "bpm").get() - bpm).abs() < 0.01);
    // A new track on the stopped deck doesn't move it, and the
    // new track waits at the master's tempo once synced.
    load(&mut input, 0, short_track(132.0, 30.0));
    run(&mut engine, 0.2);
    assert_eq!(engine.sync_leader, Some(1));
    assert_eq!(master_deck(&reg), 2.0);
    assert!((c("[Channel2]", "bpm").get() - bpm).abs() < 0.01);
    c("[Channel1]", "sync_enabled").set_bool(true);
    c("[Channel1]", "play").set_bool(true);
    run(&mut engine, 0.2);
    assert_eq!(engine.sync_leader, Some(1));
    assert_eq!(master_deck(&reg), 2.0);
    assert!((c("[Channel1]", "bpm").get() - bpm).abs() < 0.01);
    assert!(engine.decks[0].following);
}

#[test]
fn a_hot_cue_on_a_paused_deck_plays_from_it() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(120.0, 20.0));
    run(&mut engine, 0.01);
    let ctl = |k: &str| reg.get("[Channel1]", k).unwrap();
    ctl("hotcue_2_position").set(6.0);
    ctl("hotcue_2_enabled").set_bool(true);
    ctl("hotcue_2_type").set(1.0);
    assert!(!ctl("play").get_bool());
    ctl("hotcue_2_activate").set_bool(true);
    run(&mut engine, 0.01);
    ctl("hotcue_2_activate").set_bool(false);
    run(&mut engine, 0.3);
    assert!(ctl("play").get_bool(), "still paused");
    let at = ctl("playposition").get() * 20.0;
    assert!(at > 6.1 && at < 6.5, "{at}");
    // An empty pad on a paused deck only sets a cue.
    ctl("play").set_bool(false);
    run(&mut engine, 0.01);
    ctl("hotcue_5_activate").set_bool(true);
    run(&mut engine, 0.01);
    ctl("hotcue_5_activate").set_bool(false);
    run(&mut engine, 0.01);
    assert!(ctl("hotcue_5_enabled").get_bool());
    assert!(!ctl("play").get_bool());
}

#[test]
fn a_hot_cue_on_a_synced_deck_lands_in_phase() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(124.0, 30.0));
    load(&mut input, 1, short_track(128.0, 30.0));
    run(&mut engine, 0.02);
    for d in ["[Channel1]", "[Channel2]"] {
        reg.get(d, "play").unwrap().set_bool(true);
    }
    reg.get("[Channel2]", "sync_enabled")
        .unwrap()
        .set_bool(true);
    run(&mut engine, 0.5);
    reg.get("[Channel2]", "quantize").unwrap().set_bool(false);
    press(&reg, "[Channel2]", "hotcue_3_activate");
    run(&mut engine, 1.33);
    press(&reg, "[Channel2]", "hotcue_3_activate");
    run(&mut engine, 0.3);
    assert!(phase_gap(&engine) < 0.01, "{}", phase_gap(&engine));
}

#[test]
fn tempo_range_requests_preserve_speed_and_only_change_the_selected_deck() {
    let (reg, mut engine, _input) = setup();
    let c = |k: &str| reg.get("[Channel1]", k).unwrap();
    let ranges = [0.04, 0.06, 0.08, 0.10, 0.16, 0.24, 0.50, 1.0];
    for dir in [-1.0, 1.0] {
        c("rate_dir").set(dir);
        for old in ranges {
            for new in ranges {
                for rate in [-1.0, -0.25, 0.0, 0.25, 1.0] {
                    c("rateRange").set(old);
                    c("rate").set(rate);
                    let speed = 1.0 + (rate * old).clamp(-new, new) * dir;
                    c("rate_range_set").set(new);
                    // Only the audio thread applies the request.
                    assert_eq!(c("rateRange").get(), old);
                    engine.process(&mut [0.0; 128], 2);
                    assert_eq!(c("rateRange").get(), new);
                    assert!((engine.decks[0].speed() - speed).abs() < 1e-12);
                    assert_eq!(c("rate_range_set").get(), 0.0);
                    assert_eq!(reg.get("[Channel2]", "rateRange").unwrap().get(), 0.08);
                }
            }
        }
    }
}

#[test]
fn tempo_range_requests_respect_locks_and_reject_invalid_values() {
    let (reg, mut engine, _input) = setup();
    let c = |k: &str| reg.get("[Channel1]", k).unwrap();
    c("rate").set(0.5);
    for locked in ["rate", "rateRange"] {
        c(locked).lock(true);
        c("rate_range_set").set(0.16);
        engine.process(&mut [0.0; 128], 2);
        assert_eq!(c("rateRange").get(), 0.08);
        assert_eq!(c("rate").get(), 0.5);
        c(locked).lock(false);
    }
    for value in [0.001, f64::NAN] {
        c("rate_range_set").set(value);
        engine.process(&mut [0.0; 128], 2);
        assert_eq!(c("rateRange").get(), 0.08);
        assert_eq!(c("rate").get(), 0.5);
    }
}

#[test]
fn tempo_range_on_a_synced_follower_does_not_move_the_leader() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(128.0, 30.0));
    load(&mut input, 1, short_track(120.0, 30.0));
    run(&mut engine, 0.02);
    let c = |d: &str, k: &str| reg.get(d, k).unwrap();
    c("[Channel1]", "sync_leader").set(2.0);
    for d in ["[Channel1]", "[Channel2]"] {
        c(d, "play").set_bool(true);
        c(d, "sync_enabled").set_bool(true);
    }
    run(&mut engine, 0.05);
    for range in [0.16, 0.04, 1.0, 0.08] {
        c("[Channel2]", "rate_range_set").set(range);
        run(&mut engine, 0.05);
        assert_eq!(c("[Channel2]", "rateRange").get(), range);
        for d in ["[Channel1]", "[Channel2]"] {
            assert!((c(d, "bpm").get() - 128.0).abs() < 0.01);
        }
    }
    // The leader's range also changes without changing the mix tempo.
    c("[Channel1]", "rate_range_set").set(0.16);
    run(&mut engine, 0.05);
    for d in ["[Channel1]", "[Channel2]"] {
        assert!((c(d, "bpm").get() - 128.0).abs() < 0.01);
    }
    // A real fader move still controls both decks after the rescale.
    c("[Channel2]", "rate").set(0.0);
    run(&mut engine, 0.05);
    assert!((c("[Channel1]", "bpm").get() - 120.0).abs() < 0.01);
}

#[test]
fn speed_shows_a_synced_deck_past_its_fader_range() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(90.0, 30.0));
    load(&mut input, 1, short_track(116.0, 30.0));
    run(&mut engine, 0.02);
    let c = |d: &str, k: &str| reg.get(d, k).unwrap();
    assert_eq!(c("[Channel2]", "speed").get(), 1.0);
    c("[Channel1]", "play").set_bool(true);
    run(&mut engine, 0.1);
    c("[Channel2]", "play").set_bool(true);
    c("[Channel2]", "sync_enabled").set_bool(true);
    run(&mut engine, 0.1);
    // 116 down to 90 is past the ±8% fader: it stops at its end, while
    // the deck plays at the leader's tempo and `speed` says so.
    assert_eq!(c("[Channel2]", "rate").get(), -1.0);
    let speed = c("[Channel2]", "speed").get();
    assert!((speed - 90.0 / 116.0).abs() < 1e-6, "{speed}");
    assert!((c("[Channel2]", "bpm").get() - 90.0).abs() < 0.01);
    assert_eq!(c("[Channel1]", "speed").get(), 1.0);
    // Unsynced, it follows the fader again.
    c("[Channel2]", "sync_enabled").set_bool(false);
    c("[Channel2]", "rate").set(0.5);
    run(&mut engine, 0.05);
    let speed = c("[Channel2]", "speed").get();
    assert!((speed - 1.04).abs() < 1e-9, "{speed}");
}

#[test]
fn either_fader_moves_both_synced_decks() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(124.0, 30.0));
    load(&mut input, 1, short_track(128.0, 30.0));
    run(&mut engine, 0.02);
    let c = |d: &str, k: &str| reg.get(d, k).unwrap();
    c("[Channel1]", "play").set_bool(true);
    run(&mut engine, 0.1);
    c("[Channel2]", "play").set_bool(true);
    for d in ["[Channel1]", "[Channel2]"] {
        c(d, "sync_enabled").set_bool(true);
    }
    run(&mut engine, 0.1);
    let bpm = |d: &str| c(d, "bpm").get();
    assert!(
        (bpm("[Channel2]") - 124.0).abs() < 0.01,
        "{}",
        bpm("[Channel2]")
    );
    // Deck 1 leads; its fader moves both.
    c("[Channel1]", "rate").set(0.5);
    run(&mut engine, 0.1);
    assert!(
        (bpm("[Channel1]") - 128.96).abs() < 0.01,
        "{}",
        bpm("[Channel1]")
    );
    assert!(
        (bpm("[Channel2]") - 128.96).abs() < 0.01,
        "{}",
        bpm("[Channel2]")
    );
    // So does the follower's.
    c("[Channel2]", "rate").set(0.0);
    run(&mut engine, 0.1);
    assert!(
        (bpm("[Channel1]") - 128.0).abs() < 0.01,
        "{}",
        bpm("[Channel1]")
    );
    assert!(
        (bpm("[Channel2]") - 128.0).abs() < 0.01,
        "{}",
        bpm("[Channel2]")
    );
}

#[test]
fn sync_goes_past_the_fader_range_and_halves() {
    for (leader, own, want) in [
        (120.0, 132.0, 120.0),
        (140.0, 70.0, 70.0),
        (80.0, 113.0, 80.0),
    ] {
        let (reg, mut engine, mut input) = setup();
        load(&mut input, 0, short_track(leader, 10.0));
        load(&mut input, 1, short_track(own, 10.0));
        run(&mut engine, 0.02);
        reg.get("[Channel2]", "sync_enabled")
            .unwrap()
            .set_bool(true);
        run(&mut engine, 0.05);
        let bpm = reg.get("[Channel2]", "bpm").unwrap().get();
        assert!((bpm - want).abs() < 0.01, "{leader} vs {own}: {bpm}");
    }
}

#[test]
fn sync_catches_up_drift_without_jumping() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(124.0, 30.0));
    load(&mut input, 1, short_track(128.0, 30.0));
    run(&mut engine, 0.02);
    for d in ["[Channel1]", "[Channel2]"] {
        reg.get(d, "play").unwrap().set_bool(true);
    }
    reg.get("[Channel2]", "sync_enabled")
        .unwrap()
        .set_bool(true);
    run(&mut engine, 0.5);
    assert!(phase_gap(&engine) < 0.01);
    // Something knocks deck 2 a fifth of a beat late.
    let beat = 60.0 / 128.0;
    let d = &mut engine.decks[1];
    d.pos -= 0.2 * beat * d.source_rate();
    assert!(phase_gap(&engine) > 0.19);
    let mut last = engine.decks[1].seconds();
    for _ in 0..(10.0 * SR / 512.0) as usize {
        run(&mut engine, 512.0 / SR);
        let now = engine.decks[1].seconds();
        let step = (now - last) / (512.0 / SR);
        assert!(step > 0.9 && step < 1.0 + SYNC_MAX_BEND, "{step}");
        last = now;
    }
    assert!(phase_gap(&engine) < 0.01, "{}", phase_gap(&engine));
}

#[test]
fn a_nudge_on_a_synced_deck_is_kept() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(124.0, 30.0));
    load(&mut input, 1, short_track(128.0, 30.0));
    run(&mut engine, 0.02);
    for d in ["[Channel1]", "[Channel2]"] {
        reg.get(d, "play").unwrap().set_bool(true);
    }
    reg.get("[Channel2]", "sync_enabled")
        .unwrap()
        .set_bool(true);
    run(&mut engine, 0.5);
    let bend = reg.get("[Channel2]", "rate_temp_up").unwrap();
    bend.set_bool(true);
    run(&mut engine, 1.0);
    bend.set_bool(false);
    run(&mut engine, 0.05);
    let nudged = phase_gap(&engine);
    assert!(nudged > 0.05, "{nudged}");
    run(&mut engine, 5.0);
    assert!(
        (phase_gap(&engine) - nudged).abs() < 0.01,
        "{} vs {nudged}",
        phase_gap(&engine)
    );
}

#[test]
fn a_saved_loop_plays_from_its_start() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(120.0, 10.0));
    run(&mut engine, 0.02);
    let c = |k: &str| reg.get("[Channel1]", k).unwrap();
    c("saved_loop_start").set(2.0);
    c("saved_loop_end").set(4.0);
    c("saved_loop_activate").set_bool(true);
    c("saved_loop_activate").set_bool(false);
    run(&mut engine, 0.02);
    let d = &engine.decks[0];
    assert!(c("loop_enabled").get_bool() && c("play").get_bool());
    assert_eq!((d.loop_start, d.loop_end), (2.0, 4.0));
    assert!(d.seconds() >= 2.0 && d.seconds() < 2.1, "{}", d.seconds());
}

#[test]
fn an_empty_hot_cue_saves_the_playing_loop() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(120.0, 10.0));
    run(&mut engine, 0.02);
    let c = |k: &str| reg.get("[Channel1]", k).unwrap();
    let press = |k: &str| {
        c(k).set_bool(true);
        c(k).set_bool(false);
    };
    c("play").set_bool(true);
    run(&mut engine, 0.5);
    press("beatloop_4_activate");
    run(&mut engine, 0.02);
    let (start, end) = (engine.decks[0].loop_start, engine.decks[0].loop_end);
    assert!(c("loop_enabled").get_bool() && end > start);

    press("hotcue_2_activate");
    run(&mut engine, 0.02);
    assert_eq!(c("hotcue_2_type").get(), HOTCUE_LOOP);
    assert_eq!(c("hotcue_2_position").get(), start);
    assert_eq!(c("hotcue_2_endposition").get(), end);
    // The loop goes on playing.
    assert!(c("loop_enabled").get_bool());

    // Later, the saved loop brings the loop back from elsewhere.
    press("reloop_toggle");
    run(&mut engine, 0.02);
    assert!(!c("loop_enabled").get_bool());
    press("hotcue_2_activate");
    run(&mut engine, 0.02);
    let d = &engine.decks[0];
    assert!(c("loop_enabled").get_bool());
    assert_eq!((d.loop_start, d.loop_end), (start, end));
    assert!(d.seconds() >= start && d.seconds() < end);
    // Pressing it again while it plays turns it off.
    press("hotcue_2_activate");
    run(&mut engine, 0.02);
    assert!(!c("loop_enabled").get_bool());

    // A plain cue set with no loop playing stays a cue.
    press("hotcue_3_activate");
    run(&mut engine, 0.02);
    assert_eq!(c("hotcue_3_type").get(), HOTCUE_CUE);
    assert_eq!(c("hotcue_3_endposition").get(), -1.0);

    // Saved loops come back with the track.
    let mut t = (*short_track(120.0, 10.0)).clone();
    t.info.hotcues = vec![Hotcue {
        number: 4,
        seconds: 2.0,
        name: String::new(),
        end: Some(4.0),
        color: None,
    }];
    load(&mut input, 0, Arc::new(t));
    run(&mut engine, 0.02);
    assert_eq!(c("hotcue_2_type").get(), 0.0);
    assert_eq!(c("hotcue_5_type").get(), HOTCUE_LOOP);
    assert_eq!(c("hotcue_5_endposition").get(), 4.0);
    press("hotcue_5_activate");
    run(&mut engine, 0.02);
    assert!(c("loop_enabled").get_bool());
}

/// Hot cues 9 to 16 (bank B) load with the track and play like 1 to 8.
#[test]
fn hot_cues_nine_to_sixteen() {
    let (reg, mut engine, mut input) = setup();
    let c = |k: &str| reg.get("[Channel1]", k).unwrap();
    let mut t = (*short_track(120.0, 10.0)).clone();
    t.info.hotcues = vec![Hotcue {
        number: 11,
        seconds: 6.0,
        name: "Vocal".into(),
        end: None,
        color: None,
    }];
    load(&mut input, 0, Arc::new(t));
    run(&mut engine, 0.02);
    assert!(c("hotcue_12_enabled").get_bool());
    assert_eq!(c("hotcue_12_position").get(), 6.0);
    assert_eq!(c("hotcue_page").get(), 0.0);
    c("hotcue_12_activate").set_bool(true);
    c("hotcue_12_activate").set_bool(false);
    run(&mut engine, 0.1);
    let at = engine.decks[0].seconds();
    assert!((6.0..6.5).contains(&at), "at {at}");
    // An empty pad in bank B sets its cue at the play position.
    c("hotcue_16_activate").set_bool(true);
    c("hotcue_16_activate").set_bool(false);
    run(&mut engine, 0.02);
    assert!(c("hotcue_16_enabled").get_bool());
}

#[test]
fn a_hot_cue_outside_the_loop_ends_it() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(120.0, 10.0));
    run(&mut engine, 0.02);
    let c = |k: &str| reg.get("[Channel1]", k).unwrap();
    let press = |k: &str| {
        c(k).set_bool(true);
        c(k).set_bool(false);
    };
    // A cue at 6 s, then a 4-beat loop near the start.
    c("hotcue_1_position").set(6.0);
    c("hotcue_1_enabled").set_bool(true);
    c("hotcue_1_type").set(HOTCUE_CUE);
    c("play").set_bool(true);
    run(&mut engine, 0.5);
    press("beatloop_4_activate");
    run(&mut engine, 0.02);
    assert!(c("loop_enabled").get_bool());

    // Jumping to the cue leaves the loop and plays on from the cue.
    press("hotcue_1_activate");
    run(&mut engine, 0.1);
    assert!(!c("loop_enabled").get_bool());
    let at = engine.decks[0].seconds();
    assert!((6.0..6.5).contains(&at), "at {at}");

    // A cue inside the loop keeps it.
    press("beatloop_4_activate");
    run(&mut engine, 0.02);
    let start = engine.decks[0].loop_start;
    c("hotcue_2_position").set(start + 0.1);
    c("hotcue_2_enabled").set_bool(true);
    c("hotcue_2_type").set(HOTCUE_CUE);
    press("hotcue_2_activate");
    run(&mut engine, 0.02);
    assert!(c("loop_enabled").get_bool());
}

#[test]
fn deleting_the_playing_loops_pad_ends_the_loop() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(120.0, 10.0));
    run(&mut engine, 0.02);
    let c = |k: &str| reg.get("[Channel1]", k).unwrap();
    let press = |k: &str| {
        c(k).set_bool(true);
        c(k).set_bool(false);
    };
    c("play").set_bool(true);
    run(&mut engine, 0.5);
    press("beatloop_4_activate");
    run(&mut engine, 0.02);
    press("hotcue_1_activate");
    run(&mut engine, 0.02);
    assert_eq!(c("hotcue_1_type").get(), HOTCUE_LOOP);

    // A second empty pad sets a cue: the loop is on pad 1 already.
    press("hotcue_2_activate");
    run(&mut engine, 0.02);
    assert_eq!(c("hotcue_2_type").get(), HOTCUE_CUE);
    assert!(c("loop_enabled").get_bool());

    // Deleting pad 1 ends its loop; pressing it again sets a cue.
    press("hotcue_1_clear");
    run(&mut engine, 0.02);
    assert!(!c("hotcue_1_enabled").get_bool());
    assert!(!c("loop_enabled").get_bool());
    press("hotcue_1_activate");
    run(&mut engine, 0.02);
    assert_eq!(c("hotcue_1_type").get(), HOTCUE_CUE);

    // Deleting a cue pad leaves a playing loop alone.
    press("beatloop_4_activate");
    run(&mut engine, 0.02);
    press("hotcue_2_clear");
    run(&mut engine, 0.02);
    assert!(c("loop_enabled").get_bool());
}

#[test]
fn loops_jumps_and_sync_follow_a_dynamic_grid() {
    use crate::beats::{BeatGrid, GridMarker};
    let (reg, mut engine, mut input) = setup();
    // 120 BPM for 8 beats, then 140 BPM.
    let mut t = (*short_track(120.0, 12.0)).clone();
    t.set_grid(BeatGrid::new(vec![
        GridMarker {
            seconds: 0.1,
            bpm: 120.0,
        },
        GridMarker {
            seconds: 4.1,
            bpm: 140.0,
        },
    ]));
    let dynamic = Arc::new(t);
    load(&mut input, 0, dynamic.clone());
    load(&mut input, 1, short_track(130.0, 12.0));
    run(&mut engine, 0.02);
    let ctl = |d: &str, k: &str| reg.get(d, k).unwrap();

    // A 4-beat jump from beat 6 lands two beats into the 140 section.
    ctl("[Channel1]", "playposition").set(dynamic.seconds_at(6.0) / dynamic.duration);
    run(&mut engine, 0.02);
    ctl("[Channel1]", "beatjump_4_forward").set_bool(true);
    run(&mut engine, 0.02);
    let now = ctl("[Channel1]", "playposition").get() * dynamic.duration;
    assert!((now - (4.1 + 2.0 * 60.0 / 140.0)).abs() < 1e-3, "{now}");
    assert!((ctl("[Channel1]", "bpm").get() - 140.0).abs() < 1e-6);

    // A 2-beat loop there is two beats at 140.
    ctl("[Channel1]", "beatloop_2_activate").set_bool(true);
    run(&mut engine, 0.02);
    let (a, b) = (
        ctl("[Channel1]", "loop_start_position").get(),
        ctl("[Channel1]", "loop_end_position").get(),
    );
    assert!((b - a - 2.0 * 60.0 / 140.0).abs() < 1e-6, "{a}..{b}");
    ctl("[Channel1]", "beatloop_2_activate").set_bool(false);
    ctl("[Channel1]", "reloop_toggle").set_bool(true);
    run(&mut engine, 0.02);

    // Deck 2 synced to it follows the tempo where deck 1 is.
    ctl("[Channel2]", "sync_enabled").set_bool(true);
    run(&mut engine, 0.02);
    assert!((ctl("[Channel2]", "bpm").get() - 140.0).abs() < 0.01);
    ctl("[Channel1]", "playposition").set(1.0 / dynamic.duration);
    run(&mut engine, 0.04);
    assert!((ctl("[Channel2]", "bpm").get() - 120.0).abs() < 0.01);

    // A grid edit goes back to the loader with where it was pressed.
    ctl("[Channel1]", "beats_section_add").set_bool(true);
    run(&mut engine, 0.02);
    let edits: Vec<_> = input
        .collect_garbage()
        .into_iter()
        .filter_map(|r| match r {
            Returned::GridEdit {
                deck,
                edit,
                seconds,
                ..
            } => Some((deck, edit, seconds)),
            _ => None,
        })
        .collect();
    assert_eq!(edits.len(), 1);
    assert_eq!((edits[0].0, edits[0].1), (0, GridEdit::AddSection));
    assert!((edits[0].2 - 1.0).abs() < 0.05);
}

#[test]
fn deck_bpm_tap_sets_the_tracks_tempo_and_reloop_exit_reloops() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(120.0, 20.0));
    run(&mut engine, 0.02);
    let ctl = |k: &str| reg.get("[Channel1]", k).unwrap();
    // Playing 25% fast: taps half a second apart are 120 BPM as heard,
    // 96 in the track.
    ctl("rateRange").set(0.5);
    ctl("rate").set(0.5);
    for _ in 0..4 {
        ctl("bpm_tap").set_bool(true);
        run(&mut engine, 0.02);
        ctl("bpm_tap").set_bool(false);
        run(&mut engine, 0.48);
    }
    let taps: Vec<_> = input
        .collect_garbage()
        .into_iter()
        .filter_map(|r| match r {
            Returned::GridEdit {
                edit: GridEdit::SetTempo(bpm),
                ..
            } => Some(bpm),
            _ => None,
        })
        .collect();
    // The third tap gives the tempo, rounded to a whole BPM; the fourth
    // agrees, so changes nothing.
    assert_eq!(taps, [96.0]);

    // A typed BPM sets the track's tempo as it is, once.
    ctl("beats_set_bpm").set(123.4);
    run(&mut engine, 0.02);
    run(&mut engine, 0.02);
    let typed: Vec<_> = input
        .collect_garbage()
        .into_iter()
        .filter_map(|r| match r {
            Returned::GridEdit {
                edit: GridEdit::SetTempo(bpm),
                ..
            } => Some(bpm),
            _ => None,
        })
        .collect();
    assert_eq!(typed, [123.4]);
    assert_eq!(ctl("beats_set_bpm").get(), 0.0);

    // reloop_exit is Mixxx's old name for reloop_toggle.
    ctl("beatloop_2_activate").set_bool(true);
    run(&mut engine, 0.02);
    ctl("beatloop_2_activate").set_bool(false);
    assert!(ctl("loop_enabled").get_bool());
    reg.get("[Channel1]", "reloop_exit").unwrap().set_bool(true);
    run(&mut engine, 0.02);
    assert!(!ctl("loop_enabled").get_bool());
}

#[test]
fn stops_at_track_end() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(120.0, 2.0));
    run(&mut engine, 0.01);
    reg.get("[Channel1]", "play").unwrap().set_bool(true);
    run(&mut engine, 2.5);
    assert!(!reg.get("[Channel1]", "play").unwrap().get_bool());
    assert!((reg.get("[Channel1]", "playposition").unwrap().get() - 1.0).abs() < 1e-6);
    input.collect_garbage();
}

/// Plays deck 1 for a while with `configure` applied, returning the output.
fn render(track: &Arc<Track>, configure: impl Fn(&ControlRegistry)) -> Vec<f32> {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, track.clone());
    // Loading resets the deck's effects and EQ, so configure after it.
    run(&mut engine, 0.01);
    configure(&reg);
    // Let gain ramps settle before the music starts, so a bypassed
    // effect leaves the output bit-identical.
    run(&mut engine, 0.01);
    reg.get("[Channel1]", "play").unwrap().set_bool(true);
    record(&mut engine, 1.5)
}

#[test]
fn the_metronome_clicks_on_each_beat_of_the_grid() {
    let mut t = (*short_track(120.0, 4.0)).clone();
    t.set_grid(BeatGrid::constant(120.0, 0.1));
    let track = Arc::new(t);
    let dry = render(&track, |_| {});
    let wet = render(&track, |reg| {
        reg.get("[Channel1]", "metronome").unwrap().set_bool(true);
    });
    // Where the click starts after a quiet spell, in seconds.
    let mut clicks = Vec::new();
    let mut quiet = usize::MAX;
    for (f, (w, d)) in wet.chunks(2).zip(dry.chunks(2)).enumerate() {
        if (w[0] - d[0]).abs() > 0.05 {
            if quiet > (0.1 * SR) as usize {
                clicks.push(f as f64 / SR);
            }
            quiet = 0;
        } else {
            quiet = quiet.saturating_add(1);
        }
    }
    // The deck starts at the first beat, 0.1 s into the track.
    assert_eq!(clicks.len(), 4, "{clicks:?}");
    for (k, at) in clicks.iter().enumerate() {
        let beat = 0.5 * k as f64;
        assert!(
            (at - beat).abs() < 0.015,
            "click {k} at {at}, beat at {beat}"
        );
    }
}

fn rms_difference(a: &[f32], b: &[f32]) -> f32 {
    let e: f32 = a.iter().zip(b).map(|(x, y)| (x - y) * (x - y)).sum();
    (e / a.len() as f32).sqrt()
}

#[test]
fn every_effect_changes_the_deck_and_bypasses_when_off() {
    let track = short_track(124.0, 4.0);
    let dry = render(&track, |_| {});
    for (k, name) in AVAILABLE_EFFECTS.iter().enumerate() {
        // Solo on the whole signal keeps it all: try it on the highs.
        let band = if *name == "Solo" { 4.0 } else { 0.0 };
        let fx = |enabled: bool, unit_on: bool| {
            move |reg: &ControlRegistry| {
                let slot = |key: &str| reg.get("[EffectRack1_EffectUnit1_Effect1]", key).unwrap();
                slot("loaded_effect").set((k + 1) as f64);
                slot("band").set(band);
                slot("meta").set(0.8);
                slot("enabled").set_bool(enabled);
                reg.get("[EffectRack1_EffectUnit1]", "enabled")
                    .unwrap()
                    .set_bool(unit_on);
            }
        };
        let wet = render(&track, fx(true, true));
        let d = rms_difference(&dry, &wet);
        println!("{name}: rms difference {d:.3}");
        assert!(d > 0.01, "{name} changes the sound: {d}");
        assert!(
            wet.iter().all(|v| v.is_finite() && v.abs() <= 1.0),
            "{name}"
        );
        assert_eq!(rms_difference(&dry, &render(&track, fx(false, true))), 0.0);
        assert_eq!(rms_difference(&dry, &render(&track, fx(true, false))), 0.0);
    }
}

#[test]
fn effects_follow_routing_to_main_and_mix() {
    let track = short_track(124.0, 4.0);
    let dry = render(&track, |_| {});
    let unit = "[EffectRack1_EffectUnit3]";
    let on_main = |mix: f64| {
        move |reg: &ControlRegistry| {
            reg.get(unit, "group_[Master]_enable")
                .unwrap()
                .set_bool(true);
            reg.get(unit, "mix").unwrap().set(mix);
            // Unit 3 slot 3 holds the Bitcrusher; meta starts at 0, which
            // leaves it clean, so turn it up.
            let slot = "[EffectRack1_EffectUnit3_Effect3]";
            reg.get(slot, "meta").unwrap().set(0.5);
            reg.get(slot, "enabled").unwrap().set_bool(true);
        }
    };
    assert!(rms_difference(&dry, &render(&track, on_main(1.0))) > 0.01);
    assert_eq!(rms_difference(&dry, &render(&track, on_main(0.0))), 0.0);
}

#[test]
fn super1_moves_metas_and_selector_cycles_effects() {
    let (reg, mut engine, _input) = setup();
    let unit = "[EffectRack1_EffectUnit1]";
    let slot = |n: usize, key: &str| {
        reg.get(&format!("[EffectRack1_EffectUnit1_Effect{n}]"), key)
            .unwrap()
    };
    // Echo in slot 1 and the Filter in slot 3 (the decks start with
    // Reverb, Echo and Gate).
    slot(1, "loaded_effect").set(1.0);
    slot(3, "loaded_effect").set(3.0);
    run(&mut engine, 0.01);
    reg.get(unit, "super1").unwrap().set(0.9);
    run(&mut engine, 0.01);
    for n in 1..=3 {
        assert_eq!(slot(n, "meta").get(), 0.9);
    }
    // Slot 3 holds the Filter: turning meta up sweeps its high-pass.
    assert_eq!(slot(3, "parameter1").get(), 1.0);
    assert!((slot(3, "parameter3").get() - 0.9).abs() < 1e-9);
    assert_eq!(slot(3, "num_parameters").get(), 3.0);

    assert_eq!(slot(1, "loaded_effect").get(), 1.0);
    slot(1, "effect_selector").set(1.0);
    run(&mut engine, 0.01);
    // The list's order, A to Z within a kind: Echo Down follows Echo.
    assert_eq!(
        crate::effect_name(slot(1, "loaded_effect").get()),
        "Echo Down"
    );
    assert_eq!(slot(1, "effect_selector").get(), 0.0);
    slot(1, "effect_selector").set(-1.0);
    run(&mut engine, 0.01);
    slot(1, "effect_selector").set(-1.0);
    run(&mut engine, 0.01);
    // Back past the first effect to the last: Stretch.
    assert_eq!(
        crate::effect_name(slot(1, "loaded_effect").get()),
        "Stretch"
    );
    slot(1, "next_effect").set_bool(true);
    run(&mut engine, 0.01);
    assert_eq!(crate::effect_name(slot(1, "loaded_effect").get()), "Echo");
    slot(1, "clear").set_bool(true);
    run(&mut engine, 0.01);
    assert_eq!(slot(1, "loaded").get(), 0.0);
    assert_eq!(crate::effect_name(slot(1, "loaded_effect").get()), "");
}

#[test]
fn fast_scrubbing_is_softened() {
    let sr = 48_000.0;
    let rms = |hz: f64, speed: f64| {
        let mut state = [0.0; 2];
        let mut sum = 0.0;
        for i in 0..48_000 {
            let v = (std::f64::consts::TAU * hz * i as f64 / sr).sin() as f32;
            let o = soften_scrub([v, v], speed, sr, &mut state);
            if i >= 4_800 {
                sum += (o[0] * o[0]) as f64;
            }
        }
        (sum / 43_200.0).sqrt()
    };
    // Normal speed: a mid tone passes nearly untouched.
    assert!(rms(1_000.0, 1.0) > 0.65, "{}", rms(1_000.0, 1.0));
    // A fast pass's whine is mostly gone.
    assert!(rms(6_000.0, 30.0) < 0.05, "{}", rms(6_000.0, 30.0));
}

#[test]
fn waveform_drag_glides_to_the_pointer() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(120.0, 60.0));
    run(&mut engine, 0.01);
    let ctl = |k: &str| reg.get("[Channel1]", k).unwrap();
    let seconds = || ctl("playposition").get() * 60.0;
    ctl("scrub_position").set(0.1);
    ctl("scrub_enable").set_bool(true);
    // On its way after a moment, playing what it passes, not there yet.
    assert!(run(&mut engine, 0.02) > 0.01, "audible while dragging");
    let early = seconds();
    assert!(early > 0.5 && early < 5.9, "{early}");
    run(&mut engine, 0.5);
    assert!((seconds() - 6.0).abs() < 0.05, "{}", seconds());
    // Far moves jump most of the way, then glide.
    ctl("scrub_position").set(0.9);
    run(&mut engine, 0.02);
    assert!(seconds() > 45.0, "{}", seconds());
    run(&mut engine, 0.5);
    assert!((seconds() - 54.0).abs() < 0.05, "{}", seconds());
    // Letting go leaves a stopped deck where it is.
    ctl("scrub_enable").set_bool(false);
    run(&mut engine, 0.2);
    assert!((seconds() - 54.0).abs() < 0.05, "{}", seconds());
}

#[test]
fn overview_drag_is_silent_and_resumes_where_let_go() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(120.0, 60.0));
    run(&mut engine, 0.01);
    let ctl = |k: &str| reg.get("[Channel1]", k).unwrap();
    let seconds = || ctl("playposition").get() * 60.0;
    ctl("play").set_bool(true);
    assert!(run(&mut engine, 0.1) > 0.01, "audible while playing");
    // Holding the overview: dragging moves the deck without a sound.
    ctl("seek_hold").set_bool(true);
    ctl("playposition").set(0.3);
    // Past the mixer's own short tail, as when stopping.
    run(&mut engine, 0.02);
    assert!(run(&mut engine, 0.1) < 1e-4, "silent while held");
    ctl("playposition").set(0.5);
    assert!(run(&mut engine, 0.1) < 1e-4, "silent while dragging");
    assert!((seconds() - 30.0).abs() < 0.01, "{}", seconds());
    // Letting go plays on from there.
    ctl("seek_hold").set_bool(false);
    assert!(run(&mut engine, 0.1) > 0.01, "audible after letting go");
    assert!(seconds() > 30.05 && seconds() < 30.2, "{}", seconds());
}

#[test]
fn a_held_overview_lets_go_when_a_track_loads() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(120.0, 60.0));
    run(&mut engine, 0.01);
    let ctl = |k: &str| reg.get("[Channel1]", k).unwrap();
    // Left held: a drag whose release went to another deck.
    ctl("seek_hold").set_bool(true);
    ctl("play").set_bool(false);
    load(&mut input, 0, short_track(120.0, 60.0));
    run(&mut engine, 0.01);
    ctl("play").set_bool(true);
    assert!(run(&mut engine, 0.1) > 0.01, "the new track plays");
    assert!(!ctl("seek_hold").get_bool());
}

#[test]
fn on_screen_platter_scratches_audibly_and_lets_go() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(120.0, 10.0));
    run(&mut engine, 0.01);
    let ctl = |k: &str| reg.get("[Channel1]", k).unwrap();
    let seconds = || ctl("playposition").get() * 10.0;
    ctl("playposition").set(0.5);
    ctl("play").set_bool(true);
    run(&mut engine, 0.1);
    // Holding the top stops the record under the hand.
    ctl("scratch2_enable").set_bool(true);
    run(&mut engine, 0.1);
    let held = seconds();
    run(&mut engine, 0.2);
    assert!((seconds() - held).abs() < 1e-6, "still while held");
    // A quick quarter turn back is 0.45 s of track, heard all the way
    // (fast, but a hand on the record, not a quiet search).
    ctl("jog_scratch").set(-90.0);
    assert!(run(&mut engine, 0.05) > 0.01, "a fast scratch is heard");
    run(&mut engine, 0.3);
    assert_eq!(ctl("jog_scratch").get(), 0.0);
    assert!((seconds() - (held - 0.45)).abs() < 0.01, "{}", seconds());
    // Movement without the top held does nothing.
    ctl("scratch2_enable").set_bool(false);
    ctl("play").set_bool(false);
    run(&mut engine, 0.05);
    let free = seconds();
    ctl("jog_scratch").set(90.0);
    run(&mut engine, 0.3);
    assert!((seconds() - free).abs() < 1e-6, "{}", seconds());
}

#[test]
fn scratching_backwards_and_jog() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(120.0, 10.0));
    run(&mut engine, 0.01);
    let ctl = |k: &str| reg.get("[Channel1]", k).unwrap();
    let seconds = || ctl("playposition").get() * 10.0;
    ctl("playposition").set(0.5);
    run(&mut engine, 0.01);
    ctl("scratch2_enable").set_bool(true);
    ctl("scratch2").set(-1.0);
    assert!(run(&mut engine, 1.0) > 0.01, "audible while scratching");
    assert!((seconds() - 4.0).abs() < 0.02, "{}", seconds());
    // Play does not matter while scratching; zero speed holds still.
    ctl("play").set_bool(true);
    ctl("scratch2").set(0.0);
    run(&mut engine, 0.05);
    let held = seconds();
    run(&mut engine, 0.5);
    assert!((seconds() - held).abs() < 1e-6);
    // Scratching back past the start stops there.
    ctl("scratch2").set(-20.0);
    run(&mut engine, 0.5);
    assert_eq!(seconds(), 0.0);

    // Jog while paused scrubs forward, as in Mixxx: 18 ms of track per
    // unit.
    ctl("scratch2_enable").set_bool(false);
    ctl("play").set_bool(false);
    run(&mut engine, 0.02);
    ctl("playposition").set(0.2);
    run(&mut engine, 0.02);
    ctl("jog").set(20.0);
    assert!(run(&mut engine, 0.8) > 0.01, "a nudge is heard");
    assert_eq!(ctl("jog").get(), 0.0);
    assert!((seconds() - 2.36).abs() < 0.01, "{}", seconds());

    // A fast search (SHIFT + jog) moves on silently, then sound returns.
    ctl("play").set_bool(true);
    run(&mut engine, 0.2);
    let before = seconds();
    let mut quiet = 0.0f32;
    for i in 0..4 {
        ctl("jog_search").set(75.0);
        let peak = run(&mut engine, 0.02);
        // The first buffer fades out.
        if i > 0 {
            quiet = quiet.max(peak);
        }
    }
    assert!(seconds() > before + 1.5, "{} -> {}", before, seconds());
    assert!(quiet < 1e-3, "silent while searching: {quiet}");
    run(&mut engine, 0.3);
    assert!(run(&mut engine, 0.2) > 0.01, "heard again after searching");
}

#[test]
fn jog_while_playing_bends_the_speed_as_in_mixxx() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(120.0, 60.0));
    run(&mut engine, 0.01);
    let ctl = |k: &str| reg.get("[Channel1]", k).unwrap();
    let seconds = || ctl("playposition").get() * 60.0;
    ctl("play").set_bool(true);
    run(&mut engine, 0.2);
    // A Mixxx mapping's rim: 0.8 a tick, 180 ticks a second (a quarter
    // turn) for about a second.
    let turn = |engine: &mut Engine, ticks: f64| {
        let dt = 512.0 / SR;
        let n = 90;
        let start = seconds();
        for _ in 0..n {
            ctl("jog").set(0.8 * ticks * dt);
            run(engine, dt);
        }
        (seconds() - start) / (n as f64 * dt)
    };
    // About +14%, a little less while it builds up, and
    // the playhead never jumps.
    let faster = turn(&mut engine, 180.0);
    assert!(faster > 1.1 && faster < 1.15, "clockwise: {faster}");
    assert_eq!(ctl("jog").get(), 0.0);
    run(&mut engine, 1.0);
    let start = seconds();
    run(&mut engine, 1.0);
    assert!((seconds() - start - 1.0).abs() < 0.01, "springs back");
    let slower = turn(&mut engine, -180.0);
    assert!(slower < 0.9 && slower > 0.85, "counterclockwise: {slower}");
    // A big jog (a Mixxx mapping's SHIFT search) plays fast, backwards
    // too, and silently.
    run(&mut engine, 1.0);
    let start = seconds();
    let mut quiet = 0.0f32;
    for i in 0..20 {
        ctl("jog").set(-200.0);
        let peak = run(&mut engine, 0.02);
        if i > 14 {
            quiet = quiet.max(peak);
        }
    }
    assert!(seconds() < start - 2.0, "{start} -> {}", seconds());
    assert!(quiet < 1e-3, "silent while searching: {quiet}");
}

#[test]
fn turning_the_jog_rim_bends_the_speed() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(120.0, 60.0));
    run(&mut engine, 0.01);
    let ctl = |k: &str| reg.get("[Channel1]", k).unwrap();
    let seconds = || ctl("playposition").get() * 60.0;
    ctl("play").set_bool(true);
    run(&mut engine, 0.2);
    // Turn the rim at 180 ticks a second, a quarter turn, for about a
    // second; returns the track seconds played per second.
    let turn = |engine: &mut Engine, ticks: f64| {
        let dt = 512.0 / SR;
        let n = 90;
        let start = seconds();
        for _ in 0..n {
            ctl("jog_bend").set(ticks * dt);
            run(engine, dt);
        }
        (seconds() - start) / (n as f64 * dt)
    };
    // About +2.5%, a little less while the bend builds up.
    let faster = turn(&mut engine, 180.0);
    assert!(faster > 1.018 && faster < 1.026, "clockwise: {faster}");
    assert_eq!(ctl("jog_bend").get(), 0.0);
    // It springs back once the rim stops.
    run(&mut engine, 1.0);
    let start = seconds();
    run(&mut engine, 1.0);
    assert!(
        (seconds() - start - 1.0).abs() < 0.01,
        "{}",
        seconds() - start
    );
    let slower = turn(&mut engine, -180.0);
    assert!(
        slower < 0.982 && slower > 0.974,
        "counterclockwise: {slower}"
    );
    // Paused, a full turn of the rim moves the track one bar: 2 s at
    // 120 BPM.
    ctl("play").set_bool(false);
    run(&mut engine, 0.5);
    let start = seconds();
    ctl("jog_bend").set(720.0);
    run(&mut engine, 0.5);
    assert!(
        (seconds() - start - 2.0).abs() < 0.02,
        "{}",
        seconds() - start
    );
}

#[test]
fn reverseroll_and_loop_rolls_return_to_the_slip_position() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(120.0, 20.0));
    run(&mut engine, 0.01);
    let ctl = |k: &str| reg.get("[Channel1]", k).unwrap();
    let seconds = || ctl("playposition").get() * 20.0;
    ctl("play").set_bool(true);
    run(&mut engine, 1.0);
    let start = seconds();
    ctl("reverseroll").set_bool(true);
    run(&mut engine, 0.5);
    assert!(seconds() < start - 0.4, "plays backwards: {}", seconds());
    ctl("reverseroll").set_bool(false);
    run(&mut engine, 0.01);
    let expected = start + 0.51;
    assert!(
        (seconds() - expected).abs() < 0.03,
        "{} vs {expected}",
        seconds()
    );

    let start = seconds();
    ctl("beatlooproll_0.5_activate").set_bool(true);
    run(&mut engine, 1.0);
    assert!(ctl("loop_enabled").get_bool());
    let (a, b) = (
        ctl("loop_start_position").get(),
        ctl("loop_end_position").get(),
    );
    assert!((b - a - 0.25).abs() < 1e-6);
    ctl("beatlooproll_0.5_activate").set_bool(false);
    run(&mut engine, 0.01);
    assert!(!ctl("loop_enabled").get_bool());
    assert!((seconds() - (start + 1.01)).abs() < 0.03, "{}", seconds());
}

#[test]
fn slicer_loops_its_section_and_plays_each_beat_in_time() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(120.0, 20.0));
    run(&mut engine, 0.01);
    let ctl = |k: &str| reg.get("[Channel1]", k).unwrap();
    let seconds = || ctl("playposition").get() * 20.0;
    // Beats are 0.5 s from 0.1 s.
    let phase = |s: f64| (s - 0.1).rem_euclid(0.5);
    ctl("play").set_bool(true);
    run(&mut engine, 1.35);
    // A held pad repeats its whole beat.
    ctl("slicer_repeat").set(1.0);
    // In beat 2 (1.1 s): the section is beats 2 to 10.
    ctl("slicer_enabled").set_bool(true);
    run(&mut engine, 0.01);
    assert!(ctl("loop_enabled").get_bool());
    assert!((ctl("loop_start_position").get() - 1.1).abs() < 1e-6);
    assert!((ctl("loop_end_position").get() - 5.1).abs() < 1e-6);
    assert!(ctl("slicer_1_status").get_bool());

    // Pad 5 is beat 6 (3.1 s), at the same place in the beat.
    let before = seconds();
    ctl("slicer_5_activate").set_bool(true);
    run(&mut engine, 0.01);
    let s = seconds();
    assert!((3.1..3.6).contains(&s), "{s}");
    assert!(
        (phase(s) - phase(before + 0.01)).abs() < 0.03,
        "{s} vs {before}"
    );
    assert!(ctl("slicer_5_status").get_bool());
    assert!(!ctl("slicer_1_status").get_bool());
    // Held, the beat repeats.
    run(&mut engine, 1.0);
    let s = seconds();
    assert!((3.1..3.6).contains(&s), "{s}");

    // Let go: where the section would be by now.
    ctl("slicer_5_activate").set_bool(false);
    run(&mut engine, 0.01);
    let expected = 1.1 + (before + 1.03 - 1.1).rem_euclid(4.0);
    assert!(
        (seconds() - expected).abs() < 0.03,
        "{} vs {expected}",
        seconds()
    );
    assert!((ctl("loop_end_position").get() - 5.1).abs() < 1e-6);

    // The section loops.
    run(&mut engine, 4.5);
    assert!((1.1..5.1).contains(&seconds()), "{}", seconds());

    // Off: the loop ends and the track plays on.
    ctl("slicer_enabled").set_bool(false);
    run(&mut engine, 0.01);
    assert!(!ctl("loop_enabled").get_bool());
    assert!(!ctl("slicer_1_status").get_bool() && !ctl("slicer_5_status").get_bool());
}

#[test]
fn a_slicer_pad_switches_the_slicer_on() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(120.0, 20.0));
    run(&mut engine, 0.01);
    let ctl = |k: &str| reg.get("[Channel1]", k).unwrap();
    let seconds = || ctl("playposition").get() * 20.0;
    ctl("play").set_bool(true);
    run(&mut engine, 1.9);
    // Beat 3 (1.6 s): pad 2 is beat 4 (2.1 s).
    ctl("slicer_2_activate").set_bool(true);
    run(&mut engine, 0.01);
    assert!(ctl("slicer_enabled").get_bool());
    assert!((2.1..2.6).contains(&seconds()), "{}", seconds());
    ctl("slicer_2_activate").set_bool(false);
    run(&mut engine, 0.01);
    assert!((ctl("loop_start_position").get() - 1.6).abs() < 1e-6);
    assert!((ctl("loop_end_position").get() - 5.6).abs() < 1e-6);
}

#[test]
fn a_held_slicer_pad_repeats_the_start_of_its_slice() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(120.0, 20.0));
    run(&mut engine, 0.01);
    let ctl = |k: &str| reg.get("[Channel1]", k).unwrap();
    let seconds = || ctl("playposition").get() * 20.0;
    ctl("play").set_bool(true);
    run(&mut engine, 1.35);
    // Section beats 2 to 10 (1.1 s to 5.1 s); a half-beat repeat.
    ctl("slicer_enabled").set_bool(true);
    run(&mut engine, 0.01);
    assert_eq!(ctl("slicer_repeat").get(), 0.5);
    let before = seconds();
    ctl("slicer_3_activate").set_bool(true);
    run(&mut engine, 0.01);
    // Slice 3 is beat 4 (2.1 s): the first half of it repeats.
    let (a, b) = (
        ctl("loop_start_position").get(),
        ctl("loop_end_position").get(),
    );
    assert!((a - 2.1).abs() < 1e-6 && (b - 2.35).abs() < 1e-6, "{a} {b}");
    run(&mut engine, 0.6);
    assert!((2.1..2.35).contains(&seconds()), "{}", seconds());
    assert!(ctl("slicer_3_status").get_bool());
    ctl("slicer_3_activate").set_bool(false);
    run(&mut engine, 0.01);
    // Back where the section would be, the loop the section again.
    let expected = 1.1 + (before + 0.62 - 1.1).rem_euclid(4.0);
    assert!(
        (seconds() - expected).abs() < 0.03,
        "{} vs {expected}",
        seconds()
    );
    assert!((ctl("loop_end_position").get() - 5.1).abs() < 1e-6);
}

#[test]
fn a_four_beat_slicer_puts_half_a_beat_on_each_pad() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(120.0, 20.0));
    run(&mut engine, 0.01);
    let ctl = |k: &str| reg.get("[Channel1]", k).unwrap();
    let seconds = || ctl("playposition").get() * 20.0;
    ctl("slicer_beats").set(4.0);
    ctl("slicer_repeat").set(1.0);
    ctl("play").set_bool(true);
    run(&mut engine, 1.35);
    ctl("slicer_enabled").set_bool(true);
    run(&mut engine, 0.01);
    // Beats 2 to 6: 1.1 s to 3.1 s.
    assert!((ctl("loop_end_position").get() - 3.1).abs() < 1e-6);
    // Pad 4 is the second half of beat 3 (1.85 s); a 1-beat repeat is
    // cut to the slice.
    ctl("slicer_4_activate").set_bool(true);
    run(&mut engine, 0.01);
    let (a, b) = (
        ctl("loop_start_position").get(),
        ctl("loop_end_position").get(),
    );
    assert!((a - 1.85).abs() < 1e-6 && (b - 2.1).abs() < 1e-6, "{a} {b}");
    assert!((1.85..2.1).contains(&seconds()), "{}", seconds());
    // Switched to 8 beats while on: the section grows.
    ctl("slicer_4_activate").set_bool(false);
    run(&mut engine, 0.01);
    ctl("slicer_beats").set(8.0);
    run(&mut engine, 0.01);
    assert!((ctl("loop_end_position").get() - 5.1).abs() < 1e-6);
}

#[test]
fn an_ongoing_slicer_moves_on_with_the_track() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(120.0, 20.0));
    run(&mut engine, 0.01);
    let ctl = |k: &str| reg.get("[Channel1]", k).unwrap();
    let seconds = || ctl("playposition").get() * 20.0;
    ctl("slicer_loop").set_bool(false);
    ctl("slicer_beats").set(4.0);
    ctl("slicer_repeat").set(0.5);
    ctl("play").set_bool(true);
    run(&mut engine, 1.35);
    // Section beats 2 to 6 (1.1 s to 3.1 s), not looped.
    ctl("slicer_enabled").set_bool(true);
    run(&mut engine, 0.01);
    assert!(!ctl("loop_enabled").get_bool());
    run(&mut engine, 2.0);
    // Past it: the next section, beats 6 to 10 (3.1 s), plays on, its
    // quarter-second slices lit as they play.
    let s = seconds();
    assert!((3.1..3.6).contains(&s), "{s}");
    let lit = ((s - 3.1) / 0.25).floor() as usize + 1;
    assert!(ctl(&format!("slicer_{lit}_status")).get_bool(), "{s}");
    assert!(ctl("slicer_enabled").get_bool());
    // Pad 1 is 3.1 s to 3.35 s.
    let before = seconds();
    ctl("slicer_1_activate").set_bool(true);
    run(&mut engine, 0.01);
    assert!((3.1..3.35).contains(&seconds()), "{}", seconds());
    run(&mut engine, 1.0);
    assert!((3.1..3.35).contains(&seconds()), "{}", seconds());
    // Let go: where the track would be, with no loop.
    ctl("slicer_1_activate").set_bool(false);
    run(&mut engine, 0.01);
    let expected = before + 1.02;
    assert!(
        (seconds() - expected).abs() < 0.04,
        "{} vs {expected}",
        seconds()
    );
    assert!(!ctl("loop_enabled").get_bool());
    assert!(ctl("slicer_enabled").get_bool());
}

#[test]
fn freeze_repeats_a_slice_of_the_beat_and_slips_back() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(120.0, 20.0));
    run(&mut engine, 0.01);
    let ctl = |k: &str| reg.get("[Channel1]", k).unwrap();
    let seconds = || ctl("playposition").get() * 20.0;
    ctl("play").set_bool(true);
    run(&mut engine, 1.35);
    let start = seconds();
    // Beat 2 is 1.1 s to 1.6 s; its third eighth starts 0.125 s in.
    ctl("freeze_3_activate").set_bool(true);
    run(&mut engine, 0.01);
    let (a, b) = (
        ctl("loop_start_position").get(),
        ctl("loop_end_position").get(),
    );
    assert!(
        (a - 1.225).abs() < 1e-6 && (b - 1.2875).abs() < 1e-6,
        "{a} {b}"
    );
    run(&mut engine, 0.5);
    assert!((a..b).contains(&seconds()), "{}", seconds());
    // Another pad: another slice of the same beat.
    ctl("freeze_8_activate").set_bool(true);
    run(&mut engine, 0.2);
    assert!((1.5375..1.6).contains(&seconds()), "{}", seconds());
    ctl("freeze_3_activate").set_bool(false);
    ctl("freeze_8_activate").set_bool(false);
    run(&mut engine, 0.01);
    assert!(!ctl("loop_enabled").get_bool());
    let expected = start + 0.72;
    assert!(
        (seconds() - expected).abs() < 0.04,
        "{} vs {expected}",
        seconds()
    );
}

#[test]
fn slip_mode_returns_when_each_trick_ends() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(120.0, 30.0));
    run(&mut engine, 0.01);
    let ctl = |k: &str| reg.get("[Channel1]", k).unwrap();
    let seconds = || ctl("playposition").get() * 30.0;
    // Within a buffer or two of where the track would have been.
    let near = |want: f64| {
        let got = seconds();
        assert!((got - want).abs() < 0.03, "{got} vs {want}");
    };
    ctl("slip_enabled").set_bool(true);
    ctl("play").set_bool(true);
    run(&mut engine, 1.0);
    assert_eq!(ctl("slip_position").get(), -1.0, "no ghost without a trick");

    // Scratching: held still for half a second, then let go.
    let start = seconds();
    ctl("scratch2_enable").set_bool(true);
    ctl("scratch2").set(0.0);
    run(&mut engine, 0.5);
    assert!((seconds() - start).abs() < 0.03, "held: {}", seconds());
    let ghost = ctl("slip_position").get();
    assert!((ghost - (start + 0.5)).abs() < 0.03, "ghost {ghost}");
    ctl("scratch2_enable").set_bool(false);
    run(&mut engine, 0.01);
    near(start + 0.51);
    assert!(ctl("slip_enabled").get_bool(), "slip stays on");
    assert_eq!(ctl("slip_position").get(), -1.0);

    // A loop: exiting it carries on from the silent playhead.
    let start = seconds();
    ctl("beatloop_1_toggle").set_bool(true);
    run(&mut engine, 0.01);
    ctl("beatloop_1_toggle").set_bool(false);
    run(&mut engine, 2.0);
    assert!(seconds() < start + 0.6, "looping: {}", seconds());
    ctl("reloop_toggle").set_bool(true);
    run(&mut engine, 0.01);
    ctl("reloop_toggle").set_bool(false);
    assert!(!ctl("loop_enabled").get_bool());
    near(start + 2.01);

    // A hot cue held: it plays from its point, then back on time.
    ctl("hotcue_1_position").set(2.0);
    ctl("hotcue_1_enabled").set_bool(true);
    ctl("hotcue_1_type").set(1.0);
    let start = seconds();
    ctl("hotcue_1_activate").set_bool(true);
    run(&mut engine, 0.5);
    assert!(
        (seconds() - 2.5).abs() < 0.03,
        "plays the cue: {}",
        seconds()
    );
    ctl("hotcue_1_activate").set_bool(false);
    run(&mut engine, 0.01);
    near(start + 0.51);

    // Reverse: back to where it would have been when it's turned off.
    let start = seconds();
    ctl("reverse").set_bool(true);
    run(&mut engine, 0.5);
    assert!(seconds() < start - 0.4, "backwards: {}", seconds());
    ctl("reverse").set_bool(false);
    run(&mut engine, 0.01);
    near(start + 0.51);

    // A pause: the silent playhead runs on, play picks up from it.
    let start = seconds();
    ctl("play").set_bool(false);
    run(&mut engine, 1.0);
    assert!((seconds() - start).abs() < 0.03, "paused: {}", seconds());
    ctl("play").set_bool(true);
    run(&mut engine, 0.01);
    near(start + 1.01);
}

#[test]
fn slip_mode_leaves_a_paused_deck_and_plain_jumps_alone() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(120.0, 30.0));
    run(&mut engine, 0.01);
    let ctl = |k: &str| reg.get("[Channel1]", k).unwrap();
    let seconds = || ctl("playposition").get() * 30.0;
    ctl("slip_enabled").set_bool(true);
    ctl("playposition").set(0.1);
    run(&mut engine, 0.01);
    // Paused: scratching to find a spot stays there.
    ctl("scratch2_enable").set_bool(true);
    ctl("scratch2").set(1.0);
    run(&mut engine, 0.5);
    ctl("scratch2_enable").set_bool(false);
    run(&mut engine, 0.1);
    assert!((seconds() - 3.5).abs() < 0.03, "{}", seconds());

    // Playing: a beat jump is no trick, and CUE stops at the cue point.
    ctl("play").set_bool(true);
    run(&mut engine, 0.5);
    let start = seconds();
    ctl("beatjump_4_forward").set_bool(true);
    run(&mut engine, 0.01);
    ctl("beatjump_4_forward").set_bool(false);
    run(&mut engine, 0.5);
    assert!((seconds() - (start + 2.51)).abs() < 0.03, "{}", seconds());
    assert_eq!(ctl("slip_position").get(), -1.0);
    ctl("cue_point").set(1.0);
    ctl("cue_default").set_bool(true);
    run(&mut engine, 0.01);
    ctl("cue_default").set_bool(false);
    run(&mut engine, 0.5);
    assert!((seconds() - 1.0).abs() < 1e-6, "{}", seconds());
    assert_eq!(ctl("slip_position").get(), -1.0);
}

#[test]
fn slip_switched_off_mid_loop_returns_and_ends_the_loop() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(120.0, 30.0));
    run(&mut engine, 0.01);
    let ctl = |k: &str| reg.get("[Channel1]", k).unwrap();
    let seconds = || ctl("playposition").get() * 30.0;
    ctl("slip_enabled").set_bool(true);
    ctl("play").set_bool(true);
    run(&mut engine, 1.0);
    let start = seconds();
    ctl("beatloop_1_toggle").set_bool(true);
    run(&mut engine, 0.01);
    ctl("beatloop_1_toggle").set_bool(false);
    run(&mut engine, 2.0);
    ctl("slip_enabled").set_bool(false);
    run(&mut engine, 0.5);
    assert!(!ctl("loop_enabled").get_bool());
    assert!((seconds() - (start + 2.51)).abs() < 0.03, "{}", seconds());
}

#[test]
fn keyboard_pads_play_the_last_hot_cue_shifted() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(120.0, 20.0));
    run(&mut engine, 0.01);
    let ctl = |k: &str| reg.get("[Channel1]", k).unwrap();
    let seconds = || ctl("playposition").get() * 20.0;
    let press = |k: &str, engine: &mut Engine| {
        ctl(k).set_bool(true);
        ctl(k).set_bool(false);
        run(engine, 0.01);
    };
    // With no hot cue set, the pads play from the cue point.
    ctl("cue_point").set(2.0);
    press("keyboard_2_activate", &mut engine);
    assert!(ctl("play").get_bool());
    assert_eq!(ctl("pitch_adjust").get(), 1.0);
    assert!((seconds() - 2.0).abs() < 0.05, "{}", seconds());
    // Two hot cues: the one pressed last is the one played.
    for (n, at) in [(1, 5.0), (3, 9.0)] {
        ctl(&format!("hotcue_{n}_position")).set(at);
        ctl(&format!("hotcue_{n}_enabled")).set_bool(true);
        ctl(&format!("hotcue_{n}_type")).set(1.0);
    }
    press("hotcue_3_activate", &mut engine);
    run(&mut engine, 0.5);
    press("keyboard_6_activate", &mut engine);
    assert_eq!(ctl("pitch_adjust").get(), KEYBOARD_SEMITONES[5]);
    assert!((seconds() - 9.0).abs() < 0.05, "{}", seconds());
    // Its focus gone, the first hot cue set takes over.
    ctl("hotcue_focus").set(-1.0);
    press("keyboard_1_activate", &mut engine);
    assert_eq!(ctl("pitch_adjust").get(), 0.0);
    assert!((seconds() - 5.0).abs() < 0.05, "{}", seconds());
    // While they play the instrument, the deck leaves them alone.
    reg.get("[Instrument1]", "keyboard_pads")
        .unwrap()
        .set_bool(true);
    press("keyboard_2_activate", &mut engine);
    assert_eq!(ctl("pitch_adjust").get(), 0.0);
}

#[test]
fn short_beat_loops_and_rolls_exist() {
    let (reg, _engine, _input) = setup();
    for key in [
        "beatloop_0.25_toggle",
        "beatlooproll_0.0625_activate",
        "beatlooproll_0.125_activate",
    ] {
        assert!(reg.get("[Channel1]", key).is_some(), "{key}");
    }
}

#[test]
fn transport_buttons_and_indicators() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(120.0, 10.0));
    run(&mut engine, 0.01);
    let ctl = |k: &str| reg.get("[Channel1]", k).unwrap();
    let seconds = || ctl("playposition").get() * 10.0;
    assert!(ctl("cue_indicator").get_bool(), "stopped at the cue point");
    ctl("cue_gotoandplay").set_bool(true);
    run(&mut engine, 0.5);
    assert!(ctl("play_indicator").get_bool());
    assert!(!ctl("cue_indicator").get_bool());
    // beatjump_size 4 at 120 BPM is 2 s.
    let before = seconds();
    ctl("beatjump_forward").set_bool(true);
    run(&mut engine, 0.01);
    assert!((seconds() - before - 2.01).abs() < 0.02, "{}", seconds());
    ctl("beatjump").set(-2.0);
    run(&mut engine, 0.01);
    assert_eq!(ctl("beatjump").get(), 0.0);
    assert!((seconds() - before - 1.02).abs() < 0.03, "{}", seconds());
    ctl("start_stop").set_bool(true);
    run(&mut engine, 0.01);
    assert!(!ctl("play").get_bool());
    assert_eq!(seconds(), 0.0);
    ctl("reverse").set_bool(true);
    ctl("playposition").set(0.5);
    ctl("play").set_bool(true);
    run(&mut engine, 1.0);
    assert!((seconds() - 4.0).abs() < 0.02, "{}", seconds());

    // loop_scale halves the loop by moving its end; beatloop_size stays.
    ctl("reverse").set_bool(false);
    ctl("beatloop_4_activate").set_bool(true);
    run(&mut engine, 0.01);
    ctl("loop_scale").set(0.5);
    run(&mut engine, 0.01);
    let (a, b) = (
        ctl("loop_start_position").get(),
        ctl("loop_end_position").get(),
    );
    assert!((b - a - 1.0).abs() < 1e-9, "{a}..{b}");
    assert_eq!(ctl("beatloop_size").get(), 4.0);
    assert_eq!(ctl("loop_scale").get(), 0.0);

    // loop_move_loops moves the 1 s loop by its length, loop_move by
    // beats; the playing position goes along.
    let at = seconds();
    ctl("loop_move_loops").set(1.0);
    run(&mut engine, 0.01);
    assert!((ctl("loop_start_position").get() - a - 1.0).abs() < 1e-6);
    assert!((seconds() - at - 1.01).abs() < 0.03, "{}", seconds());
    ctl("loop_move").set(-2.0);
    run(&mut engine, 0.01);
    assert!((ctl("loop_start_position").get() - a).abs() < 1e-6);
    assert_eq!(ctl("loop_move").get(), 0.0);

    // CUP: back to the cue point while held, playing from it on release.
    ctl("loop_enabled").set_bool(false);
    ctl("cue_play").set_bool(true);
    run(&mut engine, 0.1);
    assert!(!ctl("play").get_bool());
    assert!((seconds() - ctl("cue_point").get()).abs() < 1e-9);
    ctl("cue_play").set_bool(false);
    run(&mut engine, 0.1);
    assert!(ctl("play").get_bool());

    // Mixxx 2.4's meter names reach the same controls.
    assert!(reg.get("[Channel1]", "vu_meter").unwrap().get() > 0.0);
    assert!(reg.get("[Main]", "vu_meter_left").unwrap().get() > 0.0);
}

#[test]
fn cue_previews_while_held_unless_set_and_return() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(120.0, 10.0));
    run(&mut engine, 0.01);
    let ctl = |k: &str| reg.get("[Channel1]", k).unwrap();
    let seconds = || ctl("playposition").get() * 10.0;
    // Off the grid on purpose: cue_on_a_paused_deck_is_set_on_the_beat
    // covers quantize.
    ctl("quantize").set_bool(false);
    ctl("playposition").set(0.2);
    run(&mut engine, 0.01);
    // Held on a stopped deck: sets the cue point there and plays.
    ctl("cue_default").set_bool(true);
    run(&mut engine, 0.5);
    assert!(ctl("play").get_bool());
    assert!((ctl("cue_point").get() - 2.0).abs() < 0.02);
    assert!(seconds() > 2.3, "{}", seconds());
    // Released: stopped, back at the cue point.
    ctl("cue_default").set_bool(false);
    run(&mut engine, 0.05);
    assert!(!ctl("play").get_bool());
    assert!((seconds() - ctl("cue_point").get()).abs() < 1e-9);
    // Play pressed during the preview keeps it playing, whether the press
    // toggles play (seen as a stop, as from a controller's PLAY or the
    // deck's button) or sets it on again.
    for press in [&[false][..], &[false, true]] {
        ctl("play").set_bool(false);
        ctl("playposition").set(0.2);
        run(&mut engine, 0.05);
        ctl("cue_default").set_bool(true);
        run(&mut engine, 0.1);
        for &on in press {
            ctl("play").set_bool(on);
        }
        run(&mut engine, 0.05);
        assert!(ctl("play").get_bool(), "{press:?}");
        let latched = seconds();
        ctl("cue_default").set_bool(false);
        run(&mut engine, 0.1);
        assert!(ctl("play").get_bool(), "{press:?}");
        assert!(seconds() > latched, "{press:?}");
        // A second press stops it as usual.
        ctl("play").toggle();
        run(&mut engine, 0.05);
        assert!(!ctl("play").get_bool(), "{press:?}");
    }
    // The track ending during a preview stops it for good.
    ctl("playposition").set(0.97);
    run(&mut engine, 0.05);
    ctl("cue_default").set_bool(true);
    run(&mut engine, 0.6);
    assert!(!ctl("play").get_bool());
    ctl("cue_default").set_bool(false);
    run(&mut engine, 0.05);
    assert!(!ctl("play").get_bool());
    ctl("playposition").set(0.2);
    run(&mut engine, 0.05);
    // Numark (set and return): no preview.
    ctl("cue_default").set_bool(true);
    run(&mut engine, 0.05);
    ctl("cue_default").set_bool(false);
    run(&mut engine, 0.05);
    assert!(!ctl("play").get_bool());
    ctl("cue_mode").set(3.0);
    ctl("cue_default").set_bool(true);
    run(&mut engine, 0.3);
    assert!(!ctl("play").get_bool());
    ctl("cue_default").set_bool(false);
}

#[test]
fn crossfader_curves() {
    let close = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3;
    let cut = crate::controls::XFADER_CUT_IN as f32;
    for shape in 0..3 {
        assert!(close(xfader_gains(-1.0, shape, cut), [1.0, 0.0]), "{shape}");
        assert!(close(xfader_gains(1.0, shape, cut), [0.0, 1.0]), "{shape}");
    }
    assert!(close(xfader_gains(0.0, 0, cut), [1.0, 1.0]));
    assert!(close(xfader_gains(0.0, 1, cut), [0.5, 0.5]));
    // Scratch: both full until the last few percent of travel.
    assert!(close(xfader_gains(0.95, 2, cut), [1.0, 1.0]));
    assert!(xfader_gains(0.99, 2, cut)[0] < 0.7);
    // The shortest cut-in opens the incoming side within the first 1%
    // of travel (2 units of -1..1 make 100%), and a longer one later.
    let shortest = 0.005;
    assert_eq!(xfader_gains(-1.0 + 0.02, 2, shortest)[1], 1.0);
    assert!(xfader_gains(-1.0 + 0.002, 2, shortest)[1] > 0.0);
    assert!(xfader_gains(-1.0 + 0.02, 2, 0.05)[1] < 1.0);
    assert_eq!(xfader_gains(-1.0 + 0.1, 2, 0.05)[1], 1.0);
}

#[test]
fn crossfader_cut_in_control() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 1, tone_track(440.0, "A"));
    run(&mut engine, 0.01);
    reg.get("[Mixer Profile]", "xFaderShape").unwrap().set(2.0);
    reg.get("[Channel2]", "play").unwrap().set_bool(true);
    // Crossfader 1.5% of the way over from the left: closed at 2%,
    // fully open at 0.5%.
    reg.get("[Master]", "crossfader").unwrap().set(-1.0 + 0.03);
    let heard = |engine: &mut Engine| {
        let out = record(engine, 0.2);
        out[out.len() / 2..]
            .iter()
            .map(|s| s.abs())
            .fold(0.0f32, f32::max)
    };
    let partly = heard(&mut engine);
    reg.get("[Mixer Profile]", "xFaderCutIn")
        .unwrap()
        .set(0.005);
    let open = heard(&mut engine);
    assert!(partly > 0.0 && open > partly * 1.2, "{partly} {open}");
}

#[test]
fn decks_follow_their_crossfader_side() {
    // Deck 3 starts on the left, deck 4 on the right.
    let loud = |orientation: Option<f64>, crossfader: f64| {
        let (reg, mut engine, mut input) = setup();
        load(&mut input, 2, short_track(124.0, 4.0));
        if let Some(o) = orientation {
            reg.get("[Channel3]", "orientation").unwrap().set(o);
        }
        reg.get("[Master]", "crossfader").unwrap().set(crossfader);
        run(&mut engine, 0.01);
        reg.get("[Channel3]", "play").unwrap().set_bool(true);
        let out = record(&mut engine, 0.5);
        out.iter().map(|x| x.abs()).fold(0.0, f32::max) > 0.01
    };
    assert_eq!(reg_default_orientation(), [0.0, 2.0, 0.0, 2.0]);
    assert!(loud(None, -1.0));
    assert!(!loud(None, 1.0), "deck 3 is on the left");
    assert!(loud(Some(2.0), 1.0));
    assert!(!loud(Some(2.0), -1.0));
    // Thru: the crossfader leaves it alone.
    assert!(loud(Some(1.0), -1.0) && loud(Some(1.0), 1.0));
}

#[test]
fn disabled_crossfader_plays_every_deck() {
    let loud = |enabled: bool, autodj: bool| {
        let (reg, mut engine, mut input) = setup();
        load(&mut input, 2, short_track(124.0, 4.0));
        reg.get("[Mixer]", "crossfader_enabled")
            .unwrap()
            .set_bool(enabled);
        reg.get("[AutoDJ]", "enabled").unwrap().set_bool(autodj);
        // Deck 3 is on the left; the crossfader is all the way right.
        reg.get("[Master]", "crossfader").unwrap().set(1.0);
        run(&mut engine, 0.01);
        reg.get("[Channel3]", "play").unwrap().set_bool(true);
        let out = record(&mut engine, 0.5);
        out.iter().map(|x| x.abs()).fold(0.0, f32::max) > 0.01
    };
    assert!(!loud(true, false));
    assert!(loud(false, false));
    // Automix needs the crossfader to mix, so it keeps working.
    assert!(!loud(false, true));
}

fn reg_default_orientation() -> [f64; 4] {
    let (reg, _engine, _input) = setup();
    std::array::from_fn(|d| reg.get(&crate::deck_group(d), "orientation").unwrap().get())
}

#[test]
fn deck_3_syncs_to_the_playing_deck_4() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 2, short_track(124.0, 10.0));
    load(&mut input, 3, short_track(128.0, 10.0));
    run(&mut engine, 0.02);
    reg.get("[Channel4]", "play").unwrap().set_bool(true);
    reg.get("[Channel3]", "sync_enabled")
        .unwrap()
        .set_bool(true);
    run(&mut engine, 0.05);
    let bpm3 = reg.get("[Channel3]", "bpm").unwrap().get();
    assert!((bpm3 - 128.0).abs() < 0.01, "{bpm3}");
    assert_eq!(engine.sync_leader, Some(3));
}

#[test]
fn split_cue_puts_the_cue_left_and_the_main_mix_right() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, tone_track(440.0, "A"));
    run(&mut engine, 0.05);
    let ch = |k: &str| reg.get("[Channel1]", k).unwrap();
    ch("play").set(1.0);
    ch("pfl").set(1.0);
    // The deck is only in the cue: the main mix is silent.
    ch("volume").set(0.0);
    reg.get("[Master]", "headSplit").unwrap().set(1.0);
    let mut buf = vec![0.0f32; 512 * 4];
    let mut peak = [0.0f32; 4];
    // Past the volume's ramp down.
    for _ in 0..5 {
        engine.process(&mut buf, 4);
    }
    for _ in 0..40 {
        engine.process(&mut buf, 4);
        for f in buf.as_chunks::<4>().0 {
            for (p, v) in peak.iter_mut().zip(f) {
                *p = p.max(v.abs());
            }
        }
    }
    assert!(peak[2] > 0.05, "cue left {peak:?}");
    assert!(peak[3] < 1e-4, "main right {peak:?}");
}

#[test]
fn a_groove_box_ejects_its_decks_track() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(120.0, 4.0));
    run(&mut engine, 0.01);
    let ctl = |k: &str| reg.get("[Channel1]", k).unwrap();
    assert!(ctl("track_loaded").get_bool());
    reg.get("[Groove1]", "enabled").unwrap().set_bool(true);
    run(&mut engine, 0.01);
    assert!(!ctl("track_loaded").get_bool());
    assert!(reg.get("[Groove1]", "enabled").unwrap().get_bool());
}

#[test]
fn eject_clears_the_deck() {
    let (reg, mut engine, mut input) = setup();
    let track = short_track(120.0, 4.0);
    load(&mut input, 0, track.clone());
    run(&mut engine, 0.01);
    let ctl = |k: &str| reg.get("[Channel1]", k).unwrap();
    ctl("play").set_bool(true);
    ctl("eject").set_bool(true);
    ctl("eject").set_bool(false);
    run(&mut engine, 0.01);
    assert!(
        ctl("track_loaded").get_bool(),
        "a playing deck keeps its track"
    );
    ctl("play").set_bool(false);
    ctl("eject").set_bool(true);
    run(&mut engine, 0.01);
    assert!(!ctl("track_loaded").get_bool());
    assert_eq!(ctl("duration").get(), 0.0);
    let ejected: Vec<(usize, bool)> = input
        .collect_garbage()
        .into_iter()
        .filter_map(|r| match r {
            Returned::Ejected { deck, track: t } => Some((deck, Arc::ptr_eq(&t, &track))),
            _ => None,
        })
        .collect();
    assert_eq!(ejected, [(0, true)]);
    ctl("play").set_bool(true);
    assert!(run(&mut engine, 0.1) < 1e-4, "only EQ ringing is left");
}

#[test]
fn mute_balance_and_quick_effect_bypass() {
    let track = short_track(124.0, 4.0);
    let dry = render(&track, |_| {});
    let muted = render(&track, |reg| {
        reg.get("[Channel1]", "mute").unwrap().set_bool(true)
    });
    assert!(muted.iter().all(|&v| v == 0.0));
    let left = render(&track, |reg| {
        reg.get("[Master]", "balance").unwrap().set(-1.0)
    });
    assert!(left.iter().skip(1).step_by(2).all(|&v| v == 0.0));
    let bypassed = |reg: &ControlRegistry| {
        let q = "[QuickEffectRack1_[Channel1]]";
        reg.get(q, "super1").unwrap().set(0.1);
        reg.get(q, "enabled").unwrap().set_bool(false);
    };
    assert_eq!(rms_difference(&dry, &render(&track, bypassed)), 0.0);
}

/// Times the engine with every effect slot on, routed to both decks and
/// the main mix. Run with `--nocapture` to see the realtime factor.
#[test]
fn stays_cheap_with_every_effect_on() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(124.0, 12.0));
    load(&mut input, 1, short_track(128.0, 12.0));
    run(&mut engine, 0.01);
    for u in 1..=4 {
        let unit = format!("[EffectRack1_EffectUnit{u}]");
        for target in ["[Channel1]", "[Channel2]", "[Master]"] {
            reg.get(&unit, &format!("group_{target}_enable"))
                .unwrap()
                .set_bool(true);
        }
        for s in 1..=3 {
            let slot = format!("[EffectRack1_EffectUnit{u}_Effect{s}]");
            reg.get(&slot, "enabled").unwrap().set_bool(true);
        }
    }
    for d in ["[Channel1]", "[Channel2]"] {
        reg.get(d, "play").unwrap().set_bool(true);
    }
    let seconds = 10.0;
    let t = std::time::Instant::now();
    let peak = run(&mut engine, seconds);
    let elapsed = t.elapsed().as_secs_f64();
    let factor = seconds / elapsed;
    println!("10 s of audio, 36 effect instances on: {elapsed:.3} s, {factor:.0}x realtime");
    assert!(peak.is_finite() && peak > 0.01);
    assert!(factor > 2.0, "{factor}x realtime");
}

/// The worst case a set can throw at the audio thread: four decks with
/// key lock and key shifts, every effect on, and each deck beatjumping
/// (which re-seeds its time-stretcher) every few buffers. Times every
/// 256-frame buffer, as a sound card at 5.8 ms would ask for them, and
/// fails if the engine needs more than the buffer's time on average or
/// the slowest buffer runs far past it. Run with `--nocapture` to see
/// the numbers; `OPENDJ_STRESS_SECONDS` runs it longer, as a soak.
#[test]
fn keeps_up_under_stress() {
    const FRAMES: usize = 256;
    let (reg, mut engine, mut input) = setup();
    let seconds: f64 = std::env::var("OPENDJ_STRESS_SECONDS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(6.0);
    // `OPENDJ_STRESS_NO_FX` and `OPENDJ_STRESS_NO_JUMPS` leave out the
    // effects or the beatjumps, to time key lock on its own.
    let fx = std::env::var_os("OPENDJ_STRESS_NO_FX").is_none();
    let jumps = std::env::var_os("OPENDJ_STRESS_NO_JUMPS").is_none();
    let track = short_track(124.0, 30.0);
    for deck in 0..NUM_DECKS {
        load(&mut input, deck, track.clone());
    }
    run(&mut engine, 0.01);
    for u in (1..=4).filter(|_| fx) {
        let unit = format!("[EffectRack1_EffectUnit{u}]");
        for target in [
            "[Channel1]",
            "[Channel2]",
            "[Channel3]",
            "[Channel4]",
            "[Master]",
        ] {
            reg.get(&unit, &format!("group_{target}_enable"))
                .unwrap()
                .set_bool(true);
        }
        for s in 1..=3 {
            let slot = format!("[EffectRack1_EffectUnit{u}_Effect{s}]");
            reg.get(&slot, "enabled").unwrap().set_bool(true);
        }
    }
    for (d, group) in (1..=NUM_DECKS).map(|d| (d, format!("[Channel{d}]"))) {
        let c = |k: &str| reg.get(&group, k).unwrap();
        c("keylock").set_bool(true);
        c("rate").set(0.02 * d as f64);
        c("pitch").set(d as f64 - 2.0);
        c("play").set_bool(true);
    }
    let buffers = (seconds * SR / FRAMES as f64).ceil() as usize;
    let budget = FRAMES as f64 / SR;
    let mut buf = vec![0.0f32; FRAMES * 6];
    let mut times = Vec::with_capacity(buffers);
    let mut peak = 0.0f32;
    for b in 0..buffers {
        // Each deck jumps on its own beat of a 32-buffer cycle, and every
        // so often all four jump in the same buffer.
        for d in (0..NUM_DECKS).filter(|_| jumps) {
            if b % 32 == d * 8 || b % 512 == 100 {
                let jump = reg.get(&format!("[Channel{}]", d + 1), "beatjump");
                jump.unwrap().set(if b % 64 < 32 { -4.0 } else { 4.0 });
            }
        }
        let t = Instant::now();
        engine.process(&mut buf, 6);
        times.push(t.elapsed().as_secs_f64() / budget);
        peak = buf.iter().fold(peak, |p, v| p.max(v.abs()));
    }
    let mean = times.iter().sum::<f64>() / times.len() as f64;
    times.sort_by(f64::total_cmp);
    let median = times[times.len() / 2];
    let p99 = times[times.len() * 99 / 100];
    let worst = times[times.len() - 1];
    let late = times.iter().filter(|&&t| t > 1.0).count();
    println!(
        "{FRAMES}-frame buffers ({:.1} ms), 4 decks key-locked, 60 effect \
         instances, beatjumps: mean {:.0}%, median {:.0}%, p99 {:.0}%, worst \
         {:.0}% of the buffer; {late} of {} over",
        budget * 1000.0,
        mean * 100.0,
        median * 100.0,
        p99 * 100.0,
        worst * 100.0,
        times.len()
    );
    assert!(peak.is_finite() && peak > 0.01 && peak <= 1.0);
    // Loose, for shared CI machines running other tests alongside: it
    // catches the engine getting much slower, not a single slow buffer.
    // The median, not the mean: other tests hogging the cores make whole
    // runs of buffers late, which dragged a CI mean to 77% (p99 206%) once,
    // while an engine that got slower moves every buffer, median included.
    // A 4-core cloud machine measured a mean of 40% (2026-11-01).
    assert!(
        median < 0.75,
        "median {:.0}% of the buffer (mean {:.0}%)",
        median * 100.0,
        mean * 100.0
    );
}

/// An input device for tests: the engine's feed, and the end to fill.
fn mic_feed() -> (InputFeed, rtrb::Producer<f32>) {
    let (tx, rx) = rtrb::RingBuffer::new(48_000);
    let period = Arc::new(std::sync::atomic::AtomicUsize::new(512));
    let queued = Arc::default();
    (InputFeed { rx, period, queued }, tx)
}

/// Runs the engine for `seconds` with `voice(frame)` coming into the
/// microphone a buffer at a time, as a device does; returns the output.
fn talk(
    engine: &mut Engine,
    tx: &mut rtrb::Producer<f32>,
    seconds: f64,
    voice: impl Fn(usize) -> f32,
) -> Vec<f32> {
    let mut out = Vec::new();
    let mut buf = vec![0.0f32; 512 * 2];
    let mut n = 0;
    for _ in 0..(seconds * SR / 512.0).ceil() as usize {
        for _ in 0..512 {
            let v = voice(n);
            n += 1;
            let _ = tx.push(v);
            let _ = tx.push(v);
        }
        engine.process(&mut buf, 2);
        out.extend_from_slice(&buf);
    }
    out
}

fn sine(hz: f64, level: f32) -> impl Fn(usize) -> f32 {
    move |n| (2.0 * std::f64::consts::PI * hz * n as f64 / SR).sin() as f32 * level
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0, |p, v| p.max(v.abs()))
}

/// The level of `hz` in the left channel of `interleaved`.
fn level_at(interleaved: &[f32], hz: f64) -> f64 {
    let x: Vec<f32> = interleaved.iter().step_by(2).copied().collect();
    let w = 2.0 * std::f64::consts::PI * hz / SR;
    let (re, im) = x.iter().enumerate().fold((0.0, 0.0), |(re, im), (i, &v)| {
        (
            re + v as f64 * (w * i as f64).cos(),
            im + v as f64 * (w * i as f64).sin(),
        )
    });
    2.0 * (re * re + im * im).sqrt() / x.len() as f64
}

#[test]
fn the_test_tone_beeps_in_the_master_or_the_headphones() {
    let (reg, mut engine, _input) = setup();
    let tone = reg.get("[Master]", "test_tone").unwrap();
    let mut run = |channels: usize| {
        let mut buf = vec![0.0f32; 4800 * channels];
        engine.process(&mut buf, channels);
        buf
    };
    assert!(peak(&run(2)) < 1e-6);
    tone.set(1.0);
    let master = run(2);
    assert!(peak(&master) > 0.05, "{}", peak(&master));
    // Headphones only: the master goes quiet (once the limiter's look
    // ahead has played out), channels 3 and 4 beep.
    tone.set(2.0);
    run(4);
    let four = run(4);
    let main: Vec<f32> = four.chunks(4).flat_map(|f| [f[0], f[1]]).collect();
    let phones: Vec<f32> = four.chunks(4).flat_map(|f| [f[2], f[3]]).collect();
    assert!(peak(&main) < 1e-6, "{}", peak(&main));
    assert!(peak(&phones) > 0.01, "{}", peak(&phones));
    tone.set(0.0);
    run(2);
    assert!(peak(&run(2)) < 1e-6);
}

#[test]
fn the_microphone_is_heard_while_talkover_is_on() {
    let (reg, mut engine, _input) = setup();
    let mic = |k: &str| reg.get("[Microphone]", k).unwrap();
    assert!(!mic("input_configured").get_bool());
    let (feed, mut tx) = mic_feed();
    assert!(engine.set_input(MICROPHONE, Some(feed)).is_none());
    assert!(mic("input_configured").get_bool());
    // Off: nothing in the main mix, though the meter shows the voice.
    let off = talk(&mut engine, &mut tx, 0.3, sine(1000.0, 0.5));
    assert!(peak(&off) < 1e-4, "{}", peak(&off));
    assert!(mic("VuMeter").get() > 0.8);
    // On: the voice plays at its level.
    mic("talkover").set_bool(true);
    let on = talk(&mut engine, &mut tx, 0.3, sine(1000.0, 0.5));
    let level = level_at(&on[on.len() / 2..], 1000.0);
    assert!((level - 0.5).abs() < 0.03, "{level}");
    // Its fader, gain and kills apply.
    mic("volume").set(0.5);
    mic("pregain").set(0.5);
    let quieter = talk(&mut engine, &mut tx, 0.3, sine(1000.0, 0.5));
    let level = level_at(&quieter[quieter.len() / 2..], 1000.0);
    assert!((level - 0.125).abs() < 0.01, "{level}");
    reg.get("[EqualizerRack1_[Microphone]_Effect1]", "button_parameter2")
        .unwrap()
        .set_bool(true);
    let killed = talk(&mut engine, &mut tx, 0.3, sine(1000.0, 0.5));
    assert!(level_at(&killed[killed.len() / 2..], 1000.0) < 0.01);
    // Without a device it goes quiet and says so.
    assert!(engine.set_input(MICROPHONE, None).is_some());
    assert!(!mic("input_configured").get_bool());
}

#[test]
fn a_hardware_synth_plays_from_the_instrument_input() {
    let (reg, mut engine, _input) = setup();
    let ins = |k: &str| reg.get("[Instrument1]", k).unwrap();
    let mut link = engine
        .take_hardware_links()
        .expect("hardware links")
        .remove(0);
    let mut notes = engine.take_note_input(0).expect("note input");
    let (feed, mut tx) = mic_feed();
    engine.set_input(INSTRUMENT, Some(feed));
    // The instrument deck: deck 1 plays the Instrument input.
    reg.get("[Channel1]", "live_input")
        .unwrap()
        .set((INSTRUMENT + 1) as f64);
    // No synth: the input is read and let go, nothing is heard.
    let none = talk(&mut engine, &mut tx, 0.2, sine(1000.0, 0.5));
    assert!(peak(&none) < 1e-4, "{}", peak(&none));
    assert!(!ins("input_configured").get_bool());
    // With one, what comes in is the instrument's sound, and its notes
    // and knobs go out on the synth's channel.
    let config = crate::hardware_synth::HardwareConfig {
        port: "Synth".into(),
        channel: 2,
        ccs: vec![Some(74)],
        lsbs: Vec::new(),
        ..Default::default()
    };
    let slot = crate::hardware_synth::Slot::for_test(&config);
    link.slots.push(Some(slot)).unwrap();
    // Loading it sends no knobs (its patch stays); a knob moved after
    // does.
    talk(&mut engine, &mut tx, 0.05, sine(1000.0, 0.5));
    ins("parameter1").set(1.0);
    assert!(notes.send([0x90, 60, 100]));
    let on = talk(&mut engine, &mut tx, 0.3, sine(1000.0, 0.5));
    let level = level_at(&on[on.len() / 2..], 1000.0);
    assert!((level - 0.5).abs() < 0.05, "{level}");
    assert!(ins("input_configured").get_bool());
    let mut sent = Vec::new();
    while let Ok(m) = link.rx.pop() {
        sent.push(m.data);
    }
    assert!(sent.contains(&[0xB2, 74, 127]), "{sent:?}");
    assert!(sent.contains(&[0x92, 60, 100]), "{sent:?}");
    // Its gain turned up past full scale: the limiter holds it at
    // -1 dBFS, under the master's own ceiling.
    ins("hardware_gain").set(4.0);
    let loud = talk(&mut engine, &mut tx, 0.3, sine(1000.0, 0.5));
    let peak = loud[loud.len() / 2..]
        .iter()
        .fold(0.0f32, |m, s| m.max(s.abs()));
    assert!(peak > 0.8 && peak <= 0.9, "{peak}");
}

#[test]
fn two_decks_play_their_own_instruments_at_once() {
    use crate::inputs::{instrument_group, INSTRUMENT_2};
    let (reg, mut engine, _input) = setup();
    let mut links = engine.take_hardware_links().expect("hardware links");
    // A hardware synth on each of the first two instruments, each coming
    // in on its own input at its own pitch.
    let (feed1, mut tx1) = mic_feed();
    let (feed2, mut tx2) = mic_feed();
    engine.set_input(INSTRUMENT, Some(feed1));
    engine.set_input(INSTRUMENT_2, Some(feed2));
    for (n, link) in links.iter_mut().take(2).enumerate() {
        let config = crate::hardware_synth::HardwareConfig {
            port: format!("Synth {n}"),
            channel: n as u8,
            ..Default::default()
        };
        let slot = crate::hardware_synth::Slot::for_test(&config);
        link.slots.push(Some(slot)).unwrap();
    }
    // Deck 1 plays [Instrument1], deck 2 [Instrument2]: picking the second
    // doesn't take the first off its deck.
    let live = |d: &str| reg.get(d, "live_input").unwrap();
    live("[Channel1]").set((INSTRUMENT + 1) as f64);
    live("[Channel2]").set((INSTRUMENT_2 + 1) as f64);
    let (a, b) = (sine(440.0, 0.3), sine(1000.0, 0.3));
    let mut out = Vec::new();
    let mut buf = vec![0.0f32; 512 * 2];
    let mut n = 0;
    for _ in 0..(0.4 * SR / 512.0).ceil() as usize {
        for _ in 0..512 {
            let (x, y) = (a(n), b(n));
            n += 1;
            for _ in 0..2 {
                let _ = tx1.push(x);
                let _ = tx2.push(y);
            }
        }
        engine.process(&mut buf, 2);
        out.extend_from_slice(&buf);
    }
    assert_eq!(live("[Channel1]").get(), (INSTRUMENT + 1) as f64);
    assert_eq!(live("[Channel2]").get(), (INSTRUMENT_2 + 1) as f64);
    for g in [instrument_group(0), instrument_group(1)] {
        assert!(reg.get(g, "input_configured").unwrap().get_bool(), "{g}");
    }
    let tail = &out[out.len() / 2..];
    assert!(level_at(tail, 440.0) > 0.05, "{}", level_at(tail, 440.0));
    assert!(level_at(tail, 1000.0) > 0.05, "{}", level_at(tail, 1000.0));
}

#[test]
fn the_music_ducks_under_the_microphone() {
    let (reg, mut engine, mut input) = setup();
    let deck = |k: &str| reg.get("[Channel1]", k).unwrap();
    load(&mut input, 0, long_tone_track(440.0, "Am", 10.0));
    run(&mut engine, 0.05);
    deck("play").set_bool(true);
    let (feed, mut tx) = mic_feed();
    engine.set_input(MICROPHONE, Some(feed));
    reg.get("[Microphone]", "talkover").unwrap().set_bool(true);
    let quiet = talk(&mut engine, &mut tx, 0.5, |_| 0.0);
    let music = level_at(&quiet[quiet.len() / 2..], 440.0);
    assert!(music > 0.3, "{music}");
    // Auto (the default): talking takes the music 12 dB down.
    let talking = talk(&mut engine, &mut tx, 0.5, sine(1000.0, 0.3));
    let ducked = level_at(&talking[talking.len() / 2..], 440.0);
    assert!((ducked / music - 0.25).abs() < 0.03, "{}", ducked / music);
    // It comes back up once the DJ stops talking.
    let after = talk(&mut engine, &mut tx, 3.0, |_| 0.0);
    let back = level_at(&after[after.len() - 24_000 * 2..], 440.0);
    assert!((back / music - 1.0).abs() < 0.03, "{}", back / music);
    // Off: talking leaves the music alone.
    reg.get("[Master]", "talkover_ducking").unwrap().set(0.0);
    let talking = talk(&mut engine, &mut tx, 0.5, sine(1000.0, 0.3));
    let level = level_at(&talking[talking.len() / 2..], 440.0);
    assert!((level / music - 1.0).abs() < 0.03, "{}", level / music);
}

#[test]
fn the_microphone_has_its_own_effects() {
    let (reg, mut engine, mut input) = setup();
    let mic_unit = crate::effect_unit_group(crate::MIC_FX_UNIT);
    let unit = |k: &str| reg.get(&mic_unit, k).unwrap();
    // The second slot starts with Echo; it is routed to the mic.
    let echo_slot = crate::effect_group(crate::MIC_FX_UNIT, 1);
    let echo = |k: &str| reg.get(&echo_slot, k).unwrap();
    assert_eq!(echo("loaded_effect").get(), 1.0);
    assert!(unit("group_[Microphone]_enable").get_bool());
    let (feed, mut tx) = mic_feed();
    engine.set_input(MICROPHONE, Some(feed));
    reg.get("[Microphone]", "talkover").unwrap().set_bool(true);
    reg.get("[Master]", "talkover_ducking").unwrap().set(0.0);
    // A word, then silence: the dry mic stops with it.
    let word = |n: usize| if n < 4800 { sine(1000.0, 0.5)(n) } else { 0.0 };
    let dry = talk(&mut engine, &mut tx, 1.2, word);
    assert!(peak(&dry[14_400..]) < 1e-3);
    // With the echo on, it repeats.
    echo("enabled").set_bool(true);
    let wet = talk(&mut engine, &mut tx, 1.2, word);
    assert!(peak(&wet[14_400..]) > 0.1, "{}", peak(&wet[14_400..]));

    // The decks' sound doesn't change, even routed to this unit: it only
    // takes the inputs.
    echo("enabled").set_bool(false);
    load(&mut input, 0, tone_track(440.0, "Am"));
    run(&mut engine, 0.05);
    reg.get("[Channel1]", "play").unwrap().set_bool(true);
    talk(&mut engine, &mut tx, 1.0, |_| 0.0);
    let before = talk(&mut engine, &mut tx, 0.3, |_| 0.0);
    unit("group_[Channel1]_enable").set_bool(true);
    let after = talk(&mut engine, &mut tx, 0.3, |_| 0.0);
    let (a, b) = (level_at(&before, 440.0), level_at(&after, 440.0));
    assert!((a - b).abs() < 0.01, "{a} {b}");
    // Nor do the decks' units reach the mic.
    assert!(reg
        .get("[EffectRack1_EffectUnit1]", "group_[Microphone]_enable")
        .is_some());
}

#[test]
fn the_auxiliary_input_joins_the_music() {
    use crate::inputs::MIXER;
    let (reg, mut engine, _input) = setup();
    let aux = |k: &str| reg.get("[Auxiliary1]", k).unwrap();
    reg.get("[Channel1]", "live_input")
        .unwrap()
        .set(MIXER as f64);
    // Off from the start, and under Mixxx 2.3's name too.
    assert!(!aux("main_mix").get_bool());
    assert!(!aux("master").get_bool());
    let (feed, mut tx) = mic_feed();
    engine.set_input(AUXILIARY, Some(feed));
    let out = talk(&mut engine, &mut tx, 0.3, sine(500.0, 0.4));
    assert!(peak(&out[out.len() / 2..]) < 1e-4);
    aux("master").set_bool(true);
    assert!(aux("main_mix").get_bool());
    let out = talk(&mut engine, &mut tx, 0.3, sine(500.0, 0.4));
    let level = level_at(&out[out.len() / 2..], 500.0);
    assert!((level - 0.4).abs() < 0.03, "{level}");
    aux("main_mix").set_bool(false);
    let out = talk(&mut engine, &mut tx, 0.3, sine(500.0, 0.4));
    assert!(peak(&out[out.len() / 2..]) < 1e-4);
}

#[test]
fn eight_auxiliary_inputs_start_off_and_pan() {
    use crate::inputs::{AUXILIARY_8, NUM_AUXILIARIES};
    let (reg, mut engine, _input) = setup();
    for n in 1..=NUM_AUXILIARIES {
        let g = format!("[Auxiliary{n}]");
        for k in ["main_mix", "solo", "pan", "pfl", "mute"] {
            let c = reg.get(&g, k).unwrap_or_else(|| panic!("{g},{k}"));
            assert_eq!(c.get(), 0.0, "{g},{k} starts off");
        }
        // Through the deck's effects, as a track is.
        assert!(reg.get(&g, "fx").unwrap().get_bool(), "{g},fx starts on");
    }
    let aux = |k: &str| reg.get("[Auxiliary8]", k).unwrap();
    reg.get("[Channel1]", "live_input")
        .unwrap()
        .set(crate::inputs::MIXER as f64);
    let (feed, mut tx) = mic_feed();
    engine.set_input(AUXILIARY_8, Some(feed));
    assert!(aux("input_configured").get_bool());
    let out = talk(&mut engine, &mut tx, 0.3, sine(500.0, 0.4));
    assert!(peak(&out[out.len() / 2..]) < 1e-4);
    aux("main_mix").set_bool(true);
    let out = talk(&mut engine, &mut tx, 0.3, sine(500.0, 0.4));
    let tail = &out[out.len() / 2..];
    let right: Vec<f32> = tail[1..].iter().step_by(2).copied().collect();
    assert!((level_at(tail, 500.0) - 0.4).abs() < 0.03);
    assert!(peak(&right) > 0.35);
    // Hard left: the right side goes quiet, the left stays as it was.
    aux("pan").set(-1.0);
    let out = talk(&mut engine, &mut tx, 0.3, sine(500.0, 0.4));
    let tail = &out[out.len() / 2..];
    let right: Vec<f32> = tail[1..].iter().step_by(2).copied().collect();
    assert!((level_at(tail, 500.0) - 0.4).abs() < 0.03);
    assert!(peak(&right) < 1e-4, "{}", peak(&right));
    // It can be what is recorded.
    let source = reg.get("[Master]", "record_source").unwrap();
    source.set(NUM_AUXILIARIES as f64);
    assert_eq!(source.get(), NUM_AUXILIARIES as f64);
    // A deck can play it too, as live input 10.
    let live = reg.get("[Channel1]", "live_input").unwrap();
    live.set((AUXILIARY_8 + 1) as f64);
    assert_eq!(live.get(), (AUXILIARY_8 + 1) as f64);
}

/// Runs the engine for `seconds` with a 500 Hz tone coming into
/// Auxiliary 1 and a 700 Hz one into Auxiliary 2; returns the output.
fn two_strips(engine: &mut Engine, tx: &mut [rtrb::Producer<f32>; 2], seconds: f64) -> Vec<f32> {
    let tones = [sine(500.0, 0.4), sine(700.0, 0.4)];
    let mut out = Vec::new();
    let mut buf = vec![0.0f32; 512 * 2];
    let mut n = 0;
    for _ in 0..(seconds * SR / 512.0).ceil() as usize {
        for _ in 0..512 {
            for (t, tone) in tx.iter_mut().zip(&tones) {
                let v = tone(n);
                let _ = t.push(v);
                let _ = t.push(v);
            }
            n += 1;
        }
        engine.process(&mut buf, 2);
        out.extend_from_slice(&buf);
    }
    out
}

#[test]
fn a_deck_plays_the_mixer_strips_summed() {
    use crate::inputs::{AUXILIARY_2, MIXER};
    let (reg, mut engine, _input) = setup();
    let aux = |n: usize, k: &str| reg.get(&format!("[Auxiliary{n}]"), k).unwrap();
    let ch = |k: &str| reg.get("[Channel1]", k).unwrap();
    let (f1, t1) = mic_feed();
    let (f2, t2) = mic_feed();
    engine.set_input(AUXILIARY, Some(f1));
    engine.set_input(AUXILIARY_2, Some(f2));
    let mut tx = [t1, t2];
    let levels = |out: &[f32]| {
        let tail = &out[out.len() / 2..];
        (level_at(tail, 500.0), level_at(tail, 700.0))
    };
    ch("live_input").set(MIXER as f64);
    assert_eq!(ch("live_input").get(), MIXER as f64);
    // New strips are off: the Mixer is silent.
    let out = two_strips(&mut engine, &mut tx, 0.3);
    assert!(peak(&out[out.len() / 2..]) < 1e-4);
    // Both on: both play through the deck, each once.
    aux(1, "main_mix").set_bool(true);
    aux(2, "main_mix").set_bool(true);
    let (a, b) = levels(&two_strips(&mut engine, &mut tx, 0.4));
    assert!(a > 0.1 && b > 0.1, "{a} {b}");
    assert!((a - b).abs() < 0.03, "{a} {b}");
    assert!(ch("vu_meter").get() > 0.5);
    // A strip's fader and the deck's fader, the Mixer's master.
    aux(2, "volume").set(0.0);
    two_strips(&mut engine, &mut tx, 0.1);
    let (a2, b2) = levels(&two_strips(&mut engine, &mut tx, 0.3));
    assert!((a2 - a).abs() < 0.03 && b2 < 0.01, "{a2} {b2}");
    aux(2, "volume").set(1.0);
    // Solo beats off and leaves only the soloed strips.
    aux(2, "main_mix").set_bool(false);
    aux(2, "solo").set_bool(true);
    two_strips(&mut engine, &mut tx, 0.1);
    let (a3, b3) = levels(&two_strips(&mut engine, &mut tx, 0.3));
    assert!(a3 < 0.01 && b3 > 0.1, "{a3} {b3}");
    aux(2, "solo").set_bool(false);
    aux(2, "main_mix").set_bool(true);
    // Muted, a strip is silent.
    aux(1, "mute").set_bool(true);
    two_strips(&mut engine, &mut tx, 0.1);
    let (a4, b4) = levels(&two_strips(&mut engine, &mut tx, 0.3));
    assert!(a4 < 0.01 && b4 > 0.1, "{a4} {b4}");
    aux(1, "mute").set_bool(false);
    ch("volume").set(0.0);
    two_strips(&mut engine, &mut tx, 0.1);
    let out = two_strips(&mut engine, &mut tx, 0.3);
    assert!(peak(&out[out.len() / 2..]) < 1e-3);
    // Off the deck, the strips that are on stay quiet: they are heard
    // only through a deck playing the Mixer.
    ch("volume").set(1.0);
    ch("live_input").set(0.0);
    two_strips(&mut engine, &mut tx, 0.1);
    let out = two_strips(&mut engine, &mut tx, 0.3);
    assert!(peak(&out[out.len() / 2..]) < 1e-4);
}

/// The peak of deck 1 playing the Mixer well after a burst into
/// strips 1 and 2, with deck 1's unit on Echo and each strip's `fx` as
/// given.
fn mixer_echo_tail(fx: [bool; 2]) -> f32 {
    use crate::inputs::{AUXILIARY_2, MIXER};
    let (reg, mut engine, _input) = setup();
    let c = |g: &str, k: &str| reg.get(g, k).unwrap();
    let (f1, mut t1) = mic_feed();
    let (f2, mut t2) = mic_feed();
    engine.set_input(AUXILIARY, Some(f1));
    engine.set_input(AUXILIARY_2, Some(f2));
    c("[Channel1]", "live_input").set(MIXER as f64);
    for (n, on) in [1, 2].into_iter().zip(fx) {
        let g = format!("[Auxiliary{n}]");
        c(&g, "main_mix").set_bool(true);
        c(&g, "fx").set_bool(on);
    }
    let unit = "[EffectRack1_EffectUnit1]";
    let slot = "[EffectRack1_EffectUnit1_Effect1]";
    c(unit, "enabled").set_bool(true);
    c(unit, "group_[Channel1]_enable").set_bool(true);
    c(slot, "loaded_effect").set(1.0);
    c(slot, "meta").set(0.8);
    c(slot, "enabled").set_bool(true);
    c(unit, "mix").set(0.5);
    let (a, b) = (sine(500.0, 0.4), sine(700.0, 0.4));
    let mut out = Vec::new();
    let mut buf = vec![0.0f32; 512 * 2];
    let mut n = 0;
    for _ in 0..(1.5 * SR / 512.0) as usize {
        for _ in 0..512 {
            let on = n < 9_600;
            let (x, y) = if on { (a(n), b(n)) } else { (0.0, 0.0) };
            for _ in 0..2 {
                let _ = t1.push(x);
                let _ = t2.push(y);
            }
            n += 1;
        }
        engine.process(&mut buf, 2);
        out.extend_from_slice(&buf);
    }
    assert!(peak(&out[2_048 * 2..9_000 * 2]) > 0.3, "the burst is heard");
    peak(&out[(SR as usize / 2) * 2..])
}

#[test]
fn only_mixer_strips_with_fx_on_go_through_the_decks_effects() {
    // Either strip with FX on echoes on after the burst.
    assert!(mixer_echo_tail([true, false]) > 0.01);
    assert!(mixer_echo_tail([false, true]) > 0.01);
    // With FX off on both, the deck's echo hears nothing.
    let dry = mixer_echo_tail([false, false]);
    assert!(dry < 1e-4, "{dry}");
}

#[test]
fn a_mixer_channel_goes_through_the_decks_effects_by_default() {
    // As the app does it: the Mixer on deck 1, a channel switched on,
    // the deck's first effect (Reverb) ON with its D/W up; the channel's
    // FX is left as it starts.
    use crate::inputs::MIXER;
    let (reg, mut engine, _input) = setup();
    let c = |g: &str, k: &str| reg.get(g, k).unwrap();
    let (feed, mut tx) = mic_feed();
    engine.set_input(AUXILIARY, Some(feed));
    c("[Channel1]", "live_input").set(MIXER as f64);
    c("[Auxiliary1]", "main_mix").set_bool(true);
    let slot = "[EffectRack1_EffectUnit1_Effect1]";
    c(slot, "enabled").set_bool(true);
    c(slot, "meta").set(0.8);
    let a = sine(500.0, 0.4);
    let mut out = Vec::new();
    let mut buf = vec![0.0f32; 512 * 2];
    let mut n = 0;
    for _ in 0..(1.5 * SR / 512.0) as usize {
        for _ in 0..512 {
            let x = if n < 9_600 { a(n) } else { 0.0 };
            for _ in 0..2 {
                let _ = tx.push(x);
            }
            n += 1;
        }
        engine.process(&mut buf, 2);
        out.extend_from_slice(&buf);
    }
    let tail = peak(&out[(SR as usize / 2) * 2..]);
    assert!(tail > 0.01, "the reverb rings on after the burst: {tail}");
}

#[test]
fn the_mic_as_a_mixer_strip_talks_over_and_ducks_the_rest() {
    use crate::inputs::MIXER;
    let (reg, mut engine, mut input) = setup();
    let c = |g: &str, k: &str| reg.get(g, k).unwrap();
    // Music on deck 2; deck 1 plays the Mixer, Aux 1 on it with a tone.
    load(&mut input, 1, long_tone_track(440.0, "Am", 10.0));
    run(&mut engine, 0.05);
    c("[Channel2]", "play").set_bool(true);
    let (fm, mut tm) = mic_feed();
    let (fa, mut ta) = mic_feed();
    engine.set_input(MICROPHONE, Some(fm));
    engine.set_input(AUXILIARY, Some(fa));
    c("[Channel1]", "live_input").set(MIXER as f64);
    c("[Auxiliary1]", "main_mix").set_bool(true);
    assert!(!c("[Microphone]", "mixer").get_bool(), "off by default");
    c("[Microphone]", "mixer").set_bool(true);
    let mut play = |engine: &mut Engine, seconds: f64, voice: bool| {
        let (v, a) = (sine(1000.0, 0.3), sine(700.0, 0.3));
        let mut out = Vec::new();
        let mut buf = vec![0.0f32; 512 * 2];
        let mut n = 0;
        for _ in 0..(seconds * SR / 512.0).ceil() as usize {
            for _ in 0..512 {
                let x = if voice { v(n) } else { 0.0 };
                for _ in 0..2 {
                    let _ = tm.push(x);
                    let _ = ta.push(a(n));
                }
                n += 1;
            }
            engine.process(&mut buf, 2);
            out.extend_from_slice(&buf);
        }
        let tail = out[out.len() / 2..].to_vec();
        [440.0, 700.0, 1000.0].map(|hz| level_at(&tail, hz))
    };
    let [music, strip, _] = play(&mut engine, 0.6, false);
    assert!(music > 0.2 && strip > 0.1, "{music} {strip}");
    // The MIC button: the voice comes through the Mixer's deck, the
    // music on deck 2 ducks, and the Mixer's other strips don't.
    c("[Microphone]", "talkover").set_bool(true);
    let [ducked, strip_on, voice] = play(&mut engine, 0.6, true);
    assert!(voice > 0.1, "{voice}");
    assert!((ducked / music - 0.25).abs() < 0.05, "{}", ducked / music);
    assert!(
        (strip_on / strip - 1.0).abs() < 0.05,
        "{}",
        strip_on / strip
    );
    // Through the Mixer's deck, so its fader takes the voice down too,
    // and the voice isn't also on its own channel.
    c("[Channel1]", "volume").set(0.0);
    play(&mut engine, 0.2, true);
    let [_, _, gone] = play(&mut engine, 0.4, true);
    assert!(gone < 0.005, "{gone}");
    c("[Channel1]", "volume").set(1.0);
    // MIC off: no voice, wherever it is.
    c("[Microphone]", "talkover").set_bool(false);
    play(&mut engine, 0.2, true);
    let [_, _, off] = play(&mut engine, 0.4, true);
    assert!(off < 0.005, "{off}");
}

#[test]
fn a_mixer_strip_cues_in_the_headphones() {
    use crate::inputs::MIXER;
    let (reg, mut engine, _input) = setup();
    let (feed, mut tx) = mic_feed();
    engine.set_input(AUXILIARY, Some(feed));
    reg.get("[Channel1]", "live_input")
        .unwrap()
        .set(MIXER as f64);
    // Off in the Mixer, yet heard in the headphones: cue is pre-fader.
    reg.get("[Auxiliary1]", "pfl").unwrap().set_bool(true);
    run(&mut engine, 0.05);
    talk(&mut engine, &mut tx, 0.3, sine(500.0, 0.4));
    assert!(engine.inputs[AUXILIARY].pfl);
    assert!(engine.inputs[AUXILIARY].in_mixer);
}

#[test]
fn an_aux_input_left_on_is_quiet_without_a_deck() {
    use crate::inputs::MIXER;
    let (reg, mut engine, _input) = setup();
    let aux = |k: &str| reg.get("[Auxiliary1]", k).unwrap();
    let (feed, mut tx) = mic_feed();
    engine.set_input(AUXILIARY, Some(feed));
    aux("main_mix").set_bool(true);
    aux("pfl").set_bool(true);
    // On, but no deck plays the Mixer or the input: not heard, not cued.
    let out = talk(&mut engine, &mut tx, 0.3, sine(500.0, 0.4));
    assert!(peak(&out[out.len() / 2..]) < 1e-4);
    assert!(!engine.inputs[AUXILIARY].pfl);
    // A deck playing the Mixer brings it in.
    reg.get("[Channel1]", "live_input")
        .unwrap()
        .set(MIXER as f64);
    let out = talk(&mut engine, &mut tx, 0.3, sine(500.0, 0.4));
    assert!(level_at(&out[out.len() / 2..], 500.0) > 0.1);
}

#[test]
fn the_instrument_joins_the_mixer_when_asked() {
    use crate::inputs::{INSTRUMENT, MIXER};
    let (reg, mut engine, _input) = setup();
    let inst = |k: &str| reg.get("[Instrument1]", k).unwrap();
    // A strip's controls, as the aux inputs have.
    for k in ["pan", "solo", "fx", "peak_db"] {
        assert!(reg.get("[Instrument1]", k).is_some(), "{k}");
    }
    reg.get("[Channel1]", "live_input")
        .unwrap()
        .set(MIXER as f64);
    run(&mut engine, 0.05);
    assert!(!engine.inputs[INSTRUMENT].in_mixer);
    inst("mixer").set_bool(true);
    run(&mut engine, 0.05);
    assert!(engine.inputs[INSTRUMENT].in_mixer);
}

#[test]
fn the_session_plays_on_its_own_channel() {
    use crate::inputs::{SessionSource, MIXER};
    struct Steady;
    impl SessionSource for Steady {
        fn render(&mut self, out: &mut [[f32; 2]]) {
            out.fill([0.25; 2]);
        }
    }
    let (reg, mut engine, _input) = setup();
    let ses = |k: &str| reg.get("[Session1]", k).unwrap();
    assert!(!ses("input_configured").get_bool());
    assert!(engine.set_session(Some(Box::new(Steady))).is_none());
    assert!(ses("input_configured").get_bool());
    // Off until the channel is turned on, as the aux inputs are.
    assert!(run(&mut engine, 0.2) < 1e-4);
    ses("main_mix").set_bool(true);
    run(&mut engine, 0.05);
    assert!(run(&mut engine, 0.2) > 0.1, "the Session is heard");
    // A deck playing the Mixer doesn't take it: it has its own channel.
    reg.get("[Channel1]", "live_input")
        .unwrap()
        .set(MIXER as f64);
    run(&mut engine, 0.05);
    assert!(run(&mut engine, 0.2) > 0.1);
    // Its fader turns it down.
    ses("volume").set(0.0);
    run(&mut engine, 0.1);
    assert!(run(&mut engine, 0.2) < 1e-4);
    assert!(engine.set_session(None).is_some());
    assert!(!ses("input_configured").get_bool());
}

#[test]
fn a_deck_plays_the_session_mix_through_its_channel() {
    use crate::inputs::{SessionSource, SESSION_LIVE};
    struct Steady;
    impl SessionSource for Steady {
        fn render(&mut self, out: &mut [[f32; 2]]) {
            out.fill([0.25; 2]);
        }
    }
    let (reg, mut engine, _input) = setup();
    let ses = |k: &str| reg.get("[Session1]", k).unwrap();
    let ch = |d: usize, k: &str| reg.get(&format!("[Channel{d}]"), k).unwrap();
    engine.set_session(Some(Box::new(Steady)));
    ses("main_mix").set_bool(true);
    run(&mut engine, 0.05);
    assert!(run(&mut engine, 0.2) > 0.1);
    // On deck 2 it plays through the deck: the deck's fader is its level,
    // and its own channel is quiet (the Session isn't heard twice).
    ch(2, "live_input").set(SESSION_LIVE as f64);
    run(&mut engine, 0.05);
    assert_eq!(ch(2, "live_input").get(), SESSION_LIVE as f64);
    assert!(run(&mut engine, 0.2) > 0.1, "the Session plays on deck 2");
    assert!(ch(2, "vu_meter").get() > 0.1);
    // No auto trim: the Session has its own levels.
    assert_eq!(ch(2, "live_trim").get(), 0.0);
    ch(2, "volume").set(0.0);
    run(&mut engine, 0.1);
    assert!(
        run(&mut engine, 0.2) < 1e-4,
        "the deck's fader turns it down"
    );
    // Picked on deck 3, it leaves deck 2.
    ch(2, "volume").set(1.0);
    ch(3, "live_input").set(SESSION_LIVE as f64);
    run(&mut engine, 0.05);
    assert_eq!(ch(2, "live_input").get(), 0.0);
    assert!(run(&mut engine, 0.2) > 0.1);
    // Off the deck, back on its own channel.
    ch(3, "live_input").set(0.0);
    run(&mut engine, 0.1);
    assert!(run(&mut engine, 0.2) > 0.1);
    ses("volume").set(0.0);
    run(&mut engine, 0.1);
    assert!(run(&mut engine, 0.2) < 1e-4);
}

#[test]
fn a_deck_plays_one_session_track_from_its_lane() {
    use crate::inputs::{SessionLanes, SessionSource, SESSION_TRACK_LIVE};
    use std::sync::{Arc, Mutex};
    /// Track 0 at 0.2 in the main mix, unless a deck wants it: then at 0.3
    /// in that deck's lane.
    struct Lanes(Arc<Mutex<[Option<usize>; crate::NUM_DECKS]>>);
    impl SessionSource for Lanes {
        fn render(&mut self, out: &mut [[f32; 2]]) {
            out.fill([0.2; 2]);
        }
        fn render_lanes(
            &mut self,
            out: &mut [[f32; 2]],
            lanes: &mut SessionLanes,
            cue: &mut [[f32; 2]],
            wants: [Option<usize>; crate::NUM_DECKS],
        ) {
            cue[..out.len()].fill([0.0; 2]);
            *self.0.lock().unwrap() = wants;
            let shown = wants.contains(&Some(0));
            out.fill(if shown { [0.0; 2] } else { [0.2; 2] });
            for (d, lane) in lanes.iter_mut().enumerate() {
                let v = if wants[d] == Some(0) { 0.3 } else { 0.0 };
                lane[..out.len()].fill([v; 2]);
            }
        }
    }
    let (reg, mut engine, _input) = setup();
    let ses = |k: &str| reg.get("[Session1]", k).unwrap();
    let ch = |d: usize, k: &str| reg.get(&format!("[Channel{d}]"), k).unwrap();
    let seen = Arc::new(Mutex::new([None; crate::NUM_DECKS]));
    engine.set_session(Some(Box::new(Lanes(seen.clone()))));
    ses("main_mix").set_bool(true);
    run(&mut engine, 0.05);
    assert!(run(&mut engine, 0.2) > 0.1);
    // Track 1 on deck 2: the Session is asked for it in deck 2's lane,
    // and the deck plays it through its fader.
    ch(2, "session_track").set(1.0);
    ch(2, "live_input").set(SESSION_TRACK_LIVE as f64);
    run(&mut engine, 0.1);
    assert_eq!(*seen.lock().unwrap(), [None, Some(0), None, None]);
    assert!(run(&mut engine, 0.2) > 0.1, "the track plays on deck 2");
    assert!(ch(2, "vu_meter").get() > 0.1);
    assert_eq!(ch(2, "live_trim").get(), 0.0, "no auto trim");
    ch(2, "volume").set(0.0);
    run(&mut engine, 0.1);
    assert!(
        run(&mut engine, 0.2) < 1e-4,
        "the deck's fader is its level"
    );
    // Another Session track on deck 3 doesn't take deck 2's.
    ch(3, "session_track").set(2.0);
    ch(3, "live_input").set(SESSION_TRACK_LIVE as f64);
    run(&mut engine, 0.1);
    assert_eq!(ch(2, "live_input").get(), SESSION_TRACK_LIVE as f64);
    assert_eq!(*seen.lock().unwrap(), [None, Some(0), Some(1), None]);
    // The same track on deck 3 moves it there.
    ch(3, "live_input").set(0.0);
    run(&mut engine, 0.05);
    ch(3, "session_track").set(1.0);
    ch(3, "live_input").set(SESSION_TRACK_LIVE as f64);
    run(&mut engine, 0.1);
    assert_eq!(ch(2, "live_input").get(), 0.0);
    assert_eq!(*seen.lock().unwrap(), [None, None, Some(0), None]);
    // Unloaded, the Session gets it back.
    ch(3, "live_input").set(0.0);
    run(&mut engine, 0.1);
    assert_eq!(*seen.lock().unwrap(), [None; crate::NUM_DECKS]);
    assert!(run(&mut engine, 0.2) > 0.1);
}

#[test]
fn a_mixer_channel_plays_the_mixer_decks_groove_box() {
    use crate::inputs::{AUXILIARIES, MIXER};
    let (reg, mut engine, _input) = setup();
    let aux = |k: &str| reg.get("[Auxiliary3]", k).unwrap();
    let ch = |k: &str| reg.get("[Channel2]", k).unwrap();
    ch("live_input").set(MIXER as f64);
    aux("main_mix").set_bool(true);
    // No strip takes the Groove Box: the Mixer is silent.
    ch("play").set_bool(true);
    assert!(run(&mut engine, 0.3) < 1e-4);
    ch("play").set_bool(false);
    engine.set_input_groove(AUXILIARIES[2], true);
    assert!(aux("input_configured").get_bool());
    run(&mut engine, 0.05);
    // PLAY in its GROOVE view starts it.
    ch("play").set_bool(true);
    assert!(run(&mut engine, 0.5) > 0.05, "the groove is heard");
    // The deck stays the Mixer, not a Groove Box deck.
    assert!(!reg.get("[Groove2]", "enabled").unwrap().get_bool());
    // The strip's fader turns it down.
    aux("volume").set(0.0);
    run(&mut engine, 0.1);
    let quiet = run(&mut engine, 0.5);
    assert!(quiet < 1e-3, "{quiet}");
    // Without a deck playing the Mixer it renders nothing.
    aux("volume").set(1.0);
    ch("live_input").set(0.0);
    run(&mut engine, 0.1);
    assert!(run(&mut engine, 0.3) < 1e-4);
}

#[test]
fn a_deck_plays_a_live_input_through_its_channel() {
    let (reg, mut engine, mut input) = setup();
    let aux = |k: &str| reg.get("[Auxiliary1]", k).unwrap();
    let ch = |d: usize, k: &str| reg.get(&format!("[Channel{d}]"), k).unwrap();
    let (feed, mut tx) = mic_feed();
    engine.set_input(AUXILIARY, Some(feed));
    // The aux's own channel is off: nothing is heard.
    let out = talk(&mut engine, &mut tx, 0.3, sine(500.0, 0.4));
    assert!(peak(&out[out.len() / 2..]) < 1e-4);
    // On deck 2 it plays through the deck's channel, play or not, and
    // the deck's track is ejected.
    load(&mut input, 1, short_track(120.0, 4.0));
    run(&mut engine, 0.05);
    ch(2, "live_input").set(2.0);
    let out = talk(&mut engine, &mut tx, 0.4, sine(500.0, 0.4));
    assert!(!ch(2, "track_loaded").get_bool());
    let level = level_at(&out[out.len() / 2..], 500.0);
    assert!(level > 0.1, "{level}");
    // The deck's meters show it, with no track loaded.
    assert!(ch(2, "vu_meter").get() > 0.5, "{}", ch(2, "vu_meter").get());
    assert!(ch(2, "vu_meter_left").get() > 0.5);
    assert!(ch(2, "vu_meter_right").get() > 0.5);
    // The deck's fader turns it down.
    ch(2, "volume").set(0.0);
    talk(&mut engine, &mut tx, 0.1, sine(500.0, 0.4));
    let out = talk(&mut engine, &mut tx, 0.3, sine(500.0, 0.4));
    assert!(peak(&out[out.len() / 2..]) < 1e-3);
    // With the deck holding it, the aux's own switch adds nothing.
    ch(2, "volume").set(1.0);
    aux("main_mix").set_bool(true);
    let out = talk(&mut engine, &mut tx, 0.4, sine(500.0, 0.4));
    let doubled = level_at(&out[out.len() / 2..], 500.0);
    assert!((doubled - level).abs() < 0.05, "{level} {doubled}");
    aux("main_mix").set_bool(false);
    // Picked for deck 1, it leaves deck 2.
    ch(1, "live_input").set(2.0);
    talk(&mut engine, &mut tx, 0.05, sine(500.0, 0.4));
    assert_eq!(ch(2, "live_input").get(), 0.0);
    // A Groove Box picked on deck 1 takes over; eject empties the deck.
    reg.get("[Groove1]", "enabled").unwrap().set_bool(true);
    talk(&mut engine, &mut tx, 0.05, sine(500.0, 0.4));
    assert_eq!(ch(1, "live_input").get(), 0.0);
    ch(1, "live_input").set(2.0);
    talk(&mut engine, &mut tx, 0.05, sine(500.0, 0.4));
    assert!(!reg.get("[Groove1]", "enabled").unwrap().get_bool());
    ch(1, "eject").set_bool(true);
    talk(&mut engine, &mut tx, 0.05, sine(500.0, 0.4));
    ch(1, "eject").set_bool(false);
    assert_eq!(ch(1, "live_input").get(), 0.0);
    // A track loaded makes it a track deck again.
    ch(2, "live_input").set(2.0);
    talk(&mut engine, &mut tx, 0.05, sine(500.0, 0.4));
    load(&mut input, 1, short_track(120.0, 4.0));
    talk(&mut engine, &mut tx, 0.05, sine(500.0, 0.4));
    assert_eq!(ch(2, "live_input").get(), 0.0);
}

#[test]
fn a_looper_deck_records_its_input_and_plays_it_back() {
    let (reg, mut engine, mut input) = setup();
    let ch = |d: usize, k: &str| reg.get(&format!("[Channel{d}]"), k).unwrap();
    let lp = |k: &str| reg.get("[Looper2]", k).unwrap();
    let (feed, mut tx) = mic_feed();
    engine.set_input(AUXILIARY, Some(feed));
    load(&mut input, 1, short_track(120.0, 4.0));
    run(&mut engine, 0.05);
    // Picked, it takes the deck from its track and gets its memory.
    lp("enabled").set_bool(true);
    let mut supply = engine.take_looper_supply().unwrap();
    supply
        .to_engine
        .push((1, crate::looper::LooperMemory::new(SR)))
        .ok()
        .unwrap();
    lp("input").set(2.0);
    lp("length").set(1.0);
    talk(&mut engine, &mut tx, 0.05, |_| 0.0);
    assert!(!ch(2, "track_loaded").get_bool());
    assert!(lp("ready").get_bool());
    // A layer tapped records the aux from the next bar, for a bar.
    ch(2, "play").set_bool(true);
    lp("layer1_tap").set_bool(true);
    talk(&mut engine, &mut tx, 0.05, sine(500.0, 0.4));
    lp("layer1_tap").set_bool(false);
    assert_eq!(lp("layer1_state").get() as u8, crate::looper::ARMED);
    talk(&mut engine, &mut tx, 4.2, sine(500.0, 0.4));
    assert_eq!(lp("layer1_state").get() as u8, crate::looper::PLAYING);
    // With the aux quiet, the deck plays the loop.
    let out = talk(&mut engine, &mut tx, 0.5, |_| 0.0);
    let level = level_at(&out, 500.0);
    assert!(level > 0.1, "{level}");
    // A track loaded makes it a track deck again.
    load(&mut input, 1, short_track(120.0, 4.0));
    talk(&mut engine, &mut tx, 0.05, |_| 0.0);
    assert!(!lp("enabled").get_bool());
}

/// A looper recording the main mix takes nothing from a protected track,
/// and the same mix without one is looped as usual.
#[test]
fn a_looper_never_records_a_protected_track() {
    let looped = |protect: bool| {
        let (reg, mut engine, mut input) = setup();
        let ch = |d: usize, k: &str| reg.get(&format!("[Channel{d}]"), k).unwrap();
        let lp = |k: &str| reg.get("[Looper2]", k).unwrap();
        let t = long_tone_track(500.0, "A", 8.0);
        if protect {
            t.audio.as_ref().unwrap().protect(crate::Protection {
                service: "Beatport".into(),
            });
        }
        load(&mut input, 0, t);
        load(&mut input, 1, short_track(120.0, 4.0));
        run(&mut engine, 0.05);
        lp("enabled").set_bool(true);
        let mut supply = engine.take_looper_supply().unwrap();
        supply
            .to_engine
            .push((1, crate::looper::LooperMemory::new(SR)))
            .ok()
            .unwrap();
        // Input 0: the main mix.
        lp("input").set(0.0);
        lp("length").set(1.0);
        ch(1, "play").set_bool(true);
        ch(2, "play").set_bool(true);
        run(&mut engine, 0.05);
        lp("layer1_tap").set_bool(true);
        run(&mut engine, 0.05);
        lp("layer1_tap").set_bool(false);
        run(&mut engine, 4.2);
        // The tone stops; whatever the deck plays now is the loop.
        ch(1, "play").set_bool(false);
        run(&mut engine, 0.1);
        level_at(&record(&mut engine, 0.5), 500.0)
    };
    let open = looped(false);
    assert!(open > 0.05, "{open}");
    let protected = looped(true);
    assert!(protected < 0.001, "{protected}");
}

#[test]
fn an_untouched_trim_is_set_from_the_inputs_first_seconds() {
    let (reg, mut engine, _input) = setup();
    let ch = |d: usize, k: &str| reg.get(&format!("[Channel{d}]"), k).unwrap();
    let (feed, mut tx) = mic_feed();
    engine.set_input(AUXILIARY, Some(feed));
    ch(2, "live_input").set(2.0);
    // Quiet gear, peaking at -20 dBFS, comes up to -6.
    talk(&mut engine, &mut tx, 2.0, sine(500.0, 0.1));
    assert_eq!(ch(2, "live_trim").get(), 0.0);
    talk(&mut engine, &mut tx, 1.5, sine(500.0, 0.1));
    let trim = ch(2, "live_trim").get();
    assert!((trim - 14.0).abs() <= 0.5, "{trim}");
    // Once set, it is left alone.
    talk(&mut engine, &mut tx, 3.5, sine(500.0, 0.4));
    assert_eq!(ch(2, "live_trim").get(), trim);
    // Turned by hand before it is done, it stays where it was put.
    ch(2, "live_input").set(0.0);
    ch(2, "live_trim").set(0.0);
    run(&mut engine, 0.05);
    ch(2, "live_input").set(2.0);
    talk(&mut engine, &mut tx, 1.0, sine(500.0, 0.1));
    ch(2, "live_trim").set(3.0);
    talk(&mut engine, &mut tx, 3.0, sine(500.0, 0.1));
    assert_eq!(ch(2, "live_trim").get(), 3.0);
}

#[test]
fn a_live_deck_has_trim_pan_a_safety_limiter_and_starts_on_thru() {
    let (reg, mut engine, mut input) = setup();
    let ch = |d: usize, k: &str| reg.get(&format!("[Channel{d}]"), k).unwrap();
    let (feed, mut tx) = mic_feed();
    engine.set_input(AUXILIARY, Some(feed));
    load(&mut input, 1, short_track(120.0, 4.0));
    run(&mut engine, 0.05);
    // On the right of the crossfader with a track; Thru while live.
    ch(2, "orientation").set(2.0);
    ch(2, "live_input").set(2.0);
    let out = talk(&mut engine, &mut tx, 0.4, sine(500.0, 0.2));
    assert_eq!(ch(2, "orientation").get(), 1.0);
    let level = level_at(&out[out.len() / 2..], 500.0);
    assert!(level > 0.05, "{level}");
    // +12 dB of trim brings a quiet input up, 4 times as loud.
    ch(2, "live_trim").set(12.0);
    talk(&mut engine, &mut tx, 0.1, sine(500.0, 0.2));
    let out = talk(&mut engine, &mut tx, 0.4, sine(500.0, 0.2));
    let louder = level_at(&out[out.len() / 2..], 500.0);
    assert!((louder / level - 3.98).abs() < 0.3, "{level} {louder}");
    // Pushed far over, the safety limiter keeps it under -1 dBTP.
    ch(2, "live_trim").set(24.0);
    talk(&mut engine, &mut tx, 0.2, sine(500.0, 0.4));
    let out = talk(&mut engine, &mut tx, 0.3, sine(500.0, 0.4));
    let top = peak(&out[out.len() / 2..]);
    assert!(top <= LIVE_CEILING + 1e-3 && top > 0.8, "{top}");
    // Panned hard left, the right side goes quiet.
    ch(2, "live_trim").set(0.0);
    ch(2, "live_pan").set(-1.0);
    talk(&mut engine, &mut tx, 0.1, sine(500.0, 0.2));
    let out = talk(&mut engine, &mut tx, 0.3, sine(500.0, 0.2));
    let right: Vec<f32> = out[out.len() / 2..]
        .iter()
        .skip(1)
        .step_by(2)
        .copied()
        .collect();
    let left: Vec<f32> = out[out.len() / 2..].iter().step_by(2).copied().collect();
    assert!(peak(&right) < 1e-3, "{}", peak(&right));
    assert!(peak(&left) > 0.05);
    // Back to a track, its side comes back.
    load(&mut input, 1, short_track(120.0, 4.0));
    talk(&mut engine, &mut tx, 0.05, sine(500.0, 0.2));
    assert_eq!(ch(2, "live_input").get(), 0.0);
    assert_eq!(ch(2, "orientation").get(), 2.0);
}

/// The largest jump in slope between neighbouring samples of the left
/// channel: a smooth tone keeps it small, a click makes it spike.
fn roughness(out: &[f32]) -> f32 {
    let l: Vec<f32> = out.iter().step_by(2).copied().collect();
    l.windows(3)
        .map(|w| (w[2] - 2.0 * w[1] + w[0]).abs())
        .fold(0.0, f32::max)
}

/// Plays a 150 Hz tone on deck 1 and calls `each` before every buffer.
fn play_tone(
    keylock: bool,
    buffers: usize,
    mut each: impl FnMut(&ControlRegistry, usize),
) -> Vec<f32> {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, long_tone_track(150.0, "", 30.0));
    run(&mut engine, 0.01);
    let ctl = |k: &str| reg.get("[Channel1]", k).unwrap();
    ctl("keylock").set_bool(keylock);
    ctl("playposition").set(0.3);
    ctl("play").set_bool(true);
    run(&mut engine, 0.3);
    let mut out = Vec::new();
    let mut buf = vec![0.0f32; 512 * 2];
    for n in 0..buffers {
        each(&reg, n);
        engine.process(&mut buf, 2);
        out.extend_from_slice(&buf);
    }
    out
}

#[test]
fn loading_the_master_deck_keeps_the_synced_deck_steady() {
    // Deck 1 syncs to deck 2, which is stopped; deck 2 then loads a
    // faster track, with the master pinned there or picked by openDJ.
    for (pinned, keylock) in [(true, false), (true, true), (false, true)] {
        let (reg, mut engine, mut input) = setup();
        load(&mut input, 0, long_tone_track(150.0, "", 30.0));
        load(&mut input, 1, long_tone_track(150.0, "", 30.0));
        run(&mut engine, 0.01);
        let c1 = |k: &str| reg.get("[Channel1]", k).unwrap();
        let c2 = |k: &str| reg.get("[Channel2]", k).unwrap();
        c2("volume").set(0.0);
        if pinned {
            c2("sync_leader").set(2.0);
        }
        c1("keylock").set_bool(keylock);
        c1("sync_enabled").set_bool(true);
        c1("playposition").set(0.3);
        c1("play").set_bool(true);
        run(&mut engine, 0.3);
        let leader = if pinned { 1 } else { 0 };
        assert_eq!(engine.sync_leader, Some(leader), "pinned {pinned}");
        let rate = c1("rate").get();
        let mut faster = (*long_tone_track(440.0, "", 30.0)).clone();
        faster.bpm = 128.0;
        load(&mut input, 1, Arc::new(faster));
        let out = record(&mut engine, 0.3);
        assert!(
            roughness(&out) < 0.0003,
            "pinned {pinned}: {}",
            roughness(&out)
        );
        assert_eq!(c1("rate").get(), rate, "pinned {pinned}");
        if pinned {
            // Deck 2 waits at deck 1's tempo, 120 BPM.
            let speed = 1.0 + c2("rate").get() * c2("rateRange").get();
            assert!((128.0 * speed - 120.0).abs() < 1e-6, "{speed}");
        }
        // The MASTER badge is lit on the deck leading.
        assert!(engine.decks[leader].c.sync_leader.get() >= 1.0);
    }
}

#[test]
fn jumps_and_loops_do_not_click() {
    let steady = roughness(&play_tone(false, 100, |_, _| {}));
    assert!(steady < 0.0003, "{steady}");
    let ctl = |reg: &ControlRegistry, k: &str| reg.get("[Channel1]", k).unwrap();
    for keylock in [false, true] {
        // Beatjumps that land anywhere in the tone's cycle.
        let jumps = roughness(&play_tone(keylock, 100, |reg, n| {
            if n % 10 == 5 {
                ctl(reg, "beatjump").set(if n % 20 == 5 { 1.37 } else { -0.71 });
            }
        }));
        assert!(jumps < 4.0 * steady, "key lock {keylock}: {jumps}");
        // Setting a hotcue, jumping back to it, and a seek.
        let cues = roughness(&play_tone(keylock, 60, |reg, n| match n {
            10 => ctl(reg, "hotcue_1_activate").set_bool(true),
            11 => ctl(reg, "hotcue_1_activate").set_bool(false),
            30 => ctl(reg, "hotcue_1_activate").set_bool(true),
            31 => ctl(reg, "hotcue_1_activate").set_bool(false),
            45 => ctl(reg, "playposition").set(0.123),
            _ => {}
        }));
        assert!(cues < 4.0 * steady, "key lock {keylock}: {cues}");
        // A loop of 28⅛ cycles: the tone breaks where it wraps.
        let looped = roughness(&play_tone(keylock, 100, |reg, n| {
            if n == 2 {
                ctl(reg, "beatloop_size").set(0.375);
                ctl(reg, "beatloop_activate").set_bool(true);
            }
        }));
        assert!(looped < 4.0 * steady, "key lock {keylock}: {looped}");
    }
}

#[test]
fn loop_controls_do_not_interrupt_audio_before_the_loop_boundary() {
    let ctl = |reg: &ControlRegistry, k: &str| reg.get("[Channel1]", k).unwrap();
    let plain = play_tone(true, 80, |reg, n| {
        if n == 0 {
            ctl(reg, "rate").set(0.5);
        }
    });
    let looped = play_tone(true, 80, |reg, n| match n {
        0 => ctl(reg, "rate").set(0.5),
        10 => ctl(reg, "beatloop_32_toggle").set_bool(true),
        11 => ctl(reg, "beatloop_32_toggle").set_bool(false),
        20 => ctl(reg, "beatloop_16_toggle").set_bool(true),
        21 => ctl(reg, "beatloop_16_toggle").set_bool(false),
        30 => ctl(reg, "loop_double").set_bool(true),
        31 => ctl(reg, "loop_double").set_bool(false),
        40 => ctl(reg, "loop_halve").set_bool(true),
        41 => ctl(reg, "loop_halve").set_bool(false),
        50 => ctl(reg, "beatloop_16_toggle").set_bool(true),
        51 => ctl(reg, "beatloop_16_toggle").set_bool(false),
        60 => ctl(reg, "loop_in").set_bool(true),
        61 => ctl(reg, "loop_in").set_bool(false),
        _ => {}
    });
    let difference = plain
        .iter()
        .zip(&looped)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0f32, f32::max);
    assert!(
        difference < 1e-4,
        "loop controls changed the audio by {difference}"
    );
}

#[test]
fn rapid_key_lock_toggles_do_not_interrupt_audio() {
    // At normal speed with no key shift, key lock has no audible work to
    // do: toggling it must leave the direct signal completely unchanged.
    let plain = play_tone(false, 80, |_, _| {});
    let ctl = |reg: &ControlRegistry, k: &str| reg.get("[Channel1]", k).unwrap();
    let toggled = play_tone(false, 80, |reg, n| {
        if (10..50).contains(&n) {
            ctl(reg, "keylock").set_bool(n % 2 == 0);
        }
    });
    let difference = plain
        .iter()
        .zip(&toggled)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0f32, f32::max);
    assert!(
        difference < 1e-4,
        "key lock toggles changed the audio by {difference}"
    );

    // At +4%, turning key lock off raises the pitch by the speed factor.
    // Compare that with the equivalent live key shift while key lock stays
    // on: both exercise the same transpose changes, but only the former
    // used to tear down and re-seed the stretcher on every toggle.
    let speed = 1.04f64;
    let speed_semitones = speed.log2() * 12.0;
    let reference = play_tone(true, 80, |reg, n| {
        if n == 0 {
            ctl(reg, "rate").set(0.5);
        }
        if (30..60).contains(&n) {
            ctl(reg, "pitch").set(if n % 2 == 0 { 0.0 } else { speed_semitones });
        }
    });
    let toggled = play_tone(true, 80, |reg, n| {
        if n == 0 {
            ctl(reg, "rate").set(0.5);
        }
        if (30..60).contains(&n) {
            ctl(reg, "keylock").set_bool(n % 2 == 0);
        }
    });
    let difference = reference
        .iter()
        .zip(&toggled)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0f32, f32::max);
    assert!(
        difference < 1e-4,
        "key lock toggles re-seeded the stretcher: {difference}"
    );
}

#[test]
fn stretcher_lets_go_once_key_lock_is_off() {
    // Key lock off at +4% leaves nothing for the stretcher to do: after
    // lingering through possible quick toggles, the deck plays as a
    // record again.
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, long_tone_track(150.0, "", 30.0));
    run(&mut engine, 0.01);
    let ctl = |k: &str| reg.get("[Channel1]", k).unwrap();
    ctl("rate").set(0.5);
    ctl("keylock").set_bool(true);
    ctl("playposition").set(0.3);
    ctl("play").set_bool(true);
    run(&mut engine, 0.3);
    assert!(engine.decks[0].shifter.is_active());
    ctl("keylock").set_bool(false);
    run(&mut engine, SHIFT_LINGER_SECONDS / 2.0);
    assert!(engine.decks[0].shifter.is_active());
    run(&mut engine, SHIFT_LINGER_SECONDS);
    assert!(!engine.decks[0].shifter.is_active());
}

#[test]
fn key_lock_holds_through_nudges_without_clicks() {
    // Deck 1 plays 4% fast with key lock, so the stretcher and playing
    // as a record differ in pitch: switching between them hard clicks.
    let ctl = |reg: &ControlRegistry, k: &str| reg.get("[Channel1]", k).unwrap();
    let tone = |each: &dyn Fn(&ControlRegistry, usize)| {
        roughness(&play_tone(true, 60, |reg, n| {
            if n == 0 {
                ctl(reg, "rate").set(0.5);
            }
            each(reg, n);
        }))
    };
    let steady = tone(&|_, _| {});
    assert!(steady < 0.0005, "{steady}");
    // Jog nudges of a playing deck, as many Mixxx mappings send them.
    let nudges = tone(&|reg, n| match n {
        20 | 35 => ctl(reg, "jog").set(1.0),
        45 => ctl(reg, "jog").set(-3.0),
        _ => {}
    });
    assert!(nudges < 4.0 * steady, "nudges: {nudges}");
    // Touching the platter to scratch, then letting go.
    let scratch = tone(&|reg, n| match n {
        20 => {
            ctl(reg, "scratch2").set(0.3);
            ctl(reg, "scratch2_enable").set_bool(true);
        }
        40 => ctl(reg, "scratch2_enable").set_bool(false),
        _ => {}
    });
    assert!(scratch < 4.0 * steady, "scratch: {scratch}");
}

#[test]
fn touching_and_letting_go_of_the_platter_do_not_click() {
    let ctl = |reg: &ControlRegistry, k: &str| reg.get("[Channel1]", k).unwrap();
    let steady = roughness(&play_tone(false, 100, |_, _| {}));
    // A playing deck: the hand comes down and stops it, holds it still
    // with a little jitter, then lets go and the deck stops for good.
    let held = play_tone(false, 100, |reg, n| match n {
        10 => {
            ctl(reg, "scratch2_enable").set_bool(true);
            ctl(reg, "scratch2").set(0.5);
        }
        11 => ctl(reg, "scratch2").set(0.1),
        12..=29 => ctl(reg, "scratch2").set(0.0),
        30..=59 => ctl(reg, "scratch2").set(match n % 4 {
            0 => 0.004,
            2 => -0.003,
            _ => 0.0,
        }),
        60 => {
            ctl(reg, "play").set_bool(false);
            ctl(reg, "scratch2").set(0.0);
        }
        61 => ctl(reg, "scratch2_enable").set_bool(false),
        _ => {}
    });
    let rough = roughness(&held);
    assert!(rough < 4.0 * steady, "touch and hold: {rough} vs {steady}");
    // A scratch that settles to a stop on a paused deck ends quietly.
    let scratch = play_tone(false, 60, |reg, n| match n {
        0 => ctl(reg, "play").set_bool(false),
        10 => {
            ctl(reg, "scratch2_enable").set_bool(true);
            ctl(reg, "scratch2").set(0.5);
        }
        11..=12 => ctl(reg, "scratch2").set(0.5 * (n - 9) as f64),
        13..=30 => ctl(reg, "scratch2").set(1.5 * (30 - n) as f64 / 18.0),
        31 => ctl(reg, "scratch2_enable").set_bool(false),
        _ => {}
    });
    // (Pausing at the start stops at once, as play and stop do.)
    let rough = roughness(&scratch[2 * 1024..]);
    assert!(rough < 4.0 * steady, "scratch release: {rough} vs {steady}");
    // Still audible while scratching.
    let loud = scratch[15 * 1024..20 * 1024]
        .iter()
        .fold(0.0f32, |m, x| m.max(x.abs()));
    assert!(loud > 0.05, "{loud}");
}

#[test]
fn filter_moves_do_not_click() {
    let steady = roughness(&play_tone(false, 100, |_, _| {}));
    let filter =
        |reg: &ControlRegistry| reg.get("[QuickEffectRack1_[Channel1]]", "super1").unwrap();
    // A slow low-pass sweep down and back, through the centre.
    let sweep = roughness(&play_tone(false, 200, |reg, n| {
        filter(reg).set((n as f64 / 100.0 - 1.0).abs() * 0.5);
    }));
    assert!(sweep < 2.0 * steady, "{sweep}");
    // Flicking between low-pass and high-pass every buffer, and a knob
    // thrown about.
    let flick = roughness(&play_tone(false, 200, |reg, n| {
        filter(reg).set(if n % 2 == 0 { 0.45 } else { 0.55 });
    }));
    assert!(flick < 0.005, "{flick}");
    let wild = roughness(&play_tone(false, 200, |reg, n| {
        filter(reg).set(0.5 + (n as f64 * 0.37).sin() * 0.4);
    }));
    assert!(wild < 0.005, "{wild}");
}

#[test]
fn a_groove_box_plays_through_its_deck_channel() {
    let (reg, mut engine, _input) = setup();
    let g = |k: &str| reg.get("[Groove2]", k).unwrap();
    let ch = |k: &str| reg.get("[Channel2]", k).unwrap();
    // Off, the deck is silent even with play pressed.
    ch("play").set_bool(true);
    assert!(run(&mut engine, 0.3) < 1e-4);
    g("enabled").set_bool(true);
    ch("play").set_bool(false);
    run(&mut engine, 0.05);
    ch("play").set_bool(true);
    assert!(run(&mut engine, 0.5) > 0.05, "the groove is heard");
    assert!(g("position").get() >= 0.0);
    // The channel fader turns it down like any deck.
    ch("volume").set(0.0);
    run(&mut engine, 0.1);
    let quiet = run(&mut engine, 0.5);
    assert!(quiet < 1e-3, "{quiet}");
    // A track loaded on it makes it a track deck again.
    ch("play").set_bool(false);
    let mut input = _input;
    load(&mut input, 1, short_track(120.0, 4.0));
    run(&mut engine, 0.05);
    assert!(!g("enabled").get_bool());
}

#[test]
fn a_remix_deck_sends_or_inserts_its_source() {
    let (reg, mut engine, mut input) = setup();
    let ch = |n: usize, k: &str| reg.get(&format!("[Channel{n}]"), k).unwrap();
    let rx = |k: &str| reg.get("[Remix2]", k).unwrap();
    load(&mut input, 0, short_track(120.0, 20.0));
    run(&mut engine, 0.05);
    rx("enabled").set_bool(true);
    ch(1, "play").set_bool(true);
    assert!(run(&mut engine, 0.5) > 0.05, "deck 1 plays");
    // Send, idle: deck 1 plays on its channel and deck 2 adds nothing.
    ch(1, "volume").set(0.0);
    run(&mut engine, 0.1);
    assert!(run(&mut engine, 0.5) < 1e-4, "nothing from the Remix deck");
    // Insert: deck 1 is heard through channel 2, its own fader down.
    rx("mode").set(1.0);
    run(&mut engine, 0.1);
    assert!(
        run(&mut engine, 0.5) > 0.05,
        "deck 1 through the Remix deck"
    );
    // ... and only there: channel 2's fader down silences it.
    ch(1, "volume").set(1.0);
    ch(2, "volume").set(0.0);
    run(&mut engine, 0.1);
    assert!(
        run(&mut engine, 0.5) < 1e-4,
        "deck 1's own channel is quiet"
    );
}

#[test]
fn one_remix_deck_moves_with_its_settings() {
    let (reg, mut engine, mut input) = setup();
    let rx = |n: usize, k: &str| reg.get(&format!("[Remix{n}]"), k).unwrap();
    rx(2, "enabled").set_bool(true);
    rx(2, "mode").set(1.0);
    rx(2, "isolate_low").set(-0.5);
    run(&mut engine, 0.01);
    load(&mut input, 3, short_track(120.0, 4.0));
    run(&mut engine, 0.01);
    assert!(reg.get("[Channel4]", "track_loaded").unwrap().get_bool());
    rx(4, "enabled").set_bool(true);
    run(&mut engine, 0.01);
    assert!(!rx(2, "enabled").get_bool(), "deck 2 is a track deck again");
    assert!(rx(4, "enabled").get_bool());
    assert_eq!(rx(4, "mode").get(), 1.0);
    assert_eq!(rx(4, "isolate_low").get(), -0.5);
    assert_eq!(rx(4, "source").get(), 1.0, "it still listens to deck 1");
    assert!(!reg.get("[Channel4]", "track_loaded").unwrap().get_bool());
    // A Groove Box picked on it takes the deck back.
    reg.get("[Groove4]", "enabled").unwrap().set_bool(true);
    run(&mut engine, 0.01);
    assert!(!rx(4, "enabled").get_bool());
    // Unloading the Remix deck makes it an empty track deck.
    rx(2, "enabled").set_bool(true);
    run(&mut engine, 0.01);
    reg.get("[Channel2]", "eject").unwrap().set_bool(true);
    run(&mut engine, 0.01);
    assert!(!rx(2, "enabled").get_bool());
}

#[test]
fn a_groove_box_follows_the_playing_deck() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(126.0, 20.0));
    run(&mut engine, 0.05);
    reg.get("[Channel1]", "play").unwrap().set_bool(true);
    run(&mut engine, 0.3);
    let g = |k: &str| reg.get("[Groove2]", k).unwrap();
    g("enabled").set_bool(true);
    reg.get("[Channel2]", "play").unwrap().set_bool(true);
    run(&mut engine, 2.0);
    assert!((g("bpm").get() - 126.0).abs() < 0.01, "{}", g("bpm").get());
    // The step playing matches deck 1's 16th.
    let pos = reg.get("[Channel1]", "playposition").unwrap().get() * 20.0;
    let beat = (pos - 0.1) * 126.0 / 60.0;
    let step = ((beat * 4.0).floor() as i64).rem_euclid(16) as f64;
    let shown = g("position").get();
    assert!(
        (shown - step).abs() <= 1.0 || (shown - step).abs() >= 15.0,
        "{shown} vs {step}"
    );
}

#[test]
fn a_groove_box_can_keep_its_own_tempo_or_halve_the_mixs() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(126.0, 20.0));
    run(&mut engine, 0.05);
    reg.get("[Channel1]", "play").unwrap().set_bool(true);
    run(&mut engine, 0.3);
    let g = |k: &str| reg.get("[Groove2]", k).unwrap();
    g("enabled").set_bool(true);
    g("tempo_scale").set(0.5);
    reg.get("[Channel2]", "play").unwrap().set_bool(true);
    run(&mut engine, 0.5);
    assert!((g("bpm").get() - 63.0).abs() < 0.01, "{}", g("bpm").get());
    assert!(g("following").get_bool());
    g("follow").set(0.0);
    g("bpm").set(100.0);
    run(&mut engine, 0.5);
    assert!(!g("following").get_bool());
    assert_eq!(g("bpm").get(), 100.0);
}

#[test]
fn paused_hot_cues_hold_to_preview() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(120.0, 20.0));
    run(&mut engine, 0.01);
    let ctl = |k: &str| reg.get("[Channel1]", k).unwrap();
    let seconds = || ctl("playposition").get() * 20.0;
    ctl("quantize").set_bool(false);
    ctl("hotcue_mode").set(HOTCUE_MODE_HOLD);
    for (n, at) in [(1, 2.0), (2, 6.0)] {
        ctl(&format!("hotcue_{n}_position")).set(at);
        ctl(&format!("hotcue_{n}_enabled")).set_bool(true);
        ctl(&format!("hotcue_{n}_type")).set(HOTCUE_CUE);
    }
    ctl("playposition").set(0.5);
    run(&mut engine, 0.01);

    // Held on a paused deck: plays from the cue while held.
    ctl("hotcue_1_activate").set_bool(true);
    run(&mut engine, 0.5);
    assert!(ctl("play").get_bool());
    assert!(seconds() > 2.3, "{}", seconds());
    // Let go: back at the cue, stopped.
    ctl("hotcue_1_activate").set_bool(false);
    run(&mut engine, 0.05);
    assert!(!ctl("play").get_bool());
    assert!((seconds() - 2.0).abs() < 1e-6, "{}", seconds());

    // A second pad pressed during the hold takes it over: letting go of
    // the first does nothing, letting go of the second goes back to it.
    ctl("hotcue_1_activate").set_bool(true);
    run(&mut engine, 0.2);
    ctl("hotcue_2_activate").set_bool(true);
    run(&mut engine, 0.2);
    ctl("hotcue_1_activate").set_bool(false);
    run(&mut engine, 0.2);
    assert!(ctl("play").get_bool());
    assert!(seconds() > 6.3, "{}", seconds());
    ctl("hotcue_2_activate").set_bool(false);
    run(&mut engine, 0.05);
    assert!(!ctl("play").get_bool());
    assert!((seconds() - 6.0).abs() < 1e-6, "{}", seconds());

    // PLAY pressed during the hold keeps it playing, as with CUE. PLAY is
    // a toggle, so the press arrives as a stop.
    ctl("hotcue_1_activate").set_bool(true);
    run(&mut engine, 0.2);
    ctl("play").set_bool(false);
    run(&mut engine, 0.05);
    ctl("hotcue_1_activate").set_bool(false);
    run(&mut engine, 0.5);
    assert!(ctl("play").get_bool());
    assert!(seconds() > 2.6, "{}", seconds());

    // A playing deck jumps and keeps playing, whatever the setting.
    press(&reg, "[Channel1]", "hotcue_2_activate");
    run(&mut engine, 0.5);
    assert!(ctl("play").get_bool());
    assert!(seconds() > 6.3, "{}", seconds());

    // CUE during the hold stops at the cue point and ends the hold.
    ctl("play").set_bool(false);
    ctl("cue_point").set(1.0);
    run(&mut engine, 0.05);
    ctl("hotcue_1_activate").set_bool(true);
    run(&mut engine, 0.2);
    press(&reg, "[Channel1]", "cue_default");
    run(&mut engine, 0.05);
    ctl("hotcue_1_activate").set_bool(false);
    run(&mut engine, 0.2);
    assert!(!ctl("play").get_bool());
    assert!((seconds() - 1.0).abs() < 1e-6, "{}", seconds());
}

#[test]
fn paused_hot_cue_loop_held_previews_the_loop() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(120.0, 20.0));
    run(&mut engine, 0.01);
    let ctl = |k: &str| reg.get("[Channel1]", k).unwrap();
    let seconds = || ctl("playposition").get() * 20.0;
    ctl("quantize").set_bool(false);
    ctl("hotcue_mode").set(HOTCUE_MODE_HOLD);
    ctl("hotcue_1_position").set(4.0);
    ctl("hotcue_1_endposition").set(5.0);
    ctl("hotcue_1_enabled").set_bool(true);
    ctl("hotcue_1_type").set(HOTCUE_LOOP);
    run(&mut engine, 0.01);
    ctl("hotcue_1_activate").set_bool(true);
    run(&mut engine, 1.5);
    assert!(ctl("loop_enabled").get_bool());
    assert!((4.0..5.0).contains(&seconds()), "{}", seconds());
    // Let go: the loop is off again and the deck waits at its start.
    ctl("hotcue_1_activate").set_bool(false);
    run(&mut engine, 0.05);
    assert!(!ctl("play").get_bool());
    assert!(!ctl("loop_enabled").get_bool());
    assert!((seconds() - 4.0).abs() < 1e-6, "{}", seconds());
}

#[test]
fn paused_hot_cues_tap_to_play_by_default() {
    let (reg, mut engine, mut input) = setup();
    load(&mut input, 0, short_track(120.0, 20.0));
    run(&mut engine, 0.01);
    let ctl = |k: &str| reg.get("[Channel1]", k).unwrap();
    assert_eq!(ctl("hotcue_mode").get(), 0.0);
    ctl("hotcue_1_position").set(2.0);
    ctl("hotcue_1_enabled").set_bool(true);
    ctl("hotcue_1_type").set(HOTCUE_CUE);
    ctl("hotcue_1_activate").set_bool(true);
    run(&mut engine, 0.1);
    ctl("hotcue_1_activate").set_bool(false);
    run(&mut engine, 0.5);
    assert!(ctl("play").get_bool());
}
