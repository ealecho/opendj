//! Making, moving, renaming and deleting lists and crates, and adding
//! tracks to them.

use super::*;

impl Browser {
    /// Makes a new crate (`what` 0), folder (1), playlist (2) or folder at
    /// the top of Crates (3), and selects it. A crate, folder or playlist
    /// goes in the DJ's folder at tree row `at`, or (-1) at the top of
    /// Crates (a crate) or Playlists. Returns its row in the tree.
    pub(super) fn create_list(&mut self, what: i32, at: i32) -> i32 {
        let Some(db) = &self.db else { return -1 };
        if !self.saved() || self.tree != COLLECTION || self.history_tab || self.health_view {
            return -1;
        }
        let parent = usize::try_from(at)
            .ok()
            .and_then(|row| self.visible_nodes.get(row))
            .map(|&n| &self.nodes[n])
            .filter(|n| n.kind == KIND_FOLDER && !n.locked)
            .and_then(|n| n.playlist);
        // Numbered past the DJ's other lists, so each new one can be told
        // apart even when it keeps the name it was given.
        let taken: Vec<&str> = self
            .nodes
            .iter()
            .filter(|n| n.playlist.is_some())
            .map(|n| n.name.as_str())
            .collect();
        let name = |base: &str| untaken_name(base, &taken);
        // A smart playlist from a crate's menu goes beside it, looking in it.
        let at_crate = usize::try_from(at)
            .ok()
            .and_then(|row| self.visible_nodes.get(row))
            .filter(|&&n| self.nodes[n].kind == KIND_CRATE && !self.nodes[n].locked)
            .copied();
        let made = match (what, parent) {
            (4, _) if at_crate.is_some() => {
                let n = at_crate.unwrap();
                let depth = self.nodes[n].depth;
                let beside = (0..n)
                    .rev()
                    .find(|&j| self.nodes[j].depth < depth)
                    .and_then(|j| self.nodes[j].playlist);
                let name_of = &self.nodes[n].name;
                db.create_smart_list(
                    &name(&format!("{name_of} smart playlist")),
                    beside,
                    &format!("crate:=\"{}\"", name_of.replace('"', "")),
                )
            }
            // In a folder, it looks in the folder's lists.
            (4, Some(parent)) => {
                db.create_smart_list(&name("New smart playlist"), Some(parent), "in:parent")
            }
            (4, None) => db.create_smart_list(&name("New smart playlist"), None, ""),
            (0, parent) => db.create_crate(&name("New crate"), parent),
            (1, parent) => db.create_playlist(&name("New folder"), parent, PlaylistKind::Folder),
            (3, _) => db.create_crate_folder(&name("New folder")),
            (_, Some(parent)) => {
                db.create_playlist(&name("New playlist"), Some(parent), PlaylistKind::List)
            }
            (_, None) => db.create_top_playlist(&name("New playlist")),
        };
        // At the top of its folder or section, where it's seen.
        let made = made.and_then(|id| db.put_first(id).map(|_| id));
        match made {
            Ok(id) => {
                self.reload_tree(Some(id));
                self.visible_nodes
                    .iter()
                    .position(|&n| n == self.current_node)
                    .map_or(-1, |p| p as i32)
            }
            Err(e) => {
                eprintln!("can't make a list: {e}");
                -1
            }
        }
    }

    /// Where the DJ's list or folder `id` would go, dropped on tree node
    /// `at` at `zone` (see [`DropZone`]): the folder it goes in (None for
    /// the top), whether that top is under Crates, and the list it goes
    /// before (None for the end). Into a folder or heading it goes first;
    /// after an open folder, first inside it. None when it can't: imported,
    /// the list itself or a folder inside it, a crate under Playlists or a
    /// playlist under Crates. `at` indexes `nodes`, shown or in a closed
    /// folder.
    pub(super) fn list_move_node(&self, id: i64, at: usize, zone: DropZone) -> Option<ListPlace> {
        if self.tree != COLLECTION || self.history_tab {
            return None;
        }
        let moved = self
            .nodes
            .iter()
            .find(|n| n.playlist == Some(id) && !n.history && !n.locked)?;
        let target = self.nodes.get(at)?;
        if target.locked || target.history || target.playlist == Some(id) {
            return None;
        }
        let lists = self.db.as_ref()?.playlists().ok()?;
        let parent_of = |l: i64| lists.iter().find(|p| p.id == l).and_then(|p| p.parent);
        // The first of the DJ's own lists right under tree row `at`.
        let first_inside = |at: usize| {
            let depth = self.nodes[at].depth;
            self.nodes[at + 1..]
                .iter()
                .take_while(|n| n.depth > depth)
                .find(|n| n.depth == depth + 1 && !n.locked && n.playlist.is_some_and(|l| l != id))
                .and_then(|n| n.playlist)
        };
        let fits = |crates: bool| match moved.kind {
            KIND_FOLDER => true,
            KIND_CRATE => crates,
            _ => !crates,
        };
        if target.kind == KIND_SECTION {
            let crates = target.name == "Crates";
            if zone != DropZone::Into || !fits(crates) {
                return None;
            }
            return Some(ListPlace {
                folder: None,
                crates,
                before: first_inside(at),
            });
        }
        let target_id = target.playlist?;
        let crates = self.on_crate_side(at);
        if !fits(crates) {
            return None;
        }
        let place = match zone {
            DropZone::Into if target.kind == KIND_FOLDER => ListPlace {
                folder: Some(target_id),
                crates,
                before: first_inside(at),
            },
            DropZone::After
                if target.kind == KIND_FOLDER && target.expanded && first_inside(at).is_some() =>
            {
                ListPlace {
                    folder: Some(target_id),
                    crates,
                    before: first_inside(at),
                }
            }
            DropZone::Into => return None,
            // Smart lists at the top show under their own heading, so
            // nothing lines up beside them there.
            _ if target.kind == KIND_SMART && parent_of(target_id).is_none() => return None,
            DropZone::Before => ListPlace {
                folder: parent_of(target_id),
                crates,
                before: Some(target_id),
            },
            DropZone::After => {
                let folder = parent_of(target_id);
                let siblings: Vec<i64> = lists
                    .iter()
                    .filter(|p| p.parent == folder && p.id != id)
                    .map(|p| p.id)
                    .collect();
                let next = siblings
                    .iter()
                    .position(|&l| l == target_id)
                    .and_then(|i| siblings.get(i + 1))
                    .copied();
                ListPlace {
                    folder,
                    crates,
                    before: next,
                }
            }
        };
        // Not into itself or a folder inside it.
        let mut up = place.folder;
        while let Some(f) = up {
            if f == id {
                return None;
            }
            up = parent_of(f);
        }
        Some(place)
    }

    /// The places Move to… offers for the list at tree row `row`: the top
    /// of Crates or Playlists and each of the DJ's folders on that side
    /// (not the list itself or a folder inside it), each with its name,
    /// depth and where the list goes there (first).
    pub(super) fn move_targets(&self, row: usize) -> Vec<(String, i32, usize)> {
        let Some(id) = self.own_list_at(row) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for (at, n) in self.nodes.iter().enumerate() {
            if n.history || n.locked {
                continue;
            }
            let name = match n.kind {
                KIND_SECTION => format!("Top of {}", n.name),
                KIND_FOLDER if n.playlist.is_some() => n.name.clone(),
                _ => continue,
            };
            if self.list_move_node(id, at, DropZone::Into).is_some() {
                out.push((name, if n.kind == KIND_SECTION { 0 } else { n.depth }, at));
            }
        }
        out
    }

    /// Moves the list at tree row `row` one place up (`steps` -1) or down
    /// (1) among the lists beside it.
    pub(super) fn nudge_list(&mut self, row: usize, steps: i32) {
        let Some(id) = self.own_list_at(row) else {
            return;
        };
        let Some(&at) = self.visible_nodes.get(row) else {
            return;
        };
        let depth = self.nodes[at].depth;
        // The list or folder beside it in the tree, at the same level.
        let beside = if steps < 0 {
            self.nodes[..at]
                .iter()
                .enumerate()
                .rev()
                .take_while(|(_, n)| n.depth >= depth)
                .find(|(_, n)| n.depth == depth)
                .map(|(i, _)| i)
        } else {
            self.nodes[at + 1..]
                .iter()
                .enumerate()
                .take_while(|(_, n)| n.depth >= depth)
                .find(|(_, n)| n.depth == depth)
                .map(|(i, _)| at + 1 + i)
        };
        let Some(beside) = beside else { return };
        let Some(other) = self.nodes[beside]
            .playlist
            .filter(|_| !self.nodes[beside].locked)
        else {
            return;
        };
        let Some(lists) = self.db.as_ref().and_then(|db| db.playlists().ok()) else {
            return;
        };
        let folder = lists.iter().find(|p| p.id == id).and_then(|p| p.parent);
        if lists.iter().find(|p| p.id == other).and_then(|p| p.parent) != folder {
            return;
        }
        let before = if steps < 0 {
            Some(other)
        } else {
            let siblings: Vec<i64> = lists
                .iter()
                .filter(|p| p.parent == folder && p.id != id)
                .map(|p| p.id)
                .collect();
            siblings
                .iter()
                .position(|&l| l == other)
                .and_then(|i| siblings.get(i + 1))
                .copied()
        };
        let crates = self.on_crate_side(at);
        self.place_list(
            id,
            ListPlace {
                folder,
                crates,
                before,
            },
        );
    }

    /// Whether tree row `at` (an index into `nodes`) is under Crates.
    pub(super) fn on_crate_side(&self, at: usize) -> bool {
        on_crate_side(&self.nodes, at)
    }

    /// The lists a move from tree row `row` takes: all the picked ones
    /// (in tree order) when it is one of several picked, else its own.
    pub(super) fn lists_at(&self, row: usize) -> Vec<i64> {
        let Some(id) = self.own_list_at(row) else {
            return Vec::new();
        };
        if self.list_picks.len() < 2 || !self.list_picks.contains(&id) {
            return vec![id];
        }
        self.nodes
            .iter()
            .filter(|n| !n.history && !n.locked)
            .filter_map(|n| n.playlist)
            .filter(|p| self.list_picks.contains(p))
            .collect()
    }

    /// Shift-click (`range`) picks the lists from the current row to tree
    /// row `row`; ⌘-click adds or drops the list at `row`.
    pub(super) fn pick_lists(&mut self, row: usize, range: bool) {
        let Some(id) = self.own_list_at(row) else {
            return;
        };
        let current = self
            .visible_nodes
            .iter()
            .position(|&n| n == self.current_node);
        if self.list_picks.is_empty() {
            if let Some(own) = current.and_then(|c| self.own_list_at(c)) {
                self.list_picks.push(own);
            }
        }
        if range {
            let from = current.unwrap_or(row);
            for r in from.min(row)..=from.max(row) {
                if let Some(l) = self.own_list_at(r) {
                    if !self.list_picks.contains(&l) {
                        self.list_picks.push(l);
                    }
                }
            }
        } else if let Some(at) = self.list_picks.iter().position(|&l| l == id) {
            self.list_picks.remove(at);
        } else {
            self.list_picks.push(id);
        }
        self.refresh_tree();
    }

    /// Whether lists `ids` can all go where a drop on tree row `row` at
    /// `zone` puts them (not onto one of themselves).
    pub(super) fn lists_move(&self, ids: &[i64], row: usize, zone: DropZone) -> bool {
        let Some(&at) = self.visible_nodes.get(row) else {
            return false;
        };
        let onto = self.nodes[at].playlist;
        !ids.is_empty()
            && ids.iter().all(|&id| {
                (ids.len() == 1 || !onto.is_some_and(|o| ids.contains(&o)))
                    && self.list_move_node(id, at, zone).is_some()
            })
    }

    /// Moves lists `ids`, in their order, to where dropping them on
    /// `nodes[at]` at `zone` puts them, and shows the first there.
    pub(super) fn move_lists_to_node(&mut self, ids: &[i64], at: usize, zone: DropZone) {
        let places: Vec<(i64, ListPlace)> = ids
            .iter()
            .filter_map(|&id| Some((id, self.list_move_node(id, at, zone)?)))
            .collect();
        if places.is_empty() {
            return;
        }
        let Some(db) = &self.db else { return };
        for (id, place) in &places {
            if let Err(e) = db.place_playlist(*id, place.folder, place.crates, place.before) {
                eprintln!("can't move the list: {e}");
            }
        }
        self.reload_tree(Some(places[0].0));
        self.save_open_folders();
    }

    /// Moves the list at tree row `row`, or all the picked ones, one place
    /// up (`steps` -1) or down (1).
    pub(super) fn nudge_lists(&mut self, row: usize, steps: i32) {
        let mut ids = self.lists_at(row);
        if steps > 0 {
            ids.reverse();
        }
        for id in ids {
            let Some(row) = self
                .visible_nodes
                .iter()
                .position(|&n| self.nodes[n].playlist == Some(id) && !self.nodes[n].history)
            else {
                continue;
            };
            self.nudge_list(row, steps);
        }
    }

    pub(super) fn place_list(&mut self, id: i64, place: ListPlace) {
        let Some(db) = &self.db else { return };
        if let Err(e) = db.place_playlist(id, place.folder, place.crates, place.before) {
            eprintln!("can't move the list: {e}");
        }
        // Selected, with the folders above it open, so it doesn't seem to
        // vanish.
        self.reload_tree(Some(id));
        self.save_open_folders();
    }

    /// Turns the list at `row` into a crate, or a crate into a playlist.
    pub(super) fn set_crate_at(&mut self, row: usize, krate: bool) {
        let Some(id) = self.own_list_at(row) else {
            return;
        };
        let Some(db) = &mut self.db else { return };
        if let Err(e) = db.set_crate(id, krate) {
            eprintln!("can't change the list's kind: {e}");
        }
        self.refresh_crates();
        self.reload_tree(Some(id));
    }

    /// The DJ's list or folder shown at `row` of the tree.
    pub(super) fn playlist_at(&self, row: usize) -> Option<i64> {
        self.nodes.get(*self.visible_nodes.get(row)?)?.playlist
    }

    /// Like [`Browser::playlist_at`], leaving out imported (read-only) lists.
    pub(super) fn own_list_at(&self, row: usize) -> Option<i64> {
        let n = self.nodes.get(*self.visible_nodes.get(row)?)?;
        n.playlist.filter(|_| !n.locked)
    }

    /// Makes the import with a list or folder at `row` the DJ's own: its
    /// lists stay, become editable, and its next import leaves them be.
    pub(super) fn adopt_import_at(&mut self, row: usize) {
        let Some(source) = self
            .visible_nodes
            .get(row)
            .and_then(|&i| self.nodes[i].import_root.clone())
        else {
            return;
        };
        let Some(db) = &self.db else { return };
        match db.adopt_import(&source) {
            Ok(_) => {
                crate::settings::set(
                    &crate::settings::import_lists_mine_key(&source),
                    serde_json::json!(true),
                );
            }
            Err(e) => eprintln!("can't make the {source} lists your own: {e}"),
        }
        self.reload_tree(None);
    }

    pub(super) fn rename_node(&mut self, row: usize, name: &str) {
        let name = name.trim();
        let (Some(id), Some(db), false) = (self.own_list_at(row), &self.db, name.is_empty()) else {
            return;
        };
        if let Err(e) = db.rename_playlist(id, name) {
            eprintln!("can't rename the list: {e}");
        }
        self.reload_tree(None);
    }

    /// Gives the crate at a sidebar row a color (an index into
    /// `COLOR_NAMES`, None for none).
    pub(super) fn color_node(&mut self, row: usize, color: Option<usize>) {
        let (Some(id), Some(db)) = (self.own_list_at(row), &self.db) else {
            return;
        };
        let rgb = color
            .and_then(|i| opendj_library::query::COLOR_NAMES.get(i))
            .map(|&(_, rgb)| rgb);
        if let Err(e) = db.set_playlist_color(id, rgb) {
            eprintln!("can't color the list: {e}");
        }
        self.reload_tree(None);
    }

    /// Gives the crate at a sidebar row one of `LIST_ICONS` (0, the crate,
    /// is kept as none).
    pub(super) fn icon_node(&mut self, row: usize, icon: usize) {
        let (Some(id), Some(db)) = (self.own_list_at(row), &self.db) else {
            return;
        };
        let name = opendj_library::LIST_ICONS
            .get(icon)
            .filter(|_| icon > 0)
            .copied();
        if let Err(e) = db.set_playlist_icon(id, name) {
            eprintln!("can't change the list's icon: {e}");
        }
        self.reload_tree(None);
    }

    /// What deleting the list or folder at tree row `row` takes with it:
    /// the lists in a folder, or a list's tracks (which stay in the
    /// collection).
    pub(super) fn delete_detail(&self, row: usize) -> String {
        let (Some(id), Some(db), Some(&at)) =
            (self.own_list_at(row), &self.db, self.visible_nodes.get(row))
        else {
            return String::new();
        };
        if self.nodes[at].kind == KIND_FOLDER {
            let depth = self.nodes[at].depth;
            let inside = self.nodes[at + 1..]
                .iter()
                .take_while(|n| n.depth > depth)
                .filter(|n| n.playlist.is_some() && n.kind != KIND_FOLDER)
                .count();
            return match inside {
                0 => "The folder is empty.".to_string(),
                1 => "The list in it goes too. Its tracks stay in your library.".to_string(),
                n => format!("The {n} lists in it go too. Their tracks stay in your library."),
            };
        }
        match db.playlist_tracks(id).map(|t| t.len()).unwrap_or(0) {
            0 => "It's empty.".to_string(),
            n => format!("It holds {}. They stay in your library.", health::tracks(n)),
        }
    }

    pub(super) fn delete_node(&mut self, row: usize) {
        let (Some(id), Some(db)) = (self.own_list_at(row), &self.db) else {
            return;
        };
        if let Err(e) = db.delete_playlist(id) {
            eprintln!("can't delete the list: {e}");
        }
        let deleted_selected =
            self.nodes.get(self.current_node).and_then(|n| n.playlist) == Some(id);
        if deleted_selected {
            self.current_node = 0;
        }
        self.reload_tree(None);
    }

    /// Adds the tracks of rows `first..=last`, in order, to a playlist.
    pub(super) fn add_rows_to_playlist(&mut self, first: usize, last: usize, playlist: i64) {
        let indices = self.chosen_tracks(first, last);
        self.add_tracks(&indices, playlist);
    }

    /// Adds library tracks (indices into `library`), in order, to a playlist.
    pub(super) fn add_to_playlist(&mut self, indices: &[usize], playlist: i64) {
        if indices.is_empty() {
            return;
        }
        self.adopt(indices);
        let ids: Vec<_> = indices.iter().map(|&i| self.library[i].id).collect();
        if let Some(db) = &mut self.db {
            if let Err(e) = db.add_to_playlist(playlist, &ids) {
                eprintln!("can't add to the list: {e}");
            }
        }
        self.refresh_crates();
        if self.nodes.get(self.current_node).and_then(|n| n.playlist) == Some(playlist) {
            self.refresh_rows();
        }
    }

    /// Changes the library tracks `indices`, then lists the rows once.
    pub(super) fn change_tracks(
        &mut self,
        indices: &[usize],
        mut change: impl FnMut(&mut Track, Option<&Library>),
    ) {
        if indices.is_empty() {
            return;
        }
        self.adopt(indices);
        for &index in indices {
            let mut t = (*self.library[index]).clone();
            change(&mut t, self.db.as_ref());
            self.library[index] = Arc::new(t);
        }
        self.refresh_rows();
    }
}

/// What tracks dropped on a row of the library tree do.
#[derive(Debug, PartialEq)]
pub(super) enum TrackTarget {
    /// Join the DJ's playlist or crate.
    List(i64),
    /// Go into a new playlist (or crate, under Crates) made in the folder.
    NewIn { folder: i64, crates: bool },
    /// Can't go there; the row says why.
    Refused(&'static str),
}

/// Where tracks dropped on `nodes[at]` go; None for a row that takes
/// nothing and says nothing (a heading, a source, history).
pub(super) fn track_target(nodes: &[Node], at: usize) -> Option<TrackTarget> {
    let n = nodes.get(at)?;
    let id = n.playlist.filter(|_| !n.history)?;
    if n.locked {
        return Some(TrackTarget::Refused("Read-only"));
    }
    Some(match n.kind {
        KIND_LIST | KIND_CRATE => TrackTarget::List(id),
        KIND_FOLDER => TrackTarget::NewIn {
            folder: id,
            crates: on_crate_side(nodes, at),
        },
        KIND_SMART => TrackTarget::Refused("Smart: rules fill it"),
        _ => return None,
    })
}

/// Whether `nodes[at]` is under the Crates heading.
fn on_crate_side(nodes: &[Node], at: usize) -> bool {
    nodes[..at]
        .iter()
        .rev()
        .find(|n| n.kind == KIND_SECTION)
        .is_some_and(|n| n.name == "Crates")
}

impl Browser {
    /// Where tracks dropped on visible tree row `row` go.
    pub(super) fn track_target_at(&self, row: usize) -> Option<TrackTarget> {
        if self.tree != COLLECTION || self.history_tab {
            return None;
        }
        track_target(&self.nodes, *self.visible_nodes.get(row)?)
    }

    /// Tracks dropped on tree row `row`: into its list, or a new list made
    /// in its folder. Returns the new list's row, to name it there, or -1.
    pub(super) fn drop_tracks_at(&mut self, row: usize, data: &DataTransfer, moving: bool) -> i32 {
        match self.track_target_at(row) {
            Some(TrackTarget::List(list)) => {
                self.drop_tracks_on_list(data, list, moving);
                -1
            }
            Some(TrackTarget::NewIn { folder, crates }) => {
                let Some(list) = self.new_list_in(folder, crates) else {
                    return -1;
                };
                self.drop_tracks_on_list(data, list, moving);
                self.reload_tree(Some(list));
                self.visible_nodes
                    .iter()
                    .position(|&n| self.nodes[n].playlist == Some(list))
                    .map_or(-1, |p| p as i32)
            }
            _ => -1,
        }
    }

    /// Makes an empty playlist (or crate) first in `folder`.
    fn new_list_in(&mut self, folder: i64, crates: bool) -> Option<i64> {
        let db = self.db.as_ref()?;
        let taken: Vec<&str> = self
            .nodes
            .iter()
            .filter(|n| n.playlist.is_some())
            .map(|n| n.name.as_str())
            .collect();
        let made = if crates {
            db.create_crate(&untaken_name("New crate", &taken), Some(folder))
        } else {
            db.create_playlist(
                &untaken_name("New playlist", &taken),
                Some(folder),
                PlaylistKind::List,
            )
        };
        match made.and_then(|id| db.put_first(id).map(|_| id)) {
            Ok(id) => Some(id),
            Err(e) => {
                eprintln!("can't make a list: {e}");
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(name: &str, depth: i32, kind: i32, id: Option<i64>) -> Node {
        let mut n = Node::new(name, depth, kind, Contents::Folder);
        n.playlist = id;
        n
    }

    #[test]
    fn tracks_dropped_on_a_folder_make_a_list_in_it() {
        let mut imported = node("Imported list", 1, KIND_LIST, Some(9));
        imported.locked = true;
        let nodes = vec![
            node("Crates", 0, KIND_SECTION, None),
            node("Crate folder", 1, KIND_FOLDER, Some(1)),
            node("Warmup", 2, KIND_CRATE, Some(2)),
            node("Playlists", 0, KIND_SECTION, None),
            node("New folder", 1, KIND_FOLDER, Some(3)),
            node("MBW", 2, KIND_LIST, Some(4)),
            node("Deep", 1, KIND_SMART, Some(5)),
            imported,
        ];
        assert_eq!(track_target(&nodes, 0), None);
        assert_eq!(
            track_target(&nodes, 1),
            Some(TrackTarget::NewIn {
                folder: 1,
                crates: true
            })
        );
        assert_eq!(track_target(&nodes, 2), Some(TrackTarget::List(2)));
        assert_eq!(
            track_target(&nodes, 4),
            Some(TrackTarget::NewIn {
                folder: 3,
                crates: false
            })
        );
        assert_eq!(track_target(&nodes, 5), Some(TrackTarget::List(4)));
        assert!(matches!(
            track_target(&nodes, 6),
            Some(TrackTarget::Refused(_))
        ));
        assert!(matches!(
            track_target(&nodes, 7),
            Some(TrackTarget::Refused(_))
        ));
    }
}
