//! Wiring the browser's callbacks to the window: lists, files, editing.

use super::*;

impl Browser {
    pub fn install(
        app: &AppWindow,
        library: Vec<Arc<Track>>,
        db: Option<Library>,
        library_path: Option<PathBuf>,
        engine: Rc<AudioEngine>,
        registry: &ControlRegistry,
    ) -> Rc<RefCell<Self>> {
        let inbox_settings = crate::settings::inbox();
        let (inbox_on, inbox_mode) = (inbox_settings.on, inbox_settings.mode);
        let stores = Stores::start(stores::configured());
        let store_count = stores.stores.len();
        let nodes = sample_tree(library.len());
        let b = Rc::new(RefCell::new(Self {
            app: app.as_weak(),
            library: Vec::new(),
            nodes,
            visible_nodes: Vec::new(),
            current_node: 0,
            search: String::new(),
            sort_column: 1,
            ascending: true,
            rows: Vec::new(),
            stream_rows: Vec::new(),
            placed: Default::default(),
            match_candidates: Vec::new(),
            loaded: [None; NUM_DECKS],
            prep_pending: None,
            prep_stash: None,
            decks_shown: 2,
            side: Default::default(),
            list_picks: Vec::new(),
            automix_before_order: None,
            shown_side_tab: 0,
            linked_to: None,
            linked: Vec::new(),
            link_rows: 0,
            match_selection: side_match::follows_selection_saved(),
            match_subject: None,
            match_cache: None,
            requests: Default::default(),
            engine,
            play: std::array::from_fn(|d| {
                registry.get(&deck_group(d), "play").expect("play control")
            }),
            deck_key: std::array::from_fn(|d| {
                registry.get(&deck_group(d), "key").expect("key control")
            }),
            deck_grid_mode: std::array::from_fn(|d| {
                registry
                    .get(&deck_group(d), "beats_mode")
                    .expect("grid mode control")
            }),
            key_match_range: registry
                .get("[Controls]", "key_match_on_load")
                .expect("key matching control"),
            key_rules: (key::Mixing::Harmonic, 1),
            lib: LibraryControls::create(registry),
            folders_focused: false,
            focus_request: 0,
            browse_item: String::new(),
            rail_pending: None,
            play_when_loaded: [None; NUM_DECKS],
            streams: STREAMS
                .iter()
                .map(|&(source, name, id)| Stream {
                    source,
                    name,
                    id,
                    service: match source {
                        TIDAL => crate::tidal::start(),
                        MIXCLOUD => crate::mixcloud::start(),
                        SOUNDCLOUD => crate::soundcloud::start(),
                        APPLE_MUSIC => crate::apple_music::start(),
                        _ => Service::spotify(),
                    },
                    state: StreamState::default(),
                    user: String::new(),
                    status: String::new(),
                    wanted_later: HashSet::new(),
                })
                .collect(),
            store: StoreState {
                stores,
                generation: 0,
                query: String::new(),
                answers: vec![None; store_count],
                wanted: Vec::new(),
                rows: Vec::new(),
                download: String::new(),
            },
            inbox: Inbox::start(
                inbox_settings,
                library_path,
                opendj_engine::scan::default_music_dir(),
                stores::configured(),
            ),
            buy: None,
            collection_stale: false,
            tree: COLLECTION,
            parked: HashMap::new(),
            views: HashMap::new(),
            shown_view: None,
            waiting_view: None,
            camelot: crate::settings::camelot_keys(),
            notation: opendj_engine::key::notation(),
            art: Art::start(),
            waves: Waves::start(),
            wave_rows: Vec::new(),
            shown_rows: (0, 0),
            list: Rc::new(VecModel::default()),
            picks: Default::default(),
            db,
            index_of: HashMap::new(),
            learned: Vec::new(),
            lock_when_analysed: HashSet::new(),
            path_index: HashMap::new(),
            files: FilesState {
                reader: files::Reader::start(),
                dir: None,
                paths: Vec::new(),
                generation: 0,
                reading: false,
                recursive: files::recursive(),
                next_id: BROWSED_BASE,
                added: 0,
            },
            indexed: Vec::new(),
            duplicates: HashSet::new(),
            dupe_groups: OnceCell::new(),
            dupe_facts: RefCell::new(HashMap::new()),
            dupe_scan: crate::dupe_scan::DupeScan::start(),
            open_groups: HashSet::new(),
            all_copies: false,
            links: HashSet::new(),
            deck_ref: None,
            deck_track: None,
            history_tab: false,
            health_view: false,
            dupe_tab: None,
            check_start: Default::default(),
            review_at: None,
            relink_files: Default::default(),
            missing_check: None,
            located: std::sync::mpsc::channel(),
            other_tab_node: 0,
            sorted_list: None,
            view_sort: (1, true),
            wanted_sort: (-1, true),
            play_sites: Vec::new(),
            stream_plays: Vec::new(),
            fetches: Default::default(),
            row_fetches: Default::default(),
            stream_search: String::new(),
            catalog: catalog::CatalogState::new(),
            export_status: None,
            session: None,
            last_play: None,
            played: played::Played::new(registry),
            menu_lists: Vec::new(),
            crates: HashMap::new(),
            lists: HashMap::new(),
            smart_limits: HashMap::new(),
            rules: None,
            leaving: None,
            list_report: Default::default(),
            hotcues: std::array::from_fn(|d| {
                (1..=NUM_HOTCUES)
                    .map(|n| {
                        let c = |k: &str| {
                            registry
                                .get(&deck_group(d), &format!("hotcue_{n}_{k}"))
                                .expect("hotcue control")
                        };
                        (c("enabled"), c("position"), c("endposition"))
                    })
                    .collect()
            }),
            watch: Default::default(),
            cues: cues::CueState::new(registry),
            marks: HashMap::new(),
            checklist_setup: RefCell::new(None),
            checklist_shown: None,
            review: Default::default(),
            info: info::InfoState::new(registry),
            lyrics: lyrics::LyricsState::new(registry),
            tasks_shown: Default::default(),
            filter: filters::FilterState::new(),
            columns: columns::ColumnState::new(&crate::settings::field_names()),
            folders: crate::settings::stage_folders(),
            mixed_sets: crate::settings::mixed_sets_folder(),
            mix_export: None,
            album_request: false,
            keep_going: Default::default(),
            pages: Default::default(),
            mixes: HashMap::new(),
            mixes_changed: false,
            album_art: Art::sized(albums::COVER_SIZE),
            album_tiles: Vec::new(),
            album_back: None,
            analysis: AnalysisQueue::start(),
            analysis_shown: Default::default(),
            usb: Default::default(),
            playlist_files: Default::default(),
            youtube_chapters: Default::default(),
            stem_files: Default::default(),
            inbox_albums: inbox_albums::InboxAlbums::new(),
            rekordbox_xml: Default::default(),
            phrases_seen: Default::default(),
            undo: None,
            again: None,
            pending_moves: HashMap::new(),
            health: Facts::default(),
            cover_scan: CoverScan::start(),
            covers_found: Vec::new(),
            covers_shown: std::time::Instant::now(),
            sound_scan: crate::sound_scan::SoundScan::start(),
            sounds: HashMap::new(),
            alike: Vec::new(),
            sounds_new: 0,
            health_status: String::new(),
            removed: 0,
            quarantined: 0,
            cleanup: Default::default(),
        }));
        b.borrow_mut().set_library(library);
        b.borrow_mut().resume_session();
        if STREAMING_ENABLED {
            b.borrow_mut().restore_streams();
        }
        app.global::<KeyNotation>().set_camelot(b.borrow().camelot);
        app.global::<crate::Theme>()
            .set_key_colors(i32::from(crate::settings::key_colors()));
        {
            let ui = app.global::<StoreUi>();
            ui.set_streaming(STREAMING_ENABLED);
            ui.set_stores(STORES_ENABLED);
            ui.set_inbox_on(inbox_on);
            ui.set_inbox_mode(match inbox_mode {
                Mode::Move => 0,
                Mode::Copy => 1,
                Mode::Leave => 2,
            });
            if b.borrow().inbox.dir.is_none() {
                ui.set_inbox_status("No folder to watch.".into());
            }
        }
        b.borrow_mut().refresh_tree();
        b.borrow_mut().refresh_rows();
        b.borrow_mut().refresh_side();

        let weak = Rc::downgrade(&b);
        let with = move |f: Box<dyn Fn(&mut Browser)>| {
            if let Some(b) = weak.upgrade() {
                f(&mut b.borrow_mut());
            }
        };
        let w = with.clone();
        app.on_select_folder(move |i| {
            w(Box::new(move |b| {
                if let Ok(row) = usize::try_from(i) {
                    b.select_folder_row(row, true);
                }
            }))
        });
        let w = with.clone();
        app.on_toggle_folder(move |i| {
            w(Box::new(move |b| {
                if let Ok(row) = usize::try_from(i) {
                    b.toggle_folder_row(row);
                }
            }))
        });
        let w = with.clone();
        app.global::<BrowserFocus>()
            .on_navigate(move |code, steps| {
                w(Box::new(move |b| b.navigate_browser(code, steps)));
            });
        let w = with.clone();
        app.on_navigate_folders(move |code| w(Box::new(move |b| b.navigate_folders(code))));
        let w = with.clone();
        app.on_sort(move |c| {
            w(Box::new(move |b| {
                if b.shows_wanted() {
                    if wanted::sorts_by(c) {
                        b.wanted_sort = match b.wanted_sort {
                            (col, up) if col == c => (c, !up),
                            _ => (c, true),
                        };
                        b.refresh_rows_keeping_current();
                    }
                    return;
                }
                if b.sort_column == c {
                    b.ascending = !b.ascending;
                } else {
                    b.sort_column = c;
                    b.ascending = true;
                }
                b.refresh_rows_keeping_current();
            }))
        });
        let w = with.clone();
        app.on_search(move |text| {
            let text = text.to_string();
            w(Box::new(move |b| {
                b.search = text.clone();
                if is_stores(b.tree) {
                    b.search_stores(StoreQuery::text(&text));
                }
                b.search_catalog(&text);
                b.refresh_rows();
            }))
        });
        let w = with.clone();
        app.on_activate_track(move |row| {
            w(Box::new(move |b| {
                if b.shows_store_rows() {
                    b.activate_store_row(row as usize);
                } else if let Some(&Some(id)) = b.rows.get(row as usize) {
                    b.adopt(&[id]);
                    b.load_to_free_deck(id);
                } else if let Some((t, service)) = b.stream_row(row as usize) {
                    // Not in the collection: it downloads and loads through
                    // an add-on that plays the service's tracks, or plays on
                    // its page.
                    b.play_stream(&t, &service, None);
                }
            }))
        });
        let w = with.clone();
        app.on_load_track(move |deck, row| {
            w(Box::new(move |b| {
                if let Some(&Some(id)) = b.rows.get(row as usize) {
                    if b.playable(id) {
                        b.adopt(&[id]);
                        b.engine.load_track(deck as usize, b.library[id].clone());
                    }
                }
            }))
        });
        // Drag and drop onto a deck. The payload only names the list row, so
        // building it never touches the browser while the list is refreshing.
        let drag = app.global::<TrackDrag>();
        drag.on_payload(|first, last| {
            let rows = if last > first {
                format!("{first}-{last}")
            } else {
                first.to_string()
            };
            DataTransfer::from(SharedString::from(format!("{ROW_PAYLOAD}{rows}")))
        });
        drag.on_side_payload(|tab, first, last| {
            let rows = if last > first {
                format!("{first}-{last}")
            } else {
                first.to_string()
            };
            DataTransfer::from(SharedString::from(format!("{SIDE_PAYLOAD}{tab}:{rows}")))
        });
        drag.on_deck_payload(|deck| {
            DataTransfer::from(SharedString::from(format!("{DECK_PAYLOAD}{deck}")))
        });
        drag.on_accepts(|data| dragged(&data).is_some() || dropped_file(&data).is_some());
        drag.on_is_rows_drag(|data| matches!(dragged(&data), Some(Dragged::Rows(..))));
        let w = with.clone();
        drag.on_drop(move |deck, data| w(Box::new(move |b| b.load_dropped(deck as usize, &data))));
        let w = with.clone();
        drag.on_drop_side(move |index, data, moving| {
            w(Box::new(move |b| {
                let tab = b.side_tab();
                let at = index.max(0) as usize;
                // Rows dragged within their own list move there.
                if let Some(Dragged::Side(from, first, last)) = dragged(&data) {
                    if from == tab {
                        if tab != LINKED_TAB && (tab == 0 || b.side_list(tab).is_some()) {
                            move_block(&mut b.side[tab], first, last, at);
                            b.side_changed(tab);
                            b.refresh_side();
                        }
                        return;
                    }
                }
                let ids = b.dropped_tracks(&data);
                if ids.is_empty() {
                    return;
                }
                if tab == LINKED_TAB {
                    for id in ids {
                        b.link(id);
                    }
                    return;
                }
                if sidelist::is_list_tab(tab) {
                    b.drop_tracks_on_sidelist(tab, &data, at, moving);
                    return;
                }
                let list = &mut b.side[tab];
                let at = at.min(list.len());
                list.splice(at..at, ids);
                b.refresh_side();
            }))
        });
        let w = with.clone();
        app.global::<LibraryEdit>()
            .on_add_to_automix(move |first, last| {
                w(Box::new(move |b| {
                    let ids = b.playable_rows(first.max(0) as usize, last.max(0) as usize);
                    if !ids.is_empty() {
                        b.side[0].extend(ids);
                        b.refresh_side();
                    }
                }))
            });
        let w = with.clone();
        app.on_side_activate(move |row| {
            w(Box::new(move |b| {
                if let Some(id) = b.side_id(row as usize) {
                    b.load_to_free_deck(id);
                }
            }))
        });
        let w = with.clone();
        app.on_side_remove(move |first, last| {
            w(Box::new(move |b| {
                let tab = b.side_tab();
                let first = first.max(0) as usize;
                let last = last.max(0) as usize;
                if tab == LINKED_TAB {
                    // From the bottom up, so the rows above stay put.
                    for row in (first..=last).rev() {
                        b.unlink_row(row);
                    }
                } else if sidelist::is_list_tab(tab) {
                    b.remove_from_sidelist(tab, first, last);
                } else if tab == TONIGHT_TAB {
                    // What was played stays played.
                } else if first < b.side[tab].len() {
                    let end = (last + 1).min(b.side[tab].len());
                    b.side[tab].drain(first..end);
                    b.refresh_side();
                }
            }))
        });
        let w = with.clone();
        app.on_select_source(move |s| w(Box::new(move |b| b.select_source(s))));
        // The sources the rail shows, by name so new ones appear by default.
        // Before any choice is saved, the ones that need an account or a
        // server stay out until they have one.
        let names = all_source_names();
        let hidden = crate::settings::hidden_sources().unwrap_or_else(|| {
            let hidden = default_hidden_sources();
            crate::settings::set_hidden_sources(hidden.clone());
            hidden
        });
        // Add-on sources that work behind another source stay out.
        let off_rail = crate::sources::off_rail_sources();
        let shown: Vec<bool> = names
            .iter()
            .map(|n| {
                // The Library always shows, even if hidden before.
                n == SOURCE_NAMES[0]
                    || !hidden.iter().any(|h| h == n)
                        && !off_rail.contains(n)
                        && (!crate::edition::LITE || LITE_SOURCES.contains(&n.as_str()))
            })
            .collect();
        app.set_sources_shown(std::rc::Rc::new(slint::VecModel::from(shown)).into());
        side_tabs::install(app);
        rail_order::install(app);
        panels::install(app);
        // Library Health's rail button hides the same way.
        app.global::<HealthUi>()
            .set_rail_shown(!hidden.iter().any(|h| h == HEALTH_RAIL_NAME));
        let weak = app.as_weak();
        app.on_source_shown_changed(move |_, _| {
            let Some(app) = weak.upgrade() else { return };
            let shown = app.get_sources_shown();
            let mut hidden: Vec<String> = names
                .iter()
                .zip(shown.iter())
                .filter(|(_, on)| !on)
                .map(|(n, _)| n.to_string())
                .collect();
            if !app.global::<HealthUi>().get_rail_shown() {
                hidden.push(HEALTH_RAIL_NAME.to_string());
            }
            crate::settings::set_hidden_sources(hidden);
        });
        let ui = app.global::<StoreUi>();
        let w = with.clone();
        ui.on_find(move |row| w(Box::new(move |b| b.find_in_stores(row as usize))));
        let w = with.clone();
        ui.on_set_inbox(move |on| w(Box::new(move |b| b.set_inbox_on(on))));
        let w = with.clone();
        ui.on_set_inbox_mode(move |m| {
            w(Box::new(move |b| {
                let mode = match m {
                    1 => Mode::Copy,
                    2 => Mode::Leave,
                    _ => Mode::Move,
                };
                crate::settings::set_inbox_mode(mode);
                b.inbox.send(crate::inbox::Request::SetMode(mode));
                if let Some(app) = b.app.upgrade() {
                    app.global::<StoreUi>().set_inbox_mode(m);
                }
            }))
        });
        let w = with.clone();
        app.on_spotify_connect(move |id| {
            let id = id.to_string();
            w(Box::new(move |b| {
                let Some(st) = b.shown_stream_mut() else {
                    return;
                };
                st.status = format!("Opening {} in your browser…", st.name);
                // SoundCloud's and Apple Music's forms send more after the
                // client ID (or Team ID); only that stays in the box.
                st.service.client_id = id.split_whitespace().next().unwrap_or_default().into();
                st.service.send(Request::Connect(id.clone()));
                b.show_stream();
            }))
        });
        let w = with.clone();
        app.on_spotify_disconnect(move || {
            w(Box::new(|b| {
                if let Some(st) = b.shown_stream_mut() {
                    st.service.send(Request::Disconnect);
                }
            }))
        });
        // Sign out on Settings › Sources: the service named, shown or not.
        let w = with.clone();
        app.on_stream_sign_out(move |source| {
            w(Box::new(move |b| {
                if let Some(st) = b.streams.iter().find(|s| s.source == source) {
                    st.service.send(Request::Disconnect);
                }
            }))
        });
        let w = with.clone();
        app.on_spotify_copy(move || w(Box::new(|b| b.copy_stream_playlist())));
        let w = with.clone();
        app.on_spotify_refresh(move || w(Box::new(|b| b.refresh_stream())));
        {
            let ui = app.global::<StreamMatch>();
            let w = with.clone();
            ui.on_open(move |row| w(Box::new(move |b| b.open_match(row as usize))));
            let w = with.clone();
            ui.on_fetch(move |row| {
                w(Box::new(move |b| {
                    let row = row.max(0) as usize;
                    b.fetch_rows(row, row);
                }))
            });
            let w = with.clone();
            ui.on_search(move |text| {
                let text = text.to_string();
                w(Box::new(move |b| b.search_match(&text)))
            });
            let w = with.clone();
            ui.on_pick(move |row, c| {
                w(Box::new(move |b| {
                    let pick = b.match_candidates.get(c as usize).copied();
                    if pick.is_some() {
                        b.set_match(row as usize, pick, false);
                    }
                }))
            });
            let w = with.clone();
            ui.on_none(move |row| w(Box::new(move |b| b.set_match(row as usize, None, false))));
            let w = with.clone();
            ui.on_auto(move |row| w(Box::new(move |b| b.set_match(row as usize, None, true))));
        }
        Self::install_editing(app, &b);
        Self::install_files(app, &b);
        Self::install_info(app, &b);
        Self::install_picks(app, &b);
        Self::install_wanted(app, &b);
        Self::install_catalog(app, &b);
        Self::install_buy(app, &b);
        Self::install_filters(app, &b);
        Self::install_columns(app, &b);
        b
    }

    /// Hooks up the Files source's menus and its subfolders switch.
    pub(super) fn install_files(app: &AppWindow, b: &Rc<RefCell<Self>>) {
        let ui = app.global::<FilesUi>();
        ui.set_recursive(b.borrow().files.recursive);
        ui.set_file_manager(files::file_manager().into());
        let weak = Rc::downgrade(b);
        let with = move |f: &dyn Fn(&mut Browser)| {
            if let Some(b) = weak.upgrade() {
                f(&mut b.borrow_mut());
            }
        };
        let w = with.clone();
        ui.on_set_recursive(move |on| {
            w(&|b| {
                b.files.recursive = on;
                files::set_recursive(on);
                b.files.dir = None;
                b.list_current_dir();
            })
        });
        let w = with.clone();
        ui.on_pin(move |i| w(&|b| b.toggle_pin(i as usize)));
        let w = with.clone();
        ui.on_add_folder(move |i| {
            w(&|b| {
                if let Some(path) = b.dir_at(i as usize) {
                    b.set_files_status(format!(
                        "Adding {} to the library…",
                        files::folder_name(&path)
                    ));
                    b.files.reader.add(&path);
                }
            })
        });
        let w = with.clone();
        ui.on_reveal_folder(move |i| {
            w(&|b| {
                if let Some(path) = b.dir_at(i as usize) {
                    files::reveal(&path);
                }
            })
        });
        let w = with.clone();
        ui.on_add_track(move |row| {
            w(&|b| {
                if let Some(&Some(id)) = b.rows.get(row as usize) {
                    b.adopt(&[id]);
                    b.refresh_rows();
                }
            })
        });
        let w = with.clone();
        ui.on_reveal_track(move |row| {
            w(&|b| {
                if let Some(path) = b
                    .rows
                    .get(row as usize)
                    .copied()
                    .flatten()
                    .and_then(|id| file_path(&b.library[id]))
                {
                    files::reveal(path);
                }
            })
        });
        let w = with.clone();
        ui.on_in_collection(move |row| {
            let found = std::cell::Cell::new(false);
            w(&|b| {
                found.set(
                    b.rows
                        .get(row as usize)
                        .copied()
                        .flatten()
                        .is_some_and(|id| !is_browsed(&b.library[id])),
                )
            });
            found.get()
        });
        let w = with.clone();
        ui.on_has_file(move |row| {
            let found = std::cell::Cell::new(false);
            w(&|b| {
                found.set(
                    b.rows
                        .get(row as usize)
                        .copied()
                        .flatten()
                        .is_some_and(|id| file_path(&b.library[id]).is_some()),
                )
            });
            found.get()
        });
    }

    /// Hooks up making, naming and deleting lists, adding tracks to them,
    /// ratings and colors, and the history tab.
    pub(super) fn install_editing(app: &AppWindow, b: &Rc<RefCell<Self>>) {
        let edit = app.global::<LibraryEdit>();
        let weak = Rc::downgrade(b);
        let with = move |f: &dyn Fn(&mut Browser)| {
            if let Some(b) = weak.upgrade() {
                f(&mut b.borrow_mut());
            }
        };
        let w = with.clone();
        edit.on_create(move |what, at| {
            let row = std::cell::Cell::new(-1);
            w(&|b| row.set(b.create_list(what, at)));
            row.get()
        });
        let weak_top = Rc::downgrade(b);
        edit.on_tree_row_top(move |row, height| {
            weak_top
                .upgrade()
                .and_then(|b| {
                    b.try_borrow().ok().map(|b| {
                        b.visible_nodes
                            .iter()
                            .take(row.max(0) as usize)
                            .map(|&n| height + if b.nodes[n].separator { 11.0 } else { 0.0 })
                            .sum::<f32>()
                    })
                })
                .unwrap_or(0.0)
        });
        let w = with.clone();
        edit.on_rename(move |i, name| w(&|b| b.rename_node(i as usize, &name)));
        let w = with.clone();
        edit.on_adopt_import(move |i| w(&|b| b.adopt_import_at(i.max(0) as usize)));
        let w = with.clone();
        edit.on_set_crate(move |i, krate| w(&|b| b.set_crate_at(i.max(0) as usize, krate)));
        let w = with.clone();
        edit.on_delete(move |i| w(&|b| b.delete_node(i as usize)));
        let w = with.clone();
        edit.on_set_list_color(move |i, c| {
            w(&|b| b.color_node(i.max(0) as usize, usize::try_from(c).ok()))
        });
        let w = with.clone();
        edit.on_set_list_icon(move |i, n| {
            w(&|b| b.icon_node(i.max(0) as usize, n.max(0) as usize))
        });
        // The open list's own rows are already in it, so only the side
        // panel's rows and the decks' tracks go in by dropping on it.
        let weak_open = Rc::downgrade(b);
        edit.on_accepts_list_drop(move |data| {
            weak_open
                .upgrade()
                .and_then(|b| b.try_borrow().ok().map(|b| b.open_list_accepts(&data)))
                .unwrap_or(false)
        });
        let w = with.clone();
        edit.on_drop_on_list(move |at, data, moving| {
            w(&|b| match dragged(&data) {
                // Its own rows, to put the playlist in a new order.
                Some(Dragged::Rows(first, last)) => b.reorder_open(first, last, at.max(0) as usize),
                _ => b.drop_tracks_on_open(&data, moving),
            })
        });
        let w = with.clone();
        edit.on_add_again(move || w(&|b| b.add_again()));
        let weak_badge = Rc::downgrade(b);
        edit.on_drop_badge(move |i, data, moving| {
            weak_badge
                .upgrade()
                .and_then(|b| {
                    b.try_borrow()
                        .ok()
                        .map(|b| b.drop_badge(i.max(0) as usize, &data, moving))
                })
                .unwrap_or_default()
                .into()
        });
        edit.on_accepts_drop(|_, data| dragged(&data).is_some());
        // Asked while dragging, so it never waits on a busy browser.
        let weak = Rc::downgrade(b);
        let w = weak.clone();
        edit.on_list_payload(move |row| {
            let ids = w
                .upgrade()
                .and_then(|b| b.try_borrow().ok().map(|b| b.lists_at(row.max(0) as usize)))
                .unwrap_or_default();
            let ids: Vec<String> = ids.iter().map(i64::to_string).collect();
            let ids = if ids.is_empty() {
                "-1".to_string()
            } else {
                ids.join(",")
            };
            DataTransfer::from(SharedString::from(format!("{LIST_PAYLOAD}{ids}")))
        });
        let weak_detail = Rc::downgrade(b);
        edit.on_delete_detail(move |row| {
            weak_detail
                .upgrade()
                .and_then(|b| {
                    b.try_borrow()
                        .ok()
                        .map(|b| b.delete_detail(row.max(0) as usize))
                })
                .unwrap_or_default()
                .into()
        });
        let w = with.clone();
        edit.on_pick_lists(move |i, range| w(&|b| b.pick_lists(i.max(0) as usize, range)));
        edit.on_is_list_drag(|data| dragged_list(&data).is_some());
        let w = with.clone();
        edit.on_show_in_sidelist(move |i| {
            w(&|b| {
                if let Some(list) = b.own_list_at(i.max(0) as usize) {
                    b.show_in_sidelist(list);
                }
            })
        });
        let sidelist = app.global::<SidelistUi>();
        let w = with.clone();
        sidelist.on_pick(move |v| w(&|b| b.pick_sidelist(v)));
        let w = with.clone();
        sidelist.on_clear(move || w(&|b| b.clear_scratch()));
        let w = with.clone();
        sidelist.on_save(move || w(&|b| b.save_scratch_as_playlist()));
        let w = with.clone();
        sidelist.on_drop_on_tab(move |tab, data, moving| {
            w(&|b| b.drop_tracks_on_side_tab(tab.max(0) as usize, &data, moving))
        });
        let w = weak.clone();
        sidelist.on_accepts_list(move |data| {
            let Some(list) = dragged_list(&data) else {
                return false;
            };
            w.upgrade()
                .and_then(|b| {
                    b.try_borrow()
                        .ok()
                        .map(|b| b.menu_lists.iter().any(|l| l.id == list && !l.is_crate))
                })
                .unwrap_or(false)
        });
        let w = with.clone();
        sidelist.on_show_list(move |data| {
            if let Some(list) = dragged_list(&data) {
                w(&|b| {
                    if b.menu_lists.iter().any(|l| l.id == list && !l.is_crate) {
                        b.show_in_sidelist(list);
                    }
                })
            }
        });
        edit.set_mac(cfg!(target_os = "macos"));
        let w = with.clone();
        edit.on_nudge_list(move |i, steps| w(&|b| b.nudge_lists(i.max(0) as usize, steps)));
        let weak_targets = Rc::downgrade(b);
        edit.on_move_targets(move |i| {
            let targets: Vec<MoveTarget> = weak_targets
                .upgrade()
                .and_then(|b| {
                    b.try_borrow().ok().map(|b| {
                        b.move_targets(i.max(0) as usize)
                            .into_iter()
                            .map(|(name, depth, _)| MoveTarget {
                                name: name.into(),
                                depth,
                            })
                            .collect()
                    })
                })
                .unwrap_or_default();
            ModelRc::new(VecModel::from(targets))
        });
        let w = with.clone();
        edit.on_move_list_to(move |i, k| {
            w(&|b| {
                let row = i.max(0) as usize;
                let Some((_, _, at)) = b.move_targets(row).into_iter().nth(k.max(0) as usize)
                else {
                    return;
                };
                let ids = b.lists_at(row);
                b.move_lists_to_node(&ids, at, DropZone::Into);
            })
        });
        edit.on_accepts_list_move(move |i, data, zone| {
            let ids = dragged_lists(&data);
            let Some(zone) = DropZone::from_ui(zone) else {
                return false;
            };
            weak.upgrade()
                .and_then(|b| {
                    b.try_borrow()
                        .ok()
                        .map(|b| b.lists_move(&ids, i as usize, zone))
                })
                .unwrap_or(false)
        });
        let w = with.clone();
        edit.on_drop_list(move |i, data, zone| {
            w(&|b| {
                let ids = dragged_lists(&data);
                if let (Some(&at), Some(zone)) = (
                    b.visible_nodes.get(i.max(0) as usize),
                    DropZone::from_ui(zone),
                ) {
                    b.move_lists_to_node(&ids, at, zone);
                }
            })
        });
        let w = with.clone();
        edit.on_drop(move |i, data, moving| {
            let made = std::cell::Cell::new(-1);
            w(&|b| {
                if dragged(&data).is_some() {
                    if b.track_target_at(i.max(0) as usize).is_some() {
                        made.set(b.drop_tracks_at(i.max(0) as usize, &data, moving));
                    } else if let Some(stage) = b.stage_at(i as usize) {
                        let ids = b.dropped_tracks(&data);
                        b.change_stage(&ids, stage);
                    }
                }
            });
            made.get()
        });
        let w = with.clone();
        edit.on_set_color(move |row, n| {
            w(&|b| {
                let row = row.max(0) as usize;
                let color = usize::try_from(n)
                    .ok()
                    .and_then(|i| opendj_library::query::COLOR_NAMES.get(i))
                    .map(|&(_, rgb)| rgb);
                b.color_rows(row, row, color);
            })
        });
        let w = with.clone();
        edit.on_set_rating(move |row, n| {
            w(&|b| {
                let row = row.max(0) as usize;
                b.rate_rows(row, row, n.clamp(0, 5) as u8);
            })
        });
        let w = with.clone();
        edit.on_add_to_list(move |first, last, list| {
            w(&|b| {
                if let Some(id) = b.menu_lists.get(list as usize).map(|l| l.id) {
                    b.add_rows_to_playlist(first.max(0) as usize, last.max(0) as usize, id);
                }
            })
        });
        let w = with.clone();
        edit.on_remove_from_list(move |row| {
            w(&|b| {
                let row = row.max(0) as usize;
                b.remove_rows_from_list(row, row);
            })
        });
        let w = with.clone();
        edit.on_show_history(move |on| w(&|b| b.show_history(on)));
        let w = with.clone();
        edit.on_save_search(move |text| {
            let row = std::cell::Cell::new(-1);
            w(&|b| row.set(b.save_search(&text)));
            row.get()
        });
        let w = with.clone();
        edit.on_start_smart_list(move || w(&|b| b.start_smart_list()));
        let w = with.clone();
        edit.on_copy_smart_list(move |i, fixed| {
            let row = std::cell::Cell::new(-1);
            w(&|b| row.set(b.copy_smart_list(i.max(0) as usize, fixed)));
            row.get()
        });
        let w = with.clone();
        edit.on_rule_at(move |i| {
            let rule = RefCell::new(String::new());
            w(&|b| *rule.borrow_mut() = b.rule_at(i as usize));
            rule.into_inner().into()
        });
        let w = with.clone();
        edit.on_set_rule(move |i, text| w(&|b| b.set_rule(i as usize, &text)));
        Self::install_staging(&edit, &with);
        Self::install_inbox_albums(&edit, &with);
        Self::install_prep(app, &with);
        Self::install_cues(app, &with);
        Self::install_checklist(app, &with);
        Self::install_lyrics(app, &with);
        Self::install_track_menu(&edit, &with);
        Self::install_played(&edit, &with);
        Self::install_match(app, &with);
        Self::install_notes(app, &with);
        Self::install_requests(app, &with);
        Self::install_keep_going(&app.global::<crate::KeepGoingUi>(), &with);
        Self::install_up_next(&app.global::<crate::UpNextUi>(), &with);
        Self::install_pages(&app.global::<crate::PageUi>(), &with);
        Self::install_mix_export(&app.global::<FilesUi>(), &with);
        Self::install_recordings(app, &with);
        Self::install_health(&app.global::<HealthUi>(), &with);
        Self::install_cleanup(&app.global::<crate::CleanupUi>(), &with);
        Self::install_lists(&app.global::<crate::ListsUi>(), &with);
        Self::install_fix_names(app, &with);
        Self::install_analysis(&edit, &with);
        Self::install_tasks(app, &with);
        Self::install_albums(&edit, &with);
        Self::install_album_covers(&app.global::<crate::AlbumsUi>(), &with);
        Self::install_usb_export(app, &edit, &with);
        Self::install_spotify_export(&edit, &with);
        Self::install_playlist_files(&edit, &with);
        Self::install_youtube_chapters(&edit, &with);
        Self::install_stem_files(&edit, &with);
        Self::install_rekordbox_xml(&edit, &with);
    }
}
