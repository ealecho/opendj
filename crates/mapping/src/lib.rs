//! Reads, writes and validates [openDJ Controller Mapping] files.
//!
//! - [`Device`]: what a controller has (`.opendj-device`).
//! - [`Mapping`]: what its controls do (`.opendj-mapping`), version 2, with
//!   version 1 files brought up to version 2 as they are read.
//! - [`mixxx`]: Mixxx `.midi.xml` mappings in and out.
//! - [`merge::apply`]: a DJ's override on top of a mapping.
//! - [`validate`]: checks beyond the JSON Schema.
//! - [`Condition`]: `if` conditions, parsed and evaluated.
//!
//! The crate has no MIDI, audio or UI code: apps run mappings themselves.
//!
//! ```
//! use opendj_mapping::{Mapping, validate};
//!
//! let m = Mapping::from_json(r#"{
//!   "format": "opendj-mapping", "version": 2, "name": "Tiny",
//!   "modifiers": { "shift": { "type": "hold", "midi": "90 3F" } },
//!   "rows": [
//!     { "midi": "90 0B", "bind": "[Channel1],play" },
//!     { "midi": "90 0B", "if": "shift", "script": "deck 1 start" }
//!   ]
//! }"#).unwrap();
//! assert!(validate::mapping(&m, None).is_empty());
//!
//! let mut state = std::collections::BTreeMap::new();
//! state.insert("shift".to_string(), opendj_mapping::Value::Number(1.0));
//! let best = m.rows_for("90 0B", "press", &state)[0];
//! assert_eq!(best.script.as_deref(), Some("deck 1 start"));
//! ```
//!
//! [openDJ Controller Mapping]: https://opendj.app/docs/spec/controller-mappings.html

pub mod condition;
pub mod device;
pub mod diff;
pub mod downgrade;
pub mod mapping;
pub mod merge;
pub mod midi;
pub mod mixxx;
pub mod modifiers;
pub mod simulate;
pub mod upgrade;
pub mod validate;

use std::path::Path;

pub use condition::{Condition, Lookup, Value};
pub use device::Device;
pub use mapping::{Light, Mapping, Modifier, Row};
pub use midi::Midi;

/// A file this crate reads.
#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::large_enum_variant)]
pub enum File {
    Device(Device),
    Mapping(Mapping),
}

/// Reads a device file, a version 1 or 2 mapping, or a Mixxx `.midi.xml`,
/// by its contents (XML is read as Mixxx).
pub fn read_str(text: &str) -> Result<File, String> {
    let t = text.trim_start_matches('\u{feff}').trim_start();
    if t.starts_with('<') {
        return mixxx::read(t).map(File::Mapping);
    }
    let v: serde_json::Value = serde_json::from_str(t).map_err(|e| e.to_string())?;
    if v.get("format").and_then(|f| f.as_str()) == Some(device::DEVICE_FORMAT) {
        return Device::from_json(t).map(File::Device);
    }
    Mapping::from_value(v).map(File::Mapping)
}

pub fn read_file(path: &Path) -> Result<File, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    read_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}
