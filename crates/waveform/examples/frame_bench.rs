//! Times whole frames of waveforms, the way a deck layout draws them, on
//! whatever GPU wgpu picks (`WGPU_BACKEND` to choose). CI runs it on
//! lavapipe, a software Vulkan driver, for main and for a pull request and
//! fails the pull request if a layout draws more than 15% slower
//! (scripts/waveform-bench-compare.py).
//!
//! Frame-time target: the window draws a frame in 16.7 ms or less (60 Hz)
//! at the 95th percentile, and all its waveforms together take 4 ms or
//! less of that on a machine with a GPU. A software driver is far slower
//! than any GPU, so CI holds each layout to main's time rather than to the
//! target.
//!
//! ```text
//! cargo run --release -p opendj-waveform --example frame_bench [-- --json out.json]
//! ```

use std::sync::Arc;
use std::time::Instant;

use opendj_waveform::{
    steady_grid, wgpu, Frame, GpuTrack, Mode, Palette, PhraseKind, Quality, Samples, Style,
    WaveformRenderer, WaveformView,
};

/// Frames drawn before timing starts, and frames timed.
const WARM_UP: usize = 20;
const TIMED: usize = 120;
/// Track length, and the summary's slices a second (as the analyser makes).
const SECONDS: f64 = 300.0;
const SLICES_PER_SECOND: f64 = 1000.0;

/// One layout: its views, each a mode, style, size and seconds across.
struct Layout {
    name: &'static str,
    views: Vec<(Mode, Style, u32, u32, f64)>,
    quality: Quality,
    /// The EQ the scrolling views follow (Follow EQ), or none.
    eq: Option<[f32; 3]>,
}

fn layouts() -> Vec<Layout> {
    // A 1080p window: four decks' scrolling waveforms stacked full width,
    // each with an overview under its deck; or two taller ones.
    let four = |style| {
        let mut views = vec![(Mode::Scrolling, style, 1920, 120, 8.0); 4];
        views.extend([(Mode::Overview, style, 940, 40, SECONDS); 4]);
        views
    };
    let two_close = || {
        let mut views = vec![(Mode::Scrolling, Style::Rgb, 1920, 220, 1.0); 2];
        views.extend([(Mode::Overview, Style::Rgb, 940, 48, SECONDS); 2]);
        views
    };
    vec![
        Layout {
            name: "4 decks RGB",
            views: four(Style::Rgb),
            quality: Quality::High,
            eq: None,
        },
        Layout {
            name: "4 decks 3-Band",
            views: four(Style::Bands),
            quality: Quality::High,
            eq: None,
        },
        Layout {
            name: "2 decks RGB close-up",
            views: two_close(),
            quality: Quality::High,
            eq: None,
        },
        Layout {
            name: "4 decks RGB Low",
            views: four(Style::Rgb),
            quality: Quality::Low,
            eq: None,
        },
        Layout {
            name: "2 decks RGB close-up Low",
            views: two_close(),
            quality: Quality::Low,
            eq: None,
        },
        Layout {
            name: "4 decks RGB Follow EQ",
            views: four(Style::Rgb),
            quality: Quality::High,
            eq: Some([0.0, 1.0, 1.0]),
        },
    ]
}

fn main() {
    let json = std::env::args().skip_while(|a| a != "--json").nth(1);
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let adapter = pollster::block_on(instance.request_adapter(&Default::default()))
        .expect("no GPU adapter (install a software one such as lavapipe)");
    let info = adapter.get_info();
    println!("adapter: {} ({:?})", info.name, info.backend);
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_limits: wgpu::Limits::downlevel_webgl2_defaults(),
        ..Default::default()
    }))
    .expect("device");
    device.on_uncaptured_error(Arc::new(|e| panic!("wgpu error: {e}")));
    let renderer = WaveformRenderer::new(&device, &queue);
    let track = Arc::new(GpuTrack::new(
        &device,
        &queue,
        &renderer,
        1,
        &levels(summary()),
        SLICES_PER_SECOND,
    ));

    let mut results = Vec::new();
    for layout in layouts() {
        let mut views: Vec<(WaveformView, f64)> = layout
            .views
            .iter()
            .map(|&(mode, style, w, h, seconds)| {
                let mut view = WaveformView::new(&device, mode, w, h);
                view.set_style(style);
                view.set_quality(layout.quality);
                view.set_eq(layout.eq);
                view.set_palette(match style {
                    Style::Bands => Palette::bands(0),
                    _ => Palette::rgb(0),
                });
                view.set_track(&device, &renderer, Some(&track));
                if mode == Mode::Scrolling {
                    view.set_samples(Some(Arc::new(Tone)));
                }
                (view, seconds)
            })
            .collect();
        let mut times = Vec::with_capacity(TIMED);
        for f in 0..WARM_UP + TIMED {
            // A 60 Hz frame's step through the track.
            let play = 100.0 + f as f64 / 60.0;
            let started = Instant::now();
            for (view, seconds) in &mut views {
                let frame = frame(play, *seconds);
                view.render(&device, &queue, &renderer, Some(&frame), 1.0);
            }
            device
                .poll(wgpu::PollType::wait_indefinitely())
                .expect("poll");
            if f >= WARM_UP {
                times.push(started.elapsed().as_secs_f64() * 1e3);
            }
        }
        times.sort_by(f64::total_cmp);
        let median = times[times.len() / 2];
        let p95 = times[times.len() * 95 / 100];
        println!(
            "{}: median {median:.2} ms, p95 {p95:.2} ms a frame",
            layout.name
        );
        results.push((layout.name, median, p95));
    }

    if let Some(path) = json {
        let body = results
            .iter()
            .map(|(name, median, p95)| {
                format!("  \"{name}\": {{\"median\": {median:.3}, \"p95\": {p95:.3}}}")
            })
            .collect::<Vec<_>>()
            .join(",\n");
        std::fs::write(&path, format!("{{\n{body}\n}}\n")).expect("write json");
    }
}

/// A frame at `play` seconds, `seconds` across, with a grid, hot cues and
/// phrases, as a prepared track has.
fn frame(play: f64, seconds: f64) -> Frame {
    let mut hotcues = [None; 16];
    for (i, cue) in hotcues.iter_mut().take(8).enumerate() {
        *cue = Some(16.0 + 32.0 * i as f64);
    }
    Frame {
        play_seconds: play,
        visible_seconds: seconds,
        duration: SECONDS,
        first_bar_beat: 0.0,
        grid: steady_grid(124.0, 0.05),
        cue: Some(16.0),
        loop_range: None,
        loop_marking: None,
        hotcues,
        memory: Vec::new(),
        slip: None,
        gain: 1.0,
        phrases: (0..10)
            .map(|i| (i as f64 * 30.0, PhraseKind::Verse))
            .collect(),
        tempos: Vec::new(),
        keys: Vec::new(),
    }
}

/// A made-up summary: a kick every half second over a slowly swelling
/// middle and noisy highs, peak then RMS for low, mid, high and all.
fn summary() -> Vec<[u8; 8]> {
    let n = (SECONDS * SLICES_PER_SECOND) as usize;
    (0..n)
        .map(|i| {
            let beat = (i % 500) as f32 / 500.0;
            let kick = ((1.0 - beat).powi(3) * 255.0) as u8;
            let mid = (120.0 + 80.0 * (i as f32 / 3000.0).sin()) as u8;
            let high = ((i as u32).wrapping_mul(2_654_435_761) >> 25) as u8;
            [
                kick.max(40),
                mid,
                high,
                255,
                kick.max(30) / 2 + 20,
                mid / 2,
                high / 2,
                180,
            ]
        })
        .collect()
}

/// The coarser levels, by maximum (close enough for timing).
fn levels(base: Vec<[u8; 8]>) -> Vec<Vec<[u8; 8]>> {
    let mut levels = vec![base];
    while levels.last().is_some_and(|l| l.len() > 1) {
        let next = levels[levels.len() - 1]
            .chunks(2)
            .map(|c| std::array::from_fn(|k| c.iter().map(|b| b[k]).max().unwrap_or(0)))
            .collect();
        levels.push(next);
    }
    levels
}

/// The track's audio for the close-up wave: a decaying tone with noise.
struct Tone;

impl Samples for Tone {
    fn sample_rate(&self) -> f64 {
        48_000.0
    }
    fn len(&self) -> usize {
        (48_000.0 * SECONDS) as usize
    }
    fn ready(&self) -> usize {
        self.len()
    }
    fn min_max(&self, from: usize, to: usize) -> [f32; 2] {
        let (mut lo, mut hi) = (f32::MAX, f32::MIN);
        for i in from..to {
            let t = i as f32 / 48_000.0;
            let noise = (i as u32).wrapping_mul(2_654_435_761) as f32 / 4.3e9 - 0.5;
            let v = 0.6 * (t * 330.0).sin() * (1.0 - (t * 2.0).fract()) + 0.2 * noise;
            lo = lo.min(v);
            hi = hi.max(v);
        }
        [lo, hi]
    }
    fn top(&self) -> Option<f32> {
        Some(1.0)
    }
}
