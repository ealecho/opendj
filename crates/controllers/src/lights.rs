//! What a controller's lights can show, for the light popover: the
//! colours a light takes (by velocity, or as notes above the light's own
//! on the Xone K2), and the openDJscript line a light is given.

use crate::format::{Light, LightSource, Midi, OpenDjMapping};
use crate::probe::MessageKey;

/// The colours one light can show.
#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    /// By name, with the velocity (or the note offset) that shows each.
    pub colors: Vec<(String, u8)>,
    /// The colours are notes above the light's own, at full velocity.
    pub notes: bool,
    /// The colour is sent on the next MIDI channel (Midi Fighter Twister:
    /// a knob's ring colour is the same CC on channel 2).
    pub next_channel: bool,
}

impl Palette {
    /// A light that is only on or off.
    pub fn plain() -> Self {
        Palette {
            colors: Vec::new(),
            notes: false,
            next_channel: false,
        }
    }
}

fn named(colors: &[(&str, u8)]) -> Vec<(String, u8)> {
    colors.iter().map(|(n, v)| (n.to_string(), *v)).collect()
}

/// The colours of the light on a control, for the mapping `file`: those the
/// mapping's own light there lists, else what the controller is known to
/// show (Xone K2 red/amber/green, Midi Fighter Twister's hue ring), else
/// only on and off.
pub fn palette(file: &str, light: Option<&Light>) -> Palette {
    if let Some(l) = light.filter(|l| !l.colors.is_empty()) {
        return Palette {
            colors: l.colors.clone(),
            notes: l.color_notes,
            next_channel: false,
        };
    }
    let f = file.to_lowercase();
    if f.contains("xone") && f.contains("k2") {
        return Palette {
            colors: named(&[("red", 0), ("amber", 36), ("green", 72)]),
            notes: true,
            next_channel: false,
        };
    }
    if f.contains("twister") {
        return Palette {
            colors: named(&[
                ("blue", 1),
                ("cyan", 25),
                ("green", 50),
                ("yellow", 64),
                ("orange", 73),
                ("red", 85),
                ("pink", 100),
                ("purple", 115),
            ]),
            notes: false,
            next_channel: true,
        };
    }
    Palette::plain()
}

/// What a light follows.
#[derive(Clone, Debug, PartialEq)]
pub enum Follow {
    /// A control being on: `[Channel1],play`.
    Control(String),
    /// A level meter above a level, 0 to 1: `[Channel1]` above 0.75.
    Meter { group: String, level: f64 },
}

impl Follow {
    /// The openDJscript condition: `get '[Channel1],play'`,
    /// `get '[Channel1],vu_meter' > 0.75`.
    pub fn condition(&self) -> String {
        match self {
            Follow::Control(c) => format!("get '{c}'"),
            Follow::Meter { group, level } => {
                format!(
                    "get '{group},vu_meter' > {}",
                    (level * 100.0).round() / 100.0
                )
            }
        }
    }
}

/// The light on the message `key` in the own mapping: on in `color` (or
/// plain on) while `follow` holds, off otherwise. Replaces the own
/// mapping's earlier light there; the base's light there gives way.
pub fn set_look(
    own: &mut OpenDjMapping,
    key: MessageKey,
    follow: &Follow,
    color: Option<&str>,
    palette: &Palette,
) {
    let status = crate::edit::light_status(key.0);
    let status = if palette.next_channel {
        (status & 0xF0) | ((status & 0x0F) + 1).min(0x0F)
    } else {
        status
    };
    let color = color.filter(|c| palette.colors.iter().any(|(n, _)| n == c));
    let shows = match color {
        Some(c) => format!("color '{c}'"),
        None => "on".to_string(),
    };
    let line = format!("{} ? {shows} : off", follow.condition());
    let midi = Midi::new(status, key.1);
    own.lights.retain(|l| l.midi.key() != midi.key());
    let mut light = Light::new(midi, LightSource::Script(line));
    if color.is_some() {
        light.colors = palette.colors.clone();
        light.color_notes = palette.notes;
    }
    own.lights.push(light);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_k2_meter_light_is_a_coloured_line() {
        let mut own = OpenDjMapping::default();
        let p = palette("Allen and Heath Xone K2 - 2 Decks.opendj-mapping", None);
        assert!(p.notes);
        let meter = Follow::Meter {
            group: "[Channel1]".into(),
            level: 0.75,
        };
        set_look(&mut own, (0x9E, 0x31), &meter, Some("amber"), &p);
        let l = &own.lights[0];
        assert_eq!(
            l.source,
            LightSource::Script("get '[Channel1],vu_meter' > 0.75 ? color 'amber' : off".into())
        );
        assert!(l.color_notes);
        assert_eq!(l.colors.len(), 3);
    }

    #[test]
    fn a_twister_colour_goes_on_the_next_channel() {
        let mut own = OpenDjMapping::default();
        let p = palette("DJ TechTools MIDI Fighter Twister.opendj-mapping", None);
        let f = Follow::Control("[Channel1],play".into());
        set_look(&mut own, (0xB0, 0x05), &f, Some("red"), &p);
        assert_eq!(own.lights[0].midi.key(), (0xB1, 0x05));
    }

    #[test]
    fn a_plain_light_is_only_on_or_off() {
        let mut own = OpenDjMapping::default();
        let f = Follow::Control("[Channel1],play".into());
        set_look(&mut own, (0x90, 0x0B), &f, Some("red"), &Palette::plain());
        assert_eq!(
            own.lights[0].source,
            LightSource::Script("get '[Channel1],play' ? on : off".into())
        );
    }
}
