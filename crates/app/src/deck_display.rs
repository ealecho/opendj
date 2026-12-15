//! What the decks show: time formats, the per-deck UI handles and their
//! models, cover images, and the GPU waveform state (`Gpu`) with its key,
//! tempo and phrase labels.

use super::*;

/// How long an alert stays on screen.
pub(crate) const ALERT_SECONDS: Duration = Duration::from_secs(8);

pub(crate) fn fmt_time(seconds: f64) -> String {
    // Round to tenths first, so 479.96 s reads 8:00.0 rather than 7:60.0.
    let tenths = (seconds.max(0.0) * 10.0).round() as u64;
    format!("{}:{:02}.{}", tenths / 600, tenths / 10 % 60, tenths % 10)
}

/// Like fmt_time with two-digit minutes, "02:00.8", as the jog shows times.
pub(crate) fn fmt_clock(seconds: f64) -> String {
    let tenths = (seconds.max(0.0) * 10.0).round() as u64;
    format!(
        "{:02}:{:02}.{}",
        tenths / 600,
        tenths / 10 % 60,
        tenths % 10
    )
}

/// Whole seconds, as the deck header shows times: "7:59". Remaining time
/// counts down to 0:00 only when the track ends, so it rounds up.
pub(crate) fn fmt_seconds(seconds: f64, round_up: bool) -> String {
    let s = seconds.max(0.0);
    let s = if round_up {
        (s - 1e-6).ceil()
    } else {
        s.round()
    } as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

/// Handles to the controls the deck displays and waveforms read every frame.
pub(crate) struct DeckHandles {
    pub(crate) play: ControlHandle,
    /// The input played instead of a track (0 for none), and whether the
    /// deck is a Groove Box: either way it plays live.
    pub(crate) live_input: ControlHandle,
    pub(crate) groove: ControlHandle,
    /// The deck plays its Looper.
    pub(crate) looper: ControlHandle,
    /// Non-zero on the sync leader.
    pub(crate) sync_leader: ControlHandle,
    pub(crate) playposition: ControlHandle,
    pub(crate) rate_range: ControlHandle,
    pub(crate) rate_dir: ControlHandle,
    /// How fast the deck plays, from the engine: a synced deck can go past
    /// its tempo fader's range, so the fader alone can't say.
    pub(crate) speed: ControlHandle,
    pub(crate) bpm: ControlHandle,
    pub(crate) cue_point: ControlHandle,
    pub(crate) loop_enabled: ControlHandle,
    pub(crate) loop_start: ControlHandle,
    pub(crate) loop_end: ControlHandle,
    pub(crate) loop_in_pending: ControlHandle,
    /// The silent playhead while slipping, in seconds (-1 for none).
    pub(crate) slip_position: ControlHandle,
    pub(crate) beatloop_size: ControlHandle,
    /// The gain knob, which sizes the waveforms when Size follows gain is on.
    pub(crate) pregain: ControlHandle,
    /// The EQ's low, mid and high knobs and kills, which shape the large
    /// waveform when Follow EQ is on.
    pub(crate) eq: [ControlHandle; 3],
    pub(crate) eq_kill: [ControlHandle; 3],
    /// `[Master],external_mixer`: an outside mixer mixes, so the EQ knobs
    /// change nothing heard.
    pub(crate) external_mixer: ControlHandle,
    /// Grid edit mode (the pencil) and the grid lock: an unlocked grid in
    /// edit mode is drawn louder.
    pub(crate) beats_edit: ControlHandle,
    pub(crate) bpmlock: ControlHandle,
    /// Key shift in semitones and the key being played.
    pub(crate) pitch: ControlHandle,
    pub(crate) key: ControlHandle,
    pub(crate) hotcues: Vec<(ControlHandle, ControlHandle)>,
    /// loaded_effect of each slot of the effect unit shown under this deck.
    pub(crate) effects: Vec<ControlHandle>,
    /// The lists the deck shows, kept between frames: the UI rebuilds the
    /// rows of a replaced list, which would drop a click in progress.
    pub(crate) effect_names: Rc<VecModel<SharedString>>,
    pub(crate) stem_names: Rc<VecModel<SharedString>>,
    pub(crate) stem_colors: Rc<VecModel<slint::Color>>,
}

/// `model` as a list for the UI, with its rows replaced only when `items` differ.
pub(crate) fn kept<T: Clone + PartialEq + 'static>(
    model: &Rc<VecModel<T>>,
    items: Vec<T>,
) -> ModelRc<T> {
    if model.iter().ne(items.iter().cloned()) {
        model.set_vec(items);
    }
    ModelRc::from(model.clone())
}

pub(crate) struct Decks([DeckHandles; NUM_DECKS]);

impl Decks {
    pub(crate) fn new(reg: &ControlRegistry) -> Self {
        Self(std::array::from_fn(|d| {
            let g = deck_group(d);
            let c = |k: &str| {
                reg.get(&g, k)
                    .unwrap_or_else(|| panic!("missing control {g},{k}"))
            };
            let eqg = opendj_engine::eq_group(d);
            let eq_control = |k: &str| {
                reg.get(&eqg, k)
                    .unwrap_or_else(|| panic!("missing control {eqg},{k}"))
            };
            DeckHandles {
                play: c("play"),
                live_input: c("live_input"),
                groove: reg
                    .get(&format!("[Groove{}]", d + 1), "enabled")
                    .expect("groove box control"),
                looper: reg
                    .get(&opendj_engine::looper::looper_group(d), "enabled")
                    .expect("looper control"),
                sync_leader: c("sync_leader"),
                playposition: c("playposition"),
                rate_range: c("rateRange"),
                rate_dir: c("rate_dir"),
                speed: c("speed"),
                bpm: c("bpm"),
                cue_point: c("cue_point"),
                loop_enabled: c("loop_enabled"),
                loop_start: c("loop_start_position"),
                loop_end: c("loop_end_position"),
                loop_in_pending: c("loop_in_pending"),
                slip_position: c("slip_position"),
                beatloop_size: c("beatloop_size"),
                pregain: c("pregain"),
                eq: [1, 2, 3].map(|n| eq_control(&format!("parameter{n}"))),
                eq_kill: [1, 2, 3].map(|n| eq_control(&format!("button_parameter{n}"))),
                external_mixer: reg
                    .get("[Master]", "external_mixer")
                    .expect("external mixer control"),
                beats_edit: c("beats_edit"),
                bpmlock: c("bpmlock"),
                pitch: c("pitch"),
                key: c("key"),
                hotcues: (1..=NUM_HOTCUES)
                    .map(|n| {
                        (
                            c(&format!("hotcue_{n}_enabled")),
                            c(&format!("hotcue_{n}_position")),
                        )
                    })
                    .collect(),
                effects: (0..EFFECTS_PER_UNIT)
                    .map(|s| {
                        reg.get(&effect_group(d, s), "loaded_effect")
                            .expect("effect slot control")
                    })
                    .collect(),
                effect_names: Default::default(),
                stem_names: Default::default(),
                stem_colors: Default::default(),
            }
        }))
    }

    /// What moves on the deck as it plays: its times, progress and track
    /// end warning. Apart from [`Self::info`], which changes only when
    /// something about the deck does, so the decks don't lay out again
    /// every frame.
    pub(crate) fn clock(&self, deck: usize, track: Option<&Track>) -> DeckClock {
        let h = &self.0[deck];
        let Some(t) = track else {
            return DeckClock::default();
        };
        let pos = h.playposition.get() * t.duration;
        let end_flash = track_end::flash(
            t.duration - pos,
            h.play.get_bool(),
            h.loop_enabled.get_bool(),
            track_end::seconds(),
        );
        DeckClock {
            elapsed: fmt_clock(pos).into(),
            remaining: fmt_clock(t.duration - pos).into(),
            remaining_seconds: fmt_seconds(t.duration - pos, true).into(),
            progress: (pos / t.duration) as f32,
            end_flash_time: end_flash && track_end::style().time(),
            end_flash_ring: end_flash && track_end::style().ring(),
        }
    }

    pub(crate) fn info(&self, deck: usize, track: Option<&Track>, camelot: bool) -> DeckInfo {
        let h = &self.0[deck];
        let effects = kept(
            &h.effect_names,
            h.effects
                .iter()
                .map(|c| SharedString::from(audio_plugins::effect_name(c.get())))
                .collect(),
        );
        let range = format!("{:.0}%", h.rate_range.get() * 100.0).into();
        let rate = format!("{:+.1}%", (h.speed.get() - 1.0) * 100.0).into();
        let Some(t) = track else {
            return DeckInfo {
                rate,
                range,
                effects,
                ..Default::default()
            };
        };
        let pos = h.playposition.get() * t.duration;
        let size = h.beatloop_size.get();
        // A loop made with IN and OUT shows its own length while it plays;
        // the box goes back to the beat loop size when it ends.
        let manual_beats = h
            .loop_enabled
            .get_bool()
            .then(|| t.beat_at(h.loop_end.get()) - t.beat_at(h.loop_start.get()))
            .filter(|beats| (beats - size).abs() > 0.01);
        let stems = t.audio.as_ref().and_then(|a| a.stems());
        let initials: String = t
            .artist
            .split_whitespace()
            .filter_map(|w| w.chars().next())
            .take(2)
            .collect();
        DeckInfo {
            loaded: true,
            title: t.title.clone().into(),
            streamed: t
                .protection()
                .map_or_else(Default::default, |p| p.service.as_str().into()),
            artist: t.artist.clone().into(),
            initials: initials.into(),
            // Filled in by the caller, which keeps the decoded images.
            cover: Default::default(),
            has_cover: false,
            // The part's tempo, not the section's: a drummer's drift
            // doesn't move the readout, a real change of tempo does.
            bpm: if t.bpm > 0.0 {
                let shown = if t.grid.is_dynamic() {
                    t.grid.shown_bpm_at(pos, t.duration) * h.speed.get()
                } else {
                    h.bpm.get()
                };
                format!("{shown:.1}")
            } else {
                "--".into()
            }
            .into(),
            rate,
            range,
            grid_sections: t.grid.markers().len().max(1) as i32,
            grid_source: grid_source(&t.info.grid_from).into(),
            grid_unsure: t.info.grid_unsure,
            stem_names: kept(
                &h.stem_names,
                stems.map_or(Vec::new(), |s| {
                    s.info.iter().map(|i| i.name.clone().into()).collect()
                }),
            ),
            stem_colors: kept(
                &h.stem_colors,
                stems.map_or(Vec::new(), |s| {
                    s.info
                        .iter()
                        .map(|i| slint::Color::from_argb_encoded(0xff00_0000 | i.color))
                        .collect()
                }),
            ),
            stem_status: match &t.source {
                Source::File(path) => match stems::separation(path) {
                    Some(stems::Separation::Failed(e)) => e.into(),
                    _ => "".into(),
                },
                _ => "".into(),
            },
            stem_hq: stems.is_some_and(|s| s.playing_quality() == stems::Quality::High),
            stem_preparing: match &t.source {
                // Running, or done and the stems still loading.
                Source::File(path) => {
                    matches!(
                        stems::separation(path),
                        Some(
                            stems::Separation::Waiting
                                | stems::Separation::Running
                                | stems::Separation::Done
                        )
                    ) && !stems.is_some_and(|s| s.playing_quality() == stems::Quality::High)
                }
                _ => false,
            },
            stem_progress: match &t.source {
                Source::File(path) => stems::separating()
                    .filter(|(p, _)| p == path)
                    .map_or(-1.0, |(_, done)| done),
                _ => -1.0,
            },
            can_prepare_hq: match &t.source {
                Source::File(path) => {
                    !stems.is_some_and(|s| s.playing_quality() == stems::Quality::High)
                        && !matches!(
                            stems::separation(path),
                            Some(
                                stems::Separation::Waiting
                                    | stems::Separation::Running
                                    | stems::Separation::Done
                            )
                        )
                }
                _ => false,
            },
            // The key being played, with any shift; a tag that isn't a key
            // is shown as it is.
            key: match Key::from_mixxx_number(h.key.get()) {
                Some(k) => k.label(camelot),
                None => t.key.clone(),
            }
            .into(),
            key_wheel: Key::from_mixxx_number(h.key.get())
                .or_else(|| Key::parse(&t.key))
                .map_or(0, |k| k.camelot_number() as i32),
            key_shift: match h.pitch.get().round() as i32 {
                0 => String::new(),
                n => format!("{n:+}"),
            }
            .into(),
            total: fmt_seconds(t.duration, false).into(),
            duration: t.duration as f32,
            loop_size: loop_label(match manual_beats {
                Some(beats) => beats,
                None => size,
            }),
            // Filled in by the caller, from Automix.
            automix_from: 0.0,
            automix_to: 0.0,
            effects,
            // Filled in by the caller, which reads each file once.
            quality: Default::default(),
            lossless: false,
            // Filled in by the caller, while a streamed track downloads.
            fetching: false,
            fetch_note: Default::default(),
            fetch_progress: 0.0,
            fetch_failed: false,
        }
    }

    /// `seconds`: what the scrolling waveform shows across at normal speed
    /// (the shared zoom's).
    pub(crate) fn frame(
        &self,
        deck: usize,
        t: &Track,
        play_seconds: f64,
        phrases: Phrases,
        seconds: f64,
    ) -> Frame {
        let h = &self.0[deck];
        Frame {
            play_seconds,
            // Show more of the track when it plays faster, so synced decks'
            // beats are the same distance apart on screen.
            visible_seconds: seconds * h.speed.get(),
            duration: t.duration,
            first_bar_beat: first_bar_beat(t),
            grid: if t.grid.is_empty() {
                steady_grid(t.bpm, t.first_beat)
            } else {
                // The sections across the whole view, whichever side of it
                // the play line is on.
                let half = (seconds * h.speed.get()).max(VISIBLE_SECONDS) * 1.1;
                t.grid
                    .sections_in::<GRID_SECTIONS>(play_seconds - half, play_seconds + half)
                    .map(|s| s.map(|(seconds, bpm, beat)| GridSection { seconds, bpm, beat }))
            },
            cue: Some(h.cue_point.get()),
            loop_range: h
                .loop_enabled
                .get_bool()
                .then(|| (h.loop_start.get(), h.loop_end.get())),
            loop_marking: h.loop_in_pending.get_bool().then(|| h.loop_start.get()),
            hotcues: std::array::from_fn(|i| {
                let (enabled, position) = &h.hotcues[i];
                enabled.get_bool().then(|| position.get())
            }),
            memory: crate::deck_memory::get(deck, t.id),
            slip: Some(h.slip_position.get()).filter(|&s| s >= 0.0),
            gain: wave_look::gain_scale(h.pregain.get()),
            phrases,
            tempos: Vec::new(),
            keys: Vec::new(),
        }
    }
}

/// A deck's album art as a Slint image, made once per cover.
#[derive(Default)]
pub(crate) struct CoverImage(Option<(Arc<Cover>, slint::Image)>);

impl CoverImage {
    pub(crate) fn get(&mut self, track: Option<&Track>) -> Option<slint::Image> {
        let Some(cover) = track.and_then(|t| t.cover.clone()) else {
            self.0 = None;
            return None;
        };
        match &self.0 {
            Some((c, image)) if Arc::ptr_eq(c, &cover) => Some(image.clone()),
            _ => {
                let pixels = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(
                    &cover.rgba,
                    cover.width,
                    cover.height,
                );
                let image = slint::Image::from_rgba8(pixels);
                self.0 = Some((cover, image.clone()));
                Some(image)
            }
        }
    }
}

/// Whether two deck infos show the same. Their lists are new models each
/// time, which never compare equal, so they are compared by their rows; and
/// Slint never finds two empty images equal, so those are compared by size.
pub(crate) fn same_deck_info(old: &DeckInfo, new: &DeckInfo) -> bool {
    fn same<T: Clone + PartialEq + 'static>(a: &ModelRc<T>, b: &ModelRc<T>) -> bool {
        a.row_count() == b.row_count() && a.iter().eq(b.iter())
    }
    let lists_same = same(&old.stem_names, &new.stem_names)
        && same(&old.stem_colors, &new.stem_colors)
        && same(&old.effects, &new.effects);
    let no_cover = |i: &slint::Image| i.size() == Default::default();
    let covers_same = old.cover == new.cover || (no_cover(&old.cover) && no_cover(&new.cover));
    // Everything else, with the lists and covers (compared above) the same.
    let blank = slint::Image::from_rgba8(slint::SharedPixelBuffer::new(1, 1));
    let rest = |i: &DeckInfo| DeckInfo {
        stem_names: Default::default(),
        stem_colors: Default::default(),
        effects: Default::default(),
        cover: blank.clone(),
        ..i.clone()
    };
    lists_same && covers_same && rest(old) == rest(new)
}

/// Where each phrase starts and its kind, as the waveforms draw them.
pub(crate) type Phrases = Vec<(f64, PhraseKind)>;

/// A track's tempo labels: where each is and its tempo (see
/// `BeatGrid::tempo_labels`).
pub(crate) type TempoLabels = Arc<[(f64, f64)]>;

/// A track on the GPU, with the waveform, vocal levels and stem levels it
/// came from.
pub(crate) type Uploaded = (
    Arc<GpuTrack>,
    Arc<Waveform>,
    Option<Arc<Levels>>,
    Option<Arc<stem_levels::Levels>>,
);

pub(crate) struct Gpu {
    /// The [`wave_look::version`] the views were last set to.
    pub(crate) look: u32,
    pub(crate) device: wgpu::Device,
    pub(crate) queue: wgpu::Queue,
    pub(crate) renderer: WaveformRenderer,
    pub(crate) scrolling: [WaveformView; NUM_DECKS],
    pub(crate) overview: [WaveformView; NUM_DECKS],
    /// Each deck's track on the GPU, shared by its two views, and the
    /// waveform and vocal levels it was uploaded from. While a track is
    /// being analysed its waveform grows, and each new version is uploaded
    /// again, as it is once its vocals are found.
    pub(crate) tracks: [Option<Uploaded>; NUM_DECKS],
    /// Each deck's decoded audio, for the real wave when zoomed right in.
    pub(crate) samples: [Option<Arc<wave_samples::DeckSamples>>; NUM_DECKS],
    /// Each deck's phrases and the track they were found for, found again
    /// when the track changes (a new analysis or a grid edit replaces it).
    pub(crate) phrases: [Option<(Arc<Track>, Phrases)>; NUM_DECKS],
    /// Each deck's tempo labels, the track and whether its grid was being
    /// edited when they were picked (every marker then).
    pub(crate) tempos: [Option<(Arc<Track>, bool, TempoLabels)>; NUM_DECKS],
    /// Each deck's drawn position, steadier than the engine's as read.
    pub(crate) clocks: [SmoothClock; NUM_DECKS],
    /// When each frame will show, steadier than when it is drawn.
    pub(crate) frame_timer: FrameTimer,
    /// How smoothly frames come, for the log.
    pub(crate) frame_stats: FrameStats,
    /// The sound of decks playing live, and each one's waveform on the GPU.
    pub(crate) live: Option<live_trace::LiveTraces>,
    /// The notes the Instrument input holds and its sound, for its deck's
    /// Notes view and scope.
    /// Each instrument slot's notes and sound.
    pub(crate) instruments: Vec<Arc<opendj_engine::InstrumentView>>,
    /// The Groove Box decks' step lanes, and their Groove Boxes' controls.
    pub(crate) steps: Option<step_lanes::StepLanes>,
    pub(crate) grooves: [step_lanes::GrooveHandles; NUM_DECKS],
    /// The knobs the macro lanes follow, and their values so far.
    pub(crate) knobs: macro_lanes::KnobHandles,
    pub(crate) macros: macro_lanes::MacroLanes,
    /// Which of the knobs drew a line last, as the list beside them shows.
    pub(crate) knobs_moved: [bool; macro_lanes::KNOBS],
    pub(crate) live_tracks: [Option<Arc<GpuTrack>>; NUM_DECKS],
    /// Whether a deck was moving in the last frame drawn.
    pub(crate) moving: bool,
    pub(crate) images_set: bool,
    /// The 2-Deck phrase bars as last shown, per deck.
    pub(crate) phrase_blocks: [Vec<PhraseBlock>; 2],
}

impl Gpu {
    /// Draws live deck `d`'s sound up to its play line on its scrolling
    /// waveform, on the beats of `leader` (a deck and its drawn position),
    /// with the leader's phrases where `flags` is set.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_live(
        &mut self,
        d: usize,
        w: live_trace::Window,
        leader: Option<(usize, f64)>,
        flags: bool,
        tracks: &[Option<Arc<Track>>; NUM_DECKS],
        decks: &Decks,
        wave_scale: f32,
        scale: f32,
    ) {
        let gpu = match &self.live_tracks[d] {
            Some(g) if g.rewrite(&self.queue, &w.levels) => g.clone(),
            _ => {
                let g = Arc::new(GpuTrack::new(
                    &self.device,
                    &self.queue,
                    &self.renderer,
                    usize::MAX - d,
                    &w.levels,
                    WAVEFORM_RATE,
                ));
                self.live_tracks[d] = Some(g.clone());
                g
            }
        };
        let lead = leader.and_then(|(l, seconds)| Some((tracks[l].as_ref()?, l, seconds)));
        let lead_speed = |l: usize| {
            let h = &decks.0[l];
            h.speed.get()
        };
        let grid = lead.map_or([None; GRID_SECTIONS], |(t, l, seconds)| {
            live_trace::track_grid(t, seconds, lead_speed(l), w.play_seconds)
        });
        let phrases = match lead {
            Some((t, l, seconds)) if flags => {
                let found = self.phrases(l, t);
                live_trace::track_phrases(t, seconds, lead_speed(l), w.play_seconds, &found)
            }
            _ => Vec::new(),
        };
        let frame = Frame {
            play_seconds: w.play_seconds,
            visible_seconds: VISIBLE_SECONDS,
            duration: w.play_seconds,
            first_bar_beat: lead.map_or(0.0, |(t, _, _)| first_bar_beat(t)),
            grid,
            cue: None,
            loop_range: None,
            loop_marking: None,
            hotcues: [None; NUM_HOTCUES],
            memory: Vec::new(),
            slip: None,
            gain: 1.0,
            phrases,
            tempos: Vec::new(),
            keys: Vec::new(),
        };
        self.scrolling[d].set_lanes(w.lanes);
        self.scrolling[d].set_track(&self.device, &self.renderer, Some(&gpu));
        self.scrolling[d].render(
            &self.device,
            &self.queue,
            &self.renderer,
            Some(&frame),
            wave_scale,
        );
        self.overview[d].set_track(&self.device, &self.renderer, None);
        self.overview[d].render(&self.device, &self.queue, &self.renderer, None, scale);
        self.moving = true;
    }

    pub(crate) fn render(
        &mut self,
        app: &AppWindow,
        decks: &Decks,
        tracks: &[Option<Arc<Track>>; NUM_DECKS],
        visual: &VisualPositions,
    ) {
        // The waveforms button's look choices, when they change.
        if self.look != wave_look::version() {
            self.look = wave_look::version();
            let (style, palette, half) =
                (wave_look::style(), wave_look::palette(), wave_look::half());
            let vocals = wave_look::show_vocals();
            let needle = wave_look::needle();
            let stem_layout = wave_look::stem_layout();
            for v in self.scrolling.iter_mut().chain(self.overview.iter_mut()) {
                v.set_style(style);
                v.set_stem_layout(stem_layout);
                v.set_palette(palette);
                v.set_half(half);
                v.set_needle(needle);
                v.set_show_vocals(vocals);
            }
        }
        let scale = app.window().scale_factor();
        // At Low quality the large waveforms draw at one pixel per point,
        // and the window scales them up.
        let quality = crate::wave_quality::quality();
        let wave_scale = match quality {
            opendj_waveform::Quality::Low => scale.min(1.0),
            opendj_waveform::Quality::High => scale,
        };
        let px = |l: f32, s: f32| (l * s).round().max(1.0) as u32;
        let (ww, wh) = (
            px(app.get_waveform_width(), wave_scale),
            px(app.get_waveform_height(), wave_scale),
        );
        let (ow, oh) = (
            px(app.get_overview_width(), scale),
            px(app.get_overview_height(), scale),
        );
        for v in self.scrolling.iter_mut().chain(self.overview.iter_mut()) {
            v.set_quality(quality);
        }
        let now = Instant::now();
        let mut changed = !self.images_set;
        self.moving = false;
        let four = app.get_layout() == FOUR_DECK_LAYOUT;
        let views = app.global::<MacroLanes>().get_view();
        let looks = app.global::<MacroLanes>().get_look();
        let octaves = app.global::<MacroLanes>().get_octaves();
        let backdrops = app.global::<MacroLanes>().get_backdrop();
        // The instrument's own color, for the outline look.
        let own_colors: Vec<_> = (0..crate::instrument_slots::SLOTS as i32)
            .map(|n| strip_color(app.global::<InstrumentsUi>().invoke_color_index(n)))
            .collect();
        // The large waveforms' shared zoom, gliding to a new step: the next
        // frame comes at once until it gets there.
        let (zoom, gliding) = waveform_zoom::now(now);
        self.moving |= gliding;
        // Prep's large waveform (deck 1) shows, always editing the grid.
        let prep_shown = app.get_layout() == PREP_LAYOUT && !app.get_library_expanded();
        let ui_zoom = app.global::<WaveZoom>();
        if ui_zoom.get_seconds() != zoom as f32 {
            ui_zoom.set_seconds(zoom as f32);
        }
        // The Player bar shows the waveform alone, without the phrase bar.
        let show_phrases =
            app.global::<PhraseView>().get_visible() && app.get_layout() != PLAYER_LAYOUT;
        // Phrase flags on the scrolling waveforms, live decks' included.
        let show_flags = app.global::<PhraseView>().get_waveform_visible();
        let player = app.get_layout() == PLAYER_LAYOUT;
        let two_deck = app.get_layout() == 0;
        let overview_background = if app.get_layout() == PLAYER_LAYOUT {
            PLAYER_OVERVIEW_BACKGROUND
        } else {
            Palette::default().background
        };
        // Every deck's drawn position first: a live deck draws the leading
        // deck's beats.
        // Worked out for when the frame will show, not when it is drawn.
        if self.frame_timer.wants_refresh_rate(now) {
            use slint::winit_030::WinitWindowAccessor;
            let hz = app
                .window()
                .with_winit_window(|w| w.current_monitor()?.refresh_rate_millihertz());
            self.frame_timer
                .set_refresh_rate(hz.flatten().map(|mhz| mhz as f64 / 1000.0));
        }
        let shown_at = crate::frame_pace::motion_time(
            self.frame_timer.next(now),
            self.frame_timer.refresh_hz(),
            crate::wave_quality::quality() == opendj_waveform::Quality::Low,
        );
        let clocks: [(f64, f64); NUM_DECKS] = std::array::from_fn(|d| {
            let (position, speed) = visual.position(d, shown_at);
            (self.clocks[d].next(position, speed, shown_at), speed)
        });
        // Decks playing an input, an instrument or the Groove Box.
        let live: [bool; NUM_DECKS] = std::array::from_fn(|d| {
            let h = &decks.0[d];
            tracks[d].is_none()
                && (h.live_input.get() > 0.0 || h.groove.get_bool() || h.looper.get_bool())
        });
        if let Some(traces) = self.live.as_mut() {
            traces.poll(live);
        }
        // Decks playing their Groove Box, for the step lanes.
        let groove: [bool; NUM_DECKS] = std::array::from_fn(|d| {
            let h = &decks.0[d];
            live[d] && h.groove.get_bool() && h.live_input.get() <= 0.0 && !h.looper.get_bool()
        });
        if let Some(steps) = self.steps.as_mut() {
            steps.poll(groove);
        }
        // The leading deck: the sync leader if it plays, else the first
        // playing deck with a tempo.
        let playing = (0..NUM_DECKS).filter(|&d| {
            decks.0[d].play.get_bool() && tracks[d].as_ref().is_some_and(|t| t.bpm > 0.0)
        });
        let leader = playing
            .clone()
            .find(|&d| decks.0[d].sync_leader.get() > 0.0)
            .or_else(|| playing.clone().next());
        for (d, track) in tracks.iter().enumerate() {
            changed |= self.scrolling[d].resize(&self.device, ww, wh);
            changed |= self.overview[d].resize(&self.device, ow, oh);
            self.overview[d].set_background(overview_background);
            let track = track.as_ref().filter(|t| !t.waveform.is_empty());
            let show_vocals = wave_look::show_vocals();
            let stems_look = wave_look::style() == opendj_waveform::Style::Stems;
            // The stems' levels once they are complete: for the Stems look,
            // and for Vocals › Bar from high-quality stems' vocal stem.
            let found = track
                .and_then(|t| t.audio.as_ref()?.stems())
                .filter(|s| {
                    stems_look || (show_vocals && s.current().quality == stems::Quality::High)
                })
                .and_then(stem_levels::levels);
            // Vocals › Bar: the vocal stem's level, else the vocal pass's
            // once it has the file.
            let hq_vocals = found
                .as_ref()
                .filter(|_| show_vocals)
                .and_then(|f| f.vocals.clone());
            let (vocals, vocal_rate) = match (hq_vocals, track.map(|t| &t.source)) {
                (Some(v), _) => (Some(v), stem_levels::RATE),
                (None, Some(Source::File(path))) if show_vocals => {
                    (vocal_pass::levels(path), opendj_engine::vocals::RATE)
                }
                _ => (None, opendj_engine::vocals::RATE),
            };
            let same_vocals = |v: &Option<Arc<Levels>>| match (v, &vocals) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (None, None) => true,
                // Kept on the GPU when Vocals › Bar is off: the view hides them.
                (Some(_), None) => !show_vocals,
                _ => false,
            };
            let stems = found.filter(|_| stems_look);
            let same_stems = |v: &Option<Arc<stem_levels::Levels>>| match (v, &stems) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (None, None) => true,
                // Kept on the GPU in other looks, which don't draw them.
                (Some(_), None) => !stems_look,
                _ => false,
            };
            let gpu_track = match (track, &self.tracks[d]) {
                (None, _) => None,
                // Uploaded already, unless the waveform has grown since or
                // its vocals or stem levels have come.
                (Some(t), Some((g, w, v, s)))
                    if g.id() == t.id
                        && Arc::ptr_eq(w, &t.waveform)
                        && same_vocals(v)
                        && same_stems(s) =>
                {
                    Some((g.clone(), w.clone(), v.clone(), s.clone()))
                }
                (Some(t), _) => Some((
                    Arc::new(GpuTrack::with_extras(
                        &self.device,
                        &self.queue,
                        &self.renderer,
                        t.id,
                        &t.waveform.levels,
                        t.waveform.bins_per_second,
                        Extras {
                            vocals: vocals.as_deref().map_or(&[], |v| v.as_slice()),
                            vocal_rate,
                            stems: stems.as_deref().map_or(&[], |s| s.levels.as_slice()),
                            stem_rate: stem_levels::RATE,
                            stem_colors: stems.as_deref().map_or(&[], |s| s.colors.as_slice()),
                            stem_roles: stems.as_deref().map_or(&[], |s| s.roles.as_slice()),
                        },
                    )),
                    t.waveform.clone(),
                    vocals.clone(),
                    stems.clone(),
                )),
            };
            self.tracks[d] = gpu_track.clone();
            let gpu_track = gpu_track.map(|(g, ..)| g);
            let (play_seconds, speed) = clocks[d];
            self.moving |= track.is_some() && speed != 0.0;
            // A slip's silent playhead runs on even while the deck is paused.
            self.moving |= track.is_some() && decks.0[d].slip_position.get() >= 0.0;
            let phrases = match track {
                Some(t) if show_phrases || show_flags => self.phrases(d, t),
                _ => Vec::new(),
            };
            // The phase meter: this deck against the leading deck.
            let fader = |x: usize| {
                let h = &decks.0[x];
                h.speed.get()
            };
            let phase = match (tracks[d].as_ref(), leader) {
                (Some(_), Some(l)) if l == d => PhaseMeter::Master,
                (Some(t), Some(l)) => tracks[l]
                    .as_ref()
                    .and_then(|r| {
                        beat_counter::phase((t, play_seconds, fader(d)), (r, clocks[l].0, fader(l)))
                    })
                    .map_or(PhaseMeter::None, |p| {
                        PhaseMeter::Follower(p, decks.0[d].rate_dir.get() < 0.0)
                    }),
                _ => PhaseMeter::None,
            };
            self.beat_count(app, d, track, play_seconds, speed != 0.0, &phrases, phase);
            let flags = if show_flags {
                phrases.clone()
            } else {
                Vec::new()
            };
            let phrases = if show_phrases { phrases } else { Vec::new() };
            // 2-Deck draws its overviews' phrases as a labelled bar under
            // them, not in the waveform.
            let phrase_bar = two_deck && d < 2;
            if phrase_bar {
                self.phrase_bar(app, d, track, play_seconds, &phrases);
            }
            let phrases = if phrase_bar { Vec::new() } else { phrases };
            let frame = track.map(|t| decks.frame(d, t, play_seconds, phrases, zoom));
            // The jog marker turns with the same smoothed clock as the
            // waveform, set here as each frame is drawn rather than on the UI
            // timer, whose ticks beat against the display. A 33 rpm record
            // turns once every 1.8 s.
            let spin = (play_seconds / 1.8).rem_euclid(1.0) as f32 * 360.0;
            let spin = if track.is_some() { spin } else { 0.0 };
            match d {
                0 => app.set_spin_1(spin),
                1 => app.set_spin_2(spin),
                // Decks 3 and 4 have no jog.
                _ => {}
            }
            // The lyrics under the waveform move with it.
            let lyrics = app.global::<WaveLyrics>();
            let at = play_seconds as f32;
            match d {
                0 => lyrics.set_now_1(at),
                1 => lyrics.set_now_2(at),
                2 => lyrics.set_now_3(at),
                _ => lyrics.set_now_4(at),
            }
            // Decks 3 and 4 show only in 4-Deck.
            if d >= 2 && !four {
                continue;
            }
            // An instrument deck's notes, for its Notes view.
            let slot = crate::instrument_slot(decks.0[d].live_input.get());
            let view_of = slot.and_then(|n| self.instruments.get(n));
            let held = view_of.map(|v| v.held());
            // Its view: 0 the waveform (Wave), 1 its knobs, 2 its notes.
            let view = views.row_data(d).unwrap_or(0);
            let window = live[d]
                .then(|| {
                    let color = DECK_COLORS[d];
                    self.live.as_mut().and_then(|t| {
                        let octaves = octaves.row_data(d).unwrap_or(4).clamp(2, 4) as u8;
                        t.window(d, now, held, octaves, color)
                    })
                })
                .flatten();
            // A Groove Box deck's step lanes; an instrument deck's notes in
            // its Notes view only.
            let window = window.map(|mut w| {
                if view != 2 || groove[d] {
                    w.lanes = None;
                }
                if let (true, Some(steps)) = (groove[d], self.steps.as_mut()) {
                    let state = self.grooves[d].state();
                    let start = w.clock - w.play_seconds;
                    let ahead = VISIBLE_SECONDS * (1.0 - wave_look::needle() as f64);
                    w.lanes = Some(steps.lanes(d, &state, start, w.clock, ahead, DECK_COLORS[d]));
                }
                w
            });
            // Or an instrument deck's knobs as macro lanes, where its switch
            // is on (2-Deck Basic only).
            let page = slot
                .filter(|_| !groove[d] && !four && view == 1)
                .map(|n| (n, self.knobs.page(n)));
            let window = match (window, page) {
                (Some(mut w), Some((n, page))) => {
                    let values = self.knobs.values(n, page);
                    self.macros.note(d, page, w.clock, values);
                    let start = w.clock - w.play_seconds;
                    let back = VISIBLE_SECONDS * wave_look::needle() as f64;
                    let (lanes, moved) = self.macros.lanes(d, start, w.clock, back, DECK_COLORS[d]);
                    if moved != self.knobs_moved {
                        self.knobs_moved = moved;
                        let model = VecModel::from(moved.to_vec());
                        app.global::<MacroLanes>().set_moved(ModelRc::new(model));
                    }
                    w.lanes = Some(lanes);
                    Some(w)
                }
                (window, _) => {
                    self.macros.clear(d);
                    window
                }
            };
            self.scrolling[d].set_live(window.is_some());
            // An instrument deck in its own look, with its scope right of
            // the play line.
            let instrument = window.is_some() && held.is_some() && !groove[d];
            self.scrolling[d].set_live_look(match (instrument, looks.row_data(d)) {
                (false, _) => LiveLook::Track,
                (true, Some(1)) => LiveLook::Colored(own_colors[slot.unwrap_or(0)]),
                (true, _) => LiveLook::Lilac,
            });
            self.scrolling[d].set_scope_backdrop(if backdrops.row_data(d) == Some(1) {
                ScopeBackdrop::Fade
            } else {
                ScopeBackdrop::None
            });
            self.scrolling[d].set_scope(
                instrument
                    .then(|| view_of.and_then(|v| live_trace::scope_points(&v.wave())))
                    .flatten(),
            );
            // Grid edit mode (Prep's deck 1 always), while the grid is unlocked.
            let prep_deck = prep_shown && d == 0;
            let h = &decks.0[d];
            let grid_edit = (h.beats_edit.get_bool() || prep_deck) && !h.bpmlock.get_bool();
            self.scrolling[d].set_grid_edit(grid_edit);
            if window.is_none() {
                self.scrolling[d].set_lanes(None);
            }
            // Follow EQ: the large waveform loses what the EQ turns down.
            self.scrolling[d].set_eq(wave_look::eq_gains(
                h.eq.each_ref().map(|c| c.get()),
                h.eq_kill.each_ref().map(|c| c.get_bool()),
                h.external_mixer.get_bool(),
            ));
            if let Some(w) = window {
                // An earlier track's audio is no use to a live deck.
                self.samples[d] = None;
                self.scrolling[d].set_samples(None);
                let leader = leader.map(|l| (l, clocks[l].0));
                self.draw_live(d, w, leader, show_flags, tracks, decks, wave_scale, scale);
                continue;
            }
            // The overview's phrase bar, or the scrolling waveform's flags.
            // With the scrolling waveform's tempo labels, where they show.
            let tempos = match track {
                Some(t) if wave_look::tempo_labels() => self.tempos(d, t, grid_edit),
                _ => Arc::from([]),
            };
            // Where the track moves to another key.
            let keys = track.map_or_else(Vec::new, |t| key_labels(t));
            let scrolling_frame = frame.as_ref().map(|f| Frame {
                phrases: flags,
                tempos: tempo_labels_near(&tempos, f, f.visible_seconds, grid_edit),
                keys: keys.clone(),
                ..f.clone()
            });
            // Size follows gain sizes the large waveform only: the overview
            // keeps its height.
            let overview_frame = frame.as_ref().map(|f| Frame {
                gain: 1.0,
                // Not on the Player's scrubber, nor while editing.
                tempos: if grid_edit || player {
                    Vec::new()
                } else {
                    tempo_labels_near(&tempos, f, f64::INFINITY, false)
                },
                keys,
                ..f.clone()
            });
            // The decoded audio, for the real wave up close.
            let audio = track.and_then(|t| t.audio.as_ref());
            let samples = match (audio, &self.samples[d]) {
                (Some(a), Some(s)) if Arc::ptr_eq(a, s.audio()) => Some(s.clone()),
                (Some(a), _) => Some(wave_samples::DeckSamples::new(a.clone())),
                (None, _) => None,
            };
            self.samples[d] = samples.clone();
            self.scrolling[d].set_samples(samples.map(|s| s as Arc<dyn opendj_waveform::Samples>));
            for (view, frame, scale) in [
                (&mut self.scrolling[d], scrolling_frame.as_ref(), wave_scale),
                (&mut self.overview[d], overview_frame.as_ref(), scale),
            ] {
                view.set_track(&self.device, &self.renderer, gpu_track.as_ref());
                view.render(&self.device, &self.queue, &self.renderer, frame, scale);
            }
        }
        if changed {
            let img = |v: &WaveformView| {
                slint::Image::try_from(v.texture()).expect("import waveform texture")
            };
            app.set_waveform_1(img(&self.scrolling[0]));
            app.set_waveform_2(img(&self.scrolling[1]));
            app.set_waveform_3(img(&self.scrolling[2]));
            app.set_waveform_4(img(&self.scrolling[3]));
            app.set_overview_1(img(&self.overview[0]));
            app.set_overview_2(img(&self.overview[1]));
            app.set_overview_3(img(&self.overview[2]));
            app.set_overview_4(img(&self.overview[3]));
            self.images_set = true;
        }
    }
}

/// What a deck's phase meter shows.
pub(crate) enum PhaseMeter {
    /// Nothing to compare with: a muted line.
    None,
    /// The deck the others are compared with: a muted line marked MASTER.
    Master,
    /// Against the leading deck, and whether its tempo fader speeds up
    /// going down (so the tempo guide's arrow points down for faster).
    Follower(beat_counter::Phase, bool),
}

impl PhaseMeter {
    pub(crate) fn fill(&self, c: &mut BeatCount) {
        match *self {
            PhaseMeter::None => c.phase = 0,
            PhaseMeter::Master => c.phase = 1,
            PhaseMeter::Follower(p, down_faster) => {
                c.phase = 2;
                c.phase_fine = p.fine as f32;
                let ms = p.ms.round() as i64;
                // Only whole beats off read as text; the marker and its
                // color show the fine offset.
                c.phase_text = if p.beats != 0 {
                    format!(
                        "{:+} {}",
                        p.beats,
                        if p.beats.abs() == 1 { "BEAT" } else { "BEATS" }
                    )
                    .replace('-', "−")
                } else {
                    String::new()
                }
                .into();
                c.phase_tone = if p.beats != 0 || ms.abs() >= 35 {
                    2
                } else if ms.abs() >= 10 {
                    1
                } else {
                    0
                };
                // Up lights when the fader must go up.
                c.tempo_arrow = match (p.tempo, down_faster) {
                    (0, _) => 0,
                    (t, true) => -t as i32,
                    (t, false) => t as i32,
                };
            }
        }
    }
}

/// The key changes of `t` for its waveforms: each new key after the first,
/// in the key notation set.
pub(crate) fn key_labels(t: &Track) -> Vec<KeyLabel> {
    let wheel = opendj_engine::key::notation().wheel();
    opendj_engine::key_changes::stored(t)
        .into_iter()
        .skip(1)
        .take(opendj_waveform::MAX_KEYS)
        .map(|p| KeyLabel {
            seconds: p.start,
            text: p.key.label(wheel),
            wheel: p.key.camelot_number(),
        })
        .collect()
}

impl Gpu {
    /// Deck `d`'s 2-Deck phrase bar: its phrases, the one playing and those
    /// played, set in the UI when they change.
    pub(crate) fn phrase_bar(
        &mut self,
        app: &AppWindow,
        d: usize,
        track: Option<&Arc<Track>>,
        seconds: f64,
        phrases: &Phrases,
    ) {
        let blocks: Vec<PhraseBlock> = track
            .map(|t| {
                beat_counter::bar_blocks(phrases, t.duration, seconds)
                    .into_iter()
                    .map(|(start, end, kind, current, past)| PhraseBlock {
                        deck: d as i32,
                        start: start as f32,
                        end: end as f32,
                        bars: phrase_bars(t, start * t.duration, end * t.duration) as i32,
                        name: beat_counter::kind_name(kind).into(),
                        color: slint::Color::from_argb_encoded(
                            0xff00_0000 | beat_counter::bar_color(kind),
                        ),
                        current,
                        past,
                    })
                    .collect()
            })
            .unwrap_or_default();
        if self.phrase_blocks[d] != blocks {
            self.phrase_blocks[d] = blocks;
            let all: Vec<PhraseBlock> = self.phrase_blocks.concat();
            app.global::<PhraseBars>()
                .set_blocks(ModelRc::new(VecModel::from(all)));
        }
    }

    /// Updates deck `d`'s beat counter from the same smoothed position the
    /// waveforms are drawn at, so its squares change on the beat.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn beat_count(
        &mut self,
        app: &AppWindow,
        d: usize,
        track: Option<&Arc<Track>>,
        seconds: f64,
        playing: bool,
        drawn: &Phrases,
        phase: PhaseMeter,
    ) {
        let global = app.global::<BeatCounter>();
        let mode = global.get_mode();
        let count = match track {
            Some(t) if mode != beat_counter::MODE_OFF => {
                // The overview's phrases, found even while it hides them.
                let phrases = if mode != beat_counter::MODE_PHRASES {
                    Vec::new()
                } else if drawn.is_empty() {
                    self.phrases(d, t)
                } else {
                    drawn.clone()
                };
                beat_counter::count(t, seconds, &phrases)
            }
            _ => None,
        };
        let mut shown = match count {
            None => BeatCount::default(),
            Some(c) => BeatCount {
                shown: true,
                playing,
                beat: c.beat as i32,
                bar: c.bar_in_group as i32,
                last_bar: c.bars_left == 1,
                label: c.label().into(),
                countdown: c.countdown().into(),
                next_text: c.next_text().into(),
                next_color: c
                    .next
                    .map_or(slint::Color::from_rgb_u8(0x9e, 0x9e, 0xa3), |k| {
                        slint::Color::from_argb_encoded(0xff00_0000 | beat_counter::kind_color(k))
                    }),
                kind_name: c.kind.map_or("BEAT", beat_counter::kind_name).into(),
                has_kind: c.kind.is_some(),
                kind_color: c.kind.map_or(slint::Color::default(), |k| {
                    slint::Color::from_argb_encoded(0xff00_0000 | beat_counter::kind_color(k))
                }),
                ..Default::default()
            },
        };
        phase.fill(&mut shown);
        let model = global.get_decks();
        if model.row_data(d).as_ref() != Some(&shown) {
            model.set_row_data(d, shown);
        }
    }

    /// Deck `d`'s phrases for the waveforms, found once per track: the
    /// library's until its waveform is ready, then found from the waveform
    /// and the grid as they are now.
    /// Deck `d`'s tempo labels for `t`, every marker while `editing`;
    /// picked again when the track or editing changes.
    pub(crate) fn tempos(&mut self, d: usize, t: &Arc<Track>, editing: bool) -> TempoLabels {
        match &self.tempos[d] {
            Some((cached, e, l)) if Arc::ptr_eq(cached, t) && *e == editing => l.clone(),
            _ => {
                let l: TempoLabels = t.grid.tempo_labels(t.duration, editing).into();
                self.tempos[d] = Some((t.clone(), editing, l.clone()));
                l
            }
        }
    }

    pub(crate) fn phrases(&mut self, d: usize, t: &Arc<Track>) -> Phrases {
        match &self.phrases[d] {
            Some((cached, p)) if Arc::ptr_eq(cached, t) => p.clone(),
            _ => {
                let p = beat_counter::track_phrases(t);
                self.phrases[d] = Some((t.clone(), p.clone()));
                p
            }
        }
    }
}

/// The tempo labels within `reach` seconds of the play position, at most
/// as many as a waveform draws; to a tenth of a BPM while the grid is
/// `editing`.
pub(crate) fn tempo_labels_near(
    labels: &[(f64, f64)],
    f: &Frame,
    reach: f64,
    editing: bool,
) -> Vec<TempoLabel> {
    let (from, to) = (f.play_seconds - reach, f.play_seconds + reach);
    labels
        .iter()
        .filter(|(s, _)| (from..to).contains(s))
        .take(MAX_TEMPOS)
        .map(|&(seconds, bpm)| TempoLabel {
            seconds,
            bpm,
            tenths: editing,
        })
        .collect()
}

/// The tooltip for the phrase at `seconds`: its kind, then (in grey) its
/// length in bars, or where it starts and ends when there is no tempo.
pub(crate) fn phrase_tip(phrases: &Phrases, track: &Track, seconds: f64) -> Option<PhraseTip> {
    let i = phrases.iter().rposition(|(start, _)| *start <= seconds)?;
    let (start, kind) = phrases[i];
    let end = phrases.get(i + 1).map_or(track.duration, |(s, _)| *s);
    let title = match kind {
        PhraseKind::Intro => "Intro",
        PhraseKind::Build => "Build-up",
        PhraseKind::Drop => "Drop",
        PhraseKind::Breakdown => "Breakdown",
        PhraseKind::Outro => "Outro",
        PhraseKind::Chorus => "Chorus",
        PhraseKind::Verse => "Verse",
    };
    let mmss = |s: f64| {
        let s = s.max(0.0).round() as u64;
        format!("{}:{:02}", s / 60, s % 60)
    };
    let bars = phrase_bars(track, start, end);
    let body = if track.bpm > 0.0 && bars >= 1.0 {
        format!("{bars} bars")
    } else {
        format!("{} – {}", mmss(start), mmss(end))
    };
    Some(PhraseTip {
        title: title.into(),
        body: body.into(),
    })
}

/// How many bars a phrase from `start` to `end` (seconds) spans, counted
/// on the track's grid from bar 1: the first phrase starts at 0:00, so the
/// beats before bar 1's line (a pickup) don't make it a bar longer.
pub(crate) fn phrase_bars(track: &Track, start: f64, end: f64) -> f64 {
    if track.bpm <= 0.0 {
        return 0.0;
    }
    let bar_one = (track.beat_at(0.0) / 4.0 - 1e-6).ceil() * 4.0;
    let from = track.beat_at(start).max(bar_one);
    ((track.beat_at(end) - from) / 4.0).round().max(0.0)
}

/// Where a track's grid came from, as the grid menu says it.
pub(crate) fn grid_source(from: &str) -> String {
    match from {
        "" | "analysis" => "Detected".into(),
        "user" => "Edited".into(),
        "vdj" | "virtualdj" => "From VirtualDJ".into(),
        "mixxx" => "From Mixxx".into(),
        app => format!("From {app}"),
    }
}

use beat_counter::first_bar_beat;

/// What the deck headers' beat counter shows, as Settings › Decks keeps it.
pub fn beat_counter_mode() -> i32 {
    settings::number("beat_counter", beat_counter::MODE_PHRASES as f64).clamp(0.0, 2.0) as i32
}

/// A loop length in beats, as the loop box shows it: 4, 2.5 or 1/8.
pub(crate) fn loop_label(beats: f64) -> SharedString {
    if beats >= 1.0 {
        format!("{}", (beats * 100.0).round() / 100.0)
    } else {
        format!("1/{}", (1.0 / beats).round())
    }
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A playing deck's position moves every frame; the deck's info (title,
    /// key, buttons) must not, or the whole window lays out again each frame.
    /// Only its clock changes.
    #[test]
    fn a_moving_deck_changes_its_clock_not_its_info() {
        let reg = ControlRegistry::new();
        let (_engine, _input) = opendj_engine::engine::Engine::new(&reg, 48_000.0);
        let decks = Decks::new(&reg);
        let track = Track {
            id: 0,
            artist: "Artist".into(),
            title: "Title".into(),
            album: String::new(),
            genre: String::new(),
            rating: 0,
            bpm: 120.0,
            key: String::new(),
            duration: 240.0,
            first_beat: 0.0,
            grid: Default::default(),
            source: Source::Synth { seed: 0 },
            waveform: Arc::default(),
            audio: None,
            cover: None,
            info: Default::default(),
        };
        let position = reg.get("[Channel1]", "playposition").unwrap();
        position.set(0.25);
        let (info, clock) = (
            decks.info(0, Some(&track), false),
            decks.clock(0, Some(&track)),
        );
        position.set(0.2504);
        let (later, later_clock) = (
            decks.info(0, Some(&track), false),
            decks.clock(0, Some(&track)),
        );
        assert!(
            same_deck_info(&info, &later),
            "deck info changed with the position"
        );
        assert_ne!(clock, later_clock);
        assert_eq!(later_clock.elapsed, "01:00.1");
        assert_eq!(later_clock.remaining_seconds, "3:00");
    }
}
