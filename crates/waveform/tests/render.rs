//! Renders both waveform modes offscreen and checks the shader validates and draws.
//! Needs a GPU adapter (a software one such as lavapipe or Windows' WARP is
//! fine); skips otherwise. `WGPU_BACKEND` picks the backend. On Windows,
//! DirectX 12 needs the DXC shader compiler on PATH (scripts/find-dxc.ps1):
//! FXC miscompiles the shader.

use std::sync::Arc;

use opendj_waveform::{
    steady_grid, wgpu, Extras, Frame, GpuTrack, KeyLabel, MemoryMark, Mode, Palette, PhraseKind,
    Quality, StemLayout, StemRole, Style, TempoLabel, WaveformRenderer, WaveformView,
};

/// Builds the coarser levels the way the analyser does (peaks by maximum;
/// RMS approximated by maximum too, which is enough here).
fn levels(base: Vec<[u8; 8]>) -> Vec<Vec<[u8; 8]>> {
    let mut levels = vec![base];
    while levels.last().unwrap().len() > 1 {
        let next = levels
            .last()
            .unwrap()
            .chunks(2)
            .map(|c| std::array::from_fn(|k| c.iter().map(|b| b[k]).max().unwrap()))
            .collect();
        levels.push(next);
    }
    levels
}

fn gpu() -> Option<(wgpu::Device, wgpu::Queue)> {
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).ok()?;
    eprintln!("adapter: {:?}", adapter.get_info());
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_limits: wgpu::Limits::downlevel_webgl2_defaults(),
        ..Default::default()
    }))
    .unwrap();
    device.on_uncaptured_error(Arc::new(|e| panic!("wgpu error: {e}")));
    Some((device, queue))
}

/// Copies a view's pixels back to the CPU (RGBA rows).
fn read_back(device: &wgpu::Device, queue: &wgpu::Queue, view: &WaveformView) -> Vec<u8> {
    let (w, h) = view.size();
    let bytes_per_row = w * 4;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: (bytes_per_row * h) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        view.texture().as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bytes_per_row),
                rows_per_image: None,
            },
        },
        wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
    );
    queue.submit([encoder.finish()]);
    buffer
        .slice(..)
        .map_async(wgpu::MapMode::Read, |r| r.unwrap());
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    let data = buffer.slice(..).get_mapped_range().unwrap().to_vec();
    data
}

#[test]
fn renders_scrolling_and_overview() {
    let Some((device, queue)) = gpu() else {
        eprintln!("no GPU adapter; skipping");
        return;
    };
    let renderer = WaveformRenderer::new(&device, &queue);
    let base = (0..100_000)
        .map(|i| [(i % 255) as u8, 120, 60, 200, (i % 200) as u8, 80, 40, 150])
        .collect();
    let track = Arc::new(GpuTrack::new(
        &device,
        &queue,
        &renderer,
        1,
        &levels(base),
        1000.0,
    ));
    for mode in [Mode::Scrolling, Mode::Overview] {
        for style in [Style::Rgb, Style::Bands, Style::Blue] {
            let mut view = WaveformView::new(&device, mode, 640, 96);
            view.set_style(style);
            view.set_track(&device, &renderer, Some(&track));
            let frame = Frame {
                play_seconds: 30.0,
                visible_seconds: 8.0,
                duration: 100.0,
                first_bar_beat: 0.0,
                grid: steady_grid(124.0, 0.1),
                cue: Some(10.0),
                loop_range: Some((28.0, 32.0)),
                loop_marking: None,
                hotcues: {
                    let mut h = [None; 16];
                    h[0] = Some(5.0);
                    h[7] = Some(60.0);
                    h
                },
                memory: Vec::new(),
                slip: None,
                gain: 1.0,
                tempos: Vec::new(),
                keys: Vec::new(),
                phrases: vec![
                    (0.0, PhraseKind::Intro),
                    (20.0, PhraseKind::Drop),
                    (60.0, PhraseKind::Outro),
                ],
            };
            view.render(&device, &queue, &renderer, Some(&frame), 2.0);
            let marking = Frame {
                loop_range: None,
                loop_marking: Some(28.0),
                ..frame
            };
            view.render(&device, &queue, &renderer, Some(&marking), 2.0);
            view.render(&device, &queue, &renderer, None, 1.0);
        }
    }
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
}

/// An hour-long mix doesn't fit at full resolution within the smallest
/// texture limits; the finest level is dropped and it still draws.
#[test]
fn long_tracks_fall_back_to_a_coarser_level() {
    let Some((device, queue)) = gpu() else {
        eprintln!("no GPU adapter; skipping");
        return;
    };
    let renderer = WaveformRenderer::new(&device, &queue);
    let seconds = 3600.0;
    let base = vec![[200u8, 100, 50, 220, 150, 70, 30, 160]; (seconds * 1000.0) as usize];
    let track = Arc::new(GpuTrack::new(
        &device,
        &queue,
        &renderer,
        1,
        &levels(base),
        1000.0,
    ));
    let mut view = WaveformView::new(&device, Mode::Scrolling, 320, 64);
    view.set_track(&device, &renderer, Some(&track));
    let frame = Frame {
        play_seconds: 3000.0,
        visible_seconds: 8.0,
        duration: seconds,
        first_bar_beat: 0.0,
        grid: steady_grid(0.0, 0.0),
        cue: None,
        loop_range: None,
        loop_marking: None,
        hotcues: [None; 16],
        memory: Vec::new(),
        slip: None,
        gain: 1.0,
        tempos: Vec::new(),
        keys: Vec::new(),
        phrases: Vec::new(),
    };
    view.render(&device, &queue, &renderer, Some(&frame), 1.0);
    let data = read_back(&device, &queue, &view);
    // Centre row, a quarter of the way across: inside the waveform body.
    let i = (32 * 320 + 80) * 4;
    assert!(
        data[i] > 100,
        "waveform drawn at 50 minutes: {:?}",
        &data[i..i + 4]
    );
}

/// Reads back one row of the scrolling view and checks the beat grid lines are drawn.
#[test]
fn draws_beat_grid() {
    let Some((device, queue)) = gpu() else {
        eprintln!("no GPU adapter; skipping");
        return;
    };
    let renderer = WaveformRenderer::new(&device, &queue);
    // Silent track, so only the grid and markers show.
    let track = Arc::new(GpuTrack::new(
        &device,
        &queue,
        &renderer,
        1,
        &levels(vec![[0; 8]; 200_000]),
        1000.0,
    ));
    let (w, h) = (640u32, 32u32);
    let mut view = WaveformView::new(&device, Mode::Scrolling, w, h);
    view.set_track(&device, &renderer, Some(&track));
    let frame = Frame {
        // A quarter beat past a bar, so the playhead doesn't cover a bar line.
        play_seconds: 40.25,
        visible_seconds: 8.0,
        duration: 200.0,
        first_bar_beat: 0.0,
        // The grid half a pixel late, so its lines fall on pixel centres (the
        // scrolling picture moves in whole pixels; lines between two pixels
        // light both half).
        grid: steady_grid(120.0, 0.5 * 8.0 / 640.0),
        cue: None,
        loop_range: None,
        loop_marking: None,
        hotcues: [None; 16],
        memory: Vec::new(),
        slip: None,
        gain: 1.0,
        tempos: Vec::new(),
        keys: Vec::new(),
        phrases: Vec::new(),
    };
    view.render(&device, &queue, &renderer, Some(&frame), 1.0);
    let data = read_back(&device, &queue, &view);
    let bytes_per_row = w * 4;
    let row = &data[(bytes_per_row * 2) as usize..(bytes_per_row * 3) as usize];
    // 8 s visible at 120 bpm is 16 beats, so 4 bars; count amber columns (red high, blue low).
    let amber = (0..w as usize)
        .filter(|&x| row[x * 4] > 150 && row[x * 4 + 2] < 120)
        .collect::<Vec<_>>();
    let mut lines = 0;
    for (i, x) in amber.iter().enumerate() {
        if i == 0 || *x > amber[i - 1] + 1 {
            lines += 1;
        }
    }
    assert!(
        (4..=5).contains(&lines),
        "expected 4 or 5 bar lines, got {lines} at {amber:?}"
    );
}

/// Zoomed right out, a drifting grid's sections past the first four still
/// draw at their own tempo: the view holds every section in it.
#[test]
fn draws_every_tempo_section_in_a_wide_view() {
    let Some((device, queue)) = gpu() else {
        eprintln!("no GPU adapter; skipping");
        return;
    };
    let renderer = WaveformRenderer::new(&device, &queue);
    let track = Arc::new(GpuTrack::new(
        &device,
        &queue,
        &renderer,
        1,
        &levels(vec![[0; 8]; 200_000]),
        1000.0,
    ));
    let (w, h) = (640u32, 32u32);
    let mut view = WaveformView::new(&device, Mode::Scrolling, w, h);
    view.set_track(&device, &renderer, Some(&track));
    // Eight 8 s sections; the last four at `late` BPM.
    let mut draw = |late: f64| {
        let mut grid = [None; opendj_waveform::GRID_SECTIONS];
        for (k, g) in grid.iter_mut().take(8).enumerate() {
            *g = Some(opendj_waveform::GridSection {
                seconds: 8.0 * k as f64,
                bpm: if k < 4 { 120.0 } else { late },
                beat: 16.0 * k as f64,
            });
        }
        let frame = Frame {
            play_seconds: 32.0,
            visible_seconds: 64.0,
            duration: 200.0,
            first_bar_beat: 0.0,
            grid,
            cue: None,
            loop_range: None,
            loop_marking: None,
            hotcues: [None; 16],
            memory: Vec::new(),
            slip: None,
            gain: 1.0,
            tempos: Vec::new(),
            keys: Vec::new(),
            phrases: Vec::new(),
        };
        view.render(&device, &queue, &renderer, Some(&frame), 1.0);
        read_back(&device, &queue, &view)
    };
    assert_ne!(
        draw(120.0),
        draw(100.0),
        "sections 5 to 8 drawn at their tempo"
    );
}

/// Bar numbers are drawn right of each bar line at the top: bar 21 at 40 s
/// (beat 80) at 120 bpm with the first bar at 0 s.
#[test]
fn draws_bar_numbers() {
    let Some((device, queue)) = gpu() else {
        eprintln!("no GPU adapter; skipping");
        return;
    };
    let renderer = WaveformRenderer::new(&device, &queue);
    let track = Arc::new(GpuTrack::new(
        &device,
        &queue,
        &renderer,
        1,
        &levels(vec![[0; 8]; 200_000]),
        1000.0,
    ));
    let (w, h) = (640u32, 64u32);
    let mut view = WaveformView::new(&device, Mode::Scrolling, w, h);
    view.set_track(&device, &renderer, Some(&track));
    let frame = Frame {
        // 2 s before the bar at 40 s, so its line is three quarters across.
        play_seconds: 38.0,
        visible_seconds: 8.0,
        duration: 200.0,
        first_bar_beat: 0.0,
        grid: steady_grid(120.0, 0.0),
        cue: None,
        loop_range: None,
        loop_marking: None,
        hotcues: [None; 16],
        memory: Vec::new(),
        slip: None,
        gain: 1.0,
        tempos: Vec::new(),
        keys: Vec::new(),
        phrases: Vec::new(),
    };
    view.render(&device, &queue, &renderer, Some(&frame), 1.0);
    let data = read_back(&device, &queue, &view);
    // White pixels in the digits' rows (below the beat ticks), right of the
    // line at x = 480: "21" is two digits, 11 columns of 2 pixels, from x = 483.
    let white = |x: u32, y: u32| {
        let i = ((y * w + x) * 4) as usize;
        data[i] > 180 && data[i + 1] > 180 && data[i + 2] > 180
    };
    let lit: Vec<u32> = (470..520)
        .filter(|&x| (8..16).any(|y| white(x, y)))
        .collect();
    assert!(!lit.is_empty(), "no bar number drawn");
    assert!(
        *lit.first().unwrap() >= 482 && *lit.last().unwrap() <= 505,
        "bar number out of place: {lit:?}"
    );
    // Below the beat ticks, nothing between one bar's number and the next
    // bar line (bars are 160 pixels apart; the playhead is at 320).
    let stray: Vec<(u32, u32)> = (350..470)
        .flat_map(|x| (8..16).map(move |y| (x, y)))
        .filter(|&(x, y)| white(x, y))
        .collect();
    assert!(stray.is_empty(), "stray pixels: {stray:?}");
}

/// Phrases show as a bar along the bottom of the overview in their colours:
/// deep blue for the intro, rose for the drop, with the minute dots above it.
/// Each starts exactly on its bar, with the gap at the end of the one before.
/// Memory cues draw a line with a triangle on the bottom edge, and a saved
/// loop a band along the bottom, in their own colour.
#[test]
fn draws_memory_cues_and_saved_loops() {
    let Some((device, queue)) = gpu() else {
        eprintln!("no GPU adapter; skipping");
        return;
    };
    let renderer = WaveformRenderer::new(&device, &queue);
    let track = Arc::new(GpuTrack::new(
        &device,
        &queue,
        &renderer,
        1,
        &levels(vec![[0; 8]; 100_000]),
        1000.0,
    ));
    let (w, h) = (512u32, 40u32);
    let mut view = WaveformView::new(&device, Mode::Overview, w, h);
    view.set_track(&device, &renderer, Some(&track));
    let frame = Frame {
        play_seconds: 0.0,
        visible_seconds: 8.0,
        duration: 100.0,
        first_bar_beat: 0.0,
        grid: steady_grid(0.0, 0.0),
        cue: None,
        loop_range: None,
        loop_marking: None,
        hotcues: [None; 16],
        memory: vec![
            MemoryMark {
                seconds: 25.0,
                end: Some(35.0),
                color: 0x00FF00,
            },
            MemoryMark {
                seconds: 75.0,
                end: None,
                color: 0xFF0000,
            },
        ],
        slip: None,
        gain: 1.0,
        tempos: Vec::new(),
        keys: Vec::new(),
        phrases: Vec::new(),
    };
    view.render(&device, &queue, &renderer, Some(&frame), 1.0);
    let data = read_back(&device, &queue, &view);
    let px = |x: u32, y: u32| {
        let i = ((y * w + x) * 4) as usize;
        [data[i], data[i + 1], data[i + 2]]
    };
    // The memory cue at 75 s (x 384): its triangle on the bottom edge,
    // nothing a few pixels to the side.
    let bottom = (h - 8..h).map(|y| px(384, y)).max_by_key(|p| p[0]).unwrap();
    assert!(
        bottom[0] > 150 && bottom[1] < 80,
        "memory cue triangle: {bottom:?}"
    );
    let beside = px(396, h - 2);
    assert!(beside[0] < 60, "nothing beside it: {beside:?}");
    // The saved loop from 25 to 35 s (x 128 to 179): a green band along the
    // bottom in its middle, not up top.
    let band = (h - 8..h).map(|y| px(154, y)).max_by_key(|p| p[1]).unwrap();
    assert!(band[1] > 100 && band[0] < 80, "saved loop band: {band:?}");
    let top = px(154, 2);
    assert!(top[1] < 60, "band only along the bottom: {top:?}");
}

#[test]
fn draws_phrase_bars() {
    let Some((device, queue)) = gpu() else {
        eprintln!("no GPU adapter; skipping");
        return;
    };
    let renderer = WaveformRenderer::new(&device, &queue);
    let track = Arc::new(GpuTrack::new(
        &device,
        &queue,
        &renderer,
        1,
        &levels(vec![[0; 8]; 100_000]),
        1000.0,
    ));
    let (w, h) = (512u32, 40u32);
    let mut view = WaveformView::new(&device, Mode::Overview, w, h);
    view.set_track(&device, &renderer, Some(&track));
    let frame = Frame {
        play_seconds: 0.0,
        visible_seconds: 8.0,
        duration: 100.0,
        first_bar_beat: 0.0,
        grid: steady_grid(120.0, 0.0),
        cue: None,
        loop_range: None,
        loop_marking: None,
        hotcues: [None; 16],
        memory: Vec::new(),
        slip: None,
        gain: 1.0,
        tempos: Vec::new(),
        keys: Vec::new(),
        phrases: vec![(0.0, PhraseKind::Intro), (50.0, PhraseKind::Drop)],
    };
    view.render(&device, &queue, &renderer, Some(&frame), 1.0);
    let data = read_back(&device, &queue, &view);
    let px = |x: u32, y: u32| {
        let i = ((y * w + x) * 4) as usize;
        [data[i], data[i + 1], data[i + 2]]
    };
    let intro = px(128, h - 2);
    let drop = px(384, h - 2);
    assert!(
        drop[0] > 150 && drop[0] > drop[2] + 60,
        "drop is rose: {drop:?}"
    );
    assert!(
        intro[2] > intro[0] + 50 && intro[0] < 60,
        "intro is a deep blue: {intro:?}"
    );
    // The drop starts right on its bar; the gap comes out of the intro's end.
    for x in [254, 255] {
        let gap = px(x, h - 2);
        assert!(gap[0] < drop[0] / 2, "gap before the drop at {x}: {gap:?}");
    }
    let start = px(256, h - 2);
    assert!(
        start[0] > 150,
        "drop colour from its first pixel: {start:?}"
    );
    let above = px(384, h - 10);
    assert!(above[2] < 40, "nothing above the bar but dots: {above:?}");
    // The minute dot at 60 s sits between the waveform and the bar.
    let x60 = (60.0 / 100.0 * w as f64) as u32;
    let dot = (0..4).map(|dx| px(x60 - 2 + dx, h - 9)[0]).max().unwrap();
    assert!(dot > 120, "minute dot above the bar: {dot}");
}

/// An overview too short for its strips (a placeholder size, as when the
/// deck it is measured on hides its overview) draws no phrase bar, so it
/// never shows up stretched as solid phrase colour.
#[test]
fn short_overview_draws_no_phrase_bar() {
    let Some((device, queue)) = gpu() else {
        eprintln!("no GPU adapter; skipping");
        return;
    };
    let renderer = WaveformRenderer::new(&device, &queue);
    let track = Arc::new(GpuTrack::new(
        &device,
        &queue,
        &renderer,
        1,
        &levels(vec![[0; 8]; 100_000]),
        1000.0,
    ));
    let (w, h) = (512u32, 4u32);
    let mut view = WaveformView::new(&device, Mode::Overview, w, h);
    view.set_track(&device, &renderer, Some(&track));
    let frame = Frame {
        play_seconds: 0.0,
        visible_seconds: 8.0,
        duration: 100.0,
        first_bar_beat: 0.0,
        grid: steady_grid(120.0, 0.0),
        cue: None,
        loop_range: None,
        loop_marking: None,
        hotcues: [None; 16],
        memory: Vec::new(),
        slip: None,
        gain: 1.0,
        tempos: Vec::new(),
        keys: Vec::new(),
        phrases: vec![(0.0, PhraseKind::Intro), (50.0, PhraseKind::Drop)],
    };
    view.render(&device, &queue, &renderer, Some(&frame), 1.0);
    let data = read_back(&device, &queue, &view);
    for y in 0..h {
        let i = ((y * w + 384) * 4) as usize; // under the drop
        let c = [data[i], data[i + 1], data[i + 2]];
        // The same under the intro and under the drop: the waveform only.
        let j = ((y * w + 128) * 4) as usize;
        let intro = [data[j], data[j + 1], data[j + 2]];
        assert_eq!(c, intro, "no phrase colour at row {y}");
    }
}

/// The Mono style, the Player's scrubber: lilac up to the play position,
/// grey after it, and a dim lilac across the next mix.
#[test]
fn draws_mono_played_rest_and_mix() {
    let Some((device, queue)) = gpu() else {
        eprintln!("no GPU adapter; skipping");
        return;
    };
    let renderer = WaveformRenderer::new(&device, &queue);
    let track = Arc::new(GpuTrack::new(
        &device,
        &queue,
        &renderer,
        1,
        &levels(vec![[200, 200, 200, 230, 200, 200, 200, 230]; 200_000]),
        1000.0,
    ));
    // 512 wide: rows read back must be a multiple of 256 bytes.
    let (w, h) = (512u32, 28u32);
    let mut view = WaveformView::new(&device, Mode::Overview, w, h);
    view.set_style(Style::Mono);
    view.set_mix(Some((0.8, 0.95)));
    view.set_track(&device, &renderer, Some(&track));
    let frame = Frame {
        play_seconds: 50.0,
        visible_seconds: 0.0,
        duration: 200.0,
        first_bar_beat: 0.0,
        grid: steady_grid(120.0, 0.0),
        cue: Some(10.0),
        loop_range: None,
        loop_marking: None,
        hotcues: [None; 16],
        memory: Vec::new(),
        slip: None,
        gain: 1.0,
        tempos: Vec::new(),
        keys: Vec::new(),
        phrases: Vec::new(),
    };
    view.render(&device, &queue, &renderer, Some(&frame), 1.0);
    let data = read_back(&device, &queue, &view);
    let px = |x: u32| {
        let i = (((h / 2) * w + x) * 4) as usize;
        [data[i], data[i + 1], data[i + 2]]
    };
    // Played (the first quarter): lilac, blue well above red-ish grey.
    let played = px(64);
    assert!(
        played[2] > 220 && played[0] > 160,
        "played not lilac: {played:?}"
    );
    // The rest: grey, the three channels close together.
    let rest = px(256);
    assert!(
        rest[0].abs_diff(rest[2]) < 16 && rest[0] < 130,
        "rest not grey: {rest:?}"
    );
    // The mix zone, at 85 %: dim lilac, blue above red.
    let mix = px(435);
    assert!(
        mix[2] > mix[0] + 30 && mix[2] < 180,
        "mix not dim lilac: {mix:?}"
    );
    // No cue line in Mono: the column at 10 s matches one beside it.
    let cue_x = 512 * 10 / 200;
    assert_eq!(px(cue_x), px(cue_x + 8));
}

/// A live deck: the grid runs on past the play line, and lanes of marks are
/// drawn over a fainter waveform.
#[test]
fn draws_live_lanes() {
    use opendj_waveform::{Lanes, Mark, MarkKind};
    let Some((device, queue)) = gpu() else {
        eprintln!("no GPU adapter; skipping");
        return;
    };
    let renderer = WaveformRenderer::new(&device, &queue);
    // 8 s of silence ending at the play line.
    let track = Arc::new(GpuTrack::new(
        &device,
        &queue,
        &renderer,
        1,
        &levels(vec![[0; 8]; 8192]),
        1000.0,
    ));
    // A fixed window rewrites in place; a different length doesn't fit.
    assert!(track.rewrite(&queue, &levels(vec![[9; 8]; 8192])));
    assert!(!track.rewrite(&queue, &levels(vec![[9; 8]; 4096])));
    let (w, h) = (512u32, 40u32);
    let mut view = WaveformView::new(&device, Mode::Scrolling, w, h);
    view.set_track(&device, &renderer, Some(&track));
    view.set_live(true);
    view.set_lanes(Some(Lanes {
        count: 4,
        tinted: 0,
        // One note let go on the bottom row, one held on the top row up to
        // the play line, one coming hit past it.
        marks: vec![
            Mark {
                start: 6.0,
                end: 7.0,
                lane: 0,
                kind: MarkKind::Played,
            },
            Mark {
                start: 7.5,
                end: 8.192,
                lane: 3,
                kind: MarkKind::Held,
            },
            Mark {
                start: 9.0,
                end: 9.1,
                lane: 1,
                kind: MarkKind::Fill,
            },
        ],
        trace: 0.25,
        color: [1.0, 0.0, 0.0, 1.0],
        lit: [0.0, 0.0, 1.0, 1.0],
        notes: None,
    }));
    let frame = Frame {
        play_seconds: 8.192,
        visible_seconds: 12.8,
        duration: 8.192,
        first_bar_beat: 0.0,
        grid: steady_grid(120.0, 0.0),
        cue: None,
        loop_range: None,
        loop_marking: None,
        hotcues: [None; 16],
        memory: Vec::new(),
        slip: None,
        gain: 1.0,
        tempos: Vec::new(),
        keys: Vec::new(),
        phrases: Vec::new(),
    };
    view.render(&device, &queue, &renderer, Some(&frame), 1.0);
    let data = read_back(&device, &queue, &view);
    // 40 px per second; the play line at x 256.
    let px = |x: u32, y: u32| {
        let i = ((y * w + x) * 4) as usize;
        [data[i], data[i + 1], data[i + 2]]
    };
    // The played note, 1.8 s back (clear of the beat lines), on the bottom row (y 30..40): red.
    let p = px(256 - 72, 35);
    assert!(p[0] > 150 && p[2] < 80, "played note: {p:?}");
    // The held note, 0.4 s back on the top row (y 0..10), is lit inside.
    let p = px(256 - 16, 5);
    assert!(p[0] > 150 && p[1] > 50, "held note: {p:?}");
    // The fill, 0.85 s ahead on row 1 (y 20..30): blue.
    let p = px(256 + 34, 25);
    assert!(p[2] > 150 && p[0] < 80, "fill: {p:?}");
}

#[test]
fn draws_knob_levels() {
    use opendj_waveform::{Lanes, Mark, MarkKind};
    let Some((device, queue)) = gpu() else {
        eprintln!("no GPU adapter; skipping");
        return;
    };
    let renderer = WaveformRenderer::new(&device, &queue);
    let track = Arc::new(GpuTrack::new(
        &device,
        &queue,
        &renderer,
        1,
        &levels(vec![[0; 8]; 8192]),
        1000.0,
    ));
    let (w, h) = (512u32, 40u32);
    let mut view = WaveformView::new(&device, Mode::Scrolling, w, h);
    view.set_track(&device, &renderer, Some(&track));
    view.set_live(true);
    // One lane: a knob at half way up in the marks' colour, then rising in
    // colour 4 (green, #7BE495).
    view.set_lanes(Some(Lanes {
        count: 1,
        tinted: 0,
        marks: vec![
            Mark {
                start: 6.0,
                end: 7.5,
                lane: 0,
                kind: MarkKind::Level {
                    from: 0.5,
                    to: 0.5,
                    color: 0,
                },
            },
            Mark {
                start: 7.5,
                end: 8.192,
                lane: 0,
                kind: MarkKind::Level {
                    from: 0.5,
                    to: 1.0,
                    color: 4,
                },
            },
        ],
        trace: 0.25,
        color: [1.0, 0.0, 0.0, 1.0],
        lit: [0.0, 0.0, 1.0, 1.0],
        notes: None,
    }));
    let frame = Frame {
        play_seconds: 8.192,
        visible_seconds: 12.8,
        duration: 8.192,
        first_bar_beat: 0.0,
        grid: steady_grid(120.0, 0.0),
        cue: None,
        loop_range: None,
        loop_marking: None,
        hotcues: [None; 16],
        memory: Vec::new(),
        slip: None,
        gain: 1.0,
        tempos: Vec::new(),
        keys: Vec::new(),
        phrases: Vec::new(),
    };
    view.render(&device, &queue, &renderer, Some(&frame), 1.0);
    let data = read_back(&device, &queue, &view);
    // How red a pixel is (bar numbers along the top are grey).
    let red = |x: u32, y: u32| {
        let i = ((y * w + x) * 4) as usize;
        data[i].saturating_sub(data[i + 1])
    };
    // 2 s back (clear of the beat lines): the line half way up, and no
    // fill under it.
    let line = (0..h).max_by_key(|&y| red(176, y)).unwrap();
    assert!((18..=22).contains(&line), "line at y {line}");
    let (on, under, over) = (red(176, line), red(176, 32), red(176, 14));
    assert!(on > 150, "line: {on}");
    assert!(under < 10 && over < 10, "under {under} over {over}");
    // Rising after 7.5 s: higher up near the play line, in green.
    let green = |x: u32, y: u32| {
        let i = ((y * w + x) * 4) as usize;
        data[i + 1].saturating_sub(data[i + 2] / 2 + data[i] / 2)
    };
    let rising = (0..h).max_by_key(|&y| green(250, y)).unwrap();
    assert!(
        green(250, rising) > 50,
        "green line: {:?}",
        &data[((rising * w + 250) * 4) as usize..][..3]
    );
    assert!(rising < line - 5, "rising line at y {rising}");
    // Nothing past the play line.
    assert!(
        red(300, line) < 20,
        "past the play line: {}",
        red(300, line)
    );
}

/// The scrolling waveform flags each phrase start: a line in its colour
/// down the waveform and a tab with its name under the bar numbers; a live
/// deck adds a strip along the top. Too short for tabs, only the lines.
#[test]
fn draws_phrase_flags() {
    let Some((device, queue)) = gpu() else {
        eprintln!("no GPU adapter; skipping");
        return;
    };
    let renderer = WaveformRenderer::new(&device, &queue);
    let track = Arc::new(GpuTrack::new(
        &device,
        &queue,
        &renderer,
        1,
        &levels(vec![[0; 8]; 100_000]),
        1000.0,
    ));
    let (w, h) = (1024u32, 120u32);
    let frame = Frame {
        play_seconds: 50.0,
        visible_seconds: 8.0,
        duration: 100.0,
        first_bar_beat: 0.0,
        grid: [None; opendj_waveform::GRID_SECTIONS],
        cue: None,
        loop_range: None,
        loop_marking: None,
        hotcues: [None; 16],
        memory: Vec::new(),
        slip: None,
        gain: 1.0,
        // The drop starts at x = 768 (2 s right of the middle, 128 px a second).
        tempos: Vec::new(),
        keys: Vec::new(),
        phrases: vec![(40.0, PhraseKind::Build), (52.0, PhraseKind::Drop)],
    };
    let draw = |view: &mut WaveformView, frame: &Frame| {
        view.set_track(&device, &renderer, Some(&track));
        view.render(&device, &queue, &renderer, Some(frame), 1.0);
        let data = read_back(&device, &queue, view);
        let w = view.size().0;
        move |x: u32, y: u32| {
            let i = ((y * w + x) * 4) as usize;
            [data[i], data[i + 1], data[i + 2]]
        }
    };
    let mut view = WaveformView::new(&device, Mode::Scrolling, w, h);
    let px = draw(&mut view, &frame);
    // The line, rose, from top to bottom.
    for y in [2, 60, 117] {
        let c = px(768, y);
        assert!(c[0] > 120 && c[0] > c[2] + 40, "drop line at y {y}: {c:?}");
    }
    // The tab: rose behind white letters, rows 15 to 28.
    let tab: Vec<[u8; 3]> = (768..808).map(|x| px(x, 21)).collect();
    assert!(
        tab.iter().any(|c| c[0] > 150 && c[1] < 120),
        "rose tab: {tab:?}"
    );
    assert!(
        tab.iter().any(|c| c.iter().all(|&v| v > 200)),
        "white letters on the tab: {tab:?}"
    );
    // Nothing between flags: below the tab, past the line, the background
    // (off the silent track's centre line).
    let empty = px(820, 40);
    assert!(empty.iter().all(|&v| v < 40), "no band: {empty:?}");
    // No strip along the top of a track's waveform.
    let top = px(600, 1);
    assert!(top.iter().all(|&v| v < 40), "no strip on a track: {top:?}");

    // A live deck: the build's colour along the top before the drop, the
    // drop's after it.
    view.set_live(true);
    let px = draw(&mut view, &frame);
    let build = px(600, 1);
    let drop = px(900, 1);
    assert!(
        build[2] > 150 && build[0] < build[2],
        "build strip: {build:?}"
    );
    assert!(drop[0] > 150 && drop[2] < drop[0], "drop strip: {drop:?}");

    // Too short for tabs (4-Deck): the line, no tab.
    let mut thin = WaveformView::new(&device, Mode::Scrolling, w, 36);
    let px = draw(&mut thin, &frame);
    assert!(px(768, 18)[0] > 120, "line on a thin waveform");
    let beside = px(790, 20);
    assert!(beside.iter().all(|&v| v < 40), "no tab: {beside:?}");
}

/// A peak one column wide keeps its height as the waveform scrolls by part
/// of a pixel: the shape glides between pixels rather than bobbing down to
/// half height halfway between them.
#[test]
fn peaks_keep_their_height_between_pixels() {
    let Some((device, queue)) = gpu() else {
        eprintln!("no GPU adapter; skipping");
        return;
    };
    let renderer = WaveformRenderer::new(&device, &queue);
    let quiet = [10u8, 10, 10, 10, 5, 5, 5, 5];
    let mut base = vec![quiet; 60_000];
    // One loud slice, 0.1 s after the play position.
    base[30_100] = [255, 255, 255, 255, 200, 200, 200, 200];
    let track = Arc::new(GpuTrack::new(
        &device,
        &queue,
        &renderer,
        1,
        &levels(base),
        1000.0,
    ));
    let (w, h) = (640u32, 120u32);
    let mut view = WaveformView::new(&device, Mode::Scrolling, w, h);
    view.set_track(&device, &renderer, Some(&track));
    // 2.56 s across 640 pixels: 4 slices a pixel.
    let mut tallest = |play_seconds: f64| {
        let frame = Frame {
            play_seconds,
            visible_seconds: 2.56,
            duration: 60.0,
            first_bar_beat: 0.0,
            grid: steady_grid(0.0, 0.0),
            cue: None,
            loop_range: None,
            loop_marking: None,
            hotcues: [None; 16],
            memory: Vec::new(),
            slip: None,
            gain: 1.0,
            tempos: Vec::new(),
            keys: Vec::new(),
            phrases: Vec::new(),
        };
        view.render(&device, &queue, &renderer, Some(&frame), 1.0);
        let data = read_back(&device, &queue, &view);
        // The first row from the top where the peak's pixels differ from
        // the background, away from the play line.
        (0..h)
            .find(|&y| {
                (330..w).any(|x| {
                    let i = ((y * w + x) * 4) as usize;
                    let bg = ((y * w + 600) * 4) as usize;
                    (0..3).any(|c| data[i + c].abs_diff(data[bg + c]) > 8)
                })
            })
            .expect("the peak is drawn")
    };
    let on_pixel = tallest(30.0);
    for offset in [0.0005, 0.001, 0.0015, 0.002, 0.003] {
        let between = tallest(30.0 + offset);
        assert!(
            between.abs_diff(on_pixel) <= 1,
            "peak top at row {between} {offset} s on, row {on_pixel} on a pixel"
        );
    }
}

/// Zoomed right out, where the picture moves under two pixels a frame, it
/// glides between pixels rather than stepping a whole one now and then:
/// a part-pixel later frame differs from the first, and the peak keeps
/// its height. Zoomed in, it moves in whole pixels.
#[test]
fn glides_between_pixels_zoomed_right_out() {
    let Some((device, queue)) = gpu() else {
        eprintln!("no GPU adapter; skipping");
        return;
    };
    let renderer = WaveformRenderer::new(&device, &queue);
    let quiet = [10u8, 10, 10, 10, 5, 5, 5, 5];
    let mut base = vec![quiet; 120_000];
    for i in (60_000..62_000).step_by(500) {
        base[i] = [255, 255, 255, 255, 200, 200, 200, 200];
    }
    let track = Arc::new(GpuTrack::new(
        &device,
        &queue,
        &renderer,
        1,
        &levels(base),
        1000.0,
    ));
    let (w, h) = (640u32, 120u32);
    let mut view = WaveformView::new(&device, Mode::Scrolling, w, h);
    view.set_track(&device, &renderer, Some(&track));
    let mut draw = |play_seconds: f64, visible_seconds: f64| {
        let frame = Frame {
            play_seconds,
            visible_seconds,
            duration: 120.0,
            first_bar_beat: 0.0,
            grid: [None; opendj_waveform::GRID_SECTIONS],
            cue: None,
            loop_range: None,
            loop_marking: None,
            hotcues: [None; 16],
            memory: Vec::new(),
            slip: None,
            gain: 1.0,
            tempos: Vec::new(),
            keys: Vec::new(),
            phrases: Vec::new(),
        };
        view.render(&device, &queue, &renderer, Some(&frame), 1.0);
        read_back(&device, &queue, &view)
    };
    let top = |data: &[u8]| {
        (0..h)
            .find(|&y| {
                (330..w).any(|x| {
                    let i = ((y * w + x) * 4) as usize;
                    let bg = ((y * w + 630) * 4) as usize;
                    (0..3).any(|c| data[i + c].abs_diff(data[bg + c]) > 8)
                })
            })
            .expect("the peaks are drawn")
    };
    // 64 s across 640 pixels: 10 pixels a second, 0.1 s a pixel.
    let on_pixel = draw(59.0, 64.0);
    let between = draw(59.04, 64.0);
    assert_ne!(on_pixel, between, "the picture moved part of a pixel");
    assert!(top(&between).abs_diff(top(&on_pixel)) <= 1);
    // 2.56 s across: 250 pixels a second, whole pixels.
    let on_pixel = draw(59.0, 2.56);
    let between = draw(59.0004, 2.56);
    assert_eq!(on_pixel, between, "a tenth of a pixel on draws the same");
}

/// A half overview grows from the bottom edge: the top rows stay empty for a
/// quiet track that a full overview draws round the middle, and the band
/// palettes and the Blue style draw.
#[test]
fn draws_half_overview_from_the_bottom() {
    let Some((device, queue)) = gpu() else {
        eprintln!("no GPU adapter; skipping");
        return;
    };
    let renderer = WaveformRenderer::new(&device, &queue);
    // Quiet: about a third of the height.
    let base = (0..10_000)
        .map(|_| [150, 150, 150, 150, 90, 90, 90, 90])
        .collect();
    let track = Arc::new(GpuTrack::new(
        &device,
        &queue,
        &renderer,
        1,
        &levels(base),
        1000.0,
    ));
    let (w, h) = (256u32, 60u32); // rows of 256 px meet the copy alignment
    let lit = |px: &[u8], y: u32| -> bool {
        let row = &px[(y * w * 4) as usize..((y + 1) * w * 4) as usize];
        row.chunks(4)
            .filter(|c| c[0] as u32 + c[1] as u32 + c[2] as u32 > 120)
            .count()
            > w as usize / 2
    };
    for style in [Style::Bands, Style::Blue] {
        let mut full = WaveformView::new(&device, Mode::Overview, w, h);
        full.set_style(style);
        full.set_palette(Palette::bands(1));
        full.set_track(&device, &renderer, Some(&track));
        full.render(&device, &queue, &renderer, None, 1.0);
        let mut half = WaveformView::new(&device, Mode::Overview, w, h);
        half.set_style(style);
        half.set_palette(Palette::bands(1));
        half.set_half(true);
        half.set_track(&device, &renderer, Some(&track));
        half.render(&device, &queue, &renderer, None, 1.0);
        let full_px = read_back(&device, &queue, &full);
        let half_px = read_back(&device, &queue, &half);
        // Full: the middle is drawn, the bottom edge is not.
        assert!(lit(&full_px, h / 2), "{style:?} full middle");
        assert!(!lit(&full_px, h - 2), "{style:?} full bottom");
        // Half: the bottom is drawn, the middle and top are not.
        assert!(lit(&half_px, h - 3), "{style:?} half bottom");
        assert!(!lit(&half_px, 3), "{style:?} half top");
    }
}

/// Vocals › Bar marks the sung half of a track with a cyan bar along the
/// bottom of the large waveform, and only while on; the overview has none.
#[test]
fn tints_the_sung_parts() {
    let Some((device, queue)) = gpu() else {
        eprintln!("no GPU adapter; skipping");
        return;
    };
    let renderer = WaveformRenderer::new(&device, &queue);
    // 10 s of the same level; vocals in the second half only.
    let base = (0..10_000)
        .map(|_| [200, 120, 60, 200, 160, 100, 50, 160])
        .collect();
    let vocals: Vec<u8> = (0..100).map(|i| if i < 50 { 0 } else { 255 }).collect();
    let track = Arc::new(GpuTrack::with_extras(
        &device,
        &queue,
        &renderer,
        1,
        &levels(base),
        1000.0,
        Extras {
            vocals: &vocals,
            vocal_rate: 10.0,
            ..Extras::default()
        },
    ));
    let (w, h) = (256u32, 60u32);
    // How cyan (green over red) a pixel is: on the bar along the bottom
    // edge or in the middle of the waveform.
    let green = |px: &[u8], x: u32, y: u32| {
        let i = ((y * w + x) * 4) as usize;
        px[i + 1] as i32 - px[i] as i32
    };
    for (show, style, mode) in [
        (false, Style::Rgb, Mode::Scrolling),
        (true, Style::Rgb, Mode::Scrolling),
        (true, Style::Bands, Mode::Scrolling),
        (true, Style::Stems, Mode::Scrolling),
        (true, Style::Rgb, Mode::Overview),
    ] {
        let mut view = WaveformView::new(&device, mode, w, h);
        view.set_style(style);
        view.set_show_vocals(show);
        view.set_track(&device, &renderer, Some(&track));
        // The scrolling view shows 0..10 s with the play line at 5 s.
        let frame = Frame {
            play_seconds: if mode == Mode::Scrolling { 5.0 } else { 0.0 },
            visible_seconds: 10.0,
            duration: 10.0,
            first_bar_beat: 0.0,
            grid: steady_grid(0.0, 0.0),
            cue: None,
            loop_range: None,
            loop_marking: None,
            hotcues: [None; 16],
            memory: Vec::new(),
            slip: None,
            gain: 1.0,
            tempos: Vec::new(),
            keys: Vec::new(),
            phrases: Vec::new(),
        };
        view.render(&device, &queue, &renderer, Some(&frame), 1.0);
        let px = read_back(&device, &queue, &view);
        let (sung, not) = (green(&px, w * 7 / 8, h - 2), green(&px, w / 8, h - 2));
        if show && mode == Mode::Scrolling {
            assert!(sung > not + 40, "{style:?}: sung {sung}, not {not}");
        } else {
            assert!(
                (sung - not).abs() < 5,
                "{style:?} {mode:?}: sung {sung}, not {not}"
            );
        }
        // Nothing along the top any more, and the waveform keeps its colours.
        for y in [1, h / 2] {
            let (a, b) = (green(&px, w * 7 / 8, y), green(&px, w / 8, y));
            assert!((a - b).abs() < 5, "{style:?} {mode:?} row {y}: {a} vs {b}");
        }
    }
}

/// The Stems look draws each stem in its colour where it is the loudest,
/// and RGB for a track without stem levels.
#[test]
fn draws_each_stem_in_its_color() {
    let Some((device, queue)) = gpu() else {
        eprintln!("no GPU adapter; skipping");
        return;
    };
    let renderer = WaveformRenderer::new(&device, &queue);
    let base: Vec<[u8; 8]> = (0..10_000)
        .map(|_| [200, 120, 60, 220, 160, 100, 50, 180])
        .collect();
    // Bass alone in the first half, vocals alone in the second.
    let stems: Vec<[u8; 5]> = (0..100)
        .map(|i| {
            if i < 50 {
                [0, 230, 0, 0, 0]
            } else {
                [0, 0, 0, 230, 0]
            }
        })
        .collect();
    let colors = [0x2E4E75, 0xD01010, 0xA26018, 0x10D010];
    let (w, h) = (256u32, 60u32);
    let frame = Frame {
        play_seconds: 0.0,
        visible_seconds: 8.0,
        duration: 10.0,
        first_bar_beat: 0.0,
        grid: steady_grid(0.0, 0.0),
        cue: None,
        loop_range: None,
        loop_marking: None,
        hotcues: [None; 16],
        memory: Vec::new(),
        slip: None,
        gain: 1.0,
        tempos: Vec::new(),
        keys: Vec::new(),
        phrases: Vec::new(),
    };
    let draw = |track: &Arc<GpuTrack>| {
        let mut view = WaveformView::new(&device, Mode::Overview, w, h);
        view.set_style(Style::Stems);
        view.set_track(&device, &renderer, Some(track));
        view.render(&device, &queue, &renderer, Some(&frame), 1.0);
        read_back(&device, &queue, &view)
    };
    let at = |px: &[u8], x: u32| {
        let i = ((h / 2 * w + x) * 4) as usize;
        (px[i] as i32, px[i + 1] as i32)
    };
    let with = Arc::new(GpuTrack::with_extras(
        &device,
        &queue,
        &renderer,
        1,
        &levels(base.clone()),
        1000.0,
        Extras {
            stems: &stems,
            stem_rate: 10.0,
            stem_colors: &colors,
            ..Extras::default()
        },
    ));
    let px = draw(&with);
    let (r, g) = at(&px, w / 4);
    assert!(r > g + 60, "bass half: r {r} g {g}");
    let (r, g) = at(&px, w * 3 / 4);
    assert!(g > r + 60, "vocal half: r {r} g {g}");
    // Without stem levels it is drawn, as RGB.
    let without = Arc::new(GpuTrack::new(
        &device,
        &queue,
        &renderer,
        2,
        &levels(base),
        1000.0,
    ));
    let px = draw(&without);
    let i = ((h / 2 * w + w / 2) * 4) as usize;
    assert!(px[i..i + 3].iter().any(|&c| c > 60), "drawn without stems");
}

/// Stems in three lanes: the drums in the top lane, the vocals in the
/// bottom one, nothing in a lane whose stems are silent; stacked, the
/// layers sit one on the other from the line out.
#[test]
fn lays_stems_out_in_lanes_or_stacked() {
    let Some((device, queue)) = gpu() else {
        eprintln!("no GPU adapter; skipping");
        return;
    };
    let renderer = WaveformRenderer::new(&device, &queue);
    let base: Vec<[u8; 8]> = (0..20_000)
        .map(|_| [200, 120, 60, 220, 160, 100, 50, 180])
        .collect();
    // Kick, hats, bass, other, vocals: drums and vocals loud, the music
    // lane silent.
    let stems: Vec<[u8; 5]> = (0..200).map(|_| [230, 0, 0, 0, 230]).collect();
    let colors = [0xD01010, 0x10D0D0, 0x101010, 0x101010, 0x10D010];
    let roles = [
        StemRole::Kick,
        StemRole::Hats,
        StemRole::Bass,
        StemRole::Music,
        StemRole::Vocal,
    ];
    let track = Arc::new(GpuTrack::with_extras(
        &device,
        &queue,
        &renderer,
        1,
        &levels(base),
        1000.0,
        Extras {
            stems: &stems,
            stem_rate: 10.0,
            stem_colors: &colors,
            stem_roles: &roles,
            ..Extras::default()
        },
    ));
    let (w, h) = (256u32, 90u32);
    let frame = Frame {
        play_seconds: 10.0,
        visible_seconds: 8.0,
        duration: 20.0,
        first_bar_beat: 0.0,
        grid: steady_grid(0.0, 0.0),
        cue: None,
        loop_range: None,
        loop_marking: None,
        hotcues: [None; 16],
        memory: Vec::new(),
        slip: None,
        gain: 1.0,
        tempos: Vec::new(),
        keys: Vec::new(),
        phrases: Vec::new(),
    };
    let draw = |layout: StemLayout| {
        let mut view = WaveformView::new(&device, Mode::Scrolling, w, h);
        view.set_style(Style::Stems);
        view.set_stem_layout(layout);
        view.set_track(&device, &renderer, Some(&track));
        view.render(&device, &queue, &renderer, Some(&frame), 1.0);
        read_back(&device, &queue, &view)
    };
    let at = |px: &[u8], y: u32| {
        let i = ((y * w + w / 3) * 4) as usize;
        (px[i] as i32, px[i + 1] as i32, px[i + 2] as i32)
    };
    let px = draw(StemLayout::Lanes);
    // Lanes 30 pixels tall (less the gaps): drums, music, vocals.
    let (r, g, _) = at(&px, 14);
    assert!(r > g + 60, "drums lane: r {r} g {g}");
    let (r, g, b) = at(&px, 45);
    assert!(r.max(g).max(b) < 60, "music lane empty: {r} {g} {b}");
    let (r, g, _) = at(&px, 75);
    assert!(g > r + 60, "vocal lane: r {r} g {g}");
    let px = draw(StemLayout::Stacked);
    // The kick at the line, the vocals out from it (within the headroom).
    let (r, g, _) = at(&px, h / 2);
    assert!(r > g + 60, "kick at the line: r {r} g {g}");
    let (r, g, _) = at(&px, h / 2 - 18);
    assert!(g > r + 60, "vocals further out: r {r} g {g}");
}

/// 3-Band layers as rekordbox does: equal bands draw the lows widest, the
/// overlap of low and mids in a darker mid, and the highs as a small core
/// on top rather than the whole shape.
#[test]
fn three_band_keeps_the_highs_small() {
    let Some((device, queue)) = gpu() else {
        eprintln!("no GPU adapter; skipping");
        return;
    };
    let renderer = WaveformRenderer::new(&device, &queue);
    let base = (0..10_000)
        .map(|_| [200, 200, 200, 220, 200, 200, 200, 220])
        .collect();
    let track = Arc::new(GpuTrack::new(
        &device,
        &queue,
        &renderer,
        1,
        &levels(base),
        1000.0,
    ));
    let (w, h) = (256u32, 100u32);
    let mut view = WaveformView::new(&device, Mode::Scrolling, w, h);
    view.set_style(Style::Bands);
    view.set_palette(Palette::bands(0));
    view.set_track(&device, &renderer, Some(&track));
    let frame = Frame {
        play_seconds: 5.0,
        visible_seconds: 4.0,
        duration: 10.0,
        first_bar_beat: 0.0,
        grid: steady_grid(120.0, 0.0),
        cue: None,
        loop_range: None,
        loop_marking: None,
        hotcues: [None; 16],
        memory: Vec::new(),
        slip: None,
        gain: 1.0,
        tempos: Vec::new(),
        keys: Vec::new(),
        phrases: vec![],
    };
    view.render(&device, &queue, &renderer, Some(&frame), 1.0);
    let px = read_back(&device, &queue, &view);
    let at = |y: u32| -> [u8; 3] {
        let i = ((y * w + 60) * 4) as usize;
        [px[i], px[i + 1], px[i + 2]]
    };
    // Rows above the centre, from the edge in: background, low (blue),
    // the low-and-mid overlap (dark orange), then the highs (cream).
    let blue = |c: [u8; 3]| c[2] > 150 && c[0] < 60;
    let orange = |c: [u8; 3]| c[0] > 120 && c[2] < 60;
    let cream = |c: [u8; 3]| c[0] > 200 && c[1] > 200 && c[2] > 170;
    let top = (0..h / 2)
        .find(|&y| !(at(y)[0] < 40 && at(y)[2] < 40))
        .unwrap();
    let rows: Vec<u32> = (top..h / 2).collect();
    let count = |f: &dyn Fn([u8; 3]) -> bool| rows.iter().filter(|&&y| f(at(y))).count();
    assert!(blue(at(top + 1)), "lows outermost: {:?}", at(top + 1));
    assert!(count(&orange) > 0, "overlap drawn");
    let highs = count(&cream);
    assert!(highs > 0, "highs drawn");
    assert!(
        highs * 3 < rows.len(),
        "highs a small core: {highs} of {}",
        rows.len()
    );
}

/// The 3-Band overview stacks the bands at their real loudness, as
/// rekordbox's does: a loud stretch leaves headroom instead of filling the
/// height, and a quiet one sits well below it.
#[test]
fn three_band_overview_follows_loudness() {
    let Some((device, queue)) = gpu() else {
        eprintln!("no GPU adapter; skipping");
        return;
    };
    let renderer = WaveformRenderer::new(&device, &queue);
    // A quiet first half, a loud second half.
    let base = (0..20_000)
        .map(|i| {
            if i < 10_000 {
                [90, 90, 90, 100, 60, 60, 60, 70]
            } else {
                [200, 200, 200, 220, 130, 130, 130, 150]
            }
        })
        .collect();
    let track = Arc::new(GpuTrack::new(
        &device,
        &queue,
        &renderer,
        1,
        &levels(base),
        1000.0,
    ));
    let (w, h) = (256u32, 100u32);
    let mut view = WaveformView::new(&device, Mode::Overview, w, h);
    view.set_style(Style::Bands);
    view.set_palette(Palette::bands(0));
    view.set_half(true);
    view.set_track(&device, &renderer, Some(&track));
    let frame = Frame {
        play_seconds: 0.0,
        visible_seconds: 8.0,
        duration: 20.0,
        first_bar_beat: 0.0,
        grid: steady_grid(120.0, 0.0),
        cue: None,
        loop_range: None,
        loop_marking: None,
        hotcues: [None; 16],
        memory: Vec::new(),
        slip: None,
        gain: 1.0,
        tempos: Vec::new(),
        keys: Vec::new(),
        phrases: vec![],
    };
    view.render(&device, &queue, &renderer, Some(&frame), 1.0);
    let px = read_back(&device, &queue, &view);
    // How tall column `x` is drawn, in rows from the bottom.
    let tall = |x: u32| -> u32 {
        (0..h)
            .find(|&y| {
                let i = ((y * w + x) * 4) as usize;
                px[i] as u32 + px[i + 1] as u32 + px[i + 2] as u32 > 120
            })
            .map_or(0, |y| h - y)
    };
    let (quiet, loud) = (tall(w / 4), tall(3 * w / 4));
    assert!(loud < h * 9 / 10, "loud leaves headroom: {loud} of {h}");
    assert!(quiet * 2 < loud, "quiet sits lower: {quiet} vs {loud}");
    // The lows are the base: the bottom row is blue.
    let i = (((h - 2) * w + 3 * w / 4) * 4) as usize;
    assert!(
        px[i + 2] > 150 && px[i] < 60,
        "low at the base: {:?}",
        &px[i..i + 3]
    );
}

/// The overview's outline is the slice's peak with the highs held down:
/// bass as loud as hiss stands well over twice as tall, and the shape is
/// lightest on its centre line (the bass with a glare), darker at the edges.
#[test]
fn overview_holds_the_highs_down() {
    let Some((device, queue)) = gpu() else {
        eprintln!("no GPU adapter; skipping");
        return;
    };
    let renderer = WaveformRenderer::new(&device, &queue);
    // Bass for the first half, hiss as loud for the second (stored as
    // square roots, the highs with the analyser's lift of 2).
    let base = (0..20_000)
        .map(|i| {
            if i < 10_000 {
                [198, 20, 20, 198, 140, 14, 14, 140]
            } else {
                [20, 20, 255, 198, 14, 14, 180, 140]
            }
        })
        .collect();
    let track = Arc::new(GpuTrack::new(
        &device,
        &queue,
        &renderer,
        1,
        &levels(base),
        1000.0,
    ));
    let (w, h) = (256u32, 100u32);
    for style in [Style::Rgb, Style::Bands] {
        let mut view = WaveformView::new(&device, Mode::Overview, w, h);
        view.set_style(style);
        view.set_palette(Palette::bands(0));
        view.set_track(&device, &renderer, Some(&track));
        let frame = Frame {
            play_seconds: 0.0,
            visible_seconds: 8.0,
            duration: 20.0,
            first_bar_beat: 0.0,
            grid: steady_grid(120.0, 0.0),
            cue: None,
            loop_range: None,
            loop_marking: None,
            hotcues: [None; 16],
            memory: Vec::new(),
            slip: None,
            gain: 1.0,
            tempos: Vec::new(),
            keys: Vec::new(),
            phrases: vec![],
        };
        view.render(&device, &queue, &renderer, Some(&frame), 1.0);
        let px = read_back(&device, &queue, &view);
        let light = |x: u32, y: u32| -> u32 {
            let i = ((y * w + x) * 4) as usize;
            px[i] as u32 + px[i + 1] as u32 + px[i + 2] as u32
        };
        // How many rows of column `x` are drawn.
        let tall = |x: u32| (0..h).filter(|&y| light(x, y) > 120).count() as u32;
        let (bass, hiss) = (tall(w / 4), tall(3 * w / 4));
        assert!(bass > h / 3, "{style:?} bass is tall: {bass} of {h}");
        assert!(
            bass > hiss * 2,
            "{style:?} hiss is held down: {bass} vs {hiss}"
        );
        if style == Style::Rgb {
            let core = light(w / 4, h / 2) as f32;
            let edge = light(w / 4, h / 2 - bass * 9 / 20) as f32;
            assert!(
                edge < core * 0.9 && edge > core * 0.3,
                "edges darker than the centre line: {edge} vs {core}"
            );
        }
    }
}

/// Scrolling by part of a pixel draws, in every look, one of the frames a
/// whole pixel either side, crisp: nothing about the shapes bobs up and
/// down or goes soft between pixels. (Stems once sampled each pixel around
/// its own position, so their outlines changed as they scrolled; and
/// blending two frames kept the shapes' size but softened their outline
/// halfway between pixels, a shimmer in loud passages.)
#[test]
fn scrolling_stays_crisp_in_every_look() {
    let Some((device, queue)) = gpu() else {
        eprintln!("no GPU adapter; skipping");
        return;
    };
    let renderer = WaveformRenderer::new(&device, &queue);
    // Busy music: a loud hit every beat over a noisy bed, and noisy stems.
    let mut seed = 12345u32;
    let mut noise = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        (seed % 1000) as f32 / 1000.0
    };
    let base: Vec<[u8; 8]> = (0..60_000)
        .map(|i| {
            let beat = if i % 469 < 30 { 1.0 } else { 0.45 };
            let mut s = [0u8; 8];
            for k in 0..4 {
                s[k] = (255.0 * beat * (0.5 + 0.5 * noise())) as u8;
                s[k + 4] = (s[k] as f32 * 0.7) as u8;
            }
            s
        })
        .collect();
    let stems: Vec<[u8; opendj_waveform::MAX_STEMS]> = (0..6000)
        .map(|_| std::array::from_fn(|_| (255.0 * noise()) as u8))
        .collect();
    let colors = [0xff0000, 0x00ff00, 0x0000ff, 0xffff00];
    let track = Arc::new(GpuTrack::with_extras(
        &device,
        &queue,
        &renderer,
        1,
        &levels(base),
        1000.0,
        Extras {
            stems: &stems,
            stem_rate: 100.0,
            stem_colors: &colors,
            ..Extras::default()
        },
    ));
    // 10 s across 1408 pixels (rows a multiple of 256 bytes, for reading back).
    let (w, h) = (1408u32, 200u32);
    let visible = 10.0;
    for (style, half) in [
        (Style::Rgb, false),
        (Style::Rgb, true),
        (Style::Bands, false),
        (Style::Blue, false),
        (Style::Stems, false),
    ] {
        let mut view = WaveformView::new(&device, Mode::Scrolling, w, h);
        view.set_style(style);
        view.set_half(half);
        view.set_track(&device, &renderer, Some(&track));
        // How much each column right of the play line differs from the
        // background, summed down the column, `pixels` on from 30 s.
        let mut ink = |pixels: f64| -> Vec<f64> {
            let frame = Frame {
                play_seconds: 30.0 + pixels * visible / w as f64,
                visible_seconds: visible,
                duration: 60.0,
                first_bar_beat: 0.0,
                grid: steady_grid(0.0, 0.0),
                cue: None,
                loop_range: None,
                loop_marking: None,
                hotcues: [None; 16],
                memory: Vec::new(),
                slip: None,
                gain: 1.0,
                tempos: Vec::new(),
                keys: Vec::new(),
                phrases: Vec::new(),
            };
            view.render(&device, &queue, &renderer, Some(&frame), 1.0);
            let px = read_back(&device, &queue, &view);
            (760..w - 30)
                .map(|x| {
                    (0..h)
                        .map(|y| {
                            let i = ((y * w + x) * 4) as usize;
                            (0..3)
                                .map(|c| px[i + c].abs_diff(px[c]) as f64)
                                .sum::<f64>()
                        })
                        .sum()
                })
                .collect()
        };
        let (before, after) = (ink(0.0), ink(1.0));
        for k in 1..8 {
            let t = k as f64 / 8.0;
            let between = ink(t);
            let off = |frame: &[f64]| {
                let diff: f64 = (0..frame.len())
                    .map(|x| (between[x] - frame[x]).abs())
                    .sum();
                diff / frame.iter().sum::<f64>()
            };
            let nearest = off(&before).min(off(&after));
            assert!(
                nearest < 0.01,
                "{style:?} (half {half}) {t} px on: {:.1}% off a whole-pixel frame",
                100.0 * nearest
            );
        }
    }
}

/// Tempo labels on the scrolling waveform: a grey tab with the BPM where
/// one stands alone, and the BPM after the name in a phrase's flag when it
/// is within two beats of the phrase start.
#[test]
fn draws_tempo_labels_alone_and_in_phrase_flags() {
    let Some((device, queue)) = gpu() else {
        eprintln!("no GPU adapter; skipping");
        return;
    };
    let renderer = WaveformRenderer::new(&device, &queue);
    let track = Arc::new(GpuTrack::new(
        &device,
        &queue,
        &renderer,
        1,
        &levels(vec![[0; 8]; 100_000]),
        1000.0,
    ));
    let (w, h) = (512u32, 80u32);
    let mut view = WaveformView::new(&device, Mode::Scrolling, w, h);
    view.set_track(&device, &renderer, Some(&track));
    // 8 s across 512 pixels around 30 s: 64 pixels a second, 30 s at 256.
    let label = |seconds, bpm| TempoLabel {
        seconds,
        bpm,
        tenths: false,
    };
    let frame = |tempos: Vec<TempoLabel>| Frame {
        play_seconds: 30.0,
        visible_seconds: 8.0,
        duration: 100.0,
        first_bar_beat: 0.0,
        grid: steady_grid(120.0, 0.0),
        cue: None,
        loop_range: None,
        loop_marking: None,
        hotcues: [None; 16],
        memory: Vec::new(),
        slip: None,
        gain: 1.0,
        phrases: vec![(0.0, PhraseKind::Intro), (32.0, PhraseKind::Drop)],
        tempos,
        keys: Vec::new(),
    };
    let mut draw = |tempos| {
        view.render(&device, &queue, &renderer, Some(&frame(tempos)), 1.0);
        read_back(&device, &queue, &view)
    };
    let px = |data: &[u8], x: u32, y: u32| {
        let i = ((y * w + x) * 4) as usize;
        [data[i], data[i + 1], data[i + 2]]
    };
    // The drop's tab along its row: how far its rose colour reaches.
    let tab_end = |data: &[u8]| {
        (384..w)
            .take_while(|&x| {
                let c = px(data, x, 17);
                c[0] > c[2] + 30 || c[0] > 200
            })
            .last()
            .unwrap_or(384)
    };
    let plain = draw(Vec::new());
    let grey_at = px(&plain, 196, 17);
    assert!(grey_at[0] < 40, "no tab before a label: {grey_at:?}");
    // 29 s stands alone (64 px before 30 s); 32.5 s is one beat after the drop.
    let both = draw(vec![label(29.0, 124.0), label(32.5, 126.0)]);
    let grey = px(&both, 194, 17);
    assert!(
        (70..110).contains(&grey[0]) && grey[0].abs_diff(grey[2]) < 12,
        "a grey tab at 29 s: {grey:?}"
    );
    // White figures in it.
    let ink = (196..230).map(|x| px(&both, x, 21)[1]).max().unwrap();
    assert!(ink > 200, "BPM figures in the tab: {ink}");
    // The drop's flag grows by the BPM, with no grey tab of its own.
    let (short, long) = (tab_end(&plain), tab_end(&both));
    assert!(long > short + 20, "flag {short} -> {long} with its BPM");
    for x in 384..long {
        let c = px(&both, x, 17);
        assert!(
            !(c[0] < 110 && c[0] > 70 && c[0].abs_diff(c[2]) < 12),
            "no grey in the flag at {x}"
        );
    }
    // Shown to a tenth: wider than the whole number.
    let tenth = draw(vec![TempoLabel {
        tenths: true,
        ..label(32.5, 126.0)
    }]);
    assert!(tab_end(&tenth) > long + 4, "the tenth widens the flag");
}

/// Key labels on the scrolling waveform: a chip in the key's colour after
/// the phrase flag at the change, or on its own away from phrase starts.
#[test]
fn draws_key_labels_on_phrase_flags_and_alone() {
    let Some((device, queue)) = gpu() else {
        eprintln!("no GPU adapter; skipping");
        return;
    };
    let renderer = WaveformRenderer::new(&device, &queue);
    let track = Arc::new(GpuTrack::new(
        &device,
        &queue,
        &renderer,
        1,
        &levels(vec![[0; 8]; 100_000]),
        1000.0,
    ));
    let (w, h) = (512u32, 80u32);
    let mut view = WaveformView::new(&device, Mode::Scrolling, w, h);
    view.set_track(&device, &renderer, Some(&track));
    // 8 s across 512 pixels around 30 s: 64 pixels a second, 32 s at 384.
    let frame = |keys: Vec<KeyLabel>| Frame {
        play_seconds: 30.0,
        visible_seconds: 8.0,
        duration: 100.0,
        first_bar_beat: 0.0,
        grid: steady_grid(120.0, 0.0),
        cue: None,
        loop_range: None,
        loop_marking: None,
        hotcues: [None; 16],
        memory: Vec::new(),
        slip: None,
        gain: 1.0,
        phrases: vec![(0.0, PhraseKind::Intro), (32.0, PhraseKind::Drop)],
        tempos: Vec::new(),
        keys,
    };
    let mut draw = |keys| {
        view.render(&device, &queue, &renderer, Some(&frame(keys)), 1.0);
        read_back(&device, &queue, &view)
    };
    let px = |data: &[u8], x: u32, y: u32| {
        let i = ((y * w + x) * 4) as usize;
        [data[i], data[i + 1], data[i + 2]]
    };
    // Key 3's green: far more green than red or blue.
    let green = |c: [u8; 3]| c[1] > 180 && c[1] > c[0] + 50 && c[1] > c[2] + 60;
    let label = |seconds, text: &str| KeyLabel {
        seconds,
        text: text.into(),
        wheel: 3,
    };
    let plain = draw(Vec::new());
    assert!(
        !(384..w).any(|x| green(px(&plain, x, 17))),
        "no chip without a key"
    );
    // On the drop's flag: green after its rose tab.
    let joined = draw(vec![label(32.0, "3B")]);
    let first_green = (384..w).find(|&x| green(px(&joined, x, 17)));
    assert!(
        first_green.is_some_and(|x| x > 400),
        "a chip after the flag: {first_green:?}"
    );
    // Dark letters on it.
    let x0 = first_green.unwrap();
    let dark = (x0..x0 + 20).any(|x| px(&joined, x, 21)[1] < 90);
    assert!(dark, "the key's letters on the chip");
    // Alone at 29 s (pixel 192): a chip there, and a line down the waveform.
    let alone = draw(vec![label(29.0, "D#m")]);
    assert!(
        (193..205).any(|x| green(px(&alone, x, 17))),
        "a chip at 29 s"
    );
    assert!(
        (190..195).any(|x| px(&alone, x, 60)[1] > 100),
        "a line at 29 s"
    );
}

/// A 50 Hz sine of 48 000 frames a second at full scale, for the real wave.
struct Sine;

impl opendj_waveform::Samples for Sine {
    fn sample_rate(&self) -> f64 {
        48_000.0
    }
    fn len(&self) -> usize {
        48_000 * 60
    }
    fn ready(&self) -> usize {
        self.len()
    }
    fn min_max(&self, from: usize, to: usize) -> [f32; 2] {
        (from..to)
            .map(|i| (i as f64 * std::f64::consts::TAU * 50.0 / 48_000.0).sin() as f32)
            .fold([f32::MAX, f32::MIN], |[lo, hi], v| [lo.min(v), hi.max(v)])
    }
    fn top(&self) -> Option<f32> {
        Some(1.0)
    }
}

/// Zoomed right in, the real wave swings above and below the centre line
/// with the audio, where the summary is mirrored; zoomed out (or without
/// the audio) it stays mirrored.
#[test]
fn draws_the_real_wave_zoomed_right_in() {
    let Some((device, queue)) = gpu() else {
        eprintln!("no GPU adapter; skipping");
        return;
    };
    let renderer = WaveformRenderer::new(&device, &queue);
    // A summary of a loud steady tone: every slice at full level.
    let track = Arc::new(GpuTrack::new(
        &device,
        &queue,
        &renderer,
        1,
        &levels(vec![[200, 120, 60, 255, 140, 80, 40, 180]; 60_000]),
        1000.0,
    ));
    let (w, h) = (1024u32, 120u32);
    // How much ink there is above and below the centre line, in the column
    // at `x`.
    let halves = |px: &[u8], x: u32| -> (f64, f64) {
        let ink = |y: u32| -> f64 {
            let i = ((y * w + x) * 4) as usize;
            (0..3).map(|c| px[i + c].abs_diff(px[c]) as f64).sum()
        };
        let above = (2..h / 2 - 3).map(ink).sum();
        let below = (h / 2 + 3..h - 2).map(ink).sum();
        (above, below)
    };
    let frame = |visible: f64| Frame {
        play_seconds: 30.0,
        visible_seconds: visible,
        duration: 60.0,
        first_bar_beat: 0.0,
        grid: steady_grid(0.0, 0.0),
        cue: None,
        loop_range: None,
        loop_marking: None,
        hotcues: [None; 16],
        memory: Vec::new(),
        slip: None,
        gain: 1.0,
        tempos: Vec::new(),
        keys: Vec::new(),
        phrases: Vec::new(),
    };
    for style in [Style::Rgb, Style::Blue, Style::Mono] {
        let mut view = WaveformView::new(&device, Mode::Scrolling, w, h);
        view.set_style(style);
        view.set_track(&device, &renderer, Some(&track));
        view.set_samples(Some(Arc::new(Sine)));
        // 0.4 s across: 20 cycles, about 51 pixels each. A column where
        // the wave is high draws above the line only, one where it is low
        // below only.
        view.render(&device, &queue, &renderer, Some(&frame(0.4)), 1.0);
        let px = read_back(&device, &queue, &view);
        let (mut up, mut down) = (0, 0);
        for x in 0..w {
            let (a, b) = halves(&px, x);
            if a > 4.0 * b.max(1.0) {
                up += 1;
            } else if b > 4.0 * a.max(1.0) {
                down += 1;
            }
        }
        assert!(up > 300 && down > 300, "{style:?}: {up} up, {down} down");
        // 30 s across: the summary, mirrored about the line.
        view.render(&device, &queue, &renderer, Some(&frame(30.0)), 1.0);
        let px = read_back(&device, &queue, &view);
        for x in (0..w).step_by(37) {
            let (a, b) = halves(&px, x);
            assert!(
                (a - b).abs() <= 0.05 * a.max(b),
                "{style:?} at {x}: {a} {b}"
            );
        }
        // Zoomed in on a live deck, with an earlier track's audio still
        // set: the live trace alone, never that track's real wave.
        view.set_live(true);
        view.render(&device, &queue, &renderer, Some(&frame(0.4)), 1.0);
        let px = read_back(&device, &queue, &view);
        for x in (0..w).step_by(37) {
            let (a, b) = halves(&px, x);
            assert!(
                (a - b).abs() <= 0.05 * a.max(b),
                "{style:?} live at {x}: {a} {b}"
            );
        }
        view.set_live(false);
        // Zoomed in without the audio: the summary too.
        view.set_samples(None);
        view.render(&device, &queue, &renderer, Some(&frame(0.4)), 1.0);
        let px = read_back(&device, &queue, &view);
        for x in (0..w).step_by(37) {
            let (a, b) = halves(&px, x);
            assert!(
                (a - b).abs() <= 0.05 * a.max(b),
                "{style:?} at {x}: {a} {b}"
            );
        }
        // At Low quality, with the audio: the summary too.
        view.set_samples(Some(Arc::new(Sine)));
        view.set_quality(Quality::Low);
        view.render(&device, &queue, &renderer, Some(&frame(0.4)), 1.0);
        let px = read_back(&device, &queue, &view);
        for x in (0..w).step_by(37) {
            let (a, b) = halves(&px, x);
            assert!(
                (a - b).abs() <= 0.05 * a.max(b),
                "{style:?} Low at {x}: {a} {b}"
            );
        }
    }
}

/// A 50 Hz tone riding on a DC offset: from -0.1 to +0.9.
struct Offset;

impl opendj_waveform::Samples for Offset {
    fn sample_rate(&self) -> f64 {
        48_000.0
    }
    fn len(&self) -> usize {
        48_000 * 60
    }
    fn ready(&self) -> usize {
        self.len()
    }
    fn min_max(&self, from: usize, to: usize) -> [f32; 2] {
        (from..to)
            .map(|i| 0.4 + 0.5 * (i as f64 * std::f64::consts::TAU * 50.0 / 48_000.0).sin() as f32)
            .fold([f32::MAX, f32::MIN], |[lo, hi], v| [lo.min(v), hi.max(v)])
    }
    fn top(&self) -> Option<f32> {
        Some(1.0)
    }
}

/// Zoomed out, the large waveforms keep the mirrored summary even with the
/// audio at hand, so a DC offset doesn't push them off the centre line.
/// Mono draws in its tint.
#[test]
fn keeps_the_summary_zoomed_out() {
    let Some((device, queue)) = gpu() else {
        eprintln!("no GPU adapter; skipping");
        return;
    };
    let renderer = WaveformRenderer::new(&device, &queue);
    let track = Arc::new(GpuTrack::new(
        &device,
        &queue,
        &renderer,
        1,
        &levels(vec![[200, 120, 60, 255, 140, 80, 40, 180]; 60_000]),
        1000.0,
    ));
    let (w, h) = (1024u32, 120u32);
    let ink = |px: &[u8], x: u32, y: u32| -> f64 {
        let i = ((y * w + x) * 4) as usize;
        (0..3).map(|c| px[i + c].abs_diff(px[c]) as f64).sum()
    };
    let halves = |px: &[u8], x: u32| -> (f64, f64) {
        let above = (2..h / 2 - 3).map(|y| ink(px, x, y)).sum();
        let below = (h / 2 + 3..h - 2).map(|y| ink(px, x, y)).sum();
        (above, below)
    };
    let frame = Frame {
        play_seconds: 30.0,
        // About 10 ms a pixel: well past where the real wave fades out
        // when mirrored.
        visible_seconds: 10.0,
        duration: 60.0,
        first_bar_beat: 0.0,
        grid: steady_grid(0.0, 0.0),
        cue: None,
        loop_range: None,
        loop_marking: None,
        hotcues: [None; 16],
        memory: Vec::new(),
        slip: None,
        gain: 1.0,
        tempos: Vec::new(),
        keys: Vec::new(),
        phrases: Vec::new(),
    };
    for style in [Style::Rgb, Style::Tone] {
        let mut view = WaveformView::new(&device, Mode::Scrolling, w, h);
        view.set_style(style);
        view.set_palette(Palette {
            low: [0.2, 0.9, 0.4, 1.0],
            ..Palette::default()
        });
        view.set_track(&device, &renderer, Some(&track));
        view.set_samples(Some(Arc::new(Offset)));
        view.render(&device, &queue, &renderer, Some(&frame), 1.0);
        let px = read_back(&device, &queue, &view);
        for x in (0..w).step_by(37) {
            let (a, b) = halves(&px, x);
            assert!(
                (a - b).abs() <= 0.05 * a.max(b),
                "{style:?} mirrored at {x}: {a} {b}"
            );
        }
        if style == Style::Tone {
            // Green leads: the tint, not RGB's band colours.
            let (x, y) = (w / 3, h / 2 - 12);
            let i = ((y * w + x) * 4) as usize;
            assert!(
                px[i + 1] > px[i] && px[i + 1] > px[i + 2],
                "Mono at ({x}, {y}): {:?}",
                &px[i..i + 3]
            );
        }
    }
}

fn live_frame() -> Frame {
    Frame {
        play_seconds: 8.192,
        visible_seconds: 12.8,
        duration: 8.192,
        first_bar_beat: 0.0,
        grid: [None; opendj_waveform::GRID_SECTIONS],
        cue: None,
        loop_range: None,
        loop_marking: None,
        hotcues: [None; 16],
        memory: Vec::new(),
        slip: None,
        gain: 1.0,
        tempos: Vec::new(),
        keys: Vec::new(),
        phrases: Vec::new(),
    }
}

/// A live instrument deck in the lilac look: the waveform's body violet
/// left of the play line, and the scope right of it, an open pale lilac
/// line that meets the centre line at both ends.
#[test]
fn draws_lilac_look_and_scope() {
    use opendj_waveform::{LiveLook, ScopeBackdrop, SCOPE_POINTS};
    let Some((device, queue)) = gpu() else {
        eprintln!("no GPU adapter; skipping");
        return;
    };
    let renderer = WaveformRenderer::new(&device, &queue);
    // Loud, steady sound, mostly low.
    let track = Arc::new(GpuTrack::new(
        &device,
        &queue,
        &renderer,
        1,
        &levels(vec![[200, 40, 20, 200, 160, 30, 10, 160]; 8192]),
        1000.0,
    ));
    let (w, h) = (512u32, 80u32);
    let mut view = WaveformView::new(&device, Mode::Scrolling, w, h);
    view.set_track(&device, &renderer, Some(&track));
    view.set_live(true);
    view.set_live_look(LiveLook::Lilac);
    // A square wave at full scale: four cycles.
    let scope: [f32; SCOPE_POINTS] =
        std::array::from_fn(|i| if (i / 32) % 2 == 0 { 1.0 } else { -1.0 });
    view.set_scope(Some(scope));
    view.render(&device, &queue, &renderer, Some(&live_frame()), 1.0);
    let data = read_back(&device, &queue, &view);
    let px = |x: u32, y: u32| {
        let i = ((y * w + x) * 4) as usize;
        [data[i], data[i + 1], data[i + 2]]
    };
    // Left of the play line, near the body's edge: violet (blue over red
    // over green).
    let p = px(150, 20);
    assert!(
        p[2] > p[0] && p[0] > p[1] && p[2] > 120,
        "violet body: {p:?}"
    );
    // Right of the play line, half way to the edge (clear of the taper):
    // the line near the top or bottom, and nothing filled between.
    let column: Vec<u32> = (0..h)
        .map(|y| px(400, y).iter().map(|&c| c as u32).sum())
        .collect();
    let brightest = (0..h).max_by_key(|&y| column[y as usize]).unwrap();
    assert!(!(25..55).contains(&brightest), "line at y {brightest}");
    assert!(
        column[brightest as usize] > 500,
        "line: {}",
        column[brightest as usize]
    );
    assert!(column[40] < 120, "open, no fill: {}", column[40]);
    // At the right edge it has tapered onto the centre line.
    let edge = (0..h)
        .max_by_key(|&y| px(510, y).iter().map(|&c| c as u32).sum::<u32>())
        .unwrap();
    assert!((37..=42).contains(&edge), "tapered to y {edge}");

    // In the instrument's colour (pink) with the backdrop: the body pink,
    // and behind the scope a pink fade, brighter at the top.
    view.set_live_look(LiveLook::Colored([1.0, 0.561, 0.671, 1.0]));
    view.set_scope_backdrop(ScopeBackdrop::Fade);
    view.render(&device, &queue, &renderer, Some(&live_frame()), 1.0);
    let data = read_back(&device, &queue, &view);
    let px = |x: u32, y: u32| {
        let i = ((y * w + x) * 4) as usize;
        [data[i], data[i + 1], data[i + 2]]
    };
    let p = px(150, 20);
    assert!(p[0] > p[2] && p[2] > p[1] && p[0] > 100, "pink body: {p:?}");
    let (top, bottom) = (px(470, 4), px(470, 76));
    assert!(top[0] > top[1] + 8, "pink at the top: {top:?}");
    assert!(top[0] > bottom[0] + 8, "fading down: {top:?} {bottom:?}");
}

/// The Notes view: no waveform, a band per octave, and notes as capsules
/// on two octaves of rows; one below them sits faded on the bottom row.
#[test]
fn draws_notes_view() {
    use opendj_waveform::{Lanes, Mark, MarkKind};
    let Some((device, queue)) = gpu() else {
        eprintln!("no GPU adapter; skipping");
        return;
    };
    let renderer = WaveformRenderer::new(&device, &queue);
    let track = Arc::new(GpuTrack::new(
        &device,
        &queue,
        &renderer,
        1,
        &levels(vec![[255; 8]; 8192]),
        1000.0,
    ));
    let (w, h) = (512u32, 96u32);
    let mut view = WaveformView::new(&device, Mode::Scrolling, w, h);
    view.set_track(&device, &renderer, Some(&track));
    view.set_live(true);
    // C3 to B4 (4 px rows): C4 played, E4 held, and G2 below the rows.
    let note = |n: u32, start: f64, end: f64, kind| Mark {
        start,
        end,
        lane: n,
        kind,
    };
    view.set_lanes(Some(Lanes {
        count: 24,
        tinted: 0,
        marks: vec![
            note(60, 5.0, 7.0, MarkKind::Played),
            note(64, 7.2, 8.192, MarkKind::Held),
            note(43, 5.0, 7.0, MarkKind::Played),
        ],
        trace: 0.0,
        color: [1.0, 0.0, 0.0, 1.0],
        lit: [0.0, 0.0, 1.0, 1.0],
        notes: Some(48.0),
    }));
    view.render(&device, &queue, &renderer, Some(&live_frame()), 1.0);
    let data = read_back(&device, &queue, &view);
    let px = |x: u32, y: u32| {
        let i = ((y * w + x) * 4) as usize;
        [data[i], data[i + 1], data[i + 2]]
    };
    let row_y = |n: u32| h - (n - 48) * 4 - 2;
    // No waveform: an empty stretch is only the faint band.
    let p = px(60, row_y(55));
    assert!(p.iter().all(|&c| c < 70), "no waveform: {p:?}");
    // C4, 2 s back, tinted lilac (its octave's colour, lightened).
    let p = px(176, row_y(60));
    assert!(p[2] > 200 && p[0] > 150 && p[1] < p[2], "C4: {p:?}");
    // E4, held, white.
    let p = px(240, row_y(64));
    assert!(p.iter().all(|&c| c > 230), "held E4: {p:?}");
    // G2, below the rows: on the bottom row, in octave 2's mint, faded.
    let p = px(176, row_y(48));
    assert!(
        p[1] > p[0] && p[1] > 70 && p[1] < 170,
        "G2 on the bottom row: {p:?}"
    );
    // C3's band is brighter at its C than at its B.
    let c3 = px(30, row_y(48)).iter().map(|&c| c as u32).sum::<u32>();
    let b3 = px(30, row_y(59)).iter().map(|&c| c as u32).sum::<u32>();
    assert!(c3 > b3 + 10, "band fades: C {c3}, B {b3}");
}

/// RGB on the large waveforms: a loud bass slice is red and leaves
/// headroom, the same bass dying away fades to grey, and a slice with all
/// three bands sounding at once (a kick's click) turns near white.
#[test]
fn rgb_fades_quiet_parts_to_grey_and_leaves_headroom() {
    let Some((device, queue)) = gpu() else {
        eprintln!("no GPU adapter; skipping");
        return;
    };
    let renderer = WaveformRenderer::new(&device, &queue);
    // Loud bass, quiet bass, then loud and even across the bands (stored as
    // square roots, the mids and highs with the analyser's lift).
    let base = (0..30_000)
        .map(|i| match i / 10_000 {
            0 => [255, 20, 20, 255, 180, 14, 14, 180],
            1 => [40, 4, 4, 40, 28, 3, 3, 28],
            _ => [200, 237, 255, 255, 140, 166, 198, 180],
        })
        .collect();
    let track = Arc::new(GpuTrack::new(
        &device,
        &queue,
        &renderer,
        1,
        &levels(base),
        1000.0,
    ));
    let (w, h) = (256u32, 100u32);
    let shot = |play: f64| {
        let mut view = WaveformView::new(&device, Mode::Scrolling, w, h);
        view.set_style(Style::Rgb);
        view.set_palette(Palette::rgb(1));
        view.set_track(&device, &renderer, Some(&track));
        let frame = Frame {
            play_seconds: play,
            visible_seconds: 4.0,
            duration: 30.0,
            first_bar_beat: 0.0,
            grid: steady_grid(0.0, 0.0),
            cue: None,
            loop_range: None,
            loop_marking: None,
            hotcues: [None; 16],
            memory: Vec::new(),
            slip: None,
            gain: 1.0,
            tempos: Vec::new(),
            keys: Vec::new(),
            phrases: Vec::new(),
        };
        view.render(&device, &queue, &renderer, Some(&frame), 1.0);
        read_back(&device, &queue, &view)
    };
    let px_at = |px: &[u8], y: u32| -> (i32, i32, i32) {
        // A quarter in, clear of the play line.
        let i = ((y * w + w / 4) * 4) as usize;
        (px[i] as i32, px[i + 1] as i32, px[i + 2] as i32)
    };
    let lit = |px: &[u8], y: u32| {
        let (r, g, b) = px_at(px, y);
        r + g + b > 120
    };
    let loud = shot(5.0);
    let (r, g, _) = px_at(&loud, h / 2 + 4);
    assert!(r > g + 80, "loud bass is red: r {r} g {g}");
    let tall = (0..h).filter(|&y| lit(&loud, y)).count() as u32;
    assert!(tall < h * 4 / 5, "headroom: {tall} of {h} rows");
    assert!(tall > h / 2, "still tall: {tall} of {h} rows");
    let quiet = shot(15.0);
    let (r, g, b) = px_at(&quiet, h / 2);
    assert!(
        (r - g).abs() < 30 && (g - b).abs() < 30,
        "quiet is grey: {r} {g} {b}"
    );
    let click = shot(25.0);
    let (r, g, b) = px_at(&click, h / 2 + 4);
    assert!(
        r.min(g).min(b) > 150,
        "all bands at once is near white: {r} {g} {b}"
    );
}

/// The Wave panel's Mono keeps its tint on a loud mix with strong mids
/// and highs (the analyser lifts both): it lightens a little where the
/// highs are loud, never to near white.
#[test]
fn mono_keeps_its_tint_on_a_bright_mix() {
    let Some((device, queue)) = gpu() else {
        eprintln!("no GPU adapter; skipping");
        return;
    };
    let renderer = WaveformRenderer::new(&device, &queue);
    let track = Arc::new(GpuTrack::new(
        &device,
        &queue,
        &renderer,
        1,
        &levels(vec![[200, 220, 190, 240, 180, 190, 160, 205]; 30_000]),
        1000.0,
    ));
    let (w, h) = (256u32, 100u32);
    let mut view = WaveformView::new(&device, Mode::Scrolling, w, h);
    view.set_style(Style::Tone);
    view.set_palette(Palette {
        // Lilac.
        low: [0.714, 0.612, 1.0, 1.0],
        ..Palette::default()
    });
    view.set_track(&device, &renderer, Some(&track));
    let frame = Frame {
        play_seconds: 15.0,
        visible_seconds: 4.0,
        duration: 30.0,
        first_bar_beat: 0.0,
        grid: steady_grid(0.0, 0.0),
        cue: None,
        loop_range: None,
        loop_marking: None,
        hotcues: [None; 16],
        memory: Vec::new(),
        slip: None,
        gain: 1.0,
        tempos: Vec::new(),
        keys: Vec::new(),
        phrases: Vec::new(),
    };
    view.render(&device, &queue, &renderer, Some(&frame), 1.0);
    let px = read_back(&device, &queue, &view);
    // A quarter in, just off the centre line.
    let i = (((h / 2 + 3) * w + w / 4) * 4) as usize;
    let (r, g, b) = (px[i] as i32, px[i + 1] as i32, px[i + 2] as i32);
    assert!(b > 150, "lit: {r} {g} {b}");
    assert!(b - g > 40, "still lilac, not white: {r} {g} {b}");
}

/// Follow EQ: a killed band leaves the scrolling waveform, which shrinks
/// to what is left, over a faint grey outline of the shape as analysed;
/// flat EQ draws it as without; the overview never follows.
#[test]
fn follows_the_eq() {
    let Some((device, queue)) = gpu() else {
        eprintln!("no GPU adapter; skipping");
        return;
    };
    let renderer = WaveformRenderer::new(&device, &queue);
    // Mostly bass, a little mids and highs.
    let base = (0..10_000)
        .map(|_| [220, 90, 70, 225, 210, 80, 60, 215])
        .collect();
    let track = Arc::new(GpuTrack::new(
        &device,
        &queue,
        &renderer,
        1,
        &levels(base),
        1000.0,
    ));
    let (w, h) = (256u32, 100u32);
    let frame = Frame {
        play_seconds: 5.0,
        visible_seconds: 4.0,
        duration: 10.0,
        first_bar_beat: 0.0,
        grid: [None; opendj_waveform::GRID_SECTIONS],
        cue: None,
        loop_range: None,
        loop_marking: None,
        hotcues: [None; 16],
        memory: Vec::new(),
        slip: None,
        gain: 1.0,
        tempos: Vec::new(),
        keys: Vec::new(),
        phrases: vec![],
    };
    let draw = |mode: Mode, style: Style, eq: Option<[f32; 3]>| {
        let mut view = WaveformView::new(&device, mode, w, h);
        view.set_style(style);
        view.set_eq(eq);
        view.set_track(&device, &renderer, Some(&track));
        view.render(&device, &queue, &renderer, Some(&frame), 1.0);
        read_back(&device, &queue, &view)
    };
    let at = |px: &[u8], y: u32| -> [u8; 3] {
        let i = ((y * w + 60) * 4) as usize;
        [px[i], px[i + 1], px[i + 2]]
    };
    // Rows down the column at x = 60 in colour (one channel well apart
    // from another) and rows lit at all (the grey outline included).
    let colored = |px: &[u8]| {
        (0..h)
            .filter(|&y| {
                let c = at(px, y);
                c.iter().max().unwrap() - c.iter().min().unwrap() > 40
            })
            .count()
    };
    let lit = |px: &[u8]| {
        (0..h)
            .filter(|&y| at(px, y).iter().any(|&v| v > 45))
            .count()
    };
    for style in [Style::Rgb, Style::Bands, Style::Tone] {
        let off = draw(Mode::Scrolling, style, None);
        let flat = draw(Mode::Scrolling, style, Some([1.0, 1.0, 1.0]));
        assert_eq!(
            colored(&off),
            colored(&flat),
            "{style:?}: flat EQ as analysed"
        );
        let killed = draw(Mode::Scrolling, style, Some([0.0, 1.0, 1.0]));
        assert!(
            colored(&killed) * 2 < colored(&off),
            "{style:?}: low killed shrinks the shape: {} of {}",
            colored(&killed),
            colored(&off)
        );
        assert!(
            lit(&killed) + 4 >= lit(&off),
            "{style:?}: the grey outline keeps the full shape: {} of {}",
            lit(&killed),
            lit(&off)
        );
        let half = draw(Mode::Scrolling, style, Some([0.5, 1.0, 1.0]));
        assert!(
            colored(&killed) < colored(&half) && colored(&half) < colored(&off),
            "{style:?}: a turned-down knob shrinks it part way: {} {} {}",
            colored(&killed),
            colored(&half),
            colored(&off)
        );
    }
    let overview = draw(Mode::Overview, Style::Rgb, None);
    let overview_killed = draw(Mode::Overview, Style::Rgb, Some([0.0, 1.0, 1.0]));
    assert_eq!(
        overview, overview_killed,
        "the overview keeps the whole track"
    );
}
