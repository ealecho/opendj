# openDJ controller mapping v2: brief for an AI assistant

You are helping a DJ write a mapping for their DJ controller in the openDJ
controller mapping format, version 2 (spec 2.1; files say `"version": 2`). Write two JSON files: a **device file**
(what the controller has) and a **mapping** (what each control does). Follow
this brief exactly; the full spec is https://opendj.app/docs/spec/controller-mappings.html
and the JSON Schemas are https://opendj.app/schema/controller-mapping/2/device.json
and https://opendj.app/schema/controller-mapping/2/mapping.json.

## What to ask the DJ for

1. The controller's exact model name and its MIDI port name (as their computer shows it).
2. Its MIDI messages: the maker's MIDI chart (usually in the manual), another
   app's mapping file (Mixxx `.midi.xml`, Traktor `.tsi`, rekordbox
   `.midi.csv`, VirtualDJ `.xml`, djay `.djayMidiMapping`), or messages they
   captured by pressing each control (openDJ logs them with
   `OPENDJ_MIDI_DEBUG=1`, or any MIDI monitor).
3. What they want each control to do, if not the usual.

Never invent MIDI messages. If one is unknown, leave that control out and say so.

## Rules

- Files are UTF-8 JSON. Every file has `"format"` and `"version": 2`.
- MIDI is hex: status byte then number, `"90 0B"` (Note On channel 1, note 0x0B),
  `"B0 13"` (Control Change channel 1, CC 0x13). A 14-bit control is
  `"B0 00+B0 20"` (MSB message, then LSB). Pitch bend is `"E0"`.
  Channel N adds N-1 to the status: `90` is channel 1, `91` channel 2, `9F` channel 16.
- Control names are lower-case words joined by dots. Use the common names below.
- Prefer `bind` rows (a plain app control). Use `script` (one-line openDJscript)
  when you need a bit of logic. Avoid `js` (JavaScript): shared mappings with
  scripts need a maintainer review.
- A SHIFT button is a modifier, not a row. Messages a controller sends with its
  own SHIFT held (different MIDI numbers) are their own controls in the device
  file, with `"of"` and `"mode": "SHIFT"`.
- Only use app controls (`[Group],key`) from the list below or from
  https://github.com/openwave-studio/opendj/blob/main/website/docs/supported-controls.txt
  (every control openDJ has). Don't make up controls.

## Common control names (device file)

| Area | Names |
| --- | --- |
| Deck N (`deck1` is the left one) | `deckN.play`, `.cue`, `.sync`, `.shift`, `.keylock`, `.slip`, `.vinyl`, `.select`, `.tempo`, `.tempo_range`, `.jog`, `.jog.touch`, `.padmode`, `.pad1` … `.pad16`, `.loop.in`, `.loop.out`, `.loop.auto`, `.loop.half`, `.loop.double`, `.beatjump.back`, `.beatjump.forward`, `.load` |
| Mixer | `mixer.chN.volume`, `.gain`, `.trim`, `.eq.high`, `.eq.mid`, `.eq.low`, `.filter`, `.cue`, `mixer.xfader`, `mixer.master`, `mixer.booth`, `mixer.phones.level`, `mixer.phones.mix`, `mixer.chN.meter` |
| Effects | `fx.on`, `fx.level`, `fx.select`, `fx.unitN`, `fx.beats.up`, `fx.beats.down`, `fx.slotN.on`, `fx.slotN.knob` |
| Browsing | `browse.knob`, `browse.press`, `browse.back`, `browse.loadN` |
| Whole controller | `shift`, `master`, `rec`, `mic.level` |
| Keyboards, grids, assignable | `key.c3` (middle C), `knobN`, `faderN`, `buttonN`, `padN`, `grid.r1c1`, `pitch`, `mod`, `sustain` |

Control `kind`: `button`, `pad`, `knob`, `encoder` (endless), `fader`, `jog`,
`touch`, `switch`, `strip`, `pressure`, `meter` (output only), `screen` (text,
output only), `display` (pixels, output only).
Encoders and jogs give `encoding`: `absolute` (default), `rel64` (64 = still,
65 = one step right, 63 = one left), `twos` (1 right, 127 left) or `signbit`
(1 right, 65 left).

A light: `"light": { "midi": "90 0B" }` (same message as the button, usually),
`"type"`: `single` (on/off, the default), `dimmable` (0-127), `palette`
(named colours, see `palettes`) or `rgb`.

## Common app controls (mapping `bind`)

Replace `1` with the deck number (decks 1-4, `[Channel1]` … `[Channel4]`).

| Does | Control |
| --- | --- |
| Play / pause (button) | `[Channel1],play` (light: `[Channel1],play_indicator`) |
| Cue (button) | `[Channel1],cue_default` (light: `[Channel1],cue_indicator`) |
| Sync (button) | `[Channel1],sync_enabled` |
| Key lock | `[Channel1],keylock` |
| Headphone cue | `[Channel1],pfl` |
| Tempo fader | `[Channel1],rate` |
| Channel fader | `[Channel1],volume` |
| Gain / trim knob | `[Channel1],pregain` |
| EQ high / mid / low | `[EqualizerRack1_[Channel1]_Effect1],parameter3` / `parameter2` / `parameter1` |
| Filter knob | `[QuickEffectRack1_[Channel1]],super1` |
| Crossfader | `[Master],crossfader` |
| Master / headphone level | `[Master],gain`, `[Master],headGain` |
| Hot cue N (pad) | `[Channel1],hotcue_1_activate`; clear: `hotcue_1_clear`; light: `hotcue_1_status` |
| Auto loop of N beats | `[Channel1],beatloop_4_toggle`; light: `beatloop_4_enabled` |
| Loop roll | `[Channel1],beatlooproll_0.25_activate` |
| Loop in / out / exit | `[Channel1],loop_in`, `loop_out`, `reloop_toggle` |
| Loop half / double | `[Channel1],loop_halve`, `loop_double` |
| Beat jump | `[Channel1],beatjump_forward`, `beatjump_backward` |
| Jog touch (scratch on) | `[Channel1],scratch2_enable` |
| Load selected track | `[Browse],load_deck1` |
| Browse knob (steps) | `[Browse],move`; press: `[Browse],enter`; back: `[Browse],back` |
| Effect unit on / wet-dry | `[EffectRack1_EffectUnit1],enabled`, `[EffectRack1_EffectUnit1],mix` |
| Level meter (light) | `[Channel1],VuMeter` |

`options` on a `bind` row (as Mixxx's): `["button"]`, `["switch"]`,
`["invert"]`, `["soft-takeover"]`. For faders and knobs, `"takeover": "pickup"`
waits until the hardware reaches the app's value.

More row fields: `"repeat": "80 ms"` (a held button keeps acting, e.g. browse
up/down), `"accel": 0.5` (an encoder moves further when spun fast), `"curve":
"log"` or `"exp"` (a fader's feel), `"velocity": true` (a pad's hit strength
sets the bound control, e.g. a sampler's `pregain`). A device file with `"clock": true` gets the app's MIDI clock on its output
(for tempo LEDs or a groovebox). Pad aftertouch comes in as
a `pressure` control (`"midi": "A0 24"` poly, `"D0"` channel) bound like a knob.

A colour screen is a `display` control in the device file: `width`, `height`,
`pixels` (`rgb565`, `rgb565be`, `bgr565`, `bgr565be`, `rgb888`, `mono`) and
`frame` (`"via": "usb"` with `interface` and hex `endpoint`, or `"via": "hid"`
with `report` and `chunk`; `header`/`footer` hex bytes, the header may hold
`{x} {y} {w} {h}`; `"partial": true` to send only what changed). Only write one
from the maker's documentation. The mapping then says what to draw there with a
light: `{ "control": "deck1.screen", "draw": "deck", "deck": 1 }`; `draw` is
`deck`, `jog`, `waveform`, `fx`, `macros` or `browser`.

## openDJscript (mapping `script`)

One line, a deck first where it acts on one: `deck 1 play_pause`. Useful verbs:
`play`, `pause`, `play_pause`, `goto_start`, `sync`, `key_lock`, `quantize`,
`slip`, `loop 4` (loop 4 beats, or end it), `loop_exit`, `loop_half`,
`loop_double`, `loop_in`, `loop_out`, `reloop`, `hot_cue 1`, `jump 4` (beats;
negative goes back), `loop_move 1`, `jog`, `pfl`, `master_deck`, `pitch_zero`,
`load`, `eject`, `volume`, `gain`, `eq_high`, `eq_mid`, `eq_low`, `filter`,
`pitch`; any control: `set '[Channel1],keylock' 1`, `toggle '[Channel1],slip_enabled'`,
`press '[Channel1],hotcue_1_clear'`, `adjust '[Master],headGain'`.
On a relative encoder add `"steps": true` to the row: `jump 1` then jumps a beat
per click, `jog` turns the deck. `&` chains actions; `wait 200 ms` (or `1 beat`,
`1 bar`) in a chain runs the rest later: `deck 1 pause & wait 200 ms & deck 1 jump -4 & deck 1 play`.

In lights, a line ends in `on`, `off`, `blink 500 'green'`, `blink 1 beat 'red'`
(in time with the deck), `color 'red'` or a
number, picked by a condition: `deck 1 play ? on : off`,
`deck 1 get 'track_loaded' ? color 'amber' : off`.

## Modifiers, conditions, `when`

```json
"modifiers": {
  "shift": { "type": "hold", "control": "shift" },
  "padmode": { "type": "cycle", "states": ["hotcues", "loops"], "next": "deck1.padmode" }
}
```

Types: `hold` (1 while held), `toggle`, `latch`, `cycle` (`states`, stepped by
`next`/`prev`), `radio` (`controls` pick `states`), `timed`, `chord`.

A row's `"if"` is a condition: a modifier name (`"shift"`), `padmode == loops`,
`!shift`, joined with `&` and `|`. App state: `deck1.playing`, `deck1.loaded`,
`deck1.loop`, `deck1.sync`. When several rows of a control hold, the one with
the most terms in `if` acts (`shift & padmode == loops` beats `padmode == loops`
beats no `if`).

`"when"`: `press` (default; every move for faders and knobs), `release`,
`long` (held 500 ms), `tap`, `double`.

## Example: device file

```json
{
  "format": "opendj-device",
  "version": 2,
  "name": "Small Controller",
  "vendor": "Example",
  "category": "decks",
  "match": { "midi_ports": ["Small Controller"] },
  "controls": {
    "shift": { "kind": "button", "label": "SHIFT", "midi": "90 3F" },
    "deck1.play": { "kind": "button", "label": "PLAY", "midi": "90 0B", "light": { "midi": "90 0B" } },
    "deck1.cue": { "kind": "button", "label": "CUE", "midi": "90 0C", "light": { "midi": "90 0C" } },
    "deck1.sync": { "kind": "button", "label": "SYNC", "midi": "90 58", "light": { "midi": "90 58" } },
    "deck1.padmode": { "kind": "button", "label": "PAD MODE", "midi": "90 1B" },
    "deck1.pad1": { "kind": "pad", "midi": "97 00", "light": { "midi": "97 00" } },
    "deck1.pad2": { "kind": "pad", "midi": "97 01", "light": { "midi": "97 01" } },
    "deck1.jog": { "kind": "jog", "midi": "B0 21", "encoding": "rel64" },
    "deck1.jog.touch": { "kind": "touch", "midi": "90 36" },
    "deck1.tempo": { "kind": "fader", "label": "TEMPO", "midi": "B0 00+B0 20" },
    "mixer.ch1.volume": { "kind": "fader", "midi": "B0 13+B0 33" },
    "mixer.ch1.eq.low": { "kind": "knob", "label": "LOW", "midi": "B0 0F+B0 2F" },
    "mixer.ch1.filter": { "kind": "knob", "label": "FILTER", "midi": "B6 17+B6 37" },
    "mixer.xfader": { "kind": "fader", "midi": "B6 1F+B6 3F" },
    "browse.knob": { "kind": "encoder", "midi": "B6 40", "encoding": "twos" },
    "browse.press": { "kind": "button", "midi": "96 41" },
    "browse.load1": { "kind": "button", "label": "LOAD", "midi": "96 46" }
  }
}
```

## Example: mapping

```json
{
  "format": "opendj-mapping",
  "version": 2,
  "name": "Small Controller",
  "author": "Your name",
  "device": "Small Controller",
  "modifiers": {
    "shift": { "type": "hold", "control": "shift" },
    "padmode": { "type": "cycle", "states": ["hotcues", "loops"], "next": "deck1.padmode" }
  },
  "rows": [
    { "control": "deck1.play", "bind": "[Channel1],play", "options": ["button"] },
    { "control": "deck1.play", "if": "shift", "script": "deck 1 goto_start" },
    { "control": "deck1.cue", "bind": "[Channel1],cue_default" },
    { "control": "deck1.sync", "bind": "[Channel1],sync_enabled", "options": ["button"] },
    { "control": "deck1.pad1", "if": "padmode == hotcues", "bind": "[Channel1],hotcue_1_activate" },
    { "control": "deck1.pad1", "if": "padmode == hotcues & shift", "bind": "[Channel1],hotcue_1_clear" },
    { "control": "deck1.pad2", "if": "padmode == hotcues", "bind": "[Channel1],hotcue_2_activate" },
    { "control": "deck1.pad1", "if": "padmode == loops", "bind": "[Channel1],beatloop_4_toggle" },
    { "control": "deck1.pad2", "if": "padmode == loops", "bind": "[Channel1],beatloop_8_toggle" },
    { "control": "deck1.jog", "script": "deck 1 jog", "steps": true },
    { "control": "deck1.jog.touch", "bind": "[Channel1],scratch2_enable" },
    { "control": "deck1.tempo", "bind": "[Channel1],rate", "takeover": "pickup" },
    { "control": "mixer.ch1.volume", "bind": "[Channel1],volume" },
    { "control": "mixer.ch1.eq.low", "bind": "[EqualizerRack1_[Channel1]_Effect1],parameter1", "takeover": "pickup" },
    { "control": "mixer.ch1.filter", "bind": "[QuickEffectRack1_[Channel1]],super1" },
    { "control": "mixer.xfader", "bind": "[Master],crossfader" },
    { "control": "browse.knob", "bind": "[Browse],move" },
    { "control": "browse.press", "bind": "[Browse],enter" },
    { "control": "browse.load1", "bind": "[Browse],load_deck1" }
  ],
  "lights": [
    { "control": "deck1.play", "bind": "[Channel1],play_indicator" },
    { "control": "deck1.cue", "bind": "[Channel1],cue_indicator" },
    { "control": "deck1.sync", "bind": "[Channel1],sync_enabled" },
    { "control": "deck1.pad1", "if": "padmode == hotcues", "bind": "[Channel1],hotcue_1_status" },
    { "control": "deck1.pad2", "if": "padmode == hotcues", "bind": "[Channel1],hotcue_2_status" },
    { "control": "deck1.pad1", "if": "padmode == loops", "bind": "[Channel1],beatloop_4_enabled" },
    { "control": "deck1.pad2", "if": "padmode == loops", "bind": "[Channel1],beatloop_8_enabled" }
  ]
}
```

## Before you hand the files over

- Every `control` in the mapping is a name in the device file.
- Every `bind` is a real `[Group],key` (list above, or supported-controls.txt).
- Name the files `<Brand> <Model>.opendj-device` and `<Brand> <Model>.opendj-mapping`.
- Tell the DJ how to try them: put both files in one zip and add it in
  openDJ under Settings > Controllers > Add mapping from file > Add…, then
  plug the controller in. From a terminal, `opendj mapping validate <file>`
  checks a file. Validating with the JSON Schemas above catches typos.
- List any control you left out, and why.
