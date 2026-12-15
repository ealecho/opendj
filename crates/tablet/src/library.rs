//! The library under the decks, in the desktop's parts (rail, tree, track
//! list, side panel): the folder's tracks, and in the tree All Tracks, the
//! Mac's crates and playlists when a backup of its library is found (see
//! `shared.rs`), and the music folder's folders.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use opendj_engine::Track;
use opendj_library::{Playlist, PlaylistKind};
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, VecModel};

use crate::{
    clock, path_of, AppWindow, ColumnUi, FilterUi, Folder, HealthUi, LibraryEdit, ListColumn,
    RailOrder, SideRow, SideTab, SideTabs, TrackRow,
};

/// The track list's columns, as the desktop's defaults (kind: 1 the title,
/// 0 text, 3 the key).
const COLUMNS: [(&str, f32, bool, i32); 5] = [
    ("Title", 190.0, false, 1),
    ("Artist", 130.0, false, 0),
    ("BPM", 56.0, true, 0),
    ("Key", 48.0, false, 3),
    ("Time", 56.0, true, 0),
];

/// Sets up the desktop parts' shared state for the tablet: its columns,
/// only Automix in the side panel, only Library on the rail.
pub fn setup(w: &AppWindow) {
    let columns: Vec<ListColumn> = COLUMNS
        .iter()
        .enumerate()
        .map(|(i, &(label, width, right, kind))| ListColumn {
            id: i as i32,
            label: label.into(),
            width,
            right,
            kind,
        })
        .collect();
    let ui = w.global::<ColumnUi>();
    ui.set_columns(ModelRc::new(VecModel::from(columns)));
    ui.set_min_width(420.0);
    let tabs = w.global::<SideTabs>();
    tabs.set_tabs(ModelRc::new(VecModel::from(vec![SideTab {
        name: "Queue".into(),
        about: "".into(),
        i: 0,
        on: true,
        pos: 0,
        pos_plain: 0,
    }])));
    tabs.set_listed(1);
    tabs.set_listed_plain(1);
    tabs.set_on_count(1);
    tabs.set_on_count_plain(1);
    let rail = w.global::<RailOrder>();
    let none = || ModelRc::new(VecModel::<i32>::default());
    rail.set_built_in(none());
    rail.set_external(none());
    rail.set_menu_external(none());
    w.global::<HealthUi>().set_rail_shown(false);
    // The filter bar opens with the funnel button.
    w.global::<FilterUi>().set_shown(false);
    // A tap picks one row (no shift or ⌘ on a tablet).
    let weak = w.as_weak();
    w.global::<LibraryEdit>()
        .on_pick_rows(move |from, to, add| {
            let Some(w) = weak.upgrade() else {
                return;
            };
            let edit = w.global::<LibraryEdit>();
            let n = w.get_rows().row_count();
            let mut picks: Vec<bool> = if add {
                (0..n)
                    .map(|i| edit.get_picks().row_data(i).unwrap_or(false))
                    .collect()
            } else {
                vec![false; n]
            };
            let (a, b) = (from.min(to).max(0) as usize, from.max(to).max(0) as usize);
            for p in picks.iter_mut().take(b + 1).skip(a) {
                *p = true;
            }
            edit.set_picked_count(picks.iter().filter(|p| **p).count() as i32);
            edit.set_picks(ModelRc::new(VecModel::from(picks)));
        });
}

/// How the listed tracks are ordered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SortBy {
    #[default]
    Artist = 0,
    Title = 1,
    Bpm = 2,
    Key = 3,
    Time = 4,
}

impl SortBy {
    pub fn from_i32(v: i32) -> Self {
        match v {
            1 => Self::Title,
            2 => Self::Bpm,
            3 => Self::Key,
            4 => Self::Time,
            _ => Self::Artist,
        }
    }
}

/// The Mac's lists, as the iPad lists them: each list's tracks as
/// indices into the iPad's tracks (see `shared.rs`).
#[derive(Default)]
pub struct Lists {
    pub lists: Vec<Playlist>,
    pub tracks: HashMap<i64, Vec<usize>>,
}

/// What a tree row opens.
#[derive(Clone, Debug, PartialEq)]
enum Opens {
    All,
    /// A folder below the music folder.
    Folder(PathBuf),
    /// These tracks (a list, or everything in a folder of lists).
    Tracks(Vec<usize>),
}

/// One row of the tree, shown or folded away.
#[derive(Clone, Debug)]
struct Node {
    /// Stays the same across rescans, to keep the open row and what is folded.
    key: String,
    name: String,
    depth: i32,
    /// As the desktop's `Folder.kind`.
    kind: i32,
    icon: i32,
    opens: Opens,
}

/// A heading's kind: bold, without an icon or a + button.
const KIND_HEADING: i32 = 24;
/// What the tree shows and which tracks are listed.
#[derive(Default)]
pub struct Listing {
    nodes: Vec<Node>,
    /// The rows shown: indices into `nodes`, without the folded-away ones.
    visible: Vec<usize>,
    /// Keys of the folded rows.
    folded: HashSet<String>,
    /// Keys seen before, so only new folders of lists start folded.
    seen: HashSet<String>,
    /// The open row, as an index into `nodes`.
    open_node: usize,
    /// The open one, as a row of the tree (-1 when folded away).
    pub current: i32,
    /// The listed tracks, as indices into the folder's tracks.
    pub shown: Vec<usize>,
    /// Current sort column and direction.
    pub sort_by: SortBy,
    pub sort_desc: bool,
    /// Active search query (case-insensitive substring over title, artist, BPM, key).
    pub query: String,
    /// Cached Slint cover textures by track path so refreshing deck highlights
    /// or analyzed BPM/Key never re-copies/re-uploads every track's artwork.
    covers: HashMap<PathBuf, Image>,
    /// The tree's rows, changed in place so the tree keeps its scroll.
    model: std::rc::Rc<VecModel<Folder>>,
}

impl Listing {
    /// Builds the tree again after a scan, keeping the open row: All
    /// Tracks; with the Mac's library, its crates, playlists and imported
    /// lists; then the music folder's folders.
    pub fn refresh(&mut self, root: &Path, tracks: &[Arc<Track>], lists: Option<&Lists>) {
        let open = self.nodes.get(self.open_node).map(|n| n.key.clone());
        let mut nodes = vec![Node {
            key: "all".into(),
            name: "All Tracks".into(),
            depth: 0,
            kind: 0,
            icon: 0,
            opens: Opens::All,
        }];
        if let Some(lists) = lists {
            nodes.extend(list_nodes(lists));
        }
        let folders: BTreeSet<PathBuf> = tracks
            .iter()
            .filter_map(|t| {
                path_of(t)?
                    .strip_prefix(root)
                    .ok()?
                    .parent()
                    .map(Path::to_path_buf)
            })
            .filter(|p| !p.as_os_str().is_empty())
            .collect();
        let under = i32::from(lists.is_some());
        if lists.is_some() && !folders.is_empty() {
            nodes.push(Node {
                opens: Opens::All,
                ..heading("Folders")
            });
        }
        nodes.extend(folders.into_iter().map(|f| {
            Node {
                key: format!("folder:{}", f.display()),
                name: f
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                depth: f.components().count() as i32 - 1 + under,
                kind: 1,
                icon: 0,
                opens: Opens::Folder(f),
            }
        }));
        // A folder of lists, or a heading, lists all that is in it.
        for i in 0..nodes.len() {
            if nodes[i].opens == Opens::Tracks(Vec::new())
                && nodes[i].kind != 2
                && nodes[i].kind != 17
            {
                let depth = nodes[i].depth;
                let mut all = Vec::new();
                let mut seen = HashSet::new();
                for n in nodes[i + 1..].iter().take_while(|n| n.depth > depth) {
                    if let Opens::Tracks(t) = &n.opens {
                        all.extend(t.iter().copied().filter(|&x| seen.insert(x)));
                    }
                }
                nodes[i].opens = Opens::Tracks(all);
            }
        }
        // Folders of lists start folded; headings and music folders open.
        for (i, n) in nodes.iter().enumerate() {
            let parent = nodes.get(i + 1).is_some_and(|c| c.depth > n.depth);
            if self.seen.insert(n.key.clone()) && parent && n.key.starts_with("list:") {
                self.folded.insert(n.key.clone());
            }
        }
        self.nodes = nodes;
        self.open_node = open
            .and_then(|k| self.nodes.iter().position(|n| n.key == k))
            .unwrap_or(0);
        self.fold();
        self.list(root, tracks);
    }

    /// Works out the rows shown, and which is the open one.
    fn fold(&mut self) {
        self.visible.clear();
        let mut hide_below: Option<i32> = None;
        for (i, n) in self.nodes.iter().enumerate() {
            if let Some(d) = hide_below {
                if n.depth > d {
                    continue;
                }
                hide_below = None;
            }
            self.visible.push(i);
            if self.folded.contains(&n.key) {
                hide_below = Some(n.depth);
            }
        }
        self.current = self
            .visible
            .iter()
            .position(|&i| i == self.open_node)
            .map_or(-1, |r| r as i32);
    }

    /// Opens tree row `row`.
    pub fn open(&mut self, row: usize, root: &Path, tracks: &[Arc<Track>]) {
        if let Some(&i) = self.visible.get(row) {
            self.open_node = i;
            self.current = row as i32;
            self.list(root, tracks);
        }
    }

    /// Folds or unfolds tree row `row`.
    pub fn toggle(&mut self, row: usize) {
        if let Some(n) = self.visible.get(row).and_then(|&i| self.nodes.get(i)) {
            if !self.folded.remove(&n.key) {
                self.folded.insert(n.key.clone());
            }
            self.fold();
        }
    }

    /// Updates the live search filter and re-lists the open folder.
    pub fn set_query(&mut self, query: &str, root: &Path, tracks: &[Arc<Track>]) {
        self.query = query.trim().to_lowercase();
        self.list(root, tracks);
    }

    /// Toggles direction when picking the active column, else sorts ascending by `col`.
    pub fn set_sort(&mut self, col: i32, tracks: &[Arc<Track>]) -> (i32, bool) {
        let wanted = SortBy::from_i32(col);
        if self.sort_by == wanted {
            self.sort_desc = !self.sort_desc;
        } else {
            self.sort_by = wanted;
            self.sort_desc = false;
        }
        self.sort(tracks);
        (self.sort_by as i32, self.sort_desc)
    }

    /// Orders `self.shown` by `self.sort_by` / `self.sort_desc`. Tracks missing
    /// BPM or Key always sink to the bottom so analyzed tracks stay at the top.
    pub fn sort(&mut self, tracks: &[Arc<Track>]) {
        let by = self.sort_by;
        let desc = self.sort_desc;
        self.shown.sort_by(|&ai, &bi| {
            let (Some(a), Some(b)) = (tracks.get(ai), tracks.get(bi)) else {
                return std::cmp::Ordering::Equal;
            };
            let tie = || {
                a.artist
                    .to_lowercase()
                    .cmp(&b.artist.to_lowercase())
                    .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
            };
            let ord = match by {
                SortBy::Artist => {
                    let o = a.artist.to_lowercase().cmp(&b.artist.to_lowercase());
                    if desc { o.reverse() } else { o }
                }
                SortBy::Title => {
                    let o = a.title.to_lowercase().cmp(&b.title.to_lowercase());
                    if desc { o.reverse() } else { o }
                }
                SortBy::Bpm => match (a.bpm > 0.0, b.bpm > 0.0) {
                    (true, false) => std::cmp::Ordering::Less,
                    (false, true) => std::cmp::Ordering::Greater,
                    (false, false) => std::cmp::Ordering::Equal,
                    (true, true) => {
                        let o = a.bpm.total_cmp(&b.bpm);
                        if desc { o.reverse() } else { o }
                    }
                },
                SortBy::Key => {
                    let ka = opendj_engine::key::Key::parse(&a.key)
                        .map(|k| (k.camelot_number(), k.camelot().ends_with('B')));
                    let kb = opendj_engine::key::Key::parse(&b.key)
                        .map(|k| (k.camelot_number(), k.camelot().ends_with('B')));
                    match (ka, kb) {
                        (Some(_), None) => std::cmp::Ordering::Less,
                        (None, Some(_)) => std::cmp::Ordering::Greater,
                        (None, None) => std::cmp::Ordering::Equal,
                        (Some(x), Some(y)) => {
                            let o = x.cmp(&y);
                            if desc { o.reverse() } else { o }
                        }
                    }
                }
                SortBy::Time => {
                    let o = a.duration.total_cmp(&b.duration);
                    if desc { o.reverse() } else { o }
                }
            };
            ord.then_with(tie)
        });
    }

    fn list(&mut self, root: &Path, tracks: &[Arc<Track>]) {
        let opens = self
            .nodes
            .get(self.open_node)
            .map_or(Opens::All, |n| n.opens.clone());
        let base: Vec<usize> = match opens {
            Opens::All => (0..tracks.len()).collect(),
            Opens::Folder(f) => (0..tracks.len())
                .filter(|&i| {
                    path_of(&tracks[i])
                        .and_then(|p| p.strip_prefix(root).ok())
                        .is_some_and(|p| p.starts_with(&f))
                })
                .collect(),
            Opens::Tracks(t) => t.into_iter().filter(|&i| i < tracks.len()).collect(),
        };
        let q = self.query.as_str();
        self.shown = if q.is_empty() {
            base
        } else {
            base.into_iter()
                .filter(|&i| {
                    let t = &tracks[i];
                    t.title.to_lowercase().contains(q)
                        || t.artist.to_lowercase().contains(q)
                        || t.key.to_lowercase().contains(q)
                        || (t.bpm > 0.0 && format!("{:.0}", t.bpm).contains(q))
                })
                .collect()
        };
        self.sort(tracks);
    }

    /// The open row's name, for the list's header.
    pub fn name(&self) -> String {
        match self.nodes.get(self.open_node) {
            Some(Node {
                opens: Opens::Folder(f),
                ..
            }) => f.display().to_string(),
            Some(n) => n.name.clone(),
            None => "All Tracks".into(),
        }
    }

    /// The tree's rows shown (nested ones indented).
    pub fn tree(&self) -> ModelRc<Folder> {
        let rows = self.rows_of_tree();
        let same = self.model.row_count() == rows.len()
            && rows
                .iter()
                .enumerate()
                .all(|(i, r)| self.model.row_data(i).as_ref() == Some(r));
        if !same {
            self.model.set_vec(rows);
        }
        ModelRc::from(self.model.clone())
    }

    fn rows_of_tree(&self) -> Vec<Folder> {
        self.visible
            .iter()
            .enumerate()
            .map(|(row, &i)| {
                let n = &self.nodes[i];
                let parent = self.nodes.get(i + 1).is_some_and(|c| c.depth > n.depth);
                Folder {
                    name: n.name.clone().into(),
                    depth: n.depth,
                    kind: n.kind,
                    icon: n.icon,
                    color: -1,
                    children: match (parent, self.folded.contains(&n.key)) {
                        (false, _) => 0,
                        (true, true) => 1,
                        (true, false) => 2,
                    },
                    count: -1,
                    // Where the tree scrolls to show the open row (rows
                    // without a line above are 34 px).
                    top: row as f32 * 34.0,
                    ..Default::default()
                }
            })
            .collect()
    }

    /// The listed tracks' rows, with the decks they are on.
    pub fn rows(
        &mut self,
        tracks: &[Arc<Track>],
        cloud: &HashSet<PathBuf>,
        on_decks: &[Option<PathBuf>],
    ) -> ModelRc<TrackRow> {
        let rows: Vec<TrackRow> = self
            .shown
            .iter()
            .filter_map(|&i| tracks.get(i))
            .map(|t| {
                let path = path_of(t);
                let in_cloud = path.is_some_and(|p| cloud.contains(p));
                let deck = path
                    .and_then(|p| on_decks.iter().position(|d| d.as_deref() == Some(p)))
                    .map_or(-1, |d| d as i32);
                let cover = t.cover.as_ref().map(|c| {
                    if let Some(p) = path {
                        self.covers
                            .entry(p.to_path_buf())
                            .or_insert_with(|| {
                                let mut px = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(
                                    c.width, c.height,
                                );
                                px.make_mut_bytes().copy_from_slice(&c.rgba);
                                Image::from_rgba8(px)
                            })
                            .clone()
                    } else {
                        let mut px =
                            slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(c.width, c.height);
                        px.make_mut_bytes().copy_from_slice(&c.rgba);
                        Image::from_rgba8(px)
                    }
                });
                track_row(t, in_cloud, deck, cover)
            })
            .collect();
        ModelRc::new(VecModel::from(rows))
    }

    /// Builds `TrackRow`s for an ordered list of track paths (e.g. Previously
    /// Played history), reusing cached cover textures and live deck highlights.
    pub fn rows_for_paths(
        &mut self,
        paths: &[PathBuf],
        tracks: &[Arc<Track>],
        cloud: &HashSet<PathBuf>,
        on_decks: &[Option<PathBuf>],
    ) -> ModelRc<TrackRow> {
        let by_path: HashMap<&Path, &Arc<Track>> = tracks
            .iter()
            .filter_map(|t| Some((path_of(t)?, t)))
            .collect();
        let rows: Vec<TrackRow> = paths
            .iter()
            .filter_map(|p| {
                let t = by_path.get(p.as_path())?;
                let in_cloud = cloud.contains(p);
                let deck = on_decks
                    .iter()
                    .position(|d| d.as_deref() == Some(p.as_path()))
                    .map_or(-1, |d| d as i32);
                let cover = t.cover.as_ref().map(|c| {
                    self.covers
                        .entry(p.clone())
                        .or_insert_with(|| {
                            let mut px = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(
                                c.width, c.height,
                            );
                            px.make_mut_bytes().copy_from_slice(&c.rgba);
                            Image::from_rgba8(px)
                        })
                        .clone()
                });
                Some(track_row(t, in_cloud, deck, cover))
            })
            .collect();
        ModelRc::new(VecModel::from(rows))
    }

    /// How long the listed tracks last together: "1h 12m", "34m".
    pub fn duration(&self, tracks: &[Arc<Track>]) -> SharedString {
        let seconds: f64 = self
            .shown
            .iter()
            .filter_map(|&i| tracks.get(i))
            .map(|t| t.duration.max(0.0))
            .sum();
        let minutes = (seconds / 60.0).round() as u64;
        if minutes >= 60 {
            format!("{}h {}m", minutes / 60, minutes % 60).into()
        } else {
            format!("{minutes}m").into()
        }
    }
}

fn heading(name: &str) -> Node {
    Node {
        key: format!("heading:{name}"),
        name: name.into(),
        depth: 0,
        kind: KIND_HEADING,
        icon: 0,
        opens: Opens::Tracks(Vec::new()),
    }
}

/// The Mac's lists under their headings, as its sidebar has them: the
/// DJ's crates, their playlists, then lists other apps' imports brought.
/// History sessions stay on the Mac.
fn list_nodes(lists: &Lists) -> Vec<Node> {
    use opendj_library::sets;
    let mut depth: HashMap<i64, i32> = HashMap::new();
    let mut side: HashMap<i64, usize> = HashMap::new();
    let mut groups: [Vec<Node>; 3] = Default::default();
    for p in &lists.lists {
        let d = p.parent.and_then(|id| depth.get(&id)).map_or(1, |d| d + 1);
        depth.insert(p.id, d);
        let group = match p.parent.and_then(|id| side.get(&id)) {
            Some(&g) => g,
            None if sets::is_imported(p) => 2,
            None if sets::is_crate(p) || p.source.as_deref() == Some(sets::CRATE_FOLDER) => 0,
            None => 1,
        };
        side.insert(p.id, group);
        let (kind, opens) = match p.kind {
            PlaylistKind::History => continue,
            PlaylistKind::Folder | PlaylistKind::Set => (1, Opens::Tracks(Vec::new())),
            PlaylistKind::Smart => (3, tracks_of(lists, p.id)),
            PlaylistKind::Crate => (17, tracks_of(lists, p.id)),
            PlaylistKind::List => (2, tracks_of(lists, p.id)),
        };
        groups[group].push(Node {
            key: format!("list:{}", p.id),
            name: p.name.clone(),
            depth: d,
            kind,
            icon: p
                .icon
                .as_deref()
                .and_then(|i| opendj_library::LIST_ICONS.iter().position(|n| *n == i))
                .map_or(0, |i| i as i32),
            opens,
        });
    }
    let mut out = Vec::new();
    for (name, group) in ["Crates", "Playlists", "Imported"].into_iter().zip(groups) {
        if !group.is_empty() {
            out.push(heading(name));
            out.extend(group);
        }
    }
    out
}

fn tracks_of(lists: &Lists, id: i64) -> Opens {
    // Never empty, so a list isn't taken for a folder of lists.
    match lists.tracks.get(&id) {
        Some(t) if !t.is_empty() => Opens::Tracks(t.clone()),
        _ => Opens::Tracks(vec![usize::MAX]),
    }
}

fn track_row(t: &Track, in_cloud: bool, deck: i32, cover: Option<Image>) -> TrackRow {
    let bpm: SharedString = if t.bpm > 0.0 {
        format!("{:.0}", t.bpm).into()
    } else {
        SharedString::new()
    };
    let key_text: SharedString = opendj_engine::key::Key::parse(&t.key)
        .map(|k| k.camelot())
        .unwrap_or_else(|| t.key.clone())
        .into();
    let length: SharedString = if in_cloud {
        "iCloud".into()
    } else {
        clock(t.duration).into()
    };
    let cells: Vec<SharedString> = vec![
        t.title.clone().into(),
        t.artist.clone().into(),
        bpm.clone(),
        key_text.clone(),
        length.clone(),
    ];
    TrackRow {
        title: t.title.clone().into(),
        artist: t.artist.clone().into(),
        length,
        bpm,
        key: key_text,
        deck,
        has_cover: cover.is_some(),
        cover: cover.unwrap_or_default(),
        available: !in_cloud,
        cells: ModelRc::new(VecModel::from(cells)),
        ..Default::default()
    }
}

/// The Automix list's rows in the side panel, and their total.
pub fn side_rows(queue: &[Arc<Track>]) -> (ModelRc<SideRow>, SharedString) {
    let rows: Vec<SideRow> = queue
        .iter()
        .map(|t| SideRow {
            title: t.title.clone().into(),
            artist: t.artist.clone().into(),
            bpm: if t.bpm > 0.0 {
                format!("{:.0}", t.bpm).into()
            } else {
                SharedString::new()
            },
            key: t.key.clone().into(),
            length: clock(t.duration).into(),
            ..Default::default()
        })
        .collect();
    let seconds: f64 = queue.iter().map(|t| t.duration.max(0.0)).sum();
    let total = match queue.len() {
        0 => SharedString::new(),
        1 => format!("1 track · {}", clock(seconds)).into(),
        n => format!("{n} tracks · {}", clock(seconds)).into(),
    };
    (ModelRc::new(VecModel::from(rows)), total)
}
