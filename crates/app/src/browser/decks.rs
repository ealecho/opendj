//! The browser and the decks: ratings, history, plays, drops, loading,
//! controller browsing, samples and learned analysis.

use super::*;

impl Browser {
    /// Rates the rows picked in the track list (all of them when `first`
    /// is one of several picked).
    pub fn rate_rows(&mut self, first: usize, last: usize, rating: u8) {
        let tracks = self.chosen_tracks(first, last);
        self.change_tracks(&tracks, |t, db| {
            t.rating = rating;
            if let Some(Err(e)) = db.map(|db| db.set_rating(t.id, rating)) {
                eprintln!("can't save the rating: {e}");
            }
        });
    }

    /// Gives the rows picked in the track list (all of them when `first`
    /// is one of several picked) a color, or none.
    pub fn color_rows(&mut self, first: usize, last: usize, color: Option<u32>) {
        let tracks = self.chosen_tracks(first, last);
        self.change_tracks(&tracks, |t, db| {
            t.info.color = color;
            if let Some(Err(e)) = db.map(|db| db.set_color(t.id, color)) {
                eprintln!("can't save the color: {e}");
            }
        });
    }

    /// Rates the track loaded on `deck`; false when there's none.
    pub fn rate_deck(&mut self, deck: usize, rating: u8) -> bool {
        let Some(index) = self.deck_track(deck) else {
            return false;
        };
        self.adopt(&[index]);
        let mut t = (*self.library[index]).clone();
        t.rating = rating;
        if let Some(Err(e)) = self.db.as_ref().map(|db| db.set_rating(t.id, rating)) {
            eprintln!("can't save the rating: {e}");
        }
        self.library[index] = Arc::new(t);
        self.refresh_rows();
        true
    }

    /// Switches the sidebar between the library tree and the history.
    pub(super) fn show_history(&mut self, on: bool) {
        if on == self.history_tab {
            return;
        }
        self.park_view();
        self.history_tab = on;
        std::mem::swap(&mut self.current_node, &mut self.other_tab_node);
        if self
            .nodes
            .get(self.current_node)
            .is_none_or(|n| n.history != on)
        {
            self.current_node = self.first_node(on);
        }
        if let Some(app) = self.app.upgrade() {
            app.set_current_track(-1);
        }
        self.refresh_tree();
        self.refresh_rows();
    }

    /// Saves what changed on the decks: hot cues the DJ set or cleared, beat
    /// grids found by analysis or edited, and tracks played long enough to
    /// count. `dt` is the time since the last call. Called every frame.
    pub fn keep(&mut self, loaded: &[Option<Arc<Track>>], dt: f64) {
        if !self.saved() {
            return;
        }
        let mut changed = false;
        let mut cues_changed = false;
        for (d, t) in loaded.iter().enumerate().take(NUM_DECKS) {
            let Some(t) = t.as_ref() else {
                self.watch[d] = CueWatch::default();
                continue;
            };
            if opendj_library::row_id(t.id).is_none() {
                continue;
            }
            if self.watch[d].track.map(|(id, _)| id) != Some(t.id) {
                self.watch[d] = CueWatch {
                    track: Some((t.id, std::time::Instant::now())),
                    saved: t.info.hotcues.clone(),
                    ..Default::default()
                };
                self.note_load(d, t.id);
            }
            let w = &mut self.watch[d];
            // The engine sets the new track's cues as it loads; wait for that.
            let settled = w
                .track
                .is_some_and(|(_, at)| at.elapsed() > std::time::Duration::from_millis(500));
            if settled {
                self.place_smart_cues(d, t);
                let w = &mut self.watch[d];
                let pads = self.hotcues[d].len();
                let mut now: Vec<Hotcue> = self.hotcues[d]
                    .iter()
                    .enumerate()
                    .filter(|(_, (enabled, _, _))| enabled.get_bool())
                    .map(|(n, (_, pos, end))| {
                        let seconds = pos.get();
                        let end = Some(end.get()).filter(|&e| e > seconds);
                        // Keep a cue's name and color while it stays where
                        // it was.
                        let kept = w
                            .saved
                            .iter()
                            .chain(&w.smart)
                            .find(|c| c.number == n && (c.seconds - seconds).abs() < 1e-6);
                        Hotcue {
                            number: n,
                            seconds,
                            name: kept.map(|c| c.name.clone()).unwrap_or_default(),
                            end,
                            color: kept.and_then(|c| c.color),
                        }
                    })
                    .collect();
                // Cues the deck has no pad for (memory cues, and hot cues
                // past the last pad) stay as they were.
                now.extend(w.saved.iter().filter(|c| c.number >= pads).cloned());
                smart_cues::settle(w, &mut now);
                if now != w.saved {
                    w.saved = now.clone();
                    if let Some(db) = &mut self.db {
                        if let Err(e) = db.save_cues(t.id, &now) {
                            eprintln!("can't save the cues: {e}");
                        }
                    }
                    if let Some(&i) = self.index_of.get(&t.id) {
                        let mut e = (*self.library[i]).clone();
                        e.info.hotcues = now;
                        self.library[i] = Arc::new(e);
                        // The Cues column counts them.
                        cues_changed = true;
                    }
                }
            }
            let w = &mut self.watch[d];
            if self.play[d].get_bool() && !w.recorded && self.played.heard(d) {
                w.played += dt;
                if w.played >= PLAYED_AFTER {
                    w.recorded = true;
                    self.record_play(t.id);
                    changed = true;
                }
            }
        }
        self.keep_played(dt);
        if changed || cues_changed {
            self.refresh_rows_keeping_current();
        }
    }

    /// Adds a played track to this session's history.
    pub(super) fn record_play(&mut self, id: usize) {
        let Some(db) = &mut self.db else { return };
        let now = history::now();
        if self
            .last_play
            .is_some_and(|last| history::new_set(last, now))
        {
            self.session = None;
            self.played.at.clear();
        }
        self.last_play = Some(now);
        if self.session.is_none() {
            let name = chrono::Local::now()
                .format("%a %e %b %Y, %H:%M")
                .to_string();
            match db.start_session(&name) {
                Ok(s) => self.session = Some(s),
                Err(e) => eprintln!("can't start the history: {e}"),
            }
            let selected = self.nodes.get(self.current_node).and_then(|n| n.playlist);
            self.reload_tree(selected);
        }
        let Some(db) = &mut self.db else { return };
        if let Err(e) = db.record_play(self.session, id) {
            eprintln!("can't record the play: {e}");
        }
        self.mark_played(id, now);
        if let Some(&i) = self.index_of.get(&id) {
            let mut e = (*self.library[i]).clone();
            e.info.play_count += 1;
            self.library[i] = Arc::new(e);
        }
    }

    pub(super) fn side_tab(&self) -> usize {
        let tab = self.app.upgrade().map(|a| a.get_side_tab()).unwrap_or(0);
        // The track lists past Info; the other tabs fill themselves.
        if tab == sidelist::PLAYLIST_TAB as i32 || tab == TONIGHT_TAB as i32 {
            return tab as usize;
        }
        tab.clamp(0, info::INFO_TAB as i32) as usize
    }

    /// Loads onto a deck that is not playing, preferring deck A.
    pub(super) fn load_dropped(&mut self, deck: usize, data: &DataTransfer) {
        if deck >= NUM_DECKS {
            return;
        }
        // A deck's own cover dropped back on it changes nothing.
        if dragged(data) == Some(Dragged::Deck(deck)) {
            return;
        }
        if let Some(id) = self.dropped_track(data) {
            self.engine.load_track(deck, self.library[id].clone());
            return;
        }
        // A streamed track the collection hasn't got: fetched to play here.
        if let Some(Dragged::Rows(first, _)) = dragged(data) {
            if self.rows.get(first).is_some_and(Option::is_none) {
                if let Some((t, service)) = self.stream_row(first) {
                    self.play_stream(&t, &service, Some(deck));
                }
            }
        }
    }

    /// The playable tracks of list rows `first..=last`, in order, taken into
    /// the library.
    pub(super) fn playable_rows(&mut self, first: usize, last: usize) -> Vec<usize> {
        let ids: Vec<usize> = self
            .chosen_tracks(first, last)
            .into_iter()
            .filter(|&id| self.playable(id))
            .collect();
        self.adopt(&ids);
        ids
    }

    /// The library tracks a drop carries: the rows of the list it names, or
    /// an audio file from outside.
    pub(crate) fn dropped_tracks(&mut self, data: &DataTransfer) -> Vec<usize> {
        match dragged(data) {
            Some(Dragged::Rows(first, last)) => self.playable_rows(first, last),
            Some(Dragged::Side(tab, first, last)) => {
                let ids: Vec<usize> = self
                    .side_ids_of(tab)
                    .into_iter()
                    .skip(first)
                    .take(last + 1 - first)
                    .flatten()
                    .collect();
                self.adopt(&ids);
                ids
            }
            Some(Dragged::Deck(deck)) => self.deck_track(deck).into_iter().collect(),
            None => self.dropped_track(data).into_iter().collect(),
        }
    }

    /// The library track loaded on `deck`.
    pub(super) fn deck_track(&self, deck: usize) -> Option<usize> {
        self.index_of
            .get(&self.loaded.get(deck).copied().flatten()?)
            .copied()
    }

    /// The library track a drop carries: the first of the rows it names, a
    /// deck's track, or an audio file from outside, which joins the library.
    pub(super) fn dropped_track(&mut self, data: &DataTransfer) -> Option<usize> {
        if let Some(Dragged::Rows(row, _)) = dragged(data) {
            match self.rows.get(row) {
                Some(&Some(id)) if self.playable(id) => {
                    self.adopt(&[id]);
                    Some(id)
                }
                _ => None,
            }
        } else if dragged(data).is_some() {
            self.dropped_tracks(data).first().copied()
        } else if let Some(path) = dropped_file(data) {
            // A file from outside the collection joins the library so the
            // deck markers and reloading work as for any other track.
            if let Some(&i) = self.path_index.get(&path) {
                self.adopt(&[i]);
                return Some(i);
            }
            let index = self.library.len();
            let mut track = read_track(index, &path);
            if self.saved() {
                if let Some(db) = &mut self.db {
                    match db.add_file(&track) {
                        Ok(t) => track = t,
                        Err(e) => eprintln!("can't add {} to the library: {e}", path.display()),
                    }
                }
            }
            Some(if let Some(&i) = self.index_of.get(&track.id) {
                i
            } else {
                self.push_track(track)
            })
        } else {
            None
        }
    }

    /// Whether the folder picked in the tree is open.
    pub(super) fn picked_folder_open(&self, app: &AppWindow) -> bool {
        // Jam's column has no folders.
        if app.global::<StoreUi>().get_source() == INSTRUMENTS {
            return false;
        }
        self.visible_nodes.contains(&self.current_node)
            && self.navigation_row(self.current_node).children == 2
    }

    /// Acts on library controls set by controller mappings: browsing,
    /// switching between folders and tracks, loading. Called every frame.
    pub fn poll_controllers(&mut self, app: &AppWindow) {
        self.settle_rail(false);
        if take(&self.lib.show_linked) > 0.0 {
            app.set_side_panel_visible(true);
            app.set_side_tab(LINKED_TAB as i32);
        }
        {
            let request = app.global::<BrowserFocus>().get_request();
            let on_presets = self.lib.focus_on_presets.clone();
            if request != self.focus_request {
                self.focus_request = request;
                on_presets.set(0.0);
            }
            self.browse_library(app, 0);
            // Controllers following the focus browse the library unless
            // the preset picker has it.
            if on_presets.get() < 0.5 {
                self.browse_library(app, 1);
            }
            self.show_browse_item(app, on_presets.get() < 0.5);
        }
        // Preserve direction: forward and backward have the same meaning as
        // Right and Left in the keyboard scopes, including leaf-to-content.
        let forward = take(&self.lib.focus[0]).round() as i32;
        let backward = take(&self.lib.focus[1]).round() as i32;
        let relative = take(&self.lib.focus[2]).round() as i32;
        for _ in 0..forward.max(0) {
            // A browse press steps right, as → does. From the tracks, where →
            // has nowhere to go, it goes back to the folders: mappings with
            // one press and no Shift+press still get from one to the other.
            if app.global::<BrowserFocus>().get_pane() == BrowserPane::Content {
                app.global::<BrowserFocus>()
                    .invoke_focus(BrowserPane::Folders);
            } else {
                self.navigate_browser(3, 1);
            }
        }
        for _ in 0..backward.max(0) {
            // A Shift+press steps left, as ← does, except in the folders:
            // it closes an open folder, and otherwise goes straight to the
            // rail instead of up one folder at a time, since turning the
            // knob already reaches the parents.
            let focus = app.global::<BrowserFocus>();
            if focus.get_pane() == BrowserPane::Folders && !self.picked_folder_open(app) {
                focus.invoke_focus(BrowserPane::Sources);
            } else {
                self.navigate_browser(2, 1);
            }
        }
        for _ in 0..relative.saturating_abs() {
            self.navigate_browser(if relative > 0 { 3 } else { 2 }, 1);
        }
        let steps = self
            .lib
            .steps
            .iter()
            .map(|(c, sign)| take(c) * sign)
            .sum::<f64>()
            .round() as i32;
        if steps != 0 {
            self.navigate_browser(if steps > 0 { 1 } else { 0 }, steps.saturating_abs());
        }
        let folder_steps = self
            .lib
            .folder_steps
            .iter()
            .map(|(c, sign)| take(c) * sign)
            .sum::<f64>()
            .round() as i32;
        if folder_steps != 0 {
            app.global::<BrowserFocus>()
                .invoke_focus(BrowserPane::Folders);
            self.navigate_browser(
                if folder_steps > 0 { 1 } else { 0 },
                folder_steps.saturating_abs(),
            );
        }
        self.folders_focused = app.global::<BrowserFocus>().get_pane() == BrowserPane::Folders;
        app.set_folders_focused(self.folders_focused);

        let selected = usize::try_from(app.get_current_track())
            .ok()
            .and_then(|r| self.rows.get(r).copied().flatten());
        let pane = app.global::<BrowserFocus>().get_pane();
        if pane != BrowserPane::Sources {
            let widget = if pane == BrowserPane::Folders {
                2.0
            } else {
                3.0
            };
            if self.lib.focused_widget.get() != widget {
                self.lib.focused_widget.set(widget);
            }
        }
        let go = take(&self.lib.go_to_item) > 0.0;
        if take(&self.lib.toggle_folder) > 0.0 {
            if app.global::<StoreUi>().get_source() == INSTRUMENTS {
                // Jam's column has no folders to open.
            } else if let Some(row) = self
                .visible_nodes
                .iter()
                .position(|&n| n == self.current_node)
            {
                self.toggle_folder_row(row);
            }
        }
        let load_first = take(&self.lib.load_first_stopped) > 0.0;
        if go && pane != BrowserPane::Content {
            self.navigate_browser(3, 1);
        } else if (go || load_first) && selected.is_some() {
            self.adopt(&[selected.unwrap()]);
            self.load_to_free_deck(selected.unwrap());
        }
        for d in 0..NUM_DECKS {
            let load = take(&self.lib.load[d]) > 0.0;
            let and_play = take(&self.lib.load_and_play[d]) > 0.0;
            if let (Some(id), true) = (selected.filter(|&i| self.playable(i)), load || and_play) {
                self.adopt(&[id]);
                if self.engine.load_track(d, self.library[id].clone()) {
                    self.play_when_loaded[d] = and_play.then_some(id);
                }
            }
        }
        let pressed: Vec<bool> = self
            .lib
            .add_to_automix
            .iter()
            .map(|c| take(c) > 0.0)
            .collect();
        for (i, pressed) in pressed.into_iter().enumerate() {
            if let (true, Some(id)) = (pressed, selected) {
                self.adopt(&[id]);
                if i == 0 {
                    self.side[0].push(id);
                } else {
                    self.side[0].insert(0, id);
                }
                self.refresh_side();
            }
        }
    }

    /// Whether a drag carries something a sampler pad takes: a track or an
    /// audio file.
    pub fn accepts_sample(data: &DataTransfer) -> bool {
        dragged(data).is_some() || dropped_file(data).is_some()
    }

    /// The audio file a drop on a sampler pad carries, with a name for the
    /// pad: a track's title, or a file's name. Tracks stay where they are in
    /// the library and files from outside don't join it.
    pub fn dropped_sample(&self, data: &DataTransfer) -> Option<(PathBuf, String)> {
        let id = match dragged(data) {
            Some(Dragged::Rows(row, _)) => self.rows.get(row).copied().flatten(),
            Some(Dragged::Side(tab, first, _)) => {
                self.side_ids_of(tab).get(first).copied().flatten()
            }
            Some(Dragged::Deck(deck)) => self.deck_track(deck),
            None => {
                let path = dropped_file(data)?;
                let name = file_stem(&path);
                return Some((path, name));
            }
        }?;
        self.sample_of(id)
    }

    /// The track selected in the list, as a sampler sample.
    pub fn selected_sample(&self, app: &AppWindow) -> Option<(PathBuf, String)> {
        let id = usize::try_from(app.get_current_track())
            .ok()
            .and_then(|r| self.rows.get(r).copied().flatten())?;
        self.sample_of(id)
    }

    pub(super) fn sample_of(&self, id: usize) -> Option<(PathBuf, String)> {
        let t = self.library.get(id).filter(|_| self.playable(id))?;
        let opendj_engine::Source::File(path) = &t.source else {
            return None;
        };
        let name = if t.title.is_empty() {
            file_stem(path)
        } else {
            t.title.clone()
        };
        Some((path.clone(), name))
    }

    /// Whether the track at `index` of the library can load: its file is there.
    pub(super) fn playable(&self, index: usize) -> bool {
        self.library.get(index).is_some_and(|t| !t.info.missing)
    }

    /// Loads the collection track with id `id` onto `deck`, as the LOAD
    /// buttons do (for the phone remote). False when it isn't there or its
    /// file is missing.
    pub fn load_id_onto(&mut self, deck: usize, id: usize) -> bool {
        let Some(&index) = self.index_of.get(&id) else {
            return false;
        };
        if deck >= NUM_DECKS || !self.playable(index) {
            return false;
        }
        self.adopt(&[index]);
        self.engine.load_track(deck, self.library[index].clone());
        true
    }

    /// Acts on one target's Browse actions in the library: steps move in
    /// the pane with the keys, `enter` steps right and `back` left as the
    /// browse press and Shift+press do, columns move between rail, tree and
    /// tracks, and only `load` and `load_deckN` load: a column or back
    /// never replaces a playing track.
    pub(super) fn browse_library(&mut self, app: &AppWindow, which: usize) {
        let sum = |list: &[(ControlHandle, f64)]| {
            list.iter()
                .map(|(c, sign)| take(c) * sign)
                .sum::<f64>()
                .round() as i32
        };
        let b = &self.lib.browse[which];
        let steps = sum(&b.steps);
        let columns = sum(&b.columns);
        let enter = take(&b.enter).round() as i32;
        let back = take(&b.back).round() as i32;
        let load = take(&b.load) > 0.0;
        let load_deck: Vec<bool> = b.load_deck.iter().map(|c| take(c) > 0.0).collect();
        if steps != 0 {
            self.navigate_browser(if steps > 0 { 1 } else { 0 }, steps.saturating_abs());
        }
        for _ in 0..columns.saturating_abs() {
            let pane = app.global::<BrowserFocus>().get_pane();
            match (pane, columns > 0) {
                (BrowserPane::Sources, true) => self.navigate_browser(3, 1),
                (BrowserPane::Folders, true) => app
                    .global::<BrowserFocus>()
                    .invoke_focus(BrowserPane::Content),
                (BrowserPane::Content, false) => app
                    .global::<BrowserFocus>()
                    .invoke_focus(BrowserPane::Folders),
                (BrowserPane::Folders, false) => app
                    .global::<BrowserFocus>()
                    .invoke_focus(BrowserPane::Sources),
                _ => {}
            }
        }
        for _ in 0..enter.max(0) {
            // As the browse press: from the tracks, where there is nothing
            // further right, back to the folders, so a controller with only
            // a press still reaches both. It never loads.
            if app.global::<BrowserFocus>().get_pane() == BrowserPane::Content {
                app.global::<BrowserFocus>()
                    .invoke_focus(BrowserPane::Folders);
            } else {
                self.navigate_browser(3, 1);
            }
        }
        for _ in 0..back.max(0) {
            let focus = app.global::<BrowserFocus>();
            if focus.get_pane() == BrowserPane::Folders && !self.picked_folder_open(app) {
                focus.invoke_focus(BrowserPane::Sources);
            } else {
                self.navigate_browser(2, 1);
            }
        }
        if !load && !load_deck.contains(&true) {
            return;
        }
        let Some(id) = usize::try_from(app.get_current_track())
            .ok()
            .and_then(|r| self.rows.get(r).copied().flatten())
        else {
            return;
        };
        if load {
            self.adopt(&[id]);
            self.load_to_free_deck(id);
        }
        for (d, pressed) in load_deck.into_iter().enumerate() {
            if pressed && d < NUM_DECKS && self.playable(id) {
                self.adopt(&[id]);
                self.engine.load_track(d, self.library[id].clone());
            }
        }
    }

    /// Gives controller screens the library item under the cursor: the
    /// picked track in the track list, the picked folder in the tree.
    pub(super) fn show_browse_item(&mut self, app: &AppWindow, focus_too: bool) {
        use opendj_controllers::browse::Target;
        use opendj_controllers::texts::set_text;
        let item = match app.global::<BrowserFocus>().get_pane() {
            BrowserPane::Content => usize::try_from(app.get_current_track())
                .ok()
                .and_then(|r| self.rows.get(r).copied().flatten())
                .and_then(|id| self.library.get(id))
                .map(|t| t.title.clone())
                .unwrap_or_default(),
            BrowserPane::Folders => self
                .nodes
                .get(self.current_node)
                .map(|n| n.name.clone())
                .unwrap_or_default(),
            BrowserPane::Sources => String::new(),
        };
        if item != self.browse_item {
            set_text(Target::Library.group(), "item", &item);
            if focus_too {
                set_text(Target::Focus.group(), "item", &item);
            }
            self.browse_item = item;
        }
    }

    pub(super) fn load_to_free_deck(&self, id: usize) {
        if !self.playable(id) {
            return;
        }
        if let Some(deck) = (0..self.decks_shown).find(|&d| !self.play[d].get_bool()) {
            self.engine.load_track(deck, self.library[id].clone());
        }
    }

    /// Plays a track a protected source streams (see
    /// [`crate::sources::Sources::protected_source`]) on `deck`, or the first
    /// deck not playing: straight onto the deck, never into the library or
    /// a file.
    pub fn load_stream(
        &self,
        service: &str,
        link: &str,
        artist: &str,
        title: &str,
        deck: Option<usize>,
    ) {
        let deck = deck.or_else(|| (0..self.decks_shown).find(|&d| !self.play[d].get_bool()));
        if let Some(deck) = deck {
            let track = Track::streamed(service, link, artist, title);
            self.engine.load_track(deck, Arc::new(track));
        }
    }

    pub fn set_decks_shown(&mut self, decks: usize) {
        self.decks_shown = decks.clamp(2, NUM_DECKS);
        if let Some(app) = self.app.upgrade() {
            app.global::<LibraryEdit>()
                .set_decks(self.decks_shown as i32);
        }
    }

    /// Called every frame with what is on the decks; refreshes the A/B markers
    /// and the side panel when they change.
    pub fn set_loaded(&mut self, app: &AppWindow, loaded: [Option<usize>; NUM_DECKS]) {
        let shown = app.get_side_tab().max(0) as usize;
        self.requests_tab_shown(shown == REQUESTS_TAB && app.get_side_panel_visible());
        self.poll_info(app, shown);
        self.poll_lyrics(app, shown);
        self.poll_wave_lyrics(app);
        let tab = self.side_tab();
        // The Linked tab follows the track selected in the list.
        let selected = usize::try_from(app.get_current_track())
            .ok()
            .and_then(|r| self.rows.get(r).copied().flatten());
        // Not while a track is being dragged: picking it up selects it, and
        // it is about to be linked to the track shown.
        let dragging = app.global::<TrackDrag>().get_active();
        let follow = tab == LINKED_TAB && !dragging && selected != self.linked_to;
        if follow {
            self.linked_to = selected;
        }
        if tab != self.shown_side_tab || follow {
            self.shown_side_tab = tab;
            self.refresh_side();
        }
        if loaded != self.loaded {
            self.loaded = loaded;
            self.show_favorites();
            self.update_reference();
            self.refresh_rows();
            self.refresh_side();
            self.refresh_prep();
        } else if self.update_reference() {
            // Keys light up when they mix with the track playing now.
            self.refresh_rows();
            self.refresh_side();
            if self.follows_deck() {
                self.refresh_filter_ui();
            }
        }
        // Grouping or the tag groups changed in Settings or by an import.
        let names = query::field_names();
        if names != self.filter.names {
            self.field_names_changed(names);
        }
        for ((pending, now), play) in self.play_when_loaded.iter_mut().zip(loaded).zip(&self.play) {
            if pending.is_some() && *pending == now {
                *pending = None;
                play.set_bool(true);
            }
        }
        self.refresh_cues();
        self.refresh_checklist();
        self.tick_review();
    }

    /// Copies the tempo, key and beat grid found by analysing a loaded
    /// track, or a grid the DJ edited, into the library and saves them, as
    /// Mixxx stores analysis results. The list shows them too.
    pub fn learn_analysis(&mut self, loaded: &[Option<Arc<Track>>]) {
        let mut changed = HashSet::new();
        let saved = self.saved();
        // Forget tracks no deck holds any more.
        self.learned.retain(|s| Arc::strong_count(s) > 1);
        for t in loaded.iter().flatten() {
            // Its mini waveform, filling in as the deck analyses it, in its
            // row and in Info.
            if self.waves.learn(t) {
                let i = self.index_of.get(&t.id).copied();
                if let Some(row) = self.rows.iter().position(|r| i.is_some() && *r == i) {
                    self.wave_rows.retain(|&w| w != row);
                    self.fill_waves();
                }
                if let Some(app) = self.app.upgrade() {
                    self.fill_info_wave(&app);
                }
                crate::ui_load::lap("browser.learn_analysis (waveforms)");
            }
            // A deck's track only changes when it loads, is analysed or the
            // DJ edits it; the same one again is not an edit, though the
            // library may have taken a newer grid from an import meanwhile.
            if t.bpm <= 0.0 || self.learned.iter().any(|s| Arc::ptr_eq(s, t)) {
                continue;
            }
            let Some(&i) = self.index_of.get(&t.id) else {
                continue;
            };
            self.learned.push(t.clone());
            let entry = &self.library[i];
            // An analysed grid arrives with the analysis; a fixed grid that
            // differs from the library's was edited on the deck.
            // Reset can give back the same grid the library keeps as the
            // DJ's or an import's (an edit that ended where analysis had it):
            // it still goes back to being the analysed grid.
            let back_to_analysis = t.info.grid_analysed
                && t.info.grid_from == "analysis"
                && !matches!(entry.info.grid_from.as_str(), "" | "analysis");
            let analysed = !t.info.fixed_grid
                && !t.grid.is_empty()
                && (t.grid != entry.grid || back_to_analysis);
            // Only a deck edit marks the grid as the DJ's: an imported grid a
            // deck still holds is not one.
            let edited = t.info.fixed_grid
                && t.info.grid_from == "user"
                && t.grid != entry.grid
                && !t.grid.is_empty();
            let key_changed = entry.key != t.key || entry.info.key_detected != t.info.key_detected;
            // "Use openDJ's grid": the analysed grid comes in locked.
            let locked = t.info.grid_locked || (analysed && self.lock_when_analysed.remove(&t.id));
            let lock_changed = entry.info.grid_locked != locked;
            let mode_changed = entry.info.grid_mode != t.info.grid_mode;
            if !(analysed
                || edited
                || lock_changed
                || mode_changed
                || entry.bpm != t.bpm
                || key_changed)
            {
                continue;
            }
            // An analysed grid replacing one the DJ edited or an import
            // brought: the DJ went back to the analysed grid.
            let reset = analysed && !matches!(entry.info.grid_from.as_str(), "" | "analysis");
            let mut e = (**entry).clone();
            e.bpm = t.bpm;
            e.key = t.key.clone();
            e.info.key_detected = t.info.key_detected;
            e.info.grid_locked = locked;
            e.info.grid_mode = t.info.grid_mode;
            if analysed || edited {
                e.set_grid(t.grid.clone());
                e.info.fixed_grid = true;
                e.info.grid_analysed = analysed;
                e.info.grid_from = if analysed { "analysis" } else { "user" }.into();
                e.info.grid_unsure = t.info.grid_unsure;
            }
            if let (true, Some(db)) = (saved, &self.db) {
                let mut result = if lock_changed {
                    db.set_grid_locked(t.id, locked)
                } else {
                    Ok(())
                };
                if mode_changed {
                    result = result.and_then(|()| db.set_grid_mode(t.id, t.info.grid_mode));
                }
                if reset {
                    result = result.and_then(|()| db.clear_grid(t.id));
                }
                result = result.and_then(|()| {
                    if edited {
                        db.save_grid(t.id, &t.grid, t.bpm)
                    } else {
                        db.save_analysis(t.id, t)
                    }
                });
                if let Err(err) = result {
                    eprintln!("can't save the analysis: {err}");
                }
                crate::ui_load::lap("browser.learn_analysis (saving)");
            }
            self.library[i] = Arc::new(e);
            changed.insert(i);
        }
        if changed.is_empty() {
            return;
        }
        if self.rows_stay_put() {
            self.refresh_track_rows(&changed);
            crate::ui_load::lap("browser.learn_analysis (rows)");
        } else {
            self.refresh_rows();
            crate::ui_load::lap("browser.learn_analysis (whole list)");
        }
    }

    /// Whether the list shown keeps the same rows, in the same order, when
    /// tracks get a new tempo, key or grid: nothing searched or filtered,
    /// sorted by something analysis doesn't change, and a view that
    /// doesn't pick its tracks by what analysis finds.
    pub(super) fn rows_stay_put(&self) -> bool {
        use columns::*;
        !self.shows_store_rows()
            && Query::parse(&self.full_search()).is_empty()
            && (self.sort_column < 0
                || [
                    ARTIST, TITLE_ID, ALBUM, GENRE, LENGTH, RATING_ID, ORDER, PLAYED_AT, CRATES,
                ]
                .contains(&self.sort_column))
            && !matches!(
                self.current_shown(),
                Some(
                    Contents::Query(_)
                        | Contents::Health(_)
                        | Contents::Dupes(_)
                        | Contents::Area(_)
                        | Contents::Ignored
                )
            )
    }

    /// Shows the new tempo, key and other analysed cells of these library
    /// tracks (indices into `library`) in the rows that list them, leaving
    /// every other row as it is. Rebuilding the whole list (see
    /// [`Self::refresh_rows`]) re-matches streamed tracks and lays every
    /// row out again, which a batch of analysed tracks shouldn't pay for
    /// each time one finishes.
    pub(super) fn refresh_track_rows(&mut self, changed: &HashSet<usize>) {
        let ids = self.columns.ids();
        let kept = |id: &i32| matches!(*id, columns::ORDER | columns::PLAYED_AT);
        for (row, i) in self.rows.iter().enumerate() {
            let Some(i) = i.filter(|i| changed.contains(i)) else {
                continue;
            };
            let Some(mut r) = self.list.row_data(row) else {
                continue;
            };
            let t = &self.library[i];
            r.bpm = if t.bpm > 0.0 {
                let sections = if t.grid.is_dynamic() { "~" } else { "" };
                format!("{sections}{:.1}", t.bpm).into()
            } else {
                SharedString::new()
            };
            r.key = show_key(&t.key, self.camelot).into();
            r.key_match = self.mixes_with_deck(&t.key);
            r.key_wheel = key_wheel(&t.key);
            r.key_shift = self.key_shift_to_deck(&t.key);
            r.length = short_time(t.duration);
            let old = r.cells.clone();
            let crates = self.crates.get(&t.id);
            let cells = columns::row_cells(
                &ids,
                &r,
                Some(t),
                crates.map(Vec::as_slice),
                Default::default(),
                self.prep_facts(t, &ids),
            );
            // The place in the list and the time played stay as they were.
            for (c, id) in ids.iter().enumerate() {
                if kept(id) {
                    if let Some(cell) = old.row_data(c) {
                        cells.set_row_data(c, cell);
                    }
                }
            }
            r.cells = cells;
            self.list.set_row_data(row, r);
        }
    }
}
