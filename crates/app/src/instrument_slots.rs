//! What each instrument slot (`[Instrument1]` to `[Instrument4]`) shows on
//! the deck playing it: `InstrumentsUi.slots`, one row a slot, changed a
//! field at a time.

use slint::{ComponentHandle, Model, ModelRc, VecModel};

use crate::{AppWindow, InstrumentSlotView, InstrumentsUi};

/// How many instrument slots there are: one per deck.
pub const SLOTS: usize = opendj_engine::NUM_DECKS;

/// The row deck `d`'s Session track face uses, after the slots' (see
/// `InstrumentsUi.session-slot`).
pub fn session_slot(d: usize) -> usize {
    SLOTS + d
}

/// Gives `InstrumentsUi.slots` a row for each slot, then one for each
/// deck's Session track face.
pub fn install(app: &AppWindow) {
    let rows: Vec<InstrumentSlotView> = (0..SLOTS + opendj_engine::NUM_DECKS)
        .map(|_| InstrumentSlotView::default())
        .collect();
    app.global::<InstrumentsUi>()
        .set_slots(ModelRc::new(VecModel::from(rows)));
}

/// Changes slot `n`'s row with `f`.
pub fn update(app: &AppWindow, n: usize, f: impl FnOnce(&mut InstrumentSlotView)) {
    let model = app.global::<InstrumentsUi>().get_slots();
    let Some(mut row) = model.row_data(n) else {
        return;
    };
    f(&mut row);
    model.set_row_data(n, row);
}
