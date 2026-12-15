//! The track list's rows: data, notices, filling and sorting.

use super::*;

impl Browser {
    /// The tracks of the selected node, with Spotify tracks matched to the
    /// collection.
    pub(super) fn row_data(&self) -> Vec<RowData<'_>> {
        let local = |id: usize| {
            let t = &self.library[id];
            RowData {
                title: &t.title,
                artist: t.artist.clone(),
                album: &t.album,
                genre: &t.genre,
                bpm: t.bpm,
                key: &t.key,
                duration: t.duration,
                rating: t.rating,
                local: Some(id),
                stream: None,
                list: Default::default(),
            }
        };
        // An imported list with streamed tracks standing in it: those the
        // collection has now show as its tracks.
        if let Some(placed) = &self.placed.entries {
            let found = self.placed_matches();
            let lists = &self.placed.lists;
            return placed
                .iter()
                .zip(lists)
                .map(|(p, &list)| RowData {
                    list,
                    ..match *p {
                        streamed::Placed::Track(i) => local(i),
                        streamed::Placed::Streamed(n) => match found[n] {
                            Some(id) => RowData {
                                stream: Some(n),
                                ..local(id)
                            },
                            None => {
                                let t = &self.placed.tracks[n].1;
                                RowData {
                                    title: &t.title,
                                    artist: t.artist(),
                                    album: &t.album,
                                    genre: "",
                                    bpm: t.bpm,
                                    key: &t.key,
                                    duration: t.duration,
                                    rating: 0,
                                    local: None,
                                    stream: Some(n),
                                    list: Default::default(),
                                }
                            }
                        },
                    }
                })
                .collect();
        }
        // One of the DJ's lists or a history session: each track with its
        // place, and in a session when it was played.
        if let (Some(Contents::Playlist(id)), Some(db)) = (
            self.nodes.get(self.current_node).map(|n| &n.contents),
            &self.db,
        ) {
            let history = self.nodes[self.current_node].history;
            let tracks = db.playlist_tracks(*id).unwrap_or_default();
            let times = if history {
                db.playlist_times(*id).unwrap_or_default()
            } else {
                Vec::new()
            };
            return tracks
                .into_iter()
                .enumerate()
                .filter_map(|(n, t)| {
                    let i = *self.index_of.get(&t)?;
                    Some(RowData {
                        list: columns::InList {
                            order: n + 1,
                            played_at: times.get(n).copied().flatten(),
                            set_start: false,
                        },
                        ..local(i)
                    })
                })
                .collect();
        }
        // A day of history: its sets one after another, numbered through,
        // each set after the first marked where it starts.
        if let (Some(Contents::HistoryDay(sets)), Some(db)) = (
            self.nodes.get(self.current_node).map(|n| &n.contents),
            &self.db,
        ) {
            let mut rows = Vec::new();
            for (s, id) in sets.iter().enumerate() {
                let tracks = db.playlist_tracks(*id).unwrap_or_default();
                let times = db
                    .playlist_times(*id)
                    .ok()
                    .filter(|t| t.len() == tracks.len())
                    .unwrap_or_default();
                let mut first = s > 0;
                for (n, t) in tracks.into_iter().enumerate() {
                    let Some(&i) = self.index_of.get(&t) else {
                        continue;
                    };
                    rows.push(RowData {
                        list: columns::InList {
                            order: rows.len() + 1,
                            played_at: times.get(n).copied().flatten(),
                            set_start: std::mem::take(&mut first),
                        },
                        ..local(i)
                    });
                }
            }
            return rows;
        }
        let Some(key) = self.current_playlist() else {
            return self
                .node_tracks(self.current_node)
                .into_iter()
                .map(local)
                .collect();
        };
        let Some(tracks) = self.shown_stream().and_then(|st| st.state.tracks.get(key)) else {
            return Vec::new();
        };
        tracks
            .iter()
            .zip(self.spotify_matches(tracks))
            .enumerate()
            .map(|(n, (sp, found))| {
                match found {
                    // Show what Spotify calls it, with what the collection knows.
                    Some(id) => RowData {
                        title: &sp.title,
                        artist: sp.artist(),
                        album: &sp.album,
                        duration: sp.duration,
                        stream: Some(n),
                        ..local(id)
                    },
                    None => RowData {
                        title: &sp.title,
                        artist: sp.artist(),
                        album: &sp.album,
                        genre: "",
                        bpm: sp.bpm,
                        key: &sp.key,
                        duration: sp.duration,
                        rating: 0,
                        local: None,
                        stream: Some(n),
                        list: Default::default(),
                    },
                }
            })
            .collect()
    }

    /// What the list says instead of rows while a playlist loads or fails.
    pub(super) fn list_notice(&self) -> String {
        if matches!(self.tree, ALBUMS | MIXED_SETS) && self.nodes.is_empty() {
            return if self.tree == ALBUMS {
                "Choose your albums folder in Settings › Library."
            } else {
                "Choose your Recordings folder in Settings › Library. It holds your own recordings and other DJ mixes."
            }
            .into();
        }
        if self.tree == FILES {
            let f = &self.files;
            return if self.nodes.is_empty() {
                "No folders to show.".into()
            } else if f.dir.is_none() {
                "Pick a folder on the left.".into()
            } else if f.paths.is_empty() && f.reading {
                "Reading…".into()
            } else if f.paths.is_empty() && f.recursive {
                "No music in this folder or its subfolders.".into()
            } else if f.paths.is_empty() {
                "No music in this folder. Turn on Include subfolders to see what's below it.".into()
            } else {
                String::new()
            };
        }
        let Some(key) = self.current_playlist() else {
            return String::new();
        };
        let Some(st) = self.shown_stream().map(|st| &st.state) else {
            return String::new();
        };
        if let Some(e) = st.errors.get(key) {
            e.clone()
        } else if st.loading.contains(key) && !st.tracks.contains_key(key) {
            "Loading…".into()
        } else if st.tracks.get(key).is_some_and(|t| t.is_empty()) {
            "This playlist is empty.".into()
        } else {
            String::new()
        }
    }

    /// Whether the list shows near misses because nothing matched the
    /// search as typed.
    pub(super) fn set_close_matches(&self, close: bool) {
        if let Some(app) = self.app.upgrade() {
            app.global::<LibraryEdit>().set_close_matches(close);
        }
    }

    pub(super) fn refresh_rows(&mut self) {
        self.fill_rows();
        self.follow_view();
    }

    pub(super) fn fill_rows(&mut self) {
        if let Some(app) = self.app.upgrade() {
            app.global::<WantedUi>().set_shown(self.shows_wanted());
        }
        if self.shows_store_rows() {
            self.set_close_matches(false);
            // The Quarantine page has Library Health's columns.
            if self.shows_quarantine() {
                self.follow_list_sort();
            }
            self.refresh_store_rows();
            return;
        }
        self.load_placed();
        self.follow_list_sort();
        // Collection tracks are searched with the full syntax, filters
        // included; Spotify tracks the collection doesn't have, by their
        // names, and only while nothing is filtered.
        let q = Query::parse(&self.full_search());
        let cx = self.context();
        let needle = query::fold(&self.search);
        let filtering = self.filtering();
        let all = self.row_data();
        // What the service found for the words is listed as it came.
        let found = self.shows_catalog_search();
        let keep = |q: &Query, r: &RowData| match r.local {
            _ if q.is_empty() || found => true,
            Some(id) => q.matches(&self.library[id], &self.indexed[id], &cx),
            None if filtering => false,
            None => [r.title, &r.artist, r.album]
                .iter()
                .any(|t| query::fold(t).contains(&needle)),
        };
        let mut kept: Vec<bool> = all.iter().map(|r| keep(&q, r)).collect();
        // Nothing as typed: a letter off, and the count says so.
        let mut close = false;
        if !self.search.trim().is_empty() && !kept.contains(&true) {
            if let Some(loose) = q.loosened() {
                kept = all.iter().map(|r| keep(&loose, r)).collect();
                close = kept.contains(&true);
            }
        }
        self.set_close_matches(close);
        let mut data: Vec<RowData> = all
            .into_iter()
            .zip(kept)
            .filter_map(|(r, k)| k.then_some(r))
            .collect();
        // A Spotify playlist keeps its own order until a column is clicked.
        // So does a folder in Files, in file name order, and an album.
        // Copies stay in their groups, the one kept first.
        let dupes = self.dupe_view();
        let keep_order = ((self.current_playlist().is_some()
            || self.placed.entries.is_some()
            || matches!(self.tree, FILES | ALBUMS | MIXED_SETS))
            && self.sort_column < 0)
            || dupes.is_some();
        let fade = dupes.map(|case| self.dupe_faded(case)).unwrap_or_default();
        if !keep_order {
            let library = &self.library;
            data.sort_by(|a, b| {
                use std::cmp::Ordering;
                let o = match self.sort_column {
                    columns::ARTIST => a.artist.cmp(&b.artist),
                    columns::TITLE_ID => a.title.cmp(b.title),
                    columns::ALBUM => a.album.cmp(b.album),
                    columns::GENRE => a.genre.cmp(b.genre),
                    columns::BPM => a.bpm.total_cmp(&b.bpm),
                    columns::KEY_ID => columns::key_order(a.key, self.camelot)
                        .cmp(&columns::key_order(b.key, self.camelot)),
                    columns::LENGTH => a.duration.total_cmp(&b.duration),
                    columns::RATING_ID => a.rating.cmp(&b.rating),
                    columns::ORDER => a.list.order.cmp(&b.list.order),
                    columns::PLAYED_AT => a.list.played_at.cmp(&b.list.played_at),
                    // What only the collection knows: Spotify tracks it
                    // doesn't have go last.
                    columns::CRATES => {
                        let names = |r: &RowData| {
                            r.local
                                .and_then(|i| self.crates.get(&library[i].id))
                                .map(|c| c.join(", "))
                                .unwrap_or_default()
                        };
                        let (x, y) = (names(a), names(b));
                        // Tracks in no crate last.
                        (x.is_empty(), x.to_lowercase()).cmp(&(y.is_empty(), y.to_lowercase()))
                    }
                    id => match (a.local, b.local) {
                        (Some(x), Some(y)) => columns::compare(id, &library[x], &library[y]),
                        (Some(_), None) => Ordering::Less,
                        (None, Some(_)) => Ordering::Greater,
                        (None, None) => Ordering::Equal,
                    },
                };
                if self.ascending {
                    o
                } else {
                    o.reverse()
                }
            });
        }
        let art = &self.art;
        let library = &self.library;
        let ids = self.columns.ids();
        let rows: Vec<TrackRow> = data
            .iter()
            .map(|r| {
                let cover = r.local.and_then(|id| art.get(&library[id]));
                let color = r.local.and_then(|id| library[id].info.color);
                // From what is known already; the rows in view look at the
                // disk in `show_hq_marks`.
                let (hq_state, hq) = r
                    .local
                    .map_or((0, 0.0), |id| self.hq_mark(&library[id], &mut 0));
                let row = TrackRow {
                    has_cover: cover.is_some(),
                    cover: cover.unwrap_or_default(),
                    title: r.title.into(),
                    artist: r.artist.clone().into(),
                    album: r.album.into(),
                    genre: r.genre.into(),
                    length: short_time(r.duration),
                    // ~ marks a grid in tempo sections, as VirtualDJ does.
                    bpm: if r.bpm > 0.0 {
                        let sections = r.local.is_some_and(|id| library[id].grid.is_dynamic());
                        format!("{}{:.1}", if sections { "~" } else { "" }, r.bpm).into()
                    } else {
                        SharedString::new()
                    },
                    key: show_key(r.key, self.camelot).into(),
                    key_match: self.mixes_with_deck(r.key),
                    key_wheel: key_wheel(r.key),
                    key_shift: self.key_shift_to_deck(r.key),
                    rating: r.rating as i32,
                    deck: r
                        .local
                        .and_then(|id| {
                            let id = self.library[id].id;
                            self.loaded.iter().position(|l| *l == Some(id))
                        })
                        .map(|d| d as i32)
                        .unwrap_or(-1),
                    available: r.local.is_some(),
                    missing: r.local.is_some_and(|id| library[id].info.missing),
                    has_color: color.is_some(),
                    color: color
                        .map(|c| {
                            slint::Color::from_rgb_u8((c >> 16) as u8, (c >> 8) as u8, c as u8)
                        })
                        .unwrap_or_default(),
                    action: SharedString::new(),
                    cells: Default::default(),
                    wave: Default::default(),
                    has_wave: false,
                    cues: Default::default(),
                    analysing: 0,
                    hq_state,
                    hq,
                    unanalysed: r.local.is_some_and(|id| unanalysed(&library[id])),
                    fade: r.local.is_some_and(|id| fade.contains(&library[id].id)),
                    streamed: r.stream.is_some(),
                    // Only while the day is in play order.
                    set_start: r.list.set_start && self.sort_column == columns::ORDER,
                    played: r
                        .local
                        .map(|id| self.played.time_of(library[id].id))
                        .unwrap_or_default()
                        .into(),
                    // Filled in by `show_row_fetches`.
                    fetching: false,
                    fetch: 0.0,
                    fetch_failed: false,
                };
                let crates = r.local.and_then(|id| self.crates.get(&library[id].id));
                TrackRow {
                    cells: columns::row_cells(
                        &ids,
                        &row,
                        r.local.map(|id| &*library[id]),
                        crates.map(Vec::as_slice),
                        r.list,
                        r.local.map_or_else(Default::default, |id| {
                            self.prep_facts(&library[id], &ids)
                        }),
                    ),
                    ..row
                }
            })
            .collect();
        let total: f64 = data.iter().map(|r| r.duration).sum();
        let mut summary = total_time(total);
        if (self.current_playlist().is_some() || self.placed.entries.is_some()) && !data.is_empty()
        {
            let have = data.iter().filter(|r| r.local.is_some()).count();
            summary = format!("{summary} · {have} in your library");
        }
        if let Some(note) = self.export_note() {
            summary = format!("{summary} · {note}");
        }
        if self.tree == FILES && self.files.reading && !data.is_empty() {
            summary = format!(
                "{summary} · reading {} of {}…",
                data.len(),
                self.files.paths.len()
            );
        }
        let notice = self.list_notice();
        let streams: Vec<Option<usize>> = data.iter().map(|r| r.stream).collect();
        let picked = self.picked_tracks();
        self.rows = data.iter().map(|r| r.local).collect();
        self.stream_rows = streams;
        // The same tracks stay picked, where the list still shows them.
        self.repick(&picked);
        if let Some(app) = self.app.upgrade() {
            let current = app.get_current_track();
            app.set_folder_duration(summary.into());
            app.set_list_notice(notice.into());
            self.list.set_vec(rows);
            self.wave_rows.clear();
            self.fill_waves();
            self.analysis_shown.marks.clear();
            self.mark_analysis_rows();
            app.set_tracks(ModelRc::from(self.list.clone()));
            // Copies are listed in their groups, whatever the sort.
            app.set_sort_column(if dupes.is_some() {
                -1
            } else {
                self.sort_column
            });
            app.set_sort_ascending(self.ascending);
            if current >= self.rows.len() as i32 {
                app.set_current_track(-1);
            }
        }
        self.refresh_album_ui();
        // A check's page counts the tracks listed, so it follows the list.
        if self.shown_check().is_some() {
            self.refresh_health_ui();
        }
    }

    /// Sets the sort and columns up for the node shown: one of the DJ's
    /// lists or a history session opens in its own order, and a session
    /// shows its own columns (the play order and times first).
    pub(super) fn follow_list_sort(&mut self) {
        let node = self.nodes.get(self.current_node);
        let list = node
            .and_then(|n| match &n.contents {
                // A crate has no order of its own: it keeps the collection's sort.
                Contents::Playlist(_) if n.kind == KIND_CRATE => None,
                Contents::Playlist(id) => Some(*id),
                // Keyed apart from the lists by its first set.
                Contents::HistoryDay(sets) => sets.first().map(|id| -id),
                _ => None,
            })
            .filter(|_| self.tree == COLLECTION);
        let history = list.is_some() && node.is_some_and(|n| n.history);
        let prep = self.prep_stash.is_some()
            || node.is_some_and(|n| matches!(n.contents, Contents::Stage(Stage::Triage)));
        let area = self.health_view
            && node.is_some_and(|n| {
                matches!(
                    n.contents,
                    Contents::Health(Some(_))
                        | Contents::Area(_)
                        | Contents::Ignored
                        | Contents::Quarantine
                )
            });
        let kind = if history {
            columns::Columns::History
        } else if area {
            columns::Columns::Health
        } else if prep {
            columns::Columns::Prep
        } else {
            columns::Columns::Lists
        };
        if self.columns.show(kind) {
            self.refresh_column_ui();
        }
        if self.tree != COLLECTION || list == self.sorted_list {
            return;
        }
        match (self.sorted_list, list) {
            (None, Some(_)) => {
                self.view_sort = (self.sort_column, self.ascending);
                (self.sort_column, self.ascending) = (columns::ORDER, true);
            }
            (Some(_), Some(_)) => (self.sort_column, self.ascending) = (columns::ORDER, true),
            (Some(_), None) => (self.sort_column, self.ascending) = self.view_sort,
            (None, None) => {}
        }
        self.sorted_list = list;
    }

    /// Lists the rows again, re-sorted, with the selected track still
    /// selected at its new place (the list then scrolls to it).
    pub(super) fn refresh_rows_keeping_current(&mut self) {
        let app = match self.app.upgrade() {
            Some(app) if self.shows_wanted() => return self.resort_wanted(&app),
            Some(app) if !self.shows_store_rows() => app,
            _ => return self.refresh_rows(),
        };
        let current = usize::try_from(app.get_current_track()).ok();
        // A collection track by its entry; any other row by its names.
        let names = |r: &TrackRow| (r.title.clone(), r.artist.clone(), r.album.clone());
        let was = current.and_then(|i| Some((*self.rows.get(i)?, self.list.row_data(i)?)));
        self.refresh_rows();
        let Some((local, row)) = was else {
            return;
        };
        let at = match local {
            Some(id) => self.rows.iter().position(|r| *r == Some(id)),
            None => (0..self.list.row_count()).find(|&i| {
                self.rows[i].is_none()
                    && self
                        .list
                        .row_data(i)
                        .is_some_and(|r| names(&r) == names(&row))
            }),
        };
        app.set_current_track(at.map_or(-1, |i| i as i32));
    }
}
