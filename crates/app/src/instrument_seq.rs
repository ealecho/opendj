//! The instrument's step sequencer's lane tools (`SeqPanel` in
//! `ui/deck_instrument.slint`): RANDOM fills a lane of the pattern being edited, RESET
//! clears it. The steps themselves are `[InstrumentN],seqS_LANE_K` controls
//! the panel sets directly (see `opendj_engine::seq`).

use std::sync::Arc;

use opendj_control::ControlRegistry;
use opendj_engine::seq::{lane_key, random_lane, reset_value, LANES, ON, PITCH, SLOTS, STEPS};
use slint::ComponentHandle;

use crate::{AppWindow, InstrumentsUi};

pub fn install(app: &AppWindow, registry: Arc<ControlRegistry>) {
    let mut next = crate::keep_going::random();
    app.global::<InstrumentsUi>()
        .on_seq_lane(move |inst, slot, lane, random| {
            if !(0..4).contains(&inst) {
                return;
            }
            let group = format!("[Instrument{}]", inst.clamp(0, 3) + 1);
            let (Ok(slot), Ok(lane)) = (usize::try_from(slot), usize::try_from(lane)) else {
                return;
            };
            if slot >= SLOTS || lane >= LANES.len() {
                return;
            }
            // PITCH's tools take the steps on and off too: on/off is
            // folded into it.
            let lanes: &[usize] = if lane == PITCH { &[PITCH, ON] } else { &[lane] };
            for &lane in lanes {
                let values = if random {
                    random_lane(lane, &mut next)
                } else {
                    [reset_value(lane); STEPS]
                };
                for (step, v) in values.into_iter().enumerate() {
                    if let Some(c) = registry.get(&group, &lane_key(slot, lane, step)) {
                        c.set(v);
                    }
                }
            }
        });
}
