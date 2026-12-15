//! Settings › Audio and Mixer: sample rate, buffer, inputs and outputs,
//! the mixer's general rows, and audio health.

use super::*;

impl Prefs {
    pub(super) fn mixer_general(&self) -> Vec<PrefItem> {
        let target = settings::number("auto_gain_target", DEFAULT_AUTO_GAIN_TARGET);
        let targets: Vec<String> = AUTO_GAIN_TARGETS
            .iter()
            .map(|&t| {
                let note = match t {
                    t if t == DEFAULT_AUTO_GAIN_TARGET => " (default)",
                    -8.0 => " · club master",
                    -23.0 => " · broadcast",
                    _ => "",
                };
                format!("{t} LUFS{note}")
            })
            .collect();
        let mut items = vec![
            item("", HEADING, "Gain", ""),
            switch(
                "auto_gain",
                "Auto gain",
                "Levels every track to the same loudness, measured when it is analysed. The gain knob still trims on top.",
                settings::flag("auto_gain", true),
            ),
            PrefItem {
                choices: strings(&targets),
                chosen: AUTO_GAIN_TARGETS
                    .iter()
                    .position(|&t| (t - target).abs() < 1e-6)
                    .unwrap_or(3) as i32,
                ..item(
                    "auto_gain_target",
                    MENU,
                    "Auto gain level",
                    "Louder levels leave less headroom before the master limiter.",
                )
            },
        ];
        items.extend([
            item("", HEADING, "Crossfader", ""),
            switch(
                "xfader_enabled",
                "Use crossfader",
                "Off: the crossfader does nothing and every deck plays through. Right-click the crossfader to switch it too.",
                settings::flag("xfader_enabled", true),
            ),
            PrefItem {
                choices: strings(&["Smooth", "Linear", "Scratch"]),
                chosen: settings::number("xfader_shape", 0.0) as i32,
                action: "pics:xfader".into(),
                ..item(
                    "xfader_shape",
                    SEGMENTED,
                    "Crossfader curve",
                    "Smooth for blends; Scratch cuts in sharply at the ends.",
                )
            },
        ]);
        // Only the Scratch curve has a cut-in.
        if settings::number("xfader_shape", 0.0) as i32 == 2 {
            let cut_in = xfader_cut_in();
            items.push(PrefItem {
                choices: strings(&["0.5%", "1%", "2%", "5%"]),
                chosen: XFADER_CUT_INS
                    .iter()
                    .position(|&c| (c - cut_in).abs() < 1e-6)
                    .unwrap_or(2) as i32,
                ..item(
                    "xfader_cut_in",
                    SEGMENTED,
                    "Cut-in",
                    "How far from the end the crossfader opens a side fully, as a share of \
                     its travel. 2% is under a millimetre on most controllers.",
                )
            });
        }
        items.extend([
            switch(
                "xfader_reverse",
                "Reverse crossfader",
                "Hamster style: the left side plays the right deck.",
                settings::flag("xfader_reverse", false),
            ),
            switch(
                "head_split",
                "Split cue",
                "Cue in the left ear and master in the right, both in mono.",
                settings::flag("head_split", false),
            ),
            item("", HEADING, "MIC", ""),
            PrefItem {
                choices: strings(&["Off", "Auto", "Manual"]),
                chosen: settings::number("talkover_ducking", DUCK_AUTO) as i32,
                ..item(
                    "talkover_ducking",
                    SEGMENTED,
                    "Talkover ducking",
                    "Auto turns the music down while you talk into the mic; \
                     Manual whenever the mic is on.",
                )
            },
            {
                let strength = settings::number("duck_strength", DEFAULT_DUCK_STRENGTH);
                let names: Vec<String> = DUCK_DB.iter().map(|d| format!("-{d} dB")).collect();
                PrefItem {
                    choices: strings(&names),
                    chosen: DUCK_DB
                        .iter()
                        .position(|&d| (duck_strength(d) - strength).abs() < 1e-3)
                        .unwrap_or(1) as i32,
                    ..item(
                        "duck_strength",
                        MENU,
                        "Ducking depth",
                        "How far the music goes down under the mic.",
                    )
                }
            },
        ]);
        items
    }

    pub(super) fn running_rate(&self) -> f64 {
        self.registry
            .get("[App]", "samplerate")
            .map_or(44_100.0, |c| c.get())
    }

    pub(super) fn sample_rate_item(&self) -> PrefItem {
        let running = self.running_rate();
        let chosen = settings::audio_setup().sample_rate;
        let mut names = vec!["Device default".to_string()];
        names.extend(
            SAMPLE_RATES
                .iter()
                .map(|&r| format!("{} kHz", r as f64 / 1000.0)),
        );
        let detail = match chosen {
            Some(r) if r as f64 != running => format!(
                "Runs at {} kHz now; {} kHz from the next start, if the device plays it.",
                running / 1000.0,
                r as f64 / 1000.0
            ),
            _ => format!(
                "Runs at {} kHz now. A change applies the next time openDJ starts.",
                running / 1000.0
            ),
        };
        PrefItem {
            choices: strings(&names),
            chosen: chosen
                .and_then(|r| SAMPLE_RATES.iter().position(|&x| x == r))
                .map_or(0, |i| i + 1) as i32,
            ..item("sample_rate", MENU, "Sample rate", &detail)
        }
    }

    /// The auxiliary rows after the first that the inputs table shows: those
    /// set up, and those + added.
    pub(super) fn extra_aux_rows(&self, setup: &AudioSetup) -> usize {
        let set_up = InputRole::AUXILIARIES
            .iter()
            .rposition(|role| setup.inputs.iter().any(|r| r.role == *role))
            .unwrap_or(0);
        set_up.max(self.aux_added).min(MAX_EXTRA_AUX)
    }

    /// The inputs table: fills its rows (see InputsTable in mixer.slint)
    /// and returns the settings row that shows it. The microphone and the
    /// first auxiliary input are always there; + adds up to seven more.
    pub(super) fn inputs_item(&mut self) -> PrefItem {
        let setup = settings::audio_setup();
        let status = (self.inputs.status)();
        let devices = input_devices();
        let extra = self.extra_aux_rows(&setup);
        let roles = &InputRole::ALL[..2 + extra];
        self.input_menus.clear();
        let mut rows = Vec::new();
        for (n, &role) in roles.iter().enumerate() {
            let saved = setup.inputs.iter().find(|r| r.role == role);
            // "None", then each input device.
            let mut names = vec![String::new()];
            let mut shown = vec!["None".to_string()];
            for d in devices.iter().filter(|d| d.channels >= 1) {
                names.push(d.name.clone());
                shown.push(d.name.clone());
            }
            let mut device = 0;
            // The saved device isn't plugged in: its menu already says
            // "(not connected)", so the row shows no status beside it.
            let mut missing = false;
            // Each choice's first channel and whether it is mono: the
            // microphone takes one channel; an auxiliary input a pair, or
            // one.
            let mut starts: Vec<(u16, bool)> = Vec::new();
            if let Some(r) = saved {
                match devices.iter().find(|d| d.name == r.device) {
                    Some(d) => {
                        device = names.iter().position(|n| *n == r.device).unwrap_or(0);
                        starts = channel_choices(role, d.channels);
                    }
                    None => {
                        let name = if r.device.is_empty() {
                            "System default"
                        } else {
                            &r.device
                        };
                        names.push(r.device.clone());
                        // A Mixer channel playing the Mixer deck's Groove
                        // Box: no interface to connect.
                        if r.device == opendj_engine::inputs::GROOVE_BOX {
                            shown.push(name.to_string());
                        } else {
                            shown.push(format!("{name} (not connected)"));
                            missing = true;
                        }
                        device = names.len() - 1;
                        starts = vec![(r.channel, r.mono)];
                    }
                }
            }
            let channel = saved
                .and_then(|r| {
                    starts
                        .iter()
                        .position(|&(c, mono)| c == r.channel && mono == (r.channels() == 1))
                })
                .unwrap_or(0);
            let channels: Vec<String> = if starts.is_empty() {
                vec!["–".to_string()]
            } else {
                starts
                    .iter()
                    .map(|&(c, mono)| {
                        if mono && role.can_be_stereo() {
                            format!("{} · mono", channel_names(c, 1))
                        } else {
                            channel_names(c, if mono { 1 } else { 2 })
                        }
                    })
                    .collect()
            };
            let state = status.get(role.index()).cloned().unwrap_or_default();
            self.input_menus.push((role, names, starts));
            // An auxiliary input's own name, as on its Mixer strip.
            let own = role
                .aux_number()
                .and_then(|a| settings::mixer_names().get(a - 1).cloned())
                .filter(|name| !name.is_empty());
            rows.push(InputRow {
                name: match n {
                    0 => "Microphone".to_string(),
                    _ if own.is_some() => own.unwrap_or_default(),
                    _ if extra == 0 => "Auxiliary".to_string(),
                    _ => format!("Auxiliary {n}"),
                }
                .into(),
                devices: strings(&shown),
                device: device as i32,
                channels: strings(&channels),
                channel: channel as i32,
                ok: !state.contains("can't") && !state.contains("not "),
                status: if saved.is_some() && !missing {
                    state
                } else {
                    String::new()
                }
                .into(),
                removable: n >= 2,
            });
        }
        if let Some(app) = self.app.upgrade() {
            let g = app.global::<InputSettings>();
            g.set_rows(ModelRc::new(VecModel::from(rows)));
            g.set_can_add(extra < MAX_EXTRA_AUX);
        }
        item("inputs_table", INPUTS_TABLE, "", "")
    }

    /// An input's device (`device`) or channels (`channel`) picked in the
    /// inputs table, by their place in its menus.
    pub(super) fn input_picked(
        &mut self,
        row: usize,
        device: Option<usize>,
        channel: Option<usize>,
    ) {
        let Some((role, names, starts)) = self.input_menus.get(row) else {
            return;
        };
        let role = *role;
        let mut setup = settings::audio_setup();
        let old = setup.inputs.iter().find(|r| r.role == role).cloned();
        let route = match (device, channel) {
            (Some(0), _) => None,
            (Some(d), _) => names.get(d).map(|name| {
                // A one-channel device can only be mono.
                let width = input_devices()
                    .iter()
                    .find(|x| x.name == *name)
                    .map_or(2, |x| x.channels);
                InputRoute {
                    role,
                    device: name.clone(),
                    channel: 0,
                    mono: width < 2,
                }
            }),
            (None, Some(c)) => match (old, starts.get(c)) {
                (Some(r), Some(&(channel, mono))) => Some(InputRoute { channel, mono, ..r }),
                (old, _) => old,
            },
            (None, None) => return,
        };
        setup.inputs.retain(|r| r.role != role);
        setup.inputs.extend(route);
        settings::set_audio_setup(&setup);
        (self.inputs.changed)();
        self.refresh();
    }

    /// + under the inputs table: one more auxiliary row, up to eight.
    pub(super) fn input_added(&mut self) {
        let setup = settings::audio_setup();
        self.aux_added = (self.extra_aux_rows(&setup) + 1).min(MAX_EXTRA_AUX);
        self.refresh();
    }

    /// × on an auxiliary row after the first: forgets that input. The ones
    /// after it move up, so they keep their order without a gap.
    pub(super) fn input_removed(&mut self, row: usize) {
        let Some(&(role, ..)) = self.input_menus.get(row) else {
            return;
        };
        if !role.aux_number().is_some_and(|n| n >= 2) {
            return;
        }
        let mut setup = settings::audio_setup();
        let extra = self.extra_aux_rows(&setup);
        remove_aux(&mut setup, role);
        self.aux_added = extra.saturating_sub(1);
        settings::set_audio_setup(&setup);
        (self.inputs.changed)();
        self.refresh();
    }

    pub(super) fn buffer_item(&self) -> PrefItem {
        let running = self.running_rate();
        let mut names = vec!["Device default".to_string()];
        names.extend(
            BUFFER_SIZES
                .iter()
                .map(|&n| format!("{n} samples · {:.1} ms", n as f64 / running * 1000.0)),
        );
        let chosen = settings::audio_setup().buffer_frames;
        PrefItem {
            choices: strings(&names),
            chosen: chosen
                .and_then(|n| BUFFER_SIZES.iter().position(|&x| x == n))
                .map_or(0, |i| i + 1) as i32,
            ..item(
                "buffer_frames",
                MENU,
                "Buffer size",
                &format!(
                    "Smaller reacts faster to the controls; larger is safer from dropouts \
                     on a busy computer. {}",
                    self.audio_health()
                ),
            )
        }
    }

    /// Refresh devices, under the outputs. On Windows it loads each ASIO
    /// driver in turn, which stops a Windows Audio stream on the same
    /// interface for a moment, so while a deck plays it asks first.
    pub(super) fn refresh_devices_item(&self) -> PrefItem {
        let (action, detail) = if opendj_engine::devices_scanning() {
            ("Refresh", "Looking for audio devices…")
        } else if self.refresh_pending {
            (
                "Refresh anyway",
                "A deck is playing, and loading ASIO drivers can stop the sound. Press again.",
            )
        } else if cfg!(windows) {
            (
                "Refresh",
                "Finds devices plugged in later. Loading ASIO drivers can stop the sound.",
            )
        } else {
            ("Refresh", "Finds devices plugged in after openDJ started.")
        };
        PrefItem {
            action: action.into(),
            ..item("audio_devices_refresh", BUTTON, "Refresh devices", detail)
        }
    }

    /// Whether any deck is playing.
    pub(super) fn decks_playing(&self) -> bool {
        (0..NUM_DECKS)
            .filter_map(|d| self.registry.get(&deck_group(d), "play"))
            .any(|c| c.get() > 0.5)
    }

    /// How the audio keeps up, from the engine's `[App],audio_latency_*`
    /// controls: the share of each buffer it takes and the dropouts so far.
    pub(super) fn audio_health(&self) -> String {
        let get = |k: &str| self.registry.get("[App]", k).map_or(0.0, |c| c.get());
        let dropouts = get("audio_latency_overload_count") as u64;
        format!(
            "Audio load {:.0}% now, {:.0}% at most; {}.",
            get("audio_latency_usage"),
            get("audio_latency_peak"),
            match dropouts {
                0 => "no dropouts".to_string(),
                1 => "1 dropout".to_string(),
                n => format!("{n} dropouts"),
            }
        )
    }
}
