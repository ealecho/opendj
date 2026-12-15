# Proposal

Planned for: **v1.0 · Ready for any DJ switching over** (issue #1709, a user request, 2026-12-15). Builds on add-open-mapping-spec (#1393), move-mappings-to-v2 (#1559) and add-assignable-controller-feedback (#1613).

## Why

Mapping spec 2.0 covers what rekordbox, Serato and djay can map with MIDI learn, but Traktor's Controller Manager, VirtualDJ's VDJscript and Mixxx scripts do things 2.0 can't say without JavaScript:

- **Repeat while held.** Traktor's Autorepeat and VirtualDJ's `repeat_start` keep a held button acting: nudge, step through the library, move a loop.
- **Encoder acceleration.** Traktor and djay move further when an encoder turns faster; 2.0 has only a fixed `speed` and `fine`.
- **Velocity and pressure.** Serato and VirtualDJ play samples as loud as the pad is hit, and pads that send pressure (aftertouch) drive roll rates or filters. 2.0 reads a pad as on or off, and has no aftertouch messages.
- **Lights in time.** VirtualDJ blinks LEDs on the beat; 2.0 only blinks at a fixed speed in ms.
- **A pause in a script.** VirtualDJ's `wait` sequences actions (stop, wait, jump, play); openDJscript chains with `&` but can't wait.
- **Response curves.** A log or exponential feel for a fader or knob; 2.0 only has `range`.
- **Pixel screens.** Native Instruments' Kontrol S4 MK3 and S8, Ableton Push 2 and other controllers with colour displays show artwork, waveforms and parameters. 2.0 screens take text only; openDJ draws Push 2's screen in its own crate and the DDJ-FLX10's jog screens through a script.
- **Clock to the controller.** Grooveboxes and controllers with tempo LEDs follow MIDI clock. openDJ sends MIDI clock (add-midi-clock), but only to outputs picked in Settings, never because a mapping says so.

## What Changes

All additive: version 2.0 files stay valid and mean the same. Files keep `"version": 2`; the spec page marks the 2.1 fields, and readers that only know 2.0 ignore them.

- **Rows: `repeat`.** A press row with `"repeat": "80 ms"` acts on the press and again every 80 ms while held, after `repeat_delay` (default 400 ms). Durations as `timed` modifiers take them, beats included (`"1 beat"`).
- **Rows: `accel`.** For encoders, 0 to 1: how much faster turns multiply the clicks (Traktor-style). 0, the default, is as now.
- **Rows: `velocity`.** On a pad or key, `"velocity": true` hands the press's velocity (0 to 1) to the bound control or script (`{velocity}`) instead of 1.
- **Pressure controls.** Device files gain `pressure` controls: poly aftertouch `"A0 24"` or channel pressure `"D0"`, named after the pad (`deck1.pad1.pressure`, `of` the pad). Rows bind them like knobs.
- **Lights: blink on the beat.** `blink 1 beat '<colour>'`, `blink 0.5 beat`, `blink 1 bar`: in time with the deck the line names (or the master deck), off-beat half dark; at the deck's tempo while it's paused.
- **openDJscript: `wait`.** `deck 1 pause & wait 200 ms & deck 1 jump -4 & deck 1 play`: the actions after `wait` run later on the controller's timer, never blocking. Beats and bars allowed.
- **Rows: `curve`.** For faders and knobs: `linear` (default), `log`, `exp`, or a number (the power: 2 is exp-like, 0.5 is log-like), applied before `range`.
- **Pixel screens.** A device control of kind `display` gives `width`, `height`, `pixels` (`rgb565`, `rgb565be`, `bgr565`, `bgr565be`, `rgb888`, `mono`), and a transport: `hid` (report id, header template with `{x} {y} {w} {h}`, chunk size) or `usb` (interface, bulk endpoint, header, optional XOR mask, as Push 2 and S4 MK3 take it). A light row with `"draw"` picks an app-drawn view: `deck` (artwork, title, artist, BPM, key, time, waveform strip), `jog` (round: artwork turning with the platter, a position ring, cue marks), `waveform`, `fx`, `macros` (the Map Macros page), `browser`; with `deck`, and optional `fps` (default 30). The app sends only changed areas. Views use openDJ's own colours (following the skin can come later).
- **Clock.** A device file's `clock: true` (or a mapping's `clock`) means the controller wants MIDI clock on its output: while the mapping runs the app sends it the same clock, Start, Stop and Song Position that Settings › MIDI Clock sends, without the DJ picking the port, while the MASTER panel's CLOCK OUT is on. A mapping's `"clock": false` turns it off.
- **Spec, schemas, validator, AI brief.** The spec page, `device.json`/`mapping.json` (accepting 2.0 and 2.1), `opendj mapping validate/test`, the website validator wasm, and /make/mapping-standard/llms.md describe 2.1. `downgrade` drops 2.1 fields (with a report) for apps that read 2.0.

## Out of Scope

- NRPN and MIDI 2.0 messages.
- Script-drawn pixels (a mapping drawing its own screen); 2.1 offers app-drawn views only. The FLX10 jog screens keep their script, since its protocol isn't pixels.
- Engine DJ, Prime and other standalone units' own screens.

## Capabilities

### Modified Capabilities

- `controllers`: mapping rows, lights, device files and scripts gain the 2.1 fields above

## Difficulty

Small items: 1 to 2 days each, in two PRs (repeat, accel, velocity and pressure; beat blink, wait, curves). Clock: 1 day, reusing the clock out thread. Pixel screens: the most work (about a week): a renderer for six views at small sizes, dirty-rect sending over HID and USB bulk, moving Push 2's display onto it, and an S4 MK3 device file; needs an S4 MK3 tester.

## Performance

Everything runs on the controller thread or its timer, not in the audio callback. Repeats and waits are timer entries. Beat blink reads the beat position the waveforms already read. Screens render off the controller thread at their `fps`, skip frames when nothing changed, and send only changed rectangles; a full 480x272 RGB565 frame is 261 KB, so a 30 fps cap and dirty rects keep USB traffic low.
