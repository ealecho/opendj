// Written by scripts/skin_icons.py from crates/app/ui/icons: do not edit.

/// Every built-in icon's name, as in `Icons` (crates/app/ui/icons.slint).
pub const ICON_NAMES: &[&str] = &[
    "acapella",
    "album",
    "arrow-down",
    "arrow-left",
    "arrow-right",
    "arrow-up",
    "artist",
    "audio-fx",
    "aux-jack",
    "back",
    "browser-expand",
    "browser-shrink",
    "caret",
    "caret-down",
    "check",
    "check-small",
    "chevron-down",
    "chevron-down-flat",
    "chevron-down-large",
    "chevron-down-small",
    "chevron-down-wide",
    "chevron-left-tall",
    "chevron-right",
    "chevron-right-short",
    "chevron-right-small",
    "chevron-right-tall",
    "chevron-tiny",
    "circle",
    "clock-small",
    "close",
    "close-large",
    "close-thin",
    "cloud",
    "cloud-cache",
    "cloud-cache-filled",
    "control-button",
    "control-encoder",
    "control-fader",
    "control-jog",
    "control-knob",
    "control-pad",
    "control-switch",
    "cue-hold",
    "cue-return",
    "deck-play",
    "device-headphones",
    "device-line",
    "device-mic",
    "device-pads",
    "device-speaker",
    "device-speaker-box",
    "device-turntable",
    "disclosure-closed",
    "disclosure-open",
    "download",
    "drum-chord",
    "drum-clap",
    "drum-closed-hat",
    "drum-cowbell",
    "drum-crash",
    "drum-kick",
    "drum-open-hat",
    "drum-ride",
    "drum-rim",
    "drum-shaker",
    "drum-snare",
    "drum-tom",
    "drums",
    "eject",
    "eject-outline",
    "expand-down",
    "expand-right",
    "favorites",
    "filter",
    "folder",
    "folder-filled",
    "full-screen",
    "full-screen-exit",
    "fx-beat",
    "fx-delay",
    "fx-distortion",
    "fx-dynamics",
    "fx-filter",
    "fx-modulation",
    "fx-other",
    "fx-reverb",
    "go",
    "grid-edit",
    "grid-pencil",
    "groove-box",
    "guitar",
    "half-circle",
    "headphones",
    "heart",
    "heart-filled",
    "home",
    "home-fill",
    "instrumental",
    "instruments",
    "karaoke-mic",
    "key-lock-shackle",
    "keyboard",
    "knobs-eq",
    "knobs-sculpt",
    "knobs-stems",
    "layout-automix",
    "layout-prep-beats",
    "level-arrow",
    "library-all",
    "list-bolt",
    "list-crate",
    "list-flame",
    "list-heart",
    "list-leaf",
    "list-moon",
    "list-star",
    "list-sun",
    "lists-panel",
    "looper",
    "love",
    "love-fill",
    "map-button",
    "map-fader",
    "map-jog",
    "map-knob",
    "menu",
    "menu-album",
    "menu-analyze",
    "menu-artist",
    "menu-automix",
    "menu-back",
    "menu-chevron",
    "menu-crate",
    "menu-deck",
    "menu-download",
    "menu-fix",
    "menu-folder",
    "menu-forward",
    "menu-hide",
    "menu-info",
    "menu-link",
    "menu-list",
    "menu-minus",
    "menu-play",
    "menu-plus",
    "menu-quarantine",
    "menu-search",
    "menu-stems",
    "menu-store",
    "microphone",
    "microphone-stand",
    "midi-fx",
    "mini-player",
    "mixcloud",
    "mixed-set",
    "mixer",
    "mode-arp",
    "mode-arp-small",
    "mode-chord",
    "mode-chord-small",
    "mode-clear",
    "mode-clear-small",
    "mode-scale",
    "mode-scale-small",
    "mode-undo",
    "mode-undo-small",
    "next",
    "on-air",
    "onelibrary",
    "open-window",
    "open-window-bold",
    "opendj",
    "opendj-logo",
    "opendj-logo-light",
    "opendj-mark",
    "padlock-shackle",
    "page-appearance",
    "page-audio",
    "page-controllers",
    "page-decks",
    "page-help",
    "page-instruments",
    "page-library",
    "page-mixer",
    "page-sources",
    "pause",
    "pause-thin",
    "paused",
    "pencil",
    "phase-pointer",
    "phone",
    "picture",
    "play",
    "play-mini",
    "play-tiny",
    "playlist",
    "plugins",
    "plus",
    "plus-medium",
    "power",
    "preview-pause",
    "preview-play",
    "previous",
    "queue",
    "rail-albums",
    "rail-files",
    "rail-health",
    "rail-instruments",
    "rail-recordings",
    "recent",
    "refresh",
    "release",
    "remix-deck",
    "rescan",
    "reset",
    "reset-small",
    "resize-grip",
    "resize-grip-small",
    "result-album",
    "result-playlist",
    "result-search",
    "search",
    "search-large",
    "search-small",
    "settings",
    "share",
    "side-panel",
    "sleep",
    "sleep-fill",
    "smart-cues",
    "speaker",
    "speaker-loud",
    "speaker-quiet",
    "star",
    "star-filled",
    "stems-lines",
    "step-back",
    "step-forward",
    "step-left",
    "step-right",
    "stream-lock",
    "strike",
    "synth-keys",
    "task-cancel",
    "task-pause",
    "task-resume",
    "tempo-down",
    "tempo-up",
    "tick",
    "tick-played",
    "tick-step",
    "tip-arrow-left",
    "tip-arrow-right",
    "triangle-left",
    "triangle-right",
    "up-down",
    "view-covers",
    "view-knobs",
    "view-list",
    "view-notes",
    "view-wave",
    "wave-high",
    "wave-low",
    "wave-mid",
    "wave-stem-1",
    "wave-stem-2",
    "wave-stem-3",
    "wave-stem-4",
    "waveform",
    "xfader-linear",
    "xfader-scratch",
    "xfader-smooth",
];

/// Sets an icon by name on an `Icons` global; false for an unknown name.
#[macro_export]
macro_rules! set_icon {
    ($icons:expr, $name:expr, $image:expr) => {{
        let i = &$icons;
        match $name {
            "acapella" => {
                i.set_acapella($image);
                true
            }
            "album" => {
                i.set_album($image);
                true
            }
            "arrow-down" => {
                i.set_arrow_down($image);
                true
            }
            "arrow-left" => {
                i.set_arrow_left($image);
                true
            }
            "arrow-right" => {
                i.set_arrow_right($image);
                true
            }
            "arrow-up" => {
                i.set_arrow_up($image);
                true
            }
            "artist" => {
                i.set_artist($image);
                true
            }
            "audio-fx" => {
                i.set_audio_fx($image);
                true
            }
            "aux-jack" => {
                i.set_aux_jack($image);
                true
            }
            "back" => {
                i.set_back($image);
                true
            }
            "browser-expand" => {
                i.set_browser_expand($image);
                true
            }
            "browser-shrink" => {
                i.set_browser_shrink($image);
                true
            }
            "caret" => {
                i.set_caret($image);
                true
            }
            "caret-down" => {
                i.set_caret_down($image);
                true
            }
            "check" => {
                i.set_check($image);
                true
            }
            "check-small" => {
                i.set_check_small($image);
                true
            }
            "chevron-down" => {
                i.set_chevron_down($image);
                true
            }
            "chevron-down-flat" => {
                i.set_chevron_down_flat($image);
                true
            }
            "chevron-down-large" => {
                i.set_chevron_down_large($image);
                true
            }
            "chevron-down-small" => {
                i.set_chevron_down_small($image);
                true
            }
            "chevron-down-wide" => {
                i.set_chevron_down_wide($image);
                true
            }
            "chevron-left-tall" => {
                i.set_chevron_left_tall($image);
                true
            }
            "chevron-right" => {
                i.set_chevron_right($image);
                true
            }
            "chevron-right-short" => {
                i.set_chevron_right_short($image);
                true
            }
            "chevron-right-small" => {
                i.set_chevron_right_small($image);
                true
            }
            "chevron-right-tall" => {
                i.set_chevron_right_tall($image);
                true
            }
            "chevron-tiny" => {
                i.set_chevron_tiny($image);
                true
            }
            "circle" => {
                i.set_circle($image);
                true
            }
            "clock-small" => {
                i.set_clock_small($image);
                true
            }
            "close" => {
                i.set_close($image);
                true
            }
            "close-large" => {
                i.set_close_large($image);
                true
            }
            "close-thin" => {
                i.set_close_thin($image);
                true
            }
            "cloud" => {
                i.set_cloud($image);
                true
            }
            "cloud-cache" => {
                i.set_cloud_cache($image);
                true
            }
            "cloud-cache-filled" => {
                i.set_cloud_cache_filled($image);
                true
            }
            "control-button" => {
                i.set_control_button($image);
                true
            }
            "control-encoder" => {
                i.set_control_encoder($image);
                true
            }
            "control-fader" => {
                i.set_control_fader($image);
                true
            }
            "control-jog" => {
                i.set_control_jog($image);
                true
            }
            "control-knob" => {
                i.set_control_knob($image);
                true
            }
            "control-pad" => {
                i.set_control_pad($image);
                true
            }
            "control-switch" => {
                i.set_control_switch($image);
                true
            }
            "cue-hold" => {
                i.set_cue_hold($image);
                true
            }
            "cue-return" => {
                i.set_cue_return($image);
                true
            }
            "deck-play" => {
                i.set_deck_play($image);
                true
            }
            "device-headphones" => {
                i.set_device_headphones($image);
                true
            }
            "device-line" => {
                i.set_device_line($image);
                true
            }
            "device-mic" => {
                i.set_device_mic($image);
                true
            }
            "device-pads" => {
                i.set_device_pads($image);
                true
            }
            "device-speaker" => {
                i.set_device_speaker($image);
                true
            }
            "device-speaker-box" => {
                i.set_device_speaker_box($image);
                true
            }
            "device-turntable" => {
                i.set_device_turntable($image);
                true
            }
            "disclosure-closed" => {
                i.set_disclosure_closed($image);
                true
            }
            "disclosure-open" => {
                i.set_disclosure_open($image);
                true
            }
            "download" => {
                i.set_download($image);
                true
            }
            "drum-chord" => {
                i.set_drum_chord($image);
                true
            }
            "drum-clap" => {
                i.set_drum_clap($image);
                true
            }
            "drum-closed-hat" => {
                i.set_drum_closed_hat($image);
                true
            }
            "drum-cowbell" => {
                i.set_drum_cowbell($image);
                true
            }
            "drum-crash" => {
                i.set_drum_crash($image);
                true
            }
            "drum-kick" => {
                i.set_drum_kick($image);
                true
            }
            "drum-open-hat" => {
                i.set_drum_open_hat($image);
                true
            }
            "drum-ride" => {
                i.set_drum_ride($image);
                true
            }
            "drum-rim" => {
                i.set_drum_rim($image);
                true
            }
            "drum-shaker" => {
                i.set_drum_shaker($image);
                true
            }
            "drum-snare" => {
                i.set_drum_snare($image);
                true
            }
            "drum-tom" => {
                i.set_drum_tom($image);
                true
            }
            "drums" => {
                i.set_drums($image);
                true
            }
            "eject" => {
                i.set_eject($image);
                true
            }
            "eject-outline" => {
                i.set_eject_outline($image);
                true
            }
            "expand-down" => {
                i.set_expand_down($image);
                true
            }
            "expand-right" => {
                i.set_expand_right($image);
                true
            }
            "favorites" => {
                i.set_favorites($image);
                true
            }
            "filter" => {
                i.set_filter($image);
                true
            }
            "folder" => {
                i.set_folder($image);
                true
            }
            "folder-filled" => {
                i.set_folder_filled($image);
                true
            }
            "full-screen" => {
                i.set_full_screen($image);
                true
            }
            "full-screen-exit" => {
                i.set_full_screen_exit($image);
                true
            }
            "fx-beat" => {
                i.set_fx_beat($image);
                true
            }
            "fx-delay" => {
                i.set_fx_delay($image);
                true
            }
            "fx-distortion" => {
                i.set_fx_distortion($image);
                true
            }
            "fx-dynamics" => {
                i.set_fx_dynamics($image);
                true
            }
            "fx-filter" => {
                i.set_fx_filter($image);
                true
            }
            "fx-modulation" => {
                i.set_fx_modulation($image);
                true
            }
            "fx-other" => {
                i.set_fx_other($image);
                true
            }
            "fx-reverb" => {
                i.set_fx_reverb($image);
                true
            }
            "go" => {
                i.set_go($image);
                true
            }
            "grid-edit" => {
                i.set_grid_edit($image);
                true
            }
            "grid-pencil" => {
                i.set_grid_pencil($image);
                true
            }
            "groove-box" => {
                i.set_groove_box($image);
                true
            }
            "guitar" => {
                i.set_guitar($image);
                true
            }
            "half-circle" => {
                i.set_half_circle($image);
                true
            }
            "headphones" => {
                i.set_headphones($image);
                true
            }
            "heart" => {
                i.set_heart($image);
                true
            }
            "heart-filled" => {
                i.set_heart_filled($image);
                true
            }
            "home" => {
                i.set_home($image);
                true
            }
            "home-fill" => {
                i.set_home_fill($image);
                true
            }
            "instrumental" => {
                i.set_instrumental($image);
                true
            }
            "instruments" => {
                i.set_instruments($image);
                true
            }
            "karaoke-mic" => {
                i.set_karaoke_mic($image);
                true
            }
            "key-lock-shackle" => {
                i.set_key_lock_shackle($image);
                true
            }
            "keyboard" => {
                i.set_keyboard($image);
                true
            }
            "knobs-eq" => {
                i.set_knobs_eq($image);
                true
            }
            "knobs-sculpt" => {
                i.set_knobs_sculpt($image);
                true
            }
            "knobs-stems" => {
                i.set_knobs_stems($image);
                true
            }
            "layout-automix" => {
                i.set_layout_automix($image);
                true
            }
            "layout-prep-beats" => {
                i.set_layout_prep_beats($image);
                true
            }
            "level-arrow" => {
                i.set_level_arrow($image);
                true
            }
            "library-all" => {
                i.set_library_all($image);
                true
            }
            "list-bolt" => {
                i.set_list_bolt($image);
                true
            }
            "list-crate" => {
                i.set_list_crate($image);
                true
            }
            "list-flame" => {
                i.set_list_flame($image);
                true
            }
            "list-heart" => {
                i.set_list_heart($image);
                true
            }
            "list-leaf" => {
                i.set_list_leaf($image);
                true
            }
            "list-moon" => {
                i.set_list_moon($image);
                true
            }
            "list-star" => {
                i.set_list_star($image);
                true
            }
            "list-sun" => {
                i.set_list_sun($image);
                true
            }
            "lists-panel" => {
                i.set_lists_panel($image);
                true
            }
            "looper" => {
                i.set_looper($image);
                true
            }
            "love" => {
                i.set_love($image);
                true
            }
            "love-fill" => {
                i.set_love_fill($image);
                true
            }
            "map-button" => {
                i.set_map_button($image);
                true
            }
            "map-fader" => {
                i.set_map_fader($image);
                true
            }
            "map-jog" => {
                i.set_map_jog($image);
                true
            }
            "map-knob" => {
                i.set_map_knob($image);
                true
            }
            "menu" => {
                i.set_menu($image);
                true
            }
            "menu-album" => {
                i.set_menu_album($image);
                true
            }
            "menu-analyze" => {
                i.set_menu_analyze($image);
                true
            }
            "menu-artist" => {
                i.set_menu_artist($image);
                true
            }
            "menu-automix" => {
                i.set_menu_automix($image);
                true
            }
            "menu-back" => {
                i.set_menu_back($image);
                true
            }
            "menu-chevron" => {
                i.set_menu_chevron($image);
                true
            }
            "menu-crate" => {
                i.set_menu_crate($image);
                true
            }
            "menu-deck" => {
                i.set_menu_deck($image);
                true
            }
            "menu-download" => {
                i.set_menu_download($image);
                true
            }
            "menu-fix" => {
                i.set_menu_fix($image);
                true
            }
            "menu-folder" => {
                i.set_menu_folder($image);
                true
            }
            "menu-forward" => {
                i.set_menu_forward($image);
                true
            }
            "menu-hide" => {
                i.set_menu_hide($image);
                true
            }
            "menu-info" => {
                i.set_menu_info($image);
                true
            }
            "menu-link" => {
                i.set_menu_link($image);
                true
            }
            "menu-list" => {
                i.set_menu_list($image);
                true
            }
            "menu-minus" => {
                i.set_menu_minus($image);
                true
            }
            "menu-play" => {
                i.set_menu_play($image);
                true
            }
            "menu-plus" => {
                i.set_menu_plus($image);
                true
            }
            "menu-quarantine" => {
                i.set_menu_quarantine($image);
                true
            }
            "menu-search" => {
                i.set_menu_search($image);
                true
            }
            "menu-stems" => {
                i.set_menu_stems($image);
                true
            }
            "menu-store" => {
                i.set_menu_store($image);
                true
            }
            "microphone" => {
                i.set_microphone($image);
                true
            }
            "microphone-stand" => {
                i.set_microphone_stand($image);
                true
            }
            "midi-fx" => {
                i.set_midi_fx($image);
                true
            }
            "mini-player" => {
                i.set_mini_player($image);
                true
            }
            "mixcloud" => {
                i.set_mixcloud($image);
                true
            }
            "mixed-set" => {
                i.set_mixed_set($image);
                true
            }
            "mixer" => {
                i.set_mixer($image);
                true
            }
            "mode-arp" => {
                i.set_mode_arp($image);
                true
            }
            "mode-arp-small" => {
                i.set_mode_arp_small($image);
                true
            }
            "mode-chord" => {
                i.set_mode_chord($image);
                true
            }
            "mode-chord-small" => {
                i.set_mode_chord_small($image);
                true
            }
            "mode-clear" => {
                i.set_mode_clear($image);
                true
            }
            "mode-clear-small" => {
                i.set_mode_clear_small($image);
                true
            }
            "mode-scale" => {
                i.set_mode_scale($image);
                true
            }
            "mode-scale-small" => {
                i.set_mode_scale_small($image);
                true
            }
            "mode-undo" => {
                i.set_mode_undo($image);
                true
            }
            "mode-undo-small" => {
                i.set_mode_undo_small($image);
                true
            }
            "next" => {
                i.set_next($image);
                true
            }
            "on-air" => {
                i.set_on_air($image);
                true
            }
            "onelibrary" => {
                i.set_onelibrary($image);
                true
            }
            "open-window" => {
                i.set_open_window($image);
                true
            }
            "open-window-bold" => {
                i.set_open_window_bold($image);
                true
            }
            "opendj" => {
                i.set_opendj($image);
                true
            }
            "opendj-logo" => {
                i.set_opendj_logo($image);
                true
            }
            "opendj-logo-light" => {
                i.set_opendj_logo_light($image);
                true
            }
            "opendj-mark" => {
                i.set_opendj_mark($image);
                true
            }
            "padlock-shackle" => {
                i.set_padlock_shackle($image);
                true
            }
            "page-appearance" => {
                i.set_page_appearance($image);
                true
            }
            "page-audio" => {
                i.set_page_audio($image);
                true
            }
            "page-controllers" => {
                i.set_page_controllers($image);
                true
            }
            "page-decks" => {
                i.set_page_decks($image);
                true
            }
            "page-help" => {
                i.set_page_help($image);
                true
            }
            "page-instruments" => {
                i.set_page_instruments($image);
                true
            }
            "page-library" => {
                i.set_page_library($image);
                true
            }
            "page-mixer" => {
                i.set_page_mixer($image);
                true
            }
            "page-sources" => {
                i.set_page_sources($image);
                true
            }
            "pause" => {
                i.set_pause($image);
                true
            }
            "pause-thin" => {
                i.set_pause_thin($image);
                true
            }
            "paused" => {
                i.set_paused($image);
                true
            }
            "pencil" => {
                i.set_pencil($image);
                true
            }
            "phase-pointer" => {
                i.set_phase_pointer($image);
                true
            }
            "phone" => {
                i.set_phone($image);
                true
            }
            "picture" => {
                i.set_picture($image);
                true
            }
            "play" => {
                i.set_play($image);
                true
            }
            "play-mini" => {
                i.set_play_mini($image);
                true
            }
            "play-tiny" => {
                i.set_play_tiny($image);
                true
            }
            "playlist" => {
                i.set_playlist($image);
                true
            }
            "plugins" => {
                i.set_plugins($image);
                true
            }
            "plus" => {
                i.set_plus($image);
                true
            }
            "plus-medium" => {
                i.set_plus_medium($image);
                true
            }
            "power" => {
                i.set_power($image);
                true
            }
            "preview-pause" => {
                i.set_preview_pause($image);
                true
            }
            "preview-play" => {
                i.set_preview_play($image);
                true
            }
            "previous" => {
                i.set_previous($image);
                true
            }
            "queue" => {
                i.set_queue($image);
                true
            }
            "rail-albums" => {
                i.set_rail_albums($image);
                true
            }
            "rail-files" => {
                i.set_rail_files($image);
                true
            }
            "rail-health" => {
                i.set_rail_health($image);
                true
            }
            "rail-instruments" => {
                i.set_rail_instruments($image);
                true
            }
            "rail-recordings" => {
                i.set_rail_recordings($image);
                true
            }
            "recent" => {
                i.set_recent($image);
                true
            }
            "refresh" => {
                i.set_refresh($image);
                true
            }
            "release" => {
                i.set_release($image);
                true
            }
            "remix-deck" => {
                i.set_remix_deck($image);
                true
            }
            "rescan" => {
                i.set_rescan($image);
                true
            }
            "reset" => {
                i.set_reset($image);
                true
            }
            "reset-small" => {
                i.set_reset_small($image);
                true
            }
            "resize-grip" => {
                i.set_resize_grip($image);
                true
            }
            "resize-grip-small" => {
                i.set_resize_grip_small($image);
                true
            }
            "result-album" => {
                i.set_result_album($image);
                true
            }
            "result-playlist" => {
                i.set_result_playlist($image);
                true
            }
            "result-search" => {
                i.set_result_search($image);
                true
            }
            "search" => {
                i.set_search($image);
                true
            }
            "search-large" => {
                i.set_search_large($image);
                true
            }
            "search-small" => {
                i.set_search_small($image);
                true
            }
            "settings" => {
                i.set_settings($image);
                true
            }
            "share" => {
                i.set_share($image);
                true
            }
            "side-panel" => {
                i.set_side_panel($image);
                true
            }
            "sleep" => {
                i.set_sleep($image);
                true
            }
            "sleep-fill" => {
                i.set_sleep_fill($image);
                true
            }
            "smart-cues" => {
                i.set_smart_cues($image);
                true
            }
            "speaker" => {
                i.set_speaker($image);
                true
            }
            "speaker-loud" => {
                i.set_speaker_loud($image);
                true
            }
            "speaker-quiet" => {
                i.set_speaker_quiet($image);
                true
            }
            "star" => {
                i.set_star($image);
                true
            }
            "star-filled" => {
                i.set_star_filled($image);
                true
            }
            "stems-lines" => {
                i.set_stems_lines($image);
                true
            }
            "step-back" => {
                i.set_step_back($image);
                true
            }
            "step-forward" => {
                i.set_step_forward($image);
                true
            }
            "step-left" => {
                i.set_step_left($image);
                true
            }
            "step-right" => {
                i.set_step_right($image);
                true
            }
            "stream-lock" => {
                i.set_stream_lock($image);
                true
            }
            "strike" => {
                i.set_strike($image);
                true
            }
            "synth-keys" => {
                i.set_synth_keys($image);
                true
            }
            "task-cancel" => {
                i.set_task_cancel($image);
                true
            }
            "task-pause" => {
                i.set_task_pause($image);
                true
            }
            "task-resume" => {
                i.set_task_resume($image);
                true
            }
            "tempo-down" => {
                i.set_tempo_down($image);
                true
            }
            "tempo-up" => {
                i.set_tempo_up($image);
                true
            }
            "tick" => {
                i.set_tick($image);
                true
            }
            "tick-played" => {
                i.set_tick_played($image);
                true
            }
            "tick-step" => {
                i.set_tick_step($image);
                true
            }
            "tip-arrow-left" => {
                i.set_tip_arrow_left($image);
                true
            }
            "tip-arrow-right" => {
                i.set_tip_arrow_right($image);
                true
            }
            "triangle-left" => {
                i.set_triangle_left($image);
                true
            }
            "triangle-right" => {
                i.set_triangle_right($image);
                true
            }
            "up-down" => {
                i.set_up_down($image);
                true
            }
            "view-covers" => {
                i.set_view_covers($image);
                true
            }
            "view-knobs" => {
                i.set_view_knobs($image);
                true
            }
            "view-list" => {
                i.set_view_list($image);
                true
            }
            "view-notes" => {
                i.set_view_notes($image);
                true
            }
            "view-wave" => {
                i.set_view_wave($image);
                true
            }
            "wave-high" => {
                i.set_wave_high($image);
                true
            }
            "wave-low" => {
                i.set_wave_low($image);
                true
            }
            "wave-mid" => {
                i.set_wave_mid($image);
                true
            }
            "wave-stem-1" => {
                i.set_wave_stem_1($image);
                true
            }
            "wave-stem-2" => {
                i.set_wave_stem_2($image);
                true
            }
            "wave-stem-3" => {
                i.set_wave_stem_3($image);
                true
            }
            "wave-stem-4" => {
                i.set_wave_stem_4($image);
                true
            }
            "waveform" => {
                i.set_waveform($image);
                true
            }
            "xfader-linear" => {
                i.set_xfader_linear($image);
                true
            }
            "xfader-scratch" => {
                i.set_xfader_scratch($image);
                true
            }
            "xfader-smooth" => {
                i.set_xfader_smooth($image);
                true
            }
            _ => false,
        }
    }};
}

/// An icon by name from an `Icons` global.
#[macro_export]
macro_rules! get_icon {
    ($icons:expr, $name:expr) => {{
        let i = &$icons;
        match $name {
            "acapella" => Some(i.get_acapella()),
            "album" => Some(i.get_album()),
            "arrow-down" => Some(i.get_arrow_down()),
            "arrow-left" => Some(i.get_arrow_left()),
            "arrow-right" => Some(i.get_arrow_right()),
            "arrow-up" => Some(i.get_arrow_up()),
            "artist" => Some(i.get_artist()),
            "audio-fx" => Some(i.get_audio_fx()),
            "aux-jack" => Some(i.get_aux_jack()),
            "back" => Some(i.get_back()),
            "browser-expand" => Some(i.get_browser_expand()),
            "browser-shrink" => Some(i.get_browser_shrink()),
            "caret" => Some(i.get_caret()),
            "caret-down" => Some(i.get_caret_down()),
            "check" => Some(i.get_check()),
            "check-small" => Some(i.get_check_small()),
            "chevron-down" => Some(i.get_chevron_down()),
            "chevron-down-flat" => Some(i.get_chevron_down_flat()),
            "chevron-down-large" => Some(i.get_chevron_down_large()),
            "chevron-down-small" => Some(i.get_chevron_down_small()),
            "chevron-down-wide" => Some(i.get_chevron_down_wide()),
            "chevron-left-tall" => Some(i.get_chevron_left_tall()),
            "chevron-right" => Some(i.get_chevron_right()),
            "chevron-right-short" => Some(i.get_chevron_right_short()),
            "chevron-right-small" => Some(i.get_chevron_right_small()),
            "chevron-right-tall" => Some(i.get_chevron_right_tall()),
            "chevron-tiny" => Some(i.get_chevron_tiny()),
            "circle" => Some(i.get_circle()),
            "clock-small" => Some(i.get_clock_small()),
            "close" => Some(i.get_close()),
            "close-large" => Some(i.get_close_large()),
            "close-thin" => Some(i.get_close_thin()),
            "cloud" => Some(i.get_cloud()),
            "cloud-cache" => Some(i.get_cloud_cache()),
            "cloud-cache-filled" => Some(i.get_cloud_cache_filled()),
            "control-button" => Some(i.get_control_button()),
            "control-encoder" => Some(i.get_control_encoder()),
            "control-fader" => Some(i.get_control_fader()),
            "control-jog" => Some(i.get_control_jog()),
            "control-knob" => Some(i.get_control_knob()),
            "control-pad" => Some(i.get_control_pad()),
            "control-switch" => Some(i.get_control_switch()),
            "cue-hold" => Some(i.get_cue_hold()),
            "cue-return" => Some(i.get_cue_return()),
            "deck-play" => Some(i.get_deck_play()),
            "device-headphones" => Some(i.get_device_headphones()),
            "device-line" => Some(i.get_device_line()),
            "device-mic" => Some(i.get_device_mic()),
            "device-pads" => Some(i.get_device_pads()),
            "device-speaker" => Some(i.get_device_speaker()),
            "device-speaker-box" => Some(i.get_device_speaker_box()),
            "device-turntable" => Some(i.get_device_turntable()),
            "disclosure-closed" => Some(i.get_disclosure_closed()),
            "disclosure-open" => Some(i.get_disclosure_open()),
            "download" => Some(i.get_download()),
            "drum-chord" => Some(i.get_drum_chord()),
            "drum-clap" => Some(i.get_drum_clap()),
            "drum-closed-hat" => Some(i.get_drum_closed_hat()),
            "drum-cowbell" => Some(i.get_drum_cowbell()),
            "drum-crash" => Some(i.get_drum_crash()),
            "drum-kick" => Some(i.get_drum_kick()),
            "drum-open-hat" => Some(i.get_drum_open_hat()),
            "drum-ride" => Some(i.get_drum_ride()),
            "drum-rim" => Some(i.get_drum_rim()),
            "drum-shaker" => Some(i.get_drum_shaker()),
            "drum-snare" => Some(i.get_drum_snare()),
            "drum-tom" => Some(i.get_drum_tom()),
            "drums" => Some(i.get_drums()),
            "eject" => Some(i.get_eject()),
            "eject-outline" => Some(i.get_eject_outline()),
            "expand-down" => Some(i.get_expand_down()),
            "expand-right" => Some(i.get_expand_right()),
            "favorites" => Some(i.get_favorites()),
            "filter" => Some(i.get_filter()),
            "folder" => Some(i.get_folder()),
            "folder-filled" => Some(i.get_folder_filled()),
            "full-screen" => Some(i.get_full_screen()),
            "full-screen-exit" => Some(i.get_full_screen_exit()),
            "fx-beat" => Some(i.get_fx_beat()),
            "fx-delay" => Some(i.get_fx_delay()),
            "fx-distortion" => Some(i.get_fx_distortion()),
            "fx-dynamics" => Some(i.get_fx_dynamics()),
            "fx-filter" => Some(i.get_fx_filter()),
            "fx-modulation" => Some(i.get_fx_modulation()),
            "fx-other" => Some(i.get_fx_other()),
            "fx-reverb" => Some(i.get_fx_reverb()),
            "go" => Some(i.get_go()),
            "grid-edit" => Some(i.get_grid_edit()),
            "grid-pencil" => Some(i.get_grid_pencil()),
            "groove-box" => Some(i.get_groove_box()),
            "guitar" => Some(i.get_guitar()),
            "half-circle" => Some(i.get_half_circle()),
            "headphones" => Some(i.get_headphones()),
            "heart" => Some(i.get_heart()),
            "heart-filled" => Some(i.get_heart_filled()),
            "home" => Some(i.get_home()),
            "home-fill" => Some(i.get_home_fill()),
            "instrumental" => Some(i.get_instrumental()),
            "instruments" => Some(i.get_instruments()),
            "karaoke-mic" => Some(i.get_karaoke_mic()),
            "key-lock-shackle" => Some(i.get_key_lock_shackle()),
            "keyboard" => Some(i.get_keyboard()),
            "knobs-eq" => Some(i.get_knobs_eq()),
            "knobs-sculpt" => Some(i.get_knobs_sculpt()),
            "knobs-stems" => Some(i.get_knobs_stems()),
            "layout-automix" => Some(i.get_layout_automix()),
            "layout-prep-beats" => Some(i.get_layout_prep_beats()),
            "level-arrow" => Some(i.get_level_arrow()),
            "library-all" => Some(i.get_library_all()),
            "list-bolt" => Some(i.get_list_bolt()),
            "list-crate" => Some(i.get_list_crate()),
            "list-flame" => Some(i.get_list_flame()),
            "list-heart" => Some(i.get_list_heart()),
            "list-leaf" => Some(i.get_list_leaf()),
            "list-moon" => Some(i.get_list_moon()),
            "list-star" => Some(i.get_list_star()),
            "list-sun" => Some(i.get_list_sun()),
            "lists-panel" => Some(i.get_lists_panel()),
            "looper" => Some(i.get_looper()),
            "love" => Some(i.get_love()),
            "love-fill" => Some(i.get_love_fill()),
            "map-button" => Some(i.get_map_button()),
            "map-fader" => Some(i.get_map_fader()),
            "map-jog" => Some(i.get_map_jog()),
            "map-knob" => Some(i.get_map_knob()),
            "menu" => Some(i.get_menu()),
            "menu-album" => Some(i.get_menu_album()),
            "menu-analyze" => Some(i.get_menu_analyze()),
            "menu-artist" => Some(i.get_menu_artist()),
            "menu-automix" => Some(i.get_menu_automix()),
            "menu-back" => Some(i.get_menu_back()),
            "menu-chevron" => Some(i.get_menu_chevron()),
            "menu-crate" => Some(i.get_menu_crate()),
            "menu-deck" => Some(i.get_menu_deck()),
            "menu-download" => Some(i.get_menu_download()),
            "menu-fix" => Some(i.get_menu_fix()),
            "menu-folder" => Some(i.get_menu_folder()),
            "menu-forward" => Some(i.get_menu_forward()),
            "menu-hide" => Some(i.get_menu_hide()),
            "menu-info" => Some(i.get_menu_info()),
            "menu-link" => Some(i.get_menu_link()),
            "menu-list" => Some(i.get_menu_list()),
            "menu-minus" => Some(i.get_menu_minus()),
            "menu-play" => Some(i.get_menu_play()),
            "menu-plus" => Some(i.get_menu_plus()),
            "menu-quarantine" => Some(i.get_menu_quarantine()),
            "menu-search" => Some(i.get_menu_search()),
            "menu-stems" => Some(i.get_menu_stems()),
            "menu-store" => Some(i.get_menu_store()),
            "microphone" => Some(i.get_microphone()),
            "microphone-stand" => Some(i.get_microphone_stand()),
            "midi-fx" => Some(i.get_midi_fx()),
            "mini-player" => Some(i.get_mini_player()),
            "mixcloud" => Some(i.get_mixcloud()),
            "mixed-set" => Some(i.get_mixed_set()),
            "mixer" => Some(i.get_mixer()),
            "mode-arp" => Some(i.get_mode_arp()),
            "mode-arp-small" => Some(i.get_mode_arp_small()),
            "mode-chord" => Some(i.get_mode_chord()),
            "mode-chord-small" => Some(i.get_mode_chord_small()),
            "mode-clear" => Some(i.get_mode_clear()),
            "mode-clear-small" => Some(i.get_mode_clear_small()),
            "mode-scale" => Some(i.get_mode_scale()),
            "mode-scale-small" => Some(i.get_mode_scale_small()),
            "mode-undo" => Some(i.get_mode_undo()),
            "mode-undo-small" => Some(i.get_mode_undo_small()),
            "next" => Some(i.get_next()),
            "on-air" => Some(i.get_on_air()),
            "onelibrary" => Some(i.get_onelibrary()),
            "open-window" => Some(i.get_open_window()),
            "open-window-bold" => Some(i.get_open_window_bold()),
            "opendj" => Some(i.get_opendj()),
            "opendj-logo" => Some(i.get_opendj_logo()),
            "opendj-logo-light" => Some(i.get_opendj_logo_light()),
            "opendj-mark" => Some(i.get_opendj_mark()),
            "padlock-shackle" => Some(i.get_padlock_shackle()),
            "page-appearance" => Some(i.get_page_appearance()),
            "page-audio" => Some(i.get_page_audio()),
            "page-controllers" => Some(i.get_page_controllers()),
            "page-decks" => Some(i.get_page_decks()),
            "page-help" => Some(i.get_page_help()),
            "page-instruments" => Some(i.get_page_instruments()),
            "page-library" => Some(i.get_page_library()),
            "page-mixer" => Some(i.get_page_mixer()),
            "page-sources" => Some(i.get_page_sources()),
            "pause" => Some(i.get_pause()),
            "pause-thin" => Some(i.get_pause_thin()),
            "paused" => Some(i.get_paused()),
            "pencil" => Some(i.get_pencil()),
            "phase-pointer" => Some(i.get_phase_pointer()),
            "phone" => Some(i.get_phone()),
            "picture" => Some(i.get_picture()),
            "play" => Some(i.get_play()),
            "play-mini" => Some(i.get_play_mini()),
            "play-tiny" => Some(i.get_play_tiny()),
            "playlist" => Some(i.get_playlist()),
            "plugins" => Some(i.get_plugins()),
            "plus" => Some(i.get_plus()),
            "plus-medium" => Some(i.get_plus_medium()),
            "power" => Some(i.get_power()),
            "preview-pause" => Some(i.get_preview_pause()),
            "preview-play" => Some(i.get_preview_play()),
            "previous" => Some(i.get_previous()),
            "queue" => Some(i.get_queue()),
            "rail-albums" => Some(i.get_rail_albums()),
            "rail-files" => Some(i.get_rail_files()),
            "rail-health" => Some(i.get_rail_health()),
            "rail-instruments" => Some(i.get_rail_instruments()),
            "rail-recordings" => Some(i.get_rail_recordings()),
            "recent" => Some(i.get_recent()),
            "refresh" => Some(i.get_refresh()),
            "release" => Some(i.get_release()),
            "remix-deck" => Some(i.get_remix_deck()),
            "rescan" => Some(i.get_rescan()),
            "reset" => Some(i.get_reset()),
            "reset-small" => Some(i.get_reset_small()),
            "resize-grip" => Some(i.get_resize_grip()),
            "resize-grip-small" => Some(i.get_resize_grip_small()),
            "result-album" => Some(i.get_result_album()),
            "result-playlist" => Some(i.get_result_playlist()),
            "result-search" => Some(i.get_result_search()),
            "search" => Some(i.get_search()),
            "search-large" => Some(i.get_search_large()),
            "search-small" => Some(i.get_search_small()),
            "settings" => Some(i.get_settings()),
            "share" => Some(i.get_share()),
            "side-panel" => Some(i.get_side_panel()),
            "sleep" => Some(i.get_sleep()),
            "sleep-fill" => Some(i.get_sleep_fill()),
            "smart-cues" => Some(i.get_smart_cues()),
            "speaker" => Some(i.get_speaker()),
            "speaker-loud" => Some(i.get_speaker_loud()),
            "speaker-quiet" => Some(i.get_speaker_quiet()),
            "star" => Some(i.get_star()),
            "star-filled" => Some(i.get_star_filled()),
            "stems-lines" => Some(i.get_stems_lines()),
            "step-back" => Some(i.get_step_back()),
            "step-forward" => Some(i.get_step_forward()),
            "step-left" => Some(i.get_step_left()),
            "step-right" => Some(i.get_step_right()),
            "stream-lock" => Some(i.get_stream_lock()),
            "strike" => Some(i.get_strike()),
            "synth-keys" => Some(i.get_synth_keys()),
            "task-cancel" => Some(i.get_task_cancel()),
            "task-pause" => Some(i.get_task_pause()),
            "task-resume" => Some(i.get_task_resume()),
            "tempo-down" => Some(i.get_tempo_down()),
            "tempo-up" => Some(i.get_tempo_up()),
            "tick" => Some(i.get_tick()),
            "tick-played" => Some(i.get_tick_played()),
            "tick-step" => Some(i.get_tick_step()),
            "tip-arrow-left" => Some(i.get_tip_arrow_left()),
            "tip-arrow-right" => Some(i.get_tip_arrow_right()),
            "triangle-left" => Some(i.get_triangle_left()),
            "triangle-right" => Some(i.get_triangle_right()),
            "up-down" => Some(i.get_up_down()),
            "view-covers" => Some(i.get_view_covers()),
            "view-knobs" => Some(i.get_view_knobs()),
            "view-list" => Some(i.get_view_list()),
            "view-notes" => Some(i.get_view_notes()),
            "view-wave" => Some(i.get_view_wave()),
            "wave-high" => Some(i.get_wave_high()),
            "wave-low" => Some(i.get_wave_low()),
            "wave-mid" => Some(i.get_wave_mid()),
            "wave-stem-1" => Some(i.get_wave_stem_1()),
            "wave-stem-2" => Some(i.get_wave_stem_2()),
            "wave-stem-3" => Some(i.get_wave_stem_3()),
            "wave-stem-4" => Some(i.get_wave_stem_4()),
            "waveform" => Some(i.get_waveform()),
            "xfader-linear" => Some(i.get_xfader_linear()),
            "xfader-scratch" => Some(i.get_xfader_scratch()),
            "xfader-smooth" => Some(i.get_xfader_smooth()),
            _ => None,
        }
    }};
}
