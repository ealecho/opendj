//! Which tracks a tree node shows: search, key reference, folders, smart
//! lists.

use super::*;

impl Browser {
    /// What searches compare tracks against: now, the track playing, and
    /// the duplicates.
    pub(super) fn context(&self) -> Context<'_> {
        Context {
            now: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs() as i64),
            deck: self.deck_ref,
            deck_track: self.deck_track,
            duplicates: Some(&self.duplicates),
            health: Some(&self.health),
            crates: Some(&self.crates),
            lists: Some(&self.lists),
        }
    }

    /// The tracks (indices into `library`) that `q` finds, among `within`
    /// or the whole library. Missing files are left out unless asked for.
    pub(super) fn search(&self, q: &Query, within: Option<&[usize]>) -> Vec<usize> {
        let cx = self.context();
        let missing_ok = q.wants_missing();
        let test = |&t: &usize| {
            let track = &self.library[t];
            (missing_ok || !track.info.missing) && q.matches(track, &self.indexed[t], &cx)
        };
        match within {
            Some(rows) => rows.iter().copied().filter(test).collect(),
            None => (0..self.library.len())
                .filter(|&t| self.in_collection(&self.library[t]))
                .filter(test)
                .collect(),
        }
    }

    /// The tempo and key of the track playing now (the first playing deck,
    /// else the first loaded one), for "mixes with deck".
    pub(super) fn playing_reference(&self) -> Option<(usize, f64, Option<Key>)> {
        let decks = (0..NUM_DECKS).filter(|&d| self.play[d].get_bool());
        let deck = decks
            .chain(0..NUM_DECKS)
            .find(|&d| self.loaded[d].is_some())?;
        let t = &self.library[*self.index_of.get(&self.loaded[deck]?)?];
        // The key it plays in, shifted or sped up, once the deck has it.
        let key = Key::from_mixxx_number(self.deck_key[deck].get()).or_else(|| Key::parse(&t.key));
        Some((t.id, t.bpm, key))
    }

    /// The rule keys mix by, and how far the marks reach: the shift tracks
    /// get on load, and at least one semitone.
    pub(super) fn current_key_rules(&self) -> (key::Mixing, i32) {
        (
            key::mixing(),
            (self.key_match_range.get().round() as i32).clamp(1, 2),
        )
    }

    /// Notes the track playing now; returns whether it changed.
    pub(super) fn update_reference(&mut self) -> bool {
        let r = self.playing_reference();
        let track = r.map(|(id, ..)| id);
        let reference = r.map(|(_, bpm, key)| (bpm, key));
        let rules = self.current_key_rules();
        let changed =
            track != self.deck_track || reference != self.deck_ref || rules != self.key_rules;
        self.deck_track = track;
        self.deck_ref = reference;
        self.key_rules = rules;
        changed
    }

    /// Whether a key mixes harmonically with the track playing now's.
    pub(crate) fn mixes_with_deck(&self, key: &str) -> bool {
        self.deck_ref
            .and_then(|(_, k)| k)
            .zip(Key::parse(key))
            .is_some_and(|(a, b)| a.compatible(b))
    }

    /// The semitones a track in `key` would be shifted to mix with the
    /// track playing now, within the marks' reach; 0 when it mixes as it is
    /// or nothing in reach does.
    pub(super) fn key_shift_to_deck(&self, key: &str) -> i32 {
        let (mixing, reach) = self.key_rules;
        match self.deck_ref.and_then(|(_, k)| k).zip(Key::parse(key)) {
            Some((theirs, mine)) if !mine.mixes(theirs, mixing) => {
                mine.shift_to_mix(theirs, reach, mixing).unwrap_or(0)
            }
            _ => 0,
        }
    }

    /// Whether the list shown depends on the track playing now.
    pub(super) fn follows_deck(&self) -> bool {
        self.filter.filters.follows_deck()
            || Query::parse(&self.search).uses_deck()
            || self.nodes.get(self.current_node).is_some_and(
                |n| matches!(&n.contents, Contents::Query(q) if Query::parse(q).uses_deck()),
            )
    }

    pub(super) fn node_tracks(&self, i: usize) -> Vec<usize> {
        // Missing files only show in their own lists, mixed sets only in
        // theirs.
        let all = || {
            (0..self.library.len())
                .filter(|&t| !self.library[t].info.missing && self.in_collection(&self.library[t]))
                .collect::<Vec<_>>()
        };
        let Some(node) = self.nodes.get(i) else {
            return Vec::new();
        };
        match &self.resolved(&node.contents) {
            Contents::Stream(_) | Contents::Store(_) | Contents::OtherStores | Contents::Wanted => {
                Vec::new()
            }
            Contents::Playlist(id) => self
                .db
                .as_ref()
                .and_then(|db| db.playlist_tracks(*id).ok())
                .unwrap_or_default()
                .into_iter()
                .filter_map(|t| self.index_of.get(&t).copied())
                .collect(),
            Contents::HistoryDay(sets) => sets
                .iter()
                .flat_map(|id| {
                    self.db
                        .as_ref()
                        .and_then(|db| db.playlist_tracks(*id).ok())
                        .unwrap_or_default()
                })
                .filter_map(|t| self.index_of.get(&t).copied())
                .collect(),
            Contents::All => all(),
            Contents::Dir(dir) if self.files.dir.as_ref() == Some(dir) => self
                .files
                .paths
                .iter()
                .filter_map(|p| self.path_index.get(p).copied())
                .collect(),
            Contents::Dir(_) => Vec::new(),
            Contents::Under(dir) => self.tracks_under(dir),
            Contents::InboxAlbum(dir) => self.inbox_album_tracks(dir),
            Contents::Albums(dirs) => dirs.iter().flat_map(|d| self.album_tracks(d)).collect(),
            Contents::List(ids) => ids.clone(),
            Contents::Stage(stage) => all()
                .into_iter()
                .filter(|&t| self.at_stage(&self.library[t], *stage))
                .collect(),
            Contents::Query(q) => self.smart_tracks(i, q),
            Contents::Health(Some(Check::Duplicate)) => self.dupe_rows(None),
            Contents::Dupes(case) => self.dupe_rows(Some(*case)),
            Contents::Health(Some(check)) => self.health_tracks(*check),
            Contents::Health(None) | Contents::Area(_) => Vec::new(),
            Contents::Ignored => self.ignored_tracks(),
            // Store rows: tracks no longer in the library.
            Contents::Quarantine => Vec::new(),
            Contents::Tags | Contents::Lists => Vec::new(),
            Contents::Label(l) => all()
                .into_iter()
                .filter(|&t| {
                    self.library[t]
                        .info
                        .tags
                        .iter()
                        .any(|x| opendj_engine::same_tag(&x.name, l))
                })
                .collect(),
            Contents::Folder => self.folder_tracks(i, false),
        }
    }

    /// The tracks in the lists below folder node `i`, each once; with
    /// `lists_only`, smart lists' tracks left out (a smart list scoped to
    /// its folder looks through the folder's other lists).
    pub(super) fn folder_tracks(&self, i: usize, lists_only: bool) -> Vec<usize> {
        let node = &self.nodes[i];
        let mut ids = Vec::new();
        let mut seen = HashSet::new();
        for j in i + 1..self.nodes.len() {
            let n = &self.nodes[j];
            if n.depth <= node.depth || n.history != node.history {
                break;
            }
            if lists_only && matches!(n.contents, Contents::Query(_) | Contents::Folder) {
                continue;
            }
            for t in self.node_tracks(j) {
                if seen.insert(t) {
                    ids.push(t);
                }
            }
        }
        ids
    }

    /// The tracks of the lists in the folder node `i` sits in, for a smart
    /// list scoped to its folder; None at the top level (the whole
    /// collection).
    pub(super) fn parent_tracks(&self, i: usize) -> Option<Vec<usize>> {
        let depth = self.nodes[i].depth;
        let parent = (0..i)
            .rev()
            .find(|&j| self.nodes[j].depth < depth)
            .filter(|&j| {
                matches!(self.nodes[j].contents, Contents::Folder)
                    && self.nodes[j].kind != KIND_SECTION
            })?;
        Some(self.folder_tracks(parent, true))
    }

    /// The tracks of the smart list at node `i` with search `q`: what it
    /// finds (in its folder's lists, when scoped to them), then its limit.
    pub(super) fn smart_tracks(&self, i: usize, q: &str) -> Vec<usize> {
        // The list whose rules are on the bar follows the chips.
        let editing = self
            .rules
            .as_ref()
            .filter(|r| i == self.current_node && self.nodes[i].playlist == Some(r.id));
        let text = match editing {
            Some(_) => self.rules_text(),
            None => q.to_string(),
        };
        let query = Query::parse(&text);
        let scope = query.in_parent().then(|| self.parent_tracks(i)).flatten();
        let mut found = self.search(&query, scope.as_deref());
        let limit = match editing {
            Some(r) => r.limit,
            None => self.nodes[i]
                .playlist
                .and_then(|id| self.smart_limits.get(&id).copied()),
        };
        if let Some(limit) = limit {
            limit.apply(&mut found, |t| &self.library[t]);
        }
        found
    }
}
