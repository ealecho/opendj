//! A deck in the real-time engine: its controls, track, play position,
//! loops, jog and scratch state, and what it plays each buffer.

use super::*;

pub(super) struct Deck {
    pub(super) c: DeckControls,
    /// Timecode vinyl driving the deck, when switched on.
    pub(super) vinyl: Vinyl,
    pub(super) track: Option<Arc<Track>>,
    pub(super) audio: Option<Arc<Audio>>,
    /// Play position in source frames.
    pub(super) pos: f64,
    pub(super) last_written_position: f64,
    pub(super) loop_start: f64,
    pub(super) loop_end: f64,
    /// loop_in was pressed and loop_out not yet.
    pub(super) loop_in_pending: bool,
    /// A beat grid edit pressed this buffer, to hand to the loader.
    pub(super) grid_edit: Option<(GridEdit, f64)>,
    /// The engine clock this buffer, in seconds, and the deck's `bpm_tap`
    /// taps against it.
    pub(super) clock: f64,
    /// `clock` at the last buffer's controls.
    pub(super) last_clock: f64,
    pub(super) taps: TapTempo,
    /// When this buffer's `bpm_tap` press came, on the engine clock.
    pub(super) tap_at: f64,
    /// The track tempo the taps last set, so a tap that changes nothing
    /// leaves the grid (and its undo) alone.
    pub(super) tapped: Option<f64>,
    /// The `bpmlock` version last seen, so the DJ turning it is told apart
    /// from the engine showing a loaded track's lock.
    pub(super) bpmlock_seen: u32,
    /// The `beats_mode` version last seen, likewise.
    pub(super) beats_mode_seen: u32,
    /// The `beats_edit` version last seen: starting to edit a locked grid
    /// unlocks it.
    pub(super) beats_edit_seen: u32,
    /// The metronome: the last grid beat it passed, and the click playing
    /// (samples into it, and its pitch).
    pub(super) metronome_beat: f64,
    pub(super) click: Option<(u32, f32)>,
    /// Playback speed reached at the end of the last buffer, in multiples of
    /// normal speed; negative plays backwards.
    pub(super) velocity: f64,
    /// Fast-search movement (`jog_search`) still to be applied, in track
    /// seconds.
    pub(super) jog_pending: f64,
    /// On-screen scratch movement (`jog_scratch`) still to be applied, in
    /// track seconds.
    pub(super) scratch_pending: f64,
    /// `jog` units that came in since the last buffer.
    pub(super) jog_in: f64,
    /// `jog`, smoothed, in units a second.
    pub(super) jog_rate: f64,
    /// Seconds the deck stays quiet for after a fast-search jog.
    pub(super) search_quiet: f64,
    /// How fast the jog's rim is turning, smoothed, in ticks per second.
    pub(super) bend_rate: f64,
    /// While slipping (a trick in slip mode, reverseroll, a loop roll):
    /// where playback would have been without it, in source frames.
    pub(super) slip: Option<f64>,
    /// The silent playhead runs on: the deck was playing when the slip
    /// began (or has played since), so it moves on even while paused.
    pub(super) slip_moving: bool,
    /// The hot cue held in slip mode: it plays from its point while held and
    /// the track carries on from the silent playhead when it is let go.
    pub(super) slip_cue: Option<usize>,
    /// A hot cue pressed this buffer, resolved against the other deck after
    /// every deck has read its controls.
    pub(super) hotcue_request: Option<HotcueLaunch>,
    /// A hot cue whose nearest quantize point is still ahead. The old audio
    /// keeps playing (or a stopped deck stays stopped) until that point.
    pub(super) pending_hotcue: Option<PendingHotcue>,
    pub(super) rolling: bool,
    /// SLICER: the grid beat its section starts on, while it is on.
    pub(super) slicer: Option<f64>,
    /// The section's length in beats and whether it loops, as last applied.
    pub(super) slicer_shape: (f64, bool),
    /// The slicer pad held: the pad, and where in the section (in beats) the
    /// deck would be by now without it, to go back there when it is let go.
    pub(super) slice_held: Option<(usize, f64)>,
    /// FREEZE: the grid beat frozen while a freeze pad is held.
    pub(super) freeze: Option<f64>,
    /// Whether play was on last buffer: starting and stopping are instant,
    /// other speed changes ramp.
    pub(super) was_playing: bool,
    pub(super) cue_edge: Edge,
    pub(super) cup_edge: Edge,
    pub(super) zero_edge: Edge,
    /// cue_play was pressed and has not been released yet.
    pub(super) cup_held: bool,
    /// CUE is held while stopped at the cue point: playing until it is
    /// released, then back to the cue point. Holds play's version when the
    /// preview started, so pressing play meanwhile keeps it playing.
    pub(super) previewing: Option<u32>,
    /// A hot cue held on a paused deck in "Hold to preview" mode.
    pub(super) hotcue_hold: Option<HotcueHold>,
    pub(super) eject_edge: Edge,
    pub(super) sync_edge: Edge,
    pub(super) was_synced: bool,
    /// The key shift the KEY button set, while it holds.
    pub(super) key_matched_pitch: Option<f64>,
    /// Playing when sync last looked, so `sync_on_play` sees PLAY pressed.
    pub(super) played_for_sync: bool,
    /// Followed a synced leader last buffer.
    pub(super) following: bool,
    /// While following a sync leader: the speed that matches it, which may
    /// go past the tempo fader's range.
    pub(super) sync_speed: Option<f64>,
    /// Extra speed, as a fraction, that bends a synced deck back onto the
    /// leader's beat.
    pub(super) sync_bend: f64,
    /// The synced tempo is the leader's times this (½, 1 or 2), picked when
    /// sync starts and kept while the same two tracks play, so it can't flip.
    pub(super) sync_ratio: f64,
    /// The two tracks (by address) `sync_ratio` was picked for.
    pub(super) sync_pair: (usize, usize),
    /// Beats a synced deck stays ahead of its leader, set by nudging either.
    pub(super) phase_offset: f64,
    /// The rate sync last wrote, to tell a fader move from it.
    pub(super) rate_written: f64,
    pub(super) eq: Isolator,
    /// The filter knob's Color FX.
    pub(super) filter: ColorFx,
    pub(super) sculpt: Sculpt,
    /// Keeps a live input's true peaks under -1 dBTP, always on while the
    /// deck plays one: gear and plugins can come in hot.
    pub(super) live_limiter: Limiter,
    /// The same chain for the Mixer's strips with FX off, which skip the
    /// deck's effect units (see `mixer_dry`).
    pub(super) dry: DryChain,
    /// The live input's trim (linear) and balance reached at the end of the
    /// last buffer.
    pub(super) live_trim: f32,
    pub(super) live_pan: f32,
    /// Sets the trim from the input's first seconds (see `auto_trim`).
    pub(super) auto_trim: AutoTrim,
    /// The deck's crossfader side before it took a live input, put back
    /// when it goes back to tracks (a live input starts on Thru).
    pub(super) side_before_live: Option<f64>,
    /// The instrument (0 for `[Instrument1]`) its KEYBOARD pads play while
    /// that instrument's `keyboard_pads` is on (see `Engine::process`).
    pub(super) pads_instrument: usize,
    /// Gains reached at the end of the last buffer; each buffer ramps from these.
    pub(super) eq_gains: [f32; 3],
    /// The pregain knob times the auto gain, reached at the end of the last buffer.
    pub(super) pregain: f32,
    /// The gain knob was set from the loaded track's own gain, so the next
    /// track without one puts it back to unity.
    pub(super) track_gain: bool,
    /// The auto gain alone, as of the last buffer.
    pub(super) auto_gain: f32,
    pub(super) volume: f32,
    pub(super) quick: f32,
    pub(super) vu: [f32; 2],
    /// Seconds the PeakIndicator stays lit.
    pub(super) peak_hold: f32,
    /// The loaded track's key, from its tag or analysis.
    pub(super) file_key: Option<Key>,
    /// Plays the deck through the time-stretcher with key lock or a key shift.
    pub(super) shifter: KeyShifter,
    /// Seconds the running stretcher has had no work to do (see
    /// [`SHIFT_LINGER_SECONDS`]).
    pub(super) shift_idle: f64,
    /// This buffer's audio from the shifter, when it is in use.
    pub(super) shifted: Vec<[f32; 2]>,
    /// Low-pass state that softens fast waveform scrubbing.
    pub(super) scrub_tone: [f32; 2],
    /// Where the play position would be now had nothing jumped, while the
    /// deck plays; a jump from it fades over, see [`Declick`].
    pub(super) expected_pos: Option<f64>,
    pub(super) declick: Option<Declick>,
    /// Stem gains reached at the end of the last buffer.
    pub(super) stem_gains: [f32; MAX_STEMS],
    /// How far the crossfade from the stems made on load to high-quality
    /// ones has got (0 to 1), at the end of the last buffer.
    pub(super) stem_upgrade: f32,
    /// The stems reported in `stem_count` and the stem colours (by address).
    pub(super) stems_shown: usize,
    /// The effect the stems with their quick effect on are sent into.
    pub(super) stem_fx: StemFx,
    /// Each stem's send into `stem_fx` (its gain while its effect is on,
    /// else 0) at the end of the last buffer.
    pub(super) stem_send: [f32; MAX_STEMS],
    /// Seconds each stem has been sent since its effect went on, and
    /// whether it was muted last buffer: a mute that comes with the effect
    /// waits until the effect holds what was just played (see
    /// [`StemFx::capture_seconds`]).
    pub(super) stem_fed: [f64; MAX_STEMS],
    pub(super) stem_muted: [bool; MAX_STEMS],
    /// The send through its own time-stretcher while the deck is key-locked
    /// or shifted, and this buffer's audio from it.
    pub(super) stem_shifter: KeyShifter,
    pub(super) stem_shifted: Vec<[f32; 2]>,
    /// Gapless playback: this deck's track ends during this buffer and the
    /// deck plays on past its end into the next track (see `join_after`),
    /// which carries on from there at the start of the next buffer.
    pub(super) hand_over: Option<usize>,
    /// Gapless playback, the deck whose track carries on from this one's
    /// end; reads past the end (the interpolation, the time-stretcher's
    /// look-ahead) hear its start rather than silence.
    pub(super) join_after: Option<usize>,
    /// The deck whose track this one carried on from, and that track's
    /// audio (by address), while reads before this one's start hear its end.
    pub(super) join_before: Option<(usize, usize)>,
}

/// How long after a gapless start reads before the track's start still
/// hear the track before it, in seconds: past the time-stretcher's seed.
pub(super) const JOIN_SECONDS: f64 = 1.0;

impl Deck {
    pub(super) fn source_rate(&self) -> f64 {
        self.audio
            .as_ref()
            .map_or(44_100.0, |a| a.sample_rate as f64)
    }

    pub(super) fn seconds(&self) -> f64 {
        self.pos / self.source_rate()
    }

    pub(super) fn set_seconds(&mut self, seconds: f64) {
        let Some(t) = &self.track else { return };
        let s = seconds.clamp(0.0, t.duration);
        self.pos = s * self.source_rate();
        self.c.playposition.set(s / t.duration);
        self.last_written_position = self.c.playposition.get();
    }

    /// Moves the play position to `seconds` for a jump (a hot cue, the
    /// cue point, a seek): a jump out of an active loop ends it, as in
    /// Mixxx, rather than the loop pulling the playhead back in.
    pub(super) fn seek(&mut self, seconds: f64) {
        self.vinyl.deck_moved(self.c.play.get_bool());
        self.set_seconds(seconds);
        if self.c.loop_enabled.get_bool() && self.loop_end > self.loop_start {
            let at = self.seconds();
            if at < self.loop_start - 1e-6 || at >= self.loop_end {
                self.c.loop_enabled.set_bool(false);
            }
        }
    }

    /// Whether the loop from `start` to `end` is the one playing.
    pub(super) fn is_playing_loop(&self, start: f64, end: f64) -> bool {
        self.c.loop_enabled.get_bool()
            && (self.loop_start - start).abs() < 1e-3
            && (self.loop_end - end).abs() < 1e-3
    }

    pub(super) fn launch_hotcue(&mut self, launch: HotcueLaunch) {
        if launch.slip {
            if launch.end.is_none() {
                self.slip_cue = Some(launch.pad);
            }
            if self.slip.is_none() {
                self.slip = Some(self.pos);
                self.slip_moving =
                    self.was_playing || self.c.play.get_bool() || launch.end.is_some();
            }
        }
        if let Some(end) = launch.end {
            self.loop_in_pending = false;
            self.loop_start = launch.position;
            self.loop_end = end;
            self.c.loop_enabled.set_bool(true);
            self.set_seconds(launch.position);
        } else {
            self.seek(launch.position);
        }
        // A paused deck jumps there and plays, as on Pioneer gear and as the
        // pads' guide says.
        self.c.play.set_bool(true);
        if let Some(hold) = self.hotcue_hold.as_mut() {
            if hold.pad == launch.pad && hold.play.is_none() {
                hold.play = Some(self.c.play.version());
            }
        }
    }

    /// Ends a held paused hot cue: PLAY pressed during the hold keeps it
    /// playing, as with CUE; letting go of the pad goes back to its point and
    /// stops.
    fn check_hotcue_hold(&mut self) {
        let Some(hold) = self.hotcue_hold else {
            return;
        };
        let held = self.c.hotcues[hold.pad].activate.get_bool();
        match hold.play {
            Some(version) if self.c.play.version() != version => {
                // PLAY is a toggle and the cue already plays, so the press
                // arrives as a stop.
                self.hotcue_hold = None;
                self.c.play.set_bool(true);
            }
            // The launch waiting for its quantize point was cancelled.
            None if self.pending_hotcue.is_none() && self.hotcue_request.is_none() => {
                self.hotcue_hold = None;
            }
            _ if !held => {
                self.hotcue_hold = None;
                self.pending_hotcue = None;
                self.hotcue_request = None;
                self.c.play.set_bool(false);
                if !hold.loop_was_on {
                    self.c.loop_enabled.set_bool(false);
                }
                self.seek(hold.position);
            }
            _ => {}
        }
    }

    /// Whether a hot cue pad holds the loop that is playing.
    pub(super) fn loop_on_a_pad(&self) -> bool {
        self.c.hotcues.iter().any(|hc| {
            hc.enabled.get_bool()
                && hc.kind.get() == HOTCUE_LOOP
                && self.is_playing_loop(hc.position.get(), hc.end_position.get())
        })
    }

    pub(super) fn speed(&self) -> f64 {
        self.sync_speed
            .unwrap_or_else(|| 1.0 + self.c.rate.get() * self.c.rate_range.get() * self.rate_dir())
    }

    /// Applies a `rate_range_set` request: the new range, with the fader
    /// moved so the speed stays the same (or to the fader's end when it
    /// doesn't fit). On the audio thread, so no buffer hears the new range
    /// with the old fader position. Raw `rateRange` writes keep their
    /// Mixxx meaning for existing controller scripts.
    pub(super) fn change_rate_range(&mut self) {
        let range = take_value(&self.c.rate_range_set);
        if !range.is_finite()
            || !(0.01..=1.0).contains(&range)
            || self.c.rate.is_locked()
            || self.c.rate_range.is_locked()
        {
            return;
        }
        let position = (self.c.rate.get() * self.c.rate_range.get() / range).clamp(-1.0, 1.0);
        self.c.rate_range.set(range);
        self.c.rate.set(position);
        // Rescaling a synced follower is not a manual tempo change: it
        // must not pull its leader along.
        self.rate_written = self.c.rate.get();
    }

    /// -1 or 1; see `rate_dir`.
    pub(super) fn rate_dir(&self) -> f64 {
        if self.c.rate_dir.get() < 0.0 {
            -1.0
        } else {
            1.0
        }
    }

    /// Normal playing speed, including temporary rate changes while held.
    pub(super) fn forward_speed(&self) -> f64 {
        let temp: f64 = (self.c.rate_temp.iter().zip(RATE_TEMP))
            .filter(|(c, _)| c.get_bool())
            .map(|(_, r)| r)
            .sum();
        self.speed() * (1.0 + self.sync_bend) + temp
    }

    /// Being moved by hand (jog, pitch bend, scratching, searching), which
    /// sync leaves alone.
    pub(super) fn nudging(&self) -> bool {
        self.jog_pending != 0.0
            || self.jog_rate != 0.0
            || self.jog_in != 0.0
            || self.bend_rate != 0.0
            || self.c.rate_temp.iter().any(|c| c.get_bool())
            || self.c.scratch2_enable.get_bool()
            || self.c.scrub_enable.get_bool()
            || self.c.seek_hold.get_bool()
            || self.c.rate_search.get() != 0.0
            || self.c.reverse.get_bool()
            || self.c.reverseroll.get_bool()
    }

    /// The quantize step, in beats, for setting cue points and loops: the
    /// deck's quantize size, but never more than a beat, so a loop or cue
    /// isn't pulled back to the start of the bar.
    pub(super) fn point_step(&self) -> f64 {
        self.quantize_beats().min(1.0)
    }

    /// Where CUE on a paused deck sets the cue point: here, or with quantize
    /// on the nearest quantize step (a beat at most), as for hot cues. The
    /// deck moves there too, so the cue plays from where it now is.
    pub(super) fn cue_spot(&mut self, track: &Track) -> f64 {
        let at = self.seconds();
        if !self.c.quantize.get_bool() || track.bpm <= 0.0 {
            return at;
        }
        let snapped = track.snap_to(at, self.point_step(), false).max(0.0);
        if (snapped - at).abs() > 1e-9 {
            self.seek(snapped);
        }
        snapped
    }

    /// The deck's quantize size in beats, 1/16 to 4.
    pub(super) fn quantize_beats(&self) -> f64 {
        let b = self.c.quantize_beats.get();
        if b > 0.0 {
            b.clamp(1.0 / 16.0, 4.0)
        } else {
            1.0
        }
    }

    /// The tempo at the play position, as playing.
    pub(super) fn effective_bpm(&self) -> f64 {
        self.track
            .as_ref()
            .map_or(0.0, |t| t.bpm_at(self.seconds()) * self.speed())
    }

    /// Tempo, beat and play state, for plugins on this deck.
    pub(super) fn transport(&self) -> opendj_plugin_host::Transport {
        let playing = self.c.play.get_bool();
        match self.track.as_ref() {
            Some(t) if t.bpm > 0.0 => opendj_plugin_host::Transport {
                bpm: self.effective_bpm(),
                beat: (self.seconds() - t.first_beat) / t.beat_length(),
                playing,
            },
            _ => opendj_plugin_host::Transport {
                bpm: 120.0,
                beat: 0.0,
                playing,
            },
        }
    }

    /// Current beat length in seconds, for tempo-synced effects.
    pub(super) fn beat_seconds(&self) -> f64 {
        match self.track.as_ref() {
            Some(t) if t.bpm > 0.0 => 60.0 / self.effective_bpm().max(1.0),
            _ => 0.5,
        }
    }

    /// Jumps by `seconds`, taking an active loop along.
    pub(super) fn jump(&mut self, seconds: f64) {
        if self.c.loop_enabled.get_bool() {
            self.loop_start += seconds;
            self.loop_end += seconds;
        }
        let now = self.seconds();
        self.set_seconds(now + seconds);
    }

    /// Takes the track off the deck; it goes back to the loader to be freed.
    /// The input played through the deck: 0 none, 1 + the input, or
    /// [`MIXER`] for the Mixer's strips.
    pub(super) fn live_input(&self) -> usize {
        (self.c.live_input.get().round().max(0.0) as usize).min(crate::inputs::MAX_LIVE_INPUT)
    }

    pub(super) fn unload(&mut self) -> Option<Arc<Track>> {
        let track = self.track.take()?;
        self.audio = None;
        self.pos = 0.0;
        self.velocity = 0.0;
        self.jog_pending = 0.0;
        self.jog_in = 0.0;
        self.jog_rate = 0.0;
        self.bend_rate = 0.0;
        self.slip = None;
        self.slip_moving = false;
        self.slip_cue = None;
        self.hotcue_request = None;
        self.pending_hotcue = None;
        self.previewing = None;
        self.hotcue_hold = None;
        self.cup_held = false;
        self.c.slip_position.set(-1.0);
        self.rolling = false;
        self.stop_slicer();
        self.freeze = None;
        self.c.track_loaded.set_bool(false);
        self.c.duration.set(0.0);
        self.c.bpm.set(0.0);
        self.c.playposition.set(0.0);
        self.last_written_position = 0.0;
        self.c.cue_point.set(0.0);
        self.c.loop_enabled.set_bool(false);
        for h in &self.c.hotcues {
            h.enabled.set_bool(false);
            h.status.set(0.0);
            h.kind.set(0.0);
            h.end_position.set(-1.0);
        }
        self.c.hotcue_focus.set(-1.0);
        Some(track)
    }

    /// Handles button presses (cue, hotcues, loops, beat jumps) once per buffer.
    /// Pitch reset: `rate_set_zero` puts the tempo at 0% at once, and while
    /// `rate_reset` is on the tempo glides there over `dt` seconds' worth
    /// of RATE_RESET_SPEED. Works with or without a track loaded.
    pub(super) fn reset_rate(&mut self, dt: f64) {
        if self.zero_edge.pressed(&self.c.rate_set_zero) {
            self.c.rate.set(0.0);
            self.c.rate_reset.set_bool(false);
        }
        if !self.c.rate_reset.get_bool() {
            return;
        }
        // A deck following sync takes its tempo from the leader.
        if self.sync_speed.is_some() {
            self.c.rate_reset.set_bool(false);
            return;
        }
        let rate = self.c.rate.get();
        let step = RATE_RESET_SPEED * dt / self.c.rate_range.get();
        if rate.abs() <= step {
            self.c.rate.set(0.0);
            self.c.rate_reset.set_bool(false);
        } else {
            self.c.rate.set(rate - step * rate.signum());
        }
    }

    /// Shows `locked` (the loaded track's grid lock) on `bpmlock`, without
    /// taking it for the DJ turning it.
    pub(super) fn show_grid_lock(&mut self, locked: bool) {
        self.c.bpmlock.set_bool(locked);
        self.bpmlock_seen = self.c.bpmlock.version();
    }

    /// Shows the loaded track's grid mode on `beats_mode`, as
    /// [`Self::show_grid_lock`] shows the lock.
    pub(super) fn show_grid_mode(&mut self, track: &Track) {
        self.c
            .beats_mode
            .set(f64::from(track.info.grid_mode().id()));
        self.beats_mode_seen = self.c.beats_mode.version();
    }

    pub(super) fn handle_controls(&mut self) {
        let Some(track) = self.track.clone() else {
            return;
        };
        // Seeks from the UI (e.g. clicking the overview) arrive as playposition changes.
        let p = self.c.playposition.get();
        if (p - self.last_written_position).abs() > 1e-9 {
            self.seek(p * track.duration);
            // A seek while slipping takes the silent playhead along.
            if self.slip.is_some() {
                self.slip = Some(self.pos);
            }
        }
        // Where the track is before this buffer's jumps: a slip that starts
        // now runs on from here.
        let unslipped = self.pos;
        if self.pending_hotcue.is_some_and(|pending| {
            pending.play != self.c.play.version() || pending.cue != self.c.cue_default.version()
        }) {
            self.pending_hotcue = None;
        }
        if self
            .pending_hotcue
            .is_some_and(|pending| pending.at <= self.clock + 1e-9)
        {
            let pending = self.pending_hotcue.take().expect("pending hot cue");
            self.launch_hotcue(pending.launch);
        }
        // Beats played since the last buffer, at the speed reached then.
        let beats_dt = (self.clock - self.last_clock).max(0.0)
            * self.velocity.max(0.0)
            * track.bpm_at(self.seconds())
            / 60.0;
        self.last_clock = self.clock;

        if self.c.bpmlock.version() != self.bpmlock_seen {
            self.bpmlock_seen = self.c.bpmlock.version();
            let on = self.c.bpmlock.get_bool();
            if on != track.info.grid_locked {
                self.grid_edit = Some((GridEdit::Lock(on), self.seconds()));
            }
        }
        // The pencil or G on a locked grid: the DJ means to edit it, so it
        // unlocks rather than staying shut.
        if self.c.beats_edit.version() != self.beats_edit_seen {
            self.beats_edit_seen = self.c.beats_edit.version();
            if self.c.beats_edit.get_bool() && track.info.grid_locked {
                self.grid_edit = Some((GridEdit::Lock(false), self.seconds()));
            }
        }
        if self.c.beats_mode.version() != self.beats_mode_seen {
            self.beats_mode_seen = self.c.beats_mode.version();
            let mode = GridMode::from_id(self.c.beats_mode.get().round() as u8);
            if let Some(mode) = mode.filter(|&m| track.info.grid_mode != Some(m)) {
                self.grid_edit = Some((GridEdit::Mode(mode), self.seconds()));
            }
        }

        self.check_hotcue_hold();
        let playing = self.c.play.get_bool();
        if self.cue_edge.pressed(&self.c.cue_default) {
            self.hotcue_hold = None;
            if playing {
                self.c.play.set_bool(false);
                let cue = self.c.cue_point.get();
                self.seek(cue);
            } else {
                let at = self.cue_spot(&track);
                self.c.cue_point.set(at);
                if self.c.cue_mode.get() != 3.0 {
                    self.c.play.set_bool(true);
                    self.previewing = Some(self.c.play.version());
                }
            }
        }
        if let Some(version) = self.previewing {
            if self.c.play.version() != version {
                // PLAY pressed during the preview latches playback, as on
                // CDJs: PLAY is a toggle and the preview already plays, so
                // the press arrives as a stop. The engine's own stops (track
                // end, pause, unload) end the preview first.
                self.previewing = None;
                self.c.play.set_bool(true);
            } else if !self.c.cue_default.get_bool() {
                self.previewing = None;
                self.c.play.set_bool(false);
                let cue = self.c.cue_point.get();
                self.seek(cue);
            }
        }
        if self.cup_edge.pressed(&self.c.cue_play) {
            if playing {
                self.c.play.set_bool(false);
                let cue = self.c.cue_point.get();
                self.seek(cue);
            } else {
                let at = self.cue_spot(&track);
                self.c.cue_point.set(at);
            }
            self.cup_held = true;
        }
        if self.cup_held && !self.c.cue_play.get_bool() {
            self.cup_held = false;
            self.c.play.set_bool(true);
        }
        // Paused hot cues set to "Hold to preview": a pad pressed on a paused
        // deck (or while another pad holds) plays only while held.
        let hold_mode = self.c.hotcue_mode.get() == HOTCUE_MODE_HOLD;
        for h in 0..NUM_HOTCUES {
            let mut edges = self.c.hotcues[h].edges;
            let hc = &self.c.hotcues[h];
            let activate = edges[0].pressed(&hc.activate);
            let goto_play = edges[1].pressed(&hc.goto_play);
            let goto_stop = edges[2].pressed(&hc.goto_stop);
            let clear = edges[3].pressed(&hc.clear);
            let (set, position) = (hc.enabled.get_bool(), hc.position.get());
            let saved_loop = (set && hc.kind.get() == HOTCUE_LOOP)
                .then(|| hc.end_position.get())
                .filter(|&end| end > position);
            self.c.hotcues[h].edges = edges;
            if activate || (set && (goto_play || goto_stop)) {
                self.c.hotcue_focus.set((h + 1) as f64);
            }
            let holds = activate && set && hold_mode && (!playing || self.hotcue_hold.is_some());
            if holds {
                let loop_was_on = match self.hotcue_hold {
                    Some(held) => held.loop_was_on,
                    None => self.c.loop_enabled.get_bool(),
                };
                self.hotcue_hold = Some(HotcueHold {
                    pad: h,
                    position,
                    play: None,
                    loop_was_on,
                });
            }
            if activate {
                match saved_loop {
                    // Pressing the loop that is playing turns it off, as in
                    // Mixxx; held on a paused deck, it previews it instead.
                    Some(end) if self.is_playing_loop(position, end) && !holds => {
                        self.c.loop_enabled.set_bool(false)
                    }
                    Some(end) => {
                        self.hotcue_request = Some(HotcueLaunch {
                            pad: h,
                            position,
                            end: Some(end),
                            // A loop is a slip trick whether the deck was
                            // already playing or starts from the pad.
                            slip: self.c.slip_enabled.get_bool(),
                        });
                    }
                    None if set => {
                        self.hotcue_request = Some(HotcueLaunch {
                            pad: h,
                            position,
                            end: None,
                            // In slip mode a playing deck plays the cue while
                            // it is held, then carries on as if it hadn't.
                            slip: playing && self.c.slip_enabled.get_bool(),
                        });
                    }
                    None => {
                        // An empty pad pressed while a loop plays saves the
                        // loop, unless another pad holds it already: then
                        // it sets a cue, so one loop doesn't fill the pads.
                        let saved = self.loop_on_a_pad();
                        let hc = &self.c.hotcues[h];
                        if self.c.loop_enabled.get_bool()
                            && self.loop_end > self.loop_start
                            && !saved
                        {
                            hc.position.set(self.loop_start.max(0.0));
                            hc.end_position.set(self.loop_end);
                            hc.kind.set(HOTCUE_LOOP);
                        } else {
                            let at = self.seconds();
                            let snapped = if self.c.quantize.get_bool() && track.bpm > 0.0 {
                                track.snap_to(at, self.point_step(), false)
                            } else {
                                at
                            };
                            hc.position.set(snapped.max(0.0));
                            hc.end_position.set(-1.0);
                            hc.kind.set(HOTCUE_CUE);
                        }
                        hc.enabled.set_bool(true);
                    }
                }
            }
            if set && (goto_play || goto_stop) {
                self.seek(position);
                self.c.play.set_bool(goto_play);
            }
            let hc = &self.c.hotcues[h];
            if clear {
                // Deleting the pad of the loop that is playing ends the
                // loop too, so the pad then sets a cue rather than saving
                // the same loop again.
                if saved_loop.is_some_and(|end| self.is_playing_loop(position, end)) {
                    self.c.loop_enabled.set_bool(false);
                }
                hc.enabled.set_bool(false);
                hc.kind.set(0.0);
                hc.end_position.set(-1.0);
            }
            if self.slip_cue == Some(h) && !hc.activate.get_bool() {
                self.slip_cue = None;
            }
            hc.status
                .set(match (hc.enabled.get_bool(), hc.activate.get_bool()) {
                    (false, _) => 0.0,
                    (true, false) => 1.0,
                    (true, true) => 2.0,
                });
        }

        let quantize = self.c.quantize.get_bool();
        let step = self.point_step();
        let snap = |t: f64, floor: bool| {
            if !quantize || track.bpm <= 0.0 {
                return t;
            }
            track.snap_to(t, step, floor)
        };
        // Seconds from `t` to `beats` beats on, along the grid.
        let beats_from = |t: f64, beats: f64| track.beats_from(t, beats) - t;
        // A fixed buffer keeps this allocation-free; nobody presses 32 buttons
        // within one buffer.
        let mut actions = [None; 32];
        let mut n = 0;
        for p in self.c.pushes.iter_mut() {
            if p.edge.pressed(&p.control) && n < actions.len() {
                if matches!(p.action, Action::BpmTap) {
                    self.tap_at = tap_time(self.clock, &p.control);
                }
                actions[n] = Some(p.action);
                n += 1;
            }
        }
        // beatjump and loop_scale are set to a value, which is used once.
        let jump = self.c.beatjump.get();
        if jump != 0.0 {
            self.c.beatjump.set(0.0);
            let by = beats_from(self.seconds(), jump);
            self.jump(by);
        }
        // A playing loop takes the position with it, as a beat jump does.
        let beats = take_value(&self.c.loop_move[0]);
        let loops = take_value(&self.c.loop_move[1]);
        if (beats != 0.0 || loops != 0.0) && self.loop_end > self.loop_start {
            let by = beats_from(self.loop_start, beats) + (self.loop_end - self.loop_start) * loops;
            if self.c.loop_enabled.get_bool() {
                self.jump(by);
            } else {
                self.loop_start += by;
                self.loop_end += by;
            }
        }
        // As in Mixxx, loop_scale moves the loop's end and leaves beatloop_size.
        let scale = self.c.loop_scale.get();
        if scale != 0.0 {
            self.c.loop_scale.set(0.0);
            if self.loop_end > self.loop_start {
                self.loop_end = self.loop_start + (self.loop_end - self.loop_start) * scale;
            }
        }
        let by = take_value(&self.c.grid_move);
        if by != 0.0 {
            self.grid_edit = Some((GridEdit::Drag(by), self.seconds()));
        }
        let bpm = take_value(&self.c.grid_set_bpm);
        if bpm.is_finite() && (20.0..=300.0).contains(&bpm) {
            self.grid_edit = Some((GridEdit::SetTempo(bpm), self.seconds()));
        }
        for action in actions.into_iter().flatten() {
            let enabled = self.c.loop_enabled.get_bool();
            let size = self.c.beatloop_size.get();
            let now = self.seconds();
            match action {
                Action::BeatLoop(n) if enabled && (size - n).abs() < 1e-9 => {
                    self.c.loop_enabled.set_bool(false)
                }
                Action::BeatLoop(n) => {
                    if !enabled {
                        self.loop_start = snap(now, false);
                    }
                    self.c.beatloop_size.set(n);
                    self.loop_end = self.loop_start + beats_from(self.loop_start, n);
                    self.c.loop_enabled.set_bool(true);
                }
                Action::BeatLoopToggle if enabled => self.c.loop_enabled.set_bool(false),
                Action::BeatLoopToggle => {
                    self.loop_start = snap(now, false);
                    self.loop_end = self.loop_start + beats_from(self.loop_start, size);
                    self.c.loop_enabled.set_bool(true);
                }
                Action::LoopHalve | Action::LoopDouble => {
                    let n = if matches!(action, Action::LoopHalve) {
                        size / 2.0
                    } else {
                        size * 2.0
                    };
                    self.c.beatloop_size.set(n);
                    if enabled {
                        self.loop_end = self.loop_start
                            + beats_from(self.loop_start, self.c.beatloop_size.get());
                    }
                }
                Action::LoopIn => {
                    self.c.loop_enabled.set_bool(false);
                    self.loop_start = snap(now, false);
                    self.loop_end = self.loop_start;
                    self.loop_in_pending = true;
                }
                // beatloop_size stays as it was (a power of two), so the
                // length box goes back to it once this loop ends.
                Action::LoopOut => {
                    let end = snap(now, false);
                    if end > self.loop_start + 0.01 {
                        self.loop_end = end;
                        self.c.loop_enabled.set_bool(true);
                    }
                }
                Action::SavedLoop => {
                    let [start, end] = self.c.saved_loop.each_ref().map(|c| c.get());
                    if start >= 0.0 && end > start {
                        self.loop_in_pending = false;
                        self.loop_start = start;
                        self.loop_end = end;
                        self.c.loop_enabled.set_bool(true);
                        self.set_seconds(start);
                        self.c.play.set_bool(true);
                    }
                }
                Action::Reloop if enabled => self.c.loop_enabled.set_bool(false),
                Action::Reloop => {
                    if self.loop_end > self.loop_start {
                        self.c.loop_enabled.set_bool(true);
                        if now > self.loop_end || now < self.loop_start {
                            let start = self.loop_start;
                            self.set_seconds(start);
                        }
                    }
                }
                Action::ReloopAndStop => {
                    if self.loop_end > self.loop_start {
                        self.c.loop_enabled.set_bool(true);
                        let start = self.loop_start;
                        self.set_seconds(start);
                    }
                    self.previewing = None;
                    self.hotcue_hold = None;
                    self.c.play.set_bool(false);
                }
                Action::BeatJump(n) => self.jump(beats_from(now, n)),
                Action::BeatJumpSized(dir) => {
                    self.jump(beats_from(now, dir * self.c.beatjump_size.get()))
                }
                Action::RateStep(step) => {
                    let range = self.c.rate_range.get();
                    let step = step * self.rate_dir();
                    self.c.rate.set(self.c.rate.get() + step / range);
                }
                Action::Start(play) => {
                    self.seek(0.0);
                    if let Some(play) = play {
                        self.c.play.set_bool(play);
                    }
                }
                Action::End => self.seek(track.duration),
                Action::CueGoto(play) => {
                    let cue = self.c.cue_point.get();
                    self.seek(cue);
                    self.c.play.set_bool(play);
                }
                Action::Grid(edit) => self.grid_edit = Some((edit, now)),
                // Taps come at the playing speed; the grid is at the track's.
                // Taps are good to about half a BPM, so the track's tempo
                // goes to the nearest whole one.
                Action::BpmTap => match self.taps.tap(self.tap_at) {
                    Some(bpm) => {
                        let speed = self.speed().abs();
                        if speed > 0.0 {
                            let bpm = (bpm / speed).clamp(40.0, 300.0).round();
                            if self.tapped != Some(bpm) {
                                self.tapped = Some(bpm);
                                self.grid_edit = Some((GridEdit::SetTempo(bpm), now));
                            }
                        }
                    }
                    None => self.tapped = None,
                },
                Action::KeyStep(n) => {
                    let p = (self.c.pitch.get() + n).clamp(-6.0, 6.0);
                    // Whole steps land on whole semitones.
                    self.c.pitch.set(if n.abs() >= 1.0 { p.round() } else { p });
                }
                Action::KeyReset => self.c.pitch.set(0.0),
                // The instrument's pads read these themselves.
                Action::Keyboard(_) if self.c.instrument_pads[self.pads_instrument].get_bool() => {}
                Action::Keyboard(semitones) => {
                    self.c.pitch.set(semitones);
                    let set = |h: usize| self.c.hotcues[h].enabled.get_bool();
                    let focus = self.c.hotcue_focus.get() as i64 - 1;
                    let cue = (0..NUM_HOTCUES as i64)
                        .filter(|&h| h == focus)
                        .chain(0..NUM_HOTCUES as i64)
                        .map(|h| h as usize)
                        .find(|&h| set(h));
                    let at = match cue {
                        Some(h) => {
                            self.c.hotcue_focus.set((h + 1) as f64);
                            self.c.hotcues[h].position.get()
                        }
                        None => self.c.cue_point.get(),
                    };
                    self.seek(at);
                    self.c.play.set_bool(true);
                }
            }
        }

        // Loop rolls: a loop while the pad is held, then back to where the
        // track would have been (slip).
        let mut roll = None;
        for (size, c, edge) in self.c.rolls.iter_mut() {
            if edge.pressed(c) {
                roll = Some(*size);
            }
        }
        let held = self.c.rolls.iter().any(|(_, c, _)| c.get_bool());
        if let Some(size) = roll {
            let n = if size > 0.0 {
                size
            } else {
                self.c.beatloop_size.get()
            };
            self.loop_start = snap(self.seconds(), true);
            self.loop_end = self.loop_start + beats_from(self.loop_start, n);
            self.c.loop_enabled.set_bool(true);
            self.rolling = true;
        } else if self.rolling && !held {
            self.rolling = false;
            self.c.loop_enabled.set_bool(false);
        }
        self.freeze_pads(&track);
        self.slicer_pads(&track, beats_dt);
        let slipping = self.c.reverseroll.get_bool()
            || self.rolling
            || self.freeze.is_some()
            || self.slip_trick(unslipped);
        match (self.slip, slipping) {
            (None, true) => {
                self.slip = Some(unslipped);
                self.slip_moving = self.was_playing || self.c.play.get_bool();
            }
            (Some(at), false) => {
                self.slip = None;
                self.slip_moving = false;
                self.slip_cue = None;
                let s = at / self.source_rate();
                // Back outside a loop that is still on (slip switched off
                // mid-loop): the loop ends rather than pulling it back.
                if self.c.loop_enabled.get_bool() && (s < self.loop_start || s >= self.loop_end) {
                    self.c.loop_enabled.set_bool(false);
                }
                self.set_seconds(s);
            }
            (Some(_), true) => self.slip_moving |= self.c.play.get_bool(),
            _ => {}
        }

        let jog = self.c.jog.get();
        if jog != 0.0 {
            self.c.jog.set(0.0);
            self.jog_in += jog;
        }
        let search = self.c.jog_search.get();
        if search != 0.0 {
            self.c.jog_search.set(0.0);
            self.jog_pending += search * JOG_SECONDS;
        }
        let turned = self.c.jog_scratch.get();
        if turned != 0.0 {
            self.c.jog_scratch.set(0.0);
            if self.c.scratch2_enable.get_bool() {
                self.scratch_pending += turned * SCRATCH_SECONDS_PER_DEGREE;
            }
        }
        if !self.c.scratch2_enable.get_bool() {
            self.scratch_pending = 0.0;
        }

        let enabled = self.c.loop_enabled.get_bool();
        // Any loop starting ends marking one out.
        self.loop_in_pending &= !enabled;
        self.c.loop_in_pending.set_bool(self.loop_in_pending);
        let size = self.c.beatloop_size.get();
        for (n, light) in &self.c.beatloop_lights {
            light.set_bool(enabled && (size - n).abs() < 1e-9);
        }
        self.c.loop_start.set(self.loop_start);
        self.c.loop_end.set(self.loop_end);
        self.c.bpm.set(track.bpm_at(self.seconds()) * self.speed());
        // The key of the part playing, in a track that changes key.
        let at = self.seconds();
        self.file_key = track
            .info
            .markers
            .iter()
            .rev()
            .find(|m| m.kind == MarkerKind::Key && m.seconds <= at)
            .and_then(|m| Key::parse(&m.name))
            .or_else(|| Key::parse(&track.key));
        let key = self
            .file_key
            .map(|k| k.playing(self.c.pitch.get(), self.speed(), self.c.keylock.get_bool()));
        self.c
            .file_key
            .set(self.file_key.map_or(0.0, Key::mixxx_number));
        self.c.key.set(key.map_or(0.0, Key::mixxx_number));
    }

    /// The slicer's section length in beats (`slicer_beats`: 4 or 8) and
    /// whether it loops (`slicer_loop`).
    pub(super) fn slicer_shape(&self) -> (f64, bool) {
        let beats = if self.c.slicer_beats.get() < 6.0 {
            4.0
        } else {
            8.0
        };
        (beats, self.c.slicer_loop.get_bool())
    }

    /// The slicer's section, looped or (Ongoing) not.
    pub(super) fn loop_section(&mut self, track: &Track, start: f64) {
        let (beats, looping) = self.slicer_shape();
        if looping {
            self.loop_start = track.seconds_at(start);
            self.loop_end = track.seconds_at(start + beats);
            self.c.loop_enabled.set_bool(true);
        } else {
            self.c.loop_enabled.set_bool(false);
        }
    }

    /// Switches the slicer off, leaving the track playing where it is.
    pub(super) fn stop_slicer(&mut self) {
        if self.slicer.take().is_some() {
            self.c.loop_enabled.set_bool(false);
        }
        self.slice_held = None;
        self.c.slicer_enabled.set_bool(false);
        for light in &self.c.slicer_status {
            light.set_bool(false);
        }
    }

    /// SLICER: `slicer_enabled` takes the 4 or 8 beats (`slicer_beats`) from
    /// the beat playing as the section, an eighth of it on each pad. The
    /// section loops (`slicer_loop`) or, Ongoing, moves on to the next one
    /// as the track plays past it. Holding a pad repeats the start of its
    /// slice (`slicer_repeat` long, at most the slice) in time; letting go
    /// goes back to where the track would be by now. A pad turns the slicer
    /// on too. `beats_dt` is the beats played since the last buffer.
    pub(super) fn slicer_pads(&mut self, track: &Track, beats_dt: f64) {
        let mut press = None;
        for (n, (c, edge)) in self.c.slicer_pads.iter_mut().enumerate() {
            if edge.pressed(c) {
                press = Some(n);
            }
        }
        if track.bpm <= 0.0 {
            self.stop_slicer();
            return;
        }
        let shape = self.slicer_shape();
        let (beats, looping) = shape;
        let slice_len = beats / SLICER_PADS;
        let repeat = self.c.slicer_repeat.get().clamp(0.125, 1.0).min(slice_len);
        let beat = track.beat_at(self.seconds());
        let on = self.c.slicer_enabled.get_bool() || press.is_some();
        match self.slicer {
            None if on => {
                let start = (beat + 1e-6).floor();
                self.slicer = Some(start);
                self.slicer_shape = shape;
                self.c.slicer_enabled.set_bool(true);
                self.loop_section(track, start);
            }
            Some(_) if !on => self.stop_slicer(),
            // Its loop ended some other way.
            Some(_)
                if looping
                    && self.slicer_shape == shape
                    && self.slice_held.is_none()
                    && !self.c.loop_enabled.get_bool() =>
            {
                self.stop_slicer()
            }
            // Loop, Ongoing or the length changed: the section follows.
            Some(start) if self.slicer_shape != shape => {
                self.slicer_shape = shape;
                if self.slice_held.is_none() {
                    self.loop_section(track, start);
                }
            }
            _ => {}
        }
        let Some(mut start) = self.slicer else { return };
        // Ongoing: the section the track has played into.
        if !looping && self.slice_held.is_none() && beat >= start + beats - 1e-6 {
            start += ((beat - start + 1e-6) / beats).floor() * beats;
            self.slicer = Some(start);
        }
        if let Some((pad, ghost)) = self.slice_held.as_mut() {
            *ghost += beats_dt;
            let (pad, ghost) = (*pad, *ghost);
            if !self.c.slicer_pads[pad].0.get_bool() && press.is_none() {
                // Back where the track would be: the same place in the
                // repeat as now (the held slice kept time), on the step the
                // track has reached.
                let phase = (beat - start).rem_euclid(repeat);
                let at = ((ghost - phase) / repeat).round() * repeat + phase;
                let at = if looping { at.rem_euclid(beats) } else { at };
                self.slice_held = None;
                self.loop_section(track, start);
                self.set_seconds(track.seconds_at(start + at));
            }
        }
        if let Some(pad) = press {
            let slice = start + pad as f64 * slice_len;
            if self.c.play.get_bool() {
                let phase = (beat - start).rem_euclid(repeat);
                let phase = if phase > repeat - 1e-6 { 0.0 } else { phase };
                let ghost = match self.slice_held {
                    Some((_, ghost)) => ghost,
                    None => beat - start,
                };
                self.slice_held = Some((pad, ghost));
                self.loop_start = track.seconds_at(slice);
                self.loop_end = track.seconds_at(slice + repeat);
                self.c.loop_enabled.set_bool(true);
                self.set_seconds(track.seconds_at(slice + phase));
            } else {
                self.set_seconds(track.seconds_at(slice));
            }
        }
        let playing = ((track.beat_at(self.seconds()) - start) / slice_len + 1e-6).floor();
        for (n, light) in self.c.slicer_status.iter().enumerate() {
            light.set_bool(playing == n as f64);
        }
    }

    /// FREEZE: while a pad is held the beat playing when the first went
    /// down is frozen into eight slices, and the pad's slice repeats. Let go
    /// of all of them and the track carries on from where it would have
    /// been (slip).
    pub(super) fn freeze_pads(&mut self, track: &Track) {
        let mut press = None;
        for (n, (c, edge)) in self.c.freeze_pads.iter_mut().enumerate() {
            if edge.pressed(c) {
                press = Some(n);
            }
        }
        let held = self.c.freeze_pads.iter().any(|(c, _)| c.get_bool());
        if let Some(pad) = press.filter(|_| track.bpm > 0.0) {
            let beat = match self.freeze {
                Some(b) => b,
                None => (track.beat_at(self.seconds()) + 1e-6).floor(),
            };
            let slice = beat + pad as f64 / FREEZE_SLICES;
            self.loop_start = track.seconds_at(slice);
            self.loop_end = track.seconds_at(slice + 1.0 / FREEZE_SLICES);
            self.c.loop_enabled.set_bool(true);
            self.set_seconds(self.loop_start);
            self.freeze = Some(beat);
        } else if self.freeze.is_some() && !held {
            self.freeze = None;
            match self.slicer {
                Some(start) => self.loop_section(track, start),
                None => self.c.loop_enabled.set_bool(false),
            }
        }
    }

    /// In slip mode, whether a trick is taking the track away from where it
    /// would be: scratching, reverse, a loop, a hot cue held, or a pause.
    /// Only a deck that is (or was just) playing slips: a paused deck's
    /// scratching and cue finding stay where they are. `unslipped` is the
    /// position before this buffer's jumps, which tells a pause from a
    /// stop at the cue point.
    pub(super) fn slip_trick(&self, unslipped: f64) -> bool {
        if !self.c.slip_enabled.get_bool() {
            return false;
        }
        let playing = self.c.play.get_bool();
        let running = self.slip.is_some() && self.slip_moving;
        if !playing && !running && !self.was_playing {
            return false;
        }
        // Not the stop at the end of the track.
        let in_track = self
            .audio
            .as_ref()
            .is_some_and(|a| self.pos < a.len() as f64 - 1.0);
        let paused = !playing
            && (running || (self.was_playing && in_track && (self.pos - unslipped).abs() < 1.0));
        self.c.scratch2_enable.get_bool()
            || self.c.scrub_enable.get_bool()
            || self.c.reverse.get_bool()
            || self.c.loop_enabled.get_bool()
            || self.slip_cue.is_some()
            || paused
    }

    /// The speed that closes most of the gap to the waveform drag's position
    /// over the next [`SCRUB_GLIDE`] seconds, so the deck follows the
    /// pointer smoothly instead of jumping. A gap too wide to cover at
    /// [`SCRUB_MAX_SPEED`] in a few glides is jumped over.
    pub(super) fn scrub_velocity(&mut self, dt: f64) -> f64 {
        let Some(track) = &self.track else { return 0.0 };
        let target = self.c.scrub_position.get().clamp(0.0, 1.0) * track.duration;
        let gap = target - self.seconds();
        if gap.abs() > SCRUB_MAX_SPEED * SCRUB_GLIDE * 4.0 {
            // Land just short of the target and glide the rest.
            self.set_seconds(target - gap.signum() * SCRUB_MAX_SPEED * SCRUB_GLIDE);
            return self.scrub_velocity(dt);
        }
        (gap / SCRUB_GLIDE.max(dt)).clamp(-SCRUB_MAX_SPEED, SCRUB_MAX_SPEED)
    }

    /// The speed to reach by the end of this buffer of `dt` seconds.
    pub(super) fn target_velocity(&mut self, dt: f64) -> f64 {
        self.search_quiet = (self.search_quiet - dt).max(0.0);
        let bend = self.bend_step(dt);
        let held =
            self.audio.is_none() || self.c.seek_hold.get_bool() || self.c.scrub_enable.get_bool();
        if held || self.c.rate_search.get() != 0.0 {
            self.jog_pending = 0.0;
            self.jog_in = 0.0;
            self.jog_rate = 0.0;
        }
        if self.audio.is_none() || self.c.seek_hold.get_bool() {
            return 0.0;
        }
        if self.c.scrub_enable.get_bool() {
            return self.scrub_velocity(dt);
        }
        if let Some(v) = self.vinyl_velocity(dt) {
            return v;
        }
        if self.c.scratch2_enable.get_bool() {
            // Jog still counts while the wheel is touched, as in Mixxx;
            // mappings such as the DDJ-FLX4's send SHIFT + turn as fast
            // `jog_search` steps.
            return self.c.scratch2.get()
                + self.jog_rate_step(dt, 1.0)
                + self.jog_step(dt)
                + self.scratch_step(dt);
        }
        let search = self.c.rate_search.get();
        if search != 0.0 {
            return search;
        }
        let playing = self.c.play.get_bool();
        let mut v = if playing {
            // Turning the rim bends the speed: faster clockwise, slower
            // counterclockwise, but never backwards.
            (self.forward_speed() + bend).max(0.0)
        } else {
            0.0
        };
        if self.c.reverse.get_bool() || self.c.reverseroll.get_bool() {
            v = -v;
        }
        // `jog` bends the speed as in Mixxx, further while paused; a fast
        // search moves the position.
        let jog = self.jog_rate_step(dt, if playing { 1.0 } else { JOG_PAUSED });
        v + jog + self.jog_step(dt)
    }

    /// The speed the timecode record sets, if it drives the deck: it also
    /// jumps the deck for a needle drop and turns `play` on and off with
    /// the record. Jog and pitch fader are ignored meanwhile, as in Mixxx.
    pub(super) fn vinyl_velocity(&mut self, dt: f64) -> Option<f64> {
        let state = DeckState {
            seconds: self.seconds(),
            duration: self.track.as_ref().map_or(0.0, |t| t.duration),
            playing: self.c.play.get_bool(),
            looping: self.c.loop_enabled.get_bool() && self.loop_end > self.loop_start,
        };
        let v = match self.vinyl.follow(state, dt) {
            Follow::Off => return None,
            Follow::Speed(v) => v,
            Follow::Jump(seconds, v) => {
                self.set_seconds(seconds);
                v
            }
            Follow::Cue {
                record,
                speed,
                cueing,
            } => {
                if let Some(at) = self.vinyl_cue(record, cueing) {
                    self.set_seconds(at);
                }
                speed
            }
        };
        self.jog_pending = 0.0;
        self.jog_in = 0.0;
        self.jog_rate = 0.0;
        if self.vinyl.drives_play() {
            let moving = self.vinyl.moving(v);
            if moving != self.c.play.get_bool() {
                self.c.play.set_bool(moving);
            }
        }
        Some(v)
    }

    /// Where a needle drop at `record` seconds takes the deck in relative
    /// mode: its cue point, or the hot cue nearest to `record`
    /// (`vinylcontrol_cueing`), as in Mixxx.
    fn vinyl_cue(&self, record: f64, cueing: u8) -> Option<f64> {
        if cueing == CUEING_CUE {
            return self.track.is_some().then(|| self.c.cue_point.get());
        }
        self.c
            .hotcues
            .iter()
            .filter(|h| h.enabled.get_bool())
            .map(|h| h.position.get())
            .min_by(|a, b| (a - record).abs().total_cmp(&(b - record).abs()))
    }

    /// Takes the `jog` units that came in over the last `dt` seconds and
    /// returns the speed they add, in multiples of normal speed: the
    /// smoothed units a second times [`JOG_RATE`] times `gain`.
    pub(super) fn jog_rate_step(&mut self, dt: f64, gain: f64) -> f64 {
        let units = std::mem::take(&mut self.jog_in);
        if dt <= 0.0 {
            return 0.0;
        }
        self.jog_rate += (units / dt - self.jog_rate) * (dt / JOG_SMOOTH).min(1.0);
        if units == 0.0 && (self.jog_rate * JOG_RATE).abs() < 1e-4 {
            self.jog_rate = 0.0;
        }
        let speed = self.jog_rate * JOG_RATE * gain;
        if speed.abs() > JOG_SEARCH_SPEED {
            self.search_quiet = JOG_SEARCH_HOLD;
        }
        speed
    }

    /// Takes the rim ticks (`jog_bend`) that came in over the last `dt`
    /// seconds and returns the bend they make, in multiples of normal speed
    /// to add to the playing speed. A paused deck is nudged instead, like a jog.
    pub(super) fn bend_step(&mut self, dt: f64) -> f64 {
        let ticks = self.c.jog_bend.get();
        if ticks != 0.0 {
            self.c.jog_bend.set(0.0);
        }
        if !self.c.play.get_bool() || dt <= 0.0 {
            self.jog_pending += ticks * self.rim_tick_seconds();
            self.bend_rate = 0.0;
            return 0.0;
        }
        self.bend_rate += (ticks / dt - self.bend_rate) * (dt / BEND_SMOOTH).min(1.0);
        if ticks == 0.0 && (self.bend_rate * BEND_PER_TICK_PER_SECOND).abs() < 1e-4 {
            self.bend_rate = 0.0;
        }
        self.bend_rate * BEND_PER_TICK_PER_SECOND
    }

    /// Track seconds one rim tick moves a paused deck by: a bar a turn.
    pub(super) fn rim_tick_seconds(&self) -> f64 {
        let bpm = self
            .track
            .as_ref()
            .map_or(0.0, |t| t.bpm_at(self.seconds()));
        let turn = if bpm > 0.0 {
            BEND_PAUSED_BEATS_PER_TURN * 60.0 / bpm
        } else {
            BEND_PAUSED_SECONDS_PER_TURN
        };
        turn / RIM_TICKS_PER_TURN
    }

    /// The speed that moves on a share of the on-screen platter's pending
    /// movement this buffer. Unlike a fast search it is never quiet: it is
    /// a hand on the record.
    pub(super) fn scratch_step(&mut self, dt: f64) -> f64 {
        if dt <= 0.0 {
            return 0.0;
        }
        let moved = self.scratch_pending * (dt / SCRATCH_GLIDE).min(1.0);
        self.scratch_pending -= moved;
        if self.scratch_pending.abs() < 1e-7 {
            self.scratch_pending = 0.0;
        }
        moved / dt
    }

    /// The speed that moves on a share of the pending jog this buffer.
    pub(super) fn jog_step(&mut self, dt: f64) -> f64 {
        let moved = self.jog_pending * (dt / JOG_SPREAD).min(1.0);
        self.jog_pending -= moved;
        if self.jog_pending.abs() < 1e-7 {
            self.jog_pending = 0.0;
        }
        let speed = moved / dt;
        if speed.abs() > JOG_SEARCH_SPEED {
            self.search_quiet = JOG_SEARCH_HOLD;
        }
        speed
    }
}
