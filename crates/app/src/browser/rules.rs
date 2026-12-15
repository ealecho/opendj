//! A smart list's rules on the filter bar: clicking one of the DJ's smart
//! lists puts its search on the bar as chips (see
//! `opendj_library::rules`), titled Rules, with its scope first and a
//! Limit chip. The list follows the chips at once; Save keeps them, Save
//! as New makes another smart list, Revert goes back. Leaving with
//! changes asks whether to keep them. The DJ's own bar comes back after.

use opendj_engine::key::Key;
use opendj_library::query::{self, and_text, keyword};
use opendj_library::rules::{Op, Rule, Rules};
use opendj_library::smart::{Limit, LimitBy};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::filters::{scope_field, Field, Filters, Kind};
use super::{Browser, Contents, KIND_FOLDER};
use crate::FilterUi;

/// A smart list's rules while they are on the bar.
pub(super) struct RuleEdit {
    pub id: i64,
    pub name: String,
    /// What the list keeps, to tell changes from it.
    pub saved_text: String,
    pub saved_limit: Option<Limit>,
    /// Search text the chips can't show.
    pub rest: String,
    pub limit: Option<Limit>,
    /// What the Limit chip's count box says, while it is being typed.
    pub limit_count: String,
    /// The DJ's own bar and whether it was showing, back when the rules go.
    stash: Filters,
    was_shown: bool,
}

/// A smart list left with changes, waiting for Save or Discard.
pub(super) struct Leaving {
    id: i64,
    text: String,
    limit: Option<Limit>,
}

/// The label a picked term shows: its value (`genre:="Deep House"` is
/// "Deep House"), a key in the DJ's notation, a colour's name.
fn label_of(term: &str, camelot: bool) -> String {
    let value = term.split_once(':').map_or(term, |(_, v)| v);
    let value = value.trim_start_matches('=').trim_matches('"');
    if term.starts_with("key:") {
        if let Some(k) = Key::parse(value) {
            return k.label(camelot);
        }
    }
    if term == "in:parent" {
        return "Its folder".into();
    }
    if let Some(st) = term
        .strip_prefix("stage:")
        .and_then(opendj_library::stages::Stage::from_search)
    {
        return st.title().into();
    }
    if value.is_empty() {
        return "(none)".into();
    }
    let mut c = value.chars();
    match c.next() {
        Some(f) if term.starts_with("color:") => f.to_uppercase().chain(c).collect(),
        _ => value.to_string(),
    }
}

/// Whether search field `name` (before the colon) is the bar's `field`.
fn is_field(field: &Field, name: &str, names: &query::FieldNames) -> bool {
    if field.id == name {
        return true;
    }
    match (field.kind, name) {
        (Kind::Crates, "crates") | (Kind::Lists, "lists" | "playlist") => true,
        (Kind::Tags(id), _) => names.group(id).is_some_and(|g| keyword(&g.name) == name),
        _ => false,
    }
}

/// Puts `rule` on `bar` as `field`'s chip; false when the chip can't show
/// it.
fn put(bar: &mut Filters, field: &Field, rule: &Rule, camelot: bool) -> bool {
    let id = field.id.clone();
    let picks = |bar: &mut Filters| {
        bar.picked.insert(
            id.clone(),
            rule.terms
                .iter()
                .map(|t| (t.clone(), label_of(t, camelot)))
                .collect(),
        );
    };
    let range = |op: &Op| -> Option<(String, String)> {
        match op {
            Op::Number { cmp, a, b } => match cmp.as_str() {
                "-" => Some((a.clone(), b.clone())),
                ">=" => Some((a.clone(), String::new())),
                "<=" => Some((String::new(), a.clone())),
                "=" => Some((a.clone(), a.clone())),
                _ => None,
            },
            // `rating:4`, `played:0`: one value.
            Op::AnyOf if rule.terms.len() == 1 => {
                let v = rule.terms[0].split_once(':')?.1;
                v.parse::<f64>()
                    .ok()
                    .map(|_| (v.to_string(), v.to_string()))
            }
            _ => None,
        }
    };
    match field.kind {
        Kind::Bpm => match range(&rule.op) {
            Some((a, b)) => {
                bar.bpm_low = a;
                bar.bpm_high = b;
            }
            None => return false,
        },
        Kind::Rating | Kind::Played => match range(&rule.op) {
            Some(r) => {
                bar.ranges.insert(id.clone(), r);
            }
            None => return false,
        },
        Kind::Added => match rule.op {
            Op::InLast(d) => {
                bar.days.insert(id.clone(), (false, d.to_string()));
            }
            Op::NotInLast(d) => {
                bar.days.insert(id.clone(), (true, d.to_string()));
            }
            _ => return false,
        },
        Kind::Scope => match (&rule.op, rule.terms.as_slice()) {
            (Op::AnyOf, [_]) => picks(bar),
            _ => return false,
        },
        Kind::Tags(_) if rule.op == Op::AllOf => {
            picks(bar);
            bar.match_all.insert(id.clone());
        }
        _ => match rule.op {
            Op::AnyOf => picks(bar),
            Op::NoneOf => {
                picks(bar);
                bar.negated.insert(id.clone());
            }
            _ => return false,
        },
    }
    if !bar.pinned.contains(&id) {
        bar.pinned.push(id);
    }
    true
}

impl Browser {
    /// The search the chips stand for now, with the text they can't show.
    pub(super) fn rules_text(&self) -> String {
        let Some(r) = &self.rules else {
            return String::new();
        };
        let f = &self.filter;
        let fields = &f.fields;
        let mut bar = f.filters.clone();
        let follows = bar.follows_deck();
        bar.bpm_follow = false;
        bar.key_follow = false;
        // The scope always holds, whether all rules or any are needed.
        let scope_fields: Vec<Field> = fields
            .iter()
            .filter(|f| f.kind == Kind::Scope)
            .cloned()
            .collect();
        let scope = Filters {
            any: false,
            ..bar.clone()
        }
        .text(&scope_fields, None);
        let mut text = bar.text_except(fields, None, "in");
        if follows {
            text = if bar.any && !text.is_empty() {
                format!("{text} | ~deck")
            } else {
                and_text(&text, "~deck")
            };
        }
        if bar.any && text.contains(" | ") {
            text = format!("({text})");
        }
        let text = and_text(&scope, &text);
        let rest = r.rest.trim();
        if rest.is_empty() {
            text
        } else if bar.any && text.contains(" | ") {
            format!("({text}) {rest}")
        } else {
            and_text(&text, rest)
        }
    }

    /// The rules differ from what the smart list keeps.
    fn rules_dirty(&self) -> bool {
        self.rules.as_ref().is_some_and(|r| {
            r.limit != r.saved_limit || !same_rules(&self.rules_text(), &r.saved_text)
        })
    }

    /// The smart list now selected, when it is the DJ's own: its id, name,
    /// search and limit.
    fn own_smart_list(&self) -> Option<(i64, String, String, Option<Limit>)> {
        if self.tree != super::COLLECTION || self.history_tab {
            return None;
        }
        let node = self.nodes.get(self.current_node)?;
        let Contents::Query(q) = &node.contents else {
            return None;
        };
        if node.locked {
            return None;
        }
        let id = node.playlist?;
        // Read afresh: the limits kept in the browser may not be loaded yet.
        let limit = self
            .db
            .as_ref()
            .and_then(|db| db.playlists().ok())
            .and_then(|all| all.into_iter().find(|p| p.id == id))
            .and_then(|p| p.limit)
            .or_else(|| self.smart_limits.get(&id).copied());
        Some((id, node.name.clone(), q.clone(), limit))
    }

    /// Puts the selected smart list's rules on the bar, or takes them off
    /// when another list is selected (asking first about changes).
    pub(super) fn sync_rules(&mut self) {
        let target = self.own_smart_list();
        let current = self.rules.as_ref().map(|r| r.id);
        if let (Some(r), Some((id, name, text, limit))) = (&mut self.rules, &target) {
            if r.id == *id {
                // Renamed, or its search changed elsewhere (Edit as Search
                // Text): the bar follows.
                r.name = name.clone();
                if r.saved_text != *text || r.saved_limit != *limit {
                    r.saved_text = text.clone();
                    r.saved_limit = *limit;
                    let (text, limit) = (text.clone(), *limit);
                    self.load_rules(&text, limit);
                }
                self.refresh_filter_ui();
                return;
            }
        }
        if current.is_some() {
            if self.rules_dirty() {
                let r = self.rules.as_ref().unwrap();
                self.leaving = Some(Leaving {
                    id: r.id,
                    text: self.rules_text(),
                    limit: r.limit,
                });
                if let Some(app) = self.app.upgrade() {
                    let ui = app.global::<FilterUi>();
                    ui.set_leave_name(r.name.clone().into());
                    ui.set_leave_open(true);
                }
            }
            self.end_rules();
        }
        if let Some((id, name, text, limit)) = target {
            let shown = self
                .app
                .upgrade()
                .is_some_and(|a| a.global::<FilterUi>().get_shown());
            self.rules = Some(RuleEdit {
                id,
                name,
                saved_text: text.clone(),
                saved_limit: limit,
                rest: String::new(),
                limit,
                limit_count: limit.map_or_else(|| "25".into(), |l| l.count.to_string()),
                stash: self.filter.filters.clone(),
                was_shown: shown,
            });
            self.filter.fields.insert(0, scope_field());
            self.load_rules(&text, limit);
            if let Some(app) = self.app.upgrade() {
                app.global::<FilterUi>().set_shown(true);
            }
        }
        self.refresh_filter_ui();
    }

    /// Takes the rules off the bar and gives the DJ's own bar back.
    fn end_rules(&mut self) {
        if let Some(r) = self.rules.take() {
            self.filter.filters = r.stash;
            self.filter.fields.retain(|f| f.kind != Kind::Scope);
            self.filter.editing = None;
            if let Some(app) = self.app.upgrade() {
                app.global::<FilterUi>().set_shown(r.was_shown);
            }
        }
    }

    /// Shows `text` and `limit` on the bar as the rules.
    fn load_rules(&mut self, text: &str, limit: Option<Limit>) {
        let rules = Rules::parse(text);
        let Some(edit) = &self.rules else { return };
        let mut bar = Filters {
            tolerance: edit.stash.tolerance,
            key_match: edit.stash.key_match,
            any: rules.any,
            ..Default::default()
        };
        let fields = self.filter.fields.clone();
        let mut rest: Vec<String> = Vec::new();
        for rule in &rules.rules {
            let placed = match rule.op {
                Op::FollowDeck if !bar.bpm_follow => {
                    bar.bpm_follow = true;
                    bar.key_follow = true;
                    for id in ["bpm", "key"] {
                        if !bar.pinned.iter().any(|p| p == id) {
                            bar.pinned.push(id.into());
                        }
                    }
                    true
                }
                _ => {
                    let name = if rule.field == "stage" {
                        "in"
                    } else {
                        &rule.field
                    };
                    match fields
                        .iter()
                        .find(|f| is_field(f, name, &self.filter.names))
                    {
                        Some(f) if !bar.active(f) => put(&mut bar, f, rule, self.camelot),
                        _ => false,
                    }
                }
            };
            if !placed {
                rest.extend(rule.text(false));
            }
        }
        if !rules.rest.is_empty() {
            rest.push(rules.rest.clone());
        }
        // The scope chip always first.
        bar.pinned.retain(|p| p != "in");
        bar.pinned.insert(0, "in".into());
        self.filter.filters = bar;
        self.filter.editing = None;
        if let Some(edit) = &mut self.rules {
            edit.rest = rest.join(" ");
            edit.limit = limit;
        }
    }

    /// What the rules UI shows: the title, the Limit chip, Save.
    pub(super) fn refresh_rules_ui(&self) {
        let Some(app) = self.app.upgrade() else {
            return;
        };
        let ui = app.global::<FilterUi>();
        ui.set_rules_mode(self.rules.is_some());
        let Some(r) = &self.rules else { return };
        ui.set_rules_dirty(self.rules_dirty());
        ui.set_rules_name(r.name.clone().into());
        ui.set_rules_any(self.filter.filters.any);
        ui.set_rules_rest(r.rest.clone().into());
        ui.set_limit_on(r.limit.is_some());
        ui.set_limit_text(r.limit.map_or_else(|| "--".into(), |l| l.label()).into());
        ui.set_limit_count(r.limit_count.clone().into());
        ui.set_limit_by(
            r.limit
                .map(|l| {
                    LimitBy::ALL
                        .iter()
                        .position(|b| std::mem::discriminant(b) == std::mem::discriminant(&l.by))
                        .unwrap_or(0)
                })
                .unwrap_or(0) as i32,
        );
    }

    /// The chips changed one of the rules.
    pub(super) fn rules_changed(&mut self) {
        // The list's count in the tree follows too.
        self.refresh_tree();
        self.refresh_rows();
        self.refresh_filter_ui();
    }

    pub(super) fn set_rules_rest(&mut self, text: &str) {
        if let Some(r) = &mut self.rules {
            r.rest = text.trim().to_string();
        }
        self.rules_changed();
    }

    pub(super) fn set_rules_any(&mut self, any: bool) {
        self.filter.filters.any = any;
        self.rules_changed();
    }

    /// The Limit chip: on with `count` tracks picked by `by` (an index
    /// into `LimitBy::ALL`), or off.
    pub(super) fn set_limit(&mut self, on: bool, count: &str, by: usize) {
        let Some(r) = &mut self.rules else { return };
        r.limit_count = count.trim().to_string();
        let by = match LimitBy::ALL.get(by).copied().unwrap_or(LimitBy::MostPlayed) {
            // Keep the pick it has, else a fresh one.
            LimitBy::Random(_) => match r.limit.map(|l| l.by) {
                Some(LimitBy::Random(seed)) => LimitBy::Random(seed),
                _ => LimitBy::Random(seed()),
            },
            other => other,
        };
        r.limit = match count.trim().parse::<u32>() {
            Ok(n) if on && n > 0 => Some(Limit { count: n, by }),
            _ if on => r.limit.map(|l| Limit { by, ..l }),
            _ => None,
        };
        self.rules_changed();
    }

    pub(super) fn reshuffle(&mut self) {
        if let Some(Limit {
            by: by @ LimitBy::Random(_),
            ..
        }) = self.rules.as_mut().and_then(|r| r.limit.as_mut())
        {
            *by = LimitBy::Random(seed());
        }
        self.rules_changed();
    }

    /// Save: the smart list keeps the rules on the bar.
    pub(super) fn save_rules(&mut self) {
        let text = self.rules_text();
        let Some(r) = &mut self.rules else { return };
        let Some(db) = &self.db else { return };
        if let Err(e) = db
            .set_query(r.id, &text)
            .and_then(|_| db.set_limit(r.id, r.limit))
        {
            eprintln!("can't save the smart list: {e}");
            return;
        }
        r.saved_text = text;
        r.saved_limit = r.limit;
        let id = r.id;
        self.reload_tree(Some(id));
        self.rules_changed();
    }

    /// Revert: the rules as the smart list keeps them.
    pub(super) fn revert_rules(&mut self) {
        let Some(r) = &self.rules else { return };
        let (text, limit) = (r.saved_text.clone(), r.saved_limit);
        if let Some(r) = &mut self.rules {
            r.limit_count = limit.map_or_else(|| "25".into(), |l| l.count.to_string());
        }
        self.load_rules(&text, limit);
        self.rules_changed();
    }

    /// The question asked on leaving a smart list with changes: keep them
    /// (`save`) or let them go.
    pub(super) fn answer_leaving(&mut self, save: bool) {
        let Some(l) = self.leaving.take() else { return };
        if save {
            if let Some(db) = &self.db {
                if let Err(e) = db
                    .set_query(l.id, &l.text)
                    .and_then(|_| db.set_limit(l.id, l.limit))
                {
                    eprintln!("can't save the smart list: {e}");
                }
            }
            self.reload_tree(None);
            self.refresh_rows();
        }
        if let Some(app) = self.app.upgrade() {
            app.global::<FilterUi>().set_leave_open(false);
        }
    }

    /// The DJ's folders a new smart list can go in, as the Save popup
    /// lists them (the top of Playlists first), with their ids, and the
    /// one the selected list is in.
    pub(super) fn save_folders(&self) -> (Vec<String>, Vec<Option<i64>>, usize) {
        let mut names = vec!["Playlists".to_string()];
        let mut ids = vec![None];
        let mut default = 0;
        let own = |n: &super::Node| n.kind == KIND_FOLDER && !n.locked && n.playlist.is_some();
        let mut parents: Vec<(i32, usize)> = Vec::new();
        for (i, n) in self.nodes.iter().enumerate() {
            while parents.last().is_some_and(|&(d, _)| d >= n.depth) {
                parents.pop();
            }
            if own(n) && !self.crate_side(i) {
                names.push(format!(
                    "{}{}",
                    "   ".repeat((n.depth - 1).max(0) as usize),
                    n.name
                ));
                ids.push(n.playlist);
                parents.push((n.depth, ids.len() - 1));
            }
            if i == self.current_node {
                default = match (own(n), parents.last()) {
                    (true, _) => ids.len() - 1,
                    (false, Some(&(_, at))) if n.depth > 1 => at,
                    _ => 0,
                };
            }
        }
        (names, ids, default)
    }

    /// Whether tree node `i` sits under Crates rather than Playlists.
    fn crate_side(&self, i: usize) -> bool {
        self.nodes[..=i]
            .iter()
            .rev()
            .find(|n| n.kind == super::KIND_SECTION)
            .is_some_and(|n| n.name == "Crates")
    }

    /// A name for a smart list from the chips: "Electronic · 90–100 BPM".
    pub(super) fn suggested_name(&self) -> String {
        let f = &self.filter;
        let mut parts: Vec<String> = Vec::new();
        if !self.search.trim().is_empty() && self.rules.is_none() {
            parts.push(self.search.trim().to_string());
        }
        for field in f.filters.shown(&f.fields) {
            if !f.filters.active(field) || field.kind == Kind::Scope {
                continue;
            }
            let value = f.filters.summary(field, None, self.camelot);
            parts.push(match field.kind {
                Kind::Bpm => format!("{value} BPM"),
                Kind::Text | Kind::Tags(_) | Kind::Key | Kind::Year => value,
                _ => format!("{} {value}", field.label),
            });
        }
        let name = parts.join(" · ");
        if name.is_empty() {
            "New Smart Playlist".into()
        } else {
            name.chars().take(60).collect()
        }
    }

    /// Fills the Save popup: the folders and a suggested name.
    pub(super) fn refresh_save_popup(&self) {
        let Some(app) = self.app.upgrade() else {
            return;
        };
        let ui = app.global::<FilterUi>();
        let (names, _, default) = self.save_folders();
        ui.set_folders(ModelRc::new(VecModel::from(
            names
                .into_iter()
                .map(SharedString::from)
                .collect::<Vec<_>>(),
        )));
        ui.set_folder_default(default as i32);
        ui.set_name_suggestion(self.suggested_name().into());
    }

    /// Saves the bar as a new smart list called `name` in folder `folder`
    /// (an index into the Save popup's list), and selects it. With rules
    /// on the bar, the smart list they came from stays as it was.
    pub(super) fn save_new_smart_list(&mut self, name: &str, folder: usize) {
        let (_, ids, _) = self.save_folders();
        let parent = ids.get(folder).copied().flatten();
        let (text, limit) = match &self.rules {
            Some(r) => (self.rules_text(), r.limit),
            None => (
                query::and_text(self.search.trim(), &self.filter.saved_text()),
                None,
            ),
        };
        let Some(db) = &self.db else { return };
        let made = db
            .create_smart_list(name.trim(), parent, &text)
            .and_then(|id| db.set_limit(id, limit).map(|_| id));
        let id = match made {
            Ok(id) => id,
            Err(e) => {
                eprintln!("can't save the smart list: {e}");
                return;
            }
        };
        if self.rules.is_some() {
            // The list the rules came from keeps what it had.
            self.end_rules();
        } else {
            self.search.clear();
            self.filter.clear_all();
            if let Some(app) = self.app.upgrade() {
                app.global::<crate::StoreUi>()
                    .set_search_text(SharedString::new());
                app.global::<crate::LibraryEdit>().set_making_smart(false);
            }
        }
        self.reload_tree(Some(id));
        self.refresh_tree();
        self.refresh_rows();
        self.refresh_filter_ui();
    }
}

/// Whether two searches hold the same rules, in any order (the chips
/// write them in the bar's order, which needn't be the saved one).
fn same_rules(a: &str, b: &str) -> bool {
    let (a, b) = (Rules::parse(a), Rules::parse(b));
    let texts = |r: &Rules| {
        let mut t: Vec<String> = r.rules.iter().filter_map(|x| x.text(r.any)).collect();
        t.sort();
        t
    };
    a.any == b.any && a.rest.trim() == b.rest.trim() && texts(&a) == texts(&b)
}

/// A seed for a random pick that differs each time.
fn seed() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |d| d.as_nanos() as u64)
}
