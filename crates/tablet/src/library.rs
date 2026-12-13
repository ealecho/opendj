//! The library under the decks, in the desktop's parts (rail, tree, track
//! list, side panel): the folder's tracks, its subfolders in the tree.
//! There is no library database on the tablet: the tree is All Tracks and
//! the music folder's folders, and the list is the tracks in the one open.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use opendj_engine::Track;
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

/// What the tree shows and which tracks are listed.
#[derive(Default)]
pub struct Listing {
    /// The music folder's folders that hold tracks, by path below it.
    folders: Vec<PathBuf>,
    /// The open one: 0 All Tracks, else 1 + its index in `folders`.
    pub current: usize,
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
}

impl Listing {
    /// Finds the folders again after a scan, keeping the open one.
    pub fn refresh(&mut self, root: &Path, tracks: &[Arc<Track>]) {
        let open = self
            .current
            .checked_sub(1)
            .and_then(|i| self.folders.get(i).cloned());
        let found: BTreeSet<PathBuf> = tracks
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
        self.folders = found.into_iter().collect();
        self.current = open
            .and_then(|o| self.folders.iter().position(|f| *f == o))
            .map_or(0, |i| i + 1);
        self.list(root, tracks);
    }

    /// Opens tree row `row`.
    pub fn open(&mut self, row: usize, root: &Path, tracks: &[Arc<Track>]) {
        if row <= self.folders.len() {
            self.current = row;
            self.list(root, tracks);
        }
    }

    /// Updates the live search filter and re-lists the open folder.
    pub fn set_query(&mut self, query: &str, root: &Path, tracks: &[Arc<Track>]) {
        self.query = query.trim().to_lowercase();
        self.list(root, tracks);
    }

    fn list(&mut self, root: &Path, tracks: &[Arc<Track>]) {
        let folder = self
            .current
            .checked_sub(1)
            .and_then(|i| self.folders.get(i));
        let q = self.query.as_str();
        self.shown = (0..tracks.len())
            .filter(|&i| {
                let in_folder = folder.is_none_or(|f| {
                    path_of(&tracks[i])
                        .and_then(|p| p.strip_prefix(root).ok())
                        .is_some_and(|p| p.starts_with(f))
                });
                if !in_folder {
                    return false;
                }
                if q.is_empty() {
                    return true;
                }
                let t = &tracks[i];
                t.title.to_lowercase().contains(q)
                    || t.artist.to_lowercase().contains(q)
                    || t.key.to_lowercase().contains(q)
                    || (t.bpm > 0.0 && format!("{:.0}", t.bpm).contains(q))
            })
            .collect();
        self.sort(tracks);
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

    /// The open folder's name, for the list's header.
    pub fn name(&self) -> String {
        match self
            .current
            .checked_sub(1)
            .and_then(|i| self.folders.get(i))
        {
            Some(f) => f.display().to_string(),
            None => "All Tracks".into(),
        }
    }

    /// The tree: All Tracks, then each folder (nested ones indented).
    pub fn tree(&self) -> ModelRc<Folder> {
        let mut rows = vec![Folder {
            name: "All Tracks".into(),
            kind: 0,
            count: -1,
            ..Default::default()
        }];
        rows.extend(self.folders.iter().map(|f| {
            Folder {
                name: f
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default()
                    .into(),
                depth: f.components().count() as i32 - 1,
                kind: 1,
                count: -1,
                ..Default::default()
            }
        }));
        ModelRc::new(VecModel::from(rows))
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
