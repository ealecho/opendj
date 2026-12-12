//! Multi-touch zone registry and per-finger dispatcher for mobile screens.
//!
//! Slint's built-in `TouchState` collapses a second finger into a global
//! pinch/rotate gesture and releases the first finger, so two `TouchArea`s
//! (like Deck A + Deck B volume faders) cannot be dragged simultaneously.
//!
//! Performance controls register their logical bounding boxes via the
//! `MultiTouch` Slint global (`TouchMark`). On Android, `MainActivity` delivers
//! raw multi-pointer batches (`ACTION_DOWN`, `ACTION_POINTER_DOWN`,
//! `ACTION_MOVE`, `ACTION_POINTER_UP`, `ACTION_UP`, `ACTION_CANCEL`) here so
//! each finger drives its own `opendj-control` handle independently, with
//! touch-friendly double-tap-to-reset and waveform drag-to-scrub. Any finger
//! that lands outside a registered performance zone is forwarded cleanly to
//! Slint as a regular pointer event.

#![cfg_attr(not(target_os = "android"), allow(dead_code))]

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use opendj_control::{ControlHandle, ControlRegistry};

/// Visible seconds across a phone scrolling waveform (`crates/tablet/src/lib.rs`).
const WAVE_SPAN_SECS: f64 = 8.0;
/// Logical-pixel movement before a tap on a knob/fader becomes a drag.
const DRAG_SLOP_DP: f32 = 5.0;
/// Maximum interval between two taps on the same knob/fader to reset it.
const DOUBLE_TAP_WINDOW: Duration = Duration::from_millis(380);
/// Vertical drag travel (dp) for a full 0..1 knob sweep (matches `ControlKnob`).
const KNOB_SWEEP_DP: f32 = 160.0;

/// Android `MotionEvent` action type sent from Kotlin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TouchAction {
    Down = 0,
    Move = 1,
    Up = 2,
    Cancel = 3,
}

impl TouchAction {
    pub fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::Down),
            1 => Some(Self::Move),
            2 => Some(Self::Up),
            3 => Some(Self::Cancel),
            _ => None,
        }
    }
}

/// One pointer sample in logical pixels.
#[derive(Debug, Clone, Copy)]
pub struct PointerSample {
    pub id: i32,
    pub x: f32,
    pub y: f32,
}

/// A batched touch event matching one Android `MotionEvent`.
#[derive(Debug, Clone)]
pub struct TouchBatch {
    pub action: TouchAction,
    /// Index into `pointers` for `Down` / `Up`; ignored for `Move` / `Cancel`.
    pub changed_index: usize,
    pub pointers: Vec<PointerSample>,
}

/// Performance-control category matching `TouchMark.kind` in `controls.slint`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ZoneKind {
    FaderV = 0,
    FaderH = 1,
    Knob = 2,
    Toggle = 3,
    Momentary = 4,
    Waveform = 5,
    Play = 6,
    Cue = 7,
}

impl ZoneKind {
    pub fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::FaderV),
            1 => Some(Self::FaderH),
            2 => Some(Self::Knob),
            3 => Some(Self::Toggle),
            4 => Some(Self::Momentary),
            5 => Some(Self::Waveform),
            6 => Some(Self::Play),
            7 => Some(Self::Cue),
            _ => None,
        }
    }

    /// Higher priority wins when two zones overlap (e.g. `-`/`+` nudge buttons
    /// sitting on top of the scrolling waveform).
    fn priority(self) -> u8 {
        match self {
            Self::Momentary | Self::Toggle | Self::Play | Self::Cue => 3,
            Self::FaderV | Self::FaderH | Self::Knob => 2,
            Self::Waveform => 1,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct ZoneKey {
    kind: ZoneKind,
    group: String,
    key: String,
}

#[derive(Debug, Clone)]
struct Zone {
    kind: ZoneKind,
    group: String,
    key: String,
    flag: bool,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl Zone {
    fn contains(&self, x: f32, y: f32, pad: f32) -> bool {
        x >= self.x - pad
            && x <= self.x + self.w + pad
            && y >= self.y - pad
            && y <= self.y + self.h + pad
    }
}

enum ActivePointer {
    Fader {
        zone_key: ZoneKey,
        control: ControlHandle,
        vertical: bool,
        inverted: bool,
        travel: f32,
        start_pos: f32,
        press_x: f32,
        press_y: f32,
        dragged: bool,
    },
    Knob {
        zone_key: ZoneKey,
        control: ControlHandle,
        start_param: f32,
        press_x: f32,
        press_y: f32,
        dragged: bool,
    },
    Waveform {
        scrub: ControlHandle,
        scrub_enable: ControlHandle,
        duration: f64,
        press_pos: f64,
        press_x: f32,
        width: f32,
    },
    Momentary {
        control: ControlHandle,
    },
    Cue {
        deck: usize,
    },
    Consumed,
    Slint,
}

/// Pointer event to forward to Slint when a finger lands outside DJ controls.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SlintPointerEvent {
    Pressed(f32, f32),
    Moved(f32, f32),
    Released(f32, f32),
    Exited,
}

/// Side effects produced by processing a touch batch.
#[derive(Debug, Default)]
pub struct TouchOutcome {
    pub bumped: bool,
    pub play_toggles: Vec<usize>,
    pub cue_changes: Vec<(usize, bool)>,
    pub slint_events: Vec<SlintPointerEvent>,
}

pub struct MultiTouchState {
    registry: Arc<ControlRegistry>,
    zones: HashMap<ZoneKey, Zone>,
    active: HashMap<i32, ActivePointer>,
    slint_pointer: Option<i32>,
    last_taps: HashMap<ZoneKey, Instant>,
    modal_open: bool,
}

impl MultiTouchState {
    pub fn new(registry: Arc<ControlRegistry>) -> Self {
        Self {
            registry,
            zones: HashMap::new(),
            active: HashMap::new(),
            slint_pointer: None,
            last_taps: HashMap::new(),
            modal_open: false,
        }
    }

    pub fn clear_zones(&mut self) {
        self.zones.clear();
    }

    pub fn set_modal(&mut self, open: bool) -> TouchOutcome {
        self.modal_open = open;
        if open {
            self.cancel_all()
        } else {
            TouchOutcome::default()
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn register_zone(
        &mut self,
        kind: ZoneKind,
        group: String,
        key: String,
        flag: bool,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    ) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let zk = ZoneKey {
            kind,
            group: group.clone(),
            key: key.clone(),
        };
        self.zones.insert(
            zk,
            Zone {
                kind,
                group,
                key,
                flag,
                x,
                y,
                w,
                h,
            },
        );
    }

    pub fn handle_batch(&mut self, batch: &TouchBatch, now: Instant) -> TouchOutcome {
        let mut out = TouchOutcome::default();
        if self.modal_open {
            return out;
        }
        match batch.action {
            TouchAction::Down => {
                if let Some(&p) = batch.pointers.get(batch.changed_index) {
                    self.pointer_down(p, &mut out);
                }
            }
            TouchAction::Move => {
                for &p in &batch.pointers {
                    self.pointer_move(p, &mut out);
                }
            }
            TouchAction::Up => {
                if let Some(&p) = batch.pointers.get(batch.changed_index) {
                    self.pointer_up(p, now, &mut out);
                }
            }
            TouchAction::Cancel => {
                out = self.cancel_all();
            }
        }
        out
    }

    fn hit_test(&self, x: f32, y: f32) -> Option<Zone> {
        let mut best: Option<&Zone> = None;
        for z in self.zones.values() {
            if z.contains(x, y, 0.0) && best.is_none_or(|b| z.kind.priority() > b.kind.priority()) {
                best = Some(z);
            }
        }
        if best.is_some() {
            return best.cloned();
        }
        // Small touch-slop pass (6 dp) for compact knobs and headphone icons.
        for z in self.zones.values() {
            let compact =
                matches!(z.kind, ZoneKind::Knob | ZoneKind::Toggle) && (z.w < 44.0 || z.h < 44.0);
            if compact
                && z.contains(x, y, 6.0)
                && best.is_none_or(|b| z.kind.priority() > b.kind.priority())
            {
                best = Some(z);
            }
        }
        best.cloned()
    }

    fn pointer_down(&mut self, p: PointerSample, out: &mut TouchOutcome) {
        let Some(zone) = self.hit_test(p.x, p.y) else {
            if self.slint_pointer.is_none() {
                self.slint_pointer = Some(p.id);
                self.active.insert(p.id, ActivePointer::Slint);
                out.slint_events.push(SlintPointerEvent::Pressed(p.x, p.y));
            }
            return;
        };

        let zk = ZoneKey {
            kind: zone.kind,
            group: zone.group.clone(),
            key: zone.key.clone(),
        };

        match zone.kind {
            ZoneKind::FaderV | ZoneKind::FaderH => {
                let Some(control) = self.registry.get(&zone.group, &zone.key) else {
                    return;
                };
                let vertical = zone.kind == ZoneKind::FaderV;
                let handle = if vertical { 16.0 } else { 14.0 };
                let travel = (if vertical { zone.h } else { zone.w } - handle).max(20.0);
                let param = control.get_parameter() as f32;
                let start_pos = if zone.flag { 1.0 - param } else { param };
                self.active.insert(
                    p.id,
                    ActivePointer::Fader {
                        zone_key: zk,
                        control,
                        vertical,
                        inverted: zone.flag,
                        travel,
                        start_pos,
                        press_x: p.x,
                        press_y: p.y,
                        dragged: false,
                    },
                );
            }
            ZoneKind::Knob => {
                let Some(control) = self.registry.get(&zone.group, &zone.key) else {
                    return;
                };
                let start_param = control.get_parameter() as f32;
                self.active.insert(
                    p.id,
                    ActivePointer::Knob {
                        zone_key: zk,
                        control,
                        start_param,
                        press_x: p.x,
                        press_y: p.y,
                        dragged: false,
                    },
                );
            }
            ZoneKind::Toggle => {
                if let Some(control) = self.registry.get(&zone.group, &zone.key) {
                    control.toggle();
                    out.bumped = true;
                }
                self.active.insert(p.id, ActivePointer::Consumed);
            }
            ZoneKind::Momentary => {
                if let Some(control) = self.registry.get(&zone.group, &zone.key) {
                    control.set(1.0);
                    out.bumped = true;
                    self.active
                        .insert(p.id, ActivePointer::Momentary { control });
                }
            }
            ZoneKind::Waveform => {
                let Some(dur_c) = self.registry.get(&zone.group, "duration") else {
                    return;
                };
                let duration = dur_c.get();
                if duration <= 0.0 {
                    return;
                }
                let (Some(pos_c), Some(scrub), Some(scrub_enable)) = (
                    self.registry.get(&zone.group, "playposition"),
                    self.registry.get(&zone.group, "scrub_position"),
                    self.registry.get(&zone.group, "scrub_enable"),
                ) else {
                    return;
                };
                let press_pos = pos_c.get();
                scrub.set(press_pos);
                scrub_enable.set(1.0);
                out.bumped = true;
                self.active.insert(
                    p.id,
                    ActivePointer::Waveform {
                        scrub,
                        scrub_enable,
                        duration,
                        press_pos,
                        press_x: p.x,
                        width: zone.w.max(1.0),
                    },
                );
            }
            ZoneKind::Play => {
                if let Ok(deck) = zone.group.parse::<usize>() {
                    out.play_toggles.push(deck);
                    out.bumped = true;
                }
                self.active.insert(p.id, ActivePointer::Consumed);
            }
            ZoneKind::Cue => {
                if let Ok(deck) = zone.group.parse::<usize>() {
                    out.cue_changes.push((deck, true));
                    out.bumped = true;
                    self.active.insert(p.id, ActivePointer::Cue { deck });
                }
            }
        }
    }

    fn pointer_move(&mut self, p: PointerSample, out: &mut TouchOutcome) {
        let Some(entry) = self.active.get_mut(&p.id) else {
            return;
        };
        match entry {
            ActivePointer::Fader {
                zone_key,
                control,
                vertical,
                inverted,
                travel,
                start_pos,
                press_x,
                press_y,
                dragged,
            } => {
                let dx = p.x - *press_x;
                let dy = p.y - *press_y;
                if !*dragged && dx.hypot(dy) > DRAG_SLOP_DP {
                    *dragged = true;
                    self.last_taps.remove(zone_key);
                }
                if *dragged {
                    let delta = if *vertical { -dy } else { dx } / *travel;
                    let c = (*start_pos + delta).clamp(0.0, 1.0);
                    let param = if *inverted { 1.0 - c } else { c };
                    control.set_parameter(param as f64);
                    out.bumped = true;
                }
            }
            ActivePointer::Knob {
                zone_key,
                control,
                start_param,
                press_x,
                press_y,
                dragged,
            } => {
                let dx = p.x - *press_x;
                let dy = p.y - *press_y;
                if !*dragged && dx.hypot(dy) > DRAG_SLOP_DP {
                    *dragged = true;
                    self.last_taps.remove(zone_key);
                }
                if *dragged {
                    let param = (*start_param - dy / KNOB_SWEEP_DP).clamp(0.0, 1.0);
                    control.set_parameter(param as f64);
                    out.bumped = true;
                }
            }
            ActivePointer::Waveform {
                scrub,
                duration,
                press_pos,
                press_x,
                width,
                ..
            } => {
                // Dragging right pulls earlier audio under the playhead.
                let delta_frac =
                    ((p.x - *press_x) as f64 / *width as f64) * WAVE_SPAN_SECS / *duration;
                let next = (*press_pos - delta_frac).clamp(0.0, 1.0);
                scrub.set(next);
                out.bumped = true;
            }
            ActivePointer::Slint => {
                out.slint_events.push(SlintPointerEvent::Moved(p.x, p.y));
            }
            ActivePointer::Momentary { .. }
            | ActivePointer::Cue { .. }
            | ActivePointer::Consumed => {}
        }
    }

    fn pointer_up(&mut self, p: PointerSample, now: Instant, out: &mut TouchOutcome) {
        let Some(entry) = self.active.remove(&p.id) else {
            return;
        };
        match entry {
            ActivePointer::Fader {
                zone_key,
                control,
                dragged,
                ..
            }
            | ActivePointer::Knob {
                zone_key,
                control,
                dragged,
                ..
            } => {
                if !dragged {
                    let is_double = self.last_taps.get(&zone_key).is_some_and(|&prev| {
                        now.saturating_duration_since(prev) <= DOUBLE_TAP_WINDOW
                    });
                    if is_double {
                        self.last_taps.remove(&zone_key);
                        control.reset();
                        out.bumped = true;
                    } else {
                        self.last_taps.insert(zone_key, now);
                    }
                }
            }
            ActivePointer::Waveform { scrub_enable, .. } => {
                scrub_enable.set(0.0);
                out.bumped = true;
            }
            ActivePointer::Momentary { control } => {
                control.set(0.0);
                out.bumped = true;
            }
            ActivePointer::Cue { deck } => {
                out.cue_changes.push((deck, false));
                out.bumped = true;
            }
            ActivePointer::Slint => {
                if self.slint_pointer == Some(p.id) {
                    self.slint_pointer = None;
                }
                out.slint_events.push(SlintPointerEvent::Released(p.x, p.y));
            }
            ActivePointer::Consumed => {}
        }
    }

    fn cancel_all(&mut self) -> TouchOutcome {
        let mut out = TouchOutcome::default();
        for (_, entry) in self.active.drain() {
            match entry {
                ActivePointer::Waveform { scrub_enable, .. } => {
                    scrub_enable.set(0.0);
                    out.bumped = true;
                }
                ActivePointer::Momentary { control } => {
                    control.set(0.0);
                    out.bumped = true;
                }
                ActivePointer::Cue { deck } => {
                    out.cue_changes.push((deck, false));
                    out.bumped = true;
                }
                ActivePointer::Slint => {
                    out.slint_events.push(SlintPointerEvent::Exited);
                }
                _ => {}
            }
        }
        self.slint_pointer = None;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use opendj_control::Behavior;

    fn test_registry() -> Arc<ControlRegistry> {
        let reg = ControlRegistry::new();
        reg.create("[Channel1]", "volume", 1.0, 0.0, 1.0, Behavior::Linear);
        reg.create("[Channel2]", "volume", 1.0, 0.0, 1.0, Behavior::Linear);
        reg.create("[Master]", "crossfader", 0.0, -1.0, 1.0, Behavior::Linear);
        reg.create(
            "[EffectRack1_EffectUnit1_Effect1]",
            "meta",
            0.0,
            0.0,
            1.0,
            Behavior::Linear,
        );
        reg.create(
            "[Channel1]",
            "duration",
            160.0,
            0.0,
            1000.0,
            Behavior::Linear,
        );
        reg.create(
            "[Channel1]",
            "playposition",
            0.5,
            0.0,
            1.0,
            Behavior::Linear,
        );
        reg.create(
            "[Channel1]",
            "scrub_position",
            0.0,
            0.0,
            1.0,
            Behavior::Linear,
        );
        reg.toggle("[Channel1]", "scrub_enable");
        reg.toggle("[Channel1]", "rate_temp_up");
        reg
    }

    #[test]
    fn simultaneous_two_finger_volume_faders() {
        let reg = test_registry();
        let vol1 = reg.get("[Channel1]", "volume").unwrap();
        let vol2 = reg.get("[Channel2]", "volume").unwrap();
        vol1.set_parameter(0.5);
        vol2.set_parameter(0.5);

        let mut mt = MultiTouchState::new(reg);
        mt.register_zone(
            ZoneKind::FaderV,
            "[Channel1]".into(),
            "volume".into(),
            false,
            100.0,
            100.0,
            46.0,
            216.0, // travel = 200
        );
        mt.register_zone(
            ZoneKind::FaderV,
            "[Channel2]".into(),
            "volume".into(),
            false,
            200.0,
            100.0,
            46.0,
            216.0, // travel = 200
        );

        let t0 = Instant::now();
        // Finger 0 touches Ch A fader
        mt.handle_batch(
            &TouchBatch {
                action: TouchAction::Down,
                changed_index: 0,
                pointers: vec![PointerSample {
                    id: 0,
                    x: 120.0,
                    y: 200.0,
                }],
            },
            t0,
        );
        // Finger 1 touches Ch B fader while Finger 0 stays down
        mt.handle_batch(
            &TouchBatch {
                action: TouchAction::Down,
                changed_index: 1,
                pointers: vec![
                    PointerSample {
                        id: 0,
                        x: 120.0,
                        y: 200.0,
                    },
                    PointerSample {
                        id: 1,
                        x: 220.0,
                        y: 200.0,
                    },
                ],
            },
            t0,
        );
        // Move Finger 0 UP by 50dp (+0.25) and Finger 1 DOWN by 60dp (-0.30) simultaneously
        let out = mt.handle_batch(
            &TouchBatch {
                action: TouchAction::Move,
                changed_index: 0,
                pointers: vec![
                    PointerSample {
                        id: 0,
                        x: 120.0,
                        y: 150.0,
                    },
                    PointerSample {
                        id: 1,
                        x: 220.0,
                        y: 260.0,
                    },
                ],
            },
            t0,
        );

        assert!(out.bumped);
        assert!((vol1.get_parameter() - 0.75).abs() < 1e-4);
        assert!((vol2.get_parameter() - 0.20).abs() < 1e-4);
    }

    #[test]
    fn double_tap_resets_fx_dry_wet_knob() {
        let reg = test_registry();
        let meta = reg
            .get("[EffectRack1_EffectUnit1_Effect1]", "meta")
            .unwrap();
        meta.set_parameter(0.8);

        let mut mt = MultiTouchState::new(reg);
        mt.register_zone(
            ZoneKind::Knob,
            "[EffectRack1_EffectUnit1_Effect1]".into(),
            "meta".into(),
            false,
            300.0,
            100.0,
            32.0,
            32.0,
        );

        let t0 = Instant::now();
        // Tap 1 (with small 2dp finger jitter)
        mt.handle_batch(
            &TouchBatch {
                action: TouchAction::Down,
                changed_index: 0,
                pointers: vec![PointerSample {
                    id: 1,
                    x: 310.0,
                    y: 110.0,
                }],
            },
            t0,
        );
        mt.handle_batch(
            &TouchBatch {
                action: TouchAction::Move,
                changed_index: 0,
                pointers: vec![PointerSample {
                    id: 1,
                    x: 312.0,
                    y: 111.0,
                }],
            },
            t0 + Duration::from_millis(20),
        );
        mt.handle_batch(
            &TouchBatch {
                action: TouchAction::Up,
                changed_index: 0,
                pointers: vec![PointerSample {
                    id: 1,
                    x: 312.0,
                    y: 111.0,
                }],
            },
            t0 + Duration::from_millis(40),
        );
        assert!(
            (meta.get_parameter() - 0.8).abs() < 1e-4,
            "single tap must not change or reset"
        );

        // Tap 2 shifted by 12dp within the knob -> resets to default 0.0
        mt.handle_batch(
            &TouchBatch {
                action: TouchAction::Down,
                changed_index: 0,
                pointers: vec![PointerSample {
                    id: 2,
                    x: 322.0,
                    y: 115.0,
                }],
            },
            t0 + Duration::from_millis(160),
        );
        let out = mt.handle_batch(
            &TouchBatch {
                action: TouchAction::Up,
                changed_index: 0,
                pointers: vec![PointerSample {
                    id: 2,
                    x: 322.0,
                    y: 115.0,
                }],
            },
            t0 + Duration::from_millis(200),
        );
        assert!(out.bumped);
        assert!(
            (meta.get_parameter() - 0.0).abs() < 1e-4,
            "double tap must reset to default"
        );
    }

    #[test]
    fn waveform_drag_scrubs_and_nudge_wins_overlap() {
        let reg = test_registry();
        let scrub = reg.get("[Channel1]", "scrub_position").unwrap();
        let scrub_en = reg.get("[Channel1]", "scrub_enable").unwrap();
        let nudge = reg.get("[Channel1]", "rate_temp_up").unwrap();

        let mut mt = MultiTouchState::new(reg);
        mt.register_zone(
            ZoneKind::Waveform,
            "[Channel1]".into(),
            "scrub".into(),
            false,
            0.0,
            100.0,
            400.0,
            100.0,
        );
        mt.register_zone(
            ZoneKind::Momentary,
            "[Channel1]".into(),
            "rate_temp_up".into(),
            false,
            250.0,
            128.0,
            44.0,
            44.0,
        );

        let t0 = Instant::now();
        // Touch inside nudge button -> hits nudge, NOT waveform scrub
        mt.handle_batch(
            &TouchBatch {
                action: TouchAction::Down,
                changed_index: 0,
                pointers: vec![PointerSample {
                    id: 0,
                    x: 270.0,
                    y: 150.0,
                }],
            },
            t0,
        );
        assert_eq!(nudge.get(), 1.0);
        assert_eq!(scrub_en.get(), 0.0);

        // Simultaneously touch waveform outside nudge and drag left by 200dp (half width = +4s = +0.025)
        mt.handle_batch(
            &TouchBatch {
                action: TouchAction::Down,
                changed_index: 1,
                pointers: vec![
                    PointerSample {
                        id: 0,
                        x: 270.0,
                        y: 150.0,
                    },
                    PointerSample {
                        id: 1,
                        x: 220.0,
                        y: 150.0,
                    },
                ],
            },
            t0,
        );
        assert_eq!(scrub_en.get(), 1.0);
        mt.handle_batch(
            &TouchBatch {
                action: TouchAction::Move,
                changed_index: 0,
                pointers: vec![
                    PointerSample {
                        id: 0,
                        x: 270.0,
                        y: 150.0,
                    },
                    PointerSample {
                        id: 1,
                        x: 20.0,
                        y: 150.0,
                    },
                ],
            },
            t0,
        );
        assert!((scrub.get() - 0.525).abs() < 1e-4);

        // Release both
        mt.handle_batch(
            &TouchBatch {
                action: TouchAction::Up,
                changed_index: 1,
                pointers: vec![
                    PointerSample {
                        id: 0,
                        x: 270.0,
                        y: 150.0,
                    },
                    PointerSample {
                        id: 1,
                        x: 20.0,
                        y: 150.0,
                    },
                ],
            },
            t0,
        );
        assert_eq!(scrub_en.get(), 0.0);
        assert_eq!(nudge.get(), 1.0);
        mt.handle_batch(
            &TouchBatch {
                action: TouchAction::Up,
                changed_index: 0,
                pointers: vec![PointerSample {
                    id: 0,
                    x: 270.0,
                    y: 150.0,
                }],
            },
            t0,
        );
        assert_eq!(nudge.get(), 0.0);
    }

    #[test]
    fn non_zone_taps_pass_through_to_slint() {
        let reg = test_registry();
        let mut mt = MultiTouchState::new(reg);
        let t0 = Instant::now();
        let out = mt.handle_batch(
            &TouchBatch {
                action: TouchAction::Down,
                changed_index: 0,
                pointers: vec![PointerSample {
                    id: 0,
                    x: 50.0,
                    y: 20.0,
                }],
            },
            t0,
        );
        assert_eq!(
            out.slint_events,
            vec![SlintPointerEvent::Pressed(50.0, 20.0)]
        );
    }
}
