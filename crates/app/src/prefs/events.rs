//! Answering the Settings rows: switches toggled, choices picked, text
//! typed and buttons pressed, and writing the controls they set.

use super::*;

impl Prefs {
    pub(super) fn toggled(&mut self, id: &str, on: bool) {
        if self.vinyl_toggled(id, on) {
            return;
        }
        if self.instruments_toggled(id, on) {
            return;
        }
        if self.import_toggled(id, on) {
            return;
        }
        if crate::midi_clock::toggled(&self.registry, id, on) {
            self.refresh();
            return;
        }
        // A controller's switch: off stops it, on runs its automatic
        // mapping again (or the one picked in its menu after).
        if let Some(port) = id.strip_prefix("controller:") {
            if let Some(c) = &self.controllers {
                c.set_choice(
                    port,
                    if on {
                        MappingChoice::Auto
                    } else {
                        MappingChoice::Off
                    },
                );
                settings::set_controller_mappings(&c.choices());
            }
            self.refresh();
            return;
        }
        if let Some(i) = id.strip_prefix("source:").and_then(|i| i.parse().ok()) {
            self.set_rail_shown(i, on);
            self.refresh();
            return;
        }
        if id == crate::splash::KEY {
            settings::set(crate::splash::KEY, json!(on));
            self.refresh();
            return;
        }
        if id == plugins::SCAN_ON_START {
            settings::set(plugins::SCAN_ON_START, json!(on));
            self.refresh();
            return;
        }
        if let Some(key) = id.strip_prefix("audio_plugin_show:") {
            self.audio_plugins.borrow_mut().set_shown(key, on);
            self.refresh();
            return;
        }
        if let Some(maker) = id.strip_prefix("audio_plugin_maker:") {
            let list = self.plugin_list();
            let v = &self.plugin_view;
            let list = plugins::one_each(&list, &plugins::formats_on());
            let keys: Vec<String> = plugin_groups(&list, &[], &v.search)
                .into_iter()
                .filter(|(m, _)| m == maker)
                .flat_map(|(_, fs)| fs.into_iter().map(|f| f.key))
                .collect();
            self.audio_plugins.borrow_mut().set_shown_all(&keys, on);
            self.refresh();
            return;
        }
        if let Some(node) = id.strip_prefix("import_pick:").and_then(|n| n.parse().ok()) {
            if let Some(p) = self.wizard.as_mut().and_then(|w| w.picker.as_mut()) {
                p.set(node, on);
            }
            self.refresh();
            return;
        }
        if let Some(group) = id.strip_prefix("import_wizard_group:") {
            if let Some(w) = &mut self.wizard {
                w.groups.retain(|g| *g != group);
                if on {
                    if let Some(g) = importer(&w.importer)
                        .and_then(|i| i.list_groups().into_iter().find(|g| g.id == group))
                    {
                        w.groups.push(g.id);
                    }
                }
            }
            self.refresh();
            return;
        }
        if id.starts_with("plugin:") {
            self.set_plugin_value(id, if on { "on" } else { "off" });
            self.refresh();
            return;
        }
        if let Some((i, field)) = station_field(id) {
            self.edit_station(i, |s| match field {
                "enabled" => s.enabled = on,
                "tls" => s.tls = on,
                "public" => s.public = on,
                "opus_titles" => s.opus_titles = on,
                _ => {}
            });
            self.refresh();
            return;
        }
        if id == crate::usage::KEY {
            crate::usage::set_enabled(on);
            self.refresh();
            return;
        }
        settings::set(id, json!(on));
        if [osc::ENABLED, osc::LOCAL_ONLY, osc::SEND_ONLY].contains(&id) {
            osc::apply();
        }
        if id == crate::now_playing::ENABLED || id == crate::now_playing::NETWORK {
            crate::now_playing::settings_changed();
        }
        if id == crate::scrobble::ENABLED || id == crate::lastfm::ENABLED {
            crate::scrobble::settings_changed();
        }
        if id == settings::MOVE_FILES && on {
            // The library update makes the moves that were waiting.
            (self.rescan)();
            self.library_note = "Moving files that were waiting…".into();
        }
        if id.starts_with("import:") {
            // Brings the library and its lists in again with the new choice.
            (self.rescan)();
            self.library_note = "Updating what comes in from other apps…".into();
            self.import_note = self.library_note.clone();
        }
        match id {
            "keylock_default" if on => self.each_deck("keylock", 1.0),
            "quantize" => self.each_deck("quantize", f(on)),
            "vinyl_mode" => self.each_deck("vinyl_mode", f(on)),
            "protect_playing" => self.set("[Controls]", "AllowTrackLoadToPlayingDeck", f(!on)),
            "xfader_reverse" => self.set("[Mixer Profile]", "xFaderReverse", f(on)),
            "xfader_enabled" => self.set("[Mixer]", "crossfader_enabled", f(on)),
            "head_split" => self.set("[Master]", "headSplit", f(on)),
            "pfl_on_load" => self.set("[Controls]", "pfl_on_load", f(on)),
            "bpm_match_on_load" => self.set("[Controls]", "bpm_match_on_load", f(on)),
            "sync_on_play" => self.set("[Controls]", "sync_on_play", f(on)),
            "smart_cues" => {
                if let Some(app) = self.app.upgrade() {
                    app.global::<crate::SmartCuesUi>().set_on(on);
                }
            }
            "phase_meter" => {
                if let Some(app) = self.app.upgrade() {
                    app.global::<BeatCounter>().set_phase_meter(on);
                }
            }
            "auto_gain" => self.set("[ReplayGain]", "ReplayGainEnabled", f(on)),
            "stems_on_load" => separation::set_on_load(on),
            "hq_stems_auto" => separation::set_hq_auto(on),
            crate::wave_look::GAIN_KEY => crate::wave_look::set_follows_gain(on),
            crate::wave_look::PHRASES_ON_KEY => {
                if let Some(app) = self.app.upgrade() {
                    // Both the overview bar and the waveform flags, as the
                    // waveform menu's switch does.
                    app.global::<crate::WaveLook>()
                        .invoke_pick_phrases(if on { 3 } else { 0 });
                }
            }
            "auto_reset_fx" | "auto_reset_eq" | "auto_reset_gain" | "auto_reset_tempo" => {
                self.set("[Controls]", id, f(on))
            }
            _ => {}
        }
        self.refresh();
    }

    pub(super) fn picked(&mut self, id: &str, index: usize) {
        if self.vinyl_picked(id, index) {
            return;
        }
        if self.instruments_picked(id, index) {
            return;
        }
        if self.import_picked(id, index) {
            return;
        }
        if karaoke::picked(id, index) {
            self.refresh();
            return;
        }
        if crate::midi_clock::picked(id, index) {
            self.refresh();
            return;
        }
        if id == backup::EVERY_KEY {
            settings::set(id, json!(index));
            backup::run_if_due();
            self.refresh();
            return;
        }
        if let Some(t) = id
            .strip_prefix("tag_merge:")
            .and_then(|x| x.parse::<i64>().ok())
        {
            // The menu lists the group's other tags after its title.
            let into = open_library()
                .and_then(|db| db.tags_of_group(self.open_group?).ok())
                .and_then(|tags| {
                    tags.into_iter()
                        .filter(|x| x.id != t)
                        .nth(index.checked_sub(1)?)
                });
            if let Some(into) = into {
                self.removing_tag = None;
                with_library(|db| db.rename_tag(t, &into.name).map(|_| ()));
                settings::tags_changed();
            }
            self.refresh();
            return;
        }
        if let Some(t) = id.strip_prefix("tag:").and_then(|x| x.parse::<i64>().ok()) {
            let color = index
                .checked_sub(1)
                .and_then(|i| query::COLOR_NAMES.get(i))
                .map(|(_, c)| *c);
            with_library(|db| db.set_tag_color(t, color));
            self.refresh();
            return;
        }
        if id == crate::now_playing::STYLE || id == crate::now_playing::HOLD {
            let value = if id == crate::now_playing::HOLD {
                [0.0, 5.0, 10.0, 20.0, 30.0][index.min(4)]
            } else {
                index as f64
            };
            settings::set(id, json!(value));
            crate::now_playing::settings_changed();
            self.refresh();
            return;
        }
        if id == "storage_manage" {
            return self.storage_picked(index);
        }
        if let Some(group) = id
            .strip_prefix("tag_group:")
            .and_then(|g| g.parse::<i64>().ok())
        {
            with_library(|db| db.set_tag_group_single(group, index == 1));
            self.refresh();
            return;
        }
        if id == plugins::FORMATS_ON {
            if let Some(f) = plugins::offered_formats().get(index) {
                plugins::toggle_format(f);
                if let Some(app) = self.app.upgrade() {
                    crate::instruments::refresh(&app);
                }
            }
            self.refresh();
            return;
        }
        if id == "audio_plugin_filter" {
            if let Some(f) = plugin_formats(&self.plugin_list()).get(index) {
                let formats = &mut self.plugin_view.formats;
                if let Some(i) = formats.iter().position(|x| x == f) {
                    formats.remove(i);
                } else {
                    formats.push(f.clone());
                }
            }
            self.refresh();
            return;
        }
        if let Some((i, field)) = station_field(id) {
            self.edit_station(i, |s| match field {
                "server" => {
                    s.server = if index == 1 {
                        opendj_broadcast::ServerKind::Shoutcast
                    } else {
                        opendj_broadcast::ServerKind::Icecast
                    }
                }
                "format" => {
                    s.format = if index == 1 {
                        opendj_broadcast::Format::Opus
                    } else {
                        opendj_broadcast::Format::Mp3
                    }
                }
                "bitrate" => s.bitrate = BITRATES.get(index).copied().unwrap_or(s.bitrate),
                _ => {}
            });
            self.refresh();
            return;
        }
        if id == "tour_part" {
            self.pressed(&format!("tour_start:{index}"));
            return;
        }
        if id == "keyboard_set" {
            let sets = settings::keyboard_sets();
            match index.checked_sub(sets.len()) {
                None => settings::select_keyboard_set(&sets[index]),
                Some(0) => {
                    let name = format!("{} copy", settings::keyboard_set());
                    settings::add_keyboard_set(&name, &settings::keyboard_shortcuts());
                }
                Some(1) => choose(
                    "keyboard_set_import",
                    "Choose a VirtualDJ keyboard mapping",
                    false,
                    self.chosen_tx.clone(),
                ),
                Some(_) => settings::delete_keyboard_set(),
            }
            self.shortcut_note.clear();
            self.refresh();
            return;
        }
        if let Some(key) = id.strip_prefix("shortcut:") {
            let Some(verb) = opendj_script::VERBS.get(index) else {
                return;
            };
            let mut own = settings::keyboard_shortcuts();
            let now = shortcuts::rows(&own)
                .into_iter()
                .find(|r| r.key == key)
                .map(|r| r.script)
                .unwrap_or_default();
            // An empty line takes the verb; otherwise it runs after.
            let script = match now.trim() {
                "" => shortcuts::sample(verb),
                now => format!("{now} & {}", shortcuts::sample(verb)),
            };
            shortcuts::set_script(&mut own, key, &script);
            settings::set_keyboard_shortcuts(&own);
            self.refresh();
            return;
        }
        if id == "import_wizard_theirs" {
            if let Some(w) = &mut self.wizard {
                w.theirs_win = index == 0;
            }
            self.refresh();
            return;
        }
        if id.starts_with("import_theirs:") {
            settings::set(id, json!(index == 0));
            (self.rescan)();
            self.library_note = "Updating what comes in from other apps…".into();
            self.refresh();
            return;
        }
        // A controller's Deck menu.
        if let Some(port) = id
            .strip_prefix("controller:")
            .and_then(|p| p.strip_suffix("#deck"))
        {
            let choice = match index {
                1 => DeckChoice::Mapped,
                2 => DeckChoice::Follow,
                d @ 3..=6 => DeckChoice::Deck(d as u8 - 2),
                _ => DeckChoice::Auto,
            };
            routing::set_deck_choice(port, choice);
            settings::set_controller_decks(&routing::deck_choices());
            self.refresh();
            return;
        }
        if let Some(port) = id.strip_prefix("controller:") {
            if let Some(c) = &self.controllers {
                let choice = match index {
                    0 => MappingChoice::Auto,
                    1 => MappingChoice::Instrument,
                    i => {
                        let mappings = c.mappings();
                        match mappings.get(i - 2) {
                            Some((_, file)) => MappingChoice::File(file.clone()),
                            None => match (
                                quick_maps().get(i - 2 - mappings.len()),
                                settings::own_mappings_dir(),
                            ) {
                                (Some(m), Some(d)) => MappingChoice::Own(own::path(&d, &m.id)),
                                (None, _) => {
                                    let file = self
                                        .ports
                                        .iter()
                                        .find(|p| p.name == port)
                                        .and_then(|p| edit_file(c, p));
                                    if let Some(f) = file {
                                        crate::sandbox::open_url(
                                            &crate::added_mappings::directory_url(&f),
                                        );
                                    }
                                    self.refresh();
                                    return;
                                }
                                _ => return,
                            },
                        }
                    }
                };
                c.set_choice(port, choice);
                settings::set_controller_mappings(&c.choices());
            }
            self.refresh();
            return;
        }
        match id {
            "bpm_range" => {
                let Some(&(lo, hi)) = BPM_RANGES.get(index) else {
                    return;
                };
                settings::set("bpm_min", json!(lo));
                settings::set("bpm_max", json!(hi));
                analysis::set_bpm_range(lo, hi);
            }
            "compact_analysis_cache" if index < 2 => {
                settings::set("compact_analysis_cache", json!(index == 1));
                apply_analysis_cache_settings();
                self.analysis_cache.disarm();
            }
            "sources_cache_gb" => {
                let Some(&gb) = SOURCES_CACHE_GB.get(index) else {
                    return;
                };
                settings::set(crate::sources::CACHE_GB, json!(gb));
            }
            "stems_cache_gb" => {
                let Some(&gb) = STEMS_CACHE_GB.get(index) else {
                    return;
                };
                settings::set("stems_cache_gb", json!(gb));
                apply_stems_cache_limit();
            }
            "grid_mode" => {
                let Some(&m) = GridMode::ALL.get(index) else {
                    return;
                };
                settings::set("grid_mode", json!(m.name()));
                opendj_engine::gridfit::set_default_mode(m);
            }
            crate::instruments::PREFERRED_FORMAT => {
                let Some(&f) = plugins::offered_formats().get(index) else {
                    return;
                };
                settings::set(crate::instruments::PREFERRED_FORMAT, json!(f));
                if let Some(app) = self.app.upgrade() {
                    crate::instruments::refresh(&app);
                }
            }
            "beat_detector" => {
                let on = index == 1;
                settings::set("neural_beats", json!(on));
                beatthis::set_enabled(on);
            }
            "key_detector" => {
                let Some(&d) = key::Detector::ALL.get(index) else {
                    return;
                };
                settings::set("key_detector", json!(d.id()));
                key::set_detector(d);
            }
            "key_mixing" => {
                let m = key::Mixing::from_id(index as u8);
                settings::set("key_mixing", json!(m.id()));
                key::set_mixing(m);
            }
            crate::track_end::KEY => crate::track_end::choose(index),
            crate::quit_prompt::KEY => crate::quit_prompt::choose(index),
            crate::appearance::KEY => {
                if let Some(app) = self.app.upgrade() {
                    crate::appearance::choose(&app, index);
                }
            }
            crate::appearance::BUTTONS_KEY => {
                if let Some(app) = self.app.upgrade() {
                    crate::appearance::choose_buttons(&app, index);
                }
            }
            crate::list_text::KEY => {
                if let Some(app) = self.app.upgrade() {
                    crate::list_text::choose(&app, index);
                }
            }
            crate::ui_scale::KEY => {
                if let Some(app) = self.app.upgrade() {
                    crate::ui_scale::choose(&app, index);
                }
            }
            crate::track_end::STYLE_KEY => crate::track_end::choose_style(index),
            "smart_cues_bank" => {
                settings::set(id, json!(index.min(1)));
            }
            "smart_cues_count" => {
                settings::set(id, json!(index.min(7) + 1));
            }
            "beat_counter" => {
                settings::set("beat_counter", json!(index.min(2)));
                if let Some(app) = self.app.upgrade() {
                    app.global::<BeatCounter>().set_mode(beat_counter_mode());
                }
            }
            "key_match_on_load" => {
                settings::set("key_match_on_load", json!(index.min(2)));
                self.set("[Controls]", "key_match_on_load", index.min(2) as f64);
            }
            crate::waves::STYLE_KEY => crate::waves::choose_style(index),
            crate::wave_look::PHRASE_LABELS_KEY => {
                let i = index.min(crate::wave_look::PHRASE_LABELS.len() - 1);
                settings::set(id, json!(i));
                if let Some(app) = self.app.upgrade() {
                    app.global::<crate::PhraseBars>().set_label(i as i32);
                }
            }
            crate::wave_look::COLOR_KEY
            | crate::wave_look::HALF_KEY
            | crate::wave_look::NEEDLE_KEY => {
                // Through the waveform menu's own picks, so it shows them.
                if let Some(app) = self.app.upgrade() {
                    let look = app.global::<crate::WaveLook>();
                    let i = index as i32;
                    match id {
                        crate::wave_look::COLOR_KEY => look.invoke_pick_color(i),
                        crate::wave_look::HALF_KEY => look.invoke_pick_half(index == 1),
                        _ => look.invoke_pick_needle_left(index == 1),
                    }
                }
            }
            crate::wave_quality::KEY => {
                crate::wave_quality::choose(index);
                if let Some(app) = self.app.upgrade() {
                    app.window().request_redraw();
                }
            }
            "track_color" => {
                if let Some(app) = self.app.upgrade() {
                    app.global::<crate::ColumnUi>()
                        .invoke_set_color_mode(index.min(3) as i32);
                }
            }
            "key_colors" => {
                settings::set_key_colors(index.min(1) as u8);
                if let Some(app) = self.app.upgrade() {
                    app.global::<crate::Theme>()
                        .set_key_colors(i32::from(settings::key_colors()));
                }
            }
            "key_notation" => {
                let n = key::Notation::from_id(index as u8);
                settings::set_key_notation(n);
                key::set_notation(n);
                if let Some(app) = self.app.upgrade() {
                    app.global::<KeyNotation>().set_camelot(n.wheel());
                }
            }
            "cue_mode" => {
                let Some(&mode) = CUE_MODES.get(index) else {
                    return;
                };
                settings::set("cue_mode", json!(mode));
                self.each_deck("cue_mode", mode);
            }
            "hotcue_mode" => {
                let Some(&mode) = HOTCUE_MODES.get(index) else {
                    return;
                };
                settings::set("hotcue_mode", json!(mode));
                self.each_deck("hotcue_mode", mode);
            }
            "tempo_direction" => {
                settings::set("tempo_up_faster", json!(index == 1));
                self.each_deck("rate_dir", rate_dir());
            }
            "rate_range" => {
                let Some(&range) = RATE_RANGES.get(index) else {
                    return;
                };
                settings::set("rate_range", json!(range));
                // Applied by the engine with the fader moved to keep each
                // deck's tempo.
                self.each_deck("rate_range_set", range);
            }
            "auto_gain_target" => {
                let Some(&target) = AUTO_GAIN_TARGETS.get(index) else {
                    return;
                };
                settings::set("auto_gain_target", json!(target));
                self.set("[ReplayGain]", "target_lufs", target);
            }
            "loudness_target" => {
                let Some(&(target, _)) = LOUDNESS_TARGETS.get(index) else {
                    return;
                };
                settings::set("loudness_target", json!(target));
                self.set("[Master]", "loudness_target", target);
            }
            "air_ceiling" => {
                let Some(&(ceiling, _)) = AIR_CEILINGS.get(index) else {
                    return;
                };
                settings::set("air_ceiling", json!(ceiling));
                self.set("[Master]", "air_ceiling", ceiling);
            }
            "recording_format" => {
                let Some(&(format, bits, _)) = RECORD_FORMATS.get(index) else {
                    return;
                };
                settings::set("recording_format", json!(format.name()));
                settings::set("recording_bits", json!(bits));
                self.recorder.configure(settings::recording());
            }
            "xfader_shape" => {
                settings::set("xfader_shape", json!(index));
                self.set("[Mixer Profile]", "xFaderShape", index as f64);
            }
            "external_mixer" => {
                let on = index == 1;
                settings::set("external_mixer", json!(on));
                self.set("[Master]", "external_mixer", f(on));
                // Master and booth go silent, so their channels free up.
                (self.audio_changed)();
                if let Some(app) = self.app.upgrade() {
                    app.global::<AudioSettings>().invoke_refresh();
                }
            }
            "record_source" => {
                let list = record_sources(&settings::audio_setup(), &settings::mixer_names());
                let value = list.get(index).map_or(0, |(v, _)| *v);
                settings::set("record_source", json!(value));
                self.set("[Master]", "record_source", value as f64);
            }
            "deck_tap" => {
                settings::set("deck_tap", json!(index));
                self.set("[Master]", "deck_tap", index as f64);
            }
            "xfader_cut_in" => {
                let Some(&cut_in) = XFADER_CUT_INS.get(index) else {
                    return;
                };
                settings::set("xfader_cut_in", json!(cut_in));
                self.set("[Mixer Profile]", "xFaderCutIn", cut_in);
            }
            "talkover_ducking" => {
                settings::set("talkover_ducking", json!(index));
                self.set("[Master]", "talkover_ducking", index as f64);
            }
            "duck_strength" => {
                let Some(&db) = DUCK_DB.get(index) else {
                    return;
                };
                let strength = duck_strength(db);
                settings::set("duck_strength", json!(strength));
                self.set("[Master]", "duckStrength", strength);
            }
            // The first choice, Device default, clears the setting.
            "sample_rate" => {
                let rate = index.checked_sub(1).and_then(|i| SAMPLE_RATES.get(i));
                settings::set("sample_rate", json!(rate));
            }
            "buffer_frames" => {
                let frames = index.checked_sub(1).and_then(|i| BUFFER_SIZES.get(i));
                settings::set("buffer_frames", json!(frames));
                (self.audio_changed)();
                if let Some(app) = self.app.upgrade() {
                    app.global::<AudioSettings>().invoke_refresh();
                }
            }
            _ => return,
        }
        self.refresh();
    }

    /// The DJ typed in a plugin's text field. The page isn't filled again,
    /// so the field keeps its place while typing.
    pub(super) fn typed(&mut self, id: &str, text: &str) {
        if self.instruments_typed(id, text) {
            return;
        }
        if let Some(i) = id
            .strip_prefix("prep_line:")
            .and_then(|i| i.parse::<usize>().ok())
        {
            let mut lines = settings::prep_lines_typed();
            if let Some(line) = lines.get_mut(i) {
                *line = text.to_string();
                settings::set_prep_lines(&lines);
            }
            return;
        }
        if id == "audio_plugin_filter" {
            self.plugin_view.search = text.to_string();
            self.refresh();
            return;
        }
        if let Some((i, field)) = station_field(id) {
            if field == "password" {
                let station = broadcast::stations().into_iter().nth(i);
                if let (Some(b), Some(s)) = (&self.broadcast, station) {
                    b.set_password(&s.id, text);
                }
                return;
            }
            let text = text.to_string();
            self.edit_station(i, |s| match field {
                "name" => s.name = text,
                "host" => s.host = text.trim().to_string(),
                "port" => s.port = text.trim().parse().unwrap_or(s.port),
                "mount" => s.mount = text.trim().to_string(),
                "user" => s.user = text.trim().to_string(),
                "stream_name" => s.stream_name = text,
                "genre" => s.genre = text,
                "website" => s.website = text.trim().to_string(),
                "description" => s.description = text,
                _ => {}
            });
            return;
        }
        if id == osc::PORT {
            if let Ok(port) = text.trim().parse::<u16>() {
                settings::set(id, json!(port));
                osc::settings_changed();
            }
            return;
        }
        if id == osc::TARGETS {
            settings::set(id, json!(text));
            osc::settings_changed();
            return;
        }
        if id == crate::now_playing::TEMPLATE {
            settings::set(id, json!(text));
            crate::now_playing::settings_changed();
            return;
        }
        if id == broadcast::TITLE_TEMPLATE || id == broadcast::DJ_NAME {
            settings::set(id, json!(text));
            if let Some(b) = &self.broadcast {
                b.configure();
            }
            return;
        }
        if id == "keyboard_set_name" {
            settings::rename_keyboard_set(text);
            return;
        }
        if let Some(key) = id.strip_prefix("shortcut:") {
            let mut own = settings::keyboard_shortcuts();
            shortcuts::set_script(&mut own, key, text);
            settings::set_keyboard_shortcuts(&own);
            self.update_shortcut_row(id);
            return;
        }
        if id == "discogs_token" {
            settings::set_discogs_token(text);
            return;
        }
        if id == crate::lastfm::API_KEY || id == crate::lastfm::SECRET {
            settings::set(id, json!(text.trim()));
            crate::scrobble::settings_changed();
            return;
        }
        if id == crate::scrobble::TOKEN {
            settings::set(id, json!(text.trim()));
            crate::scrobble::settings_changed();
            return;
        }
        if id == "acoustid_key" {
            settings::set_acoustid_key(text);
            return;
        }
        if let Some(t) = id.strip_prefix("tag:").and_then(|x| x.parse::<i64>().ok()) {
            with_library(|db| db.rename_tag(t, text).map(|_| ()));
            settings::tags_changed();
            self.refresh();
            return;
        }
        if let Some(group) = id
            .strip_prefix("tag_group:")
            .and_then(|g| g.parse::<i64>().ok())
        {
            // A name typed away keeps the old one until there's a new one.
            if !text.trim().is_empty() {
                with_library(|db| db.rename_tag_group(group, text));
            }
            return;
        }
        self.set_plugin_value(id, text);
    }

    pub(super) fn pressed(&mut self, id: &str) {
        if self.analysis_cache_pressed(id) {
            return;
        }
        if self.instruments_pressed(id) {
            return;
        }
        if crate::midi_clock::pressed(id) {
            self.refresh();
            return;
        }
        if self.broadcast_pressed(id) || self.backup_pressed(id) || self.privacy_pressed(id) {
            return;
        }
        if id == "audio_devices_refresh" {
            // A first press while a deck plays only warns (see
            // `refresh_devices_item`); a second one goes on.
            let ask = cfg!(windows) && !self.refresh_pending && self.decks_playing();
            self.refresh_pending = ask;
            if !ask {
                opendj_engine::rescan_devices(DeviceScan::All);
            }
            self.refresh();
            return;
        }
        if id == "controllers_add_mapping" {
            choose(
                id,
                "Choose a controller mapping (.zip or .midi.xml)",
                false,
                self.chosen_tx.clone(),
            );
            return;
        }
        if id == "controllers_find" {
            crate::sandbox::open_url(crate::added_mappings::FIND_URL);
            return;
        }
        if id == "controllers_refresh" {
            if let Some(c) = &self.controllers {
                c.refresh();
            }
            self.refresh();
            return;
        }
        if self.tag_pressed(id) || self.tag_group_pressed(id) {
            self.refresh();
            return;
        }
        if let Some(tutorial) = id.strip_prefix("tutorial_start:") {
            if let Some(app) = self.app.upgrade() {
                app.global::<Preferences>().set_open(false);
                app.global::<Tour>().invoke_start_tutorial(tutorial.into());
            }
            return;
        }
        if let Some(i) = id
            .strip_prefix("source:")
            .and_then(|i| i.strip_suffix("#fold"))
            .and_then(|i| i.parse().ok())
        {
            self.open_source = (self.open_source != Some(i)).then_some(i);
            self.refresh();
            return;
        }
        if let Some(source) = id
            .strip_prefix("source:")
            .and_then(|i| i.strip_suffix("#sign-out"))
            .and_then(|i| i.parse().ok())
        {
            if let Some(app) = self.app.upgrade() {
                app.invoke_stream_sign_out(source);
            }
            self.sources_note = "Signed out.".into();
            self.refresh();
            return;
        }
        if id.starts_with("tour_") {
            if let Some(app) = self.app.upgrade() {
                if let Some(part) = id.strip_prefix("tour_start:") {
                    app.global::<Preferences>().set_open(false);
                    app.global::<Tour>()
                        .invoke_start(part.parse().unwrap_or(-1));
                } else {
                    app.global::<Tour>().invoke_pressed(id.into());
                }
            }
            return;
        }
        if id == "shortcuts_reset_all" {
            settings::set_keyboard_shortcuts(&[]);
            self.shortcut_note = "Every shortcut is back to its default.".into();
            self.refresh();
            return;
        }
        if let Some(key) = id.strip_prefix("shortcut:") {
            let mut own = settings::keyboard_shortcuts();
            match shortcuts::rows(&own).into_iter().find(|r| r.key == key) {
                Some(r) if r.default && r.changed => shortcuts::reset(&mut own, key),
                _ => shortcuts::remove(&mut own, key),
            }
            settings::set_keyboard_shortcuts(&own);
            self.shortcut_note.clear();
            self.refresh();
            return;
        }
        if self.import_pressed(id) {
            return;
        }
        if id == CLEANUP_FOLD {
            self.cleanup_open = !self.cleanup_open;
            self.refresh();
            return;
        }
        if self.folder_list_pressed(id) {
            return;
        }
        if self.audio_plugin_pressed(id) {
            return;
        }
        if id.starts_with("plugin:") {
            choose(id, "Choose a folder", true, self.chosen_tx.clone());
            return;
        }
        if let Some(i) = id
            .strip_prefix("music_folder_remove:")
            .and_then(|i| i.parse::<usize>().ok())
        {
            let mut folders = settings::music_folders();
            if i < folders.len() {
                folders.remove(i);
            }
            settings::set_music_folders(&folders);
            self.music_folders_changed();
            self.library_note = "Its tracks leave your library on the next update, except ones \
                                 you rated, played, staged or put in a list: Library Health shows \
                                 those under Outside folders. The files stay."
                .into();
            self.refresh();
            return;
        }
        if let Some(i) = id
            .strip_prefix("stage_inbox_remove:")
            .and_then(|i| i.parse::<usize>().ok())
        {
            let mut inbox = settings::paths(settings::STAGE_INBOX);
            if i < inbox.len() {
                inbox.remove(i);
            }
            let inbox: Vec<String> = inbox
                .iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect();
            settings::set(settings::STAGE_INBOX, json!(inbox));
            self.stages_changed();
            return;
        }
        if let Some((port, what)) = id
            .strip_prefix("controller:")
            .and_then(|p| p.rsplit_once('#'))
        {
            match what {
                "edit" => {
                    let port = self.ports.iter().find(|p| p.name == port);
                    let file = match (&self.controllers, port) {
                        (Some(c), Some(port)) => edit_file(c, port).unwrap_or_default(),
                        _ => String::new(),
                    };
                    if let Some(app) = self.app.upgrade() {
                        app.global::<ControllerEditor>()
                            .invoke_show_mapping(file.into());
                    }
                }
                "quick" => {
                    if let Some(app) = self.app.upgrade() {
                        app.global::<crate::MapMode>().invoke_quick_map(port.into());
                    }
                }
                // Configure: shows (or hides) its settings under its row.
                "configure" => {
                    self.open_controller =
                        (self.open_controller.as_deref() != Some(port)).then(|| port.to_string());
                    self.refresh();
                }
                _ => {}
            }
            return;
        }
        match id {
            // A new checklist line; empty ones left from before go.
            "prep_line_add" => {
                let mut lines = settings::prep_lines();
                lines.push(String::new());
                settings::set_prep_lines(&lines);
            }
            "stage_inbox_add" => choose(
                id,
                "Choose a folder to watch for new music",
                true,
                self.chosen_tx.clone(),
            ),
            settings::STAGE_TRIAGE => choose(
                id,
                "Choose the In Prep folder",
                true,
                self.chosen_tx.clone(),
            ),
            settings::STAGE_COLLECTION => choose(
                id,
                "Choose the Play Ready folder",
                true,
                self.chosen_tx.clone(),
            ),
            "music_folder_add" => choose(id, "Choose a music folder", true, self.chosen_tx.clone()),
            settings::ALBUMS_FOLDER => choose(
                id,
                "Choose your albums folder",
                true,
                self.chosen_tx.clone(),
            ),
            settings::MIXED_SETS_FOLDER => choose(
                id,
                "Choose your Recordings folder",
                true,
                self.chosen_tx.clone(),
            ),
            "recording_folder" => choose(
                id,
                "Choose where to save recordings",
                true,
                self.chosen_tx.clone(),
            ),
            "lastfm_sign_in" => {
                crate::lastfm::sign_in();
                self.refresh();
            }
            "lastfm_sign_out" => {
                crate::lastfm::sign_out();
                self.refresh();
            }
            "now_playing_open" => {
                let url = crate::now_playing::status();
                if url.starts_with("http") {
                    crate::spotify::open_in_browser(&url);
                }
            }
            "show_recordings" => {
                let dir = settings::recording().dir;
                let _ = std::fs::create_dir_all(&dir);
                match self.recorder.file().filter(|f| f.exists()) {
                    Some(file) => crate::files::reveal(&file),
                    None => crate::files::reveal(&dir),
                };
            }
            "rescan" => {
                (self.rescan)();
                self.library_note =
                    "Updating… new tracks appear in your library as they are found.".into();
            }
            "report_bug" => {
                crate::spotify::open_in_browser(&crate::diagnostics::issue_url("bug_report.yml"));
            }
            "suggest_feature" => {
                crate::spotify::open_in_browser(&crate::diagnostics::issue_url(
                    "feature_request.yml",
                ));
            }
            "show_logs" => {
                if let Some(dir) = crate::diagnostics::logs_dir() {
                    let _ = std::fs::create_dir_all(&dir);
                    crate::files::reveal(&dir);
                }
            }
            "add_tag_group" => {
                let n = settings::field_names().tags.len();
                with_library(|db| db.add_tag_group(&format!("Tag {}", n + 1)).map(|_| ()));
            }
            "storage_confirm" => return self.storage_confirmed(),
            "storage_cancel" => self.storage_pending = None,
            _ => return,
        }
        self.refresh();
    }

    pub(super) fn set(&self, group: &str, key: &str, value: f64) {
        if let Some(c) = self.registry.get(group, key) {
            c.set(value);
        }
    }

    pub(super) fn each_deck(&self, key: &str, value: f64) {
        for d in 0..NUM_DECKS {
            self.set(&deck_group(d), key, value);
        }
    }
}
