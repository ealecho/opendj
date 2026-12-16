//! Pixel screens a mapping draws on (spec 2.1: a light with `draw` on a
//! device's `display` control): what each shows, read from the app as it
//! plays, drawn by `opendj-screens` and sent as the device file says.

use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use opendj_control::ControlRegistry;
use opendj_mapping::device::Via;
use opendj_screens::view::{Deck, Knob, State};
use opendj_screens::{encode, render, Format, Frame, Pixels, Theme, View};
use serde_json::Value;

/// A screen and what to draw on it, from a mapping's `displays`.
#[derive(Clone, Debug)]
pub struct DisplayDef {
    pub control: String,
    pub view: View,
    /// The deck, effect unit or instrument shown, from 1.
    pub deck: u8,
    pub fps: f64,
    pub width: usize,
    pub height: usize,
    pub format: Format,
    pub via: Via,
    /// The device's USB ids (`vendor:product`), for a USB screen that
    /// doesn't name its own.
    pub usb: Vec<String>,
    pub condition: Option<opendj_mapping::Condition>,
}

impl DisplayDef {
    /// Reads one entry of a runtime mapping's `displays`.
    pub fn from_json(v: &Value) -> Option<Self> {
        let control: opendj_mapping::device::Control = serde_json::from_value(serde_json::json!({
            "kind": "display",
            "width": v.get("width")?,
            "height": v.get("height")?,
            "pixels": v.get("pixels")?,
            "frame": v.get("frame")?,
        }))
        .ok()?;
        let d = control.display().ok()?;
        let hex = |t: &str| -> Vec<u8> {
            t.split_whitespace()
                .filter_map(|b| u8::from_str_radix(b, 16).ok())
                .collect()
        };
        Some(Self {
            control: v.get("control")?.as_str()?.to_string(),
            view: View::parse(v.get("draw")?.as_str()?)?,
            deck: v
                .get("deck")
                .and_then(Value::as_u64)
                .unwrap_or(1)
                .clamp(1, 4) as u8,
            fps: v
                .get("fps")
                .and_then(Value::as_f64)
                .unwrap_or(30.0)
                .clamp(1.0, 60.0),
            width: d.width,
            height: d.height,
            format: Format {
                pixels: Pixels::parse(&d.pixels)?,
                header: encode::template(&d.header)?,
                footer: hex(&d.footer),
                line_bytes: d.line_bytes,
                xor: hex(&d.xor),
                partial: d.partial,
            },
            via: d.via,
            usb: v
                .get("usb")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|u| u.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default(),
            condition: v
                .get("if")
                .and_then(Value::as_str)
                .and_then(|t| opendj_mapping::Condition::parse(t).ok()),
        })
    }
}

/// Where a screen's messages go.
pub(crate) enum Sink {
    /// HID output reports, written with the mapping's own.
    Hid { report: u8, chunk: usize },
    /// A thread writing the newest frame to a USB bulk endpoint.
    Usb(UsbSender),
    /// Kept for a test.
    #[allow(dead_code)]
    Recorded(Vec<Vec<u8>>),
}

/// One screen as it runs.
pub(crate) struct Screen {
    pub(crate) def: DisplayDef,
    last: Option<Frame>,
    due: Instant,
    pub(crate) sink: Sink,
    /// The deck's track as last seen, to fetch its cover and waveform again
    /// only when it changes.
    track: (String, f64),
    cover: Option<Frame>,
    waveform: Vec<[u8; 4]>,
}

impl Screen {
    pub(crate) fn new(def: DisplayDef) -> Self {
        let sink = match &def.via {
            Via::Hid { report, chunk } => Sink::Hid {
                report: *report,
                chunk: *chunk,
            },
            Via::Usb {
                device,
                interface,
                endpoint,
            } => {
                let ids = device.clone().or_else(|| def.usb.first().cloned());
                Sink::Usb(UsbSender::start(ids, *interface, *endpoint))
            }
        };
        Self {
            def,
            last: None,
            due: Instant::now(),
            sink,
            track: (String::new(), -1.0),
            cover: None,
            waveform: Vec::new(),
        }
    }

    pub(crate) fn due(&self) -> Instant {
        self.due
    }

    /// Draws and sends the screen if its time has come; HID reports to
    /// write go in `reports`.
    pub(crate) fn poll(
        &mut self,
        registry: &ControlRegistry,
        shown: bool,
        now: Instant,
        reports: &mut Vec<(u8, Vec<u8>)>,
    ) {
        if now < self.due {
            return;
        }
        self.due = now + Duration::from_secs_f64(1.0 / self.def.fps);
        let frame = if shown {
            let state = self.state(registry);
            render(
                self.def.view,
                &state,
                self.def.width,
                self.def.height,
                &Theme::default(),
            )
        } else {
            Frame::new(self.def.width, self.def.height, [0, 0, 0])
        };
        let Some(changed) = frame.changed_since(self.last.as_ref()) else {
            return;
        };
        let message = self
            .def
            .format
            .encode(&frame, self.def.format.area(&frame, changed));
        match &mut self.sink {
            Sink::Hid { report, chunk } => {
                for r in encode::reports(&message, *report, *chunk) {
                    reports.push((*report, r[1..].to_vec()));
                }
            }
            Sink::Usb(u) => u.send(message),
            Sink::Recorded(v) => v.push(message),
        }
        self.last = Some(frame);
    }

    /// What the view shows now.
    fn state(&mut self, registry: &ControlRegistry) -> State {
        let n = self.def.deck;
        let mut state = State::default();
        match self.def.view {
            View::Deck | View::Jog | View::Waveform => state.deck = self.deck(registry, n),
            View::Fx => {
                let unit = format!("[EffectRack1_EffectUnit{n}]");
                state.heading = format!("FX {n}");
                for k in 1..=3 {
                    let g = format!("[EffectRack1_EffectUnit{n}_Effect{k}]");
                    let name = crate::texts::text(&g, "name");
                    state.knobs.push(Knob {
                        name: if name.is_empty() {
                            format!("FX {k}")
                        } else {
                            name
                        },
                        value: get(registry, &g, "meta"),
                        text: String::new(),
                    });
                }
                state.knobs.push(Knob {
                    name: "Mix".into(),
                    value: get(registry, &unit, "mix"),
                    text: String::new(),
                });
            }
            View::Macros => {
                let g = format!("[Instrument{n}]");
                state.heading = crate::texts::text(&g, "name");
                state.page_color = Some(crate::macros::page_color(registry, &g));
                for k in 1..=8 {
                    let Some(key) = crate::macros::key(registry, &g, &format!("macro{k}")) else {
                        continue;
                    };
                    let name = crate::texts::text(&g, &format!("{key}_name"));
                    state.knobs.push(Knob {
                        name: if name.is_empty() {
                            format!("Macro {k}")
                        } else {
                            name
                        },
                        value: registry.get(&g, &key).map_or(0.0, |c| c.get_parameter()),
                        text: crate::texts::text(&g, &format!("{key}_text")),
                    });
                }
            }
            View::Browser => {
                let item = crate::texts::text("[BrowseLibrary]", "item");
                state.lines = vec![if item.is_empty() {
                    "Library".into()
                } else {
                    item
                }];
            }
        }
        state
    }

    fn deck(&mut self, registry: &ControlRegistry, n: u8) -> Deck {
        let g = format!("[Channel{n}]");
        let duration = get(registry, &g, "duration");
        let title = crate::texts::text(&g, "title");
        let loaded = get(registry, &g, "track_loaded") > 0.0;
        // A new track: its cover and waveform, once.
        if self.track != (title.clone(), duration) {
            self.track = (title.clone(), duration);
            self.cover = loaded.then(|| cover(&g)).flatten();
            self.waveform = if loaded { slices(&g) } else { Vec::new() };
        } else if loaded && self.waveform.is_empty() {
            // Analysis may still be running: ask again now and then.
            self.waveform = slices(&g);
        }
        let cues = (1..=16)
            .filter(|k| get(registry, &g, &format!("hotcue_{k}_enabled")) > 0.0)
            .filter_map(|k| {
                let at = get(registry, &g, &format!("hotcue_{k}_position"));
                (duration > 0.0 && at >= 0.0).then(|| {
                    let rgb = get(registry, &g, &format!("hotcue_{k}_color")) as u32;
                    let colour = if rgb == 0 {
                        [0xE0, 0x40, 0x40]
                    } else {
                        [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8]
                    };
                    (at / duration, colour)
                })
            })
            .collect();
        Deck {
            number: n,
            loaded,
            title,
            artist: crate::texts::text(&g, "artist"),
            bpm: get(registry, &g, "bpm"),
            key: crate::texts::text(&g, "key"),
            position: get(registry, &g, "playposition"),
            duration,
            playing: get(registry, &g, "play") > 0.0,
            waveform: self.waveform.clone(),
            rate: WAVE_RATE,
            cover: self.cover.clone(),
            cues,
        }
    }
}

/// Waveform slices a second the deck views keep.
const WAVE_RATE: f64 = 20.0;

/// The deck's waveform, four bands a slice.
fn slices(group: &str) -> Vec<[u8; 4]> {
    crate::waves::for_group(group, WAVE_RATE)
        .as_chunks::<4>()
        .0
        .to_vec()
}

fn get(registry: &ControlRegistry, group: &str, key: &str) -> f64 {
    registry.get(group, key).map_or(0.0, |c| c.get())
}

/// The deck's cover, decoded and small.
fn cover(group: &str) -> Option<Frame> {
    let jpeg = crate::waves::cover_for_group(group, 240.0);
    if jpeg.is_empty() {
        return None;
    }
    let img = image::load_from_memory(&jpeg).ok()?.to_rgb8();
    let (w, h) = (img.width() as usize, img.height() as usize);
    Some(Frame {
        width: w,
        height: h,
        pixels: img.pixels().map(|p| p.0).collect(),
    })
}

/// Writes frames to a USB bulk endpoint on a thread of its own, so a slow
/// screen never holds the controller up: only each screen's newest frame
/// waits. Screens on the same endpoint (the S4 MK3's two) share the thread,
/// since only one handle can claim the interface.
pub(crate) struct UsbSender {
    slot: Shared,
    /// This screen's place in the shared slot.
    index: usize,
}

#[derive(Default)]
struct Slot {
    /// The newest frame of each screen on the endpoint, by index.
    frames: Vec<Option<Vec<u8>>>,
    /// Screens still sending; the thread stops at none.
    users: usize,
}

type Shared = Arc<(Mutex<Slot>, Condvar)>;

/// The running writers, by device, interface and endpoint.
type Writers = Mutex<Vec<((String, u8, u8), std::sync::Weak<(Mutex<Slot>, Condvar)>)>>;

fn writers() -> &'static Writers {
    static W: std::sync::OnceLock<Writers> = std::sync::OnceLock::new();
    W.get_or_init(Default::default)
}

impl UsbSender {
    fn start(ids: Option<String>, interface: u8, endpoint: u8) -> Self {
        let key = (ids.clone().unwrap_or_default(), interface, endpoint);
        let mut all = writers().lock().unwrap();
        all.retain(|(_, w)| w.strong_count() > 0);
        // One still sending for another screen: join it (a writer whose
        // screens all went is on its way out).
        let running = all
            .iter()
            .filter(|(k, _)| *k == key)
            .filter_map(|(_, w)| w.upgrade())
            .find_map(|slot| {
                let index = {
                    let mut s = slot.0.lock().unwrap();
                    if s.users == 0 {
                        return None;
                    }
                    s.users += 1;
                    s.frames.push(None);
                    s.frames.len() - 1
                };
                Some(Self { slot, index })
            });
        if let Some(me) = running {
            return me;
        }
        let slot: Shared = Arc::new((
            Mutex::new(Slot {
                frames: vec![None],
                users: 1,
            }),
            Condvar::new(),
        ));
        let theirs = slot.clone();
        let _ = std::thread::Builder::new()
            .name("controller screen".into())
            .spawn(move || usb_thread(ids, interface, endpoint, theirs));
        all.push((key, Arc::downgrade(&slot)));
        Self { slot, index: 0 }
    }

    fn send(&mut self, message: Vec<u8>) {
        let (lock, wake) = &*self.slot;
        lock.lock().unwrap().frames[self.index] = Some(message);
        wake.notify_one();
    }
}

impl Drop for UsbSender {
    fn drop(&mut self) {
        let (lock, wake) = &*self.slot;
        let mut s = lock.lock().unwrap();
        s.users -= 1;
        s.frames[self.index] = None;
        wake.notify_one();
    }
}

#[cfg(not(any(target_os = "ios", target_os = "android")))]
fn usb_thread(ids: Option<String>, interface: u8, endpoint: u8, slot: Shared) {
    let parse = |t: &str| -> Option<(u16, u16)> {
        let (v, p) = t.split_once(':')?;
        Some((
            u16::from_str_radix(v, 16).ok()?,
            u16::from_str_radix(p, 16).ok()?,
        ))
    };
    let Some((vendor, product)) = ids.as_deref().and_then(parse) else {
        eprintln!("controller screen: no USB vendor:product to open");
        return;
    };
    let mut handle: Option<rusb::DeviceHandle<rusb::GlobalContext>> = None;
    let mut tried = Instant::now() - Duration::from_secs(10);
    loop {
        let messages: Vec<Vec<u8>> = {
            let (lock, wake) = &*slot;
            let mut s = lock.lock().unwrap();
            while s.frames.iter().all(Option::is_none) && s.users > 0 {
                s = wake.wait(s).unwrap();
            }
            if s.users == 0 {
                return;
            }
            s.frames.iter_mut().filter_map(Option::take).collect()
        };
        if handle.is_none() && tried.elapsed() > Duration::from_secs(2) {
            tried = Instant::now();
            handle = rusb::open_device_with_vid_pid(vendor, product).and_then(|h| {
                let _ = h.set_auto_detach_kernel_driver(true);
                match h.claim_interface(interface) {
                    Ok(()) => Some(h),
                    Err(e) => {
                        eprintln!("controller screen {vendor:04x}:{product:04x}: can't claim interface {interface}: {e}");
                        None
                    }
                }
            });
        }
        for message in messages {
            let Some(h) = &handle else { break };
            let out = endpoint & 0x7F;
            if let Err(e) = h.write_bulk(out, &message, Duration::from_millis(500)) {
                eprintln!("controller screen {vendor:04x}:{product:04x}: {e}");
                if matches!(e, rusb::Error::NoDevice | rusb::Error::Io) {
                    handle = None;
                }
            }
        }
    }
}

#[cfg(any(target_os = "ios", target_os = "android"))]
fn usb_thread(_: Option<String>, _: u8, _: u8, _: Shared) {}

#[cfg(test)]
mod tests {
    use super::*;
    use opendj_control::Behavior;

    fn def(json: Value) -> DisplayDef {
        DisplayDef::from_json(&json).expect("reads")
    }

    #[test]
    fn a_deck_screen_draws_and_sends_only_changes() {
        let d = def(serde_json::json!({
            "control": "screen.left", "draw": "deck", "deck": 1, "fps": 30,
            "width": 64, "height": 48, "pixels": "rgb565be",
            "frame": { "via": "hid", "report": 2, "chunk": 1000,
                       "header": "84 00 {x} {y} {w} {h}", "footer": "40 00", "partial": true }
        }));
        let reg = ControlRegistry::new();
        let g = "[Channel1]";
        for k in ["track_loaded", "bpm", "playposition", "duration", "play"] {
            reg.create(g, k, 0.0, f64::MIN, f64::MAX, Behavior::Indicator);
        }
        reg.get(g, "track_loaded").unwrap().set(1.0);
        reg.get(g, "bpm").unwrap().set(128.0);
        reg.get(g, "duration").unwrap().set(200.0);
        let mut s = Screen::new(d);
        let t = Instant::now();
        let mut reports = Vec::new();
        s.poll(&reg, true, t, &mut reports);
        // A whole frame first: header, 64 x 48 pixels of two bytes, footer.
        let whole: usize = reports.iter().map(|(_, r)| r.len()).sum();
        assert_eq!(whole, 10 + 64 * 48 * 2 + 2);
        assert_eq!(&reports[0].1[..2], [0x84, 0x00]);
        // Too soon: nothing.
        reports.clear();
        s.poll(&reg, true, t + Duration::from_millis(5), &mut reports);
        assert!(reports.is_empty());
        // Nothing changed: nothing sent.
        s.poll(&reg, true, t + Duration::from_millis(40), &mut reports);
        assert!(reports.is_empty());
        // The BPM changed: only its corner goes.
        reg.get(g, "bpm").unwrap().set(131.5);
        s.poll(&reg, true, t + Duration::from_millis(80), &mut reports);
        let part: usize = reports.iter().map(|(_, r)| r.len()).sum();
        assert!(part > 0 && part < whole / 2, "{part}");
    }

    #[test]
    fn a_display_needs_what_it_takes() {
        assert!(DisplayDef::from_json(&serde_json::json!({
            "control": "s", "draw": "deck", "width": 64, "height": 48, "pixels": "rgb565",
            "frame": { "via": "usb", "interface": 4, "endpoint": "03" }
        }))
        .is_some());
        for bad in [
            serde_json::json!({ "control": "s", "draw": "nope", "width": 64, "height": 48, "pixels": "rgb565",
                "frame": { "via": "hid", "report": 1, "chunk": 64 } }),
            serde_json::json!({ "control": "s", "draw": "deck", "width": 64, "height": 48, "pixels": "cmyk",
                "frame": { "via": "hid", "report": 1, "chunk": 64 } }),
            serde_json::json!({ "control": "s", "draw": "deck", "width": 64, "height": 48, "pixels": "rgb565",
                "frame": { "via": "serial" } }),
        ] {
            assert!(DisplayDef::from_json(&bad).is_none(), "{bad}");
        }
    }
}
