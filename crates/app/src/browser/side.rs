//! The side panel's track rows: Queue, Lists and Tonight (Match is in
//! `side_match.rs`).

use super::*;

impl Browser {
    pub(super) fn refresh_side(&mut self) {
        let Some(app) = self.app.upgrade() else {
            return;
        };
        let tab = self.side_tab();
        if tab == LINKED_TAB {
            self.refresh_linked(&app);
            return;
        }
        if tab == info::INFO_TAB {
            return;
        }
        if tab == TONIGHT_TAB {
            self.side[TONIGHT_TAB] = self.played_tonight();
        }
        let ids = &self.side[tab];
        let row = |id: usize, suggested: bool| {
            let t = &self.library[id];
            let cover = self.art.get(t);
            let picks = if tab == 0 && !suggested {
                self.mix_into(id)
            } else {
                (None, None)
            };
            let pick = |p: Option<usize>| p.map_or(0, |p| p as i32 + 1);
            SideRow {
                heading: SharedString::new(),
                title: t.title.clone().into(),
                artist: t.artist.clone().into(),
                bpm: if t.bpm > 0.0 {
                    format!("{:.1}", t.bpm).into()
                } else {
                    SharedString::new()
                },
                key: show_key(&t.key, self.camelot).into(),
                key_match: self.mixes_with_deck(&t.key),
                key_wheel: key_wheel(&t.key),
                key_shift: self.key_shift_to_deck(&t.key),
                // Tonight: when it was played, not how long it is.
                length: if tab == TONIGHT_TAB {
                    self.played.time_of(t.id).into()
                } else {
                    short_time(t.duration)
                },
                has_cover: cover.is_some(),
                cover: cover.unwrap_or_default(),
                suggested,
                mix: up_next::label(picks).into(),
                mix_length: pick(picks.0),
                mix_style: pick(picks.1),
            }
        };
        let mut rows: Vec<SideRow> = ids.iter().map(|&id| row(id, false)).collect();
        if tab == 0 && self.keeps_going() && !self.keep_going.picks.is_empty() {
            rows.push(SideRow {
                heading: self.keep_going_heading().into(),
                suggested: true,
                ..Default::default()
            });
            rows.extend(self.keep_going.picks.iter().map(|&id| row(id, true)));
        }
        let total: f64 = ids.iter().map(|&id| self.library[id].duration).sum();
        app.set_side_total(
            format!(
                "{} · {} song{}",
                // Past an hour, as hours and minutes: easier to read.
                if total >= 3600.0 {
                    total_time(total)
                } else {
                    short_time(total).to_string()
                },
                ids.len(),
                if ids.len() == 1 { "" } else { "s" }
            )
            .into(),
        );
        app.set_side_rows(ModelRc::new(VecModel::from(rows)));
    }

    /// The side panel's rows as library indices, `None` for a heading.
    pub(super) fn side_ids(&self) -> Vec<Option<usize>> {
        self.side_ids_of(self.side_tab())
    }

    /// The tracks of a side panel tab, `None` for the Linked tab's headings.
    pub(super) fn side_ids_of(&self, tab: usize) -> Vec<Option<usize>> {
        match tab {
            LINKED_TAB => self.linked.clone(),
            REQUESTS_TAB => self.request_tracks(),
            tab => self
                .side
                .get(tab)
                .map(|l| l.iter().map(|&i| Some(i)).collect())
                .unwrap_or_default(),
        }
    }

    pub(super) fn side_id(&self, row: usize) -> Option<usize> {
        self.side_ids().get(row).copied().flatten()
    }
}

impl Browser {
    /// The tracks played in this History session, last played first.
    pub(super) fn played_tonight(&self) -> Vec<usize> {
        let mut played: Vec<(i64, usize)> = self
            .played
            .at
            .iter()
            .filter_map(|(id, &at)| Some((at, *self.index_of.get(id)?)))
            .collect();
        played.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        played.into_iter().map(|(_, i)| i).collect()
    }

    /// A track as a row of a side panel list, without Queue's mix marks.
    pub(super) fn side_row(&self, i: usize) -> SideRow {
        let t = &self.library[i];
        let cover = self.art.get(t);
        SideRow {
            heading: SharedString::new(),
            title: t.title.clone().into(),
            artist: t.artist.clone().into(),
            bpm: if t.bpm > 0.0 {
                format!("{:.1}", t.bpm).into()
            } else {
                SharedString::new()
            },
            key: show_key(&t.key, self.camelot).into(),
            key_match: self.mixes_with_deck(&t.key),
            key_wheel: key_wheel(&t.key),
            key_shift: self.key_shift_to_deck(&t.key),
            length: short_time(t.duration),
            has_cover: cover.is_some(),
            cover: cover.unwrap_or_default(),
            ..Default::default()
        }
    }
}
