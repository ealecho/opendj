# Proposal

Planned for: **v1.0 · Ready for any DJ switching over** (issue #1613, a user request, 2026-12-11). Builds on add-open-mapping-spec (#1393) and move-mappings-to-v2 (#1559).

## Why

Version 2 mappings describe DJ controllers well, but assignable controllers (Novation Launch Control XL 3 and Launchpad X, MIDI Fighter Twister, Akai APC) need four things the spec can't say yet, so today they need a script or can't be mapped at all:

- **They need set-up messages.** The Launch Control XL 3 only reports its knobs to an app after `9F 0C 7F` (DAW mode), `B6 1E 02` (DAW layout) and `B6 45/48/49 7F` (relative encoders), and wants `9F 0C 00` when the app lets go. The Launchpad X needs its Programmer-mode SysEx.
- **Their screens can't show anything.** `screen` is a control kind, but no row writes text to it. The LCXL3 screen should show the touched parameter's name and value, and "Raise to 64%" / "Lower to …" while a fader hasn't picked up its parameter.
- **They can't follow the instrument.** Rows bind `[InstrumentN],parameterK` by number, so a mapping is tied to one plugin's knob order. The Map Macros page (the eight macros the instrument deck shows, with its page colour) is what a front panel should follow.

## What Changes

- **Device files: `on_connect`, `on_disconnect`.** Lists of MIDI messages in hex, SysEx included, that the app sends when it opens and closes the device, in order.
- **Device files: screen text.** A `screen` control gets `text`: a message template with `{field}` and `{text}` (ASCII, cut to `length`), and named `fields` (title, value). A light row with `"text"` writes to it: `"touched"` shows the last moved control's parameter name and value for `hold_ms`, then the resting text; `pickup` adds "Raise to …" / "Lower to …" while a `takeover: pickup` fader hasn't caught its value.
- **Macro page controls.** The engine adds `[InstrumentN],macro1` to `macro8`, which always address the eight parameters on the deck's current Map Macros page, plus `macro_page_color` and the macros' names and value text. One mapping then works for every instrument. Stepped parameters move one step per 4 encoder clicks; a row with `fine` (held SHIFT, say) moves a tenth as far.
- **Value lights.** A light with `"show": "value"` lights an RGB or dimmable LED at the value's brightness (value², as lcxl3bridge does) in a colour, or `"color": "page"` for the macro page's colour.
- **Two mappings.** Launchpad X (Programmer mode: pads as hot cues and sampler, top row as pad modes, scene buttons as deck select; a hardware check on the user's Launchpad X) and Launch Control XL 3 (DAW mode: 24 encoders on the deck's macro pages with value lights, faders as channel volumes with pickup on the screen, buttons as mute/cue; no hardware to try yet, so it ships as Beta).

## Impact

- Spec: Device files (`on_connect`, `on_disconnect`, screen `text`), Rows/Lights (`text`, `show: value`, `fine`), JSON Schemas, changelog (2.1). Additive: version 2 files stay valid.
- Code: `crates/mapping` (types, validate, simulate, downgrade), `crates/controllers` (connect messages, screen writer, value lights), `crates/engine` (macro controls), website validator wasm.
- Files: device files and mappings for Launchpad X and Launch Control XL 3; the two APC mk2 mappings moved.
