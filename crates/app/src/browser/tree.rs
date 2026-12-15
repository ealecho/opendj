//! The folder tree: building, saving and refreshing it, selecting and
//! opening rows, and keyboard navigation.

use super::*;

impl Browser {
    /// Library Health's Intake: the Wanted list, then the stages (or,
    /// without stage folders, the Inbox list downloads go into), with the
    /// albums downloaded whole under the Inbox.
    fn intake_nodes(&self) -> Vec<Node> {
        let mut nodes = vec![
            Node::new("Intake", 0, KIND_HEALTH_SECTION, Contents::Folder),
            Node::new("Wanted", 0, KIND_WANTED, Contents::Wanted),
        ];
        if self.folders.is_set() {
            for n in staging::stage_nodes() {
                let inbox = matches!(n.contents, Contents::Stage(Stage::Inbox));
                nodes.push(n);
                if inbox {
                    nodes.extend(self.inbox_album_nodes(1));
                }
            }
        } else if let Some(p) = self.db.as_ref().and_then(|db| {
            let id = db.inbox_list_id()?;
            db.playlists().ok()?.into_iter().find(|p| p.id == id)
        }) {
            let mut n = Node::new(p.name.clone(), 0, KIND_INBOX, Contents::Playlist(p.id));
            n.playlist = Some(p.id);
            nodes.push(n);
            nodes.extend(self.inbox_album_nodes(1));
        }
        nodes
    }

    /// Whether the collection is the saved library rather than the samples.
    pub(super) fn saved(&self) -> bool {
        self.db.is_some()
            && self
                .library
                .first()
                .is_some_and(|t| opendj_library::row_id(t.id).is_some())
    }

    /// The collection's tree: the collection with Wanted and the stages
    /// under it; the crates; the playlists in their folders, with
    /// groupings and tags and smart lists; and (on the history tab) the
    /// history sessions. Library Health shows its checks instead.
    /// Folders start closed, and open as the DJ left them.
    pub(super) fn collection_tree(&self) -> Vec<Node> {
        let mut nodes = self.collection_nodes();
        if self.saved() {
            let open: HashSet<String> = crate::settings::open_folders().into_iter().collect();
            for n in nodes.iter_mut().filter(|n| !n.history) {
                n.expanded = open.contains(&Self::node_key(n));
            }
        }
        nodes
    }

    pub(super) fn collection_nodes(&self) -> Vec<Node> {
        if !self.saved() {
            let mut tree = sample_tree(self.library.len());
            let imported = imported_tree(&self.library);
            if !imported.is_empty() {
                let smart = tree
                    .iter()
                    .position(|n| n.name == "Smart Lists")
                    .unwrap_or(1);
                tree.splice(1..smart, imported);
            }
            return tree;
        }
        if self.health_view {
            let mut tree = health::health_nodes();
            // Intake: what's still to get and to prepare, after Overview.
            tree.splice(1..1, self.intake_nodes());
            return tree;
        }
        let playlists = self
            .db
            .as_ref()
            .and_then(|db| db.playlists().ok())
            .unwrap_or_default();
        let inbox = self.db.as_ref().and_then(|db| db.inbox_list_id());
        // Wanted and the stages are under Library Health's Intake.
        let mut tree = vec![Node::new("All Tracks", 0, 0, Contents::All)];
        let mut sections = Vec::new();
        let mut crates = Node::new("Crates", 0, KIND_SECTION, Contents::Folder);
        crates.separator = true;
        sections.push(crates);
        let mut depth: HashMap<i64, i32> = HashMap::new();
        // Each imported list's import, by the source of its top folder.
        let mut locked: HashMap<i64, Option<String>> = HashMap::new();
        let mut in_crates: HashSet<i64> = HashSet::new();
        let mut sessions = Vec::new();
        // The DJ's crates and crate folders, their playlists and folders,
        // and other apps' lists (with the DJ's own made inside them before
        // they were read-only), each under its heading.
        let mut crate_rows = Vec::new();
        let mut playlist_rows = Vec::new();
        let mut imported = Vec::new();
        for p in &playlists {
            let d = p.parent.and_then(|id| depth.get(&id)).map_or(1, |d| d + 1);
            depth.insert(p.id, d);
            if Some(p.id) == inbox {
                continue;
            }
            let root = match p.parent.and_then(|id| locked.get(&id)) {
                Some(root) => Some(root.clone()),
                None => is_imported(p).then(|| p.source.clone()),
            };
            let lock = root.is_some();
            if let Some(root) = &root {
                locked.insert(p.id, root.clone());
            }
            let crate_side = match p.parent {
                None => is_crate(p) || p.source.as_deref() == Some(CRATE_FOLDER),
                Some(id) => in_crates.contains(&id),
            };
            if crate_side && !lock {
                in_crates.insert(p.id);
            }
            let node = match p.kind {
                PlaylistKind::Smart => smart_node(p, d),
                PlaylistKind::History if p.parent.is_some() => {
                    sessions.push(p);
                    continue;
                }
                PlaylistKind::History => continue,
                PlaylistKind::Crate => crate_node(p, d),
                // Sets made for a gig are folders like any other now.
                PlaylistKind::Folder | PlaylistKind::Set | PlaylistKind::List => {
                    let folder = p.kind != PlaylistKind::List;
                    let mut n = Node::new(
                        p.name.clone(),
                        d,
                        if folder { KIND_FOLDER } else { KIND_LIST },
                        if folder {
                            Contents::Folder
                        } else {
                            Contents::Playlist(p.id)
                        },
                    );
                    n.playlist = Some(p.id);
                    n
                }
            };
            let node = Node {
                locked: lock,
                // Every row of an import offers to make the whole import
                // the DJ's own, and reads dimmer than the DJ's own lists.
                import_root: root.flatten(),
                dim: node.dim || lock,
                ..node
            };
            if lock {
                imported.push(node);
            } else if crate_side {
                crate_rows.push(node);
            } else {
                playlist_rows.push(node);
            }
        }
        sections.extend(crate_rows);
        sections.push(Node::new("Playlists", 0, KIND_SECTION, Contents::Folder));
        sections.extend(playlist_rows);
        // What other apps and the files' own tags bring, kept apart from the
        // DJ's lists: read-only, as the next import makes it again.
        let generated = imported_tree(&self.library);
        if !imported.is_empty() || !generated.is_empty() {
            sections.push(Node {
                locked: true,
                ..Node::new("Imported", 0, KIND_SECTION, Contents::Folder)
            });
            sections.extend(imported);
            sections.extend(generated.into_iter().map(|mut n| {
                n.depth += 1;
                n
            }));
        }
        tree.extend(sections);
        tree.extend(self.history_nodes(&playlists, &sessions));
        tree
    }

    /// The history tab: a row per day, newest first, holding the day's
    /// sets, newest first. Sessions brought in from other apps go among
    /// the DJ's own. The newest day starts open.
    pub(super) fn history_nodes(
        &self,
        playlists: &[opendj_library::Playlist],
        sessions: &[&opendj_library::Playlist],
    ) -> Vec<Node> {
        let sizes = self
            .db
            .as_ref()
            .and_then(|db| db.list_sizes().ok())
            .unwrap_or_default();
        let names: HashMap<i64, &str> = playlists.iter().map(|p| (p.id, p.name.as_str())).collect();
        let found: Vec<history::Session> = sessions
            .iter()
            .map(|p| history::Session {
                id: p.id,
                name: &p.name,
                started: p.created,
                from: p
                    .source
                    .as_ref()
                    .and(p.parent)
                    .and_then(|parent| names.get(&parent).copied()),
                songs: sizes.get(&p.id).copied().unwrap_or(0),
            })
            .collect();
        let full: HashMap<i64, &str> = sessions.iter().map(|p| (p.id, p.name.as_str())).collect();
        let today = history::day_of(history::now());
        let mut nodes = Vec::new();
        for (d, day) in history::by_day(&found).into_iter().enumerate() {
            let ids = day.sets.iter().map(|s| s.id).collect();
            let mut n = Node::new(
                history::day_label(day.date, today),
                0,
                KIND_HISTORY_DAY,
                Contents::HistoryDay(ids),
            );
            n.history = true;
            n.expanded = d == 0;
            n.title = Some(history::day_title(day.date));
            n.count = Some(day.songs());
            nodes.push(n);
            for set in day.sets.iter().rev() {
                let mut n = Node::new(
                    set.label.clone(),
                    1,
                    KIND_HISTORY,
                    Contents::Playlist(set.id),
                );
                n.history = true;
                n.title = full.get(&set.id).map(|s| s.to_string());
                n.count = Some(set.songs);
                n.dim = set.songs <= 1;
                nodes.push(n);
            }
        }
        nodes
    }

    /// The first node shown on the library tab (or the history tab).
    pub(super) fn first_node(&self, history: bool) -> usize {
        self.nodes
            .iter()
            .position(|n| n.history == history)
            .unwrap_or(0)
    }

    /// What the tree remembers a node's being open by: its list's id, or its
    /// name and depth.
    pub(super) fn node_key(n: &Node) -> String {
        match n.playlist {
            Some(id) => format!("list:{id}"),
            None => format!("{}:{}", n.depth, n.name),
        }
    }

    /// Remembers which of the collection's folders are open, for next time.
    pub(super) fn save_open_folders(&self) {
        if self.tree != COLLECTION || !self.saved() {
            return;
        }
        let mut open: Vec<String> = crate::settings::open_folders();
        for (i, n) in self.nodes.iter().enumerate() {
            if n.history || !self.has_children(i) {
                continue;
            }
            let key = Self::node_key(n);
            open.retain(|k| *k != key);
            if n.expanded {
                open.push(key);
            }
        }
        crate::settings::set_open_folders(&open);
    }

    /// A command or the MCP server (`opendj tag …`, an assistant) changed
    /// the library from outside: read tracks, tags and lists again, so
    /// nothing saves over the change from the copy held here.
    pub fn changed_outside(&mut self) {
        self.reload_library();
        self.reload_tree(None);
        self.refresh_rows_keeping_current();
    }

    /// Rebuilds the tree from the database, keeping the selection where it can.
    pub(super) fn reload_tree(&mut self, select: Option<i64>) {
        if self.tree != COLLECTION {
            return;
        }
        self.folders = crate::settings::stage_folders();
        self.mixed_sets = crate::settings::mixed_sets_folder();
        self.refresh_crates();
        if let Some(db) = &self.db {
            self.store.wanted = db.wanted().unwrap_or_default();
        }
        let selected = select.or_else(|| self.nodes.get(self.current_node)?.playlist);
        let name = self.nodes.get(self.current_node).map(|n| n.name.clone());
        self.nodes = self.collection_tree();
        self.current_node = selected
            .and_then(|id| self.nodes.iter().position(|n| n.playlist == Some(id)))
            .or_else(|| {
                self.nodes
                    .iter()
                    .position(|n| Some(&n.name) == name.as_ref() && n.history == self.history_tab)
            })
            .unwrap_or_else(|| self.first_node(self.history_tab));
        // Open the folders above the selection.
        let mut depth = self.nodes.get(self.current_node).map_or(0, |n| n.depth);
        for i in (0..self.current_node).rev() {
            if self.nodes[i].depth < depth {
                self.nodes[i].expanded = true;
                depth = self.nodes[i].depth;
            }
        }
        self.sync_rules();
        self.refresh_tree();
        self.refresh_rows();
    }

    pub(super) fn select_folder_row(&mut self, row: usize, open_artist: bool) {
        let Some(&n) = self.visible_nodes.get(row) else {
            return;
        };
        self.park_view();
        // Health headings open their first check on click. Directional
        // navigation skips the headings so that moving up never gets stuck.
        let n = if self.nodes[n].kind == KIND_HEALTH_SECTION {
            (n + 1).min(self.nodes.len() - 1)
        } else {
            n
        };
        self.current_node = n;
        self.list_picks.clear();
        // A playlist picked in a streaming service takes the
        // place of what a catalog search listed.
        self.stream_search.clear();
        self.review_at = None;
        self.dupe_tab = None;
        // Clicking an artist opens it; navigating through artists does not.
        if open_artist && self.nodes[n].kind == KIND_ARTIST {
            self.nodes[n].expanded = true;
        }
        if let Some(app) = self.app.upgrade() {
            app.global::<LibraryEdit>().set_making_smart(false);
            app.global::<crate::CatalogSearch>().set_open(false);
            app.set_folders_focused(true);
            app.set_current_track(-1);
        }
        self.health_status.clear();
        self.close_cleanup();
        self.close_page();
        self.sync_rules();
        self.refresh_tree();
        self.refresh_rows();
        self.fetch_current_playlist();
    }

    pub(super) fn toggle_folder_row(&mut self, row: usize) {
        let Some(&n) = self.visible_nodes.get(row) else {
            return;
        };
        if !self.nodes[n].lazy && !self.has_children(n) {
            return;
        }
        if self.nodes[n].lazy {
            let old_len = self.nodes.len();
            open_dir(&mut self.nodes, n);
            if self.current_node > n {
                self.current_node += self.nodes.len() - old_len;
            }
        } else {
            self.nodes[n].expanded = !self.nodes[n].expanded;
            self.save_open_folders();
            if !self.nodes[n].expanded && self.current_node > n {
                let depth = self.nodes[n].depth;
                let hidden = self.nodes[n + 1..]
                    .iter()
                    .take_while(|node| node.depth > depth)
                    .count();
                if self.current_node - n <= hidden {
                    self.select_folder_row(row, false);
                    return;
                }
            }
        }
        self.refresh_tree();
    }

    pub(super) fn navigate_folders(&mut self, code: i32) {
        let Some(direction) = Direction::from_code(code) else {
            return;
        };
        let rows: Vec<Row> = self
            .visible_nodes
            .iter()
            .map(|&i| self.navigation_row(i))
            .collect();
        let current = self
            .visible_nodes
            .iter()
            .position(|&n| n == self.current_node);
        if let Some(app) = self.app.upgrade() {
            app.set_folders_focused(true);
        }
        match tree_navigation::navigate(&rows, current, direction) {
            Some(Action::Select(row)) => self.select_folder_row(row, false),
            Some(Action::Toggle(row)) => {
                let was_lazy = self
                    .visible_nodes
                    .get(row)
                    .is_some_and(|&i| self.nodes[i].lazy);
                self.toggle_folder_row(row);
                if matches!(direction, Direction::Right)
                    && was_lazy
                    && self
                        .visible_nodes
                        .get(row)
                        .is_some_and(|&i| self.navigation_row(i).children == 0)
                {
                    if let Some(app) = self.app.upgrade() {
                        app.global::<BrowserFocus>()
                            .invoke_focus(BrowserPane::Content);
                    }
                }
            }
            Some(Action::EnterContent) => {
                if let Some(app) = self.app.upgrade() {
                    app.global::<BrowserFocus>()
                        .invoke_focus(BrowserPane::Content);
                }
            }
            Some(Action::ExitToSources) => {
                if let Some(app) = self.app.upgrade() {
                    app.global::<BrowserFocus>()
                        .invoke_focus(BrowserPane::Sources);
                }
            }
            None => {}
        }
    }

    pub(super) fn navigation_row(&self, i: usize) -> Row {
        let n = &self.nodes[i];
        Row {
            depth: n.depth,
            children: if n.lazy {
                1
            } else if !self.has_children(i) {
                0
            } else if n.expanded {
                2
            } else {
                1
            },
        }
    }

    pub(super) fn refresh_tree(&mut self) {
        self.visible_nodes.clear();
        let mut hidden_below: Option<i32> = None;
        for (i, n) in self.nodes.iter().enumerate() {
            if n.history != self.history_tab {
                continue;
            }
            if let Some(d) = hidden_below {
                if n.depth > d {
                    continue;
                }
                hidden_below = None;
            }
            self.visible_nodes.push(i);
            if !n.expanded && self.has_children(i) {
                hidden_below = Some(n.depth);
            }
        }
        let mut top = 0.0;
        // Only worked out while Library Health's tree is shown.
        let tags_to_roll_up = if self.health_view && self.saved() && self.tree == COLLECTION {
            self.tags_to_roll_up()
        } else {
            0
        };
        let folders: Vec<Folder> = self
            .visible_nodes
            .iter()
            .map(|&i| {
                let n = &self.nodes[i];
                let row_top = top;
                top += if n.separator { 45.0 } else { 34.0 };
                Folder {
                    name: n.name.clone().into(),
                    depth: n.depth,
                    children: self.navigation_row(i).children,
                    top: row_top,
                    kind: n.kind,
                    editable: n.playlist.is_some() && !n.history && !n.locked,
                    locked: n.locked,
                    adoptable: n.import_root.is_some(),
                    analysable: !n.history && Self::analysable(&n.contents),
                    stage: matches!(n.contents, Contents::Stage(..)),
                    bundle: matches!(n.contents, Contents::InboxAlbum(_)),
                    picked: n.playlist.is_some_and(|p| self.list_picks.contains(&p)),
                    separator: n.separator,
                    color: match &n.contents {
                        // A smart list that follows the playing deck: green.
                        Contents::Query(q) if Query::parse(q).uses_deck() => GREEN as i32,
                        _ => n.color.map_or(-1, |c| c as i32),
                    },
                    icon: match n.contents {
                        Contents::Health(Some(c)) if n.kind == KIND_AREA => {
                            self.check_state(c) as i32
                        }
                        Contents::Lists => {
                            (if self.list_report.issues.is_empty() {
                                health::CheckState::Clear
                            } else {
                                health::CheckState::Check
                            }) as i32
                        }
                        Contents::Tags if n.kind == KIND_AREA => {
                            (if tags_to_roll_up > 0 {
                                health::CheckState::Check
                            } else {
                                health::CheckState::Clear
                            }) as i32
                        }
                        _ => n.icon as i32,
                    },
                    count: match &n.contents {
                        Contents::All if self.saved() && self.tree == COLLECTION => {
                            self.library
                                .iter()
                                .filter(|t| !t.info.missing && self.in_collection(t))
                                .count() as i32
                        }
                        Contents::Wanted if self.tree == COLLECTION => {
                            self.store.wanted.len() as i32
                        }
                        Contents::Stage(stage) => self
                            .library
                            .iter()
                            .filter(|t| !t.info.missing && self.at_stage(t, *stage))
                            .count() as i32,
                        Contents::Health(Some(check)) => self.health_count(*check) as i32,
                        Contents::Dupes(case) => self.dupe_tracks(Some(*case)).len() as i32,
                        Contents::Ignored => self.ignored_tracks().len() as i32,
                        Contents::Quarantine => self.removed as i32,
                        Contents::Query(q) if self.saved() && self.tree == COLLECTION => {
                            self.smart_tracks(i, q).len() as i32
                        }
                        Contents::Tags if n.kind == KIND_AREA => tags_to_roll_up as i32,
                        Contents::Lists => {
                            (self.list_report.lists - self.list_report.tidy()) as i32
                        }
                        _ => n.count.map_or(-1, |c| c as i32),
                    },
                    dim: n.dim,
                }
            })
            .collect();
        // The track menu offers the DJ's lists, with the folders they're in.
        let mut lists = Vec::new();
        let mut path: Vec<&str> = Vec::new();
        for n in self
            .nodes
            .iter()
            .filter(|n| n.playlist.is_some() && !n.history)
        {
            path.truncate(n.depth as usize);
            if (n.kind == KIND_LIST || n.kind == KIND_CRATE) && !n.locked {
                // Without the Playlists heading.
                lists.push(track_menu::MenuList {
                    id: n.playlist.unwrap(),
                    name: n.name.clone(),
                    folder: path[path.len().min(1)..].join(" › "),
                    is_crate: n.kind == KIND_CRATE,
                });
            }
            path.push(&n.name);
        }
        self.menu_lists = lists;
        self.refresh_sidelist_ui();
        let in_list = self.nodes.get(self.current_node).is_some_and(|n| {
            (n.kind == KIND_LIST || n.kind == KIND_CRATE) && n.playlist.is_some() && !n.locked
        });
        if let Some(app) = self.app.upgrade() {
            let edit = app.global::<LibraryEdit>();
            edit.set_has_lists(!self.menu_lists.is_empty());
            edit.set_in_list(in_list);
            edit.set_can_save_search(self.saved() && self.tree == COLLECTION && !self.history_tab);
            let rule = match self.nodes.get(self.current_node).map(|n| &n.contents) {
                Some(Contents::Query(q)) if self.tree == COLLECTION => q.clone(),
                _ => String::new(),
            };
            edit.set_rule(rule.into());
            self.refresh_stage_ui(&edit);
            self.refresh_health_ui();
            app.set_folders(ModelRc::new(VecModel::from(folders)));
            let current = self
                .visible_nodes
                .iter()
                .position(|&n| n == self.current_node)
                .map(|p| p as i32)
                .unwrap_or(-1);
            app.set_current_folder(current);
            // File › Export works on the list picked here, as its menu does.
            let node = self.nodes.get(self.current_node).filter(|_| current >= 0);
            let kind = node.map_or(-1, |n| n.kind);
            let analysable = node.is_some_and(|n| !n.history && Self::analysable(&n.contents))
                && matches!(self.tree, COLLECTION | ALBUMS | MIXED_SETS);
            crate::app_menu::set_exports(crate::app_menu::Exports {
                m3u: analysable || (self.tree == COLLECTION && kind == KIND_HISTORY),
                usb: analysable,
                spotify: self.tree == COLLECTION
                    && STREAMING_ENABLED
                    && matches!(kind, KIND_LIST | KIND_HISTORY | KIND_CRATE),
                mixcloud: self.tree == MIXED_SETS,
                rekordbox: node.is_some() && self.rekordbox_exportable(self.current_node),
                stems: analysable,
                youtube: (self.tree == COLLECTION && kind == KIND_HISTORY)
                    || self.tree == MIXED_SETS,
            });
            let name = match self.nodes.get(self.current_node) {
                Some(n) => n.title.clone().unwrap_or_else(|| n.name.clone()),
                None if self.tree == FILES => "Files".into(),
                None if self.tree == ALBUMS => "Albums".into(),
                None if self.tree == MIXED_SETS => "Recordings".into(),
                None if self.shown_stream().is_some() => {
                    self.shown_stream().map_or("", |st| st.name).into()
                }
                None if self.tree == STORES => "Bandcamp".into(),
                None => String::new(),
            };
            app.set_folder_name(name.into());
        }
    }

    /// What a node is called in full: a history set's own name ("Mon  2
    /// Nov 2026, 21:20") rather than its time on the tree.
    pub(super) fn node_title(&self, i: usize) -> String {
        let n = &self.nodes[i];
        n.title.clone().unwrap_or_else(|| n.name.clone())
    }

    pub(super) fn has_children(&self, i: usize) -> bool {
        self.nodes.get(i + 1).is_some_and(|next| {
            next.depth > self.nodes[i].depth && next.history == self.nodes[i].history
        })
    }
}
