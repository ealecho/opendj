//! Loads tracks off the audio thread, the way Mixxx does: a track goes on its
//! deck as soon as its file is opened, and plays while the rest decodes. The
//! waveform fills in as the audio is analysed, and the tempo and beat grid
//! follow when the analysis is done. Results are cached on disk, so a track
//! loaded again has its waveform and tempo at once.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::analysis::{analyse, detect_key, Analyser, Analysis, TempoHint};
use crate::beats::BeatGrid;
use crate::beats::GridEdit;
use crate::beatthis;
use crate::cache;
use crate::cover::{self, Cover};
use crate::decode::{decode, Decoder};
use crate::engine::{Command, EngineInput, Returned};
use crate::gridfit::GridMode;
use crate::key;
use crate::key_changes;
use crate::phrases;
use crate::scan;
use crate::separation;
use crate::stems::{self, StemSource};
use crate::synth;
use crate::track::{Audio, LibraryInfo, MarkerKind, Source, Track};
use crate::{LoadedTracks, NUM_DECKS};

/// How often a growing waveform is handed to the UI while analysing.
const WAVEFORM_UPDATE: Duration = Duration::from_millis(200);

/// Decks loading a track now: from the load request until the track is
/// decoded and analysed (Beat This! included).
static LOADING: AtomicUsize = AtomicUsize::new(0);

/// Whether a deck is loading a track. High-quality stems wait for it (see
/// [`crate::stems`]), so a load has the disk, the cores and the GPU to
/// itself: separating reads the whole file and keeps the GPU busy, which
/// made loads from a slow drive take seconds.
pub(crate) fn loading() -> bool {
    LOADING.load(Ordering::Acquire) > 0
}

/// Counts a load in [`LOADING`] while it lives.
struct Loading;

impl Loading {
    fn start() -> Self {
        LOADING.fetch_add(1, Ordering::AcqRel);
        Loading
    }
}

impl Drop for Loading {
    fn drop(&mut self) {
        LOADING.fetch_sub(1, Ordering::AcqRel);
    }
}

/// How long a load may take, from the LOAD press or drop, until the deck
/// plays the track (its file open; cached waveform and grid on it). A
/// load past this is logged as slow. The track's name and tags show
/// before any of that, on the next frame (see [`asked`]).
pub const PLAYABLE_BUDGET: Duration = Duration::from_millis(300);

/// A track asked for on a deck that isn't on it yet.
struct Asked {
    track: Arc<Track>,
    at: Instant,
}

/// The track each deck was last asked to load, until it is on the deck
/// or its load ends.
static ASKED: Mutex<[Option<Asked>; NUM_DECKS]> = Mutex::new([const { None }; NUM_DECKS]);

/// Notes that `track` was asked for on `deck`, before anything is read
/// from its file, so the deck can show its name and tags at once.
pub(crate) fn ask(deck: usize, track: &Arc<Track>) {
    if let Some(a) = ASKED.lock().unwrap().get_mut(deck) {
        *a = Some(Asked {
            track: track.clone(),
            at: Instant::now(),
        });
    }
}

/// The track asked for on `deck` and not on it yet: the library's copy,
/// with its name, tags, tempo and key but no audio or waveform. The deck
/// shows it while the file opens.
pub fn asked(deck: usize) -> Option<Arc<Track>> {
    ASKED
        .lock()
        .unwrap()
        .get(deck)?
        .as_ref()
        .map(|a| a.track.clone())
}

/// Ends the wait for `track` on `deck` (on it, or its load gave up), unless
/// another track was asked for since; how long it waited.
fn answered(deck: usize, track: &Track) -> Option<Duration> {
    let mut asked = ASKED.lock().unwrap();
    let slot = asked.get_mut(deck)?;
    if !slot
        .as_ref()
        .is_some_and(|a| std::ptr::eq(Arc::as_ptr(&a.track), track))
    {
        return None;
    }
    slot.take().map(|a| a.at.elapsed())
}

/// The name a load is logged by.
fn load_name(track: &Track) -> String {
    match &track.source {
        Source::File(p) => p
            .file_name()
            .map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into()),
        Source::Synth { .. } => track.title.clone(),
        Source::Stream { service, id } => format!("{service} {id}"),
    }
}

/// Produces the playable copy of `track` in one go: audio, waveform, tempo
/// and first beat.
pub fn prepare(track: &Track) -> Result<Track, String> {
    let audio = match &track.source {
        Source::Synth { seed } => synth::render(track, *seed),
        Source::File(path) => decode(path)?,
        Source::Stream { service, id } => {
            let audio = crate::streams::decode(service, id)?;
            Arc::try_unwrap(audio).unwrap_or_else(|_| unreachable!("the writer is gone"))
        }
    };
    let analysis = analyse(&audio, analysis_hint(track));
    if let Some(l) = analysis.loudness {
        audio.set_loudness(l);
    }
    let detected = key_is_detected(track);
    Ok(analysed(track, Arc::new(audio), analysis, detected))
}

/// The tempo analysis keeps for `track` (see [`crate::analysis::tag_tempo`]):
/// the library's, unless an earlier analysis found it. A tempo the analysis
/// got wrong would otherwise hold every later one to it, Beat This!'s too.
fn tempo_hint(track: &Track) -> Option<f64> {
    (track.bpm > 0.0 && !track.info.grid_analysed).then_some(track.bpm)
}

/// What analysis is told about `track`: the tempo it keeps and the genre
/// that picks the octave a detected tempo is read in.
fn analysis_hint(track: &Track) -> TempoHint {
    TempoHint {
        bpm: tempo_hint(track),
        genre: track.genre.clone(),
        mode: track.info.grid_mode(),
    }
}

/// Whether `track`'s key is for analysis to find: it has none, or an
/// earlier analysis found it. A key from tags or another app stays.
fn key_is_detected(track: &Track) -> bool {
    let Source::File(path) = &track.source else {
        return false;
    };
    if track.key.is_empty() {
        return true;
    }
    match track.info.key_detected {
        Some(d) => d,
        // Not recorded: a key the file's tags don't carry came from analysis.
        None => scan::read_key(path).is_empty(),
    }
}

/// `track` with its audio and analysis. Unless `detected` (see
/// [`key_is_detected`]), its own key wins, as the tempo from tags does.
fn analysed(track: &Track, audio: Arc<Audio>, analysis: Analysis, detected: bool) -> Track {
    let mut t = with_analysis(track, &analysis, detected);
    t.duration = audio.duration();
    t.waveform = Arc::new(analysis.waveform);
    t.audio = Some(audio);
    key_changes::apply(&mut t, detected);
    t
}

/// `track` with the tempo, grid and key `analysis` found, as [`analysed`]
/// gives them.
fn with_analysis(track: &Track, analysis: &Analysis, detected: bool) -> Track {
    let mut info = track.info.clone();
    let key = match analysis.key {
        Some(k) if detected => {
            info.key_detected = Some(true);
            k.camelot()
        }
        _ => {
            if !track.key.is_empty() && info.key_detected.is_none() {
                info.key_detected = Some(detected);
            }
            track.key.clone()
        }
    };
    let mut t = Track {
        key,
        info,
        ..track.clone()
    };
    with_grid(&mut t, track, analysis);
    t
}

/// Analyses `track` away from the decks (background analysis): its cached
/// analysis when there is one, else the file is decoded and analysed and
/// the result cached, as loading it on a deck would. A key found by
/// another detector is found again. With `fresh` (the DJ asked), the file
/// is analysed again whatever the cache holds, and a grid the library got
/// from an earlier analysis may be replaced; a grid the DJ edited or an
/// import brought, and a key from tags, an import or the DJ, still stay.
/// The track comes back with its tempo, grid, key and detected phrases
/// (unless it has imported ones), and without audio or waveform.
pub fn analyse_file(track: &Track, fresh: bool) -> Result<Track, String> {
    let Source::File(path) = &track.source else {
        return Err("not a file".into());
    };
    let detected = key_is_detected(track);
    let detector = key::detector();
    let mut base = track.clone();
    if fresh && base.info.grid_analysed && !base.info.grid_locked {
        base.info.fixed_grid = false;
        base.grid = BeatGrid::default();
    }
    // Afresh, the tempo is found without the library's as a hint.
    let hint = TempoHint {
        bpm: tempo_hint(track).filter(|_| !fresh),
        genre: track.genre.clone(),
        mode: track.info.grid_mode(),
    };
    let cached = if fresh { None } else { cache::load(path) };
    let mut audio = None;
    let mut analysis = match cached {
        Some(c) if !(detected && c.key_detector != detector) => c,
        cached => {
            let decoded = audio.insert(decode(path)?);
            match cached {
                Some(mut c) => {
                    c.key = detect_key(decoded, detector).or(c.key);
                    c.key_detector = detector;
                    c
                }
                None => analyse(decoded, hint.clone()),
            }
        }
    };
    let mut changed = audio.is_some();
    // Beats kept from an analysis in another grid mode are fitted again.
    if analysis.grid_mode != hint.mode
        && grid_replaceable(&base)
        && beatthis::refit(&mut analysis, track.duration, hint.clone()).is_ok()
    {
        changed = true;
        base.info.fixed_grid = false;
    }
    if beatthis::wanted(&analysis) && grid_replaceable(&base) {
        let decoded = match audio.as_ref() {
            Some(a) => a,
            None => audio.insert(decode(path)?),
        };
        match beatthis::refine(&mut analysis, decoded, hint) {
            Ok(()) => {
                changed = true;
                base.info.fixed_grid = false;
            }
            Err(e) => eprintln!("no beats from Beat This!: {e}"),
        }
    }
    let mut t = with_analysis(&base, &analysis, detected);
    let detect_phrases = !phrases::imported(&t);
    if detect_phrases && cache::needs_waveform_detail(&analysis.waveform) {
        if let Some(decoded) = &audio {
            cache::restore_waveform_detail(&mut analysis.waveform, decoded, || true);
        } else {
            cache::restore_file_waveform_detail(&mut analysis, path)?;
        }
        changed |= !cache::compact_analysis_enabled();
    }
    if changed {
        cache::store(path, &analysis);
    }
    let finest = analysis.waveform.levels.first().map_or(0, Vec::len);
    if t.duration <= 0.0 && analysis.waveform.bins_per_second > 0.0 && finest > 0 {
        t.duration = finest as f64 / analysis.waveform.bins_per_second;
    }
    t.waveform = Arc::new(analysis.waveform);
    if detect_phrases {
        let found = phrases::to_markers(&phrases::detect(&t), t.duration);
        t.info.markers = phrases::with_phrases(&t.info.markers, found);
    }
    // The first key of a track that changes key is the one listed.
    key_changes::apply(&mut t, detected);
    t.info.markers.retain(|m| m.kind != MarkerKind::Key);
    t.waveform = Arc::default();
    Ok(t)
}

/// Whether a new analysis may replace `track`'s grid: it has none from the
/// library, or the one it has came from an earlier analysis (not the DJ or
/// an import), and the DJ hasn't locked it.
fn grid_replaceable(track: &Track) -> bool {
    !track.info.grid_locked && (!track.info.fixed_grid || track.info.grid_analysed)
}

/// Gives `t` the beat grid it should play with: a grid from the library is
/// kept as the DJ left it, the synthesiser knows exactly where its beats
/// are, and anything else takes the analysis.
fn with_grid(t: &mut Track, base: &Track, analysis: &Analysis) {
    if base.info.fixed_grid || base.info.grid_locked {
        return;
    }
    match base.source {
        Source::Synth { .. } => t.bpm = analysis.bpm,
        Source::File(_) | Source::Stream { .. } if !analysis.grid.is_empty() => {
            t.set_grid(analysis.grid.clone())
        }
        Source::File(_) | Source::Stream { .. } => {
            t.bpm = analysis.bpm;
            t.first_beat = analysis.first_beat;
        }
    }
    t.info.grid_unsure = analysis.grid_unsure;
    t.info.grid_from = "analysis".into();
}

pub(crate) struct LoadRequest {
    pub deck: usize,
    pub track: Arc<Track>,
}

/// What the loading threads share.
struct Shared {
    input: Mutex<EngineInput>,
    loaded: LoadedTracks,
    /// Counts load requests per deck; a load that is no longer the latest stops.
    generation: [AtomicU64; NUM_DECKS],
    alerts: crate::Alerts,
}

/// Whether two copies of a track share their audio, i.e. are the same load.
fn same_load(a: &Track, b: &Track) -> bool {
    match (&a.audio, &b.audio) {
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        _ => false,
    }
}

impl Shared {
    fn send(&self, cmd: Command) {
        Self::send_locked(&mut self.input.lock().unwrap(), cmd, &self.loaded);
    }

    fn send_locked(input: &mut EngineInput, mut cmd: Command, loaded: &LoadedTracks) {
        // The queue only fills if the audio callback has stalled; wait it out.
        while let Err(c) = input.send(cmd) {
            cmd = c;
            std::thread::sleep(Duration::from_millis(5));
            Self::collect_locked(input, loaded);
        }
    }

    /// Frees tracks the engine is done with, and takes ejected tracks off the
    /// list the UI shows (unless a newer track has already replaced them).
    fn collect(&self) {
        Self::collect_locked(&mut self.input.lock().unwrap(), &self.loaded);
    }

    fn collect_locked(input: &mut EngineInput, loaded: &LoadedTracks) {
        for r in input.collect_garbage() {
            match r {
                Returned::Ejected { deck, track } => {
                    let mut l = loaded.write().unwrap();
                    if l[deck].as_ref().is_some_and(|t| same_load(t, &track)) {
                        l[deck] = None;
                    }
                }
                Returned::GridEdit {
                    deck,
                    track,
                    edit,
                    seconds,
                } => {
                    if let Some(t) = edit_grid(loaded, deck, &track, edit, seconds) {
                        Self::send_locked(input, Command::Regrid { deck, track: t }, loaded);
                    }
                }
                Returned::Done(_) => {}
            }
        }
    }

    /// Puts `track` on its deck, unless a newer load for the deck has started.
    fn put_on_deck(&self, deck: usize, generation: u64, track: Arc<Track>) -> bool {
        // Holding the engine's queue keeps loads reaching it in order. (Always
        // take the queue before the list of loaded tracks, never the reverse.)
        let mut input = self.input.lock().unwrap();
        if !self.is_latest(deck, generation) {
            return false;
        }
        self.loaded.write().unwrap()[deck] = Some(track.clone());
        Self::send_locked(&mut input, Command::Load { deck, track }, &self.loaded);
        true
    }

    /// Replaces the UI's copy of a track already on `deck` with a newer one
    /// (a fuller waveform, or the finished analysis). False if the deck has
    /// moved on.
    fn update(&self, deck: usize, track: &Arc<Track>) -> bool {
        let mut l = self.loaded.write().unwrap();
        match &l[deck] {
            Some(t) if same_load(t, track) => {
                // A cover found or changed (see `AudioEngine::set_cover`)
                // since `track` was made stays.
                l[deck] = Some(match &t.cover {
                    Some(c) if !track.cover.as_ref().is_some_and(|n| Arc::ptr_eq(c, n)) => {
                        Arc::new(Track {
                            cover: Some(c.clone()),
                            ..(**track).clone()
                        })
                    }
                    _ => track.clone(),
                });
                true
            }
            _ => false,
        }
    }

    /// Changes the UI's copy of the track loaded as `load` on `deck`, if it
    /// is still there.
    fn modify(&self, deck: usize, load: &Track, change: impl FnOnce(&mut Track)) {
        let mut l = self.loaded.write().unwrap();
        if let Some(t) = l[deck].as_ref().filter(|t| same_load(t, load)) {
            let mut t = (**t).clone();
            change(&mut t);
            l[deck] = Some(Arc::new(t));
        }
    }

    fn is_latest(&self, deck: usize, generation: u64) -> bool {
        self.generation[deck].load(Ordering::Acquire) == generation
    }
}

/// Grids replaced by edits, newest last, per deck, for undo. Cleared when
/// another track is loaded.
static UNDO: Mutex<[Vec<(usize, BeatGrid)>; NUM_DECKS]> =
    Mutex::new([const { Vec::new() }; NUM_DECKS]);

/// When each deck's grid was last dragged, so a drag is one undo step.
static LAST_DRAG: Mutex<[Option<Instant>; NUM_DECKS]> = Mutex::new([None; NUM_DECKS]);
/// A pause this long ends a drag.
const DRAG_PAUSE: Duration = Duration::from_millis(600);

/// `track`'s cached analysis with its grid fitted in the track's mode
/// (see [`crate::track::LibraryInfo::grid_mode`]), stored back when that
/// changed it; None without a cached analysis whose beats it can be fitted
/// from.
fn refitted(path: &std::path::Path, track: &Track) -> Option<Analysis> {
    let mut analysis = cache::load(path)?;
    // Fitted afresh: the library's tempo is no hint once analysed or edited.
    let hint = TempoHint {
        bpm: None,
        ..analysis_hint(track)
    };
    if analysis.grid_mode != hint.mode {
        beatthis::refit(&mut analysis, track.duration, hint).ok()?;
        cache::store(path, &analysis);
    }
    Some(analysis)
}

/// Most edits kept for undo per deck.
const UNDO_DEPTH: usize = 64;

/// Applies a beat grid edit to the track loaded on `deck`, if it is still
/// `track`. The edited grid is the DJ's from now on: re-analysis keeps it.
/// A locked grid takes no edits but unlocking; resetting gives back the
/// grid the analysis found (from the cache).
fn edit_grid(
    loaded: &LoadedTracks,
    deck: usize,
    track: &Track,
    edit: GridEdit,
    seconds: f64,
) -> Option<Arc<Track>> {
    let mut l = loaded.write().unwrap();
    let current = l[deck].as_ref().filter(|t| same_load(t, track))?.clone();
    let mut t = (*current).clone();
    match edit {
        GridEdit::Lock(on) => {
            if on == current.info.grid_locked {
                return None;
            }
            t.info.grid_locked = on;
            let t = Arc::new(t);
            l[deck] = Some(t.clone());
            return Some(t);
        }
        // A locked grid stays as it is.
        _ if current.info.grid_locked => return None,
        GridEdit::Mode(mode) => {
            t.info.grid_mode = Some(mode);
            let before = current.beat_grid();
            let grid = match &current.source {
                Source::File(path) => refitted(path, &t).map(|a| (a.grid, a.grid_unsure)),
                Source::Synth { .. } | Source::Stream { .. } => None,
            };
            let (grid, unsure) = match grid {
                Some(g) => g,
                // Without the beats, Fixed can still keep the main tempo.
                None if mode == GridMode::Fixed && before.is_dynamic() => (
                    BeatGrid::constant(before.main_bpm(current.duration), before.first_beat()),
                    current.info.grid_unsure,
                ),
                // The mode is kept for the next analysis.
                None => {
                    let t = Arc::new(t);
                    l[deck] = Some(t.clone());
                    return Some(t);
                }
            };
            if !before.is_empty() && grid != before {
                let mut undo = UNDO.lock().unwrap();
                let history = &mut undo[deck];
                history.retain(|(id, _)| *id == current.id);
                history.push((current.id, before));
                if history.len() > UNDO_DEPTH {
                    history.remove(0);
                }
            }
            t.set_grid(grid);
            t.info.fixed_grid = false;
            t.info.grid_analysed = true;
            t.info.grid_from = "analysis".into();
            t.info.grid_unsure = unsure;
            let t = Arc::new(t);
            l[deck] = Some(t.clone());
            return Some(t);
        }
        GridEdit::Reset => {
            let Source::File(path) = &current.source else {
                return None;
            };
            let analysed = refitted(path, &current)
                .or_else(|| cache::load(path))
                .filter(|a| !a.grid.is_empty())?;
            if current.info.grid_analysed && analysed.grid == current.grid {
                return None;
            }
            t.set_grid(analysed.grid);
            t.info.fixed_grid = false;
            t.info.grid_analysed = true;
            t.info.grid_from = "analysis".into();
            t.info.grid_unsure = analysed.grid_unsure;
            let t = Arc::new(t);
            l[deck] = Some(t.clone());
            return Some(t);
        }
        _ => {}
    }
    let mut undo = UNDO.lock().unwrap();
    let history = &mut undo[deck];
    history.retain(|(id, _)| *id == current.id);
    let grid = match edit {
        GridEdit::Undo => history.pop()?.1,
        _ => {
            let before = current.beat_grid();
            if before.is_empty() {
                return None;
            }
            let after = before.edited(edit, seconds);
            if after == before {
                return None;
            }
            // A drag moves the grid a little many times: the moves that
            // follow one another closely are one step to undo.
            let mut last_drag = LAST_DRAG.lock().unwrap();
            let dragging = matches!(edit, GridEdit::Drag(_))
                && last_drag[deck].is_some_and(|t| t.elapsed() < DRAG_PAUSE)
                && history.last().is_some_and(|(id, _)| *id == current.id);
            last_drag[deck] = matches!(edit, GridEdit::Drag(_)).then(Instant::now);
            if !dragging {
                history.push((current.id, before));
                if history.len() > UNDO_DEPTH {
                    history.remove(0);
                }
            }
            after
        }
    };
    if grid.is_empty() {
        // Cleared: no grid and no tempo, until Undo or Reset.
        t.grid = grid;
        t.bpm = 0.0;
        t.first_beat = 0.0;
    } else {
        t.set_grid(grid);
    }
    t.info.fixed_grid = true;
    t.info.grid_from = "user".into();
    t.info.grid_unsure = false;
    let t = Arc::new(t);
    l[deck] = Some(t.clone());
    Some(t)
}

/// Separates `audio` into stems with Spleeter in the background (see
/// [`separation::separate_fast`]), one track at a time, stopping if the
/// deck loads another track meanwhile.
fn separate_on_load(
    shared: &Arc<Shared>,
    deck: usize,
    generation: u64,
    audio: Arc<Audio>,
    from: usize,
) {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let shared = shared.clone();
    let spawned = std::thread::Builder::new()
        .name(format!("stems-deck-{}", deck + 1))
        .spawn(move || {
            let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
            let latest = || shared.is_latest(deck, generation);
            if !latest() {
                return;
            }
            if let Err(e) = separation::separate_fast(&audio, from, latest) {
                eprintln!("no stems on load: {e}");
            }
        });
    if let Err(e) = spawned {
        eprintln!("could not start separating stems: {e}");
    }
}

/// Decodes the stems from `source` and gives them to `audio` once they are
/// all decoded, so a deck switches to them with nothing missing (taking
/// over from stems separated on load). Stops if `keep_going` turns false.
pub(crate) fn load_stems(
    audio: &Arc<Audio>,
    source: &StemSource,
    keep_going: impl Fn() -> bool,
) -> Result<(), String> {
    // High-quality stems this deck already has, or has had filled as
    // they were separated: what is missing (if anything, after a separation
    // that fell back to the Demucs command) comes from the cache.
    let filling = audio.stems().and_then(|s| {
        if s.quality == stems::Quality::High {
            Some(s.clone())
        } else {
            s.upgrade().cloned()
        }
    });
    if filling.as_ref().is_some_and(|s| s.is_complete()) {
        return Ok(());
    }
    let stems = stems::Decode::open(source)?
        .with_original(audio.clone())
        .run(&keep_going)?;
    // Better stems take over from the ones Spleeter made on load.
    let given = match (filling, audio.stems()) {
        (Some(f), _) => {
            f.fill_missing(&stems);
            true
        }
        (None, Some(s)) => s.set_upgrade(stems),
        (None, None) => audio.set_stems(stems),
    };
    if keep_going() && !given {
        return Err("the stems don't match the track".into());
    }
    Ok(())
}

pub(crate) fn run(
    requests: Receiver<LoadRequest>,
    input: EngineInput,
    loaded: LoadedTracks,
    alerts: crate::Alerts,
) {
    let shared = Arc::new(Shared {
        input: Mutex::new(input),
        loaded,
        generation: Default::default(),
        alerts,
    });
    loop {
        shared.collect();
        // Short enough that an ejected deck empties on screen promptly.
        let req = match requests.recv_timeout(Duration::from_millis(50)) {
            Ok(r) => r,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        let generation = shared.generation[req.deck].fetch_add(1, Ordering::AcqRel) + 1;
        let shared = shared.clone();
        let loading = Loading::start();
        // One thread per load, so loading one deck never waits for another.
        let spawned = std::thread::Builder::new()
            .name(format!("load-deck-{}", req.deck + 1))
            .spawn(move || {
                let _loading = loading;
                // Not on the deck after all (an error, a newer load, even a
                // panic): the deck stops showing it as on its way.
                struct Answer<'a>(usize, &'a Track);
                impl Drop for Answer<'_> {
                    fn drop(&mut self) {
                        answered(self.0, self.1);
                    }
                }
                let _answer = Answer(req.deck, &req.track);
                let result = load(&shared, req.deck, generation, &req.track);
                if let Err(e) = result {
                    eprintln!("could not load track: {e}");
                    let name = if req.track.title.is_empty() {
                        "The track".to_string()
                    } else {
                        format!("“{}”", req.track.title)
                    };
                    crate::alert(
                        &shared.alerts,
                        format!("{name} couldn't be loaded on deck {}: {e}", req.deck + 1),
                    );
                }
            });
        if let Err(e) = spawned {
            eprintln!("could not start loading a track: {e}");
        }
    }
}

/// Loads `base` on `deck`: on the deck as soon as the file is open, then
/// decoded and analysed, with the UI and engine kept up to date.
fn load(shared: &Arc<Shared>, deck: usize, generation: u64, base: &Track) -> Result<(), String> {
    let latest = || shared.is_latest(deck, generation);
    let path = match &base.source {
        Source::File(p) => Some(p.as_path()),
        // A stream has no file: nothing is cached, separated to disk or
        // looked up beside it.
        Source::Synth { .. } | Source::Stream { .. } => None,
    };
    let cached = path.and_then(cache::load);
    let detected = key_is_detected(base);
    // A key found by another detector is found again once the audio is in.
    let detector = key::detector();
    let redetect = detected && cached.as_ref().is_some_and(|c| c.key_detector != detector);
    let mut decoder = None;
    let audio = match (&base.source, path) {
        (Source::Synth { seed }, _) => Arc::new(synth::render(base, *seed)),
        (Source::Stream { service, id }, _) => crate::streams::decode(service, id)?,
        (_, Some(path)) => {
            let d = Decoder::open(path)?;
            if d.length_known() {
                let audio = d.audio().clone();
                decoder = Some(d);
                audio
            } else {
                // Without a length the overview can't be laid out; decode first.
                d.run(|_| latest())?
            }
        }
        (Source::File(_), None) => unreachable!(),
    };

    // A cached loudness levels the track from the moment it is loaded.
    if let Some(l) = cached.as_ref().and_then(|c| c.loudness) {
        audio.set_loudness(l);
    }
    let mut analyser = cached
        .is_none()
        .then(|| Analyser::new(audio.sample_rate, audio.len()));
    let waveform = match &cached {
        Some(c) => c.waveform.clone(),
        None => analyser.as_ref().unwrap().waveform(),
    };
    let mut first = Track {
        key: match cached.as_ref().and_then(|c| c.key) {
            Some(k) if detected && !redetect => k.camelot(),
            _ => base.key.clone(),
        },
        duration: audio.duration(),
        waveform: Arc::new(waveform),
        audio: Some(audio.clone()),
        ..base.clone()
    };
    match &cached {
        Some(c) => with_grid(&mut first, base, c),
        // Unknown until analysed; the beat grid starts at zero meanwhile.
        None if !base.info.fixed_grid
            && matches!(base.source, Source::File(_) | Source::Stream { .. }) =>
        {
            first.first_beat = 0.0
        }
        None => {}
    }
    let first = Arc::new(first);
    if !shared.put_on_deck(deck, generation, first.clone()) {
        return Ok(());
    }
    let started = Instant::now();
    if let Some(waited) = answered(deck, base) {
        if waited > PLAYABLE_BUDGET {
            eprintln!(
                "slow load: {} on deck {} after {} ms (budget {} ms)",
                load_name(base),
                deck + 1,
                waited.as_millis(),
                PLAYABLE_BUDGET.as_millis()
            );
        }
    }

    let cached_analysis = cached.is_some();
    // Album art is looked up alongside decoding, so neither waits for the other.
    let cover: OnceLock<Arc<Cover>> = OnceLock::new();
    let with_cover = |t: Track| match cover.get() {
        Some(c) => Track {
            cover: Some(c.clone()),
            ..t
        },
        None => t,
    };
    let analysis = std::thread::scope(|scope| -> Result<Analysis, String> {
        if let Some(source) = path.and_then(stems::find) {
            if let StemSource::Files(files) = &source {
                // Used now, so the cache limit keeps them longest.
                if let Some(dir) = files.first().and_then(|f| f.parent()) {
                    cache::touch_stems(dir);
                }
            }
            let audio = audio.clone();
            scope.spawn(move || {
                if let Err(e) = load_stems(&audio, &source, latest) {
                    eprintln!("could not load stems: {e}");
                }
            });
        }
        if let Some(path) = path {
            scope.spawn(|| {
                if let Some(c) = cover::find(path, &base.album) {
                    let c = cover.get_or_init(|| Arc::new(c));
                    shared.modify(deck, &first, |t| t.cover = Some(c.clone()));
                }
            });
        }

        // Feeds the analyser the chunks decoded since it last ran, and now
        // and then shows the UI the waveform so far.
        let mut fed = 0;
        let mut last_update = Instant::now();
        let mut feed = |audio: &Audio, analyser: &mut Option<Analyser>| {
            let Some(a) = analyser.as_mut() else { return };
            for chunk in audio.decoded_chunks().skip(fed) {
                a.feed(chunk);
                fed += 1;
            }
            if last_update.elapsed() >= WAVEFORM_UPDATE {
                last_update = Instant::now();
                let partial = Arc::new(with_cover(Track {
                    waveform: Arc::new(a.waveform()),
                    ..(*first).clone()
                }));
                shared.update(deck, &partial);
            }
        };
        if let Some(d) = decoder {
            d.run(|audio| {
                feed(audio, &mut analyser);
                latest()
            })?;
        }
        // A file without stems is separated now, from the cue point.
        if separation::on_load() && path.is_some_and(|p| stems::find(p).is_none()) {
            let from = (first.first_beat.max(0.0) * audio.sample_rate as f64) as usize;
            separate_on_load(shared, deck, generation, audio.clone(), from);
        }
        if let Some(a) = analyser.as_mut() {
            // The last, partial chunk only appears once decoding is done.
            for chunk in audio.decoded_chunks().skip(fed) {
                a.feed(chunk);
            }
        }
        Ok(match (cached, analyser) {
            (Some(mut c), _) => {
                let detailed = cache::restore_waveform_detail(&mut c.waveform, &audio, latest);
                if redetect && latest() {
                    c.key = detect_key(&audio, detector).or(c.key);
                    c.key_detector = detector;
                }
                if let Some(path) = path.filter(|_| {
                    latest() && (redetect || (detailed && !cache::compact_analysis_enabled()))
                }) {
                    cache::store(path, &c);
                }
                c
            }
            (None, Some(a)) => {
                let analysis = a.finish(analysis_hint(base));
                if let Some(path) = path {
                    cache::store(path, &analysis);
                }
                analysis
            }
            (None, None) => unreachable!("an analyser runs whenever nothing is cached"),
        })
    })?;
    if let Some(l) = analysis.loudness {
        audio.set_loudness(l);
    }
    if !latest() {
        return Ok(());
    }
    // Beats kept from an analysis in another grid mode are fitted again,
    // and an analysed grid from the library gives way to that.
    let mut analysis = analysis;
    let mut refit_base = None;
    if let Some(path) = path {
        let hint = analysis_hint(base);
        if analysis.grid_mode != hint.mode
            && grid_replaceable(base)
            && beatthis::refit(&mut analysis, audio.duration(), hint).is_ok()
        {
            cache::store(path, &analysis);
            refit_base = Some(Track {
                info: LibraryInfo {
                    fixed_grid: false,
                    ..base.info.clone()
                },
                ..base.clone()
            });
        }
    }
    let base = refit_base.as_ref().unwrap_or(base);
    // Beat This! takes a few seconds more: the deck plays on the DSP grid
    // meanwhile, then takes the grid fitted to its beats.
    let refine = beatthis::wanted(&analysis) && grid_replaceable(base) && path.is_some();
    let mut later = refine.then(|| analysis.clone());
    let done = Arc::new(with_cover(analysed(
        base,
        audio.clone(),
        analysis,
        detected,
    )));
    if shared.update(deck, &done) {
        shared.send(Command::Analysed {
            deck,
            track: done.clone(),
        });
        eprintln!(
            "load: {} on deck {}, {} in {} ms",
            load_name(base),
            deck + 1,
            if cached_analysis {
                "cached analysis"
            } else {
                "analysed"
            },
            started.elapsed().as_millis()
        );
    }
    // Analysed before the key over time was kept: found now, once the deck
    // is ready, as it takes a second or more over a whole track.
    let done = match path {
        Some(path) if done.waveform.keys.steps.is_empty() && latest() => {
            let keys = crate::analysis::key_timeline(&audio);
            let mut t = (*done).clone();
            Arc::make_mut(&mut t.waveform).keys = keys.clone();
            if let Some(mut c) = cache::load(path) {
                c.waveform.keys = keys.clone();
                cache::store(path, &c);
            }
            if let Some(a) = later.as_mut() {
                a.waveform.keys = keys;
            }
            key_changes::apply(&mut t, detected);
            let t = Arc::new(t);
            if shared.update(deck, &t) {
                shared.send(Command::Analysed {
                    deck,
                    track: t.clone(),
                });
            }
            t
        }
        _ => done,
    };
    if let (Some(analysis), Some(path)) = (later.as_mut(), path) {
        if let Err(e) = beatthis::refine(analysis, &audio, analysis_hint(base)) {
            eprintln!("no beats from Beat This!: {e}");
            return Ok(());
        }
        cache::store(path, analysis);
        if !latest() {
            return Ok(());
        }
        // An earlier analysis's grid from the library gives way too, and
        // the track comes back as analysed (not edited) so the library
        // takes the new grid.
        let mut t = (*done).clone();
        t.info.fixed_grid = false;
        let unfixed = Track {
            info: LibraryInfo {
                fixed_grid: false,
                ..base.info.clone()
            },
            ..base.clone()
        };
        with_grid(&mut t, &unfixed, analysis);
        key_changes::apply(&mut t, detected);
        let t = Arc::new(t);
        if shared.update(deck, &t) {
            shared.send(Command::Analysed { deck, track: t });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode::tests::write_wav;
    use crate::engine::Engine;
    use crate::key::Key;
    use opendj_control::ControlRegistry;
    use std::sync::mpsc;

    #[test]
    fn a_locked_grid_takes_no_edits_but_unlocking() {
        let loaded: LoadedTracks = Default::default();
        let mut t = (*synth::sample_library()[0]).clone();
        t.set_grid(BeatGrid::constant(124.0, 0.2));
        t.audio = Some(Arc::new(Audio::from_frames(44_100, vec![[0.0; 2]; 44_100])));
        let t = Arc::new(t);
        loaded.write().unwrap()[0] = Some(t.clone());
        let locked = edit_grid(&loaded, 0, &t, GridEdit::Lock(true), 0.0).unwrap();
        assert!(locked.info.grid_locked);
        assert!(edit_grid(&loaded, 0, &locked, GridEdit::Shift(0.01), 0.0).is_none());
        assert!(edit_grid(&loaded, 0, &locked, GridEdit::Lock(true), 0.0).is_none());
        let open = edit_grid(&loaded, 0, &locked, GridEdit::Lock(false), 0.0).unwrap();
        let moved = edit_grid(&loaded, 0, &open, GridEdit::Shift(0.01), 0.0).unwrap();
        assert!((moved.first_beat - 0.21).abs() < 1e-9);
        assert_eq!(moved.info.grid_from, "user");
    }

    #[test]
    fn a_drag_is_one_undo_step() {
        // Deck 4: the undo history is shared with the other tests.
        let deck = NUM_DECKS - 1;
        let loaded: LoadedTracks = Default::default();
        let mut t = (*synth::sample_library()[0]).clone();
        t.set_grid(BeatGrid::constant(124.0, 0.2));
        t.audio = Some(Arc::new(Audio::from_frames(44_100, vec![[0.0; 2]; 44_100])));
        let mut t = Arc::new(t);
        loaded.write().unwrap()[deck] = Some(t.clone());
        for _ in 0..3 {
            t = edit_grid(&loaded, deck, &t, GridEdit::Drag(0.01), 0.0).unwrap();
        }
        assert!((t.first_beat - 0.23).abs() < 1e-9);
        let back = edit_grid(&loaded, deck, &t, GridEdit::Undo, 0.0).unwrap();
        assert!((back.first_beat - 0.2).abs() < 1e-9);
    }

    #[test]
    fn a_grid_mode_refits_from_the_cached_beats() {
        // Deck 2: the undo history is shared with the other tests.
        let deck = 1;
        let dir = std::env::temp_dir().join(format!("opendj-modes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("drums.wav");
        std::fs::write(&file, b"live drums").unwrap();
        // A drummer between 116 and 124 BPM, every 16 bars.
        let mut beats = vec![0.2];
        for k in 1..512 {
            let bpm = 120.0 + 4.0 * (k as f64 * std::f64::consts::TAU / 64.0).sin();
            beats.push(beats[k - 1] + 60.0 / bpm);
        }
        let mut a = analyse(&synth::render_with(120.0, 0.1, 10.0, 1), None);
        a.downbeats = beats.iter().step_by(4).copied().collect();
        a.beats = beats;
        a.neural_beats = true;
        beatthis::refit(&mut a, 260.0, None).unwrap();
        assert_eq!(a.grid_mode, GridMode::Auto);
        cache::store(&file, &a);

        let loaded: LoadedTracks = Default::default();
        let mut t = (*synth::sample_library()[0]).clone();
        t.source = Source::File(file.clone());
        t.duration = 260.0;
        t.set_grid(a.grid.clone());
        t.info.fixed_grid = true;
        t.info.grid_analysed = true;
        t.audio = Some(Arc::new(Audio::from_frames(44_100, vec![[0.0; 2]; 44_100])));
        let t = Arc::new(t);
        loaded.write().unwrap()[deck] = Some(t.clone());

        let fixed = edit_grid(&loaded, deck, &t, GridEdit::Mode(GridMode::Fixed), 0.0).unwrap();
        assert!(!fixed.beat_grid().is_dynamic());
        assert_eq!(fixed.info.grid_mode, Some(GridMode::Fixed));
        assert_eq!(fixed.info.grid_from, "analysis");
        assert!(!fixed.info.fixed_grid, "the library takes it as analysed");
        let flexible = edit_grid(
            &loaded,
            deck,
            &fixed,
            GridEdit::Mode(GridMode::Flexible),
            0.0,
        )
        .unwrap();
        assert!(flexible.beat_grid().markers().len() > a.grid.markers().len());
        assert_eq!(cache::load(&file).unwrap().grid_mode, GridMode::Flexible);
        let back = edit_grid(&loaded, deck, &flexible, GridEdit::Undo, 0.0).unwrap();
        assert!(
            !back.beat_grid().is_dynamic(),
            "undo goes back to Fixed's grid"
        );

        // A locked grid keeps its mode and grid.
        let locked = edit_grid(&loaded, deck, &back, GridEdit::Lock(true), 0.0).unwrap();
        assert!(edit_grid(&loaded, deck, &locked, GridEdit::Mode(GridMode::Auto), 0.0).is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn only_analysed_or_missing_grids_give_way() {
        let mut t = (*synth::sample_library()[0]).clone();
        t.info.fixed_grid = false;
        assert!(grid_replaceable(&t));
        t.info.fixed_grid = true;
        assert!(!grid_replaceable(&t), "edited or imported");
        t.info.grid_analysed = true;
        assert!(grid_replaceable(&t), "from an earlier analysis");
        t.info.grid_locked = true;
        assert!(!grid_replaceable(&t), "locked");
    }

    /// Runs the engine like an audio callback until `done` holds.
    fn run_until(engine: &mut Engine, mut done: impl FnMut() -> bool) {
        let mut buf = vec![0.0f32; 512 * 2];
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed() < Duration::from_secs(60), "timed out");
            engine.process(&mut buf, 2);
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn keys_from_tags_stay_and_detected_keys_follow_the_analysis() {
        let audio = Arc::new(synth::render_with(124.0, 0.25, 4.0, 3));
        let analysis = || Analysis {
            key: Key::parse("8A"),
            ..analyse(&audio, None)
        };
        let mut t = Track {
            key: "3B".into(),
            source: Source::File("/nowhere/track.mp3".into()),
            ..(*synth::sample_library()[0]).clone()
        };
        t.info.key_detected = Some(false);
        assert!(!key_is_detected(&t));
        let kept = analysed(&t, audio.clone(), analysis(), false);
        assert_eq!(
            (kept.key.as_str(), kept.info.key_detected),
            ("3B", Some(false))
        );

        t.info.key_detected = Some(true);
        assert!(key_is_detected(&t));
        let found = analysed(&t, audio.clone(), analysis(), true);
        assert_eq!(
            (found.key.as_str(), found.info.key_detected),
            ("8A", Some(true))
        );

        // Not recorded, and the file has no key tag: analysis found it.
        t.info.key_detected = None;
        assert!(key_is_detected(&t));
    }

    #[test]
    fn plays_before_analysis_then_reloads_from_cache() {
        let dir = std::env::temp_dir().join(format!("opendj-loader-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("beats.wav");
        let audio = synth::render_with(124.0, 0.25, 40.0, 9);
        let samples: Vec<i16> = audio
            .decoded_chunks()
            .flatten()
            .flat_map(|f| f.map(|v| (v * 32_000.0) as i16))
            .collect();
        write_wav(&path, audio.sample_rate, 2, &samples);
        let track = Arc::new(Track {
            bpm: 0.0,
            first_beat: 0.0,
            source: Source::File(path),
            ..(*synth::sample_library()[0]).clone()
        });

        let reg = ControlRegistry::new();
        let (mut engine, input) = Engine::new(&reg, 48_000.0);
        let loaded: LoadedTracks = Default::default();
        let (requests, rx) = mpsc::channel();
        {
            let loaded = loaded.clone();
            std::thread::spawn(move || run(rx, input, loaded, Default::default()));
        }
        let deck = |l: &LoadedTracks| l.read().unwrap()[0].clone();
        let bpm = reg.get("[Channel1]", "bpm").unwrap();

        // On the deck straight away, tempo unknown; then analysed.
        requests
            .send(LoadRequest {
                deck: 0,
                track: track.clone(),
            })
            .unwrap();
        let mut first = None;
        run_until(&mut engine, || {
            first = first.take().or_else(|| deck(&loaded));
            first.is_some()
        });
        assert_eq!(first.unwrap().bpm, 0.0);
        run_until(&mut engine, || (bpm.get() - 124.0).abs() < 0.05);
        let analysed = deck(&loaded).unwrap();
        assert!((analysed.first_beat - 0.25).abs() < 0.02);
        assert!(analysed.audio.as_ref().unwrap().is_complete());
        let cue = reg.get("[Channel1]", "cue_point").unwrap();
        assert_eq!(cue.get(), analysed.first_beat);

        // Loaded again: the cached tempo and waveform come with it.
        requests.send(LoadRequest { deck: 0, track }).unwrap();
        run_until(&mut engine, || {
            deck(&loaded).is_some_and(|t| {
                !Arc::ptr_eq(t.audio.as_ref().unwrap(), analysed.audio.as_ref().unwrap())
            })
        });
        let again = deck(&loaded).unwrap();
        assert_eq!(again.bpm, analysed.bpm);
        assert_eq!(again.waveform.levels, analysed.waveform.levels);

        // The library's mini waveform was kept with the analysis, and is
        // made again from it when its file is gone.
        let Source::File(path) = &again.source else {
            unreachable!()
        };
        let overview = cache::overview(path).unwrap();
        assert_eq!(overview, analysed.waveform.overview(cache::OVERVIEW_SLICES));
        assert!(overview.iter().any(|s| s[0] > 100));
        std::fs::remove_dir_all(cache::test_dir().join("overviews")).unwrap();
        assert_eq!(cache::overview(path).unwrap(), overview);
        assert!(cache::test_dir().join("overviews").is_dir());

        // Analysed on request: past the cache, a grid from an earlier
        // analysis is replaced, and one the DJ edited stays.
        let mut stale = Track {
            audio: None,
            waveform: Arc::default(),
            ..(*again).clone()
        };
        stale.set_grid(BeatGrid::constant(100.0, 0.0));
        stale.info.fixed_grid = true;
        stale.info.grid_analysed = true;
        assert_eq!(analyse_file(&stale, false).unwrap().bpm, 100.0);
        let fresh = analyse_file(&stale, true).unwrap();
        assert!((fresh.bpm - 124.0).abs() < 0.05, "{}", fresh.bpm);
        assert!(fresh.waveform.is_empty() && fresh.audio.is_none());
        stale.info.grid_analysed = false;
        assert_eq!(analyse_file(&stale, true).unwrap().bpm, 100.0);
        // The library's tempo holds analysis to it only when it didn't come
        // from an earlier analysis, which may have got it wrong.
        assert_eq!(tempo_hint(&stale), Some(100.0));
        stale.info.grid_analysed = true;
        assert_eq!(tempo_hint(&stale), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_track_asked_for_shows_at_once_and_is_playable_within_budget() {
        // Deck 4: ASKED is shared with the other tests.
        let n = 3;
        let dir = std::env::temp_dir().join(format!("opendj-asked-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("asked.wav");
        let audio = synth::render_with(124.0, 0.25, 20.0, 5);
        let samples: Vec<i16> = audio
            .decoded_chunks()
            .flatten()
            .flat_map(|f| f.map(|v| (v * 32_000.0) as i16))
            .collect();
        write_wav(&path, audio.sample_rate, 2, &samples);
        let track = Arc::new(Track {
            title: "Asked".into(),
            source: Source::File(path),
            ..(*synth::sample_library()[0]).clone()
        });

        // Shown before anything is read from the file.
        ask(n, &track);
        assert!(asked(n).is_some_and(|t| Arc::ptr_eq(&t, &track)));

        let reg = ControlRegistry::new();
        let (mut engine, input) = Engine::new(&reg, 48_000.0);
        let loaded: LoadedTracks = Default::default();
        let (requests, rx) = mpsc::channel();
        {
            let loaded = loaded.clone();
            std::thread::spawn(move || run(rx, input, loaded, Default::default()));
        }
        let start = Instant::now();
        requests
            .send(LoadRequest {
                deck: n,
                track: track.clone(),
            })
            .unwrap();
        run_until(&mut engine, || loaded.read().unwrap()[n].is_some());
        let took = start.elapsed();
        assert!(asked(n).is_none(), "on the deck, so no longer waiting");
        // Debug builds decode many times slower than the app's.
        let budget = if cfg!(debug_assertions) {
            PLAYABLE_BUDGET * 10
        } else {
            PLAYABLE_BUDGET
        };
        assert!(took < budget, "playable after {took:?}");

        // A load that fails stops waiting too, but never for a newer track.
        let missing = Arc::new(Track {
            source: Source::File(dir.join("gone.wav")),
            ..(*track).clone()
        });
        let newer = Arc::new((*track).clone());
        ask(n, &missing);
        ask(n, &newer);
        assert_eq!(answered(n, &missing), None);
        assert!(asked(n).is_some_and(|t| Arc::ptr_eq(&t, &newer)));
        assert!(answered(n, &newer).is_some());
        assert!(asked(n).is_none());
        std::fs::remove_dir_all(&dir).ok();
    }
}
