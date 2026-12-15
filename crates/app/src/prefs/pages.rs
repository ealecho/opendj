//! Building the Settings pages: which rows a page and tab show, the tour's
//! rows, and refreshing the shown page.

use super::*;

impl Prefs {
    /// A page was opened or the search changed.
    pub(super) fn shown(&mut self) {
        if let Some(app) = self.app.upgrade() {
            // The devices as last scanned: no driver is loaded for this.
            app.global::<AudioSettings>().invoke_refresh();
            // Devices plugged in since show up: Windows Audio's are looked
            // at again, on a thread of its own, and the rows follow (see
            // `poll`). ASIO drivers are left alone until Refresh devices:
            // loading them takes seconds and can interrupt the sound.
            let g = app.global::<Preferences>();
            if g.get_open() && g.get_page() == AUDIO_PAGE {
                opendj_engine::rescan_devices(DeviceScan::System);
            }
        }
        self.refresh_pending = false;
        self.storage_pending = None;
        self.storage_note.clear();
        self.sources_note.clear();
        self.shortcut_note.clear();
        self.refresh();
    }

    /// Fills the rows again for what is shown.
    pub(super) fn refresh(&mut self) {
        let Some(app) = self.app.upgrade() else {
            return;
        };
        let g = app.global::<Preferences>();
        let query = g.get_query().to_lowercase();
        let pages = g.get_pages();
        let searching = !query.trim().is_empty();
        let tabs = if searching {
            Vec::new()
        } else {
            self.tabs(g.get_page())
        };
        let tab = (g.get_tab().max(0) as usize).min(tabs.len().saturating_sub(1));
        g.set_tab(tab as i32);
        g.set_tabs(strings(&tabs));
        let items: Vec<PrefItem> = if !searching {
            let mut items = self.page(&app, g.get_page(), tab);
            into_cards(&mut items);
            items
        } else {
            let words: Vec<&str> = query.split_whitespace().collect();
            (0..PARTS)
                .filter(|&p| part_offered(p))
                .flat_map(|p| {
                    let name =
                        slint::Model::row_data(&pages, page_of(p) as usize).unwrap_or_default();
                    self.part(&app, p, None).into_iter().map(move |mut item| {
                        item.page_name = name.to_uppercase().into();
                        item
                    })
                })
                .filter(|item| item.kind != NOTE && item.kind != HEADING && !item.title.is_empty())
                .filter(|item| {
                    let text =
                        format!("{} {} {}", item.title, item.detail, item.page_name).to_lowercase();
                    words.iter().all(|w| text.contains(w))
                })
                .collect()
        };
        let view = (!searching).then_some((g.get_page(), tab));
        // On the plugin list, typing in its search box fills the rows
        // again: change them in place so the box isn't made anew.
        let in_place =
            view.is_some() && view == self.filled && matches!(view, Some((PLUGINS_PAGE, 1 | 2)));
        if !in_place || !patch_rows(&g.get_items(), &items) {
            g.set_items(ModelRc::new(VecModel::from(items)));
        }
        {
            let p = self.audio_plugins.borrow();
            g.set_plugins_found(!p.effects().is_empty() || !p.instruments().is_empty());
        }
        self.filled = view;
        show_wizard(&app, self.wizard.as_ref());
        self.generation += 1;
    }

    /// The rows of a part of the tour's setup dialog: the settings it asks
    /// about, as on their pages. `heard` says what the controller check
    /// last heard ("" for nothing yet).
    pub fn tour_items(&mut self, part: Part, heard: &str) -> Vec<PrefItem> {
        let Some(app) = self.app.upgrade() else {
            return Vec::new();
        };
        match part {
            Part::Audio => {
                let mut items: Vec<PrefItem> = self
                    .part(&app, AUDIO, None)
                    .into_iter()
                    .filter(|i| i.id == "outputs" || i.id == "levels")
                    .collect();
                items.push(PrefItem {
                    action: "Play".into(),
                    ..item(
                        "tour_tone:1",
                        BUTTON,
                        "Test the speakers",
                        "A short beep in the master.",
                    )
                });
                items.push(PrefItem {
                    action: "Play".into(),
                    ..item(
                        "tour_tone:2",
                        BUTTON,
                        "Test the headphones",
                        "A short beep in the headphones.",
                    )
                });
                items.push(item(
                    "",
                    NOTE,
                    "",
                    "Controller with a sound card, such as the DDJ-FLX4: pick it for both, on \
                     channels 1 & 2 and 3 & 4.",
                ));
                items
            }
            Part::Controller => {
                let mut items = vec![item(
                    "",
                    NOTE,
                    "",
                    if heard.is_empty() {
                        "Press a button or move a knob to check it's working."
                    } else {
                        heard
                    },
                )];
                items.extend(self.controller_items());
                items
            }
            Part::Library => {
                let mut items = self.music_folder_items();
                items.push(item("", HEADING, "IMPORT", ""));
                let mut found = false;
                let importers = crate::stores::importers();
                for i in &importers {
                    if settings::import_database(i.as_ref()).is_none() {
                        continue;
                    }
                    found = true;
                    let title = i.title();
                    if settings::import_enabled(i.id()) {
                        items.push(item(
                            "",
                            NOTE,
                            &format!("Importing from {title}"),
                            "Kept up to date.",
                        ));
                    } else {
                        items.push(PrefItem {
                            action: "Set up…".into(),
                            ..item(
                                &format!("import_start:{}", i.id()),
                                BUTTON,
                                &format!("Import from {title}"),
                                "Tracks, cues, grids and lists.",
                            )
                        });
                    }
                }
                for app_name in crate::tour::other_dj_apps() {
                    if importers.iter().any(|i| i.title() == app_name) {
                        continue;
                    }
                    found = true;
                    items.push(PrefItem {
                        value: "Coming soon".into(),
                        ..item(
                            "",
                            BUTTON,
                            &format!("Import from {app_name}"),
                            "Found on this computer.",
                        )
                    });
                }
                if !found {
                    items.push(item(
                        "",
                        NOTE,
                        "",
                        "No other DJ app found. Settings › Library › Import has them later.",
                    ));
                }
                if !self.library_note.is_empty() {
                    items.push(item("", NOTE, "", &self.library_note));
                }
                // Usage stats are on from the start, so the first run says so
                // with the switch at hand (Settings › Privacy has it too).
                if crate::usage::allowed() {
                    items.push(item("", HEADING, "PRIVACY", ""));
                    items.extend(
                        self.privacy_items()
                            .into_iter()
                            .filter(|i| i.id == crate::usage::KEY),
                    );
                }
                items
            }
            Part::Mixing => Vec::new(),
        }
    }

    /// A page's rows on its tab `tab`: those of each part the tab shows.
    pub(super) fn page(&mut self, app: &AppWindow, page: i32, tab: usize) -> Vec<PrefItem> {
        let mut items = Vec::new();
        for (part, t) in page_tabs(page)
            .into_iter()
            .nth(tab)
            .map(|(_, parts)| parts)
            .unwrap_or_default()
        {
            items.extend(self.part(app, part, Some(t)));
        }
        items
    }

    /// A part's rows: of one of its tabs, or of all of them for a search
    /// (`tab` None).
    pub(super) fn part(&mut self, app: &AppWindow, page: i32, tab: Option<usize>) -> Vec<PrefItem> {
        // `tab` None is every tab, for a search.
        let shows = |t: usize| tab.is_none_or(|x| x == t);
        match page {
            AUDIO => {
                let mut items = Vec::new();
                if shows(0) {
                    // Sample rate and buffer feed the tour's outputs table
                    // too; on this page they have rows of their own.
                    let rate = self.sample_rate_item();
                    let buffer = self.buffer_item();
                    let g = app.global::<AudioSettings>();
                    g.set_rates(rate.choices.clone());
                    g.set_rate(rate.chosen);
                    g.set_buffers(buffer.choices.clone());
                    g.set_buffer(buffer.chosen);
                    items.push(mixer_mode_item());
                    // With an external mixer the outputs are fixed rows.
                    let external = settings::audio_setup().external_mixer;
                    items.extend([
                        PrefItem {
                            value: if external { "" } else { "add-output" }.into(),
                            ..item("", HEADING, "Outputs", "")
                        },
                        item("outputs", OUTPUTS, "", ""),
                    ]);
                    items.extend(deck_output_items());
                    items.extend([
                        PrefItem {
                            value: "add-input".into(),
                            ..item("inputs", HEADING, "Inputs", "")
                        },
                        self.inputs_item(),
                        item("", HEADING, "Timing", ""),
                        rate,
                        buffer,
                        item("", NOTE, "", &self.audio_health()),
                        self.refresh_devices_item(),
                    ]);
                }
                if shows(1) {
                    items.extend([
                        record_source_item(),
                        {
                            let r = settings::recording();
                            PrefItem {
                                choices: strings(&RECORD_FORMATS.map(|f| f.2)),
                                chosen: RECORD_FORMATS
                                    .iter()
                                    .position(|f| (f.0, f.1) == (r.format, r.bits))
                                    .unwrap_or(0) as i32,
                                ..item(
                                    "recording_format",
                                    MENU,
                                    "Format",
                                    "FLAC is lossless and about half the size of WAV.",
                                )
                            }
                        },
                        air_ceiling_item(),
                    ]);
                }
                if shows(2) {
                    items.push(item(
                        "room_eq",
                        ROOM_EQ,
                        "Room EQ",
                        "Corrects the room the main output or the booth plays into.",
                    ));
                }
                items
            }
            CONTROLLERS => {
                let mut items = Vec::new();
                if shows(0) {
                    items.extend(self.controller_items());
                }
                if shows(1) {
                    items.extend(crate::midi_clock::items());
                }
                if shows(2) {
                    items.extend(osc_items());
                }
                items
            }
            VINYL => self.vinyl_items(),
            LIBRARY => self.library_page(tab),
            ANALYSIS => {
                let (lo, hi) = bpm_range();
                let names: Vec<String> = BPM_RANGES
                    .iter()
                    .map(|&(a, b)| {
                        let default = (a, b) == analysis::DEFAULT_BPM_RANGE;
                        format!("{a} – {b} BPM{}", if default { " (default)" } else { "" })
                    })
                    .collect();
                let chosen = BPM_RANGES.iter().position(|&r| r == (lo, hi)).unwrap_or(1);
                vec![
                    PrefItem {
                        choices: strings(&names),
                        chosen: chosen as i32,
                        ..item(
                            "bpm_range",
                            MENU,
                            "BPM range",
                            "Where tempos are looked for in newly analysed tracks. \
                             A track tagged with a genre known for its tempo, like \
                             drum & bass or hip-hop, is read at that genre's tempo instead.",
                        )
                    },
                    PrefItem {
                        choices: strings(&["Standard", "Beat This!"]),
                        chosen: i32::from(settings::flag("neural_beats", true)),
                        ..item(
                            "beat_detector",
                            SEGMENTED,
                            "Beat detection",
                            "Beat This! (an open-source neural network) finds downbeats, \
                             so bar 1 starts on one. \
                             It takes a few seconds more per track, after the waveform. \
                             Edited and imported grids stay.",
                        )
                    },
                    PrefItem {
                        choices: strings(&["Fixed", "Auto", "Flexible"]),
                        chosen: GridMode::ALL
                            .iter()
                            .position(|&m| m == grid_mode())
                            .unwrap_or(1) as i32,
                        ..item(
                            "grid_mode",
                            SEGMENTED,
                            "Grids",
                            "How grids follow the tempo. Auto keeps one tempo unless the \
                             track drifts for a while. Fixed always keeps one. Flexible \
                             follows the beats bar by bar, for live drums. \
                             A track can have its own in Edit Grid or its right-click menu. \
                             Edited and locked grids stay.",
                        )
                    },
                    PrefItem {
                        choices: strings(&["Standard", "Neural"]),
                        chosen: key_detector().id() as i32,
                        ..item(
                            "key_detector",
                            SEGMENTED,
                            "Key detection",
                            "Neural is more accurate, mostly on electronic music, but slower. \
                             Keys from tags stay.",
                        )
                    },
                ]
                .into_iter()
                .chain(self.analysis_cache.items())
                .chain(self.stems_items())
                .collect()
            }
            DECKS => {
                let range = settings::number("rate_range", DEFAULT_RATE_RANGE);
                let names: Vec<String> = RATE_RANGES
                    .iter()
                    .map(|r| format!("{}%", (r * 100.0).round()))
                    .collect();
                let cue = settings::number("cue_mode", CUE_MODES[0]);
                let hotcue = settings::number("hotcue_mode", HOTCUE_MODES[1]);
                let mut items = Vec::new();
                if shows(0) {
                    items.extend([
                        PrefItem {
                            choices: strings(&["Hold to preview", "Set and return"]),
                            chosen: CUE_MODES.iter().position(|&m| m == cue).unwrap_or(0) as i32,
                            action: "pics:cue".into(),
                ..item(
                                "cue_mode",
                                SEGMENTED,
                                "CUE button",
                                "Hold to preview plays while CUE is held, as on club players.",
                            )
                        },
                        PrefItem {
                            choices: strings(&["Hold to preview", "Tap to play"]),
                            chosen: HOTCUE_MODES.iter().position(|&m| m == hotcue).unwrap_or(1) as i32,
                            ..item(
                                "hotcue_mode",
                                SEGMENTED,
                                "Paused hot cues",
                                "Hold to preview plays from the hot cue while you hold the pad, then goes \
                                 back and stops; press PLAY while holding to keep it playing. Tap to play \
                                 plays from the hot cue and keeps playing. A playing deck always jumps.",
                            )
                        },
                        switch(
                            "quantize",
                            "Quantize",
                            "Decks start with quantize on: cues, loops, play and jumps land on the beat. \
                             Right-click a deck's SYNC to switch it for that deck.",
                            settings::flag("quantize", true),
                        ),
                        switch(
                            "vinyl_mode",
                            "Vinyl mode",
                            "Touching the top of a controller's jog grabs the record to scratch. \
                             Off, the top bends the tempo like the rim, as CDJ mode does.",
                            settings::flag("vinyl_mode", true),
                        ),
                        switch(
                            "protect_playing",
                            "Protect playing decks",
                            "A track can't be loaded onto a deck while it plays.",
                            settings::flag("protect_playing", true),
                        ),
                        switch(
                            "pfl_on_load",
                            "Headphones follow the loaded deck",
                            "Loading a track cues its deck in the headphones and takes the other decks out of the cue. What the room hears doesn't change, and automix leaves the cue alone.",
                            settings::flag("pfl_on_load", true),
                        ),
                        item("auto_reset", HEADING, "AUTO RESET ON LOAD", ""),
                    ]);
                    items.extend(AUTO_RESETS.map(|(id, title, detail)| {
                        switch(id, title, detail, settings::flag(id, true))
                    }));
                }
                if shows(1) {
                    let camelot = app.global::<KeyNotation>().get_camelot();
                    items.extend([
                        PrefItem {
                            choices: strings(&names),
                            chosen: RATE_RANGES
                                .iter()
                                .position(|&r| (r - range).abs() < 1e-6)
                                .unwrap_or(2) as i32,
                            ..item(
                                "rate_range",
                                MENU,
                                "Tempo fader range",
                                "How far the tempo fader changes the speed, either way.",
                            )
                        },
                        PrefItem {
                            choices: strings(&["Up slows down", "Up speeds up"]),
                            chosen: if settings::flag("tempo_up_faster", false) { 1 } else { 0 },
                            ..item(
                                "tempo_direction",
                                SEGMENTED,
                                "Tempo fader direction",
                                "Which way the tempo faders, on screen and on controllers, speed \
                                 the deck up. Club players slow down as the fader goes up.",
                            )
                        },
                        switch(
                            "keylock_default",
                            "Key lock on at start",
                            "Tempo changes keep the key. Right-click a deck's tempo fader to switch it; its line turns lilac while on.",
                            settings::flag("keylock_default", true),
                        ),
                        PrefItem {
                            choices: strings(&[
                                "Camelot · 8A",
                                "Open Key · 1m",
                                "Sharps · A#m",
                                "Flats · Bbm",
                            ]),
                            chosen: match (camelot, key::notation()) {
                                (true, key::Notation::OpenKey) => 1,
                                (true, _) => 0,
                                (false, key::Notation::Flats) => 3,
                                (false, _) => 2,
                            },
                            ..item(
                                "key_notation",
                                MENU,
                                "Key notation",
                                "How keys are written on the decks and in the track list. \
                                 Clicking a deck's key switches between the wheel and notes. \
                                 Keys in your files' tags stay as they are.",
                            )
                        },
                        PrefItem {
                            choices: strings(&["Harmonic · 4 keys", "Fuzzy · 6 keys"]),
                            chosen: key_mixing().id() as i32,
                            ..item(
                                "key_mixing",
                                SEGMENTED,
                                "Key mixing",
                                "Which keys the track list marks in lilac as mixing with the track \
                                 playing. Harmonic: the same number, or the next one with the same \
                                 letter (8A: 8A, 8B, 7A, 9A). Fuzzy ignores the letter, so 7B and 9B \
                                 mix too.",
                            )
                        },
                        PrefItem {
                            choices: strings(&["Off", "±1 semitone", "±2 semitones"]),
                            chosen: key_match_range() as i32,
                            ..item(
                                "key_match_on_load",
                                SEGMENTED,
                                "Match key on load",
                                "A track loaded while another deck plays is shifted up or down to \
                                 mix with it, with key lock on. The track list marks those tracks with \
                                 the shift they'd get.",
                            )
                        },
                        switch(
                            "bpm_match_on_load",
                            "Match tempo on load",
                            "A track loaded while another deck plays takes its tempo (or half or double it), without syncing.",
                            settings::flag("bpm_match_on_load", false),
                        ),
                        switch(
                            "sync_on_play",
                            "Sync on play",
                            "Pressing PLAY on a deck that isn't synced lines its beats up with the other deck once.",
                            settings::flag("sync_on_play", false),
                        ),
                    ]);
                }
                if shows(2) {
                    items.extend([
                        PrefItem {
                            choices: strings(&["Off", "Beats", "Beats and phrases"]),
                            chosen: beat_counter_mode(),
                            ..item(
                                "beat_counter",
                                SEGMENTED,
                                "Beat counter",
                                "Squares in each deck header light up beat by beat, the first of \
                                 the bar brighter, with the bars of the phrase under them. With \
                                 phrases, the header also counts down the bars to the next phrase \
                                 and names it.",
                            )
                        },
                        switch(
                            "phase_meter",
                            "Phase meter",
                            "In 2-Deck, a line under each overview shows how early or late the \
                             deck's beats land against the master deck's, with arrows for which \
                             way to move the tempo fader.",
                            settings::flag("phase_meter", false),
                        ),
                        PrefItem {
                            choices: strings(&crate::track_end::LABELS),
                            chosen: crate::track_end::chosen() as i32,
                            ..item(
                                crate::track_end::KEY,
                                MENU,
                                "Track end warning",
                                "A playing deck's remaining time blinks red this long before the \
                                 track ends. Not while a loop plays.",
                            )
                        },
                        PrefItem {
                            choices: strings(&crate::track_end::STYLE_LABELS),
                            chosen: crate::track_end::style() as i32,
                            ..item(
                                crate::track_end::STYLE_KEY,
                                SEGMENTED,
                                "Warning type",
                                "What blinks near the track's end: the remaining time in red, the \
                                 ring round the deck's jog in its color, or both.",
                            )
                        },
                    ]);
                }
                if shows(3) {
                    let on = crate::browser::smart_cues_chosen().is_some();
                    items.push(switch(
                        "smart_cues",
                        "Smart Cues",
                        "Hot cues placed from each track's phrases when it loads: Start, Intro \
                         end, All in, Build, Drop, Break, Drop 2 and Outro, always on the same \
                         pads. Your own cues stay. Smart cues aren't saved until you change one.",
                        on,
                    ));
                    if on {
                        items.extend([
                            PrefItem {
                                choices: strings(&["Bank A", "Bank B"]),
                                chosen: settings::number("smart_cues_bank", 1.0).clamp(0.0, 1.0)
                                    as i32,
                                ..item(
                                    "smart_cues_bank",
                                    SEGMENTED,
                                    "Bank",
                                    "Bank B keeps pads 1-8 for your own cues. A pad with your \
                                     own cue keeps it, unless Hide own cues is on.",
                                )
                            },
                            PrefItem {
                                choices: strings(&["1", "2", "3", "4", "5", "6", "7", "8"]),
                                chosen: settings::number("smart_cues_count", 8.0).clamp(1.0, 8.0)
                                    as i32
                                    - 1,
                                ..item(
                                    "smart_cues_count",
                                    MENU,
                                    "Number of cues",
                                    "How many of the eight to place, from Start on.",
                                )
                            },
                            switch(
                                "smart_cues_hide",
                                "Hide own cues",
                                "Smart cues take every pad of their bank. Your own cues there \
                                 come back when Smart Cues are off, and become memory cues if \
                                 you keep the Smart cues.",
                                settings::flag("smart_cues_hide", false),
                            ),
                        ]);
                    }
                }
                items
            }
            MIXER => self.mixer_general(),
            SOURCES => self.sources_page(tab.is_none()),
            INSTRUMENTS => self.instruments_page(tab.is_none()),
            AUDIO_PLUGINS => self.audio_plugin_page(tab),
            BROADCAST => {
                let mut items = Vec::new();
                if shows(0) {
                    items.extend(self.broadcast_page());
                    items.extend([
                        item("loudness", HEADING, "LOUDNESS", ""),
                        loudness_target_item(),
                    ]);
                }
                if shows(1) {
                    items.extend(self.now_playing_page());
                }
                items
            }
            PRIVACY => self.privacy_items(),
            PLAYER => {
                let mut items = scrobble_items();
                items.extend(lastfm_items());
                items
            }
            MEDIA_KEYS => keyboard::media_key_items(),
            KEYBOARD => self.keyboard_page(),
            LAYOUTS => {
                use crate::wave_look as wl;
                let mut items = Vec::new();
                if shows(0) {
                    items.extend([
                        PrefItem {
                            choices: strings(&wl::COLOR_LABELS),
                            chosen: wl::color() as i32,
                            action: "pics:wave".into(),
                            ..item(
                                wl::COLOR_KEY,
                                SEGMENTED,
                                "Style",
                                "How the deck waveforms are colored. The colors of each \
                                 style are picked in the waveform menu.",
                            )
                        },
                        PrefItem {
                            choices: strings(&wl::SHAPE_LABELS),
                            chosen: wl::half() as i32,
                            ..item(
                                wl::HALF_KEY,
                                SEGMENTED,
                                "Size",
                                "Half draws the waveforms from the bottom up.",
                            )
                        },
                        PrefItem {
                            choices: strings(&["Center", "Left"]),
                            chosen: wl::needle_left() as i32,
                            ..item(
                                wl::NEEDLE_KEY,
                                SEGMENTED,
                                "Needle",
                                "Where the play line sits in the large waveforms. Left \
                                 shows more of what is coming.",
                            )
                        },
                        switch(
                            crate::wave_look::GAIN_KEY,
                            "Size follows gain",
                            "A deck's gain knob makes its large waveform taller or shorter.",
                            settings::flag(crate::wave_look::GAIN_KEY, true),
                        ),
                    ]);
                    {
                        use crate::wave_quality as wq;
                        items.push(PrefItem {
                            choices: strings(&wq::LABELS),
                            chosen: wq::choice() as i32,
                            ..item(
                                wq::KEY,
                                SEGMENTED,
                                "Quality",
                                &format!(
                                    "Low draws less, for computers that stutter: no close-up \
                                     wave or white attacks, the large waveforms at standard \
                                     resolution and at most 60 frames a second. Auto switches \
                                     to Low when frames come too slowly while a deck first \
                                     plays. {}",
                                    wq::auto_note()
                                ),
                            )
                        });
                    }
                }
                if shows(1) {
                    let on = app.global::<crate::WaveLook>().get_phrases() > 0;
                    items.push(switch(
                        wl::PHRASES_ON_KEY,
                        "Phrases",
                        "Shows the phrases (intro, build, drop and so on) as a bar under \
                         each overview and as flags on the large waveforms. The same \
                         switch as PHRASES in the waveform menu.",
                        on,
                    ));
                    if on {
                        items.push(PrefItem {
                            choices: strings(&wl::PHRASE_LABELS),
                            chosen: wl::phrase_label() as i32,
                            ..item(
                                wl::PHRASE_LABELS_KEY,
                                SEGMENTED,
                                "Phrase labels",
                                "What each block of the 2-Deck phrase bar says: its type, \
                                 its length in bars, or both. The flags on the large \
                                 waveforms always name the next phrase.",
                            )
                        });
                    }
                }
                if shows(THEME_TAB) {
                    items.extend([PrefItem {
                        choices: strings(&crate::appearance::LABELS),
                        chosen: crate::appearance::mode() as i32,
                        ..item(
                            crate::appearance::KEY,
                            SEGMENTED,
                            "Appearance",
                            "Light is easier to read in daylight and at outdoor gigs; the \
                                 waveforms stay on black in both. Match system follows your \
                                 computer's light or dark setting.",
                        )
                    }]);
                    items.push(item(
                        crate::appearance::ACCENT_KEY,
                        ACCENT,
                        "Accent color",
                        "The color of lit buttons, selected rows and highlights, in Dark \
                         and Light. Skin's accent uses the color the skin in use comes \
                         with; + picks any color, and the last one you picked stays in \
                         the row.",
                    ));
                    items.extend([PrefItem {
                        choices: strings(&crate::ui_scale::LABELS),
                        chosen: crate::ui_scale::step() as i32,
                        ..item(
                            crate::ui_scale::KEY,
                            SEGMENTED,
                            "Interface scale",
                            "Makes everything smaller to fit a small screen, or larger to \
                             read from further away. A step too large for this screen \
                             uses the largest that fits.",
                        )
                    }]);
                    items.push(switch(
                        crate::splash::KEY,
                        "Splash screen",
                        "Shows the openDJ logo, the version and each startup step while \
                         openDJ opens.",
                        crate::splash::enabled(),
                    ));
                }
                if shows(SKINS_TAB) {
                    items.push(item(
                        "skins",
                        SKINS,
                        "Skins",
                        "The skin in use and the skins you have. A skin can change colors, \
                         icons, the font, control faces and the layout; Theme's \
                         appearance, accent and scale stay yours.",
                    ));
                }
                if shows(2) {
                    items.extend([PrefItem {
                        choices: strings(&crate::appearance::BUTTON_LABELS),
                        chosen: crate::appearance::buttons() as i32,
                        ..item(
                            crate::appearance::BUTTONS_KEY,
                            SEGMENTED,
                            "Buttons",
                            "Flat draws the deck's pads, tabs and bars as plain fills. Raised \
                             lights them from above, with a platter under the jog.",
                        )
                    }]);
                }
                if shows(3) {
                    items.extend([PrefItem {
                        choices: strings(&crate::list_text::LABELS),
                        chosen: crate::list_text::size() as i32,
                        ..item(
                            crate::list_text::KEY,
                            SEGMENTED,
                            "List text",
                            "Larger text in the track list, the lists and the side panel, \
                             with taller rows to match.",
                        )
                    }]);
                    items.extend([
                        PrefItem {
                            choices: strings(&["Dot", "Strip", "Tint", "Off"]),
                            chosen: settings::track_color().unwrap_or(0) as i32,
                            action: "pics:trackcolor".into(),
                            ..item(
                                "track_color",
                                SEGMENTED,
                                "Track color",
                                "How a track's color shows in the track list.",
                            )
                        },
                        PrefItem {
                            choices: strings(&["Accent", "Camelot"]),
                            chosen: i32::from(settings::key_colors()),
                            ..item(
                                "key_colors",
                                SEGMENTED,
                                "Key color",
                                "Accent: keys are white, and while a track plays the keys \
                                 that mix with it light up in your accent color. Camelot: \
                                 every key takes its color from the Camelot wheel, so keys \
                                 that mix sit in neighboring colors; 8A and 8B share one.",
                            )
                        },
                        PrefItem {
                            choices: strings(&crate::waves::STYLES),
                            chosen: crate::waves::style() as i32,
                            ..item(
                                crate::waves::STYLE_KEY,
                                MENU,
                                "List waveforms",
                                "The small waveforms in the track list: shades of lilac, \
                                 or the full color of the deck waveforms (deep red lows, \
                                 amber mids, ice-blue highs).",
                            )
                        },
                    ]);
                }
                if shows(4) {
                    items.extend(self.karaoke_items());
                }
                items
            }
            _ => Vec::new(),
        }
    }

    /// The tabs a page has; a page with one shows none.
    pub(super) fn tabs(&self, page: i32) -> Vec<String> {
        let tabs = page_tabs(page);
        if tabs.len() < 2 {
            return Vec::new();
        }
        tabs.iter().map(|(name, _)| name.to_string()).collect()
    }
}
