//! A controller with its own sound card (DDJ-FLX4, XDJ-RX3, ...): the first
//! time it connects, openDJ asks once whether to play through it, with the
//! master on channels 1 & 2 and the headphones on 3 & 4. Not when its card
//! is already the master's, and never while a deck plays. The answer, yes
//! or not now, is kept by controller name, so each is asked only once.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::time::{Duration, Instant};

use opendj_control::ControlRegistry;
use opendj_engine::{AudioEngine, AudioSetup, OutputDevice, Role, Route, NUM_DECKS};
use serde_json::{json, Value};
use slint::ComponentHandle;

use crate::{settings, AppWindow};

/// Settings key: the controllers already asked about, by name.
const ASKED: &str = "controller_audio_asked";

/// How long after a controller connects its sound card is looked for: the
/// system can list the audio device a few seconds after the MIDI port.
const LOOK_FOR: Duration = Duration::from_secs(15);

/// A MIDI port's device name: ALSA ports read "DDJ-FLX4:DDJ-FLX4 MIDI 1
/// 24:0", Windows ones can end in a number ("XDJ-RX3 1").
pub(crate) fn controller_name(port: &str) -> String {
    let mut name = port.split(':').next().unwrap_or(port).trim();
    if let Some(inner) = name
        .strip_prefix("MIDIIN2 (")
        .and_then(|n| n.strip_suffix(')'))
    {
        name = inner;
    }
    // A port number after a space, not the model's own digits ("XDJ-RX3").
    if let Some((base, n)) = name.rsplit_once(' ') {
        if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) {
            name = base;
        }
    }
    name.trim().to_string()
}

/// Letters and digits only, lower case: "Pioneer DJ XDJ-RX3" → "pioneerdjxdjrx3".
fn squashed(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// The output device that is controller `name`'s own sound card: one whose
/// name holds the controller's ("XDJ-RX3", "Speakers (DDJ-FLX4)",
/// "ASIO: Pioneer XDJ-RX3 ASIO"), with at least two channels; the one with
/// the most channels when there are several (ASIO and Windows Audio).
pub(crate) fn sound_card<'a>(name: &str, devices: &'a [OutputDevice]) -> Option<&'a OutputDevice> {
    let key = squashed(name);
    // Too short to tell devices apart ("DJ", "S2").
    if key.len() < 4 {
        return None;
    }
    devices
        .iter()
        .filter(|d| d.channels >= 2 && squashed(&d.name).contains(&key))
        .max_by_key(|d| d.channels)
}

/// `setup` playing through `card`: the master on its channels 1 & 2 and,
/// when it has four or more, the headphones on 3 & 4. Other outputs stay.
pub(crate) fn play_through(setup: &mut AudioSetup, card: &OutputDevice) {
    let mut set = |role: Role, pair: u16| {
        let route = Route {
            role,
            device: card.name.clone(),
            pair,
        };
        match setup.routes.iter_mut().find(|r| r.role == role) {
            Some(r) => *r = route,
            None => setup.routes.push(route),
        }
    };
    set(Role::Master, 0);
    if card.channels >= 4 {
        set(Role::Headphones, 1);
    }
}

/// What the question says.
pub(crate) fn question(name: &str, card: &OutputDevice) -> (String, String) {
    let title = format!("Play through the {name}?");
    let text = if card.channels >= 4 {
        format!(
            "The {name} has its own sound card. Use it for the master (channels 1 & 2) and the \
             headphones (channels 3 & 4)? You can change this in Settings › Audio."
        )
    } else {
        format!(
            "The {name} has its own sound card. Play the master through it? You can change this \
             in Settings › Audio."
        )
    };
    (title, text)
}

fn asked() -> Vec<String> {
    settings::load()[ASKED]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn mark_asked(name: &str) {
    let mut list = asked();
    if !list.iter().any(|n| n == name) {
        list.push(name.to_string());
        settings::set(ASKED, json!(list));
    }
}

struct State {
    /// Controllers seen this run, and when each was first seen.
    seen: Vec<(String, Instant)>,
    /// Looked at and done with this run (asked, or no sound card found).
    done: HashSet<String>,
    /// The question showing: the controller and its sound card.
    open: Option<(String, OutputDevice)>,
}

/// Watches controllers connecting and asks about their sound cards. Keep
/// the returned timer alive.
pub fn install(
    app: &AppWindow,
    engine: Rc<AudioEngine>,
    registry: std::sync::Arc<ControlRegistry>,
    controllers: Rc<opendj_controllers::Controllers>,
) -> slint::Timer {
    let state = Rc::new(RefCell::new(State {
        seen: Vec::new(),
        done: HashSet::new(),
        open: None,
    }));
    let prompt = app.global::<crate::ControllerAudioPrompt>();
    prompt.on_use_it({
        let state = state.clone();
        let weak = app.as_weak();
        let engine = engine.clone();
        move || {
            let Some((name, card)) = state.borrow_mut().open.take() else {
                return;
            };
            mark_asked(&name);
            let mut setup = settings::audio_setup();
            play_through(&mut setup, &card);
            settings::set_audio_setup(&setup);
            engine.set_outputs(&setup);
            if let Some(app) = weak.upgrade() {
                app.global::<crate::ControllerAudioPrompt>().set_open(false);
                app.global::<crate::AudioSettings>().invoke_refresh();
            }
        }
    });
    prompt.on_not_now({
        let state = state.clone();
        let weak = app.as_weak();
        move || {
            if let Some((name, _)) = state.borrow_mut().open.take() {
                mark_asked(&name);
            }
            if let Some(app) = weak.upgrade() {
                app.global::<crate::ControllerAudioPrompt>().set_open(false);
            }
        }
    });
    let plays: Vec<_> = (1..=NUM_DECKS)
        .filter_map(|d| registry.get(&format!("[Channel{d}]"), "play"))
        .collect();
    let timer = slint::Timer::default();
    let weak = app.as_weak();
    timer.start(
        slint::TimerMode::Repeated,
        Duration::from_secs(2),
        move || {
            let Some(app) = weak.upgrade() else {
                return;
            };
            let mut s = state.borrow_mut();
            if s.open.is_some() {
                return;
            }
            let now = Instant::now();
            let mut fresh = false;
            for c in controllers.connected() {
                let name = controller_name(&c.port);
                if name.is_empty()
                    || s.done.contains(&name)
                    || s.seen.iter().any(|(n, _)| *n == name)
                {
                    continue;
                }
                if asked().contains(&name) {
                    s.done.insert(name);
                    continue;
                }
                s.seen.push((name, now));
                fresh = true;
            }
            if fresh {
                // Its audio device may be newer than the last look.
                opendj_engine::rescan_devices(opendj_engine::DeviceScan::System);
            }
            // Gave up looking: no sound card of its own.
            let stale: Vec<String> = s
                .seen
                .iter()
                .filter(|(_, at)| now.duration_since(*at) > LOOK_FOR)
                .map(|(n, _)| n.clone())
                .collect();
            for n in stale {
                s.seen.retain(|(x, _)| *x != n);
                s.done.insert(n);
            }
            // Never in the middle of a mix.
            if plays.iter().any(|p| p.get_bool()) {
                return;
            }
            let devices = opendj_engine::output_devices();
            let master = settings::audio_setup()
                .routes
                .iter()
                .find(|r| r.role == Role::Master)
                .map(|r| r.device.clone())
                .unwrap_or_default();
            let found = s.seen.iter().find_map(|(name, _)| {
                sound_card(name, &devices).map(|card| (name.clone(), card.clone()))
            });
            let Some((name, card)) = found else {
                return;
            };
            s.seen.retain(|(n, _)| *n != name);
            s.done.insert(name.clone());
            if card.name == master {
                // Already playing through it: nothing to ask, ever.
                mark_asked(&name);
                return;
            }
            let (title, text) = question(&name, &card);
            let p = app.global::<crate::ControllerAudioPrompt>();
            p.set_title(title.into());
            p.set_text(text.into());
            p.set_open(true);
            s.open = Some((name, card));
        },
    );
    timer
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dev(name: &str, channels: u16) -> OutputDevice {
        OutputDevice {
            name: name.to_string(),
            channels,
        }
    }

    #[test]
    fn controller_names_from_ports() {
        assert_eq!(controller_name("XDJ-RX3"), "XDJ-RX3");
        assert_eq!(controller_name("DDJ-FLX4:DDJ-FLX4 MIDI 1 24:0"), "DDJ-FLX4");
        assert_eq!(controller_name("XDJ-RX3 1"), "XDJ-RX3");
        assert_eq!(controller_name("MIDIIN2 (DDJ-FLX4)"), "DDJ-FLX4");
    }

    #[test]
    fn finds_the_controllers_own_sound_card() {
        let devices = [
            dev("MacBook Pro Speakers", 2),
            dev("Speakers (XDJ-RX3)", 4),
            dev("ASIO: Pioneer XDJ-RX3 ASIO", 8),
            dev("DDJ-FLX4", 4),
        ];
        assert_eq!(sound_card("XDJ-RX3", &devices).unwrap().channels, 8);
        assert_eq!(sound_card("DDJ-FLX4", &devices).unwrap().name, "DDJ-FLX4");
        assert!(sound_card("Xone:K2", &devices).is_none());
        // Too short a name matches nothing.
        assert!(sound_card("S2", &[dev("S2 Audio", 4)]).is_none());
    }

    #[test]
    fn plays_master_on_1_2_and_headphones_on_3_4() {
        let mut setup = AudioSetup::default();
        setup.routes.push(Route {
            role: Role::Booth,
            device: "Other".into(),
            pair: 0,
        });
        play_through(&mut setup, &dev("XDJ-RX3", 4));
        let find = |role| setup.routes.iter().find(|r| r.role == role).unwrap();
        assert_eq!(
            (find(Role::Master).device.as_str(), find(Role::Master).pair),
            ("XDJ-RX3", 0)
        );
        assert_eq!(
            (
                find(Role::Headphones).device.as_str(),
                find(Role::Headphones).pair
            ),
            ("XDJ-RX3", 1)
        );
        assert_eq!(find(Role::Booth).device, "Other");
        // A stereo card takes the master only.
        let mut setup = AudioSetup::default();
        play_through(&mut setup, &dev("DDJ-200", 2));
        assert!(!setup
            .routes
            .iter()
            .any(|r| r.role == Role::Headphones && r.device == "DDJ-200"));
    }
}
