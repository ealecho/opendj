//! Pixel screens on controllers, as mapping spec 2.1 describes them: a
//! device file's `display` control says how big the screen is, what its
//! pixels look like and how a frame is sent; a mapping's light with `draw`
//! picks one of the views here.
//!
//! - [`view`]: the app-drawn views (`deck`, `jog`, `waveform`, `fx`,
//!   `macros`, `browser`) as a [`Frame`] of any size.
//! - [`encode`]: a frame, or the part of it that changed, as the bytes the
//!   controller takes.

pub mod canvas;
pub mod encode;
pub mod view;

pub use canvas::{Frame, Rect, Rgb};
pub use encode::{Format, Pixels};
pub use view::{render, State, Theme, View};
