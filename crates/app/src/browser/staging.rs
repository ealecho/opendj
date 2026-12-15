//! The stages in the browser (see [`opendj_library::stages`]): Inbox, In
//! Prep and Play Ready, listed under Library Health's Intake, and moving
//! tracks between them from the track menu, a Health page's buttons or by
//! dropping them on a stage.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use opendj_engine::{Source, Track};
use opendj_library::query::Indexed;
use opendj_library::stages::{self, Stage};
use opendj_library::Change;

use super::{file_path, is_browsed, Browser, Contents, Node, Undo, KIND_INBOX, KIND_TRIAGE};
use crate::analysis_queue::AnalysisQueue;
use crate::{settings, LibraryEdit};

/// The stages with work left, as Library Health's Intake lists them:
/// Play Ready is where tracks end up, a filter on the track list.
pub(super) fn stage_nodes() -> Vec<Node> {
    [(Stage::Inbox, KIND_INBOX), (Stage::Triage, KIND_TRIAGE)]
        .into_iter()
        .map(|(stage, kind)| Node::new(stage.title(), 0, kind, Contents::Stage(stage)))
        .collect()
}

/// The number `LibraryEdit.stage-of` gives a stage.
pub(super) fn stage_number(stage: &str) -> i32 {
    match Stage::from_name(stage) {
        None => 0,
        Some(Stage::Inbox) => 1,
        Some(Stage::Triage) => 2,
        Some(Stage::Collection) => 3,
    }
}

fn stage_from_number(n: i32) -> Option<Stage> {
    match n {
        1 => Some(Stage::Inbox),
        2 => Some(Stage::Triage),
        3 => Some(Stage::Collection),
        _ => None,
    }
}

/// What the menu and the undo line call a change.
pub(super) fn change_label(stage: Stage) -> &'static str {
    match stage {
        Stage::Inbox => "To Inbox",
        Stage::Triage => "To Prep",
        Stage::Collection => "To Play Ready",
    }
}

impl Browser {
    pub(super) fn install_staging(
        edit: &LibraryEdit,
        with: &(impl Fn(&dyn Fn(&mut Browser)) + Clone + 'static),
    ) {
        let w = with.clone();
        edit.on_stage_of(move |row| {
            let stage = std::cell::Cell::new(0);
            w(&|b| {
                let n = b
                    .rows
                    .get(row as usize)
                    .copied()
                    .flatten()
                    .and_then(|i| b.library.get(i))
                    .map_or(0, |t| stage_number(&t.info.stage));
                stage.set(n);
            });
            stage.get()
        });
        let w = with.clone();
        edit.on_set_stage(move |first, last, stage| {
            w(&|b| {
                let Some(stage) = stage_from_number(stage) else {
                    return;
                };
                let indices = b.chosen_tracks(first.max(0) as usize, last.max(0) as usize);
                b.change_stage(&indices, stage);
            })
        });
        let w = with.clone();
        edit.on_undo_stage(move || w(&|b| b.undo_stage()));
    }

    /// Whether `t` is at `stage`.
    pub(super) fn at_stage(&self, t: &Track, stage: Stage) -> bool {
        t.info.stage == stage.name() && !is_browsed(t)
    }

    /// Reads which files are waiting to move, and where to.
    pub(super) fn read_pending_moves(&mut self) {
        self.pending_moves = self
            .db
            .as_ref()
            .and_then(|db| db.pending_moves().ok())
            .unwrap_or_default()
            .into_iter()
            .map(|m| (m.track, m.to))
            .collect();
    }

    /// The stage a row of the tree stands for.
    pub(super) fn stage_at(&self, row: usize) -> Option<Stage> {
        match &self.nodes.get(*self.visible_nodes.get(row)?)?.contents {
            Contents::Stage(stage) => Some(*stage),
            _ => None,
        }
    }

    /// Moves library tracks (indices into `library`) to `stage`. The
    /// stage is saved at once; files move now if the DJ has file moves on,
    /// else their moves wait (see [`opendj_library::Library::apply_moves`]).
    /// Going from the inbox to triage, a file is renamed "Artist - Title
    /// (Remix)". A file already somewhere in the stage's folder stays.
    pub(super) fn change_stage(&mut self, indices: &[usize], stage: Stage) {
        if !self.folders.is_set() || !self.saved() {
            return;
        }
        self.adopt(indices);
        let rename = stage == Stage::Triage && settings::rename_to_triage();
        let mut planned: HashSet<PathBuf> = HashSet::new();
        let mut picked: Vec<(usize, Option<PathBuf>)> = Vec::new();
        for &i in indices {
            let Some(t) = self.library.get(i).filter(|t| !is_browsed(t)) else {
                continue;
            };
            let Some(path) = file_path(t) else { continue };
            let here = self.folders.stage_of(path) == Some(stage);
            let to = if here {
                None
            } else {
                let from_inbox = matches!(t.info.stage.as_str(), "" | "inbox");
                let name = (rename && from_inbox)
                    .then(|| stages::clean_name(t, path))
                    .flatten();
                stages::destination(&self.folders, stage, path, name.as_deref(), |p| {
                    p.exists() || planned.contains(p) || self.path_index.contains_key(p)
                })
            };
            if let Some(to) = &to {
                planned.insert(to.clone());
            }
            picked.push((i, to));
        }
        if picked.is_empty() {
            return;
        }
        let Some(db) = &mut self.db else { return };
        let changes: Vec<Change> = picked
            .iter()
            .map(|(i, to)| Change {
                track: self.library[*i].id,
                to: to.clone(),
            })
            .collect();
        let batch = match db.change_stage(&changes, stage) {
            Ok(b) => b,
            Err(e) => {
                eprintln!("can't change the stage: {e}");
                return;
            }
        };
        let failed: HashSet<PathBuf> = if settings::move_files() {
            match db.apply_moves() {
                Ok(r) => r
                    .failed
                    .into_iter()
                    .map(|(path, why)| {
                        eprintln!("can't move {}: {why}", path.display());
                        path
                    })
                    .collect(),
                Err(e) => {
                    eprintln!("can't move files: {e}");
                    return;
                }
            }
        } else {
            HashSet::new()
        };
        let moving = settings::move_files();
        for (i, to) in &picked {
            let mut t = (*self.library[*i]).clone();
            t.info.stage = stage.name().into();
            if let (true, Some(to), Some(from)) = (moving, to, file_path(&t).map(Path::to_path_buf))
            {
                if !failed.contains(&from) {
                    self.path_index.remove(&from);
                    self.path_index.insert(to.clone(), *i);
                    t.source = Source::File(to.clone());
                }
            }
            self.indexed[*i] = Indexed::new(&t);
            self.library[*i] = Arc::new(t);
        }
        self.read_pending_moves();
        let label = change_label(stage);
        let n = picked.len();
        self.undo = Some(Undo {
            batch: Some(batch),
            text: format!("Undo {label} ({n} track{})", if n == 1 { "" } else { "s" }),
            restore: Vec::new(),
            changes: None,
            relinked: Vec::new(),
            lists: Vec::new(),
        });
        if stage == Stage::Triage {
            let tracks: Vec<Arc<Track>> = picked
                .iter()
                .map(|(i, _)| self.library[*i].clone())
                .collect();
            self.analysis.add(&tracks);
        }
        self.refresh_tree();
        self.refresh_rows();
        self.refresh_prep();
    }

    /// Takes back the last stage change (stages, file moves and all), or
    /// the last merge of copies.
    fn undo_stage(&mut self) {
        let Some(undo) = self.undo.take() else {
            return;
        };
        if !undo.lists.is_empty() {
            self.restore_lists(undo.lists);
            return;
        }
        if let Some(batch) = undo.changes {
            self.undo_tag_changes(batch);
            return;
        }
        if !undo.relinked.is_empty() {
            self.unlink(&undo.relinked);
            return;
        }
        let Some(db) = &mut self.db else { return };
        let report = match undo.batch.map(|b| db.undo_batch(b)) {
            None => Default::default(),
            Some(Ok(r)) => r,
            Some(Err(e)) => {
                eprintln!("can't undo: {e}");
                return;
            }
        };
        for (path, why) in &report.failed {
            eprintln!("can't move {} back: {why}", path.display());
        }
        if !undo.restore.is_empty() {
            if let Err(e) = db.restore_tracks(Some(&undo.restore)) {
                eprintln!("can't bring the copies back: {e}");
            }
            self.health_status = format!(
                "{} back in your library.",
                super::health::tracks(undo.restore.len())
            );
            self.reload_library();
            self.refresh_tree();
            self.refresh_rows();
            return;
        }
        // Stages and paths come back from the library as it is now (only
        // those: whether files are there isn't looked at again).
        let tracks = match db.all_tracks(|_| true) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("can't read the library: {e}");
                return;
            }
        };
        let by_id: HashMap<usize, Track> = tracks.into_iter().map(|t| (t.id, t)).collect();
        self.read_pending_moves();
        for i in 0..self.library.len() {
            let Some(saved) = by_id.get(&self.library[i].id) else {
                continue;
            };
            let current = &self.library[i];
            if saved.info.stage == current.info.stage && file_path(saved) == file_path(current) {
                continue;
            }
            let mut t = (**current).clone();
            t.info.stage = saved.info.stage.clone();
            if let (Some(old), Some(new)) = (file_path(current), file_path(saved)) {
                if old != new {
                    self.path_index.remove(old);
                    self.path_index.insert(new.to_path_buf(), i);
                }
            }
            t.source = saved.source.clone();
            self.indexed[i] = Indexed::new(&t);
            self.library[i] = Arc::new(t);
        }
        self.refresh_tree();
        self.refresh_rows();
        self.refresh_prep();
    }

    /// Shows the track menu's stage lines as things are now.
    pub(super) fn refresh_stage_ui(&self, edit: &LibraryEdit) {
        edit.set_stages(self.folders.is_set() && self.saved());
        let undo = self.undo.as_ref().map_or("", |u| u.text.as_str());
        edit.set_undo_text(undo.into());
        crate::app_menu::set_undo_text(undo);
    }

    /// Queues the tracks in triage that still need their tempo or key.
    pub(super) fn queue_triage_analysis(&mut self) {
        let triage: Vec<Arc<Track>> = self
            .library
            .iter()
            .filter(|t| self.at_stage(t, Stage::Triage) && AnalysisQueue::needs(t))
            .cloned()
            .collect();
        self.analysis.add(&triage);
    }

    /// Saves what background analysis found since last time, then the
    /// covers found online for the tracks analysed.
    ///
    /// Tracks that finish close together are saved and shown together, at
    /// most every [`super::analysis::APPLY_EVERY`], so a long batch doesn't
    /// keep the UI busy.
    pub fn poll_analysis(&mut self) {
        let finished = self.analysis.take();
        let due = self
            .analysis_shown
            .due(finished, self.analysis.progress().is_none());
        // While a deck plays, a few at a time so no tick runs over a frame.
        let playing = opendj_engine::background::playing();
        let done = self.analysis_shown.slice(due, playing);
        let changed = !done.is_empty();
        if changed {
            for t in &done {
                self.learn_background(t);
            }
            let done: Vec<Option<Arc<Track>>> =
                done.into_iter().map(|t| Some(Arc::new(t))).collect();
            self.learn_analysis(&done);
        }
        if self.analysis_shown.tree_due(changed, playing) {
            self.refresh_tree();
        }
        for (id, data) in self.analysis.take_covers() {
            if let Some(&i) = self.index_of.get(&id) {
                if let Err(e) = self.keep_cover(i, &data) {
                    eprintln!("can't keep the cover found: {e}");
                }
            }
        }
        for id in self.analysis.take_lyrics() {
            self.lyrics_saved(id);
        }
        self.show_analysis();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_are_named_by_where_tracks_go() {
        assert_eq!(change_label(Stage::Inbox), "To Inbox");
        assert_eq!(change_label(Stage::Triage), "To Prep");
        assert_eq!(change_label(Stage::Collection), "To Play Ready");
    }

    #[test]
    fn intake_lists_the_stages_with_work_left() {
        let stages: Vec<_> = stage_nodes().into_iter().map(|n| n.contents).collect();
        assert_eq!(stages.len(), 2);
        assert!(matches!(stages[1], Contents::Stage(Stage::Triage)));
    }
}
