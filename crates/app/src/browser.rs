//! The browser: folder tree, track list and Automix / Sidelist panel.
//!
//! The collection is the saved library (see `opendj_library`): the scanned
//! music folder, or the built-in sample
//! library when there is none. The DJ's lists and folders, ratings,
//! colors and play history are kept in the library database. With the Spotify source
//! the tree lists the user's Spotify playlists, and their tracks play when the
//! collection has them (see [`crate::spotify`]).

use std::cell::{OnceCell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;

use opendj_control::{ControlHandle, ControlRegistry};
use opendj_engine::key::{self, Key};
use opendj_engine::scan::{is_audio, read_track};
use opendj_engine::{deck_group, AudioEngine, Hotcue, Track, NUM_DECKS, NUM_HOTCUES};
use opendj_library::dupes::{Case, Group};
use opendj_library::health::{Area, Check, Facts};
use opendj_library::query::{self, Context, Indexed, Query};
use opendj_library::sets::{is_crate, is_imported, CRATE_FOLDER};
use opendj_library::stages::{Folders, Stage};
use opendj_library::{Library, PlaylistKind};
use slint::{ComponentHandle, DataTransfer, Model, ModelRc, SharedString, VecModel};

use opendj_library::Wanted;
use opendj_plugins::inbox::Mode;
use opendj_plugins::{ItemKind, StoreItem, StoreQuery};

mod albums;
mod analysis;
mod buy;
mod catalog;
mod checklist;
mod cleanup;
pub(crate) mod columns;
mod cues;
mod decks;
mod favorites;
mod files_tree;
mod filters;
mod health;
mod history;
mod home;
mod inbox_albums;
mod info;
mod info_lists;
mod install;
mod keep_going;
mod library_api;
mod list_moves;
mod lists_edit;
mod lyrics;
mod matching;
mod memory_call;
mod mix_export;
mod navigation;
mod pages;
mod panels;
mod picks;
mod played;
mod playlist_files;
mod prep;
mod rail_order;
mod recordings;
mod rekordbox_xml;
mod requests;
mod rows;
mod rules;
mod sets;
mod side;
mod side_match;
mod side_notes;
mod side_tabs;
mod sidelist;
mod smart_cues;
mod smart_lists;
mod spotify_export;
mod staging;
mod stem_files;
mod store_rows;
mod stream_play;
mod streamed;
mod streams;
mod tag_chips;
mod tag_health;
mod tasks;
mod track_menu;
mod track_sources;
mod tree;
mod up_next;
mod usb;
mod views;
mod wanted;
mod youtube_chapters;

pub use filters::{with_crates, DEFAULT_PINNED};
pub use lyrics::wave::set_shown as set_wave_lyrics;
pub use smart_cues::chosen as smart_cues_chosen;
pub use wanted::TIDAL_SITE;

use crate::analysis_queue::AnalysisQueue;
use crate::art::Art;
use crate::cover_scan::CoverScan;
use crate::files::{self, Found, Place};
use crate::inbox::Inbox;
use crate::settings::show_key;
use crate::spotify::{self, open_in_browser, Event, Request, Service, StreamTrack};
use crate::stores::{self, Stores};
use crate::tree_navigation::{self, Action, Direction, Row};
use crate::waves::Waves;
use crate::{
    fmt_time, AppWindow, ColumnUi, FilesUi, Folder, HealthUi, KeyNotation, LibraryEdit, MoveTarget,
    SideRow, SidelistUi, StoreUi, StreamMatch, TrackDrag, TrackInfo, TrackRow, WantedUi,
};
use crate::{BrowserFocus, BrowserPane};

/// Sources in the rail that have a tree of their own.
const COLLECTION: i32 = 0;
/// Folders on the computer (see [`crate::files`]).
const FILES: i32 = 1;
const SPOTIFY: i32 = 2;
const TIDAL: i32 = 3;
const APPLE_MUSIC: i32 = 4;
const SOUNDCLOUD: i32 = 8;
const MIXCLOUD: i32 = 11;
/// Bandcamp in the rail, with the other stores in its tree.
const STORES: i32 = 5;
/// The albums folder and the mixed sets folder (see [`albums`]); drawn
/// in the rail after Files.
const ALBUMS: i32 = 9;
const MIXED_SETS: i32 = 10;
/// The Groove Box, instrument plugins and inputs (see [`crate::instruments`]).
const INSTRUMENTS: i32 = 12;

/// Whether `source` shows store results.
/// A key's number on the Camelot wheel (1 to 12), which picks its colour
/// in the track lists; 0 for no key or one that doesn't parse.
fn key_wheel(key: &str) -> i32 {
    Key::parse(key).map_or(0, |k| i32::from(k.camelot_number()))
}

fn is_stores(source: i32) -> bool {
    source == STORES
}

/// Matches the DJ set by hand for a service's tracks, by
/// [`StreamTrack::match_key`]: the collection track's id, or None.
type Manual = HashMap<String, Option<usize>>;

#[derive(Clone)]
enum Contents {
    All,
    /// Track ids in playlist order.
    List(Vec<usize>),
    /// A smart list: the tracks a search finds (see `opendj_library::query`).
    Query(String),
    /// Tracks tagged with this word (a hashtag).
    Label(String),
    /// A folder shows everything in the lists below it.
    Folder,
    /// A streaming service's playlist, by its key.
    Stream(String),
    /// One of the DJ's lists (or a history session) in the library database.
    Playlist(i64),
    /// A day of history: its sessions' tracks one after another, the
    /// sessions oldest first.
    HistoryDay(Vec<i64>),
    /// Search results from every store but Bandcamp.
    OtherStores,
    /// Search results from one store, by its index in `Stores`, or all.
    Store(Option<usize>),
    /// Tracks the DJ went to buy that haven't arrived yet.
    Wanted,
    /// A folder on the computer, in the Files source: its audio files.
    Dir(PathBuf),
    /// The collection's tracks in a folder and below it, in the Albums
    /// and Mixed Sets sources.
    Under(PathBuf),
    /// An artist's albums in the Albums source: the tracks right in each
    /// of these album folders, album after album.
    Albums(Vec<PathBuf>),
    /// An album downloaded into the Inbox, by its folder (see
    /// `inbox_albums`).
    InboxAlbum(PathBuf),
    /// The tracks at a stage (see [`opendj_library::stages`]).
    Stage(Stage),
    /// Library Health's page, or the tracks one of its checks finds (see
    /// [`opendj_library::health`]).
    Health(Option<Check>),
    /// The groups of copies of one case, under Library Health's
    /// Duplicates (see [`opendj_library::dupes`]).
    Dupes(Case),
    /// One of Library Health's areas: the tracks of the check (or case
    /// of copies) picked on its chips.
    Area(Area),
    /// The tracks a Library Health check was told to leave alone.
    Ignored,
    /// The tracks taken out of the collection: merged copies, quarantined
    /// and removed tracks, to bring back.
    Quarantine,
    /// Library Health's Tags page: genres and tag groups, how they're
    /// used, and merging names (see [`tag_health`]).
    Tags,
    /// Library Health's Lists page: what is wrong in the DJ's lists.
    Lists,
}

/// Whether the streaming services that are built (Spotify, TIDAL) can be
/// browsed.
/// The others in the rail say "Coming soon".
pub const STREAMING_ENABLED: bool = true;

/// Whether the stores (Bandcamp, the other stores) and the purchase inbox
/// can be used. While false, their source says "Coming soon".
pub const STORES_ENABLED: bool = false;

/// How many collection tracks the match menu offers.
const MATCH_CANDIDATES: usize = 8;

/// The sources in the rail, in order, as saved when hidden. The rail's
/// `names` (library_rail.slint) and `source-names` (library.slint) must list
/// the same.
pub const SOURCE_NAMES: [&str; 13] = [
    "Library",
    "Files",
    "Spotify",
    "TIDAL",
    "Apple Music",
    "Bandcamp",
    "Beatport",
    "OneLibrary",
    "SoundCloud",
    "Albums",
    "Recordings",
    "Mixcloud",
    "Jam",
];

/// The rail sources openDJ Lite has: the DJ's own files, nothing that
/// needs an account, a store or another app's library.
const LITE_SOURCES: [&str; 4] = ["Library", "Files", "Albums", "Recordings"];

/// Every source in the rail: the built-in ones, then add-ons' own (see
/// [`crate::sources`]).
/// The name Library Health's rail button is hidden under, beside the
/// hidden sources' names.
const HEALTH_RAIL_NAME: &str = "Library Health";

pub(crate) fn all_source_names() -> Vec<String> {
    SOURCE_NAMES
        .iter()
        .map(|n| n.to_string())
        .chain(
            crate::sources::source_plugins()
                .into_iter()
                .map(|(_, info)| info.name.to_string()),
        )
        .collect()
}

/// The rail sources hidden on a fresh install: the streaming services not
/// signed in, the stores (v0.6), OneLibrary, and add-on sources that still
/// need setting up. Settings › Sources switches any of them on.
fn default_hidden_sources() -> Vec<String> {
    let mut hidden: Vec<String> = ["Bandcamp", "Beatport", "OneLibrary"]
        .iter()
        .map(|n| n.to_string())
        .collect();
    for &(_, name, id) in STREAMS.iter() {
        let signed_in = crate::spotify::Saved::load(&format!("{id}.json"))
            .is_some_and(|s| !s.refresh_token.is_empty());
        if !signed_in && id != "spotify" {
            hidden.push(name.to_string());
        }
    }
    for (plugin, info) in crate::sources::source_plugins() {
        let config = crate::settings::plugin_config(plugin.manifest().id);
        if crate::sources::needs_setup(&plugin.settings(), &config) {
            hidden.push(info.name.to_string());
        }
    }
    hidden
}

/// A source's tree while another source is shown.
/// What the track menu's undo line takes back.
struct Undo {
    /// The batch of stage changes and file moves in the library.
    batch: Option<i64>,
    /// What the line says.
    text: String,
    /// Tracks to bring back into the library: merged copies.
    restore: Vec<usize>,
    /// The batch of changes to tags to take back (see
    /// [`opendj_library::cleanup`]).
    changes: Option<i64>,
    /// Missing tracks that were found elsewhere, by id, with the place
    /// they pointed at before.
    relinked: Vec<(usize, PathBuf)>,
    /// Lists as they were before tracks were added, moved or taken out:
    /// each list's track ids, `None` for the Sidelist's scratch pad.
    lists: Vec<(Option<i64>, Vec<usize>)>,
}

struct Parked {
    nodes: Vec<Node>,
    current: usize,
    /// Its sort column and direction.
    sort: (i32, bool),
}

/// What the stores have found for the current search.
struct StoreState {
    stores: Stores,
    /// The search the answers are for; older answers are dropped.
    generation: u64,
    query: String,
    /// Each store's answer: results, why there are none, and a link to its
    /// own search page.
    answers: Vec<Option<Answer>>,
    wanted: Vec<Wanted>,
    /// What each row of the list is, while the stores are shown.
    rows: Vec<StoreRow>,
    /// The last download started or failed.
    download: String,
}

/// A store's results, why there are none, and a link to its own search.
type Answer = (Vec<StoreItem>, Option<String>, Option<String>);

#[derive(Clone)]
enum StoreRow {
    Item(usize, StoreItem),
    /// A store's own search page.
    Link(usize, String),
    Wanted(Wanted),
    /// A track taken out of the collection, on the Quarantine page.
    Removed(opendj_library::health::Removed),
}

#[derive(Clone)]
struct Node {
    name: String,
    depth: i32,
    kind: i32,
    contents: Contents,
    expanded: bool,
    /// The DJ's own list or folder in the library database.
    playlist: Option<i64>,
    /// Shown on the history tab rather than the library tab.
    history: bool,
    /// A folder in Files whose subfolders haven't been read yet.
    lazy: bool,
    /// Drawn with a line above it, setting it apart from what's before.
    separator: bool,
    /// A crate's color, an index into `COLOR_NAMES`, and its icon, an
    /// index into `LIST_ICONS` (0 the crate's own).
    color: Option<usize>,
    icon: usize,
    /// What the list's header calls it, when not its name (a history day
    /// or set in full).
    title: Option<String>,
    /// How many tracks it holds, shown after its name.
    count: Option<usize>,
    /// Shown dimmed: a history set of a single song.
    dim: bool,
    /// Brought in by another app's import, or inside such a folder: shown
    /// under Imported and read-only, since the next import replaces it.
    locked: bool,
    /// The top folder of an import, with the importer's id: its menu
    /// offers to make its lists the DJ's own.
    import_root: Option<String>,
}

impl Node {
    fn new(name: impl Into<String>, depth: i32, kind: i32, contents: Contents) -> Self {
        Node {
            name: name.into(),
            depth,
            kind,
            contents,
            expanded: true,
            playlist: None,
            history: false,
            lazy: false,
            separator: false,
            color: None,
            icon: 0,
            title: None,
            count: None,
            dim: false,
            locked: false,
            import_root: None,
        }
    }

    /// A folder in Files, closed until it's opened.
    fn dir(name: impl Into<String>, path: PathBuf, depth: i32, kind: i32) -> Self {
        Node {
            expanded: false,
            lazy: true,
            ..Node::new(name, depth, kind, Contents::Dir(path))
        }
    }

    fn path(&self) -> Option<&Path> {
        match &self.contents {
            Contents::Dir(p) => Some(p),
            _ => None,
        }
    }
}

/// Reads a Files folder's subfolders into the tree below it and opens it.
fn open_dir(nodes: &mut Vec<Node>, i: usize) {
    if nodes[i].lazy {
        let depth = nodes[i].depth + 1;
        let children: Vec<Node> = nodes[i]
            .path()
            .map(files::subfolders)
            .unwrap_or_default()
            .into_iter()
            .map(|p| Node::dir(files::folder_name(&p), p, depth, KIND_FOLDER))
            .collect();
        nodes.splice(i + 1..i + 1, children);
        nodes[i].lazy = false;
    }
    nodes[i].expanded = true;
}

/// The Files tree: its starting folders, with the folders in `open` opened.
fn files_tree(open: &HashSet<PathBuf>) -> Vec<Node> {
    let mut nodes: Vec<Node> = files::roots()
        .into_iter()
        .map(|r| {
            let kind = match r.place {
                Place::Folder => KIND_FOLDER,
                Place::Drive => KIND_DRIVE,
                Place::Pinned => KIND_PINNED,
                Place::Cloud => KIND_CLOUD,
            };
            Node::dir(r.name, r.path, 0, kind)
        })
        .collect();
    let mut i = 0;
    while i < nodes.len() {
        if nodes[i].path().is_some_and(|p| open.contains(p)) {
            open_dir(&mut nodes, i);
        }
        i += 1;
    }
    nodes
}

/// Opens the Files tree down to `path` and returns its node: the deepest
/// folder on the way there that the tree shows.
fn reveal_dir(nodes: &mut Vec<Node>, path: &Path) -> Option<usize> {
    let mut at = (0..nodes.len())
        .filter(|&i| nodes[i].depth == 0)
        .filter(|&i| nodes[i].path().is_some_and(|r| path.starts_with(r)))
        .max_by_key(|&i| nodes[i].path().map_or(0, |r| r.components().count()))?;
    loop {
        if nodes[at].path() == Some(path) {
            return Some(at);
        }
        open_dir(nodes, at);
        let depth = nodes[at].depth;
        let next = nodes[at + 1..]
            .iter()
            .take_while(|n| n.depth > depth)
            .position(|n| n.depth == depth + 1 && n.path().is_some_and(|p| path.starts_with(p)));
        match next {
            Some(j) => at += 1 + j,
            None => return Some(at),
        }
    }
}

/// Files shown in the Files source that the collection doesn't have get ids
/// from here up (below the library's own ids), and stay out of the
/// collection until they're loaded or added.
const BROWSED_BASE: usize = 800_000;

/// Whether a library file has yet to be analysed: no tempo or no beat
/// grid. Its row shows a dashed line where its mini waveform will be.
fn unanalysed(t: &Track) -> bool {
    matches!(t.source, opendj_engine::Source::File(_))
        && !t.info.missing
        && (t.bpm <= 0.0 || t.grid.is_empty())
}

fn is_browsed(t: &Track) -> bool {
    (BROWSED_BASE..opendj_library::ID_BASE).contains(&t.id)
}

/// A file picked for a missing track, and the track's id.
type Located = (usize, PathBuf);

fn file_path(t: &Track) -> Option<&Path> {
    match &t.source {
        opendj_engine::Source::File(p) => Some(p),
        _ => None,
    }
}

/// A tree node for one of the DJ's smart lists.
/// A crate's row, in its color and with its icon.
fn crate_node(p: &opendj_library::Playlist, depth: i32) -> Node {
    let mut n = Node::new(p.name.clone(), depth, KIND_CRATE, Contents::Playlist(p.id));
    n.playlist = Some(p.id);
    n.color = p.color.and_then(|rgb| {
        opendj_library::query::COLOR_NAMES
            .iter()
            .position(|&(_, c)| c == rgb)
    });
    n.icon = p
        .icon
        .as_deref()
        .and_then(|name| opendj_library::LIST_ICONS.iter().position(|&i| i == name))
        .unwrap_or(0);
    n
}

fn smart_node(p: &opendj_library::Playlist, depth: i32) -> Node {
    let mut n = Node::new(
        p.name.clone(),
        depth,
        KIND_SMART,
        Contents::Query(p.query.clone().unwrap_or_default()),
    );
    n.playlist = Some(p.id);
    n
}

/// Folder kinds the tree draws (see `Folder` in library_state.slint).
const KIND_FOLDER: i32 = 1;
/// Green, in `COLOR_NAMES`: a smart list that follows the playing deck.
const GREEN: usize = 3;
const KIND_LIST: i32 = 2;
const KIND_SMART: i32 = 3;
const KIND_WANTED: i32 = 4;
const KIND_HISTORY: i32 = 5;
/// A day on the history tab, its sets under it. Its own number: 19 is
/// Play Ready.
const KIND_HISTORY_DAY: i32 = 23;
/// Bandcamp in the stores list, shown with its logo.
const KIND_BANDCAMP: i32 = 6;
/// A drive, and a folder pinned to the top, in Files.
const KIND_DRIVE: i32 = 7;
const KIND_PINNED: i32 = 8;
/// iCloud Drive, Google Drive, Dropbox and the like, in Files.
const KIND_CLOUD: i32 = 9;
/// The inbox and triage stages; the collection stage is drawn as kind 0.
const KIND_INBOX: i32 = 10;
const KIND_TRIAGE: i32 = 11;
/// Library Health, and one of its checks.
const KIND_HEALTH: i32 = 12;
/// One of Library Health's checks, drawn as a dot in its state's colour
/// (a tick when it finds nothing).
const KIND_AREA: i32 = 21;
/// A set: a folder made for one gig, drawn in lilac.
/// One of the DJ's crates, and the Crates and Playlists headings.
const KIND_CRATE: i32 = 17;
const KIND_SECTION: i32 = 18;
/// An album's folder, and a folder of mixed sets.
const KIND_ALBUM: i32 = 15;
const KIND_MIX: i32 = 16;
/// An artist in the Albums source, with their albums under them.
const KIND_ARTIST: i32 = 20;
/// Library Health's Ignored node.
const KIND_IGNORED: i32 = 22;
/// A section heading in Library Health's tree: Files, Location and so on.
const KIND_HEALTH_SECTION: i32 = 24;

/// Seconds a track must be heard in the master to count as played, for the
/// history and this session's played marks.
const PLAYED_AFTER: f64 = 30.0;

/// Watches one deck's hot cues so changes the DJ makes are saved.
#[derive(Default)]
struct CueWatch {
    /// The track on the deck, by id, and when it arrived.
    track: Option<(usize, std::time::Instant)>,
    /// The cues as last saved or loaded.
    saved: Vec<Hotcue>,
    /// Smart cues on the pads, not saved until the DJ keeps them (see
    /// `smart_cues`).
    smart: Vec<Hotcue>,
    /// The Smart Cues settings `smart` was placed with;
    /// None before they were placed or while Smart Cues are off.
    smart_for: Option<smart_cues::Placing>,
    /// Seconds played since it was loaded, and whether that was recorded.
    played: f64,
    recorded: bool,
}

pub struct Browser {
    app: slint::Weak<AppWindow>,
    /// Sites whose tracks an add-on source plays (see
    /// [`crate::sources::Sources::playing_sites`]): a streamed track from
    /// one loads onto a deck through it instead of opening its page.
    pub play_sites: Vec<&'static str>,
    /// Streamed tracks to fetch that way, for the frame loop.
    stream_plays: Vec<crate::sources::StreamPlay>,
    /// What each deck is fetching to load (see [`stream_play`]).
    fetches: [Option<stream_play::DeckFetch>; NUM_DECKS],
    /// Streamed tracks downloading, by link, as their rows show them.
    row_fetches: stream_play::RowFetches,
    /// What a catalog search listed in place of the playlist: every track
    /// it found (its [`spotify::SEARCH`] key), or an artist's or album's
    /// tracks ("artist:<id>", "album:<id>"). Empty for the playlist.
    stream_search: String,
    catalog: catalog::CatalogState,
    library: Vec<Arc<Track>>,
    nodes: Vec<Node>,
    /// Indices into `nodes` of the rows currently shown in the tree.
    visible_nodes: Vec<usize>,
    current_node: usize,
    search: String,
    sort_column: i32,
    ascending: bool,
    /// Indices into `library` shown in the list, in display order; `None`
    /// for a Spotify track the collection doesn't have.
    rows: Vec<Option<usize>>,
    /// For each row of a Spotify playlist, where its track is in the
    /// playlist; of an imported list, which of its streamed tracks it is.
    stream_rows: Vec<Option<usize>>,
    /// Streamed tracks standing in the imported list shown.
    placed: streamed::Placeholders,
    /// What the match menu offers, by index into the library.
    match_candidates: Vec<usize>,
    /// Ids (not indices) of the tracks on each deck.
    loaded: [Option<usize>; NUM_DECKS],
    /// Prep's Play Ready, next track waiting for the deck to lock the
    /// finished track's grid: that track's id, the library index of the
    /// track to load next, and when it was asked for.
    prep_pending: Option<(usize, Option<usize>, std::time::Instant)>,
    /// While the Prep layout shows: what the Stage chip was set to before
    /// it showed In Prep, to give back when Prep closes.
    prep_stash: Option<(Vec<String>, bool)>,
    /// The decks the layout shows: 4 in 4-Deck, else 2. "Load on a free
    /// deck" picks among these.
    decks_shown: usize,
    side: [Vec<usize>; 12],
    /// The DJ's lists picked with shift- or ⌘-click in the tree, to move
    /// together.
    list_picks: Vec<i64>,
    /// The Automix list before the last Order pick, for Undo.
    automix_before_order: Option<Vec<usize>>,
    shown_side_tab: usize,
    /// The Linked tab: the track selected in the list (an index into
    /// `library`) and what it shows, tracks linked to it and then those
    /// played next to it in the history. `None` marks a section heading.
    linked_to: Option<usize>,
    linked: Vec<Option<usize>>,
    /// How many of `linked`'s rows (heading included) are linked tracks.
    link_rows: usize,
    /// The Match tab: whether it follows the selected track instead of the
    /// deck, the track it shows, and its last "Mixes well" list.
    match_selection: bool,
    match_subject: Option<usize>,
    match_cache: Option<(side_match::MatchStamp, Vec<usize>)>,
    /// The Requests tab's list.
    requests: requests::Requests,
    engine: Rc<AudioEngine>,
    play: [ControlHandle; NUM_DECKS],
    /// The key each deck plays in, with its shift.
    deck_key: [ControlHandle; NUM_DECKS],
    /// Each deck's `beats_mode`: a grid mode picked for a track on a deck
    /// goes through the deck, which fits its grid again.
    deck_grid_mode: [ControlHandle; NUM_DECKS],
    /// How far, in semitones, tracks are shifted to match keys on load.
    key_match_range: ControlHandle,
    /// The key mixing rule and the reach of the key marks the rows were
    /// made with.
    key_rules: (key::Mixing, i32),
    lib: LibraryControls,
    /// Moving the selection with a controller goes through folders instead of tracks.
    folders_focused: bool,
    /// The browser focus request last seen: when it moves, the DJ is
    /// back in the library, so controllers following the focus browse it.
    focus_request: i32,
    /// The item text last given to controller screens.
    browse_item: String,
    /// The rail entry the knob or ↑ ↓ moved to (-1 Library Health), and
    /// when: it opens once the moves stop (see `navigation::RAIL_SETTLE`).
    rail_pending: Option<(i32, std::time::Instant)>,
    /// Tracks loaded with LoadSelectedTrackAndPlay, to start once they arrive.
    play_when_loaded: [Option<usize>; NUM_DECKS],
    /// The streaming services, in the order of [`STREAMS`].
    streams: Vec<Stream>,
    store: StoreState,
    inbox: Inbox,
    /// The Buy sheet, while open.
    buy: Option<buy::BuyState>,
    /// Tracks arrived from the inbox while another source was shown, so
    /// the collection's tree (its Inbox list) needs reading again.
    collection_stale: bool,
    /// The source whose tree is in `nodes`: the collection, Spotify or the stores.
    tree: i32,
    /// The other sources' trees, selections and sort orders while not shown.
    parked: HashMap<i32, Parked>,
    /// Where each list was left, the list shown now, and the place a list
    /// just picked goes back to once its tracks are in.
    views: HashMap<views::ViewKey, views::View>,
    shown_view: Option<views::ViewKey>,
    waiting_view: Option<views::View>,
    /// Keys in Camelot notation rather than notes.
    camelot: bool,
    /// The key notation the rows were written with, to redo them on a change.
    notation: opendj_engine::key::Notation,
    /// Album art thumbnails for the list.
    art: Art,
    /// Mini waveforms for the list's Waveform column.
    waves: Waves,
    /// The list rows given a mini waveform, and the rows in view then.
    wave_rows: Vec<usize>,
    shown_rows: (i32, i32),
    /// The list as shown, kept so arriving art can fill in single rows.
    list: Rc<VecModel<TrackRow>>,
    /// The rows picked in the list.
    picks: picks::Picks,
    /// The saved library, when it could be opened.
    db: Option<Library>,
    /// Where each track id is in `library`.
    index_of: HashMap<usize, usize>,
    /// The decks' tracks as [`Browser::learn_analysis`] last saw them: one
    /// still here unchanged holds nothing new, even if the library's copy
    /// has moved on since (an import, a sync), so it isn't saved back.
    learned: Vec<Arc<Track>>,
    /// Tracks given "Use openDJ's grid" and waiting for their analysis:
    /// the analysed grid comes in locked, so an import's next sync keeps
    /// off it.
    lock_when_analysed: HashSet<usize>,
    /// Where each file is in `library`, for Files.
    path_index: HashMap<PathBuf, usize>,
    files: FilesState,
    /// Each track's text lowercased for searching, as `library` is ordered.
    indexed: Vec<Indexed>,
    /// Ids of tracks that are in the library more than once.
    duplicates: HashSet<usize>,
    /// The copies grouped by case, worked out (reading their files) the
    /// first time they're needed after the library changes.
    dupe_groups: OnceCell<Vec<Group>>,
    /// What each copy's file is like, read with the groups.
    dupe_facts: RefCell<HashMap<usize, opendj_library::dupes::FileFacts>>,
    /// Reads the copies' files in the background, for the groups.
    dupe_scan: crate::dupe_scan::DupeScan,
    /// Groups of copies opened to show every copy, by the kept copy's id.
    open_groups: HashSet<usize>,
    /// Every group shows its copies.
    all_copies: bool,
    /// Pairs of linked tracks, both ways round.
    links: HashSet<(usize, usize)>,
    /// Tempo and key of the track playing now, for "mixes with deck", and its id.
    deck_ref: Option<(f64, Option<Key>)>,
    deck_track: Option<usize>,
    /// The sidebar shows the history sessions instead of the library tree.
    history_tab: bool,
    /// The collection's tree shows Library Health's checks, picked in
    /// the rail.
    health_view: bool,
    /// The case of copies the Duplicates page's Show tab picks; `None`
    /// lists every copy.
    dupe_tab: Option<opendj_library::dupes::Case>,
    /// Tracks each check found when first opened, for its progress bar.
    check_start: std::cell::RefCell<HashMap<Check, usize>>,
    /// The review card's place among the listed tracks, while it's open.
    review_at: Option<usize>,
    /// Audio files in the stage and music folders, and what the collection
    /// knows of them, to find missing files in; read when first needed.
    relink_files: RefCell<health::RelinkFiles>,
    /// The background check for missing files, until it is done.
    missing_check: Option<Receiver<Vec<(PathBuf, bool)>>>,
    /// Files picked with "Find file…" for a missing track (by id).
    located: (Sender<Located>, Receiver<Located>),
    /// The node selected on the other tab, to go back to.
    other_tab_node: usize,
    /// The list or history session the sort was last set up for: each
    /// opens in its own order (a session as played), and the collection's
    /// sort (kept here) comes back after.
    sorted_list: Option<i64>,
    view_sort: (i32, bool),
    /// The Wanted list's sort column and direction; -1 is newest first.
    wanted_sort: (i32, bool),
    /// What exporting a list to Spotify did last, for that list.
    export_status: Option<(i64, String)>,
    /// This run's history session, made when the first track is played.
    session: Option<i64>,
    /// When the last track counted as played (Unix seconds): an hour
    /// later, or on a new day, the next play starts a new set.
    last_play: Option<i64>,
    /// The tracks played in this session, marked in the list.
    played: played::Played,
    /// Lists tracks can be added to, as offered in the track menu.
    menu_lists: Vec<track_menu::MenuList>,
    /// The crates each track is in, by track id.
    crates: HashMap<usize, Vec<String>>,
    /// The DJ's playlists and crates each track is in, by track id, for
    /// `list:`.
    lists: HashMap<usize, Vec<String>>,
    /// How many tracks each limited smart list keeps, by its id.
    smart_limits: HashMap<i64, opendj_library::smart::Limit>,
    /// The selected smart list's rules, while they are on the filter bar.
    rules: Option<rules::RuleEdit>,
    /// A smart list left with changes, waiting for Save or Discard.
    leaving: Option<rules::Leaving>,
    /// Empty crates and entries for removed tracks.
    list_report: opendj_library::sets::ListReport,
    /// Hot cue controls per deck: enabled and position.
    /// Each deck's hot cues: enabled, position and a saved loop's end.
    hotcues: [Vec<(ControlHandle, ControlHandle, ControlHandle)>; NUM_DECKS],
    watch: [CueWatch; NUM_DECKS],
    cues: cues::CueState,
    /// The Prep checklist's ticks and scores, by track id.
    marks: HashMap<usize, opendj_library::checklist::Marks>,
    /// The checklist's lines, as last read from the settings.
    checklist_setup: RefCell<Option<(std::time::Instant, checklist::Setup)>>,
    /// What the Checklist tab and Prep's count show.
    checklist_shown: Option<checklist::Shown>,
    review: checklist::Review,
    /// The side panel's Info tab.
    info: info::InfoState,
    /// The side panel's Lyrics tab.
    lyrics: lyrics::LyricsState,
    /// What the Background panel showed last (see `browser/tasks.rs`).
    tasks_shown: tasks::Shown,
    /// The filter bar.
    filter: filters::FilterState,
    /// The track list's columns.
    columns: columns::ColumnState,
    /// The stage folders, as last read from the settings.
    folders: Folders,
    /// The mixed sets folder: its tracks are kept out of the collection.
    mixed_sets: Option<PathBuf>,
    /// A mixed set being made into a Mixcloud MP3.
    mix_export: Option<std::sync::mpsc::Receiver<mix_export::Progress>>,
    /// Play Album was picked, for Automix to play the list gaplessly.
    album_request: bool,
    keep_going: keep_going::KeepGoing,
    pages: pages::Pages,
    /// Up Next's own mixes, by the id of the track mixed into.
    mixes: HashMap<usize, up_next::Picks>,
    mixes_changed: bool,
    /// The Albums source's covers, bigger than the list's thumbnails.
    album_art: Art,
    /// The album folders the covers view shows, in its order, and the
    /// node to go back to from an album opened there.
    album_tiles: Vec<PathBuf>,
    album_back: Option<usize>,
    /// Tempo and key for tracks in triage, found in the background.
    analysis: AnalysisQueue,
    analysis_shown: analysis::Shown,
    /// Export to USB's dialog and export.
    usb: usb::State,
    playlist_files: playlist_files::State,
    youtube_chapters: youtube_chapters::State,
    stem_files: stem_files::State,
    inbox_albums: inbox_albums::InboxAlbums,
    rekordbox_xml: rekordbox_xml::State,
    phrases_seen: analysis::SeenDecks,
    /// The last stage change or merge of copies, which the track menu can
    /// take back.
    undo: Option<Undo>,
    /// Tracks an add skipped because the playlist had them, to add again.
    again: Option<(i64, Vec<usize>)>,
    /// Where files whose moves are waiting (file moves off) will go, by
    /// track id, so they show in the stage subfolder they're headed for.
    pending_moves: HashMap<usize, PathBuf>,
    /// What Library Health's checks go by.
    health: Facts,
    /// Looks for covers in the background, for the "No cover" check.
    cover_scan: CoverScan,
    /// Covers and bitrates found and not yet saved or shown.
    covers_found: Vec<(usize, opendj_library::health::FileLook)>,
    /// When found covers were last saved and shown.
    covers_shown: std::time::Instant,
    /// Makes audio fingerprints, for copies found by their sound.
    sound_scan: crate::sound_scan::SoundScan,
    /// Each track's audio fingerprint, by id.
    sounds: HashMap<usize, Vec<u32>>,
    /// Pairs of tracks (ids, smaller first) that sound the same.
    alike: Vec<(usize, usize)>,
    /// Fingerprints taken in since `alike` was worked out.
    sounds_new: usize,
    /// What the last Library Health fix did.
    health_status: String,
    /// How many tracks have been taken out of the library.
    removed: usize,
    /// Merged copies' files in quarantine, or on their way there.
    quarantined: usize,
    /// The clean-up's review table, genres page and cover batch.
    cleanup: cleanup::CleanupState,
}

/// The Files source: the folder listed and the thread reading it.
struct FilesState {
    reader: files::Reader,
    /// The folder listed, its audio files in order, and the listing's
    /// generation (older answers are for folders since left).
    dir: Option<PathBuf>,
    paths: Vec<PathBuf>,
    generation: u64,
    /// Tags are still being read.
    reading: bool,
    /// Listings include the files in subfolders.
    recursive: bool,
    /// The next id for a file the collection doesn't have.
    next_id: usize,
    /// Tracks added so far from the folder being added to the collection.
    added: usize,
}

/// The rail sources that are streaming services: their source, name, and
/// id, which names how matches set by hand are saved for them and the file
/// their sign-in is kept in (`<id>.json` in the config folder).
pub(crate) const STREAMS: [(i32, &str, &str); 5] = [
    (SPOTIFY, "Spotify", "spotify"),
    (TIDAL, "TIDAL", "tidal"),
    (APPLE_MUSIC, "Apple Music", "applemusic"),
    (SOUNDCLOUD, "SoundCloud", "soundcloud"),
    (MIXCLOUD, "Mixcloud", "mixcloud"),
];

/// Whether the service with this id searches its catalog from the search
/// box (see [`spotify::SEARCH`]).
fn searches(id: &str) -> bool {
    id == "tidal"
}

/// How long typing pauses before a catalog search is asked for.
const SEARCH_PAUSE: std::time::Duration = std::time::Duration::from_millis(400);

/// A streaming service: its worker, and what it has sent.
struct Stream {
    source: i32,
    name: &'static str,
    id: &'static str,
    service: Service,
    state: StreamState,
    user: String,
    /// Progress or an error to show while signing in, or what copying a
    /// playlist did.
    status: String,
    /// Playlists whose tracks go on the Wanted list once they come (Add to
    /// Wanted before they were fetched).
    wanted_later: HashSet<String>,
}

#[derive(Default)]
struct StreamState {
    connected: bool,
    playlists: Vec<spotify::Playlist>,
    tracks: HashMap<String, Vec<StreamTrack>>,
    /// The [`spotify::Playlist::version`] each playlist's tracks were
    /// fetched at.
    versions: HashMap<String, String>,
    /// Playlists whose tracks are up to date: fetched since openDJ started
    /// or since the last refresh, or kept from last time at the version the
    /// service gives now. Others are fetched again in the background when
    /// opened, showing the tracks kept from last time meanwhile.
    fresh: HashSet<String>,
    loading: HashSet<String>,
    errors: HashMap<String, String>,
    /// Matches the DJ set by hand, by [`StreamTrack::match_key`]: the
    /// collection track's id, or None for none of them.
    manual: HashMap<String, Option<usize>>,
}

impl StreamState {
    /// The state after the service listed `playlists` again: tracks kept
    /// for playlists still there, up to date if their version is the same.
    fn merged(old: StreamState, playlists: Vec<spotify::Playlist>) -> Self {
        let keys: HashSet<&str> = playlists.iter().map(|p| p.key.as_str()).collect();
        let mut tracks = old.tracks;
        tracks.retain(|k, _| keys.contains(k.as_str()));
        let mut versions = old.versions;
        versions.retain(|k, _| tracks.contains_key(k));
        let mut fresh = old.fresh;
        for p in &playlists {
            let same = versions.get(&p.key) == Some(&p.version);
            if p.version.is_empty() {
                continue;
            } else if same && tracks.contains_key(&p.key) {
                fresh.insert(p.key.clone());
            } else {
                fresh.remove(&p.key);
            }
        }
        fresh.retain(|k| keys.contains(k.as_str()));
        Self {
            connected: old.connected,
            playlists,
            tracks,
            versions,
            fresh,
            loading: old.loading,
            errors: HashMap::new(),
            manual: old.manual,
        }
    }
}

impl Stream {
    /// Keeps the service's playlists for next time.
    fn keep(&self) {
        crate::stream_cache::store(
            self.id,
            &crate::stream_cache::Kept {
                user: self.user.clone(),
                playlists: self.state.playlists.clone(),
                tracks: self.state.tracks.clone(),
                versions: self.state.versions.clone(),
            },
        );
    }

    /// Shows the playlists kept from last time while the service signs in.
    fn restore(&mut self, manual: HashMap<String, Option<usize>>) {
        let Some(kept) = crate::stream_cache::load(self.id) else {
            return;
        };
        self.user = kept.user;
        self.state = StreamState {
            connected: true,
            playlists: kept.playlists,
            tracks: kept.tracks,
            versions: kept.versions,
            manual,
            ..Default::default()
        };
    }
}

/// What the list shows of a track, from the collection or Spotify.
struct RowData<'a> {
    title: &'a str,
    artist: String,
    album: &'a str,
    genre: &'a str,
    bpm: f64,
    key: &'a str,
    duration: f64,
    rating: u8,
    local: Option<usize>,
    /// A Spotify track: where it is in its playlist.
    stream: Option<usize>,
    /// Where it is in the list shown, and when it was played.
    list: columns::InList,
}

/// Mixxx's library controls, which controller mappings use to browse and load.
pub(crate) struct LibraryControls {
    /// Steps up (negative) or down (positive) through the focused list.
    steps: Vec<(ControlHandle, f64)>,
    focus: [ControlHandle; 3],
    go_to_item: ControlHandle,
    load_first_stopped: ControlHandle,
    load: [ControlHandle; NUM_DECKS],
    load_and_play: [ControlHandle; NUM_DECKS],
    add_to_automix: [ControlHandle; 2],
    /// Opens the Linked tab (the DDJ-FLX4's SHIFT + left LOAD).
    show_linked: ControlHandle,
    folder_steps: [(ControlHandle, f64); 3],
    /// Opens or closes the folder picked in the folders pane.
    toggle_folder: ControlHandle,
    /// Which pane the browse knob moves in, as Mixxx's `focused_widget`:
    /// 2 the folders, 3 the track list.
    focused_widget: ControlHandle,
    /// The shared Browse actions of controllers browsing the library, and
    /// of those browsing what was last clicked (the library too, until a
    /// preset list can have the focus).
    browse: [BrowseActions; 2],
    /// Set while the preset picker has the focus (see presets.rs).
    focus_on_presets: ControlHandle,
}

/// One browse target's actions (see `opendj_controllers::browse`).
pub(crate) struct BrowseActions {
    /// Up (negative) or down (positive): `move`, `step` and their buttons.
    steps: Vec<(ControlHandle, f64)>,
    /// Columns left (negative) or right (positive).
    columns: Vec<(ControlHandle, f64)>,
    enter: ControlHandle,
    back: ControlHandle,
    load: ControlHandle,
    load_deck: [ControlHandle; 4],
}

impl BrowseActions {
    fn create(reg: &ControlRegistry, group: &str) -> Self {
        let c = |k: &str| reg.free(group, k);
        Self {
            steps: vec![
                (c("move"), 1.0),
                (c("step"), 1.0),
                (c("move_down"), 1.0),
                (c("move_up"), -1.0),
                (c("step_next"), 1.0),
                (c("step_prev"), -1.0),
            ],
            columns: vec![
                (c("column"), 1.0),
                (c("column_next"), 1.0),
                (c("column_prev"), -1.0),
            ],
            enter: c("enter"),
            back: c("back"),
            load: c("load"),
            load_deck: std::array::from_fn(|d| c(&format!("load_deck{}", d + 1))),
        }
    }
}

impl LibraryControls {
    pub(crate) fn create(reg: &ControlRegistry) -> Self {
        let lib = |k: &str| reg.free("[Library]", k);
        let playlist = |k: &str| reg.free("[Playlist]", k);
        Self {
            steps: vec![
                (lib("MoveVertical"), 1.0),
                (lib("ScrollVertical"), 1.0),
                (lib("MoveDown"), 1.0),
                (lib("MoveUp"), -1.0),
                (playlist("SelectTrackKnob"), 1.0),
                (playlist("SelectNextTrack"), 1.0),
                (playlist("SelectPrevTrack"), -1.0),
            ],
            focus: [
                lib("MoveFocusForward"),
                lib("MoveFocusBackward"),
                lib("MoveFocus"),
            ],
            go_to_item: lib("GoToItem"),
            load_first_stopped: playlist("LoadSelectedIntoFirstStopped"),
            load: std::array::from_fn(|d| reg.free(&deck_group(d), "LoadSelectedTrack")),
            load_and_play: std::array::from_fn(|d| {
                reg.free(&deck_group(d), "LoadSelectedTrackAndPlay")
            }),
            add_to_automix: [lib("AutoDjAddBottom"), lib("AutoDjAddTop")],
            show_linked: lib("ShowLinked"),
            folder_steps: [
                (playlist("SelectNextPlaylist"), 1.0),
                (playlist("SelectPrevPlaylist"), -1.0),
                (playlist("SelectPlaylist"), 1.0),
            ],
            toggle_folder: playlist("ToggleSelectedSidebarItem"),
            focused_widget: lib("focused_widget"),
            browse: {
                use opendj_controllers::browse;
                // What mappings bind, for the controls list; each
                // controller sends them on to its own target's group.
                for k in browse::keys() {
                    reg.free(browse::GROUP, k);
                }
                [
                    BrowseActions::create(reg, browse::Target::Library.group()),
                    BrowseActions::create(reg, browse::Target::Focus.group()),
                ]
            },
            focus_on_presets: reg.free(
                opendj_controllers::browse::Target::Focus.group(),
                crate::presets::FOCUS_ON_PRESETS,
            ),
        }
    }
}

/// Takes the presses or steps a controller has accumulated in `c`.
fn take(c: &ControlHandle) -> f64 {
    let v = c.get();
    if v != 0.0 {
        c.set(c.get() - v);
    }
    v
}

/// Automix's view of the browser: its Automix list, and the engine to load
/// tracks with.
pub struct AutomixHost<'a> {
    pub browser: &'a mut Browser,
    pub engine: &'a AudioEngine,
}

impl crate::automix::Host for AutomixHost<'_> {
    fn track_at(&self, index: usize) -> Option<Arc<Track>> {
        self.browser.automix_at(index)
    }

    fn remove(&mut self, id: usize) {
        self.browser.remove_from_automix(id);
    }

    fn requeue(&mut self, id: usize) {
        self.browser.requeue_in_automix(id);
    }

    fn queued(&self) -> usize {
        self.browser.automix_len()
    }

    fn load(&mut self, deck: usize, track: Arc<Track>) {
        self.engine.load_track(deck, track);
    }

    fn pair_mix(&self, out: usize, inc: usize) -> Option<crate::automix_phrases::Paired> {
        let m = self.browser.db.as_ref()?.pair_mix(out, inc).ok()??;
        Some(crate::automix_phrases::Paired {
            out_seconds: m.out_seconds,
            in_seconds: m.in_seconds,
            bars: m.bars,
        })
    }
}

const ROW_PAYLOAD: &str = "opendj-row:";
/// Rows of a side panel tab: `opendj-side:<tab>:<rows>`.
const SIDE_PAYLOAD: &str = "opendj-side:";
/// The track on a deck, picked up by its cover: `opendj-deck:<deck>`.
const DECK_PAYLOAD: &str = "opendj-deck:";
/// One of the DJ's lists or folders dragged in the tree: `opendj-list:<id>`.
const LIST_PAYLOAD: &str = "opendj-list:";

/// The list or folder a tree drag carries (the first, when it carries
/// several).
fn dragged_list(data: &DataTransfer) -> Option<i64> {
    dragged_lists(data).first().copied()
}

/// The lists or folders a tree drag carries: `opendj-list:<id>,<id>…`.
fn dragged_lists(data: &DataTransfer) -> Vec<i64> {
    let Ok(text) = data.plain_text() else {
        return Vec::new();
    };
    let Some(ids) = text.strip_prefix(LIST_PAYLOAD) else {
        return Vec::new();
    };
    ids.split(',')
        .map(|id| id.parse().ok())
        .collect::<Option<Vec<i64>>>()
        .unwrap_or_default()
}

/// Where on a tree row a dragged list is: its top edge, its middle or
/// its bottom edge.
#[derive(Clone, Copy, PartialEq, Debug)]
enum DropZone {
    Before,
    Into,
    After,
}

impl DropZone {
    fn from_ui(zone: i32) -> Option<Self> {
        match zone {
            0 => Some(Self::Before),
            1 => Some(Self::Into),
            2 => Some(Self::After),
            _ => None,
        }
    }
}

/// Where a list goes: in `folder` (None for the top, under Crates when
/// `crates`), before the list `before` (None for the end).
#[derive(Clone, Copy, PartialEq, Debug)]
struct ListPlace {
    folder: Option<i64>,
    crates: bool,
    before: Option<i64>,
}

/// Where a drag from inside the app comes from.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Dragged {
    /// Rows of the track list, first to last.
    Rows(usize, usize),
    /// Rows of a side panel tab, first to last.
    Side(usize, usize, usize),
    /// The track loaded on a deck.
    Deck(usize),
}

/// One row, or a shift-picked range written as `first-last`.
fn parse_rows(rows: &str) -> Option<(usize, usize)> {
    match rows.split_once('-') {
        Some((first, last)) => {
            let (first, last) = (first.parse().ok()?, last.parse().ok()?);
            (first <= last).then_some((first, last))
        }
        None => rows.parse().ok().map(|row| (row, row)),
    }
}

fn parse_dragged(text: &str) -> Option<Dragged> {
    if let Some(rows) = text.strip_prefix(ROW_PAYLOAD) {
        let (first, last) = parse_rows(rows)?;
        Some(Dragged::Rows(first, last))
    } else if let Some(rest) = text.strip_prefix(SIDE_PAYLOAD) {
        let (tab, rows) = rest.split_once(':')?;
        let (first, last) = parse_rows(rows)?;
        Some(Dragged::Side(tab.parse().ok()?, first, last))
    } else {
        let deck = text.strip_prefix(DECK_PAYLOAD)?.parse().ok()?;
        (deck < NUM_DECKS).then_some(Dragged::Deck(deck))
    }
}

/// What a drag from inside the app carries, if it is one.
fn dragged(data: &DataTransfer) -> Option<Dragged> {
    parse_dragged(&data.plain_text().ok()?)
}

/// Moves `list[first..=last]` to go in before `at` (an index into the list
/// as it was), keeping their order.
/// `base`, or `base 2`, `base 3`… when the DJ already has a list by that name.
fn untaken_name(base: &str, taken: &[&str]) -> String {
    let free = |name: &str| !taken.iter().any(|t| t.eq_ignore_ascii_case(name));
    if free(base) {
        return base.to_string();
    }
    (2..)
        .map(|n| format!("{base} {n}"))
        .find(|name| free(name))
        .unwrap_or_default()
}

fn move_block<T>(list: &mut Vec<T>, first: usize, last: usize, at: usize) {
    let len = list.len();
    if first >= len {
        return;
    }
    let last = last.min(len - 1);
    let at = at.min(len);
    if (first..=last + 1).contains(&at) {
        return;
    }
    let block: Vec<T> = list.drain(first..=last).collect();
    let at = if at > last { at - block.len() } else { at };
    list.splice(at..at, block);
}

/// A file's name without its extension.
pub fn file_stem(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn dropped_file(data: &DataTransfer) -> Option<PathBuf> {
    let path = data
        .file_paths()
        .ok()?
        .find(|p| is_audio(p))
        .map(Path::to_path_buf)?;
    // openDJ Lite: still readable after a restart.
    crate::sandbox::keep(&path);
    Some(path)
}

fn pick(library_len: usize, seed: usize, count: usize) -> Vec<usize> {
    (0..count)
        .map(|i| (seed * 31 + i * 17 + i * i * 7) % library_len)
        .collect::<Vec<_>>()
        .into_iter()
        .fold(Vec::new(), |mut v, x| {
            if !v.contains(&x) {
                v.push(x);
            }
            v
        })
}

/// Lists of the library's imported tags: one per hashtag, each a smart
/// list of the tracks that carry it.
fn imported_tree(library: &[Arc<Track>]) -> Vec<Node> {
    let mut labels: HashMap<&str, usize> = HashMap::new();
    for t in library {
        for l in &t.info.tags {
            *labels.entry(l.name.as_str()).or_default() += 1;
        }
    }
    if labels.is_empty() {
        return Vec::new();
    }
    let mut labels: Vec<(&str, usize)> = labels.into_iter().collect();
    labels.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    let node = |name: String, depth, kind, contents| Node::new(name, depth, kind, contents);
    let mut v = vec![node("Tags".into(), 0, 1, Contents::Folder)];
    v.extend(
        labels
            .iter()
            .map(|(l, _)| node(l.to_string(), 1, 3, Contents::Label(l.to_string()))),
    );
    // Starts folded: there can be many.
    v[0].expanded = false;
    v
}

fn sample_tree(n: usize) -> Vec<Node> {
    let node = |name: &str, depth, kind, contents| Node::new(name, depth, kind, contents);
    let list = |name: &str, depth, seed| {
        node(name, depth, 2, Contents::List(pick(n, seed, 12 + seed % 9)))
    };
    let mut v = vec![
        node("All Tracks", 0, 0, Contents::All),
        node("My Lists", 0, 1, Contents::Folder),
        list("Warm-up", 1, 1),
        list("Peak Time", 1, 2),
        list("Closing", 1, 3),
        node("Sets", 1, 1, Contents::Folder),
        list("Friday 10-09-26", 2, 4),
        list("Saturday 10-10-26", 2, 5),
        list("Sunday Sessions", 2, 6),
        node("Backing", 1, 1, Contents::Folder),
        list("Ambient", 2, 7),
        list("Edits", 2, 8),
        node("Smart Lists", 0, 1, Contents::Folder),
        node("Mixes with deck", 1, 3, Contents::Query("~deck".into())),
        node("120-124 BPM", 1, 3, Contents::Query("bpm:120-124".into())),
        node("125-128 BPM", 1, 3, Contents::Query("bpm:125-128".into())),
        node("Top rated", 1, 3, Contents::Query("rating:>=4".into())),
    ];
    // Start with "Backing" collapsed so the tree shows both states.
    v[9].expanded = false;
    v
}

/// The side panel's Match tab: tracks that mix with the deck, the
/// track's linked versions and what was played next to it.
const LINKED_TAB: usize = 2;
/// The side panel's Tags tab: the Info tab's tag fields on their own.
const TAGS_SIDE_TAB: usize = 8;
/// The side panel's Requests tab.
const REQUESTS_TAB: usize = 10;
/// The side panel's Tonight tab: tracks played in this History session.
const TONIGHT_TAB: usize = 11;

fn short_time(seconds: f64) -> SharedString {
    fmt_time(seconds)
        .split('.')
        .next()
        .unwrap_or_default()
        .to_string()
        .into()
}

/// A list's total length as the header shows it: "3h 56m", or "42m".
fn total_time(seconds: f64) -> String {
    let minutes = (seconds / 60.0).round() as u64;
    if minutes >= 60 {
        format!("{}h {}m", minutes / 60, minutes % 60)
    } else {
        format!("{minutes}m")
    }
}

#[cfg(test)]
mod total_time_tests {
    use super::total_time;

    #[test]
    fn formats_times_and_sizes() {
        assert_eq!(total_time(14_160.0), "3h 56m");
        assert_eq!(total_time(2_520.0), "42m");
        assert_eq!(total_time(3_600.0), "1h 0m");
        assert_eq!(total_time(0.0), "0m");
    }
}

#[cfg(test)]
mod key_wheel_tests {
    use super::key_wheel;

    #[test]
    fn keys_find_their_place_on_the_wheel() {
        assert_eq!(key_wheel("8A"), 8);
        assert_eq!(key_wheel("8B"), 8);
        assert_eq!(key_wheel("Am"), 8);
        assert_eq!(key_wheel("C"), 8);
        assert_eq!(key_wheel("12B"), 12);
        assert_eq!(key_wheel(""), 0);
    }
}

#[cfg(test)]
mod drag_tests {
    use super::{move_block, parse_dragged, Dragged};

    #[test]
    fn reads_what_a_drag_carries() {
        assert_eq!(parse_dragged("opendj-row:3"), Some(Dragged::Rows(3, 3)));
        assert_eq!(parse_dragged("opendj-row:2-5"), Some(Dragged::Rows(2, 5)));
        assert_eq!(
            parse_dragged("opendj-side:0:1-2"),
            Some(Dragged::Side(0, 1, 2))
        );
        assert_eq!(
            parse_dragged("opendj-side:1:4"),
            Some(Dragged::Side(1, 4, 4))
        );
        assert_eq!(parse_dragged("opendj-deck:1"), Some(Dragged::Deck(1)));
        assert_eq!(parse_dragged("opendj-deck:9"), None);
        assert_eq!(parse_dragged("opendj-row:5-2"), None);
        assert_eq!(parse_dragged("hello"), None);
    }

    #[test]
    fn moves_rows_within_a_list() {
        let moved = |first, last, at| {
            let mut v = vec![0, 1, 2, 3, 4];
            move_block(&mut v, first, last, at);
            v
        };
        assert_eq!(moved(3, 3, 0), [3, 0, 1, 2, 4], "up to the top");
        assert_eq!(moved(0, 0, 5), [1, 2, 3, 4, 0], "down to the end");
        assert_eq!(
            moved(1, 2, 4),
            [0, 3, 1, 2, 4],
            "a picked range moves together"
        );
        assert_eq!(moved(1, 2, 2), [0, 1, 2, 3, 4], "dropped on itself");
        assert_eq!(moved(1, 2, 3), [0, 1, 2, 3, 4], "just below itself");
        assert_eq!(
            moved(4, 9, 0),
            [4, 0, 1, 2, 3],
            "range past the end is clipped"
        );
    }
}

#[cfg(test)]
mod stream_state_tests {
    use super::{spotify::Playlist, StreamState};

    fn playlist(key: &str, version: &str) -> Playlist {
        Playlist {
            key: key.into(),
            name: key.into(),
            total: 0,
            version: version.into(),
        }
    }

    #[test]
    fn keeps_tracks_and_marks_unchanged_playlists_fresh() {
        let mut old = StreamState {
            connected: true,
            ..Default::default()
        };
        for (key, version) in [
            ("same", "v1"),
            ("changed", "v1"),
            ("liked", ""),
            ("gone", "v1"),
        ] {
            old.tracks.insert(key.into(), Vec::new());
            old.versions.insert(key.into(), version.into());
        }
        let new = StreamState::merged(
            old,
            vec![
                playlist("same", "v1"),
                playlist("changed", "v2"),
                playlist("liked", ""),
            ],
        );
        assert!(new.connected);
        assert!(new.fresh.contains("same"));
        assert!(!new.fresh.contains("changed"), "fetched again when opened");
        assert!(!new.fresh.contains("liked"), "no version: fetched again");
        assert!(new.tracks.contains_key("changed"), "shown until then");
        assert!(!new.tracks.contains_key("gone"));
    }
}

#[cfg(test)]
mod naming_tests {
    use super::untaken_name;

    #[test]
    fn new_lists_are_numbered_past_taken_names() {
        assert_eq!(untaken_name("New playlist", &["Warm-up"]), "New playlist");
        assert_eq!(
            untaken_name("New playlist", &["new playlist"]),
            "New playlist 2"
        );
        assert_eq!(
            untaken_name("New crate", &["New crate", "New crate 2", "New crate 4"]),
            "New crate 3"
        );
    }
}
